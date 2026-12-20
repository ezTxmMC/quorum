use super::QuorumApp;
use crate::state::{
    catalog::{
        all_models_for_provider, canonical_model, default_visible_model, image_engines,
        model_display_label, provider_meta, select_model_options,
    },
    context::{
        COMPACT_BUDGET, COMPACT_KEEP_CHARS, DEFAULT_AUTO_COMPACT_TOKENS, compaction_prompt,
        compaction_summary, effective_chat_mode, effective_fallbacks, estimate_tokens,
        is_text_only_provider, plan_compaction, switch_chat_mode,
    },
    models::{Block, ChatLimit, CompactionInfo, FallbackModel, Message, ProviderOptions},
    store::{ChatBanner, CompactUndoState, Route, SendRequestOptions, ToastTone, now_ms},
    usage::{SessionUsageQuery, fmt_compact_tokens, format_meter_label, resolve_session_usage},
};
use gpui::Context;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};
use uuid::Uuid;

#[derive(Clone, Debug)]
pub struct CompactionJob {
    pub session_id: String,
    pub manual: bool,
    pub head_len: usize,
    pub tail_ids: Vec<String>,
    pub head_tokens: u64,
    pub text: String,
    pub error: Option<String>,
    pub saved_messages: Vec<Message>,
    pub saved_provider_sessions: HashMap<String, String>,
}

pub enum LimitCheckOutcome {
    Ok,
    SwitchedFallback,
    Blocked,
}

impl QuorumApp {
    pub fn switch_chat_mode_active(&mut self, next_mode: &str, cx: &mut Context<Self>) {
        let Some(sid) = self.store.active_session_id.clone() else {
            return;
        };
        if self.store.is_session_running(&sid) {
            self.set_toast_tone(
                "Modus kann während einer laufenden Antwort nicht gewechselt werden.",
                ToastTone::Warn,
                cx,
            );
            return;
        }
        self.ensure_session_hydrated_sync(&sid);
        let engines = image_engines(&self.store.statuses);
        let changed = self
            .store
            .active_session_mut()
            .is_some_and(|sess| switch_chat_mode(sess, next_mode, &engines));
        self.chat_mode_popover_open = false;
        if changed {
            if let Some(sess) = self.store.active_session_mut() {
                sess.updated_at = now_ms();
            }
            self.store.remember_choice(&sid);
            self.store.mark_session_dirty(&sid);
            self.sync_option_inputs_from_active(cx);
        }
        cx.notify();
    }

    pub fn open_threed_project_from_chat(&mut self, project_id: &str, cx: &mut Context<Self>) {
        if project_id.trim().is_empty() {
            return;
        }
        self.store.active_threed_id = Some(project_id.to_owned());
        self.navigate(Route::ThreeD, cx);
        self.load_threed_project(project_id, cx);
    }

    pub fn compact_chat_with_focus(
        &mut self,
        sid: &str,
        focus: Option<&str>,
        manual: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        self.ensure_session_hydrated_sync(sid);
        if self.store.compacting.contains(sid) {
            return false;
        }
        let Some(session) = self
            .store
            .data
            .sessions
            .iter()
            .find(|s| s.id == sid)
            .cloned()
        else {
            return false;
        };
        let plan = plan_compaction(&session.messages, COMPACT_KEEP_CHARS);
        if plan.head.is_empty() {
            if manual {
                self.set_toast_tone("Verlauf bereits kompakt.", ToastTone::Info, cx);
            }
            return false;
        }
        let en = self.lang == crate::i18n::Lang::En;
        let prompt = compaction_prompt(&plan.head, en, COMPACT_BUDGET, focus);
        let head_tokens = estimate_tokens(&plan.head);
        let run_id = format!("compact-{}", Uuid::new_v4());
        let tail_ids: Vec<String> = plan.tail.iter().map(|m| m.id.clone()).collect();

        let job = CompactionJob {
            session_id: sid.to_owned(),
            manual,
            head_len: plan.head.len(),
            tail_ids,
            head_tokens,
            text: String::new(),
            error: None,
            saved_messages: session.messages.clone(),
            saved_provider_sessions: session.provider_sessions.clone(),
        };
        self.compaction_collectors.insert(run_id.clone(), job);
        self.store.compacting.insert(sid.to_owned());
        self.store.remote_rev = self.store.remote_rev.wrapping_add(1);

        let mut compact_opts = ProviderOptions {
            model: session.options.model.clone(),
            chat_mode: Some("text".to_owned()),
            ephemeral: Some(true),
            ..Default::default()
        };
        compact_opts.extra.insert("maxTurns".to_owned(), json!(1));
        let req = json!({
            "runId": run_id,
            "provider": session.provider,
            "cwd": session.cwd,
            "prompt": prompt,
            "options": compact_opts,
        });
        let run_id_err = run_id.clone();
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = backend.call_async("hub:run", &[req]).await;
            if let Err(err) = res {
                let _ = this.update(cx, |app, cx| {
                    app.finish_compaction_run(&run_id_err, Some(err), cx);
                });
            }
        })
        .detach();
        cx.notify();
        true
    }

    pub(super) fn handle_compaction_event(
        &mut self,
        run_id: &str,
        event: &Value,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(job) = self.compaction_collectors.get_mut(run_id) else {
            return false;
        };
        match event["type"].as_str().unwrap_or_default() {
            "text_delta" => {
                if let Some(delta) = event["text"].as_str() {
                    job.text.push_str(delta);
                }
            }
            "text_full" => {
                if let Some(full) = event["text"].as_str() {
                    job.text = full.to_owned();
                }
            }
            "error" => {
                if let Some(msg) = event["message"].as_str() {
                    job.error = Some(msg.to_owned());
                }
            }
            "done" => {
                let err = event["error"]
                    .as_str()
                    .map(ToOwned::to_owned)
                    .or_else(|| job.error.clone());
                self.finish_compaction_run(run_id, err, cx);
            }
            _ => {}
        }
        true
    }

    fn finish_compaction_run(
        &mut self,
        run_id: &str,
        error: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let Some(job) = self.compaction_collectors.remove(run_id) else {
            return;
        };
        let sid = job.session_id.clone();
        self.store.compacting.remove(&sid);
        self.store.remote_rev = self.store.remote_rev.wrapping_add(1);

        let raw_summary = job.text.trim();
        if !raw_summary.is_empty() {
            let en = self.lang == crate::i18n::Lang::En;
            let head_slice = &job.saved_messages[..job.head_len.min(job.saved_messages.len())];
            let summary_text = compaction_summary(raw_summary, head_slice, en);
            self.ensure_session_hydrated_sync(&sid);
            let summary_tokens = estimate_tokens(&[Message {
                id: String::new(),
                role: "system".to_owned(),
                blocks: vec![Block::Text {
                    text: summary_text.clone(),
                }],
                ..Default::default()
            }]);
            let saved_tokens = job.head_tokens.saturating_sub(summary_tokens);
            let summary_id = Uuid::new_v4().to_string();
            let summary_msg = Message {
                id: summary_id.clone(),
                role: "system".to_owned(),
                provider: None,
                model: None,
                blocks: vec![Block::Text { text: summary_text }],
                created_at: now_ms(),
                compaction: Some(CompactionInfo {
                    messages: job.head_len as u64,
                    tokens_before: job.head_tokens,
                    tokens_after: summary_tokens,
                    auto: Some(!job.manual),
                }),
                ..Default::default()
            };

            let old_ids: HashSet<&str> = job.saved_messages.iter().map(|m| m.id.as_str()).collect();
            let tail_set: HashSet<&str> = job.tail_ids.iter().map(String::as_str).collect();
            if let Some(sess) = self.store.data.sessions.iter_mut().find(|s| s.id == sid) {
                let mut next_msgs = vec![summary_msg];
                // Keep planned tail messages plus any messages appended while compacting.
                for m in &sess.messages {
                    if tail_set.contains(m.id.as_str()) || !old_ids.contains(m.id.as_str()) {
                        next_msgs.push(m.clone());
                    }
                }
                let kept = next_msgs.len().saturating_sub(1);
                sess.messages = next_msgs;
                sess.provider_sessions.clear();
                sess.updated_at = now_ms();
                self.store.compact_undo.insert(
                    sid.clone(),
                    CompactUndoState {
                        messages: job.saved_messages,
                        provider_sessions: job.saved_provider_sessions,
                        summary_id,
                        kept,
                    },
                );
                let banner_text = if saved_tokens > 0 {
                    format!(
                        "Verlauf kompaktiert · {} Nachrichten zusammengefasst (−{} Token)",
                        job.head_len,
                        fmt_compact_tokens(saved_tokens)
                    )
                } else {
                    format!(
                        "Verlauf kompaktiert · {} Nachrichten zusammengefasst",
                        job.head_len
                    )
                };
                self.store.set_banner(
                    &sid,
                    Some(ChatBanner {
                        kind: "info".to_owned(),
                        text: banner_text,
                        undo_compact: true,
                    }),
                );
                if job.manual {
                    self.set_undo_toast_action(
                        "Verlauf kompaktiert.",
                        "Rückgängig",
                        crate::state::store::ToastUndoAction::CompactChat(sid.clone()),
                        cx,
                    );
                }
                self.store.mark_session_dirty(&sid);
            }
        } else if job.manual {
            // Fall back to deterministic backend compaction if LLM summary failed/empty.
            if let Some(err) = error {
                self.store.set_banner(
                    &sid,
                    Some(ChatBanner {
                        kind: "warn".to_owned(),
                        text: format!(
                            "LLM-Kompaktierung fehlgeschlagen ({err}) — nutze lokale Kompaktierung."
                        ),
                        undo_compact: false,
                    }),
                );
            }
            self.compact_chat_deterministic(&sid, cx);
        }

        if let Some(pending) = self.pending_auto_compact_sends.remove(&sid) {
            self.dispatch_prepared_send(&sid, pending, cx);
        } else {
            let _ = self.drain_next_queued(&sid, cx);
        }
        cx.notify();
    }

    pub fn undo_compact(&mut self, sid: &str, cx: &mut Context<Self>) {
        let Some(undo) = self.store.compact_undo.remove(sid) else {
            return;
        };
        self.ensure_session_hydrated_sync(sid);
        if let Some(sess) = self.store.data.sessions.iter_mut().find(|s| s.id == sid) {
            let mut restored = undo.messages;
            // Preserve messages added AFTER compaction finished.
            let summary_pos = sess
                .messages
                .iter()
                .position(|m| m.id == undo.summary_id)
                .unwrap_or(0);
            let after_start = (summary_pos + 1 + undo.kept).min(sess.messages.len());
            if after_start < sess.messages.len() {
                restored.extend(sess.messages[after_start..].iter().cloned());
            }
            sess.messages = restored;
            sess.provider_sessions = undo.provider_sessions;
            sess.updated_at = now_ms();
            self.store.set_banner(sid, None);
            self.store.mark_session_dirty(sid);
            self.set_toast_tone("Kompaktierung rückgängig gemacht.", ToastTone::Ok, cx);
        }
        cx.notify();
    }

    pub(super) fn maybe_auto_compact_before_send(
        &mut self,
        sid: &str,
        pending: SendRequestOptions,
        cx: &mut Context<Self>,
    ) -> Result<(), Box<SendRequestOptions>> {
        let auto_enabled = self
            .store
            .data
            .settings
            .compaction
            .as_ref()
            .and_then(|c| c.auto)
            .unwrap_or(true);
        if !auto_enabled {
            return Err(Box::new(pending));
        }
        let threshold = self
            .store
            .data
            .settings
            .compaction
            .as_ref()
            .and_then(|c| c.threshold_tokens)
            .unwrap_or(DEFAULT_AUTO_COMPACT_TOKENS);
        let should_compact = self
            .store
            .data
            .sessions
            .iter()
            .find(|s| s.id == sid)
            .is_some_and(|s| {
                is_text_only_provider(&s.provider)
                    && !matches!(effective_chat_mode(&s.options), "image" | "model")
                    && estimate_tokens(&s.messages) > threshold
                    && !plan_compaction(&s.messages, COMPACT_KEEP_CHARS)
                        .head
                        .is_empty()
            });
        if !should_compact {
            return Err(Box::new(pending));
        }
        self.pending_auto_compact_sends
            .insert(sid.to_owned(), pending);
        if self.compact_chat_with_focus(sid, None, false, cx) {
            return Ok(());
        }
        match self.pending_auto_compact_sends.remove(sid) {
            Some(p) => Err(Box::new(p)),
            None => Ok(()),
        }
    }

    pub fn switch_to_fallback(
        &mut self,
        sid: &str,
        reason: &str,
        retry_last_user: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        self.ensure_session_hydrated_sync(sid);
        let Some(sess_snap) = self
            .store
            .data
            .sessions
            .iter()
            .find(|s| s.id == sid)
            .cloned()
        else {
            return false;
        };
        let fallbacks = effective_fallbacks(&sess_snap, &self.store.data.settings);
        if fallbacks.is_empty() {
            return false;
        }
        let cur_prov = sess_snap.provider.as_str();
        let cur_model = sess_snap
            .options
            .model
            .as_deref()
            .map(|m| canonical_model(cur_prov, m));

        let next_fb = fallbacks.into_iter().find(|fb| {
            let installed = self
                .store
                .statuses
                .get(&fb.provider)
                .is_none_or(|st| st.installed);
            if !installed {
                return false;
            }
            let fb_canon = (!fb.model.is_empty()).then(|| canonical_model(&fb.provider, &fb.model));
            fb.provider != cur_prov || fb_canon != cur_model
        });
        let Some(fb) = next_fb else {
            return false;
        };

        let target_model = fb.model.clone();
        let custom = self
            .store
            .data
            .settings
            .custom_models
            .get(&fb.provider)
            .map(Vec::as_slice);
        let info = all_models_for_provider(&fb.provider, &self.store.statuses, custom)
            .into_iter()
            .find(|m| m.id == canonical_model(&fb.provider, &target_model));
        let defaults = self.store.data.settings.provider_defaults.clone();
        let fb_label = if !target_model.is_empty() {
            format!("{} · {target_model}", provider_meta(&fb.provider).name)
        } else {
            provider_meta(&fb.provider).name.to_owned()
        };

        let mut retry_payload: Option<(String, Vec<String>)> = None;
        if let Some(sess) = self.store.data.sessions.iter_mut().find(|s| s.id == sid) {
            let next_opts = select_model_options(
                &sess.provider,
                &sess.options,
                &fb.provider,
                &target_model,
                info.as_ref(),
                &defaults,
            );
            sess.provider = fb.provider.clone();
            sess.options = next_opts;
            sess.updated_at = now_ms();

            if retry_last_user {
                // Remove trailing failed assistant message and replay the last user turn.
                if sess
                    .messages
                    .last()
                    .is_some_and(|m| m.role == "assistant" && m.error.is_some())
                {
                    sess.messages.pop();
                }
                if let Some(last_user) = sess.messages.last().filter(|m| m.role == "user").cloned()
                {
                    sess.messages.pop();
                    let prompt = crate::state::context::message_plain_text(&last_user);
                    let mut paths = last_user.images.clone();
                    for f in &last_user.files {
                        if let Some(ref p) = f.path {
                            paths.push(p.clone());
                        }
                    }
                    if !prompt.is_empty() || !paths.is_empty() {
                        retry_payload = Some((prompt, paths));
                    }
                }
            }
            self.store.mark_session_dirty(sid);
        }

        self.store.set_banner(
            sid,
            Some(ChatBanner {
                kind: "warn".to_owned(),
                text: format!("{reason} → Gewechselt zu Fallback {fb_label}."),
                undo_compact: false,
            }),
        );
        if self.store.active_session_id.as_deref() == Some(sid) {
            self.sync_option_inputs_from_active(cx);
        }
        if let Some((prompt, paths)) = retry_payload {
            self.send_to_session(sid, prompt, paths, cx);
        }
        cx.notify();
        true
    }

    pub fn check_chat_limit(&mut self, sid: &str, cx: &mut Context<Self>) -> LimitCheckOutcome {
        let Some((provider, options, limit)) = self
            .store
            .data
            .sessions
            .iter()
            .find(|s| s.id == sid)
            .and_then(|s| {
                s.limit
                    .clone()
                    .map(|l| (s.provider.clone(), s.options.clone(), l))
            })
        else {
            return LimitCheckOutcome::Ok;
        };
        if !self.store.is_provider_enabled(&provider) {
            return LimitCheckOutcome::Ok;
        }
        let custom = self
            .store
            .data
            .settings
            .custom_models
            .get(&provider)
            .map(Vec::as_slice);
        let all_models = all_models_for_provider(&provider, &self.store.statuses, custom);
        let resolved_model_id = options
            .model
            .as_deref()
            .map(|id| canonical_model(&provider, id))
            .or_else(|| {
                default_visible_model(
                    &provider,
                    &self.store.statuses,
                    custom,
                    &self.store.data.settings.hidden_models,
                    self.store.data.settings.show_older_models.unwrap_or(false),
                )
            });
        let resolved_model_label = resolved_model_id.as_deref().map(|mid| {
            all_models
                .iter()
                .find(|m| m.id == mid)
                .map_or_else(|| mid.to_owned(), model_display_label)
        });
        let chat_mode = effective_chat_mode(&options);
        let cli = self.store.cli_usage.get(&provider);
        let codex = self
            .store
            .usage_report
            .as_ref()
            .and_then(|r| r.codex_limits.as_ref());
        let selection = resolve_session_usage(&SessionUsageQuery {
            provider: &provider,
            model_id: resolved_model_id.as_deref(),
            model_label: resolved_model_label.as_deref(),
            effort: options.effort.as_deref(),
            chat_mode,
            image_engine: options.image_gen.as_deref(),
            limit: Some(&limit),
            cli,
            codex,
            now_millis: now_ms(),
        });
        let Some(used) = selection.active_used else {
            return LimitCheckOutcome::Ok;
        };
        if used < limit.percent {
            return LimitCheckOutcome::Ok;
        }

        let used_pct = used.round() as u32;
        let lim_pct = limit.percent.round() as u32;
        let en = self.lang == crate::i18n::Lang::En;
        let scope = selection.primary_label.as_deref().map_or_else(
            || provider_meta(&provider).name.to_owned(),
            |lbl| {
                format!(
                    "{} · {}",
                    provider_meta(&provider).name,
                    format_meter_label(&provider, lbl, en)
                )
            },
        );
        let reason = format!("Kontingent-Limit erreicht ({used_pct}% ≥ {lim_pct}% · {scope})");
        if limit.action == "fallback" && self.switch_to_fallback(sid, &reason, false, cx) {
            return LimitCheckOutcome::SwitchedFallback;
        }
        self.store.set_banner(
            sid,
            Some(ChatBanner {
                kind: "warn".to_owned(),
                text: format!("{reason} — Chat pausiert."),
                undo_compact: false,
            }),
        );
        cx.notify();
        LimitCheckOutcome::Blocked
    }

    pub fn check_active_chat_limit(&mut self, cx: &mut Context<Self>) {
        let Some(sid) = self.store.active_session_id.clone() else {
            return;
        };
        if self.store.is_session_running(&sid) {
            return;
        }
        let _ = self.check_chat_limit(&sid, cx);
    }

    pub fn open_fallback_dialog(&mut self, global: bool, cx: &mut Context<Self>) {
        self.clear_composer_popover_flags();
        self.fallback_scope_global = global;
        self.fallback_dialog_open = true;
        self.fallback_picker_search.update(cx, |i, cx| i.clear(cx));
        cx.notify();
    }

    pub fn add_fallback_entry(
        &mut self,
        global: bool,
        provider: String,
        model: String,
        cx: &mut Context<Self>,
    ) {
        let entry = FallbackModel { provider, model };
        if global {
            if !self.store.data.settings.fallbacks.contains(&entry) {
                self.store.data.settings.fallbacks.push(entry);
                self.store.mark_settings_dirty();
            }
        } else if let Some(sid) = self.store.active_session_id.clone() {
            self.ensure_session_hydrated_sync(&sid);
            let inherited = self.store.data.settings.fallbacks.clone();
            if let Some(sess) = self.store.data.sessions.iter_mut().find(|s| s.id == sid) {
                let list = sess.fallbacks.get_or_insert(inherited);
                if !list.contains(&entry) {
                    list.push(entry);
                }
                sess.updated_at = now_ms();
                self.store.mark_session_dirty(&sid);
            }
        }
        cx.notify();
    }

    pub fn remove_fallback_entry(&mut self, global: bool, idx: usize, cx: &mut Context<Self>) {
        if global {
            if idx < self.store.data.settings.fallbacks.len() {
                self.store.data.settings.fallbacks.remove(idx);
                self.store.mark_settings_dirty();
            }
        } else if let Some(sid) = self.store.active_session_id.clone() {
            self.ensure_session_hydrated_sync(&sid);
            let inherited = self.store.data.settings.fallbacks.clone();
            if let Some(sess) = self.store.data.sessions.iter_mut().find(|s| s.id == sid) {
                let list = sess.fallbacks.get_or_insert(inherited);
                if idx < list.len() {
                    list.remove(idx);
                }
                sess.updated_at = now_ms();
                self.store.mark_session_dirty(&sid);
            }
        }
        cx.notify();
    }

    pub fn move_fallback_entry(
        &mut self,
        global: bool,
        idx: usize,
        delta: isize,
        cx: &mut Context<Self>,
    ) {
        if global {
            let len = self.store.data.settings.fallbacks.len();
            let target = idx.saturating_add_signed(delta);
            if idx < len && target < len {
                self.store.data.settings.fallbacks.swap(idx, target);
                self.store.mark_settings_dirty();
            }
        } else if let Some(sid) = self.store.active_session_id.clone() {
            self.ensure_session_hydrated_sync(&sid);
            let inherited = self.store.data.settings.fallbacks.clone();
            if let Some(sess) = self.store.data.sessions.iter_mut().find(|s| s.id == sid) {
                let list = sess.fallbacks.get_or_insert(inherited);
                let len = list.len();
                let target = idx.saturating_add_signed(delta);
                if idx < len && target < len {
                    list.swap(idx, target);
                    sess.updated_at = now_ms();
                    self.store.mark_session_dirty(&sid);
                }
            }
        }
        cx.notify();
    }

    pub fn reset_chat_fallbacks_to_global(&mut self, cx: &mut Context<Self>) {
        let Some(sid) = self.store.active_session_id.clone() else {
            return;
        };
        self.ensure_session_hydrated_sync(&sid);
        if let Some(sess) = self.store.data.sessions.iter_mut().find(|s| s.id == sid) {
            sess.fallbacks = None;
            sess.updated_at = now_ms();
            self.store.mark_session_dirty(&sid);
        }
        cx.notify();
    }

    pub fn set_active_chat_limit(&mut self, limit: Option<ChatLimit>, cx: &mut Context<Self>) {
        let Some(sid) = self.store.active_session_id.clone() else {
            return;
        };
        self.ensure_session_hydrated_sync(&sid);
        if let Some(sess) = self.store.data.sessions.iter_mut().find(|s| s.id == sid) {
            sess.limit = limit;
            sess.updated_at = now_ms();
            self.store.mark_session_dirty(&sid);
        }
        cx.notify();
    }
}
