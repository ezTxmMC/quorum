use crate::state::models::PersistedData;
use crate::state::queue::{EventReceiver, event_channel};
use quorum_core::{
    archive::data_directory,
    desktop_profile::DesktopProfile,
    service::Service,
    threed::{BbModelInput, CompiledMesh, compile_bbmodel},
};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, Mutex},
};

#[derive(Clone, Debug)]
pub struct BackendEvent {
    pub channel: String,
    pub payload: Value,
}

pub struct Backend {
    service: Option<Arc<Service>>,
    profile: Arc<Mutex<DesktopProfile>>,
    last_saved_digest: Mutex<Option<(usize, u64)>>,
    service_error: Option<String>,
}

impl Backend {
    pub fn start() -> (Arc<Self>, EventReceiver<BackendEvent>) {
        let (tx, rx) = event_channel();
        let data_dir =
            data_directory().unwrap_or_else(|_| std::env::temp_dir().join("quorum-gpui"));
        let (profile, profile_warning) = open_profile_resilient(&data_dir);

        let Some((script, resource_dir)) = resolve_service_paths() else {
            let backend = Arc::new(Self {
                service: None,
                profile,
                last_saved_digest: Mutex::new(None),
                service_error: Some(
                    "Quorum-Backend (dist-service/quorum-service.mjs) nicht gefunden.".to_owned(),
                ),
            });
            return (backend, rx);
        };

        let mut command = Command::new(resolve_node_binary());
        command.arg(&script).arg(&resource_dir);
        let event_tx = tx.clone();
        match Service::spawn(&mut command, move |mut frame| {
            let Some(obj) = frame.as_object_mut() else {
                return;
            };
            let Some(Value::String(channel)) = obj.remove("channel") else {
                return;
            };
            let payload = obj.remove("payload").unwrap_or(Value::Null);
            event_tx.send(BackendEvent { channel, payload });
        }) {
            Ok(service) => (
                Arc::new(Self {
                    service: Some(Arc::new(service)),
                    profile,
                    last_saved_digest: Mutex::new(None),
                    service_error: profile_warning,
                }),
                rx,
            ),
            Err(error) => (
                Arc::new(Self {
                    service: None,
                    profile,
                    last_saved_digest: Mutex::new(None),
                    service_error: Some(format!("Backend-Start fehlgeschlagen: {error}")),
                }),
                rx,
            ),
        }
    }

    pub fn service_error(&self) -> Option<&str> {
        self.service_error.as_deref()
    }

    pub fn load_profile(&self) -> Result<PersistedData, String> {
        let db = self.profile.lock().map_err(|e| e.to_string())?;
        let raw_opt = db.load_raw().map_err(|e| e.to_string())?;
        if let Some(raw) = raw_opt {
            let digest = profile_digest(raw.as_bytes());
            if let Ok(mut guard) = self.last_saved_digest.lock() {
                *guard = Some(digest);
            }
            let data: PersistedData = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
            drop(db);
            let _ = self.adopt_settings(&data);
            return Ok(data);
        }
        drop(db);

        if let Ok(seeded) = self.call("store:seed", &[])
            && let Ok(data) = serde_json::from_value::<PersistedData>(seeded.clone())
        {
            if let Ok(serialized) = serde_json::to_string(&seeded)
                && let Ok(db) = self.profile.lock()
            {
                let _ = db.save_raw(&serialized);
            }
            let _ = self.adopt_settings(&data);
            return Ok(data);
        }

        let default_data = PersistedData::default();
        let _ = self.adopt_settings(&default_data);
        Ok(default_data)
    }

    pub fn save_profile(&self, data: &PersistedData, adopt_settings: bool) -> Result<(), String> {
        let serialized = serde_json::to_string(data).map_err(|e| e.to_string())?;
        let digest = profile_digest(serialized.as_bytes());
        let unchanged = self
            .last_saved_digest
            .lock()
            .ok()
            .is_some_and(|guard| *guard == Some(digest));
        if !unchanged {
            let db = self.profile.lock().map_err(|e| e.to_string())?;
            db.save_raw(&serialized).map_err(|e| e.to_string())?;
            drop(db);
            if let Ok(mut guard) = self.last_saved_digest.lock() {
                *guard = Some(digest);
            }
        }
        if adopt_settings {
            let _ = self.adopt_settings(data);
        }
        Ok(())
    }

    pub fn ack_completed_runs(&self, completed: &[(String, String, String)]) {
        if completed.is_empty() {
            return;
        }
        let entries: Vec<Value> = completed
            .iter()
            .map(|(chat_id, message_id, run_id)| {
                json!({
                    "chatId": chat_id,
                    "messageId": message_id,
                    "runId": run_id,
                })
            })
            .collect();
        let _ = self.call("store:ack", &[json!({ "completed": entries })]);
    }

    pub fn adopt_settings(&self, data: &PersistedData) -> Result<(), String> {
        self.adopt_settings_only(&data.settings)
    }

    pub fn adopt_settings_only(
        &self,
        settings: &crate::state::models::Settings,
    ) -> Result<(), String> {
        let settings_val = serde_json::to_value(settings).map_err(|e| e.to_string())?;
        let _ = self.call("store:adopt", &[json!({ "settings": settings_val })])?;
        Ok(())
    }

    pub fn call(&self, channel: &str, args: &[Value]) -> Result<Value, String> {
        let Some(service) = &self.service else {
            return Err(self
                .service_error
                .clone()
                .unwrap_or_else(|| "Quorum-Backend nicht verbunden.".to_owned()));
        };
        service.call(channel, args)
    }

    pub fn compile_3d_in_process(model_json: &Value) -> Result<CompiledMesh, String> {
        let parsed: BbModelInput =
            serde_json::from_value(model_json.clone()).map_err(|e| e.to_string())?;
        Ok(compile_bbmodel(&parsed))
    }

    pub fn reveal_path(target: &str) -> Result<(), String> {
        let path = PathBuf::from(target);
        let dir = if path.is_dir() {
            path
        } else {
            path.parent().map(PathBuf::from).unwrap_or(path)
        };
        let text = dir
            .to_str()
            .ok_or_else(|| "Pfad enthält ungültige Zeichen.".to_owned())?;
        spawn_os_opener(text)
    }
}

fn open_profile_resilient(data_dir: &Path) -> (Arc<Mutex<DesktopProfile>>, Option<String>) {
    if let Ok(db) = DesktopProfile::open(data_dir) {
        return (Arc::new(Mutex::new(db)), None);
    }
    let fallback =
        std::env::temp_dir().join(format!("quorum-gpui-fallback-{}", std::process::id()));
    if let Ok(db) = DesktopProfile::open(&fallback) {
        return (Arc::new(Mutex::new(db)), None);
    }
    if let Ok(mem) = DesktopProfile::open_in_memory() {
        return (
            Arc::new(Mutex::new(mem)),
            Some("Profil-DB gesperrt – temporärer Speichermodus aktiv.".to_owned()),
        );
    }
    // Opening in-memory SQLite only fails on OOM; keep startup resilient.
    let emergency = std::env::temp_dir().join(format!("quorum-gpui-emg-{}", std::process::id()));
    let db = DesktopProfile::open(&emergency)
        .or_else(|_| DesktopProfile::open_in_memory())
        .unwrap_or_else(|err| {
            eprintln!("Fatal: cannot open SQLite profile database: {err}");
            std::process::exit(1)
        });
    (Arc::new(Mutex::new(db)), None)
}

fn profile_digest(bytes: &[u8]) -> (usize, u64) {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let (chunks, remainder) = bytes.as_chunks::<8>();
    for &chunk in chunks {
        hash ^= u64::from_ne_bytes(chunk);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    for &b in remainder {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    (bytes.len(), hash)
}

fn resolve_node_binary() -> String {
    if let Ok(explicit) = std::env::var("QUORUM_NODE")
        && !explicit.trim().is_empty()
    {
        return explicit;
    }
    "node".to_owned()
}

fn resolve_service_paths() -> Option<(PathBuf, PathBuf)> {
    let mut roots = Vec::new();
    if let Ok(explicit) = std::env::var("QUORUM_RESOURCES") {
        roots.push(PathBuf::from(explicit));
    }
    if let Ok(cwd) = std::env::current_dir() {
        roots.push(cwd.clone());
        if let Some(p1) = cwd.parent() {
            roots.push(p1.to_path_buf());
            if let Some(p2) = p1.parent() {
                roots.push(p2.to_path_buf());
            }
        }
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        roots.push(dir.to_path_buf());
        if let Some(p1) = dir.parent() {
            roots.push(p1.to_path_buf());
            if let Some(p2) = p1.parent() {
                roots.push(p2.to_path_buf());
                if let Some(p3) = p2.parent() {
                    roots.push(p3.to_path_buf());
                }
            }
        }
    }

    for root in roots {
        let candidate = root.join("dist-service").join("quorum-service.mjs");
        if candidate.is_file() {
            return Some((candidate, root));
        }
    }
    None
}

fn spawn_os_opener(target: &str) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    let mut command = {
        let mut cmd = Command::new("xdg-open");
        cmd.arg(target);
        cmd
    };

    #[cfg(target_os = "macos")]
    let mut command = {
        let mut cmd = Command::new("open");
        cmd.arg(target);
        cmd
    };

    #[cfg(target_os = "windows")]
    let mut command = {
        let mut cmd = Command::new("cmd");
        cmd.args(["/C", "start", "", target]);
        cmd
    };

    command.spawn().map(|_| ()).map_err(|e| e.to_string())
}
