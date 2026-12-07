use quorum_remote::{bridge::start_bridge, client::RemoteEngine};
use std::path::PathBuf;

#[tokio::main]
async fn main() {
    let dir = std::env::var("QUORUM_REMOTE_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir().join("quorum-remote"));
    let engine = RemoteEngine::new(&dir);
    let handle = start_bridge(engine.clone())
        .await
        .expect("Quorum Remote Bridge konnte nicht starten");
    engine.auto_connect().await;
    println!("Quorum Remote läuft unter {}", handle.url());
    let _ = tokio::signal::ctrl_c().await;
}
