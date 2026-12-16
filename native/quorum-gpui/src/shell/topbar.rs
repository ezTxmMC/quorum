use crate::app::QuorumApp;
use crate::i18n::tr;
use crate::state::remote_client::RemoteClientStatus;
use crate::state::store::{DockPanel, Route, SettingsTab, short_path};
use crate::theme::{rgb_u32, with_alpha};
use crate::ui::brand::quorum_logo;
use crate::ui::primitives::{btn_ghost, island, status_dot};
use gpui::{
    AnyElement, Context, FontWeight, MouseButton, MouseDownEvent, SharedString, Window, div,
    prelude::*, px,
};

pub fn render_topbar(
    app: &QuorumApp,
    window: &mut Window,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;
    let is_chat = app.store.route == Route::Chat;
    let is_maximized = window.is_maximized();

    let active_mode = match app.store.route {
        Route::ThreeD => "3d",
        Route::Remote => "remote",
        _ => "chat",
    };

    let remote_tone = if !app.store.remote_host.pending_pairs.is_empty()
        || matches!(
            app.remote_ui.client_status,
            RemoteClientStatus::PendingConfirm { .. }
        ) {
        Some(theme.warn)
    } else if !app.store.remote_host.clients.is_empty()
        || matches!(
            app.remote_ui.client_status,
            RemoteClientStatus::Connected { .. }
        )
    {
        Some(theme.ok)
    } else {
        None
    };

    let header_session = app.store.active_session().map(|s| {
        (
            s.title.clone(),
            short_path(&s.cwd),
            s.options
                .model
                .clone()
                .unwrap_or_else(|| s.provider.clone()),
        )
    });

    let terminal_open = app
        .store
        .active_session_id
        .as_ref()
        .and_then(|id| app.store.terminal_by_chat.get(id))
        .is_some_and(|t| t.open);

    island(theme)
        .h(px(42.0))
        .w_full()
        .px(px(10.0))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        .flex_shrink_0()
        .on_mouse_down(MouseButton::Left, |_ev: &MouseDownEvent, win, _cx| {
            win.start_window_move();
        })
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .on_mouse_down(MouseButton::Left, |_ev, _win, cx| cx.stop_propagation())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(7.0))
                        .pr(px(4.0))
                        .child(quorum_logo(20.0))
                        .child(
                            div()
                                .text_size(px(13.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text)
                                .child("Quorum"),
                        ),
                )
                .child(
                    btn_ghost(theme)
                        .id("topbar-sidebar-toggle")
                        .px(px(7.0))
                        .py(px(4.0))
                        .bg(if app.sidebar_open {
                            theme.surface
                        } else {
                            gpui::transparent_black()
                        })
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            this.toggle_sidebar(cx);
                        }))
                        .child("☰"),
                )
                .child(render_mode_slider(active_mode, remote_tone, app, cx)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .justify_center()
                .gap(px(8.0))
                .when(is_chat, |d| {
                    if let Some((title, folder, _model)) = header_session {
                        d.child(
                            div()
                                .text_size(px(12.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.text)
                                .truncate()
                                .max_w(px(340.0))
                                .child(SharedString::from(title)),
                        )
                        .when(!folder.is_empty(), |row| {
                            row.child(
                                div()
                                    .px(px(7.0))
                                    .py(px(2.0))
                                    .rounded_full()
                                    .bg(theme.surface)
                                    .border_1()
                                    .border_color(theme.border)
                                    .text_size(px(11.0))
                                    .text_color(theme.subtle)
                                    .truncate()
                                    .max_w(px(160.0))
                                    .child(SharedString::from(folder)),
                            )
                        })
                    } else {
                        d
                    }
                })
                .when(app.store.route == Route::Workflows, |d| {
                    d.child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.text)
                            .child(tr(lang, "Workflows")),
                    )
                })
                .when(app.store.route == Route::Models, |d| {
                    d.child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.text)
                            .child(tr(lang, "Modelle")),
                    )
                })
                .when(app.store.route == Route::Tools, |d| {
                    d.child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.text)
                            .child(tr(lang, "CLI-Werkzeuge")),
                    )
                }),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(4.0))
                .on_mouse_down(MouseButton::Left, |_ev, _win, cx| cx.stop_propagation())
                .when(is_chat, |d| {
                    d.child(dock_toggle_btn(
                        "dock-files",
                        tr(lang, "Ordner"),
                        app.store.active_dock == Some(DockPanel::Files),
                        app,
                        DockPanel::Files,
                        cx,
                    ))
                    .child(dock_toggle_btn(
                        "dock-agents",
                        "Agenten",
                        app.store.active_dock == Some(DockPanel::Agents),
                        app,
                        DockPanel::Agents,
                        cx,
                    ))
                    .child(dock_toggle_btn(
                        "dock-changes",
                        tr(lang, "Änderungen"),
                        app.store.active_dock == Some(DockPanel::Changes),
                        app,
                        DockPanel::Changes,
                        cx,
                    ))
                    .child(
                        btn_ghost(theme)
                            .id("topbar-terminal-toggle")
                            .bg(if terminal_open {
                                theme.accent_soft
                            } else {
                                gpui::transparent_black()
                            })
                            .text_color(if terminal_open {
                                theme.accent
                            } else {
                                theme.muted
                            })
                            .on_click(cx.listener(|this, _ev, _win, cx| {
                                this.toggle_terminal(cx);
                            }))
                            .child(">_"),
                    )
                    .child(
                        btn_ghost(theme)
                            .id("topbar-options-toggle")
                            .bg(if app.store.options_open {
                                theme.accent_soft
                            } else {
                                gpui::transparent_black()
                            })
                            .text_color(if app.store.options_open {
                                theme.accent
                            } else {
                                theme.muted
                            })
                            .on_click(cx.listener(|this, _ev, _win, cx| {
                                this.store.options_open = !this.store.options_open;
                                cx.notify();
                            }))
                            .child("Optionen"),
                    )
                })
                .child(
                    btn_ghost(theme)
                        .id("topbar-settings")
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            this.open_settings(SettingsTab::General, cx);
                        }))
                        .child("⚙"),
                )
                .child(
                    div()
                        .ml(px(4.0))
                        .pl(px(6.0))
                        .border_l_1()
                        .border_color(theme.border)
                        .flex()
                        .items_center()
                        .gap(px(2.0))
                        .child(window_btn(
                            "win-min",
                            "−",
                            theme,
                            false,
                            |_ev, win, _cx| {
                                win.minimize_window();
                            },
                        ))
                        .child(window_btn(
                            "win-max",
                            if is_maximized { "❐" } else { "□" },
                            theme,
                            false,
                            |_ev, win, _cx| {
                                win.zoom_window();
                            },
                        ))
                        .child(window_btn(
                            "win-close",
                            "✕",
                            theme,
                            true,
                            |_ev, win, _cx| {
                                win.remove_window();
                            },
                        )),
                ),
        )
        .into_any_element()
}

fn render_mode_slider(
    active_mode: &str,
    remote_tone: Option<gpui::Hsla>,
    app: &QuorumApp,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let modes = [
        ("chat", "Chat", Route::Chat),
        ("3d", "3D", Route::ThreeD),
        ("remote", "Remote", Route::Remote),
    ];
    div()
        .h(px(28.0))
        .p(px(2.0))
        .rounded_full()
        .bg(theme.surface)
        .border_1()
        .border_color(theme.border)
        .flex()
        .items_center()
        .gap(px(2.0))
        .children(modes.into_iter().map(|(id, label, route)| {
            let selected = id == active_mode;
            div()
                .id(SharedString::from(format!("mode-slider-{id}")))
                .w(px(72.0))
                .h_full()
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .gap(px(5.0))
                .cursor_pointer()
                .text_size(px(11.5))
                .font_weight(if selected {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                })
                .bg(if selected {
                    theme.overlay
                } else {
                    gpui::transparent_black()
                })
                .when(selected, |d| d.border_1().border_color(theme.border_strong))
                .text_color(if selected { theme.text } else { theme.subtle })
                .hover(|s| s.text_color(theme.text))
                .on_click(cx.listener(move |this, _ev, _win, cx| {
                    this.navigate(route, cx);
                }))
                .child(label)
                .when(id == "remote" && remote_tone.is_some(), |d| {
                    if let Some(tone) = remote_tone {
                        d.child(status_dot(tone, px(6.0)))
                    } else {
                        d
                    }
                })
        }))
        .into_any_element()
}

fn dock_toggle_btn(
    id: &'static str,
    label: &'static str,
    active: bool,
    app: &QuorumApp,
    panel: DockPanel,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    btn_ghost(theme)
        .id(id)
        .bg(if active {
            theme.accent_soft
        } else {
            gpui::transparent_black()
        })
        .text_color(if active { theme.accent } else { theme.muted })
        .on_click(cx.listener(move |this, _ev, _win, cx| {
            this.toggle_dock(panel, cx);
        }))
        .child(label)
        .into_any_element()
}

fn window_btn(
    id: &'static str,
    symbol: &'static str,
    theme: &crate::theme::Theme,
    danger: bool,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> AnyElement {
    let hover_bg = if danger {
        rgb_u32(0xe5484d).into()
    } else {
        with_alpha(theme.hover, 0.95)
    };
    let hover_fg = if danger {
        rgb_u32(0xffffff).into()
    } else {
        theme.text
    };
    div()
        .id(id)
        .w(px(30.0))
        .h(px(26.0))
        .rounded(px(6.0))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(12.0))
        .text_color(theme.muted)
        .cursor_pointer()
        .hover(move |s| s.bg(hover_bg).text_color(hover_fg))
        .on_click(on_click)
        .child(symbol)
        .into_any_element()
}
