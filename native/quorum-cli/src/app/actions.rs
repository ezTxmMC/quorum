use crate::app::{ActiveView, FocusArea, OverlayState, QuorumTuiApp, ToastTone};
use crate::backend::{
    catalog::{active_mode_id, apply_mode_patch, is_text_only, is_valid_provider, provider_meta},
    models::{Block, ChatSession, Message, MessageUsage, ProviderOptions, now_ms},
};
use serde_json::{Value, json};
use std::{sync::Arc, thread};
use uuid::Uuid;

impl QuorumTuiApp {
    pub fn filtered_sessions(&self) -> Vec<&ChatSession> {
        let q = self.sidebar_query.trim().to_lowercase();
        let mut list: Vec<&ChatSession> = self
            .data
            .sessions
            .iter()
            .filter(|s| {
                if q.is_empty() {
                    return true;
                }
                s.title.to_lowercase().contains(&q)
                    || s.provider.to_lowercase().contains(&q)
                    || s.cwd.to_lowercase().contains(&q)
            })
            .collect();
        list.sort_by(|a, b| {
            b.pinned
                .cmp(&a.pinned)
                .then_with(|| b.updated_at.cmp(&a.updated_at))
        });
        list
    }

    pub fn active_session(&self) -> Option<&ChatSession> {
        let id = self.active_session_id.as_deref()?;
        self.data.sessions.iter().find(|s| s.id == id)
    }

    pub fn active_session_mut(&mut self) -> Option<&mut ChatSession> {
        let id = self.active_session_id.as_deref()?;
        self.data.sessions.iter_mut().find(|s| s.id == id)
    }

    pub fn create_session(
        &mut self,
        cwd: Option<String>,
        provider: Option<String>,
        open_tab: bool,
    ) -> String {
        let id = Uuid::new_v4().to_string();
        let prov = provider
            .filter(|p| is_valid_provider(p))
            .unwrap_or_else(|| self.data.settings.default_provider.clone());
        let folder = cwd.unwrap_or_else(|| self.cwd.display().to_string());
        let mut opts = self
            .data
            .settings
            .provider_defaults
            .get(&prov)
            .cloned()
            .unwrap_or_default();
        // Keep provider system prompt live in settings and compose at send time.
        opts.system_prompt = None;
        if opts.chat_mode.is_none() {
            opts.chat_mode = Some(
                if is_text_only(&prov) {
                    "text"
                } else {
                    "coding"
                }
                .to_owned(),
            );
        }
        let now = now_ms();
        let sess = ChatSession {
            id: id.clone(),
            title: String::new(),
            provider: prov,
            cwd: folder,
            pinned: false,
            goal: None,
            options: opts,
            provider_sessions: Default::default(),
            messages: Vec::new(),
            created_at: now,
            updated_at: now,
            extra: Default::default(),
        };
        self.data.sessions.insert(0, sess);
        self.active_session_id = Some(id.clone());
        self.data.settings.last_active_chat_id = Some(id.clone());
        if open_tab || self.open_tabs.is_empty() {
            if !self.open_tabs.contains(&id) {
                self.open_tabs.push(id.clone());
            }
        } else if let Some(first) = self.open_tabs.first_mut() {
            *first = id.clone();
        }
        self.chat_follow_bottom = true;
        self.chat_scroll = 0;
        self.mark_dirty(false);
        id
    }

    pub fn select_session(&mut self, id: &str) {
        if !self.data.sessions.iter().any(|s| s.id == id) {
            return;
        }
        self.active_session_id = Some(id.to_owned());
        self.data.settings.last_active_chat_id = Some(id.to_owned());
        if !self.open_tabs.iter().any(|t| t == id) {
            if self.open_tabs.is_empty() {
                self.open_tabs.push(id.to_owned());
            } else {
                self.open_tabs[0] = id.to_owned();
            }
        }
        self.chat_follow_bottom = true;
        self.view = ActiveView::Chat;
        self.mark_dirty(false);
    }

    pub fn close_active_tab(&mut self) {
        let Some(active) = self.active_session_id.clone() else {
            return;
        };
        if self.open_tabs.len() <= 1 {
            self.create_session(None, None, false);
            return;
        }
        let pos = self
            .open_tabs
            .iter()
            .position(|t| t == &active)
            .unwrap_or(0);
        self.open_tabs.remove(pos);
        let next = self
            .open_tabs
            .get(pos.min(self.open_tabs.len().saturating_sub(1)))
            .cloned();
        if let Some(nid) = next {
            self.select_session(&nid);
        }
    }

    pub fn switch_tab_index(&mut self, index: usize) {
        if let Some(id) = self.open_tabs.get(index).cloned() {
            self.select_session(&id);
        }
    }

    pub fn toggle_pin_selected_sidebar(&mut self) {
        let target = self
            .filtered_sessions()
            .get(self.sidebar_idx)
            .map(|s| s.id.clone());
        let Some(id) = target else {
            return;
        };
        self.toggle_pin(&id);
    }

    pub fn toggle_pin(&mut self, session_id: &str) {
        if let Some(sess) = self.data.sessions.iter_mut().find(|s| s.id == session_id) {
            sess.pinned = !sess.pinned;
            let pinned = sess.pinned;
            self.mark_dirty(false);
            self.set_toast(
                if pinned {
                    "Chat angeheftet."
                } else {
                    "Anheftung gelöst."
                },
                ToastTone::Info,
            );
        }
    }

    pub fn delete_session(&mut self, session_id: &str) {
        if let Some(run_id) = self.running_sessions.remove(session_id) {
            self.cancel_run_by_id(&run_id);
        }
        let Some(pos) = self.data.sessions.iter().position(|s| s.id == session_id) else {
            return;
        };
        let removed = self.data.sessions.remove(pos);
        self.open_tabs.retain(|t| t != session_id);
        if self.active_session_id.as_deref() == Some(session_id) {
            self.active_session_id = self
                .open_tabs
                .first()
                .cloned()
                .or_else(|| self.data.sessions.first().map(|s| s.id.clone()));
        }
        self.mark_dirty(false);
        self.set_undo_toast("Chat gelöscht.", removed);
    }

    pub fn undo_last_delete(&mut self) {
        let Some(sess) = self.toast.as_mut().and_then(|t| t.undo_session.take()) else {
            return;
        };
        let id = sess.id.clone();
        self.data.sessions.insert(0, sess);
        self.select_session(&id);
        self.mark_dirty(false);
        self.set_toast("Chat wiederhergestellt.", ToastTone::Ok);
    }

    pub fn submit_composer(&mut self) {
        let text = self.composer.text().trim().to_owned();
        if text.is_empty() {
            return;
        }
        self.composer.push_history(&text);
        self.composer.clear();

        if text.starts_with('/') {
            self.execute_slash_command(&text);
            return;
        }

        let sid = match self.active_session_id.clone() {
            Some(id) => id,
            None => self.create_session(None, None, true),
        };
        self.send_to_session(&sid, text);
    }

    pub fn execute_slash_command(&mut self, line: &str) {
        let mut parts = line.trim_start_matches('/').split_whitespace();
        let cmd = parts.next().unwrap_or_default().to_lowercase();
        let arg = parts.collect::<Vec<_>>().join(" ");

        match cmd.as_str() {
            "new" => {
                self.create_session(None, None, false);
                self.set_toast("Neuer Chat gestartet.", ToastTone::Ok);
            }
            "clear" => {
                self.composer.clear();
            }
            "compact" => self.compact_active_session(),
            "goal" => {
                let sid = match self.active_session_id.clone() {
                    Some(id) => id,
                    None => self.create_session(None, None, true),
                };
                match quorum_core::goal::parse_goal_slash_args(&arg) {
                    quorum_core::goal::GoalCommand::Start {
                        objective,
                        max_iterations,
                        verify_cmd,
                    } => self.start_goal_in_session(&sid, objective, max_iterations, verify_cmd),
                    quorum_core::goal::GoalCommand::Stop => self.stop_goal_in_session(&sid),
                    quorum_core::goal::GoalCommand::Resume => self.resume_goal_in_session(&sid),
                    quorum_core::goal::GoalCommand::Clear => {
                        self.clear_goal_in_session(&sid);
                        self.set_toast("Zielstatus zurückgesetzt.", ToastTone::Info);
                    }
                    quorum_core::goal::GoalCommand::Status => {
                        let msg = self
                            .active_session()
                            .and_then(|s| s.goal.as_ref())
                            .map(|g| {
                                format!(
                                    "Ziel ({}, {}): {}",
                                    g.status.label_de(),
                                    g.format_progress(),
                                    g.objective
                                )
                            })
                            .unwrap_or_else(|| "Kein Ziel in diesem Chat aktiv.".to_owned());
                        self.set_toast(msg, ToastTone::Info);
                    }
                    quorum_core::goal::GoalCommand::Usage => self.set_toast(
                        "Nutzung: /goal [--max N] [--verify \"cmd\"] <Ziel> | stop | resume | status",
                        ToastTone::Info,
                    ),
                }
            }
            "zip" => {
                let name = (!arg.trim().is_empty()).then(|| arg.trim().to_owned());
                self.create_workspace_sandbox_zip(name);
            }
            "model" => {
                if arg.is_empty() {
                    self.open_model_picker(0);
                    return;
                }
                if let Some(sess) = self.active_session_mut() {
                    sess.options.model = Some(arg.clone());
                    self.mark_dirty(false);
                    self.set_toast(format!("Modell: {arg}"), ToastTone::Ok);
                }
            }
            "provider" => {
                if is_valid_provider(&arg) {
                    if let Some(sess) = self.active_session_mut() {
                        sess.provider = arg.clone();
                        sess.options.model = None;
                        self.mark_dirty(false);
                        self.set_toast(
                            format!("Anbieter: {}", provider_meta(&arg).name),
                            ToastTone::Ok,
                        );
                    }
                } else {
                    self.open_model_picker(0);
                }
            }
            "mode" => {
                if arg.is_empty() {
                    self.open_model_picker(1);
                    return;
                }
                if let Some(sess) = self.active_session_mut() {
                    let prov = sess.provider.clone();
                    apply_mode_patch(&prov, &arg, &mut sess.options);
                    self.mark_dirty(false);
                    self.set_toast(format!("Modus: {arg}"), ToastTone::Ok);
                }
            }
            "effort" => {
                if arg.is_empty() {
                    self.open_model_picker(2);
                    return;
                }
                if let Some(sess) = self.active_session_mut() {
                    sess.options.effort = Some(arg.clone());
                    self.mark_dirty(false);
                    self.set_toast(format!("Denktiefe: {arg}"), ToastTone::Ok);
                }
            }
            "remote" => self.switch_view(ActiveView::Remote),
            "workflows" => self.switch_view(ActiveView::Workflows),
            "usage" => self.switch_view(ActiveView::Usage),
            "tools" => self.switch_view(ActiveView::Tools),
            "plans" => self.switch_view(ActiveView::Plans),
            "settings" => self.switch_view(ActiveView::Settings),
            "help" => self.overlay = Some(OverlayState::Help),
            "quit" | "exit" | "q" => self.should_quit = true,
            _ => self.set_toast(
                format!("Unbekannter Befehl /{cmd} (/help)"),
                ToastTone::Warn,
            ),
        }
    }

    pub fn send_to_session(&mut self, session_id: &str, text: String) {
        self.send_to_session_with_display(session_id, text.clone(), text);
    }

    pub fn send_to_session_with_display(
        &mut self,
        session_id: &str,
        visible_text: String,
        prompt_text: String,
    ) {
        if !self.backend.has_service() {
            self.set_toast(
                "Lokaler Node-Service nicht verfügbar. Nutze F4 Remote für Server-Steuerung.",
                ToastTone::Warn,
            );
            return;
        }

        if let Some(active_run) = self.running_sessions.get(session_id).cloned() {
            let backend = Arc::clone(&self.backend);
            let tx = self.action_tx.clone();
            let sid = session_id.to_owned();
            let text_clone = prompt_text.clone();
            thread::spawn(move || {
                let injected = backend
                    .call(
                        "hub:inject",
                        &[Value::String(active_run), Value::String(text_clone.clone())],
                    )
                    .ok()
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                if !injected {
                    let _ = tx.send(crate::app::AsyncResult::EnqueuePrompt {
                        session_id: sid,
                        text: text_clone,
                    });
                }
            });
            self.set_toast("Nachricht eingereiht / injiziert.", ToastTone::Info);
            return;
        }

        let Some(sess) = self.data.sessions.iter_mut().find(|s| s.id == session_id) else {
            return;
        };

        let now = now_ms();
        let user_msg_id = Uuid::new_v4().to_string();
        let assistant_msg_id = Uuid::new_v4().to_string();
        let run_id = Uuid::new_v4().to_string();

        let prior_messages = sess.messages.clone();
        sess.messages.push(Message {
            id: user_msg_id,
            role: "user".to_owned(),
            provider: None,
            model: None,
            blocks: vec![Block::Text {
                text: visible_text.clone(),
            }],
            error: None,
            usage: None,
            created_at: now,
            extra: Default::default(),
        });
        sess.messages.push(Message {
            id: assistant_msg_id.clone(),
            role: "assistant".to_owned(),
            provider: Some(sess.provider.clone()),
            model: sess.options.model.clone(),
            blocks: Vec::new(),
            error: None,
            usage: None,
            created_at: now + 1,
            extra: Default::default(),
        });
        if sess.title.trim().is_empty() {
            let clean: String = visible_text
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            sess.title = clean.chars().take(54).collect();
        }
        sess.updated_at = now;

        let resume_id = sess.provider_sessions.get(&sess.provider).cloned();
        let mut effective_options = sess.options.clone();
        let sess_id = sess.id.clone();
        let sess_provider = sess.provider.clone();
        let sess_cwd = sess.cwd.clone();
        effective_options.system_prompt = quorum_core::profile::compose_system_prompt(
            self.data.settings.system_prompt.as_deref(),
            self.data
                .settings
                .provider_defaults
                .get(&sess_provider)
                .and_then(|d| d.system_prompt.as_deref()),
            effective_options.system_prompt.as_deref(),
        );
        let req = build_run_request(RunReqParams {
            run_id: &run_id,
            session_id: &sess_id,
            provider: &sess_provider,
            cwd: &sess_cwd,
            options: &effective_options,
            prompt: &prompt_text,
            resume_id: resume_id.as_deref(),
            prior: &prior_messages,
        });

        self.running_sessions
            .insert(session_id.to_owned(), run_id.clone());
        self.run_to_session
            .insert(run_id.clone(), (session_id.to_owned(), assistant_msg_id));
        self.chat_follow_bottom = true;
        self.mark_dirty(false);

        let backend = Arc::clone(&self.backend);
        let tx = self.action_tx.clone();
        let rid_err = run_id;
        thread::spawn(move || {
            if let Err(err) = backend.call("hub:run", &[req]) {
                let _ = tx.send(crate::app::AsyncResult::RunStartFailed {
                    run_id: rid_err,
                    error: err,
                });
            }
        });
    }

    pub fn start_goal_in_session(
        &mut self,
        session_id: &str,
        objective: String,
        max_iterations: Option<u32>,
        verify_cmd: Option<String>,
    ) {
        let cleaned = objective.trim().to_owned();
        if cleaned.is_empty() {
            self.set_toast("Bitte ein Ziel angeben.", ToastTone::Warn);
            return;
        }
        let max_iter = max_iterations.unwrap_or(quorum_core::goal::DEFAULT_GOAL_MAX_ITERATIONS);
        let state = quorum_core::goal::GoalState::new(cleaned, verify_cmd, max_iter);
        let visible = quorum_core::goal::visible_initial_goal_message(&state);
        let prompt = quorum_core::goal::build_initial_goal_prompt(&state);
        if let Some(sess) = self.data.sessions.iter_mut().find(|s| s.id == session_id) {
            sess.goal = Some(state);
            sess.updated_at = now_ms();
            self.mark_dirty(false);
        }
        self.set_toast(
            "Zielmodus gestartet — KI arbeitet bis zum Ziel.",
            ToastTone::Ok,
        );
        self.send_to_session_with_display(session_id, visible, prompt);
    }

    pub fn stop_goal_in_session(&mut self, session_id: &str) {
        if let Some(sess) = self.data.sessions.iter_mut().find(|s| s.id == session_id)
            && let Some(goal) = &mut sess.goal
            && goal.status.is_active()
        {
            goal.status = quorum_core::goal::GoalStatus::Stopped;
            goal.last_note = Some("Vom Nutzer gestoppt.".to_owned());
            goal.updated_at = now_ms();
            self.mark_dirty(false);
        }
        if let Some(run_id) = self.running_sessions.remove(session_id) {
            self.cancel_run_by_id(&run_id);
        }
        self.set_toast("Zielmodus gestoppt.", ToastTone::Warn);
    }

    pub fn resume_goal_in_session(&mut self, session_id: &str) {
        let next_step = {
            let Some(sess) = self.data.sessions.iter_mut().find(|s| s.id == session_id) else {
                return;
            };
            let Some(goal) = &mut sess.goal else {
                self.set_toast("Kein Ziel in diesem Chat vorhanden.", ToastTone::Info);
                return;
            };
            if goal.status == quorum_core::goal::GoalStatus::MaxReached && goal.max_iterations > 0 {
                goal.max_iterations = goal.max_iterations.saturating_add(5);
            }
            goal.status = quorum_core::goal::GoalStatus::Active;
            goal.consecutive_errors = 0;
            goal.iteration = goal.iteration.saturating_add(1);
            goal.last_note = Some(format!("Fortgesetzt ({})", goal.format_progress()));
            goal.updated_at = now_ms();
            let prompt = quorum_core::goal::build_followup_goal_prompt(goal, None, None);
            let visible = quorum_core::goal::visible_followup_goal_message(goal, None, None);
            (visible, prompt)
        };
        self.mark_dirty(false);
        self.set_toast("Zielmodus fortgesetzt.", ToastTone::Ok);
        self.send_to_session_with_display(session_id, next_step.0, next_step.1);
    }

    pub fn clear_goal_in_session(&mut self, session_id: &str) {
        if let Some(sess) = self.data.sessions.iter_mut().find(|s| s.id == session_id) {
            sess.goal = None;
            self.mark_dirty(false);
        }
    }

    pub fn stop_active_run(&mut self) -> bool {
        let Some(sid) = self.active_session_id.clone() else {
            return false;
        };
        let mut stopped_goal = false;
        if let Some(sess) = self.data.sessions.iter_mut().find(|s| s.id == sid)
            && let Some(goal) = &mut sess.goal
            && goal.status.is_active()
        {
            goal.status = quorum_core::goal::GoalStatus::Stopped;
            goal.last_note = Some("Vom Nutzer gestoppt.".to_owned());
            goal.updated_at = now_ms();
            self.mark_dirty(false);
            stopped_goal = true;
        }
        let Some(run_id) = self.running_sessions.remove(&sid) else {
            if stopped_goal {
                self.set_toast("Zielmodus gestoppt.", ToastTone::Warn);
                return true;
            }
            return false;
        };
        self.cancel_run_by_id(&run_id);
        self.set_toast(
            if stopped_goal {
                "Antwort & Zielmodus abgebrochen."
            } else {
                "Antwort abgebrochen."
            },
            ToastTone::Warn,
        );
        true
    }

    pub fn cancel_run_by_id(&mut self, run_id: &str) {
        if let Some((sid, mid)) = self.run_to_session.remove(run_id) {
            self.running_sessions.remove(&sid);
            if let Some(sess) = self.data.sessions.iter_mut().find(|s| s.id == sid)
                && let Some(msg) = sess.messages.iter_mut().find(|m| m.id == mid)
            {
                msg.blocks.push(Block::Notice {
                    level: "warn".to_owned(),
                    text: "Vom Nutzer abgebrochen.".to_owned(),
                });
            }
        }
        let backend = Arc::clone(&self.backend);
        let rid = run_id.to_owned();
        thread::spawn(move || {
            let _ = backend.call("hub:cancel", &[Value::String(rid)]);
        });
    }

    pub fn handle_hub_batch(&mut self, payload: &Value) {
        if let Some(arr) = payload.as_array() {
            for item in arr {
                self.handle_hub_event(item);
            }
            return;
        }
        if let Some(events) = payload["events"].as_array() {
            let top_run = payload["runId"].as_str().unwrap_or_default();
            for item in events {
                if item.get("runId").is_some() {
                    self.handle_hub_event(item);
                } else {
                    let wrapped = json!({ "runId": top_run, "event": item });
                    self.handle_hub_event(&wrapped);
                }
            }
        }
    }

    pub fn handle_hub_event(&mut self, payload: &Value) {
        let Some(run_id) = payload["runId"].as_str() else {
            return;
        };
        let ev = &payload["event"];
        let ev_type = ev["type"].as_str().unwrap_or_default();
        let Some((sid, mid)) = self.run_to_session.get(run_id).cloned() else {
            return;
        };

        let mut finished = false;
        let mut sync_inbox: Option<(ChatSession, Vec<Message>)> = None;

        if let Some(sess) = self.data.sessions.iter_mut().find(|s| s.id == sid) {
            if ev_type == "session"
                && let Some(psid) = ev["sessionId"].as_str()
            {
                sess.provider_sessions
                    .insert(sess.provider.clone(), psid.to_owned());
            }

            if let Some(msg) = sess.messages.iter_mut().find(|m| m.id == mid) {
                match ev_type {
                    "text" => {
                        let delta = ev["delta"].as_str().unwrap_or_default();
                        if let Some(Block::Text { text }) = msg.blocks.last_mut() {
                            text.push_str(delta);
                        } else {
                            msg.blocks.push(Block::Text {
                                text: delta.to_owned(),
                            });
                        }
                    }
                    "text_full" => {
                        let full = ev["text"].as_str().unwrap_or_default().to_owned();
                        if let Some(Block::Text { text }) = msg.blocks.last_mut() {
                            *text = full;
                        } else {
                            msg.blocks.push(Block::Text { text: full });
                        }
                    }
                    "thinking" => {
                        let delta = ev["delta"].as_str().unwrap_or_default();
                        if let Some(Block::Thinking { text }) = msg.blocks.last_mut() {
                            text.push_str(delta);
                        } else {
                            msg.blocks.push(Block::Thinking {
                                text: delta.to_owned(),
                            });
                        }
                    }
                    "tool_start" => {
                        msg.blocks.push(Block::Tool {
                            id: ev["id"].as_str().unwrap_or_default().to_owned(),
                            name: ev["name"].as_str().unwrap_or("Tool").to_owned(),
                            input: ev["input"].clone(),
                            output: None,
                            running: Some(true),
                            is_error: None,
                            parent_id: ev["parentId"].as_str().map(ToOwned::to_owned),
                            status: Some("running".to_owned()),
                            extra: std::collections::HashMap::new(),
                        });
                    }
                    "tool_end" => {
                        let tid = ev["id"].as_str().unwrap_or_default();
                        let out = ev["output"].as_str().map(ToOwned::to_owned);
                        let is_err = ev["isError"].as_bool();
                        for block in msg.blocks.iter_mut().rev() {
                            if let Block::Tool {
                                id,
                                output,
                                running,
                                is_error,
                                status,
                                ..
                            } = block
                                && (id == tid || tid.is_empty())
                            {
                                *output = out;
                                *running = Some(false);
                                *is_error = is_err;
                                *status = Some("done".to_owned());
                                break;
                            }
                        }
                    }
                    "notice" => {
                        msg.blocks.push(Block::Notice {
                            level: ev["level"].as_str().unwrap_or("info").to_owned(),
                            text: ev["text"].as_str().unwrap_or_default().to_owned(),
                        });
                    }
                    "usage" => {
                        let usage = msg.usage.get_or_insert_with(MessageUsage::default);
                        usage.input_tokens =
                            ev["inputTokens"].as_u64().unwrap_or(usage.input_tokens);
                        usage.output_tokens =
                            ev["outputTokens"].as_u64().unwrap_or(usage.output_tokens);
                        usage.cache_read = ev["cachedTokens"]
                            .as_u64()
                            .or_else(|| ev["cacheRead"].as_u64())
                            .unwrap_or(usage.cache_read);
                        usage.cost_usd = ev["costUsd"].as_f64().or(usage.cost_usd);
                    }
                    "done" => {
                        finished = true;
                        if ev["ok"].as_bool() == Some(false)
                            && let Some(err) = ev["error"].as_str()
                        {
                            msg.error = Some(err.to_owned());
                        }
                        if let Some(u) = ev.get("usage")
                            && u.is_object()
                        {
                            let usage = msg.usage.get_or_insert_with(MessageUsage::default);
                            usage.input_tokens =
                                u["inputTokens"].as_u64().unwrap_or(usage.input_tokens);
                            usage.output_tokens =
                                u["outputTokens"].as_u64().unwrap_or(usage.output_tokens);
                            usage.cost_usd = u["costUsd"].as_f64().or(usage.cost_usd);
                        }
                    }
                    _ => {}
                }
            }

            if finished {
                sess.updated_at = now_ms();
                if self.read_only && sess.messages.len() >= 2 {
                    let tail = sess.messages[sess.messages.len() - 2..].to_vec();
                    sync_inbox = Some((sess.clone(), tail));
                }
            }
        }

        if let Some((sess, turn)) = sync_inbox {
            self.backend.append_inbox_turn(&sess, &turn);
        }

        if finished {
            self.running_sessions.remove(&sid);
            self.run_to_session.remove(run_id);
            let backend = Arc::clone(&self.backend);
            let ack_chat = sid.clone();
            let ack_msg = self
                .data
                .sessions
                .iter()
                .find(|s| s.id == sid)
                .and_then(|s| s.messages.last())
                .map(|m| m.id.clone())
                .unwrap_or_default();
            let ack_run = run_id.to_owned();
            thread::spawn(move || {
                let _ = backend.call(
                    "store:ack",
                    &[json!({
                        "completed": [{
                            "chatId": ack_chat,
                            "messageId": ack_msg,
                            "runId": ack_run,
                        }]
                    })],
                );
            });
            self.mark_dirty(false);
            self.push_remote_snapshot();

            if let Some(next_prompt) = self
                .queued_prompts
                .get_mut(&sid)
                .and_then(|q| (!q.is_empty()).then(|| q.remove(0)))
            {
                self.send_to_session(&sid, next_prompt);
            } else {
                self.advance_goal_if_active(&sid);
            }
        }
    }

    fn advance_goal_if_active(&mut self, sid: &str) {
        let Some((goal, cwd, assistant_text, run_ok, run_error)) = self
            .data
            .sessions
            .iter()
            .find(|s| s.id == sid)
            .and_then(|s| {
                let g = s.goal.clone()?;
                if !g.status.is_active() {
                    return None;
                }
                let last_asst = s.messages.iter().rev().find(|m| m.role == "assistant");
                let text = last_asst.map(extract_cli_message_text).unwrap_or_default();
                let err = last_asst.and_then(|m| m.error.clone());
                let ok = err.is_none();
                Some((g, s.cwd.clone(), text, ok, err))
            })
        else {
            return;
        };

        let needs_verify = run_ok
            && matches!(
                quorum_core::goal::parse_goal_verdict(&assistant_text),
                quorum_core::goal::GoalVerdict::Achieved { .. }
            )
            && goal.verify_cmd.is_some();

        if needs_verify && let Some(verify_cmd) = goal.verify_cmd.clone() {
            let dir = if cwd.trim().is_empty() {
                self.cwd.clone()
            } else {
                std::path::PathBuf::from(&cwd)
            };
            let tx = self.action_tx.clone();
            let sid_owned = sid.to_owned();
            self.goal_verifying_session = Some(sid_owned.clone());
            self.set_toast(
                format!("Prüfe Ziel-Befehl `{verify_cmd}` …"),
                ToastTone::Info,
            );
            thread::spawn(move || {
                let verify = quorum_core::goal::run_verify_command(
                    &verify_cmd,
                    &dir,
                    quorum_core::goal::DEFAULT_VERIFY_TIMEOUT_SECS,
                );
                let _ = tx.send(crate::app::AsyncResult::GoalVerified {
                    session_id: sid_owned,
                    assistant_text,
                    run_ok,
                    run_error,
                    verify,
                });
            });
            return;
        }

        self.apply_goal_step(sid, &assistant_text, run_ok, run_error.as_deref(), None);
    }

    pub fn apply_goal_step(
        &mut self,
        sid: &str,
        assistant_text: &str,
        run_ok: bool,
        run_error: Option<&str>,
        verify: Option<&quorum_core::goal::VerifyOutput>,
    ) {
        let decision = {
            let Some(sess) = self.data.sessions.iter_mut().find(|s| s.id == sid) else {
                return;
            };
            let Some(goal) = &mut sess.goal else {
                return;
            };
            if !goal.status.is_active() {
                return;
            }
            quorum_core::goal::evaluate_goal_turn(goal, assistant_text, run_ok, run_error, verify)
        };
        self.mark_dirty(false);

        match decision {
            quorum_core::goal::GoalStepDecision::Continue {
                prompt,
                visible_message,
            } => {
                self.send_to_session_with_display(sid, visible_message, prompt);
            }
            quorum_core::goal::GoalStepDecision::Finished { status, summary } => {
                let tone = match status {
                    quorum_core::goal::GoalStatus::Achieved => ToastTone::Ok,
                    quorum_core::goal::GoalStatus::Failed => ToastTone::Bad,
                    _ => ToastTone::Warn,
                };
                self.set_toast(summary, tone);
            }
        }
    }

    pub fn compact_active_session(&mut self) {
        let Some(sess) = self.active_session().cloned() else {
            return;
        };
        let Ok(val) = serde_json::to_value(&sess) else {
            return;
        };
        let backend = Arc::clone(&self.backend);
        let tx = self.action_tx.clone();
        let sid = sess.id;
        thread::spawn(move || {
            let res = backend.call("chat:compact", &[val]);
            let _ = tx.send(crate::app::AsyncResult::Compacted {
                session_id: sid,
                result: res,
            });
        });
        self.set_toast("Kompaktiere Verlauf …", ToastTone::Info);
    }

    pub fn cycle_focus(&mut self, reverse: bool) {
        if self.view != ActiveView::Chat {
            return;
        }
        let mut order = Vec::new();
        if self.sidebar_open {
            order.push(FocusArea::Sidebar);
        }
        order.push(FocusArea::Chat);
        order.push(FocusArea::Composer);
        if self.dock_open {
            order.push(FocusArea::Dock);
        }
        let pos = order.iter().position(|&f| f == self.focus).unwrap_or(0);
        let next = if reverse {
            (pos + order.len() - 1) % order.len()
        } else {
            (pos + 1) % order.len()
        };
        self.focus = order[next];
    }
}

struct RunReqParams<'a> {
    run_id: &'a str,
    session_id: &'a str,
    provider: &'a str,
    cwd: &'a str,
    options: &'a ProviderOptions,
    prompt: &'a str,
    resume_id: Option<&'a str>,
    prior: &'a [Message],
}

fn build_run_request(params: RunReqParams<'_>) -> Value {
    let RunReqParams {
        run_id,
        session_id,
        provider,
        cwd,
        options,
        prompt,
        resume_id,
        prior,
    } = params;
    let mut opts = serde_json::to_value(options).unwrap_or_else(|_| json!({}));
    if opts["permission"].is_null() {
        opts["permission"] = Value::String(active_mode_id(provider, options).to_owned());
    }
    let mut req = json!({
        "runId": run_id,
        "chatId": session_id,
        "provider": provider,
        "prompt": prompt,
        "cwd": cwd,
        "options": opts,
    });
    if let Some(rid) = resume_id
        && !rid.is_empty()
    {
        req["resume"] = json!({ "sessionId": rid });
    }
    if is_text_only(provider) {
        let history: Vec<Value> = prior
            .iter()
            .rev()
            .take(36)
            .rev()
            .filter_map(|m| {
                let text: String = m
                    .blocks
                    .iter()
                    .filter_map(|b| match b {
                        Block::Text { text } => Some(text.as_str()),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                if text.trim().is_empty() {
                    return None;
                }
                Some(json!({
                    "role": if m.role == "assistant" { "assistant" } else { "user" },
                    "content": text,
                }))
            })
            .collect();
        req["history"] = Value::Array(history);
    }
    req
}

fn extract_cli_message_text(msg: &Message) -> String {
    let mut parts = Vec::new();
    for block in &msg.blocks {
        if let Block::Text { text } = block
            && !text.trim().is_empty()
        {
            parts.push(text.as_str());
        }
    }
    if parts.is_empty()
        && let Some(err) = &msg.error
    {
        return err.clone();
    }
    parts.join("\n\n")
}
