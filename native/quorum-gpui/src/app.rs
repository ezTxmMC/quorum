use crate::i18n::Lang;
use crate::shell::{dock, frame, sidebar, tabs, terminal, topbar};
use crate::state::{
    backend::{Backend, BackendEvent},
    catalog::{
        all_models_for_provider, apply_mode_patch, canonical_model, ordered_providers,
        select_model_options,
    },
    models::{
        ChatSession, FsEntry, ImportEntry, ProviderStatus, QueuedMessage, RemoteHostStatus,
        SharedSession, ShellInfo, ThreeDProjectInfo, UsageReport, WorkflowDef, WorkflowNode,
    },
    queue::{EventReceiver, EventSender, event_channel},
    remote_client::{
        RemoteClientController, RemoteClientEvent, RemoteClientMode, RemoteClientStatus,
        RemoteConnectRequest, SavedRemoteHost,
    },
    store::{AppStore, DockPanel, Route, SettingsTab, TerminalTab, now_ms},
    usage::{UsageRange, merge_known_meters, run_cli_usage_probe_blocking},
};
use crate::theme::{Theme, ThemeMode, em, rem_size_for_scale};
use crate::ui::{
    ansi::AnsiTerminalBuffer,
    motion::{pop_in, route_enter},
    picker::{
        ModelPickerCallbacks, ModelPickerFilter, ModelPickerProps, first_matching_model,
        render_model_picker_popover,
    },
    primitives::{island, island_float},
    text_input::TextInput,
};
use crate::views::{
    chat::{render_chat_view, render_import_modal},
    models::render_models_view,
    remote::{
        RemoteAuthMode, RemoteConnMode, RemoteUiState, render_pair_banner, render_remote_view,
    },
    settings::render_settings_modal,
    threed::{ThreeDDetail, ThreeDState, render_threed_view},
    tools::render_tools_view,
    workflows::render_workflows_view,
};
use gpui::{
    AnyElement, Bounds, ClipboardItem, Context, CursorStyle, DragMoveEvent, Entity, FocusHandle,
    Focusable, KeyDownEvent, MouseButton, MouseUpEvent, PathPromptOptions, ScrollHandle,
    SharedString, TitlebarOptions, Window, WindowBounds, WindowDecorations, WindowOptions, div,
    prelude::*, px, size,
};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
use uuid::Uuid;

pub enum TermOp {
    Write {
        id: String,
        data: String,
    },
    Resize {
        id: String,
        cols: usize,
        rows: usize,
    },
    Kill {
        id: String,
    },
}

pub enum PopoutTermEvent {
    Data { id: String, data: String },
    Exit { id: String, code: Option<i32> },
}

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
        let persisted = crate::state::models::PersistedData::default();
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

    fn hydrate_loaded_profile(
        &mut self,
        mut persisted: crate::state::models::PersistedData,
        cx: &mut Context<Self>,
    ) {
        if persisted.settings.default_cwd.is_empty()
            && let Some(home) = std::env::var_os("HOME")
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
        let args: Vec<String> = std::env::args().collect();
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
                self.remote_ui.sub_tab = crate::views::remote::RemoteSubTab::Host;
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
            std::thread::spawn(move || {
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
            std::thread::spawn(move || {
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
        std::thread::spawn(move || {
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

    fn handle_remote_client_event(&mut self, ev: RemoteClientEvent) {
        match ev {
            RemoteClientEvent::Status(status) => {
                if matches!(status, RemoteClientStatus::Disconnected) {
                    self.remote_ui.client_state = None;
                }
                self.remote_ui.client_status = status;
            }
            RemoteClientEvent::State(state) => {
                if self.remote_ui.client_session_id.is_none()
                    && let Some(first) = state["sessions"][0]["id"].as_str()
                {
                    self.remote_ui.client_session_id = Some(first.to_owned());
                    self.remote_client.send_select_session(first);
                }
                self.remote_ui.client_state = Some(state);
            }
            RemoteClientEvent::ProfileUpdated(profile) => {
                self.remote_client.upsert_saved_host(profile);
            }
        }
    }

    fn handle_incoming_remote_command(&mut self, payload: &Value, cx: &mut Context<Self>) {
        let cmd = &payload["command"];
        match cmd["kind"].as_str().unwrap_or_default() {
            "new_session" => {
                let cwd = cmd["cwd"].as_str().map(ToOwned::to_owned);
                let provider = cmd["provider"].as_str().map(ToOwned::to_owned);
                self.new_chat(cwd, provider, cx);
            }
            "send" => {
                let sid = cmd["sessionId"].as_str().unwrap_or_default();
                let text = cmd["text"].as_str().unwrap_or_default().to_owned();
                if !sid.is_empty() && !text.trim().is_empty() {
                    self.send_to_session(sid, text, cx);
                }
            }
            "stop" => {
                if let Some(sid) = cmd["sessionId"].as_str()
                    && let Some(rid) = self.store.active_run_id(sid)
                {
                    self.stop_run(&rid, cx);
                }
            }
            "pin" => {
                if let Some(sid) = cmd["sessionId"].as_str() {
                    self.store.toggle_pin(sid);
                }
            }
            "delete" => {
                if let Some(sid) = cmd["sessionId"].as_str() {
                    self.delete_chat(sid, cx);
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

    pub fn new_chat(
        &mut self,
        cwd: Option<String>,
        provider: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.clear_composer_popover_flags();
        self.store.create_session(cwd, provider);
        self.sync_option_inputs_from_active(cx);
        cx.notify();
    }

    pub fn select_chat(&mut self, id: &str, open_tab: bool, cx: &mut Context<Self>) {
        self.clear_composer_popover_flags();
        self.store.select_session(id, open_tab);
        self.sync_option_inputs_from_active(cx);
        if let Some(panel) = self.store.active_dock {
            self.refresh_dock(panel, cx);
        }
        cx.notify();
    }

    pub fn delete_chat(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(run_id) = self.store.active_run_id(id) {
            self.stop_run(&run_id, cx);
        }
        self.store.delete_session(id);
        cx.notify();
    }

    pub fn pick_and_create_project_chat(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Projektordner wählen".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(dir) = paths
                .into_iter()
                .next()
                .and_then(|p| p.to_str().map(ToOwned::to_owned))
            else {
                return;
            };
            let _ = this.update(cx, |app, cx| {
                if !app.store.data.recent_projects.contains(&dir) {
                    app.store.data.recent_projects.insert(0, dir.clone());
                }
                app.new_chat(Some(dir), None, cx);
            });
        })
        .detach();
    }

    pub fn pick_cwd_for_active_chat(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Arbeitsordner für diesen Chat wählen".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(dir) = paths
                .into_iter()
                .next()
                .and_then(|p| p.to_str().map(ToOwned::to_owned))
            else {
                return;
            };
            let _ = this.update(cx, |app, cx| {
                if let Some(s) = app.store.active_session_mut() {
                    s.cwd = dir.clone();
                    s.updated_at = now_ms();
                    app.store.mark_sessions_dirty();
                }
                if !app.store.data.recent_projects.contains(&dir) {
                    app.store.data.recent_projects.insert(0, dir);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn pick_default_cwd(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Standard-Projektordner wählen".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(dir) = paths
                .into_iter()
                .next()
                .and_then(|p| p.to_str().map(ToOwned::to_owned))
            else {
                return;
            };
            let _ = this.update(cx, |app, cx| {
                app.store.data.settings.default_cwd = dir.clone();
                app.settings_cwd_input
                    .update(cx, |i, cx| i.set_text(dir, cx));
                app.store.dirty_profile = true;
                cx.notify();
            });
        })
        .detach();
    }

    pub fn pick_attachments(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Dateien oder Bilder anhängen".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let files: Vec<String> = paths
                .into_iter()
                .filter_map(|p| p.to_str().map(ToOwned::to_owned))
                .collect();
            if files.is_empty() {
                return;
            }
            let _ = this.update(cx, |app, cx| {
                app.attachments.extend(files);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn clear_composer_popover_flags(&mut self) {
        self.model_picker_open = false;
        self.chat_mode_popover_open = false;
        self.mode_popover_open = false;
        self.effort_popover_open = false;
        self.usage_popover_open = false;
        self.terminal_shell_menu_open = false;
    }

    pub fn close_composer_popovers(&mut self, cx: &mut Context<Self>) {
        if !self.model_picker_open
            && !self.chat_mode_popover_open
            && !self.mode_popover_open
            && !self.effort_popover_open
            && !self.usage_popover_open
            && !self.terminal_shell_menu_open
        {
            return;
        }
        self.clear_composer_popover_flags();
        cx.notify();
    }

    fn open_model_picker_state(&mut self, cx: &mut Context<Self>) {
        if let Some(s) = self.store.active_session() {
            self.picker_provider = s.provider.clone();
        } else {
            self.picker_provider = self.store.data.settings.default_provider.clone();
        }
        self.picker_search.update(cx, |input, cx| input.clear(cx));
        self.clear_composer_popover_flags();
        self.model_picker_open = true;
        cx.notify();
    }

    pub fn open_model_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.model_picker_open {
            self.close_composer_popovers(cx);
            return;
        }
        self.open_model_picker_state(cx);
        let focus = self.picker_search.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
    }

    pub fn pick_model(&mut self, provider: String, model_id: String, cx: &mut Context<Self>) {
        let canonical = canonical_model(&provider, &model_id);
        let custom = self
            .store
            .data
            .settings
            .custom_models
            .get(&provider)
            .map(Vec::as_slice);
        let info = all_models_for_provider(&provider, &self.store.statuses, custom)
            .into_iter()
            .find(|m| m.id == canonical);
        let defaults = self.store.data.settings.provider_defaults.clone();
        if let Some(session) = self.store.active_session_mut() {
            let next_options = select_model_options(
                &session.provider,
                &session.options,
                &provider,
                &model_id,
                info.as_ref(),
                &defaults,
            );
            session.provider = provider;
            session.options = next_options;
            session.updated_at = now_ms();
            self.store.mark_sessions_dirty();
        }
        self.sync_option_inputs_from_active(cx);
        self.model_picker_open = false;
        cx.notify();
    }

    pub fn pick_first_matching_model(&mut self, cx: &mut Context<Self>) {
        let active_provider = self
            .store
            .active_session()
            .map(|s| s.provider.clone())
            .unwrap_or_else(|| self.store.data.settings.default_provider.clone());
        let active_model = self
            .store
            .active_session()
            .and_then(|s| s.options.model.clone());
        let query = self.picker_search.read(cx).text().to_owned();
        let filter = ModelPickerFilter {
            selected_provider: &self.picker_provider,
            active_provider: &active_provider,
            active_model: active_model.as_deref(),
            provider_order: &self.store.data.settings.provider_order,
            disabled_providers: &self.store.data.settings.disabled_providers,
            hidden_models: &self.store.data.settings.hidden_models,
            custom_models: &self.store.data.settings.custom_models,
            statuses: &self.store.statuses,
            show_older: self.store.data.settings.show_older_models.unwrap_or(false),
            show_hidden: self.picker_show_hidden,
            query: &query,
        };
        if let Some((provider, model_id)) = first_matching_model(&filter) {
            self.pick_model(provider, model_id, cx);
        }
    }

    pub fn render_model_picker_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let active_provider = self
            .store
            .active_session()
            .map(|s| s.provider.clone())
            .unwrap_or_else(|| self.store.data.settings.default_provider.clone());
        let active_model = self
            .store
            .active_session()
            .and_then(|s| s.options.model.clone());
        let picker_query = self.picker_search.read(cx).text().to_owned();

        let props = ModelPickerProps {
            theme: &self.theme,
            filter: ModelPickerFilter {
                selected_provider: &self.picker_provider,
                active_provider: &active_provider,
                active_model: active_model.as_deref(),
                provider_order: &self.store.data.settings.provider_order,
                disabled_providers: &self.store.data.settings.disabled_providers,
                hidden_models: &self.store.data.settings.hidden_models,
                custom_models: &self.store.data.settings.custom_models,
                statuses: &self.store.statuses,
                show_older: self.store.data.settings.show_older_models.unwrap_or(false),
                show_hidden: self.picker_show_hidden,
                query: &picker_query,
            },
            search_input: self.picker_search.clone(),
        };

        let entity_clear = cx.entity().downgrade();
        let entity_prov = cx.entity().downgrade();
        let entity_model = cx.entity().downgrade();
        let entity_hide = cx.entity().downgrade();
        let entity_older = cx.entity().downgrade();
        let entity_show_hidden = cx.entity().downgrade();
        let entity_manage = cx.entity().downgrade();

        let callbacks = ModelPickerCallbacks {
            on_clear_search: Rc::new(move |win, cx| {
                let _ = entity_clear.update(cx, |app, cx| {
                    app.picker_search.update(cx, |input, cx| input.clear(cx));
                    let focus = app.picker_search.read(cx).focus_handle(cx);
                    win.focus(&focus, cx);
                    cx.notify();
                });
            }),
            on_pick_provider: Rc::new(move |prov, _win, cx| {
                let _ = entity_prov.update(cx, |app, cx| {
                    app.picker_provider = prov;
                    cx.notify();
                });
            }),
            on_pick_model: Rc::new(move |prov, model_id, _win, cx| {
                let _ = entity_model.update(cx, |app, cx| {
                    app.pick_model(prov, model_id, cx);
                });
            }),
            on_toggle_hide_model: Rc::new(move |prov, model_id, _win, cx| {
                let _ = entity_hide.update(cx, |app, cx| {
                    let list = app
                        .store
                        .data
                        .settings
                        .hidden_models
                        .entry(prov)
                        .or_default();
                    if let Some(pos) = list.iter().position(|m| m == &model_id) {
                        list.remove(pos);
                    } else {
                        list.push(model_id);
                    }
                    app.store.mark_sessions_dirty();
                    cx.notify();
                });
            }),
            on_toggle_older: Rc::new(move |_win, cx| {
                let _ = entity_older.update(cx, |app, cx| {
                    let next = !app.store.data.settings.show_older_models.unwrap_or(false);
                    app.store.data.settings.show_older_models = Some(next);
                    app.store.mark_sessions_dirty();
                    cx.notify();
                });
            }),
            on_toggle_show_hidden: Rc::new(move |_win, cx| {
                let _ = entity_show_hidden.update(cx, |app, cx| {
                    app.picker_show_hidden = !app.picker_show_hidden;
                    cx.notify();
                });
            }),
            on_open_manage: Rc::new(move |_win, cx| {
                let _ = entity_manage.update(cx, |app, cx| {
                    app.model_picker_open = false;
                    app.open_settings(SettingsTab::Providers, cx);
                });
            }),
        };

        render_model_picker_popover(&props, callbacks)
    }

    pub fn submit_composer(&mut self, cx: &mut Context<Self>) {
        let raw = self.composer.read(cx).text().trim().to_owned();
        if raw.is_empty() {
            return;
        }
        self.composer.update(cx, |input, cx| input.clear(cx));
        self.composer_has_text = false;

        if let Some(handled) = self.try_slash_command(&raw, cx)
            && handled
        {
            return;
        }

        let sid = self
            .store
            .active_session_id
            .clone()
            .unwrap_or_else(|| self.store.create_session(None, None));
        let mut full_text = raw;
        if !self.attachments.is_empty() {
            let list = std::mem::take(&mut self.attachments)
                .into_iter()
                .map(|p| format!("[Anhang: {p}]"))
                .collect::<Vec<_>>()
                .join("\n");
            full_text = format!("{list}\n\n{full_text}");
        }
        self.send_to_session(&sid, full_text, cx);
    }

    fn try_slash_command(&mut self, raw: &str, cx: &mut Context<Self>) -> Option<bool> {
        if !raw.starts_with('/') {
            return None;
        }
        let mut parts = raw.split_whitespace();
        let cmd = parts.next()?;
        let arg = parts.next().unwrap_or_default();
        match cmd {
            "/new" => {
                self.new_chat(None, None, cx);
                Some(true)
            }
            "/plan" => {
                if let Some(prov) = self.store.active_session().map(|s| s.provider.clone()) {
                    let target = if prov == "antigravity" {
                        "review"
                    } else {
                        "plan"
                    };
                    self.store.update_active_options(|opts| {
                        apply_mode_patch(&prov, target, opts);
                    });
                    self.set_toast("Plan-Modus aktiviert.", cx);
                }
                Some(true)
            }
            "/effort" if !arg.is_empty() => {
                let next = arg.to_owned();
                self.store.update_active_options(|opts| {
                    opts.effort = Some(next);
                });
                self.set_toast(format!("Effort gesetzt: {arg}"), cx);
                Some(true)
            }
            "/diff" => {
                self.toggle_dock(DockPanel::Changes, cx);
                Some(true)
            }
            _ => None,
        }
    }

    pub fn send_to_session(&mut self, sid: &str, text: String, cx: &mut Context<Self>) {
        if self.store.is_session_running(sid) {
            self.store
                .queued
                .entry(sid.to_owned())
                .or_default()
                .push(QueuedMessage {
                    id: Uuid::new_v4().to_string(),
                    text,
                });
            cx.notify();
            return;
        }

        let Some((_run, mut req, session_handle, user_msg_id)) = self.store.prepare_send(sid, text)
        else {
            return;
        };
        self.last_sent_msg_id = Some(user_msg_id);
        self.chat_scroll.scroll_to_bottom();
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    if let Ok(snap) = serde_json::to_value(&session_handle) {
                        req["chatSnapshot"] = snap;
                    }
                    backend.call("hub:run", &[req])
                })
                .await;
            if let Err(err) = res {
                let _ = this.update(cx, |app, cx| {
                    app.set_toast(format!("Start fehlgeschlagen: {err}"), cx);
                });
            }
        })
        .detach();
        cx.notify();
    }

    fn drain_next_queued(&mut self, sid: &str, cx: &mut Context<Self>) {
        let next = self.store.queued.get_mut(sid).and_then(|q| {
            if q.is_empty() {
                None
            } else {
                Some(q.remove(0))
            }
        });
        if let Some(msg) = next {
            self.send_to_session(sid, msg.text, cx);
        }
    }

    pub fn stop_run(&mut self, run_id: &str, cx: &mut Context<Self>) {
        let rid = run_id.to_owned();
        let backend = Arc::clone(&self.backend);
        std::thread::spawn(move || {
            let _ = backend.call("hub:cancel", &[Value::String(rid)]);
        });
        self.store.runs.remove(run_id);
        cx.notify();
    }

    pub fn compact_chat(&mut self, sid: &str, cx: &mut Context<Self>) {
        let Some(session) = self
            .store
            .data
            .sessions
            .iter()
            .find(|s| s.id == sid)
            .cloned()
        else {
            return;
        };
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let val = serde_json::to_value(&session).map_err(|e| e.to_string())?;
                    backend.call("chat:compact", &[val])
                })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(_) => app.set_toast("Verlauf kompaktiert.", cx),
                Err(err) => app.set_toast(format!("Kompaktierung: {err}"), cx),
            });
        })
        .detach();
    }

    pub fn toggle_dock(&mut self, panel: DockPanel, cx: &mut Context<Self>) {
        self.dock_anim_until = Some(Instant::now() + Duration::from_millis(380));
        if self.store.active_dock == Some(panel) {
            self.dock_last_panel = Some(panel);
            self.store.active_dock = None;
            cx.notify();
            return;
        }
        self.dock_last_panel = Some(panel);
        self.store.active_dock = Some(panel);
        self.refresh_dock(panel, cx);
        cx.notify();
    }

    pub fn refresh_dock(&mut self, panel: DockPanel, cx: &mut Context<Self>) {
        let Some(cwd) = self.store.active_session().map(|s| s.cwd.clone()) else {
            return;
        };
        if cwd.is_empty() {
            return;
        }
        let backend = Arc::clone(&self.backend);
        match panel {
            DockPanel::Files => {
                let target_cwd = cwd.clone();
                cx.spawn(async move |this, cx| {
                    let res = cx
                        .background_executor()
                        .spawn(async move { backend.call("fs:list", &[Value::String(target_cwd)]) })
                        .await;
                    if let Ok(val) = res
                        && let Ok(entries) = serde_json::from_value::<Vec<FsEntry>>(val)
                    {
                        let _ = this.update(cx, |app, cx| {
                            app.store.files_cache.insert(cwd, entries);
                            cx.notify();
                        });
                    }
                })
                .detach();
            }
            DockPanel::Changes => {
                cx.spawn(async move |this, cx| {
                    let res = cx
                        .background_executor()
                        .spawn(async move {
                            let st = backend.call("git:status", &[Value::String(cwd.clone())])?;
                            let diff = backend
                                .call("git:diff", &[Value::String(cwd)])
                                .unwrap_or(Value::String(String::new()));
                            Ok::<(Value, Value), String>((st, diff))
                        })
                        .await;
                    let _ = this.update(cx, |app, cx| match res {
                        Ok((st, diff)) => {
                            app.store.git_changes.branch =
                                st["branch"].as_str().unwrap_or_default().to_owned();
                            app.store.git_changes.files = st["files"]
                                .as_array()
                                .map(|arr| {
                                    arr.iter()
                                        .map(|f| {
                                            (
                                                f["status"].as_str().unwrap_or("M").to_owned(),
                                                f["path"].as_str().unwrap_or_default().to_owned(),
                                            )
                                        })
                                        .collect()
                                })
                                .unwrap_or_default();
                            app.store.git_changes.diff = diff
                                .as_str()
                                .or_else(|| diff["diff"].as_str())
                                .unwrap_or_default()
                                .to_owned();
                            app.store.git_changes.error = None;
                            cx.notify();
                        }
                        Err(err) => {
                            app.store.git_changes.error = Some(err);
                            cx.notify();
                        }
                    });
                })
                .detach();
            }
            DockPanel::Agents => {}
        }
    }

    pub fn refresh_terminal_shells(&mut self, cx: &mut Context<Self>) {
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { backend.call("term:shells", &[]) })
                .await;
            if let Ok(val) = res
                && let Ok(shells) = serde_json::from_value::<Vec<ShellInfo>>(val)
            {
                let _ = this.update(cx, |app, cx| {
                    app.store.terminal_shells = shells;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn toggle_terminal_state(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(sid) = self.store.active_session_id.clone() else {
            return false;
        };
        let state = self.store.terminal_by_chat.entry(sid).or_default();
        state.open = !state.open;
        let opening = state.open;
        let has_tabs = !state.tabs.is_empty();
        self.terminal_anim_until = Some(Instant::now() + Duration::from_millis(380));
        self.terminal_shell_menu_open = false;
        if opening && !has_tabs {
            self.add_terminal_tab_inner(None, cx);
            return true;
        }
        cx.notify();
        opening
    }

    pub fn toggle_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let opened = self.toggle_terminal_state(cx);
        if opened {
            window.focus(&self.terminal_focus, cx);
        } else {
            let composer_focus = self.composer.read(cx).focus_handle(cx);
            window.focus(&composer_focus, cx);
        }
    }

    fn add_terminal_tab_inner(&mut self, shell_override: Option<String>, cx: &mut Context<Self>) {
        let Some(sid) = self.store.active_session_id.clone() else {
            return;
        };
        let cwd = self
            .store
            .active_session()
            .map(|s| s.cwd.clone())
            .unwrap_or_else(|| self.store.data.settings.default_cwd.clone());
        let shell = shell_override.or_else(|| self.store.data.settings.terminal.shell.clone());
        let scrollback = self
            .store
            .data
            .settings
            .terminal
            .scrollback
            .unwrap_or(2000)
            .clamp(200, 10_000) as usize;
        let shell_label = shell.as_deref().and_then(|path| {
            self.store
                .terminal_shells
                .iter()
                .find(|s| s.path == path)
                .map(|s| s.name.clone())
        });

        let cols = self.terminal_cols;
        let rows = self.terminal_rows;
        let state = self.store.terminal_by_chat.entry(sid).or_default();
        state.open = true;
        state.next_seq += 1;
        let seq = state.next_seq;
        let title = match shell_label {
            Some(name) => format!("{name} {seq}"),
            None => format!("Terminal {seq}"),
        };
        let term_id = Uuid::new_v4().to_string();
        let mut tab = TerminalTab::new(term_id.clone(), title, shell.clone(), scrollback);
        tab.buffer.resize(cols, rows);
        state.tabs.push(tab);
        state.active_tab_id = Some(term_id.clone());

        self.spawn_pty(term_id, cwd, cols, rows, shell, cx);
        cx.notify();
    }

    pub fn add_terminal_tab(
        &mut self,
        shell_override: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.add_terminal_tab_inner(shell_override, cx);
        window.focus(&self.terminal_focus, cx);
    }

    fn spawn_pty(
        &self,
        term_id: String,
        cwd: String,
        cols: usize,
        rows: usize,
        shell: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let shell_val = shell.map(Value::String).unwrap_or(Value::Null);
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    backend.call(
                        "term:create",
                        &[
                            Value::String(term_id),
                            Value::String(cwd),
                            json!(cols),
                            json!(rows),
                            Value::Null,
                            shell_val,
                        ],
                    )
                })
                .await;
            if let Err(err) = res {
                let _ = this.update(cx, |app, cx| {
                    app.set_toast(format!("Terminal: {err}"), cx);
                });
            }
        })
        .detach();
    }

    pub fn select_terminal_tab(
        &mut self,
        tab_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(sid) = self.store.active_session_id.as_ref() else {
            return;
        };
        if let Some(state) = self.store.terminal_by_chat.get_mut(sid)
            && state.tabs.iter().any(|t| t.id == tab_id)
        {
            state.active_tab_id = Some(tab_id.to_owned());
            self.terminal_scroll.scroll_to_bottom();
            window.focus(&self.terminal_focus, cx);
            cx.notify();
        }
    }

    pub fn close_terminal_tab(
        &mut self,
        tab_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(sid) = self.store.active_session_id.clone() else {
            return;
        };
        let _ = self.term_tx.send(TermOp::Kill {
            id: tab_id.to_owned(),
        });

        let Some(state) = self.store.terminal_by_chat.get_mut(&sid) else {
            return;
        };
        let prev_idx = state.tabs.iter().position(|t| t.id == tab_id);
        state.tabs.retain(|t| t.id != tab_id);
        if state.tabs.is_empty() {
            state.open = false;
            state.active_tab_id = None;
            self.terminal_anim_until = Some(Instant::now() + Duration::from_millis(380));
            let composer_focus = self.composer.read(cx).focus_handle(cx);
            window.focus(&composer_focus, cx);
            cx.notify();
            return;
        }
        if state.active_tab_id.as_deref() == Some(tab_id) {
            let next_idx = prev_idx
                .unwrap_or(0)
                .saturating_sub(1)
                .min(state.tabs.len() - 1);
            state.active_tab_id = state.tabs.get(next_idx).map(|t| t.id.clone());
        }
        window.focus(&self.terminal_focus, cx);
        cx.notify();
    }

    pub fn restart_active_terminal_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sid) = self.store.active_session_id.clone() else {
            return;
        };
        let cwd = self
            .store
            .active_session()
            .map(|s| s.cwd.clone())
            .unwrap_or_else(|| self.store.data.settings.default_cwd.clone());
        let scrollback = self
            .store
            .data
            .settings
            .terminal
            .scrollback
            .unwrap_or(2000)
            .clamp(200, 10_000) as usize;
        let cols = self.terminal_cols;
        let rows = self.terminal_rows;

        let Some(state) = self.store.terminal_by_chat.get_mut(&sid) else {
            self.add_terminal_tab(None, window, cx);
            return;
        };
        let Some(tab) = state.active_tab_mut() else {
            self.add_terminal_tab(None, window, cx);
            return;
        };
        let old_id = tab.id.clone();
        let title = tab.title.clone();
        let shell = tab.shell.clone();
        let new_id = Uuid::new_v4().to_string();
        let mut fresh = TerminalTab::new(new_id.clone(), title, shell.clone(), scrollback);
        fresh.buffer.resize(cols, rows);
        *tab = fresh;
        state.active_tab_id = Some(new_id.clone());

        let _ = self.term_tx.send(TermOp::Kill { id: old_id });
        self.spawn_pty(new_id, cwd, cols, rows, shell, cx);
        window.focus(&self.terminal_focus, cx);
        cx.notify();
    }

    pub fn send_terminal_raw(&mut self, raw: &str, _cx: &mut Context<Self>) {
        let Some(sid) = self.store.active_session_id.as_ref() else {
            return;
        };
        let Some(tid) = self
            .store
            .terminal_by_chat
            .get(sid)
            .and_then(|t| t.active_tab())
            .map(|tab| tab.id.clone())
        else {
            return;
        };
        let _ = self.term_tx.send(TermOp::Write {
            id: tid,
            data: raw.to_owned(),
        });
    }

    pub fn paste_into_active_terminal(&mut self, cx: &mut Context<Self>) {
        let Some(item) = cx.read_from_clipboard() else {
            return;
        };
        let Some(text) = item.text() else {
            return;
        };
        let bracketed = self
            .store
            .active_session_id
            .as_ref()
            .and_then(|sid| self.store.terminal_by_chat.get(sid))
            .and_then(|t| t.active_tab())
            .is_some_and(|tab| tab.buffer.bracketed_paste);
        let payload = terminal::format_paste_payload(&text, bracketed);
        self.send_terminal_raw(&payload, cx);
        self.terminal_scroll.scroll_to_bottom();
    }

    pub fn handle_terminal_key_down(
        &mut self,
        ev: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = ev.keystroke.key.to_ascii_lowercase();
        let mods = ev.keystroke.modifiers;
        let primary = mods.control || mods.platform;

        if primary && !mods.shift && !mods.alt && key == "`" {
            self.toggle_terminal(window, cx);
            cx.stop_propagation();
            return;
        }
        if primary && mods.shift {
            match key.as_str() {
                "c" => {
                    self.copy_active_terminal_output(cx);
                    cx.stop_propagation();
                    return;
                }
                "v" => {
                    self.paste_into_active_terminal(cx);
                    cx.stop_propagation();
                    return;
                }
                "t" => {
                    self.add_terminal_tab(None, window, cx);
                    cx.stop_propagation();
                    return;
                }
                "w" => {
                    if let Some(tid) = self
                        .store
                        .active_session_id
                        .as_ref()
                        .and_then(|sid| self.store.terminal_by_chat.get(sid))
                        .and_then(|t| t.active_tab_id.clone())
                    {
                        self.close_terminal_tab(&tid, window, cx);
                    }
                    cx.stop_propagation();
                    return;
                }
                _ => {}
            }
        }
        if mods.shift && key == "insert" {
            self.paste_into_active_terminal(cx);
            cx.stop_propagation();
            return;
        }
        let app_cursor = self
            .store
            .active_session_id
            .as_ref()
            .and_then(|sid| self.store.terminal_by_chat.get(sid))
            .and_then(|t| t.active_tab())
            .is_some_and(|tab| tab.buffer.app_cursor_keys);
        if let Some(encoded) = terminal::encode_terminal_key(ev, app_cursor) {
            self.send_terminal_raw(&encoded, cx);
            self.terminal_scroll.scroll_to_bottom();
            cx.stop_propagation();
        }
    }

    pub fn copy_active_terminal_output(&mut self, cx: &mut Context<Self>) {
        let Some(sid) = self.store.active_session_id.as_ref() else {
            return;
        };
        let Some(text) = self
            .store
            .terminal_by_chat
            .get(sid)
            .and_then(|t| t.active_tab())
            .map(|tab| tab.buffer.plain_text())
        else {
            return;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.set_toast("Terminal-Ausgabe kopiert.", cx);
    }

    pub fn apply_terminal_grid_size(&mut self, cols: usize, rows: usize, cx: &mut Context<Self>) {
        if self.terminal_cols == cols && self.terminal_rows == rows {
            return;
        }
        self.terminal_cols = cols;
        self.terminal_rows = rows;
        let Some(sid) = self.store.active_session_id.clone() else {
            return;
        };
        let Some(state) = self.store.terminal_by_chat.get_mut(&sid) else {
            return;
        };
        for tab in &mut state.tabs {
            tab.buffer.resize(cols, rows);
            let _ = self.term_tx.send(TermOp::Resize {
                id: tab.id.clone(),
                cols,
                rows,
            });
        }
        cx.notify();
    }

    pub fn open_terminal_popout_window(&mut self, cx: &mut Context<Self>) {
        let cwd = self
            .store
            .active_session()
            .map(|s| s.cwd.clone())
            .unwrap_or_else(|| self.store.data.settings.default_cwd.clone());
        let theme = self.theme;
        let settings = self.store.data.settings.terminal.clone();
        let shells = self.store.terminal_shells.clone();
        let backend = Arc::clone(&self.backend);
        let term_tx = self.term_tx.clone();
        let sinks = Arc::clone(&self.popout_term_sinks);
        let (event_tx, event_rx) = event_channel::<PopoutTermEvent>();

        let pad = frame::CLIENT_INSET * 2.0;
        let bounds = Bounds::centered(None, size(px(860.0) + pad, px(520.0) + pad), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(420.0), px(240.0))),
            window_decorations: Some(WindowDecorations::Client),
            is_resizable: true,
            app_id: Some("de.eztxm.quorum".to_owned()),
            titlebar: Some(TitlebarOptions {
                title: Some("Quorum Terminal".into()),
                appears_transparent: true,
                traffic_light_position: None,
            }),
            ..Default::default()
        };

        let open_task = cx.open_window(options, move |window, cx| {
            window.set_client_inset(frame::CLIENT_INSET);
            window.set_rem_size(rem_size_for_scale(cx.text_scale_factor()));
            let entity = cx.new(|cx| {
                terminal::PopoutTerminalWindow::new(
                    cwd, theme, settings, shells, backend, term_tx, sinks, event_tx, event_rx, cx,
                )
            });
            let focus = entity.read(cx).focus_handle_ref();
            window.focus(&focus, cx);
            entity
        });
        cx.spawn(async move |_this, _cx| {
            if let Err(err) = open_task.await {
                eprintln!("Quorum GPUI terminal popout open_window failed: {err:#}");
            }
        })
        .detach();
    }

    pub fn open_import_modal(&mut self, cx: &mut Context<Self>) {
        self.store.import_modal_open = true;
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { backend.call("import:list", &[]) })
                .await;
            if let Ok(val) = res
                && let Ok(list) = serde_json::from_value::<Vec<ImportEntry>>(val)
            {
                let _ = this.update(cx, |app, cx| {
                    app.store.import_entries = list;
                    cx.notify();
                });
            }
        })
        .detach();
        cx.notify();
    }

    pub fn import_single_entry(&mut self, entry: &ImportEntry, cx: &mut Context<Self>) {
        let Ok(payload) = serde_json::to_value(entry) else {
            return;
        };
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { backend.call("import:load", &[payload]) })
                .await;
            if let Ok(val) = res
                && let Ok(session) = serde_json::from_value::<ChatSession>(val)
            {
                let _ = this.update(cx, |app, cx| {
                    let id = session.id.clone();
                    app.store.data.sessions.retain(|s| s.id != id);
                    app.store
                        .data
                        .sessions
                        .insert(0, SharedSession::new(session));
                    app.store.select_session(&id, true);
                    app.store.import_modal_open = false;
                    app.store.mark_sessions_dirty();
                    app.set_toast("Sitzung importiert.", cx);
                });
            }
        })
        .detach();
    }

    pub fn detect_providers(&mut self, cx: &mut Context<Self>) {
        for pid in crate::state::catalog::PROVIDER_ORDER {
            let backend = Arc::clone(&self.backend);
            let id = pid.to_owned();
            cx.spawn(async move |this, cx| {
                let res = cx
                    .background_executor()
                    .spawn(async move {
                        let val = backend.call("provider:status", &[Value::String(id.clone())])?;
                        let st = serde_json::from_value::<ProviderStatus>(val)
                            .map_err(|e| e.to_string())?;
                        Ok::<(String, ProviderStatus), String>((id, st))
                    })
                    .await;
                if let Ok((id, st)) = res {
                    let _ = this.update(cx, |app, cx| {
                        let installed = st.installed;
                        app.store.statuses.insert(id.clone(), st);
                        if installed && app.store.settings_tab == Some(SettingsTab::Usage) {
                            app.refresh_limits_if_stale(&id, cx);
                        }
                        cx.notify();
                    });
                }
            })
            .detach();
        }
    }

    pub fn refresh_threed_projects(&mut self, cx: &mut Context<Self>) {
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { backend.call("3d:list", &[]) })
                .await;
            if let Ok(val) = res
                && let Ok(list) = serde_json::from_value::<Vec<ThreeDProjectInfo>>(val)
            {
                let first_id = list.first().map(|p| p.id.clone());
                let _ = this.update(cx, |app, cx| {
                    app.store.threed_projects = list;
                    if app.store.active_threed_id.is_none()
                        && let Some(fid) = first_id
                    {
                        app.load_threed_project(&fid, cx);
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn create_threed_project(&mut self, cx: &mut Context<Self>) {
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    backend.call("3d:create", &[Value::String("Neues 3D-Modell".to_owned())])
                })
                .await;
            if let Ok(val) = res
                && let Some(id) = val["id"].as_str().map(ToOwned::to_owned)
            {
                let _ = this.update(cx, |app, cx| {
                    app.refresh_threed_projects(cx);
                    app.load_threed_project(&id, cx);
                });
            }
        })
        .detach();
    }

    pub fn load_threed_project(&mut self, id: &str, cx: &mut Context<Self>) {
        self.store.active_threed_id = Some(id.to_owned());
        let id_owned = id.to_owned();
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { backend.call("3d:get", &[Value::String(id_owned)]) })
                .await;
            if let Ok(val) = res {
                let mesh = val
                    .get("model")
                    .or_else(|| val.get("bbmodel"))
                    .and_then(|m| Backend::compile_3d_in_process(m).ok())
                    .map(Arc::new);
                let render_path = val["renders"]
                    .as_array()
                    .and_then(|arr| arr.last())
                    .and_then(|r| r.as_str().or_else(|| r["path"].as_str()))
                    .map(ToOwned::to_owned);
                let detail = ThreeDDetail {
                    name: val["model"]["name"]
                        .as_str()
                        .or_else(|| val["name"].as_str())
                        .unwrap_or("3D-Projekt")
                        .to_owned(),
                    dir: val["exportFile"]
                        .as_str()
                        .and_then(|p| std::path::Path::new(p).parent()?.to_str())
                        .unwrap_or_default()
                        .to_owned(),
                    files: json_string_vec(&val["renders"]),
                    textures: json_string_vec(&val["model"]["textures"]),
                    animations: json_string_vec(&val["animationPreviews"]),
                    render_path,
                    mesh,
                    history: json_string_vec(&val["history"]),
                };
                let _ = this.update(cx, |app, cx| {
                    app.threed.active = Some(detail);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn delete_threed_project(&mut self, id: &str, cx: &mut Context<Self>) {
        let id_owned = id.to_owned();
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let _ = cx
                .background_executor()
                .spawn(async move { backend.call("3d:delete", &[Value::String(id_owned)]) })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.threed.active = None;
                app.store.active_threed_id = None;
                app.refresh_threed_projects(cx);
            });
        })
        .detach();
    }

    pub fn run_threed_prompt(&mut self, cx: &mut Context<Self>) {
        let prompt = self.threed_prompt.read(cx).text().trim().to_owned();
        if prompt.is_empty() {
            return;
        }
        let Some(project_id) = self.store.active_threed_id.clone() else {
            self.set_toast("Bitte zuerst ein 3D-Projekt anlegen.", cx);
            return;
        };
        self.threed_prompt.update(cx, |i, cx| i.clear(cx));
        self.threed_prompt_has_text = false;
        self.threed.running = true;
        self.threed.log.push(format!("> {prompt}"));
        let provider = self.store.data.settings.default_provider.clone();
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    backend.call(
                        "3d:run",
                        &[
                            Value::String(project_id),
                            Value::String(prompt),
                            json!({ "provider": provider }),
                            json!(3),
                        ],
                    )
                })
                .await;
            if let Err(err) = res {
                let _ = this.update(cx, |app, cx| {
                    app.threed.running = false;
                    app.set_toast(format!("3D-Fehler: {err}"), cx);
                });
            }
        })
        .detach();
        cx.notify();
    }

    pub fn cancel_threed_run(&mut self, cx: &mut Context<Self>) {
        let Some(project_id) = self.store.active_threed_id.clone() else {
            return;
        };
        let backend = Arc::clone(&self.backend);
        std::thread::spawn(move || {
            let _ = backend.call("3d:cancel", &[Value::String(project_id)]);
        });
        self.threed.running = false;
        cx.notify();
    }

    pub fn export_threed_project(&mut self, cx: &mut Context<Self>) {
        let Some(project_id) = self.store.active_threed_id.clone() else {
            return;
        };
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    backend.call(
                        "3d:export",
                        &[Value::String(project_id), Value::String("glb".to_owned())],
                    )
                })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(_) => app.set_toast("3D-Projekt exportiert.", cx),
                Err(err) => app.set_toast(format!("Export: {err}"), cx),
            });
        })
        .detach();
    }

    pub fn refresh_remote_host(&mut self, cx: &mut Context<Self>) {
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { backend.call("remote:status", &[]) })
                .await;
            if let Ok(val) = res
                && let Ok(st) = serde_json::from_value::<RemoteHostStatus>(val)
            {
                let _ = this.update(cx, |app, cx| {
                    app.store.remote_host = st;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn regenerate_remote_code(&mut self, cx: &mut Context<Self>) {
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let _ = cx
                .background_executor()
                .spawn(async move { backend.call("remote:regenerate-code", &[]) })
                .await;
            let _ = this.update(cx, |app, cx| app.refresh_remote_host(cx));
        })
        .detach();
    }

    pub fn respond_remote_pair(&mut self, request_id: &str, approve: bool, cx: &mut Context<Self>) {
        let rid = request_id.to_owned();
        let channel = if approve {
            "remote:approve"
        } else {
            "remote:deny"
        };
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let _ = cx
                .background_executor()
                .spawn(async move { backend.call(channel, &[Value::String(rid)]) })
                .await;
            let _ = this.update(cx, |app, cx| app.refresh_remote_host(cx));
        })
        .detach();
    }

    pub fn connect_remote_from_form(&mut self, cx: &mut Context<Self>) {
        let mode = match self.remote_ui.conn_mode {
            RemoteConnMode::Direct => RemoteClientMode::Direct {
                host: self.remote_host_input.read(cx).text().trim().to_owned(),
                port: self
                    .remote_port_input
                    .read(cx)
                    .text()
                    .trim()
                    .parse::<u16>()
                    .unwrap_or(3847),
            },
            RemoteConnMode::Relay => RemoteClientMode::Relay {
                url: self
                    .remote_relay_url_input
                    .read(cx)
                    .text()
                    .trim()
                    .to_owned(),
                code: self
                    .remote_relay_code_input
                    .read(cx)
                    .text()
                    .trim()
                    .to_owned(),
            },
        };
        let device_name = self.remote_device_name_input.read(cx).text().to_owned();
        let (code, password) = match self.remote_ui.auth_mode {
            RemoteAuthMode::Password => (
                None,
                Some(self.remote_pair_password_input.read(cx).text().to_owned()),
            ),
            RemoteAuthMode::Code => {
                let c = self
                    .remote_pair_code_input
                    .read(cx)
                    .text()
                    .trim()
                    .to_owned();
                (if c.is_empty() { None } else { Some(c) }, None)
            }
        };

        self.remote_client.connect(
            RemoteConnectRequest {
                profile_id: None,
                mode,
                device_name,
                code,
                password,
                token: None,
            },
            self.remote_tx.clone(),
        );
        cx.notify();
    }

    pub fn connect_saved_remote_host(&mut self, host: &SavedRemoteHost, cx: &mut Context<Self>) {
        self.remote_client.connect(
            RemoteConnectRequest {
                profile_id: Some(host.id.clone()),
                mode: host.mode.clone(),
                device_name: host.device_name.clone(),
                code: None,
                password: None,
                token: host.token.clone(),
            },
            self.remote_tx.clone(),
        );
        cx.notify();
    }

    pub fn disconnect_remote_client(&mut self, cx: &mut Context<Self>) {
        self.remote_client.disconnect();
        self.remote_ui.client_status = RemoteClientStatus::Disconnected;
        self.remote_ui.client_state = None;
        self.remote_ui.client_session_id = None;
        cx.notify();
    }

    pub fn send_remote_chat_prompt(&mut self, cx: &mut Context<Self>) {
        let text = self.remote_chat_input.read(cx).text().trim().to_owned();
        let Some(sid) = self.remote_ui.client_session_id.clone() else {
            return;
        };
        if text.is_empty() {
            return;
        }
        self.remote_chat_input.update(cx, |i, cx| i.clear(cx));
        self.remote_client.send_command(json!({
            "kind": "send",
            "sessionId": sid,
            "text": text,
        }));
    }

    pub fn apply_remote_host_config(&mut self, cx: &mut Context<Self>) {
        let settings = self.store.data.settings.clone();
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let _ = cx
                .background_executor()
                .spawn(async move { backend.adopt_settings_only(&settings) })
                .await;
            let _ = this.update(cx, |app, cx| app.refresh_remote_host(cx));
        })
        .detach();
    }

    pub fn save_remote_network_settings(&mut self, cx: &mut Context<Self>) {
        let port = self
            .host_port_input
            .read(cx)
            .text()
            .trim()
            .parse::<u16>()
            .unwrap_or(3847);
        let relay_url = self.host_relay_url_input.read(cx).text().trim().to_owned();
        let relay_code = self.host_relay_code_input.read(cx).text().trim().to_owned();
        self.store.data.settings.remote.port = Some(port);
        self.store.data.settings.remote.relay_url = if relay_url.is_empty() {
            None
        } else {
            Some(relay_url)
        };
        self.store.data.settings.remote.relay_code = if relay_code.is_empty() {
            None
        } else {
            Some(relay_code)
        };
        self.store.dirty_profile = true;
        self.apply_remote_host_config(cx);
        self.set_toast("Remote-Netzwerk aktualisiert.", cx);
    }

    pub fn set_remote_host_password(&mut self, pw: Option<String>, cx: &mut Context<Self>) {
        if let Some(ref p) = pw
            && p.len() < 4
        {
            self.set_toast("Passwort muss mindestens 4 Zeichen haben.", cx);
            return;
        }
        self.host_password_input.update(cx, |i, cx| i.clear(cx));
        let arg = pw.map(Value::String).unwrap_or(Value::Null);
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { backend.call("remote:set-password", &[arg]) })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(_) => {
                    app.refresh_remote_host(cx);
                    app.set_toast("Host-Passwort aktualisiert.", cx);
                }
                Err(err) => app.set_toast(format!("Passwort-Fehler: {err}"), cx),
            });
        })
        .detach();
    }

    pub fn revoke_remote_device(&mut self, dev_id: &str, cx: &mut Context<Self>) {
        let id_owned = dev_id.to_owned();
        self.store
            .data
            .settings
            .remote
            .trusted_devices
            .retain(|d| d.id != id_owned);
        self.store.dirty_profile = true;
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let _ = cx
                .background_executor()
                .spawn(async move { backend.call("remote:revoke", &[Value::String(id_owned)]) })
                .await;
            let _ = this.update(cx, |app, cx| app.refresh_remote_host(cx));
        })
        .detach();
    }

    pub fn refresh_workflows(&mut self, cx: &mut Context<Self>) {
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { backend.call("wf:list", &[]) })
                .await;
            if let Ok(val) = res
                && let Ok(list) = serde_json::from_value::<Vec<WorkflowDef>>(val)
            {
                let _ = this.update(cx, |app, cx| {
                    if app.store.active_workflow_id.is_none() {
                        app.store.active_workflow_id = list.first().map(|w| w.id.clone());
                    }
                    app.store.workflows = list;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn create_workflow(&mut self, cx: &mut Context<Self>) {
        let id = Uuid::new_v4().to_string();
        let wf = WorkflowDef {
            id: id.clone(),
            name: format!("Workflow {}", self.store.workflows.len() + 1),
            version: 1,
            updated_at: now_ms(),
            nodes: vec![
                WorkflowNode {
                    id: Uuid::new_v4().to_string(),
                    kind: "input".to_owned(),
                    label: "Eingabe".to_owned(),
                    config: json!({}),
                    inputs: Vec::new(),
                },
                WorkflowNode {
                    id: Uuid::new_v4().to_string(),
                    kind: "llm".to_owned(),
                    label: "KI-Antwort".to_owned(),
                    config: json!({ "provider": self.store.data.settings.default_provider }),
                    inputs: Vec::new(),
                },
                WorkflowNode {
                    id: Uuid::new_v4().to_string(),
                    kind: "output".to_owned(),
                    label: "Ausgabe".to_owned(),
                    config: json!({}),
                    inputs: Vec::new(),
                },
            ],
        };
        self.store.workflows.insert(0, wf);
        self.store.active_workflow_id = Some(id.clone());
        self.save_workflow(&id, cx);
        cx.notify();
    }

    pub fn add_workflow_node(
        &mut self,
        wf_id: &str,
        kind: &str,
        label: &str,
        cx: &mut Context<Self>,
    ) {
        if let Some(wf) = self.store.workflows.iter_mut().find(|w| w.id == wf_id) {
            wf.nodes.push(WorkflowNode {
                id: Uuid::new_v4().to_string(),
                kind: kind.to_owned(),
                label: label.to_owned(),
                config: json!({}),
                inputs: Vec::new(),
            });
            wf.updated_at = now_ms();
        }
        cx.notify();
    }

    pub fn remove_workflow_node(&mut self, wf_id: &str, node_id: &str, cx: &mut Context<Self>) {
        if let Some(wf) = self.store.workflows.iter_mut().find(|w| w.id == wf_id) {
            wf.nodes.retain(|n| n.id != node_id);
        }
        cx.notify();
    }

    pub fn save_workflow(&mut self, wf_id: &str, cx: &mut Context<Self>) {
        let Some(wf) = self.store.workflows.iter().find(|w| w.id == wf_id).cloned() else {
            return;
        };
        let Ok(val) = serde_json::to_value(&wf) else {
            return;
        };
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { backend.call("wf:save", &[val]) })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(_) => app.set_toast("Workflow gespeichert.", cx),
                Err(err) => app.set_toast(format!("Workflow-Speichern: {err}"), cx),
            });
        })
        .detach();
    }

    pub fn delete_workflow(&mut self, wf_id: &str, cx: &mut Context<Self>) {
        let id = wf_id.to_owned();
        self.store.workflows.retain(|w| w.id != id);
        if self.store.active_workflow_id.as_deref() == Some(wf_id) {
            self.store.active_workflow_id = self.store.workflows.first().map(|w| w.id.clone());
        }
        let backend = Arc::clone(&self.backend);
        std::thread::spawn(move || {
            let _ = backend.call("wf:delete", &[Value::String(id)]);
        });
        cx.notify();
    }

    pub fn run_workflow(&mut self, wf_id: &str, cx: &mut Context<Self>) {
        let Some(wf) = self.store.workflows.iter().find(|w| w.id == wf_id).cloned() else {
            return;
        };
        let input_text = self.wf_input.read(cx).text().to_owned();
        let target_id = wf.id.clone();
        self.wf_events.clear();
        self.wf_events
            .push(format!("Starte Workflow „{}“ …", wf.name));
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    backend.call(
                        "wf:run",
                        &[Value::String(target_id), json!({ "input": input_text })],
                    )
                })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(val) => {
                    if let Some(rid) = val.as_str() {
                        app.wf_running_id = Some(rid.to_owned());
                    }
                    cx.notify();
                }
                Err(err) => {
                    app.wf_running_id = None;
                    app.wf_events.push(format!("Fehler: {err}"));
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    pub fn cancel_workflow_run(&mut self, run_id: &str, cx: &mut Context<Self>) {
        let rid = run_id.to_owned();
        let backend = Arc::clone(&self.backend);
        std::thread::spawn(move || {
            let _ = backend.call("wf:cancel", &[Value::String(rid)]);
        });
        self.wf_running_id = None;
        cx.notify();
    }

    pub fn refresh_local_models(&mut self, cx: &mut Context<Self>) {
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let py = backend.call("py:status", &[]).ok();
                    let list = backend.call("models:list", &[]).ok();
                    (py, list)
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.py_status = res.0;
                if let Some(val) = res.1
                    && let Some(arr) = val.as_array()
                {
                    app.local_models = arr.clone();
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn setup_python_env(&mut self, cx: &mut Context<Self>) {
        let backend = Arc::clone(&self.backend);
        self.set_toast("Python-Laufzeit wird eingerichtet …", cx);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { backend.call("py:setup", &[]) })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.refresh_local_models(cx);
                match res {
                    Ok(_) => app.set_toast("Python-Laufzeit bereit.", cx),
                    Err(err) => app.set_toast(format!("Setup-Fehler: {err}"), cx),
                }
            });
        })
        .detach();
    }

    pub fn search_hf_models(&mut self, cx: &mut Context<Self>) {
        let query = self.hf_query_input.read(cx).text().trim().to_owned();
        if query.is_empty() {
            return;
        }
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { backend.call("models:search", &[Value::String(query)]) })
                .await;
            if let Ok(val) = res
                && let Some(arr) = val.as_array()
            {
                let items = arr.clone();
                let _ = this.update(cx, |app, cx| {
                    app.hf_results = items;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn download_hf_model(&mut self, repo_id: &str, cx: &mut Context<Self>) {
        let repo = repo_id.to_owned();
        let backend = Arc::clone(&self.backend);
        self.set_toast(format!("Download gestartet: {repo}"), cx);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { backend.call("models:download", &[json!({ "repoId": repo })]) })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.refresh_local_models(cx);
                if let Err(err) = res {
                    app.set_toast(format!("Download: {err}"), cx);
                }
            });
        })
        .detach();
    }

    pub fn delete_local_model(&mut self, id: &str, cx: &mut Context<Self>) {
        let mid = id.to_owned();
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let _ = cx
                .background_executor()
                .spawn(async move { backend.call("models:delete", &[Value::String(mid)]) })
                .await;
            let _ = this.update(cx, |app, cx| app.refresh_local_models(cx));
        })
        .detach();
    }

    pub fn run_cli_tool(&mut self, provider: &str, args: Vec<String>, cx: &mut Context<Self>) {
        let prov = provider.to_owned();
        let cwd = self.store.data.settings.default_cwd.clone();
        self.tools_output = format!("Führe {prov} {} aus …", args.join(" "));
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    backend.call(
                        "cli:exec",
                        &[Value::String(prov), json!(args), Value::String(cwd)],
                    )
                })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(val) => {
                    let out = val["stdout"].as_str().unwrap_or_default();
                    let err = val["stderr"].as_str().unwrap_or_default();
                    app.tools_output = if err.is_empty() {
                        out.to_owned()
                    } else if out.is_empty() {
                        err.to_owned()
                    } else {
                        format!("{out}\n--- stderr ---\n{err}")
                    };
                    cx.notify();
                }
                Err(err) => {
                    app.tools_output = format!("Fehler: {err}");
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    pub fn open_settings(&mut self, tab: SettingsTab, cx: &mut Context<Self>) {
        self.clear_composer_popover_flags();
        self.store.settings_tab = Some(tab);
        if tab == SettingsTab::Usage {
            if self.store.usage_report.is_none() {
                self.refresh_usage(cx);
            }
            self.refresh_limits_if_stale("claude", cx);
            self.refresh_limits_if_stale("antigravity", cx);
            self.refresh_limits_if_stale("kimi", cx);
        }
        if tab == SettingsTab::Terminal && self.store.terminal_shells.is_empty() {
            self.refresh_terminal_shells(cx);
        }
        if tab == SettingsTab::Remote {
            self.refresh_remote_host(cx);
        }
        cx.notify();
    }

    pub fn set_theme_mode(&mut self, mode: &str, cx: &mut Context<Self>) {
        self.store.data.settings.theme = mode.to_owned();
        self.store.dirty_profile = true;
        let tm = if mode == "light" {
            ThemeMode::Light
        } else {
            ThemeMode::Dark
        };
        self.theme = Theme::build(tm, &self.store.data.settings.accent);
        self.propagate_theme_to_inputs(cx);
        cx.notify();
    }

    pub fn set_accent(&mut self, hex: &str, cx: &mut Context<Self>) {
        self.store.data.settings.accent = hex.to_owned();
        self.store.dirty_profile = true;
        self.theme = Theme::build(self.theme.mode, hex);
        self.propagate_theme_to_inputs(cx);
        cx.notify();
    }

    pub fn set_language(&mut self, lang: Lang, cx: &mut Context<Self>) {
        self.lang = lang;
        self.store.data.settings.language = lang.code().to_owned();
        self.store.dirty_profile = true;
        cx.notify();
    }

    pub fn move_provider(&mut self, pid: &str, delta: isize, cx: &mut Context<Self>) {
        let mut order: Vec<String> = ordered_providers(&self.store.data.settings.provider_order)
            .into_iter()
            .map(ToOwned::to_owned)
            .collect();
        let Some(pos) = order.iter().position(|p| p == pid) else {
            return;
        };
        let target = pos
            .saturating_add_signed(delta)
            .min(order.len().saturating_sub(1));
        order.swap(pos, target);
        self.store.data.settings.provider_order = order;
        self.store.dirty_profile = true;
        cx.notify();
    }

    pub fn toggle_provider_enabled(&mut self, pid: &str, cx: &mut Context<Self>) {
        let list = &mut self.store.data.settings.disabled_providers;
        if let Some(pos) = list.iter().position(|p| p == pid) {
            list.remove(pos);
        } else {
            list.push(pid.to_owned());
        }
        self.store.dirty_profile = true;
        cx.notify();
    }

    pub fn refresh_usage(&mut self, cx: &mut Context<Self>) {
        if self.usage_loading {
            return;
        }
        self.usage_loading = true;
        self.limits_last_tried
            .insert("codex".to_owned(), Instant::now());
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { backend.call("usage:scan", &[]) })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.usage_loading = false;
                if let Ok(val) = res
                    && let Ok(report) = serde_json::from_value::<UsageReport>(val)
                {
                    if report.codex_limits.is_some() {
                        app.store.codex_limits_at = now_ms();
                    }
                    app.store.usage_report = Some(report);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn refresh_cli_usage(&mut self, provider: &str, cx: &mut Context<Self>) {
        if !matches!(provider, "claude" | "antigravity" | "kimi") {
            return;
        }
        if self.store.cli_usage_busy.contains(provider) {
            return;
        }
        let Some(status) = self.store.statuses.get(provider) else {
            return;
        };
        if !status.installed {
            self.limits_last_tried
                .insert(provider.to_owned(), Instant::now());
            return;
        }
        self.store.cli_usage_busy.insert(provider.to_owned());
        self.limits_last_tried
            .insert(provider.to_owned(), Instant::now());

        let probe_id = format!("usage-probe-{}", Uuid::new_v4());
        let buf = Arc::new(Mutex::new(AnsiTerminalBuffer::new(120, 45, 0)));
        if let Ok(mut probes) = self.usage_probes.lock() {
            probes.insert(probe_id.clone(), Arc::clone(&buf));
        }

        let cwd = self.store.data.settings.default_cwd.clone();
        let prov = provider.to_owned();
        let backend = Arc::clone(&self.backend);
        let probes_ref = Arc::clone(&self.usage_probes);
        let probe_id_cleanup = probe_id.clone();

        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    run_cli_usage_probe_blocking(backend, probe_id, prov.clone(), cwd, buf)
                })
                .await;
            if let Ok(mut probes) = probes_ref.lock() {
                probes.remove(&probe_id_cleanup);
            }
            let _ = this.update(cx, |app, cx| {
                let prov_key = result.provider.clone();
                app.store.cli_usage_busy.remove(&prov_key);
                app.limits_last_tried
                    .insert(prov_key.clone(), Instant::now());
                let merged = merge_known_meters(result, app.store.cli_usage.get(&prov_key));
                let had_ok = app.store.cli_usage.get(&prov_key).is_some_and(|c| c.ok);
                if merged.ok || !had_ok {
                    app.store.cli_usage.insert(prov_key, merged);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn refresh_limits_if_stale(&mut self, provider: &str, cx: &mut Context<Self>) {
        let interval = match provider {
            "codex" => Duration::from_secs(10),
            "claude" | "antigravity" | "kimi" => Duration::from_secs(60),
            _ => return,
        };
        let stale = self
            .limits_last_tried
            .get(provider)
            .is_none_or(|t| t.elapsed() >= interval);
        if !stale {
            return;
        }
        self.refresh_limits_force(provider, cx);
    }

    pub fn refresh_limits_force(&mut self, provider: &str, cx: &mut Context<Self>) {
        match provider {
            "codex" => self.refresh_usage(cx),
            "claude" | "antigravity" | "kimi" => self.refresh_cli_usage(provider, cx),
            _ => {}
        }
    }

    pub fn set_update_channel(&mut self, channel: &str, cx: &mut Context<Self>) {
        if self.store.data.settings.update_channel == channel {
            return;
        }
        self.store.data.settings.update_channel = channel.to_owned();
        self.store.updater.channel = channel.to_owned();
        self.store.updater.status = "idle".to_owned();
        self.store.updater.error = None;
        self.store.updater.progress = None;
        self.store.mark_dirty();
        let ch = channel.to_owned();
        let backend = Arc::clone(&self.backend);
        std::thread::spawn(move || {
            let _ = backend.call("update:setChannel", &[Value::String(ch)]);
        });
        cx.notify();
    }

    pub fn check_updates(&mut self, cx: &mut Context<Self>) {
        self.store.updater.status = "checking".to_owned();
        self.store.updater.error = None;
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { backend.call("update:check", &[]) })
                .await;
            let _ = this.update(cx, |app, cx| {
                match res {
                    Ok(val) => {
                        app.store.updater.last_checked_at = Some(now_ms());
                        if let Some(status) = val["status"].as_str() {
                            app.store.updater.status = status.to_owned();
                        } else if app.store.updater.status == "checking" {
                            app.store.updater.status = "up-to-date".to_owned();
                        }
                        if let Some(ver) = val["latestVersion"].as_str() {
                            app.store.updater.latest_version = Some(ver.to_owned());
                        }
                    }
                    Err(err) => {
                        app.store.updater.error = Some(err);
                        app.store.updater.status = "error".to_owned();
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn download_update(&mut self, cx: &mut Context<Self>) {
        let backend = Arc::clone(&self.backend);
        std::thread::spawn(move || {
            let _ = backend.call("update:download", &[]);
        });
        self.store.updater.status = "downloading".to_owned();
        cx.notify();
    }

    pub fn install_update(&mut self, _cx: &mut Context<Self>) {
        let backend = Arc::clone(&self.backend);
        std::thread::spawn(move || {
            let _ = backend.call("update:install", &[]);
        });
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
                                 ev: &DragMoveEvent<terminal::TerminalResizeDrag>,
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
                            .child(terminal::render_terminal_drawer(self, window, cx))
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

fn spawn_terminal_worker(backend: Arc<Backend>) -> mpsc::Sender<TermOp> {
    let (tx, rx) = mpsc::channel::<TermOp>();
    std::thread::spawn(move || {
        while let Ok(op) = rx.recv() {
            match op {
                TermOp::Write { id, data } => {
                    let _ = backend.call("term:write", &[Value::String(id), Value::String(data)]);
                }
                TermOp::Resize { id, cols, rows } => {
                    let _ = backend.call(
                        "term:resize",
                        &[Value::String(id), json!(cols), json!(rows)],
                    );
                }
                TermOp::Kill { id } => {
                    let _ = backend.call("term:kill", &[Value::String(id)]);
                }
            }
        }
    });
    tx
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

fn json_string_vec(val: &Value) -> Vec<String> {
    val.as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|v| {
                    v.as_str()
                        .or_else(|| v["name"].as_str())
                        .or_else(|| v["path"].as_str())
                        .or_else(|| v["prompt"].as_str())
                        .map(ToOwned::to_owned)
                })
                .collect()
        })
        .unwrap_or_default()
}
