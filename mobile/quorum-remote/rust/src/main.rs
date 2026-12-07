use quorum_remote::start_embedded;
use std::path::PathBuf;

fn main() {
    let dir = std::env::var_os("HOME")
        .map(|h| PathBuf::from(h).join(".config/quorum-remote"))
        .unwrap_or_else(|| PathBuf::from("/tmp/quorum-remote"));
    match start_embedded(dir, env!("CARGO_PKG_VERSION").to_owned(), 1) {
        Ok(url) => {
            println!("Quorum Remote läuft lokal unter: {url}");
            loop {
                std::thread::sleep(std::time::Duration::from_secs(3600));
            }
        }
        Err(error) => {
            eprintln!("Fehler beim Starten von Quorum Remote: {error}");
            std::process::exit(1);
        }
    }
}
