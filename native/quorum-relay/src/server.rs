use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::HashMap,
    io,
    net::SocketAddr,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};
use tokio::{
    net::{TcpListener, TcpStream},
    sync::{Mutex, mpsc},
};
use tokio_tungstenite::{
    accept_async_with_config,
    tungstenite::{Message, protocol::WebSocketConfig},
};

const MAX_RELAY_WS_FRAME_BYTES: usize = 64 * 1024 * 1024;
const MAX_RELAY_WS_MESSAGE_BYTES: usize = 64 * 1024 * 1024;

type Sender = mpsc::UnboundedSender<String>;

struct HostEntry {
    host_id: u64,
    host_name: String,
    sender: Sender,
    clients: HashMap<String, Sender>,
}

#[derive(Default)]
struct RelayState {
    hosts: HashMap<String, HostEntry>,
    next_id: AtomicU64,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Inbound {
    HostRegister {
        code: String,
        host_name: String,
    },
    ClientJoin {
        code: String,
        device_name: String,
    },
    RelaySend {
        #[serde(default)]
        client_id: Option<String>,
        payload: Value,
    },
    Ping,
}

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Outbound<'a> {
    HostRegistered {
        code: &'a str,
    },
    ClientJoined {
        client_id: &'a str,
        host_name: &'a str,
    },
    RelayPeerJoined {
        client_id: &'a str,
        device_name: &'a str,
    },
    RelayPeerLeft {
        client_id: &'a str,
    },
    RelayMessage {
        #[serde(skip_serializing_if = "Option::is_none")]
        client_id: Option<&'a str>,
        payload: Value,
    },
    RelayHostLeft,
    RelayError {
        message: &'a str,
    },
    Pong,
}

enum Role {
    Unbound,
    Host { code: String, host_id: u64 },
    Client { code: String, client_id: String },
}

fn normalize_code(raw: &str) -> String {
    raw.chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .map(|ch| ch.to_ascii_uppercase())
        .collect()
}

fn send_json(sender: &Sender, message: &Outbound<'_>) {
    if let Ok(text) = serde_json::to_string(message) {
        let _ = sender.send(text);
    }
}

pub struct RelayHandle {
    pub addr: SocketAddr,
    shutdown: Option<tokio::sync::oneshot::Sender<()>>,
}

impl RelayHandle {
    pub fn stop(mut self) {
        if let Some(tx) = self.shutdown.take() {
            let _ = tx.send(());
        }
    }
}

/// Startet den WebSocket-Relay-Server auf `bind_addr` und liefert Handle mit gebundener Adresse zurück.
pub async fn start_relay(bind_addr: SocketAddr) -> io::Result<RelayHandle> {
    let listener = TcpListener::bind(bind_addr).await?;
    let addr = listener.local_addr()?;
    let state = Arc::new(Mutex::new(RelayState::default()));
    let (shutdown_tx, mut shutdown_rx) = tokio::sync::oneshot::channel();

    tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = &mut shutdown_rx => break,
                accepted = listener.accept() => {
                    let Ok((stream, _peer)) = accepted else {
                        continue;
                    };
                    let shared = Arc::clone(&state);
                    tokio::spawn(async move {
                        handle_connection(stream, shared).await;
                    });
                }
            }
        }
    });

    Ok(RelayHandle {
        addr,
        shutdown: Some(shutdown_tx),
    })
}

async fn handle_connection(stream: TcpStream, state: Arc<Mutex<RelayState>>) {
    let _ = stream.set_nodelay(true);
    let config = WebSocketConfig::default()
        .max_message_size(Some(MAX_RELAY_WS_MESSAGE_BYTES))
        .max_frame_size(Some(MAX_RELAY_WS_FRAME_BYTES));
    let Ok(ws) = accept_async_with_config(stream, Some(config)).await else {
        return;
    };
    let (mut ws_sink, mut ws_stream) = ws.split();
    let (tx, mut rx) = mpsc::unbounded_channel::<String>();

    let writer = tokio::spawn(async move {
        let mut heartbeat = tokio::time::interval(Duration::from_secs(25));
        heartbeat.tick().await;
        loop {
            tokio::select! {
                item = rx.recv() => {
                    let Some(text) = item else {
                        break;
                    };
                    if ws_sink.send(Message::Text(text.into())).await.is_err() {
                        break;
                    }
                }
                _ = heartbeat.tick() => {
                    if ws_sink.send(Message::Ping(Vec::new().into())).await.is_err() {
                        break;
                    }
                }
            }
        }
    });

    let mut role = Role::Unbound;
    while let Some(Ok(frame)) = ws_stream.next().await {
        let text = match frame {
            Message::Text(body) => body.to_string(),
            Message::Close(_) => break,
            _ => continue,
        };
        let Ok(message) = serde_json::from_str::<Inbound>(&text) else {
            send_json(
                &tx,
                &Outbound::RelayError {
                    message: "Ungültige Relay-Nachricht.",
                },
            );
            continue;
        };
        if !process_inbound(message, &mut role, &tx, &state).await {
            break;
        }
    }

    cleanup_role(role, &state).await;
    drop(tx);
    writer.abort();
}

async fn process_inbound(
    message: Inbound,
    role: &mut Role,
    tx: &Sender,
    state: &Arc<Mutex<RelayState>>,
) -> bool {
    match message {
        Inbound::Ping => {
            send_json(tx, &Outbound::Pong);
            true
        }
        Inbound::HostRegister { code, host_name } => {
            let normalized = normalize_code(&code);
            if normalized.len() < 4 || normalized.len() > 24 {
                send_json(
                    tx,
                    &Outbound::RelayError {
                        message: "Ungültiger Kopplungscode (4–24 Zeichen).",
                    },
                );
                return true;
            }
            let mut guard = state.lock().await;
            let host_id = guard.next_id.fetch_add(1, Ordering::Relaxed) + 1;
            if let Some(previous) = guard.hosts.remove(&normalized) {
                for client in previous.clients.values() {
                    send_json(client, &Outbound::RelayHostLeft);
                }
            }
            guard.hosts.insert(
                normalized.clone(),
                HostEntry {
                    host_id,
                    host_name,
                    sender: tx.clone(),
                    clients: HashMap::new(),
                },
            );
            *role = Role::Host {
                code: normalized.clone(),
                host_id,
            };
            send_json(tx, &Outbound::HostRegistered { code: &normalized });
            true
        }
        Inbound::ClientJoin { code, device_name } => {
            let normalized = normalize_code(&code);
            let mut guard = state.lock().await;
            let client_num = guard.next_id.fetch_add(1, Ordering::Relaxed) + 1;
            let client_id = format!("c-{client_num}");
            let Some(host) = guard.hosts.get_mut(&normalized) else {
                send_json(
                    tx,
                    &Outbound::RelayError {
                        message: "Kein Desktop mit diesem Code verbunden.",
                    },
                );
                return true;
            };
            host.clients.insert(client_id.clone(), tx.clone());
            let host_name = host.host_name.clone();
            let host_sender = host.sender.clone();
            *role = Role::Client {
                code: normalized,
                client_id: client_id.clone(),
            };
            send_json(
                tx,
                &Outbound::ClientJoined {
                    client_id: &client_id,
                    host_name: &host_name,
                },
            );
            send_json(
                &host_sender,
                &Outbound::RelayPeerJoined {
                    client_id: &client_id,
                    device_name: &device_name,
                },
            );
            true
        }
        Inbound::RelaySend { client_id, payload } => {
            let guard = state.lock().await;
            match role {
                Role::Host { code, host_id } => {
                    let Some(host) = guard.hosts.get(code).filter(|h| h.host_id == *host_id) else {
                        return false;
                    };
                    if let Some(target_id) = client_id.as_deref() {
                        if let Some(client) = host.clients.get(target_id) {
                            send_json(
                                client,
                                &Outbound::RelayMessage {
                                    client_id: None,
                                    payload,
                                },
                            );
                        }
                        return true;
                    }
                    for client in host.clients.values() {
                        send_json(
                            client,
                            &Outbound::RelayMessage {
                                client_id: None,
                                payload: payload.clone(),
                            },
                        );
                    }
                    true
                }
                Role::Client { code, client_id } => {
                    let Some(host) = guard.hosts.get(code) else {
                        send_json(tx, &Outbound::RelayHostLeft);
                        return false;
                    };
                    send_json(
                        &host.sender,
                        &Outbound::RelayMessage {
                            client_id: Some(client_id),
                            payload,
                        },
                    );
                    true
                }
                Role::Unbound => {
                    send_json(
                        tx,
                        &Outbound::RelayError {
                            message: "Verbindung ist noch nicht gekoppelt.",
                        },
                    );
                    true
                }
            }
        }
    }
}

async fn cleanup_role(role: Role, state: &Arc<Mutex<RelayState>>) {
    let mut guard = state.lock().await;
    match role {
        Role::Unbound => {}
        Role::Host { code, host_id } => {
            // Only remove the active host slot if this closing socket still owns it so a stale
            // host disconnect can never evict a freshly re-registered host under the same code.
            let owns_slot = guard
                .hosts
                .get(&code)
                .is_some_and(|entry| entry.host_id == host_id);
            if !owns_slot {
                return;
            }
            let Some(host) = guard.hosts.remove(&code) else {
                return;
            };
            for client in host.clients.values() {
                send_json(client, &Outbound::RelayHostLeft);
            }
        }
        Role::Client { code, client_id } => {
            let Some(host) = guard.hosts.get_mut(&code) else {
                return;
            };
            host.clients.remove(&client_id);
            send_json(
                &host.sender,
                &Outbound::RelayPeerLeft {
                    client_id: &client_id,
                },
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tokio_tungstenite::connect_async;

    async fn read_json(
        stream: &mut futures_util::stream::SplitStream<
            tokio_tungstenite::WebSocketStream<
                tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
            >,
        >,
    ) -> Value {
        let frame = stream.next().await.expect("frame").expect("ok");
        serde_json::from_str(frame.to_text().expect("text")).expect("json")
    }

    #[tokio::test]
    async fn bridges_host_and_client_by_pairing_code() {
        let handle = start_relay("127.0.0.1:0".parse().unwrap()).await.unwrap();
        let url = format!("ws://{}/ws", handle.addr);

        let (host_ws, _) = connect_async(&url).await.unwrap();
        let (mut host_tx, mut host_rx) = host_ws.split();
        host_tx
            .send(Message::Text(
                json!({"type": "host_register", "code": "ab12-cd34", "host_name": "Workstation"})
                    .to_string()
                    .into(),
            ))
            .await
            .unwrap();
        assert_eq!(
            read_json(&mut host_rx).await,
            json!({"type": "host_registered", "code": "AB12CD34"})
        );

        let (client_ws, _) = connect_async(&url).await.unwrap();
        let (mut client_tx, mut client_rx) = client_ws.split();
        client_tx
            .send(Message::Text(
                json!({"type": "client_join", "code": "AB12-CD34", "device_name": "Pixel"})
                    .to_string()
                    .into(),
            ))
            .await
            .unwrap();

        let joined = read_json(&mut client_rx).await;
        assert_eq!(joined["type"], "client_joined");
        assert_eq!(joined["host_name"], "Workstation");
        let client_id = joined["client_id"].as_str().unwrap().to_owned();

        let peer = read_json(&mut host_rx).await;
        assert_eq!(peer["type"], "relay_peer_joined");
        assert_eq!(peer["client_id"], client_id);

        client_tx
            .send(Message::Text(
                json!({"type": "relay_send", "payload": {"type": "hello", "deviceName": "Pixel"}})
                    .to_string()
                    .into(),
            ))
            .await
            .unwrap();
        let forwarded = read_json(&mut host_rx).await;
        assert_eq!(forwarded["type"], "relay_message");
        assert_eq!(forwarded["payload"]["type"], "hello");

        host_tx
            .send(Message::Text(
                json!({"type": "relay_send", "client_id": client_id, "payload": {"type": "auth_ok"}})
                    .to_string()
                    .into(),
            ))
            .await
            .unwrap();
        let reply = read_json(&mut client_rx).await;
        assert_eq!(reply["type"], "relay_message");
        assert_eq!(reply["payload"]["type"], "auth_ok");

        handle.stop();
    }

    #[tokio::test]
    async fn stale_host_disconnect_does_not_evict_reconnected_host() {
        let handle = start_relay("127.0.0.1:0".parse().unwrap()).await.unwrap();
        let url = format!("ws://{}/ws", handle.addr);

        let (host1_ws, _) = connect_async(&url).await.unwrap();
        let (mut host1_tx, mut host1_rx) = host1_ws.split();
        host1_tx
            .send(Message::Text(
                json!({"type": "host_register", "code": "RECN-1234", "host_name": "HostV1"})
                    .to_string()
                    .into(),
            ))
            .await
            .unwrap();
        assert_eq!(read_json(&mut host1_rx).await["type"], "host_registered");

        // Reconnected host takes over the same code before the stale host socket closes.
        let (host2_ws, _) = connect_async(&url).await.unwrap();
        let (mut host2_tx, mut host2_rx) = host2_ws.split();
        host2_tx
            .send(Message::Text(
                json!({"type": "host_register", "code": "RECN-1234", "host_name": "HostV2"})
                    .to_string()
                    .into(),
            ))
            .await
            .unwrap();
        assert_eq!(read_json(&mut host2_rx).await["type"], "host_registered");

        let (client_ws, _) = connect_async(&url).await.unwrap();
        let (mut client_tx, mut client_rx) = client_ws.split();
        client_tx
            .send(Message::Text(
                json!({"type": "client_join", "code": "RECN-1234", "device_name": "Desktop"})
                    .to_string()
                    .into(),
            ))
            .await
            .unwrap();
        let joined = read_json(&mut client_rx).await;
        assert_eq!(joined["type"], "client_joined");
        assert_eq!(joined["host_name"], "HostV2");
        let _ = read_json(&mut host2_rx).await;

        // Closing the stale HostV1 socket must not remove HostV2 or kick the client.
        let _ = host1_tx.close().await;
        drop(host1_tx);
        drop(host1_rx);
        tokio::time::sleep(Duration::from_millis(80)).await;

        client_tx
            .send(Message::Text(
                json!({"type": "relay_send", "payload": {"type": "ping"}})
                    .to_string()
                    .into(),
            ))
            .await
            .unwrap();
        let forwarded = read_json(&mut host2_rx).await;
        assert_eq!(forwarded["type"], "relay_message");
        assert_eq!(forwarded["payload"]["type"], "ping");

        handle.stop();
    }
}
