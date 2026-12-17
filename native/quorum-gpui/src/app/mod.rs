mod chat;
mod remote;
mod settings;
mod terminal;
mod workspace;

pub use terminal::{PopoutTermEvent, TermOp};

use crate::i18n::Lang;
use crate::shell::{dock, frame, sidebar, tabs, terminal as shell_terminal, topbar};
use crate::state::{
    backend::{Backend, BackendEvent},
    models::{PersistedData, RemoteHostStatus},
    queue::{EventReceiver, EventSender, event_channel},
    remote_client::{RemoteClientController, RemoteClientEvent},
    store::{AppStore, DockPanel, Route, SettingsTab, now_ms},
    usage::UsageRange,
};
use crate::theme::{Theme, ThemeMode, em, rem_size_for_scale};
use crate::ui::{
    ansi::AnsiTerminalBuffer,
    motion::{pop_in, route_enter},
    primitives::{island, island_float},
    text_input::TextInput,
};
use crate::views::{
    chat::{render_chat_view, render_import_modal},
    models::render_models_view,
    remote::{RemoteSubTab, RemoteUiState, render_pair_banner, render_remote_view},
    settings::render_settings_modal,
    threed::{ThreeDState, render_threed_view},
    tools::render_tools_view,
    workflows::render_workflows_view,
};
use gpui::{
    Context, CursorStyle, DragMoveEvent, Entity, FocusHandle, Focusable, KeyDownEvent, MouseButton,
    MouseUpEvent, ScrollHandle, SharedString, Window, div, prelude::*,
};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    env,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};
use terminal::spawn_terminal_worker;

pub struct QuorumApp {
    pub store: AppStore,
    pub backend: Arc<Backend>,
    pub remote_client: RemoteClientController,
    pub remote_tx: EventSender<RemoteClientEvent>,
    pub theme: Theme,
    pub lang: Lang,
    pub focus_handle: FocusHandle,

    pub sidebar_open: bool,
    pub sidebar_width: f32,
    pub sidebar_resizing: bool,
    pub sidebar_anim_until: Option<Instant>,
    pub dock_last_panel: Option<DockPanel>,
    pub dock_anim_until: Option<Instant>,
    pub terminal_anim_until: Option<Instant>,
    pub sidebar_search: Entity<TextInput>,
    pub sidebar_view_menu_open: bool,
    pub tools_menu_open: bool,
    pub panels_menu_open: bool,
    pub hovered_chat_id: Option<String>,
    pub hovered_project_key: Option<String>,
    pub chat_scroll: ScrollHandle,
    pub chat_visible_limit: HashMap<String, usize>,
    pub last_sent_msg_id: Option<String>,
    pub route_transition_seq: u64,
    pub route_nav_dir: i8,

    pub composer: Entity<TextInput>,
    pub composer_has_text: bool,
    pub attachments: Vec<String>,
    pub model_picker_open: bool,
    pub picker_provider: String,
    pub picker_search: Entity<TextInput>,
    pub picker_show_hidden: bool,
    pub chat_mode_popover_open: bool,
    pub mode_popover_open: bool,
    pub effort_popover_open: bool,
    pub usage_popover_open: bool,
    pub system_prompt_input: Entity<TextInput>,
    pub extra_args_input: Entity<TextInput>,
    pub terminal_height: f32,
    pub terminal_cols: usize,
    pub terminal_rows: usize,
    pub terminal_measured_size: Arc<Mutex<(usize, usize)>>,
    pub terminal_resizing: bool,
    pub terminal_focus: FocusHandle,
    pub terminal_scroll: ScrollHandle,
    pub terminal_shell_menu_open: bool,
    pub pending_terminal_focus: bool,
    pub term_tx: mpsc::Sender<TermOp>,
    pub popout_term_sinks: Arc<Mutex<HashMap<String, EventSender<PopoutTermEvent>>>>,

    pub threed: ThreeDState,
    pub threed_prompt: Entity<TextInput>,
    pub threed_prompt_has_text: bool,
    pub threed_open_menu_open: bool,

    pub remote_ui: RemoteUiState,
    pub remote_host_input: Entity<TextInput>,
    pub remote_port_input: Entity<TextInput>,
    pub remote_relay_url_input: Entity<TextInput>,
    pub remote_relay_code_input: Entity<TextInput>,
    pub remote_device_name_input: Entity<TextInput>,
    pub remote_pair_code_input: Entity<TextInput>,
    pub remote_pair_password_input: Entity<TextInput>,
    pub remote_chat_input: Entity<TextInput>,
    pub host_port_input: Entity<TextInput>,
    pub host_relay_url_input: Entity<TextInput>,
    pub host_relay_code_input: Entity<TextInput>,
    pub host_password_input: Entity<TextInput>,

    pub wf_input: Entity<TextInput>,
    pub wf_running_id: Option<String>,
    pub wf_events: Vec<String>,

    pub py_status: Option<Value>,
    pub hf_query_input: Entity<TextInput>,
    pub hf_results: Vec<Value>,
    pub local_models: Vec<Value>,

    pub tools_provider: String,
    pub tools_cmd_input: Entity<TextInput>,
    pub tools_output: String,

    pub settings_cwd_input: Entity<TextInput>,
    pub settings_shell_input: Entity<TextInput>,
    pub settings_search: Entity<TextInput>,
    pub usage_loading: bool,
    pub usage_range: UsageRange,
    pub usage_month: Option<String>,
    pub usage_table_open: bool,
    pub usage_raw_open: HashSet<String>,
    pub usage_probes: Arc<Mutex<HashMap<String, Arc<Mutex<AnsiTerminalBuffer>>>>>,
    pub limits_last_tried: HashMap<String, Instant>,

    pub save_in_flight: Arc<AtomicBool>,
    pub remote_push_in_flight: Arc<AtomicBool>,
    pub last_remote_push_at: Instant,
    pub toast_until: Option<Instant>,
    pub toast_seq: u64,
    pub cli_theme_override: Option<String>,
    pub cli_view_override: Option<String>,
    pub cli_scale_override: Option<f32>,
}

impl QuorumApp {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let (backend, backend_rx) = Backend::start();
        let persisted = PersistedData::default();
        let theme = Theme::build(ThemeMode::Dark, &persisted.settings.accent);
        let lang = Lang::from_code(&persisted.settings.language);
        let sidebar_width = 272.0;
        let sidebar_open = true;
        let default_cwd = persisted.settings.default_cwd.clone();
        let default_shell = String::new();
        let host_port = "3847".to_owned();
        let host_relay_url = String::new();
        let host_relay_code = String::new();
        let initial_provider = persisted.settings.default_provider.clone();

        let store = AppStore::new(persisted);
        let (remote_tx, remote_rx) = event_channel();
        let weak = cx.entity().downgrade();

        let sidebar_search = cx.new(|cx| {
            let weak_s = weak.clone();
            TextInput::new(cx, theme, "Suchen …")
                .borderless(true)
                .font_size(em(12.5))
                .min_height(em(20.0))
                .on_change(move |_t, _w, cx| {
                    let _ = weak_s.update(cx, |_app, cx| cx.notify());
                })
        });
        let picker_search = cx.new(|cx| {
            let weak_p = weak.clone();
            let weak_submit = weak.clone();
            TextInput::new(cx, theme, "Modelle suchen …")
                .borderless(true)
                .font_size(em(12.5))
                .min_height(em(20.0))
                .on_change(move |_t, _w, cx| {
                    let _ = weak_p.update(cx, |_app, cx| cx.notify());
                })
                .on_submit(move |_t, _w, cx| {
                    let _ = weak_submit.update(cx, |app, cx| app.pick_first_matching_model(cx));
                })
        });
        let composer = cx.new(|cx| {
            let weak_c = weak.clone();
            let weak_change = weak.clone();
            TextInput::new(
                cx,
                theme,
                "Nachricht an Claude Code …   (/ für Befehle, @ für Dateien)",
            )
            .multiline(true)
            .borderless(true)
            .font_size(em(14.0))
            .min_height(em(42.0))
            .on_change(move |text, _win, cx| {
                let has_text = !text.trim().is_empty();
                let _ = weak_change.update(cx, |app, cx| {
                    if app.composer_has_text != has_text {
                        app.composer_has_text = has_text;
                        cx.notify();
                    }
                });
            })
            .on_submit(move |_text, _win, cx| {
                let _ = weak_c.update(cx, |app, cx| app.submit_composer(cx));
            })
        });
        let system_prompt_input =
            cx.new(|cx| TextInput::new(cx, theme, "Optionaler System-Prompt"));
        let extra_args_input = cx.new(|cx| TextInput::new(cx, theme, "z. B. --verbose"));
        let term_tx = spawn_terminal_worker(Arc::clone(&backend));
        let threed_prompt = cx.new(|cx| {
            let weak_3 = weak.clone();
            let weak_3_change = weak.clone();
            TextInput::new(cx, theme, "3D-Modell beschreiben oder anpassen …")
                .multiline(true)
                .borderless(true)
                .font_size(em(13.5))
                .min_height(em(36.0))
                .on_change(move |text, _win, cx| {
                    let has_text = !text.trim().is_empty();
                    let _ = weak_3_change.update(cx, |app, cx| {
                        if app.threed_prompt_has_text != has_text {
                            app.threed_prompt_has_text = has_text;
                            cx.notify();
                        }
                    });
                })
                .on_submit(move |_t, _w, cx| {
                    let _ = weak_3.update(cx, |app, cx| app.run_threed_prompt(cx));
                })
        });

        let remote_host_input = cx.new(|cx| TextInput::new(cx, theme, "192.168.1.42"));
        let remote_port_input = cx.new(|cx| {
            let mut input = TextInput::new(cx, theme, "3847");
            input.set_text("3847", cx);
            input
        });
        let remote_relay_url_input =
            cx.new(|cx| TextInput::new(cx, theme, "wss://relay.example.com"));
        let remote_relay_code_input = cx.new(|cx| TextInput::new(cx, theme, "ABCD-1234"));
        let remote_device_name_input = cx.new(|cx| {
            let mut input = TextInput::new(cx, theme, "Quorum Desktop");
            input.set_text("Quorum Desktop", cx);
            input
        });
        let remote_pair_code_input = cx.new(|cx| TextInput::new(cx, theme, "6-stelliger Code"));
        let remote_pair_password_input =
            cx.new(|cx| TextInput::new(cx, theme, "Host-Passwort").password(true));
        let remote_chat_input = cx.new(|cx| {
            let weak_r = weak.clone();
            TextInput::new(cx, theme, "Remote-Nachricht schreiben …").on_submit(
                move |_t, _w, cx| {
                    let _ = weak_r.update(cx, |app, cx| app.send_remote_chat_prompt(cx));
                },
            )
        });
        let host_port_input = cx.new(|cx| {
            let mut input = TextInput::new(cx, theme, "3847");
            input.set_text(host_port, cx);
            input
        });
        let host_relay_url_input = cx.new(|cx| {
            let mut input = TextInput::new(cx, theme, "wss://relay.example.com");
            input.set_text(host_relay_url, cx);
            input
        });
        let host_relay_code_input = cx.new(|cx| {
            let mut input = TextInput::new(cx, theme, "Relay-Code");
            input.set_text(host_relay_code, cx);
            input
        });
        let host_password_input = cx
            .new(|cx| TextInput::new(cx, theme, "Neues Host-Passwort (mind. 4 Z.)").password(true));

        let wf_input = cx.new(|cx| TextInput::new(cx, theme, "Eingabetext für Workflow-Start …"));
        let hf_query_input = cx.new(|cx| {
            let weak_hf = weak.clone();
            TextInput::new(cx, theme, "z. B. Qwen2.5-Coder GGUF").on_submit(move |_t, _w, cx| {
                let _ = weak_hf.update(cx, |app, cx| app.search_hf_models(cx));
            })
        });
        let tools_cmd_input = cx.new(|cx| TextInput::new(cx, theme, "z. B. --version"));
        let settings_cwd_input = cx.new(|cx| {
            let mut input = TextInput::new(cx, theme, "/pfad/zum/projekt");
            input.set_text(default_cwd, cx);
            input
        });
        let settings_shell_input = cx.new(|cx| {
            let mut input = TextInput::new(cx, theme, "/bin/bash oder /bin/zsh");
            input.set_text(default_shell, cx);
            input
        });
        let settings_search = cx.new(|cx| {
            let weak_ss = weak.clone();
            TextInput::new(cx, theme, "Suchen …")
                .borderless(true)
                .font_size(em(12.0))
                .min_height(em(20.0))
                .on_change(move |_t, _w, cx| {
                    let _ = weak_ss.update(cx, |_app, cx| cx.notify());
                })
        });

        let mut app = Self {
            store,
            backend,
            remote_client: RemoteClientController::new(),
            remote_tx,
            theme,
            lang,
            focus_handle: cx.focus_handle(),
            sidebar_open,
            sidebar_width,
            sidebar_resizing: false,
            sidebar_anim_until: None,
            dock_last_panel: None,
            dock_anim_until: None,
            terminal_anim_until: None,
            sidebar_search,
            sidebar_view_menu_open: false,
            tools_menu_open: false,
            panels_menu_open: false,
            hovered_chat_id: None,
            hovered_project_key: None,
            chat_scroll: ScrollHandle::new(),
            chat_visible_limit: HashMap::new(),
            last_sent_msg_id: None,
            route_transition_seq: 0,
            route_nav_dir: 0,
            composer,
            composer_has_text: false,
            attachments: Vec::new(),
            model_picker_open: false,
            picker_provider: initial_provider,
            picker_search,
            picker_show_hidden: false,
            chat_mode_popover_open: false,
            mode_popover_open: false,
            effort_popover_open: false,
            usage_popover_open: false,
            system_prompt_input,
            extra_args_input,
            terminal_height: 260.0,
            terminal_cols: 110,
            terminal_rows: 16,
            terminal_measured_size: Arc::new(Mutex::new((110, 16))),
            terminal_resizing: false,
            terminal_focus: cx.focus_handle(),
            terminal_scroll: ScrollHandle::new(),
            terminal_shell_menu_open: false,
            pending_terminal_focus: false,
            term_tx,
            popout_term_sinks: Arc::new(Mutex::new(HashMap::new())),
            threed: ThreeDState::new(),
            threed_prompt,
            threed_prompt_has_text: false,
            threed_open_menu_open: false,
            remote_ui: RemoteUiState::new(),
            remote_host_input,
            remote_port_input,
            remote_relay_url_input,
            remote_relay_code_input,
            remote_device_name_input,
            remote_pair_code_input,
            remote_pair_password_input,
            remote_chat_input,
            host_port_input,
            host_relay_url_input,
            host_relay_code_input,
            host_password_input,
            wf_input,
            wf_running_id: None,
            wf_events: Vec::new(),
            py_status: None,
            hf_query_input,
            hf_results: Vec::new(),
            local_models: Vec::new(),
            tools_provider: "claude".to_owned(),
            tools_cmd_input,
            tools_output: String::new(),
            settings_cwd_input,
            settings_shell_input,
            settings_search,
            usage_loading: false,
            usage_range: UsageRange::Month,
            usage_month: None,
            usage_table_open: false,
            usage_raw_open: HashSet::new(),
            usage_probes: Arc::new(Mutex::new(HashMap::new())),
            limits_last_tried: HashMap::new(),
            save_in_flight: Arc::new(AtomicBool::new(false)),
            remote_push_in_flight: Arc::new(AtomicBool::new(false)),
            last_remote_push_at: Instant::now(),
            toast_until: None,
            toast_seq: 0,
            cli_theme_override: None,
            cli_view_override: None,
            cli_scale_override: None,
        };

        app.apply_cli_overrides(cx);
        app.load_profile_async(cx);
        app.start_backend_listener(backend_rx, cx);
        app.start_remote_listener(remote_rx, cx);
        app.start_housekeeping_loop(cx);
        app.bootstrap_backend_queries(cx);
        app
    }

    fn load_profile_async(&self, cx: &mut Context<Self>) {
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { backend.load_profile() })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(data) => app.hydrate_loaded_profile(data, cx),
                Err(err) => {
                    eprintln!("Quorum GPUI load_profile error: {err}");
                    app.store.profile_read_only = true;
                    app.set_toast(format!("Profil nur lesend (Ladefehler): {err}"), cx);
                }
            });
        })
        .detach();
    }

    fn hydrate_loaded_profile(&mut self, mut persisted: PersistedData, cx: &mut Context<Self>) {
        if persisted.settings.default_cwd.is_empty()
            && let Some(home) = env::var_os("HOME")
        {
            persisted.settings.default_cwd = home.to_string_lossy().into_owned();
        }
        let theme_choice = self
            .cli_theme_override
            .clone()
            .unwrap_or_else(|| persisted.settings.theme.clone());
        let mode = if theme_choice.eq_ignore_ascii_case("light") {
            ThemeMode::Light
        } else {
            ThemeMode::Dark
        };
        self.theme = Theme::build(mode, &persisted.settings.accent);
        self.lang = Lang::from_code(&persisted.settings.language);
        self.sidebar_width = persisted
            .settings
            .sidebar_width
            .unwrap_or(272.0)
            .clamp(220.0, 520.0);
        self.sidebar_open = persisted.settings.sidebar_pinned;
        self.picker_provider = persisted.settings.default_provider.clone();

        let default_cwd = persisted.settings.default_cwd.clone();
        let default_shell = persisted
            .settings
            .terminal
            .shell
            .clone()
            .unwrap_or_default();
        let host_port = persisted.settings.remote.port.unwrap_or(3847).to_string();
        let host_relay_url = persisted
            .settings
            .remote
            .relay_url
            .clone()
            .unwrap_or_default();
        let host_relay_code = persisted
            .settings
            .remote
            .relay_code
            .clone()
            .unwrap_or_default();
        let first_id = persisted.sessions.first().map(|s| s.id.clone());

        self.store.data = persisted;
        self.store.sessions_rev = self.store.sessions_rev.wrapping_add(1);
        self.store
            .open_tabs
            .retain(|id| self.store.data.sessions.iter().any(|s| &s.id == id));
        if let Some(active) = self.store.active_session_id.as_deref()
            && !self.store.data.sessions.iter().any(|s| s.id == active)
        {
            self.store.active_session_id = None;
        }
        if self.store.active_session_id.is_none()
            && let Some(fid) = first_id
        {
            self.store.active_session_id = Some(fid.clone());
            self.store.open_tabs = vec![fid];
        }
        self.store.updater.channel = self.store.data.settings.update_channel.clone();

        self.settings_cwd_input
            .update(cx, |i, cx| i.set_text(default_cwd, cx));
        self.settings_shell_input
            .update(cx, |i, cx| i.set_text(default_shell, cx));
        self.host_port_input
            .update(cx, |i, cx| i.set_text(host_port, cx));
        self.host_relay_url_input
            .update(cx, |i, cx| i.set_text(host_relay_url, cx));
        self.host_relay_code_input
            .update(cx, |i, cx| i.set_text(host_relay_code, cx));
        self.sync_option_inputs_from_active(cx);
        self.propagate_theme_to_inputs(cx);

        if let Some(view) = self.cli_view_override.clone() {
            self.apply_initial_view(&view, cx);
        }
        cx.notify();
    }

    fn apply_cli_overrides(&mut self, cx: &mut Context<Self>) {
        let args: Vec<String> = env::args().collect();
        let mut iter = args.iter().skip(1);
        while let Some(arg) = iter.next() {
            match arg.as_str() {
                "--theme" => {
                    if let Some(val) = iter.next() {
                        self.cli_theme_override = Some(val.clone());
                        self.set_theme_mode(val, cx);
                    }
                }
                "--view" => {
                    if let Some(val) = iter.next() {
                        self.cli_view_override = Some(val.clone());
                        self.apply_initial_view(val, cx);
                    }
                }
                "--text-scale" => {
                    if let Some(val) = iter.next()
                        && let Ok(parsed) = val.parse::<f32>()
                    {
                        self.cli_scale_override = Some(parsed);
                    }
                }
                _ => {}
            }
        }
    }

    fn apply_initial_view(&mut self, spec: &str, cx: &mut Context<Self>) {
        match spec {
            "empty" => self.new_chat(None, None, cx),
            "panels" => {
                self.panels_menu_open = true;
                cx.notify();
            }
            "3d" => self.navigate(Route::ThreeD, cx),
            "3d:viewport" => {
                self.threed.show_demo_viewport = true;
                self.navigate(Route::ThreeD, cx);
            }
            "remote" => self.navigate(Route::Remote, cx),
            "remote:host" => {
                self.remote_ui.sub_tab = RemoteSubTab::Host;
                self.navigate(Route::Remote, cx);
            }
            "workflows" => self.navigate(Route::Workflows, cx),
            "models" => self.navigate(Route::Models, cx),
            "tools" => self.navigate(Route::Tools, cx),
            "picker" => self.open_model_picker_state(cx),
            "mode" => {
                self.close_composer_popovers(cx);
                self.mode_popover_open = true;
                cx.notify();
            }
            "effort" => {
                self.close_composer_popovers(cx);
                self.effort_popover_open = true;
                cx.notify();
            }
            "chatmode" => {
                self.close_composer_popovers(cx);
                self.chat_mode_popover_open = true;
                cx.notify();
            }
            "settings:general" => self.open_settings(SettingsTab::General, cx),
            "settings:providers" => self.open_settings(SettingsTab::Providers, cx),
            "settings:terminal" => self.open_settings(SettingsTab::Terminal, cx),
            "settings:remote" => self.open_settings(SettingsTab::Remote, cx),
            "settings:usage" => self.open_settings(SettingsTab::Usage, cx),
            "settings:updates" => self.open_settings(SettingsTab::Updates, cx),
            "usage-pop" => {
                self.clear_composer_popover_flags();
                self.usage_popover_open = true;
                cx.notify();
            }
            "dock:changes" => {
                if self.store.active_dock != Some(DockPanel::Changes) {
                    self.toggle_dock(DockPanel::Changes, cx);
                }
            }
            "terminal" => {
                let is_open = self
                    .store
                    .active_session_id
                    .as_ref()
                    .and_then(|id| self.store.terminal_by_chat.get(id))
                    .is_some_and(|t| t.open);
                if !is_open {
                    self.toggle_terminal_state(cx);
                    self.pending_terminal_focus = true;
                }
            }
            _ => {}
        }
    }

    fn start_backend_listener(&self, rx: EventReceiver<BackendEvent>, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            while let Some(batch) = rx.recv_batch().await {
                let alive = this
                    .update(cx, |app, cx| {
                        for ev in batch {
                            app.handle_backend_event(ev, cx);
                        }
                        cx.notify();
                    })
                    .is_ok();
                if !alive {
                    break;
                }
            }
        })
        .detach();
    }

    fn start_remote_listener(&self, rx: EventReceiver<RemoteClientEvent>, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            while let Some(batch) = rx.recv_batch().await {
                let alive = this
                    .update(cx, |app, cx| {
                        for ev in batch {
                            app.handle_remote_client_event(ev);
                        }
                        cx.notify();
                    })
                    .is_ok();
                if !alive {
                    break;
                }
            }
        })
        .detach();
    }

    fn start_housekeeping_loop(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                let next_delay = this
                    .update(cx, |app, cx| app.housekeeping_tick(cx))
                    .unwrap_or(Duration::ZERO);
                if next_delay.is_zero() {
                    break;
                }
                cx.background_executor().timer(next_delay).await;
            }
        })
        .detach();
    }

    fn housekeeping_tick(&mut self, cx: &mut Context<Self>) -> Duration {
        let mut dirty = false;

        let rotating_3d = self.threed.auto_rotate && self.store.route == Route::ThreeD;
        if rotating_3d {
            self.threed.yaw += 0.015;
            dirty = true;
        }

        if let Some(until) = self.toast_until
            && Instant::now() >= until
        {
            self.toast_until = None;
            self.store.toast = None;
            dirty = true;
        }

        // Wait until drags/runs settle and debounce 1.5s from the last mutation so background
        // SQLite writes never fight each other or interrupt gestures.
        if self.store.dirty_profile && self.store.dirty_since.is_none() {
            self.store.dirty_since = Some(Instant::now());
        }
        let save_due = self
            .store
            .dirty_since
            .is_some_and(|t| t.elapsed() >= Duration::from_millis(1500));
        if self.store.dirty_profile
            && save_due
            && !self.store.profile_read_only
            && self.store.runs.is_empty()
            && !self.sidebar_resizing
            && self
                .save_in_flight
                .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                .is_ok()
        {
            self.store.dirty_profile = false;
            self.store.dirty_since = None;
            let snapshot = self.store.data.clone();
            let backend = Arc::clone(&self.backend);
            let in_flight = Arc::clone(&self.save_in_flight);
            thread::spawn(move || {
                let _ = backend.save_profile(&snapshot);
                in_flight.store(false, Ordering::SeqCst);
            });
        }

        let has_remote_clients =
            self.store.remote_host.listening && !self.store.remote_host.clients.is_empty();
        if has_remote_clients
            && self.last_remote_push_at.elapsed() >= Duration::from_millis(900)
            && self
                .remote_push_in_flight
                .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                .is_ok()
        {
            self.last_remote_push_at = Instant::now();
            let inputs = self.store.remote_snapshot_inputs();
            let backend = Arc::clone(&self.backend);
            let in_flight = Arc::clone(&self.remote_push_in_flight);
            thread::spawn(move || {
                let snap = inputs.into_json();
                let _ = backend.call("remote:push-state", &[snap]);
                in_flight.store(false, Ordering::SeqCst);
            });
        }

        if self
            .store
            .data
            .settings
            .show_usage_in_composer
            .unwrap_or(true)
            && self.store.route == Route::Chat
            && let Some(prov) = self.store.active_session().map(|s| s.provider.clone())
        {
            self.refresh_limits_if_stale(&prov, cx);
        }

        if dirty {
            cx.notify();
        }

        if rotating_3d {
            return Duration::from_millis(16);
        }
        if has_remote_clients || self.store.dirty_profile || self.toast_until.is_some() {
            return Duration::from_millis(250);
        }
        Duration::from_millis(750)
    }

    fn bootstrap_backend_queries(&mut self, cx: &mut Context<Self>) {
        if let Some(err) = self.backend.service_error().map(ToOwned::to_owned) {
            self.set_toast(err, cx);
            return;
        }
        let backend = Arc::clone(&self.backend);
        thread::spawn(move || {
            let _ = backend.call("chat:attach", &[json!({})]);
        });
        self.detect_providers(cx);
        self.refresh_terminal_shells(cx);
        self.refresh_usage(cx);
        self.refresh_remote_host(cx);
        self.refresh_threed_projects(cx);
        self.refresh_workflows(cx);
    }

    fn handle_backend_event(&mut self, ev: BackendEvent, cx: &mut Context<Self>) {
        match ev.channel.as_str() {
            "hub:batch" => {
                if let Some(arr) = ev.payload.as_array() {
                    for item in arr {
                        if let Some(run_id) = item["runId"].as_str()
                            && let Some(done_sid) =
                                self.store.apply_run_event(run_id, &item["event"])
                        {
                            self.drain_next_queued(&done_sid, cx);
                        }
                    }
                } else if let Some(events) = ev.payload["events"].as_array() {
                    let top_run = ev.payload["runId"].as_str();
                    for item in events {
                        let run_id = item["runId"].as_str().or(top_run).unwrap_or_default();
                        let inner = if item.get("event").is_some() {
                            &item["event"]
                        } else {
                            item
                        };
                        if !run_id.is_empty()
                            && let Some(done_sid) = self.store.apply_run_event(run_id, inner)
                        {
                            self.drain_next_queued(&done_sid, cx);
                        }
                    }
                }
            }
            "chat:event" => {
                let Some(run_id) = ev.payload["runId"].as_str() else {
                    return;
                };
                if let Some(done_sid) = self.store.apply_run_event(run_id, &ev.payload["event"]) {
                    self.drain_next_queued(&done_sid, cx);
                }
            }
            "remote:status" => {
                if let Ok(st) = serde_json::from_value::<RemoteHostStatus>(ev.payload) {
                    self.store.remote_host = st;
                }
            }
            "remote:command" => {
                self.handle_incoming_remote_command(&ev.payload, cx);
            }
            "term:data" => {
                let tid = ev.payload["id"].as_str().unwrap_or_default();
                let data = ev.payload["data"].as_str().unwrap_or_default();
                if let Ok(probes) = self.usage_probes.lock()
                    && let Some(buf) = probes.get(tid)
                {
                    let mut replies = Vec::new();
                    if let Ok(mut guard) = buf.lock() {
                        guard.push_str(data);
                        replies = guard.take_replies();
                    }
                    for reply in replies {
                        let _ = self.term_tx.send(TermOp::Write {
                            id: tid.to_owned(),
                            data: reply,
                        });
                    }
                    return;
                }
                if let Ok(sinks) = self.popout_term_sinks.lock()
                    && let Some(tx) = sinks.get(tid)
                {
                    tx.send(PopoutTermEvent::Data {
                        id: tid.to_owned(),
                        data: data.to_owned(),
                    });
                    return;
                }
                let mut touched_active = false;
                let mut replies: Vec<(String, String)> = Vec::new();
                for (sid, term) in self.store.terminal_by_chat.iter_mut() {
                    if let Some(tab) = term.tabs.iter_mut().find(|t| t.id == tid) {
                        tab.buffer.push_str(data);
                        for reply in tab.buffer.take_replies() {
                            replies.push((tab.id.clone(), reply));
                        }
                        if self.store.active_session_id.as_deref() == Some(sid.as_str())
                            && term.active_tab_id.as_deref() == Some(tid)
                        {
                            touched_active = true;
                        }
                    }
                }
                for (id, reply) in replies {
                    let _ = self.term_tx.send(TermOp::Write { id, data: reply });
                }
                if touched_active {
                    self.terminal_scroll.scroll_to_bottom();
                }
            }
            "term:exit" => {
                let tid = ev.payload["id"].as_str().unwrap_or_default();
                if let Ok(probes) = self.usage_probes.lock()
                    && probes.contains_key(tid)
                {
                    return;
                }
                let code = ev.payload["code"].as_i64().map(|c| c as i32);
                if let Ok(sinks) = self.popout_term_sinks.lock()
                    && let Some(tx) = sinks.get(tid)
                {
                    tx.send(PopoutTermEvent::Exit {
                        id: tid.to_owned(),
                        code,
                    });
                    return;
                }
                let clean_exit = code.is_none() || code == Some(0);
                for term in self.store.terminal_by_chat.values_mut() {
                    let Some(pos) = term.tabs.iter().position(|t| t.id == tid) else {
                        continue;
                    };
                    if clean_exit {
                        term.tabs.remove(pos);
                        if term.tabs.is_empty() {
                            term.open = false;
                            term.active_tab_id = None;
                            self.terminal_anim_until =
                                Some(Instant::now() + Duration::from_millis(380));
                        } else if term.active_tab_id.as_deref() == Some(tid) {
                            let next = pos.saturating_sub(1).min(term.tabs.len() - 1);
                            term.active_tab_id = term.tabs.get(next).map(|t| t.id.clone());
                        }
                    } else if let Some(tab) = term.tabs.get_mut(pos) {
                        tab.exited = true;
                        tab.exit_code = code;
                        tab.buffer
                            .push_str("\r\n\x1b[2m[Prozess beendet]\x1b[0m\r\n");
                    }
                }
            }
            "3d:event" => {
                if let Some(text) = ev.payload["event"]["text"]
                    .as_str()
                    .or_else(|| ev.payload["event"]["delta"].as_str())
                {
                    self.threed.log.push(text.to_owned());
                }
                if ev.payload["event"]["type"].as_str() == Some("done") {
                    self.threed.running = false;
                    if let Some(id) = self.store.active_threed_id.clone() {
                        self.load_threed_project(&id, cx);
                    }
                }
            }
            "wf:event" => {
                let summary = ev.payload.to_string();
                self.wf_events.push(summary);
                if ev.payload["type"].as_str() == Some("done") {
                    self.wf_running_id = None;
                }
            }
            "update:status" => {
                if let Some(s) = ev.payload["status"].as_str() {
                    self.store.updater.status = s.to_owned();
                    if s != "error" {
                        self.store.updater.error = None;
                    }
                    if matches!(s, "up-to-date" | "available" | "ready") {
                        self.store.updater.last_checked_at = Some(now_ms());
                    }
                }
                if let Some(v) = ev.payload["latestVersion"].as_str() {
                    self.store.updater.latest_version = Some(v.to_owned());
                }
                if let Some(p) = ev.payload["progress"]["percent"]
                    .as_f64()
                    .or_else(|| ev.payload["percent"].as_f64())
                {
                    self.store.updater.progress = Some(p as f32);
                }
                if let Some(notes) = ev.payload["notes"].as_str() {
                    self.store.updater.notes = Some(notes.to_owned());
                }
                if let Some(err) = ev.payload["error"].as_str() {
                    self.store.updater.error = Some(err.to_owned());
                }
            }
            "updater:progress" => {
                if let Some(p) = ev.payload["percent"].as_f64() {
                    self.store.updater.status = "downloading".to_owned();
                    self.store.updater.progress = Some(p as f32);
                }
            }
            _ => {}
        }
    }

    pub fn set_toast(&mut self, message: impl Into<String>, cx: &mut Context<Self>) {
        self.store.toast = Some(message.into());
        self.toast_until = Some(Instant::now() + Duration::from_secs(4));
        self.toast_seq = self.toast_seq.wrapping_add(1);
        cx.notify();
    }

    pub fn navigate(&mut self, route: Route, cx: &mut Context<Self>) {
        if self.store.route != route {
            self.route_nav_dir = route_direction(self.store.route, route);
            self.route_transition_seq = self.route_transition_seq.wrapping_add(1);
        }
        self.clear_composer_popover_flags();
        self.store.route = route;
        match route {
            Route::ThreeD => self.refresh_threed_projects(cx),
            Route::Remote => self.refresh_remote_host(cx),
            Route::Workflows => self.refresh_workflows(cx),
            Route::Models => self.refresh_local_models(cx),
            _ => {}
        }
        cx.notify();
    }

    pub fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        self.sidebar_open = !self.sidebar_open;
        self.sidebar_anim_until = Some(Instant::now() + Duration::from_millis(380));
        self.store.data.settings.sidebar_pinned = self.sidebar_open;
        self.store.mark_dirty();
        cx.notify();
    }

    pub fn toggle_group_collapse(&mut self, key: &str, cx: &mut Context<Self>) {
        if !self.store.collapsed_groups.remove(key) {
            self.store.collapsed_groups.insert(key.to_owned());
        }
        cx.notify();
    }

    fn sync_option_inputs_from_active(&mut self, cx: &mut Context<Self>) {
        let (sp, ea, prov_name) = self
            .store
            .active_session()
            .map(|s| {
                (
                    s.options.system_prompt.clone().unwrap_or_default(),
                    s.options.extra_args.clone().unwrap_or_default(),
                    crate::state::catalog::provider_meta(&s.provider).name,
                )
            })
            .unwrap_or_else(|| (String::new(), String::new(), "Claude Code"));
        self.system_prompt_input
            .update(cx, |i, cx| i.set_text(sp, cx));
        self.extra_args_input.update(cx, |i, cx| i.set_text(ea, cx));
        let placeholder = format!("Nachricht an {prov_name} …   (/ für Befehle, @ für Dateien)");
        self.composer.update(cx, |i, cx| {
            i.set_placeholder(placeholder);
            cx.notify();
        });
    }

    fn propagate_theme_to_inputs(&self, cx: &mut Context<Self>) {
        let theme = self.theme;
        let all = [
            &self.sidebar_search,
            &self.composer,
            &self.picker_search,
            &self.system_prompt_input,
            &self.extra_args_input,
            &self.threed_prompt,
            &self.remote_host_input,
            &self.remote_port_input,
            &self.remote_relay_url_input,
            &self.remote_relay_code_input,
            &self.remote_device_name_input,
            &self.remote_pair_code_input,
            &self.remote_pair_password_input,
            &self.remote_chat_input,
            &self.host_port_input,
            &self.host_relay_url_input,
            &self.host_relay_code_input,
            &self.host_password_input,
            &self.wf_input,
            &self.hf_query_input,
            &self.tools_cmd_input,
            &self.settings_cwd_input,
            &self.settings_shell_input,
            &self.settings_search,
        ];
        for entity in all {
            entity.update(cx, |input, cx| {
                input.set_theme(theme);
                cx.notify();
            });
        }
    }

    fn handle_global_keys(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mods = event.keystroke.modifiers;
        let primary = mods.control || mods.platform;
        match event.keystroke.key.as_str() {
            "escape" => {
                self.clear_composer_popover_flags();
                self.panels_menu_open = false;
                self.sidebar_view_menu_open = false;
                self.tools_menu_open = false;
                self.threed_open_menu_open = false;
                self.store.options_open = false;
                self.store.settings_tab = None;
                self.store.import_modal_open = false;
                cx.notify();
            }
            "n" if primary => self.new_chat(None, None, cx),
            "b" if primary => self.toggle_sidebar(cx),
            "`" if primary => self.toggle_terminal(window, cx),
            "," if primary => self.open_settings(SettingsTab::General, cx),
            _ => {}
        }
    }
}

impl Focusable for QuorumApp {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for QuorumApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let effective_scale = self
            .cli_scale_override
            .unwrap_or_else(|| cx.text_scale_factor());
        let target_rem = rem_size_for_scale(effective_scale);
        if window.rem_size() != target_rem {
            window.set_rem_size(target_rem);
        }
        if self.pending_terminal_focus {
            self.pending_terminal_focus = false;
            window.focus(&self.terminal_focus, cx);
        }

        let theme = self.theme;
        let any_composer_popover = match self.store.route {
            Route::Chat if self.store.active_session().is_some() => {
                self.model_picker_open
                    || self.chat_mode_popover_open
                    || self.mode_popover_open
                    || self.effort_popover_open
                    || self.usage_popover_open
                    || self.terminal_shell_menu_open
            }
            Route::ThreeD if self.threed.active.is_some() || self.threed.show_demo_viewport => {
                self.model_picker_open
            }
            _ => false,
        };

        let main_view = match self.store.route {
            Route::Chat => render_chat_view(self, cx),
            Route::ThreeD => render_threed_view(self, cx),
            Route::Remote => render_remote_view(self, cx),
            Route::Workflows => render_workflows_view(self, cx),
            Route::Models => render_models_view(self, cx),
            Route::Tools => render_tools_view(self, cx),
        };

        let content = div()
            .relative()
            .size_full()
            .text_color(theme.text)
            .font_family(".SystemUIFont")
            .when(self.sidebar_resizing, |d| d.cursor_col_resize())
            .when(self.terminal_resizing, |d| d.cursor_row_resize())
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_global_keys))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _ev: &MouseUpEvent, _win, cx| {
                    if this.sidebar_resizing || this.terminal_resizing {
                        this.sidebar_resizing = false;
                        this.terminal_resizing = false;
                        cx.notify();
                    }
                    this.threed.drag = None;
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _ev: &MouseUpEvent, _win, cx| {
                    if this.sidebar_resizing || this.terminal_resizing {
                        this.sidebar_resizing = false;
                        this.terminal_resizing = false;
                        cx.notify();
                    }
                    this.threed.drag = None;
                }),
            )
            .flex()
            .flex_col()
            .child(topbar::render_topbar(self, window, cx))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .px(em(8.0))
                    .pb(em(6.0))
                    .flex()
                    .on_drag_move(cx.listener(
                        |this, ev: &DragMoveEvent<sidebar::SidebarResizeDrag>, window, cx| {
                            cx.set_active_drag_cursor_style(CursorStyle::ResizeLeftRight, window);
                            let scale = this
                                .cli_scale_override
                                .unwrap_or_else(|| cx.text_scale_factor())
                                .clamp(0.75, 3.0);
                            let rel_x: f32 = (ev.event.position.x - ev.bounds.origin.x).into();
                            let body_w: f32 = ev.bounds.size.width.into();
                            let max_w = ((body_w / scale) * 0.5).clamp(260.0, 520.0);
                            // Subtract outer body padding (8) + half handle width (4) to track handle center.
                            this.sidebar_width = ((rel_x / scale) - 12.0).clamp(220.0, max_w);
                            this.sidebar_resizing = true;
                            this.store.data.settings.sidebar_width = Some(this.sidebar_width);
                            this.store.mark_dirty();
                            cx.notify();
                        },
                    ))
                    .child(sidebar::render_sidebar(self, cx))
                    .child(
                        island(&theme)
                            .relative()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .flex()
                            .flex_col()
                            .overflow_hidden()
                            .on_drag_move(cx.listener(
                                |this,
                                 ev: &DragMoveEvent<shell_terminal::TerminalResizeDrag>,
                                 window,
                                 cx| {
                                    cx.set_active_drag_cursor_style(
                                        CursorStyle::ResizeUpDown,
                                        window,
                                    );
                                    let scale = this
                                        .cli_scale_override
                                        .unwrap_or_else(|| cx.text_scale_factor())
                                        .clamp(0.75, 3.0);
                                    let bottom: f32 =
                                        (ev.bounds.origin.y + ev.bounds.size.height).into();
                                    let body_h: f32 = ev.bounds.size.height.into();
                                    let mouse_y: f32 = ev.event.position.y.into();
                                    let max_h = ((body_h / scale) * 0.65).clamp(220.0, 560.0);
                                    this.terminal_height =
                                        ((bottom - mouse_y) / scale).clamp(150.0, max_h);
                                    this.terminal_resizing = true;
                                    cx.notify();
                                },
                            ))
                            .child(tabs::render_chat_tabs(self, cx))
                            .child(div().flex_1().min_h_0().w_full().overflow_hidden().child(
                                route_enter(
                                    ("route-view", self.route_transition_seq),
                                    self.route_nav_dir,
                                    div().size_full().child(main_view),
                                ),
                            ))
                            .child(shell_terminal::render_terminal_drawer(self, window, cx))
                            .child(tabs::render_process_bar(self, cx)),
                    )
                    .child(dock::render_dock(self, cx)),
            )
            .child(topbar::render_panels_popover(self, cx))
            .child(sidebar::render_sidebar_overlays(self, cx))
            .child(render_pair_banner(self, cx))
            .when(any_composer_popover, |d| {
                d.child(
                    div()
                        .id("composer-popover-dismiss")
                        .absolute()
                        .inset_0()
                        .occlude()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _ev, _win, cx| {
                                this.close_composer_popovers(cx);
                            }),
                        ),
                )
            })
            .child(render_import_modal(self, cx))
            .child(render_settings_modal(self, cx))
            .when_some(self.store.toast.clone(), |d, msg| {
                d.child(
                    div()
                        .absolute()
                        .bottom(em(16.0))
                        .right(em(18.0))
                        .child(pop_in(
                            ("toast-banner", self.toast_seq),
                            island_float(&theme)
                                .px(em(14.0))
                                .py(em(9.0))
                                .text_size(em(12.5))
                                .text_color(theme.text)
                                .child(SharedString::from(msg)),
                        )),
                )
            });

        frame::wrap_window_frame(&theme, window, content.into_any_element())
    }
}

fn route_direction(from: Route, to: Route) -> i8 {
    let slot = |r: Route| -> Option<i8> {
        match r {
            Route::Chat => Some(0),
            Route::ThreeD => Some(1),
            Route::Remote => Some(2),
            _ => None,
        }
    };
    match (slot(from), slot(to)) {
        (Some(a), Some(b)) if b > a => 1,
        (Some(a), Some(b)) if b < a => -1,
        _ => 0,
    }
}
