mod chat;
mod compaction_fallback;
mod composer;
mod conversation;
mod events;
mod palette;
mod remote;
mod settings;
mod terminal;
mod workspace;

use compaction_fallback::CompactionJob;
pub use composer::AtMentionKind;
pub use conversation::{ActiveConversationRun, ConversationUiState, ConversationViewMode};
pub use settings::ProviderManageUi;
pub use terminal::{PopoutTermEvent, TermOp};

use crate::i18n::{Lang, tr};
use crate::shell::{
    dock, frame,
    launch::LaunchOptions,
    sidebar, tabs, terminal as shell_terminal, topbar, tray,
    window_state::{self, SavedWindowGeometry},
};
use crate::state::{
    backend::{Backend, BackendBoot, LoadedBootProfile},
    models::{PersistedData, SharedSession},
    queue::{EventReceiver, EventSender, event_channel},
    remote_client::{RemoteClientController, RemoteClientEvent},
    store::{AppStore, DockPanel, Route, SettingsTab, ToastState, ToastTone, ToastUndoAction},
    usage::UsageRange,
};
use crate::theme::{
    Theme, em, normalize_hex_color, rem_size_for_scale, resolve_theme_mode, with_alpha,
};
use crate::ui::{
    ansi::AnsiTerminalBuffer,
    icons::icon,
    motion::{pop_in, route_enter},
    primitives::{btn_ghost, icon_btn, icon_for_btn, island, island_float, simple_tooltip},
    text_input::TextInput,
};
use crate::views::{
    chat::{render_chat_view, render_import_modal, render_lightbox_modal},
    conversation::render_conversation_view,
    fallback_dialog::render_fallback_dialog,
    models::{ModelsUiState, render_models_view},
    remote::{RemoteSubTab, RemoteUiInputs, RemoteUiState, render_pair_banner, render_remote_view},
    settings::render_settings_modal,
    threed::{ThreeDState, render_threed_view},
    tools::render_tools_view,
    workflows::{WorkflowUiState, render_workflows_view},
};
use gpui::{
    Context, CursorStyle, DragMoveEvent, Entity, FocusHandle, Focusable, KeyDownEvent, MouseButton,
    MouseUpEvent, ScrollHandle, SharedString, Window, WindowAppearance, div, prelude::*,
};
use palette::render_command_palette;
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

#[derive(Clone, Debug)]
pub enum LightboxItem {
    ImagePath {
        path: String,
        engine: Option<String>,
    },
    TextFile {
        name: String,
        path: Option<String>,
        content: String,
        line_start: Option<usize>,
        line_end: Option<usize>,
        view_start_line: usize,
        view_line_count: usize,
    },
}

pub struct ChatOptionInputs {
    pub allowed_tools: Entity<TextInput>,
    pub disallowed_tools: Entity<TextInput>,
    pub mcp_config: Entity<TextInput>,
    pub agents_json: Entity<TextInput>,
    pub max_budget: Entity<TextInput>,
    pub profile: Entity<TextInput>,
    pub local_provider: Entity<TextInput>,
    pub config_overrides: Entity<TextInput>,
    pub json_schema: Entity<TextInput>,
    pub project: Entity<TextInput>,
    pub agent: Entity<TextInput>,
}

pub struct QuorumApp {
    pub store: AppStore,
    pub backend: Arc<Backend>,
    pub remote_client: RemoteClientController,
    pub remote_tx: EventSender<RemoteClientEvent>,
    pub theme: Theme,
    pub system_appearance: WindowAppearance,
    pub lang: Lang,
    pub focus_handle: FocusHandle,

    pub sidebar_open: bool,
    pub sidebar_width: f32,
    pub sidebar_resizing: bool,
    pub sidebar_anim_until: Option<Instant>,
    pub pinned_drag_id: Option<String>,
    pub pinned_drag_target: Option<(String, bool)>,
    pub dock_last_panel: Option<DockPanel>,
    pub dock_anim_until: Option<Instant>,
    pub dock_width: f32,
    pub dock_resizing: bool,
    pub dock_left: bool,
    pub dock_maximized: bool,
    pub dock_expanded_dirs: HashSet<String>,
    pub dock_files_error: Option<String>,
    pub dock_git_selected_file: Option<String>,
    pub terminal_anim_until: Option<Instant>,
    pub terminal_sel_anchor: Option<usize>,
    pub terminal_sel_head: Option<usize>,
    pub sidebar_search: Entity<TextInput>,
    pub sidebar_view_menu_open: bool,
    pub tools_menu_open: bool,
    pub panels_menu_open: bool,
    pub chat_scroll: ScrollHandle,
    pub chat_follow_bottom: bool,
    pub chat_scrolled_up: bool,
    pub pending_chat_scroll_bottom: u8,
    pub chat_visible_limit: HashMap<String, usize>,
    pub last_sent_msg_id: Option<String>,
    pub route_transition_seq: u64,
    pub route_nav_dir: i8,

    pub palette_open: bool,
    pub palette_search: Entity<TextInput>,
    pub palette_selected: usize,
    pub renaming_chat_id: Option<String>,
    pub rename_input: Entity<TextInput>,
    pub deleted_session_backup: Option<SharedSession>,
    pub closed_tabs: Vec<String>,
    pub chat_search_open: bool,
    pub chat_search_input: Entity<TextInput>,
    pub chat_search_match_idx: usize,

    pub composer: Entity<TextInput>,
    pub composer_has_text: bool,
    pub composer_char_count: usize,
    pub pending_composer_focus: bool,
    pub attachments: Vec<String>,
    pub attachments_by_chat: HashMap<String, Vec<String>>,
    pub drafts_by_chat: HashMap<String, String>,
    pub prompt_history: Vec<String>,
    pub prompt_history_idx: Option<usize>,
    pub prompt_history_draft: String,
    pub composer_slash_open: bool,
    pub composer_slash_idx: usize,
    pub composer_at_open: bool,
    pub composer_at_idx: usize,
    pub composer_at_query: String,
    pub composer_at_files: Vec<String>,
    pub workspace_slash_cmds: Vec<String>,
    pub workspace_slash_cwd: Option<String>,

    pub model_picker_open: bool,
    pub picker_provider: String,
    pub picker_search: Entity<TextInput>,
    pub picker_selected: usize,
    pub picker_show_older: bool,
    pub fallback_dialog_open: bool,
    pub fallback_scope_global: bool,
    pub fallback_picker_search: Entity<TextInput>,
    pub compaction_collectors: HashMap<String, CompactionJob>,
    pub conversation_runs: HashMap<String, ActiveConversationRun>,
    pub conv_ui: ConversationUiState,
    pub pending_auto_compact_sends: HashMap<String, crate::state::store::SendRequestOptions>,
    pub fallback_retried_msg_ids: HashSet<String>,
    pub chat_mode_popover_open: bool,
    pub mode_popover_open: bool,
    pub effort_popover_open: bool,
    pub usage_popover_open: bool,
    pub goal_popover_open: bool,
    pub goal_mode_armed: bool,
    pub goal_max_iterations: u32,
    pub goal_verify_input: Entity<TextInput>,
    pub goal_verifying_chat_id: Option<String>,
    pub system_prompt_input: Entity<TextInput>,
    pub extra_args_input: Entity<TextInput>,
    pub opt_inputs: ChatOptionInputs,
    pub options_advanced_open: bool,
    pub lightbox: Option<LightboxItem>,
    pub terminal_height: f32,
    pub terminal_cols: usize,
    pub terminal_rows: usize,
    pub terminal_measured_size: Arc<Mutex<(usize, usize)>>,
    pub terminal_resizing: bool,
    pub terminal_focus: FocusHandle,
    pub terminal_scroll: ScrollHandle,
    pub terminal_follow_bottom: bool,
    pub terminal_shell_menu_open: bool,
    pub pending_terminal_focus: bool,
    pub term_tx: mpsc::Sender<TermOp>,
    pub popout_term_sinks: Arc<Mutex<HashMap<String, EventSender<PopoutTermEvent>>>>,

    pub threed: ThreeDState,
    pub threed_prompt: Entity<TextInput>,
    pub threed_prompt_has_text: bool,
    pub threed_open_menu_open: bool,
    pub threed_tools_open: bool,
    pub threed_tools_status: Option<Value>,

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
    pub wf_node_label_input: Entity<TextInput>,
    pub wf_node_prompt_input: Entity<TextInput>,
    pub wf_ui: WorkflowUiState,
    pub wf_running_id: Option<String>,
    pub wf_events: Vec<String>,
    pub wf_dirty: bool,
    pub wf_selected_node_id: Option<String>,

    pub py_status: Option<Value>,
    pub hf_query_input: Entity<TextInput>,
    pub hf_results: Vec<Value>,
    pub hf_searched: bool,
    pub local_models: Vec<Value>,
    pub models_busy: bool,
    pub models_ui: ModelsUiState,

    pub tools_provider: String,
    pub tools_cmd_input: Entity<TextInput>,
    pub tools_output: String,
    pub tools_running: bool,
    pub tools_last_exit_code: Option<(bool, Option<i64>)>,

    pub settings_cwd_input: Entity<TextInput>,
    pub settings_shell_input: Entity<TextInput>,
    pub settings_search: Entity<TextInput>,
    pub appearance_accent_input: Entity<TextInput>,
    pub global_system_prompt_input: Entity<TextInput>,
    pub expanded_settings_provider: Option<String>,
    pub provider_system_prompt_input: Entity<TextInput>,
    pub provider_extra_args_input: Entity<TextInput>,
    pub provider_binary_input: Entity<TextInput>,
    pub provider_ollama_host_input: Entity<TextInput>,
    pub provider_ui: ProviderManageUi,
    pub providers_detecting: usize,
    pub usage_loading: bool,
    pub usage_error: Option<String>,
    pub usage_range: UsageRange,
    pub usage_month: Option<String>,
    pub usage_table_open: bool,
    pub usage_raw_open: HashSet<String>,
    pub usage_probes: Arc<Mutex<HashMap<String, Arc<Mutex<AnsiTerminalBuffer>>>>>,
    pub limits_last_tried: HashMap<String, Instant>,

    pub import_loading: bool,
    pub import_error: Option<String>,
    pub import_filter_provider: String,
    pub import_search: Entity<TextInput>,
    pub import_selected: HashSet<String>,
    pub process_modal_open: bool,
    pub process_status_list: Vec<Value>,
    pub confirm_hide_project: Option<String>,
    pub expanded_dock_tools: HashSet<String>,
    pub agent_dock_filter: crate::shell::dock::AgentDockFilter,
    pub dock_preview_file: Option<(String, String)>,

    pub profile_loading: bool,
    pub hydrating_sessions: HashSet<String>,
    pub usage_hydrating_sessions: bool,
    pub jobs_recovered: bool,
    startup_staged: bool,
    started_at: Instant,

    pub save_in_flight: Arc<AtomicBool>,
    pub last_saved_settings_rev: u64,
    pub remote_push_in_flight: Arc<AtomicBool>,
    pub last_remote_push_at: Instant,
    pub last_remote_pushed_rev: u64,
    pub toast_until: Option<Instant>,
    pub toast_seq: u64,
    pub ui_zoom: f32,
    pub cli_theme_override: Option<String>,
    pub cli_view_override: Option<String>,
    pub cli_scale_override: Option<f32>,
    pub cli_folder_override: Option<String>,
    pub last_auto_import_at: Instant,
    pub last_limit_check_at: Instant,
    pub last_periodic_usage_at: Instant,
    pub ollama_pulls: HashMap<String, Value>,
    pub cli_install_progress: HashMap<String, Value>,
    pub sandbox_progress: HashMap<String, Value>,
    pub docker_progress: HashMap<String, Value>,
    pub model_downloads: HashMap<String, Value>,
    pub py_logs: Vec<String>,
    pub threed_tool_progress: HashMap<String, Value>,
    pub threed_live_frame: Option<String>,
    pub window_geometry: SavedWindowGeometry,
    pub window_geometry_dirty_since: Option<Instant>,
}

impl QuorumApp {
    pub fn new(
        boot: BackendBoot,
        initial_window_geometry: SavedWindowGeometry,
        launch: &LaunchOptions,
        cx: &mut Context<Self>,
    ) -> Self {
        let immediate_boot = boot.try_take_profile();
        let profile_slot = boot.profile_slot();
        let profile_ready_rx = boot.profile_ready_rx;
        let backend = boot.backend;
        let backend_rx = boot.events_rx;

        let mut profile_loading = false;
        let mut initial_warning: Option<String> = None;
        let mut initial_read_only = false;
        let mut initial_active_id: Option<String> = None;

        let mut persisted = match immediate_boot {
            Some(Ok(loaded)) => {
                initial_active_id = loaded.active_session_id;
                initial_warning = loaded.warning;
                initial_read_only = loaded.read_only;
                loaded.data
            }
            Some(Err(err)) => {
                eprintln!("Quorum GPUI load_profile error: {err}");
                initial_read_only = true;
                initial_warning = Some(format!("Profil nur lesend (Ladefehler): {err}"));
                PersistedData::default()
            }
            None => {
                profile_loading = true;
                PersistedData::default()
            }
        };

        if persisted.settings.default_cwd.is_empty()
            && let Some(home) = env::var_os("HOME")
        {
            persisted.settings.default_cwd = home.to_string_lossy().into_owned();
        }
        let system_appearance = cx.window_appearance();
        let initial_mode = resolve_theme_mode(&persisted.settings.theme, system_appearance);
        let theme = Theme::from_appearance(
            initial_mode,
            &persisted.settings.accent,
            &persisted.settings.appearance,
        );
        crate::ui::motion::set_reduce_motion(
            persisted.settings.appearance.reduce_motion.unwrap_or(false),
        );
        crate::ui::motion::set_smooth_scroll_enabled(
            persisted.settings.appearance.smooth_scroll.unwrap_or(true),
        );
        crate::ui::scrollbar::sync_theme(&theme);
        let initial_accent_hex = persisted.settings.accent.clone();
        let lang = Lang::from_code(&persisted.settings.language);
        let sidebar_width = persisted
            .settings
            .sidebar_width
            .unwrap_or(272.0)
            .clamp(220.0, 520.0);
        let terminal_height = persisted
            .settings
            .terminal_height
            .unwrap_or(260.0)
            .clamp(150.0, 560.0);
        let sidebar_open = persisted.settings.sidebar_pinned;
        let default_cwd = persisted.settings.default_cwd.clone();
        let initial_global_system_prompt =
            persisted.settings.system_prompt.clone().unwrap_or_default();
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
        let initial_provider = persisted.settings.default_provider.clone();
        let initial_zoom = persisted.settings.ui_zoom.unwrap_or(1.0).clamp(0.75, 1.8);
        let remember_last_sync = persisted.settings.remember_last_chat.unwrap_or(true);

        let mut store = AppStore::new(persisted);
        store.profile_read_only = initial_read_only;
        let sync_target = if remember_last_sync {
            initial_active_id
                .or_else(|| store.data.settings.last_active_chat_id.clone())
                .filter(|id| store.data.sessions.iter().any(|s| &s.id == id))
        } else {
            store.data.sessions.first().map(|s| s.id.clone())
        };
        if let Some(active_id) = sync_target {
            store.active_session_id = Some(active_id.clone());
            if !store.open_tabs.iter().any(|t| t == &active_id) {
                store.open_tabs.insert(0, active_id);
            }
        }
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
        let palette_search = cx.new(|cx| {
            let weak_ch = weak.clone();
            let weak_sub = weak.clone();
            let weak_key = weak.clone();
            TextInput::new(cx, theme, "Befehl oder Chat suchen …")
                .borderless(true)
                .font_size(em(13.5))
                .min_height(em(22.0))
                .on_change(move |_t, _w, cx| {
                    let _ = weak_ch.update(cx, |app, cx| {
                        app.palette_selected = 0;
                        cx.notify();
                    });
                })
                .on_submit(move |_t, win, cx| {
                    let _ = weak_sub.update(cx, |app, cx| app.submit_palette_selection(win, cx));
                })
                .on_key_intercept(move |ev, _val, _cur, win, cx| {
                    let k = ev.keystroke.key.to_ascii_lowercase();
                    match k.as_str() {
                        "up" => {
                            let _ =
                                weak_key.update(cx, |app, cx| app.move_palette_selection(-1, cx));
                            true
                        }
                        "down" => {
                            let _ =
                                weak_key.update(cx, |app, cx| app.move_palette_selection(1, cx));
                            true
                        }
                        "escape" => {
                            let _ =
                                weak_key.update(cx, |app, cx| app.close_command_palette(win, cx));
                            true
                        }
                        _ => false,
                    }
                })
        });
        let rename_input = cx.new(|cx| {
            let weak_sub = weak.clone();
            let weak_esc = weak.clone();
            TextInput::new(cx, theme, "Chat-Titel …")
                .borderless(true)
                .font_size(em(12.5))
                .min_height(em(20.0))
                .on_submit(move |text, win, cx| {
                    let title = text.to_owned();
                    let _ = weak_sub.update(cx, |app, cx| app.commit_chat_rename(&title, win, cx));
                })
                .on_key_intercept(move |ev, _val, _cur, win, cx| {
                    if ev.keystroke.key.eq_ignore_ascii_case("escape") {
                        let _ = weak_esc.update(cx, |app, cx| app.cancel_chat_rename(win, cx));
                        return true;
                    }
                    false
                })
        });
        let chat_search_input = cx.new(|cx| {
            let weak_ch = weak.clone();
            let weak_sub = weak.clone();
            let weak_key = weak.clone();
            TextInput::new(cx, theme, "Im Chat suchen …")
                .borderless(true)
                .font_size(em(12.5))
                .min_height(em(20.0))
                .on_change(move |_t, _w, cx| {
                    let _ = weak_ch.update(cx, |app, cx| {
                        app.on_chat_search_changed(cx);
                    });
                })
                .on_submit(move |_t, _w, cx| {
                    let _ = weak_sub.update(cx, |app, cx| app.step_chat_search(1, cx));
                })
                .on_key_intercept(move |ev, _val, _cur, win, cx| {
                    let k = ev.keystroke.key.to_ascii_lowercase();
                    if k == "escape" {
                        let _ = weak_key.update(cx, |app, cx| app.close_chat_search(win, cx));
                        return true;
                    }
                    if k == "enter" && ev.keystroke.modifiers.shift {
                        let _ = weak_key.update(cx, |app, cx| app.step_chat_search(-1, cx));
                        return true;
                    }
                    false
                })
        });
        let picker_search = cx.new(|cx| {
            let weak_p = weak.clone();
            let weak_submit = weak.clone();
            let weak_key = weak.clone();
            TextInput::new(cx, theme, "Modelle suchen …")
                .borderless(true)
                .font_size(em(12.5))
                .min_height(em(20.0))
                .on_change(move |_t, _w, cx| {
                    let _ = weak_p.update(cx, |app, cx| {
                        app.picker_selected = 0;
                        cx.notify();
                    });
                })
                .on_submit(move |_t, win, cx| {
                    let _ = weak_submit.update(cx, |app, cx| app.pick_selected_model(win, cx));
                })
                .on_key_intercept(move |ev, val, _cur, win, cx| {
                    let k = ev.keystroke.key.to_ascii_lowercase();
                    match k.as_str() {
                        "up" => {
                            let _ =
                                weak_key.update(cx, |app, cx| app.move_picker_selection(-1, cx));
                            true
                        }
                        "down" => {
                            let _ = weak_key.update(cx, |app, cx| app.move_picker_selection(1, cx));
                            true
                        }
                        "left" if val.is_empty() => {
                            let _ = weak_key.update(cx, |app, cx| app.move_picker_provider(-1, cx));
                            true
                        }
                        "right" if val.is_empty() => {
                            let _ = weak_key.update(cx, |app, cx| app.move_picker_provider(1, cx));
                            true
                        }
                        "escape" => {
                            let _ = weak_key.update(cx, |app, cx| {
                                app.close_composer_popovers(cx);
                                app.focus_composer(win, cx);
                            });
                            true
                        }
                        _ => false,
                    }
                })
        });
        let fallback_picker_search = cx.new(|cx| {
            let weak_fb = weak.clone();
            TextInput::new(cx, theme, "Fallback-Modell suchen …")
                .font_size(em(12.5))
                .min_height(em(28.0))
                .on_change(move |_t, _w, cx| {
                    let _ = weak_fb.update(cx, |_app, cx| cx.notify());
                })
        });
        let conv_topic_input = cx.new(|cx| {
            let weak_t = weak.clone();
            TextInput::new(
                cx,
                theme,
                "Worüber sollen die KI-Modelle diskutieren? (z. B. Architektur-Entscheidung, Produktstrategie, Code-Design …)",
            )
            .multiline(true)
            .borderless(true)
            .font_size(em(14.0))
            .min_height(em(72.0))
            .on_change(move |text, _w, cx| {
                let owned = text.to_owned();
                let _ = weak_t.update(cx, |app, cx| {
                    app.on_conversation_topic_changed(&owned, cx);
                });
            })
        });
        let conv_interject_input = cx.new(|cx| {
            let weak_sub = weak.clone();
            TextInput::new(
                cx,
                theme,
                "Als Moderator einwerfen oder neue Richtung vorgeben …",
            )
            .borderless(true)
            .font_size(em(13.0))
            .min_height(em(24.0))
            .on_submit(move |_text, _w, cx| {
                let _ = weak_sub.update(cx, |app, cx| {
                    app.interject_conversation(cx);
                });
            })
        });
        let conv_role_input = cx.new(|cx| {
            let weak_sub = weak.clone();
            TextInput::new(cx, theme, "Rolle / Perspektive (z. B. Kritiker)")
                .font_size(em(12.0))
                .min_height(em(26.0))
                .on_submit(move |_text, _w, cx| {
                    let _ = weak_sub.update(cx, |app, cx| {
                        app.commit_participant_role(cx);
                    });
                })
        });
        let conv_custom_minutes_input = cx.new(|cx| {
            let weak_c = weak.clone();
            TextInput::new(cx, theme, "5")
                .font_size(em(12.0))
                .min_height(em(26.0))
                .on_change(move |text, _w, cx| {
                    let owned = text.to_owned();
                    let _ = weak_c.update(cx, |app, cx| {
                        app.apply_conversation_custom_minutes(&owned, cx);
                    });
                })
        });
        let conv_ui = ConversationUiState {
            view_mode: ConversationViewMode::Result,
            show_toc: true,
            focus_reader: false,
            highlighted_heading: None,
            picker_participant_id: None,
            picker_provider: initial_provider.clone(),
            editing_role_participant_id: None,
            expanded_thinking: HashSet::new(),
            expanded_image_prompts: HashSet::new(),
            topic_input: conv_topic_input,
            interject_input: conv_interject_input,
            role_input: conv_role_input,
            custom_minutes_input: conv_custom_minutes_input,
            stream_scroll: ScrollHandle::new(),
            result_scroll: ScrollHandle::new(),
            last_timer_tick: Instant::now(),
        };
        let composer = cx.new(|cx| {
            let weak_c = weak.clone();
            let weak_change = weak.clone();
            let weak_key = weak.clone();
            let weak_img = weak.clone();
            TextInput::new(
                cx,
                theme,
                "Nachricht an Claude Code …   (/ für Befehle, @ für Dateien)",
            )
            .multiline(true)
            .borderless(true)
            .font_size(em(theme.chat_font_size))
            .min_height(em(44.0))
            .on_change(move |text, _win, cx| {
                let text_owned = text.to_owned();
                let _ = weak_change.update(cx, |app, cx| {
                    app.on_composer_text_changed(&text_owned, cx);
                });
            })
            .on_submit(move |_text, _win, cx| {
                let _ = weak_c.update(cx, |app, cx| app.submit_composer(cx));
            })
            .on_key_intercept(move |ev, val, cur, win, cx| {
                weak_key
                    .update(cx, |app, cx| {
                        app.intercept_composer_key(ev, val, cur, win, cx)
                    })
                    .unwrap_or(false)
            })
            .on_paste_image(move |image, _win, cx| {
                let img_clone = image.clone();
                let _ = weak_img.update(cx, |app, cx| {
                    app.attach_pasted_image(&img_clone, cx);
                });
            })
        });
        let goal_verify_input =
            cx.new(|cx| TextInput::new(cx, theme, "Optional: z. B. npm test && cargo test"));
        let system_prompt_input = cx.new(|cx| {
            let weak_sp = weak.clone();
            TextInput::new(cx, theme, "Optionaler System-Prompt für diesen Chat …")
                .multiline(true)
                .min_height(em(68.0))
                .on_change(move |text, _win, cx| {
                    let next = (!text.trim().is_empty()).then(|| text.to_owned());
                    let _ = weak_sp.update(cx, |app, _cx| {
                        app.store.update_active_options(|opts| {
                            opts.system_prompt = next.clone();
                        });
                    });
                })
        });
        let extra_args_input = cx.new(|cx| {
            let weak_ea = weak.clone();
            TextInput::new(cx, theme, "z. B. --verbose").on_change(move |text, _win, cx| {
                let next = (!text.trim().is_empty()).then(|| text.to_owned());
                let _ = weak_ea.update(cx, |app, _cx| {
                    app.store.update_active_options(|opts| {
                        opts.extra_args = next.clone();
                    });
                });
            })
        });
        let make_opt_input =
            |cx: &mut Context<Self>,
             placeholder: &'static str,
             apply: fn(&mut crate::state::models::ProviderOptions, Option<String>)| {
                let weak_o = weak.clone();
                cx.new(move |cx| {
                    TextInput::new(cx, theme, placeholder).on_change(move |text, _win, cx| {
                        let next = (!text.trim().is_empty()).then(|| text.trim().to_owned());
                        let _ = weak_o.update(cx, |app, _cx| {
                            app.store
                                .update_active_options(|opts| apply(opts, next.clone()));
                        });
                    })
                })
            };
        let opt_inputs = ChatOptionInputs {
            allowed_tools: make_opt_input(cx, "z. B. Bash,Read,Edit", |o, v| o.allowed_tools = v),
            disallowed_tools: make_opt_input(cx, "z. B. WebFetch", |o, v| o.disallowed_tools = v),
            mcp_config: make_opt_input(cx, "/pfad/zu/mcp.json", |o, v| o.mcp_config = v),
            agents_json: make_opt_input(cx, "{\"reviewer\": {...}}", |o, v| o.agents_json = v),
            max_budget: make_opt_input(cx, "z. B. 5.0", |o, v| {
                o.max_budget_usd = v.and_then(|s| s.replace(',', ".").parse::<f64>().ok());
            }),
            profile: make_opt_input(cx, "Codex-Profilname", |o, v| o.profile = v),
            local_provider: make_opt_input(cx, "z. B. ollama / lmstudio", |o, v| {
                o.local_provider = v;
            }),
            config_overrides: make_opt_input(cx, "key=value (kommagetrennt)", |o, v| {
                o.config_overrides = v.map_or_default(|s| {
                    s.split([',', '\n'])
                        .map(str::trim)
                        .filter(|x| !x.is_empty())
                        .map(ToOwned::to_owned)
                        .collect()
                });
            }),
            json_schema: make_opt_input(cx, "/pfad/zu/schema.json", |o, v| o.json_schema = v),
            project: make_opt_input(cx, "Projektname / ID", |o, v| o.project = v),
            agent: make_opt_input(cx, "Agent-Name", |o, v| o.agent = v),
        };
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
            let weak_rc = weak.clone();
            let weak_rk = weak.clone();
            TextInput::new(cx, theme, "Nachricht senden …")
                .multiline(true)
                .borderless(true)
                .font_size(em(theme.chat_font_size))
                .min_height(em(44.0))
                .on_change(move |text, _w, cx| {
                    let trimmed = text.trim();
                    let has_text = !trimmed.is_empty();
                    let char_count = trimmed.chars().count();
                    let _ = weak_rc.update(cx, |app, cx| {
                        app.remote_ui.composer_has_text = has_text;
                        app.remote_ui.composer_char_count = char_count;
                        cx.notify();
                    });
                })
                .on_submit(move |_t, _w, cx| {
                    let _ = weak_r.update(cx, |app, cx| app.send_remote_chat_prompt(cx));
                })
                .on_key_intercept(move |ev, _val, _cur, _win, cx| {
                    if ev.keystroke.key.eq_ignore_ascii_case("enter")
                        && ev.keystroke.modifiers.alt
                        && !ev.keystroke.modifiers.control
                        && !ev.keystroke.modifiers.platform
                    {
                        let _ = weak_rk.update(cx, |app, cx| {
                            app.send_remote_chat_prompt_with_mode(true, cx);
                        });
                        return true;
                    }
                    false
                })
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
        let host_password_input = cx.new(|cx| {
            let weak_pw = weak.clone();
            TextInput::new(cx, theme, "Neues Host-Passwort (mind. 4 Z.)")
                .password(true)
                .on_submit(move |_t, _w, cx| {
                    let _ = weak_pw.update(cx, |app, cx| app.save_remote_password(cx));
                })
        });
        let remote_ui = RemoteUiState::new(RemoteUiInputs {
            sidebar_search: cx.new(|cx| {
                let weak_rs = weak.clone();
                TextInput::new(cx, theme, "Suchen …")
                    .borderless(true)
                    .font_size(em(12.5))
                    .min_height(em(20.0))
                    .on_change(move |_t, _w, cx| {
                        let _ = weak_rs.update(cx, |_app, cx| cx.notify());
                    })
            }),
            cwd_input: cx.new(|cx| {
                let weak_rcwd = weak.clone();
                TextInput::new(cx, theme, "/pfad/auf/host").on_submit(move |text, _w, cx| {
                    let owned = text.to_owned();
                    let _ = weak_rcwd.update(cx, |app, cx| {
                        if let Some(sid) = app.remote_ui.client_session_id.clone() {
                            app.send_remote_set_cwd(&sid, &owned, cx);
                        }
                    });
                })
            }),
            model_picker_search: cx.new(|cx| {
                let weak_mp = weak.clone();
                let weak_mp_esc = weak.clone();
                TextInput::new(cx, theme, "Modelle suchen …")
                    .borderless(true)
                    .font_size(em(12.5))
                    .min_height(em(20.0))
                    .on_change(move |_t, _w, cx| {
                        let _ = weak_mp.update(cx, |_app, cx| cx.notify());
                    })
                    .on_key_intercept(move |ev, _val, _cur, win, cx| {
                        if ev.keystroke.key.eq_ignore_ascii_case("escape") {
                            let _ = weak_mp_esc.update(cx, |app, cx| {
                                app.close_composer_popovers(cx);
                                app.focus_composer(win, cx);
                            });
                            return true;
                        }
                        false
                    })
            }),
            goal_verify_input: cx
                .new(|cx| TextInput::new(cx, theme, "Optional: z. B. npm test && cargo test")),
            system_prompt_input: cx.new(|cx| {
                TextInput::new(
                    cx,
                    theme,
                    "Zusätzlicher System-Prompt nur für diesen Remote-Chat …",
                )
                .multiline(true)
                .min_height(em(72.0))
            }),
            rename_input: cx.new(|cx| {
                let weak_sub = weak.clone();
                let weak_esc = weak.clone();
                TextInput::new(cx, theme, "Chat-Titel …")
                    .borderless(true)
                    .font_size(em(12.5))
                    .min_height(em(20.0))
                    .on_submit(move |text, win, cx| {
                        let title = text.to_owned();
                        let _ = weak_sub
                            .update(cx, |app, cx| app.commit_remote_rename(&title, win, cx));
                    })
                    .on_key_intercept(move |ev, _val, _cur, win, cx| {
                        if ev.keystroke.key.eq_ignore_ascii_case("escape") {
                            let _ =
                                weak_esc.update(cx, |app, cx| app.cancel_remote_rename(win, cx));
                            return true;
                        }
                        false
                    })
            }),
        });

        let wf_input = cx.new(|cx| TextInput::new(cx, theme, "Eingabetext für Workflow-Start …"));
        let wf_node_label_input = cx.new(|cx| {
            let weak_lbl = weak.clone();
            TextInput::new(cx, theme, "Knoten-Bezeichnung").on_change(move |text, _w, cx| {
                let owned = text.to_owned();
                let _ =
                    weak_lbl.update(cx, |app, cx| app.update_selected_wf_node_label(&owned, cx));
            })
        });
        let wf_node_prompt_input = cx.new(|cx| {
            let weak_pr = weak.clone();
            TextInput::new(cx, theme, "Prompt / Template (z. B. {{in}}) …")
                .multiline(true)
                .min_height(em(58.0))
                .on_change(move |text, _w, cx| {
                    let owned = text.to_owned();
                    let _ = weak_pr.update(cx, |app, cx| {
                        app.update_selected_wf_node_prompt(&owned, cx);
                    });
                })
        });
        let wf_ui = WorkflowUiState {
            name_input: cx.new(|cx| {
                let weak_wn = weak.clone();
                TextInput::new(cx, theme, "Workflow-Name").on_change(move |text, _w, cx| {
                    let owned = text.to_owned();
                    let _ = weak_wn.update(cx, |app, cx| app.rename_active_workflow(&owned, cx));
                })
            }),
            image_negative_input: cx.new(|cx| {
                let weak_neg = weak.clone();
                TextInput::new(cx, theme, "Was im Bild vermieden werden soll …").on_change(
                    move |text, _w, cx| {
                        let owned = text.to_owned();
                        let _ = weak_neg.update(cx, |app, cx| {
                            app.update_selected_wf_node_image_param(
                                "negative",
                                Value::String(owned),
                                cx,
                            );
                        });
                    },
                )
            }),
            node_statuses: HashMap::new(),
            last_artifacts: Vec::new(),
            history_open: false,
            run_inputs: HashMap::new(),
            active_run_input_node: None,
        };
        let models_ui = ModelsUiState {
            hf_filter: "all".to_owned(),
            inspected_repo: None,
            selected_files: HashSet::new(),
            inspect_loading: false,
            loaded_ids: HashSet::new(),
            config_open_id: None,
            test_model_id: None,
            test_prompt_input: cx.new(|cx| TextInput::new(cx, theme, "Test-Prompt eingeben …")),
            test_running_id: None,
            test_output: String::new(),
            test_image_path: None,
            py_logs_open: false,
        };
        let hf_query_input = cx.new(|cx| {
            let weak_hf = weak.clone();
            TextInput::new(cx, theme, "z. B. Qwen2.5-Coder GGUF").on_submit(move |_t, _w, cx| {
                let _ = weak_hf.update(cx, |app, cx| app.search_hf_models(cx));
            })
        });
        let tools_cmd_input = cx.new(|cx| {
            let weak_tools = weak.clone();
            TextInput::new(cx, theme, "z. B. --version").on_submit(move |_t, _w, cx| {
                let _ = weak_tools.update(cx, |app, cx| app.run_tools_command(cx));
            })
        });
        let settings_cwd_input = cx.new(|cx| {
            let weak_cwd = weak.clone();
            let weak_cwd_sub = weak.clone();
            let mut input = TextInput::new(cx, theme, "/pfad/zum/projekt")
                .on_change(move |text, _w, cx| {
                    let owned = text.trim().to_owned();
                    let _ = weak_cwd.update(cx, |app, _cx| {
                        if app.store.data.settings.default_cwd != owned {
                            app.store.data.settings.default_cwd = owned;
                            app.store.mark_settings_dirty();
                        }
                    });
                })
                .on_submit(move |text, _w, cx| {
                    let owned = text.trim().to_owned();
                    let _ = weak_cwd_sub.update(cx, |app, cx| {
                        app.store.data.settings.default_cwd = owned;
                        app.store.mark_settings_dirty();
                        app.set_toast_tone(
                            "Standard-Projektordner gespeichert.",
                            ToastTone::Ok,
                            cx,
                        );
                    });
                });
            input.set_text(default_cwd, cx);
            input
        });
        let settings_shell_input = cx.new(|cx| {
            let weak_sh = weak.clone();
            let mut input = TextInput::new(cx, theme, "/bin/bash oder /bin/zsh").on_submit(
                move |_t, _w, cx| {
                    let _ = weak_sh.update(cx, |app, cx| app.save_custom_shell_from_input(cx));
                },
            );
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
        let import_search = cx.new(|cx| {
            let weak_is = weak.clone();
            TextInput::new(cx, theme, "Sitzungen suchen …")
                .font_size(em(12.5))
                .min_height(em(28.0))
                .on_change(move |_t, _w, cx| {
                    let _ = weak_is.update(cx, |_app, cx| cx.notify());
                })
        });
        let global_system_prompt_input = cx.new(|cx| {
            let weak_gsp = weak.clone();
            let mut input = TextInput::new(
                cx,
                theme,
                "z. B. Antworte auf Deutsch, committe ohne Co-Author und folge unserem Code-Style …",
            )
            .multiline(true)
            .min_height(em(96.0))
            .on_change(move |text, _w, cx| {
                let next = if text.trim().is_empty() {
                    None
                } else {
                    Some(text.to_owned())
                };
                let _ = weak_gsp.update(cx, |app, cx| {
                    if app.store.data.settings.system_prompt != next {
                        app.store.data.settings.system_prompt = next;
                        app.store.mark_settings_dirty();
                        cx.notify();
                    }
                });
            });
            input.set_text(initial_global_system_prompt, cx);
            input
        });
        let provider_system_prompt_input = cx.new(|cx| {
            let weak_psp = weak.clone();
            TextInput::new(cx, theme, "Anbieter-spezifischer System-Prompt …")
                .multiline(true)
                .min_height(em(72.0))
                .on_change(move |text, _w, cx| {
                    let next = if text.trim().is_empty() {
                        None
                    } else {
                        Some(text.to_owned())
                    };
                    let _ = weak_psp.update(cx, |app, cx| {
                        let Some(pid) = app.expanded_settings_provider.clone() else {
                            return;
                        };
                        app.set_provider_default_system_prompt(&pid, next, cx);
                    });
                })
        });
        let provider_extra_args_input = cx.new(|cx| {
            let weak_pea = weak.clone();
            TextInput::new(cx, theme, "z. B. --verbose").on_change(move |text, _w, cx| {
                let next = if text.trim().is_empty() {
                    None
                } else {
                    Some(text.trim().to_owned())
                };
                let _ = weak_pea.update(cx, |app, cx| {
                    let Some(pid) = app.expanded_settings_provider.clone() else {
                        return;
                    };
                    app.set_provider_default_extra_args(&pid, next, cx);
                });
            })
        });
        let provider_binary_input = cx.new(|cx| {
            let weak_bin = weak.clone();
            TextInput::new(cx, theme, "Automatisch erkennen (PATH)").on_change(
                move |text, _w, cx| {
                    let owned = text.trim().to_owned();
                    let _ = weak_bin.update(cx, |app, cx| {
                        let Some(pid) = app.expanded_settings_provider.clone() else {
                            return;
                        };
                        app.set_provider_binary_path(&pid, &owned, cx);
                    });
                },
            )
        });
        let initial_quick_hotkey = store.data.settings.quick_hotkey.clone().unwrap_or_default();
        let quick_hotkey_input = cx.new(|cx| {
            let weak_hk = weak.clone();
            let mut input =
                TextInput::new(cx, theme, "z. B. Ctrl+Alt+Q").on_change(move |text, _w, cx| {
                    let next = (!text.trim().is_empty()).then(|| text.trim().to_owned());
                    let _ = weak_hk.update(cx, |app, _cx| {
                        app.store.data.settings.quick_hotkey = next;
                        app.store.mark_settings_dirty();
                    });
                });
            input.set_text(initial_quick_hotkey, cx);
            input
        });
        let initial_docker_image = store
            .data
            .settings
            .agent_security
            .docker
            .image
            .clone()
            .unwrap_or_else(|| "quorum-agent:latest".to_owned());
        let docker_image_input = cx.new(|cx| {
            let weak_di = weak.clone();
            let mut input =
                TextInput::new(cx, theme, "quorum-agent:latest").on_change(move |text, _w, cx| {
                    let next = (!text.trim().is_empty()).then(|| text.trim().to_owned());
                    let _ = weak_di.update(cx, |app, cx| {
                        app.store.data.settings.agent_security.docker.image = next;
                        app.store.mark_settings_dirty();
                        app.sync_settings_to_backend(cx);
                    });
                });
            input.set_text(initial_docker_image, cx);
            input
        });
        let initial_docker_memory = store
            .data
            .settings
            .agent_security
            .docker
            .memory_limit
            .clone()
            .unwrap_or_default();
        let docker_memory_input = cx.new(|cx| {
            let weak_dm = weak.clone();
            let mut input = TextInput::new(cx, theme, "z. B. 4g").on_change(move |text, _w, cx| {
                let next = (!text.trim().is_empty()).then(|| text.trim().to_owned());
                let _ = weak_dm.update(cx, |app, cx| {
                    app.store.data.settings.agent_security.docker.memory_limit = next;
                    app.store.mark_settings_dirty();
                    app.sync_settings_to_backend(cx);
                });
            });
            input.set_text(initial_docker_memory, cx);
            input
        });
        let initial_docker_cpu = store
            .data
            .settings
            .agent_security
            .docker
            .cpu_limit
            .clone()
            .unwrap_or_default();
        let docker_cpu_input = cx.new(|cx| {
            let weak_dc = weak.clone();
            let mut input = TextInput::new(cx, theme, "z. B. 2").on_change(move |text, _w, cx| {
                let next = (!text.trim().is_empty()).then(|| text.trim().to_owned());
                let _ = weak_dc.update(cx, |app, cx| {
                    app.store.data.settings.agent_security.docker.cpu_limit = next;
                    app.store.mark_settings_dirty();
                    app.sync_settings_to_backend(cx);
                });
            });
            input.set_text(initial_docker_cpu, cx);
            input
        });
        let provider_ui = ProviderManageUi {
            quick_hotkey_input,
            model_search: cx.new(|cx| {
                let weak_ms = weak.clone();
                TextInput::new(cx, theme, "Modelle im Katalog suchen …").on_change(
                    move |_t, _w, cx| {
                        let _ = weak_ms.update(cx, |_app, cx| cx.notify());
                    },
                )
            }),
            custom_model_input: cx
                .new(|cx| TextInput::new(cx, theme, "Eigene Modell-ID hinzufügen …")),
            api_name_input: cx.new(|cx| TextInput::new(cx, theme, "Name (z. B. OpenRouter)")),
            api_url_input: cx.new(|cx| TextInput::new(cx, theme, "https://api.example.com/v1")),
            api_key_input: cx.new(|cx| {
                TextInput::new(cx, theme, "API-Key (optional, verschlüsselt)").password(true)
            }),
            api_models_input: cx
                .new(|cx| TextInput::new(cx, theme, "Modelle (kommagetrennt, optional)")),
            api_key_status: HashMap::new(),
            api_discovered: Vec::new(),
            api_busy: false,
            acp_name_input: cx.new(|cx| TextInput::new(cx, theme, "Agent-Name (z. B. Gemini CLI)")),
            acp_cmd_input: cx.new(|cx| TextInput::new(cx, theme, "Befehl (z. B. gemini)")),
            acp_args_input: cx.new(|cx| TextInput::new(cx, theme, "Argumente (z. B. --acp)")),
            ollama_pull_input: cx.new(|cx| {
                TextInput::new(cx, theme, "Modell laden (z. B. llama3.2, qwen2.5-coder)")
            }),
            ollama_models: Vec::new(),
            ollama_running: None,
            ollama_confirm_delete: None,
            local_resources: None,
            local_runtime_info: None,
            sandbox_statuses: HashMap::new(),
            docker_status: None,
            docker_auth_statuses: HashMap::new(),
            docker_image_input,
            docker_memory_input,
            docker_cpu_input,
            host_install_plans: HashMap::new(),
            hw_accel_restart_needed: false,
            host_password_visible: false,
            remote_password_visible: false,
        };
        let provider_ollama_host_input = cx.new(|cx| {
            let weak_oh = weak.clone();
            TextInput::new(cx, theme, "http://127.0.0.1:11434").on_change(move |text, _w, cx| {
                let next = if text.trim().is_empty() {
                    None
                } else {
                    Some(text.trim().to_owned())
                };
                let _ = weak_oh.update(cx, |app, cx| {
                    if app.store.data.settings.ollama.host != next {
                        app.store.data.settings.ollama.host = next;
                        app.store.mark_settings_dirty();
                        cx.notify();
                    }
                });
            })
        });

        let appearance_accent_input = cx.new(|cx| {
            let weak_ac = weak.clone();
            let weak_submit = weak.clone();
            let mut input = TextInput::new(cx, theme, "#7c8cff")
                .on_change(move |text, _w, cx| {
                    let Some(normalized) = normalize_hex_color(text) else {
                        let _ = weak_ac.update(cx, |_app, cx| cx.notify());
                        return;
                    };
                    let _ = weak_ac.update(cx, |app, cx| {
                        if !app
                            .store
                            .data
                            .settings
                            .accent
                            .eq_ignore_ascii_case(&normalized)
                        {
                            app.store.data.settings.accent = normalized;
                            app.store.mark_settings_dirty();
                            app.rebuild_theme(cx);
                        }
                    });
                })
                .on_submit(move |text, _w, cx| {
                    let Some(normalized) = normalize_hex_color(text) else {
                        return;
                    };
                    let _ = weak_submit.update(cx, |app, cx| {
                        app.set_accent(&normalized, cx);
                    });
                });
            input.set_text(initial_accent_hex, cx);
            input
        });

        let mut app = Self {
            store,
            backend,
            remote_client: RemoteClientController::new(),
            remote_tx,
            theme,
            system_appearance,
            lang,
            focus_handle: cx.focus_handle(),
            sidebar_open,
            sidebar_width,
            sidebar_resizing: false,
            sidebar_anim_until: None,
            pinned_drag_id: None,
            pinned_drag_target: None,
            dock_last_panel: None,
            dock_anim_until: None,
            dock_width: 310.0,
            dock_resizing: false,
            dock_left: false,
            dock_maximized: false,
            dock_expanded_dirs: HashSet::new(),
            dock_files_error: None,
            dock_git_selected_file: None,
            terminal_anim_until: None,
            terminal_sel_anchor: None,
            terminal_sel_head: None,
            sidebar_search,
            sidebar_view_menu_open: false,
            tools_menu_open: false,
            panels_menu_open: false,
            chat_scroll: ScrollHandle::new(),
            chat_follow_bottom: true,
            chat_scrolled_up: false,
            pending_chat_scroll_bottom: 0,
            chat_visible_limit: HashMap::new(),
            last_sent_msg_id: None,
            route_transition_seq: 0,
            route_nav_dir: 0,
            palette_open: false,
            palette_search,
            palette_selected: 0,
            renaming_chat_id: None,
            rename_input,
            deleted_session_backup: None,
            closed_tabs: Vec::new(),
            chat_search_open: false,
            chat_search_input,
            chat_search_match_idx: 0,
            composer,
            composer_has_text: false,
            composer_char_count: 0,
            pending_composer_focus: false,
            attachments: Vec::new(),
            attachments_by_chat: HashMap::new(),
            drafts_by_chat: HashMap::new(),
            prompt_history: Vec::new(),
            prompt_history_idx: None,
            prompt_history_draft: String::new(),
            composer_slash_open: false,
            composer_slash_idx: 0,
            composer_at_open: false,
            composer_at_idx: 0,
            composer_at_query: String::new(),
            composer_at_files: Vec::new(),
            workspace_slash_cmds: Vec::new(),
            workspace_slash_cwd: None,
            model_picker_open: false,
            picker_provider: initial_provider,
            picker_search,
            picker_selected: 0,
            picker_show_older: false,
            fallback_dialog_open: false,
            fallback_scope_global: false,
            fallback_picker_search,
            compaction_collectors: HashMap::new(),
            conversation_runs: HashMap::new(),
            conv_ui,
            pending_auto_compact_sends: HashMap::new(),
            fallback_retried_msg_ids: HashSet::new(),
            chat_mode_popover_open: false,
            mode_popover_open: false,
            effort_popover_open: false,
            usage_popover_open: false,
            goal_popover_open: false,
            goal_mode_armed: false,
            goal_max_iterations: quorum_core::goal::DEFAULT_GOAL_MAX_ITERATIONS,
            goal_verify_input,
            goal_verifying_chat_id: None,
            system_prompt_input,
            extra_args_input,
            opt_inputs,
            options_advanced_open: false,
            lightbox: None,
            terminal_height,
            terminal_cols: 110,
            terminal_rows: 16,
            terminal_measured_size: Arc::new(Mutex::new((110, 16))),
            terminal_resizing: false,
            terminal_focus: cx.focus_handle(),
            terminal_scroll: ScrollHandle::new(),
            terminal_follow_bottom: true,
            terminal_shell_menu_open: false,
            pending_terminal_focus: false,
            term_tx,
            popout_term_sinks: Arc::new(Mutex::new(HashMap::new())),
            threed: ThreeDState::new(),
            threed_prompt,
            threed_prompt_has_text: false,
            threed_open_menu_open: false,
            threed_tools_open: false,
            threed_tools_status: None,
            remote_ui,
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
            wf_node_label_input,
            wf_node_prompt_input,
            wf_ui,
            wf_running_id: None,
            wf_events: Vec::new(),
            wf_dirty: false,
            wf_selected_node_id: None,
            py_status: None,
            hf_query_input,
            hf_results: Vec::new(),
            hf_searched: false,
            local_models: Vec::new(),
            models_busy: false,
            models_ui,
            tools_provider: "claude".to_owned(),
            tools_cmd_input,
            tools_output: String::new(),
            tools_running: false,
            tools_last_exit_code: None,
            settings_cwd_input,
            settings_shell_input,
            settings_search,
            appearance_accent_input,
            global_system_prompt_input,
            expanded_settings_provider: None,
            provider_system_prompt_input,
            provider_extra_args_input,
            provider_binary_input,
            provider_ollama_host_input,
            provider_ui,
            providers_detecting: 0,
            usage_loading: false,
            usage_error: None,
            usage_range: UsageRange::Month,
            usage_month: None,
            usage_table_open: false,
            usage_raw_open: HashSet::new(),
            usage_probes: Arc::new(Mutex::new(HashMap::new())),
            limits_last_tried: HashMap::new(),
            import_loading: false,
            import_error: None,
            import_filter_provider: "all".to_owned(),
            import_search,
            import_selected: HashSet::new(),
            process_modal_open: false,
            process_status_list: Vec::new(),
            confirm_hide_project: None,
            expanded_dock_tools: HashSet::new(),
            agent_dock_filter: crate::shell::dock::AgentDockFilter::All,
            dock_preview_file: None,
            profile_loading,
            hydrating_sessions: HashSet::new(),
            usage_hydrating_sessions: false,
            jobs_recovered: false,
            startup_staged: false,
            started_at: Instant::now(),
            save_in_flight: Arc::new(AtomicBool::new(false)),
            last_saved_settings_rev: 1,
            remote_push_in_flight: Arc::new(AtomicBool::new(false)),
            last_remote_push_at: Instant::now(),
            last_remote_pushed_rev: 0,
            toast_until: None,
            toast_seq: 0,
            ui_zoom: initial_zoom,
            cli_theme_override: None,
            cli_view_override: None,
            cli_scale_override: None,
            cli_folder_override: None,
            last_auto_import_at: Instant::now(),
            last_limit_check_at: Instant::now(),
            last_periodic_usage_at: Instant::now(),
            ollama_pulls: HashMap::new(),
            cli_install_progress: HashMap::new(),
            sandbox_progress: HashMap::new(),
            docker_progress: HashMap::new(),
            model_downloads: HashMap::new(),
            py_logs: Vec::new(),
            threed_tool_progress: HashMap::new(),
            threed_live_frame: None,
            window_geometry: initial_window_geometry,
            window_geometry_dirty_since: None,
        };

        if !app.profile_loading {
            app.localize_input_placeholders(cx);
            app.schedule_chat_scroll_bottom();
            if let Some(active_id) = app.store.active_session_id.clone()
                && app.store.is_session_deferred(&active_id)
            {
                app.hydrate_session_async(active_id, cx);
            }
        }
        if let Some(warn) = initial_warning {
            app.set_toast_tone(warn, ToastTone::Warn, cx);
        }
        app.apply_launch_options(launch, cx);
        if app.profile_loading {
            app.await_boot_profile(profile_slot, profile_ready_rx, cx);
        }
        app.start_backend_listener(backend_rx, cx);
        app.start_remote_listener(remote_rx, cx);
        app.start_housekeeping_loop(cx);
        app.schedule_progressive_startup(cx);
        app
    }

    pub fn schedule_chat_scroll_bottom(&mut self) {
        self.chat_follow_bottom = true;
        self.chat_scrolled_up = false;
        self.pending_chat_scroll_bottom = 2;
        crate::ui::motion::cancel_smooth_scroll("chat-messages-scroll");
        self.chat_scroll.scroll_to_bottom();
    }

    fn await_boot_profile(
        &self,
        profile_slot: Arc<Mutex<Option<Result<LoadedBootProfile, String>>>>,
        ready_rx: EventReceiver<()>,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            let mut result = profile_slot.lock().ok().and_then(|mut s| s.take());
            if result.is_none() {
                let _ = ready_rx.recv_batch().await;
                result = profile_slot.lock().ok().and_then(|mut s| s.take());
            }
            let _ = this.update(cx, |app, cx| {
                app.profile_loading = false;
                match result {
                    Some(Ok(loaded)) => app.hydrate_loaded_profile(loaded, cx),
                    Some(Err(err)) => {
                        eprintln!("Quorum GPUI load_profile error: {err}");
                        app.store.profile_read_only = true;
                        app.set_toast(format!("Profil nur lesend (Ladefehler): {err}"), cx);
                    }
                    None => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn hydrate_loaded_profile(&mut self, loaded: LoadedBootProfile, cx: &mut Context<Self>) {
        let mut persisted = loaded.data;
        crate::state::store::migrate_loaded_data(&mut persisted);
        self.store.profile_read_only = loaded.read_only;
        if let Some(warn) = loaded.warning {
            self.set_toast_tone(warn, ToastTone::Warn, cx);
        }
        if let Some(z) = persisted.settings.ui_zoom {
            self.ui_zoom = z.clamp(0.75, 1.8);
        }
        if persisted.settings.default_cwd.is_empty()
            && let Some(home) = env::var_os("HOME")
        {
            persisted.settings.default_cwd = home.to_string_lossy().into_owned();
        }
        let theme_choice = self
            .cli_theme_override
            .clone()
            .unwrap_or_else(|| persisted.settings.theme.clone());
        let mode = resolve_theme_mode(&theme_choice, self.system_appearance);
        self.theme = Theme::from_appearance(
            mode,
            &persisted.settings.accent,
            &persisted.settings.appearance,
        );
        crate::ui::motion::set_reduce_motion(
            persisted.settings.appearance.reduce_motion.unwrap_or(false),
        );
        crate::ui::motion::set_smooth_scroll_enabled(
            persisted.settings.appearance.smooth_scroll.unwrap_or(true),
        );
        crate::ui::scrollbar::sync_theme(&self.theme);
        let accent_hex = persisted.settings.accent.clone();
        self.lang = Lang::from_code(&persisted.settings.language);
        self.sidebar_width = persisted
            .settings
            .sidebar_width
            .unwrap_or(272.0)
            .clamp(220.0, 520.0);
        self.terminal_height = persisted
            .settings
            .terminal_height
            .unwrap_or(260.0)
            .clamp(150.0, 560.0);
        self.sidebar_open = persisted.settings.sidebar_pinned;
        self.picker_provider = persisted.settings.default_provider.clone();
        let remember_last = persisted.settings.remember_last_chat.unwrap_or(true);
        let remembered_id = loaded
            .active_session_id
            .or_else(|| persisted.settings.last_active_chat_id.clone())
            .filter(|id| persisted.sessions.iter().any(|s| &s.id == id));

        let default_cwd = persisted.settings.default_cwd.clone();
        let global_sp = persisted.settings.system_prompt.clone().unwrap_or_default();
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
        let initial_id = if remember_last {
            remembered_id.or_else(|| persisted.sessions.first().map(|s| s.id.clone()))
        } else {
            persisted.sessions.first().map(|s| s.id.clone())
        };

        // Preserve any chat created locally while the profile was still loading on startup.
        let pre_boot_sessions: Vec<SharedSession> = self
            .store
            .data
            .sessions
            .iter()
            .filter(|local| !persisted.sessions.iter().any(|p| p.id == local.id))
            .cloned()
            .collect();
        if !pre_boot_sessions.is_empty() {
            let mut merged = pre_boot_sessions;
            merged.extend(persisted.sessions);
            persisted.sessions = merged;
        }

        self.store.data = persisted;
        if let Some(active_conv) = self.store.active_conversation_id.as_deref()
            && !self
                .store
                .data
                .conversations
                .iter()
                .any(|c| c.id == active_conv)
        {
            self.store.active_conversation_id = None;
        }
        if self.store.active_conversation_id.is_none() {
            self.store.active_conversation_id =
                self.store.data.conversations.first().map(|c| c.id.clone());
        }
        self.store.sessions_rev = self.store.sessions_rev.wrapping_add(1);
        self.store.sidebar_rev = self.store.sidebar_rev.wrapping_add(1);
        self.store.agents_rev = self.store.agents_rev.wrapping_add(1);
        self.store.usage_tokens_rev = self.store.usage_tokens_rev.wrapping_add(1);
        self.last_saved_settings_rev = self.store.settings_rev;
        self.store
            .open_tabs
            .retain(|id| self.store.data.sessions.iter().any(|s| &s.id == id));
        if self.store.open_tabs.is_empty() {
            self.store.open_tabs = self
                .store
                .data
                .settings
                .open_tabs
                .iter()
                .filter(|id| self.store.data.sessions.iter().any(|s| &s.id == *id))
                .cloned()
                .collect();
        }
        if let Some(active) = self.store.active_session_id.as_deref()
            && !self.store.data.sessions.iter().any(|s| s.id == active)
        {
            self.store.active_session_id = None;
        }
        if self.store.active_session_id.is_none()
            && let Some(fid) = initial_id
        {
            self.store.active_session_id = Some(fid.clone());
            if !self.store.open_tabs.iter().any(|t| t == &fid) {
                self.store.open_tabs.insert(0, fid);
            }
        }
        self.store.updater.channel = self.store.data.settings.update_channel.clone();

        self.settings_cwd_input
            .update(cx, |i, cx| i.set_text(default_cwd, cx));
        self.appearance_accent_input
            .update(cx, |i, cx| i.set_text(accent_hex, cx));
        self.global_system_prompt_input
            .update(cx, |i, cx| i.set_text(global_sp, cx));
        self.settings_shell_input
            .update(cx, |i, cx| i.set_text(default_shell, cx));
        self.host_port_input
            .update(cx, |i, cx| i.set_text(host_port, cx));
        self.host_relay_url_input
            .update(cx, |i, cx| i.set_text(host_relay_url, cx));
        self.host_relay_code_input
            .update(cx, |i, cx| i.set_text(host_relay_code, cx));
        self.sync_expanded_provider_inputs(cx);
        self.localize_input_placeholders(cx);
        self.propagate_theme_to_inputs(cx);
        self.schedule_chat_scroll_bottom();

        if let Some(active_id) = self.store.active_session_id.clone()
            && self.store.is_session_deferred(&active_id)
        {
            self.hydrate_session_async(active_id, cx);
        }
        self.recover_background_chat_jobs(cx);
        self.drain_inbox_async(cx);
        if let Some(folder) = self.cli_folder_override.take() {
            self.new_chat(Some(folder), None, cx);
        }

        if self.store.data.settings.remote.enabled == Some(true) {
            self.refresh_remote_host(cx);
        }
        if let Some(view) = self.cli_view_override.clone() {
            self.apply_initial_view(&view, cx);
        }
        self.sync_tray_from_self(cx);
        cx.notify();
    }

    pub fn recover_background_chat_jobs(&mut self, cx: &mut Context<Self>) {
        if self.jobs_recovered || self.profile_loading {
            return;
        }
        self.jobs_recovered = true;
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let Ok(val) = backend.call_async("chat:jobs", &[]).await else {
                return;
            };
            let Some(jobs) = val.as_array() else {
                return;
            };
            if jobs.is_empty() {
                return;
            }
            let jobs_owned = jobs.clone();
            let cursors = this
                .update(cx, |app, cx| {
                    let cursors = app.store.recover_background_jobs(&jobs_owned);
                    let deferred_running: Vec<String> = app
                        .store
                        .runs
                        .values()
                        .map(|r| r.session_id.clone())
                        .filter(|sid| app.store.is_session_deferred(sid))
                        .collect();
                    for sid in deferred_running {
                        app.hydrate_session_async(sid, cx);
                    }
                    if !cursors.is_empty() {
                        cx.notify();
                    }
                    cursors
                })
                .unwrap_or_default();
            if !cursors.is_empty() {
                let _ = backend.call_async("chat:attach", &[json!(cursors)]).await;
            }
        })
        .detach();
    }

    pub(crate) fn sync_tray_from_self(&self, cx: &mut Context<Self>) {
        let tray_enabled = self.store.data.settings.tray_enabled.unwrap_or(true);
        let close_to_tray = self.store.data.settings.close_to_tray.unwrap_or(true);
        let active_runs = self.store.runs.len();
        tray::sync_tray_state_with(cx, self.lang, tray_enabled, close_to_tray, active_runs);
    }

    pub fn apply_second_launch_options(&mut self, opts: &LaunchOptions, cx: &mut Context<Self>) {
        if let Some(theme) = opts.theme.as_deref() {
            self.cli_theme_override = Some(theme.to_owned());
            self.set_theme_mode(theme, cx);
        }
        if let Some(scale) = opts.text_scale {
            self.cli_scale_override = Some(scale);
        }
        if let Some(folder) = opts.folder.clone() {
            if self.profile_loading {
                self.cli_folder_override = Some(folder);
            } else {
                self.new_chat(Some(folder), None, cx);
            }
        }
        if let Some(view) = opts.view.as_deref() {
            self.cli_view_override = Some(view.to_owned());
            self.apply_initial_view(view, cx);
        }
        cx.notify();
    }

    fn apply_launch_options(&mut self, opts: &LaunchOptions, cx: &mut Context<Self>) {
        if let Some(theme) = opts.theme.as_deref() {
            self.cli_theme_override = Some(theme.to_owned());
            self.set_theme_mode(theme, cx);
        }
        if let Some(view) = opts.view.as_deref() {
            self.cli_view_override = Some(view.to_owned());
            self.apply_initial_view(view, cx);
        }
        if let Some(scale) = opts.text_scale {
            self.cli_scale_override = Some(scale);
        }
        if let Some(folder) = opts.folder.clone() {
            if self.profile_loading {
                self.cli_folder_override = Some(folder);
            } else {
                self.new_chat(Some(folder), None, cx);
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
            "conversation" | "discussion" => self.navigate(Route::Conversation, cx),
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
            "settings:appearance" => self.open_settings(SettingsTab::Appearance, cx),
            "settings:providers" => self.open_settings(SettingsTab::Providers, cx),
            "settings:security" | "settings:docker" | "settings:codeart" => {
                self.open_settings(SettingsTab::Security, cx);
            }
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
            "palette" => {
                self.palette_open = true;
                cx.notify();
            }
            _ => {}
        }
    }

    pub fn attach_window_bounds_observer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.on_system_appearance_changed(window.appearance(), cx);
        cx.observe_window_bounds(window, |app, window, _cx| {
            app.record_window_bounds(window);
        })
        .detach();
        cx.observe_window_appearance(window, |app, window, cx| {
            app.on_system_appearance_changed(window.appearance(), cx);
        })
        .detach();
    }

    pub fn record_window_bounds(&mut self, window: &Window) {
        let next = window_state::merge_observed_window_bounds(
            self.window_geometry,
            window.window_bounds(),
            window.is_maximized(),
            window.is_fullscreen(),
            window_state::main_window_spec(),
        );
        if window_state::geometry_changed(self.window_geometry, next) {
            self.window_geometry = next;
            self.window_geometry_dirty_since = Some(Instant::now());
        }
    }

    pub fn prepare_window_close(&mut self, window: &Window) {
        crate::ui::motion::cancel_all_smooth_scrolls();
        self.record_window_bounds(window);
        self.window_geometry_dirty_since = None;
        window_state::save_main_window_geometry(self.window_geometry);
        self.flush_profile_on_close();
    }

    pub fn flush_profile_on_close(&mut self) {
        self.window_geometry_dirty_since = None;
        window_state::save_main_window_geometry(self.window_geometry);
        if self.store.profile_read_only {
            return;
        }
        // Wait briefly if a background save thread is finishing so our final write never races.
        let wait_start = Instant::now();
        while self.save_in_flight.load(Ordering::SeqCst)
            && wait_start.elapsed() < Duration::from_millis(1500)
        {
            thread::sleep(Duration::from_millis(20));
        }
        if !self.store.dirty_profile && self.store.pending_ack_runs.is_empty() {
            return;
        }
        self.store.dirty_profile = false;
        self.store.dirty_since = None;
        let adopt = self.store.settings_rev != self.last_saved_settings_rev;
        let snapshot = self.store.take_incremental_save_snapshot();
        let _ = self.backend.try_save_profile_on_close(&snapshot, adopt);
        let acks = std::mem::take(&mut self.store.pending_ack_runs);
        self.backend.ack_completed_runs(&acks);
    }

    pub fn set_toast(&mut self, message: impl Into<String>, cx: &mut Context<Self>) {
        self.set_toast_tone(message, ToastTone::Info, cx);
    }

    pub fn set_toast_tone(
        &mut self,
        message: impl Into<String>,
        tone: ToastTone,
        cx: &mut Context<Self>,
    ) {
        self.store.toast = Some(ToastState {
            message: message.into(),
            tone,
            undo_label: None,
            undo_action: None,
        });
        self.toast_until = Some(Instant::now() + Duration::from_secs(4));
        self.toast_seq = self.toast_seq.wrapping_add(1);
        cx.notify();
    }

    pub fn set_undo_toast(
        &mut self,
        message: impl Into<String>,
        undo_label: impl Into<String>,
        cx: &mut Context<Self>,
    ) {
        self.set_undo_toast_action(message, undo_label, ToastUndoAction::DeleteChat, cx);
    }

    pub fn set_undo_toast_action(
        &mut self,
        message: impl Into<String>,
        undo_label: impl Into<String>,
        action: ToastUndoAction,
        cx: &mut Context<Self>,
    ) {
        self.store.toast = Some(ToastState {
            message: message.into(),
            tone: ToastTone::Warn,
            undo_label: Some(undo_label.into()),
            undo_action: Some(action),
        });
        self.toast_until = Some(Instant::now() + Duration::from_secs(6));
        self.toast_seq = self.toast_seq.wrapping_add(1);
        cx.notify();
    }

    pub fn dismiss_toast(&mut self, cx: &mut Context<Self>) {
        self.store.toast = None;
        self.toast_until = None;
        self.deleted_session_backup = None;
        cx.notify();
    }

    pub fn focus_composer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.store.route == Route::Chat {
            let focus = self.composer.read(cx).focus_handle(cx);
            window.focus(&focus, cx);
        } else if self.store.route == Route::Remote && self.remote_ui.is_connected_client() {
            let focus = self.remote_chat_input.read(cx).focus_handle(cx);
            window.focus(&focus, cx);
        }
    }

    pub fn navigate(&mut self, route: Route, cx: &mut Context<Self>) {
        if self.store.route != route {
            self.route_nav_dir = route_direction(self.store.route, route);
            self.route_transition_seq = self.route_transition_seq.wrapping_add(1);
        }
        self.clear_composer_popover_flags();
        self.store.route = route;
        match route {
            Route::Conversation => self.open_conversation_route(cx),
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

    pub(super) fn sync_option_inputs_from_active(&mut self, cx: &mut Context<Self>) {
        let (opts, prov_name, chat_mode) = self.store.active_session().map_or_else(
            || (Default::default(), "Claude Code", "coding"),
            |s| {
                (
                    s.options.clone(),
                    crate::state::catalog::provider_meta(&s.provider).name,
                    crate::state::context::effective_chat_mode(&s.options),
                )
            },
        );
        self.system_prompt_input.update(cx, |i, cx| {
            i.set_text(opts.system_prompt.clone().unwrap_or_default(), cx);
        });
        self.extra_args_input.update(cx, |i, cx| {
            i.set_text(opts.extra_args.clone().unwrap_or_default(), cx);
        });
        self.opt_inputs.allowed_tools.update(cx, |i, cx| {
            i.set_text(opts.allowed_tools.clone().unwrap_or_default(), cx);
        });
        self.opt_inputs.disallowed_tools.update(cx, |i, cx| {
            i.set_text(opts.disallowed_tools.clone().unwrap_or_default(), cx);
        });
        self.opt_inputs.mcp_config.update(cx, |i, cx| {
            i.set_text(opts.mcp_config.clone().unwrap_or_default(), cx);
        });
        self.opt_inputs.agents_json.update(cx, |i, cx| {
            i.set_text(opts.agents_json.clone().unwrap_or_default(), cx);
        });
        self.opt_inputs.max_budget.update(cx, |i, cx| {
            i.set_text(opts.max_budget_usd.map_or_default(|v| format!("{v}")), cx);
        });
        self.opt_inputs.profile.update(cx, |i, cx| {
            i.set_text(opts.profile.clone().unwrap_or_default(), cx);
        });
        self.opt_inputs.local_provider.update(cx, |i, cx| {
            i.set_text(opts.local_provider.clone().unwrap_or_default(), cx);
        });
        self.opt_inputs
            .config_overrides
            .update(cx, |i, cx| i.set_text(opts.config_overrides.join(", "), cx));
        self.opt_inputs.json_schema.update(cx, |i, cx| {
            i.set_text(opts.json_schema.clone().unwrap_or_default(), cx);
        });
        self.opt_inputs.project.update(cx, |i, cx| {
            i.set_text(opts.project.clone().unwrap_or_default(), cx);
        });
        self.opt_inputs.agent.update(cx, |i, cx| {
            i.set_text(opts.agent.clone().unwrap_or_default(), cx);
        });
        let lang = self.lang;
        let placeholder = match chat_mode {
            "image" => tr(lang, "Bild beschreiben …").to_owned(),
            "model" => tr(lang, "3D-Modell beschreiben …").to_owned(),
            "text" => {
                if lang == Lang::En {
                    format!("Message {prov_name} …")
                } else {
                    format!("Nachricht an {prov_name} …")
                }
            }
            _ => {
                if lang == Lang::En {
                    format!("Message {prov_name} …   (/ for commands, @ for files)")
                } else {
                    format!("Nachricht an {prov_name} …   (/ für Befehle, @ für Dateien)")
                }
            }
        };
        self.composer.update(cx, |i, cx| {
            i.set_placeholder(placeholder);
            cx.notify();
        });
    }

    fn propagate_theme_to_inputs(&self, cx: &mut Context<Self>) {
        let theme = self.theme;
        let all = [
            &self.sidebar_search,
            &self.palette_search,
            &self.rename_input,
            &self.chat_search_input,
            &self.composer,
            &self.picker_search,
            &self.fallback_picker_search,
            &self.goal_verify_input,
            &self.system_prompt_input,
            &self.extra_args_input,
            &self.opt_inputs.allowed_tools,
            &self.opt_inputs.disallowed_tools,
            &self.opt_inputs.mcp_config,
            &self.opt_inputs.agents_json,
            &self.opt_inputs.max_budget,
            &self.opt_inputs.profile,
            &self.opt_inputs.local_provider,
            &self.opt_inputs.config_overrides,
            &self.opt_inputs.json_schema,
            &self.opt_inputs.project,
            &self.opt_inputs.agent,
            &self.threed_prompt,
            &self.remote_host_input,
            &self.remote_port_input,
            &self.remote_relay_url_input,
            &self.remote_relay_code_input,
            &self.remote_device_name_input,
            &self.remote_pair_code_input,
            &self.remote_pair_password_input,
            &self.remote_chat_input,
            &self.remote_ui.sidebar_search,
            &self.remote_ui.cwd_input,
            &self.remote_ui.model_picker_search,
            &self.remote_ui.goal_verify_input,
            &self.remote_ui.system_prompt_input,
            &self.remote_ui.rename_input,
            &self.host_port_input,
            &self.host_relay_url_input,
            &self.host_relay_code_input,
            &self.host_password_input,
            &self.wf_input,
            &self.wf_node_label_input,
            &self.wf_node_prompt_input,
            &self.wf_ui.name_input,
            &self.wf_ui.image_negative_input,
            &self.hf_query_input,
            &self.models_ui.test_prompt_input,
            &self.tools_cmd_input,
            &self.settings_cwd_input,
            &self.settings_shell_input,
            &self.settings_search,
            &self.appearance_accent_input,
            &self.import_search,
            &self.global_system_prompt_input,
            &self.provider_system_prompt_input,
            &self.provider_extra_args_input,
            &self.provider_binary_input,
            &self.provider_ollama_host_input,
            &self.provider_ui.quick_hotkey_input,
            &self.provider_ui.model_search,
            &self.provider_ui.custom_model_input,
            &self.provider_ui.api_name_input,
            &self.provider_ui.api_url_input,
            &self.provider_ui.api_key_input,
            &self.provider_ui.api_models_input,
            &self.provider_ui.acp_name_input,
            &self.provider_ui.acp_cmd_input,
            &self.provider_ui.acp_args_input,
            &self.provider_ui.ollama_pull_input,
            &self.conv_ui.topic_input,
            &self.conv_ui.interject_input,
            &self.conv_ui.role_input,
            &self.conv_ui.custom_minutes_input,
        ];
        for entity in all {
            entity.update(cx, |input, cx| {
                input.set_theme(theme);
                cx.notify();
            });
        }
        self.composer.update(cx, |input, cx| {
            input.set_font_size(em(theme.chat_font_size));
            cx.notify();
        });
        self.remote_chat_input.update(cx, |input, cx| {
            input.set_font_size(em(theme.chat_font_size));
            cx.notify();
        });
    }

    fn handle_global_keys(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mods = event.keystroke.modifiers;
        let primary = mods.control || mods.platform;
        let plain_primary = primary && !mods.shift && !mods.alt;
        let key_lower = event.keystroke.key.to_ascii_lowercase();
        if self.palette_open && !primary && !mods.alt {
            match key_lower.as_str() {
                "up" => {
                    self.move_palette_selection(-1, cx);
                    cx.stop_propagation();
                    return;
                }
                "down" => {
                    self.move_palette_selection(1, cx);
                    cx.stop_propagation();
                    return;
                }
                "enter" => {
                    self.submit_palette_selection(window, cx);
                    cx.stop_propagation();
                    return;
                }
                _ => {}
            }
        }
        match key_lower.as_str() {
            "escape" => self.handle_escape_layered(window, cx),
            "k" if plain_primary => {
                if self.palette_open {
                    self.close_command_palette(window, cx);
                } else {
                    self.open_command_palette(window, cx);
                }
            }
            "n" if plain_primary => {
                if self.store.route == Route::Remote && self.remote_ui.is_connected_client() {
                    self.send_remote_new_session();
                } else {
                    self.new_chat(None, None, cx);
                }
                self.focus_composer(window, cx);
            }
            "t" if plain_primary => {
                self.new_chat_in_tab(None, None, cx);
                self.focus_composer(window, cx);
            }
            "t" if primary && mods.shift && !mods.alt => {
                self.reopen_closed_tab(cx);
                self.focus_composer(window, cx);
            }
            "w" if plain_primary => {
                if self.store.open_tabs.len() > 1
                    && let Some(active) = self.store.active_session_id.clone()
                {
                    self.close_chat_tab(&active, cx);
                    self.focus_composer(window, cx);
                }
            }
            "c" if plain_primary => {
                if !self.terminal_focus.is_focused(window)
                    && let Some(selected) = crate::ui::selectable_text::active_selected_text()
                {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(selected));
                    cx.stop_propagation();
                }
            }
            "c" if primary && mods.shift && !mods.alt => {
                if !self.terminal_focus.is_focused(window) && self.store.route == Route::Chat {
                    self.copy_last_assistant_reply(cx);
                }
            }
            "f2" if !primary && !mods.shift && !mods.alt => {
                if self.store.route == Route::Chat
                    && let Some(sid) = self.store.active_session_id.clone()
                {
                    if !self.sidebar_open {
                        self.toggle_sidebar(cx);
                    }
                    self.start_chat_rename(&sid, window, cx);
                } else if self.store.route == Route::Remote
                    && self.remote_ui.is_connected_client()
                    && let Some(info) = crate::views::remote::active_remote_session_header(self)
                {
                    if !self.sidebar_open {
                        self.toggle_sidebar(cx);
                    }
                    self.start_remote_rename(&info.session_id, &info.title, window, cx);
                }
            }
            "tab" if primary && !mods.alt => {
                self.cycle_open_tab(if mods.shift { -1 } else { 1 }, window, cx);
            }
            "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" if plain_primary => {
                if let Ok(num) = key_lower.parse::<usize>()
                    && let Some(tab_id) = self.store.open_tabs.get(num - 1).cloned()
                {
                    self.select_chat(&tab_id, false, cx);
                    self.focus_composer(window, cx);
                }
            }
            "m" if plain_primary => {
                if matches!(self.store.route, Route::Chat | Route::ThreeD) {
                    self.open_model_picker(window, cx);
                } else if self.store.route == Route::Remote && self.remote_ui.is_connected_client()
                {
                    self.toggle_remote_model_picker(window, cx);
                }
            }
            "l" if plain_primary => {
                self.store.route = Route::Chat;
                self.focus_composer(window, cx);
                cx.notify();
            }
            "f" if plain_primary => {
                if !self.sidebar_open {
                    self.toggle_sidebar(cx);
                }
                let focus =
                    if self.store.route == Route::Remote && self.remote_ui.is_connected_client() {
                        self.remote_ui.sidebar_search.read(cx).focus_handle(cx)
                    } else {
                        self.sidebar_search.read(cx).focus_handle(cx)
                    };
                window.focus(&focus, cx);
            }
            "f" if primary && mods.shift && !mods.alt => {
                if self.store.route == Route::Chat {
                    self.open_chat_search(window, cx);
                }
            }
            "a" if primary && mods.shift && !mods.alt => {
                if self.store.route == Route::Chat {
                    self.toggle_dock(DockPanel::Agents, cx);
                }
            }
            "b" if plain_primary => self.toggle_sidebar(cx),
            "`" | "^" | "dead" | "°" if plain_primary => {
                if self.store.route == Route::Chat {
                    self.toggle_terminal(window, cx);
                }
            }
            "," if plain_primary => {
                if self.store.settings_tab.is_some() {
                    self.store.settings_tab = None;
                    self.focus_composer(window, cx);
                    cx.notify();
                } else {
                    self.open_settings(SettingsTab::General, cx);
                    let focus = self.settings_search.read(cx).focus_handle(cx);
                    window.focus(&focus, cx);
                }
            }
            "=" | "+" if primary && !mods.alt => {
                self.set_ui_zoom(self.ui_zoom + 0.1, true, cx);
            }
            "-" if plain_primary => {
                self.set_ui_zoom(self.ui_zoom - 0.1, true, cx);
            }
            "0" if plain_primary => {
                self.set_ui_zoom(1.0, true, cx);
            }
            "q" if plain_primary => {
                cx.stop_propagation();
                cx.defer(tray::quit_application);
            }
            _ => {}
        }
    }

    fn handle_escape_layered(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.palette_open {
            self.close_command_palette(window, cx);
            return;
        }
        if self.renaming_chat_id.is_some() {
            self.cancel_chat_rename(window, cx);
            return;
        }
        if self.remote_ui.rename_session_id.is_some() {
            self.cancel_remote_rename(window, cx);
            return;
        }
        if self.chat_search_open {
            self.close_chat_search(window, cx);
            return;
        }
        if self.composer_slash_open || self.composer_at_open {
            self.composer_slash_open = false;
            self.composer_at_open = false;
            cx.notify();
            return;
        }
        let had_popover = self.model_picker_open
            || self.chat_mode_popover_open
            || self.mode_popover_open
            || self.effort_popover_open
            || self.usage_popover_open
            || self.goal_popover_open
            || self.terminal_shell_menu_open
            || self.panels_menu_open
            || self.sidebar_view_menu_open
            || self.tools_menu_open
            || self.threed_open_menu_open
            || self.remote_ui.has_any_popover()
            || self.conv_ui.picker_participant_id.is_some()
            || self.conv_ui.editing_role_participant_id.is_some();
        if had_popover {
            self.clear_composer_popover_flags();
            self.panels_menu_open = false;
            self.sidebar_view_menu_open = false;
            self.tools_menu_open = false;
            self.threed_open_menu_open = false;
            self.conv_ui.picker_participant_id = None;
            self.conv_ui.editing_role_participant_id = None;
            self.focus_composer(window, cx);
            cx.notify();
            return;
        }
        if self.store.route == Route::Conversation && self.conv_ui.focus_reader {
            self.conv_ui.focus_reader = false;
            cx.notify();
            return;
        }
        if self.lightbox.is_some() {
            self.lightbox = None;
            cx.notify();
            return;
        }
        if self.store.settings_tab.is_some()
            || self.store.options_open
            || self.remote_ui.options_open
            || self.store.import_modal_open
            || self.fallback_dialog_open
            || self.process_modal_open
            || self.threed_tools_open
        {
            self.store.settings_tab = None;
            self.store.options_open = false;
            self.remote_ui.options_open = false;
            self.store.import_modal_open = false;
            self.fallback_dialog_open = false;
            self.process_modal_open = false;
            self.threed_tools_open = false;
            self.focus_composer(window, cx);
            cx.notify();
            return;
        }
        if self.dock_maximized {
            self.dock_maximized = false;
            cx.notify();
            return;
        }
        if self.store.active_dock.is_some() {
            self.store.active_dock = None;
            self.dock_preview_file = None;
            self.dock_anim_until = Some(Instant::now() + Duration::from_millis(380));
            cx.notify();
            return;
        }
        if self.store.route == Route::Chat
            && let Some(sid) = self.store.active_session_id.clone()
            && let Some(run_id) = self.store.active_run_id(&sid)
        {
            self.stop_run(&run_id, cx);
            return;
        }
        if self.store.route == Route::Remote
            && self.remote_ui.is_connected_client()
            && let Some(sid) = self.remote_ui.client_session_id.clone()
        {
            let is_running = self
                .remote_ui
                .client_state
                .as_ref()
                .and_then(|st| st["sessions"].as_array())
                .and_then(|arr| arr.iter().find(|s| s["id"].as_str() == Some(sid.as_str())))
                .and_then(|s| s["running"].as_bool())
                .unwrap_or(false);
            if is_running {
                self.send_remote_stop(&sid);
            }
        }
    }

    fn cycle_open_tab(&mut self, delta: isize, window: &mut Window, cx: &mut Context<Self>) {
        let count = self.store.open_tabs.len();
        if count <= 1 {
            return;
        }
        let cur = self
            .store
            .active_session_id
            .as_deref()
            .and_then(|id| self.store.open_tabs.iter().position(|t| t == id))
            .unwrap_or(0);
        let next = (cur as isize + delta).rem_euclid(count as isize) as usize;
        if let Some(tab_id) = self.store.open_tabs.get(next).cloned() {
            self.select_chat(&tab_id, false, cx);
            self.focus_composer(window, cx);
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
            .unwrap_or_else(|| cx.text_scale_factor())
            * self.ui_zoom;
        let target_rem = rem_size_for_scale(effective_scale);
        if window.rem_size() != target_rem {
            window.set_rem_size(target_rem);
        }
        if self.pending_terminal_focus {
            self.pending_terminal_focus = false;
            window.focus(&self.terminal_focus, cx);
        } else if self.pending_composer_focus {
            self.pending_composer_focus = false;
            let focus = self.composer.read(cx).focus_handle(cx);
            window.focus(&focus, cx);
        }
        if self.pending_chat_scroll_bottom > 0
            && self.chat_follow_bottom
            && self.store.route == Route::Chat
            && self
                .store
                .active_session()
                .is_some_and(|s| !s.messages_deferred && !s.messages.is_empty())
        {
            self.pending_chat_scroll_bottom -= 1;
            let remaining = self.pending_chat_scroll_bottom;
            let weak_scroll = cx.entity().downgrade();
            window.on_next_frame(move |window, cx| {
                let still_following = weak_scroll
                    .update(cx, |app, cx| {
                        if !app.chat_follow_bottom {
                            app.pending_chat_scroll_bottom = 0;
                            return false;
                        }
                        crate::ui::motion::cancel_smooth_scroll("chat-messages-scroll");
                        app.chat_scroll.scroll_to_bottom();
                        if app.pending_chat_scroll_bottom > 0 {
                            cx.notify();
                        }
                        true
                    })
                    .unwrap_or(false);
                if still_following && remaining == 0 {
                    window.refresh();
                }
            });
        }

        let theme = self.theme;
        let any_composer_popover = match self.store.route {
            Route::Chat if self.store.active_session().is_some() => {
                self.model_picker_open
                    || self.chat_mode_popover_open
                    || self.mode_popover_open
                    || self.effort_popover_open
                    || self.usage_popover_open
                    || self.goal_popover_open
                    || self.terminal_shell_menu_open
            }
            Route::ThreeD if self.threed.active.is_some() || self.threed.show_demo_viewport => {
                self.model_picker_open
            }
            Route::Remote if self.remote_ui.is_connected_client() => {
                self.remote_ui.has_any_popover()
            }
            _ => false,
        };

        let main_view = match self.store.route {
            Route::Chat => render_chat_view(self, cx),
            Route::Conversation => render_conversation_view(self, cx),
            Route::ThreeD => render_threed_view(self, cx),
            Route::Remote => render_remote_view(self, cx),
            Route::Workflows => render_workflows_view(self, cx),
            Route::Models => render_models_view(self, cx),
            Route::Tools => render_tools_view(self, cx),
        };

        let effective_ui_font = if cfg!(target_os = "linux") {
            static INSTALLED_FONTS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
            let installed = INSTALLED_FONTS.get_or_init(|| cx.text_system().all_font_names());
            crate::theme::pick_installed_linux_ui_font(theme.ui_font, installed)
        } else {
            theme.ui_font
        };

        let content = div()
            .relative()
            .size_full()
            .text_color(theme.text)
            .font_family(effective_ui_font)
            .when(self.sidebar_resizing || self.dock_resizing, |d| {
                d.cursor_col_resize()
            })
            .when(self.terminal_resizing, |d| d.cursor_row_resize())
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_global_keys))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _ev: &MouseUpEvent, _win, cx| {
                    let mut changed = false;
                    if this.sidebar_resizing || this.terminal_resizing || this.dock_resizing {
                        this.sidebar_resizing = false;
                        this.terminal_resizing = false;
                        this.dock_resizing = false;
                        this.store.mark_dirty();
                        changed = true;
                    }
                    if this.pinned_drag_id.take().is_some()
                        || this.pinned_drag_target.take().is_some()
                    {
                        changed = true;
                    }
                    this.threed.drag = None;
                    if changed {
                        cx.notify();
                    }
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _ev: &MouseUpEvent, _win, cx| {
                    let mut changed = false;
                    if this.sidebar_resizing || this.terminal_resizing || this.dock_resizing {
                        this.sidebar_resizing = false;
                        this.terminal_resizing = false;
                        this.dock_resizing = false;
                        this.store.mark_dirty();
                        changed = true;
                    }
                    if this.pinned_drag_id.take().is_some()
                        || this.pinned_drag_target.take().is_some()
                    {
                        changed = true;
                    }
                    this.threed.drag = None;
                    if changed {
                        cx.notify();
                    }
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
                            cx.notify();
                        },
                    ))
                    .on_drag_move(cx.listener(
                        |this, ev: &DragMoveEvent<dock::DockResizeDrag>, window, cx| {
                            cx.set_active_drag_cursor_style(CursorStyle::ResizeLeftRight, window);
                            let scale = this
                                .cli_scale_override
                                .unwrap_or_else(|| cx.text_scale_factor())
                                .clamp(0.75, 3.0);
                            let body_w: f32 = ev.bounds.size.width.into();
                            let rel_x: f32 = (ev.event.position.x - ev.bounds.origin.x).into();
                            let right_edge: f32 =
                                (ev.bounds.origin.x + ev.bounds.size.width).into();
                            let mouse_x: f32 = ev.event.position.x.into();
                            let max_w = ((body_w / scale) * 0.55).clamp(280.0, 640.0);
                            let next_w = if this.dock_left {
                                let sb = if this.sidebar_open {
                                    this.sidebar_width + 8.0
                                } else {
                                    0.0
                                };
                                ((rel_x / scale) - sb - 12.0).clamp(240.0, max_w)
                            } else {
                                ((right_edge - mouse_x) / scale - 12.0).clamp(240.0, max_w)
                            };
                            this.dock_width = next_w;
                            this.dock_maximized = false;
                            this.dock_resizing = true;
                            cx.notify();
                        },
                    ))
                    .child(sidebar::render_sidebar(self, cx))
                    .when(self.dock_left, |d| d.child(dock::render_dock(self, cx)))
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
                                    this.store.data.settings.terminal_height =
                                        Some(this.terminal_height);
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
                    .when(!self.dock_left, |d| d.child(dock::render_dock(self, cx))),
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
            .child(render_fallback_dialog(self, cx))
            .child(tabs::render_process_modal(self, cx))
            .child(render_lightbox_modal(self, cx))
            .child(render_settings_modal(self, cx))
            .child(render_command_palette(self, cx))
            .when_some(self.store.toast.clone(), |d, toast| {
                let (tone_color, tone_icon) = match toast.tone {
                    ToastTone::Ok => (theme.ok, "circle-check"),
                    ToastTone::Warn => (theme.warn, "triangle-alert"),
                    ToastTone::Bad => (theme.bad, "circle-alert"),
                    ToastTone::Info => (theme.accent, "info"),
                };
                d.child(
                    div().absolute().top(em(54.0)).right(em(16.0)).child(pop_in(
                        ("toast-banner", self.toast_seq),
                        island_float(&theme)
                            .max_w(em(420.0))
                            .px(em(12.0))
                            .py(em(8.5))
                            .border_color(with_alpha(tone_color, 0.45))
                            .flex()
                            .items_center()
                            .gap(em(9.0))
                            .child(icon(tone_icon, 14.5, tone_color))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(em(12.5))
                                    .text_color(theme.text)
                                    .child(SharedString::from(toast.message)),
                            )
                            .when_some(toast.undo_label, |row, undo_text| {
                                let undo_action = toast.undo_action.clone();
                                row.child(
                                    btn_ghost(&theme)
                                        .id("toast-undo-btn")
                                        .text_color(theme.accent)
                                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                                            match undo_action.as_ref() {
                                                Some(ToastUndoAction::CompactChat(sid)) => {
                                                    this.undo_compact(sid, cx);
                                                    this.dismiss_toast(cx);
                                                }
                                                _ => this.undo_delete_chat(cx),
                                            }
                                        }))
                                        .child(icon("undo-2", 12.0, theme.accent))
                                        .child(SharedString::from(undo_text)),
                                )
                            })
                            .child(
                                icon_btn(&theme, 22.0)
                                    .id("toast-dismiss-btn")
                                    .tooltip(simple_tooltip(
                                        theme,
                                        tr(self.lang, "Schließen"),
                                        None,
                                    ))
                                    .on_click(cx.listener(|this, _ev, _win, cx| {
                                        this.dismiss_toast(cx);
                                    }))
                                    .child(icon_for_btn("x", 12.0, &theme)),
                            ),
                    )),
                )
            });

        frame::wrap_window_frame(&theme, window, content.into_any_element())
    }
}

impl Drop for QuorumApp {
    fn drop(&mut self) {
        if self.window_geometry_dirty_since.take().is_some() {
            window_state::save_main_window_geometry(self.window_geometry);
        }
    }
}

fn route_direction(from: Route, to: Route) -> i8 {
    let slot = |r: Route| -> Option<i8> {
        match r {
            Route::Chat => Some(0),
            Route::Conversation => Some(1),
            Route::ThreeD => Some(2),
            Route::Remote => Some(3),
            _ => None,
        }
    };
    match (slot(from), slot(to)) {
        (Some(a), Some(b)) if b > a => 1,
        (Some(a), Some(b)) if b < a => -1,
        _ => 0,
    }
}
