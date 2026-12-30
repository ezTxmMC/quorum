use crate::app::QuorumApp;
use crate::i18n::tr;
use crate::state::catalog::provider_meta;
use crate::state::store::{Route, short_path};
use crate::theme::{em, with_alpha};
use crate::ui::brand::provider_mark;
use crate::ui::icons::icon;
use crate::ui::motion::{backdrop_in, banner_enter, pop_in, pulsing_dot, smooth_scroll_y};
use crate::ui::primitives::{
    badge, btn, btn_danger, btn_ghost, icon_btn, icon_btn_danger, icon_for_btn,
    icon_for_danger_btn, island_float, simple_tooltip,
};
use gpui::{
    AnyElement, Context, FontWeight, MouseButton, MouseDownEvent, SharedString, div, prelude::*,
};

pub fn render_chat_tabs(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    if app.store.route != Route::Chat {
        return div().into_any_element();
    }
    let valid_tabs: Vec<_> = app
        .store
        .open_tabs
        .iter()
        .filter_map(|tab_id| {
            app.store
                .data
                .sessions
                .iter()
                .find(|s| &s.id == tab_id)
                .map(|s| (tab_id.clone(), s))
        })
        .collect();
    if valid_tabs.len() < 2 {
        return div().into_any_element();
    }

    let theme = &app.theme;
    banner_enter(
        "chat-tabs-bar-in",
        div()
            .id("chat-tabs-bar")
            .w_full()
            .h(em(36.0))
            .px(em(6.0))
            .pt(em(4.0))
            .border_b_1()
            .border_color(theme.border)
            .bg(with_alpha(theme.base, 0.40))
            .flex()
            .items_end()
            .gap(em(2.0))
            .overflow_x_scroll()
            .occlude()
            .on_scroll(|_ev, _win, cx| cx.stop_propagation())
            .flex_shrink_0()
            .children(valid_tabs.into_iter().map(|(tab_id, session)| {
                let active = app.store.active_session_id.as_deref() == Some(tab_id.as_str());
                let running = app.store.is_session_running(&tab_id);
                let has_active_goal = session.goal.as_ref().is_some_and(|g| g.status.is_active());
                let has_draft = app.drafts_by_chat.contains_key(&tab_id);
                let select_id = tab_id.clone();
                let close_id = tab_id.clone();
                let middle_close_id = tab_id.clone();
                let title = if !session.has_messages() {
                    tr(app.lang, "Neuer Chat").to_owned()
                } else {
                    session.title.clone()
                };
                div()
                    .id(SharedString::from(format!("tab-item-{tab_id}")))
                    .relative()
                    .h(em(32.0))
                    .min_w(em(120.0))
                    .max_w(em(220.0))
                    .flex_1()
                    .flex_shrink_0()
                    .pr(em(6.0))
                    .rounded_t(theme.radius_sm)
                    .flex()
                    .items_center()
                    .gap(em(4.0))
                    .bg(if active {
                        theme.island
                    } else {
                        gpui::transparent_black()
                    })
                    .when(active, |t| {
                        t.border_t_1()
                            .border_l_1()
                            .border_r_1()
                            .border_color(theme.border)
                            .child(
                                div()
                                    .absolute()
                                    .top_0()
                                    .left(em(10.0))
                                    .right(em(10.0))
                                    .h(gpui::px(2.0))
                                    .rounded_full()
                                    .bg(theme.accent),
                            )
                    })
                    .hover(|s| {
                        if active {
                            s
                        } else {
                            s.bg(theme.hover).text_color(theme.muted)
                        }
                    })
                    .on_mouse_down(
                        MouseButton::Middle,
                        cx.listener(move |this, _ev, _win, cx| {
                            cx.stop_propagation();
                            this.close_chat_tab(&middle_close_id, cx);
                        }),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("tab-open-{tab_id}")))
                            .flex_1()
                            .h_full()
                            .min_w_0()
                            .pl(em(10.0))
                            .pr(em(2.0))
                            .flex()
                            .items_center()
                            .gap(em(6.0))
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                this.select_chat(&select_id, true, cx);
                            }))
                            .child(if running {
                                pulsing_dot(
                                    SharedString::from(format!("tab-run-dot-{tab_id}")),
                                    theme.accent,
                                    em(7.0),
                                )
                                .into_any_element()
                            } else {
                                provider_mark(&session.provider, 11.0)
                            })
                            .when(has_draft, |row| row.child(icon("pencil", 10.0, theme.warn)))
                            .when(has_active_goal, |row| {
                                row.child(icon("flag", 11.0, theme.accent))
                            })
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(em(12.0))
                                    .font_weight(if active {
                                        FontWeight::MEDIUM
                                    } else {
                                        FontWeight::NORMAL
                                    })
                                    .text_color(if active { theme.text } else { theme.subtle })
                                    .truncate()
                                    .child(SharedString::from(title)),
                            ),
                    )
                    .child(
                        icon_btn(theme, 20.0)
                            .id(SharedString::from(format!("tab-close-{tab_id}")))
                            .tooltip(simple_tooltip(
                                *theme,
                                tr(app.lang, "Tab schließen"),
                                Some("Ctrl+W"),
                            ))
                            .on_mouse_down(MouseButton::Left, |_ev, _win, cx| cx.stop_propagation())
                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                cx.stop_propagation();
                                this.close_chat_tab(&close_id, cx);
                            }))
                            .child(icon_for_btn("x", 11.0, theme)),
                    )
            }))
            .child(
                icon_btn(theme, 26.0)
                    .id("chat-tabs-new")
                    .mb(em(3.0))
                    .tooltip(simple_tooltip(
                        *theme,
                        tr(app.lang, "Neuer Chat-Tab"),
                        Some("Ctrl+T"),
                    ))
                    .on_click(cx.listener(|this, _ev, _win, cx| {
                        this.new_chat_in_tab(None, None, cx);
                    }))
                    .child(icon_for_btn("plus", 13.0, theme)),
            )
            .child(
                div()
                    .id("chat-tabs-spacer")
                    .flex_1()
                    .h_full()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, ev: &MouseDownEvent, _win, cx| {
                            if ev.click_count >= 2 {
                                this.new_chat_in_tab(None, None, cx);
                            }
                        }),
                    ),
            ),
    )
}

pub fn render_process_bar(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    if app.store.runs.is_empty() {
        return div().into_any_element();
    }

    let theme = &app.theme;
    banner_enter(
        "proc-bar-in",
        div()
            .w_full()
            .px(em(12.0))
            .py(em(6.0))
            .border_t_1()
            .border_color(theme.border)
            .bg(theme.surface)
            .flex()
            .items_center()
            .justify_between()
            .gap(em(10.0))
            .flex_shrink_0()
            .child(
                div()
                    .id("proc-bar-open-modal")
                    .flex()
                    .items_center()
                    .gap(em(8.0))
                    .cursor_pointer()
                    .hover(|s| s.opacity(0.85))
                    .on_click(cx.listener(|this, _ev, _win, cx| {
                        this.open_process_modal(cx);
                    }))
                    .child(pulsing_dot("proc-bar-dot", theme.accent, em(7.0)))
                    .child(div().text_size(em(11.5)).text_color(theme.muted).child(
                        SharedString::from(format!(
                            "{} aktive Antwort(en) laufen · Details",
                            app.store.runs.len()
                        )),
                    )),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(em(6.0))
                    .children(app.store.runs.values().take(3).map(|run| {
                        let title = app
                            .store
                            .data
                            .sessions
                            .iter()
                            .find(|s| s.id == run.session_id)
                            .map_or_else(|| "Chat".to_owned(), |s| s.title.clone());
                        let sid = run.session_id.clone();
                        let stop_id = run.run_id.clone();
                        div()
                            .flex()
                            .items_center()
                            .gap(em(2.0))
                            .child(
                                btn_ghost(theme)
                                    .id(SharedString::from(format!("proc-jump-{}", run.run_id)))
                                    .bg(theme.overlay)
                                    .max_w(em(160.0))
                                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                                        this.select_chat(&sid, true, cx);
                                    }))
                                    .child(div().truncate().child(SharedString::from(title))),
                            )
                            .child(
                                icon_btn_danger(theme, 22.0)
                                    .id(SharedString::from(format!("proc-stop-{}", run.run_id)))
                                    .tooltip(simple_tooltip(*theme, tr(app.lang, "Stoppen"), None))
                                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                                        this.stop_run(&stop_id, cx);
                                    }))
                                    .child(icon_for_danger_btn("square", 10.0, theme)),
                            )
                    }))
                    .when(app.store.runs.len() > 3, |row| {
                        row.child(
                            div()
                                .px(em(6.0))
                                .py(em(2.0))
                                .rounded_full()
                                .bg(theme.overlay)
                                .text_size(em(10.5))
                                .text_color(theme.subtle)
                                .child(SharedString::from(format!(
                                    "+{}",
                                    app.store.runs.len() - 3
                                ))),
                        )
                    }),
            ),
    )
}

pub fn render_process_modal(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    if !app.process_modal_open {
        return div().into_any_element();
    }
    let theme = &app.theme;
    let lang = app.lang;

    let mut rows: Vec<(String, String, String, Option<u64>, String)> = Vec::new();
    for run in app.store.runs.values() {
        let sess = app
            .store
            .data
            .sessions
            .iter()
            .find(|s| s.id == run.session_id);
        let title = sess.map_or_else(|| "Chat".to_owned(), |s| s.title.clone());
        let cwd = sess.map_or_default(|s| s.cwd.clone());
        let pid = app.process_status_list.iter().find_map(|p| {
            let match_id = p["runId"].as_str() == Some(run.run_id.as_str())
                || p["chatId"].as_str() == Some(run.session_id.as_str());
            match_id.then(|| p["pid"].as_u64()).flatten()
        });
        rows.push((
            run.run_id.clone(),
            run.session_id.clone(),
            format!("{} · {title}", provider_meta(&run.provider).name),
            pid,
            cwd,
        ));
    }

    backdrop_in(
        "proc-modal-bg",
        div()
            .id("proc-modal-backdrop")
            .absolute()
            .inset_0()
            .bg(with_alpha(theme.base, 0.55))
            .flex()
            .items_center()
            .justify_center()
            .p(em(20.0))
            .on_click(cx.listener(|this, _ev, _win, cx| {
                this.process_modal_open = false;
                cx.notify();
            }))
            .child(pop_in(
                "proc-modal-card",
                island_float(theme)
                    .id("proc-modal-inner")
                    .w(em(560.0))
                    .max_w(gpui::relative(0.92))
                    .max_h(gpui::relative(0.80))
                    .rounded(theme.radius)
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .on_click(|_ev, _win, cx| cx.stop_propagation())
                    .child(
                        div()
                            .px(em(16.0))
                            .py(em(12.0))
                            .border_b_1()
                            .border_color(theme.border)
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(em(10.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(em(8.0))
                                    .child(icon("activity", 15.0, theme.accent))
                                    .child(
                                        div()
                                            .text_size(em(14.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(theme.text)
                                            .child(tr(lang, "Laufende Chat-Prozesse")),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(em(6.0))
                                    .child(
                                        btn(theme)
                                            .id("proc-modal-refresh")
                                            .on_click(cx.listener(|this, _ev, _win, cx| {
                                                this.refresh_process_status(cx);
                                            }))
                                            .child(icon("refresh-cw", 12.0, theme.muted))
                                            .child(tr(lang, "Aktualisieren")),
                                    )
                                    .when(!rows.is_empty(), |r| {
                                        r.child(
                                            btn_danger(theme)
                                                .id("proc-modal-stop-all")
                                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                                    this.stop_all_chat_processes(cx);
                                                }))
                                                .child(icon("square", 11.5, theme.bad))
                                                .child("Alle stoppen"),
                                        )
                                    })
                                    .child(
                                        icon_btn(theme, 26.0)
                                            .id("proc-modal-close")
                                            .on_click(cx.listener(|this, _ev, _win, cx| {
                                                this.process_modal_open = false;
                                                cx.notify();
                                            }))
                                            .child(icon_for_btn("x", 14.0, theme)),
                                    ),
                            ),
                    )
                    .child(
                        smooth_scroll_y("proc-modal-scroll")
                            .flex_1()
                            .min_h_0()
                            .p(em(14.0))
                            .flex()
                            .flex_col()
                            .gap(em(8.0))
                            .when(rows.is_empty(), |col| {
                                col.child(
                                    div()
                                        .p(em(16.0))
                                        .text_size(em(12.5))
                                        .text_color(theme.subtle)
                                        .child("Derzeit laufen keine aktiven Chat-Prozesse."),
                                )
                            })
                            .children(rows.into_iter().map(|(rid, sid, label, pid, cwd)| {
                                let sid_jump = sid.clone();
                                let rid_stop = rid.clone();
                                div()
                                    .p(em(10.0))
                                    .rounded(theme.radius_sm)
                                    .bg(theme.surface)
                                    .border_1()
                                    .border_color(theme.border)
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(em(10.0))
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
                                                    .child(
                                                        div()
                                                            .text_size(em(12.5))
                                                            .font_weight(FontWeight::MEDIUM)
                                                            .text_color(theme.text)
                                                            .truncate()
                                                            .child(SharedString::from(label)),
                                                    )
                                                    .when_some(pid, |r, p| {
                                                        r.child(badge(
                                                            theme,
                                                            format!("PID {p}"),
                                                            theme.subtle,
                                                            theme.overlay,
                                                        ))
                                                    }),
                                            )
                                            .when(!cwd.is_empty(), |c| {
                                                c.child(
                                                    div()
                                                        .font_family("JetBrains Mono")
                                                        .text_size(em(10.5))
                                                        .text_color(theme.subtle)
                                                        .truncate()
                                                        .child(SharedString::from(short_path(
                                                            &cwd,
                                                        ))),
                                                )
                                            }),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(em(5.0))
                                            .child(
                                                btn(theme)
                                                    .id(SharedString::from(format!("pm-go-{rid}")))
                                                    .px(em(8.0))
                                                    .py(em(3.5))
                                                    .text_size(em(11.5))
                                                    .on_click(cx.listener(
                                                        move |this, _ev, _win, cx| {
                                                            this.process_modal_open = false;
                                                            this.select_chat(&sid_jump, true, cx);
                                                        },
                                                    ))
                                                    .child("Öffnen"),
                                            )
                                            .child(
                                                btn_danger(theme)
                                                    .id(SharedString::from(format!("pm-st-{rid}")))
                                                    .px(em(8.0))
                                                    .py(em(3.5))
                                                    .text_size(em(11.5))
                                                    .on_click(cx.listener(
                                                        move |this, _ev, _win, cx| {
                                                            this.stop_run(&rid_stop, cx);
                                                            this.refresh_process_status(cx);
                                                        },
                                                    ))
                                                    .child("Stoppen"),
                                            ),
                                    )
                            })),
                    ),
            )),
    )
    .into_any_element()
}
