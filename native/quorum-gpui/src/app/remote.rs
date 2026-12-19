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
use gpui::Context;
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
                        .or_else(|| state["sessions"][0]["id"].as_str().map(ToOwned::to_owned));
                    if let Some(id) = fallback {
                        self.remote_ui.client_session_id = Some(id.clone());
                        self.remote_client.send_select_session(&id);
                    }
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
                    self.remote_cmd_mutate_session(sid, cx, |sess| {
                        sess.pinned = Some(pinned);
                    });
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
                self.export_workspace_zip_for_cwd(cwd, cx);
            }
            "dismiss_banner" => {}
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
                        objective,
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
        self.start_goal_in_session(sid, objective, max_iterations, verify_cmd, Vec::new(), cx);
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
            let res = cx
                .background_executor()
                .spawn(async move { backend.call("remote:status", &[]) })
                .await;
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
            let _ = cx
                .background_executor()
                .spawn(async move { backend.call("remote:regenerate-code", &[]) })
                .await;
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
            let res = cx
                .background_executor()
                .spawn(async move { backend.call(channel, &[Value::String(rid)]) })
                .await;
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
        let (code, password) = match self.remote_ui.auth_mode {
            RemoteAuthMode::Password => (
                None,
                Some(self.remote_pair_password_input.read(cx).text().to_owned()),
            ),
            RemoteAuthMode::Code => {
                let c = self
                    .remote_pair_code_input
                    .read(cx)
                    .text()
                    .trim()
                    .to_owned();
                (if c.is_empty() { None } else { Some(c) }, None)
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
        cx.notify();
    }

    pub fn send_remote_new_session(&mut self) {
        self.remote_client.send_command(json!({
            "type": "new_session",
        }));
    }

    pub fn send_remote_chat_prompt(&mut self, cx: &mut Context<Self>) {
        let text = self.remote_chat_input.read(cx).text().trim().to_owned();
        let Some(sid) = self.remote_ui.client_session_id.clone() else {
            return;
        };
        if text.is_empty() {
            return;
        }
        self.remote_chat_input.update(cx, |i, cx| i.clear(cx));
        self.remote_client.send_command(json!({
            "type": "send_message",
            "sessionId": sid,
            "text": text,
            "mode": "direct",
        }));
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
            let res = cx
                .background_executor()
                .spawn(async move { backend.adopt_settings_only(&settings) })
                .await;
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
            self.set_toast_tone("Ungültiger Host-Port (1–65535).", ToastTone::Warn, cx);
            return;
        };
        if port == 0 {
            self.set_toast_tone("Ungültiger Host-Port (1–65535).", ToastTone::Warn, cx);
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
        let arg = pw.map(Value::String).unwrap_or(Value::Null);
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { backend.call("remote:set-password", &[arg]) })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(_) => {
                    app.refresh_remote_host(cx);
                    app.set_toast_tone("Host-Passwort aktualisiert.", ToastTone::Ok, cx);
                }
                Err(err) => {
                    app.set_toast_tone(format!("Passwort-Fehler: {err}"), ToastTone::Bad, cx)
                }
            });
        })
        .detach();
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
            let res = cx
                .background_executor()
                .spawn(async move { backend.call("remote:revoke", &[Value::String(id_owned)]) })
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
