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
        // pureline-ignore PL-RS-020: ring avoids requiring CMake/NASM for aws-lc-rs on headless servers and CI.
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
        events_tx: mpsc::Sender<RemoteClientEvent>,
    ) {
        let url = match build_ws_url(&request.mode) {
            Ok(u) => u,
            Err(message) => {
                let _ = events_tx.send(RemoteClientEvent::Status(RemoteClientStatus::Error {
                    message,
                }));
                return;
            }
        };

        let generation = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        let device_name = if request.device_name.trim().is_empty() {
            default_device_name()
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

        let _ = events_tx.send(RemoteClientEvent::Status(RemoteClientStatus::Connecting {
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

    pub fn upsert_saved_host(&mut self, host: SavedRemoteHost) {
        self.saved_hosts.retain(|entry| entry.id != host.id);
        self.saved_hosts.insert(0, host);
        persist_saved_hosts(&self.saved_hosts);
    }

    pub fn remove_saved_host(&mut self, id: &str) {
        self.saved_hosts.retain(|entry| entry.id != id);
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

struct WsWorkerArgs {
    shared_gen: Arc<AtomicU64>,
    generation: u64,
    url: String,
    host: SavedRemoteHost,
    pairing_code: Option<String>,
    pairing_password: Option<String>,
    out_rx: mpsc::Receiver<Value>,
    events_tx: mpsc::Sender<RemoteClientEvent>,
}

fn run_ws_worker(args: WsWorkerArgs) {
    let WsWorkerArgs {
        shared_gen,
        generation,
        url,
        mut host,
        pairing_code,
        pairing_password,
        out_rx,
        events_tx,
    } = args;

    let Ok((mut socket, _)) = connect(&url) else {
        if shared_gen.load(Ordering::SeqCst) == generation {
            let _ = events_tx.send(RemoteClientEvent::Status(RemoteClientStatus::Error {
                message: format!("Verbindung zu {url} fehlgeschlagen."),
            }));
        }
        return;
    };

    match socket.get_mut() {
        tungstenite::stream::MaybeTlsStream::Plain(tcp) => {
            let _ = tcp.set_read_timeout(Some(Duration::from_millis(40)));
        }
        tungstenite::stream::MaybeTlsStream::Rustls(tls) => {
            let _ = tls
                .get_mut()
                .set_read_timeout(Some(Duration::from_millis(40)));
        }
        _ => {}
    }

    let is_relay = matches!(host.mode, RemoteClientMode::Relay { .. });
    let hello_code = match &host.mode {
        RemoteClientMode::Relay { code, .. } => pairing_code.or_else(|| Some(code.clone())),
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

    while shared_gen.load(Ordering::SeqCst) == generation {
        while let Ok(wire) = out_rx.try_recv() {
            if socket.send(Message::Text(wire.to_string().into())).is_err() {
                return;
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
                if is_relay {
                    match parsed["type"].as_str().unwrap_or_default() {
                        "paired" => {
                            let wire = json!({ "type": "relay_send", "payload": hello });
                            let _ = socket.send(Message::Text(wire.to_string().into()));
                        }
                        "relay_message" => {
                            if let Some(inner) = parsed.get("payload") {
                                handle_host_msg(inner, &mut host, "relay", &events_tx);
                            }
                        }
                        "error" => {
                            let msg = parsed["message"]
                                .as_str()
                                .unwrap_or("Relay-Fehler")
                                .to_owned();
                            let _ = events_tx.send(RemoteClientEvent::Status(
                                RemoteClientStatus::Error { message: msg },
                            ));
                            return;
                        }
                        _ => {}
                    }
                    continue;
                }
                handle_host_msg(&parsed, &mut host, "lan", &events_tx);
            }
            Ok(Message::Close(_)) => {
                if shared_gen.load(Ordering::SeqCst) == generation {
                    let _ =
                        events_tx.send(RemoteClientEvent::Status(RemoteClientStatus::Disconnected));
                }
                return;
            }
            Ok(_) => {}
            Err(tungstenite::Error::Io(ref err))
                if matches!(err.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(err) => {
                if shared_gen.load(Ordering::SeqCst) == generation {
                    let _ = events_tx.send(RemoteClientEvent::Status(RemoteClientStatus::Error {
                        message: format!("Verbindung unterbrochen: {err}"),
                    }));
                }
                return;
            }
        }
    }
    let _ = socket.close(None);
}

fn handle_host_msg(
    msg: &Value,
    host: &mut SavedRemoteHost,
    via: &str,
    events_tx: &mpsc::Sender<RemoteClientEvent>,
) {
    match msg["type"].as_str().unwrap_or_default() {
        "welcome" => {
            let name = msg["hostName"].as_str().unwrap_or("Quorum Host").to_owned();
            if let Some(tok) = msg["token"].as_str()
                && !tok.is_empty()
            {
                host.token = Some(tok.to_owned());
            }
            host.host_name = Some(name.clone());
            host.label = name.clone();
            host.last_connected_at = Some(
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_or(0, |d| d.as_millis() as u64),
            );
            let _ = events_tx.send(RemoteClientEvent::ProfileUpdated(host.clone()));
            let _ = events_tx.send(RemoteClientEvent::Status(RemoteClientStatus::Connected {
                host_name: name,
                via: via.to_owned(),
            }));
        }
        "pair_pending" => {
            let confirm_code = msg["confirmCode"].as_str().unwrap_or("------").to_owned();
            let host_name = msg["hostName"].as_str().unwrap_or("Quorum Host").to_owned();
            let _ = events_tx.send(RemoteClientEvent::Status(
                RemoteClientStatus::PendingConfirm {
                    confirm_code,
                    host_name,
                },
            ));
        }
        "state" => {
            if let Some(snapshot) = msg.get("snapshot").or_else(|| msg.get("state")) {
                let _ = events_tx.send(RemoteClientEvent::State(snapshot.clone()));
            }
        }
        "error" => {
            let message = msg["message"]
                .as_str()
                .unwrap_or("Remote-Fehler")
                .to_owned();
            let _ = events_tx.send(RemoteClientEvent::Status(RemoteClientStatus::Error {
                message,
            }));
        }
        _ => {}
    }
}

pub fn parse_direct_target(raw: &str) -> Result<(String, u16), String> {
    let trimmed = raw
        .trim()
        .trim_start_matches("ws://")
        .trim_start_matches("wss://")
        .trim_start_matches("http://")
        .trim_start_matches("https://")
        .trim_end_matches('/');
    if trimmed.is_empty() {
        return Err("Host-Adresse fehlt.".to_owned());
    }
    if let Some((host, port_str)) = trimmed.rsplit_once(':')
        && !host.contains(':')
        && let Ok(port) = port_str.parse::<u16>()
        && port > 0
    {
        return Ok((host.to_owned(), port));
    }
    Ok((trimmed.to_owned(), 4889))
}

fn build_ws_url(mode: &RemoteClientMode) -> Result<String, String> {
    match mode {
        RemoteClientMode::Direct { host, port } => {
            let clean = host.trim();
            if clean.is_empty() || *port == 0 {
                return Err("Ungültige LAN-Adresse oder Port.".to_owned());
            }
            Ok(format!("ws://{clean}:{port}"))
        }
        RemoteClientMode::Relay { url, code } => {
            let clean_url = url.trim();
            if clean_url.is_empty() || code.trim().is_empty() {
                return Err("Relay-URL und Relay-Code erforderlich.".to_owned());
            }
            if !clean_url.starts_with("ws://") && !clean_url.starts_with("wss://") {
                return Err("Relay-URL muss mit ws:// oder wss:// beginnen.".to_owned());
            }
            Ok(clean_url.to_owned())
        }
    }
}

fn mode_label(mode: &RemoteClientMode) -> String {
    match mode {
        RemoteClientMode::Direct { host, port } => format!("{host}:{port}"),
        RemoteClientMode::Relay { code, .. } => format!("Relay {code}"),
    }
}

fn default_device_name() -> String {
    let host = std::env::var("HOSTNAME")
        .or_else(|_| std::env::var("USER"))
        .unwrap_or_else(|_| "terminal".to_owned());
    format!("quorum-cli ({host})")
}

fn saved_hosts_path() -> PathBuf {
    data_directory()
        .unwrap_or_else(|_| std::env::temp_dir().join("quorum"))
        .join("remote-hosts.json")
}

fn load_saved_hosts() -> Vec<SavedRemoteHost> {
    let path = saved_hosts_path();
    let Ok(raw) = fs::read_to_string(path) else {
        return Vec::new();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

fn persist_saved_hosts(hosts: &[SavedRemoteHost]) {
    let path = saved_hosts_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(raw) = serde_json::to_string_pretty(hosts) {
        let _ = fs::write(path, raw);
    }
}
