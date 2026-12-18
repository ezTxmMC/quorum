use crate::app::{AsyncResult, QuorumTuiApp, ToastTone};
use crate::backend::{
    models::RemoteHostStatus,
    remote_client::{
        RemoteClientEvent, RemoteClientMode, RemoteClientStatus, RemoteConnectRequest,
        parse_direct_target,
    },
};
use crossterm::event::{KeyCode, KeyEvent};
use serde_json::{Value, json};
use std::{sync::Arc, thread};

impl QuorumTuiApp {
    pub fn refresh_remote_host(&mut self) {
        if !self.backend.has_service() {
            return;
        }
        let backend = Arc::clone(&self.backend);
        let tx = self.action_tx.clone();
        thread::spawn(move || {
            if let Ok(val) = backend.call("remote:status", &[])
                && let Ok(st) = serde_json::from_value::<RemoteHostStatus>(val)
            {
                let _ = tx.send(AsyncResult::RemoteHostStatus(st));
            }
        });
    }

    pub fn toggle_remote_host_enabled(&mut self) {
        let next = !self.data.settings.remote.enabled.unwrap_or(false);
        self.data.settings.remote.enabled = Some(next);
        self.mark_dirty(true);
        self.apply_remote_host_config();
        self.set_toast(
            if next {
                "Remote-Host aktiviert."
            } else {
                "Remote-Host gestoppt."
            },
            ToastTone::Ok,
        );
    }

    pub fn apply_remote_host_config(&mut self) {
        if !self.backend.has_service() {
            return;
        }
        let settings = self.data.settings.clone();
        let backend = Arc::clone(&self.backend);
        let tx = self.action_tx.clone();
        thread::spawn(move || {
            let _ = backend.adopt_settings(&settings);
            if let Ok(val) = backend.call("remote:status", &[])
                && let Ok(st) = serde_json::from_value::<RemoteHostStatus>(val)
            {
                let _ = tx.send(AsyncResult::RemoteHostStatus(st));
            }
        });
    }

    pub fn regenerate_remote_code(&mut self) {
        if !self.backend.has_service() {
            return;
        }
        let backend = Arc::clone(&self.backend);
        let tx = self.action_tx.clone();
        thread::spawn(move || {
            let _ = backend.call("remote:regenerate-code", &[]);
            if let Ok(val) = backend.call("remote:status", &[])
                && let Ok(st) = serde_json::from_value::<RemoteHostStatus>(val)
            {
                let _ = tx.send(AsyncResult::RemoteHostStatus(st));
            }
        });
        self.set_toast("Neuer Kopplungscode generiert.", ToastTone::Ok);
    }

    pub fn respond_first_pair(&mut self, approve: bool) {
        let Some(first) = self.remote_host.pending_pairs.first() else {
            return;
        };
        let rid = first.request_id.clone();
        let channel = if approve {
            "remote:approve"
        } else {
            "remote:deny"
        };
        let backend = Arc::clone(&self.backend);
        let tx = self.action_tx.clone();
        thread::spawn(move || {
            let _ = backend.call(channel, &[Value::String(rid)]);
            if let Ok(val) = backend.call("remote:status", &[])
                && let Ok(st) = serde_json::from_value::<RemoteHostStatus>(val)
            {
                let _ = tx.send(AsyncResult::RemoteHostStatus(st));
            }
        });
        self.set_toast(
            if approve {
                "Kopplung erlaubt."
            } else {
                "Kopplung abgelehnt."
            },
            ToastTone::Ok,
        );
    }

    pub fn connect_remote_manual(&mut self, host_or_url: &str, secret: &str, relay_mode: bool) {
        let (mode, code, password) = if relay_mode {
            if host_or_url.is_empty() || secret.is_empty() {
                self.set_toast("Relay-URL und Code erforderlich.", ToastTone::Warn);
                return;
            }
            (
                RemoteClientMode::Relay {
                    url: host_or_url.to_owned(),
                    code: secret.to_owned(),
                },
                Some(secret.to_owned()),
                None,
            )
        } else {
            let Ok((host, port)) = parse_direct_target(host_or_url) else {
                self.set_toast(
                    "Ungültige Host-Adresse (z. B. 192.168.1.50:4889).",
                    ToastTone::Warn,
                );
                return;
            };
            let is_six_digits = secret.len() == 6 && secret.chars().all(|c| c.is_ascii_digit());
            let (code, pw) = if secret.is_empty() {
                (None, None)
            } else if is_six_digits {
                (Some(secret.to_owned()), None)
            } else {
                (None, Some(secret.to_owned()))
            };
            (RemoteClientMode::Direct { host, port }, code, pw)
        };

        self.remote_client.connect(
            RemoteConnectRequest {
                profile_id: None,
                mode,
                device_name: String::new(),
                code,
                password,
                token: None,
            },
            self.remote_tx.clone(),
        );
    }

    pub fn handle_remote_client_event(&mut self, ev: RemoteClientEvent) {
        match ev {
            RemoteClientEvent::Status(st) => {
                if matches!(st, RemoteClientStatus::Disconnected) {
                    self.remote_state = None;
                    self.remote_session_id = None;
                }
                self.remote_status = st;
            }
            RemoteClientEvent::State(state) => {
                if self.remote_session_id.is_none()
                    && let Some(first) = state["sessions"][0]["id"].as_str()
                {
                    self.remote_session_id = Some(first.to_owned());
                    self.remote_client.send_select_session(first);
                }
                self.remote_state = Some(state);
            }
            RemoteClientEvent::ProfileUpdated(host) => {
                self.remote_client.upsert_saved_host(host);
            }
        }
    }

    pub fn handle_incoming_remote_command(&mut self, payload: &Value) {
        let cmd = &payload["command"];
        match cmd["kind"].as_str().unwrap_or_default() {
            "new_session" => {
                let cwd = cmd["cwd"].as_str().map(ToOwned::to_owned);
                let provider = cmd["provider"].as_str().map(ToOwned::to_owned);
                self.create_session(cwd, provider, true);
                self.push_remote_snapshot();
            }
            "send" => {
                let sid = cmd["sessionId"].as_str().unwrap_or_default().to_owned();
                let text = cmd["text"].as_str().unwrap_or_default().to_owned();
                if !sid.is_empty() && !text.trim().is_empty() {
                    self.send_to_session(&sid, text);
                    self.push_remote_snapshot();
                }
            }
            "stop" => {
                if let Some(sid) = cmd["sessionId"].as_str()
                    && let Some(rid) = self.running_sessions.remove(sid)
                {
                    self.cancel_run_by_id(&rid);
                    self.push_remote_snapshot();
                }
            }
            "pin" => {
                if let Some(sid) = cmd["sessionId"].as_str() {
                    self.toggle_pin(sid);
                    self.push_remote_snapshot();
                }
            }
            "delete" => {
                if let Some(sid) = cmd["sessionId"].as_str() {
                    self.delete_session(sid);
                    self.push_remote_snapshot();
                }
            }
            _ => {}
        }
    }

    pub fn push_remote_snapshot(&self) {
        if !self.remote_host.listening || !self.backend.has_service() {
            return;
        }
        let mut sessions_summary = Vec::new();
        let mut details = serde_json::Map::new();
        let mut detail_ids: Vec<String> = self
            .remote_host
            .clients
            .iter()
            .filter_map(|c| c.selected_session_id.clone())
            .collect();
        if let Some(active) = &self.active_session_id {
            detail_ids.push(active.clone());
        }
        for s in self.data.sessions.iter().take(2) {
            detail_ids.push(s.id.clone());
        }

        for sess in &self.data.sessions {
            let running = self.running_sessions.contains_key(&sess.id);
            sessions_summary.push(json!({
                "id": sess.id,
                "title": sess.title,
                "provider": sess.provider,
                "cwd": sess.cwd,
                "pinned": sess.pinned,
                "updatedAt": sess.updated_at,
                "running": running,
                "messageCount": sess.messages.len(),
            }));
            if detail_ids.iter().any(|id| id == &sess.id) {
                details.insert(
                    sess.id.clone(),
                    serde_json::to_value(sess).unwrap_or_else(|_| json!({})),
                );
            }
        }
        let snapshot = json!({
            "sessions": sessions_summary,
            "details": details,
            "recentProjects": self.data.recent_projects,
        });
        let backend = Arc::clone(&self.backend);
        thread::spawn(move || {
            let _ = backend.call("remote:push-state", &[snapshot]);
        });
    }

    pub fn handle_remote_view_key(&mut self, key: KeyEvent) {
        let connected = matches!(self.remote_status, RemoteClientStatus::Connected { .. });
        if connected {
            match key.code {
                KeyCode::Up => {
                    let count = self.remote_sessions_len();
                    if count > 0 {
                        self.view_cursor = (self.view_cursor + count - 1) % count;
                        self.select_remote_cursor_session();
                    }
                }
                KeyCode::Down => {
                    let count = self.remote_sessions_len();
                    if count > 0 {
                        self.view_cursor = (self.view_cursor + 1) % count;
                        self.select_remote_cursor_session();
                    }
                }
                KeyCode::Enter => {
                    let text = self.remote_prompt.trim().to_owned();
                    if let Some(sid) = self.remote_session_id.clone()
                        && !text.is_empty()
                    {
                        self.remote_prompt.clear();
                        self.remote_client.send_command(json!({
                            "kind": "send",
                            "sessionId": sid,
                            "text": text,
                        }));
                    }
                }
                KeyCode::Backspace => {
                    self.remote_prompt.pop();
                }
                KeyCode::Char('x') if self.remote_prompt.is_empty() => {
                    self.remote_client.disconnect();
                    self.remote_status = RemoteClientStatus::Disconnected;
                    self.remote_state = None;
                }
                KeyCode::Char('s') if self.remote_prompt.is_empty() => {
                    if let Some(sid) = self.remote_session_id.clone() {
                        self.remote_client.send_command(json!({
                            "kind": "stop",
                            "sessionId": sid,
                        }));
                    }
                }
                KeyCode::Char(c) => self.remote_prompt.push(c),
                _ => {}
            }
            return;
        }

        match key.code {
            KeyCode::Char('h') => self.toggle_remote_host_enabled(),
            KeyCode::Char('g') => self.regenerate_remote_code(),
            KeyCode::Char('r') => self.refresh_remote_host(),
            KeyCode::Char('y') => self.respond_first_pair(true),
            KeyCode::Char('n') => self.respond_first_pair(false),
            KeyCode::Char('c') => self.open_connect_modal(false),
            KeyCode::Char('d') => {
                if let Some(saved) = self
                    .remote_client
                    .saved_hosts
                    .get(self.view_cursor)
                    .cloned()
                {
                    self.remote_client.remove_saved_host(&saved.id);
                    self.view_cursor = self
                        .view_cursor
                        .min(self.remote_client.saved_hosts.len().saturating_sub(1));
                    self.set_toast(format!("Host entfernt: {}", saved.label), ToastTone::Info);
                }
            }
            KeyCode::Char('x') => {
                self.remote_client.disconnect();
                self.remote_status = RemoteClientStatus::Disconnected;
            }
            KeyCode::Up => self.view_cursor = self.view_cursor.saturating_sub(1),
            KeyCode::Down => {
                if !self.remote_client.saved_hosts.is_empty() {
                    self.view_cursor =
                        (self.view_cursor + 1).min(self.remote_client.saved_hosts.len() - 1);
                }
            }
            KeyCode::Enter => {
                if let Some(saved) = self
                    .remote_client
                    .saved_hosts
                    .get(self.view_cursor)
                    .cloned()
                {
                    self.remote_client.connect(
                        RemoteConnectRequest {
                            profile_id: Some(saved.id),
                            mode: saved.mode,
                            device_name: saved.device_name,
                            code: None,
                            password: None,
                            token: saved.token,
                        },
                        self.remote_tx.clone(),
                    );
                }
            }
            _ => {}
        }
    }

    fn remote_sessions_len(&self) -> usize {
        self.remote_state
            .as_ref()
            .and_then(|s| s["sessions"].as_array())
            .map(Vec::len)
            .unwrap_or(0)
    }

    fn select_remote_cursor_session(&mut self) {
        let next = self
            .remote_state
            .as_ref()
            .and_then(|s| s["sessions"].as_array())
            .and_then(|arr| arr.get(self.view_cursor))
            .and_then(|s| s["id"].as_str())
            .map(ToOwned::to_owned);
        if let Some(sid) = next {
            self.remote_session_id = Some(sid.clone());
            self.remote_client.send_select_session(&sid);
        }
    }
}
