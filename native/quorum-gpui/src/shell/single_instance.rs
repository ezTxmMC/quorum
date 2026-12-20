use crate::shell::launch::LaunchOptions;
use quorum_core::archive::data_directory;
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

#[cfg(unix)]
const SOCKET_FILE_NAME: &str = "quorum-gpui.sock";
#[cfg(windows)]
const WINDOWS_ENDPOINT_FILE_NAME: &str = "quorum-gpui.instance.json";
const MAX_MESSAGE_BYTES: usize = 16 * 1024;
const IPC_IO_TIMEOUT: Duration = Duration::from_millis(1200);
const IPC_ACK: &str = "ok\n";

#[cfg(unix)]
const MAX_UNIX_SOCKET_PATH_BYTES: usize = 96;

#[derive(Debug)]
pub enum SingleInstanceOutcome {
    Primary(SingleInstanceGuard),
    ForwardedToExisting,
}

#[derive(Debug)]
pub struct SingleInstanceGuard {
    shutdown: Arc<AtomicBool>,
    cleanup_path: PathBuf,
    #[cfg(windows)]
    token: String,
    #[cfg(windows)]
    port: u16,
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::SeqCst);
        #[cfg(unix)]
        {
            // Wake a blocked accept() so the listener thread exits promptly on shutdown.
            let _ = std::os::unix::net::UnixStream::connect(&self.cleanup_path);
            let _ = std::fs::remove_file(&self.cleanup_path);
        }
        #[cfg(windows)]
        {
            let _ = std::net::TcpStream::connect(("127.0.0.1", self.port));
            if let Ok(raw) = std::fs::read_to_string(&self.cleanup_path)
                && let Ok(ep) = serde_json::from_str::<WindowsEndpoint>(&raw)
                && ep.token == self.token
            {
                let _ = std::fs::remove_file(&self.cleanup_path);
            }
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct IpcMessage {
    #[serde(default)]
    token: Option<String>,
    launch: LaunchOptions,
}

#[cfg(windows)]
#[derive(Clone, Debug, Serialize, Deserialize)]
struct WindowsEndpoint {
    port: u16,
    token: String,
}

pub fn acquire_or_forward<F>(launch: &LaunchOptions, on_second_launch: F) -> SingleInstanceOutcome
where
    F: Fn(LaunchOptions) + Send + 'static,
{
    let endpoint_path = default_endpoint_path();
    acquire_or_forward_at(&endpoint_path, launch, on_second_launch)
}

fn default_endpoint_path() -> PathBuf {
    #[cfg(unix)]
    {
        if let Some(custom_dir) = std::env::var_os("QUORUM_DATA_DIR")
            && !custom_dir.is_empty()
        {
            let candidate = PathBuf::from(custom_dir).join(SOCKET_FILE_NAME);
            if candidate.as_os_str().len() <= MAX_UNIX_SOCKET_PATH_BYTES {
                return candidate;
            }
        }
        if let Some(runtime_dir) = std::env::var_os("XDG_RUNTIME_DIR") {
            let candidate = PathBuf::from(runtime_dir).join(SOCKET_FILE_NAME);
            if candidate.as_os_str().len() <= MAX_UNIX_SOCKET_PATH_BYTES {
                return candidate;
            }
        }
        if let Ok(data_dir) = data_directory() {
            let data_candidate = data_dir.join(SOCKET_FILE_NAME);
            if data_candidate.as_os_str().len() <= MAX_UNIX_SOCKET_PATH_BYTES {
                return data_candidate;
            }
        }
        let user_tag = std::env::var("USER").unwrap_or_else(|_| "user".to_owned());
        std::env::temp_dir().join(format!("quorum-gpui-{user_tag}.sock"))
    }
    #[cfg(windows)]
    {
        data_directory()
            .unwrap_or_else(|_| std::env::temp_dir())
            .join(WINDOWS_ENDPOINT_FILE_NAME)
    }
}

#[cfg(unix)]
fn acquire_or_forward_at<F>(
    socket_path: &Path,
    launch: &LaunchOptions,
    on_second_launch: F,
) -> SingleInstanceOutcome
where
    F: Fn(LaunchOptions) + Send + 'static,
{
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::UnixListener;

    if try_forward_unix(socket_path, launch) {
        return SingleInstanceOutcome::ForwardedToExisting;
    }

    if let Some(parent) = socket_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::remove_file(socket_path);

    let Ok(listener) = UnixListener::bind(socket_path) else {
        if try_forward_unix(socket_path, launch) {
            return SingleInstanceOutcome::ForwardedToExisting;
        }
        return SingleInstanceOutcome::Primary(SingleInstanceGuard {
            shutdown: Arc::new(AtomicBool::new(true)),
            cleanup_path: PathBuf::new(),
        });
    };

    let _ = std::fs::set_permissions(socket_path, std::fs::Permissions::from_mode(0o600));
    let shutdown = Arc::new(AtomicBool::new(false));
    let shutdown_thread = Arc::clone(&shutdown);

    let _ = thread::Builder::new()
        .name("quorum-single-instance".to_owned())
        .spawn(move || {
            for incoming in listener.incoming() {
                if shutdown_thread.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(mut stream) = incoming else {
                    continue;
                };
                let _ = stream.set_read_timeout(Some(IPC_IO_TIMEOUT));
                let _ = stream.set_write_timeout(Some(IPC_IO_TIMEOUT));
                let Some(msg) = read_ipc_message(&stream) else {
                    continue;
                };
                let _ = stream.write_all(IPC_ACK.as_bytes());
                let _ = stream.flush();
                on_second_launch(msg.launch);
            }
        });

    SingleInstanceOutcome::Primary(SingleInstanceGuard {
        shutdown,
        cleanup_path: socket_path.to_path_buf(),
    })
}

#[cfg(unix)]
fn try_forward_unix(socket_path: &Path, launch: &LaunchOptions) -> bool {
    use std::os::unix::net::UnixStream;

    let Ok(mut stream) = UnixStream::connect(socket_path) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(IPC_IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(IPC_IO_TIMEOUT));
    write_and_expect_ack(
        &mut stream,
        &IpcMessage {
            token: None,
            launch: launch.clone(),
        },
    )
}

#[cfg(windows)]
fn acquire_or_forward_at<F>(
    endpoint_path: &Path,
    launch: &LaunchOptions,
    on_second_launch: F,
) -> SingleInstanceOutcome
where
    F: Fn(LaunchOptions) + Send + 'static,
{
    use std::net::TcpListener;

    if try_forward_windows(endpoint_path, launch) {
        return SingleInstanceOutcome::ForwardedToExisting;
    }

    let Ok(listener) = TcpListener::bind(("127.0.0.1", 0)) else {
        return SingleInstanceOutcome::Primary(SingleInstanceGuard {
            shutdown: Arc::new(AtomicBool::new(true)),
            cleanup_path: PathBuf::new(),
            token: String::new(),
            port: 0,
        });
    };
    let Ok(addr) = listener.local_addr() else {
        return SingleInstanceOutcome::Primary(SingleInstanceGuard {
            shutdown: Arc::new(AtomicBool::new(true)),
            cleanup_path: PathBuf::new(),
            token: String::new(),
            port: 0,
        });
    };
    let token = uuid::Uuid::new_v4().to_string();
    let endpoint = WindowsEndpoint {
        port: addr.port(),
        token: token.clone(),
    };
    if let Some(parent) = endpoint_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(payload) = serde_json::to_vec(&endpoint) {
        let tmp = endpoint_path.with_extension("json.tmp");
        if std::fs::write(&tmp, payload).is_ok() {
            let _ = std::fs::rename(&tmp, endpoint_path);
        }
    }

    let shutdown = Arc::new(AtomicBool::new(false));
    let shutdown_thread = Arc::clone(&shutdown);
    let expected_token = token.clone();

    let _ = thread::Builder::new()
        .name("quorum-single-instance".to_owned())
        .spawn(move || {
            for incoming in listener.incoming() {
                if shutdown_thread.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(mut stream) = incoming else {
                    continue;
                };
                let _ = stream.set_read_timeout(Some(IPC_IO_TIMEOUT));
                let _ = stream.set_write_timeout(Some(IPC_IO_TIMEOUT));
                let Some(msg) = read_ipc_message(&stream) else {
                    continue;
                };
                if msg.token.as_deref() != Some(expected_token.as_str()) {
                    continue;
                }
                let _ = stream.write_all(IPC_ACK.as_bytes());
                let _ = stream.flush();
                on_second_launch(msg.launch);
            }
        });

    SingleInstanceOutcome::Primary(SingleInstanceGuard {
        shutdown,
        cleanup_path: endpoint_path.to_path_buf(),
        token,
        port: addr.port(),
    })
}

#[cfg(windows)]
fn try_forward_windows(endpoint_path: &Path, launch: &LaunchOptions) -> bool {
    use std::net::{SocketAddr, TcpStream};

    let Ok(raw) = std::fs::read_to_string(endpoint_path) else {
        return false;
    };
    let Ok(ep) = serde_json::from_str::<WindowsEndpoint>(&raw) else {
        return false;
    };
    let addr = SocketAddr::from(([127, 0, 0, 1], ep.port));
    let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(300)) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(IPC_IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(IPC_IO_TIMEOUT));
    write_and_expect_ack(
        &mut stream,
        &IpcMessage {
            token: Some(ep.token),
            launch: launch.clone(),
        },
    )
}

fn write_and_expect_ack<S>(stream: &mut S, msg: &IpcMessage) -> bool
where
    S: std::io::Read + std::io::Write,
{
    let Ok(mut serialized) = serde_json::to_string(msg) else {
        return false;
    };
    serialized.push('\n');
    if stream.write_all(serialized.as_bytes()).is_err() || stream.flush().is_err() {
        return false;
    }
    let mut reader = BufReader::new(stream);
    let mut ack = String::new();
    reader.read_line(&mut ack).is_ok() && ack.trim() == "ok"
}

fn read_ipc_message<R: std::io::Read>(reader: R) -> Option<IpcMessage> {
    let mut limited = std::io::Read::take(reader, MAX_MESSAGE_BYTES as u64);
    let mut line = String::new();
    let mut buf = BufReader::new(&mut limited);
    buf.read_line(&mut line).ok()?;
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    serde_json::from_str(trimmed).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn acquires_primary_and_forwards_second_instance() {
        let dir = std::env::temp_dir().join(format!(
            "quorum-ipc-test-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4()
        ));
        let _ = std::fs::create_dir_all(&dir);
        let endpoint = dir.join("test.sock");
        let (tx, rx) = mpsc::channel();

        let first = LaunchOptions {
            tray: true,
            ..Default::default()
        };
        let primary = acquire_or_forward_at(&endpoint, &first, move |opts| {
            let _ = tx.send(opts);
        });
        let SingleInstanceOutcome::Primary(guard) = primary else {
            panic!("expected primary lock acquisition");
        };

        let second = LaunchOptions {
            tray: false,
            folder: Some("/tmp/project".to_owned()),
            ..Default::default()
        };
        let forwarded = acquire_or_forward_at(&endpoint, &second, |_| {});
        assert!(matches!(
            forwarded,
            SingleInstanceOutcome::ForwardedToExisting
        ));

        let received = rx
            .recv_timeout(Duration::from_secs(2))
            .expect("expected forwarded launch options");
        assert_eq!(received, second);

        drop(guard);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn recovers_from_stale_socket_file() {
        let dir = std::env::temp_dir().join(format!(
            "quorum-ipc-stale-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4()
        ));
        let _ = std::fs::create_dir_all(&dir);
        let endpoint = dir.join("stale.sock");
        let _ = std::fs::write(&endpoint, "stale");

        let outcome = acquire_or_forward_at(&endpoint, &LaunchOptions::default(), |_| {});
        assert!(matches!(outcome, SingleInstanceOutcome::Primary(_)));

        drop(outcome);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
