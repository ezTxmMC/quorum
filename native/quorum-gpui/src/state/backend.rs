use crate::state::models::{ChatSession, PersistedData, SharedSession};
use crate::state::queue::{EventReceiver, EventSender, event_channel};
use quorum_core::{
    archive::data_directory,
    desktop_profile::{BootProfileSnapshot, DesktopProfile, SessionSaveItem},
    service::Service,
    threed::{BbModelInput, CompiledMesh, compile_bbmodel},
};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, Condvar, Mutex},
    thread,
};

#[derive(Clone, Debug)]
pub struct BackendEvent {
    pub channel: String,
    pub payload: Value,
}

pub struct LoadedBootProfile {
    pub data: PersistedData,
    pub active_session_id: Option<String>,
    pub warning: Option<String>,
}

pub struct IncrementalSaveSnapshot {
    pub meta_only: PersistedData,
    pub sessions: Vec<SharedSession>,
    pub dirty_ids: HashSet<String>,
    pub save_all: bool,
}

pub type BootProfileSlot = Arc<Mutex<Option<Result<LoadedBootProfile, String>>>>;
type ProfileHandle = Arc<Mutex<DesktopProfile>>;
type ProfileStateSlot = Arc<(Mutex<Option<ProfileHandle>>, Condvar)>;
type ServiceStateSlot = Arc<(Mutex<ServiceSlot>, Condvar)>;

pub struct BackendBoot {
    pub backend: Arc<Backend>,
    pub events_rx: EventReceiver<BackendEvent>,
    profile_slot: BootProfileSlot,
    pub profile_ready_rx: EventReceiver<()>,
}

impl BackendBoot {
    /// Non-blocking check: returns immediately when background boot already finished during GPUI init.
    pub fn try_take_profile(&self) -> Option<Result<LoadedBootProfile, String>> {
        self.profile_slot
            .lock()
            .ok()
            .and_then(|mut slot| slot.take())
    }

    pub fn profile_slot(&self) -> BootProfileSlot {
        Arc::clone(&self.profile_slot)
    }
}

enum ServiceSlot {
    Starting,
    Ready(Arc<Service>),
    Failed(String),
}

pub struct Backend {
    service_state: ServiceStateSlot,
    profile_state: ProfileStateSlot,
    profile_warning: Mutex<Option<String>>,
}

impl Backend {
    /// Starts SQLite profile loading and Node service spawning in parallel OS threads without
    /// blocking the caller, allowing startup to overlap with GPUI/Vulkan window initialization.
    pub fn start_async() -> BackendBoot {
        let (events_tx, events_rx) = event_channel();
        let (profile_ready_tx, profile_ready_rx) = event_channel();
        let profile_slot: Arc<Mutex<Option<Result<LoadedBootProfile, String>>>> =
            Arc::new(Mutex::new(None));

        let backend = Arc::new(Self {
            service_state: Arc::new((Mutex::new(ServiceSlot::Starting), Condvar::new())),
            profile_state: Arc::new((Mutex::new(None), Condvar::new())),
            profile_warning: Mutex::new(None),
        });

        spawn_service_boot(Arc::clone(&backend), events_tx);
        spawn_profile_boot(
            Arc::clone(&backend),
            Arc::clone(&profile_slot),
            profile_ready_tx,
        );

        BackendBoot {
            backend,
            events_rx,
            profile_slot,
            profile_ready_rx,
        }
    }

    pub fn service_error(&self) -> Option<String> {
        let guard = self.service_state.0.lock().ok()?;
        match &*guard {
            ServiceSlot::Failed(err) => Some(err.clone()),
            _ => None,
        }
    }

    /// Blocks only on background threads until the Node service has finished spawning.
    pub fn wait_service_ready(&self) -> Result<Arc<Service>, String> {
        let (lock, cvar) = &*self.service_state;
        let mut guard = lock.lock().map_err(|e| e.to_string())?;
        loop {
            match &*guard {
                ServiceSlot::Starting => {
                    guard = cvar.wait(guard).map_err(|e| e.to_string())?;
                }
                ServiceSlot::Ready(service) => return Ok(Arc::clone(service)),
                ServiceSlot::Failed(err) => return Err(err.clone()),
            }
        }
    }

    fn wait_profile_db(&self) -> Result<ProfileHandle, String> {
        let (lock, cvar) = &*self.profile_state;
        let mut guard = lock.lock().map_err(|e| e.to_string())?;
        loop {
            if let Some(db) = &*guard {
                return Ok(Arc::clone(db));
            }
            guard = cvar.wait(guard).map_err(|e| e.to_string())?;
        }
    }

    fn try_profile_db(&self) -> Option<ProfileHandle> {
        self.profile_state.0.lock().ok().and_then(|g| g.clone())
    }

    fn load_boot_profile_blocking(&self) -> Result<LoadedBootProfile, String> {
        let db_arc = self.wait_profile_db()?;
        let warning = self.profile_warning.lock().ok().and_then(|g| g.clone());
        let boot_opt = {
            let db = db_arc.lock().map_err(|e| e.to_string())?;
            db.load_boot_snapshot().map_err(|e| e.to_string())?
        };
        if let Some(boot) = boot_opt {
            return parse_boot_snapshot(boot, warning);
        }

        // First launch on an empty database: try seeding legacy hub.json via Node service.
        if let Ok(seeded) = self.call("store:seed", &[])
            && let Ok(data) = serde_json::from_value::<PersistedData>(seeded.clone())
        {
            if let Ok(serialized) = serde_json::to_string(&seeded)
                && let Ok(db) = db_arc.lock()
            {
                let _ = db.save_raw(&serialized);
            }
            let active_session_id = data.sessions.first().map(|s| s.id.clone());
            return Ok(LoadedBootProfile {
                data,
                active_session_id,
                warning,
            });
        }

        Ok(LoadedBootProfile {
            data: PersistedData::default(),
            active_session_id: None,
            warning,
        })
    }

    /// Loads one deferred session's full payload from SQLite by primary key (~0.2–2 ms).
    pub fn load_session(&self, session_id: &str) -> Result<Option<ChatSession>, String> {
        let db_arc = self.wait_profile_db()?;
        let raw_opt = {
            let db = db_arc.lock().map_err(|e| e.to_string())?;
            db.load_session_raw(session_id).map_err(|e| e.to_string())?
        };
        let Some(raw) = raw_opt else {
            return Ok(None);
        };
        let mut session: ChatSession = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
        session.messages_deferred = false;
        session.deferred_message_count = session.messages.len();
        Ok(Some(session))
    }

    /// Loads all remaining sessions from SQLite in a single scan (used lazily by Usage tab).
    pub fn load_all_sessions(&self) -> Result<Vec<ChatSession>, String> {
        let db_arc = self.wait_profile_db()?;
        let rows = {
            let db = db_arc.lock().map_err(|e| e.to_string())?;
            db.load_all_sessions_raw().map_err(|e| e.to_string())?
        };
        let mut out = Vec::with_capacity(rows.len());
        for (_id, raw) in rows {
            if let Ok(mut session) = serde_json::from_str::<ChatSession>(&raw) {
                session.messages_deferred = false;
                session.deferred_message_count = session.messages.len();
                out.push(session);
            }
        }
        Ok(out)
    }

    pub fn save_profile_incremental(
        &self,
        snapshot: &IncrementalSaveSnapshot,
        adopt_settings: bool,
    ) -> Result<(), String> {
        let db_arc = self.wait_profile_db()?;
        save_incremental_with_db(&db_arc, snapshot)?;
        if adopt_settings {
            let _ = self.adopt_settings_only(&snapshot.meta_only.settings);
        }
        Ok(())
    }

    /// Fast non-blocking-open save on window close; skips waiting if boot never opened SQLite.
    pub fn try_save_profile_on_close(
        &self,
        snapshot: &IncrementalSaveSnapshot,
        adopt_settings: bool,
    ) -> Result<(), String> {
        let Some(db_arc) = self.try_profile_db() else {
            return Ok(());
        };
        save_incremental_with_db(&db_arc, snapshot)?;
        if adopt_settings
            && let Ok(guard) = self.service_state.0.lock()
            && let ServiceSlot::Ready(service) = &*guard
        {
            let service = Arc::clone(service);
            drop(guard);
            if let Ok(settings_val) = serde_json::to_value(&snapshot.meta_only.settings) {
                let _ = service.call("store:adopt", &[json!({ "settings": settings_val })]);
            }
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

    pub fn adopt_settings_only(
        &self,
        settings: &crate::state::models::Settings,
    ) -> Result<(), String> {
        let settings_val = serde_json::to_value(settings).map_err(|e| e.to_string())?;
        let _ = self.call("store:adopt", &[json!({ "settings": settings_val })])?;
        Ok(())
    }

    pub fn call(&self, channel: &str, args: &[Value]) -> Result<Value, String> {
        let service = self.wait_service_ready()?;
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

fn spawn_service_boot(backend: Arc<Backend>, events_tx: EventSender<BackendEvent>) {
    let _ = thread::Builder::new()
        .name("quorum-boot-service".to_owned())
        .spawn(move || {
            let next = match resolve_service_paths() {
                None => ServiceSlot::Failed(
                    "Quorum-Backend (dist-service/quorum-service.mjs) nicht gefunden.".to_owned(),
                ),
                Some((script, resource_dir)) => {
                    let mut command = Command::new(resolve_node_binary(&resource_dir));
                    command
                        .arg(&script)
                        .arg(&resource_dir)
                        .env("QUORUM_RESOURCES", &resource_dir)
                        .env("QUORUM_APP_PID", std::process::id().to_string());
                    match Service::spawn(&mut command, move |mut frame| {
                        let Some(obj) = frame.as_object_mut() else {
                            return;
                        };
                        let Some(Value::String(channel)) = obj.remove("channel") else {
                            return;
                        };
                        let payload = obj.remove("payload").unwrap_or(Value::Null);
                        events_tx.send(BackendEvent { channel, payload });
                    }) {
                        Ok(service) => ServiceSlot::Ready(Arc::new(service)),
                        Err(error) => {
                            ServiceSlot::Failed(format!("Backend-Start fehlgeschlagen: {error}"))
                        }
                    }
                }
            };
            let (lock, cvar) = &*backend.service_state;
            if let Ok(mut guard) = lock.lock() {
                *guard = next;
                cvar.notify_all();
            }
        });
}

fn spawn_profile_boot(
    backend: Arc<Backend>,
    profile_slot: Arc<Mutex<Option<Result<LoadedBootProfile, String>>>>,
    profile_ready_tx: EventSender<()>,
) {
    let _ = thread::Builder::new()
        .name("quorum-boot-profile".to_owned())
        .spawn(move || {
            let data_dir =
                data_directory().unwrap_or_else(|_| std::env::temp_dir().join("quorum-gpui"));
            let (profile, warning) = open_profile_resilient(&data_dir);
            if let Ok(mut warn_guard) = backend.profile_warning.lock() {
                *warn_guard = warning;
            }
            {
                let (lock, cvar) = &*backend.profile_state;
                if let Ok(mut guard) = lock.lock() {
                    *guard = Some(profile);
                    cvar.notify_all();
                }
            }

            let loaded = backend.load_boot_profile_blocking();
            let settings_to_adopt = loaded.as_ref().ok().map(|b| b.data.settings.clone());

            if let Ok(mut slot) = profile_slot.lock() {
                *slot = Some(loaded);
            }
            profile_ready_tx.send(());

            // Sync settings to the Node backend AFTER delivering the profile to the UI so
            // Node startup never delays the first interactive frame.
            if let Some(settings) = settings_to_adopt {
                let _ = backend.adopt_settings_only(&settings);
            }
        });
}

fn parse_boot_snapshot(
    snap: BootProfileSnapshot,
    warning: Option<String>,
) -> Result<LoadedBootProfile, String> {
    let mut data: PersistedData =
        serde_json::from_str(&snap.meta_json).map_err(|e| e.to_string())?;
    data.sessions = Vec::with_capacity(snap.sessions.len());

    for row in snap.sessions {
        let is_active = snap.active_session_id.as_deref() == Some(row.id.as_str());
        let session = if is_active
            && let Some(ref full_json) = snap.active_session_json
            && let Ok(mut full) = serde_json::from_str::<ChatSession>(full_json)
        {
            full.messages_deferred = false;
            full.deferred_message_count = full.messages.len();
            full
        } else {
            let mut header: ChatSession =
                serde_json::from_str(&row.header_json).map_err(|e| e.to_string())?;
            header.messages.clear();
            header.messages_deferred = true;
            header.deferred_message_count = row.message_count;
            header
        };
        data.sessions.push(SharedSession::new(session));
    }

    Ok(LoadedBootProfile {
        data,
        active_session_id: snap.active_session_id,
        warning,
    })
}

fn save_incremental_with_db(
    db_arc: &Arc<Mutex<DesktopProfile>>,
    snapshot: &IncrementalSaveSnapshot,
) -> Result<(), String> {
    let meta_json = serde_json::to_string(&snapshot.meta_only).map_err(|e| e.to_string())?;
    let mut owned_payloads: Vec<(Option<String>, Option<String>)> =
        Vec::with_capacity(snapshot.sessions.len());

    for shared in &snapshot.sessions {
        let dirty = snapshot.save_all || snapshot.dirty_ids.contains(&shared.id);
        if !dirty {
            owned_payloads.push((None, None));
            continue;
        }
        let header_json = shared.serialize_header_json()?;
        let full_json = if shared.messages_deferred {
            None
        } else {
            Some(serde_json::to_string(&**shared).map_err(|e| e.to_string())?)
        };
        owned_payloads.push((Some(header_json), full_json));
    }

    let items: Vec<SessionSaveItem<'_>> = snapshot
        .sessions
        .iter()
        .enumerate()
        .zip(owned_payloads.iter())
        .map(|((pos, shared), (hdr, full))| SessionSaveItem {
            id: shared.id.as_str(),
            pos,
            message_count: shared.message_count(),
            header_json: hdr.as_deref(),
            full_json: full.as_deref(),
        })
        .collect();

    let db = db_arc.lock().map_err(|e| e.to_string())?;
    db.save_incremental(&meta_json, &items)
        .map_err(|e| e.to_string())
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

fn resolve_node_binary(resource_dir: &Path) -> PathBuf {
    if let Ok(explicit) = std::env::var("QUORUM_NODE")
        && !explicit.trim().is_empty()
    {
        return PathBuf::from(explicit);
    }
    let bundled_name = if cfg!(windows) { "node.exe" } else { "node" };
    let bundled = resource_dir.join("native").join("bin").join(bundled_name);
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

fn resolve_service_paths() -> Option<(PathBuf, PathBuf)> {
    let mut roots = Vec::new();
    if let Ok(explicit) = std::env::var("QUORUM_RESOURCES") {
        roots.push(PathBuf::from(explicit));
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        roots.push(dir.to_path_buf());
        if let Some(p1) = dir.parent() {
            roots.push(p1.join("Resources"));
            roots.push(p1.join("lib").join("quorum"));
            roots.push(p1.join("share").join("quorum"));
            roots.push(p1.to_path_buf());
            if let Some(p2) = p1.parent() {
                roots.push(p2.to_path_buf());
                if let Some(p3) = p2.parent() {
                    roots.push(p3.to_path_buf());
                }
            }
        }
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

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::state::models::{Block, Message};
    use crate::state::store::AppStore;

    #[test]
    fn boot_snapshot_hydrates_only_active_session_and_incremental_save_preserves_deferred() {
        let db = Arc::new(Mutex::new(DesktopProfile::open_in_memory().unwrap()));
        let legacy = json!({
            "version": 1,
            "settings": {
                "theme": "light",
                "accent": "#22cc88",
                "rememberLastChat": true,
                "lastActiveChatId": "active-1"
            },
            "sessions": [
                {
                    "id": "archive-1",
                    "title": "Large Old Chat",
                    "provider": "claude",
                    "messages": [
                        {"id": "old-1", "role": "user", "blocks": [{"kind": "text", "text": "preserved history"}]}
                    ]
                },
                {
                    "id": "active-1",
                    "title": "Current Chat",
                    "provider": "codex",
                    "messages": [
                        {"id": "cur-1", "role": "user", "blocks": [{"kind": "text", "text": "hello"}]}
                    ]
                }
            ]
        });
        db.lock().unwrap().save(&legacy).unwrap();

        let boot_snap = db.lock().unwrap().load_boot_snapshot().unwrap().unwrap();
        let loaded = parse_boot_snapshot(boot_snap, None).unwrap();
        assert_eq!(loaded.data.settings.theme, "light");
        assert_eq!(loaded.active_session_id.as_deref(), Some("active-1"));
        assert_eq!(loaded.data.sessions.len(), 2);

        // Archived session is deferred (zero messages parsed at boot, accurate count preserved).
        assert!(loaded.data.sessions[0].messages_deferred);
        assert_eq!(loaded.data.sessions[0].messages.len(), 0);
        assert_eq!(loaded.data.sessions[0].message_count(), 1);

        // Active session is immediately hydrated.
        assert!(!loaded.data.sessions[1].messages_deferred);
        assert_eq!(loaded.data.sessions[1].messages.len(), 1);

        // Mutate active session only and save incrementally.
        let mut store = AppStore::new(loaded.data);
        store.active_session_id = Some("active-1".to_owned());
        if let Some(active) = store.active_session_mut() {
            active.messages.push(Message {
                id: "cur-2".to_owned(),
                role: "assistant".to_owned(),
                blocks: vec![Block::Text {
                    text: "world".to_owned(),
                }],
                ..Default::default()
            });
        }
        store.mark_session_dirty("active-1");
        let inc = store.take_incremental_save_snapshot();
        save_incremental_with_db(&db, &inc).unwrap();

        // Untouched deferred session's full history must still be intact in SQLite!
        let archive_raw = db
            .lock()
            .unwrap()
            .load_session_raw("archive-1")
            .unwrap()
            .unwrap();
        let archive: ChatSession = serde_json::from_str(&archive_raw).unwrap();
        assert_eq!(archive.messages.len(), 1);
        assert_eq!(archive.messages[0].id, "old-1");

        // Active session's new message must be persisted too.
        let active_raw = db
            .lock()
            .unwrap()
            .load_session_raw("active-1")
            .unwrap()
            .unwrap();
        let active: ChatSession = serde_json::from_str(&active_raw).unwrap();
        assert_eq!(active.messages.len(), 2);
        assert_eq!(active.messages[1].id, "cur-2");
    }
}
