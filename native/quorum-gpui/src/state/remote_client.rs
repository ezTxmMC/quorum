use crate::state::queue::EventSender;
use quorum_core::archive::data_directory;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    fs,
    io::{self, ErrorKind},
    net::{SocketAddr, TcpStream, ToSocketAddrs},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tungstenite::{
    HandshakeError, Message, WebSocket, client::IntoClientRequest, client_tls_with_config,
    protocol::WebSocketConfig, stream::MaybeTlsStream,
};
use uuid::Uuid;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(8);
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
const KEEPALIVE_INTERVAL: Duration = Duration::from_secs(20);
const LIVENESS_TIMEOUT: Duration = Duration::from_secs(75);
const IDLE_POLL_INTERVAL: Duration = Duration::from_millis(15);
const STABLE_SESSION_THRESHOLD: Duration = Duration::from_secs(10);
const MAX_BACKOFF_SECS: u64 = 15;
const MAX_WS_FRAME_BYTES: usize = 64 * 1024 * 1024;
const MAX_WS_MESSAGE_BYTES: usize = 64 * 1024 * 1024;
const MAX_WS_REDIRECTS: u8 = 3;

type ClientWebSocket = WebSocket<MaybeTlsStream<TcpStream>>;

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
        detail: Option<String>,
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
            detail: None,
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
                stable,
                reason,
            } => {
                if was_authenticated {
                    had_connected = true;
                    // Clear one-time pairing credentials now that a trusted token is active.
                    if host.token.is_some() {
                        pairing_code = None;
                        pairing_password = None;
                    }
                }
                // Only reset retry backoff if the session remained healthy long enough to avoid
                // tight 1-second reconnect loops when a post-auth error drops immediately.
                if stable {
                    backoff_secs = 1;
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
                    detail: Some(reason),
                }));
                let wait_until = Instant::now() + Duration::from_secs(backoff_secs);
                while Instant::now() < wait_until {
                    if shared_gen.load(Ordering::SeqCst) != generation {
                        return;
                    }
                    thread::sleep(Duration::from_millis(200));
                }
                backoff_secs = (backoff_secs * 2).min(MAX_BACKOFF_SECS);
            }
        }
    }
}

enum SessionEnd {
    DisconnectedByUser,
    AuthDenied,
    Dropped {
        was_authenticated: bool,
        stable: bool,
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

fn remote_ws_config() -> WebSocketConfig {
    WebSocketConfig::default()
        .max_message_size(Some(MAX_WS_MESSAGE_BYTES))
        .max_frame_size(Some(MAX_WS_FRAME_BYTES))
}

fn connect_tcp_with_timeout(addrs: &[SocketAddr], url: &str) -> Result<TcpStream, String> {
    let mut last_err: Option<io::Error> = None;
    for addr in addrs {
        match TcpStream::connect_timeout(addr, CONNECT_TIMEOUT) {
            Ok(stream) => return Ok(stream),
            Err(err) => last_err = Some(err),
        }
    }
    match last_err {
        Some(err) => Err(format!("Verbindung zu {url} fehlgeschlagen: {err}")),
        None => Err(format!("Keine erreichbare Adresse für {url} gefunden.")),
    }
}

fn configure_nonblocking_socket(socket: &mut ClientWebSocket) {
    let tcp = match socket.get_mut() {
        MaybeTlsStream::Plain(tcp) => tcp,
        MaybeTlsStream::Rustls(tls) => tls.get_mut(),
        _ => return,
    };
    // Nonblocking I/O yields WouldBlock consistently on Linux, macOS and Windows, which both
    // rustls::complete_io and tungstenite::read handle natively (unlike SO_RCVTIMEO TimedOut).
    let _ = tcp.set_read_timeout(None);
    let _ = tcp.set_write_timeout(None);
    let _ = tcp.set_nodelay(true);
    let _ = tcp.set_nonblocking(true);
}

fn connect_websocket(url: &str) -> Result<ClientWebSocket, String> {
    let mut current_url = url.to_owned();
    let config = remote_ws_config();

    for attempt in 0..=MAX_WS_REDIRECTS {
        let request = current_url
            .as_str()
            .into_client_request()
            .map_err(|e| format!("Ungültige WebSocket-URL: {e}"))?;
        let uri = request.uri();
        let is_tls = uri
            .scheme_str()
            .is_some_and(|s| s.eq_ignore_ascii_case("wss"));
        let raw_host = uri
            .host()
            .ok_or_else(|| format!("Kein Hostname in {current_url}."))?;
        let host = raw_host
            .strip_prefix('[')
            .and_then(|s| s.strip_suffix(']'))
            .unwrap_or(raw_host);
        let port = uri.port_u16().unwrap_or(if is_tls { 443 } else { 80 });
        let addrs: Vec<SocketAddr> = (host, port)
            .to_socket_addrs()
            .map_err(|e| format!("Host {host} nicht auflösbar: {e}"))?
            .collect();
        let stream = connect_tcp_with_timeout(&addrs, &current_url)?;
        let _ = stream.set_nodelay(true);
        let _ = stream.set_read_timeout(Some(HANDSHAKE_TIMEOUT));
        let _ = stream.set_write_timeout(Some(HANDSHAKE_TIMEOUT));

        match client_tls_with_config(request, stream, Some(config), None) {
            Ok((mut socket, _)) => {
                configure_nonblocking_socket(&mut socket);
                return Ok(socket);
            }
            Err(HandshakeError::Failure(tungstenite::Error::Http(res)))
                if res.status().is_redirection() && attempt < MAX_WS_REDIRECTS =>
            {
                let Some(loc) = res
                    .headers()
                    .get("Location")
                    .and_then(|v| v.to_str().ok())
                    .filter(|s| !s.is_empty())
                else {
                    return Err(format!("Redirect ohne Ziel von {current_url}."));
                };
                current_url = loc.to_owned();
            }
            Err(HandshakeError::Failure(err)) => {
                return Err(format!("Verbindung zu {current_url} fehlgeschlagen: {err}"));
            }
            Err(HandshakeError::Interrupted(_)) => {
                return Err(format!("Handshake mit {current_url} unterbrochen."));
            }
        }
    }
    Err(format!("Zu viele Weiterleitungen für {url}."))
}

fn is_transient_io(err: &io::Error) -> bool {
    matches!(
        err.kind(),
        ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted
    )
}

fn drive_writes(
    socket: &mut ClientWebSocket,
    pending_writes: &mut VecDeque<Message>,
    needs_flush: &mut bool,
) -> Result<bool, String> {
    let mut progressed = false;
    if *needs_flush {
        match socket.flush() {
            Ok(()) => {
                *needs_flush = false;
                progressed = true;
            }
            Err(tungstenite::Error::Io(err)) if is_transient_io(&err) => {
                return Ok(progressed);
            }
            Err(err) => return Err(format!("Senden fehlgeschlagen: {err}")),
        }
    }

    while let Some(msg) = pending_writes.pop_front() {
        match socket.write(msg) {
            Ok(()) => {
                *needs_flush = true;
                progressed = true;
            }
            Err(tungstenite::Error::WriteBufferFull(unsent)) => {
                pending_writes.push_front(unsent);
                *needs_flush = true;
                return Ok(progressed);
            }
            Err(tungstenite::Error::Io(err)) if is_transient_io(&err) => {
                // Frame bytes are already queued in tungstenite's out_buffer; retry flush later.
                *needs_flush = true;
                return Ok(progressed);
            }
            Err(err) => return Err(format!("Senden fehlgeschlagen: {err}")),
        }
    }

    if *needs_flush {
        match socket.flush() {
            Ok(()) => {
                *needs_flush = false;
                progressed = true;
            }
            Err(tungstenite::Error::Io(err)) if is_transient_io(&err) => {}
            Err(err) => return Err(format!("Senden fehlgeschlagen: {err}")),
        }
    }

    Ok(progressed)
}

fn session_dropped(authenticated_at: Option<Instant>, reason: String) -> SessionEnd {
    SessionEnd::Dropped {
        was_authenticated: authenticated_at.is_some(),
        stable: authenticated_at.is_some_and(|t| t.elapsed() >= STABLE_SESSION_THRESHOLD),
        reason,
    }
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

    // Discard stale commands queued before a reconnect so they cannot arrive ahead of `hello`.
    while out_rx.try_recv().is_ok() {}

    let mut socket = match connect_websocket(url) {
        Ok(ws) => ws,
        Err(reason) => return session_dropped(None, reason),
    };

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

    let mut pending_writes: VecDeque<Message> = VecDeque::new();
    let mut needs_flush = false;
    if let RemoteClientMode::Relay { code, .. } = &host.mode {
        let join = json!({
            "type": "client_join",
            "code": code,
            "device_name": host.device_name,
        });
        pending_writes.push_back(Message::Text(join.to_string().into()));
    } else {
        pending_writes.push_back(Message::Text(hello.to_string().into()));
    }

    let mut last_ping = Instant::now();
    let mut last_inbound = Instant::now();
    let mut authenticated_at: Option<Instant> = None;

    while shared_gen.load(Ordering::SeqCst) == generation {
        if authenticated_at.is_some() {
            while let Ok(wire) = out_rx.try_recv() {
                pending_writes.push_back(Message::Text(wire.to_string().into()));
            }
            if last_ping.elapsed() >= KEEPALIVE_INTERVAL {
                last_ping = Instant::now();
                if is_relay {
                    let relay_ping = json!({ "type": "ping" });
                    let host_ping = json!({ "type": "relay_send", "payload": { "type": "ping" } });
                    pending_writes.push_back(Message::Text(relay_ping.to_string().into()));
                    pending_writes.push_back(Message::Text(host_ping.to_string().into()));
                } else {
                    let ping = json!({ "type": "ping" });
                    pending_writes.push_back(Message::Text(ping.to_string().into()));
                }
            }
            if last_inbound.elapsed() >= LIVENESS_TIMEOUT {
                let _ = socket.close(None);
                return session_dropped(
                    authenticated_at,
                    "Verbindung unterbrochen (keine Antwort vom Host).".to_owned(),
                );
            }
        }

        let wrote = match drive_writes(&mut socket, &mut pending_writes, &mut needs_flush) {
            Ok(progressed) => progressed,
            Err(reason) => return session_dropped(authenticated_at, reason),
        };

        let mut read_any = false;
        loop {
            if shared_gen.load(Ordering::SeqCst) != generation {
                break;
            }
            match socket.read() {
                Ok(Message::Text(text)) => {
                    read_any = true;
                    last_inbound = Instant::now();
                    let Ok(parsed) = serde_json::from_str::<Value>(&text) else {
                        continue;
                    };
                    let msg_type = parsed["type"].as_str().unwrap_or_default();
                    if is_relay {
                        match msg_type {
                            "client_joined" => {
                                let wire =
                                    json!({ "type": "relay_send", "payload": hello.clone() });
                                pending_writes.push_back(Message::Text(wire.to_string().into()));
                                if let Err(reason) =
                                    drive_writes(&mut socket, &mut pending_writes, &mut needs_flush)
                                {
                                    return session_dropped(authenticated_at, reason);
                                }
                            }
                            "relay_error" => {
                                let message = parsed["message"]
                                    .as_str()
                                    .unwrap_or("Relay-Fehler.")
                                    .to_owned();
                                return session_dropped(authenticated_at, message);
                            }
                            "relay_host_left" => {
                                return session_dropped(
                                    authenticated_at,
                                    "Desktop-Host hat den Relay verlassen.".to_owned(),
                                );
                            }
                            "relay_message" => {
                                if let Some(inner) = parsed.get("payload") {
                                    if inner["type"].as_str() == Some("auth_ok") {
                                        authenticated_at.get_or_insert_with(Instant::now);
                                        last_ping = Instant::now();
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
                        authenticated_at.get_or_insert_with(Instant::now);
                        last_ping = Instant::now();
                    }
                    if handle_host_payload(&parsed, host, false, events_tx) {
                        return SessionEnd::AuthDenied;
                    }
                }
                Ok(Message::Ping(_)) => {
                    read_any = true;
                    last_inbound = Instant::now();
                    // Flush tungstenite's automatically queued Pong immediately.
                    needs_flush = true;
                    if let Err(reason) =
                        drive_writes(&mut socket, &mut pending_writes, &mut needs_flush)
                    {
                        return session_dropped(authenticated_at, reason);
                    }
                }
                Ok(Message::Pong(_) | Message::Binary(_) | Message::Frame(_)) => {
                    read_any = true;
                    last_inbound = Instant::now();
                }
                Ok(Message::Close(frame)) => {
                    let detail = frame
                        .as_ref()
                        .map(|f| f.reason.as_str().trim())
                        .filter(|s| !s.is_empty());
                    let reason = match detail {
                        Some(msg) => format!("Verbindung wurde geschlossen ({msg})."),
                        None => "Verbindung wurde geschlossen.".to_owned(),
                    };
                    return session_dropped(authenticated_at, reason);
                }
                Err(tungstenite::Error::Io(io_err)) if is_transient_io(&io_err) => break,
                Err(error) => {
                    return session_dropped(
                        authenticated_at,
                        format!("Verbindung getrennt: {error}"),
                    );
                }
            }
        }

        if !wrote && !read_any {
            thread::sleep(IDLE_POLL_INTERVAL);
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
    use crate::state::queue::event_channel;
    use std::net::TcpListener;
    use std::task::{Context, Poll, Waker};
    use tungstenite::accept_with_config;

    fn drain_events_until(
        rx: &crate::state::queue::EventReceiver<RemoteClientEvent>,
        timeout: Duration,
        mut pred: impl FnMut(&[RemoteClientEvent]) -> bool,
    ) -> Vec<RemoteClientEvent> {
        let mut cx = Context::from_waker(Waker::noop());
        let mut all = Vec::new();
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            let mut fut = Box::pin(rx.recv_batch());
            if let Poll::Ready(Some(batch)) = fut.as_mut().poll(&mut cx) {
                all.extend(batch);
                if pred(&all) {
                    break;
                }
            } else {
                thread::sleep(Duration::from_millis(15));
            }
        }
        all
    }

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

    #[test]
    fn stays_connected_across_large_state_ping_and_commands() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server_done = Arc::new(AtomicU64::new(0));
        let server_flag = Arc::clone(&server_done);

        let server = thread::spawn(move || {
            let (tcp, _) = listener.accept().unwrap();
            let mut ws = accept_with_config(tcp, Some(remote_ws_config())).unwrap();
            let hello = ws.read().unwrap();
            assert!(matches!(hello, Message::Text(_)));

            ws.send(Message::Text(
                json!({
                    "type": "auth_ok",
                    "token": "0123456789abcdef0123456789abcdef",
                    "deviceId": "dev-1",
                    "hostName": "BigHost",
                })
                .to_string()
                .into(),
            ))
            .unwrap();

            // Send an 18 MiB state frame (exceeds tungstenite's default 16 MiB frame cap).
            let large_blob = "x".repeat(18 * 1024 * 1024);
            ws.send(Message::Text(
                json!({
                    "type": "state",
                    "state": {
                        "hostName": "BigHost",
                        "selectedSessionId": "s1",
                        "sessions": [{ "id": "s1", "title": "Huge" }],
                        "selectedDetail": { "id": "s1", "blob": large_blob },
                    }
                })
                .to_string()
                .into(),
            ))
            .unwrap();

            // Send a protocol Ping and wait for both Pong and select_session from client.
            ws.send(Message::Ping(b"hb".to_vec().into())).unwrap();
            let mut got_pong = false;
            let mut got_select = false;
            while !(got_pong && got_select) {
                match ws.read().unwrap() {
                    Message::Pong(data) if data.as_ref() == b"hb" => got_pong = true,
                    Message::Text(txt) => {
                        let v: Value = serde_json::from_str(&txt).unwrap();
                        if v["type"] == "select_session" && v["sessionId"] == "s2" {
                            got_select = true;
                        }
                    }
                    _ => {}
                }
            }
            server_flag.store(1, Ordering::SeqCst);
            let _ = ws.close(None);
        });

        let (tx, rx) = event_channel();
        let (out_tx, out_rx) = mpsc::channel();
        let shared_gen = Arc::new(AtomicU64::new(1));
        let host = SavedRemoteHost {
            id: "test-host".to_owned(),
            label: "BigHost".to_owned(),
            mode: RemoteClientMode::Direct {
                host: "127.0.0.1".to_owned(),
                port,
            },
            device_name: "TestDesktop".to_owned(),
            token: Some("0123456789abcdef0123456789abcdef".to_owned()),
            host_name: Some("BigHost".to_owned()),
            last_connected_at: None,
        };
        let worker_gen = Arc::clone(&shared_gen);
        let url = format!("ws://127.0.0.1:{port}/");
        let worker = thread::spawn(move || {
            run_ws_worker(WsWorkerArgs {
                shared_gen: worker_gen,
                generation: 1,
                url,
                host,
                pairing_code: None,
                pairing_password: None,
                out_rx,
                events_tx: tx,
            });
        });

        let events = drain_events_until(&rx, Duration::from_secs(5), |evs| {
            evs.iter().any(|e| matches!(e, RemoteClientEvent::State(_)))
        });
        assert!(
            events.iter().any(|e| matches!(
                e,
                RemoteClientEvent::Status(RemoteClientStatus::Connected { .. })
            )),
            "expected Connected status"
        );
        assert!(
            !events.iter().any(|e| matches!(
                e,
                RemoteClientEvent::Status(RemoteClientStatus::Connecting { .. })
            )),
            "must not drop into retry loop on 18 MiB frame"
        );

        out_tx
            .send(json!({ "type": "select_session", "sessionId": "s2" }))
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while server_done.load(Ordering::SeqCst) == 0 && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(15));
        }
        assert_eq!(server_done.load(Ordering::SeqCst), 1);

        shared_gen.fetch_add(1, Ordering::SeqCst);
        let _ = worker.join();
        let _ = server.join();
    }

    #[test]
    fn rapid_post_auth_drop_escalates_backoff_and_surfaces_reason() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();

        let server = thread::spawn(move || {
            for _ in 0..2 {
                let (tcp, _) = listener.accept().unwrap();
                let mut ws = accept_with_config(tcp, Some(remote_ws_config())).unwrap();
                let _ = ws.read().unwrap();
                ws.send(Message::Text(
                    json!({
                        "type": "auth_ok",
                        "token": "0123456789abcdef0123456789abcdef",
                        "deviceId": "dev-2",
                        "hostName": "FlakyHost",
                    })
                    .to_string()
                    .into(),
                ))
                .unwrap();
                let _ = ws.close(Some(tungstenite::protocol::CloseFrame {
                    code: tungstenite::protocol::frame::coding::CloseCode::Normal,
                    reason: "host restarted".into(),
                }));
            }
        });

        let (tx, rx) = event_channel();
        let (_out_tx, out_rx) = mpsc::channel();
        let shared_gen = Arc::new(AtomicU64::new(1));
        let host = SavedRemoteHost {
            id: "flaky-host".to_owned(),
            label: "FlakyHost".to_owned(),
            mode: RemoteClientMode::Direct {
                host: "127.0.0.1".to_owned(),
                port,
            },
            device_name: "TestDesktop".to_owned(),
            token: Some("0123456789abcdef0123456789abcdef".to_owned()),
            host_name: Some("FlakyHost".to_owned()),
            last_connected_at: None,
        };
        let worker_gen = Arc::clone(&shared_gen);
        let url = format!("ws://127.0.0.1:{port}/");
        let worker = thread::spawn(move || {
            run_ws_worker(WsWorkerArgs {
                shared_gen: worker_gen,
                generation: 1,
                url,
                host,
                pairing_code: None,
                pairing_password: None,
                out_rx,
                events_tx: tx,
            });
        });

        let events = drain_events_until(&rx, Duration::from_secs(5), |evs| {
            evs.iter()
                .filter(|e| {
                    matches!(
                        e,
                        RemoteClientEvent::Status(RemoteClientStatus::Connecting { .. })
                    )
                })
                .count()
                >= 2
        });
        shared_gen.fetch_add(1, Ordering::SeqCst);
        let _ = worker.join();
        let _ = server.join();

        let retries: Vec<(&str, Option<&str>)> = events
            .iter()
            .filter_map(|e| match e {
                RemoteClientEvent::Status(RemoteClientStatus::Connecting { label, detail }) => {
                    Some((label.as_str(), detail.as_deref()))
                }
                _ => None,
            })
            .collect();
        assert!(
            retries.len() >= 2,
            "expected 2 retry events, got {retries:?}"
        );
        assert!(retries[0].0.contains("Retry in 1s"), "got {:?}", retries[0]);
        assert!(
            retries[0].1.is_some_and(|d| d.contains("host restarted")),
            "expected close reason in detail, got {:?}",
            retries[0]
        );
        assert!(
            retries[1].0.contains("Retry in 2s"),
            "rapid post-auth drop must escalate backoff instead of looping at 1s: {:?}",
            retries[1]
        );
    }
}
