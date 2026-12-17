use crate::app::QuorumApp;
use crate::state::store::Route;
use crate::theme::{em, with_alpha};
use crate::ui::brand::provider_mark;
use crate::ui::icons::icon;
use crate::ui::motion::pulsing_dot;
use crate::ui::primitives::{btn_ghost, icon_btn};
use gpui::{AnyElement, Context, FontWeight, SharedString, div, prelude::*};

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
        .flex_shrink_0()
        .children(valid_tabs.into_iter().map(|(tab_id, session)| {
            let active = app.store.active_session_id.as_deref() == Some(tab_id.as_str());
            let running = app.store.is_session_running(&tab_id);
            let select_id = tab_id.clone();
            let close_id = tab_id.clone();
            let title = if session.messages.is_empty() {
                "Neuer Chat".to_owned()
            } else {
                session.title.clone()
            };
            div()
                .h(em(32.0))
                .min_w(em(92.0))
                .max_w(em(220.0))
                .flex_1()
                .px(em(10.0))
                .rounded_t(theme.radius_sm)
                .flex()
                .items_center()
                .gap(em(6.0))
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
                })
                .hover(|s| {
                    if active {
                        s
                    } else {
                        s.bg(theme.hover).text_color(theme.muted)
                    }
                })
                .child(
                    div()
                        .id(SharedString::from(format!("tab-open-{tab_id}")))
                        .flex_1()
                        .min_w_0()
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
                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                            this.store.close_tab(&close_id);
                            cx.notify();
                        }))
                        .child(icon("x", 11.0, theme.subtle)),
                )
        }))
        .child(
            icon_btn(theme, 26.0)
                .id("chat-tabs-new")
                .mb(em(3.0))
                .on_click(cx.listener(|this, _ev, _win, cx| {
                    let prev = this.store.active_session_id.clone();
                    let new_id = this.store.create_session(None, None);
                    if let Some(prev_id) = prev
                        && !this.store.open_tabs.iter().any(|t| t == &prev_id)
                    {
                        this.store.open_tabs.insert(0, prev_id);
                    }
                    this.select_chat(&new_id, true, cx);
                }))
                .child(icon("plus", 13.0, theme.muted)),
        )
        .into_any_element()
}

pub fn render_process_bar(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    if app.store.runs.is_empty() {
        return div().into_any_element();
    }

    let theme = &app.theme;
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
                .flex()
                .items_center()
                .gap(em(8.0))
                .child(pulsing_dot("proc-bar-dot", theme.accent, em(7.0)))
                .child(div().text_size(em(11.5)).text_color(theme.muted).child(
                    SharedString::from(format!(
                        "{} aktive Antwort(en) laufen",
                        app.store.runs.len()
                    )),
                )),
        )
        .child(div().flex().items_center().gap(em(6.0)).children(
            app.store.runs.values().take(3).map(|run| {
                let title = app
                    .store
                    .data
                    .sessions
                    .iter()
                    .find(|s| s.id == run.session_id)
                    .map(|s| s.title.clone())
                    .unwrap_or_else(|| "Chat".to_owned());
                let sid = run.session_id.clone();
                btn_ghost(theme)
                    .id(SharedString::from(format!("proc-jump-{}", run.run_id)))
                    .bg(theme.overlay)
                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                        this.select_chat(&sid, true, cx);
                    }))
                    .child(SharedString::from(title))
            }),
        ))
        .into_any_element()
}
