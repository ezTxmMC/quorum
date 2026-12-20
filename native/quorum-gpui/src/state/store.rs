use crate::state::backend::IncrementalSaveSnapshot;
use crate::state::catalog::{
    default_options_for_provider, default_visible_model, enabled_providers,
};
use crate::state::models::{
    Block, ChatSession, CliUsage, FsEntry, ImportEntry, Message, MessageUsage, PersistedData,
    ProviderOptions, ProviderStatus, QueuedMessage, RemoteHostStatus, SharedSession, ShellInfo,
    ThreeDProjectInfo, UsageReport, WorkflowDef,
};
use crate::ui::ansi::AnsiTerminalBuffer;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, OnceLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use uuid::Uuid;

type CachedAgentsEntry = (String, u64, usize, Arc<quorum_core::agents::AgentsSummary>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    Chat,
    ThreeD,
    Remote,
    Workflows,
    Models,
    Tools,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DockPanel {
    Files,
    Agents,
    Changes,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsTab {
    General,
    Chat,
    Providers,
    Terminal,
    Remote,
    Usage,
    Updates,
}

#[derive(Clone, Debug)]
pub struct ActiveRun {
    pub run_id: String,
    pub session_id: String,
    pub message_id: String,
}

#[derive(Clone, Debug)]
pub struct TerminalTab {
    pub id: String,
    pub title: String,
    pub shell: Option<String>,
    pub buffer: AnsiTerminalBuffer,
    pub exited: bool,
    pub exit_code: Option<i32>,
}

impl TerminalTab {
    pub fn new(id: String, title: String, shell: Option<String>, scrollback: usize) -> Self {
        Self {
            id,
            title,
            shell,
            buffer: AnsiTerminalBuffer::new(110, 16, scrollback),
            exited: false,
            exit_code: None,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct TerminalState {
    pub open: bool,
    pub tabs: Vec<TerminalTab>,
    pub active_tab_id: Option<String>,
    pub next_seq: usize,
}

impl TerminalState {
    pub fn active_tab(&self) -> Option<&TerminalTab> {
        let id = self.active_tab_id.as_deref()?;
        self.tabs
            .iter()
            .find(|t| t.id == id)
            .or_else(|| self.tabs.first())
    }

    pub fn active_tab_mut(&mut self) -> Option<&mut TerminalTab> {
        let id = self.active_tab_id.clone();
        if let Some(target) = id
            && let Some(pos) = self.tabs.iter().position(|t| t.id == target)
        {
            return self.tabs.get_mut(pos);
        }
        self.tabs.first_mut()
    }
}

#[derive(Clone, Debug, Default)]
pub struct GitChangeState {
    pub branch: String,
    pub files: Vec<(String, String)>,
    pub diff: String,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct UpdaterViewState {
    pub status: String,
    pub current_version: String,
    pub channel: String,
    pub latest_version: Option<String>,
    pub progress: Option<f32>,
    pub notes: Option<String>,
    pub last_checked_at: Option<u64>,
    pub error: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastTone {
    Info,
    Ok,
    Warn,
    Bad,
}

#[derive(Clone, Debug)]
pub struct ToastState {
    pub message: String,
    pub tone: ToastTone,
    pub undo_label: Option<String>,
}

const MAX_FILES_CACHE_DIRS: usize = 24;

pub struct AppStore {
    pub data: PersistedData,
    pub route: Route,
    pub active_session_id: Option<String>,
    pub open_tabs: Vec<String>,
    pub statuses: HashMap<String, ProviderStatus>,
    pub runs: HashMap<String, ActiveRun>,
    pub queued: HashMap<String, Vec<QueuedMessage>>,
    pub remote_host: RemoteHostStatus,
    pub usage_report: Option<UsageReport>,
    pub usage_report_rev: u64,
    pub codex_limits_at: u64,
    pub cli_usage: HashMap<String, CliUsage>,
    pub cli_usage_busy: HashSet<String>,
    pub updater: UpdaterViewState,
    pub threed_projects: Vec<ThreeDProjectInfo>,
    pub active_threed_id: Option<String>,
    pub workflows: Vec<WorkflowDef>,
    pub active_workflow_id: Option<String>,
    pub active_dock: Option<DockPanel>,
    pub options_open: bool,
    pub settings_tab: Option<SettingsTab>,
    pub import_modal_open: bool,
    pub import_entries: Vec<ImportEntry>,
    pub terminal_by_chat: HashMap<String, TerminalState>,
    pub terminal_shells: Vec<ShellInfo>,
    pub files_cache: HashMap<String, Vec<FsEntry>>,
    pub git_changes: GitChangeState,
    pub collapsed_groups: HashSet<String>,
    pub expanded_thinking: HashSet<String>,
    pub toast: Option<ToastState>,
    pub dirty_profile: bool,
    pub dirty_since: Option<Instant>,
    pub dirty_session_ids: HashSet<String>,
    pub dirty_all_sessions: bool,
    pub sessions_rev: u64,
    pub sidebar_rev: u64,
    pub agents_rev: u64,
    pub usage_tokens_rev: u64,
    pub settings_rev: u64,
    pub remote_rev: u64,
    pub pending_ack_runs: Vec<(String, String, String)>,
    pub profile_read_only: bool,
    agents_cache: RefCell<Option<CachedAgentsEntry>>,
}

impl AppStore {
    pub fn new(mut data: PersistedData) -> Self {
        if data.settings.default_cwd.is_empty()
            && let Some(home) = std::env::var_os("HOME")
        {
            data.settings.default_cwd = home.to_string_lossy().into_owned();
        }
        let first_id = data.sessions.first().map(|s| s.id.clone());
        let open_tabs = first_id.iter().cloned().collect();
        Self {
            updater: UpdaterViewState {
                status: "idle".to_owned(),
                current_version: option_env!("QUORUM_RELEASE_VERSION")
                    .map(|v| v.trim_start_matches('v'))
                    .filter(|v| !v.is_empty())
                    .unwrap_or(env!("CARGO_PKG_VERSION"))
                    .to_owned(),
                channel: data.settings.update_channel.clone(),
                ..Default::default()
            },
            data,
            route: Route::Chat,
            active_session_id: first_id,
            open_tabs,
            statuses: HashMap::new(),
            runs: HashMap::new(),
            queued: HashMap::new(),
            remote_host: RemoteHostStatus::default(),
            usage_report: None,
            usage_report_rev: 0,
            codex_limits_at: 0,
            cli_usage: HashMap::new(),
            cli_usage_busy: HashSet::new(),
            threed_projects: Vec::new(),
            active_threed_id: None,
            workflows: Vec::new(),
            active_workflow_id: None,
            active_dock: None,
            options_open: false,
            settings_tab: None,
            import_modal_open: false,
            import_entries: Vec::new(),
            terminal_by_chat: HashMap::new(),
            terminal_shells: Vec::new(),
            files_cache: HashMap::new(),
            git_changes: GitChangeState::default(),
            collapsed_groups: HashSet::new(),
            expanded_thinking: HashSet::new(),
            toast: None,
            dirty_profile: false,
            dirty_since: None,
            dirty_session_ids: HashSet::new(),
            dirty_all_sessions: false,
            sessions_rev: 1,
            sidebar_rev: 1,
            agents_rev: 1,
            usage_tokens_rev: 1,
            settings_rev: 1,
            remote_rev: 1,
            pending_ack_runs: Vec::new(),
            profile_read_only: false,
            agents_cache: RefCell::new(None),
        }
    }

    pub fn mark_dirty(&mut self) {
        self.dirty_profile = true;
        self.dirty_since = Some(Instant::now());
        self.remote_rev = self.remote_rev.wrapping_add(1);
    }

    pub fn mark_settings_dirty(&mut self) {
        self.settings_rev = self.settings_rev.wrapping_add(1);
        self.mark_dirty();
    }

    pub fn mark_sessions_dirty(&mut self) {
        if let Some(active) = self.active_session_id.clone() {
            self.dirty_session_ids.insert(active);
        }
        self.sessions_rev = self.sessions_rev.wrapping_add(1);
        self.sidebar_rev = self.sidebar_rev.wrapping_add(1);
        self.agents_rev = self.agents_rev.wrapping_add(1);
        self.usage_tokens_rev = self.usage_tokens_rev.wrapping_add(1);
        self.mark_dirty();
    }

    pub fn mark_session_dirty(&mut self, session_id: &str) {
        self.dirty_session_ids.insert(session_id.to_owned());
        self.sessions_rev = self.sessions_rev.wrapping_add(1);
        self.sidebar_rev = self.sidebar_rev.wrapping_add(1);
        self.agents_rev = self.agents_rev.wrapping_add(1);
        self.usage_tokens_rev = self.usage_tokens_rev.wrapping_add(1);
        self.mark_dirty();
    }

    /// Lightweight dirty mark for streaming deltas: avoids busting sidebar/token caches 60x/sec.
    fn mark_stream_dirty(&mut self, session_id: &str, touch_agents: bool, touch_usage: bool) {
        self.dirty_session_ids.insert(session_id.to_owned());
        self.sessions_rev = self.sessions_rev.wrapping_add(1);
        if touch_agents {
            self.agents_rev = self.agents_rev.wrapping_add(1);
        }
        if touch_usage {
            self.usage_tokens_rev = self.usage_tokens_rev.wrapping_add(1);
        }
        self.mark_dirty();
    }

    pub fn is_provider_enabled(&self, provider: &str) -> bool {
        !self
            .data
            .settings
            .disabled_providers
            .iter()
            .any(|d| d == provider)
    }

    pub fn is_session_deferred(&self, session_id: &str) -> bool {
        self.data
            .sessions
            .iter()
            .find(|s| s.id == session_id)
            .is_some_and(|s| s.messages_deferred)
    }

    pub fn has_deferred_sessions(&self) -> bool {
        self.data.sessions.iter().any(|s| s.messages_deferred)
    }

    pub fn apply_hydrated_session(&mut self, loaded: ChatSession) -> bool {
        let is_running = self.is_session_running(&loaded.id);
        let Some(existing) = self.data.sessions.iter_mut().find(|s| s.id == loaded.id) else {
            return false;
        };
        if !existing.messages_deferred {
            return false;
        }
        // Preserve header metadata if it was edited before messages finished loading.
        let mut messages = loaded.messages;
        if !is_running {
            clear_stale_running_tools(&mut messages);
        }
        existing.messages = messages;
        existing.messages_deferred = false;
        existing.deferred_message_count = existing.messages.len();
        for (k, v) in loaded.extra {
            existing.extra.entry(k).or_insert(v);
        }
        self.sessions_rev = self.sessions_rev.wrapping_add(1);
        self.sidebar_rev = self.sidebar_rev.wrapping_add(1);
        self.agents_rev = self.agents_rev.wrapping_add(1);
        self.usage_tokens_rev = self.usage_tokens_rev.wrapping_add(1);
        self.remote_rev = self.remote_rev.wrapping_add(1);
        true
    }

    /// Clears `messages_deferred` when a session has no stored row or failed to load so the UI
    /// never remains stuck on an infinite loading spinner.
    pub fn clear_deferred_flag(&mut self, session_id: &str) -> bool {
        let Some(existing) = self.data.sessions.iter_mut().find(|s| s.id == session_id) else {
            return false;
        };
        if !existing.messages_deferred {
            return false;
        }
        existing.messages_deferred = false;
        existing.deferred_message_count = existing.messages.len();
        self.sessions_rev = self.sessions_rev.wrapping_add(1);
        self.sidebar_rev = self.sidebar_rev.wrapping_add(1);
        self.remote_rev = self.remote_rev.wrapping_add(1);
        true
    }

    pub fn take_incremental_save_snapshot(&mut self) -> IncrementalSaveSnapshot {
        let dirty_ids = std::mem::take(&mut self.dirty_session_ids);
        let save_all = std::mem::replace(&mut self.dirty_all_sessions, false);
        IncrementalSaveSnapshot {
            meta_only: self.data.meta_without_sessions(),
            sessions: self.data.sessions.clone(),
            dirty_ids,
            save_all,
        }
    }

    pub fn insert_files_cache(&mut self, dir: String, entries: Vec<FsEntry>) {
        if self.files_cache.len() >= MAX_FILES_CACHE_DIRS
            && !self.files_cache.contains_key(&dir)
            && let Some(first_key) = self.files_cache.keys().next().cloned()
        {
            self.files_cache.remove(&first_key);
        }
        self.files_cache.insert(dir, entries);
    }

    pub fn active_session(&self) -> Option<&ChatSession> {
        let id = self.active_session_id.as_deref()?;
        self.data.sessions.iter().find(|s| s.id == id).map(|s| &**s)
    }

    pub fn active_session_mut(&mut self) -> Option<&mut ChatSession> {
        let id = self.active_session_id.clone()?;
        self.data
            .sessions
            .iter_mut()
            .find(|s| s.id == id)
            .map(|s| &mut **s)
    }

    pub fn is_session_running(&self, session_id: &str) -> bool {
        self.runs.values().any(|r| r.session_id == session_id)
    }

    pub fn active_run_id(&self, session_id: &str) -> Option<String> {
        self.runs
            .values()
            .find(|r| r.session_id == session_id)
            .map(|r| r.run_id.clone())
    }

    pub fn create_session(&mut self, cwd: Option<String>, provider: Option<String>) -> String {
        self.create_session_with_tab(cwd, provider, false)
    }

    pub fn create_session_with_tab(
        &mut self,
        cwd: Option<String>,
        provider: Option<String>,
        open_new_tab: bool,
    ) -> String {
        let enabled = enabled_providers(
            &self.data.settings.provider_order,
            &self.data.settings.disabled_providers,
        );
        let chosen_provider = provider
            .or_else(|| {
                if enabled
                    .iter()
                    .any(|&p| p == self.data.settings.default_provider)
                {
                    Some(self.data.settings.default_provider.clone())
                } else {
                    enabled.first().map(|p| (*p).to_owned())
                }
            })
            .unwrap_or_else(|| "claude".to_owned());

        let mut options = self
            .data
            .settings
            .provider_defaults
            .get(&chosen_provider)
            .cloned()
            .unwrap_or_else(|| default_options_for_provider(&chosen_provider));
        // Provider system prompt stays live in settings.provider_defaults and layers at send time.
        options.system_prompt = None;
        if options.model.is_none() {
            options.model = default_visible_model(
                &chosen_provider,
                &self.statuses,
                self.data
                    .settings
                    .custom_models
                    .get(&chosen_provider)
                    .map(Vec::as_slice),
                &self.data.settings.hidden_models,
                self.data.settings.show_older_models.unwrap_or(false),
            );
        }
        if options.chat_mode.is_none() {
            options.chat_mode = Some("coding".to_owned());
        }

        let resolved_cwd = cwd
            .filter(|c| !c.trim().is_empty())
            .or_else(|| self.active_session().map(|s| s.cwd.clone()))
            .filter(|c| !c.trim().is_empty())
            .or_else(|| self.data.recent_projects.first().cloned())
            .unwrap_or_else(|| self.data.settings.default_cwd.clone());

        let id = Uuid::new_v4().to_string();
        let now = now_ms();
        let session = ChatSession {
            id: id.clone(),
            title: "Neuer Chat".to_owned(),
            cwd: resolved_cwd,
            provider: chosen_provider,
            options,
            pinned: Some(false),
            goal: None,
            provider_sessions: HashMap::new(),
            messages: Vec::new(),
            created_at: now,
            updated_at: now,
            extra: HashMap::new(),
            messages_deferred: false,
            deferred_message_count: 0,
        };
        self.data.sessions.insert(0, SharedSession::new(session));
        self.select_session(&id, open_new_tab);
        self.mark_session_dirty(&id);
        id
    }

    pub fn select_session(&mut self, session_id: &str, open_new_tab: bool) {
        let previous = self.active_session_id.clone();
        self.active_session_id = Some(session_id.to_owned());
        self.route = Route::Chat;
        if self.open_tabs.iter().any(|t| t == session_id) {
            return;
        }
        if open_new_tab || self.open_tabs.is_empty() {
            self.open_tabs.push(session_id.to_owned());
            return;
        }
        if let Some(prev_id) = previous
            && let Some(slot) = self.open_tabs.iter_mut().find(|t| **t == prev_id)
        {
            *slot = session_id.to_owned();
            return;
        }
        self.open_tabs.push(session_id.to_owned());
    }

    pub fn close_tab(&mut self, session_id: &str) {
        self.open_tabs.retain(|t| t != session_id);
        if self.active_session_id.as_deref() == Some(session_id) {
            self.active_session_id = self
                .open_tabs
                .last()
                .cloned()
                .or_else(|| self.data.sessions.first().map(|s| s.id.clone()));
        }
    }

    pub fn toggle_pin(&mut self, session_id: &str) {
        let Some(session) = self.data.sessions.iter_mut().find(|s| s.id == session_id) else {
            return;
        };
        let next = !session.pinned.unwrap_or(false);
        session.pinned = Some(next);
        self.mark_session_dirty(session_id);
    }

    pub fn rename_session(&mut self, session_id: &str, title: &str) -> bool {
        let trimmed = title.trim();
        if trimmed.is_empty() {
            return false;
        }
        let Some(session) = self.data.sessions.iter_mut().find(|s| s.id == session_id) else {
            return false;
        };
        session.title = trimmed.to_owned();
        session.updated_at = now_ms();
        self.mark_session_dirty(session_id);
        true
    }

    pub fn delete_session(&mut self, session_id: &str) -> Option<SharedSession> {
        let pos = self.data.sessions.iter().position(|s| s.id == session_id)?;
        let removed = self.data.sessions.remove(pos);
        for msg in &removed.messages {
            let prefix = format!("{}-", msg.id);
            self.expanded_thinking.retain(|k| !k.starts_with(&prefix));
        }
        self.open_tabs.retain(|t| t != session_id);
        self.queued.remove(session_id);
        self.runs.retain(|_, r| r.session_id != session_id);
        if self.active_session_id.as_deref() == Some(session_id) {
            self.active_session_id = self
                .open_tabs
                .last()
                .cloned()
                .or_else(|| self.data.sessions.first().map(|s| s.id.clone()));
        }
        self.mark_sessions_dirty();
        Some(removed)
    }

    pub fn restore_session(&mut self, session: SharedSession) {
        let id = session.id.clone();
        self.data.sessions.insert(0, session);
        self.select_session(&id, true);
        self.mark_session_dirty(&id);
    }

    pub fn delete_message(&mut self, session_id: &str, message_id: &str) -> bool {
        let Some(session) = self.data.sessions.iter_mut().find(|s| s.id == session_id) else {
            return false;
        };
        let before = session.messages.len();
        session.messages.retain(|m| m.id != message_id);
        if session.messages.len() == before {
            return false;
        }
        let prefix = format!("{message_id}-");
        self.expanded_thinking.retain(|k| !k.starts_with(&prefix));
        session.updated_at = now_ms();
        self.mark_session_dirty(session_id);
        true
    }

    pub fn finish_cancelled_run(&mut self, run_id: &str) -> Option<String> {
        let route = self.runs.remove(run_id)?;
        if let Some(session) = self
            .data
            .sessions
            .iter_mut()
            .find(|s| s.id == route.session_id)
            && let Some(msg) = session
                .messages
                .iter_mut()
                .find(|m| m.id == route.message_id)
        {
            for block in &mut msg.blocks {
                if let Block::Tool { running, .. } = block {
                    *running = Some(false);
                }
            }
            msg.extra.insert("workerDone".to_owned(), Value::Bool(true));
            session.updated_at = now_ms();
        }
        self.mark_session_dirty(&route.session_id);
        Some(route.session_id)
    }

    pub fn fail_active_run(&mut self, run_id: &str, error: String) -> Option<String> {
        let route = self.runs.remove(run_id)?;
        if let Some(session) = self
            .data
            .sessions
            .iter_mut()
            .find(|s| s.id == route.session_id)
            && let Some(msg) = session
                .messages
                .iter_mut()
                .find(|m| m.id == route.message_id)
        {
            for block in &mut msg.blocks {
                if let Block::Tool { running, .. } = block {
                    *running = Some(false);
                }
            }
            msg.error = Some(error);
            msg.extra.insert("workerDone".to_owned(), Value::Bool(true));
            session.updated_at = now_ms();
        }
        self.mark_session_dirty(&route.session_id);
        Some(route.session_id)
    }

    /// Re-attaches active or unacknowledged durable chat jobs discovered on backend startup.
    pub fn recover_background_jobs(&mut self, jobs: &[Value]) -> HashMap<String, u64> {
        let mut cursors = HashMap::new();
        let mut changed = false;

        for job in jobs {
            if job["forgotten"].as_bool().unwrap_or(false) {
                continue;
            }
            let Some(run_id) = job["runId"].as_str().filter(|s| !s.is_empty()) else {
                continue;
            };
            let acknowledged = job["acknowledged"].as_bool().unwrap_or(false);
            if acknowledged && !self.runs.contains_key(run_id) {
                continue;
            }
            let Some(chat_id) = job["chatId"].as_str().filter(|s| !s.is_empty()) else {
                continue;
            };
            let Some(message_id) = job["messageId"].as_str().filter(|s| !s.is_empty()) else {
                continue;
            };

            let status = job["state"]["status"].as_str().unwrap_or_default();
            let state_seq = job["state"]["sequence"].as_u64().unwrap_or(0);
            let is_terminal = matches!(status, "completed" | "failed" | "cancelled");

            let Some(sess_idx) = self.data.sessions.iter().position(|s| s.id == chat_id) else {
                if let Some(snap_val) = job.get("snapshot").filter(|v| v.is_object())
                    && let Ok(mut restored) =
                        serde_json::from_value::<ChatSession>(snap_val.clone())
                {
                    restored.messages_deferred = false;
                    restored.deferred_message_count = restored.messages.len();
                    self.data.sessions.insert(0, SharedSession::new(restored));
                    self.runs.insert(
                        run_id.to_owned(),
                        ActiveRun {
                            run_id: run_id.to_owned(),
                            session_id: chat_id.to_owned(),
                            message_id: message_id.to_owned(),
                        },
                    );
                    cursors.insert(run_id.to_owned(), 0);
                    changed = true;
                }
                continue;
            };

            // Skip deferred sessions until hydrated; if already hydrated, merge any unsaved tail
            // messages from the job snapshot and resume from the last persisted sequence.
            let session = &mut self.data.sessions[sess_idx];
            if session.messages_deferred {
                if !is_terminal {
                    self.runs.insert(
                        run_id.to_owned(),
                        ActiveRun {
                            run_id: run_id.to_owned(),
                            session_id: chat_id.to_owned(),
                            message_id: message_id.to_owned(),
                        },
                    );
                    cursors.insert(run_id.to_owned(), 0);
                    changed = true;
                }
                continue;
            }

            if !session.messages.iter().any(|m| m.id == message_id)
                && let Some(snap_msgs) = job["snapshot"]["messages"].as_array()
            {
                let known: HashSet<String> =
                    session.messages.iter().map(|m| m.id.clone()).collect();
                for raw_msg in snap_msgs {
                    if let Ok(msg) = serde_json::from_value::<Message>(raw_msg.clone())
                        && !known.contains(&msg.id)
                    {
                        session.messages.push(msg);
                        changed = true;
                    }
                }
            }

            let Some(message) = session.messages.iter().find(|m| m.id == message_id) else {
                continue;
            };
            let same_run = message
                .extra
                .get("workerRunId")
                .and_then(Value::as_str)
                .is_some_and(|r| r == run_id);
            let cursor = if same_run {
                message
                    .extra
                    .get("workerSequence")
                    .and_then(Value::as_u64)
                    .unwrap_or(0)
            } else {
                0
            };
            let already_done = same_run
                && message
                    .extra
                    .get("workerDone")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
            if is_terminal && (already_done || (cursor >= state_seq && cursor > 0)) {
                self.runs.remove(run_id);
                continue;
            }

            self.runs.insert(
                run_id.to_owned(),
                ActiveRun {
                    run_id: run_id.to_owned(),
                    session_id: chat_id.to_owned(),
                    message_id: message_id.to_owned(),
                },
            );
            cursors.insert(run_id.to_owned(), cursor);
            changed = true;
        }

        if changed {
            self.sessions_rev = self.sessions_rev.wrapping_add(1);
            self.sidebar_rev = self.sidebar_rev.wrapping_add(1);
            self.agents_rev = self.agents_rev.wrapping_add(1);
            self.remote_rev = self.remote_rev.wrapping_add(1);
        }
        cursors
    }

    #[cfg(test)]
    pub fn prepare_send(
        &mut self,
        session_id: &str,
        text: String,
        attachments: &[String],
    ) -> Option<(ActiveRun, Value, Value, String)> {
        self.prepare_send_with_display(session_id, text.clone(), text, attachments)
    }

    pub fn prepare_send_with_display(
        &mut self,
        session_id: &str,
        visible_text: String,
        prompt_text: String,
        attachments: &[String],
    ) -> Option<(ActiveRun, Value, Value, String)> {
        let now = now_ms();
        let user_msg_id = Uuid::new_v4().to_string();
        let asst_msg_id = Uuid::new_v4().to_string();
        let run_id = Uuid::new_v4().to_string();

        let shared = self.data.sessions.iter_mut().find(|s| s.id == session_id)?;
        let session: &mut ChatSession = &mut *shared;
        let title_seed = if !visible_text.trim().is_empty() {
            visible_text.clone()
        } else {
            attachments
                .first()
                .and_then(|p| std::path::Path::new(p).file_name())
                .and_then(|n| n.to_str())
                .unwrap_or("Anhang")
                .to_owned()
        };
        if session.messages.is_empty()
            && (session.title.is_empty() || session.title == "Neuer Chat")
        {
            session.title = clip_title(&title_seed);
        }

        let image_paths: Vec<String> = attachments
            .iter()
            .filter(|p| is_image_path(p))
            .cloned()
            .collect();
        let structured_attachments: Vec<Value> = attachments
            .iter()
            .map(|path| {
                let name = std::path::Path::new(path)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or(path)
                    .to_owned();
                let kind = if is_image_path(path) { "image" } else { "file" };
                json!({ "name": name, "path": path, "kind": kind })
            })
            .collect();

        let mut user_blocks = Vec::new();
        if !visible_text.trim().is_empty() {
            user_blocks.push(Block::Text { text: visible_text });
        }
        for path in &image_paths {
            user_blocks.push(Block::Image {
                path: path.clone(),
                engine: None,
            });
        }
        let non_image_notes: Vec<String> = attachments
            .iter()
            .filter(|p| !is_image_path(p))
            .map(|p| format!("[Anhang: {p}]"))
            .collect();
        if !non_image_notes.is_empty() && user_blocks.is_empty() {
            user_blocks.push(Block::Text {
                text: non_image_notes.join("\n"),
            });
        }

        let provider = session.provider.clone();
        let stateless = matches!(provider.as_str(), "ollama" | "api" | "local");
        let history: Vec<Value> = if stateless {
            session
                .messages
                .iter()
                .filter_map(|m| {
                    let body = m
                        .blocks
                        .iter()
                        .filter_map(|b| match b {
                            Block::Text { text } => Some(text.as_str()),
                            _ => None,
                        })
                        .collect::<Vec<_>>()
                        .join("\n");
                    if body.trim().is_empty() {
                        return None;
                    }
                    Some(json!({ "role": m.role, "content": body }))
                })
                .collect()
        } else {
            Vec::new()
        };

        let mut user_extra = HashMap::new();
        if !structured_attachments.is_empty() {
            user_extra.insert(
                "attachments".to_owned(),
                Value::Array(structured_attachments),
            );
        }
        session.messages.push(Message {
            id: user_msg_id.clone(),
            role: "user".to_owned(),
            provider: None,
            model: None,
            blocks: user_blocks,
            created_at: now,
            images: image_paths.clone(),
            extra: user_extra,
            ..Default::default()
        });
        let model = session.options.model.clone();
        let cwd = session.cwd.clone();
        let resume_id = session.provider_sessions.get(&provider).cloned();
        let mut options = session.options.clone();
        let image_gen_engine = if options.chat_mode.as_deref() == Some("image") {
            options
                .image_gen
                .clone()
                .filter(|engine| !engine.trim().is_empty())
        } else {
            None
        };
        let live_claude = provider == "claude"
            && options
                .extra
                .get("liveInput")
                .and_then(Value::as_bool)
                .unwrap_or(true);

        let mut asst_extra = HashMap::new();
        asst_extra.insert("workerRunId".to_owned(), Value::String(run_id.clone()));
        asst_extra.insert("workerSequence".to_owned(), Value::from(0_u64));
        session.messages.push(Message {
            id: asst_msg_id.clone(),
            role: "assistant".to_owned(),
            provider: Some(provider.clone()),
            model,
            blocks: Vec::new(),
            created_at: now,
            extra: asst_extra,
            ..Default::default()
        });
        session.updated_at = now;
        let compact_snapshot = build_compact_chat_snapshot(session);

        options.system_prompt = quorum_core::profile::compose_system_prompt(
            self.data.settings.system_prompt.as_deref(),
            self.data
                .settings
                .provider_defaults
                .get(&provider)
                .and_then(|d| d.system_prompt.as_deref()),
            options.system_prompt.as_deref(),
        );

        let run = ActiveRun {
            run_id: run_id.clone(),
            session_id: session_id.to_owned(),
            message_id: asst_msg_id.clone(),
        };
        self.runs.insert(run_id.clone(), run.clone());
        self.mark_session_dirty(session_id);

        let prompt_payload = if non_image_notes.is_empty() {
            prompt_text
        } else if prompt_text.trim().is_empty() {
            non_image_notes.join("\n")
        } else {
            format!("{}\n\n{prompt_text}", non_image_notes.join("\n"))
        };

        let mut req = json!({
            "runId": run_id,
            "provider": provider,
            "cwd": cwd,
            "prompt": prompt_payload,
            "options": options,
            "chatId": session_id,
            "messageId": asst_msg_id,
        });
        if live_claude {
            req["live"] = Value::Bool(true);
        }
        if let Some(engine) = image_gen_engine {
            req["imageGen"] = Value::String(engine);
        }
        if !image_paths.is_empty() {
            req["images"] = Value::Array(image_paths.into_iter().map(Value::String).collect());
        }
        if !history.is_empty() {
            req["history"] = Value::Array(history);
        }
        if let Some(sid) = resume_id {
            req["resume"] = json!({ "sessionId": sid });
        }
        Some((run, req, compact_snapshot, user_msg_id))
    }

    /// Applies one HubEvent from the chat worker to the corresponding session message.
    /// Returns Some(session_id) when a run has completed so queued prompts can drain.
    #[cfg(test)]
    pub fn apply_run_event(&mut self, run_id: &str, event: &Value) -> Option<String> {
        self.apply_run_event_with_seq(run_id, None, event)
    }

    /// Applies one HubEvent with optional durable journal sequence deduplication.
    pub fn apply_run_event_with_seq(
        &mut self,
        run_id: &str,
        sequence: Option<u64>,
        event: &Value,
    ) -> Option<String> {
        let route = self.runs.get(run_id).cloned()?;
        let event_type = event["type"].as_str().unwrap_or_default();
        let Some(session) = self
            .data
            .sessions
            .iter_mut()
            .find(|s| s.id == route.session_id)
        else {
            if event_type == "done" {
                self.runs.remove(run_id);
            }
            return None;
        };

        if event_type == "session" {
            if let Some(sid) = event["sessionId"].as_str() {
                let prov = session.provider.clone();
                session.provider_sessions.insert(prov, sid.to_owned());
                self.mark_stream_dirty(&route.session_id, false, false);
            }
            return None;
        }

        let Some(message) = session
            .messages
            .iter_mut()
            .find(|m| m.id == route.message_id)
        else {
            if event_type == "done" {
                self.runs.remove(run_id);
            }
            return None;
        };

        if let Some(seq) = sequence {
            let same_run = message
                .extra
                .get("workerRunId")
                .and_then(Value::as_str)
                .is_some_and(|r| r == run_id);
            let last_seq = if same_run {
                message
                    .extra
                    .get("workerSequence")
                    .and_then(Value::as_u64)
                    .unwrap_or(0)
            } else {
                0
            };
            if seq <= last_seq {
                if event_type == "done" {
                    self.runs.remove(run_id);
                }
                return None;
            }
            message
                .extra
                .insert("workerRunId".to_owned(), Value::String(run_id.to_owned()));
            message
                .extra
                .insert("workerSequence".to_owned(), Value::from(seq));
        }

        let mut touch_agents = false;
        let mut touch_usage = false;
        match event_type {
            "text" => {
                if let Some(delta) = event["delta"].as_str() {
                    if delta.contains('@') || delta.contains("swarm") {
                        touch_agents = true;
                    }
                    if let Some(Block::Text { text }) = message.blocks.last_mut() {
                        text.push_str(delta);
                    } else {
                        message.blocks.push(Block::Text {
                            text: delta.to_owned(),
                        });
                    }
                }
            }
            "thinking" => {
                if let Some(delta) = event["delta"].as_str() {
                    if let Some(Block::Thinking { text }) = message.blocks.last_mut() {
                        text.push_str(delta);
                    } else {
                        message.blocks.push(Block::Thinking {
                            text: delta.to_owned(),
                        });
                    }
                }
            }
            "tool_start" => {
                touch_agents = true;
                let id = event["id"].as_str().unwrap_or_default().to_owned();
                let name = event["name"].as_str().unwrap_or("tool").to_owned();
                let parent_id = event["parentId"].as_str().map(ToOwned::to_owned);
                let input = event["input"].clone();
                if !id.is_empty()
                    && let Some(Block::Tool {
                        name: existing_name,
                        input: existing_input,
                        parent_id: existing_parent,
                        ..
                    }) = message
                        .blocks
                        .iter_mut()
                        .rev()
                        .find(|b| matches!(b, Block::Tool { id: tid, .. } if tid == &id))
                {
                    if !name.is_empty() {
                        *existing_name = name;
                    }
                    if !input.is_null() {
                        *existing_input = input;
                    }
                    if parent_id.is_some() {
                        *existing_parent = parent_id;
                    }
                } else {
                    message.blocks.push(Block::Tool {
                        id,
                        name,
                        input,
                        output: None,
                        running: Some(true),
                        is_error: Some(false),
                        parent_id,
                        extra: HashMap::new(),
                    });
                }
            }
            "tool_end" => {
                touch_agents = true;
                let id = event["id"].as_str().unwrap_or_default();
                let out_str = event["output"].as_str().map(ToOwned::to_owned);
                let err_flag = event["isError"].as_bool().unwrap_or(false);
                for block in &mut message.blocks {
                    if let Block::Tool {
                        id: tid,
                        output,
                        running,
                        is_error,
                        ..
                    } = block
                        && tid == id
                    {
                        *running = Some(false);
                        *output = out_str.clone();
                        *is_error = Some(err_flag);
                    }
                }
            }
            "text_full" => {
                if let Some(full) = event["text"].as_str() {
                    if full.contains('@') || full.contains("swarm") {
                        touch_agents = true;
                    }
                    if let Some(Block::Text { text }) = message.blocks.last_mut() {
                        *text = full.to_owned();
                    } else {
                        message.blocks.push(Block::Text {
                            text: full.to_owned(),
                        });
                    }
                }
            }
            "injected" => {
                touch_agents = true;
                if let Some(text) = event["text"].as_str() {
                    message.blocks.push(Block::Inject {
                        text: text.to_owned(),
                    });
                }
            }
            "image" => {
                if let Some(path) = event["path"].as_str() {
                    message.blocks.push(Block::Image {
                        path: path.to_owned(),
                        engine: event["engine"].as_str().map(ToOwned::to_owned),
                    });
                }
            }
            "model_project" => {
                if let Some(project_id) = event["projectId"].as_str() {
                    message.blocks.push(Block::Model {
                        project_id: project_id.to_owned(),
                    });
                }
            }
            "usage" => {
                touch_usage = true;
                let current = message.usage.get_or_insert_with(MessageUsage::default);
                if let Some(v) = json_u64(&event["inputTokens"]) {
                    current.input_tokens = Some(v);
                }
                if let Some(v) = json_u64(&event["outputTokens"]) {
                    current.output_tokens = Some(v);
                }
                if let Some(v) = json_u64(&event["cachedTokens"]) {
                    current.cached_tokens = Some(v);
                }
                if let Some(v) = event["costUsd"].as_f64() {
                    current.cost_usd = Some(v);
                }
                if let Some(v) = json_u64(&event["durationMs"]) {
                    current.duration_ms = Some(v);
                }
                if let Some(v) = json_u64(&event["turns"]) {
                    current.turns = Some(v);
                }
            }
            "notice" => {
                if event["level"].as_str() == Some("error")
                    && let Some(text) = event["text"].as_str()
                {
                    message.error = Some(text.to_owned());
                }
            }
            "done" => {
                if !event["ok"].as_bool().unwrap_or(true)
                    && let Some(err) = event["error"].as_str()
                    && !err.is_empty()
                {
                    message.error = Some(err.to_owned());
                }
                for block in &mut message.blocks {
                    if let Block::Tool { running, .. } = block {
                        *running = Some(false);
                    }
                }
                message
                    .extra
                    .insert("workerDone".to_owned(), Value::Bool(true));
                session.updated_at = now_ms();
                self.pending_ack_runs.push((
                    route.session_id.clone(),
                    route.message_id.clone(),
                    run_id.to_owned(),
                ));
                self.runs.remove(run_id);
                self.mark_session_dirty(&route.session_id);
                return Some(route.session_id);
            }
            _ => {}
        }
        self.mark_stream_dirty(&route.session_id, touch_agents, touch_usage);
        None
    }

    pub fn filtered_sessions(&self, query: &str) -> Vec<&ChatSession> {
        let needle = query.trim().to_lowercase();
        let mut list: Vec<&ChatSession> = self
            .data
            .sessions
            .iter()
            .map(|s| &**s)
            .filter(|s| {
                if self.data.hidden.iter().any(|h| h == &s.cwd) {
                    return false;
                }
                if needle.is_empty() {
                    return true;
                }
                contains_ignore_case(&s.title, &needle)
                    || contains_ignore_case(&s.cwd, &needle)
                    || contains_ignore_case(&s.provider, &needle)
            })
            .collect();

        let sort_by = self
            .data
            .settings
            .chat_list
            .sort_by
            .as_deref()
            .unwrap_or("updated");
        let asc = self.data.settings.chat_list.sort_order.as_deref() == Some("asc");

        list.sort_by(|a, b| {
            let ord = match sort_by {
                "created" => a.created_at.cmp(&b.created_at),
                "title" => cmp_ignore_case(&a.title, &b.title),
                "messages" => a.message_count().cmp(&b.message_count()),
                _ => a.updated_at.cmp(&b.updated_at),
            };
            if asc { ord } else { ord.reverse() }
        });
        list
    }

    pub fn update_active_options(&mut self, patch: impl FnOnce(&mut ProviderOptions)) {
        let Some(session) = self.active_session_mut() else {
            return;
        };
        patch(&mut session.options);
        session.updated_at = now_ms();
        self.mark_sessions_dirty();
    }

    pub fn active_session_agents(&self) -> Arc<quorum_core::agents::AgentsSummary> {
        let Some(session) = self.active_session() else {
            return Arc::new(quorum_core::agents::AgentsSummary::default());
        };
        let rev = self.agents_rev;
        let runs_len = self.runs.len();
        if let Ok(guard) = self.agents_cache.try_borrow()
            && let Some((ref sid, cached_rev, cached_runs, ref summary)) = *guard
            && sid == &session.id
            && cached_rev == rev
            && cached_runs == runs_len
        {
            return Arc::clone(summary);
        }
        let live_ids: HashSet<&str> = self
            .runs
            .values()
            .filter(|r| r.session_id == session.id)
            .map(|r| r.message_id.as_str())
            .collect();
        let computed = Arc::new(detect_session_agents(session, &live_ids));
        if let Ok(mut guard) = self.agents_cache.try_borrow_mut() {
            *guard = Some((session.id.clone(), rev, runs_len, Arc::clone(&computed)));
        }
        computed
    }

    pub fn remote_snapshot_inputs(&self) -> RemoteSnapshotInputs {
        let mut detail_ids: HashSet<String> = self
            .remote_host
            .clients
            .iter()
            .filter_map(|c| c.selected_session_id.clone())
            .collect();
        if let Some(active) = &self.active_session_id {
            detail_ids.insert(active.clone());
        }
        for s in self.data.sessions.iter().take(2) {
            detail_ids.insert(s.id.clone());
        }

        let enabled = enabled_providers(
            &self.data.settings.provider_order,
            &self.data.settings.disabled_providers,
        );
        let show_older = self.data.settings.show_older_models.unwrap_or(false);
        let mut model_labels: HashMap<(String, String), String> = HashMap::new();
        let mut providers: Vec<Value> = Vec::with_capacity(enabled.len());

        for pid in &enabled {
            let meta = crate::state::catalog::provider_meta(pid);
            let installed = self.statuses.get(*pid).is_some_and(|st| st.installed);
            let custom = self
                .data
                .settings
                .custom_models
                .get(*pid)
                .map(Vec::as_slice);
            let all_models =
                crate::state::catalog::all_models_for_provider(pid, &self.statuses, custom);
            let mut models_json: Vec<Value> = Vec::with_capacity(all_models.len());

            for m in &all_models {
                let display = crate::state::catalog::model_display_label(m);
                model_labels.insert(((*pid).to_owned(), m.id.clone()), display.clone());
                if crate::state::catalog::is_model_hidden(
                    pid,
                    &m.id,
                    &self.data.settings.hidden_models,
                ) {
                    continue;
                }
                if !show_older && m.legacy.unwrap_or(false) {
                    continue;
                }
                let efforts = crate::state::catalog::model_efforts(pid, Some(m));
                models_json.push(json!({
                    "id": m.id,
                    "label": display,
                    "group": m.group,
                    "efforts": efforts,
                    "speedTiers": m.speed_tiers,
                    "image": m.image.unwrap_or(false),
                    "imageEngine": m.image_engine,
                    "legacy": m.legacy.unwrap_or(false),
                }));
            }

            let modes_json: Vec<Value> = crate::state::catalog::modes_for_provider(pid)
                .iter()
                .map(|mode| {
                    json!({
                        "id": mode.id,
                        "label": mode.label,
                        "hint": mode.hint,
                    })
                })
                .collect();

            providers.push(json!({
                "id": meta.id,
                "name": meta.name,
                "vendor": meta.vendor,
                "color": format!("#{:06x}", meta.color),
                "installed": installed,
                "textOnly": matches!(*pid, "ollama" | "local" | "api"),
                "supportsDirect": meta.supports_direct,
                "supportsUltracode": meta.supports_ultracode,
                "modes": modes_json,
                "models": models_json,
            }));
        }

        let now = now_ms();
        let codex_limits = self
            .usage_report
            .as_ref()
            .and_then(|r| r.codex_limits.as_ref());
        let mut limits: Vec<Value> = Vec::new();
        for pid in &enabled {
            if !matches!(*pid, "claude" | "codex" | "antigravity" | "kimi") {
                continue;
            }
            let meters = crate::state::usage::current_meters(
                pid,
                self.cli_usage.get(*pid),
                codex_limits,
                now,
            );
            for meter in meters {
                limits.push(json!({
                    "provider": pid,
                    "label": meter.label,
                    "percent": meter.used,
                    "kind": "used",
                    "reset": meter.reset,
                }));
            }
        }

        let mut provider_prompts = serde_json::Map::new();
        for (pid, opts) in &self.data.settings.provider_defaults {
            if let Some(prompt) = opts
                .system_prompt
                .as_deref()
                .map(str::trim)
                .filter(|p| !p.is_empty())
            {
                provider_prompts.insert(pid.clone(), Value::String(prompt.to_owned()));
            }
        }
        let host_settings = json!({
            "systemPrompt": self.data.settings.system_prompt,
            "providerSystemPrompts": provider_prompts,
        });

        RemoteSnapshotInputs {
            sessions: self.data.sessions.clone(),
            detail_ids,
            running_ids: self.runs.values().map(|r| r.session_id.clone()).collect(),
            queued: self.queued.clone(),
            recent_projects: self.data.recent_projects.clone(),
            providers,
            limits,
            model_labels,
            host_settings,
        }
    }
}

fn detect_session_agents(
    session: &ChatSession,
    live_ids: &HashSet<&str>,
) -> quorum_core::agents::AgentsSummary {
    let msg_refs: Vec<quorum_core::agents::AgentMessageRef<'_>> = session
        .messages
        .iter()
        .map(|m| {
            let items = m
                .blocks
                .iter()
                .filter_map(|b| match b {
                    Block::Tool {
                        id,
                        name,
                        input,
                        output,
                        running,
                        is_error,
                        parent_id,
                        ..
                    } => Some(quorum_core::agents::MessageItem::Tool(
                        quorum_core::agents::ToolInputBlock {
                            id: id.as_str(),
                            name: name.as_str(),
                            input,
                            output: output.as_deref(),
                            running: running.unwrap_or(false),
                            is_error: is_error.unwrap_or(false),
                            parent_id: parent_id.as_deref(),
                        },
                    )),
                    Block::Text { text } | Block::Inject { text } => {
                        Some(quorum_core::agents::MessageItem::Text(text.as_str()))
                    }
                    _ => None,
                })
                .collect();
            quorum_core::agents::AgentMessageRef {
                id: m.id.as_str(),
                items,
            }
        })
        .collect();
    quorum_core::agents::detect_agents(&msg_refs, live_ids)
}

fn project_remote_agents_summary(session: &ChatSession, running: bool) -> Option<Value> {
    if session.messages.is_empty() {
        return None;
    }
    let mut live_ids: HashSet<&str> = HashSet::new();
    if running && let Some(last) = session.messages.last() {
        live_ids.insert(last.id.as_str());
    }
    let summary = detect_session_agents(session, &live_ids);
    if !summary.has_agents_or_swarm() {
        return None;
    }
    let mut items: Vec<Value> = Vec::new();
    if let Some(ref swarm) = summary.swarm {
        for w in &swarm.workers {
            items.push(json!({
                "name": w.roster_name.as_deref().unwrap_or(&w.title),
                "kind": "swarm",
                "status": w.status.label_de(),
                "active": w.status.is_active(),
                "waiting": w.status == quorum_core::agents::AgentStatus::Waiting,
                "model": w.model,
                "activity": w.activity,
            }));
        }
    }
    for a in &summary.agents {
        let kind = match a.kind {
            quorum_core::agents::AgentKind::SwarmWorker => "swarm",
            quorum_core::agents::AgentKind::Subagent => "subagent",
            quorum_core::agents::AgentKind::Workflow => "workflow",
            quorum_core::agents::AgentKind::Agent => "agent",
        };
        items.push(json!({
            "name": a.title,
            "kind": kind,
            "status": a.status.label_de(),
            "active": a.status.is_active(),
            "waiting": a.status == quorum_core::agents::AgentStatus::Waiting,
            "model": a.model,
            "activity": a.activity,
        }));
    }
    Some(json!({
        "activeCount": summary.active_count,
        "waitingCount": summary.waiting_count,
        "totalCount": summary.total_agent_count(),
        "swarmTitle": summary.swarm.as_ref().and_then(|s| s.title.clone()),
        "items": items,
    }))
}

fn is_image_path(path: &str) -> bool {
    let Some(ext) = std::path::Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
    else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg"
    )
}

fn project_remote_block(block: &Block) -> Value {
    match block {
        Block::Tool {
            id,
            name,
            input,
            output,
            running,
            is_error,
            ..
        } => {
            let status = if running.unwrap_or(false) {
                "running"
            } else if is_error.unwrap_or(false) {
                "error"
            } else {
                "done"
            };
            let input_str = match input {
                Value::Null => None,
                Value::String(s) if s.is_empty() => None,
                Value::String(s) => Some(s.clone()),
                other => serde_json::to_string_pretty(other).ok(),
            };
            json!({
                "kind": "tool",
                "id": id,
                "name": name,
                "status": status,
                "running": running.unwrap_or(false),
                "isError": is_error.unwrap_or(false),
                "input": input_str,
                "output": output,
            })
        }
        other => serde_json::to_value(other).unwrap_or(Value::Null),
    }
}

fn project_remote_message(msg: &Message) -> Value {
    let blocks: Vec<Value> = msg.blocks.iter().map(project_remote_block).collect();
    json!({
        "id": msg.id,
        "role": msg.role,
        "provider": msg.provider,
        "model": msg.model,
        "blocks": blocks,
        "createdAt": msg.created_at,
        "error": msg.error,
        "usage": msg.usage,
        "compaction": msg.compaction,
    })
}

fn session_live_activity(session: &ChatSession) -> Option<String> {
    let last = session.messages.last()?;
    if last.role != "assistant" {
        return Some("Antwortet …".to_owned());
    }
    for block in last.blocks.iter().rev() {
        match block {
            Block::Tool { name, running, .. } if running.unwrap_or(false) => {
                if name.is_empty() {
                    return Some("Werkzeug läuft …".to_owned());
                }
                return Some(format!("{name} …"));
            }
            Block::Thinking { .. } => return Some("Denkt nach …".to_owned()),
            Block::Text { .. } => return Some("Antwortet …".to_owned()),
            _ => {}
        }
    }
    Some("Antwortet …".to_owned())
}

pub struct RemoteSnapshotInputs {
    pub sessions: Vec<SharedSession>,
    pub detail_ids: HashSet<String>,
    pub running_ids: HashSet<String>,
    pub queued: HashMap<String, Vec<QueuedMessage>>,
    pub recent_projects: Vec<String>,
    pub providers: Vec<Value>,
    pub limits: Vec<Value>,
    pub model_labels: HashMap<(String, String), String>,
    pub host_settings: Value,
}

impl RemoteSnapshotInputs {
    pub fn into_json(self) -> Value {
        static HOST_NAME: OnceLock<String> = OnceLock::new();
        let host_name = HOST_NAME.get_or_init(|| {
            std::env::var("HOSTNAME")
                .or_else(|_| std::fs::read_to_string("/etc/hostname").map(|s| s.trim().to_owned()))
                .unwrap_or_else(|_| "Quorum Desktop".to_owned())
        });

        let mut sessions = Vec::with_capacity(self.sessions.len());
        let mut details = serde_json::Map::new();

        for s in &self.sessions {
            let running = self.running_ids.contains(&s.id);
            let queued_list = self.queued.get(&s.id).cloned().unwrap_or_default();
            let model_label = s
                .options
                .model
                .as_deref()
                .map(|mid| {
                    let canon = crate::state::catalog::canonical_model(&s.provider, mid);
                    self.model_labels
                        .get(&(s.provider.clone(), canon.clone()))
                        .or_else(|| self.model_labels.get(&(s.provider.clone(), mid.to_owned())))
                        .cloned()
                        .unwrap_or(canon)
                })
                .unwrap_or_else(|| {
                    crate::state::catalog::provider_meta(&s.provider)
                        .name
                        .to_owned()
                });
            let goal_json = s.goal.as_ref().map(|g| {
                json!({
                    "objective": g.objective,
                    "status": g.status,
                    "iteration": g.iteration,
                    "maxIterations": g.max_iterations,
                    "verifyCmd": g.verify_cmd,
                    "lastNote": g.last_note,
                })
            });
            let activity = if running {
                session_live_activity(s)
            } else {
                None
            };
            let agents_summary = if self.detail_ids.contains(&s.id) || running {
                project_remote_agents_summary(s, running)
            } else {
                None
            };
            sessions.push(json!({
                "id": s.id,
                "title": s.title,
                "cwd": s.cwd,
                "provider": s.provider,
                "model": s.options.model,
                "modelLabel": model_label,
                "imageGen": s.options.image_gen,
                "effort": s.options.effort,
                "speed": s.options.speed,
                "ultracode": s.options.ultracode.unwrap_or(false),
                "chatMode": s.options.chat_mode.clone().unwrap_or_else(|| "coding".to_owned()),
                "permissionMode": crate::state::catalog::current_mode_id(&s.provider, &s.options),
                "systemPrompt": s.options.system_prompt,
                "goal": goal_json,
                "agentsSummary": agents_summary,
                "pinned": s.pinned.unwrap_or(false),
                "updatedAt": s.updated_at,
                "createdAt": s.created_at,
                "messageCount": s.message_count(),
                "running": running,
                "compacting": false,
                "queuedCount": queued_list.len(),
                "activity": activity,
            }));
            if self.detail_ids.contains(&s.id) && !s.messages_deferred {
                let messages: Vec<Value> = s.messages.iter().map(project_remote_message).collect();
                details.insert(
                    s.id.clone(),
                    json!({
                        "id": s.id,
                        "messages": messages,
                        "queued": queued_list,
                    }),
                );
            }
        }

        json!({
            "hostName": host_name,
            "updatedAt": now_ms(),
            "sessions": sessions,
            "details": details,
            "providers": self.providers,
            "projects": self.recent_projects,
            "limits": self.limits,
            "hostSettings": self.host_settings,
        })
    }
}

fn contains_ignore_case(haystack: &str, needle_lower: &str) -> bool {
    if needle_lower.is_empty() {
        return true;
    }
    if haystack.is_ascii() && needle_lower.is_ascii() {
        let hay = haystack.as_bytes();
        let ndl = needle_lower.as_bytes();
        return hay.windows(ndl.len()).any(|w| w.eq_ignore_ascii_case(ndl));
    }
    haystack.to_lowercase().contains(needle_lower)
}

fn cmp_ignore_case(a: &str, b: &str) -> std::cmp::Ordering {
    let mut ca = a.chars().flat_map(char::to_lowercase);
    let mut cb = b.chars().flat_map(char::to_lowercase);
    loop {
        match (ca.next(), cb.next()) {
            (Some(x), Some(y)) if x == y => continue,
            (Some(x), Some(y)) => return x.cmp(&y),
            (None, None) => return std::cmp::Ordering::Equal,
            (None, Some(_)) => return std::cmp::Ordering::Less,
            (Some(_), None) => return std::cmp::Ordering::Greater,
        }
    }
}

pub fn clip_title(text: &str) -> String {
    let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = flat.chars();
    let clipped: String = chars.by_ref().take(54).collect();
    if chars.next().is_some() {
        return format!("{clipped}…");
    }
    if clipped.is_empty() {
        return "Neuer Chat".to_owned();
    }
    clipped
}

pub fn format_ago(ts: u64) -> String {
    let now = now_ms();
    let mins = now.saturating_sub(ts) / 60_000;
    if mins < 1 {
        return "jetzt".to_owned();
    }
    if mins < 60 {
        return format!("{mins}m");
    }
    let hours = mins / 60;
    if hours < 24 {
        return format!("{hours}h");
    }
    format!("{}d", hours / 24)
}

pub fn short_path(path: &str) -> String {
    let trimmed = path.trim_end_matches(['/', '\\']);
    trimmed
        .rsplit(['/', '\\'])
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or(path)
        .to_owned()
}

fn clear_stale_running_tools(messages: &mut [Message]) {
    for msg in messages {
        for block in &mut msg.blocks {
            if let Block::Tool { running, .. } = block
                && running.unwrap_or(false)
            {
                *running = Some(false);
            }
        }
    }
}

fn json_u64(val: &Value) -> Option<u64> {
    val.as_u64().or_else(|| {
        val.as_f64()
            .filter(|f| f.is_finite() && *f >= 0.0)
            .map(|f| f.round() as u64)
    })
}

/// Builds a lightweight recovery snapshot carrying only session metadata and the last 4 messages
/// so launching a run in a long chat never sends megabytes of redundant history over stdio.
fn build_compact_chat_snapshot(session: &ChatSession) -> Value {
    let tail_start = session.messages.len().saturating_sub(4);
    let tail_messages = &session.messages[tail_start..];
    json!({
        "id": session.id,
        "title": session.title,
        "cwd": session.cwd,
        "provider": session.provider,
        "options": session.options,
        "pinned": session.pinned,
        "providerSessions": session.provider_sessions,
        "messages": tail_messages,
        "createdAt": session.created_at,
        "updatedAt": session.updated_at,
    })
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn creates_sends_streams_and_finishes_chat_run() {
        let mut store = AppStore::new(PersistedData::default());
        let sid = store.create_session(Some("/tmp/demo".to_owned()), Some("kimi".to_owned()));
        let (run, req, _session_handle, _user_msg_id) =
            match store.prepare_send(&sid, "Hallo Quorum".to_owned(), &[]) {
                Some(tuple) => tuple,
                None => panic!("expected prepared run"),
            };
        assert_eq!(req["provider"], "kimi");
        assert!(store.is_session_running(&sid));

        store.apply_run_event(
            &run.run_id,
            &json!({ "type": "thinking", "delta": "Plan..." }),
        );
        store.apply_run_event(&run.run_id, &json!({ "type": "text", "delta": "Hallo " }));
        store.apply_run_event(&run.run_id, &json!({ "type": "text", "delta": "Welt!" }));
        let done = store.apply_run_event(&run.run_id, &json!({ "type": "done", "ok": true }));
        assert_eq!(done.as_deref(), Some(sid.as_str()));
        assert!(!store.is_session_running(&sid));

        let session = match store.active_session() {
            Some(s) => s,
            None => panic!("expected active session"),
        };
        assert_eq!(session.messages.len(), 2);
        assert_eq!(session.messages[1].blocks.len(), 2);
    }

    #[test]
    fn deferred_hydration_preserves_header_edits_and_counts() {
        let deferred = ChatSession {
            id: "s-deferred".to_owned(),
            title: "Original".to_owned(),
            pinned: Some(false),
            messages_deferred: true,
            deferred_message_count: 3,
            ..Default::default()
        };
        let mut data = PersistedData::default();
        data.sessions.push(SharedSession::new(deferred));
        let mut store = AppStore::new(data);
        assert!(store.is_session_deferred("s-deferred"));
        assert!(store.data.sessions[0].has_messages());
        assert_eq!(store.data.sessions[0].message_count(), 3);

        // Pin and rename before full messages finish hydrating.
        store.toggle_pin("s-deferred");
        assert!(store.rename_session("s-deferred", "Pinned & Renamed"));

        let loaded = ChatSession {
            id: "s-deferred".to_owned(),
            title: "Original".to_owned(),
            pinned: Some(false),
            messages: vec![
                Message {
                    id: "m1".to_owned(),
                    role: "user".to_owned(),
                    ..Default::default()
                },
                Message {
                    id: "m2".to_owned(),
                    role: "assistant".to_owned(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        assert!(store.apply_hydrated_session(loaded));
        assert!(!store.is_session_deferred("s-deferred"));
        assert_eq!(store.data.sessions[0].title, "Pinned & Renamed");
        assert_eq!(store.data.sessions[0].pinned, Some(true));
        assert_eq!(store.data.sessions[0].messages.len(), 2);
        assert_eq!(store.data.sessions[0].message_count(), 2);
    }

    #[test]
    fn layers_global_provider_and_chat_system_prompts_and_inherits_provider_defaults() {
        let mut data = PersistedData::default();
        data.settings.system_prompt = Some("Always follow Pureline 2.0".to_owned());
        data.settings.provider_defaults.insert(
            "claude".to_owned(),
            ProviderOptions {
                model: Some("claude-opus-5-5".to_owned()),
                effort: Some("high".to_owned()),
                permission: Some("plan".to_owned()),
                extra_args: Some("--verbose".to_owned()),
                system_prompt: Some("Prefer cargo clippy checks".to_owned()),
                ..Default::default()
            },
        );
        let mut store = AppStore::new(data);
        let sid = store.create_session(Some("/tmp/proj".to_owned()), Some("claude".to_owned()));
        let sess = store.active_session().unwrap();
        assert_eq!(sess.options.model.as_deref(), Some("claude-opus-5-5"));
        assert_eq!(sess.options.effort.as_deref(), Some("high"));
        assert_eq!(sess.options.permission.as_deref(), Some("plan"));
        assert_eq!(sess.options.extra_args.as_deref(), Some("--verbose"));
        // Provider system prompt stays live in settings rather than being duplicated onto the session.
        assert_eq!(sess.options.system_prompt, None);

        if let Some(active) = store.active_session_mut() {
            active.options.system_prompt = Some("Focus on auth module".to_owned());
        }
        let (_run, req, _handle, _mid) = store
            .prepare_send(&sid, "Check code".to_owned(), &[])
            .unwrap();
        assert_eq!(
            req["options"]["systemPrompt"],
            "Always follow Pureline 2.0\n\nPrefer cargo clippy checks\n\nFocus on auth module"
        );
    }

    #[test]
    fn remote_snapshot_projects_providers_limits_goals_tools_and_host_settings() {
        let mut data = PersistedData::default();
        data.settings.provider_order = vec!["kimi".to_owned(), "claude".to_owned()];
        data.settings.disabled_providers = vec!["codex".to_owned()];
        data.settings.system_prompt = Some("Global prompt".to_owned());
        data.settings.provider_defaults.insert(
            "kimi".to_owned(),
            ProviderOptions {
                system_prompt: Some("Kimi prompt".to_owned()),
                ..Default::default()
            },
        );
        let mut store = AppStore::new(data);
        let sid = store.create_session(Some("/tmp/demo".to_owned()), Some("kimi".to_owned()));
        if let Some(sess) = store.data.sessions.iter_mut().find(|s| s.id == sid) {
            sess.options.system_prompt = Some("Chat prompt".to_owned());
            sess.goal = Some(quorum_core::goal::GoalState::new(
                "Alle Checks grün".to_owned(),
                Some("cargo test".to_owned()),
                10,
            ));
            sess.messages.push(Message {
                id: "m1".to_owned(),
                role: "assistant".to_owned(),
                blocks: vec![Block::Tool {
                    id: "t1".to_owned(),
                    name: "run_command".to_owned(),
                    input: json!({ "cmd": "cargo test" }),
                    output: Some("ok".to_owned()),
                    running: Some(false),
                    is_error: Some(false),
                    parent_id: None,
                    extra: HashMap::new(),
                }],
                ..Default::default()
            });
        }
        store.cli_usage.insert(
            "kimi".to_owned(),
            CliUsage {
                provider: "kimi".to_owned(),
                ok: true,
                meters: vec![crate::state::models::UsageMeter {
                    label: "Monthly limit".to_owned(),
                    percent: 42.0,
                    reset: Some("resets in 5d".to_owned()),
                    group: None,
                    kind: "used".to_owned(),
                }],
                ..Default::default()
            },
        );
        // Codex is disabled so its limits must not be projected.
        store.usage_report = Some(UsageReport {
            days: Vec::new(),
            codex_limits: Some(crate::state::models::CodexLimits {
                plan: Some("pro".to_owned()),
                primary: Some(crate::state::models::RateWindow {
                    used_percent: 30.0,
                    window_minutes: 300,
                    resets_at: 2_000_000_000,
                }),
                secondary: None,
                at: now_ms(),
            }),
        });

        let snap = store.remote_snapshot_inputs().into_json();
        let providers = snap["providers"].as_array().unwrap();
        assert_eq!(providers[0]["id"], "kimi");
        assert!(!providers.iter().any(|p| p["id"] == "codex"));
        let kimi_models = providers[0]["models"].as_array().unwrap();
        assert!(!kimi_models.is_empty());
        assert_eq!(kimi_models[0]["efforts"], json!(["low", "high", "max"]));

        let limits = snap["limits"].as_array().unwrap();
        assert_eq!(limits.len(), 1);
        assert_eq!(limits[0]["provider"], "kimi");
        assert_eq!(limits[0]["label"], "Monthly limit");
        assert_eq!(limits[0]["kind"], "used");

        let s0 = &snap["sessions"][0];
        assert_eq!(s0["chatMode"], "coding");
        assert_eq!(s0["modelLabel"], "Kimi K3.1 Pro");
        assert_eq!(s0["systemPrompt"], "Chat prompt");
        assert_eq!(s0["goal"]["objective"], "Alle Checks grün");
        assert_eq!(s0["goal"]["status"], "active");

        let tool_block = &snap["details"][&sid]["messages"][0]["blocks"][0];
        assert_eq!(tool_block["status"], "done");
        assert!(tool_block["input"].is_string());

        assert_eq!(snap["hostSettings"]["systemPrompt"], "Global prompt");
        assert_eq!(
            snap["hostSettings"]["providerSystemPrompts"]["kimi"],
            "Kimi prompt"
        );
    }

    #[test]
    fn upserts_streaming_tool_start_and_deduplicates_journal_sequences() {
        let mut store = AppStore::new(PersistedData::default());
        let sid = store.create_session(Some("/tmp/demo".to_owned()), Some("claude".to_owned()));
        let (run, req, compact_snap, _mid) = store
            .prepare_send(&sid, "Run tests".to_owned(), &["/tmp/shot.png".to_owned()])
            .unwrap();

        assert_eq!(req["live"], Value::Bool(true));
        assert_eq!(req["images"], json!(["/tmp/shot.png"]));
        assert!(req.get("attachments").is_none());
        assert!(req.get("imageGen").is_none());
        assert_eq!(compact_snap["messages"].as_array().unwrap().len(), 2);

        // Claude emits tool_start on content_block_start, input_json_delta, and completed assistant.
        store.apply_run_event_with_seq(
            &run.run_id,
            Some(1),
            &json!({ "type": "tool_start", "id": "tool-1", "name": "Bash", "input": {} }),
        );
        store.apply_run_event_with_seq(
            &run.run_id,
            Some(2),
            &json!({ "type": "tool_start", "id": "tool-1", "name": "Bash", "input": { "command": "cargo test" } }),
        );
        // Replayed sequence 2 must be ignored.
        store.apply_run_event_with_seq(
            &run.run_id,
            Some(2),
            &json!({ "type": "text", "delta": "duplicate" }),
        );
        store.apply_run_event_with_seq(
            &run.run_id,
            Some(3),
            &json!({ "type": "tool_end", "id": "tool-1", "output": "ok", "isError": false }),
        );

        let asst = &store.active_session().unwrap().messages[1];
        assert_eq!(asst.blocks.len(), 1);
        assert!(matches!(
            &asst.blocks[0],
            Block::Tool {
                id,
                input,
                output: Some(out),
                running: Some(false),
                ..
            } if id == "tool-1" && input["command"] == "cargo test" && out == "ok"
        ));
    }

    #[test]
    fn stateless_history_uses_content_field_and_fail_active_run_clears_state() {
        let mut store = AppStore::new(PersistedData::default());
        let sid = store.create_session(Some("/tmp/demo".to_owned()), Some("ollama".to_owned()));
        if let Some(sess) = store.active_session_mut() {
            sess.messages.push(Message {
                id: "u1".to_owned(),
                role: "user".to_owned(),
                blocks: vec![Block::Text {
                    text: "First question".to_owned(),
                }],
                ..Default::default()
            });
            sess.messages.push(Message {
                id: "a1".to_owned(),
                role: "assistant".to_owned(),
                blocks: vec![Block::Text {
                    text: "First answer".to_owned(),
                }],
                ..Default::default()
            });
        }
        let (run, req, _snap, _mid) = store
            .prepare_send(&sid, "Follow up".to_owned(), &[])
            .unwrap();
        let history = req["history"].as_array().unwrap();
        assert_eq!(history.len(), 2);
        assert_eq!(history[0]["content"], "First question");
        assert_eq!(history[1]["content"], "First answer");
        assert!(history[0].get("text").is_none());

        assert!(store.is_session_running(&sid));
        let failed_sid = store.fail_active_run(&run.run_id, "spawn failed".to_owned());
        assert_eq!(failed_sid.as_deref(), Some(sid.as_str()));
        assert!(!store.is_session_running(&sid));
        assert_eq!(
            store
                .active_session()
                .unwrap()
                .messages
                .last()
                .unwrap()
                .error
                .as_deref(),
            Some("spawn failed")
        );
    }
}
