pub mod actions;
pub mod composer;
pub mod overlays;
pub mod remote;
pub mod workspace;

use crate::args::CliConfig;
use crate::backend::{
    BackendBridge, BackendEvent,
    catalog::{apply_mode_patch, is_valid_provider},
    models::{
        ChatSession, FsEntry, GitFileEntry, Message, PersistedData, PlanItem, ProviderStatus,
        RemoteHostStatus, UsageReport, WorkflowDef,
    },
    remote_client::{
        RemoteClientController, RemoteClientEvent, RemoteClientMode, RemoteClientStatus,
        RemoteConnectRequest, parse_direct_target,
    },
};
use crate::theme::{ThemeMode, TuiTheme};
use crate::ui::render_app;
use composer::ComposerState;
use crossterm::{
    event::{
        self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
        Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent,
        MouseEventKind,
    },
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use ratatui::{Terminal, backend::CrosstermBackend, layout::Rect};
use serde_json::Value;
use std::{
    collections::HashMap,
    io::{self, Stdout},
    path::PathBuf,
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActiveView {
    Chat,
    Remote,
    Workflows,
    Usage,
    Tools,
    Plans,
    Settings,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusArea {
    Sidebar,
    Chat,
    Composer,
    Dock,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DockTab {
    Files,
    Git,
    Agents,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastTone {
    Ok,
    Info,
    Warn,
    Bad,
}

pub struct ToastState {
    pub message: String,
    pub tone: ToastTone,
    pub expires_at: Instant,
    pub undo_session: Option<ChatSession>,
}

pub enum OverlayState {
    CommandPalette {
        query: String,
        selected: usize,
    },
    ModelPicker {
        query: String,
        selected: usize,
        section: usize,
    },
    RenameChat {
        session_id: String,
        buffer: String,
    },
    ConnectModal {
        host_input: String,
        secret_input: String,
        field: usize,
        relay_mode: bool,
    },
    Help,
}

pub enum AsyncResult {
    ProviderStatus(ProviderStatus),
    RemoteHostStatus(RemoteHostStatus),
    WorkflowsLoaded(Vec<WorkflowDef>),
    WorkflowStarted(Result<Value, String>),
    UsageLoaded(UsageReport),
    ToolOutput(Result<Value, String>),
    Compacted {
        session_id: String,
        result: Result<Value, String>,
    },
    EnqueuePrompt {
        session_id: String,
        text: String,
    },
    RunStartFailed {
        run_id: String,
        error: String,
    },
    SandboxZipDone(Result<quorum_core::workspace::sandbox_zip::SandboxZipReport, String>),
    GoalVerified {
        session_id: String,
        assistant_text: String,
        run_ok: bool,
        run_error: Option<String>,
        verify: quorum_core::goal::VerifyOutput,
    },
}

pub struct QuorumTuiApp {
    pub tick: u64,
    pub should_quit: bool,
    pub theme: TuiTheme,
    pub view: ActiveView,
    pub view_cursor: usize,
    pub view_anim_ticks: u64,
    pub focus: FocusArea,
    pub data: PersistedData,
    pub read_only: bool,
    pub cwd: PathBuf,
    pub backend: Arc<BackendBridge>,
    pub backend_rx: mpsc::Receiver<BackendEvent>,
    pub action_tx: mpsc::Sender<AsyncResult>,
    pub action_rx: mpsc::Receiver<AsyncResult>,
    pub remote_tx: mpsc::Sender<RemoteClientEvent>,
    pub remote_rx: mpsc::Receiver<RemoteClientEvent>,
    pub statuses: HashMap<String, ProviderStatus>,
    pub active_session_id: Option<String>,
    pub open_tabs: Vec<String>,
    pub running_sessions: HashMap<String, String>,
    pub run_to_session: HashMap<String, (String, String)>,
    pub queued_prompts: HashMap<String, Vec<String>>,
    pub goal_verifying_session: Option<String>,
    pub sidebar_open: bool,
    pub sidebar_target_w: f32,
    pub sidebar_anim_width: f32,
    pub sidebar_idx: usize,
    pub sidebar_searching: bool,
    pub sidebar_query: String,
    pub dock_open: bool,
    pub dock_target_w: f32,
    pub dock_anim_width: f32,
    pub dock_tab: DockTab,
    pub dock_selected: usize,
    pub dock_files: Vec<FsEntry>,
    pub workspace_file_names: Vec<String>,
    pub dock_preview_title: Option<String>,
    pub dock_preview: String,
    pub git_files: Vec<GitFileEntry>,
    pub git_diff: String,
    pub composer: ComposerState,
    pub chat_scroll: usize,
    pub chat_max_scroll: usize,
    pub chat_follow_bottom: bool,
    pub show_thinking: bool,
    pub overlay: Option<OverlayState>,
    pub toast: Option<ToastState>,
    pub remote_host: RemoteHostStatus,
    pub remote_client: RemoteClientController,
    pub remote_status: RemoteClientStatus,
    pub remote_state: Option<Value>,
    pub remote_session_id: Option<String>,
    pub remote_prompt: String,
    pub workflows: Vec<WorkflowDef>,
    pub wf_running_id: Option<String>,
    pub wf_input: String,
    pub wf_events: Vec<String>,
    pub usage_report: Option<UsageReport>,
    pub tools_provider: String,
    pub tools_output: String,
    pub tools_running: bool,
    pub plans: Vec<PlanItem>,
    pub layout_sidebar: Rect,
    pub layout_chat: Rect,
    pub layout_dock: Rect,
    dirty_profile: bool,
    dirty_settings: bool,
    last_save: Instant,
    last_remote_push: Instant,
}

impl QuorumTuiApp {
    pub fn new(cfg: &CliConfig) -> Self {
        let (backend_tx, backend_rx) = mpsc::channel();
        let (action_tx, action_rx) = mpsc::channel();
        let (remote_tx, remote_rx) = mpsc::channel();

        let (backend, mut data, read_only) = BackendBridge::start(backend_tx);

        if cfg.host.enable {
            data.settings.remote.enabled = Some(true);
            if let Some(port) = cfg.host.port {
                data.settings.remote.port = Some(port);
            }
            if let Some(ref url) = cfg.host.relay_url {
                data.settings.remote.relay_url = Some(url.clone());
                data.settings.remote.relay_enabled = Some(true);
            }
            if let Some(ref code) = cfg.host.relay_code {
                data.settings.remote.relay_code = Some(code.clone());
            }
        }

        let mode_str = cfg
            .theme_override
            .as_deref()
            .unwrap_or(data.settings.theme.as_str());
        let theme_mode = if mode_str.eq_ignore_ascii_case("light") {
            ThemeMode::Light
        } else {
            ThemeMode::Dark
        };
        let theme = TuiTheme::build(theme_mode, &data.settings.accent);
        let tools_provider = data.settings.default_provider.clone();
        let sidebar_open = data.settings.sidebar_pinned;

        let mut app = Self {
            tick: 0,
            should_quit: false,
            theme,
            view: ActiveView::Chat,
            view_cursor: 0,
            view_anim_ticks: 0,
            focus: FocusArea::Composer,
            data,
            read_only,
            cwd: cfg.cwd.clone(),
            backend,
            backend_rx,
            action_tx,
            action_rx,
            remote_tx,
            remote_rx,
            statuses: HashMap::new(),
            active_session_id: None,
            open_tabs: Vec::new(),
            running_sessions: HashMap::new(),
            run_to_session: HashMap::new(),
            queued_prompts: HashMap::new(),
            goal_verifying_session: None,
            sidebar_open,
            sidebar_target_w: if sidebar_open { 28.0 } else { 0.0 },
            sidebar_anim_width: if sidebar_open { 28.0 } else { 0.0 },
            sidebar_idx: 0,
            sidebar_searching: false,
            sidebar_query: String::new(),
            dock_open: false,
            dock_target_w: 0.0,
            dock_anim_width: 0.0,
            dock_tab: DockTab::Files,
            dock_selected: 0,
            dock_files: Vec::new(),
            workspace_file_names: Vec::new(),
            dock_preview_title: None,
            dock_preview: String::new(),
            git_files: Vec::new(),
            git_diff: String::new(),
            composer: ComposerState::new(),
            chat_scroll: 0,
            chat_max_scroll: 0,
            chat_follow_bottom: true,
            show_thinking: false,
            overlay: None,
            toast: None,
            remote_host: RemoteHostStatus::default(),
            remote_client: RemoteClientController::new(),
            remote_status: RemoteClientStatus::Disconnected,
            remote_state: None,
            remote_session_id: None,
            remote_prompt: String::new(),
            workflows: Vec::new(),
            wf_running_id: None,
            wf_input: String::new(),
            wf_events: Vec::new(),
            usage_report: None,
            tools_provider,
            tools_output: String::new(),
            tools_running: false,
            plans: Vec::new(),
            layout_sidebar: Rect::default(),
            layout_chat: Rect::default(),
            layout_dock: Rect::default(),
            dirty_profile: false,
            dirty_settings: false,
            last_save: Instant::now(),
            last_remote_push: Instant::now(),
        };

        app.init_from_cli(cfg);
        app
    }

    fn init_from_cli(&mut self, cfg: &CliConfig) {
        let cwd_str = cfg.cwd.display().to_string();
        if cfg.continue_last
            && let Some(latest) = self
                .data
                .sessions
                .iter()
                .filter(|s| s.cwd == cwd_str)
                .max_by_key(|s| s.updated_at)
                .map(|s| s.id.clone())
        {
            self.select_session(&latest);
        } else if let Some(last_id) = self.data.settings.last_active_chat_id.clone()
            && self.data.sessions.iter().any(|s| s.id == last_id)
            && cfg.provider.is_none()
            && cfg.model.is_none()
        {
            self.select_session(&last_id);
        } else {
            self.create_session(Some(cwd_str), cfg.provider.clone(), true);
        }

        if let Some(sess) = self.active_session_mut() {
            if let Some(ref p) = cfg.provider
                && is_valid_provider(p)
            {
                sess.provider = p.clone();
            }
            if let Some(ref m) = cfg.model {
                sess.options.model = Some(m.clone());
            }
            if let Some(ref e) = cfg.effort {
                sess.options.effort = Some(e.clone());
            }
            if let Some(ref mode) = cfg.permission {
                let p = sess.provider.clone();
                apply_mode_patch(&p, mode, &mut sess.options);
            }
        }

        self.refresh_dock_data();
        self.detect_providers();
        self.refresh_remote_host();

        if let Some(goal) = &cfg.initial_goal
            && let Some(sid) = self.active_session_id.clone()
        {
            self.start_goal_in_session(
                &sid,
                goal.objective.clone(),
                Some(goal.max_iterations),
                goal.verify_cmd.clone(),
            );
        }

        if cfg.host.enable {
            if let Some(ref pw) = cfg.host.password {
                let backend = Arc::clone(&self.backend);
                let secret = pw.clone();
                std::thread::spawn(move || {
                    let _ = backend.call("remote:set-password", &[Value::String(secret)]);
                });
            }
            self.apply_remote_host_config();
        }

        if let Some(conn) = &cfg.connect {
            self.switch_view(ActiveView::Remote);
            let device_name = conn.device_name.clone().unwrap_or_default();
            if let (Some(url), Some(code)) = (&conn.relay_url, &conn.relay_code) {
                self.remote_client.connect(
                    RemoteConnectRequest {
                        profile_id: None,
                        mode: RemoteClientMode::Relay {
                            url: url.clone(),
                            code: code.clone(),
                        },
                        device_name,
                        code: conn.code.clone().or_else(|| Some(code.clone())),
                        password: conn.password.clone(),
                        token: None,
                    },
                    self.remote_tx.clone(),
                );
            } else if let Ok((host, port)) = parse_direct_target(&conn.target) {
                self.remote_client.connect(
                    RemoteConnectRequest {
                        profile_id: None,
                        mode: RemoteClientMode::Direct { host, port },
                        device_name,
                        code: conn.code.clone(),
                        password: conn.password.clone(),
                        token: None,
                    },
                    self.remote_tx.clone(),
                );
            }
        }

        if let Some(tab) = cfg.start_tab.as_deref() {
            match tab {
                "remote" => self.switch_view(ActiveView::Remote),
                "workflows" => self.switch_view(ActiveView::Workflows),
                "usage" => self.switch_view(ActiveView::Usage),
                "tools" => self.switch_view(ActiveView::Tools),
                "plans" => self.switch_view(ActiveView::Plans),
                "settings" => self.switch_view(ActiveView::Settings),
                _ => self.switch_view(ActiveView::Chat),
            }
        }
    }

    pub fn mark_dirty(&mut self, settings_changed: bool) {
        self.dirty_profile = true;
        if settings_changed {
            self.dirty_settings = true;
        }
    }

    pub fn set_toast(&mut self, message: impl Into<String>, tone: ToastTone) {
        self.toast = Some(ToastState {
            message: message.into(),
            tone,
            expires_at: Instant::now() + Duration::from_secs(4),
            undo_session: None,
        });
    }

    pub fn set_undo_toast(&mut self, message: impl Into<String>, session: ChatSession) {
        self.toast = Some(ToastState {
            message: message.into(),
            tone: ToastTone::Info,
            expires_at: Instant::now() + Duration::from_secs(7),
            undo_session: Some(session),
        });
    }

    pub fn flush_profile(&mut self) {
        if !self.dirty_profile {
            return;
        }
        self.dirty_profile = false;
        let adopt = self.dirty_settings;
        self.dirty_settings = false;
        let _ = self.backend.save_profile(&self.data, adopt);
        self.last_save = Instant::now();
    }

    fn pump_channels(&mut self) -> bool {
        let mut changed = false;
        while let Ok(ev) = self.backend_rx.try_recv() {
            changed = true;
            match ev.channel.as_str() {
                "hub:batch" => self.handle_hub_batch(&ev.payload),
                "hub:event" => self.handle_hub_event(&ev.payload),
                "remote:status" => {
                    if let Ok(st) = serde_json::from_value::<RemoteHostStatus>(ev.payload) {
                        self.remote_host = st;
                    }
                }
                "remote:command" => self.handle_incoming_remote_command(&ev.payload),
                "wf:event" => self.handle_workflow_event(&ev.payload),
                _ => {}
            }
        }

        while let Ok(ev) = self.remote_rx.try_recv() {
            changed = true;
            self.handle_remote_client_event(ev);
        }

        while let Ok(res) = self.action_rx.try_recv() {
            changed = true;
            match res {
                AsyncResult::ProviderStatus(st) => {
                    self.statuses.insert(st.id.clone(), st);
                }
                AsyncResult::RemoteHostStatus(st) => {
                    self.remote_host = st;
                    self.push_remote_snapshot();
                }
                AsyncResult::WorkflowsLoaded(list) => {
                    self.workflows = list;
                }
                AsyncResult::WorkflowStarted(Ok(val)) => {
                    if let Some(rid) = val.as_str() {
                        self.wf_running_id = Some(rid.to_owned());
                    }
                }
                AsyncResult::WorkflowStarted(Err(err)) => {
                    self.wf_running_id = None;
                    self.wf_events.push(format!("Fehler: {err}"));
                    self.set_toast(format!("Workflow: {err}"), ToastTone::Bad);
                }
                AsyncResult::UsageLoaded(report) => {
                    self.usage_report = Some(report);
                }
                AsyncResult::ToolOutput(res) => {
                    self.tools_running = false;
                    self.tools_output = match res {
                        Ok(val) => {
                            let out = val["stdout"].as_str().unwrap_or_default();
                            let err = val["stderr"].as_str().unwrap_or_default();
                            if err.is_empty() {
                                out.to_owned()
                            } else if out.is_empty() {
                                err.to_owned()
                            } else {
                                format!("{out}\n--- stderr ---\n{err}")
                            }
                        }
                        Err(err) => format!("Fehler: {err}"),
                    };
                }
                AsyncResult::Compacted { session_id, result } => match result {
                    Ok(val) => {
                        if let Some(note) = val["note"].as_str() {
                            self.set_toast(note.to_owned(), ToastTone::Info);
                        } else if let Ok(msgs) =
                            serde_json::from_value::<Vec<Message>>(val["messages"].clone())
                            && let Some(sess) =
                                self.data.sessions.iter_mut().find(|s| s.id == session_id)
                        {
                            sess.messages = msgs;
                            self.mark_dirty(false);
                            self.set_toast("Chatverlauf kompaktiert.", ToastTone::Ok);
                        }
                    }
                    Err(err) => self.set_toast(format!("Kompaktieren: {err}"), ToastTone::Bad),
                },
                AsyncResult::EnqueuePrompt { session_id, text } => {
                    self.queued_prompts
                        .entry(session_id)
                        .or_default()
                        .push(text);
                }
                AsyncResult::RunStartFailed { run_id, error } => {
                    if let Some((sid, mid)) = self.run_to_session.remove(&run_id) {
                        self.running_sessions.remove(&sid);
                        if let Some(sess) = self.data.sessions.iter_mut().find(|s| s.id == sid)
                            && let Some(msg) = sess.messages.iter_mut().find(|m| m.id == mid)
                        {
                            msg.error = Some(error.clone());
                        }
                    }
                    self.set_toast(format!("Startfehler: {error}"), ToastTone::Bad);
                }
                AsyncResult::SandboxZipDone(res) => match res {
                    Ok(report) => {
                        let name = std::path::Path::new(&report.output_path)
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("workspace.zip");
                        self.set_toast(
                            format!(
                                "Sandbox-ZIP: {name} ({} Dateien, {:.0} KB)",
                                report.file_count,
                                ((report.compressed_bytes as f64) / 1024.0).max(1.0)
                            ),
                            ToastTone::Ok,
                        );
                    }
                    Err(err) => self.set_toast(format!("Sandbox-ZIP: {err}"), ToastTone::Bad),
                },
                AsyncResult::GoalVerified {
                    session_id,
                    assistant_text,
                    run_ok,
                    run_error,
                    verify,
                } => {
                    if self.goal_verifying_session.as_deref() == Some(session_id.as_str()) {
                        self.goal_verifying_session = None;
                    }
                    self.apply_goal_step(
                        &session_id,
                        &assistant_text,
                        run_ok,
                        run_error.as_deref(),
                        Some(&verify),
                    );
                }
            }
        }
        changed
    }

    fn handle_workflow_event(&mut self, payload: &Value) {
        let kind = payload["type"].as_str().unwrap_or_default();
        if kind == "node" {
            let nid = payload["nodeId"].as_str().unwrap_or("?");
            let st = payload["state"]["status"].as_str().unwrap_or("...");
            self.wf_events.push(format!("[{nid}] {st}"));
        } else if kind == "run" {
            let st = payload["record"]["status"].as_str().unwrap_or_default();
            self.wf_events.push(format!("Workflow-Lauf: {st}"));
            if matches!(st, "done" | "failed" | "stopped") {
                self.wf_running_id = None;
            }
        }
        if self.wf_events.len() > 200 {
            let drop_n = self.wf_events.len() - 200;
            self.wf_events.drain(0..drop_n);
        }
    }

    fn advance_animations(&mut self) -> bool {
        let mut animated = self.needs_fast_tick();
        if animated {
            self.tick = self.tick.wrapping_add(1);
            self.view_anim_ticks = self.view_anim_ticks.saturating_add(1);
        }

        let step = 0.34_f32;
        if (self.sidebar_anim_width - self.sidebar_target_w).abs() < 0.4 {
            if (self.sidebar_anim_width - self.sidebar_target_w).abs() > f32::EPSILON {
                self.sidebar_anim_width = self.sidebar_target_w;
                animated = true;
            }
        } else {
            self.sidebar_anim_width += (self.sidebar_target_w - self.sidebar_anim_width) * step;
            animated = true;
        }

        if (self.dock_anim_width - self.dock_target_w).abs() < 0.4 {
            if (self.dock_anim_width - self.dock_target_w).abs() > f32::EPSILON {
                self.dock_anim_width = self.dock_target_w;
                animated = true;
            }
        } else {
            self.dock_anim_width += (self.dock_target_w - self.dock_anim_width) * step;
            animated = true;
        }

        if let Some(toast) = &self.toast
            && Instant::now() >= toast.expires_at
        {
            self.toast = None;
            animated = true;
        }

        if self.dirty_profile && self.last_save.elapsed() >= Duration::from_secs(2) {
            self.flush_profile();
        }
        if self.remote_host.listening
            && !self.running_sessions.is_empty()
            && self.last_remote_push.elapsed() >= Duration::from_millis(600)
        {
            self.last_remote_push = Instant::now();
            self.push_remote_snapshot();
        }
        animated
    }

    fn handle_key(&mut self, key: KeyEvent) {
        if key.kind == KeyEventKind::Release {
            return;
        }

        if self.overlay.is_some() {
            self.handle_overlay_key(key);
            return;
        }

        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);

        if ctrl {
            match key.code {
                KeyCode::Char('q') => {
                    self.should_quit = true;
                    return;
                }
                KeyCode::Char('c') => {
                    if !self.stop_active_run() {
                        self.should_quit = true;
                    }
                    return;
                }
                KeyCode::Char('k') => {
                    self.open_command_palette();
                    return;
                }
                KeyCode::Char('m') => {
                    self.open_model_picker(0);
                    return;
                }
                KeyCode::Char('b') => {
                    self.toggle_sidebar();
                    return;
                }
                KeyCode::Char('g') => {
                    self.toggle_dock();
                    return;
                }
                KeyCode::Char('n') => {
                    self.view = ActiveView::Chat;
                    self.create_session(None, None, false);
                    self.focus = FocusArea::Composer;
                    return;
                }
                KeyCode::Char('t') => {
                    self.view = ActiveView::Chat;
                    self.create_session(None, None, true);
                    self.focus = FocusArea::Composer;
                    return;
                }
                KeyCode::Char('w') => {
                    if self.view == ActiveView::Chat {
                        self.close_active_tab();
                        return;
                    }
                }
                KeyCode::Char('z')
                    if self
                        .toast
                        .as_ref()
                        .is_some_and(|t| t.undo_session.is_some()) =>
                {
                    self.undo_last_delete();
                    return;
                }
                KeyCode::Char('l') => {
                    self.view = ActiveView::Chat;
                    self.focus = FocusArea::Composer;
                    return;
                }
                _ => {}
            }
        }

        if alt
            && let KeyCode::Char(c) = key.code
            && ('1'..='9').contains(&c)
        {
            self.switch_tab_index((c as usize) - ('1' as usize));
            return;
        }

        match key.code {
            KeyCode::F(1) => {
                self.overlay = Some(OverlayState::Help);
                return;
            }
            KeyCode::F(2) => {
                self.open_model_picker(0);
                return;
            }
            KeyCode::F(3) => {
                self.toggle_dock();
                return;
            }
            KeyCode::F(4) => {
                self.switch_view(ActiveView::Remote);
                return;
            }
            KeyCode::F(5) => {
                self.switch_view(ActiveView::Workflows);
                return;
            }
            KeyCode::F(6) => {
                self.switch_view(ActiveView::Usage);
                return;
            }
            KeyCode::F(7) => {
                self.switch_view(ActiveView::Tools);
                return;
            }
            KeyCode::F(8) => {
                self.switch_view(ActiveView::Plans);
                return;
            }
            KeyCode::F(9) => {
                self.switch_view(ActiveView::Settings);
                return;
            }
            KeyCode::Esc => {
                if self.view != ActiveView::Chat {
                    self.switch_view(ActiveView::Chat);
                    return;
                }
                if !self.composer.completions.is_empty() {
                    self.composer.close_completions();
                    return;
                }
                if self.sidebar_searching {
                    self.sidebar_searching = false;
                    self.sidebar_query.clear();
                    return;
                }
                if self.stop_active_run() {
                    return;
                }
                self.focus = FocusArea::Composer;
                return;
            }
            _ => {}
        }

        match self.view {
            ActiveView::Remote => self.handle_remote_view_key(key),
            ActiveView::Workflows => self.handle_workflows_key(key),
            ActiveView::Usage => {
                if key.code == KeyCode::Char('r') {
                    self.refresh_usage();
                }
            }
            ActiveView::Tools => self.handle_tools_key(key),
            ActiveView::Plans => match key.code {
                KeyCode::Up | KeyCode::Char('k') => {
                    self.view_cursor = self.view_cursor.saturating_sub(1)
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    if !self.plans.is_empty() {
                        self.view_cursor = (self.view_cursor + 1).min(self.plans.len() - 1);
                    }
                }
                KeyCode::Char('r') => self.refresh_plans(),
                _ => {}
            },
            ActiveView::Settings => self.handle_settings_key(key),
            ActiveView::Chat => self.handle_chat_mode_key(key),
        }
    }

    fn handle_chat_mode_key(&mut self, key: KeyEvent) {
        if key.code == KeyCode::Tab && self.composer.completions.is_empty() {
            self.cycle_focus(false);
            return;
        }
        if key.code == KeyCode::BackTab {
            self.cycle_focus(true);
            return;
        }

        match self.focus {
            FocusArea::Sidebar => self.handle_sidebar_key(key),
            FocusArea::Dock => self.handle_dock_key(key),
            FocusArea::Chat => self.handle_chat_scroll_key(key),
            FocusArea::Composer => self.handle_composer_key(key),
        }
    }

    fn handle_sidebar_key(&mut self, key: KeyEvent) {
        if self.sidebar_searching {
            match key.code {
                KeyCode::Enter => self.sidebar_searching = false,
                KeyCode::Backspace => {
                    self.sidebar_query.pop();
                    self.sidebar_idx = 0;
                }
                KeyCode::Char(c) => {
                    self.sidebar_query.push(c);
                    self.sidebar_idx = 0;
                }
                _ => {}
            }
            return;
        }
        let len = self.filtered_sessions().len();
        match key.code {
            KeyCode::Char('/') => self.sidebar_searching = true,
            KeyCode::Up | KeyCode::Char('k') => {
                self.sidebar_idx = self.sidebar_idx.saturating_sub(1)
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if len > 0 {
                    self.sidebar_idx = (self.sidebar_idx + 1).min(len - 1);
                }
            }
            KeyCode::Enter => {
                if let Some(id) = self
                    .filtered_sessions()
                    .get(self.sidebar_idx)
                    .map(|s| s.id.clone())
                {
                    self.select_session(&id);
                    self.focus = FocusArea::Composer;
                }
            }
            KeyCode::Char('p') => self.toggle_pin_selected_sidebar(),
            KeyCode::Char('r') => {
                if let Some(s) = self.filtered_sessions().get(self.sidebar_idx) {
                    let id = s.id.clone();
                    let title = s.title.clone();
                    self.open_rename_modal(id, title);
                }
            }
            KeyCode::Char('d') => {
                if let Some(id) = self
                    .filtered_sessions()
                    .get(self.sidebar_idx)
                    .map(|s| s.id.clone())
                {
                    self.delete_session(&id);
                }
            }
            _ => {}
        }
    }

    fn handle_chat_scroll_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => {
                self.chat_follow_bottom = false;
                self.chat_scroll = self.chat_scroll.saturating_sub(2);
            }
            KeyCode::Down | KeyCode::Char('j') => {
                self.chat_scroll = (self.chat_scroll + 2).min(self.chat_max_scroll);
                if self.chat_scroll >= self.chat_max_scroll {
                    self.chat_follow_bottom = true;
                }
            }
            KeyCode::PageUp => {
                self.chat_follow_bottom = false;
                self.chat_scroll = self.chat_scroll.saturating_sub(14);
            }
            KeyCode::PageDown => {
                self.chat_scroll = (self.chat_scroll + 14).min(self.chat_max_scroll);
                if self.chat_scroll >= self.chat_max_scroll {
                    self.chat_follow_bottom = true;
                }
            }
            KeyCode::Home => {
                self.chat_follow_bottom = false;
                self.chat_scroll = 0;
            }
            KeyCode::End => {
                self.chat_scroll = self.chat_max_scroll;
                self.chat_follow_bottom = true;
            }
            KeyCode::Char('t') => self.show_thinking = !self.show_thinking,
            KeyCode::Enter | KeyCode::Char('i') => self.focus = FocusArea::Composer,
            _ => {}
        }
    }

    fn handle_composer_key(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);

        if !self.composer.completions.is_empty() {
            match key.code {
                KeyCode::Up => {
                    self.composer.move_completion(-1);
                    return;
                }
                KeyCode::Down => {
                    self.composer.move_completion(1);
                    return;
                }
                KeyCode::Tab => {
                    self.composer.accept_completion();
                    return;
                }
                KeyCode::Enter if !shift && !alt => {
                    self.composer.accept_completion();
                    return;
                }
                _ => {}
            }
        }

        match key.code {
            KeyCode::Enter if shift || alt => self.composer.insert_char('\n'),
            KeyCode::Char('j') if ctrl => self.composer.insert_char('\n'),
            KeyCode::Enter => {
                self.submit_composer();
                return;
            }
            KeyCode::Backspace if ctrl || alt => self.composer.delete_word_backward(),
            KeyCode::Backspace => self.composer.backspace(),
            KeyCode::Delete => self.composer.delete_forward(),
            KeyCode::Left if ctrl => self.composer.move_word_left(),
            KeyCode::Right if ctrl => self.composer.move_word_right(),
            KeyCode::Left => self.composer.move_left(),
            KeyCode::Right => self.composer.move_right(),
            KeyCode::Home => self.composer.move_home(),
            KeyCode::End => self.composer.move_end(),
            KeyCode::Up => {
                let _ = self.composer.history_prev();
                return;
            }
            KeyCode::Down => {
                let _ = self.composer.history_next();
                return;
            }
            KeyCode::PageUp => {
                self.chat_follow_bottom = false;
                self.chat_scroll = self.chat_scroll.saturating_sub(12);
                return;
            }
            KeyCode::PageDown => {
                self.chat_scroll = (self.chat_scroll + 12).min(self.chat_max_scroll);
                if self.chat_scroll >= self.chat_max_scroll {
                    self.chat_follow_bottom = true;
                }
                return;
            }
            KeyCode::Char(c) if !ctrl => self.composer.insert_char(c),
            _ => return,
        }
        self.composer.update_completions(&self.workspace_file_names);
    }

    fn handle_mouse(&mut self, mouse: MouseEvent) {
        if self.overlay.is_some() {
            return;
        }
        match mouse.kind {
            MouseEventKind::ScrollUp => {
                self.chat_follow_bottom = false;
                self.chat_scroll = self.chat_scroll.saturating_sub(4);
            }
            MouseEventKind::ScrollDown => {
                self.chat_scroll = (self.chat_scroll + 4).min(self.chat_max_scroll);
                if self.chat_scroll >= self.chat_max_scroll {
                    self.chat_follow_bottom = true;
                }
            }
            MouseEventKind::Down(MouseButton::Left) => {
                let (x, y) = (mouse.column, mouse.row);
                if y == 0 {
                    self.handle_topbar_click(x);
                    return;
                }
                if contains(self.layout_sidebar, x, y) {
                    self.focus = FocusArea::Sidebar;
                    let row_in_list = y.saturating_sub(self.layout_sidebar.y + 3) as usize;
                    let list = self.filtered_sessions();
                    if let Some(sess) = list.get(row_in_list) {
                        let id = sess.id.clone();
                        self.sidebar_idx = row_in_list;
                        self.select_session(&id);
                    }
                } else if contains(self.layout_dock, x, y) {
                    self.focus = FocusArea::Dock;
                } else if contains(self.layout_chat, x, y) {
                    let composer_top = self
                        .layout_chat
                        .y
                        .saturating_add(self.layout_chat.height.saturating_sub(5));
                    self.focus = if y >= composer_top {
                        FocusArea::Composer
                    } else {
                        FocusArea::Chat
                    };
                }
            }
            _ => {}
        }
    }

    fn handle_topbar_click(&mut self, x: u16) {
        if x < 18 {
            self.switch_view(ActiveView::Chat);
        } else if x < 30 {
            self.switch_view(ActiveView::Remote);
        } else if x < 45 {
            self.switch_view(ActiveView::Workflows);
        } else if x < 58 {
            self.switch_view(ActiveView::Usage);
        } else if x < 69 {
            self.switch_view(ActiveView::Tools);
        } else if x < 80 {
            self.switch_view(ActiveView::Plans);
        } else if x < 96 {
            self.switch_view(ActiveView::Settings);
        }
    }

    fn needs_fast_tick(&self) -> bool {
        let sliding = (self.sidebar_anim_width - self.sidebar_target_w).abs() > 0.1
            || (self.dock_anim_width - self.dock_target_w).abs() > 0.1;
        let hero_visible = self.view == ActiveView::Chat
            && self.active_session().is_none_or(|s| s.messages.is_empty());
        let usage_anim = self.view == ActiveView::Usage && self.view_anim_ticks < 20;
        sliding
            || hero_visible
            || usage_anim
            || !self.running_sessions.is_empty()
            || self.wf_running_id.is_some()
            || self.tools_running
            || matches!(self.remote_status, RemoteClientStatus::Connecting { .. })
    }
}

struct TerminalGuard {
    terminal: Terminal<CrosstermBackend<Stdout>>,
}

impl TerminalGuard {
    fn enter() -> io::Result<Self> {
        enable_raw_mode()?;
        let mut stdout = io::stdout();
        execute!(
            stdout,
            EnterAlternateScreen,
            EnableMouseCapture,
            EnableBracketedPaste
        )?;
        let backend = CrosstermBackend::new(stdout);
        let terminal = Terminal::new(backend)?;
        Ok(Self { terminal })
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(
            self.terminal.backend_mut(),
            LeaveAlternateScreen,
            DisableMouseCapture,
            DisableBracketedPaste
        );
        let _ = self.terminal.show_cursor();
    }
}

pub fn run_tui(cfg: &CliConfig) -> io::Result<i32> {
    let mut guard = TerminalGuard::enter()?;
    let mut app = QuorumTuiApp::new(cfg);
    let mut needs_redraw = true;

    while !app.should_quit {
        if app.pump_channels() {
            needs_redraw = true;
        }
        if app.advance_animations() {
            needs_redraw = true;
        }
        if needs_redraw {
            guard.terminal.draw(|frame| render_app(frame, &mut app))?;
            needs_redraw = false;
        }

        let poll_ms = if app.needs_fast_tick() { 33 } else { 110 };
        if event::poll(Duration::from_millis(poll_ms))? {
            let mut processed = 0usize;
            loop {
                match event::read()? {
                    Event::Key(key) => {
                        app.handle_key(key);
                        needs_redraw = true;
                    }
                    Event::Mouse(mouse) => {
                        app.handle_mouse(mouse);
                        needs_redraw = true;
                    }
                    Event::Paste(text) => {
                        if app.view == ActiveView::Chat
                            && app.focus == FocusArea::Composer
                            && app.overlay.is_none()
                        {
                            app.composer.insert_str(&text);
                            needs_redraw = true;
                        }
                    }
                    Event::Resize(_, _) => {
                        needs_redraw = true;
                    }
                    _ => {}
                }
                processed += 1;
                if app.should_quit || processed >= 64 || !event::poll(Duration::ZERO)? {
                    break;
                }
            }
        }
    }

    app.flush_profile();
    Ok(0)
}

fn contains(rect: Rect, x: u16, y: u16) -> bool {
    x >= rect.x
        && x < rect.x.saturating_add(rect.width)
        && y >= rect.y
        && y < rect.y.saturating_add(rect.height)
}
