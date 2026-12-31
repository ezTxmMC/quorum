use crate::app::QuorumApp;
use crate::i18n::tr;
use crate::state::catalog::provider_meta;
use crate::state::context::effective_chat_mode;
use crate::state::models::ChatSession;
use crate::state::store::{Route, SettingsTab, format_ago, search_snippet, short_path};
use crate::state::usage::local_midnight_ms;
use crate::theme::{Theme, em, with_alpha};
use crate::ui::brand::provider_mark;
use crate::ui::icons::icon;
use crate::ui::motion::{
    SPRING_SMOOTH, backdrop_in, disclosure_chevron, disclosure_enter, pop_in, pulsing_dot,
    smooth_scroll_y, spinning_icon, spring_scalar_snapped, tab_enter,
};
use crate::ui::primitives::{
    btn, btn_ghost, btn_primary, h_divider, icon_btn, icon_btn_danger, icon_for_btn,
    icon_for_danger_btn, island, island_float, section_eyebrow, simple_tooltip,
};
use gpui::{
    AnimationExt, AnyElement, ClickEvent, Context, CursorStyle, DragMoveEvent, Empty, FontWeight,
    MouseButton, MouseDownEvent, SharedString, Window, div, prelude::*,
};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Instant;

#[derive(Clone, PartialEq, Eq)]
struct SidebarCacheKey {
    sidebar_rev: u64,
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
        sidebar_rev: app.store.sidebar_rev,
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
        .filter(|s| s.has_messages() || app.store.is_session_running(&s.id))
        .collect();

    let mut pinned: Vec<usize> = sessions
        .iter()
        .filter(|s| s.pinned.unwrap_or(false))
        .filter_map(|s| id_to_idx.get(s.id.as_str()).copied())
        .collect();
    let pinned_order = &app.store.data.settings.pinned_order;
    if !pinned_order.is_empty() {
        pinned.sort_by_key(|&idx| {
            let id = app.store.data.sessions[idx].id.as_str();
            pinned_order
                .iter()
                .position(|entry| entry == id)
                .unwrap_or(usize::MAX)
        });
    }
    let unpinned: Vec<&ChatSession> = sessions
        .into_iter()
        .filter(|s| !s.pinned.unwrap_or(false))
        .collect();
    let unpinned_count = unpinned.len();
    let projects = if query.trim().is_empty() {
        app.store.data.projects.as_slice()
    } else {
        &[]
    };
    let groups = group_sessions(
        &unpinned,
        group_by,
        sort_by,
        sort_order,
        projects,
        &app.store.data.hidden,
    )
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

#[derive(Clone, Debug)]
pub struct PinnedChatDrag {
    pub session_id: String,
    pub title: String,
    pub provider: String,
}

struct PinnedChatDragGhost {
    title: String,
    provider: String,
    theme: Theme,
}

impl Render for PinnedChatDragGhost {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.theme;
        div()
            .px(em(10.0))
            .py(em(5.5))
            .max_w(em(230.0))
            .rounded(theme.radius_sm)
            .bg(theme.overlay)
            .border_1()
            .border_color(with_alpha(theme.accent, 0.75))
            .shadow_md()
            .opacity(0.95)
            .flex()
            .items_center()
            .gap(em(6.0))
            .child(icon("grip-vertical", 11.0, theme.accent))
            .child(provider_mark(&self.provider, 12.0))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(em(12.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.text)
                    .truncate()
                    .child(SharedString::from(self.title.clone())),
            )
    }
}

fn render_pinned_drop_indicator(theme: &Theme, at_bottom: bool) -> AnyElement {
    let line = div()
        .absolute()
        .left(em(6.0))
        .right(em(6.0))
        .h(em(2.0))
        .rounded_full()
        .bg(theme.accent)
        .flex()
        .items_center()
        .child(
            div()
                .ml(em(-2.0))
                .w(em(5.0))
                .h(em(5.0))
                .rounded_full()
                .bg(theme.accent),
        );
    if at_bottom {
        return line.bottom(em(-1.0)).into_any_element();
    }
    line.top(em(-1.0)).into_any_element()
}

pub fn render_sidebar(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    if app.store.route == Route::Remote && !app.remote_ui.is_connected_client() {
        return div().into_any_element();
    }

    let animating_close = !app.sidebar_open
        && app
            .sidebar_anim_until
            .is_some_and(|until| Instant::now() < until);
    if !app.sidebar_open && !animating_close {
        let theme = app.theme;
        let lang = app.lang;
        return div()
            .id("sidebar-edge-handle")
            .group("sb-edge")
            .w(em(10.0))
            .h_full()
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .tooltip(simple_tooltip(
                theme,
                tr(lang, "Seitenleiste öffnen"),
                Some("Ctrl+B"),
            ))
            .on_click(cx.listener(|this, _ev, _win, cx| {
                this.toggle_sidebar(cx);
            }))
            .child(
                div()
                    .w(em(3.0))
                    .h(em(44.0))
                    .rounded_full()
                    .bg(gpui::transparent_black())
                    .group_hover("sb-edge", move |s| s.bg(with_alpha(theme.accent, 0.55))),
            )
            .with_spring(
                "sidebar-slide",
                spring_scalar_snapped(SPRING_SMOOTH, 0.0, true),
                |el, _| el,
            )
            .into_any_element();
    }

    let (route_tag, content) = match app.store.route {
        Route::Conversation => ("conv", render_conversation_sidebar(app, cx)),
        Route::ThreeD => ("3d", render_threed_sidebar(app, cx)),
        Route::Remote => (
            "remote",
            crate::views::remote::render_remote_sidebar(app, cx),
        ),
        _ => ("chat", render_chat_sidebar(app, cx)),
    };
    let content = tab_enter(
        SharedString::from(format!("sb-route-{route_tag}")),
        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .child(content),
    );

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
                            cx.listener(|this, ev: &MouseDownEvent, _win, cx| {
                                cx.stop_propagation();
                                if ev.click_count >= 2 {
                                    this.sidebar_width = 272.0;
                                    this.sidebar_resizing = false;
                                    this.store.data.settings.sidebar_width = Some(272.0);
                                    this.store.mark_dirty();
                                    cx.notify();
                                    return;
                                }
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
                        let match_total = proj.pinned.len() + proj.unpinned_count;
                        row.child(
                            div()
                                .px(em(5.0))
                                .py(em(1.0))
                                .rounded_full()
                                .bg(theme.surface)
                                .text_size(em(10.0))
                                .text_color(theme.subtle)
                                .child(SharedString::from(match_total.to_string())),
                        )
                        .child(
                            icon_btn(theme, 20.0)
                                .id("sb-search-clear")
                                .tooltip(simple_tooltip(
                                    *theme,
                                    tr(lang, "Suche leeren"),
                                    None,
                                ))
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.sidebar_search.update(cx, |i, cx| i.clear(cx));
                                    cx.notify();
                                }))
                                .child(icon_for_btn("x", 12.0, theme)),
                        )
                    }),
            ),
        )
        .child(
            smooth_scroll_y("sidebar-sessions-scroll")
                .flex_1()
                .min_h_0()
                .px(em(8.0))
                .pb(em(8.0))
                .flex()
                .flex_col()
                .gap(em(4.0))
                .when(
                    app.profile_loading && app.store.data.sessions.is_empty(),
                    |d| {
                        d.child(
                            div()
                                .w_full()
                                .px(em(10.0))
                                .py(em(14.0))
                                .flex()
                                .items_center()
                                .gap(em(8.0))
                                .text_size(em(12.0))
                                .text_color(theme.subtle)
                                .child(spinning_icon(
                                    "sb-boot-spin",
                                    "loader-circle",
                                    13.0,
                                    theme.accent,
                                ))
                                .child(tr(lang, "Chats werden geladen …")),
                        )
                    },
                )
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
                                            .child(disclosure_chevron(
                                                "sb-chev-pinned",
                                                !pinned_collapsed,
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
                            .when(!pinned_collapsed || !needle.is_empty(), |list| {
                                let can_reorder = proj.pinned.len() >= 2;
                                list.child(disclosure_enter(
                                    "sb-list-pinned",
                                    div()
                                        .w_full()
                                        .flex()
                                        .flex_col()
                                        .children(proj.pinned.iter().filter_map(|&idx| {
                                            app.store.data.sessions.get(idx).map(|s| {
                                                render_chat_row(
                                                    app,
                                                    s,
                                                    group_by,
                                                    needle,
                                                    can_reorder,
                                                    cx,
                                                )
                                            })
                                        })),
                                ))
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
                                .child(disclosure_chevron(
                                    "sb-chev-main",
                                    !main_section_collapsed,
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
                                        .tooltip(simple_tooltip(
                                            *theme,
                                            tr(lang, "Projektordner hinzufügen"),
                                            None,
                                        ))
                                        .on_click(cx.listener(|this, _ev, _win, cx| {
                                            this.pick_and_create_project_chat(cx);
                                        }))
                                        .child(icon_for_btn("folder-plus", 13.0, theme)),
                                )
                                .child(
                                    icon_btn(theme, 24.0)
                                        .id("sb-view-menu")
                                        .tooltip(simple_tooltip(
                                            *theme,
                                            tr(lang, "Ansicht & Sortierung"),
                                            None,
                                        ))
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
                                            this.clear_composer_popover_flags();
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
                .when(!main_section_collapsed && proj.groups.is_empty(), |body| {
                    let has_query = !needle.is_empty();
                    body.child(
                        div()
                            .w_full()
                            .px(em(12.0))
                            .py(em(22.0))
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(em(8.0))
                            .child(icon(
                                if has_query {
                                    "search"
                                } else {
                                    "message-square-dashed"
                                },
                                18.0,
                                theme.subtle,
                            ))
                            .child(
                                div()
                                    .text_size(em(12.0))
                                    .text_color(theme.subtle)
                                    .child(if has_query {
                                        tr(lang, "Keine passenden Chats gefunden.")
                                    } else {
                                        tr(lang, "Noch keine Chats vorhanden.")
                                    }),
                            )
                            .when(has_query, |col| {
                                col.child(
                                    btn_ghost(theme)
                                        .id("sb-empty-clear-search")
                                        .on_click(cx.listener(|this, _ev, _win, cx| {
                                            this.sidebar_search.update(cx, |i, cx| i.clear(cx));
                                            cx.notify();
                                        }))
                                        .child(tr(lang, "Suche leeren")),
                                )
                            })
                            .when(!has_query, |col| {
                                col.child(
                                    btn(theme)
                                        .id("sb-empty-import")
                                        .on_click(cx.listener(|this, _ev, _win, cx| {
                                            this.open_import_modal(cx);
                                        }))
                                        .child(icon("download", 12.5, theme.accent))
                                        .child(tr(lang, "Sessions importieren")),
                                )
                            }),
                    )
                })
                .when(!main_section_collapsed || !needle.is_empty(), |body| {
                    body.children(proj.groups.iter().map(|(group_key, group_label, items)| {
                        let collapsed =
                            needle.is_empty() && app.store.collapsed_groups.contains(group_key);
                        let toggle_key = group_key.clone();
                        let row_group = SharedString::from(format!("sb-grp-g-{group_key}"));
                        let is_real_project = group_by == "project"
                            && !group_key.is_empty()
                            && group_key != "__none__";
                        let group_new_target = if is_real_project {
                            Some(("project", group_key.clone()))
                        } else if group_by == "provider" && !group_key.is_empty() {
                            Some(("provider", group_key.clone()))
                        } else if group_by == "mode" && !group_key.is_empty() {
                            Some(("mode", group_key.clone()))
                        } else {
                            None
                        };
                        let confirming_hide = is_real_project
                            && app.confirm_hide_project.as_deref() == Some(group_key.as_str());
                        let proj_move_key = group_key.clone();
                        let proj_hide_key = group_key.clone();
                        let proj_hide_confirm_key = group_key.clone();
                        let count = items.len();
                        // Even when a group is collapsed, keep the currently active chat visible.
                        let active_in_collapsed: Vec<usize> = if collapsed {
                            items
                                .iter()
                                .copied()
                                .filter(|&idx| {
                                    app.store.data.sessions.get(idx).is_some_and(|s| {
                                        app.store.active_session_id.as_deref()
                                            == Some(s.id.as_str())
                                    })
                                })
                                .collect()
                        } else {
                            Vec::new()
                        };
                        div()
                            .w_full()
                            .flex()
                            .flex_col()
                            .gap(em(1.0))
                            .when(!group_label.is_empty(), |d| {
                                d.child(
                                    div()
                                        .id(SharedString::from(format!("sb-grp-row-{group_key}")))
                                        .group(row_group.clone())
                                        .w_full()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap(em(4.0))
                                        .px(em(6.0))
                                        .py(em(5.0))
                                        .rounded(theme.radius_sm)
                                        .hover(|s| s.bg(theme.hover))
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
                                                .child(disclosure_chevron(
                                                    SharedString::from(format!(
                                                        "sb-chev-grp-{group_key}"
                                                    )),
                                                    !collapsed,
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
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(em(2.0))
                                                .flex_shrink_0()
                                                .when_some(group_new_target, |slot, (kind, val)| {
                                                    slot.child(
                                                        div()
                                                            .opacity(0.0)
                                                            .group_hover(row_group.clone(), |s| {
                                                                s.opacity(1.0)
                                                            })
                                                            .child(
                                                                icon_btn(theme, 20.0)
                                                                    .id(SharedString::from(format!(
                                                                        "sb-grp-new-{kind}-{val}"
                                                                    )))
                                                                    .tooltip(simple_tooltip(
                                                                        *theme,
                                                                        tr(lang, "Neuer Chat"),
                                                                        None,
                                                                    ))
                                                                    .on_click(cx.listener(
                                                                        move |this, _ev, _win, cx| {
                                                                            match kind {
                                                                                "project" => this.new_chat(
                                                                                    Some(val.clone()),
                                                                                    None,
                                                                                    cx,
                                                                                ),
                                                                                "provider" => this.new_chat(
                                                                                    None,
                                                                                    Some(val.clone()),
                                                                                    cx,
                                                                                ),
                                                                                "mode" => {
                                                                                    this.new_chat(None, None, cx);
                                                                                    this.switch_chat_mode_active(
                                                                                        &val, cx,
                                                                                    );
                                                                                }
                                                                                _ => {}
                                                                            }
                                                                        },
                                                                    ))
                                                                    .child(icon_for_btn(
                                                                        "plus", 12.0, theme,
                                                                    )),
                                                            ),
                                                    )
                                                })
                                                .when(is_real_project, |slot| {
                                                    slot.child(
                                                        div()
                                                            .opacity(if confirming_hide {
                                                                1.0
                                                            } else {
                                                                0.0
                                                            })
                                                            .group_hover(row_group.clone(), |s| {
                                                                s.opacity(1.0)
                                                            })
                                                            .flex()
                                                            .items_center()
                                                            .gap(em(2.0))
                                                            .child(
                                                                icon_btn(theme, 20.0)
                                                                    .id(SharedString::from(format!(
                                                                        "sb-grp-mv-{proj_move_key}"
                                                                    )))
                                                                    .tooltip(simple_tooltip(
                                                                        *theme,
                                                                        tr(lang, "Projektordner verschieben"),
                                                                        None,
                                                                    ))
                                                                    .on_click(cx.listener(
                                                                        move |this, _ev, _win, cx| {
                                                                            this.pick_move_project(
                                                                                proj_move_key.clone(),
                                                                                cx,
                                                                            );
                                                                        },
                                                                    ))
                                                                    .child(icon_for_btn(
                                                                        "folder-input",
                                                                        11.5,
                                                                        theme,
                                                                    )),
                                                            )
                                                            .child(if confirming_hide {
                                                                btn_ghost(theme)
                                                                    .id(SharedString::from(format!(
                                                                        "sb-grp-hide-ok-{proj_hide_confirm_key}"
                                                                    )))
                                                                    .px(em(5.0))
                                                                    .py(em(1.5))
                                                                    .bg(theme.bad_soft)
                                                                    .text_size(em(10.0))
                                                                    .text_color(theme.bad)
                                                                    .on_click(cx.listener(
                                                                        move |this, _ev, _win, cx| {
                                                                            this.confirm_hide_project =
                                                                                None;
                                                                            this.store.remove_project(
                                                                                &proj_hide_confirm_key,
                                                                            );
                                                                            cx.notify();
                                                                        },
                                                                    ))
                                                                    .child("Ausblenden?")
                                                                    .into_any_element()
                                                            } else {
                                                                icon_btn(theme, 20.0)
                                                                    .id(SharedString::from(format!(
                                                                        "sb-grp-hide-{proj_hide_key}"
                                                                    )))
                                                                    .tooltip(simple_tooltip(
                                                                        *theme,
                                                                        tr(lang, "Projekt ausblenden"),
                                                                        None,
                                                                    ))
                                                                    .on_click(cx.listener(
                                                                        move |this, _ev, _win, cx| {
                                                                            this.confirm_hide_project =
                                                                                Some(
                                                                                    proj_hide_key
                                                                                        .clone(),
                                                                                );
                                                                            cx.notify();
                                                                        },
                                                                    ))
                                                                    .child(icon_for_btn(
                                                                        "eye-off", 11.5, theme,
                                                                    ))
                                                                    .into_any_element()
                                                            }),
                                                    )
                                                })
                                                .child(
                                                    div()
                                                        .pr(em(2.0))
                                                        .text_size(em(10.5))
                                                        .text_color(theme.subtle)
                                                        .child(SharedString::from(
                                                            count.to_string(),
                                                        )),
                                                ),
                                        ),
                                )
                            })
                            .when(!collapsed || !active_in_collapsed.is_empty(), |list| {
                                let render_indices: &[usize] = if collapsed {
                                    &active_in_collapsed
                                } else {
                                    items.as_slice()
                                };
                                let inner = div()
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
                                    .children(render_indices.iter().filter_map(|&idx| {
                                        app.store.data.sessions.get(idx).map(|s| {
                                            render_chat_row(app, s, group_by, needle, false, cx)
                                        })
                                    }));
                                list.child(if !collapsed {
                                    disclosure_enter(
                                        SharedString::from(format!("sb-grp-body-{group_key}")),
                                        inner,
                                    )
                                } else {
                                    inner.into_any_element()
                                })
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
                        .tooltip(simple_tooltip(
                            *theme,
                            tr(lang, "Einstellungen"),
                            Some("Ctrl+,"),
                        ))
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            this.tools_menu_open = false;
                            this.open_settings(SettingsTab::General, cx);
                        }))
                        .child(icon_for_btn("settings-2", 15.0, theme)),
                ),
        )
        .into_any_element()
}

fn render_chat_row(
    app: &QuorumApp,
    session: &ChatSession,
    group_by: &str,
    needle: &str,
    draggable_pinned: bool,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;
    let active = app.store.route == Route::Chat
        && app.store.active_session_id.as_deref() == Some(session.id.as_str());
    let running = app.store.is_session_running(&session.id);
    let pinned = session.pinned.unwrap_or(false);
    let is_renaming = app.renaming_chat_id.as_deref() == Some(session.id.as_str());
    let row_group = SharedString::from(format!("chat-g-{}", session.id));
    let sid_open = session.id.clone();
    let sid_tab = session.id.clone();
    let sid_pin = session.id.clone();
    let sid_rename = session.id.clone();
    let sid_move = session.id.clone();
    let sid_del = session.id.clone();
    let snippet = (!needle.is_empty())
        .then(|| search_snippet(session, needle))
        .flatten();
    let proj_sub = (group_by != "project" && !session.cwd.trim().is_empty())
        .then(|| project_basename(&session.cwd));

    if is_renaming {
        return div()
            .id(SharedString::from(format!("chat-rename-{}", session.id)))
            .w_full()
            .flex()
            .items_center()
            .gap(em(6.0))
            .px(em(8.0))
            .py(em(4.5))
            .rounded(theme.radius_sm)
            .bg(theme.input)
            .border_1()
            .border_color(theme.accent)
            .child(provider_mark(&session.provider, 12.0))
            .child(div().flex_1().min_w_0().child(app.rename_input.clone()))
            .child(
                icon_btn(theme, 20.0)
                    .id(SharedString::from(format!("rename-ok-{}", session.id)))
                    .tooltip(simple_tooltip(*theme, tr(lang, "Speichern"), None))
                    .on_click(cx.listener(|this, _ev, win, cx| {
                        let title = this.rename_input.read(cx).text().to_owned();
                        this.commit_chat_rename(&title, win, cx);
                    }))
                    .child(icon("check", 12.0, theme.ok)),
            )
            .child(
                icon_btn(theme, 20.0)
                    .id(SharedString::from(format!("rename-cancel-{}", session.id)))
                    .tooltip(simple_tooltip(*theme, tr(lang, "Abbrechen"), Some("Esc")))
                    .on_click(cx.listener(|this, _ev, win, cx| {
                        this.cancel_chat_rename(win, cx);
                    }))
                    .child(icon_for_btn("x", 12.0, theme)),
            )
            .into_any_element();
    }

    let has_active_goal = session.goal.as_ref().is_some_and(|g| g.status.is_active());
    let has_draft = app.drafts_by_chat.contains_key(&session.id);
    let sid_mid = session.id.clone();
    let sid_dbl = session.id.clone();
    let is_being_dragged =
        draggable_pinned && app.pinned_drag_id.as_deref() == Some(session.id.as_str());
    let drop_indicator = draggable_pinned
        .then(|| {
            app.pinned_drag_target
                .as_ref()
                .filter(|(tid, _)| tid == &session.id)
                .map(|(_, after)| *after)
        })
        .flatten();
    let drag_payload = PinnedChatDrag {
        session_id: session.id.clone(),
        title: session.title.clone(),
        provider: session.provider.clone(),
    };
    let drag_theme = *theme;
    let sid_click_open = sid_open.clone();
    let sid_click_dbl = sid_dbl.clone();
    let sid_drag_move = session.id.clone();
    let sid_drop = session.id.clone();

    div()
        .id(SharedString::from(format!("chat-item-{}", session.id)))
        .group(row_group.clone())
        .relative()
        .w_full()
        .flex()
        .items_center()
        .gap(em(6.0))
        .px(em(8.0))
        .py(em(theme.density.sidebar_row_py()))
        .rounded(theme.radius_sm)
        .bg(if active {
            theme.active
        } else {
            gpui::transparent_black()
        })
        .hover(|s| s.bg(if active { theme.active } else { theme.hover }))
        .when(is_being_dragged, |d| d.opacity(0.42))
        .on_mouse_down(
            MouseButton::Middle,
            cx.listener(move |this, _ev, _win, cx| {
                this.select_chat(&sid_mid, true, cx);
            }),
        )
        // Pinned rows share `on_click` and `on_drag` on the same container so GPUI cancels
        // click selection as soon as pointer travel exceeds the drag threshold.
        .when(draggable_pinned, |row| {
            row.cursor_grab()
                .on_click(cx.listener(move |this, ev: &ClickEvent, win, cx| {
                    if ev.modifiers().control || ev.modifiers().platform {
                        this.select_chat(&sid_click_open, true, cx);
                    } else if ev.click_count() >= 2 {
                        this.start_chat_rename(&sid_click_dbl, win, cx);
                    } else {
                        this.select_chat(&sid_click_open, false, cx);
                    }
                }))
                .on_drag(drag_payload, move |drag, _offset, _win, cx| {
                    let title = drag.title.clone();
                    let provider = drag.provider.clone();
                    cx.new(|_| PinnedChatDragGhost {
                        title,
                        provider,
                        theme: drag_theme,
                    })
                })
                .can_drop(|value, _win, _cx| value.is::<PinnedChatDrag>())
                .on_drag_move(cx.listener(
                    move |this, ev: &DragMoveEvent<PinnedChatDrag>, window, cx| {
                        let dragged_id = ev.drag(cx).session_id.clone();
                        let mut changed = false;
                        if this.pinned_drag_id.as_deref() != Some(dragged_id.as_str()) {
                            this.pinned_drag_id = Some(dragged_id.clone());
                            changed = true;
                        }
                        if ev.bounds.contains(&ev.event.position) {
                            cx.set_active_drag_cursor_style(CursorStyle::ClosedHand, window);
                            let mid_y = ev.bounds.origin.y + ev.bounds.size.height * 0.5;
                            let after = ev.event.position.y >= mid_y;
                            let next = if dragged_id == sid_drag_move {
                                None
                            } else {
                                Some((sid_drag_move.clone(), after))
                            };
                            if this.pinned_drag_target != next {
                                this.pinned_drag_target = next;
                                changed = true;
                            }
                        } else if this
                            .pinned_drag_target
                            .as_ref()
                            .is_some_and(|(tid, _)| tid == &sid_drag_move)
                        {
                            this.pinned_drag_target = None;
                            changed = true;
                        }
                        if changed {
                            cx.notify();
                        }
                    },
                ))
                .on_drop(cx.listener(move |this, drag: &PinnedChatDrag, _win, cx| {
                    let insert_after = this
                        .pinned_drag_target
                        .as_ref()
                        .filter(|(tid, _)| tid == &sid_drop)
                        .is_some_and(|(_, after)| *after);
                    this.reorder_pinned_chat(&drag.session_id, &sid_drop, insert_after, cx);
                }))
        })
        .when_some(drop_indicator, |row, after| {
            row.child(render_pinned_drop_indicator(theme, after))
        })
        .child(
            div()
                .id(SharedString::from(format!("chat-row-{}", session.id)))
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(em(if draggable_pinned { 6.0 } else { 8.0 }))
                .when(!draggable_pinned, |d| {
                    d.cursor_pointer().on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, ev: &MouseDownEvent, win, cx| {
                            if ev.modifiers.control || ev.modifiers.platform {
                                this.select_chat(&sid_open, true, cx);
                            } else if ev.click_count >= 2 {
                                this.start_chat_rename(&sid_dbl, win, cx);
                            } else {
                                this.select_chat(&sid_open, false, cx);
                            }
                        }),
                    )
                })
                .when(draggable_pinned, |row| {
                    row.child(
                        div()
                            .flex_shrink_0()
                            .opacity(0.42)
                            .group_hover(row_group.clone(), |s| s.opacity(0.95))
                            .child(icon("grip-vertical", 10.5, theme.subtle)),
                    )
                })
                .child(provider_mark(&session.provider, 12.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(em(1.0))
                        .child(
                            div()
                                .text_size(em(12.5))
                                .font_weight(if active {
                                    FontWeight::MEDIUM
                                } else {
                                    FontWeight::NORMAL
                                })
                                .text_color(if active { theme.text } else { theme.muted })
                                .truncate()
                                .child(SharedString::from(session.title.clone())),
                        )
                        .when_some(snippet, |col, snip| {
                            col.child(
                                div()
                                    .text_size(em(10.5))
                                    .text_color(theme.accent)
                                    .truncate()
                                    .child(SharedString::from(snip)),
                            )
                        })
                        .when_some(proj_sub, |col, folder| {
                            col.child(
                                div()
                                    .text_size(em(10.0))
                                    .text_color(theme.subtle)
                                    .truncate()
                                    .child(SharedString::from(folder)),
                            )
                        }),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(em(4.0))
                .flex_shrink_0()
                .group_hover(row_group.clone(), |s| s.opacity(0.0))
                .when(has_draft, |row| row.child(icon("pencil", 10.5, theme.warn)))
                .when(has_active_goal, |row| {
                    row.child(icon("flag", 11.0, theme.accent))
                })
                .when(running, |row| {
                    row.child(pulsing_dot(
                        SharedString::from(format!("sb-run-dot-{}", session.id)),
                        theme.accent,
                        em(6.0),
                    ))
                })
                .when(!running, |row| {
                    row.when(pinned, |r| r.child(icon("pin", 11.0, theme.accent)))
                        .child(
                            div()
                                .text_size(em(10.5))
                                .text_color(theme.subtle)
                                .flex_shrink_0()
                                .child(SharedString::from(format_ago(session.updated_at))),
                        )
                }),
        )
        .child(
            div()
                .absolute()
                .right(em(4.0))
                .top(em(3.0))
                .bottom(em(3.0))
                .px(em(3.0))
                .rounded(theme.radius_sm)
                .bg(if active { theme.active } else { theme.hover })
                .flex()
                .items_center()
                .gap(em(1.0))
                .opacity(0.0)
                .group_hover(row_group, |s| s.opacity(1.0))
                // Block MouseDown from bubbling into the underlying `chat-row` select handler
                // without calling `.occlude()`, so the parent's `group_hover` stays active.
                .on_mouse_down(MouseButton::Left, |_ev, _win, cx| cx.stop_propagation())
                .child(
                    icon_btn(theme, 22.0)
                        .id(SharedString::from(format!("pin-row-{}", session.id)))
                        .tooltip(simple_tooltip(
                            *theme,
                            if pinned {
                                tr(lang, "Lösen")
                            } else {
                                tr(lang, "Anheften")
                            },
                            None,
                        ))
                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                            cx.stop_propagation();
                            this.toggle_pin_chat(&sid_pin, cx);
                        }))
                        .child(icon(
                            if pinned { "pin-off" } else { "pin" },
                            11.5,
                            if pinned { theme.accent } else { theme.subtle },
                        )),
                )
                .child(
                    icon_btn(theme, 22.0)
                        .id(SharedString::from(format!("ren-row-{}", session.id)))
                        .tooltip(simple_tooltip(*theme, tr(lang, "Umbenennen"), None))
                        .on_click(cx.listener(move |this, _ev, win, cx| {
                            cx.stop_propagation();
                            this.start_chat_rename(&sid_rename, win, cx);
                        }))
                        .child(icon_for_btn("pencil", 11.5, theme)),
                )
                .child(
                    icon_btn(theme, 22.0)
                        .id(SharedString::from(format!("mv-row-{}", session.id)))
                        .tooltip(simple_tooltip(
                            *theme,
                            tr(lang, "In Ordner verschieben"),
                            None,
                        ))
                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                            cx.stop_propagation();
                            this.pick_move_session(sid_move.clone(), cx);
                        }))
                        .child(icon_for_btn("folder-input", 11.5, theme)),
                )
                .child(
                    icon_btn(theme, 22.0)
                        .id(SharedString::from(format!("tab-row-{}", session.id)))
                        .tooltip(simple_tooltip(*theme, tr(lang, "In Tab öffnen"), None))
                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                            cx.stop_propagation();
                            this.select_chat(&sid_tab, true, cx);
                        }))
                        .child(icon_for_btn("panel-top", 11.5, theme)),
                )
                .child(
                    icon_btn_danger(theme, 22.0)
                        .id(SharedString::from(format!("del-row-{}", session.id)))
                        .tooltip(simple_tooltip(*theme, tr(lang, "Löschen"), None))
                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                            cx.stop_propagation();
                            this.delete_chat(&sid_del, cx);
                        }))
                        .child(icon_for_danger_btn("trash-2", 11.5, theme)),
                ),
        )
        .into_any_element()
}

fn render_view_options_popover(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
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
        ("mode", "layers", "Modus"),
        ("none", "list", "Ohne Gruppierung"),
    ];
    let sort_choices = [
        ("updated", "clock", "Zuletzt aktualisiert"),
        ("created", "calendar-plus", "Erstellungsdatum"),
        ("title", "a-large-small", "Titel"),
        ("messages", "messages-square", "Anzahl Nachrichten"),
    ];
    let left_offset = (app.sidebar_width - 216.0).max(14.0);
    let top_offset = if app
        .store
        .data
        .sessions
        .iter()
        .any(|s| s.pinned.unwrap_or(false))
    {
        178.0
    } else {
        142.0
    };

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
                    .top(em(top_offset))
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
                                        this.store.mark_settings_dirty();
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
                                        this.store.mark_settings_dirty();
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
                                        this.store.mark_settings_dirty();
                                        cx.notify();
                                    },
                                )),
                            )
                            .child(div().my(em(4.0)).child(h_divider(theme)))
                            .child(
                                menu_option_row(
                                    theme,
                                    "sb-view-import".to_owned(),
                                    "download",
                                    "Sessions importieren …",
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
    section_eyebrow(theme, title)
        .px(em(8.0))
        .py(em(3.0))
        .font_weight(FontWeight::SEMIBOLD)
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
        .py(em(theme.density.sidebar_row_py()))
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

fn render_conversation_sidebar(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;

    div()
        .size_full()
        .flex()
        .flex_col()
        .child(
            div().p(em(10.0)).pb(em(6.0)).child(
                btn_primary(theme)
                    .id("sb-new-conversation")
                    .w_full()
                    .gap(em(7.0))
                    .on_click(cx.listener(|this, _ev, _win, cx| {
                        this.create_new_conversation(cx);
                    }))
                    .child(icon("plus", 15.0, theme.accent_fg))
                    .child(tr(lang, "Neue Diskussion")),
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
                    "{} ({})",
                    tr(lang, "DISKUSSIONEN"),
                    app.store.data.conversations.len()
                ))),
        )
        .child(
            smooth_scroll_y("sb-conv-list")
                .flex_1()
                .min_h_0()
                .px(em(8.0))
                .pb(em(8.0))
                .flex()
                .flex_col()
                .gap(em(3.0))
                .when(app.store.data.conversations.is_empty(), |d| {
                    d.child(
                        div()
                            .p(em(10.0))
                            .text_size(em(12.0))
                            .text_color(theme.subtle)
                            .child(tr(lang, "Noch keine Diskussionen.")),
                    )
                })
                .children(app.store.data.conversations.iter().map(|conv| {
                    let active =
                        app.store.active_conversation_id.as_deref() == Some(conv.id.as_str());
                    let open_id = conv.id.clone();
                    let dup_id = conv.id.clone();
                    let del_id = conv.id.clone();
                    let status_ico: AnyElement = match conv.status {
                        crate::state::conversation::ConversationStatus::Running
                        | crate::state::conversation::ConversationStatus::Synthesizing
                        | crate::state::conversation::ConversationStatus::GeneratingImage => {
                            spinning_icon(
                                SharedString::from(format!("sb-conv-spin-{}", conv.id)),
                                "loader-circle",
                                13.5,
                                theme.accent,
                            )
                            .into_any_element()
                        }
                        crate::state::conversation::ConversationStatus::Completed => icon(
                            "check-circle-2",
                            13.5,
                            if conv.result.as_ref().is_some_and(|r| r.consensus_reached) {
                                theme.ok
                            } else {
                                theme.accent
                            },
                        ),
                        crate::state::conversation::ConversationStatus::Error => {
                            icon("circle-alert", 13.5, theme.bad)
                        }
                        _ => icon(
                            "messages-square",
                            13.5,
                            if active { theme.accent } else { theme.muted },
                        ),
                    };
                    let meta = format!(
                        "{} · {} {}",
                        conv.status.label(lang),
                        conv.participants.len(),
                        tr(lang, "Modelle")
                    );

                    div()
                        .group("sb-conv-row")
                        .w_full()
                        .flex()
                        .items_center()
                        .gap(em(8.0))
                        .px(em(8.0))
                        .py(em(7.5))
                        .rounded(theme.radius_sm)
                        .bg(if active {
                            theme.active
                        } else {
                            gpui::transparent_black()
                        })
                        .hover(|s| s.bg(if active { theme.active } else { theme.hover }))
                        .child(status_ico)
                        .child(
                            div()
                                .id(SharedString::from(format!("sb-conv-{}", conv.id)))
                                .flex_1()
                                .min_w_0()
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    this.select_conversation(&open_id, cx);
                                }))
                                .flex()
                                .flex_col()
                                .gap(em(2.5))
                                .child(
                                    div()
                                        .text_size(em(12.5))
                                        .font_weight(if active {
                                            FontWeight::SEMIBOLD
                                        } else {
                                            FontWeight::NORMAL
                                        })
                                        .text_color(theme.text)
                                        .truncate()
                                        .child(SharedString::from(
                                            if conv.title.trim().is_empty() {
                                                tr(lang, "Neue Diskussion").to_owned()
                                            } else {
                                                conv.title.clone()
                                            },
                                        )),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(em(5.0))
                                        .children(conv.participants.iter().take(4).map(|p| {
                                            div()
                                                .size(em(5.5))
                                                .rounded_full()
                                                .bg(crate::theme::rgb_u32(p.color_hex))
                                                .flex_shrink_0()
                                        }))
                                        .child(
                                            div()
                                                .text_size(em(10.5))
                                                .text_color(theme.subtle)
                                                .truncate()
                                                .child(SharedString::from(meta)),
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(em(2.0))
                                .opacity(0.0)
                                .group_hover("sb-conv-row", |s| s.opacity(1.0))
                                .child(
                                    icon_btn(theme, 22.0)
                                        .id(SharedString::from(format!("sb-conv-dup-{}", conv.id)))
                                        .tooltip(simple_tooltip(
                                            *theme,
                                            tr(lang, "Duplizieren"),
                                            None,
                                        ))
                                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                                            this.duplicate_conversation(&dup_id, cx);
                                        }))
                                        .child(icon_for_btn("copy", 11.5, theme)),
                                )
                                .child(
                                    icon_btn_danger(theme, 22.0)
                                        .id(SharedString::from(format!("sb-conv-del-{}", conv.id)))
                                        .tooltip(simple_tooltip(*theme, tr(lang, "Löschen"), None))
                                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                                            this.delete_conversation(&del_id, cx);
                                        }))
                                        .child(icon_for_danger_btn("trash-2", 11.5, theme)),
                                ),
                        )
                })),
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
            smooth_scroll_y("sb-3d-list")
                .flex_1()
                .min_h_0()
                .px(em(8.0))
                .pb(em(8.0))
                .flex()
                .flex_col()
                .gap(em(2.0))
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
                                .tooltip(simple_tooltip(*theme, tr(lang, "Löschen"), None))
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    this.delete_threed_project(&del_id, cx);
                                }))
                                .child(icon_for_danger_btn("trash-2", 12.0, theme)),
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
                        this.open_threed_tools_modal(cx);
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
    sort_by: &str,
    sort_order: &str,
    projects: &[String],
    hidden: &[String],
) -> Vec<(String, String, Vec<&'a ChatSession>)> {
    if group_by == "none" {
        return vec![("all".to_owned(), String::new(), sessions.to_vec())];
    }

    let mut buckets: BTreeMap<String, (String, Vec<&'a ChatSession>)> = BTreeMap::new();
    if group_by == "project" {
        for proj in projects {
            if !proj.trim().is_empty() && !hidden.iter().any(|h| h == proj) {
                buckets
                    .entry(proj.clone())
                    .or_insert_with(|| (project_basename(proj), Vec::new()));
            }
        }
    }

    for &session in sessions {
        let (key, label) = match group_by {
            "provider" => {
                let meta = provider_meta(&session.provider);
                (session.provider.clone(), meta.name.to_owned())
            }
            "mode" => {
                let mode = effective_chat_mode(&session.options);
                let lbl = match mode {
                    "text" => "Text",
                    "image" => "Bildgenerierung",
                    "model" => "Modellgenerierung",
                    _ => "Coding",
                };
                (mode.to_owned(), lbl.to_owned())
            }
            "date" => {
                let bucket = date_bucket(session.updated_at);
                (bucket.0.to_owned(), bucket.1.to_owned())
            }
            _ => {
                if session.cwd.trim().is_empty() {
                    ("__none__".to_owned(), "Ohne Ordner".to_owned())
                } else {
                    if hidden.iter().any(|h| h == &session.cwd) {
                        continue;
                    }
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
        let asc = sort_order == "asc";
        out.sort_by(|a, b| {
            // Pin "Ohne Ordner" to the bottom.
            if a.0 == "__none__" && b.0 != "__none__" {
                return std::cmp::Ordering::Greater;
            }
            if b.0 == "__none__" && a.0 != "__none__" {
                return std::cmp::Ordering::Less;
            }
            let ord = match sort_by {
                "title" => a.1.to_lowercase().cmp(&b.1.to_lowercase()),
                "created" => {
                    let ca = a.2.iter().map(|s| s.created_at).max().unwrap_or(0);
                    let cb = b.2.iter().map(|s| s.created_at).max().unwrap_or(0);
                    ca.cmp(&cb)
                }
                "messages" => {
                    let ma: usize = a.2.iter().map(|s| s.message_count()).sum();
                    let mb: usize = b.2.iter().map(|s| s.message_count()).sum();
                    ma.cmp(&mb)
                }
                _ => {
                    let ua = a.2.iter().map(|s| s.updated_at).max().unwrap_or(0);
                    let ub = b.2.iter().map(|s| s.updated_at).max().unwrap_or(0);
                    ua.cmp(&ub)
                }
            };
            if asc { ord } else { ord.reverse() }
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
    let today_start = local_midnight_ms(crate::state::store::now_ms());
    if ts_ms >= today_start {
        return ("0_today", "Heute");
    }
    let yesterday_start = today_start.saturating_sub(86_400_000);
    if ts_ms >= yesterday_start {
        return ("1_yesterday", "Gestern");
    }
    let week_start = today_start.saturating_sub(7 * 86_400_000);
    if ts_ms >= week_start {
        return ("2_week", "Letzte 7 Tage");
    }
    let month_start = today_start.saturating_sub(30 * 86_400_000);
    if ts_ms >= month_start {
        return ("3_month", "Letzte 30 Tage");
    }
    ("4_older", "Älter")
}
