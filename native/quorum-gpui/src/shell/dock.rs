use crate::app::QuorumApp;
use crate::i18n::tr;
use crate::state::models::Block;
use crate::state::store::{DockPanel, Route};
use crate::theme::em;
use crate::ui::icons::icon;
use crate::ui::motion::{SPRING_SMOOTH, spring_phase};
use crate::ui::primitives::{badge, btn_danger, h_divider, icon_btn, island};
use gpui::{AnimationExt, AnyElement, Context, FontWeight, SharedString, div, prelude::*};
use std::time::Instant;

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
            .with_spring("dock-slide", spring_phase(SPRING_SMOOTH, false), |el, p| {
                el.w(em(318.0 * p.0.max(0.0)))
            })
            .into_any_element();
    };
    if app.store.route != Route::Chat {
        return div().into_any_element();
    }

    let theme = &app.theme;
    let lang = app.lang;
    let (ico, title) = match panel {
        DockPanel::Files => ("folder-tree", tr(lang, "Dateien")),
        DockPanel::Agents => ("bot", tr(lang, "Agenten & Aufgaben")),
        DockPanel::Changes => ("git-compare", tr(lang, "Änderungen")),
    };

    let card = island(theme)
        .ml(em(8.0))
        .w(em(310.0))
        .h_full()
        .flex()
        .flex_col()
        .flex_shrink_0()
        .overflow_hidden()
        .child(
            div()
                .w_full()
                .px(em(12.0))
                .py(em(8.0))
                .border_b_1()
                .border_color(theme.border)
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(em(7.0))
                        .child(icon(ico, 14.0, theme.muted))
                        .child(
                            div()
                                .text_size(em(12.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text)
                                .child(title),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(em(2.0))
                        .child(
                            icon_btn(theme, 26.0)
                                .id("dock-refresh")
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    this.refresh_dock(panel, cx);
                                }))
                                .child(icon("refresh-cw", 13.0, theme.muted)),
                        )
                        .child(
                            icon_btn(theme, 26.0)
                                .id("dock-close")
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    this.toggle_dock(panel, cx);
                                }))
                                .child(icon("x", 13.5, theme.muted)),
                        ),
                ),
        )
        .child(match panel {
            DockPanel::Files => render_files_dock(app, cx),
            DockPanel::Agents => render_agents_dock(app, cx),
            DockPanel::Changes => render_changes_dock(app, cx),
        });

    div()
        .h_full()
        .flex_shrink_0()
        .overflow_hidden()
        .child(card)
        .with_spring("dock-slide", spring_phase(SPRING_SMOOTH, open), |el, p| {
            let phase = p.0.clamp(0.0, 1.0);
            el.w(em(318.0 * phase)).opacity(phase)
        })
        .into_any_element()
}

fn render_files_dock(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let cwd = app
        .store
        .active_session()
        .map(|s| s.cwd.clone())
        .unwrap_or_default();
    let entries = app.store.files_cache.get(&cwd).cloned().unwrap_or_default();
    let reveal_cwd = cwd.clone();

    div()
        .id("dock-files-body")
        .flex_1()
        .min_h_0()
        .p(em(10.0))
        .flex()
        .flex_col()
        .gap(em(6.0))
        .overflow_y_scroll()
        .child(
            div()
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
                        .id("dock-reveal-cwd")
                        .on_click(cx.listener(move |_this, _ev, _win, _cx| {
                            let _ = crate::state::backend::Backend::reveal_path(&reveal_cwd);
                        }))
                        .child(icon("folder-open", 13.0, theme.muted)),
                ),
        )
        .child(h_divider(theme))
        .when(entries.is_empty(), |d| {
            d.child(
                div()
                    .p(em(8.0))
                    .text_size(em(12.0))
                    .text_color(theme.subtle)
                    .child("Keine Einträge geladen."),
            )
        })
        .children(entries.into_iter().map(|entry| {
            let full = format!("{}/{}", cwd.trim_end_matches('/'), entry.name);
            div()
                .id(SharedString::from(format!("fs-entry-{}", entry.name)))
                .w_full()
                .px(em(8.0))
                .py(em(5.0))
                .rounded(em(6.0))
                .flex()
                .items_center()
                .gap(em(7.0))
                .text_size(em(12.0))
                .text_color(if entry.is_dir {
                    theme.text
                } else {
                    theme.muted
                })
                .cursor_pointer()
                .hover(|s| s.bg(theme.hover))
                .on_click(cx.listener(move |_this, _ev, _win, _cx| {
                    let _ = crate::state::backend::Backend::reveal_path(&full);
                }))
                .child(icon(
                    if entry.is_dir { "folder" } else { "file" },
                    13.5,
                    if entry.is_dir {
                        theme.accent
                    } else {
                        theme.subtle
                    },
                ))
                .child(SharedString::from(entry.name))
        }))
        .into_any_element()
}

fn render_agents_dock(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let tools: Vec<(String, bool, bool)> = app
        .store
        .active_session()
        .map(|s| {
            s.messages
                .iter()
                .flat_map(|m| m.blocks.iter())
                .filter_map(|b| {
                    if let Block::Tool {
                        name,
                        running,
                        is_error,
                        ..
                    } = b
                    {
                        Some((
                            name.clone(),
                            running.unwrap_or(false),
                            is_error.unwrap_or(false),
                        ))
                    } else {
                        None
                    }
                })
                .collect()
        })
        .unwrap_or_default();

    let active_run = app
        .store
        .active_session_id
        .as_deref()
        .and_then(|id| app.store.active_run_id(id));

    div()
        .id("dock-agents-body")
        .flex_1()
        .min_h_0()
        .p(em(10.0))
        .flex()
        .flex_col()
        .gap(em(8.0))
        .overflow_y_scroll()
        .when_some(active_run, |d, run_id| {
            d.child(
                div()
                    .w_full()
                    .p(em(10.0))
                    .rounded(theme.radius_sm)
                    .bg(theme.accent_soft)
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(em(12.0))
                            .text_color(theme.accent)
                            .child("Antwort aktiv …"),
                    )
                    .child(
                        btn_danger(theme)
                            .id("dock-stop-run")
                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                this.stop_run(&run_id, cx);
                            }))
                            .child(icon("square", 11.0, theme.bad))
                            .child("Stoppen"),
                    ),
            )
        })
        .when(tools.is_empty(), |d| {
            d.child(
                div()
                    .p(em(8.0))
                    .text_size(em(12.0))
                    .text_color(theme.subtle)
                    .child("Keine Tool- oder Agenten-Aufrufe in diesem Chat."),
            )
        })
        .children(
            tools
                .into_iter()
                .rev()
                .take(40)
                .map(|(name, running, err)| {
                    let (tone, bg, label) = if running {
                        (theme.accent, theme.accent_soft, "läuft")
                    } else if err {
                        (theme.bad, theme.bad_soft, "Fehler")
                    } else {
                        (theme.ok, theme.ok_soft, "ok")
                    };
                    div()
                        .w_full()
                        .px(em(9.0))
                        .py(em(6.0))
                        .rounded(theme.radius_sm)
                        .bg(theme.surface)
                        .border_1()
                        .border_color(theme.border)
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(em(8.0))
                        .child(
                            div()
                                .font_family("JetBrains Mono")
                                .text_size(em(11.5))
                                .text_color(theme.text)
                                .truncate()
                                .child(SharedString::from(name)),
                        )
                        .child(badge(theme, label, tone, bg))
                }),
        )
        .into_any_element()
}

fn render_changes_dock(app: &QuorumApp, _cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let git = &app.store.git_changes;

    div()
        .id("dock-changes-body")
        .flex_1()
        .min_h_0()
        .p(em(10.0))
        .flex()
        .flex_col()
        .gap(em(8.0))
        .overflow_y_scroll()
        .when(!git.branch.is_empty(), |d| {
            d.child(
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
        })
        .when_some(git.error.clone(), |d, err| {
            d.child(
                div()
                    .text_size(em(12.0))
                    .text_color(theme.bad)
                    .child(SharedString::from(err)),
            )
        })
        .when(git.files.is_empty() && git.error.is_none(), |d| {
            d.child(
                div()
                    .text_size(em(12.0))
                    .text_color(theme.subtle)
                    .child("Arbeitsverzeichnis ist sauber."),
            )
        })
        .children(git.files.iter().map(|(status, path)| {
            div()
                .w_full()
                .px(em(8.0))
                .py(em(4.0))
                .rounded(em(5.0))
                .bg(theme.surface)
                .flex()
                .items_center()
                .gap(em(8.0))
                .child(
                    div()
                        .font_family("JetBrains Mono")
                        .text_size(em(11.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.warn)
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
            d.child(
                div()
                    .w_full()
                    .p(em(8.0))
                    .rounded(theme.radius_sm)
                    .bg(theme.base)
                    .border_1()
                    .border_color(theme.border)
                    .font_family("JetBrains Mono")
                    .text_size(em(11.0))
                    .line_height(em(16.0))
                    .text_color(theme.muted)
                    .child(SharedString::from(
                        git.diff.chars().take(4000).collect::<String>(),
                    )),
            )
        })
        .into_any_element()
}
