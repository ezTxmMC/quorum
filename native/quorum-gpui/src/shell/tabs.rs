use crate::app::QuorumApp;
use crate::state::store::Route;
use crate::ui::brand::provider_dot;
use crate::ui::primitives::{btn_ghost, status_dot};
use gpui::{AnyElement, Context, FontWeight, SharedString, div, prelude::*, px};

pub fn render_chat_tabs(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    if app.store.route != Route::Chat || app.store.open_tabs.len() <= 1 {
        return div().into_any_element();
    }

    let theme = &app.theme;
    div()
        .id("chat-tabs-bar")
        .w_full()
        .h(px(34.0))
        .px(px(8.0))
        .border_b_1()
        .border_color(theme.border)
        .bg(theme.island)
        .flex()
        .items_center()
        .gap(px(4.0))
        .overflow_x_scroll()
        .flex_shrink_0()
        .children(app.store.open_tabs.iter().filter_map(|tab_id| {
            let session = app.store.data.sessions.iter().find(|s| &s.id == tab_id)?;
            let active = app.store.active_session_id.as_deref() == Some(tab_id.as_str());
            let running = app.store.is_session_running(tab_id);
            let select_id = tab_id.clone();
            let close_id = tab_id.clone();
            Some(
                div()
                    .h(px(26.0))
                    .max_w(px(190.0))
                    .px(px(8.0))
                    .rounded(px(7.0))
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .bg(if active { theme.active } else { theme.surface })
                    .border_1()
                    .border_color(if active {
                        theme.border_strong
                    } else {
                        theme.border
                    })
                    .child(
                        div()
                            .id(SharedString::from(format!("tab-open-{tab_id}")))
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                this.select_chat(&select_id, true, cx);
                            }))
                            .child(provider_dot(&session.provider, 6.0))
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .font_weight(if active {
                                        FontWeight::MEDIUM
                                    } else {
                                        FontWeight::NORMAL
                                    })
                                    .text_color(if active { theme.text } else { theme.muted })
                                    .truncate()
                                    .child(SharedString::from(session.title.clone())),
                            )
                            .when(running, |d| d.child(status_dot(theme.accent, px(5.0)))),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("tab-close-{tab_id}")))
                            .text_size(px(10.5))
                            .text_color(theme.subtle)
                            .cursor_pointer()
                            .hover(|s| s.text_color(theme.text))
                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                this.store.close_tab(&close_id);
                                cx.notify();
                            }))
                            .child("✕"),
                    ),
            )
        }))
        .into_any_element()
}

pub fn render_process_bar(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    if app.store.runs.is_empty() {
        return div().into_any_element();
    }

    let theme = &app.theme;
    div()
        .w_full()
        .px(px(12.0))
        .py(px(6.0))
        .border_t_1()
        .border_color(theme.border)
        .bg(theme.surface)
        .flex()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        .flex_shrink_0()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(status_dot(theme.accent, px(7.0)))
                .child(div().text_size(px(11.5)).text_color(theme.muted).child(
                    SharedString::from(format!(
                        "{} aktive Antwort(en) laufen",
                        app.store.runs.len()
                    )),
                )),
        )
        .child(div().flex().items_center().gap(px(6.0)).children(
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
