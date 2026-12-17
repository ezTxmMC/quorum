use crate::app::QuorumApp;
use crate::i18n::tr;
use crate::state::catalog::provider_meta;
use crate::state::models::ChatSession;
use crate::state::store::{Route, SettingsTab, format_ago, short_path};
use crate::theme::{em, with_alpha};
use crate::ui::brand::provider_mark;
use crate::ui::icons::icon;
use crate::ui::motion::{SPRING_SMOOTH, backdrop_in, pop_in, pulsing_dot, spring_scalar_snapped};
use crate::ui::primitives::{
    btn, btn_ghost, btn_primary, h_divider, icon_btn, icon_btn_danger, island, island_float,
};
use gpui::{
    AnimationExt, AnyElement, Context, Empty, FontWeight, MouseButton, MouseDownEvent,
    SharedString, Window, div, prelude::*,
};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone, PartialEq, Eq)]
struct SidebarCacheKey {
    sessions_rev: u64,
    sessions_len: usize,
    runs_len: usize,
    query: String,
    group_by: String,
    sort_by: String,
    sort_order: String,
}

struct SidebarProjection {
    pinned: Vec<usize>,
    groups: Vec<(String, String, Vec<usize>)>,
    unpinned_count: usize,
}

thread_local! {
    static SIDEBAR_CACHE: RefCell<Option<(SidebarCacheKey, Arc<SidebarProjection>)>> =
        const { RefCell::new(None) };
}

fn cached_sidebar_projection(app: &QuorumApp, query: &str) -> Arc<SidebarProjection> {
    let cl = &app.store.data.settings.chat_list;
    let group_by = cl.group_by.as_deref().unwrap_or("project");
    let sort_by = cl.sort_by.as_deref().unwrap_or("updated");
    let sort_order = cl.sort_order.as_deref().unwrap_or("desc");
    let key = SidebarCacheKey {
        sessions_rev: app.store.sessions_rev,
        sessions_len: app.store.data.sessions.len(),
        runs_len: app.store.runs.len(),
        query: query.to_owned(),
        group_by: group_by.to_owned(),
        sort_by: sort_by.to_owned(),
        sort_order: sort_order.to_owned(),
    };
    if let Some(hit) = SIDEBAR_CACHE.with(|cell| {
        cell.borrow()
            .as_ref()
            .filter(|(k, _)| *k == key)
            .map(|(_, v)| Arc::clone(v))
    }) {
        return hit;
    }

    let id_to_idx: std::collections::HashMap<&str, usize> = app
        .store
        .data
        .sessions
        .iter()
        .enumerate()
        .map(|(i, s)| (s.id.as_str(), i))
        .collect();
    // Matches Sidebar.tsx:127: empty chats stay out of the sidebar list unless running.
    let sessions: Vec<&ChatSession> = app
        .store
        .filtered_sessions(query)
        .into_iter()
        .filter(|s| !s.messages.is_empty() || app.store.is_session_running(&s.id))
        .collect();

    let pinned: Vec<usize> = sessions
        .iter()
        .filter(|s| s.pinned.unwrap_or(false))
        .filter_map(|s| id_to_idx.get(s.id.as_str()).copied())
        .collect();
    let unpinned: Vec<&ChatSession> = sessions
        .into_iter()
        .filter(|s| !s.pinned.unwrap_or(false))
        .collect();
    let unpinned_count = unpinned.len();
    let groups = group_sessions(&unpinned, group_by)
        .into_iter()
        .map(|(k, label, items)| {
            let indices = items
                .into_iter()
                .filter_map(|s| id_to_idx.get(s.id.as_str()).copied())
                .collect();
            (k, label, indices)
        })
        .collect();

    let proj = Arc::new(SidebarProjection {
        pinned,
        groups,
        unpinned_count,
    });
    SIDEBAR_CACHE.with(|cell| {
        *cell.borrow_mut() = Some((key, Arc::clone(&proj)));
    });
    proj
}

#[derive(Clone, Copy)]
pub struct SidebarResizeDrag;

struct SidebarResizeGhost;

impl Render for SidebarResizeGhost {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

pub fn render_sidebar(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    if app.store.route == Route::Remote {
        return div().into_any_element();
    }

    let animating_close = !app.sidebar_open
        && app
            .sidebar_anim_until
            .is_some_and(|until| Instant::now() < until);
    if !app.sidebar_open && !animating_close {
        return div()
            .id("sidebar-hover-edge")
            .w(em(4.0))
            .h_full()
            .flex_shrink_0()
            .on_hover(cx.listener(|this, hovered: &bool, _win, cx| {
                if *hovered && !this.sidebar_open {
                    this.sidebar_open = true;
                    this.sidebar_anim_until = Some(Instant::now() + Duration::from_millis(380));
                    cx.notify();
                }
            }))
            .with_spring(
                "sidebar-slide",
                spring_scalar_snapped(SPRING_SMOOTH, 0.0, true),
                |el, _| el,
            )
            .into_any_element();
    }

    let content = if app.store.route == Route::ThreeD {
        render_threed_sidebar(app, cx)
    } else {
        render_chat_sidebar(app, cx)
    };

    let theme = &app.theme;
    let total_w = app.sidebar_width + 8.0;
    let target_w = if app.sidebar_open { total_w } else { 0.0 };
    let snap = app.sidebar_resizing;

    div()
        .h_full()
        .flex_shrink_0()
        .overflow_hidden()
        .child(
            div()
                .w(em(total_w))
                .h_full()
                .flex()
                .flex_shrink_0()
                .child(
                    island(theme)
                        .w(em(app.sidebar_width))
                        .h_full()
                        .flex()
                        .flex_col()
                        .overflow_hidden()
                        .child(content),
                )
                .child(
                    div()
                        .id("sidebar-resize-handle")
                        .group("sidebar-resize")
                        .w(em(8.0))
                        .h_full()
                        .flex_shrink_0()
                        .cursor_col_resize()
                        .flex()
                        .items_center()
                        .justify_center()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _ev: &MouseDownEvent, _win, cx| {
                                cx.stop_propagation();
                                this.sidebar_resizing = true;
                                cx.notify();
                            }),
                        )
                        .on_drag(SidebarResizeDrag, |_, _, _win, cx| {
                            cx.new(|_| SidebarResizeGhost)
                        })
                        .child(
                            div()
                                .w(em(2.0))
                                .h(em(44.0))
                                .rounded_full()
                                .bg(if app.sidebar_resizing {
                                    theme.accent
                                } else {
                                    gpui::transparent_black()
                                })
                                .group_hover("sidebar-resize", |s| {
                                    s.bg(with_alpha(theme.accent, 0.55))
                                }),
                        ),
                ),
        )
        .with_spring(
            "sidebar-slide",
            spring_scalar_snapped(SPRING_SMOOTH, target_w, snap),
            move |wrapper, width| {
                let clamped_w = width.max(0.0);
                let alpha = if total_w > 0.0 {
                    (clamped_w / total_w).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                wrapper.w(em(clamped_w)).opacity(alpha)
            },
        )
        .into_any_element()
}

pub fn render_sidebar_overlays(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    if !app.sidebar_open || app.store.route == Route::Remote {
        return div().into_any_element();
    }
    if app.sidebar_view_menu_open {
        return render_view_options_popover(app, cx);
    }
    if app.tools_menu_open {
        return render_tools_popover(app, cx);
    }
    div().into_any_element()
}

fn render_chat_sidebar(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;
    let query = app.sidebar_search.read(cx).text().to_owned();
    let needle = query.trim();

    let group_by = app
        .store
        .data
        .settings
        .chat_list
        .group_by
        .as_deref()
        .unwrap_or("project");
    let proj = cached_sidebar_projection(app, &query);
    let pinned_collapsed = app.store.collapsed_groups.contains("__pinned__");
    let main_section_collapsed = app.store.collapsed_groups.contains("__main_section__");

    let section_title = if group_by == "project" {
        tr(lang, "Projekte").to_uppercase()
    } else {
        tr(lang, "Chats").to_uppercase()
    };

    div()
        .size_full()
        .flex()
        .flex_col()
        .child(
            div()
                .px(em(10.0))
                .pt(em(10.0))
                .pb(em(6.0))
                .flex()
                .items_center()
                .gap(em(6.0))
                .child(
                    btn_primary(theme)
                        .id("sb-new-chat")
                        .flex_1()
                        .gap(em(7.0))
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            this.new_chat(None, None, cx);
                        }))
                        .child(icon("plus", 15.0, theme.accent_fg))
                        .child(tr(lang, "Neuer Chat")),
                )
                .child(
                    btn(theme)
                        .id("sb-workflows")
                        .px(em(10.0))
                        .gap(em(6.0))
                        .text_size(em(12.0))
                        .bg(if app.store.route == Route::Workflows {
                            theme.active
                        } else {
                            theme.surface
                        })
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            this.navigate(Route::Workflows, cx);
                        }))
                        .child(icon("workflow", 14.0, theme.accent))
                        .child(tr(lang, "Workflows")),
                ),
        )
        .child(
            div().px(em(10.0)).pb(em(8.0)).child(
                div()
                    .w_full()
                    .px(em(9.0))
                    .py(em(5.0))
                    .rounded(theme.radius_sm)
                    .bg(theme.input)
                    .border_1()
                    .border_color(theme.border)
                    .flex()
                    .items_center()
                    .gap(em(6.0))
                    .child(icon("search", 13.0, theme.subtle))
                    .child(div().flex_1().min_w_0().child(app.sidebar_search.clone()))
                    .when(!needle.is_empty(), |row| {
                        row.child(
                            div()
                                .id("sb-search-clear")
                                .cursor_pointer()
                                .p(em(2.0))
                                .rounded(em(4.0))
                                .hover(|s| s.bg(theme.hover))
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.sidebar_search.update(cx, |i, cx| i.clear(cx));
                                    cx.notify();
                                }))
                                .child(icon("x", 12.0, theme.subtle)),
                        )
                    }),
            ),
        )
        .child(
            div()
                .id("sidebar-sessions-scroll")
                .flex_1()
                .min_h_0()
                .px(em(8.0))
                .pb(em(8.0))
                .flex()
                .flex_col()
                .gap(em(4.0))
                .overflow_y_scroll()
                .when(!proj.pinned.is_empty(), |d| {
                    d.child(
                        div()
                            .w_full()
                            .pb(em(4.0))
                            .flex()
                            .flex_col()
                            .gap(em(1.0))
                            .child(
                                div()
                                    .id("sb-group-pinned")
                                    .px(em(6.0))
                                    .py(em(4.0))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _ev, _win, cx| {
                                        this.toggle_group_collapse("__pinned__", cx);
                                    }))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(em(4.0))
                                            .child(icon(
                                                if pinned_collapsed {
                                                    "chevron-right"
                                                } else {
                                                    "chevron-down"
                                                },
                                                11.0,
                                                theme.subtle,
                                            ))
                                            .child(
                                                div()
                                                    .text_size(em(10.5))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(theme.subtle)
                                                    .child(SharedString::from(
                                                        tr(lang, "Angeheftet").to_uppercase(),
                                                    )),
                                            ),
                                    )
                                    .child(
                                        div().text_size(em(10.5)).text_color(theme.subtle).child(
                                            SharedString::from(proj.pinned.len().to_string()),
                                        ),
                                    ),
                            )
                            .when(!pinned_collapsed, |list| {
                                list.children(proj.pinned.iter().filter_map(|&idx| {
                                    app.store
                                        .data
                                        .sessions
                                        .get(idx)
                                        .map(|s| render_chat_row(app, s, cx))
                                }))
                            }),
                    )
                })
                .child(
                    div()
                        .w_full()
                        .px(em(6.0))
                        .pt(em(2.0))
                        .pb(em(3.0))
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .id("sb-main-section-toggle")
                                .flex()
                                .items_center()
                                .gap(em(4.0))
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.toggle_group_collapse("__main_section__", cx);
                                }))
                                .child(icon(
                                    if main_section_collapsed {
                                        "chevron-right"
                                    } else {
                                        "chevron-down"
                                    },
                                    11.0,
                                    theme.subtle,
                                ))
                                .child(
                                    div()
                                        .text_size(em(10.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.subtle)
                                        .child(SharedString::from(format!(
                                            "{section_title} ({})",
                                            if group_by == "project" {
                                                proj.groups.len()
                                            } else {
                                                proj.unpinned_count
                                            }
                                        ))),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(em(2.0))
                                .child(
                                    icon_btn(theme, 24.0)
                                        .id("sb-add-project")
                                        .on_click(cx.listener(|this, _ev, _win, cx| {
                                            this.pick_and_create_project_chat(cx);
                                        }))
                                        .child(icon("folder-plus", 13.0, theme.subtle)),
                                )
                                .child(
                                    icon_btn(theme, 24.0)
                                        .id("sb-view-menu")
                                        .bg(if app.sidebar_view_menu_open {
                                            theme.active
                                        } else {
                                            gpui::transparent_black()
                                        })
                                        .on_click(cx.listener(|this, _ev, _win, cx| {
                                            this.sidebar_view_menu_open =
                                                !this.sidebar_view_menu_open;
                                            this.tools_menu_open = false;
                                            this.panels_menu_open = false;
                                            cx.notify();
                                        }))
                                        .child(icon(
                                            "sliders-horizontal",
                                            13.0,
                                            if app.sidebar_view_menu_open {
                                                theme.text
                                            } else {
                                                theme.subtle
                                            },
                                        )),
                                ),
                        ),
                )
                .when(!main_section_collapsed, |body| {
                    body.children(proj.groups.iter().map(|(group_key, group_label, items)| {
                        let collapsed = app.store.collapsed_groups.contains(group_key);
                        let toggle_key = group_key.clone();
                        let hover_key = group_key.clone();
                        let is_hovered =
                            app.hovered_project_key.as_deref() == Some(group_key.as_str());
                        let new_in_cwd = if group_by == "project" && !group_key.is_empty() {
                            Some(group_key.clone())
                        } else {
                            None
                        };
                        let count = items.len();
                        div()
                            .w_full()
                            .flex()
                            .flex_col()
                            .gap(em(1.0))
                            .when(!group_label.is_empty(), |d| {
                                d.child(
                                    div()
                                        .id(SharedString::from(format!("sb-grp-row-{group_key}")))
                                        .w_full()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap(em(4.0))
                                        .px(em(6.0))
                                        .py(em(5.0))
                                        .rounded(theme.radius_sm)
                                        .hover(|s| s.bg(theme.hover))
                                        .on_hover(cx.listener(
                                            move |this, hovered: &bool, _win, cx| {
                                                let changed = if *hovered {
                                                    let diff = this.hovered_project_key.as_deref()
                                                        != Some(hover_key.as_str());
                                                    if diff {
                                                        this.hovered_project_key =
                                                            Some(hover_key.clone());
                                                    }
                                                    diff
                                                } else if this.hovered_project_key.as_deref()
                                                    == Some(hover_key.as_str())
                                                {
                                                    this.hovered_project_key = None;
                                                    true
                                                } else {
                                                    false
                                                };
                                                if changed {
                                                    cx.notify();
                                                }
                                            },
                                        ))
                                        .child(
                                            div()
                                                .id(SharedString::from(format!(
                                                    "sb-grp-{group_key}"
                                                )))
                                                .flex_1()
                                                .min_w_0()
                                                .flex()
                                                .items_center()
                                                .gap(em(6.0))
                                                .cursor_pointer()
                                                .on_click(cx.listener(
                                                    move |this, _ev, _win, cx| {
                                                        this.toggle_group_collapse(&toggle_key, cx);
                                                    },
                                                ))
                                                .child(icon(
                                                    if collapsed {
                                                        "chevron-right"
                                                    } else {
                                                        "chevron-down"
                                                    },
                                                    12.0,
                                                    theme.subtle,
                                                ))
                                                .when(group_by == "project", |r| {
                                                    r.child(icon("folder", 14.0, theme.muted))
                                                })
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .text_size(em(12.5))
                                                        .font_weight(FontWeight::MEDIUM)
                                                        .text_color(theme.text)
                                                        .truncate()
                                                        .child(SharedString::from(
                                                            group_label.clone(),
                                                        )),
                                                ),
                                        )
                                        .child(if is_hovered {
                                            if let Some(cwd_path) = new_in_cwd {
                                                icon_btn(theme, 22.0)
                                                    .id(SharedString::from(format!(
                                                        "sb-grp-new-{cwd_path}"
                                                    )))
                                                    .on_click(cx.listener(
                                                        move |this, _ev, _win, cx| {
                                                            this.new_chat(
                                                                Some(cwd_path.clone()),
                                                                None,
                                                                cx,
                                                            );
                                                        },
                                                    ))
                                                    .child(icon("plus", 12.5, theme.muted))
                                                    .into_any_element()
                                            } else {
                                                div().into_any_element()
                                            }
                                        } else {
                                            div()
                                                .pr(em(2.0))
                                                .text_size(em(10.5))
                                                .text_color(theme.subtle)
                                                .flex_shrink_0()
                                                .child(SharedString::from(count.to_string()))
                                                .into_any_element()
                                        }),
                                )
                            })
                            .when(!collapsed, |list| {
                                list.child(
                                    div()
                                        .w_full()
                                        .flex()
                                        .flex_col()
                                        .gap(em(1.0))
                                        .when(group_by != "none", |inner| {
                                            inner
                                                .ml(em(12.0))
                                                .pl(em(4.0))
                                                .border_l_1()
                                                .border_color(theme.border)
                                        })
                                        .children(items.iter().filter_map(|&idx| {
                                            app.store
                                                .data
                                                .sessions
                                                .get(idx)
                                                .map(|s| render_chat_row(app, s, cx))
                                        })),
                                )
                            })
                    }))
                }),
        )
        .child(h_divider(theme))
        .child(
            div()
                .p(em(8.0))
                .flex()
                .items_center()
                .gap(em(4.0))
                .child(
                    btn_ghost(theme)
                        .id("sb-tools-toggle")
                        .flex_1()
                        .justify_start()
                        .gap(em(8.0))
                        .px(em(8.0))
                        .py(em(6.0))
                        .bg(if app.tools_menu_open {
                            theme.active
                        } else {
                            gpui::transparent_black()
                        })
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            this.tools_menu_open = !this.tools_menu_open;
                            this.sidebar_view_menu_open = false;
                            this.panels_menu_open = false;
                            cx.notify();
                        }))
                        .child(icon("layout-grid", 14.0, theme.muted))
                        .child(
                            div()
                                .text_size(em(12.5))
                                .text_color(theme.muted)
                                .child(tr(lang, "Werkzeuge & Mehr")),
                        ),
                )
                .child(
                    icon_btn(theme, 32.0)
                        .id("sb-settings-btn")
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            this.tools_menu_open = false;
                            this.open_settings(SettingsTab::General, cx);
                        }))
                        .child(icon("settings-2", 15.0, theme.muted)),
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
    let hovered = app.hovered_chat_id.as_deref() == Some(session.id.as_str());
    let sid_hover = session.id.clone();
    let sid_open = session.id.clone();
    let sid_tab = session.id.clone();
    let sid_pin = session.id.clone();
    let sid_del = session.id.clone();

    div()
        .id(SharedString::from(format!("chat-item-{}", session.id)))
        .w_full()
        .flex()
        .items_center()
        .gap(em(6.0))
        .px(em(8.0))
        .py(em(6.0))
        .rounded(theme.radius_sm)
        .bg(if active {
            theme.active
        } else {
            gpui::transparent_black()
        })
        .hover(|s| s.bg(if active { theme.active } else { theme.hover }))
        .on_hover(cx.listener(move |this, is_hovered: &bool, _win, cx| {
            let changed = if *is_hovered {
                let diff = this.hovered_chat_id.as_deref() != Some(sid_hover.as_str());
                if diff {
                    this.hovered_chat_id = Some(sid_hover.clone());
                }
                diff
            } else if this.hovered_chat_id.as_deref() == Some(sid_hover.as_str()) {
                this.hovered_chat_id = None;
                true
            } else {
                false
            };
            if changed {
                cx.notify();
            }
        }))
        .child(
            div()
                .id(SharedString::from(format!("chat-row-{}", session.id)))
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(em(8.0))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _ev, _win, cx| {
                    this.select_chat(&sid_open, false, cx);
                }))
                .child(provider_mark(&session.provider, 12.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(em(12.5))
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
        .when(hovered, |row| {
            row.child(
                div()
                    .flex()
                    .items_center()
                    .gap(em(1.0))
                    .flex_shrink_0()
                    .child(
                        icon_btn(theme, 22.0)
                            .id(SharedString::from(format!("pin-row-{}", session.id)))
                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                this.store.toggle_pin(&sid_pin);
                                cx.notify();
                            }))
                            .child(icon(
                                if pinned { "pin-off" } else { "pin" },
                                12.0,
                                if pinned { theme.accent } else { theme.subtle },
                            )),
                    )
                    .child(
                        icon_btn(theme, 22.0)
                            .id(SharedString::from(format!("tab-row-{}", session.id)))
                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                this.select_chat(&sid_tab, true, cx);
                            }))
                            .child(icon("panel-top", 12.0, theme.subtle)),
                    )
                    .child(
                        icon_btn_danger(theme, 22.0)
                            .id(SharedString::from(format!("del-row-{}", session.id)))
                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                this.delete_chat(&sid_del, cx);
                            }))
                            .child(icon("trash-2", 12.0, theme.subtle)),
                    ),
            )
        })
        .when(!hovered && running, |row| {
            row.child(pulsing_dot(
                SharedString::from(format!("sb-run-dot-{}", session.id)),
                theme.accent,
                em(6.0),
            ))
        })
        .when(!hovered && !running, |row| {
            row.when(pinned, |r| r.child(icon("pin", 11.0, theme.accent)))
                .child(
                    div()
                        .text_size(em(10.5))
                        .text_color(theme.subtle)
                        .flex_shrink_0()
                        .child(SharedString::from(format_ago(session.updated_at))),
                )
        })
        .into_any_element()
}

fn render_view_options_popover(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;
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

    let group_choices = [
        ("project", "folder", "Projekt"),
        ("date", "calendar", "Datum"),
        ("provider", "cpu", "Anbieter"),
        ("none", "list", "Ohne Gruppierung"),
    ];
    let sort_choices = [
        ("updated", "clock", "Zuletzt aktualisiert"),
        ("created", "calendar-plus", "Erstellungsdatum"),
        ("title", "a-large-small", "Titel"),
        ("messages", "messages-square", "Anzahl Nachrichten"),
    ];
    let left_offset = (app.sidebar_width - 210.0).max(16.0);

    backdrop_in(
        "sb-view-popover-bg",
        div()
            .id("sb-view-popover-backdrop")
            .absolute()
            .inset_0()
            .on_click(cx.listener(|this, _ev, _win, cx| {
                this.sidebar_view_menu_open = false;
                cx.notify();
            }))
            .child(
                div()
                    .absolute()
                    .top(em(152.0))
                    .left(em(left_offset))
                    .child(pop_in(
                        "sb-view-popover-pop",
                        island_float(theme)
                            .id("sb-view-popover-card")
                            .w(em(220.0))
                            .p(em(6.0))
                            .rounded(theme.radius)
                            .flex()
                            .flex_col()
                            .gap(em(2.0))
                            .on_click(|_ev, _win, cx| cx.stop_propagation())
                            .child(menu_heading(theme, "GRUPPIEREN"))
                            .children(group_choices.into_iter().map(|(id, ico, label)| {
                                let selected = id == group_by;
                                menu_option_row(
                                    theme,
                                    format!("grp-opt-{id}"),
                                    ico,
                                    label,
                                    selected,
                                )
                                .on_click(cx.listener(
                                    move |this, _ev, _win, cx| {
                                        this.store.data.settings.chat_list.group_by =
                                            Some(id.to_owned());
                                        this.store.mark_sessions_dirty();
                                        cx.notify();
                                    },
                                ))
                            }))
                            .child(div().my(em(4.0)).child(h_divider(theme)))
                            .child(menu_heading(theme, "SORTIEREN"))
                            .children(sort_choices.into_iter().map(|(id, ico, label)| {
                                let selected = id == sort_by;
                                menu_option_row(
                                    theme,
                                    format!("sort-opt-{id}"),
                                    ico,
                                    label,
                                    selected,
                                )
                                .on_click(cx.listener(
                                    move |this, _ev, _win, cx| {
                                        this.store.data.settings.chat_list.sort_by =
                                            Some(id.to_owned());
                                        this.store.mark_sessions_dirty();
                                        cx.notify();
                                    },
                                ))
                            }))
                            .child(
                                menu_option_row(
                                    theme,
                                    "sort-dir-toggle".to_owned(),
                                    if sort_order == "asc" {
                                        "arrow-up-narrow-wide"
                                    } else {
                                        "arrow-down-wide-narrow"
                                    },
                                    if sort_order == "asc" {
                                        "Aufsteigend"
                                    } else {
                                        "Absteigend"
                                    },
                                    false,
                                )
                                .on_click(cx.listener(
                                    |this, _ev, _win, cx| {
                                        let next = if this
                                            .store
                                            .data
                                            .settings
                                            .chat_list
                                            .sort_order
                                            .as_deref()
                                            == Some("asc")
                                        {
                                            "desc"
                                        } else {
                                            "asc"
                                        };
                                        this.store.data.settings.chat_list.sort_order =
                                            Some(next.to_owned());
                                        this.store.mark_sessions_dirty();
                                        cx.notify();
                                    },
                                )),
                            )
                            .child(div().my(em(4.0)).child(h_divider(theme)))
                            .child(
                                menu_option_row(
                                    theme,
                                    "sb-menu-import".to_owned(),
                                    "download",
                                    tr(lang, "Sessions importieren"),
                                    false,
                                )
                                .on_click(cx.listener(
                                    |this, _ev, _win, cx| {
                                        this.sidebar_view_menu_open = false;
                                        this.open_import_modal(cx);
                                    },
                                )),
                            ),
                    )),
            ),
    )
    .into_any_element()
}

fn render_tools_popover(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;

    backdrop_in(
        "sb-tools-popover-bg",
        div()
            .id("sb-tools-popover-backdrop")
            .absolute()
            .inset_0()
            .on_click(cx.listener(|this, _ev, _win, cx| {
                this.tools_menu_open = false;
                cx.notify();
            }))
            .child(
                div()
                    .absolute()
                    .bottom(em(56.0))
                    .left(em(16.0))
                    .child(pop_in(
                        "sb-tools-popover-pop",
                        island_float(theme)
                            .id("sb-tools-popover-card")
                            .w(em(230.0))
                            .p(em(5.0))
                            .rounded(theme.radius)
                            .flex()
                            .flex_col()
                            .gap(em(2.0))
                            .on_click(|_ev, _win, cx| cx.stop_propagation())
                            .child(
                                menu_option_row(
                                    theme,
                                    "sb-nav-models".to_owned(),
                                    "cpu",
                                    tr(lang, "Lokale Modelle"),
                                    app.store.route == Route::Models,
                                )
                                .on_click(cx.listener(
                                    |this, _ev, _win, cx| {
                                        this.tools_menu_open = false;
                                        this.navigate(Route::Models, cx);
                                    },
                                )),
                            )
                            .child(
                                menu_option_row(
                                    theme,
                                    "sb-nav-tools".to_owned(),
                                    "wrench",
                                    tr(lang, "CLI-Werkzeuge"),
                                    app.store.route == Route::Tools,
                                )
                                .on_click(cx.listener(
                                    |this, _ev, _win, cx| {
                                        this.tools_menu_open = false;
                                        this.navigate(Route::Tools, cx);
                                    },
                                )),
                            )
                            .child(div().my(em(3.0)).child(h_divider(theme)))
                            .child(
                                menu_option_row(
                                    theme,
                                    "sb-nav-import".to_owned(),
                                    "download",
                                    tr(lang, "Sessions importieren"),
                                    false,
                                )
                                .on_click(cx.listener(
                                    |this, _ev, _win, cx| {
                                        this.tools_menu_open = false;
                                        this.open_import_modal(cx);
                                    },
                                )),
                            ),
                    )),
            ),
    )
    .into_any_element()
}

fn menu_heading(theme: &crate::theme::Theme, title: &'static str) -> gpui::Div {
    div()
        .px(em(8.0))
        .py(em(3.0))
        .text_size(em(10.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme.subtle)
        .child(title)
}

fn menu_option_row(
    theme: &crate::theme::Theme,
    id: String,
    ico: &'static str,
    label: &'static str,
    selected: bool,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(SharedString::from(id))
        .w_full()
        .px(em(8.0))
        .py(em(6.0))
        .rounded(theme.radius_sm)
        .flex()
        .items_center()
        .justify_between()
        .gap(em(8.0))
        .cursor_pointer()
        .bg(if selected {
            theme.active
        } else {
            gpui::transparent_black()
        })
        .hover(|s| s.bg(theme.hover))
        .child(
            div()
                .flex()
                .items_center()
                .gap(em(8.0))
                .child(icon(
                    ico,
                    13.5,
                    if selected { theme.accent } else { theme.muted },
                ))
                .child(
                    div()
                        .text_size(em(12.0))
                        .text_color(if selected { theme.text } else { theme.muted })
                        .child(label),
                ),
        )
        .when(selected, |d| d.child(icon("check", 12.5, theme.accent)))
}

fn render_threed_sidebar(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;

    div()
        .size_full()
        .flex()
        .flex_col()
        .child(
            div().p(em(10.0)).pb(em(6.0)).child(
                btn_primary(theme)
                    .id("sb-new-3d")
                    .w_full()
                    .gap(em(7.0))
                    .on_click(cx.listener(|this, _ev, _win, cx| {
                        this.create_threed_project(cx);
                    }))
                    .child(icon("plus", 15.0, theme.accent_fg))
                    .child(tr(lang, "Neues 3D-Projekt")),
            ),
        )
        .child(
            div()
                .px(em(14.0))
                .py(em(4.0))
                .text_size(em(10.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.subtle)
                .child(SharedString::from(format!(
                    "PROJEKTE ({})",
                    app.store.threed_projects.len()
                ))),
        )
        .child(
            div()
                .id("sb-3d-list")
                .flex_1()
                .min_h_0()
                .px(em(8.0))
                .pb(em(8.0))
                .flex()
                .flex_col()
                .gap(em(2.0))
                .overflow_y_scroll()
                .when(app.store.threed_projects.is_empty(), |d| {
                    d.child(
                        div()
                            .p(em(10.0))
                            .text_size(em(12.0))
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
                        .gap(em(8.0))
                        .px(em(8.0))
                        .py(em(7.0))
                        .rounded(theme.radius_sm)
                        .bg(if active {
                            theme.active
                        } else {
                            gpui::transparent_black()
                        })
                        .hover(|s| s.bg(if active { theme.active } else { theme.hover }))
                        .child(icon(
                            "cuboid",
                            14.0,
                            if active { theme.accent } else { theme.muted },
                        ))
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
                                        .text_size(em(12.5))
                                        .text_color(if active { theme.text } else { theme.muted })
                                        .truncate()
                                        .child(SharedString::from(proj.name.clone())),
                                )
                                .child(
                                    div()
                                        .text_size(em(10.5))
                                        .text_color(theme.subtle)
                                        .child(SharedString::from(format_ago(proj.updated_at))),
                                ),
                        )
                        .child(
                            icon_btn_danger(theme, 22.0)
                                .id(SharedString::from(format!("3d-del-{}", proj.id)))
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    this.delete_threed_project(&del_id, cx);
                                }))
                                .child(icon("trash-2", 12.0, theme.subtle)),
                        )
                })),
        )
        .child(h_divider(theme))
        .child(
            div().p(em(8.0)).child(
                btn_ghost(theme)
                    .id("sb-3d-tools-btn")
                    .w_full()
                    .justify_between()
                    .px(em(8.0))
                    .py(em(6.0))
                    .on_click(cx.listener(|this, _ev, _win, cx| {
                        this.open_settings(SettingsTab::General, cx);
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(em(8.0))
                            .child(icon("wrench", 14.0, theme.muted))
                            .child(
                                div()
                                    .text_size(em(12.5))
                                    .text_color(theme.muted)
                                    .child("Blockbench & Blender"),
                            ),
                    )
                    .child(icon("chevron-right", 13.0, theme.subtle)),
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

    let mut buckets: BTreeMap<String, (String, Vec<&'a ChatSession>)> = BTreeMap::new();
    for &session in sessions {
        let (key, label) = match group_by {
            "provider" => {
                let meta = provider_meta(&session.provider);
                (session.provider.clone(), meta.name.to_owned())
            }
            "date" => {
                let bucket = date_bucket(session.updated_at);
                (bucket.0.to_owned(), bucket.1.to_owned())
            }
            _ => {
                if session.cwd.trim().is_empty() {
                    ("__none__".to_owned(), "Ohne Ordner".to_owned())
                } else {
                    let display = project_basename(&session.cwd);
                    (session.cwd.clone(), display)
                }
            }
        };
        buckets
            .entry(key)
            .or_insert_with(|| (label, Vec::new()))
            .1
            .push(session);
    }

    let mut out: Vec<(String, String, Vec<&'a ChatSession>)> = buckets
        .into_iter()
        .map(|(k, (label, items))| (k, label, items))
        .collect();
    if group_by != "date" {
        out.sort_by(|a, b| {
            let max_a = a.2.iter().map(|s| s.updated_at).max().unwrap_or(0);
            let max_b = b.2.iter().map(|s| s.updated_at).max().unwrap_or(0);
            max_b.cmp(&max_a)
        });
    }
    out
}

fn project_basename(cwd: &str) -> String {
    let trimmed = cwd.trim_end_matches(['/', '\\']);
    if let Some(last) = trimmed.rsplit(['/', '\\']).next()
        && !last.is_empty()
    {
        return last.to_owned();
    }
    short_path(cwd)
}

fn date_bucket(ts_ms: u64) -> (&'static str, &'static str) {
    let now = crate::state::store::now_ms();
    let age_days = now.saturating_sub(ts_ms) / 86_400_000;
    if age_days == 0 {
        return ("0_today", "Heute");
    }
    if age_days == 1 {
        return ("1_yesterday", "Gestern");
    }
    if age_days <= 7 {
        return ("2_week", "Letzte 7 Tage");
    }
    if age_days <= 30 {
        return ("3_month", "Letzte 30 Tage");
    }
    ("4_older", "Älter")
}
