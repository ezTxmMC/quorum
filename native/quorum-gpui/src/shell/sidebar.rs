use crate::app::QuorumApp;
use crate::i18n::tr;
use crate::state::catalog::provider_meta;
use crate::state::models::ChatSession;
use crate::state::store::{Route, SettingsTab, format_ago, short_path};
use crate::theme::with_alpha;
use crate::ui::brand::provider_dot;
use crate::ui::primitives::{btn, btn_ghost, btn_primary, h_divider, island, status_dot};
use gpui::{
    AnyElement, Context, FontWeight, MouseButton, MouseDownEvent, SharedString, div, prelude::*, px,
};
use std::collections::BTreeMap;

pub fn render_sidebar(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    if app.store.route == Route::Remote {
        return div().into_any_element();
    }
    if !app.sidebar_open {
        return div()
            .id("sidebar-hover-edge")
            .w(px(6.0))
            .h_full()
            .flex_shrink_0()
            .on_hover(cx.listener(|this, hovered: &bool, _win, cx| {
                if *hovered && !this.sidebar_open {
                    this.sidebar_open = true;
                    cx.notify();
                }
            }))
            .into_any_element();
    }

    let content = if app.store.route == Route::ThreeD {
        render_threed_sidebar(app, cx)
    } else {
        render_chat_sidebar(app, cx)
    };

    let theme = &app.theme;
    div()
        .h_full()
        .flex()
        .flex_shrink_0()
        .child(
            island(theme)
                .w(px(app.sidebar_width))
                .h_full()
                .flex()
                .flex_col()
                .overflow_hidden()
                .child(content),
        )
        .child(
            div()
                .id("sidebar-resize-handle")
                .w(px(6.0))
                .h_full()
                .cursor_col_resize()
                .flex()
                .items_center()
                .justify_center()
                .hover(|s| s.bg(with_alpha(theme.accent, 0.25)))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _ev: &MouseDownEvent, _win, cx| {
                        this.sidebar_resizing = true;
                        cx.notify();
                    }),
                ),
        )
        .into_any_element()
}

fn render_chat_sidebar(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;
    let query = app.sidebar_search.read(cx).text().to_owned();
    let sessions = app.store.filtered_sessions(&query);
    let pinned: Vec<&ChatSession> = sessions
        .iter()
        .copied()
        .filter(|s| s.pinned.unwrap_or(false))
        .collect();
    let unpinned: Vec<&ChatSession> = sessions
        .iter()
        .copied()
        .filter(|s| !s.pinned.unwrap_or(false))
        .collect();
    let group_by = app
        .store
        .data
        .settings
        .chat_list
        .group_by
        .as_deref()
        .unwrap_or("project");
    let sort_by = app
        .store
        .data
        .settings
        .chat_list
        .sort_by
        .as_deref()
        .unwrap_or("updated");
    let sort_order = app
        .store
        .data
        .settings
        .chat_list
        .sort_order
        .as_deref()
        .unwrap_or("desc");

    let groups = group_sessions(&unpinned, group_by);

    div()
        .size_full()
        .flex()
        .flex_col()
        .child(
            div()
                .p(px(10.0))
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            btn_primary(theme)
                                .id("sb-new-chat")
                                .flex_1()
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.new_chat(None, None, cx);
                                }))
                                .child(format!("+ {}", tr(lang, "Neuer Chat"))),
                        )
                        .child(
                            btn(theme)
                                .id("sb-workflows")
                                .bg(if app.store.route == Route::Workflows {
                                    theme.accent_soft
                                } else {
                                    theme.surface
                                })
                                .text_color(if app.store.route == Route::Workflows {
                                    theme.accent
                                } else {
                                    theme.text
                                })
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.navigate(Route::Workflows, cx);
                                }))
                                .child(tr(lang, "Workflows")),
                        ),
                )
                .child(app.sidebar_search.clone())
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_between()
                        .px(px(2.0))
                        .child(
                            div()
                                .text_size(px(11.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.subtle)
                                .child(SharedString::from(format!(
                                    "{} ({})",
                                    if group_by == "project" {
                                        tr(lang, "Projekte")
                                    } else {
                                        tr(lang, "Chats")
                                    },
                                    sessions.len()
                                ))),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(3.0))
                                .child(
                                    btn_ghost(theme)
                                        .id("sb-add-project")
                                        .px(px(5.0))
                                        .py(px(2.0))
                                        .on_click(cx.listener(|this, _ev, _win, cx| {
                                            this.pick_and_create_project_chat(cx);
                                        }))
                                        .child("+"),
                                )
                                .child(
                                    btn_ghost(theme)
                                        .id("sb-import")
                                        .px(px(5.0))
                                        .py(px(2.0))
                                        .on_click(cx.listener(|this, _ev, _win, cx| {
                                            this.open_import_modal(cx);
                                        }))
                                        .child("⇩"),
                                )
                                .child(
                                    btn_ghost(theme)
                                        .id("sb-view-menu")
                                        .px(px(5.0))
                                        .py(px(2.0))
                                        .bg(if app.sidebar_view_menu_open {
                                            theme.active
                                        } else {
                                            gpui::transparent_black()
                                        })
                                        .on_click(cx.listener(|this, _ev, _win, cx| {
                                            this.sidebar_view_menu_open =
                                                !this.sidebar_view_menu_open;
                                            cx.notify();
                                        }))
                                        .child("⇅"),
                                ),
                        ),
                )
                .when(app.sidebar_view_menu_open, |d| {
                    d.child(render_view_options_panel(
                        app, group_by, sort_by, sort_order, cx,
                    ))
                }),
        )
        .child(h_divider(theme))
        .child(
            div()
                .id("sidebar-sessions-scroll")
                .flex_1()
                .min_h_0()
                .p(px(8.0))
                .flex()
                .flex_col()
                .gap(px(8.0))
                .overflow_y_scroll()
                .when(!pinned.is_empty(), |d| {
                    let collapsed = app.store.collapsed_groups.contains("__pinned__");
                    d.child(
                        div()
                            .w_full()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .id("sb-group-pinned")
                                    .px(px(6.0))
                                    .py(px(3.0))
                                    .flex()
                                    .items_center()
                                    .gap(px(5.0))
                                    .text_size(px(11.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.subtle)
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _ev, _win, cx| {
                                        this.toggle_group_collapse("__pinned__", cx);
                                    }))
                                    .child(if collapsed { "▸" } else { "▾" })
                                    .child(format!(
                                        "{} ({})",
                                        tr(lang, "Angeheftet"),
                                        pinned.len()
                                    )),
                            )
                            .when(!collapsed, |list| {
                                list.children(
                                    pinned.into_iter().map(|s| render_chat_row(app, s, cx)),
                                )
                            }),
                    )
                })
                .children(groups.into_iter().map(|(group_key, group_label, items)| {
                    let collapsed = app.store.collapsed_groups.contains(&group_key);
                    let toggle_key = group_key.clone();
                    let new_in_cwd = if group_by == "project" && !group_key.is_empty() {
                        Some(group_key.clone())
                    } else {
                        None
                    };
                    div()
                        .w_full()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .when(!group_label.is_empty(), |d| {
                            d.child(
                                div()
                                    .w_full()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .px(px(6.0))
                                    .py(px(3.0))
                                    .rounded(px(6.0))
                                    .hover(|s| s.bg(theme.hover))
                                    .child(
                                        div()
                                            .id(SharedString::from(format!("sb-grp-{group_key}")))
                                            .flex_1()
                                            .min_w_0()
                                            .flex()
                                            .items_center()
                                            .gap(px(5.0))
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                                this.toggle_group_collapse(&toggle_key, cx);
                                            }))
                                            .child(
                                                div()
                                                    .text_size(px(10.0))
                                                    .text_color(theme.subtle)
                                                    .child(if collapsed { "▸" } else { "▾" }),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(11.5))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(theme.muted)
                                                    .truncate()
                                                    .child(SharedString::from(group_label)),
                                            ),
                                    )
                                    .when_some(new_in_cwd, |hdr, cwd_path| {
                                        hdr.child(
                                            div()
                                                .id(SharedString::from(format!(
                                                    "sb-grp-new-{cwd_path}"
                                                )))
                                                .px(px(5.0))
                                                .py(px(1.0))
                                                .rounded(px(4.0))
                                                .text_size(px(11.5))
                                                .text_color(theme.subtle)
                                                .cursor_pointer()
                                                .hover(|s| {
                                                    s.bg(theme.active).text_color(theme.text)
                                                })
                                                .on_click(cx.listener(
                                                    move |this, _ev, _win, cx| {
                                                        this.new_chat(
                                                            Some(cwd_path.clone()),
                                                            None,
                                                            cx,
                                                        );
                                                    },
                                                ))
                                                .child("+"),
                                        )
                                    }),
                            )
                        })
                        .when(!collapsed, |list| {
                            list.child(
                                div()
                                    .w_full()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.0))
                                    .when(group_by != "none", |inner| {
                                        inner.pl(px(8.0)).border_l_1().border_color(theme.border)
                                    })
                                    .children(
                                        items.into_iter().map(|s| render_chat_row(app, s, cx)),
                                    ),
                            )
                        })
                })),
        )
        .child(h_divider(theme))
        .child(
            div()
                .p(px(8.0))
                .flex()
                .flex_col()
                .gap(px(4.0))
                .when(app.tools_menu_open, |d| {
                    d.child(
                        div()
                            .w_full()
                            .p(px(6.0))
                            .rounded(theme.radius_sm)
                            .bg(theme.surface)
                            .border_1()
                            .border_color(theme.border)
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                btn_ghost(theme)
                                    .id("sb-nav-models")
                                    .w_full()
                                    .justify_start()
                                    .on_click(cx.listener(|this, _ev, _win, cx| {
                                        this.tools_menu_open = false;
                                        this.navigate(Route::Models, cx);
                                    }))
                                    .child(tr(lang, "Modelle")),
                            )
                            .child(
                                btn_ghost(theme)
                                    .id("sb-nav-tools")
                                    .w_full()
                                    .justify_start()
                                    .on_click(cx.listener(|this, _ev, _win, cx| {
                                        this.tools_menu_open = false;
                                        this.navigate(Route::Tools, cx);
                                    }))
                                    .child(tr(lang, "CLI-Werkzeuge")),
                            ),
                    )
                })
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .child(
                            btn_ghost(theme)
                                .id("sb-tools-toggle")
                                .flex_1()
                                .justify_start()
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.tools_menu_open = !this.tools_menu_open;
                                    cx.notify();
                                }))
                                .child(tr(lang, "Werkzeuge & Mehr")),
                        )
                        .child(
                            btn_ghost(theme)
                                .id("sb-settings-btn")
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.open_settings(SettingsTab::General, cx);
                                }))
                                .child("⚙"),
                        ),
                ),
        )
        .into_any_element()
}

fn render_chat_row(
    app: &QuorumApp,
    session: &ChatSession,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let active = app.store.route == Route::Chat
        && app.store.active_session_id.as_deref() == Some(session.id.as_str());
    let running = app.store.is_session_running(&session.id);
    let pinned = session.pinned.unwrap_or(false);
    let sid_open = session.id.clone();
    let sid_pin = session.id.clone();
    let sid_del = session.id.clone();

    div()
        .w_full()
        .flex()
        .items_center()
        .gap(px(4.0))
        .px(px(7.0))
        .py(px(6.0))
        .rounded(theme.radius_sm)
        .bg(if active {
            theme.active
        } else {
            gpui::transparent_black()
        })
        .hover(|s| s.bg(if active { theme.active } else { theme.hover }))
        .child(
            div()
                .id(SharedString::from(format!("chat-row-{}", session.id)))
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(7.0))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _ev, _win, cx| {
                    this.select_chat(&sid_open, true, cx);
                }))
                .child(provider_dot(&session.provider, 7.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.5))
                        .font_weight(if active {
                            FontWeight::MEDIUM
                        } else {
                            FontWeight::NORMAL
                        })
                        .text_color(if active { theme.text } else { theme.muted })
                        .truncate()
                        .child(SharedString::from(session.title.clone())),
                ),
        )
        .when(running, |d| d.child(status_dot(theme.accent, px(6.0))))
        .when(!running, |d| {
            d.child(
                div()
                    .text_size(px(10.5))
                    .text_color(theme.subtle)
                    .flex_shrink_0()
                    .child(SharedString::from(format_ago(session.updated_at))),
            )
        })
        .child(
            div()
                .id(SharedString::from(format!("pin-row-{}", session.id)))
                .px(px(4.0))
                .py(px(2.0))
                .rounded(px(4.0))
                .text_size(px(10.5))
                .text_color(if pinned { theme.accent } else { theme.subtle })
                .cursor_pointer()
                .hover(|s| s.bg(theme.surface).text_color(theme.text))
                .on_click(cx.listener(move |this, _ev, _win, cx| {
                    this.store.toggle_pin(&sid_pin);
                    cx.notify();
                }))
                .child("★"),
        )
        .child(
            div()
                .id(SharedString::from(format!("del-row-{}", session.id)))
                .px(px(4.0))
                .py(px(2.0))
                .rounded(px(4.0))
                .text_size(px(10.5))
                .text_color(theme.subtle)
                .cursor_pointer()
                .hover(|s| s.bg(theme.bad_soft).text_color(theme.bad))
                .on_click(cx.listener(move |this, _ev, _win, cx| {
                    this.delete_chat(&sid_del, cx);
                }))
                .child("✕"),
        )
        .into_any_element()
}

fn render_view_options_panel(
    app: &QuorumApp,
    group_by: &str,
    sort_by: &str,
    sort_order: &str,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let group_choices = [
        ("project", "Projekt"),
        ("date", "Datum"),
        ("provider", "Anbieter"),
        ("none", "Ohne"),
    ];
    let sort_choices = [
        ("updated", "Aktuell"),
        ("created", "Erstellt"),
        ("title", "Titel"),
        ("messages", "Nachr."),
    ];

    div()
        .w_full()
        .p(px(8.0))
        .rounded(theme.radius_sm)
        .bg(theme.surface)
        .border_1()
        .border_color(theme.border)
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(
            div()
                .text_size(px(10.5))
                .text_color(theme.subtle)
                .child("Gruppierung"),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(4.0))
                .children(group_choices.into_iter().map(|(id, label)| {
                    let selected = id == group_by;
                    div()
                        .id(SharedString::from(format!("grp-opt-{id}")))
                        .px(px(7.0))
                        .py(px(3.0))
                        .rounded(px(5.0))
                        .text_size(px(11.0))
                        .cursor_pointer()
                        .bg(if selected {
                            theme.accent_soft
                        } else {
                            theme.overlay
                        })
                        .text_color(if selected { theme.accent } else { theme.muted })
                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                            this.store.data.settings.chat_list.group_by = Some(id.to_owned());
                            this.store.dirty_profile = true;
                            cx.notify();
                        }))
                        .child(label)
                })),
        )
        .child(
            div()
                .text_size(px(10.5))
                .text_color(theme.subtle)
                .child("Sortierung"),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(4.0))
                .children(sort_choices.into_iter().map(|(id, label)| {
                    let selected = id == sort_by;
                    div()
                        .id(SharedString::from(format!("sort-opt-{id}")))
                        .px(px(7.0))
                        .py(px(3.0))
                        .rounded(px(5.0))
                        .text_size(px(11.0))
                        .cursor_pointer()
                        .bg(if selected {
                            theme.accent_soft
                        } else {
                            theme.overlay
                        })
                        .text_color(if selected { theme.accent } else { theme.muted })
                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                            this.store.data.settings.chat_list.sort_by = Some(id.to_owned());
                            this.store.dirty_profile = true;
                            cx.notify();
                        }))
                        .child(label)
                }))
                .child(
                    div()
                        .id("sort-dir-toggle")
                        .px(px(7.0))
                        .py(px(3.0))
                        .rounded(px(5.0))
                        .text_size(px(11.0))
                        .bg(theme.overlay)
                        .text_color(theme.text)
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            let next = if this.store.data.settings.chat_list.sort_order.as_deref()
                                == Some("asc")
                            {
                                "desc"
                            } else {
                                "asc"
                            };
                            this.store.data.settings.chat_list.sort_order = Some(next.to_owned());
                            this.store.dirty_profile = true;
                            cx.notify();
                        }))
                        .child(if sort_order == "asc" { "↑" } else { "↓" }),
                ),
        )
        .into_any_element()
}

fn render_threed_sidebar(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;

    div()
        .size_full()
        .flex()
        .flex_col()
        .child(
            div()
                .p(px(10.0))
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    btn_primary(theme)
                        .id("sb-new-3d")
                        .w_full()
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            this.create_threed_project(cx);
                        }))
                        .child(format!("+ {}", tr(lang, "Neues 3D-Projekt"))),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.subtle)
                        .child(SharedString::from(format!(
                            "3D-Projekte ({})",
                            app.store.threed_projects.len()
                        ))),
                ),
        )
        .child(h_divider(theme))
        .child(
            div()
                .id("sb-3d-list")
                .flex_1()
                .min_h_0()
                .p(px(8.0))
                .flex()
                .flex_col()
                .gap(px(4.0))
                .overflow_y_scroll()
                .when(app.store.threed_projects.is_empty(), |d| {
                    d.child(
                        div()
                            .p(px(12.0))
                            .text_size(px(12.0))
                            .text_color(theme.subtle)
                            .child(tr(lang, "Noch keine 3D-Projekte.")),
                    )
                })
                .children(app.store.threed_projects.iter().map(|proj| {
                    let active = app.store.active_threed_id.as_deref() == Some(proj.id.as_str());
                    let open_id = proj.id.clone();
                    let del_id = proj.id.clone();
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .px(px(8.0))
                        .py(px(7.0))
                        .rounded(theme.radius_sm)
                        .bg(if active {
                            theme.active
                        } else {
                            gpui::transparent_black()
                        })
                        .hover(|s| s.bg(if active { theme.active } else { theme.hover }))
                        .child(
                            div()
                                .id(SharedString::from(format!("3d-proj-{}", proj.id)))
                                .flex_1()
                                .min_w_0()
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    this.load_threed_project(&open_id, cx);
                                }))
                                .child(
                                    div()
                                        .text_size(px(12.5))
                                        .text_color(theme.text)
                                        .truncate()
                                        .child(SharedString::from(proj.name.clone())),
                                )
                                .child(
                                    div()
                                        .text_size(px(10.5))
                                        .text_color(theme.subtle)
                                        .child(SharedString::from(format_ago(proj.updated_at))),
                                ),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("3d-del-{}", proj.id)))
                                .px(px(5.0))
                                .py(px(2.0))
                                .rounded(px(4.0))
                                .text_size(px(10.5))
                                .text_color(theme.subtle)
                                .cursor_pointer()
                                .hover(|s| s.bg(theme.bad_soft).text_color(theme.bad))
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    this.delete_threed_project(&del_id, cx);
                                }))
                                .child("✕"),
                        )
                })),
        )
        .child(h_divider(theme))
        .child(
            div()
                .p(px(8.0))
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(theme.subtle)
                        .child("Rust 3D Engine"),
                )
                .child(
                    btn_ghost(theme)
                        .id("sb-3d-refresh")
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            this.refresh_threed_projects(cx);
                        }))
                        .child("↻"),
                ),
        )
        .into_any_element()
}

fn group_sessions<'a>(
    sessions: &[&'a ChatSession],
    group_by: &str,
) -> Vec<(String, String, Vec<&'a ChatSession>)> {
    if group_by == "none" {
        return vec![("all".to_owned(), String::new(), sessions.to_vec())];
    }

    let mut map: BTreeMap<String, (String, Vec<&'a ChatSession>)> = BTreeMap::new();
    for &s in sessions {
        let (key, label) = match group_by {
            "provider" => {
                let meta = provider_meta(&s.provider);
                (s.provider.clone(), meta.name.to_owned())
            }
            "date" => {
                let bucket = date_bucket(s.updated_at);
                (bucket.0.to_owned(), bucket.1.to_owned())
            }
            _ => {
                let cwd = if s.cwd.is_empty() {
                    "Ohne Ordner".to_owned()
                } else {
                    s.cwd.clone()
                };
                let name = if s.cwd.is_empty() {
                    "Ohne Ordner".to_owned()
                } else {
                    short_path(&s.cwd)
                };
                (cwd, name)
            }
        };
        map.entry(key)
            .or_insert_with(|| (label, Vec::new()))
            .1
            .push(s);
    }

    let mut groups: Vec<(String, String, Vec<&'a ChatSession>)> = map
        .into_iter()
        .map(|(k, (label, list))| (k, label, list))
        .collect();
    groups.sort_by(|a, b| {
        let a_max = a.2.iter().map(|s| s.updated_at).max().unwrap_or(0);
        let b_max = b.2.iter().map(|s| s.updated_at).max().unwrap_or(0);
        b_max.cmp(&a_max)
    });
    groups
}

fn date_bucket(ts: u64) -> (&'static str, &'static str) {
    let age_hours = crate::state::store::now_ms().saturating_sub(ts) / 3_600_000;
    if age_hours < 24 {
        return ("0_today", "Heute");
    }
    if age_hours < 48 {
        return ("1_yesterday", "Gestern");
    }
    if age_hours < 24 * 7 {
        return ("2_week", "Letzte 7 Tage");
    }
    ("3_older", "Älter")
}
