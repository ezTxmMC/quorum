use crate::state::queue::EventSender;
use quorum_core::archive::data_directory;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs,
    io::ErrorKind,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tungstenite::{Message, connect};
use uuid::Uuid;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum RemoteClientMode {
    Direct { host: String, port: u16 },
    Relay { url: String, code: String },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedRemoteHost {
    pub id: String,
    pub label: String,
    pub mode: RemoteClientMode,
    pub device_name: String,
    #[serde(default)]
    pub token: Option<String>,
    #[serde(default)]
    pub host_name: Option<String>,
    #[serde(default)]
    pub last_connected_at: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RemoteClientStatus {
    Disconnected,
    Connecting {
        label: String,
    },
    PendingConfirm {
        confirm_code: String,
        host_name: String,
    },
    Connected {
        host_name: String,
        via: String,
    },
    Error {
        message: String,
    },
}

#[derive(Clone, Debug)]
pub struct RemoteConnectRequest {
    pub profile_id: Option<String>,
    pub mode: RemoteClientMode,
    pub device_name: String,
    pub code: Option<String>,
    pub password: Option<String>,
    pub token: Option<String>,
}

#[derive(Clone, Debug)]
pub enum RemoteClientEvent {
    Status(RemoteClientStatus),
    State(Value),
    ProfileUpdated(SavedRemoteHost),
}

pub struct RemoteClientController {
    generation: Arc<AtomicU64>,
    outbound: Option<mpsc::Sender<Value>>,
    active_mode: Option<RemoteClientMode>,
    pub saved_hosts: Vec<SavedRemoteHost>,
}

impl RemoteClientController {
    pub fn new() -> Self {
        // pureline-ignore PL-RS-020: ring avoids requiring CMake/NASM for aws-lc-rs on CI and Android.
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        Self {
            generation: Arc::new(AtomicU64::new(0)),
            outbound: None,
            active_mode: None,
            saved_hosts: load_saved_hosts(),
        }
    }

    pub fn connect(
        &mut self,
        request: RemoteConnectRequest,
        events_tx: EventSender<RemoteClientEvent>,
    ) {
        let url = match build_ws_url(&request.mode) {
            Ok(u) => u,
            Err(message) => {
                events_tx.send(RemoteClientEvent::Status(RemoteClientStatus::Error {
                    message,
                }));
                return;
            }
        };

        let generation = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        let device_name = if request.device_name.trim().is_empty() {
            "Quorum Desktop".to_owned()
        } else {
            request.device_name.trim().to_owned()
        };

        let existing = self.saved_hosts.iter().find(|entry| {
            request
                .profile_id
                .as_deref()
                .is_some_and(|id| entry.id == id)
                || entry.mode == request.mode
        });
        let host = SavedRemoteHost {
            id: existing.map_or_else(|| Uuid::new_v4().to_string(), |e| e.id.clone()),
            label: existing
                .and_then(|e| e.host_name.clone())
                .unwrap_or_else(|| mode_label(&request.mode)),
            mode: request.mode.clone(),
            device_name,
            token: request
                .token
                .or_else(|| existing.and_then(|e| e.token.clone())),
            host_name: existing.and_then(|e| e.host_name.clone()),
            last_connected_at: existing.and_then(|e| e.last_connected_at),
        };
        self.upsert_saved_host(host.clone());

        let (out_tx, out_rx) = mpsc::channel::<Value>();
        self.outbound = Some(out_tx);
        self.active_mode = Some(request.mode.clone());

        events_tx.send(RemoteClientEvent::Status(RemoteClientStatus::Connecting {
            label: mode_label(&request.mode),
        }));

        let shared_gen = Arc::clone(&self.generation);
        let code = request.code;
        let password = request.password.filter(|p| !p.is_empty());

        thread::spawn(move || {
            run_ws_worker(WsWorkerArgs {
                shared_gen,
                generation,
                url,
                host,
                pairing_code: code,
                pairing_password: password,
                out_rx,
                events_tx,
            });
        });
    }

    pub fn disconnect(&mut self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
        self.outbound = None;
        self.active_mode = None;
    }

    pub fn send_select_session(&self, session_id: &str) {
        self.send_payload(json!({
            "type": "select_session",
            "sessionId": session_id,
        }));
    }

    pub fn send_command(&self, command: Value) {
        let mut payload = serde_json::Map::with_capacity(2);
        payload.insert("type".to_owned(), Value::String("command".to_owned()));
        payload.insert("command".to_owned(), command);
        self.send_payload(Value::Object(payload));
    }

    pub fn remove_saved_host(&mut self, id: &str) {
        self.saved_hosts.retain(|entry| entry.id != id);
        persist_saved_hosts(&self.saved_hosts);
    }

    pub fn upsert_saved_host(&mut self, host: SavedRemoteHost) {
        self.saved_hosts.retain(|entry| entry.id != host.id);
        self.saved_hosts.insert(0, host);
        persist_saved_hosts(&self.saved_hosts);
    }

    fn send_payload(&self, payload: Value) {
        let Some(tx) = &self.outbound else {
            return;
        };
        let is_relay = matches!(self.active_mode, Some(RemoteClientMode::Relay { .. }));
        let wire = if is_relay {
            json!({ "type": "relay_send", "payload": payload })
        } else {
            payload
        };
        let _ = tx.send(wire);
    }
}

impl Default for RemoteClientController {
    fn default() -> Self {
        Self::new()
    }
}

struct WsWorkerArgs {
    shared_gen: Arc<AtomicU64>,
    generation: u64,
    url: String,
    host: SavedRemoteHost,
    pairing_code: Option<String>,
    pairing_password: Option<String>,
    out_rx: mpsc::Receiver<Value>,
    events_tx: EventSender<RemoteClientEvent>,
}

fn run_ws_worker(args: WsWorkerArgs) {
    let WsWorkerArgs {
        shared_gen,
        generation,
        url,
        mut host,
        mut pairing_code,
        mut pairing_password,
        out_rx,
        events_tx,
    } = args;

    let mut had_connected = false;
    let mut backoff_secs: u64 = 1;

    loop {
        if shared_gen.load(Ordering::SeqCst) != generation {
            return;
        }
        let outcome = run_ws_session(
            &WsSessionCtx {
                shared_gen: &shared_gen,
                generation,
                url: &url,
                pairing_code: pairing_code.as_deref(),
                pairing_password: pairing_password.as_deref(),
                out_rx: &out_rx,
                events_tx: &events_tx,
            },
            &mut host,
        );
        match outcome {
            SessionEnd::DisconnectedByUser | SessionEnd::AuthDenied => return,
            SessionEnd::Dropped {
                was_authenticated,
                reason,
            } => {
                if was_authenticated {
                    had_connected = true;
                    backoff_secs = 1;
                    // Clear one-time pairing credentials now that a trusted token is active.
                    if host.token.is_some() {
                        pairing_code = None;
                        pairing_password = None;
                    }
                }
                if !had_connected {
                    if shared_gen.load(Ordering::SeqCst) == generation {
                        events_tx.send(RemoteClientEvent::Status(RemoteClientStatus::Error {
                            message: reason,
                        }));
                    }
                    return;
                }
                if shared_gen.load(Ordering::SeqCst) != generation {
                    return;
                }
                let label = format!("{} (Retry in {backoff_secs}s)", mode_label(&host.mode));
                events_tx.send(RemoteClientEvent::Status(RemoteClientStatus::Connecting {
                    label,
                }));
                let wait_until = Instant::now() + Duration::from_secs(backoff_secs);
                while Instant::now() < wait_until {
                    if shared_gen.load(Ordering::SeqCst) != generation {
                        return;
                    }
                    thread::sleep(Duration::from_millis(200));
                }
                backoff_secs = (backoff_secs * 2).min(15);
            }
        }
    }
}

enum SessionEnd {
    DisconnectedByUser,
    AuthDenied,
    Dropped {
        was_authenticated: bool,
        reason: String,
    },
}

struct WsSessionCtx<'a> {
    shared_gen: &'a Arc<AtomicU64>,
    generation: u64,
    url: &'a str,
    pairing_code: Option<&'a str>,
    pairing_password: Option<&'a str>,
    out_rx: &'a mpsc::Receiver<Value>,
    events_tx: &'a EventSender<RemoteClientEvent>,
}

fn run_ws_session(ctx: &WsSessionCtx<'_>, host: &mut SavedRemoteHost) -> SessionEnd {
    let WsSessionCtx {
        shared_gen,
        generation,
        url,
        pairing_code,
        pairing_password,
        out_rx,
        events_tx,
    } = *ctx;
    let Ok((mut socket, _)) = connect(url) else {
        return SessionEnd::Dropped {
            was_authenticated: false,
            reason: format!("Verbindung zu {url} fehlgeschlagen."),
        };
    };

    if let tungstenite::stream::MaybeTlsStream::Plain(tcp) = socket.get_mut() {
        let _ = tcp.set_read_timeout(Some(Duration::from_millis(40)));
    } else if let tungstenite::stream::MaybeTlsStream::Rustls(tls) = socket.get_mut() {
        let _ = tls
            .get_mut()
            .set_read_timeout(Some(Duration::from_millis(40)));
    }

    let is_relay = matches!(host.mode, RemoteClientMode::Relay { .. });
    let hello_code = match &host.mode {
        RemoteClientMode::Relay { code, .. } => pairing_code.or(Some(code.as_str())),
        RemoteClientMode::Direct { .. } => pairing_code,
    };
    let hello = json!({
        "type": "hello",
        "deviceName": host.device_name,
        "token": host.token,
        "code": hello_code,
        "password": pairing_password,
    });

    if let RemoteClientMode::Relay { code, .. } = &host.mode {
        let join = json!({
            "type": "client_join",
            "code": code,
            "device_name": host.device_name,
        });
        let _ = socket.send(Message::Text(join.to_string().into()));
    } else {
        let _ = socket.send(Message::Text(hello.to_string().into()));
    }

    let mut last_ping = Instant::now();
    let mut was_authenticated = false;

    while shared_gen.load(Ordering::SeqCst) == generation {
        while let Ok(wire) = out_rx.try_recv() {
            if socket.send(Message::Text(wire.to_string().into())).is_err() {
                return SessionEnd::Dropped {
                    was_authenticated,
                    reason: "Senden fehlgeschlagen.".to_owned(),
                };
            }
        }

        if last_ping.elapsed() >= Duration::from_secs(20) {
            last_ping = Instant::now();
            let ping = if is_relay {
                json!({ "type": "relay_send", "payload": { "type": "ping" } })
            } else {
                json!({ "type": "ping" })
            };
            let _ = socket.send(Message::Text(ping.to_string().into()));
        }

        match socket.read() {
            Ok(Message::Text(text)) => {
                let Ok(parsed) = serde_json::from_str::<Value>(&text) else {
                    continue;
                };
                let msg_type = parsed["type"].as_str().unwrap_or_default();
                if is_relay {
                    match msg_type {
                        "client_joined" => {
                            let wire = json!({ "type": "relay_send", "payload": hello.clone() });
                            let _ = socket.send(Message::Text(wire.to_string().into()));
                        }
                        "relay_error" => {
                            let message = parsed["message"]
                                .as_str()
                                .unwrap_or("Relay-Fehler.")
                                .to_owned();
                            return SessionEnd::Dropped {
                                was_authenticated,
                                reason: message,
                            };
                        }
                        "relay_host_left" => {
                            return SessionEnd::Dropped {
                                was_authenticated,
                                reason: "Desktop-Host hat den Relay verlassen.".to_owned(),
                            };
                        }
                        "relay_message" => {
                            if let Some(inner) = parsed.get("payload") {
                                if inner["type"].as_str() == Some("auth_ok") {
                                    was_authenticated = true;
                                }
                                if handle_host_payload(inner, host, true, events_tx) {
                                    return SessionEnd::AuthDenied;
                                }
                            }
                        }
                        _ => {}
                    }
                    continue;
                }
                if parsed["type"].as_str() == Some("auth_ok") {
                    was_authenticated = true;
                }
                if handle_host_payload(&parsed, host, false, events_tx) {
                    return SessionEnd::AuthDenied;
                }
            }
            Ok(Message::Close(_)) => {
                return SessionEnd::Dropped {
                    was_authenticated,
                    reason: "Verbindung wurde geschlossen.".to_owned(),
                };
            }
            Ok(_) => {}
            Err(tungstenite::Error::Io(io_err))
                if io_err.kind() == ErrorKind::WouldBlock
                    || io_err.kind() == ErrorKind::TimedOut => {}
            Err(error) => {
                return SessionEnd::Dropped {
                    was_authenticated,
                    reason: format!("Verbindung getrennt: {error}"),
                };
            }
        }
    }
    let _ = socket.close(None);
    SessionEnd::DisconnectedByUser
}

fn handle_host_payload(
    message: &Value,
    host: &mut SavedRemoteHost,
    via_relay: bool,
    events_tx: &EventSender<RemoteClientEvent>,
) -> bool {
    let msg_type = message["type"].as_str().unwrap_or_default();
    match msg_type {
        "pair_pending" => {
            let confirm_code = message["confirmCode"]
                .as_str()
                .unwrap_or("------")
                .to_owned();
            let host_name = message["hostName"]
                .as_str()
                .unwrap_or("Quorum Desktop")
                .to_owned();
            events_tx.send(RemoteClientEvent::Status(
                RemoteClientStatus::PendingConfirm {
                    confirm_code,
                    host_name,
                },
            ));
            false
        }
        "auth_ok" => {
            if let Some(token) = message["token"].as_str() {
                host.token = Some(token.to_owned());
            }
            let host_name = message["hostName"]
                .as_str()
                .unwrap_or("Quorum Desktop")
                .to_owned();
            host.host_name = Some(host_name.clone());
            host.label = host_name.clone();
            host.last_connected_at = Some(now_ms());
            events_tx.send(RemoteClientEvent::ProfileUpdated(host.clone()));
            events_tx.send(RemoteClientEvent::Status(RemoteClientStatus::Connected {
                host_name,
                via: if via_relay { "relay" } else { "direct" }.to_owned(),
            }));
            false
        }
        "auth_denied" => {
            let reason = message["reason"]
                .as_str()
                .unwrap_or("Zugriff wurde abgelehnt.")
                .to_owned();
            host.token = None;
            events_tx.send(RemoteClientEvent::ProfileUpdated(host.clone()));
            events_tx.send(RemoteClientEvent::Status(RemoteClientStatus::Error {
                message: reason,
            }));
            true
        }
        "state" => {
            if let Some(state) = message.get("state") {
                events_tx.send(RemoteClientEvent::State(state.clone()));
            }
            false
        }
        _ => false,
    }
}

pub fn format_direct_ws_url(host: &str, port: u16) -> Result<String, String> {
    let cleaned = host
        .trim()
        .trim_start_matches("ws://")
        .trim_start_matches("wss://")
        .trim_end_matches('/');
    if cleaned.is_empty() {
        return Err("Bitte eine gültige IP-Adresse oder einen Hostnamen eingeben.".to_owned());
    }
    let safe_port = if port == 0 { 3847 } else { port };
    let is_unbracketed_ipv6 =
        cleaned.contains(':') && !(cleaned.starts_with('[') && cleaned.ends_with(']'));
    if is_unbracketed_ipv6 {
        Ok(format!("ws://[{cleaned}]:{safe_port}/"))
    } else {
        Ok(format!("ws://{cleaned}:{safe_port}/"))
    }
}

fn build_ws_url(mode: &RemoteClientMode) -> Result<String, String> {
    match mode {
        RemoteClientMode::Direct { host, port } => format_direct_ws_url(host, *port),
        RemoteClientMode::Relay { url, code } => {
            let clean_code: String = code.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
            if clean_code.len() < 4 {
                return Err("Bitte einen gültigen Relay-Code eingeben.".to_owned());
            }
            let trimmed = url.trim();
            if trimmed.is_empty() {
                return Err("Bitte eine Relay-Server-URL eingeben.".to_owned());
            }
            if trimmed.starts_with("ws://") || trimmed.starts_with("wss://") {
                return Ok(trimmed.to_owned());
            }
            if let Some(rest) = trimmed.strip_prefix("https://") {
                return Ok(format!("wss://{rest}"));
            }
            if let Some(rest) = trimmed.strip_prefix("http://") {
                return Ok(format!("ws://{rest}"));
            }
            Ok(format!("wss://{trimmed}"))
        }
    }
}

fn mode_label(mode: &RemoteClientMode) -> String {
    match mode {
        RemoteClientMode::Direct { host, port } => format!("{host}:{port}"),
        RemoteClientMode::Relay { code, .. } => format!("Relay · {code}"),
    }
}

fn profiles_path() -> PathBuf {
    data_directory()
        .unwrap_or_else(|_| std::env::temp_dir().join("quorum-gpui"))
        .join("remote-client-profiles.json")
}

fn load_saved_hosts() -> Vec<SavedRemoteHost> {
    let Ok(raw) = fs::read_to_string(profiles_path()) else {
        return Vec::new();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

fn persist_saved_hosts(hosts: &[SavedRemoteHost]) {
    let path = profiles_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(hosts) {
        let _ = fs::write(path, json);
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_direct_ws_url_for_ipv4_and_ipv6() {
        assert_eq!(
            format_direct_ws_url("192.168.1.42", 3847).unwrap(),
            "ws://192.168.1.42:3847/"
        );
        assert_eq!(
            format_direct_ws_url("::1", 3847).unwrap(),
            "ws://[::1]:3847/"
        );
        assert_eq!(
            format_direct_ws_url("fe80::1", 4000).unwrap(),
            "ws://[fe80::1]:4000/"
        );
        assert_eq!(
            format_direct_ws_url("[::1]", 3847).unwrap(),
            "ws://[::1]:3847/"
        );
        assert_eq!(
            format_direct_ws_url("ws://localhost/", 0).unwrap(),
            "ws://localhost:3847/"
        );
        assert!(format_direct_ws_url("   ", 3847).is_err());
    }
}
