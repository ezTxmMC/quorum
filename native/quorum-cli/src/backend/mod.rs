pub mod catalog;
pub mod models;
pub mod profile;
pub mod remote_client;

use crate::backend::models::{PersistedData, Settings};
use crate::backend::profile::ProfileHandle;
use quorum_core::service::Service;
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, Mutex, mpsc},
};

#[derive(Clone, Debug)]
pub struct BackendEvent {
    pub channel: String,
    pub payload: Value,
}

pub struct BackendBridge {
    service: Mutex<Option<Arc<Service>>>,
    profile: Mutex<ProfileHandle>,
    pub service_error: Option<String>,
}

impl BackendBridge {
    pub fn start(event_tx: mpsc::Sender<BackendEvent>) -> (Arc<Self>, PersistedData, bool) {
        let (handle, data) = ProfileHandle::open();
        let read_only = handle.read_only;

        let (service, service_error) = match spawn_node_service(event_tx) {
            Ok(svc) => {
                let _ = svc.call("store:adopt", &[json!({ "settings": data.settings })]);
                let _ = svc.call("chat:attach", &[json!({})]);
                (Some(Arc::new(svc)), None)
            }
            Err(err) => (None, Some(err)),
        };

        let bridge = Arc::new(Self {
            service: Mutex::new(service),
            profile: Mutex::new(handle),
            service_error,
        });
        (bridge, data, read_only)
    }

    pub fn has_service(&self) -> bool {
        self.service.lock().is_ok_and(|guard| guard.is_some())
    }

    pub fn call(&self, channel: &str, args: &[Value]) -> Result<Value, String> {
        let svc = self
            .service
            .lock()
            .map_err(|_| "Service-Sperre fehlgeschlagen".to_owned())?
            .clone()
            .ok_or_else(|| {
                self.service_error
                    .clone()
                    .unwrap_or_else(|| "Quorum Node-Service nicht verfügbar".to_owned())
            })?;
        svc.call(channel, args)
    }

    pub fn adopt_settings(&self, settings: &Settings) -> Result<(), String> {
        if !self.has_service() {
            return Ok(());
        }
        self.call("store:adopt", &[json!({ "settings": settings })])
            .map(|_| ())
    }

    pub fn save_profile(&self, data: &PersistedData, adopt_settings: bool) -> Result<(), String> {
        let res = self
            .profile
            .lock()
            .map_err(|_| "Profil-Sperre fehlgeschlagen".to_owned())?
            .save(data);
        if adopt_settings {
            let _ = self.adopt_settings(&data.settings);
        }
        res
    }

    pub fn append_inbox_turn(&self, session: &models::ChatSession, messages: &[models::Message]) {
        if let Ok(guard) = self.profile.lock() {
            guard.append_inbox_turn(session, messages);
        }
    }
}

fn spawn_node_service(event_tx: mpsc::Sender<BackendEvent>) -> Result<Service, String> {
    let assets = resolve_resource_dir().ok_or_else(|| {
        "Quorum-Service (dist-service/quorum-service.mjs) nicht gefunden.".to_owned()
    })?;
    let script = assets.join("dist-service").join("quorum-service.mjs");
    let node = resolve_node_binary(&assets);
    let mut cmd = Command::new(&node);
    cmd.arg(&script)
        .arg(&assets)
        .env("QUORUM_RESOURCES", &assets)
        .stderr(Stdio::null());
    Service::spawn(&mut cmd, move |mut frame| {
        let Some(channel) = frame
            .as_object_mut()
            .and_then(|obj| obj.remove("channel"))
            .and_then(|v| v.as_str().map(ToOwned::to_owned))
        else {
            return;
        };
        let payload = frame
            .as_object_mut()
            .and_then(|obj| obj.remove("payload"))
            .unwrap_or(Value::Null);
        let _ = event_tx.send(BackendEvent { channel, payload });
    })
    .map_err(|err| {
        format!(
            "Node-Service-Start fehlgeschlagen ({}): {err}",
            node.display()
        )
    })
}

fn resolve_node_binary(assets: &Path) -> PathBuf {
    if let Ok(explicit) = std::env::var("QUORUM_NODE")
        && !explicit.trim().is_empty()
    {
        return PathBuf::from(explicit);
    }
    let bundled_name = if cfg!(windows) { "node.exe" } else { "node" };
    let bundled = assets.join("native").join("bin").join(bundled_name);
    if bundled.is_file() {
        return bundled;
    }
    #[cfg(target_os = "macos")]
    for candidate in ["/opt/homebrew/bin/node", "/usr/local/bin/node"] {
        let path = PathBuf::from(candidate);
        if path.is_file() {
            return path;
        }
    }
    PathBuf::from("node")
}

fn resolve_resource_dir() -> Option<PathBuf> {
    if let Ok(explicit) = std::env::var("QUORUM_RESOURCES") {
        let p = PathBuf::from(explicit);
        if has_service_bundle(&p) {
            return Some(p);
        }
    }
    if let Ok(raw_exe) = std::env::current_exe() {
        // Dereference symlinks (e.g. ~/.local/bin/quorum-cli -> /Applications/Quorum.app/...)
        // so macOS resolves Contents/Resources next to the real bundle executable.
        let exe = std::fs::canonicalize(&raw_exe).unwrap_or(raw_exe);
        if let Some(dir) = exe.parent()
            && let Some(parent) = dir.parent()
        {
            for rel in [
                parent.join("Resources"),
                parent.join("lib").join("quorum"),
                parent.join("share").join("quorum"),
            ] {
                if has_service_bundle(&rel) {
                    return Some(rel);
                }
            }
        }
        let mut cur = exe.parent().map(Path::to_path_buf);
        for _ in 0..6 {
            let Some(dir) = cur else {
                break;
            };
            if has_service_bundle(&dir) {
                return Some(dir);
            }
            cur = dir.parent().map(Path::to_path_buf);
        }
    }
    if let Ok(cwd) = std::env::current_dir()
        && has_service_bundle(&cwd)
    {
        return Some(cwd);
    }
    let manifest_parent = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf);
    if let Some(root) = manifest_parent
        && has_service_bundle(&root)
    {
        return Some(root);
    }
    None
}

fn has_service_bundle(dir: &Path) -> bool {
    dir.join("dist-service")
        .join("quorum-service.mjs")
        .is_file()
}
