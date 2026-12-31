use crate::state::backend::IncrementalSaveSnapshot;
use crate::state::catalog::{
    default_options_for_provider, default_visible_model, enabled_providers, is_provider_enabled,
    ordered_providers,
};
use crate::state::context::{
    HANDOFF_BUDGET, build_handoff, cap_tool_output, cap_tool_value, effective_chat_mode,
    is_text_only_provider, message_plain_text, missed_messages, mode_options,
};
use crate::state::conversation::{ConversationSession, ConversationStatus, default_participants};
use crate::state::models::{
    Block, ChatSession, CliUsage, FsEntry, ImportEntry, InlineAttachment, Message, MessageFile,
    MessageNotice, MessageUsage, ModeSetting, PersistedData, ProviderOptions, ProviderStatus,
    QueuedMessage, RemoteHostStatus, SharedSession, ShellInfo, ThreeDProjectInfo, UsageReport,
    WorkflowDef,
};
use crate::ui::ansi::AnsiTerminalBuffer;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, OnceLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use uuid::Uuid;

#[derive(Clone, Debug)]
pub struct ChatBanner {
    pub kind: String,
    pub text: String,
    pub undo_compact: bool,
}

#[derive(Clone, Debug)]
pub struct CompactUndoState {
    pub messages: Vec<Message>,
    pub provider_sessions: HashMap<String, String>,
    pub summary_id: String,
    pub kept: usize,
}

#[derive(Clone, Debug, Default)]
pub struct SendRequestOptions {
    pub visible_text: String,
    pub prompt_text: String,
    pub images: Vec<String>,
    pub attachments: Vec<InlineAttachment>,
    pub files: Vec<MessageFile>,
    pub review: Option<Value>,
    pub continue_last: bool,
    pub fork: bool,
    pub lang_en: bool,
}

type CachedAgentsEntry = (
    String,
    u64,
    Vec<String>,
    Arc<quorum_core::agents::AgentsSummary>,
);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    Chat,
    Conversation,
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
    Appearance,
    Chat,
    Providers,
    Security,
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
    pub provider: String,
}

#[derive(Clone, Debug)]
pub struct TerminalTab {
    pub id: String,
    pub title: String,
    pub shell: Option<String>,
    pub buffer: AnsiTerminalBuffer,
    pub exited: bool,
    pub exit_code: Option<i32>,
    pub pipe_mode: bool,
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
            pipe_mode: false,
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
    pub tag: Option<String>,
    pub asset_size: Option<u64>,
    pub published_at: Option<String>,
    pub progress: Option<f32>,
    pub transferred: Option<u64>,
    pub total_bytes: Option<u64>,
    pub bytes_per_second: Option<u64>,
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
pub enum ToastUndoAction {
    DeleteChat,
    CompactChat(String),
}

#[derive(Clone, Debug)]
pub struct ToastState {
    pub message: String,
    pub tone: ToastTone,
    pub undo_label: Option<String>,
    pub undo_action: Option<ToastUndoAction>,
}

const MAX_FILES_CACHE_DIRS: usize = 24;

pub struct AppStore {
    pub data: PersistedData,
    pub route: Route,
    pub active_session_id: Option<String>,
    pub active_conversation_id: Option<String>,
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
    pub expanded_tools: HashSet<String>,
    pub banners: HashMap<String, ChatBanner>,
    pub compacting: HashSet<String>,
    pub compact_undo: HashMap<String, CompactUndoState>,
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
        migrate_loaded_data(&mut data);
        if data.settings.default_cwd.is_empty()
            && let Some(home) = std::env::var_os("HOME")
        {
            data.settings.default_cwd = home.to_string_lossy().into_owned();
        }
        let first_id = data.sessions.first().map(|s| s.id.clone());
        let first_conv_id = data.conversations.first().map(|c| c.id.clone());
        let mut open_tabs: Vec<String> = data
            .settings
            .open_tabs
            .iter()
            .filter(|id| data.sessions.iter().any(|s| &s.id == *id))
            .cloned()
            .collect();
        if open_tabs.is_empty()
            && let Some(id) = first_id.clone()
        {
            open_tabs.push(id);
        }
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
            active_conversation_id: first_conv_id,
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
            expanded_tools: HashSet::new(),
            banners: HashMap::new(),
            compacting: HashSet::new(),
            compact_undo: HashMap::new(),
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

    pub fn mark_conversations_dirty(&mut self) {
        self.sidebar_rev = self.sidebar_rev.wrapping_add(1);
        self.mark_dirty();
    }

    pub fn conversation(&self, id: &str) -> Option<&ConversationSession> {
        self.data.conversations.iter().find(|c| c.id == id)
    }

    pub fn conversation_mut(&mut self, id: &str) -> Option<&mut ConversationSession> {
        self.data.conversations.iter_mut().find(|c| c.id == id)
    }

    pub fn active_conversation(&self) -> Option<&ConversationSession> {
        let id = self.active_conversation_id.as_deref()?;
        self.conversation(id)
    }

    pub fn active_conversation_mut(&mut self) -> Option<&mut ConversationSession> {
        let id = self.active_conversation_id.clone()?;
        self.conversation_mut(&id)
    }

    pub fn has_active_conversation(&self) -> bool {
        self.data.conversations.iter().any(|c| c.status.is_active())
    }

    pub fn create_conversation(&mut self, cwd: Option<String>, lang: crate::i18n::Lang) -> String {
        let now = now_ms();
        let participants = default_participants(&self.statuses, &self.data.settings, lang);
        let synth_id = participants.first().map(|p| p.id.clone());
        let conv = ConversationSession {
            id: Uuid::new_v4().to_string(),
            title: if lang == crate::i18n::Lang::En {
                "New Discussion".to_owned()
            } else {
                "Neue Diskussion".to_owned()
            },
            cwd: cwd.or_else(|| {
                (!self.data.settings.default_cwd.is_empty())
                    .then(|| self.data.settings.default_cwd.clone())
            }),
            participants,
            synthesizer_participant_id: synth_id,
            created_at: now,
            updated_at: now,
            ..Default::default()
        };
        let id = conv.id.clone();
        self.data.conversations.insert(0, conv);
        self.active_conversation_id = Some(id.clone());
        self.mark_conversations_dirty();
        id
    }

    pub fn delete_conversation(&mut self, id: &str) -> bool {
        let before = self.data.conversations.len();
        self.data.conversations.retain(|c| c.id != id);
        if self.data.conversations.len() == before {
            return false;
        }
        if self.active_conversation_id.as_deref() == Some(id) {
            self.active_conversation_id = self.data.conversations.first().map(|c| c.id.clone());
        }
        self.mark_conversations_dirty();
        true
    }

    pub fn duplicate_conversation(&mut self, id: &str) -> Option<String> {
        let source = self.conversation(id)?.clone();
        let now = now_ms();
        let new_id = Uuid::new_v4().to_string();
        let copy = ConversationSession {
            id: new_id.clone(),
            status: ConversationStatus::Draft,
            current_round: 0,
            active_participant_index: None,
            elapsed_secs: 0,
            turns: Vec::new(),
            consensus_epoch_turn: 0,
            result: None,
            last_error: None,
            created_at: now,
            updated_at: now,
            ..source
        };
        self.data.conversations.insert(0, copy);
        self.active_conversation_id = Some(new_id.clone());
        self.mark_conversations_dirty();
        Some(new_id)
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

    pub fn remember_choice(&mut self, session_id: &str) {
        let Some(s) = self.data.sessions.iter().find(|x| x.id == session_id) else {
            return;
        };
        if effective_chat_mode(&s.options) == "model" {
            return;
        }
        let next = ModeSetting {
            provider: s.provider.clone(),
            options: s.options.clone(),
        };
        self.data.settings.last_chat = Some(next);
        self.mark_settings_dirty();
    }

    pub fn add_project(&mut self, cwd: &str) {
        let trimmed = cwd.trim();
        if trimmed.is_empty() {
            return;
        }
        if !self.data.projects.iter().any(|p| p == trimmed) {
            self.data.projects.push(trimmed.to_owned());
        }
        self.data.hidden.retain(|h| h != trimmed);
        self.data.recent_projects.retain(|p| p != trimmed);
        self.data.recent_projects.insert(0, trimmed.to_owned());
        self.data.recent_projects.truncate(12);
        self.sidebar_rev = self.sidebar_rev.wrapping_add(1);
        self.mark_dirty();
    }

    pub fn remove_project(&mut self, cwd: &str) {
        let trimmed = cwd.trim();
        if trimmed.is_empty() {
            return;
        }
        self.data.projects.retain(|p| p != trimmed);
        if !self.data.hidden.iter().any(|h| h == trimmed) {
            self.data.hidden.push(trimmed.to_owned());
        }
        self.sidebar_rev = self.sidebar_rev.wrapping_add(1);
        self.mark_dirty();
    }

    pub fn restore_project(&mut self, cwd: &str) {
        self.add_project(cwd);
    }

    pub fn move_project(&mut self, from: &str, to: &str) {
        let target = to.trim();
        if target.is_empty() || from == target {
            return;
        }
        self.data.projects.retain(|p| p != from);
        if !self.data.projects.iter().any(|p| p == target) {
            self.data.projects.push(target.to_owned());
        }
        self.data.hidden.retain(|h| h != target);
        self.data
            .recent_projects
            .retain(|p| p != from && p != target);
        self.data.recent_projects.insert(0, target.to_owned());
        self.data.recent_projects.truncate(12);
        let mut changed_ids = Vec::new();
        for sess in &mut self.data.sessions {
            if sess.cwd == from {
                sess.cwd = target.to_owned();
                sess.provider_sessions.clear();
                sess.updated_at = now_ms();
                changed_ids.push(sess.id.clone());
            }
        }
        for id in changed_ids {
            self.dirty_session_ids.insert(id);
        }
        self.sessions_rev = self.sessions_rev.wrapping_add(1);
        self.sidebar_rev = self.sidebar_rev.wrapping_add(1);
        self.mark_dirty();
    }

    pub fn move_session(&mut self, session_id: &str, to: &str) -> bool {
        let target = to.trim();
        if target.is_empty() {
            return false;
        }
        self.add_project(target);
        let Some(sess) = self.data.sessions.iter_mut().find(|s| s.id == session_id) else {
            return false;
        };
        if sess.cwd == target {
            return false;
        }
        sess.cwd = target.to_owned();
        sess.provider_sessions.clear();
        sess.updated_at = now_ms();
        self.mark_session_dirty(session_id);
        true
    }

    pub fn apply_inbox_entry(&mut self, entry: &Value) -> bool {
        if entry["v"].as_u64() != Some(1) {
            return false;
        }
        let Some(chat) = entry.get("chat").and_then(Value::as_object) else {
            return false;
        };
        let Some(chat_id) = chat
            .get("id")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        else {
            return false;
        };
        let Some(raw_msgs) = entry.get("messages").and_then(Value::as_array) else {
            return false;
        };
        let incoming: Vec<Message> = raw_msgs
            .iter()
            .filter_map(|m| serde_json::from_value::<Message>(m.clone()).ok())
            .collect();
        let cwd = chat
            .get("cwd")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        if !cwd.is_empty() {
            self.add_project(&cwd);
        }
        let created_at = chat
            .get("createdAt")
            .and_then(json_u64)
            .unwrap_or_else(now_ms);
        let latest = incoming
            .iter()
            .map(|m| m.created_at)
            .max()
            .unwrap_or(created_at)
            .max(created_at);
        let incoming_ps: HashMap<String, String> = chat
            .get("providerSessions")
            .and_then(Value::as_object)
            .map_or_default(|obj| {
                obj.iter()
                    .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_owned())))
                    .collect()
            });

        if let Some(existing) = self.data.sessions.iter_mut().find(|s| s.id == chat_id) {
            let have: HashSet<String> = existing.messages.iter().map(|m| m.id.clone()).collect();
            let mut changed = false;
            for msg in incoming {
                if !have.contains(&msg.id) {
                    existing.messages.push(msg);
                    changed = true;
                }
            }
            for (k, v) in incoming_ps {
                if existing.provider_sessions.get(&k) != Some(&v) {
                    existing.provider_sessions.insert(k, v);
                    changed = true;
                }
            }
            if !changed {
                return false;
            }
            existing.updated_at = existing.updated_at.max(latest);
            existing.deferred_message_count = existing.messages.len();
            self.mark_session_dirty(chat_id);
            return true;
        }

        let title = chat
            .get("title")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or("Neuer Chat")
            .to_owned();
        let provider = chat
            .get("provider")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or("claude")
            .to_owned();
        let options = chat
            .get("options")
            .and_then(|v| serde_json::from_value::<ProviderOptions>(v.clone()).ok())
            .unwrap_or_else(|| default_options_for_provider(&provider));
        let session = ChatSession {
            id: chat_id.to_owned(),
            title,
            cwd,
            provider,
            options,
            pinned: Some(false),
            goal: None,
            fallbacks: None,
            limit: None,
            mode_settings: HashMap::new(),
            model_project_id: None,
            provider_sessions: incoming_ps,
            messages: incoming,
            created_at,
            updated_at: latest,
            extra: HashMap::new(),
            messages_deferred: false,
            deferred_message_count: 0,
        };
        let sid = session.id.clone();
        self.data.sessions.insert(0, SharedSession::new(session));
        self.mark_session_dirty(&sid);
        true
    }

    pub fn set_banner(&mut self, session_id: &str, banner: Option<ChatBanner>) {
        match banner {
            Some(b) => {
                self.banners.insert(session_id.to_owned(), b);
            }
            None => {
                self.banners.remove(session_id);
            }
        }
        self.remote_rev = self.remote_rev.wrapping_add(1);
    }

    pub fn create_session_with_tab(
        &mut self,
        cwd: Option<String>,
        provider: Option<String>,
        open_new_tab: bool,
    ) -> String {
        self.create_session_custom(cwd, provider, None, open_new_tab)
    }

    pub fn create_session_custom(
        &mut self,
        cwd: Option<String>,
        provider: Option<String>,
        explicit_options: Option<ProviderOptions>,
        open_new_tab: bool,
    ) -> String {
        let enabled = enabled_providers(
            &self.data.settings.provider_order,
            &self.data.settings.disabled_providers,
        );
        let remember_last = self.data.settings.remember_last_chat.unwrap_or(true);
        let last_choice = if remember_last {
            self.data.settings.last_chat.clone()
        } else {
            None
        };
        let pick_enabled = |cand: Option<&str>| -> Option<String> {
            let p = cand?;
            is_provider_enabled(p, &self.data.settings.disabled_providers).then(|| p.to_owned())
        };
        let explicit_provider = provider.is_some();
        let chosen_provider = provider
            .or_else(|| pick_enabled(last_choice.as_ref().map(|l| l.provider.as_str())))
            .or_else(|| pick_enabled(Some(self.data.settings.default_provider.as_str())))
            .or_else(|| enabled.first().map(|p| (*p).to_owned()))
            .or_else(|| {
                ordered_providers(&self.data.settings.provider_order)
                    .first()
                    .map(|p| (*p).to_owned())
            })
            .unwrap_or_else(|| "claude".to_owned());

        let mut options = if let Some(opts) = explicit_options {
            opts
        } else if !explicit_provider
            && let Some(ref last) = last_choice
            && last.provider == chosen_provider
        {
            let mut carried = last.options.clone();
            carried.system_prompt = None;
            carried
        } else {
            let mut base = self
                .data
                .settings
                .provider_defaults
                .get(&chosen_provider)
                .cloned()
                .unwrap_or_else(|| default_options_for_provider(&chosen_provider));
            if !explicit_provider && let Some(ref last) = last_choice {
                let last_mode = effective_chat_mode(&last.options);
                base.chat_mode = Some(if last_mode == "image" {
                    "text".to_owned()
                } else {
                    last_mode.to_owned()
                });
            }
            base.system_prompt = None;
            base
        };

        if effective_chat_mode(&options) != "image" && options.model.is_none() {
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
            fallbacks: None,
            limit: None,
            mode_settings: HashMap::new(),
            model_project_id: None,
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
        if !self.open_tabs.iter().any(|t| t == session_id) {
            if self.open_tabs.is_empty() {
                if open_new_tab
                    && let Some(prev_id) = previous.as_deref()
                    && prev_id != session_id
                    && self.data.sessions.iter().any(|s| s.id == prev_id)
                {
                    self.open_tabs.push(prev_id.to_owned());
                }
                self.open_tabs.push(session_id.to_owned());
            } else if open_new_tab {
                let insert_at = previous
                    .as_deref()
                    .and_then(|p| self.open_tabs.iter().position(|t| t == p))
                    .map_or(self.open_tabs.len(), |idx| idx + 1);
                self.open_tabs.insert(insert_at, session_id.to_owned());
            } else if let Some(prev_id) = previous
                && let Some(slot) = self.open_tabs.iter_mut().find(|t| **t == prev_id)
            {
                *slot = session_id.to_owned();
            } else {
                self.open_tabs.push(session_id.to_owned());
            }
        }
        if self.data.settings.open_tabs != self.open_tabs {
            self.data.settings.open_tabs = self.open_tabs.clone();
            self.mark_settings_dirty();
        }
    }

    pub fn close_tab(&mut self, session_id: &str) {
        let closed_pos = self.open_tabs.iter().position(|t| t == session_id);
        self.open_tabs.retain(|t| t != session_id);
        if self.active_session_id.as_deref() == Some(session_id) {
            let neighbor = closed_pos
                .and_then(|pos| {
                    self.open_tabs
                        .get(pos)
                        .or_else(|| pos.checked_sub(1).and_then(|p| self.open_tabs.get(p)))
                })
                .cloned();
            self.active_session_id = neighbor
                .or_else(|| self.open_tabs.last().cloned())
                .or_else(|| self.data.sessions.first().map(|s| s.id.clone()));
        }
        self.data.settings.open_tabs = self.open_tabs.clone();
        self.data.settings.last_active_chat_id = self.active_session_id.clone();
        self.mark_settings_dirty();
    }

    pub fn toggle_pin(&mut self, session_id: &str) {
        let Some(current) = self
            .data
            .sessions
            .iter()
            .find(|s| s.id == session_id)
            .map(|s| s.pinned.unwrap_or(false))
        else {
            return;
        };
        self.set_pin(session_id, !current);
    }

    pub fn set_pin(&mut self, session_id: &str, pinned: bool) {
        let Some(session) = self.data.sessions.iter_mut().find(|s| s.id == session_id) else {
            return;
        };
        session.pinned = Some(pinned);
        self.data
            .settings
            .pinned_order
            .retain(|id| id != session_id);
        if pinned {
            self.data
                .settings
                .pinned_order
                .insert(0, session_id.to_owned());
        }
        self.mark_session_dirty(session_id);
        self.mark_settings_dirty();
    }

    /// Returns all currently pinned session IDs in their effective display order:
    /// explicit `pinned_order` entries first, followed by any legacy pinned sessions
    /// in the active sidebar sort order.
    pub fn ordered_pinned_ids(&self) -> Vec<String> {
        let pinned_in_view_order: Vec<String> = self
            .filtered_sessions("")
            .into_iter()
            .filter(|s| s.pinned.unwrap_or(false))
            .map(|s| s.id.clone())
            .collect();
        let mut pinned_set: HashSet<&str> =
            pinned_in_view_order.iter().map(String::as_str).collect();
        // Include pinned sessions from hidden folders so reordering never drops them.
        for s in &self.data.sessions {
            if s.pinned.unwrap_or(false) {
                pinned_set.insert(s.id.as_str());
            }
        }
        let mut out = Vec::with_capacity(pinned_set.len());
        let mut seen: HashSet<&str> = HashSet::with_capacity(pinned_set.len());
        for id in &self.data.settings.pinned_order {
            if pinned_set.contains(id.as_str()) && seen.insert(id.as_str()) {
                out.push(id.clone());
            }
        }
        for id in &pinned_in_view_order {
            if seen.insert(id.as_str()) {
                out.push(id.clone());
            }
        }
        for s in &self.data.sessions {
            if s.pinned.unwrap_or(false) && seen.insert(s.id.as_str()) {
                out.push(s.id.clone());
            }
        }
        out
    }

    pub fn reorder_pinned(
        &mut self,
        dragged_id: &str,
        target_id: &str,
        insert_after: bool,
    ) -> bool {
        if dragged_id == target_id {
            return false;
        }
        let current = self.ordered_pinned_ids();
        let Some(from_idx) = current.iter().position(|id| id == dragged_id) else {
            return false;
        };
        if !current.iter().any(|id| id == target_id) {
            return false;
        }
        let mut next = current.clone();
        let moved = next.remove(from_idx);
        let Some(target_idx) = next.iter().position(|id| id == target_id) else {
            return false;
        };
        let insert_idx = if insert_after {
            target_idx + 1
        } else {
            target_idx
        };
        next.insert(insert_idx, moved);
        if next == current && self.data.settings.pinned_order == next {
            return false;
        }
        self.data.settings.pinned_order = next;
        self.sidebar_rev = self.sidebar_rev.wrapping_add(1);
        self.mark_settings_dirty();
        true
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
        for (prov, sid) in &removed.provider_sessions {
            let key = format!("{prov}:{sid}");
            if !self.data.dismissed.iter().any(|d| d == &key) {
                self.data.dismissed.push(key);
            }
        }
        for msg in &removed.messages {
            let prefix = format!("{}-", msg.id);
            self.expanded_thinking.retain(|k| !k.starts_with(&prefix));
            self.expanded_tools.retain(|k| !k.starts_with(&prefix));
        }
        self.open_tabs.retain(|t| t != session_id);
        let pinned_before = self.data.settings.pinned_order.len();
        self.data
            .settings
            .pinned_order
            .retain(|id| id != session_id);
        if self.data.settings.open_tabs != self.open_tabs
            || self.data.settings.pinned_order.len() != pinned_before
        {
            self.data.settings.open_tabs = self.open_tabs.clone();
            self.mark_settings_dirty();
        }
        self.queued.remove(session_id);
        self.banners.remove(session_id);
        self.compacting.remove(session_id);
        self.compact_undo.remove(session_id);
        self.runs.retain(|_, r| r.session_id != session_id);
        if self.active_session_id.as_deref() == Some(session_id) {
            self.active_session_id = self
                .open_tabs
                .last()
                .cloned()
                .or_else(|| self.data.sessions.first().map(|s| s.id.clone()));
            self.data.settings.last_active_chat_id = self.active_session_id.clone();
        }
        self.mark_sessions_dirty();
        Some(removed)
    }

    pub fn restore_session(&mut self, session: SharedSession) {
        let id = session.id.clone();
        let is_pinned = session.pinned.unwrap_or(false);
        self.data.sessions.insert(0, session);
        if is_pinned && !self.data.settings.pinned_order.iter().any(|p| p == &id) {
            self.data.settings.pinned_order.insert(0, id.clone());
            self.mark_settings_dirty();
        }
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

            let job_provider = job["provider"]
                .as_str()
                .filter(|s| !s.is_empty())
                .unwrap_or("claude")
                .to_owned();

            let Some(sess_idx) = self.data.sessions.iter().position(|s| s.id == chat_id) else {
                if let Some(snap_val) = job.get("snapshot").filter(|v| v.is_object())
                    && let Ok(mut restored) =
                        serde_json::from_value::<ChatSession>(snap_val.clone())
                {
                    restored.messages_deferred = false;
                    restored.deferred_message_count = restored.messages.len();
                    let run_prov = if restored.provider.is_empty() {
                        job_provider
                    } else {
                        restored.provider.clone()
                    };
                    self.data.sessions.insert(0, SharedSession::new(restored));
                    self.runs.insert(
                        run_id.to_owned(),
                        ActiveRun {
                            run_id: run_id.to_owned(),
                            session_id: chat_id.to_owned(),
                            message_id: message_id.to_owned(),
                            provider: run_prov,
                        },
                    );
                    cursors.insert(run_id.to_owned(), 0);
                    changed = true;
                }
                continue;
            };

            // Attach BOTH active AND unacknowledged terminal jobs even for deferred sessions so
            // replies completed while Quorum was closed are hydrated and persisted into SQLite.
            let session = &mut self.data.sessions[sess_idx];
            let run_prov = if session.provider.is_empty() {
                job_provider
            } else {
                session.provider.clone()
            };
            if session.messages_deferred {
                self.runs.insert(
                    run_id.to_owned(),
                    ActiveRun {
                        run_id: run_id.to_owned(),
                        session_id: chat_id.to_owned(),
                        message_id: message_id.to_owned(),
                        provider: run_prov,
                    },
                );
                cursors.insert(run_id.to_owned(), 0);
                changed = true;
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
                if self.runs.remove(run_id).is_some() {
                    changed = true;
                }
                continue;
            }

            self.runs.insert(
                run_id.to_owned(),
                ActiveRun {
                    run_id: run_id.to_owned(),
                    session_id: chat_id.to_owned(),
                    message_id: message_id.to_owned(),
                    provider: run_prov,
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

    #[cfg(test)]
    pub fn prepare_send_with_display(
        &mut self,
        session_id: &str,
        visible_text: String,
        prompt_text: String,
        attachments: &[String],
    ) -> Option<(ActiveRun, Value, Value, String)> {
        let mut images = Vec::new();
        let mut files = Vec::new();
        for path in attachments {
            if crate::ui::file_links::is_image_path(std::path::Path::new(path)) {
                images.push(path.clone());
            } else {
                let name = std::path::Path::new(path)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or(path)
                    .to_owned();
                files.push(MessageFile {
                    name,
                    path: Some(path.clone()),
                    text: None,
                });
            }
        }
        let lang_en = self.data.settings.language.eq_ignore_ascii_case("en");
        self.prepare_send_extended(
            session_id,
            SendRequestOptions {
                visible_text,
                prompt_text,
                images,
                attachments: Vec::new(),
                files,
                review: None,
                continue_last: false,
                fork: false,
                lang_en,
            },
        )
    }

    pub fn prepare_send_extended(
        &mut self,
        session_id: &str,
        send: SendRequestOptions,
    ) -> Option<(ActiveRun, Value, Value, String)> {
        let now = now_ms();
        let user_msg_id = Uuid::new_v4().to_string();
        let asst_msg_id = Uuid::new_v4().to_string();
        let run_id = Uuid::new_v4().to_string();

        let shared = self.data.sessions.iter_mut().find(|s| s.id == session_id)?;
        let session: &mut ChatSession = &mut *shared;
        let title_seed = if !send.visible_text.trim().is_empty() {
            send.visible_text.clone()
        } else if let Some(first_file) = send.files.first() {
            first_file.name.clone()
        } else if let Some(first_att) = send.attachments.first() {
            first_att.name.clone()
        } else {
            send.images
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

        let provider = session.provider.clone();
        let chat_mode_str = effective_chat_mode(&session.options);
        if chat_mode_str == "image"
            && session
                .options
                .image_gen
                .as_deref()
                .is_none_or(|s| s.trim().is_empty())
        {
            return None;
        }

        // Snapshot prior conversation BEFORE appending the new turn for handoff/history/image-ref.
        let prior_messages = session.messages.clone();
        let last_generated_image = if chat_mode_str == "image" {
            prior_messages.iter().rev().find_map(|m| {
                m.blocks.iter().rev().find_map(|b| match b {
                    Block::Image { path, .. } if !path.is_empty() => Some(path.clone()),
                    _ => None,
                })
            })
        } else {
            None
        };

        let is_stateless = is_text_only_provider(&provider);
        let resume_id = session.provider_sessions.get(&provider).cloned();

        // Cross-provider handoff context (matches 0f74578:src/lib/store.ts:448-453).
        let handoff_result = if !matches!(chat_mode_str, "image" | "model")
            && !is_stateless
            && !send.continue_last
            && !prior_messages.is_empty()
        {
            let missed = if resume_id.is_some() {
                missed_messages(session)
            } else {
                Vec::new()
            };
            if resume_id.is_none() || !missed.is_empty() {
                let source = if missed.is_empty() {
                    prior_messages.as_slice()
                } else {
                    missed.as_slice()
                };
                build_handoff(
                    source,
                    &provider,
                    send.lang_en,
                    HANDOFF_BUDGET,
                    (!session.cwd.is_empty()).then_some(session.cwd.as_str()),
                )
            } else {
                None
            }
        } else {
            None
        };

        let history: Vec<Value> = if is_stateless && !matches!(chat_mode_str, "image" | "model") {
            let start = prior_messages.len().saturating_sub(40);
            prior_messages[start..]
                .iter()
                .filter_map(|m| {
                    let mut parts = Vec::new();
                    for b in &m.blocks {
                        match b {
                            Block::Text { text } | Block::Inject { text }
                                if !text.trim().is_empty() =>
                            {
                                parts.push(text.as_str());
                            }
                            _ => {}
                        }
                    }
                    let body = parts.join("\n").trim().to_owned();
                    if body.is_empty() {
                        return None;
                    }
                    let (role, content) = if m.role == "system" {
                        (
                            "user",
                            format!("[Zusammenfassung des früheren Verlaufs]\n{body}"),
                        )
                    } else if m.role == "assistant" {
                        ("assistant", body)
                    } else {
                        ("user", body)
                    };
                    Some(json!({ "role": role, "content": content }))
                })
                .collect()
        } else {
            Vec::new()
        };

        let mut user_blocks = Vec::new();
        if !send.visible_text.trim().is_empty() {
            user_blocks.push(Block::Text {
                text: send.visible_text,
            });
        }
        let non_image_notes: Vec<String> = send
            .files
            .iter()
            .filter_map(|f| {
                if let Some(ref inline_text) = f.text {
                    Some(format!("--- {} ---\n{}\n---", f.name, inline_text))
                } else {
                    f.path.as_ref().map(|p| format!("[Anhang: {p}]"))
                }
            })
            .collect();

        session.messages.push(Message {
            id: user_msg_id.clone(),
            role: "user".to_owned(),
            provider: None,
            model: None,
            blocks: user_blocks,
            created_at: now,
            images: send.images.clone(),
            attachments: send.attachments.clone(),
            files: send.files.clone(),
            ..Default::default()
        });

        let model = if chat_mode_str == "image" {
            None
        } else {
            session.options.model.clone()
        };
        let cwd = session.cwd.clone();
        let model_project_id = session.model_project_id.clone();
        let mut options = session.options.clone();
        let image_gen_engine = if chat_mode_str == "image" {
            options
                .image_gen
                .clone()
                .filter(|engine| !engine.trim().is_empty())
        } else {
            None
        };
        let live_claude = provider == "claude"
            && matches!(chat_mode_str, "coding" | "text")
            && options.live_input.unwrap_or(true)
            && options
                .extra
                .get("liveInput")
                .and_then(Value::as_bool)
                .unwrap_or(true);

        let asst_handoff = handoff_result
            .as_ref()
            .filter(|h| h.info.from != provider)
            .map(|h| h.info.clone());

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
            handoff: asst_handoff,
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
            provider: provider.clone(),
        };
        self.runs.insert(run_id.clone(), run.clone());
        if !cwd.is_empty() {
            self.add_project(&cwd);
        }
        self.remember_choice(session_id);
        self.mark_session_dirty(session_id);

        let base_prompt = if non_image_notes.is_empty() {
            send.prompt_text
        } else if send.prompt_text.trim().is_empty() {
            non_image_notes.join("\n")
        } else {
            format!("{}\n\n{}", non_image_notes.join("\n"), send.prompt_text)
        };
        let prompt_payload = match handoff_result {
            Some(h) => format!("{}{base_prompt}", h.text),
            None => base_prompt,
        };

        let mut req_images = Vec::new();
        if let Some(prev_img) = last_generated_image {
            req_images.push(prev_img);
        }
        req_images.extend(send.images);

        let mut req_attachments = send.attachments;
        // Ollama HTTP API reads base64 `attachments`, not file path `images`.
        if provider == "ollama" && !req_images.is_empty() {
            for path in &req_images {
                if let Some(encoded) = encode_file_as_inline_attachment(path) {
                    req_attachments.push(encoded);
                }
            }
        }

        let mut req = json!({
            "runId": run_id,
            "provider": provider,
            "cwd": cwd,
            "prompt": prompt_payload,
            "options": options,
            "chatId": session_id,
            "messageId": asst_msg_id,
        });
        if chat_mode_str == "model"
            && let Some(pid) = model_project_id
        {
            req["modelProjectId"] = Value::String(pid);
        }
        if live_claude {
            req["live"] = Value::Bool(true);
        }
        if let Some(engine) = image_gen_engine {
            req["imageGen"] = Value::String(engine);
        }
        if !req_images.is_empty() {
            req["images"] = Value::Array(req_images.into_iter().map(Value::String).collect());
        }
        if !req_attachments.is_empty()
            && let Ok(val) = serde_json::to_value(&req_attachments)
        {
            req["attachments"] = val;
        }
        if !history.is_empty() {
            req["history"] = Value::Array(history);
        }
        if let Some(review_val) = send.review {
            req["review"] = review_val;
        }
        if !matches!(chat_mode_str, "image" | "model")
            && (resume_id.is_some() || send.continue_last || send.fork)
        {
            let mut res = serde_json::Map::new();
            if !send.continue_last
                && let Some(sid) = resume_id
            {
                res.insert("sessionId".to_owned(), Value::String(sid));
            }
            if send.continue_last {
                res.insert("continueLast".to_owned(), Value::Bool(true));
            }
            if send.fork {
                res.insert("fork".to_owned(), Value::Bool(true));
            }
            req["resume"] = Value::Object(res);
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
            if event_type == "done" && self.runs.remove(run_id).is_some() {
                self.agents_rev = self.agents_rev.wrapping_add(1);
            }
            return None;
        };

        if event_type == "session" {
            if let Some(sid) = event["sessionId"].as_str() {
                session
                    .provider_sessions
                    .insert(route.provider.clone(), sid.to_owned());
                self.mark_stream_dirty(&route.session_id, false, false);
            }
            return None;
        }
        if event_type == "model_project"
            && let Some(project_id) = event["projectId"].as_str()
            && !project_id.is_empty()
        {
            session.model_project_id = Some(project_id.to_owned());
        }

        let Some(message) = session
            .messages
            .iter_mut()
            .find(|m| m.id == route.message_id)
        else {
            if event_type == "done" && self.runs.remove(run_id).is_some() {
                self.agents_rev = self.agents_rev.wrapping_add(1);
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
                if event_type == "done" && self.runs.remove(run_id).is_some() {
                    self.agents_rev = self.agents_rev.wrapping_add(1);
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
                let input = cap_tool_value(event["input"].clone());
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
                let out_str = event["output"]
                    .as_str()
                    .map(|s| cap_tool_output(s.to_owned()));
                let err_flag = event["isError"].as_bool().unwrap_or(false);
                if !id.is_empty() {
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
                } else if let Some(Block::Tool {
                    output,
                    running,
                    is_error,
                    ..
                }) = message.blocks.iter_mut().rev().find(|b| {
                    matches!(
                        b,
                        Block::Tool {
                            running: Some(true),
                            ..
                        }
                    )
                }) {
                    *running = Some(false);
                    *output = out_str;
                    *is_error = Some(err_flag);
                }
            }
            "text_full" => {
                if let Some(full) = event["text"].as_str() {
                    if full.contains('@') || full.contains("swarm") {
                        touch_agents = true;
                    }
                    message.blocks.push(Block::Text {
                        text: full.to_owned(),
                    });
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
                if let Some(path) = event["path"].as_str()
                    && !message
                        .blocks
                        .iter()
                        .any(|b| matches!(b, Block::Image { path: p, .. } if p == path))
                {
                    message.blocks.push(Block::Image {
                        path: path.to_owned(),
                        engine: event["engine"].as_str().map(ToOwned::to_owned),
                    });
                }
            }
            "model_project" => {
                if let Some(project_id) = event["projectId"].as_str()
                    && !message
                        .blocks
                        .iter()
                        .any(|b| matches!(b, Block::Model { project_id: p } if p == project_id))
                {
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
                if let Some(text) = event["text"].as_str()
                    && !text.trim().is_empty()
                {
                    let level = event["level"].as_str().unwrap_or("info");
                    let trimmed = text.trim();
                    if level == "error" {
                        match &mut message.error {
                            Some(existing) if !existing.contains(trimmed) => {
                                existing.push('\n');
                                existing.push_str(trimmed);
                            }
                            None => message.error = Some(trimmed.to_owned()),
                            _ => {}
                        }
                    } else if !message
                        .notices
                        .iter()
                        .any(|n| n.level == level && n.text == trimmed)
                    {
                        message.notices.push(MessageNotice {
                            level: level.to_owned(),
                            text: trimmed.to_owned(),
                        });
                    }
                }
            }
            "done" => {
                if !event["ok"].as_bool().unwrap_or(true)
                    && let Some(err) = event["error"].as_str()
                    && !err.is_empty()
                {
                    match &mut message.error {
                        Some(existing) if !existing.contains(err) => {
                            existing.push('\n');
                            existing.push_str(err);
                        }
                        None => message.error = Some(err.to_owned()),
                        _ => {}
                    }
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
                    || (!s.messages_deferred
                        && s.messages
                            .iter()
                            .any(|m| contains_ignore_case(&message_plain_text(m), &needle)))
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
        let mut live_keys: Vec<String> = self
            .runs
            .values()
            .filter(|r| r.session_id == session.id)
            .map(|r| r.message_id.clone())
            .collect();
        live_keys.sort();
        if let Ok(guard) = self.agents_cache.try_borrow()
            && let Some((ref sid, cached_rev, ref cached_live, ref summary)) = *guard
            && sid == &session.id
            && cached_rev == rev
            && cached_live == &live_keys
        {
            return Arc::clone(summary);
        }
        let live_ids: HashSet<&str> = live_keys.iter().map(String::as_str).collect();
        let computed = Arc::new(detect_session_agents(session, &live_ids));
        if let Ok(mut guard) = self.agents_cache.try_borrow_mut() {
            *guard = Some((session.id.clone(), rev, live_keys, Arc::clone(&computed)));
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

        let mut snapshot_sessions = self.data.sessions.clone();
        if !self.data.settings.pinned_order.is_empty() {
            let order = &self.data.settings.pinned_order;
            snapshot_sessions.sort_by_key(|s| {
                if !s.pinned.unwrap_or(false) {
                    return (1u8, usize::MAX);
                }
                let rank = order
                    .iter()
                    .position(|id| id == &s.id)
                    .unwrap_or(usize::MAX);
                (0u8, rank)
            });
        }

        RemoteSnapshotInputs {
            sessions: snapshot_sessions,
            detail_ids,
            running_ids: self.runs.values().map(|r| r.session_id.clone()).collect(),
            compacting_ids: self.compacting.clone(),
            banners: self.banners.clone(),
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

const MAX_REMOTE_DETAIL_MESSAGES: usize = 200;
const MAX_REMOTE_DETAIL_BYTES: usize = 2 * 1024 * 1024;
const MAX_REMOTE_TEXT_CHARS: usize = 48_000;
const MAX_REMOTE_TOOL_INPUT_CHARS: usize = 16_000;
const MAX_REMOTE_TOOL_OUTPUT_CHARS: usize = 24_000;
const MAX_REMOTE_UNKNOWN_BLOCK_BYTES: usize = 32_000;

fn clip_remote_text(text: &str, max_chars: usize) -> String {
    if text.len() <= max_chars {
        return text.to_owned();
    }
    let Some((byte_idx, _)) = text.char_indices().nth(max_chars) else {
        return text.to_owned();
    };
    format!("{}\n… [gekürzt für Remote]", &text[..byte_idx])
}

fn project_remote_block(block: &Block) -> Value {
    match block {
        Block::Text { text } => {
            json!({ "kind": "text", "text": clip_remote_text(text, MAX_REMOTE_TEXT_CHARS) })
        }
        Block::Thinking { text } => {
            json!({ "kind": "thinking", "text": clip_remote_text(text, MAX_REMOTE_TEXT_CHARS) })
        }
        Block::Inject { text } => {
            json!({ "kind": "inject", "text": clip_remote_text(text, MAX_REMOTE_TEXT_CHARS) })
        }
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
                Value::String(s) => Some(clip_remote_text(s, MAX_REMOTE_TOOL_INPUT_CHARS)),
                other => serde_json::to_string_pretty(other)
                    .ok()
                    .map(|s| clip_remote_text(&s, MAX_REMOTE_TOOL_INPUT_CHARS)),
            };
            let output_str = output
                .as_deref()
                .map(|s| clip_remote_text(s, MAX_REMOTE_TOOL_OUTPUT_CHARS));
            json!({
                "kind": "tool",
                "id": id,
                "name": name,
                "status": status,
                "running": running.unwrap_or(false),
                "isError": is_error.unwrap_or(false),
                "input": input_str,
                "output": output_str,
            })
        }
        Block::Unknown(val) => {
            let encoded_len = serde_json::to_string(val).map_or(0, |s| s.len());
            if encoded_len > MAX_REMOTE_UNKNOWN_BLOCK_BYTES {
                json!({ "kind": "text", "text": "[Inhalt für Remote gekürzt]" })
            } else {
                val.clone()
            }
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
        "notices": msg.notices,
        "usage": msg.usage,
        "handoff": msg.handoff,
        "compaction": msg.compaction,
    })
}

/// Projects the most recent messages of a session within a bounded wire budget so multi-megabyte
/// chats cannot exceed WebSocket or reverse-proxy frame limits and trigger reconnect loops.
fn project_remote_messages(messages: &[Message]) -> Vec<Value> {
    let tail_start = messages.len().saturating_sub(MAX_REMOTE_DETAIL_MESSAGES);
    let tail = &messages[tail_start..];
    let mut kept_rev: Vec<Value> = Vec::with_capacity(tail.len());
    let mut total_bytes = 0usize;

    for msg in tail.iter().rev() {
        let projected = project_remote_message(msg);
        let msg_bytes = serde_json::to_string(&projected).map_or(0, |s| s.len());
        if kept_rev.len() >= 2 && total_bytes.saturating_add(msg_bytes) > MAX_REMOTE_DETAIL_BYTES {
            break;
        }
        total_bytes = total_bytes.saturating_add(msg_bytes);
        kept_rev.push(projected);
    }
    kept_rev.reverse();
    kept_rev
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
    pub compacting_ids: HashSet<String>,
    pub banners: HashMap<String, ChatBanner>,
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
            let model_label = s.options.model.as_deref().map_or_else(
                || {
                    crate::state::catalog::provider_meta(&s.provider)
                        .name
                        .to_owned()
                },
                |mid| {
                    let canon = crate::state::catalog::canonical_model(&s.provider, mid);
                    self.model_labels
                        .get(&(s.provider.clone(), canon.clone()))
                        .or_else(|| self.model_labels.get(&(s.provider.clone(), mid.to_owned())))
                        .cloned()
                        .unwrap_or(canon)
                },
            );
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
                "compacting": self.compacting_ids.contains(&s.id),
                "queuedCount": queued_list.len(),
                "activity": activity,
            }));
            if self.detail_ids.contains(&s.id) && !s.messages_deferred {
                let messages = project_remote_messages(&s.messages);
                let queued_json: Vec<Value> = queued_list
                    .iter()
                    .map(|q| json!({ "id": q.id, "text": q.text }))
                    .collect();
                let banner_json = self.banners.get(&s.id).map(|b| {
                    json!({
                        "kind": b.kind,
                        "text": b.text,
                    })
                });
                details.insert(
                    s.id.clone(),
                    json!({
                        "id": s.id,
                        "messages": messages,
                        "queued": queued_json,
                        "banner": banner_json,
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
            (Some(x), Some(y)) if x == y => {}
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
    let mut obj = serde_json::Map::new();
    for (k, v) in &session.extra {
        obj.insert(k.clone(), v.clone());
    }
    obj.insert("id".to_owned(), Value::String(session.id.clone()));
    obj.insert("title".to_owned(), Value::String(session.title.clone()));
    obj.insert("cwd".to_owned(), Value::String(session.cwd.clone()));
    obj.insert(
        "provider".to_owned(),
        Value::String(session.provider.clone()),
    );
    obj.insert(
        "options".to_owned(),
        serde_json::to_value(&session.options).unwrap_or(Value::Null),
    );
    obj.insert("pinned".to_owned(), json!(session.pinned));
    obj.insert("goal".to_owned(), json!(session.goal));
    obj.insert("fallbacks".to_owned(), json!(session.fallbacks));
    obj.insert("limit".to_owned(), json!(session.limit));
    obj.insert("modeSettings".to_owned(), json!(session.mode_settings));
    obj.insert("modelProjectId".to_owned(), json!(session.model_project_id));
    obj.insert(
        "providerSessions".to_owned(),
        json!(session.provider_sessions),
    );
    obj.insert("messages".to_owned(), json!(tail_messages));
    obj.insert("createdAt".to_owned(), json!(session.created_at));
    obj.insert("updatedAt".to_owned(), json!(session.updated_at));
    Value::Object(obj)
}

pub(crate) fn encode_file_as_inline_attachment(path: &str) -> Option<InlineAttachment> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > 20 * 1024 * 1024 {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    let ext = std::path::Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .map_or_else(|| "png".to_owned(), str::to_ascii_lowercase);
    let mime = match ext.as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "bmp" => "image/bmp",
        _ => "image/png",
    };
    let name = std::path::Path::new(path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("image.png")
        .to_owned();
    Some(InlineAttachment {
        id: Uuid::new_v4().to_string(),
        name,
        mime: mime.to_owned(),
        data: encode_base64(&bytes),
    })
}

pub fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    let (chunks, rem) = input.as_chunks::<3>();
    for chunk in chunks {
        let n = ((chunk[0] as u32) << 16) | ((chunk[1] as u32) << 8) | (chunk[2] as u32);
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(TABLE[((n >> 6) & 63) as usize] as char);
        out.push(TABLE[(n & 63) as usize] as char);
    }
    if rem.len() == 1 {
        let n = (rem[0] as u32) << 16;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push('=');
        out.push('=');
    } else if rem.len() == 2 {
        let n = ((rem[0] as u32) << 16) | ((rem[1] as u32) << 8);
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(TABLE[((n >> 6) & 63) as usize] as char);
        out.push('=');
    }
    out
}

pub fn decode_base64(input: &str) -> Option<Vec<u8>> {
    let val = |b: u8| -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' | b'-' => Some(62),
            b'/' | b'_' => Some(63),
            _ => None,
        }
    };
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut buf: u32 = 0;
    let mut bits: u8 = 0;
    for b in input.bytes() {
        if b.is_ascii_whitespace() || b == b'=' {
            continue;
        }
        let v = val(b)?;
        buf = (buf << 6) | (v as u32);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xff) as u8);
        }
    }
    Some(out)
}

pub fn migrate_loaded_data(data: &mut PersistedData) {
    // 1. Removed `chatgpt` provider -> fall back to default/claude while preserving messages.
    if data.settings.default_provider == "chatgpt" {
        data.settings.default_provider = "claude".to_owned();
    }
    data.settings.provider_defaults.remove("chatgpt");
    data.settings.binaries.remove("chatgpt");
    let fallback_prov = data.settings.default_provider.clone();
    let fallback_opts = data
        .settings
        .provider_defaults
        .get(&fallback_prov)
        .cloned()
        .unwrap_or_else(|| default_options_for_provider(&fallback_prov));

    let migrate_antigravity = |opts: &mut ProviderOptions| {
        if opts.permission.as_deref() == Some("accept-edits") {
            opts.permission = Some("allow-commands".to_owned());
        }
        if let Some(model) = opts.model.clone()
            && model.to_ascii_lowercase().ends_with("-xhigh")
            && opts.effort.is_none()
        {
            opts.model = Some(model[..model.len() - 6].to_owned());
            opts.effort = Some("xhigh".to_owned());
        }
    };

    if let Some(agy_defaults) = data.settings.provider_defaults.get_mut("antigravity") {
        migrate_antigravity(agy_defaults);
    }
    if let Some(ref mut last) = data.settings.last_chat
        && last.provider == "antigravity"
    {
        migrate_antigravity(&mut last.options);
    }

    for session in &mut data.sessions {
        if session.provider == "chatgpt" {
            let s = &mut **session;
            s.provider = fallback_prov.clone();
            s.options = fallback_opts.clone();
            for m in &mut s.messages {
                if m.provider.as_deref() == Some("chatgpt") {
                    m.provider = None;
                }
            }
        } else if session.provider == "antigravity" {
            migrate_antigravity(&mut session.options);
        }
    }

    // Clean up stale active multi-model conversations from prior crashes.
    for conv in &mut data.conversations {
        if conv.status.is_active() {
            conv.status = if conv.turns.is_empty() {
                ConversationStatus::Draft
            } else {
                ConversationStatus::Paused
            };
            conv.active_participant_index = None;
        }
    }

    // Clean up stale `running` multiRuns from prior crashes.
    for run in &mut data.multi_runs {
        if run.get("status").and_then(Value::as_str) == Some("running") {
            run["status"] = Value::String("stopped".to_owned());
            if let Some(turns) = run.get_mut("turns").and_then(Value::as_array_mut) {
                for t in turns {
                    t["running"] = Value::Bool(false);
                }
            }
        }
    }

    // Ensure mode options are valid if `last_chat` had `imageGen` without `chatMode`.
    if let Some(ref mut last) = data.settings.last_chat {
        let mode = effective_chat_mode(&last.options);
        last.options = mode_options(&last.options, mode);
    }
}

pub fn search_snippet(session: &ChatSession, query: &str) -> Option<String> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() || session.messages_deferred {
        return None;
    }
    for msg in session.messages.iter().rev() {
        let body = message_plain_text(msg);
        let lower = body.to_lowercase();
        if let Some(byte_pos) = lower.find(&needle) {
            let char_idx = lower[..byte_pos].chars().count();
            let start = char_idx.saturating_sub(24);
            let snippet: String = body.chars().skip(start).take(96).collect();
            let flat = snippet.split_whitespace().collect::<Vec<_>>().join(" ");
            return Some(if start > 0 {
                format!("…{flat}")
            } else {
                flat
            });
        }
    }
    None
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_sends_streams_and_finishes_chat_run() {
        let mut store = AppStore::new(PersistedData::default());
        let sid = store.create_session(Some("/tmp/demo".to_owned()), Some("kimi".to_owned()));
        let Some((run, req, _session_handle, _user_msg_id)) =
            store.prepare_send(&sid, "Hallo Quorum".to_owned(), &[])
        else {
            panic!("expected prepared run");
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

        let Some(session) = store.active_session() else {
            panic!("expected active session");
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
                "Alle Checks grün",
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
                credits: None,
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

    #[test]
    fn roundtrips_base64_and_migrates_legacy_chatgpt_provider() {
        for sample in [
            b"".as_slice(),
            b"a",
            b"ab",
            b"abc",
            &[0, 1, 254, 255, 42, 99],
        ] {
            let encoded = encode_base64(sample);
            let decoded = decode_base64(&encoded).unwrap();
            assert_eq!(decoded.as_slice(), sample);
        }

        let mut data = PersistedData::default();
        data.settings.default_provider = "chatgpt".to_owned();
        data.sessions.push(SharedSession::new(ChatSession {
            id: "s1".to_owned(),
            title: "Legacy".to_owned(),
            cwd: "/tmp".to_owned(),
            provider: "chatgpt".to_owned(),
            ..Default::default()
        }));
        migrate_loaded_data(&mut data);
        assert_eq!(data.settings.default_provider, "claude");
        assert_eq!(data.sessions[0].provider, "claude");
    }

    #[test]
    fn opens_switches_closes_and_persists_chat_tabs() {
        let mut store = AppStore::new(PersistedData::default());
        let first = store.create_session_with_tab(Some("/tmp/a".to_owned()), None, false);
        assert_eq!(store.open_tabs, vec![first.clone()]);

        let rev_before = store.settings_rev;
        let second = store.create_session_with_tab(Some("/tmp/b".to_owned()), None, true);
        assert_eq!(store.open_tabs, vec![first.clone(), second.clone()]);
        assert_eq!(store.data.settings.open_tabs, store.open_tabs);
        assert!(store.settings_rev > rev_before);

        // Switching to an already-open tab preserves all open tabs.
        store.select_session(&first, false);
        assert_eq!(store.active_session_id.as_deref(), Some(first.as_str()));
        assert_eq!(store.open_tabs, vec![first.clone(), second.clone()]);

        // Closing the active tab activates its neighbor and marks settings dirty.
        let rev_before_close = store.settings_rev;
        store.close_tab(&first);
        assert_eq!(store.open_tabs, vec![second.clone()]);
        assert_eq!(store.active_session_id.as_deref(), Some(second.as_str()));
        assert_eq!(store.data.settings.open_tabs, vec![second]);
        assert!(store.settings_rev > rev_before_close);
    }

    #[test]
    fn reorders_and_persists_pinned_chats() {
        let mut store = AppStore::new(PersistedData::default());
        let a = store.create_session(Some("/tmp/a".to_owned()), None);
        let b = store.create_session(Some("/tmp/b".to_owned()), None);
        let c = store.create_session(Some("/tmp/c".to_owned()), None);

        store.set_pin(&a, true);
        store.set_pin(&b, true);
        store.set_pin(&c, true);
        assert_eq!(
            store.ordered_pinned_ids(),
            vec![c.clone(), b.clone(), a.clone()]
        );

        // Drag `a` before `c` -> [a, c, b]
        let rev_before = store.sidebar_rev;
        let settings_before = store.settings_rev;
        assert!(store.reorder_pinned(&a, &c, false));
        assert_eq!(
            store.ordered_pinned_ids(),
            vec![a.clone(), c.clone(), b.clone()]
        );
        assert_eq!(
            store.data.settings.pinned_order,
            vec![a.clone(), c.clone(), b.clone()]
        );
        assert!(store.sidebar_rev > rev_before);
        assert!(store.settings_rev > settings_before);

        // Drag `a` after `b` -> [c, b, a]
        assert!(store.reorder_pinned(&a, &b, true));
        assert_eq!(
            store.ordered_pinned_ids(),
            vec![c.clone(), b.clone(), a.clone()]
        );

        // No-op drag onto itself returns false.
        assert!(!store.reorder_pinned(&b, &b, false));

        // Unpinning removes from pinned_order; deleting also prunes pinned_order.
        store.set_pin(&b, false);
        assert_eq!(store.data.settings.pinned_order, vec![c.clone(), a.clone()]);
        let _ = store.delete_session(&c);
        assert_eq!(store.data.settings.pinned_order, vec![a]);
    }

    #[test]
    fn remote_snapshot_bounds_oversized_messages_and_blocks() {
        let huge_output = "o".repeat(120_000);
        let huge_text = "t".repeat(90_000);
        let messages: Vec<Message> = (0..260)
            .map(|i| Message {
                id: format!("m-{i}"),
                role: if i % 2 == 0 { "user" } else { "assistant" }.to_owned(),
                provider: Some("claude".to_owned()),
                model: None,
                blocks: vec![
                    Block::Text {
                        text: huge_text.clone(),
                    },
                    Block::Tool {
                        id: format!("tool-{i}"),
                        name: "Shell".to_owned(),
                        input: json!({ "cmd": "x".repeat(40_000) }),
                        output: Some(huge_output.clone()),
                        running: Some(false),
                        is_error: Some(false),
                        parent_id: None,
                        extra: HashMap::new(),
                    },
                ],
                created_at: i as u64,
                ..Message::default()
            })
            .collect();

        let projected = project_remote_messages(&messages);
        assert!(!projected.is_empty());
        assert!(projected.len() <= MAX_REMOTE_DETAIL_MESSAGES);
        assert_eq!(projected.last().unwrap()["id"], "m-259");

        let total_bytes = serde_json::to_string(&projected).unwrap().len();
        assert!(
            total_bytes <= MAX_REMOTE_DETAIL_BYTES + 256 * 1024,
            "projected remote messages exceeded wire budget: {total_bytes} bytes"
        );

        let last_blocks = projected.last().unwrap()["blocks"].as_array().unwrap();
        assert!(
            last_blocks[0]["text"]
                .as_str()
                .unwrap()
                .contains("[gekürzt für Remote]")
        );
        assert!(
            last_blocks[1]["output"]
                .as_str()
                .unwrap()
                .contains("[gekürzt für Remote]")
        );
    }

    #[test]
    fn routes_info_and_warn_notices_outside_message_error() {
        let mut store = AppStore::new();
        let sid = store.create_session(None, Some("antigravity".to_owned()));
        let send = store.prepare_send(&sid, "hi".to_owned(), &[]);
        let (run, _) = store.begin_send(&sid, send).expect("begin_send");

        store.apply_run_event(
            &run.run_id,
            &json!({ "type": "notice", "level": "info", "text": "Experimental CodeArt aktiv" }),
        );
        store.apply_run_event(
            &run.run_id,
            &json!({ "type": "notice", "level": "info", "text": "Experimental CodeArt aktiv" }),
        );
        store.apply_run_event(
            &run.run_id,
            &json!({ "type": "notice", "level": "warn", "text": "Rundenlimit erreicht" }),
        );
        {
            let sess = store.data.sessions.iter().find(|s| s.id == sid).unwrap();
            let msg = sess
                .messages
                .iter()
                .find(|m| m.id == run.message_id)
                .unwrap();
            assert_eq!(msg.error, None);
            assert_eq!(msg.notices.len(), 2);
            assert_eq!(msg.notices[0].level, "info");
            assert_eq!(msg.notices[1].level, "warn");
        }

        store.apply_run_event(
            &run.run_id,
            &json!({ "type": "notice", "level": "error", "text": "Auth fehlgeschlagen" }),
        );
        let sess = store.data.sessions.iter().find(|s| s.id == sid).unwrap();
        let msg = sess
            .messages
            .iter()
            .find(|m| m.id == run.message_id)
            .unwrap();
        assert_eq!(msg.error.as_deref(), Some("Auth fehlgeschlagen"));
    }
}
