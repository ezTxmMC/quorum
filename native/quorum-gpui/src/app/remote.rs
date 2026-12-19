use super::QuorumApp;
use crate::state::{
    models::RemoteHostStatus,
    remote_client::{
        RemoteClientEvent, RemoteClientMode, RemoteClientStatus, RemoteConnectRequest,
        SavedRemoteHost,
    },
    store::ToastTone,
};
use crate::views::remote::{RemoteAuthMode, RemoteConnMode};
use gpui::Context;
use serde_json::{Value, json};
use std::sync::Arc;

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
                if self.remote_ui.client_session_id.is_none()
                    && let Some(first) = state["sessions"][0]["id"].as_str()
                {
                    self.remote_ui.client_session_id = Some(first.to_owned());
                    self.remote_client.send_select_session(first);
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
        let cmd = &payload["command"];
        match cmd["kind"].as_str().unwrap_or_default() {
            "new_session" => {
                let cwd = cmd["cwd"].as_str().map(ToOwned::to_owned);
                let provider = cmd["provider"].as_str().map(ToOwned::to_owned);
                self.new_chat(cwd, provider, cx);
            }
            "send" => {
                let sid = cmd["sessionId"].as_str().unwrap_or_default();
                let text = cmd["text"].as_str().unwrap_or_default().to_owned();
                if !sid.is_empty() && !text.trim().is_empty() {
                    self.send_to_session(sid, text, Vec::new(), cx);
                }
            }
            "stop" => {
                if let Some(sid) = cmd["sessionId"].as_str()
                    && let Some(rid) = self.store.active_run_id(sid)
                {
                    self.stop_run(&rid, cx);
                }
            }
            "pin" => {
                if let Some(sid) = cmd["sessionId"].as_str() {
                    self.toggle_pin_chat(sid, cx);
                }
            }
            "delete" => {
                if let Some(sid) = cmd["sessionId"].as_str() {
                    self.delete_chat(sid, cx);
                }
            }
            _ => {}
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
            "kind": "send",
            "sessionId": sid,
            "text": text,
        }));
    }

    pub fn send_remote_stop(&mut self, session_id: &str) {
        self.remote_client.send_command(json!({
            "kind": "stop",
            "sessionId": session_id,
        }));
    }

    pub fn send_remote_pin(&mut self, session_id: &str) {
        self.remote_client.send_command(json!({
            "kind": "pin",
            "sessionId": session_id,
        }));
    }

    pub fn send_remote_delete(&mut self, session_id: &str) {
        self.remote_client.send_command(json!({
            "kind": "delete",
            "sessionId": session_id,
        }));
        if self.remote_ui.client_session_id.as_deref() == Some(session_id) {
            self.remote_ui.client_session_id = None;
        }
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
