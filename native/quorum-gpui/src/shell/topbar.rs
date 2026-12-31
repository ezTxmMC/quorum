use crate::app::QuorumApp;
use crate::i18n::tr;
use crate::state::remote_client::RemoteClientStatus;
use crate::state::store::{DockPanel, Route, SettingsTab, ToastTone, short_path};
use crate::theme::{em, rgb_u32, with_alpha};
use crate::ui::brand::quorum_logo;
use crate::ui::icons::{icon, icon_hover};
use crate::ui::motion::{SPRING_SNAPPY, backdrop_in, pop_in, spring_scalar};
use crate::ui::primitives::{
    btn_ghost, h_divider, icon_btn, icon_btn_danger, icon_for_btn, icon_for_danger_btn,
    island_float, kbd_chip, simple_tooltip, status_dot,
};
use gpui::{
    AnimationExt, AnyElement, Context, FontWeight, MouseButton, MouseDownEvent, SharedString,
    Window, div, prelude::*,
};

const BRAND_WORDMARK_GLYPHS: [&str; 6] = ["Q", "U", "O", "R", "U", "M"];

fn render_brand_wordmark(theme: &crate::theme::Theme) -> AnyElement {
    // GPUI 0.3 has no CSS letter-spacing on Div, so explicit glyph spacing gives the titlebar
    // wordmark a bolder, slightly wider appearance alongside the Quorum mark.
    div()
        .flex()
        .items_center()
        .gap(em(2.2))
        .text_size(em(12.5))
        .font_weight(FontWeight::EXTRA_BOLD)
        .text_color(with_alpha(theme.text, 0.94))
        .children(BRAND_WORDMARK_GLYPHS.into_iter().map(|ch| div().child(ch)))
        .into_any_element()
}

pub fn render_topbar(
    app: &QuorumApp,
    window: &mut Window,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;
    let is_chat = app.store.route == Route::Chat;
    let is_remote = app.store.route == Route::Remote;
    let is_remote_chat = is_remote && app.remote_ui.is_connected_client();
    let remote_header = if is_remote_chat {
        crate::views::remote::active_remote_session_header(app)
    } else {
        None
    };
    let is_maximized = window.is_maximized();

    let active_mode = match app.store.route {
        Route::Conversation => "conversation",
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
        let has_messages = s.has_messages();
        let text_only = matches!(s.provider.as_str(), "ollama" | "local" | "api");
        (
            s.id.clone(),
            s.title.clone(),
            short_path(&s.cwd),
            has_messages,
            text_only,
        )
    });

    let terminal_open = app
        .store
        .active_session_id
        .as_ref()
        .and_then(|id| app.store.terminal_by_chat.get(id))
        .is_some_and(|t| t.open);
    let panels_active = app.panels_menu_open || app.store.active_dock.is_some();
    let fallback_badge = if is_chat {
        let fb_count = app
            .store
            .active_session()
            .map_or(app.store.data.settings.fallbacks.len(), |s| {
                crate::state::context::effective_fallbacks(s, &app.store.data.settings).len()
            });
        let lim_pct = app
            .store
            .active_session()
            .and_then(|s| s.limit.as_ref().map(|l| l.percent.round() as u32));
        Some((fb_count, lim_pct))
    } else {
        None
    };
    let agents_pill = if is_chat && app.store.active_dock != Some(DockPanel::Agents) {
        let summary = app.store.active_session_agents();
        if summary.active_count > 0 {
            let is_swarm = summary.swarm.is_some();
            let lbl = if is_swarm {
                format!("Swarm · {}", summary.active_count)
            } else if summary.active_count == 1 {
                "1 Agent".to_owned()
            } else {
                format!("{} Agenten", summary.active_count)
            };
            Some((if is_swarm { "network" } else { "bot" }, lbl, true))
        } else if let Some(ref swarm) = summary.swarm
            && !swarm.workers.is_empty()
        {
            Some(("network", format!("Swarm · {}", swarm.workers.len()), false))
        } else {
            None
        }
    } else {
        None
    };

    let update_badge = match app.store.updater.status.as_str() {
        "ready" => Some((
            tr(lang, "Update bereit").to_owned(),
            theme.ok,
            theme.ok_soft,
        )),
        "available" => Some((
            tr(lang, "Update verfügbar").to_owned(),
            theme.accent,
            theme.accent_soft,
        )),
        "downloading" => {
            let pct = app.store.updater.progress.unwrap_or(0.0).round() as u32;
            Some((format!("Update {pct}%"), theme.accent, theme.accent_soft))
        }
        "installing" => Some((
            tr(lang, "Installiert Update …").to_owned(),
            theme.warn,
            theme.warn_soft,
        )),
        _ => None,
    };

    div()
        .h(em(44.0))
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .flex_shrink_0()
        .on_mouse_down(MouseButton::Left, |ev: &MouseDownEvent, win, _cx| {
            if ev.click_count >= 2 {
                win.zoom_window();
            } else {
                win.start_window_move();
            }
        })
        .on_mouse_down(MouseButton::Right, |ev: &MouseDownEvent, win, _cx| {
            win.show_window_menu(ev.position);
        })
        .child(
            div()
                .flex()
                .items_center()
                .h_full()
                .on_mouse_down(MouseButton::Left, |_ev, _win, cx| cx.stop_propagation())
                .when(cfg!(target_os = "macos"), |d| d.child(div().w(em(72.0))))
                .when(!is_remote || is_remote_chat, |d| {
                    d.child(
                        div().pl(em(8.0)).child(
                            icon_btn(theme, 32.0)
                                .id("topbar-sidebar-toggle")
                                .tooltip(simple_tooltip(
                                    *theme,
                                    if app.sidebar_open {
                                        tr(lang, "Seitenleiste ausblenden")
                                    } else {
                                        tr(lang, "Seitenleiste einblenden")
                                    },
                                    Some("Ctrl+B"),
                                ))
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.toggle_sidebar(cx);
                                }))
                                .child(icon_for_btn(
                                    if app.sidebar_open {
                                        "panel-left-close"
                                    } else {
                                        "panel-left"
                                    },
                                    15.0,
                                    theme,
                                )),
                        ),
                    )
                })
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(em(9.0))
                        .pl(if is_remote && !is_remote_chat {
                            em(14.0)
                        } else {
                            em(8.0)
                        })
                        .pr(em(14.0))
                        .child(quorum_logo(20.0))
                        .child(render_brand_wordmark(theme)),
                )
                .child(render_mode_slider(active_mode, remote_tone, app, cx)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .px(em(12.0))
                .flex()
                .items_center()
                .justify_center()
                .when(is_chat, |d| {
                    let Some((sid, title, folder, has_messages, text_only)) = header_session else {
                        return d;
                    };
                    if has_messages {
                        return d.child(
                            div()
                                .flex()
                                .items_center()
                                .gap(em(8.0))
                                .min_w_0()
                                .on_mouse_down(MouseButton::Left, |_ev, _win, cx| {
                                    cx.stop_propagation();
                                })
                                .child(
                                    div()
                                        .id("topbar-chat-title")
                                        .px(em(6.0))
                                        .py(em(2.0))
                                        .rounded(theme.radius_sm)
                                        .text_size(em(12.0))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(theme.text)
                                        .truncate()
                                        .max_w(em(340.0))
                                        .cursor_pointer()
                                        .tooltip(simple_tooltip(
                                            *theme,
                                            tr(lang, "Klicken zum Umbenennen"),
                                            None,
                                        ))
                                        .hover(|s| s.bg(theme.hover))
                                        .on_click(cx.listener(move |this, _ev, win, cx| {
                                            this.start_chat_rename(&sid, win, cx);
                                        }))
                                        .child(SharedString::from(title)),
                                )
                                .when(!text_only && !folder.is_empty(), |row| {
                                    row.child(
                                        btn_ghost(theme)
                                            .id("topbar-active-cwd")
                                            .px(em(7.0))
                                            .py(em(2.5))
                                            .gap(em(5.0))
                                            .text_size(em(11.5))
                                            .text_color(theme.subtle)
                                            .tooltip(simple_tooltip(
                                                *theme,
                                                tr(lang, "Arbeitsordner wechseln"),
                                                None,
                                            ))
                                            .on_click(cx.listener(|this, _ev, _win, cx| {
                                                this.pick_cwd_for_active_chat(cx);
                                            }))
                                            .child(icon("folder", 12.0, theme.subtle))
                                            .child(
                                                div()
                                                    .truncate()
                                                    .max_w(em(180.0))
                                                    .child(SharedString::from(folder)),
                                            ),
                                    )
                                }),
                        );
                    }
                    if !text_only && !folder.is_empty() {
                        return d.child(
                            div()
                                .on_mouse_down(MouseButton::Left, |_ev, _win, cx| {
                                    cx.stop_propagation();
                                })
                                .child(
                                    btn_ghost(theme)
                                        .id("topbar-empty-cwd")
                                        .px(em(8.0))
                                        .py(em(3.0))
                                        .gap(em(6.0))
                                        .text_size(em(12.0))
                                        .text_color(theme.muted)
                                        .tooltip(simple_tooltip(
                                            *theme,
                                            tr(lang, "Arbeitsordner wechseln"),
                                            None,
                                        ))
                                        .on_click(cx.listener(|this, _ev, _win, cx| {
                                            this.pick_cwd_for_active_chat(cx);
                                        }))
                                        .child(icon("folder", 13.0, theme.subtle))
                                        .child(
                                            div()
                                                .truncate()
                                                .max_w(em(300.0))
                                                .child(SharedString::from(folder)),
                                        ),
                                ),
                        );
                    }
                    d
                })
                .when(is_remote_chat, |d| {
                    let Some(info) = remote_header.clone() else {
                        return d;
                    };
                    if info.has_messages {
                        let sid_ren = info.session_id.clone();
                        let title_ren = info.title.clone();
                        return d.child(
                            div()
                                .flex()
                                .items_center()
                                .gap(em(8.0))
                                .min_w_0()
                                .on_mouse_down(MouseButton::Left, |_ev, _win, cx| {
                                    cx.stop_propagation();
                                })
                                .child(
                                    div()
                                        .id("topbar-remote-title")
                                        .px(em(6.0))
                                        .py(em(2.0))
                                        .rounded(theme.radius_sm)
                                        .text_size(em(12.0))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(theme.text)
                                        .truncate()
                                        .max_w(em(340.0))
                                        .cursor_pointer()
                                        .tooltip(simple_tooltip(
                                            *theme,
                                            tr(lang, "Klicken zum Umbenennen"),
                                            None,
                                        ))
                                        .hover(|s| s.bg(theme.hover))
                                        .on_click(cx.listener(move |this, _ev, win, cx| {
                                            if !this.sidebar_open {
                                                this.toggle_sidebar(cx);
                                            }
                                            this.start_remote_rename(&sid_ren, &title_ren, win, cx);
                                        }))
                                        .child(SharedString::from(info.title)),
                                )
                                .when(!info.text_only && !info.folder.is_empty(), |row| {
                                    let tip = if info.full_cwd.is_empty() {
                                        tr(lang, "Arbeitsordner wechseln").to_owned()
                                    } else {
                                        info.full_cwd.clone()
                                    };
                                    row.child(
                                        btn_ghost(theme)
                                            .id("topbar-remote-cwd")
                                            .px(em(7.0))
                                            .py(em(2.5))
                                            .gap(em(5.0))
                                            .text_size(em(11.5))
                                            .text_color(theme.subtle)
                                            .tooltip(simple_tooltip(*theme, tip, None))
                                            .on_click(cx.listener(|this, _ev, win, cx| {
                                                this.open_remote_cwd_editor(win, cx);
                                            }))
                                            .child(icon("folder", 12.0, theme.subtle))
                                            .child(
                                                div()
                                                    .truncate()
                                                    .max_w(em(180.0))
                                                    .child(SharedString::from(info.folder)),
                                            ),
                                    )
                                }),
                        );
                    }
                    if !info.text_only && !info.folder.is_empty() {
                        let tip = if info.full_cwd.is_empty() {
                            tr(lang, "Arbeitsordner wechseln").to_owned()
                        } else {
                            info.full_cwd
                        };
                        return d.child(
                            div()
                                .on_mouse_down(MouseButton::Left, |_ev, _win, cx| {
                                    cx.stop_propagation();
                                })
                                .child(
                                    btn_ghost(theme)
                                        .id("topbar-remote-empty-cwd")
                                        .px(em(8.0))
                                        .py(em(3.0))
                                        .gap(em(6.0))
                                        .text_size(em(12.0))
                                        .text_color(theme.muted)
                                        .tooltip(simple_tooltip(*theme, tip, None))
                                        .on_click(cx.listener(|this, _ev, win, cx| {
                                            this.open_remote_cwd_editor(win, cx);
                                        }))
                                        .child(icon("folder", 13.0, theme.subtle))
                                        .child(
                                            div()
                                                .truncate()
                                                .max_w(em(300.0))
                                                .child(SharedString::from(info.folder)),
                                        ),
                                ),
                        );
                    }
                    d
                })
                .when(
                    matches!(
                        app.store.route,
                        Route::Workflows | Route::Models | Route::Tools
                    ),
                    |d| {
                        let label = match app.store.route {
                            Route::Workflows => tr(lang, "Workflows"),
                            Route::Models => tr(lang, "Modelle"),
                            _ => tr(lang, "CLI-Werkzeuge"),
                        };
                        d.child(
                            div()
                                .flex()
                                .items_center()
                                .gap(em(8.0))
                                .on_mouse_down(MouseButton::Left, |_ev, _win, cx| {
                                    cx.stop_propagation();
                                })
                                .child(
                                    btn_ghost(theme)
                                        .id("topbar-back-to-chat")
                                        .px(em(7.0))
                                        .py(em(2.5))
                                        .on_click(cx.listener(|this, _ev, _win, cx| {
                                            this.navigate(Route::Chat, cx);
                                        }))
                                        .child(icon("arrow-left", 12.0, theme.muted))
                                        .child(tr(lang, "Chat")),
                                )
                                .child(
                                    div()
                                        .text_size(em(12.0))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(theme.text)
                                        .child(label),
                                ),
                        )
                    },
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .h_full()
                .on_mouse_down(MouseButton::Left, |_ev, _win, cx| cx.stop_propagation())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(em(4.0))
                        .pr(em(8.0))
                        .when_some(update_badge, |row, (label, tone, bg)| {
                            row.child(pop_in(
                                "topbar-update-pop",
                                div()
                                    .id("topbar-update-pill")
                                    .px(em(10.0))
                                    .py(em(4.0))
                                    .rounded_full()
                                    .bg(bg)
                                    .flex()
                                    .items_center()
                                    .gap(em(5.0))
                                    .text_size(em(11.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(tone)
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _ev, _win, cx| {
                                        this.open_settings(SettingsTab::Updates, cx);
                                    }))
                                    .child(icon("sparkles", 12.0, tone))
                                    .child(SharedString::from(label)),
                            ))
                        })
                        .child(
                            div()
                                .id("topbar-palette-trigger")
                                .px(em(8.0))
                                .py(em(4.0))
                                .rounded(theme.radius_sm)
                                .border_1()
                                .border_color(theme.border)
                                .bg(with_alpha(theme.surface, 0.7))
                                .flex()
                                .items_center()
                                .gap(em(6.0))
                                .cursor_pointer()
                                .tooltip(simple_tooltip(
                                    *theme,
                                    tr(lang, "Befehlspalette & Schnellwechsel"),
                                    Some("Ctrl+K"),
                                ))
                                .hover(|s| s.bg(theme.hover).border_color(theme.border_strong))
                                .on_click(cx.listener(|this, _ev, win, cx| {
                                    this.open_command_palette(win, cx);
                                }))
                                .child(icon("search", 12.5, theme.subtle))
                                .child(kbd_chip(theme, "Ctrl+K")),
                        )
                        .when(is_chat, |row| {
                            row.when_some(agents_pill, |r, (ico, lbl, active_now)| {
                                r.child(
                                    div()
                                        .id("topbar-agents-pill")
                                        .px(em(9.0))
                                        .py(em(4.0))
                                        .rounded_full()
                                        .bg(if active_now {
                                            theme.accent_soft
                                        } else {
                                            theme.overlay
                                        })
                                        .border_1()
                                        .border_color(if active_now {
                                            with_alpha(theme.accent, 0.35)
                                        } else {
                                            theme.border
                                        })
                                        .flex()
                                        .items_center()
                                        .gap(em(5.0))
                                        .text_size(em(11.5))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(if active_now {
                                            theme.accent
                                        } else {
                                            theme.muted
                                        })
                                        .cursor_pointer()
                                        .tooltip(simple_tooltip(
                                            *theme,
                                            tr(lang, "Agenten & Swarm im Dock öffnen"),
                                            None,
                                        ))
                                        .hover(|s| s.bg(theme.hover))
                                        .on_click(cx.listener(|this, _ev, _win, cx| {
                                            this.toggle_dock(DockPanel::Agents, cx);
                                        }))
                                        .child(icon(
                                            ico,
                                            12.0,
                                            if active_now {
                                                theme.accent
                                            } else {
                                                theme.subtle
                                            },
                                        ))
                                        .child(SharedString::from(lbl)),
                                )
                            })
                            .when_some(fallback_badge, |r, (fb_count, lim_pct)| {
                                let hot = fb_count > 0 || lim_pct.is_some();
                                let badge_txt = match (fb_count, lim_pct) {
                                    (c, Some(pct)) if c > 0 => Some(format!("{c} · {pct}%")),
                                    (_, Some(pct)) => Some(format!("{pct}%")),
                                    (c, None) if c > 0 => Some(c.to_string()),
                                    _ => None,
                                };
                                r.child(
                                    btn_ghost(theme)
                                        .id("topbar-fallback-btn")
                                        .h(em(32.0))
                                        .px(if badge_txt.is_some() {
                                            em(8.0)
                                        } else {
                                            em(7.0)
                                        })
                                        .gap(em(5.0))
                                        .bg(if app.fallback_dialog_open {
                                            theme.active
                                        } else if hot {
                                            theme.accent_soft
                                        } else {
                                            gpui::transparent_black()
                                        })
                                        .tooltip(simple_tooltip(
                                            *theme,
                                            tr(lang, "Fallback-Modelle & Nutzungslimit"),
                                            None,
                                        ))
                                        .on_click(cx.listener(|this, _ev, _win, cx| {
                                            this.open_fallback_dialog(false, cx);
                                        }))
                                        .child(icon(
                                            "life-buoy",
                                            15.0,
                                            if hot { theme.accent } else { theme.muted },
                                        ))
                                        .when_some(badge_txt, |b, txt| {
                                            b.child(
                                                div()
                                                    .text_size(em(11.0))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(theme.accent)
                                                    .child(SharedString::from(txt)),
                                            )
                                        }),
                                )
                            })
                            .child(
                                icon_btn(theme, 32.0)
                                    .id("topbar-terminal-toggle")
                                    .tooltip(simple_tooltip(
                                        *theme,
                                        tr(lang, "Terminal umschalten"),
                                        Some("Ctrl+`"),
                                    ))
                                    .bg(if terminal_open {
                                        theme.active
                                    } else {
                                        gpui::transparent_black()
                                    })
                                    .on_click(cx.listener(|this, _ev, win, cx| {
                                        this.toggle_terminal(win, cx);
                                    }))
                                    .child(icon(
                                        "terminal",
                                        15.0,
                                        if terminal_open {
                                            theme.text
                                        } else {
                                            theme.muted
                                        },
                                    )),
                            )
                            .child(
                                icon_btn(theme, 32.0)
                                    .id("topbar-panels-toggle")
                                    .tooltip(simple_tooltip(
                                        *theme,
                                        tr(lang, "Seitenpanels (Dateien, Agenten, Git)"),
                                        None,
                                    ))
                                    .bg(if panels_active {
                                        theme.active
                                    } else {
                                        gpui::transparent_black()
                                    })
                                    .on_click(cx.listener(|this, _ev, _win, cx| {
                                        this.panels_menu_open = !this.panels_menu_open;
                                        this.sidebar_view_menu_open = false;
                                        this.tools_menu_open = false;
                                        this.clear_composer_popover_flags();
                                        cx.notify();
                                    }))
                                    .child(icon(
                                        "layout-panel-left",
                                        15.0,
                                        if panels_active {
                                            theme.text
                                        } else {
                                            theme.muted
                                        },
                                    )),
                            )
                        })
                        .when(is_remote_chat, |row| {
                            let host_info = app.remote_ui.connected_host_info();
                            let host_label = host_info
                                .map_or_else(|| "Remote".to_owned(), |(h, _)| h.to_owned());
                            let host_tip = host_info.map_or_else(
                                || "Verbunden".to_owned(),
                                |(h, v)| format!("Verbunden mit {h} ({v})"),
                            );
                            let info_opt = remote_header.clone();
                            let remote_agents =
                                info_opt.as_ref().and_then(|i| i.agents_pill.clone());
                            let fork_sid = info_opt.as_ref().map(|i| i.session_id.clone());
                            let zip_sid = info_opt
                                .as_ref()
                                .filter(|i| !i.full_cwd.is_empty())
                                .map(|i| i.session_id.clone());

                            row.when_some(remote_agents, |r, (ico, lbl, active_now)| {
                                r.child(
                                    div()
                                        .id("topbar-remote-agents-pill")
                                        .px(em(9.0))
                                        .py(em(4.0))
                                        .rounded_full()
                                        .bg(if active_now {
                                            theme.accent_soft
                                        } else {
                                            theme.overlay
                                        })
                                        .border_1()
                                        .border_color(if active_now {
                                            with_alpha(theme.accent, 0.35)
                                        } else {
                                            theme.border
                                        })
                                        .flex()
                                        .items_center()
                                        .gap(em(5.0))
                                        .text_size(em(11.5))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(if active_now {
                                            theme.accent
                                        } else {
                                            theme.muted
                                        })
                                        .child(icon(
                                            ico,
                                            12.0,
                                            if active_now {
                                                theme.accent
                                            } else {
                                                theme.subtle
                                            },
                                        ))
                                        .child(SharedString::from(lbl)),
                                )
                            })
                            .child(
                                div()
                                    .id("topbar-remote-host-pill")
                                    .px(em(9.0))
                                    .py(em(4.0))
                                    .rounded_full()
                                    .bg(with_alpha(theme.ok_soft, 0.72))
                                    .border_1()
                                    .border_color(with_alpha(theme.ok, 0.30))
                                    .flex()
                                    .items_center()
                                    .gap(em(5.0))
                                    .text_size(em(11.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(theme.text)
                                    .tooltip(simple_tooltip(*theme, host_tip, None))
                                    .child(status_dot(theme.ok, em(6.5)))
                                    .child(
                                        div()
                                            .max_w(em(140.0))
                                            .truncate()
                                            .child(SharedString::from(host_label)),
                                    ),
                            )
                            .when_some(fork_sid, |r, sid| {
                                r.child(
                                    icon_btn(theme, 30.0)
                                        .id("topbar-remote-fork")
                                        .tooltip(simple_tooltip(
                                            *theme,
                                            "Chat duplizieren (Fork)",
                                            None,
                                        ))
                                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                                            this.send_remote_duplicate(&sid);
                                            this.set_toast_tone(
                                                "Remote-Chat dupliziert.",
                                                ToastTone::Ok,
                                                cx,
                                            );
                                        }))
                                        .child(icon_for_btn("git-branch", 14.0, theme)),
                                )
                            })
                            .when_some(zip_sid, |r, sid| {
                                r.child(
                                    icon_btn(theme, 30.0)
                                        .id("topbar-remote-zip")
                                        .tooltip(simple_tooltip(
                                            *theme,
                                            "Workspace als Sandbox-ZIP auf Host erstellen",
                                            None,
                                        ))
                                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                                            this.send_remote_export_zip(&sid);
                                            this.set_toast_tone(
                                                "Sandbox-ZIP auf Host gestartet.",
                                                ToastTone::Info,
                                                cx,
                                            );
                                        }))
                                        .child(icon_for_btn("folder-archive", 14.0, theme)),
                                )
                            })
                            .child(
                                icon_btn_danger(theme, 30.0)
                                    .id("topbar-remote-disconnect")
                                    .tooltip(simple_tooltip(
                                        *theme,
                                        tr(lang, "Remote-Verbindung trennen"),
                                        None,
                                    ))
                                    .on_click(cx.listener(|this, _ev, _win, cx| {
                                        this.disconnect_remote_client(cx);
                                    }))
                                    .child(icon_for_danger_btn("unplug", 14.0, theme)),
                            )
                        })
                        .child(
                            icon_btn(theme, 32.0)
                                .id("topbar-settings")
                                .tooltip(simple_tooltip(
                                    *theme,
                                    tr(lang, "Einstellungen"),
                                    Some("Ctrl+,"),
                                ))
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.panels_menu_open = false;
                                    this.open_settings(SettingsTab::General, cx);
                                }))
                                .child(icon_for_btn("settings-2", 15.0, theme)),
                        ),
                )
                .when(!cfg!(target_os = "macos"), |row| {
                    row.child(
                        div()
                            .ml(em(4.0))
                            .h_full()
                            .border_l_1()
                            .border_color(with_alpha(theme.border, 0.8))
                            .flex()
                            .items_center()
                            .child(window_btn(
                                "win-min",
                                "minus",
                                14.0,
                                tr(lang, "Minimieren"),
                                theme,
                                false,
                                |_ev, win, _cx| {
                                    win.minimize_window();
                                },
                            ))
                            .child(window_btn(
                                "win-max",
                                if is_maximized { "copy" } else { "square" },
                                if is_maximized { 12.0 } else { 11.0 },
                                if is_maximized {
                                    tr(lang, "Wiederherstellen")
                                } else {
                                    tr(lang, "Maximieren")
                                },
                                theme,
                                false,
                                |_ev, win, _cx| {
                                    win.zoom_window();
                                },
                            ))
                            .child({
                                let tray_close = crate::shell::tray::tray_status_for(
                                    cx,
                                    app.store.data.settings.close_to_tray.unwrap_or(true),
                                )
                                .keep_alive_on_close;
                                let close_label = if tray_close {
                                    tr(lang, "In den Tray ausblenden")
                                } else {
                                    tr(lang, "Schließen")
                                };
                                window_btn(
                                    "win-close",
                                    "x",
                                    15.0,
                                    close_label,
                                    theme,
                                    true,
                                    cx.listener(|this, _ev, win, _cx| {
                                        this.prepare_window_close(win);
                                        win.remove_window();
                                    }),
                                )
                            }),
                    )
                }),
        )
        .into_any_element()
}

pub fn render_panels_popover(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    if !app.panels_menu_open || app.store.route != Route::Chat {
        return div().into_any_element();
    }
    let theme = &app.theme;
    let lang = app.lang;
    let cwd = app.store.active_session().map_or_default(|s| s.cwd.clone());

    let agents_summary = app.store.active_session_agents();
    let active_run_live = app
        .store
        .active_session_id
        .as_deref()
        .is_some_and(|id| app.store.is_session_running(id));
    let agents_badge_count = if agents_summary.total_agent_count() > 0 {
        agents_summary.total_agent_count()
    } else {
        agents_summary.total_tools
    };
    let agents_badge_active = agents_summary.active_count > 0 || active_run_live;

    let items = [
        (DockPanel::Files, "folder-tree", tr(lang, "Dateien")),
        (DockPanel::Agents, "bot", tr(lang, "Agenten")),
        (DockPanel::Changes, "git-compare", tr(lang, "Änderungen")),
    ];

    backdrop_in(
        "panels-popover-bg",
        div()
            .id("panels-popover-backdrop")
            .absolute()
            .inset_0()
            .on_click(cx.listener(|this, _ev, _win, cx| {
                this.panels_menu_open = false;
                cx.notify();
            }))
            .child(
                div()
                    .absolute()
                    .top(em(44.0))
                    .right(em(166.0))
                    .child(pop_in(
                        "panels-popover-pop",
                        island_float(theme)
                            .id("panels-popover-card")
                            .w(em(200.0))
                            .p(em(4.0))
                            .rounded(theme.radius)
                            .flex()
                            .flex_col()
                            .gap(em(2.0))
                            .on_click(|_ev, _win, cx| cx.stop_propagation())
                            .children(items.into_iter().map(|(panel, ico, label)| {
                                let open = app.store.active_dock == Some(panel);
                                let show_agent_count =
                                    panel == DockPanel::Agents && agents_badge_count > 0;
                                div()
                                    .id(SharedString::from(format!("panel-menu-{ico}")))
                                    .w_full()
                                    .px(em(10.0))
                                    .py(em(7.0))
                                    .rounded(theme.radius_sm)
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(em(8.0))
                                    .cursor_pointer()
                                    .bg(if open {
                                        theme.active
                                    } else {
                                        gpui::transparent_black()
                                    })
                                    .hover(|s| s.bg(theme.hover))
                                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                                        this.toggle_dock(panel, cx);
                                        this.panels_menu_open = false;
                                    }))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(em(8.0))
                                            .child(icon(
                                                ico,
                                                14.0,
                                                if open { theme.accent } else { theme.muted },
                                            ))
                                            .child(
                                                div()
                                                    .text_size(em(12.5))
                                                    .text_color(if open {
                                                        theme.text
                                                    } else {
                                                        theme.muted
                                                    })
                                                    .child(label),
                                            ),
                                    )
                                    .when(show_agent_count, |row| {
                                        row.child(
                                            div()
                                                .px(em(5.0))
                                                .py(em(1.0))
                                                .rounded_full()
                                                .bg(if agents_badge_active {
                                                    theme.accent_soft
                                                } else {
                                                    theme.overlay
                                                })
                                                .text_size(em(10.0))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(if agents_badge_active {
                                                    theme.accent
                                                } else {
                                                    theme.subtle
                                                })
                                                .child(SharedString::from(
                                                    agents_badge_count.to_string(),
                                                )),
                                        )
                                    })
                                    .when(open, |row| row.child(icon("check", 13.0, theme.accent)))
                            }))
                            .child(div().my(em(3.0)).child(h_divider(theme)))
                            .child(
                                div()
                                    .id("panel-menu-open-folder")
                                    .w_full()
                                    .px(em(10.0))
                                    .py(em(7.0))
                                    .rounded(theme.radius_sm)
                                    .flex()
                                    .items_center()
                                    .gap(em(8.0))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(theme.hover))
                                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                                        this.panels_menu_open = false;
                                        if !cwd.is_empty() {
                                            let _ =
                                                crate::state::backend::Backend::reveal_path(&cwd);
                                        }
                                        cx.notify();
                                    }))
                                    .child(icon("folder-open", 14.0, theme.muted))
                                    .child(
                                        div()
                                            .text_size(em(12.5))
                                            .text_color(theme.muted)
                                            .child(tr(lang, "Chat-Ordner öffnen")),
                                    ),
                            ),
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
    let lang = app.lang;
    let conv_active = app.store.has_active_conversation();
    let slot_w = 94.0_f32;
    let modes = [
        ("chat", "Chat", "message-square", Route::Chat),
        (
            "conversation",
            tr(lang, "Diskussion"),
            "messages-square",
            Route::Conversation,
        ),
        ("3d", "3D", "cuboid", Route::ThreeD),
        ("remote", "Remote", "smartphone", Route::Remote),
    ];
    let target_slot: f32 = match active_mode {
        "conversation" => 1.0,
        "3d" => 2.0,
        "remote" => 3.0,
        _ => 0.0,
    };
    let pill_bg = theme.overlay;
    let pill_border = with_alpha(theme.border_strong, 0.7);

    div()
        .relative()
        .h(em(28.0))
        .p(em(2.0))
        .rounded_full()
        .bg(with_alpha(theme.surface, 0.80))
        .border_1()
        .border_color(theme.border)
        .flex()
        .items_center()
        .child(
            div()
                .absolute()
                .top(em(2.0))
                .h(em(22.0))
                .w(em(slot_w))
                .rounded_full()
                .bg(pill_bg)
                .border_1()
                .border_color(pill_border)
                .with_spring(
                    "mode-slider-thumb",
                    spring_scalar(SPRING_SNAPPY, target_slot),
                    move |thumb, pos| thumb.left(em(2.0 + pos.clamp(-0.08, 3.08) * slot_w)),
                ),
        )
        .children(modes.into_iter().map(|(id, label, ico, route)| {
            let selected = id == active_mode;
            div()
                .id(SharedString::from(format!("mode-slider-{id}")))
                .relative()
                .w(em(slot_w))
                .h_full()
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .gap(em(5.5))
                .cursor_pointer()
                .text_size(em(11.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(if selected { theme.text } else { theme.subtle })
                .hover(|s| s.text_color(theme.text))
                .on_click(cx.listener(move |this, _ev, _win, cx| {
                    this.panels_menu_open = false;
                    this.navigate(route, cx);
                }))
                .child(icon(
                    ico,
                    12.5,
                    if selected { theme.accent } else { theme.subtle },
                ))
                .child(label)
                .when(id == "conversation" && conv_active, |d| {
                    d.child(status_dot(theme.accent, em(6.0)))
                })
                .when(id == "remote" && remote_tone.is_some(), |d| {
                    if let Some(tone) = remote_tone {
                        d.child(status_dot(tone, em(6.0)))
                    } else {
                        d
                    }
                })
        }))
        .into_any_element()
}

fn window_btn(
    id: &'static str,
    ico: &'static str,
    ico_size: f32,
    tip: &'static str,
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
        .group(id)
        .w(em(44.0))
        .h_full()
        .flex()
        .items_center()
        .justify_center()
        .text_color(theme.muted)
        .cursor_pointer()
        .tooltip(simple_tooltip(*theme, tip, None))
        .hover(move |s| s.bg(hover_bg).text_color(hover_fg))
        .on_click(on_click)
        .child(icon_hover(ico, ico_size, theme.muted, hover_fg, id))
        .into_any_element()
}
