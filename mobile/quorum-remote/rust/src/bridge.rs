use crate::{
    client::RemoteEngine,
    protocol::{AppSettings, ConnectRequest},
    ui::MOBILE_HTML,
};
use serde_json::{Value, json};
use std::{
    io,
    net::SocketAddr,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};

const MAX_BODY: usize = 2 * 1024 * 1024;

pub struct BridgeHandle {
    pub addr: SocketAddr,
    pub secret: String,
}

impl BridgeHandle {
    pub fn url(&self) -> String {
        format!("http://{}/?t={}", self.addr, self.secret)
    }
}

fn generate_secret() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let pid = u128::from(std::process::id());
    format!("{:032x}", nanos ^ (pid << 64) ^ 0x9e37_79b9_7f4a_7c15)
}

/// Startet die lokale HTTP+SSE-Brücke für die Android-WebView auf 127.0.0.1:<ephemeral>.
pub async fn start_bridge(engine: Arc<RemoteEngine>) -> io::Result<BridgeHandle> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let secret = generate_secret();
    let expected = Arc::new(secret.clone());

    tokio::spawn(async move {
        while let Ok((stream, _peer)) = listener.accept().await {
            let shared_engine = Arc::clone(&engine);
            let shared_secret = Arc::clone(&expected);
            tokio::spawn(async move {
                handle_http(stream, shared_engine, shared_secret).await;
            });
        }
    });

    Ok(BridgeHandle { addr, secret })
}

struct ParsedRequest {
    method: String,
    path: String,
    query: String,
    token_header: Option<String>,
    body: Vec<u8>,
}

async fn read_http_request(stream: &mut TcpStream) -> Option<ParsedRequest> {
    let mut raw = Vec::with_capacity(4096);
    let mut chunk = [0u8; 4096];
    let header_end = loop {
        let read = stream.read(&mut chunk).await.ok()?;
        if read == 0 {
            return None;
        }
        raw.extend_from_slice(&chunk[..read]);
        if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos + 4;
        }
        if raw.len() > 64 * 1024 {
            return None;
        }
    };

    let head = std::str::from_utf8(&raw[..header_end]).ok()?;
    let mut lines = head.split("\r\n");
    let first = lines.next()?;
    let mut parts = first.split_whitespace();
    let method = parts.next()?.to_owned();
    let target = parts.next()?;
    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p.to_owned(), q.to_owned()),
        None => (target.to_owned(), String::new()),
    };

    let mut content_length = 0usize;
    let mut token_header = None;
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        if name.eq_ignore_ascii_case("content-length") {
            content_length = value.trim().parse().unwrap_or(0);
        }
        if name.eq_ignore_ascii_case("x-quorum-token") {
            token_header = Some(value.trim().to_owned());
        }
    }
    if content_length > MAX_BODY {
        return None;
    }

    let mut body = raw[header_end..].to_vec();
    while body.len() < content_length {
        let remaining = content_length - body.len();
        let to_read = remaining.min(chunk.len());
        let read = stream.read(&mut chunk[..to_read]).await.ok()?;
        if read == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..read]);
    }
    body.truncate(content_length);

    Some(ParsedRequest {
        method,
        path,
        query,
        token_header,
        body,
    })
}

fn query_param<'a>(query: &'a str, key: &str) -> Option<&'a str> {
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=')
            && k == key
        {
            return Some(v);
        }
    }
    None
}

async fn write_response(stream: &mut TcpStream, status: &str, content_type: &str, body: &[u8]) {
    let header = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(header.as_bytes()).await;
    let _ = stream.write_all(body).await;
    let _ = stream.flush().await;
}

async fn write_json(stream: &mut TcpStream, status: &str, value: &Value) {
    let body = serde_json::to_vec(value).unwrap_or_else(|_| b"{}".to_vec());
    write_response(stream, status, "application/json; charset=utf-8", &body).await;
}

async fn handle_http(mut stream: TcpStream, engine: Arc<RemoteEngine>, secret: Arc<String>) {
    let Some(req) = read_http_request(&mut stream).await else {
        return;
    };

    let provided = req
        .token_header
        .as_deref()
        .or_else(|| query_param(&req.query, "t"));
    if provided != Some(secret.as_str()) {
        write_response(&mut stream, "403 Forbidden", "text/plain", b"Forbidden").await;
        return;
    }

    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/") => {
            write_response(
                &mut stream,
                "200 OK",
                "text/html; charset=utf-8",
                MOBILE_HTML.as_bytes(),
            )
            .await;
        }
        ("GET", "/api/snapshot") => {
            let snap = engine.snapshot().await;
            let body = serde_json::to_vec(&snap).unwrap_or_else(|_| b"{}".to_vec());
            write_response(
                &mut stream,
                "200 OK",
                "application/json; charset=utf-8",
                &body,
            )
            .await;
        }
        ("GET", "/events") => {
            let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: keep-alive\r\n\r\n";
            if stream.write_all(head.as_bytes()).await.is_err() {
                return;
            }
            let initial = engine.snapshot().await;
            if let Ok(text) = serde_json::to_string(&initial) {
                let frame = format!("data: {text}\n\n");
                if stream.write_all(frame.as_bytes()).await.is_err() {
                    return;
                }
            }
            let mut rx = engine.subscribe();
            loop {
                match rx.recv().await {
                    Ok(text) => {
                        let frame = format!("data: {text}\n\n");
                        if stream.write_all(frame.as_bytes()).await.is_err() {
                            break;
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                        let snap = engine.snapshot().await;
                        if let Ok(text) = serde_json::to_string(&snap) {
                            let frame = format!("data: {text}\n\n");
                            if stream.write_all(frame.as_bytes()).await.is_err() {
                                break;
                            }
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                }
            }
        }
        ("POST", "/api/connect") => match serde_json::from_slice::<ConnectRequest>(&req.body) {
            Ok(parsed) => match engine.connect(parsed).await {
                Ok(()) => write_json(&mut stream, "200 OK", &json!({ "ok": true })).await,
                Err(error) => {
                    write_json(
                        &mut stream,
                        "400 Bad Request",
                        &json!({ "ok": false, "error": error }),
                    )
                    .await
                }
            },
            Err(error) => {
                write_json(
                    &mut stream,
                    "400 Bad Request",
                    &json!({ "ok": false, "error": error.to_string() }),
                )
                .await
            }
        },
        ("POST", "/api/disconnect") => {
            engine.disconnect().await;
            write_json(&mut stream, "200 OK", &json!({ "ok": true })).await;
        }
        ("POST", "/api/profile/clear") => {
            engine.clear_profile().await;
            write_json(&mut stream, "200 OK", &json!({ "ok": true })).await;
        }
        ("POST", "/api/settings") => match serde_json::from_slice::<AppSettings>(&req.body) {
            Ok(parsed) => {
                engine.update_settings(parsed).await;
                write_json(&mut stream, "200 OK", &json!({ "ok": true })).await;
            }
            Err(error) => {
                write_json(
                    &mut stream,
                    "400 Bad Request",
                    &json!({ "ok": false, "error": error.to_string() }),
                )
                .await;
            }
        },
        ("POST", "/api/update/check") => {
            let channel = serde_json::from_slice::<Value>(&req.body)
                .ok()
                .and_then(|v| v["channel"].as_str().map(str::to_owned));
            let state = engine.check_updates(channel).await;
            write_json(
                &mut stream,
                "200 OK",
                &json!({ "ok": true, "update": state }),
            )
            .await;
        }
        ("POST", "/api/update/download") => match engine.download_update().await {
            Ok(file_name) => {
                write_json(
                    &mut stream,
                    "200 OK",
                    &json!({ "ok": true, "fileName": file_name }),
                )
                .await
            }
            Err(error) => {
                write_json(
                    &mut stream,
                    "400 Bad Request",
                    &json!({ "ok": false, "error": error }),
                )
                .await
            }
        },
        ("POST", "/api/select") => {
            let session_id = serde_json::from_slice::<Value>(&req.body)
                .ok()
                .and_then(|v| v["sessionId"].as_str().map(str::to_owned));
            let Some(id) = session_id else {
                write_json(
                    &mut stream,
                    "400 Bad Request",
                    &json!({ "ok": false, "error": "sessionId fehlt" }),
                )
                .await;
                return;
            };
            match engine.select_session(id).await {
                Ok(()) => write_json(&mut stream, "200 OK", &json!({ "ok": true })).await,
                Err(error) => {
                    write_json(
                        &mut stream,
                        "400 Bad Request",
                        &json!({ "ok": false, "error": error }),
                    )
                    .await
                }
            }
        }
        ("POST", "/api/command") => match serde_json::from_slice::<Value>(&req.body) {
            Ok(command) => match engine.send_command(command).await {
                Ok(()) => write_json(&mut stream, "200 OK", &json!({ "ok": true })).await,
                Err(error) => {
                    write_json(
                        &mut stream,
                        "400 Bad Request",
                        &json!({ "ok": false, "error": error }),
                    )
                    .await
                }
            },
            Err(error) => {
                write_json(
                    &mut stream,
                    "400 Bad Request",
                    &json!({ "ok": false, "error": error.to_string() }),
                )
                .await
            }
        },
        _ => write_response(&mut stream, "404 Not Found", "text/plain", b"Not Found").await,
    }
}
