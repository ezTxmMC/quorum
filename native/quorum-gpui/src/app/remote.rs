use super::QuorumApp;
use crate::state::{
    catalog::{
        all_models_for_provider, apply_mode_patch, default_options_for_provider,
        select_model_options,
    },
    models::{QueuedMessage, RemoteHostStatus},
    remote_client::{
        RemoteClientEvent, RemoteClientMode, RemoteClientStatus, RemoteConnectRequest,
        SavedRemoteHost,
    },
    store::{ToastTone, now_ms},
};
use crate::views::remote::{RemoteAuthMode, RemoteConnMode};
use gpui::{Context, Focusable, Window};
use quorum_core::goal::{GoalCommand, parse_goal_slash_args};
use serde_json::{Value, json};
use std::sync::Arc;
use uuid::Uuid;

fn extract_remote_command(payload: &Value) -> (&Value, &str) {
    let cmd = payload
        .get("command")
        .filter(|v| v.is_object())
        .unwrap_or(payload);
    let kind = cmd["type"]
        .as_str()
        .or_else(|| cmd["kind"].as_str())
        .unwrap_or_default();
    (cmd, kind)
}

fn non_empty_trimmed(val: &Value) -> Option<String> {
    val.as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
}

impl QuorumApp {
    pub(super) fn handle_remote_client_event(&mut self, ev: RemoteClientEvent) {
        match ev {
            RemoteClientEvent::Status(status) => {
                if matches!(status, RemoteClientStatus::Disconnected) {
                    self.remote_ui.client_state = None;
                    self.remote_ui.clear_popovers();
                    self.remote_ui.options_open = false;
                    self.remote_ui.rename_session_id = None;
                    self.remote_ui.follow_bottom = true;
                    self.remote_ui.scrolled_up = false;
                }
                self.remote_ui.client_status = status;
            }
            RemoteClientEvent::State(state) => {
                let server_selected = state["selectedSessionId"].as_str().map(ToOwned::to_owned);
                let current_exists =
                    self.remote_ui
                        .client_session_id
                        .as_deref()
                        .is_some_and(|cur| {
                            state["sessions"].as_array().is_some_and(|arr| {
                                arr.iter().any(|s| s["id"].as_str() == Some(cur))
                            })
                        });
                if !current_exists {
                    let fallback = server_selected
                        .clone()
                        .or_else(|| state["sessions"][0]["id"].as_str().map(ToOwned::to_owned));
                    if let Some(id) = fallback {
                        self.remote_ui.client_session_id = Some(id.clone());
                        self.remote_ui.follow_bottom = true;
                        self.remote_ui.scrolled_up = false;
                        if server_selected.as_deref() != Some(id.as_str()) {
                            self.remote_client.send_select_session(&id);
                        }
                    }
                } else if let Some(cur) = self.remote_ui.client_session_id.clone()
                    && server_selected.as_deref() != Some(cur.as_str())
                {
                    self.remote_client.send_select_session(&cur);
                }
                let next_count = state
                    .get("selectedDetail")
                    .and_then(|d| d["messages"].as_array())
                    .map_or(0, Vec::len);
                let any_running = self
                    .remote_ui
                    .client_session_id
                    .as_deref()
                    .and_then(|sid| {
                        state["sessions"]
                            .as_array()?
                            .iter()
                            .find(|s| s["id"].as_str() == Some(sid))
                    })
                    .and_then(|s| s["running"].as_bool())
                    .unwrap_or(false);
                if self.remote_ui.follow_bottom
                    && (next_count != self.remote_ui.last_msg_count || any_running)
                {
                    self.remote_ui.last_msg_count = next_count;
                    crate::ui::motion::cancel_smooth_scroll("rc-messages-scroll");
                    self.remote_ui.messages_scroll.scroll_to_bottom();
                } else if next_count != self.remote_ui.last_msg_count {
                    self.remote_ui.last_msg_count = next_count;
                }
                self.remote_ui.client_state = Some(state);
            }
            RemoteClientEvent::ProfileUpdated(profile) => {
                self.remote_client.upsert_saved_host(profile);
            }
        }
    }

    pub(super) fn handle_incoming_remote_command(
        &mut self,
        payload: &Value,
        cx: &mut Context<Self>,
    ) {
        let (cmd, kind) = extract_remote_command(payload);
        let sid = cmd["sessionId"].as_str().unwrap_or_default();

        match kind {
            "new_session" => self.remote_cmd_new_session(cmd, cx),
            "send_message" | "send" => self.remote_cmd_send_message(cmd, sid, cx),
            "cancel_run" | "stop" => {
                if !sid.is_empty()
                    && let Some(rid) = self.store.active_run_id(sid)
                {
                    self.stop_run(&rid, cx);
                }
            }
            "unqueue" => self.remote_cmd_unqueue(cmd, sid, cx),
            "send_queued_now" => self.remote_cmd_send_queued_now(cmd, sid, cx),
            "set_model" => self.remote_cmd_set_model(cmd, sid, cx),
            "set_effort" => self.remote_cmd_mutate_session(sid, cx, |sess| {
                sess.options.effort = non_empty_trimmed(&cmd["effort"]);
            }),
            "set_speed" => self.remote_cmd_mutate_session(sid, cx, |sess| {
                sess.options.speed = non_empty_trimmed(&cmd["speed"]);
            }),
            "set_ultracode" => {
                let enabled = cmd["ultracode"].as_bool().unwrap_or(false);
                self.remote_cmd_mutate_session(sid, cx, |sess| {
                    sess.options.ultracode = Some(enabled);
                });
            }
            "set_permission_mode" => {
                let Some(mode) = non_empty_trimmed(&cmd["mode"]) else {
                    return;
                };
                self.remote_cmd_mutate_session(sid, cx, |sess| {
                    let prov = sess.provider.clone();
                    apply_mode_patch(&prov, &mode, &mut sess.options);
                });
            }
            "set_chat_mode" => {
                let Some(chat_mode) = non_empty_trimmed(&cmd["chatMode"]) else {
                    return;
                };
                self.remote_cmd_mutate_session(sid, cx, |sess| {
                    sess.options.chat_mode = Some(chat_mode);
                });
            }
            "set_cwd" => {
                let Some(cwd) = non_empty_trimmed(&cmd["cwd"]) else {
                    return;
                };
                self.remote_cmd_mutate_session(sid, cx, |sess| {
                    sess.cwd = cwd.clone();
                });
                if !self.store.data.recent_projects.iter().any(|p| p == &cwd) {
                    self.store.data.recent_projects.insert(0, cwd);
                    self.store.mark_settings_dirty();
                }
            }
            "pin_session" | "pin" => {
                if sid.is_empty() {
                    return;
                }
                if let Some(pinned) = cmd["pinned"].as_bool() {
                    self.ensure_session_hydrated_sync(sid);
                    self.store.set_pin(sid, pinned);
                    cx.notify();
                } else {
                    self.toggle_pin_chat(sid, cx);
                }
            }
            "delete_session" | "delete" => {
                if !sid.is_empty() {
                    self.delete_chat(sid, cx);
                }
            }
            "duplicate_session" => {
                if !sid.is_empty() {
                    self.duplicate_chat(sid, cx);
                }
            }
            "rename_session" => {
                if !sid.is_empty()
                    && let Some(title) = non_empty_trimmed(&cmd["title"])
                {
                    self.ensure_session_hydrated_sync(sid);
                    if self.store.rename_session(sid, &title) {
                        cx.notify();
                    }
                }
            }
            "compact_session" => {
                if !sid.is_empty() {
                    self.compact_chat(sid, cx);
                }
            }
            "start_goal" => self.remote_cmd_start_goal(cmd, sid, cx),
            "stop_goal" => {
                if !sid.is_empty() {
                    self.stop_goal_in_session(sid, cx);
                }
            }
            "resume_goal" => {
                if !sid.is_empty() {
                    self.resume_goal_in_session(sid, cx);
                }
            }
            "clear_goal" => {
                if !sid.is_empty() {
                    self.clear_goal_in_session(sid, cx);
                }
            }
            "set_global_system_prompt" => self.remote_cmd_set_global_system_prompt(cmd, cx),
            "set_provider_system_prompt" => self.remote_cmd_set_provider_system_prompt(cmd, cx),
            "set_chat_system_prompt" => {
                let prompt = non_empty_trimmed(&cmd["prompt"]);
                self.remote_cmd_mutate_session(sid, cx, |sess| {
                    sess.options.system_prompt = prompt;
                });
                if self.store.active_session_id.as_deref() == Some(sid) {
                    self.sync_option_inputs_from_active(cx);
                }
            }
            "export_workspace_zip" => {
                let cwd = if !sid.is_empty() {
                    self.store
                        .data
                        .sessions
                        .iter()
                        .find(|s| s.id == sid)
                        .map(|s| s.cwd.clone())
                        .filter(|p| !p.trim().is_empty())
                } else {
                    None
                }
                .or_else(|| {
                    self.store
                        .active_session()
                        .map(|s| s.cwd.clone())
                        .filter(|p| !p.trim().is_empty())
                })
                .unwrap_or_else(|| self.store.data.settings.default_cwd.clone());
                self.export_workspace_zip_for_cwd(&cwd, cx);
            }
            "dismiss_banner" if !sid.is_empty() && self.store.banners.remove(sid).is_some() => {
                self.store.remote_rev = self.store.remote_rev.wrapping_add(1);
                cx.notify();
            }
            _ => {}
        }
    }

    fn remote_cmd_new_session(&mut self, cmd: &Value, cx: &mut Context<Self>) {
        let cwd = non_empty_trimmed(&cmd["cwd"]);
        let provider = non_empty_trimmed(&cmd["provider"]);
        let chat_mode = non_empty_trimmed(&cmd["chatMode"]);
        self.new_chat(cwd, provider, cx);
        if let Some(mode) = chat_mode
            && let Some(active_id) = self.store.active_session_id.clone()
        {
            self.remote_cmd_mutate_session(&active_id, cx, |sess| {
                sess.options.chat_mode = Some(mode);
            });
        }
    }

    fn remote_cmd_send_message(&mut self, cmd: &Value, sid: &str, cx: &mut Context<Self>) {
        let text = cmd["text"].as_str().unwrap_or_default().trim().to_owned();
        if sid.is_empty() || text.is_empty() {
            return;
        }
        let mode = cmd["mode"].as_str().unwrap_or("direct");
        if mode == "queue" && self.store.is_session_running(sid) {
            self.store
                .queued
                .entry(sid.to_owned())
                .or_default()
                .push(QueuedMessage {
                    id: Uuid::new_v4().to_string(),
                    text,
                    images: Vec::new(),
                    attachments: Vec::new(),
                    files: Vec::new(),
                });
            self.store.remote_rev = self.store.remote_rev.wrapping_add(1);
            cx.notify();
            return;
        }
        if let Some(goal_arg) = text
            .strip_prefix("/goal")
            .filter(|rest| rest.is_empty() || rest.starts_with(char::is_whitespace))
        {
            match parse_goal_slash_args(goal_arg.trim()) {
                GoalCommand::Start {
                    objective,
                    max_iterations,
                    verify_cmd,
                } => {
                    self.start_goal_in_session(
                        sid,
                        &objective,
                        max_iterations,
                        verify_cmd,
                        Vec::new(),
                        cx,
                    );
                }
                GoalCommand::Stop => self.stop_goal_in_session(sid, cx),
                GoalCommand::Resume => self.resume_goal_in_session(sid, cx),
                GoalCommand::Clear => self.clear_goal_in_session(sid, cx),
                GoalCommand::Status | GoalCommand::Usage => {}
            }
            return;
        }
        self.send_to_session(sid, text, Vec::new(), cx);
    }

    fn remote_cmd_unqueue(&mut self, cmd: &Value, sid: &str, cx: &mut Context<Self>) {
        let item_id = cmd["itemId"].as_str().unwrap_or_default();
        if sid.is_empty() || item_id.is_empty() {
            return;
        }
        if let Some(list) = self.store.queued.get_mut(sid) {
            list.retain(|item| item.id != item_id);
            if list.is_empty() {
                self.store.queued.remove(sid);
            }
            self.store.remote_rev = self.store.remote_rev.wrapping_add(1);
            cx.notify();
        }
    }

    fn remote_cmd_send_queued_now(&mut self, cmd: &Value, sid: &str, cx: &mut Context<Self>) {
        let item_id = cmd["itemId"].as_str().unwrap_or_default();
        if sid.is_empty() || item_id.is_empty() {
            return;
        }
        let popped = self.store.queued.get_mut(sid).and_then(|list| {
            let pos = list.iter().position(|item| item.id == item_id)?;
            Some(list.remove(pos))
        });
        if self.store.queued.get(sid).is_some_and(Vec::is_empty) {
            self.store.queued.remove(sid);
        }
        if let Some(item) = popped {
            self.store.remote_rev = self.store.remote_rev.wrapping_add(1);
            self.send_to_session(sid, item.text, Vec::new(), cx);
        }
    }

    fn remote_cmd_set_model(&mut self, cmd: &Value, sid: &str, cx: &mut Context<Self>) {
        if sid.is_empty() {
            return;
        }
        let Some(provider) = non_empty_trimmed(&cmd["provider"]) else {
            return;
        };
        let model_id = cmd["model"].as_str().unwrap_or_default().to_owned();
        let image_gen = non_empty_trimmed(&cmd["imageGen"]);

        self.ensure_session_hydrated_sync(sid);
        let custom = self
            .store
            .data
            .settings
            .custom_models
            .get(&provider)
            .map(Vec::as_slice);
        let info = all_models_for_provider(&provider, &self.store.statuses, custom)
            .into_iter()
            .find(|m| m.id == model_id || (image_gen.is_some() && m.image_engine == image_gen));
        let provider_defaults = self.store.data.settings.provider_defaults.clone();

        if let Some(sess) = self.store.data.sessions.iter_mut().find(|s| s.id == sid) {
            let provider_changed = sess.provider != provider;
            let mut next = select_model_options(
                &sess.provider,
                &sess.options,
                &provider,
                &model_id,
                info.as_ref(),
                &provider_defaults,
            );
            if let Some(engine) = image_gen {
                next.chat_mode = Some("image".to_owned());
                next.image_gen = Some(engine);
                next.model = None;
            }
            sess.provider = provider;
            sess.options = next;
            if provider_changed {
                sess.provider_sessions.clear();
            }
            sess.updated_at = now_ms();
            self.store.mark_session_dirty(sid);
            cx.notify();
        }
    }

    fn remote_cmd_start_goal(&mut self, cmd: &Value, sid: &str, cx: &mut Context<Self>) {
        if sid.is_empty() {
            return;
        }
        let Some(objective) = non_empty_trimmed(&cmd["objective"]) else {
            return;
        };
        let max_iterations = cmd["maxIterations"]
            .as_u64()
            .map(|n| n.min(u32::MAX as u64) as u32);
        let verify_cmd = non_empty_trimmed(&cmd["verifyCmd"]);
        self.start_goal_in_session(sid, &objective, max_iterations, verify_cmd, Vec::new(), cx);
    }

    fn remote_cmd_set_global_system_prompt(&mut self, cmd: &Value, cx: &mut Context<Self>) {
        let next = non_empty_trimmed(&cmd["prompt"]);
        self.store.data.settings.system_prompt = next.clone();
        self.global_system_prompt_input
            .update(cx, |input, cx| input.set_text(next.unwrap_or_default(), cx));
        self.store.mark_settings_dirty();
        self.apply_remote_host_config(cx);
        cx.notify();
    }

    fn remote_cmd_set_provider_system_prompt(&mut self, cmd: &Value, cx: &mut Context<Self>) {
        let Some(provider) = non_empty_trimmed(&cmd["provider"]) else {
            return;
        };
        let next = non_empty_trimmed(&cmd["prompt"]);
        let entry = self
            .store
            .data
            .settings
            .provider_defaults
            .entry(provider.clone())
            .or_insert_with(|| default_options_for_provider(&provider));
        entry.system_prompt = next;
        if self.expanded_settings_provider.as_deref() == Some(provider.as_str()) {
            self.sync_expanded_provider_inputs(cx);
        }
        self.store.mark_settings_dirty();
        self.apply_remote_host_config(cx);
        cx.notify();
    }

    fn remote_cmd_mutate_session(
        &mut self,
        sid: &str,
        cx: &mut Context<Self>,
        patch: impl FnOnce(&mut crate::state::models::ChatSession),
    ) {
        if sid.is_empty() {
            return;
        }
        self.ensure_session_hydrated_sync(sid);
        if let Some(sess) = self.store.data.sessions.iter_mut().find(|s| s.id == sid) {
            patch(sess);
            sess.updated_at = now_ms();
            self.store.mark_session_dirty(sid);
            cx.notify();
        }
    }

    pub fn refresh_remote_host(&mut self, cx: &mut Context<Self>) {
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = backend.call_async("remote:status", &[]).await;
            if let Ok(val) = res
                && let Ok(st) = serde_json::from_value::<RemoteHostStatus>(val)
            {
                let _ = this.update(cx, |app, cx| {
                    app.store.remote_host = st;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn regenerate_remote_code(&mut self, cx: &mut Context<Self>) {
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let _ = backend.call_async("remote:regenerate-code", &[]).await;
            let _ = this.update(cx, |app, cx| app.refresh_remote_host(cx));
        })
        .detach();
    }

    pub fn respond_remote_pair(&mut self, request_id: &str, approve: bool, cx: &mut Context<Self>) {
        let rid = request_id.to_owned();
        let channel = if approve {
            "remote:approve"
        } else {
            "remote:deny"
        };
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = backend.call_async(channel, &[Value::String(rid)]).await;
            let _ = this.update(cx, |app, cx| {
                app.refresh_remote_host(cx);
                match res {
                    Ok(_) => {
                        let msg = if approve {
                            "Gerät gekoppelt."
                        } else {
                            "Kopplung abgelehnt."
                        };
                        app.set_toast_tone(msg, ToastTone::Ok, cx);
                    }
                    Err(err) => app.set_toast_tone(format!("Remote: {err}"), ToastTone::Bad, cx),
                }
            });
        })
        .detach();
    }

    pub fn connect_remote_from_form(&mut self, cx: &mut Context<Self>) {
        let mode = match self.remote_ui.conn_mode {
            RemoteConnMode::Direct => {
                let port_raw = self.remote_port_input.read(cx).text().trim().to_owned();
                let Ok(port) = port_raw.parse::<u16>() else {
                    self.set_toast_tone("Ungültiger Port (1–65535).", ToastTone::Warn, cx);
                    return;
                };
                if port == 0 {
                    self.set_toast_tone("Ungültiger Port (1–65535).", ToastTone::Warn, cx);
                    return;
                }
                RemoteClientMode::Direct {
                    host: self.remote_host_input.read(cx).text().trim().to_owned(),
                    port,
                }
            }
            RemoteConnMode::Relay => RemoteClientMode::Relay {
                url: self
                    .remote_relay_url_input
                    .read(cx)
                    .text()
                    .trim()
                    .to_owned(),
                code: self
                    .remote_relay_code_input
                    .read(cx)
                    .text()
                    .trim()
                    .to_owned(),
            },
        };
        let device_name = self.remote_device_name_input.read(cx).text().to_owned();
        let (code, password) = if self.remote_ui.conn_mode == RemoteConnMode::Relay {
            let pw = self.remote_pair_password_input.read(cx).text().to_owned();
            if !pw.trim().is_empty() {
                self.remote_pair_password_input
                    .update(cx, |i, cx| i.clear(cx));
                (None, Some(pw))
            } else {
                (None, None)
            }
        } else {
            match self.remote_ui.auth_mode {
                RemoteAuthMode::Password => {
                    let pw = self.remote_pair_password_input.read(cx).text().to_owned();
                    if pw.trim().is_empty() {
                        self.set_toast_tone("Bitte Passwort eingeben.", ToastTone::Warn, cx);
                        return;
                    }
                    self.remote_pair_password_input
                        .update(cx, |i, cx| i.clear(cx));
                    (None, Some(pw))
                }
                RemoteAuthMode::Code => {
                    let c = self
                        .remote_pair_code_input
                        .read(cx)
                        .text()
                        .trim()
                        .to_owned();
                    (if c.is_empty() { None } else { Some(c) }, None)
                }
            }
        };

        self.remote_client.connect(
            RemoteConnectRequest {
                profile_id: None,
                mode,
                device_name,
                code,
                password,
                token: None,
            },
            self.remote_tx.clone(),
        );
        cx.notify();
    }

    pub fn connect_saved_remote_host(&mut self, host: &SavedRemoteHost, cx: &mut Context<Self>) {
        self.remote_client.connect(
            RemoteConnectRequest {
                profile_id: Some(host.id.clone()),
                mode: host.mode.clone(),
                device_name: host.device_name.clone(),
                code: None,
                password: None,
                token: host.token.clone(),
            },
            self.remote_tx.clone(),
        );
        cx.notify();
    }

    pub fn disconnect_remote_client(&mut self, cx: &mut Context<Self>) {
        self.remote_client.disconnect();
        self.remote_ui.client_status = RemoteClientStatus::Disconnected;
        self.remote_ui.client_state = None;
        self.remote_ui.client_session_id = None;
        self.remote_ui.clear_popovers();
        self.remote_ui.options_open = false;
        self.remote_ui.rename_session_id = None;
        self.remote_ui.follow_bottom = true;
        self.remote_ui.scrolled_up = false;
        cx.notify();
    }

    pub fn select_remote_session(&mut self, session_id: &str, cx: &mut Context<Self>) {
        self.remote_ui.client_session_id = Some(session_id.to_owned());
        self.remote_ui.rename_session_id = None;
        self.remote_ui.clear_popovers();
        self.remote_ui.follow_bottom = true;
        self.remote_ui.scrolled_up = false;
        self.remote_ui.last_msg_count = 0;
        self.remote_client.send_select_session(session_id);
        self.sync_remote_inputs_from_active(cx);
        cx.notify();
    }

    pub fn sync_remote_inputs_from_active(&mut self, cx: &mut Context<Self>) {
        let active_sess = self.remote_ui.client_state.as_ref().and_then(|st| {
            let sid = self.remote_ui.client_session_id.as_deref()?;
            st["sessions"]
                .as_array()?
                .iter()
                .find(|s| s["id"].as_str() == Some(sid))
                .cloned()
        });
        let Some(sess) = active_sess else {
            return;
        };
        let cwd = sess["cwd"].as_str().unwrap_or_default().to_owned();
        let sys_prompt = sess["systemPrompt"].as_str().unwrap_or_default().to_owned();
        let prov = sess["provider"].as_str().unwrap_or("claude");
        let prov_name = crate::state::catalog::provider_meta(prov).name;
        self.remote_ui
            .cwd_input
            .update(cx, |input, cx| input.set_text(cwd, cx));
        self.remote_ui
            .system_prompt_input
            .update(cx, |input, cx| input.set_text(sys_prompt, cx));
        self.remote_chat_input.update(cx, |input, cx| {
            input.set_placeholder(format!("Nachricht an {prov_name} …"));
            cx.notify();
        });
    }

    pub fn send_remote_new_session(&mut self) {
        self.send_remote_new_session_in(None);
    }

    pub fn send_remote_new_session_in(&mut self, cwd: Option<&str>) {
        let mut cmd = serde_json::Map::new();
        cmd.insert("type".to_owned(), Value::String("new_session".to_owned()));
        if let Some(dir) = cwd.map(str::trim).filter(|s| !s.is_empty()) {
            cmd.insert("cwd".to_owned(), Value::String(dir.to_owned()));
        }
        self.remote_client.send_command(Value::Object(cmd));
    }

    pub fn send_remote_chat_prompt(&mut self, cx: &mut Context<Self>) {
        self.send_remote_chat_prompt_with_mode(false, cx);
    }

    pub fn send_remote_chat_prompt_with_mode(&mut self, force_queue: bool, cx: &mut Context<Self>) {
        let text = self.remote_chat_input.read(cx).text().trim().to_owned();
        let Some(sid) = self.remote_ui.client_session_id.clone() else {
            return;
        };
        if text.is_empty() {
            return;
        }
        self.remote_chat_input.update(cx, |i, cx| i.clear(cx));
        self.remote_ui.composer_has_text = false;
        self.remote_ui.composer_char_count = 0;
        self.remote_ui.follow_bottom = true;
        self.remote_ui.scrolled_up = false;

        if self.remote_ui.goal_mode_armed {
            let verify_raw = self
                .remote_ui
                .goal_verify_input
                .read(cx)
                .text()
                .trim()
                .to_owned();
            let verify_cmd = (!verify_raw.is_empty()).then_some(verify_raw);
            let max_iter = self.remote_ui.goal_max_iterations;
            self.remote_ui.goal_mode_armed = false;
            self.remote_ui.goal_popover_open = false;
            self.send_remote_start_goal(&sid, &text, max_iter, verify_cmd.as_deref());
            cx.notify();
            return;
        }

        let (is_running, supports_direct) = self
            .remote_ui
            .client_state
            .as_ref()
            .and_then(|st| {
                let sess = st["sessions"]
                    .as_array()?
                    .iter()
                    .find(|s| s["id"].as_str() == Some(sid.as_str()))?;
                let running = sess["running"].as_bool().unwrap_or(false);
                let prov = sess["provider"].as_str().unwrap_or("claude");
                let direct = st["providers"]
                    .as_array()
                    .and_then(|arr| arr.iter().find(|p| p["id"].as_str() == Some(prov)))
                    .and_then(|p| p["supportsDirect"].as_bool())
                    .unwrap_or_else(|| crate::state::catalog::provider_meta(prov).supports_direct);
                Some((running, direct))
            })
            .unwrap_or((false, false));

        let send_mode = if is_running && (force_queue || !supports_direct) {
            "queue"
        } else {
            "direct"
        };
        self.remote_client.send_command(json!({
            "type": "send_message",
            "sessionId": sid,
            "text": text,
            "mode": send_mode,
        }));
        cx.notify();
    }

    pub fn send_remote_start_goal(
        &mut self,
        session_id: &str,
        objective: &str,
        max_iterations: u32,
        verify_cmd: Option<&str>,
    ) {
        let mut cmd = serde_json::Map::new();
        cmd.insert("type".to_owned(), Value::String("start_goal".to_owned()));
        cmd.insert("sessionId".to_owned(), Value::String(session_id.to_owned()));
        cmd.insert("objective".to_owned(), Value::String(objective.to_owned()));
        cmd.insert("maxIterations".to_owned(), json!(max_iterations));
        if let Some(verify) = verify_cmd.map(str::trim).filter(|s| !s.is_empty()) {
            cmd.insert("verifyCmd".to_owned(), Value::String(verify.to_owned()));
        }
        self.remote_client.send_command(Value::Object(cmd));
    }

    pub fn start_remote_rename(
        &mut self,
        session_id: &str,
        current_title: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.remote_ui.rename_session_id = Some(session_id.to_owned());
        let title_owned = current_title.to_owned();
        self.remote_ui.rename_input.update(cx, |input, cx| {
            input.set_text(title_owned, cx);
            input.select_all(cx);
        });
        let focus = self.remote_ui.rename_input.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        cx.notify();
    }

    pub fn commit_remote_rename(
        &mut self,
        title: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(sid) = self.remote_ui.rename_session_id.take() else {
            return;
        };
        let trimmed = title.trim();
        if !trimmed.is_empty() {
            self.remote_client.send_command(json!({
                "type": "rename_session",
                "sessionId": sid,
                "title": trimmed,
            }));
        }
        self.focus_composer(window, cx);
        cx.notify();
    }

    pub fn cancel_remote_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.remote_ui.rename_session_id.take().is_none() {
            return;
        }
        self.focus_composer(window, cx);
        cx.notify();
    }

    pub fn toggle_remote_group_collapse(&mut self, key: &str, cx: &mut Context<Self>) {
        if !self.remote_ui.collapsed_groups.remove(key) {
            self.remote_ui.collapsed_groups.insert(key.to_owned());
        }
        cx.notify();
    }

    pub fn toggle_remote_model_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let next = !self.remote_ui.model_picker_open;
        self.clear_composer_popover_flags();
        if !next {
            self.focus_composer(window, cx);
            cx.notify();
            return;
        }
        let active_provider = self
            .remote_ui
            .client_state
            .as_ref()
            .and_then(|st| {
                let sid = self.remote_ui.client_session_id.as_deref()?;
                st["sessions"]
                    .as_array()?
                    .iter()
                    .find(|s| s["id"].as_str() == Some(sid))?["provider"]
                    .as_str()
                    .map(ToOwned::to_owned)
            })
            .unwrap_or_else(|| "claude".to_owned());
        self.remote_ui.model_picker_provider = active_provider;
        self.remote_ui
            .model_picker_search
            .update(cx, |input, cx| input.clear(cx));
        self.remote_ui.model_picker_open = true;
        let focus = self.remote_ui.model_picker_search.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        cx.notify();
    }

    pub fn toggle_remote_options(&mut self, cx: &mut Context<Self>) {
        self.clear_composer_popover_flags();
        self.remote_ui.options_open = !self.remote_ui.options_open;
        if self.remote_ui.options_open {
            self.sync_remote_inputs_from_active(cx);
        }
        cx.notify();
    }

    pub fn open_remote_cwd_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.clear_composer_popover_flags();
        self.remote_ui.options_open = true;
        self.sync_remote_inputs_from_active(cx);
        let focus = self.remote_ui.cwd_input.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        cx.notify();
    }

    pub fn send_remote_stop(&mut self, session_id: &str) {
        self.remote_client.send_command(json!({
            "type": "cancel_run",
            "sessionId": session_id,
        }));
    }

    pub fn send_remote_pin(&mut self, session_id: &str, next_pinned: bool) {
        self.remote_client.send_command(json!({
            "type": "pin_session",
            "sessionId": session_id,
            "pinned": next_pinned,
        }));
    }

    pub fn send_remote_delete(&mut self, session_id: &str) {
        self.remote_client.send_command(json!({
            "type": "delete_session",
            "sessionId": session_id,
        }));
        if self.remote_ui.client_session_id.as_deref() == Some(session_id) {
            self.remote_ui.client_session_id = None;
        }
    }

    pub fn send_remote_duplicate(&mut self, session_id: &str) {
        self.remote_client.send_command(json!({
            "type": "duplicate_session",
            "sessionId": session_id,
        }));
    }

    pub fn send_remote_compact(&mut self, session_id: &str) {
        self.remote_client.send_command(json!({
            "type": "compact_session",
            "sessionId": session_id,
        }));
    }

    pub fn send_remote_goal_action(&mut self, session_id: &str, action: &str) {
        self.remote_client.send_command(json!({
            "type": action,
            "sessionId": session_id,
        }));
    }

    pub fn send_remote_unqueue(&mut self, session_id: &str, item_id: &str) {
        self.remote_client.send_command(json!({
            "type": "unqueue",
            "sessionId": session_id,
            "itemId": item_id,
        }));
    }

    pub fn send_remote_send_queued_now(&mut self, session_id: &str, item_id: &str) {
        self.remote_client.send_command(json!({
            "type": "send_queued_now",
            "sessionId": session_id,
            "itemId": item_id,
        }));
    }

    pub fn send_remote_export_zip(&mut self, session_id: &str) {
        self.remote_client.send_command(json!({
            "type": "export_workspace_zip",
            "sessionId": session_id,
        }));
    }

    pub fn save_remote_password(&mut self, cx: &mut Context<Self>) {
        let pw = self.host_password_input.read(cx).text().to_owned();
        self.set_remote_host_password(Some(pw), cx);
    }

    pub fn apply_remote_host_config(&mut self, cx: &mut Context<Self>) {
        let settings = self.store.data.settings.clone();
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = match serde_json::to_value(&settings).map_err(|e| e.to_string()) {
                Ok(val) => backend
                    .call_async("store:adopt", &[json!({ "settings": val })])
                    .await
                    .map(|_| ()),
                Err(err) => Err(err),
            };
            let _ = this.update(cx, |app, cx| {
                app.refresh_remote_host(cx);
                if let Err(err) = res {
                    app.set_toast_tone(format!("Remote-Konfiguration: {err}"), ToastTone::Bad, cx);
                }
            });
        })
        .detach();
    }

    pub fn save_remote_network_settings(&mut self, cx: &mut Context<Self>) {
        let port_raw = self.host_port_input.read(cx).text().trim().to_owned();
        let Ok(port) = port_raw.parse::<u16>() else {
            self.set_toast_tone("Ungültiger Host-Port (1024–65535).", ToastTone::Warn, cx);
            return;
        };
        if port < 1024 {
            self.set_toast_tone("Ungültiger Host-Port (1024–65535).", ToastTone::Warn, cx);
            return;
        }
        let relay_url = self.host_relay_url_input.read(cx).text().trim().to_owned();
        let relay_code = self.host_relay_code_input.read(cx).text().trim().to_owned();
        self.store.data.settings.remote.port = Some(port);
        self.store.data.settings.remote.relay_url = if relay_url.is_empty() {
            None
        } else {
            Some(relay_url)
        };
        self.store.data.settings.remote.relay_code = if relay_code.is_empty() {
            None
        } else {
            Some(relay_code)
        };
        self.store.mark_settings_dirty();
        self.apply_remote_host_config(cx);
        self.set_toast_tone("Remote-Netzwerk aktualisiert.", ToastTone::Ok, cx);
    }

    pub fn set_remote_host_password(&mut self, pw: Option<String>, cx: &mut Context<Self>) {
        if let Some(ref p) = pw
            && p.len() < 4
        {
            self.set_toast_tone(
                "Passwort muss mindestens 4 Zeichen haben.",
                ToastTone::Warn,
                cx,
            );
            return;
        }
        self.host_password_input.update(cx, |i, cx| i.clear(cx));
        let arg = pw.map_or(Value::Null, Value::String);
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = backend.call_async("remote:set-password", &[arg]).await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(val) => {
                    if let Some(hash) = val.get("passwordHash") {
                        app.store.data.settings.remote.password_hash =
                            hash.as_str().map(ToOwned::to_owned);
                        app.store.mark_settings_dirty();
                    }
                    app.refresh_remote_host(cx);
                    app.set_toast_tone("Host-Passwort aktualisiert.", ToastTone::Ok, cx);
                }
                Err(err) => {
                    app.set_toast_tone(format!("Passwort-Fehler: {err}"), ToastTone::Bad, cx);
                }
            });
        })
        .detach();
    }

    pub fn edit_saved_remote_host(&mut self, host: &SavedRemoteHost, cx: &mut Context<Self>) {
        match &host.mode {
            RemoteClientMode::Direct { host: h, port } => {
                self.remote_ui.conn_mode = RemoteConnMode::Direct;
                let h_owned = h.clone();
                let port_str = port.to_string();
                self.remote_host_input
                    .update(cx, |i, cx| i.set_text(h_owned, cx));
                self.remote_port_input
                    .update(cx, |i, cx| i.set_text(port_str, cx));
            }
            RemoteClientMode::Relay { url, code } => {
                self.remote_ui.conn_mode = RemoteConnMode::Relay;
                let u_owned = url.clone();
                let c_owned = code.clone();
                self.remote_relay_url_input
                    .update(cx, |i, cx| i.set_text(u_owned, cx));
                self.remote_relay_code_input
                    .update(cx, |i, cx| i.set_text(c_owned, cx));
            }
        }
        let dev_name = host.device_name.clone();
        self.remote_device_name_input
            .update(cx, |i, cx| i.set_text(dev_name, cx));
        self.set_toast_tone("Host-Daten in Formular geladen.", ToastTone::Info, cx);
        cx.notify();
    }

    pub fn toggle_remote_pair_password_visibility(&mut self, cx: &mut Context<Self>) {
        self.provider_ui.remote_password_visible = !self.provider_ui.remote_password_visible;
        let masked = !self.provider_ui.remote_password_visible;
        self.remote_pair_password_input.update(cx, |i, cx| {
            i.set_password(masked);
            cx.notify();
        });
        cx.notify();
    }

    pub fn send_remote_set_model(&mut self, session_id: &str, provider: &str, model: &str) {
        self.send_remote_set_model_full(session_id, provider, model, None);
    }

    pub fn send_remote_set_model_full(
        &mut self,
        session_id: &str,
        provider: &str,
        model: &str,
        image_gen: Option<&str>,
    ) {
        let mut cmd = serde_json::Map::new();
        cmd.insert("type".to_owned(), Value::String("set_model".to_owned()));
        cmd.insert("sessionId".to_owned(), Value::String(session_id.to_owned()));
        cmd.insert("provider".to_owned(), Value::String(provider.to_owned()));
        cmd.insert("model".to_owned(), Value::String(model.to_owned()));
        if let Some(eng) = image_gen.map(str::trim).filter(|s| !s.is_empty()) {
            cmd.insert("imageGen".to_owned(), Value::String(eng.to_owned()));
        }
        self.remote_client.send_command(Value::Object(cmd));
    }

    pub fn send_remote_set_chat_system_prompt(
        &mut self,
        session_id: &str,
        prompt: &str,
        cx: &mut Context<Self>,
    ) {
        let trimmed = prompt.trim();
        self.remote_client.send_command(json!({
            "type": "set_chat_system_prompt",
            "sessionId": session_id,
            "prompt": if trimmed.is_empty() { Value::Null } else { Value::String(trimmed.to_owned()) },
        }));
        self.set_toast_tone("System-Prompt auf Host aktualisiert.", ToastTone::Ok, cx);
    }

    pub fn send_remote_set_effort(&mut self, session_id: &str, effort: &str) {
        self.remote_client.send_command(json!({
            "type": "set_effort",
            "sessionId": session_id,
            "effort": effort,
        }));
    }

    pub fn send_remote_set_speed(&mut self, session_id: &str, speed: &str) {
        self.remote_client.send_command(json!({
            "type": "set_speed",
            "sessionId": session_id,
            "speed": speed,
        }));
    }

    pub fn send_remote_set_ultracode(&mut self, session_id: &str, enabled: bool) {
        self.remote_client.send_command(json!({
            "type": "set_ultracode",
            "sessionId": session_id,
            "ultracode": enabled,
        }));
    }

    pub fn send_remote_set_chat_mode(&mut self, session_id: &str, chat_mode: &str) {
        self.remote_client.send_command(json!({
            "type": "set_chat_mode",
            "sessionId": session_id,
            "chatMode": chat_mode,
        }));
    }

    pub fn send_remote_set_permission_mode(&mut self, session_id: &str, mode: &str) {
        self.remote_client.send_command(json!({
            "type": "set_permission_mode",
            "sessionId": session_id,
            "mode": mode,
        }));
    }

    pub fn send_remote_set_cwd(&mut self, session_id: &str, cwd: &str, cx: &mut Context<Self>) {
        let trimmed = cwd.trim();
        if trimmed.is_empty() {
            return;
        }
        self.remote_client.send_command(json!({
            "type": "set_cwd",
            "sessionId": session_id,
            "cwd": trimmed,
        }));
        self.set_toast_tone("Arbeitsordner auf Host aktualisiert.", ToastTone::Ok, cx);
    }

    pub fn send_remote_dismiss_banner(&mut self, session_id: &str) {
        self.remote_client.send_command(json!({
            "type": "dismiss_banner",
            "sessionId": session_id,
        }));
    }

    pub fn revoke_remote_device(&mut self, dev_id: &str, cx: &mut Context<Self>) {
        let id_owned = dev_id.to_owned();
        self.store
            .data
            .settings
            .remote
            .trusted_devices
            .retain(|d| d.id != id_owned);
        self.store.mark_settings_dirty();
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = backend
                .call_async("remote:revoke", &[Value::String(id_owned)])
                .await;
            let _ = this.update(cx, |app, cx| {
                app.refresh_remote_host(cx);
                match res {
                    Ok(_) => app.set_toast_tone("Gerätezugriff widerrufen.", ToastTone::Info, cx),
                    Err(err) => app.set_toast_tone(format!("Widerruf: {err}"), ToastTone::Bad, cx),
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_direct_and_wrapped_remote_commands() {
        let direct = json!({ "type": "send_message", "sessionId": "s1", "text": "Hi" });
        let (cmd, kind) = extract_remote_command(&direct);
        assert_eq!(kind, "send_message");
        assert_eq!(cmd["sessionId"], "s1");

        let wrapped = json!({ "command": { "type": "start_goal", "sessionId": "s2" } });
        let (cmd2, kind2) = extract_remote_command(&wrapped);
        assert_eq!(kind2, "start_goal");
        assert_eq!(cmd2["sessionId"], "s2");

        let legacy = json!({ "command": { "kind": "pin", "sessionId": "s3" } });
        let (cmd3, kind3) = extract_remote_command(&legacy);
        assert_eq!(kind3, "pin");
        assert_eq!(cmd3["sessionId"], "s3");
    }
}
