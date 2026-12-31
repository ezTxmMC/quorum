use crate::state::models::{
    Block, ChatSession, Message, MessageNotice, PersistedData, SharedSession,
};
use crate::state::queue::{EventReceiver, EventSender, event_channel};
use quorum_core::{
    archive::data_directory,
    desktop_profile::{BootProfileSnapshot, DesktopProfile, DesktopProfileReader, SessionSaveItem},
    service::Service,
    threed::{BbModelInput, CompiledMesh, compile_bbmodel},
};
use serde_json::{Value, json};
use std::{
    collections::{HashSet, VecDeque},
    future::Future,
    path::{Path, PathBuf},
    pin::Pin,
    process::Command,
    sync::{Arc, Condvar, Mutex},
    task::{Context, Poll, Waker},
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
    pub read_only: bool,
}

pub struct IncrementalSaveSnapshot {
    pub meta_only: PersistedData,
    pub sessions: Vec<SharedSession>,
    pub dirty_ids: HashSet<String>,
    pub save_all: bool,
}

pub type BootProfileSlot = Arc<Mutex<Option<Result<LoadedBootProfile, String>>>>;
type ProfileHandle = Arc<Mutex<DesktopProfile>>;
type ProfileReaderHandle = Arc<Mutex<DesktopProfileReader>>;
type ProfileStateSlot = Arc<(Mutex<Option<ProfileHandle>>, Condvar)>;
type ServiceStateSlot = Arc<(Mutex<ServiceSlot>, Condvar)>;

struct OneshotState<T> {
    value: Option<T>,
    waker: Option<Waker>,
}

/// Cancellation-safe single-value future woken directly by worker threads.
pub struct OneshotFuture<T> {
    state: Arc<Mutex<OneshotState<T>>>,
}

impl<T> Future for OneshotFuture<T> {
    type Output = T;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let Ok(mut guard) = self.state.lock() else {
            return Poll::Pending;
        };
        if let Some(value) = guard.value.take() {
            return Poll::Ready(value);
        }
        guard.waker = Some(cx.waker().clone());
        Poll::Pending
    }
}

fn oneshot_pair<T>() -> (Arc<Mutex<OneshotState<T>>>, OneshotFuture<T>) {
    let state = Arc::new(Mutex::new(OneshotState {
        value: None,
        waker: None,
    }));
    (Arc::clone(&state), OneshotFuture { state })
}

fn complete_oneshot<T>(slot: &Arc<Mutex<OneshotState<T>>>, value: T) {
    let waker = {
        let Ok(mut guard) = slot.lock() else {
            return;
        };
        guard.value = Some(value);
        guard.waker.take()
    };
    if let Some(waker) = waker {
        waker.wake();
    }
}

type SessionLoadResult = Result<Option<ChatSession>, String>;
type SessionLoadSlot = Arc<Mutex<OneshotState<SessionLoadResult>>>;

struct SessionLoadJob {
    session_id: String,
    reply: SessionLoadSlot,
}

struct SessionLoadQueue {
    jobs: VecDeque<SessionLoadJob>,
    closed: bool,
}

struct ServiceReadyFuture {
    state: ServiceStateSlot,
}

impl Future for ServiceReadyFuture {
    type Output = Result<Arc<Service>, String>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let Ok(mut guard) = self.state.0.lock() else {
            return Poll::Ready(Err("Backend-Status gesperrt.".to_owned()));
        };
        match &mut *guard {
            ServiceSlot::Starting(waiters) => {
                waiters.push(cx.waker().clone());
                Poll::Pending
            }
            ServiceSlot::Ready(service) => Poll::Ready(Ok(Arc::clone(service))),
            ServiceSlot::Failed(err) => Poll::Ready(Err(err.clone())),
        }
    }
}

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
    Starting(Vec<Waker>),
    Ready(Arc<Service>),
    Failed(String),
}

pub struct Backend {
    service_state: ServiceStateSlot,
    profile_state: ProfileStateSlot,
    profile_reader: Mutex<Option<ProfileReaderHandle>>,
    profile_warning: Mutex<Option<String>>,
    profile_read_only: std::sync::atomic::AtomicBool,
    session_loader: Arc<(Mutex<SessionLoadQueue>, Condvar)>,
}

impl Drop for Backend {
    fn drop(&mut self) {
        let (lock, cvar) = &*self.session_loader;
        if let Ok(mut queue) = lock.lock() {
            queue.closed = true;
            cvar.notify_all();
        }
    }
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
            service_state: Arc::new((
                Mutex::new(ServiceSlot::Starting(Vec::new())),
                Condvar::new(),
            )),
            profile_state: Arc::new((Mutex::new(None), Condvar::new())),
            profile_reader: Mutex::new(None),
            profile_warning: Mutex::new(None),
            profile_read_only: std::sync::atomic::AtomicBool::new(false),
            session_loader: Arc::new((
                Mutex::new(SessionLoadQueue {
                    jobs: VecDeque::new(),
                    closed: false,
                }),
                Condvar::new(),
            )),
        });

        spawn_service_boot(Arc::clone(&backend), events_tx);
        spawn_profile_boot(
            Arc::clone(&backend),
            Arc::clone(&profile_slot),
            profile_ready_tx,
        );
        spawn_session_loader(&backend);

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
                ServiceSlot::Starting(_) => {
                    guard = cvar.wait(guard).map_err(|e| e.to_string())?;
                }
                ServiceSlot::Ready(service) => return Ok(Arc::clone(service)),
                ServiceSlot::Failed(err) => return Err(err.clone()),
            }
        }
    }

    /// Non-blocking async wait for the Node service to become ready.
    pub async fn wait_service_ready_async(&self) -> Result<Arc<Service>, String> {
        ServiceReadyFuture {
            state: Arc::clone(&self.service_state),
        }
        .await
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

    fn try_profile_reader(&self) -> Option<ProfileReaderHandle> {
        self.profile_reader.lock().ok().and_then(|g| g.clone())
    }

    fn load_boot_profile_blocking(&self) -> Result<LoadedBootProfile, String> {
        let db_arc = self.wait_profile_db()?;
        let warning = self.profile_warning.lock().ok().and_then(|g| g.clone());
        let read_only = self
            .profile_read_only
            .load(std::sync::atomic::Ordering::SeqCst);
        let boot_opt = {
            let db = db_arc.lock().map_err(|e| e.to_string())?;
            db.load_boot_snapshot().map_err(|e| e.to_string())?
        };
        if let Some(boot) = boot_opt {
            return parse_boot_snapshot(boot, warning, read_only);
        }

        // First launch on an empty database: read legacy hub.json directly in Rust first so
        // Node service startup errors can never wipe a migrated profile.
        if let Ok(dir) = data_directory() {
            let hub_json = dir.join("hub.json");
            if hub_json.is_file()
                && let Ok(raw) = std::fs::read_to_string(&hub_json)
                && serde_json::from_str::<Value>(&raw).is_ok()
            {
                let seeded_boot = {
                    let db = db_arc.lock().map_err(|e| e.to_string())?;
                    if db.save_raw(&raw).is_ok() {
                        db.load_boot_snapshot().ok().flatten()
                    } else {
                        None
                    }
                };
                if let Some(boot) = seeded_boot {
                    return parse_boot_snapshot(boot, warning, read_only);
                }
            }
        }

        // Fallback: ask Node service to seed legacy defaults/hub.json.
        if let Ok(seeded) = self.call("store:seed", &[])
            && let Ok(serialized) = serde_json::to_string(&seeded)
        {
            let seeded_boot = {
                let db = db_arc.lock().map_err(|e| e.to_string())?;
                if db.save_raw(&serialized).is_ok() {
                    db.load_boot_snapshot().ok().flatten()
                } else {
                    None
                }
            };
            if let Some(boot) = seeded_boot {
                return parse_boot_snapshot(boot, warning, read_only);
            }
            if let Ok(data) = serde_json::from_value::<PersistedData>(seeded) {
                let active_session_id = data.sessions.first().map(|s| s.id.clone());
                return Ok(LoadedBootProfile {
                    data,
                    active_session_id,
                    warning,
                    read_only,
                });
            }
        }

        Ok(LoadedBootProfile {
            data: PersistedData::default(),
            active_session_id: None,
            warning,
            read_only,
        })
    }

    /// Loads one deferred session's full payload from SQLite by primary key (~0.2–2 ms).
    /// Prefers the dedicated read-only WAL connection so UI hydration never waits on background writes.
    pub fn load_session(&self, session_id: &str) -> Result<Option<ChatSession>, String> {
        let pair_opt = if let Some(reader_arc) = self.try_profile_reader() {
            let reader = reader_arc.lock().map_err(|e| e.to_string())?;
            reader
                .load_session_with_header(session_id)
                .map_err(|e| e.to_string())?
        } else {
            let db_arc = self.wait_profile_db()?;
            let db = db_arc.lock().map_err(|e| e.to_string())?;
            db.load_session_with_header(session_id)
                .map_err(|e| e.to_string())?
        };
        let Some((header_json, full_json)) = pair_opt else {
            return Ok(None);
        };
        let session = deserialize_session_resilient(Some(&header_json), &full_json)?;
        Ok(Some(session))
    }

    /// Schedules a high-priority LIFO SQLite session load on the dedicated loader OS thread,
    /// completely isolated from GPUI's background executor pool and background writers.
    pub fn load_session_async(
        &self,
        session_id: String,
    ) -> OneshotFuture<Result<Option<ChatSession>, String>> {
        let (reply, future) = oneshot_pair();
        let (lock, cvar) = &*self.session_loader;
        if let Ok(mut queue) = lock.lock() {
            if queue.closed {
                drop(queue);
                complete_oneshot(&reply, Err("Sitzungslader beendet.".to_owned()));
                return future;
            }
            // Push to the front so the user's most recent chat click is always loaded first.
            queue.jobs.push_front(SessionLoadJob { session_id, reply });
            cvar.notify_one();
        }
        future
    }

    /// Loads all remaining sessions from SQLite on a dedicated OS thread with an independent
    /// read-only connection so Usage aggregation never blocks interactive chat switching.
    pub fn load_all_sessions_async(
        self: &Arc<Self>,
    ) -> OneshotFuture<Result<Vec<ChatSession>, String>> {
        let (reply, future) = oneshot_pair();
        let backend = Arc::clone(self);
        let _ = thread::Builder::new()
            .name("quorum-usage-sessions".to_owned())
            .spawn(move || {
                let res = backend.load_all_sessions();
                complete_oneshot(&reply, res);
            });
        future
    }

    /// Loads all remaining sessions from SQLite in a single scan (used lazily by Usage tab).
    pub fn load_all_sessions(&self) -> Result<Vec<ChatSession>, String> {
        let rows = self.load_all_sessions_rows_isolated()?;
        let mut out = Vec::with_capacity(rows.len());
        for (_id, header_json, full_json) in rows {
            if let Ok(session) = deserialize_session_resilient(Some(&header_json), &full_json) {
                out.push(session);
            }
        }
        Ok(out)
    }

    fn load_all_sessions_rows_isolated(&self) -> Result<Vec<(String, String, String)>, String> {
        let db_arc = self.wait_profile_db()?;
        let dedicated_reader = {
            let db = db_arc.lock().map_err(|e| e.to_string())?;
            db.open_reader().ok().flatten()
        };
        if let Some(reader) = dedicated_reader {
            return reader
                .load_all_sessions_with_headers()
                .map_err(|e| e.to_string());
        }
        let db = db_arc.lock().map_err(|e| e.to_string())?;
        db.load_all_sessions_with_headers()
            .map_err(|e| e.to_string())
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

    /// Non-blocking async RPC call that never occupies a GPUI background executor worker thread.
    pub async fn call_async(&self, channel: &str, args: &[Value]) -> Result<Value, String> {
        let service = self.wait_service_ready_async().await?;
        service.call_async(channel, args).await
    }

    pub fn compile_3d_in_process(model_json: &Value) -> Result<CompiledMesh, String> {
        let parsed: BbModelInput =
            serde_json::from_value(model_json.clone()).map_err(|e| e.to_string())?;
        Ok(compile_bbmodel(&parsed))
    }

    pub fn open_path(target: &str) -> Result<(), String> {
        let trimmed = target.trim();
        if trimmed.is_empty() {
            return Err("Leerer Pfad.".to_owned());
        }
        spawn_os_opener(trimmed)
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

fn spawn_session_loader(backend: &Arc<Backend>) {
    let weak_backend = Arc::downgrade(backend);
    let loader_queue = Arc::clone(&backend.session_loader);
    let _ = thread::Builder::new()
        .name("quorum-chat-loader".to_owned())
        .spawn(move || {
            let (lock, cvar) = &*loader_queue;
            loop {
                let job = {
                    let Ok(mut queue) = lock.lock() else {
                        break;
                    };
                    loop {
                        if let Some(job) = queue.jobs.pop_front() {
                            break Some(job);
                        }
                        if queue.closed {
                            break None;
                        }
                        let Ok(next_guard) = cvar.wait(queue) else {
                            return;
                        };
                        queue = next_guard;
                    }
                };
                let Some(job) = job else {
                    break;
                };
                let Some(backend_strong) = weak_backend.upgrade() else {
                    complete_oneshot(&job.reply, Err("Backend geschlossen.".to_owned()));
                    break;
                };
                let result = backend_strong.load_session(&job.session_id);
                complete_oneshot(&job.reply, result);
            }
        });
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
                        Ok(service) => {
                            // Attach watcher 1 BEFORE publishing Ready so no `hub:run` can ever
                            // race ahead of `chat:attach` and miss streaming events.
                            let _ = service.call("chat:attach", &[json!({})]);
                            ServiceSlot::Ready(Arc::new(service))
                        }
                        Err(error) => {
                            ServiceSlot::Failed(format!("Backend-Start fehlgeschlagen: {error}"))
                        }
                    }
                }
            };
            let waiters = {
                let (lock, cvar) = &*backend.service_state;
                let Ok(mut guard) = lock.lock() else {
                    return;
                };
                let old = std::mem::replace(&mut *guard, next);
                cvar.notify_all();
                match old {
                    ServiceSlot::Starting(w) => w,
                    _ => Vec::new(),
                }
            };
            for waker in waiters {
                waker.wake();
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
            let (profile, warning, read_only) = open_profile_resilient(&data_dir);
            backend
                .profile_read_only
                .store(read_only, std::sync::atomic::Ordering::SeqCst);
            if let Ok(mut warn_guard) = backend.profile_warning.lock() {
                *warn_guard = warning;
            }
            if let Ok(db) = profile.lock()
                && let Ok(Some(reader)) = db.open_reader()
                && let Ok(mut reader_guard) = backend.profile_reader.lock()
            {
                *reader_guard = Some(Arc::new(Mutex::new(reader)));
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
    read_only: bool,
) -> Result<LoadedBootProfile, String> {
    let mut data: PersistedData =
        serde_json::from_str(&snap.meta_json).map_err(|e| e.to_string())?;
    data.sessions = Vec::with_capacity(snap.sessions.len());

    for row in snap.sessions {
        let is_active = snap.active_session_id.as_deref() == Some(row.id.as_str());
        let session = if is_active
            && let Some(ref full_json) = snap.active_session_json
            && let Ok(full) = deserialize_session_resilient(Some(&row.header_json), full_json)
        {
            full
        } else {
            let mut header = deserialize_header_resilient(&row.header_json, &row.id)?;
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
        read_only,
    })
}

fn deserialize_header_resilient(
    header_json: &str,
    fallback_id: &str,
) -> Result<ChatSession, String> {
    if let Ok(mut parsed) = serde_json::from_str::<ChatSession>(header_json) {
        if parsed.id.is_empty() {
            parsed.id = fallback_id.to_owned();
        }
        return Ok(parsed);
    }
    let val: Value = serde_json::from_str(header_json).map_err(|e| e.to_string())?;
    Ok(salvage_session_header(&val, fallback_id))
}

/// Deserializes a session from SQLite, overlaying newer header fields when present and
/// falling back to per-message recovery if any single legacy message is malformed.
pub(crate) fn deserialize_session_resilient(
    header_json: Option<&str>,
    full_json: &str,
) -> Result<ChatSession, String> {
    let mut session = if let Ok(parsed) = serde_json::from_str::<ChatSession>(full_json) {
        parsed
    } else {
        let val: Value = serde_json::from_str(full_json).map_err(|e| e.to_string())?;
        let fallback_id = val["id"].as_str().unwrap_or_default();
        let mut recovered = salvage_session_header(&val, fallback_id);
        if let Some(arr) = val["messages"].as_array() {
            recovered.messages = Vec::with_capacity(arr.len());
            for item in arr {
                recovered.messages.push(salvage_message(item));
            }
        }
        recovered
    };

    if let Some(hdr_raw) = header_json
        && let Ok(hdr) = serde_json::from_str::<ChatSession>(hdr_raw)
    {
        if hdr.updated_at > session.updated_at {
            session.title = hdr.title;
            session.cwd = hdr.cwd;
            session.provider = hdr.provider;
            session.options = hdr.options;
            session.pinned = hdr.pinned;
            session.goal = hdr.goal;
            session.fallbacks = hdr.fallbacks;
            session.limit = hdr.limit;
            session.mode_settings = hdr.mode_settings;
            session.model_project_id = hdr.model_project_id;
            session.provider_sessions = hdr.provider_sessions;
            session.updated_at = hdr.updated_at;
            for (k, v) in hdr.extra {
                session.extra.insert(k, v);
            }
        } else {
            if session.pinned != hdr.pinned {
                session.pinned = hdr.pinned;
            }
            for (k, v) in hdr.extra {
                session.extra.entry(k).or_insert(v);
            }
        }
    }

    session.messages_deferred = false;
    session.deferred_message_count = session.messages.len();
    Ok(session)
}

fn salvage_session_header(val: &Value, fallback_id: &str) -> ChatSession {
    let id = val["id"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback_id)
        .to_owned();
    let title = val["title"].as_str().unwrap_or("Chat").to_owned();
    let cwd = val["cwd"].as_str().unwrap_or_default().to_owned();
    let provider = val["provider"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or("claude")
        .to_owned();
    let options = serde_json::from_value(val["options"].clone()).unwrap_or_default();
    let pinned = val["pinned"].as_bool();
    let goal = serde_json::from_value(val["goal"].clone()).ok();
    let provider_sessions = val["providerSessions"].as_object().map_or_default(|obj| {
        obj.iter()
            .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_owned())))
            .collect()
    });
    let created_at = val["createdAt"]
        .as_u64()
        .or_else(|| val["createdAt"].as_f64().map(|f| f.max(0.0).round() as u64))
        .unwrap_or(0);
    let updated_at = val["updatedAt"]
        .as_u64()
        .or_else(|| val["updatedAt"].as_f64().map(|f| f.max(0.0).round() as u64))
        .unwrap_or(0);
    let known_keys = [
        "id",
        "title",
        "cwd",
        "provider",
        "options",
        "pinned",
        "goal",
        "fallbacks",
        "limit",
        "modeSettings",
        "modelProjectId",
        "providerSessions",
        "messages",
        "createdAt",
        "updatedAt",
    ];
    let extra = val.as_object().map_or_default(|obj| {
        obj.iter()
            .filter(|(k, _)| !known_keys.contains(&k.as_str()))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    });
    ChatSession {
        id,
        title,
        cwd,
        provider,
        options,
        pinned,
        goal,
        fallbacks: serde_json::from_value(val["fallbacks"].clone()).ok(),
        limit: serde_json::from_value(val["limit"].clone()).ok(),
        mode_settings: serde_json::from_value(val["modeSettings"].clone()).unwrap_or_default(),
        model_project_id: val["modelProjectId"].as_str().map(ToOwned::to_owned),
        provider_sessions,
        messages: Vec::new(),
        created_at,
        updated_at,
        extra,
        messages_deferred: false,
        deferred_message_count: 0,
    }
}

fn salvage_message(val: &Value) -> Message {
    if let Ok(msg) = serde_json::from_value::<Message>(val.clone()) {
        return msg;
    }
    let id = val["id"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map_or_else(|| uuid::Uuid::new_v4().to_string(), ToOwned::to_owned);
    let role = val["role"].as_str().unwrap_or("assistant").to_owned();
    let provider = val["provider"].as_str().map(ToOwned::to_owned);
    let model = val["model"].as_str().map(ToOwned::to_owned);
    let blocks = val["blocks"].as_array().map_or_default(|arr| {
        arr.iter()
            .filter_map(|b| serde_json::from_value::<Block>(b.clone()).ok())
            .collect()
    });
    let created_at = val["createdAt"]
        .as_u64()
        .or_else(|| val["createdAt"].as_f64().map(|f| f.max(0.0).round() as u64))
        .unwrap_or(0);
    let error = val["error"].as_str().map(ToOwned::to_owned);
    let notices = val["notices"].as_array().map_or_default(|arr| {
        arr.iter()
            .filter_map(|item| {
                let text = item["text"].as_str()?.trim();
                if text.is_empty() {
                    return None;
                }
                let level = item["level"].as_str().unwrap_or("info").to_owned();
                Some(MessageNotice {
                    level,
                    text: text.to_owned(),
                })
            })
            .collect()
    });
    Message {
        id,
        role,
        provider,
        model,
        blocks,
        created_at,
        error,
        notices,
        ..Default::default()
    }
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

fn open_profile_resilient(data_dir: &Path) -> (Arc<Mutex<DesktopProfile>>, Option<String>, bool) {
    if let Ok(db) = DesktopProfile::open(data_dir) {
        return (Arc::new(Mutex::new(db)), None, false);
    }
    // Another Quorum instance or CLI holds `native-profile.lock`. Open a read-only snapshot in
    // memory rather than silently saving edits into a throwaway `/tmp` database.
    if let Ok(mem) = DesktopProfile::open_in_memory() {
        if let Ok(Some(raw)) = DesktopProfile::load_raw_readonly(data_dir) {
            let _ = mem.save_raw(&raw);
        } else {
            let hub_json = data_dir.join("hub.json");
            if hub_json.is_file()
                && let Ok(raw) = std::fs::read_to_string(&hub_json)
            {
                let _ = mem.save_raw(&raw);
            }
        }
        return (
            Arc::new(Mutex::new(mem)),
            Some(
                "Profil-Datenbank wird bereits von einer anderen Quorum-Instanz verwendet – schreibgeschützter Modus aktiv."
                    .to_owned(),
            ),
            true,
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
    (
        Arc::new(Mutex::new(db)),
        Some("Profil-DB nicht verfügbar – schreibgeschützter Notfallmodus aktiv.".to_owned()),
        true,
    )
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
    if let Ok(raw_exe) = std::env::current_exe() {
        // Dereference symlinks (e.g. ~/.local/bin/quorum -> /Applications/Quorum.app/...)
        // so macOS resolves Contents/Resources next to the real bundle executable.
        let exe = std::fs::canonicalize(&raw_exe).unwrap_or(raw_exe);
        if let Some(dir) = exe.parent() {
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
        let loaded = parse_boot_snapshot(boot_snap, None, false).unwrap();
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

    #[test]
    fn resilient_deserialization_recovers_legacy_nulls_and_unknown_blocks() {
        let messy = json!({
            "id": "legacy-1",
            "title": "Messy Legacy Chat",
            "cwd": null,
            "provider": null,
            "providerSessions": { "claude": "abc", "codex": null },
            "goal": { "broken": true },
            "options": { "addDirs": null },
            "messages": [
                {
                    "id": "m1",
                    "role": "user",
                    "images": null,
                    "blocks": [
                        { "kind": "text", "text": null },
                        { "kind": "future_widget", "payload": 123 }
                    ],
                    "createdAt": null
                },
                {
                    "id": "m2",
                    "role": "assistant",
                    "blocks": [
                        { "kind": "tool", "id": "t1", "name": "shell", "input": {}, "output": { "lines": 2 }, "running": false }
                    ],
                    "usage": { "inputTokens": 100.0, "costUsd": "0.02" }
                }
            ]
        })
        .to_string();

        let session = deserialize_session_resilient(None, &messy).unwrap();
        assert_eq!(session.id, "legacy-1");
        assert_eq!(session.provider, "claude");
        assert_eq!(session.provider_sessions.len(), 1);
        assert_eq!(
            session.provider_sessions.get("claude").map(String::as_str),
            Some("abc")
        );
        assert!(session.goal.is_none());
        assert_eq!(session.messages.len(), 2);
        assert_eq!(session.messages[0].blocks.len(), 2);
        assert!(matches!(session.messages[0].blocks[1], Block::Unknown(_)));
        assert!(matches!(
            &session.messages[1].blocks[0],
            Block::Tool { output: Some(out), .. } if out.contains("lines")
        ));
        assert!(!session.messages_deferred);
    }
}
