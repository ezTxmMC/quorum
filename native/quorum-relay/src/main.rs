mod server;

use std::net::SocketAddr;

fn parse_bind_addr() -> Result<SocketAddr, String> {
    let mut host = std::env::var("QUORUM_RELAY_HOST").unwrap_or_else(|_| "0.0.0.0".to_owned());
    let mut port = std::env::var("QUORUM_RELAY_PORT").unwrap_or_else(|_| "8787".to_owned());
    let mut args = std::env::args().skip(1);
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--host" | "-H" => {
                host = args
                    .next()
                    .ok_or_else(|| "Wert für --host fehlt".to_owned())?;
            }
            "--port" | "-p" => {
                port = args
                    .next()
                    .ok_or_else(|| "Wert für --port fehlt".to_owned())?;
            }
            "--help" | "-h" => {
                println!(
                    "quorum-relay [--host 0.0.0.0] [--port 8787]\n\nWebSocket-Relay für Quorum Remote."
                );
                std::process::exit(0);
            }
            other => return Err(format!("Unbekanntes Argument: {other}")),
        }
    }
    format!("{host}:{port}")
        .parse()
        .map_err(|error| format!("Ungültige Bind-Adresse {host}:{port}: {error}"))
}

#[tokio::main]
async fn main() {
    let bind_addr = match parse_bind_addr() {
        Ok(addr) => addr,
        Err(error) => {
            eprintln!("quorum-relay: {error}");
            std::process::exit(2);
        }
    };
    let handle = match server::start_relay(bind_addr).await {
        Ok(handle) => handle,
        Err(error) => {
            eprintln!("quorum-relay konnte nicht auf {bind_addr} starten: {error}");
            std::process::exit(1);
        }
    };
    println!("Quorum Relay läuft auf ws://{}/ws", handle.addr);
    if tokio::signal::ctrl_c().await.is_ok() {
        handle.stop();
    }
}
