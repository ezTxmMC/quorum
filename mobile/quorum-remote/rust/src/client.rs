use crate::{
    protocol::{
        AppSettings, ConnectRequest, ConnectionMode, ConnectionStatus, EngineSnapshot,
        SavedProfile, UpdateState, build_direct_ws_url, normalize_code, normalize_relay_url,
    },
    storage::ProfileStore,
    updater,
};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::{
    sync::{RwLock, broadcast, mpsc},
    task::JoinHandle,
};
use tokio_tungstenite::{
    connect_async_with_config,
    tungstenite::{Message, protocol::WebSocketConfig},
};

const MAX_MOBILE_WS_FRAME_BYTES: usize = 64 * 1024 * 1024;
const MAX_MOBILE_WS_MESSAGE_BYTES: usize = 64 * 1024 * 1024;

struct InnerState {
    status: ConnectionStatus,
    profile: Option<SavedProfile>,
    remote: Option<Value>,
    settings: AppSettings,
    update: UpdateState,
    outbound: Option<mpsc::UnboundedSender<Value>>,
    active_task: Option<JoinHandle<()>>,
}

pub struct RemoteEngine {
    store: ProfileStore,
    app_version: String,
    version_code: i32,
    state: RwLock<InnerState>,
    updates: broadcast::Sender<String>,
    generation: AtomicU64,
}

impl RemoteEngine {
    pub fn new(data_dir: &Path) -> Arc<Self> {
        Self::new_with_version(data_dir, "1.0.0".to_owned(), 1)
    }

    pub fn new_with_version(data_dir: &Path, app_version: String, version_code: i32) -> Arc<Self> {
        // pureline-ignore PL-RS-020: ring avoids aws-lc-rs CMake/NASM toolchains on Android NDK.
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        let store = ProfileStore::new(data_dir);
        let profile = store.load();
        let settings = store.load_settings(&app_version);
        let (updates, _) = broadcast::channel(64);
        Arc::new(Self {
            store,
            app_version,
            version_code,
            state: RwLock::new(InnerState {
                status: ConnectionStatus::Disconnected,
                profile,
                remote: None,
                settings,
                update: UpdateState::Idle,
                outbound: None,
                active_task: None,
            }),
            updates,
            generation: AtomicU64::new(0),
        })
    }

    pub fn subscribe(&self) -> broadcast::Receiver<String> {
        self.updates.subscribe()
    }

    pub async fn snapshot(&self) -> EngineSnapshot {
        let guard = self.state.read().await;
        EngineSnapshot {
            status: guard.status.clone(),
            profile: guard.profile.clone(),
            remote: guard.remote.clone(),
            settings: guard.settings.clone(),
            app_version: self.app_version.clone(),
            version_code: self.version_code,
            update: guard.update.clone(),
        }
    }

    pub async fn update_settings(&self, next: AppSettings) {
        self.store.save_settings(&next);
        {
            let mut guard = self.state.write().await;
            guard.settings = next;
        }
        self.notify().await;
    }

    pub async fn clear_profile(&self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
        self.store.clear_profile();
        {
            let mut guard = self.state.write().await;
            if let Some(handle) = guard.active_task.take() {
                handle.abort();
            }
            guard.outbound = None;
            guard.remote = None;
            guard.profile = None;
            guard.status = ConnectionStatus::Disconnected;
        }
        self.notify().await;
    }

    pub async fn check_updates(self: &Arc<Self>, channel_override: Option<String>) -> UpdateState {
        let channel = {
            let mut guard = self.state.write().await;
            if matches!(guard.update, UpdateState::Downloading { .. }) {
                return guard.update.clone();
            }
            let ch = channel_override.unwrap_or_else(|| guard.settings.update_channel.clone());
            guard.update = UpdateState::Checking;
            ch
        };
        self.notify().await;

        let next = match updater::check_for_update(&self.app_version, &channel).await {
            Ok(Some(release)) => UpdateState::Available { release },
            Ok(None) => UpdateState::UpToDate {
                checked_at: now_unix_ms(),
            },
            Err(message) => UpdateState::Error { message },
        };

        {
            let mut guard = self.state.write().await;
            guard.update = next.clone();
        }
        self.notify().await;
        next
    }

    pub async fn download_update(self: &Arc<Self>) -> Result<String, String> {
        let release = {
            let guard = self.state.read().await;
            match &guard.update {
                UpdateState::Available { release } => release.clone(),
                UpdateState::Ready { file_name, .. } => return Ok(file_name.clone()),
                UpdateState::Downloading { .. } => {
                    return Err("Download läuft bereits.".to_owned());
                }
                _ => return Err("Kein Update zum Herunterladen verfügbar.".to_owned()),
            }
        };

        {
            let mut guard = self.state.write().await;
            guard.update = UpdateState::Downloading {
                release: release.clone(),
                downloaded_bytes: 0,
                total_bytes: release.asset_size,
                percent: 0,
            };
        }
        self.notify().await;

        let (progress_tx, mut progress_rx) = mpsc::unbounded_channel::<(u64, u64)>();
        let engine_progress = Arc::clone(self);
        let release_progress = release.clone();
        let progress_task = tokio::spawn(async move {
            let mut last_sent = Instant::now() - Duration::from_secs(1);
            let mut last_pct = 255u8;
            while let Some((done, total)) = progress_rx.recv().await {
                let pct = done
                    .saturating_mul(100)
                    .checked_div(total)
                    .unwrap_or(0)
                    .min(100) as u8;
                if pct != last_pct
                    && (last_sent.elapsed() >= Duration::from_millis(120) || pct == 100)
                {
                    last_sent = Instant::now();
                    last_pct = pct;
                    {
                        let mut guard = engine_progress.state.write().await;
                        guard.update = UpdateState::Downloading {
                            release: release_progress.clone(),
                            downloaded_bytes: done,
                            total_bytes: total,
                            percent: pct,
                        };
                    }
                    engine_progress.notify().await;
                }
            }
        });

        let result =
            updater::download_update_apk(self.store.data_dir(), &release, |done, total| {
                let _ = progress_tx.send((done, total));
            })
            .await;
        drop(progress_tx);
        let _ = progress_task.await;

        match result {
            Ok(file_name) => {
                {
                    let mut guard = self.state.write().await;
                    guard.update = UpdateState::Ready {
                        release,
                        file_name: file_name.clone(),
                    };
                }
                self.notify().await;
                Ok(file_name)
            }
            Err(message) => {
                {
                    let mut guard = self.state.write().await;
                    guard.update = UpdateState::Error {
                        message: message.clone(),
                    };
                }
                self.notify().await;
                Err(message)
            }
        }
    }

    pub async fn auto_connect(self: &Arc<Self>) {
        let saved = {
            let guard = self.state.read().await;
            guard.profile.clone()
        };
        let Some(profile) = saved else {
            return;
        };
        if profile.token.is_none() {
            return;
        }
        let _ = self
            .connect(ConnectRequest {
                mode: profile.mode,
                device_name: profile.device_name,
                code: None,
                password: None,
                token: profile.token,
            })
            .await;
    }

    pub async fn connect(self: &Arc<Self>, request: ConnectRequest) -> Result<(), String> {
        let url = match &request.mode {
            ConnectionMode::Direct { host, port } => build_direct_ws_url(host, *port)?,
            ConnectionMode::Relay { url, code } => {
                if normalize_code(code).len() < 4 {
                    return Err("Bitte einen gültigen Relay-Code eingeben.".to_owned());
                }
                normalize_relay_url(url)?
            }
        };

        let generation = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        let device_name = if request.device_name.trim().is_empty() {
            "Android".to_owned()
        } else {
            request.device_name.trim().to_owned()
        };

        let saved = {
            let mut guard = self.state.write().await;
            if let Some(handle) = guard.active_task.take() {
                handle.abort();
            }
            guard.outbound = None;
            let reuse_token = request.token.clone().or_else(|| {
                guard
                    .profile
                    .as_ref()
                    .filter(|existing| existing.mode == request.mode)
                    .and_then(|existing| existing.token.clone())
            });
            let next_profile = SavedProfile {
                mode: request.mode.clone(),
                device_name: device_name.clone(),
                token: reuse_token,
                host_name: guard
                    .profile
                    .as_ref()
                    .and_then(|existing| existing.host_name.clone()),
            };
            guard.profile = Some(next_profile.clone());
            guard.status = ConnectionStatus::Connecting {
                label: match &request.mode {
                    ConnectionMode::Direct { host, port } => format!("{host}:{port}"),
                    ConnectionMode::Relay { code, .. } => format!("Relay · {code}"),
                },
            };
            next_profile
        };

        self.store.save(&saved);
        self.notify().await;

        let engine = Arc::clone(self);
        let code = request.code.clone();
        let password = request.password.filter(|value| !value.is_empty());
        let handle = tokio::spawn(async move {
            engine
                .run_loop(generation, url, saved, code, password)
                .await;
        });

        let mut guard = self.state.write().await;
        if self.generation.load(Ordering::SeqCst) == generation {
            guard.active_task = Some(handle);
        } else {
            handle.abort();
        }
        Ok(())
    }

    pub async fn disconnect(&self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
        {
            let mut guard = self.state.write().await;
            if let Some(handle) = guard.active_task.take() {
                handle.abort();
            }
            guard.outbound = None;
            guard.remote = None;
            guard.status = ConnectionStatus::Disconnected;
        }
        self.notify().await;
    }

    pub async fn select_session(&self, session_id: String) -> Result<(), String> {
        self.send_payload(json!({
            "type": "select_session",
            "sessionId": session_id,
        }))
        .await
    }

    pub async fn send_command(&self, command: Value) -> Result<(), String> {
        self.send_payload(json!({
            "type": "command",
            "command": command,
        }))
        .await
    }

    async fn send_payload(&self, payload: Value) -> Result<(), String> {
        let sender = {
            let guard = self.state.read().await;
            guard.outbound.clone()
        };
        let Some(tx) = sender else {
            return Err("Nicht mit Quorum Desktop verbunden.".to_owned());
        };
        tx.send(payload)
            .map_err(|_| "Verbindung wurde getrennt.".to_owned())
    }

    async fn run_loop(
        self: Arc<Self>,
        generation: u64,
        url: String,
        mut profile: SavedProfile,
        mut pairing_code: Option<String>,
        mut pairing_password: Option<String>,
    ) {
        let mut backoff_ms = 1500u64;
        loop {
            if self.generation.load(Ordering::SeqCst) != generation {
                return;
            }
            let hello_code = match &profile.mode {
                ConnectionMode::Relay { code, .. } => {
                    pairing_code.take().or_else(|| Some(code.clone()))
                }
                ConnectionMode::Direct { .. } => pairing_code.take(),
            };
            let hello_password = pairing_password.take();
            match self
                .run_ws_session(generation, &url, &mut profile, hello_code, hello_password)
                .await
            {
                LoopOutcome::Stop => return,
                LoopOutcome::Denied(reason) => {
                    profile.token = None;
                    self.set_profile_and_status(
                        generation,
                        Some(profile.clone()),
                        ConnectionStatus::Error { message: reason },
                    )
                    .await;
                    return;
                }
                LoopOutcome::Retry(message) => {
                    if self.generation.load(Ordering::SeqCst) != generation {
                        return;
                    }
                    self.set_status(generation, ConnectionStatus::Error { message })
                        .await;
                    // Nur automatisch neu verbinden, wenn bereits ein gültiges Token existiert.
                    if profile.token.is_none() {
                        return;
                    }
                    tokio::time::sleep(Duration::from_millis(backoff_ms)).await;
                    backoff_ms = (backoff_ms * 2).min(8000);
                }
            }
        }
    }

    async fn run_ws_session(
        &self,
        generation: u64,
        url: &str,
        profile: &mut SavedProfile,
        hello_code: Option<String>,
        hello_password: Option<String>,
    ) -> LoopOutcome {
        let ws_config = WebSocketConfig::default()
            .max_message_size(Some(MAX_MOBILE_WS_MESSAGE_BYTES))
            .max_frame_size(Some(MAX_MOBILE_WS_FRAME_BYTES));
        let connected = tokio::time::timeout(
            Duration::from_secs(12),
            connect_async_with_config(url, Some(ws_config), true),
        )
        .await;
        let ws = match connected {
            Ok(Ok((stream, _))) => stream,
            Ok(Err(error)) => {
                return LoopOutcome::Retry(format!("Verbindung fehlgeschlagen: {error}"));
            }
            Err(_) => return LoopOutcome::Retry("Zeitüberschreitung beim Verbinden.".to_owned()),
        };

        let is_relay = matches!(profile.mode, ConnectionMode::Relay { .. });
        let (mut ws_tx, mut ws_rx) = ws.split();
        let (raw_tx, mut raw_rx) = mpsc::unbounded_channel::<String>();
        let (cmd_tx, mut cmd_rx) = mpsc::unbounded_channel::<Value>();

        let writer_raw = raw_tx.clone();
        let forwarder = tokio::spawn(async move {
            while let Some(payload) = cmd_rx.recv().await {
                let wire = if is_relay {
                    json!({ "type": "relay_send", "payload": payload })
                } else {
                    payload
                };
                if writer_raw.send(wire.to_string()).is_err() {
                    break;
                }
            }
        });

        let writer = tokio::spawn(async move {
            let mut heartbeat = tokio::time::interval(Duration::from_secs(20));
            heartbeat.tick().await;
            loop {
                tokio::select! {
                    item = raw_rx.recv() => {
                        let Some(text) = item else {
                            break;
                        };
                        if ws_tx.send(Message::Text(text.into())).await.is_err() {
                            break;
                        }
                    }
                    _ = heartbeat.tick() => {
                        if ws_tx.send(Message::Ping(Vec::new().into())).await.is_err() {
                            break;
                        }
                    }
                }
            }
        });

        {
            let mut guard = self.state.write().await;
            if self.generation.load(Ordering::SeqCst) != generation {
                forwarder.abort();
                writer.abort();
                return LoopOutcome::Stop;
            }
            guard.outbound = Some(cmd_tx.clone());
        }

        let hello = json!({
            "type": "hello",
            "deviceName": profile.device_name,
            "token": profile.token,
            "code": hello_code,
            "password": hello_password,
        });

        if let ConnectionMode::Relay { code, .. } = &profile.mode {
            let join = json!({
                "type": "client_join",
                "code": code,
                "device_name": profile.device_name,
            });
            let _ = raw_tx.send(join.to_string());
        } else {
            let _ = cmd_tx.send(hello.clone());
        }

        let outcome = loop {
            if self.generation.load(Ordering::SeqCst) != generation {
                break LoopOutcome::Stop;
            }
            let Some(frame) = ws_rx.next().await else {
                break LoopOutcome::Retry("Verbindung wurde getrennt.".to_owned());
            };
            let text = match frame {
                Ok(Message::Text(body)) => body.to_string(),
                Ok(Message::Close(_)) => {
                    break LoopOutcome::Retry("Verbindung wurde geschlossen.".to_owned());
                }
                Ok(_) => continue,
                Err(error) => break LoopOutcome::Retry(format!("Netzwerkfehler: {error}")),
            };
            let Ok(message) = serde_json::from_str::<Value>(&text) else {
                continue;
            };
            let msg_type = message["type"].as_str().unwrap_or_default();

            if is_relay {
                match msg_type {
                    "client_joined" => {
                        let _ = cmd_tx.send(hello.clone());
                        continue;
                    }
                    "relay_error" => {
                        let reason = message["message"]
                            .as_str()
                            .unwrap_or("Relay-Fehler.")
                            .to_owned();
                        break LoopOutcome::Retry(reason);
                    }
                    "relay_host_left" => {
                        break LoopOutcome::Retry(
                            "Desktop ist nicht mehr mit dem Relay verbunden.".to_owned(),
                        );
                    }
                    "relay_message" => {
                        if let Some(inner) = message.get("payload").cloned()
                            && let Some(stop) = self
                                .handle_host_payload(generation, profile, is_relay, inner)
                                .await
                        {
                            break stop;
                        }
                        continue;
                    }
                    _ => continue,
                }
            }

            if let Some(stop) = self
                .handle_host_payload(generation, profile, false, message)
                .await
            {
                break stop;
            }
        };

        forwarder.abort();
        writer.abort();
        {
            let mut guard = self.state.write().await;
            if self.generation.load(Ordering::SeqCst) == generation {
                guard.outbound = None;
            }
        }
        outcome
    }

    async fn handle_host_payload(
        &self,
        generation: u64,
        profile: &mut SavedProfile,
        via_relay: bool,
        message: Value,
    ) -> Option<LoopOutcome> {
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
                self.set_status(
                    generation,
                    ConnectionStatus::PendingConfirm {
                        confirm_code,
                        host_name,
                    },
                )
                .await;
                None
            }
            "auth_ok" => {
                if let Some(token) = message["token"].as_str() {
                    profile.token = Some(token.to_owned());
                }
                let host_name = message["hostName"]
                    .as_str()
                    .unwrap_or("Quorum Desktop")
                    .to_owned();
                profile.host_name = Some(host_name.clone());
                self.set_profile_and_status(
                    generation,
                    Some(profile.clone()),
                    ConnectionStatus::Connected {
                        host_name,
                        via: if via_relay { "relay" } else { "direct" }.to_owned(),
                    },
                )
                .await;
                None
            }
            "auth_denied" => {
                let reason = message["reason"]
                    .as_str()
                    .unwrap_or("Zugriff wurde abgelehnt.")
                    .to_owned();
                Some(LoopOutcome::Denied(reason))
            }
            "state" => {
                if let Some(remote) = message.get("state").cloned() {
                    {
                        let mut guard = self.state.write().await;
                        if self.generation.load(Ordering::SeqCst) != generation {
                            return Some(LoopOutcome::Stop);
                        }
                        guard.remote = Some(remote);
                    }
                    self.notify().await;
                }
                None
            }
            _ => None,
        }
    }

    async fn set_status(&self, generation: u64, status: ConnectionStatus) {
        {
            let mut guard = self.state.write().await;
            if self.generation.load(Ordering::SeqCst) != generation {
                return;
            }
            guard.status = status;
        }
        self.notify().await;
    }

    async fn set_profile_and_status(
        &self,
        generation: u64,
        profile: Option<SavedProfile>,
        status: ConnectionStatus,
    ) {
        if let Some(ref value) = profile {
            self.store.save(value);
        }
        {
            let mut guard = self.state.write().await;
            if self.generation.load(Ordering::SeqCst) != generation {
                return;
            }
            guard.profile = profile;
            guard.status = status;
        }
        self.notify().await;
    }

    async fn notify(&self) {
        let snap = self.snapshot().await;
        if let Ok(text) = serde_json::to_string(&snap) {
            let _ = self.updates.send(text);
        }
    }
}

fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

enum LoopOutcome {
    Stop,
    Denied(String),
    Retry(String),
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;
    use tokio_tungstenite::accept_async;

    #[tokio::test]
    async fn connects_direct_and_mirrors_state_and_commands() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let port = listener.local_addr().expect("addr").port();

        let (cmd_seen_tx, cmd_seen_rx) = tokio::sync::oneshot::channel::<Value>();
        tokio::spawn(async move {
            let (tcp, _) = listener.accept().await.expect("accept");
            let mut ws = accept_async(tcp).await.expect("ws accept");
            let hello = ws.next().await.expect("hello").expect("frame");
            let hello_json: Value = serde_json::from_str(&hello.to_string()).expect("json");
            assert_eq!(hello_json["type"], "hello");

            ws.send(Message::Text(
                json!({
                    "type": "pair_pending",
                    "confirmCode": "424242",
                    "hostName": "Dev-PC",
                })
                .to_string()
                .into(),
            ))
            .await
            .expect("send pending");

            ws.send(Message::Text(
                json!({
                    "type": "auth_ok",
                    "token": "tok_test_123",
                    "hostName": "Dev-PC",
                })
                .to_string()
                .into(),
            ))
            .await
            .expect("send auth_ok");

            ws.send(Message::Text(
                json!({
                    "type": "state",
                    "state": {
                        "version": 1,
                        "hostName": "Dev-PC",
                        "sessions": [],
                    },
                })
                .to_string()
                .into(),
            ))
            .await
            .expect("send state");

            if let Some(Ok(frame)) = ws.next().await
                && let Ok(parsed) = serde_json::from_str::<Value>(&frame.to_string())
            {
                let _ = cmd_seen_tx.send(parsed);
            }
        });

        let dir = std::env::temp_dir().join(format!(
            "quorum-remote-test-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("time")
                .as_nanos()
        ));
        let engine = RemoteEngine::new(&dir);
        assert!(rustls::crypto::CryptoProvider::get_default().is_some());

        let mut updates = engine.subscribe();
        engine
            .connect(ConnectRequest {
                mode: ConnectionMode::Direct {
                    host: "127.0.0.1".to_owned(),
                    port,
                },
                device_name: "Pixel".to_owned(),
                code: None,
                password: None,
                token: None,
            })
            .await
            .expect("connect");

        let mut reached_state = false;
        for _ in 0..20 {
            let _ = tokio::time::timeout(Duration::from_secs(2), updates.recv()).await;
            let snap = engine.snapshot().await;
            if matches!(snap.status, ConnectionStatus::Connected { .. }) && snap.remote.is_some() {
                reached_state = true;
                break;
            }
        }
        assert!(reached_state, "engine should connect and receive state");

        engine
            .send_command(json!({ "type": "new_session" }))
            .await
            .expect("send_command");

        let received = tokio::time::timeout(Duration::from_secs(2), cmd_seen_rx)
            .await
            .expect("timeout")
            .expect("command received");
        assert_eq!(received["type"], "command");
        assert_eq!(received["command"]["type"], "new_session");

        engine.disconnect().await;
        let _ = std::fs::remove_dir_all(&dir);
    }
}
