use super::QuorumApp;
use crate::i18n::{Lang, tr};
use crate::state::store::{DockPanel, Route, SettingsTab, ToastTone};
use crate::theme::{ThemeMode, em, with_alpha};
use crate::ui::brand::provider_dot;
use crate::ui::icons::icon;
use crate::ui::motion::{backdrop_in, pop_in, smooth_scroll_y};
use crate::ui::primitives::{island_float, kbd_chip};
use gpui::{
    AnyElement, Context, Focusable, FontWeight, MouseButton, SharedString, Window, div, prelude::*,
};

#[derive(Clone, Debug)]
pub enum PaletteAction {
    NewChat,
    NewTab,
    ReopenClosedTab,
    DuplicateChat,
    RenameActiveChat,
    CopyLastReply,
    ChatSearch,
    OpenModelPicker,
    ToggleSidebar,
    ToggleTerminal,
    ToggleTheme,
    ToggleDock(DockPanel),
    OpenRoute(Route),
    OpenSettings(SettingsTab),
    CompactChat,
    ExportChatMarkdown,
    ExportWorkspaceZip,
    ToggleGoalMode,
    StopGoal,
    HideToTray,
    QuitApp,
    SelectChat(String),
}

#[derive(Clone, Debug)]
pub struct PaletteItem {
    pub id: SharedString,
    pub label: SharedString,
    pub subtitle: SharedString,
    pub icon_name: &'static str,
    pub provider_dot_id: Option<String>,
    pub shortcut: Option<&'static str>,
    pub action: PaletteAction,
}

pub fn build_palette_items_for_query(app: &QuorumApp, raw_query: &str) -> Vec<PaletteItem> {
    let tokens: Vec<String> = raw_query
        .split_whitespace()
        .map(str::to_lowercase)
        .filter(|t| !t.is_empty())
        .collect();
    let lang = app.lang;

    let mut commands = vec![
        PaletteItem {
            id: "cmd-new-chat".into(),
            label: tr(lang, "Neuer Chat").into(),
            subtitle: tr(lang, "Neue Unterhaltung im aktuellen Tab starten").into(),
            icon_name: "plus",
            provider_dot_id: None,
            shortcut: Some("Ctrl+N"),
            action: PaletteAction::NewChat,
        },
        PaletteItem {
            id: "cmd-new-tab".into(),
            label: tr(lang, "Neuer Chat-Tab").into(),
            subtitle: tr(lang, "Neuen Chat in eigenem Tab öffnen").into(),
            icon_name: "panel-top",
            provider_dot_id: None,
            shortcut: Some("Ctrl+T"),
            action: PaletteAction::NewTab,
        },
        PaletteItem {
            id: "cmd-reopen-tab".into(),
            label: tr(lang, "Geschlossenen Tab wiederherstellen").into(),
            subtitle: tr(lang, "Zuletzt geschlossenen Chat-Tab erneut öffnen").into(),
            icon_name: "undo-2",
            provider_dot_id: None,
            shortcut: Some("Ctrl+Shift+T"),
            action: PaletteAction::ReopenClosedTab,
        },
        PaletteItem {
            id: "cmd-chat-search".into(),
            label: tr(lang, "Im Chat suchen").into(),
            subtitle: tr(lang, "Nachrichten, Gedanken und Tool-Ausgaben durchsuchen").into(),
            icon_name: "search",
            provider_dot_id: None,
            shortcut: Some("Ctrl+Shift+F"),
            action: PaletteAction::ChatSearch,
        },
        PaletteItem {
            id: "cmd-copy-last".into(),
            label: tr(lang, "Letzte Antwort kopieren").into(),
            subtitle: tr(lang, "Neueste KI-Antwort als Markdown kopieren").into(),
            icon_name: "copy",
            provider_dot_id: None,
            shortcut: Some("Ctrl+Shift+C"),
            action: PaletteAction::CopyLastReply,
        },
        PaletteItem {
            id: "cmd-duplicate-chat".into(),
            label: tr(lang, "Aktiven Chat duplizieren / forken").into(),
            subtitle: tr(lang, "Unabhängige Kopie des Verlaufs in neuem Tab öffnen").into(),
            icon_name: "git-branch",
            provider_dot_id: None,
            shortcut: None,
            action: PaletteAction::DuplicateChat,
        },
        PaletteItem {
            id: "cmd-rename-chat".into(),
            label: tr(lang, "Aktiven Chat umbenennen").into(),
            subtitle: tr(lang, "Titel direkt in der Seitenleiste bearbeiten").into(),
            icon_name: "pencil",
            provider_dot_id: None,
            shortcut: Some("F2"),
            action: PaletteAction::RenameActiveChat,
        },
        PaletteItem {
            id: "cmd-model-picker".into(),
            label: tr(lang, "Modell wechseln").into(),
            subtitle: tr(lang, "Modell-Auswahl für den aktiven Chat öffnen").into(),
            icon_name: "sparkles",
            provider_dot_id: None,
            shortcut: Some("Ctrl+M"),
            action: PaletteAction::OpenModelPicker,
        },
        PaletteItem {
            id: "cmd-toggle-terminal".into(),
            label: tr(lang, "Terminal umschalten").into(),
            subtitle: tr(lang, "Integriertes PTY-Terminal ein- oder ausblenden").into(),
            icon_name: "terminal",
            provider_dot_id: None,
            shortcut: Some("Ctrl+`"),
            action: PaletteAction::ToggleTerminal,
        },
        PaletteItem {
            id: "cmd-toggle-sidebar".into(),
            label: tr(lang, "Seitenleiste umschalten").into(),
            subtitle: tr(lang, "Chat-Liste ein- oder ausblenden").into(),
            icon_name: "panel-left",
            provider_dot_id: None,
            shortcut: Some("Ctrl+B"),
            action: PaletteAction::ToggleSidebar,
        },
        PaletteItem {
            id: "cmd-toggle-theme".into(),
            label: tr(lang, "Farbschema wechseln").into(),
            subtitle: if app.theme.mode == ThemeMode::Light {
                tr(lang, "Zu Dunkel wechseln").into()
            } else {
                tr(lang, "Zu Hell wechseln").into()
            },
            icon_name: if app.theme.mode == ThemeMode::Light {
                "moon"
            } else {
                "sun"
            },
            provider_dot_id: None,
            shortcut: None,
            action: PaletteAction::ToggleTheme,
        },
        PaletteItem {
            id: "cmd-compact".into(),
            label: tr(lang, "Kontext kompaktieren").into(),
            subtitle: tr(lang, "Ältere Chat-Nachrichten zusammenfassen").into(),
            icon_name: "fold-vertical",
            provider_dot_id: None,
            shortcut: None,
            action: PaletteAction::CompactChat,
        },
        PaletteItem {
            id: "cmd-export-md".into(),
            label: tr(lang, "Chat als Markdown kopieren").into(),
            subtitle: tr(
                lang,
                "Gesamten Verlauf formatiert in die Zwischenablage kopieren",
            )
            .into(),
            icon_name: "copy",
            provider_dot_id: None,
            shortcut: None,
            action: PaletteAction::ExportChatMarkdown,
        },
        PaletteItem {
            id: "cmd-export-zip".into(),
            label: tr(lang, "Workspace als ZIP exportieren (Sandbox)").into(),
            subtitle: tr(lang, "Isoliertes .zip-Archiv in .quorum/exports erstellen").into(),
            icon_name: "folder-archive",
            provider_dot_id: None,
            shortcut: None,
            action: PaletteAction::ExportWorkspaceZip,
        },
        PaletteItem {
            id: "cmd-toggle-goal".into(),
            label: tr(lang, "Zielmodus umschalten (/goal)").into(),
            subtitle: tr(
                lang,
                "KI arbeitet autonom weiter, bis das genaue Ziel erreicht ist",
            )
            .into(),
            icon_name: "flag",
            provider_dot_id: None,
            shortcut: None,
            action: PaletteAction::ToggleGoalMode,
        },
        PaletteItem {
            id: "cmd-stop-goal".into(),
            label: tr(lang, "Aktives Ziel stoppen").into(),
            subtitle: tr(lang, "Laufende Ziel-Schleife im aktuellen Chat anhalten").into(),
            icon_name: "square",
            provider_dot_id: None,
            shortcut: None,
            action: PaletteAction::StopGoal,
        },
        PaletteItem {
            id: "cmd-dock-files".into(),
            label: tr(lang, "Dock: Dateien").into(),
            subtitle: tr(lang, "Projektdateien im Seitenpanel öffnen").into(),
            icon_name: "files",
            provider_dot_id: None,
            shortcut: None,
            action: PaletteAction::ToggleDock(DockPanel::Files),
        },
        PaletteItem {
            id: "cmd-dock-agents".into(),
            label: tr(lang, "Dock: Agenten & Swarm").into(),
            subtitle: tr(
                lang,
                "Swarm-Worker, Subagenten und Werkzeug-Aufrufe anzeigen",
            )
            .into(),
            icon_name: "bot",
            provider_dot_id: None,
            shortcut: Some("Ctrl+Shift+A"),
            action: PaletteAction::ToggleDock(DockPanel::Agents),
        },
        PaletteItem {
            id: "cmd-dock-changes".into(),
            label: tr(lang, "Dock: Git-Änderungen").into(),
            subtitle: tr(lang, "Arbeitsbaum und Diff im Seitenpanel anzeigen").into(),
            icon_name: "git-compare",
            provider_dot_id: None,
            shortcut: None,
            action: PaletteAction::ToggleDock(DockPanel::Changes),
        },
        PaletteItem {
            id: "cmd-route-conversation".into(),
            label: tr(lang, "KI-Diskussion öffnen").into(),
            subtitle: tr(
                lang,
                "Mehrere KI-Modelle über ein Thema diskutieren & Markdown erstellen lassen",
            )
            .into(),
            icon_name: "messages-square",
            provider_dot_id: None,
            shortcut: None,
            action: PaletteAction::OpenRoute(Route::Conversation),
        },
        PaletteItem {
            id: "cmd-route-threed".into(),
            label: tr(lang, "3D Studio öffnen").into(),
            subtitle: tr(lang, "3D-Modelle generieren und inspizieren").into(),
            icon_name: "cuboid",
            provider_dot_id: None,
            shortcut: None,
            action: PaletteAction::OpenRoute(Route::ThreeD),
        },
        PaletteItem {
            id: "cmd-route-remote".into(),
            label: tr(lang, "Quorum Remote öffnen").into(),
            subtitle: tr(lang, "Mit entferntem Host verbinden oder Host verwalten").into(),
            icon_name: "smartphone",
            provider_dot_id: None,
            shortcut: None,
            action: PaletteAction::OpenRoute(Route::Remote),
        },
        PaletteItem {
            id: "cmd-route-workflows".into(),
            label: tr(lang, "Workflows öffnen").into(),
            subtitle: tr(lang, "Automatisierte LLM-Pipelines verwalten").into(),
            icon_name: "workflow",
            provider_dot_id: None,
            shortcut: None,
            action: PaletteAction::OpenRoute(Route::Workflows),
        },
        PaletteItem {
            id: "cmd-route-models".into(),
            label: tr(lang, "Lokale Modelle öffnen").into(),
            subtitle: tr(lang, "Python-Runtime & HuggingFace-Modelle").into(),
            icon_name: "cpu",
            provider_dot_id: None,
            shortcut: None,
            action: PaletteAction::OpenRoute(Route::Models),
        },
        PaletteItem {
            id: "cmd-route-tools".into(),
            label: tr(lang, "CLI-Werkzeuge öffnen").into(),
            subtitle: tr(lang, "CLI-Befehle direkt ausführen").into(),
            icon_name: "wrench",
            provider_dot_id: None,
            shortcut: None,
            action: PaletteAction::OpenRoute(Route::Tools),
        },
        PaletteItem {
            id: "cmd-settings-general".into(),
            label: tr(lang, "Einstellungen öffnen").into(),
            subtitle: tr(
                lang,
                "Allgemein, Aussehen, Anbieter, Terminal, Remote, Nutzung, Updates",
            )
            .into(),
            icon_name: "settings",
            provider_dot_id: None,
            shortcut: Some("Ctrl+,"),
            action: PaletteAction::OpenSettings(SettingsTab::General),
        },
        PaletteItem {
            id: "cmd-settings-appearance".into(),
            label: tr(lang, "Aussehen anpassen").into(),
            subtitle: tr(
                lang,
                "Farbschema, Paletten, Akzentfarbe, Schriftarten, Dichte und Zoom",
            )
            .into(),
            icon_name: "palette",
            provider_dot_id: None,
            shortcut: None,
            action: PaletteAction::OpenSettings(SettingsTab::Appearance),
        },
        PaletteItem {
            id: "cmd-settings-global-prompt".into(),
            label: tr(lang, "Globaler System-Prompt").into(),
            subtitle: tr(lang, "Chat-Einstellungen und globalen System-Prompt öffnen").into(),
            icon_name: "globe",
            provider_dot_id: None,
            shortcut: None,
            action: PaletteAction::OpenSettings(SettingsTab::Chat),
        },
        PaletteItem {
            id: "cmd-settings-providers".into(),
            label: tr(lang, "Anbieter-Einstellungen").into(),
            subtitle: tr(
                lang,
                "Standardmodelle, Prompts und Modi je Anbieter anpassen",
            )
            .into(),
            icon_name: "sliders-horizontal",
            provider_dot_id: None,
            shortcut: None,
            action: PaletteAction::OpenSettings(SettingsTab::Providers),
        },
        PaletteItem {
            id: "cmd-settings-security".into(),
            label: tr(lang, "Sicherheit, Docker & CodeArt").into(),
            subtitle: tr(
                lang,
                "KI-Agenten dockerizen, 4 Zugriffsmodi und Experimental CodeArt konfigurieren",
            )
            .into(),
            icon_name: "shield",
            provider_dot_id: None,
            shortcut: None,
            action: PaletteAction::OpenSettings(SettingsTab::Security),
        },
        PaletteItem {
            id: "cmd-settings-usage".into(),
            label: tr(lang, "Nutzung & Limits öffnen").into(),
            subtitle: tr(lang, "Token-Statistiken und Kontingent-Limits").into(),
            icon_name: "gauge",
            provider_dot_id: None,
            shortcut: None,
            action: PaletteAction::OpenSettings(SettingsTab::Usage),
        },
        PaletteItem {
            id: "cmd-settings-updates".into(),
            label: tr(lang, "Updates prüfen").into(),
            subtitle: tr(lang, "Kanal wählen und nach neuen Releases suchen").into(),
            icon_name: "download",
            provider_dot_id: None,
            shortcut: None,
            action: PaletteAction::OpenSettings(SettingsTab::Updates),
        },
        PaletteItem {
            id: "cmd-hide-to-tray".into(),
            label: tr(lang, "In den Tray ausblenden").into(),
            subtitle: tr(
                lang,
                "Fenster schließen und Quorum im Hintergrund weiterführen",
            )
            .into(),
            icon_name: "minimize-2",
            provider_dot_id: None,
            shortcut: None,
            action: PaletteAction::HideToTray,
        },
        PaletteItem {
            id: "cmd-quit-app".into(),
            label: tr(lang, "Quorum beenden").into(),
            subtitle: tr(lang, "Fenster, Tray-Symbol und Hintergrunddienst beenden").into(),
            icon_name: "circle-x",
            provider_dot_id: None,
            shortcut: Some("Ctrl+Q"),
            action: PaletteAction::QuitApp,
        },
    ];

    // Search across all chats when a query is typed so older sessions are always reachable via Ctrl+K.
    let session_iter: Box<dyn Iterator<Item = &crate::state::models::SharedSession>> =
        if tokens.is_empty() {
            Box::new(app.store.data.sessions.iter().take(20))
        } else {
            Box::new(app.store.data.sessions.iter())
        };
    for session in session_iter {
        commands.push(PaletteItem {
            id: SharedString::from(format!("chat-{}", session.id)),
            label: SharedString::from(session.title.clone()),
            subtitle: SharedString::from(format!("{} · {}", session.provider, session.cwd)),
            icon_name: "message-square",
            provider_dot_id: Some(session.provider.clone()),
            shortcut: None,
            action: PaletteAction::SelectChat(session.id.clone()),
        });
    }

    if tokens.is_empty() {
        return commands.into_iter().take(16).collect();
    }

    commands
        .into_iter()
        .filter(|item| {
            let hay = format!(
                "{} {}",
                item.label.to_lowercase(),
                item.subtitle.to_lowercase()
            );
            tokens.iter().all(|tok| hay.contains(tok))
        })
        .take(20)
        .collect()
}

impl QuorumApp {
    pub fn open_command_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.clear_composer_popover_flags();
        self.panels_menu_open = false;
        self.sidebar_view_menu_open = false;
        self.tools_menu_open = false;
        self.palette_open = true;
        self.palette_selected = 0;
        self.palette_search.update(cx, |i, cx| i.clear(cx));
        let focus = self.palette_search.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        cx.notify();
    }

    pub fn close_command_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.palette_open {
            return;
        }
        self.palette_open = false;
        self.palette_selected = 0;
        self.focus_composer(window, cx);
        cx.notify();
    }

    pub fn execute_palette_action(
        &mut self,
        action: PaletteAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.palette_open = false;
        self.palette_selected = 0;
        match action {
            PaletteAction::NewChat => {
                self.new_chat(None, None, cx);
                self.focus_composer(window, cx);
            }
            PaletteAction::NewTab => {
                self.new_chat_in_tab(None, None, cx);
                self.focus_composer(window, cx);
            }
            PaletteAction::ReopenClosedTab => {
                self.reopen_closed_tab(cx);
                self.focus_composer(window, cx);
            }
            PaletteAction::DuplicateChat => {
                self.duplicate_active_chat(cx);
                self.focus_composer(window, cx);
            }
            PaletteAction::RenameActiveChat => {
                if let Some(sid) = self.store.active_session_id.clone() {
                    if !self.sidebar_open {
                        self.toggle_sidebar(cx);
                    }
                    self.start_chat_rename(&sid, window, cx);
                }
            }
            PaletteAction::CopyLastReply => {
                self.copy_last_assistant_reply(cx);
                self.focus_composer(window, cx);
            }
            PaletteAction::ChatSearch => {
                if self.store.route != Route::Chat {
                    self.navigate(Route::Chat, cx);
                }
                self.open_chat_search(window, cx);
            }
            PaletteAction::OpenModelPicker => {
                if !matches!(self.store.route, Route::Chat | Route::ThreeD) {
                    self.navigate(Route::Chat, cx);
                }
                self.open_model_picker(window, cx);
            }
            PaletteAction::ToggleSidebar => self.toggle_sidebar(cx),
            PaletteAction::ToggleTerminal => {
                if self.store.route != Route::Chat {
                    self.navigate(Route::Chat, cx);
                }
                self.toggle_terminal(window, cx);
            }
            PaletteAction::ToggleTheme => {
                let next = if self.theme.mode == ThemeMode::Light {
                    "dark"
                } else {
                    "light"
                };
                self.set_theme_mode(next, cx);
            }
            PaletteAction::ToggleDock(panel) => {
                if self.store.route != Route::Chat {
                    self.navigate(Route::Chat, cx);
                }
                self.toggle_dock(panel, cx);
            }
            PaletteAction::OpenRoute(route) => self.navigate(route, cx),
            PaletteAction::OpenSettings(tab) => {
                self.open_settings(tab, cx);
                let focus = self.settings_search.read(cx).focus_handle(cx);
                window.focus(&focus, cx);
            }
            PaletteAction::CompactChat => self.compact_active_chat(cx),
            PaletteAction::ExportChatMarkdown => self.export_active_chat_markdown(cx),
            PaletteAction::ExportWorkspaceZip => self.export_workspace_zip(cx),
            PaletteAction::ToggleGoalMode => {
                self.goal_mode_armed = !self.goal_mode_armed;
                let msg = if self.goal_mode_armed {
                    "Zielmodus bereit: nächste Nachricht startet die Ziel-Schleife."
                } else {
                    "Zielmodus deaktiviert."
                };
                self.set_toast_tone(msg, ToastTone::Info, cx);
                self.focus_composer(window, cx);
            }
            PaletteAction::StopGoal => {
                if let Some(sid) = self.store.active_session_id.clone() {
                    self.stop_goal_in_session(&sid, cx);
                }
            }
            PaletteAction::HideToTray => {
                let status = crate::shell::tray::tray_status_for(
                    cx,
                    self.store.data.settings.close_to_tray.unwrap_or(true),
                );
                if status.tray_active && status.tray_host_available {
                    cx.defer(crate::shell::tray::hide_main_window_to_tray);
                } else {
                    self.set_toast_tone(
                        tr(self.lang, "System-Tray ist aktuell nicht aktiv."),
                        ToastTone::Warn,
                        cx,
                    );
                }
            }
            PaletteAction::QuitApp => {
                cx.defer(crate::shell::tray::quit_application);
            }
            PaletteAction::SelectChat(id) => {
                self.select_chat(&id, false, cx);
                self.focus_composer(window, cx);
            }
        }
    }

    pub fn move_palette_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        let query = self.palette_search.read(cx).text().to_owned();
        let count = build_palette_items_for_query(self, &query).len();
        if count == 0 {
            self.palette_selected = 0;
            return;
        }
        let next = (self.palette_selected as isize + delta).rem_euclid(count as isize) as usize;
        self.palette_selected = next;
        cx.notify();
    }

    pub fn submit_palette_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let query = self.palette_search.read(cx).text().to_owned();
        let items = build_palette_items_for_query(self, &query);
        let Some(chosen) = items.get(self.palette_selected).or_else(|| items.first()) else {
            self.close_command_palette(window, cx);
            return;
        };
        self.execute_palette_action(chosen.action.clone(), window, cx);
    }
}

pub fn render_command_palette(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    if !app.palette_open {
        return div().into_any_element();
    }
    let theme = &app.theme;
    let lang = app.lang;
    let query = app.palette_search.read(cx).text().to_owned();
    let items = build_palette_items_for_query(app, &query);
    let selected = app.palette_selected.min(items.len().saturating_sub(1));

    let hint_nav = if lang == Lang::En {
        "↑↓ Navigate · ↵ Run · Esc Close"
    } else {
        "↑↓ Navigieren · ↵ Ausführen · Esc Schließen"
    };

    backdrop_in(
        "palette-backdrop",
        div()
            .id("palette-overlay")
            .absolute()
            .inset_0()
            .occlude()
            .bg(with_alpha(theme.shadow_color, 0.55))
            .flex()
            .justify_center()
            .items_start()
            .pt(em(76.0))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _ev, win, cx| this.close_command_palette(win, cx)),
            )
            .child(pop_in(
                "palette-card",
                island_float(theme)
                    .w(em(560.0))
                    .max_w(gpui::relative(0.92))
                    .max_h(em(460.0))
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .w_full()
                            .px(em(14.0))
                            .py(em(10.0))
                            .border_b_1()
                            .border_color(theme.border)
                            .flex()
                            .items_center()
                            .gap(em(10.0))
                            .child(icon("search", 15.0, theme.accent))
                            .child(div().flex_1().min_w_0().child(app.palette_search.clone()))
                            .child(kbd_chip(theme, "Esc")),
                    )
                    .child(
                        smooth_scroll_y("palette-list")
                            .flex_1()
                            .min_h_0()
                            .p(em(6.0))
                            .flex()
                            .flex_col()
                            .gap(em(2.0))
                            .when(items.is_empty(), |d| {
                                d.child(
                                    div()
                                        .w_full()
                                        .py(em(28.0))
                                        .flex()
                                        .justify_center()
                                        .text_size(em(12.5))
                                        .text_color(theme.subtle)
                                        .child(tr(lang, "Keine passenden Befehle oder Chats.")),
                                )
                            })
                            .children(items.into_iter().enumerate().map(|(idx, item)| {
                                let is_sel = idx == selected;
                                let action = item.action.clone();
                                div()
                                    .id(SharedString::from(format!("pal-item-{}", item.id)))
                                    .w_full()
                                    .px(em(10.0))
                                    .py(em(7.5))
                                    .rounded(theme.radius_sm)
                                    .flex()
                                    .items_center()
                                    .gap(em(10.0))
                                    .cursor_pointer()
                                    .when(is_sel, |d| {
                                        d.bg(theme.active)
                                            .border_1()
                                            .border_color(with_alpha(theme.accent, 0.45))
                                    })
                                    .when(!is_sel, |d| {
                                        d.border_1()
                                            .border_color(gpui::transparent_black())
                                            .hover(|s| s.bg(theme.hover))
                                    })
                                    .on_click(cx.listener(move |this, _ev, win, cx| {
                                        this.execute_palette_action(action.clone(), win, cx);
                                    }))
                                    .child(if let Some(pid) = item.provider_dot_id.as_deref() {
                                        div()
                                            .w(em(16.0))
                                            .flex()
                                            .justify_center()
                                            .child(provider_dot(pid, 7.5))
                                            .into_any_element()
                                    } else {
                                        icon(
                                            item.icon_name,
                                            14.0,
                                            if is_sel { theme.accent } else { theme.muted },
                                        )
                                    })
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .flex()
                                            .flex_col()
                                            .gap(em(1.0))
                                            .child(
                                                div()
                                                    .truncate()
                                                    .text_size(em(13.0))
                                                    .font_weight(if is_sel {
                                                        FontWeight::MEDIUM
                                                    } else {
                                                        FontWeight::NORMAL
                                                    })
                                                    .text_color(theme.text)
                                                    .child(item.label),
                                            )
                                            .child(
                                                div()
                                                    .truncate()
                                                    .text_size(em(11.0))
                                                    .text_color(theme.subtle)
                                                    .child(item.subtitle),
                                            ),
                                    )
                                    .when_some(item.shortcut, |d, sc| d.child(kbd_chip(theme, sc)))
                            })),
                    )
                    .child(
                        div()
                            .w_full()
                            .px(em(12.0))
                            .py(em(6.5))
                            .border_t_1()
                            .border_color(theme.border)
                            .bg(with_alpha(theme.base, 0.45))
                            .flex()
                            .items_center()
                            .justify_between()
                            .text_size(em(11.0))
                            .text_color(theme.subtle)
                            .child(hint_nav)
                            .child("Ctrl+K"),
                    ),
            )),
    )
    .into_any_element()
}
