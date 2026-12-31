use crate::app::QuorumApp;
use crate::i18n::{Lang, tr};
use crate::state::context::{
    ChecklistStatus, ChecklistStep, LiveActivityKind, activity_label, classify_tool_kind,
    current_live_activity, extract_latest_checklist, summarize_tool_input,
};
use crate::state::models::Block;
use crate::state::store::{DockPanel, Route};
use crate::theme::{em, with_alpha};
use crate::ui::icons::icon;
use crate::ui::motion::{
    SPRING_SMOOTH, pulsing_dot, smooth_scroll_y, spinning_icon, spring_scalar_snapped, tab_enter,
};
use crate::ui::primitives::{
    badge, btn_danger, btn_ghost, h_divider, icon_btn, icon_btn_danger, icon_for_btn,
    icon_for_danger_btn, island, simple_tooltip,
};
use gpui::{
    AnimationExt, AnyElement, Context, Empty, FontWeight, MouseButton, MouseDownEvent,
    SharedString, div, prelude::*, px,
};
use quorum_core::agents::{AgentKind, AgentStatus, DetectedAgent, SwarmOverview};
use std::collections::HashSet;
use std::path::Path;
use std::time::Instant;

pub struct DockResizeDrag;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AgentDockFilter {
    #[default]
    All,
    Active,
    Swarm,
    Errors,
}

impl AgentDockFilter {
    fn matches(self, agent: &DetectedAgent) -> bool {
        match self {
            Self::All => true,
            Self::Active => agent.status.is_active() || agent.status == AgentStatus::Waiting,
            Self::Swarm => agent.kind == AgentKind::SwarmWorker,
            Self::Errors => agent.status == AgentStatus::Failed,
        }
    }
}

fn tool_kind_icon(name: &str) -> &'static str {
    match classify_tool_kind(name) {
        LiveActivityKind::Command => "terminal",
        LiveActivityKind::Search => "search",
        LiveActivityKind::Edit => "file-pen-line",
        LiveActivityKind::Read => "file",
        _ => "wrench",
    }
}

fn tool_arg_preview(name: &str, input: &serde_json::Value) -> Option<String> {
    let summary = summarize_tool_input(name, input);
    if summary.is_empty() || summary == name {
        return None;
    }
    let mut chars = summary.chars();
    let head: String = chars.by_ref().take(52).collect();
    Some(if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    })
}

pub fn render_dock(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let open = app.store.route == Route::Chat && app.store.active_dock.is_some();
    let animating_close = !open
        && app.store.route == Route::Chat
        && app
            .dock_anim_until
            .is_some_and(|until| Instant::now() < until);
    let panel_opt = app.store.active_dock.or(if animating_close {
        app.dock_last_panel
    } else {
        None
    });
    let Some(panel) = panel_opt else {
        return div()
            .flex_shrink_0()
            .overflow_hidden()
            .with_spring(
                "dock-slide",
                spring_scalar_snapped(SPRING_SMOOTH, 0.0, true),
                |el, w| el.w(em(w.max(0.0))),
            )
            .into_any_element();
    };
    if app.store.route != Route::Chat {
        return div().into_any_element();
    }

    let theme = &app.theme;
    let lang = app.lang;
    let dock_w = if app.dock_maximized {
        680.0
    } else {
        app.dock_width
    };
    let dock_left = app.dock_left;
    let accent = theme.accent;
    let resizing = app.dock_resizing;
    let agents_summary = app.store.active_session_agents();
    let active_run_live = app
        .store
        .active_session_id
        .as_deref()
        .is_some_and(|id| app.store.is_session_running(id));
    let agent_tab_count = if agents_summary.total_agent_count() > 0 {
        agents_summary.total_agent_count()
    } else {
        agents_summary.total_tools
    };
    let agent_tab_active = agents_summary.active_count > 0 || active_run_live;
    let dock_tabs = [
        (DockPanel::Files, "folder-tree", tr(lang, "Dateien")),
        (DockPanel::Agents, "bot", tr(lang, "Agenten")),
        (DockPanel::Changes, "git-compare", tr(lang, "Git")),
    ];

    let resize_handle = div()
        .id("dock-resize-handle")
        .group("dock-resize-edge")
        .w(px(6.0))
        .h_full()
        .flex_shrink_0()
        .cursor_col_resize()
        .flex()
        .justify_center()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, ev: &MouseDownEvent, _win, cx| {
                cx.stop_propagation();
                if ev.click_count >= 2 {
                    this.dock_width = 310.0;
                    this.dock_maximized = false;
                    this.dock_resizing = false;
                    cx.notify();
                    return;
                }
                this.dock_resizing = true;
                cx.notify();
            }),
        )
        .on_drag(DockResizeDrag, |_drag, _offset, _win, cx| cx.new(|_| Empty))
        .child(
            div()
                .w(px(2.0))
                .h_full()
                .bg(if resizing {
                    with_alpha(accent, 0.75)
                } else {
                    gpui::transparent_black()
                })
                .group_hover("dock-resize-edge", move |s| s.bg(with_alpha(accent, 0.65))),
        );

    let card = island(theme)
        .flex_1()
        .min_w_0()
        .h_full()
        .flex()
        .flex_col()
        .overflow_hidden()
        .child(
            div()
                .w_full()
                .px(em(8.0))
                .py(em(7.0))
                .border_b_1()
                .border_color(theme.border)
                .flex()
                .items_center()
                .justify_between()
                .gap(em(4.0))
                .child(div().flex().items_center().gap(em(2.0)).children(
                    dock_tabs.into_iter().map(|(tab_panel, tab_ico, tab_lbl)| {
                        let active = panel == tab_panel;
                        div()
                            .id(SharedString::from(format!("dock-tab-{tab_ico}")))
                            .px(em(7.5))
                            .py(em(4.0))
                            .rounded(theme.radius_sm)
                            .flex()
                            .items_center()
                            .gap(em(5.0))
                            .cursor_pointer()
                            .bg(if active {
                                theme.active
                            } else {
                                gpui::transparent_black()
                            })
                            .text_size(em(11.5))
                            .font_weight(if active {
                                FontWeight::MEDIUM
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(if active { theme.text } else { theme.muted })
                            .when(!active, |d| {
                                d.hover(|s| s.bg(theme.hover).text_color(theme.text))
                            })
                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                if this.store.active_dock != Some(tab_panel) {
                                    this.store.active_dock = Some(tab_panel);
                                    this.dock_last_panel = Some(tab_panel);
                                    this.refresh_dock(tab_panel, cx);
                                    cx.notify();
                                }
                            }))
                            .child(icon(
                                tab_ico,
                                12.5,
                                if active { theme.accent } else { theme.subtle },
                            ))
                            .child(tab_lbl)
                            .when(
                                tab_panel == DockPanel::Agents && agent_tab_count > 0,
                                |tab| {
                                    tab.child(
                                        div()
                                            .px(em(4.5))
                                            .py(em(0.5))
                                            .rounded_full()
                                            .bg(if agent_tab_active {
                                                theme.accent_soft
                                            } else {
                                                theme.overlay
                                            })
                                            .text_size(em(10.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(if agent_tab_active {
                                                theme.accent
                                            } else {
                                                theme.subtle
                                            })
                                            .child(SharedString::from(agent_tab_count.to_string())),
                                    )
                                },
                            )
                    }),
                ))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(em(2.0))
                        .when(panel != DockPanel::Agents, |row| {
                            row.child(
                                icon_btn(theme, 24.0)
                                    .id("dock-refresh")
                                    .tooltip(simple_tooltip(
                                        *theme,
                                        tr(lang, "Aktualisieren"),
                                        None,
                                    ))
                                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                                        this.refresh_dock(panel, cx);
                                    }))
                                    .child(icon_for_btn("refresh-cw", 12.5, theme)),
                            )
                        })
                        .child(
                            icon_btn(theme, 24.0)
                                .id("dock-pos-toggle")
                                .tooltip(simple_tooltip(
                                    *theme,
                                    if dock_left {
                                        "Dock nach rechts verschieben"
                                    } else {
                                        "Dock nach links verschieben"
                                    },
                                    None,
                                ))
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.dock_left = !this.dock_left;
                                    cx.notify();
                                }))
                                .child(icon_for_btn(
                                    if dock_left {
                                        "panel-right"
                                    } else {
                                        "panel-left"
                                    },
                                    12.5,
                                    theme,
                                )),
                        )
                        .child(
                            icon_btn(theme, 24.0)
                                .id("dock-max-toggle")
                                .tooltip(simple_tooltip(
                                    *theme,
                                    if app.dock_maximized {
                                        "Normale Breite"
                                    } else {
                                        "Maximieren"
                                    },
                                    None,
                                ))
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.dock_maximized = !this.dock_maximized;
                                    cx.notify();
                                }))
                                .child(icon_for_btn(
                                    if app.dock_maximized {
                                        "minimize-2"
                                    } else {
                                        "maximize-2"
                                    },
                                    12.0,
                                    theme,
                                )),
                        )
                        .child(
                            icon_btn(theme, 24.0)
                                .id("dock-close")
                                .tooltip(simple_tooltip(*theme, tr(lang, "Schließen"), Some("Esc")))
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    this.dock_maximized = false;
                                    this.toggle_dock(panel, cx);
                                }))
                                .child(icon_for_btn("x", 13.0, theme)),
                        ),
                ),
        )
        .child({
            let panel_tag = match panel {
                DockPanel::Files => "files",
                DockPanel::Agents => "agents",
                DockPanel::Changes => "changes",
            };
            let body = match panel {
                DockPanel::Files => render_files_dock(app, cx),
                DockPanel::Agents => render_agents_dock(app, &agents_summary, cx),
                DockPanel::Changes => render_changes_dock(app, cx),
            };
            tab_enter(
                SharedString::from(format!("dock-panel-{panel_tag}")),
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .flex_col()
                    .child(body),
            )
        });

    let total_w = dock_w + 8.0;
    let target_w = if open { total_w } else { 0.0 };
    let shell = if dock_left {
        div()
            .h_full()
            .flex()
            .flex_shrink_0()
            .overflow_hidden()
            .child(card)
            .child(resize_handle)
    } else {
        div()
            .h_full()
            .flex()
            .flex_shrink_0()
            .overflow_hidden()
            .child(resize_handle)
            .child(card)
    };

    shell
        .with_spring(
            "dock-slide",
            spring_scalar_snapped(SPRING_SMOOTH, target_w, resizing),
            move |el, width| {
                let clamped = width.max(0.0);
                let alpha = if total_w > 0.0 {
                    (clamped / total_w).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                el.w(em(clamped)).opacity(alpha)
            },
        )
        .into_any_element()
}

fn collect_tree_rows(
    app: &QuorumApp,
    dir: &str,
    depth: usize,
    out: &mut Vec<(String, String, bool, usize, bool)>,
) {
    if depth > 6 {
        return;
    }
    let Some(entries) = app.store.files_cache.get(dir) else {
        return;
    };
    for entry in entries {
        let full = Path::new(dir)
            .join(&entry.name)
            .to_string_lossy()
            .into_owned();
        let expanded = entry.is_dir && app.dock_expanded_dirs.contains(&full);
        out.push((
            full.clone(),
            entry.name.clone(),
            entry.is_dir,
            depth,
            expanded,
        ));
        if expanded {
            collect_tree_rows(app, &full, depth + 1, out);
        }
    }
}

fn render_files_dock(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let cwd = app.store.active_session().map_or_default(|s| s.cwd.clone());
    if cwd.trim().is_empty() {
        return div()
            .flex_1()
            .min_h_0()
            .p(em(16.0))
            .text_size(em(12.0))
            .text_color(theme.subtle)
            .child(tr(app.lang, "Kein Ordner gewählt."))
            .into_any_element();
    }
    let mut rows = Vec::new();
    collect_tree_rows(app, &cwd, 0, &mut rows);
    let reveal_cwd = cwd.clone();

    smooth_scroll_y("dock-files-body")
        .flex_1()
        .min_h_0()
        .p(em(10.0))
        .flex()
        .flex_col()
        .gap(em(6.0))
        .child(
            div()
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_between()
                .gap(em(6.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(em(11.0))
                        .text_color(theme.subtle)
                        .truncate()
                        .child(SharedString::from(cwd.clone())),
                )
                .child(
                    icon_btn(theme, 24.0)
                        .id("dock-sandbox-zip")
                        .tooltip(simple_tooltip(
                            *theme,
                            tr(app.lang, "Workspace als ZIP (Sandbox)"),
                            None,
                        ))
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            this.export_workspace_zip(cx);
                        }))
                        .child(icon("folder-archive", 13.0, theme.muted)),
                )
                .child(
                    icon_btn(theme, 24.0)
                        .id("dock-reveal-cwd")
                        .tooltip(simple_tooltip(
                            *theme,
                            tr(app.lang, "Im Ordner zeigen"),
                            None,
                        ))
                        .on_click(cx.listener(move |_this, _ev, _win, _cx| {
                            let _ = crate::state::backend::Backend::reveal_path(&reveal_cwd);
                        }))
                        .child(icon("folder-open", 13.0, theme.muted)),
                ),
        )
        .child(h_divider(theme))
        .when_some(app.dock_preview_file.clone(), |col, (path, content)| {
            let reveal_file = path.clone();
            col.child(
                div()
                    .w_full()
                    .flex_shrink_0()
                    .rounded(theme.radius_sm)
                    .border_1()
                    .border_color(theme.border_strong)
                    .bg(theme.base)
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .w_full()
                            .px(em(8.0))
                            .py(em(5.0))
                            .border_b_1()
                            .border_color(theme.border)
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(em(6.0))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .font_family("JetBrains Mono")
                                    .text_size(em(10.5))
                                    .text_color(theme.text)
                                    .truncate()
                                    .child(SharedString::from(
                                        std::path::Path::new(&path)
                                            .file_name()
                                            .and_then(|n| n.to_str())
                                            .unwrap_or(&path)
                                            .to_owned(),
                                    )),
                            )
                            .child(
                                icon_btn(theme, 20.0)
                                    .id("dock-preview-reveal")
                                    .tooltip(simple_tooltip(
                                        *theme,
                                        tr(app.lang, "Im Ordner zeigen"),
                                        None,
                                    ))
                                    .on_click(cx.listener(move |_this, _ev, _win, _cx| {
                                        let _ = crate::state::backend::Backend::reveal_path(
                                            &reveal_file,
                                        );
                                    }))
                                    .child(icon_for_btn("external-link", 11.0, theme)),
                            )
                            .child(
                                icon_btn(theme, 20.0)
                                    .id("dock-preview-close")
                                    .tooltip(simple_tooltip(
                                        *theme,
                                        tr(app.lang, "Schließen"),
                                        None,
                                    ))
                                    .on_click(cx.listener(|this, _ev, _win, cx| {
                                        this.dock_preview_file = None;
                                        cx.notify();
                                    }))
                                    .child(icon_for_btn("x", 11.0, theme)),
                            ),
                    )
                    .child(
                        smooth_scroll_y("dock-preview-scroll")
                            .w_full()
                            .max_h(em(220.0))
                            .overflow_x_scroll()
                            .p(em(8.0))
                            .font_family("JetBrains Mono")
                            .text_size(em(10.5))
                            .line_height(em(15.0))
                            .text_color(theme.muted)
                            .child(SharedString::from(content)),
                    ),
            )
        })
        .when_some(app.dock_files_error.clone(), |d, err| {
            d.child(
                div()
                    .flex_shrink_0()
                    .p(em(8.0))
                    .rounded(theme.radius_sm)
                    .bg(theme.bad_soft)
                    .text_size(em(11.5))
                    .text_color(theme.bad)
                    .child(SharedString::from(err)),
            )
        })
        .when(rows.is_empty() && app.dock_files_error.is_none(), |d| {
            d.child(
                div()
                    .flex_shrink_0()
                    .p(em(8.0))
                    .text_size(em(12.0))
                    .text_color(theme.subtle)
                    .child(tr(app.lang, "Keine Einträge geladen.")),
            )
        })
        .children(rows.into_iter().enumerate().map(
            |(idx, (full, name, is_dir, depth, expanded))| {
                let reveal_path = full.clone();
                let toggle_path = full.clone();
                let indent = em((depth as f32) * 14.0 + 6.0);
                div()
                    .id(SharedString::from(format!("fs-entry-{idx}-{name}")))
                    .w_full()
                    .flex_shrink_0()
                    .pl(indent)
                    .pr(em(6.0))
                    .py(em(4.5))
                    .rounded(theme.radius_sm)
                    .flex()
                    .items_center()
                    .gap(em(6.0))
                    .text_size(em(12.0))
                    .text_color(if is_dir { theme.text } else { theme.muted })
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.hover))
                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                        if is_dir {
                            this.toggle_dock_dir(toggle_path.clone(), cx);
                        } else {
                            this.preview_dock_file(toggle_path.clone(), cx);
                        }
                    }))
                    .when(is_dir, |row| {
                        row.child(icon(
                            if expanded {
                                "chevron-down"
                            } else {
                                "chevron-right"
                            },
                            11.0,
                            theme.subtle,
                        ))
                    })
                    .child(icon(
                        if is_dir {
                            if expanded { "folder-open" } else { "folder" }
                        } else {
                            "file"
                        },
                        13.0,
                        if is_dir { theme.accent } else { theme.subtle },
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(SharedString::from(name)),
                    )
                    .when(is_dir, |row| {
                        row.child(
                            icon_btn(theme, 18.0)
                                .id(SharedString::from(format!("fs-rev-{idx}")))
                                .tooltip(simple_tooltip(*theme, "Im Dateimanager zeigen", None))
                                .on_click(cx.listener(move |_this, _ev, _win, cx| {
                                    cx.stop_propagation();
                                    let _ =
                                        crate::state::backend::Backend::reveal_path(&reveal_path);
                                }))
                                .child(icon("external-link", 10.5, theme.subtle)),
                        )
                    })
            },
        ))
        .into_any_element()
}

fn status_palette(
    theme: &crate::theme::Theme,
    status: AgentStatus,
) -> (gpui::Hsla, gpui::Hsla, &'static str) {
    match status {
        AgentStatus::Running | AgentStatus::Background => {
            (theme.accent, theme.accent_soft, status.label_de())
        }
        AgentStatus::Waiting => (theme.warn, theme.warn_soft, status.label_de()),
        AgentStatus::Done => (theme.ok, theme.ok_soft, status.label_de()),
        AgentStatus::Failed => (theme.bad, theme.bad_soft, status.label_de()),
        AgentStatus::Stopped | AgentStatus::Ended => {
            (theme.subtle, theme.overlay, status.label_de())
        }
    }
}

fn render_swarm_section(
    app: &QuorumApp,
    swarm: &SwarmOverview,
    filter: AgentDockFilter,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let heading = swarm
        .title
        .clone()
        .unwrap_or_else(|| "Antigravity Swarm".to_owned());
    let filtered_workers: Vec<&DetectedAgent> =
        swarm.workers.iter().filter(|w| filter.matches(w)).collect();
    if filter != AgentDockFilter::All
        && filter != AgentDockFilter::Swarm
        && filtered_workers.is_empty()
    {
        return div().into_any_element();
    }

    div()
        .w_full()
        .flex_shrink_0()
        .flex()
        .flex_col()
        .gap(em(6.0))
        .child(
            div()
                .w_full()
                .p(em(9.0))
                .rounded(theme.radius_sm)
                .bg(theme.overlay)
                .border_1()
                .border_color(if swarm.active_count > 0 {
                    with_alpha(theme.accent, 0.42)
                } else {
                    theme.border_strong
                })
                .flex()
                .flex_col()
                .gap(em(6.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(em(6.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(em(6.0))
                                .min_w_0()
                                .flex_1()
                                .child(icon("network", 13.5, theme.accent))
                                .child(
                                    div()
                                        .text_size(em(12.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.text)
                                        .truncate()
                                        .child(SharedString::from(heading)),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(em(4.0))
                                .child(badge(theme, "Swarm", theme.accent, theme.accent_soft))
                                .child(
                                    icon_btn(theme, 22.0)
                                        .id("dock-swarm-refresh-status")
                                        .tooltip(simple_tooltip(
                                            *theme,
                                            "Swarm-Status abfragen",
                                            None,
                                        ))
                                        .on_click(cx.listener(|this, _ev, _win, cx| {
                                            this.request_swarm_status(cx);
                                        }))
                                        .child(icon_for_btn("refresh-cw", 11.5, theme)),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .flex_wrap()
                        .gap(em(4.0))
                        .when(swarm.active_count > 0, |row| {
                            row.child(badge(
                                theme,
                                format!("{} aktiv", swarm.active_count),
                                theme.accent,
                                theme.accent_soft,
                            ))
                        })
                        .when(swarm.waiting_count > 0, |row| {
                            row.child(badge(
                                theme,
                                format!("{} wartend", swarm.waiting_count),
                                theme.warn,
                                theme.warn_soft,
                            ))
                        })
                        .when(swarm.done_count > 0, |row| {
                            row.child(badge(
                                theme,
                                format!("{} fertig", swarm.done_count),
                                theme.ok,
                                theme.ok_soft,
                            ))
                        })
                        .child(badge(
                            theme,
                            format!("{} Worker", swarm.workers.len()),
                            theme.muted,
                            theme.surface,
                        ))
                        .when(swarm.board_messages > 0, |row| {
                            row.child(badge(
                                theme,
                                format!("{} Board", swarm.board_messages),
                                theme.subtle,
                                theme.surface,
                            ))
                        }),
                ),
        )
        .children(
            filtered_workers
                .into_iter()
                .map(|worker| render_agent_card(app, worker, cx)),
        )
        .into_any_element()
}

fn render_agent_card(
    app: &QuorumApp,
    agent: &DetectedAgent,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let (tone, bg, status_lbl) = status_palette(theme, agent.status);
    let expanded = app.expanded_dock_tools.contains(&agent.id);
    let toggle_key = agent.id.clone();
    let has_details = agent.prompt.is_some()
        || !agent.steps.is_empty()
        || agent.result.is_some()
        || agent.forked_from.is_some();

    let card_icon = match agent.kind {
        AgentKind::SwarmWorker => "network",
        AgentKind::Workflow => "workflow",
        AgentKind::Subagent | AgentKind::Agent => "bot",
    };
    let display_title = match (agent.kind, &agent.roster_name) {
        (AgentKind::SwarmWorker, Some(roster)) => format!("@{roster}"),
        _ => agent.title.clone(),
    };
    let subtitle = match (agent.kind, &agent.roster_name) {
        (AgentKind::SwarmWorker, Some(roster))
            if agent.title != *roster && !agent.title.is_empty() =>
        {
            Some(agent.title.clone())
        }
        _ => None,
    };
    let indent = em((agent.depth.min(3) as f32) * 10.0);

    div()
        .w_full()
        .pl(indent)
        .child(
            div()
                .w_full()
                .rounded(theme.radius_sm)
                .bg(theme.surface)
                .border_1()
                .border_color(if agent.status.is_active() {
                    with_alpha(theme.accent, 0.35)
                } else if expanded {
                    theme.border_strong
                } else {
                    theme.border
                })
                .overflow_hidden()
                .flex()
                .flex_col()
                .child(
                    div()
                        .id(SharedString::from(format!("dock-agent-{}", agent.id)))
                        .w_full()
                        .px(em(9.0))
                        .py(em(7.0))
                        .flex()
                        .flex_col()
                        .gap(em(4.0))
                        .when(has_details, |d| {
                            d.cursor_pointer()
                                .hover(|s| s.bg(theme.hover))
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    if !this.expanded_dock_tools.remove(&toggle_key) {
                                        this.expanded_dock_tools.insert(toggle_key.clone());
                                    }
                                    cx.notify();
                                }))
                        })
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(em(6.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .items_center()
                                        .gap(em(5.0))
                                        .when(has_details, |r| {
                                            r.child(icon(
                                                if expanded {
                                                    "chevron-down"
                                                } else {
                                                    "chevron-right"
                                                },
                                                11.0,
                                                theme.subtle,
                                            ))
                                        })
                                        .when(agent.status.is_active(), |r| {
                                            r.child(pulsing_dot(
                                                SharedString::from(format!(
                                                    "dock-agent-pulse-{}",
                                                    agent.id
                                                )),
                                                theme.accent,
                                                em(6.5),
                                            ))
                                        })
                                        .when(!agent.status.is_active(), |r| {
                                            r.child(icon(card_icon, 12.0, tone))
                                        })
                                        .child(
                                            div()
                                                .text_size(em(11.5))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(theme.text)
                                                .truncate()
                                                .child(SharedString::from(display_title)),
                                        ),
                                )
                                .child(badge(theme, status_lbl, tone, bg)),
                        )
                        .when_some(subtitle, |col, sub| {
                            col.child(
                                div()
                                    .text_size(em(11.0))
                                    .text_color(theme.muted)
                                    .truncate()
                                    .child(SharedString::from(sub)),
                            )
                        })
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .flex_wrap()
                                .gap(em(4.0))
                                .when_some(
                                    agent.agent_type.clone().filter(|t| t != "swarm"),
                                    |r, t| r.child(badge(theme, t, theme.muted, theme.overlay)),
                                )
                                .when_some(agent.model.clone(), |r, m| {
                                    r.child(badge(theme, m, theme.subtle, theme.base))
                                })
                                .when_some(
                                    agent.workspace.clone().filter(|w| w != "inherit"),
                                    |r, w| {
                                        r.child(badge(theme, w, theme.accent, theme.accent_soft))
                                    },
                                )
                                .when(!agent.steps.is_empty(), |r| {
                                    r.child(badge(
                                        theme,
                                        format!("{} Schritte", agent.steps.len()),
                                        theme.subtle,
                                        theme.base,
                                    ))
                                }),
                        )
                        .when_some(agent.activity.clone(), |col, act| {
                            col.child(
                                div()
                                    .text_size(em(10.5))
                                    .text_color(theme.subtle)
                                    .truncate()
                                    .child(SharedString::from(act)),
                            )
                        })
                        .child({
                            let mention_handle =
                                agent.roster_name.clone().or_else(|| agent.agent_id.clone());
                            let copy_payload =
                                agent.result.clone().or_else(|| agent.prompt.clone());
                            let copy_label = if agent.result.is_some() {
                                "Ergebnis"
                            } else {
                                "Auftrag"
                            };
                            let is_swarm_worker = agent.kind == AgentKind::SwarmWorker;
                            let can_stop = agent.status.is_active()
                                || (is_swarm_worker && agent.status == AgentStatus::Waiting);
                            let stop_handle = agent
                                .roster_name
                                .clone()
                                .or_else(|| agent.agent_id.clone())
                                .unwrap_or_else(|| agent.title.clone());
                            let id_base = agent.id.clone();
                            div()
                                .w_full()
                                .pt(em(2.0))
                                .flex()
                                .items_center()
                                .justify_end()
                                .gap(em(3.0))
                                .when_some(mention_handle, |row, handle| {
                                    row.child(
                                        icon_btn(theme, 20.0)
                                            .id(SharedString::from(format!(
                                                "dock-ag-msg-{id_base}"
                                            )))
                                            .tooltip(simple_tooltip(
                                                *theme,
                                                format!("@{handle} im Chat ansprechen"),
                                                None,
                                            ))
                                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                                cx.stop_propagation();
                                                this.mention_agent_in_composer(&handle, cx);
                                            }))
                                            .child(icon_for_btn("message-square", 11.0, theme)),
                                    )
                                })
                                .when_some(copy_payload, |row, payload| {
                                    row.child(
                                        icon_btn(theme, 20.0)
                                            .id(SharedString::from(format!(
                                                "dock-ag-copy-{id_base}"
                                            )))
                                            .tooltip(simple_tooltip(
                                                *theme,
                                                format!("{copy_label} kopieren"),
                                                None,
                                            ))
                                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                                cx.stop_propagation();
                                                this.copy_agent_text(&payload, copy_label, cx);
                                            }))
                                            .child(icon_for_btn("copy", 11.0, theme)),
                                    )
                                })
                                .when(can_stop, |row| {
                                    row.child(
                                        icon_btn_danger(theme, 20.0)
                                            .id(SharedString::from(format!(
                                                "dock-ag-stop-{id_base}"
                                            )))
                                            .tooltip(simple_tooltip(
                                                *theme,
                                                if is_swarm_worker {
                                                    "Swarm-Worker stoppen (kill)"
                                                } else {
                                                    "Agent stoppen"
                                                },
                                                None,
                                            ))
                                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                                cx.stop_propagation();
                                                this.stop_specific_agent(
                                                    &stop_handle,
                                                    is_swarm_worker,
                                                    cx,
                                                );
                                            }))
                                            .child(icon_for_danger_btn("square", 10.0, theme)),
                                    )
                                })
                        }),
                )
                .when(expanded && has_details, |card| {
                    let prompt_preview = agent
                        .prompt
                        .as_deref()
                        .map(|p| p.chars().take(900).collect::<String>());
                    let result_preview = agent
                        .result
                        .as_deref()
                        .map(|r| r.chars().take(1000).collect::<String>());
                    card.child(
                        div()
                            .w_full()
                            .p(em(8.0))
                            .border_t_1()
                            .border_color(theme.border)
                            .bg(theme.base)
                            .flex()
                            .flex_col()
                            .gap(em(6.0))
                            .when_some(agent.forked_from.clone(), |b, f| {
                                b.child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(em(5.0))
                                        .text_size(em(10.5))
                                        .text_color(theme.muted)
                                        .child(icon("git-branch", 11.0, theme.accent))
                                        .child(SharedString::from(format!("Geforkt von @{f}"))),
                                )
                            })
                            .when_some(prompt_preview, |b, p| {
                                b.child(
                                    div()
                                        .text_size(em(10.5))
                                        .line_height(em(15.0))
                                        .text_color(theme.muted)
                                        .child(SharedString::from(p)),
                                )
                            })
                            .when(!agent.steps.is_empty(), |b| {
                                b.child(
                                    div()
                                        .pt(em(4.0))
                                        .border_t_1()
                                        .border_color(with_alpha(theme.border, 0.6))
                                        .flex()
                                        .flex_col()
                                        .gap(em(3.0))
                                        .children(agent.steps.iter().rev().take(12).map(|step| {
                                            let (ico, col) = if step.running {
                                                ("activity", theme.accent)
                                            } else if step.is_error {
                                                ("x", theme.bad)
                                            } else {
                                                ("check", theme.ok)
                                            };
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(em(5.0))
                                                .font_family("JetBrains Mono")
                                                .text_size(em(10.0))
                                                .text_color(theme.subtle)
                                                .child(icon(ico, 10.5, col))
                                                .child(div().flex_1().min_w_0().truncate().child(
                                                    SharedString::from(step.summary.clone()),
                                                ))
                                        })),
                                )
                            })
                            .when_some(result_preview, |b, out| {
                                b.child(
                                    div()
                                        .pt(em(4.0))
                                        .border_t_1()
                                        .border_color(with_alpha(theme.border, 0.6))
                                        .font_family("JetBrains Mono")
                                        .text_size(em(10.5))
                                        .line_height(em(15.0))
                                        .text_color(if agent.status == AgentStatus::Failed {
                                            theme.bad
                                        } else {
                                            theme.subtle
                                        })
                                        .child(SharedString::from(out)),
                                )
                            }),
                    )
                }),
        )
        .into_any_element()
}

struct DockToolRow {
    key: String,
    name: String,
    icon_name: &'static str,
    arg_preview: Option<String>,
    running: bool,
    err: bool,
    input_str: String,
    output_opt: Option<String>,
}

fn render_agents_dock(
    app: &QuorumApp,
    summary: &quorum_core::agents::AgentsSummary,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let en = app.lang == Lang::En;
    let active_session = app.store.active_session();
    let active_run = app
        .store
        .active_session_id
        .as_deref()
        .and_then(|id| app.store.active_run_id(id));
    let active_live_msg_ids: HashSet<&str> =
        app.store
            .active_session_id
            .as_deref()
            .map_or_default(|sid| {
                app.store
                    .runs
                    .values()
                    .filter(|r| r.session_id == sid)
                    .map(|r| r.message_id.as_str())
                    .collect()
            });

    let live_activity = active_session.and_then(|s| {
        s.messages
            .iter()
            .rev()
            .find(|m| active_live_msg_ids.contains(m.id.as_str()))
            .map(|m| current_live_activity(&m.blocks))
    });
    let latest_checklist: Vec<ChecklistStep> = active_session
        .and_then(|s| {
            s.messages.iter().rev().find_map(|m| {
                let steps = extract_latest_checklist(&m.blocks);
                (!steps.is_empty()).then_some(steps)
            })
        })
        .unwrap_or_default();

    let mut owned_tool_ids: HashSet<&str> = HashSet::new();
    for ag in &summary.agents {
        owned_tool_ids.insert(ag.id.as_str());
        for st in &ag.steps {
            owned_tool_ids.insert(st.id.as_str());
        }
    }
    if let Some(ref sw) = summary.swarm {
        for w in &sw.workers {
            owned_tool_ids.insert(w.id.as_str());
            for st in &w.steps {
                owned_tool_ids.insert(st.id.as_str());
            }
        }
    }
    const DOCK_TOOLS_LIMIT: usize = 60;
    let owned_ref = &owned_tool_ids;
    let live_ref = &active_live_msg_ids;
    let raw_tools: Vec<(usize, usize, bool, &Block)> = active_session.map_or_default(|s| {
        s.messages
            .iter()
            .enumerate()
            .flat_map(|(mi, m)| {
                let msg_live = live_ref.contains(m.id.as_str());
                m.blocks.iter().enumerate().filter_map(move |(bi, b)| {
                    let Block::Tool { id, parent_id, .. } = b else {
                        return None;
                    };
                    if parent_id.is_some() || (!id.is_empty() && owned_ref.contains(id.as_str())) {
                        return None;
                    }
                    Some((mi, bi, msg_live, b))
                })
            })
            .collect()
    });
    let tool_count = raw_tools.len();
    let tools: Vec<DockToolRow> = raw_tools
        .into_iter()
        .rev()
        .take(DOCK_TOOLS_LIMIT)
        .filter_map(|(mi, bi, msg_live, b)| {
            let Block::Tool {
                id,
                name,
                input,
                output,
                running,
                is_error,
                ..
            } = b
            else {
                return None;
            };
            let key = if id.is_empty() {
                format!("{mi}-{bi}")
            } else {
                id.clone()
            };
            let arg_preview = tool_arg_preview(name, input);
            let input_str = if input.is_null() {
                String::new()
            } else {
                serde_json::to_string_pretty(input)
                    .unwrap_or_default()
                    .chars()
                    .take(1200)
                    .collect()
            };
            Some(DockToolRow {
                key,
                name: name.clone(),
                icon_name: tool_kind_icon(name),
                arg_preview,
                running: msg_live && running.unwrap_or(false),
                err: is_error.unwrap_or(false),
                input_str,
                output_opt: output.as_ref().map(|o| o.chars().take(1500).collect()),
            })
        })
        .collect();

    let has_structured = summary.has_agents_or_swarm();
    let filter = app.agent_dock_filter;
    let filtered_agents: Vec<&DetectedAgent> = summary
        .agents
        .iter()
        .filter(|a| filter.matches(a))
        .collect();
    let tools_expanded = !app.expanded_dock_tools.contains("__dock_tools_closed");
    let filter_choices: Vec<(AgentDockFilter, &'static str)> = {
        let mut list = vec![
            (AgentDockFilter::All, "Alle"),
            (AgentDockFilter::Active, "Aktiv"),
        ];
        if summary.swarm.is_some() {
            list.push((AgentDockFilter::Swarm, "Swarm"));
        }
        list.push((AgentDockFilter::Errors, "Fehler"));
        list
    };

    smooth_scroll_y("dock-agents-body")
        .flex_1()
        .min_h_0()
        .p(em(10.0))
        .flex()
        .flex_col()
        .gap(em(8.0))
        .when_some(active_run, |d, run_id| {
            let (act_ico, verb, summary_txt) = match live_activity {
                Some(ref act) => {
                    let ico = match act.kind {
                        LiveActivityKind::Command => "terminal",
                        LiveActivityKind::Search => "search",
                        LiveActivityKind::Edit => "file-pen-line",
                        LiveActivityKind::Read => "file",
                        LiveActivityKind::Thinking => "brain",
                        _ => "loader-circle",
                    };
                    (ico, activity_label(act.kind, en), act.summary.clone())
                }
                None => (
                    "loader-circle",
                    if en {
                        "Working …"
                    } else {
                        "Antwort aktiv …"
                    },
                    String::new(),
                ),
            };
            d.child(
                div()
                    .w_full()
                    .flex_shrink_0()
                    .p(em(9.0))
                    .rounded(theme.radius_sm)
                    .bg(theme.accent_soft)
                    .border_1()
                    .border_color(with_alpha(theme.accent, 0.30))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(em(8.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(em(2.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(em(6.0))
                                    .child(spinning_icon(
                                        "dock-live-act-spin",
                                        act_ico,
                                        12.5,
                                        theme.accent,
                                    ))
                                    .child(
                                        div()
                                            .text_size(em(11.5))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(theme.accent)
                                            .child(verb),
                                    ),
                            )
                            .when(!summary_txt.is_empty(), |col| {
                                col.child(
                                    div()
                                        .font_family("JetBrains Mono")
                                        .text_size(em(10.5))
                                        .text_color(theme.muted)
                                        .truncate()
                                        .child(SharedString::from(summary_txt)),
                                )
                            }),
                    )
                    .child(
                        btn_danger(theme)
                            .id("dock-stop-run")
                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                this.stop_run(&run_id, cx);
                            }))
                            .child(icon("square", 11.0, theme.bad))
                            .child(tr(app.lang, "Stopp")),
                    ),
            )
        })
        .when(!latest_checklist.is_empty(), |d| {
            let done_cnt = latest_checklist
                .iter()
                .filter(|s| s.status == ChecklistStatus::Done)
                .count();
            let total_cnt = latest_checklist.len();
            let heading = if en {
                format!("STEPS ({done_cnt}/{total_cnt})")
            } else {
                format!("SCHRITTE ({done_cnt}/{total_cnt})")
            };
            d.child(
                div()
                    .w_full()
                    .flex_shrink_0()
                    .p(em(9.0))
                    .rounded(theme.radius_sm)
                    .bg(theme.surface)
                    .border_1()
                    .border_color(theme.border)
                    .flex()
                    .flex_col()
                    .gap(em(5.0))
                    .child(
                        div()
                            .text_size(em(10.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.subtle)
                            .child(SharedString::from(heading)),
                    )
                    .children(latest_checklist.into_iter().enumerate().map(|(si, step)| {
                        let (ico_el, txt_col, bold) = match step.status {
                            ChecklistStatus::InProgress => (
                                pulsing_dot(
                                    SharedString::from(format!("dock-step-dot-{si}")),
                                    theme.accent,
                                    em(6.5),
                                )
                                .into_any_element(),
                                theme.text,
                                true,
                            ),
                            ChecklistStatus::Done => {
                                (icon("check", 11.5, theme.ok), theme.muted, false)
                            }
                            ChecklistStatus::Failed => {
                                (icon("circle-alert", 11.5, theme.bad), theme.bad, false)
                            }
                            ChecklistStatus::Pending | ChecklistStatus::Skipped => (
                                div()
                                    .w(em(6.5))
                                    .h(em(6.5))
                                    .rounded_full()
                                    .border_1()
                                    .border_color(theme.subtle)
                                    .flex_shrink_0()
                                    .into_any_element(),
                                theme.subtle,
                                false,
                            ),
                        };
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .gap(em(7.0))
                            .child(ico_el)
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(em(11.5))
                                    .when(bold, |el| el.font_weight(FontWeight::MEDIUM))
                                    .text_color(txt_col)
                                    .truncate()
                                    .child(SharedString::from(step.title)),
                            )
                    })),
            )
        })
        .when(has_structured, |d| {
            d.child(
                div()
                    .w_full()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap(em(3.0))
                    .p(em(2.0))
                    .rounded(theme.radius_sm)
                    .bg(theme.base)
                    .border_1()
                    .border_color(theme.border)
                    .children(filter_choices.into_iter().map(|(choice, lbl)| {
                        let sel = filter == choice;
                        div()
                            .id(SharedString::from(format!("dock-ag-filter-{lbl}")))
                            .flex_1()
                            .py(em(3.5))
                            .rounded(theme.radius_sm)
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .bg(if sel {
                                theme.active
                            } else {
                                gpui::transparent_black()
                            })
                            .text_size(em(11.0))
                            .font_weight(if sel {
                                FontWeight::MEDIUM
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(if sel { theme.text } else { theme.muted })
                            .when(!sel, |el| el.hover(|s| s.bg(theme.hover)))
                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                this.agent_dock_filter = choice;
                                cx.notify();
                            }))
                            .child(lbl)
                    })),
            )
        })
        .when_some(summary.swarm.as_ref(), |d, swarm| {
            d.child(render_swarm_section(app, swarm, filter, cx))
        })
        .when(!filtered_agents.is_empty(), |d| {
            let count = filtered_agents.len();
            d.child(
                div()
                    .w_full()
                    .flex_shrink_0()
                    .flex()
                    .flex_col()
                    .gap(em(6.0))
                    .child(
                        div()
                            .px(em(2.0))
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(em(5.0))
                                    .text_size(em(10.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.subtle)
                                    .child(icon("bot", 11.5, theme.subtle))
                                    .child(SharedString::from(format!(
                                        "AGENTEN & WORKFLOWS ({count})"
                                    ))),
                            ),
                    )
                    .children(
                        filtered_agents
                            .into_iter()
                            .map(|agent| render_agent_card(app, agent, cx)),
                    ),
            )
        })
        .when(!has_structured && tools.is_empty(), |d| {
            d.child(
                div()
                    .flex_shrink_0()
                    .p(em(8.0))
                    .text_size(em(12.0))
                    .text_color(theme.subtle)
                    .child("Keine Swarm-, Agenten- oder Tool-Aufrufe in diesem Chat."),
            )
        })
        .when(!tools.is_empty(), |d| {
            let shown = tools.len();
            let count_text = if tool_count > shown {
                format!("{shown} / {tool_count}")
            } else {
                format!("{tool_count}")
            };
            let section_title = if en {
                format!("BACKGROUND TASKS ({count_text})")
            } else {
                format!("HINTERGRUNDAUFGABEN ({count_text})")
            };
            d.child(
                div()
                    .id("dock-tools-toggle")
                    .w_full()
                    .flex_shrink_0()
                    .px(em(4.0))
                    .py(em(4.0))
                    .rounded(theme.radius_sm)
                    .flex()
                    .items_center()
                    .justify_between()
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.hover))
                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                        if !this.expanded_dock_tools.remove("__dock_tools_closed") {
                            this.expanded_dock_tools
                                .insert("__dock_tools_closed".to_owned());
                        }
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(em(5.0))
                            .text_size(em(10.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.subtle)
                            .child(icon(
                                if tools_expanded {
                                    "chevron-down"
                                } else {
                                    "chevron-right"
                                },
                                11.0,
                                theme.subtle,
                            ))
                            .child(icon("wrench", 11.0, theme.subtle))
                            .child(SharedString::from(section_title)),
                    ),
            )
            .when(tools_expanded, |list| {
                list.children(tools.into_iter().map(|row| {
                    let DockToolRow {
                        key,
                        name,
                        icon_name,
                        arg_preview,
                        running,
                        err,
                        input_str,
                        output_opt,
                    } = row;
                    let (tone, bg, label) = if running {
                        (
                            theme.accent,
                            theme.accent_soft,
                            if en { "running" } else { "läuft" },
                        )
                    } else if err {
                        (
                            theme.bad,
                            theme.bad_soft,
                            if en { "error" } else { "Fehler" },
                        )
                    } else {
                        (theme.ok, theme.ok_soft, "ok")
                    };
                    let expanded = app.expanded_dock_tools.contains(&key);
                    let toggle_key = key.clone();
                    let has_details = !input_str.is_empty() || output_opt.is_some();
                    div()
                        .w_full()
                        .flex_shrink_0()
                        .rounded(theme.radius_sm)
                        .bg(theme.surface)
                        .border_1()
                        .border_color(if running {
                            with_alpha(theme.accent, 0.4)
                        } else if expanded {
                            theme.border_strong
                        } else {
                            theme.border
                        })
                        .overflow_hidden()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .id(SharedString::from(format!("dock-tool-{key}")))
                                .w_full()
                                .px(em(9.0))
                                .py(em(6.0))
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(em(6.0))
                                .when(has_details, |d| {
                                    d.cursor_pointer().hover(|s| s.bg(theme.hover)).on_click(
                                        cx.listener(move |this, _ev, _win, cx| {
                                            if !this.expanded_dock_tools.remove(&toggle_key) {
                                                this.expanded_dock_tools.insert(toggle_key.clone());
                                            }
                                            cx.notify();
                                        }),
                                    )
                                })
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .items_center()
                                        .gap(em(5.0))
                                        .when(has_details, |r| {
                                            r.child(icon(
                                                if expanded {
                                                    "chevron-down"
                                                } else {
                                                    "chevron-right"
                                                },
                                                11.0,
                                                theme.subtle,
                                            ))
                                        })
                                        .child(if running {
                                            spinning_icon(
                                                SharedString::from(format!("dock-spin-{key}")),
                                                "loader-circle",
                                                11.5,
                                                tone,
                                            )
                                            .into_any_element()
                                        } else {
                                            icon(icon_name, 11.5, tone)
                                        })
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .flex()
                                                .items_center()
                                                .gap(em(5.0))
                                                .child(
                                                    div()
                                                        .font_family("JetBrains Mono")
                                                        .text_size(em(11.5))
                                                        .text_color(theme.text)
                                                        .flex_shrink_0()
                                                        .child(SharedString::from(name)),
                                                )
                                                .when_some(arg_preview, |row, prev| {
                                                    row.child(
                                                        div()
                                                            .flex_1()
                                                            .min_w_0()
                                                            .text_size(em(10.5))
                                                            .text_color(theme.subtle)
                                                            .truncate()
                                                            .child(SharedString::from(prev)),
                                                    )
                                                }),
                                        ),
                                )
                                .child(badge(theme, label, tone, bg)),
                        )
                        .when(expanded && has_details, |card| {
                            card.child(
                                div()
                                    .w_full()
                                    .p(em(8.0))
                                    .border_t_1()
                                    .border_color(theme.border)
                                    .bg(theme.base)
                                    .flex()
                                    .flex_col()
                                    .gap(em(6.0))
                                    .font_family("JetBrains Mono")
                                    .text_size(em(10.5))
                                    .line_height(em(15.0))
                                    .when(!input_str.is_empty(), |box_el| {
                                        box_el.child(
                                            div()
                                                .text_color(theme.muted)
                                                .child(SharedString::from(input_str)),
                                        )
                                    })
                                    .when_some(output_opt, |box_el, out| {
                                        box_el.child(
                                            div()
                                                .pt(em(4.0))
                                                .border_t_1()
                                                .border_color(with_alpha(theme.border, 0.6))
                                                .text_color(if err {
                                                    theme.bad
                                                } else {
                                                    theme.subtle
                                                })
                                                .child(SharedString::from(out)),
                                        )
                                    }),
                            )
                        })
                }))
            })
        })
        .into_any_element()
}

fn render_changes_dock(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let git = &app.store.git_changes;
    let selected_file = app.dock_git_selected_file.as_deref();
    let total_diff_lines = git.diff.lines().count();
    let truncated = total_diff_lines > 240;

    smooth_scroll_y("dock-changes-body")
        .flex_1()
        .min_h_0()
        .p(em(10.0))
        .flex()
        .flex_col()
        .gap(em(8.0))
        .when(!git.branch.is_empty(), |d| {
            d.child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(em(6.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(em(6.0))
                            .child(icon("git-branch", 13.0, theme.accent))
                            .child(
                                div()
                                    .font_family("JetBrains Mono")
                                    .text_size(em(11.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(theme.text)
                                    .child(SharedString::from(git.branch.clone())),
                            ),
                    )
                    .when(selected_file.is_some(), |row| {
                        row.child(
                            btn_ghost(theme)
                                .id("dock-git-all-diff")
                                .px(em(7.0))
                                .py(em(2.0))
                                .text_size(em(10.5))
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.select_git_diff_file(None, cx);
                                }))
                                .child(tr(app.lang, "Alle Änderungen")),
                        )
                    }),
            )
        })
        .when_some(git.error.clone(), |d, err| {
            d.child(
                div()
                    .flex_shrink_0()
                    .text_size(em(12.0))
                    .text_color(theme.bad)
                    .child(SharedString::from(err)),
            )
        })
        .when(git.files.is_empty() && git.error.is_none(), |d| {
            d.child(
                div()
                    .flex_shrink_0()
                    .text_size(em(12.0))
                    .text_color(theme.subtle)
                    .child(tr(app.lang, "Arbeitsverzeichnis ist sauber.")),
            )
        })
        .children(git.files.iter().enumerate().map(|(idx, (status, path))| {
            let status_color = match status.trim() {
                "A" | "??" => theme.ok,
                "D" => theme.bad,
                _ => theme.warn,
            };
            let is_sel = selected_file == Some(path.as_str());
            let click_path = path.clone();
            div()
                .id(SharedString::from(format!("dock-git-file-{idx}")))
                .w_full()
                .flex_shrink_0()
                .px(em(8.0))
                .py(em(4.5))
                .rounded(theme.radius_sm)
                .bg(if is_sel {
                    theme.accent_soft
                } else {
                    theme.surface
                })
                .border_1()
                .border_color(if is_sel {
                    with_alpha(theme.accent, 0.45)
                } else {
                    gpui::transparent_black()
                })
                .hover(|s| s.bg(theme.hover))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _ev, _win, cx| {
                    if this.dock_git_selected_file.as_deref() == Some(click_path.as_str()) {
                        this.select_git_diff_file(None, cx);
                    } else {
                        this.select_git_diff_file(Some(click_path.clone()), cx);
                    }
                }))
                .flex()
                .items_center()
                .gap(em(8.0))
                .child(
                    div()
                        .font_family("JetBrains Mono")
                        .text_size(em(11.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(status_color)
                        .child(SharedString::from(status.clone())),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .font_family("JetBrains Mono")
                        .text_size(em(11.5))
                        .text_color(theme.text)
                        .truncate()
                        .child(SharedString::from(path.clone())),
                )
        }))
        .when(!git.diff.is_empty(), |d| {
            let diff_lines: Vec<String> =
                git.diff.lines().take(240).map(ToOwned::to_owned).collect();
            d.child(
                div()
                    .id("dock-diff-scroll")
                    .w_full()
                    .flex_shrink_0()
                    .overflow_x_scroll()
                    .restrict_scroll_to_axis()
                    .p(em(8.0))
                    .rounded(theme.radius_sm)
                    .bg(theme.base)
                    .border_1()
                    .border_color(theme.border)
                    .flex()
                    .flex_col()
                    .font_family("JetBrains Mono")
                    .text_size(em(10.5))
                    .line_height(em(15.5))
                    .children(diff_lines.into_iter().map(|line| {
                        let (fg, bg) = if line.starts_with('+') && !line.starts_with("+++") {
                            (theme.ok, with_alpha(theme.ok, 0.08))
                        } else if line.starts_with('-') && !line.starts_with("---") {
                            (theme.bad, with_alpha(theme.bad, 0.08))
                        } else if line.starts_with("@@") {
                            (theme.accent, with_alpha(theme.accent, 0.08))
                        } else {
                            (theme.muted, gpui::transparent_black())
                        };
                        div()
                            .px(em(3.0))
                            .bg(bg)
                            .text_color(fg)
                            .child(SharedString::from(line))
                    }))
                    .when(truncated, |col| {
                        col.child(
                            div()
                                .pt(em(6.0))
                                .text_size(em(10.5))
                                .text_color(theme.warn)
                                .child(SharedString::from(format!(
                                    "… Diff gekürzt (240 von {total_diff_lines} Zeilen angezeigt)"
                                ))),
                        )
                    }),
            )
        })
        .into_any_element()
}
