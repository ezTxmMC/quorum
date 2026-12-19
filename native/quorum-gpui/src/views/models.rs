use crate::app::QuorumApp;
use crate::i18n::tr;
use crate::theme::em;
use crate::ui::icons::icon;
use crate::ui::motion::spinning_icon;
use crate::ui::primitives::{badge, btn, btn_danger, btn_primary, section_card, view_header};
use gpui::{AnyElement, Context, FontWeight, SharedString, div, prelude::*};

pub fn render_models_view(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;
    let py_ready = app
        .py_status
        .as_ref()
        .and_then(|v| v["ready"].as_bool())
        .unwrap_or(false);

    div()
        .id("models-view-scroll")
        .size_full()
        .overflow_y_scroll()
        .p(em(24.0))
        .flex()
        .flex_col()
        .items_center()
        .child(
            div()
                .w_full()
                .max_w(em(860.0))
                .flex()
                .flex_col()
                .gap(em(16.0))
                .child(view_header(
                    theme,
                    "cpu",
                    tr(lang, "Lokale Modelle"),
                    tr(lang, "Lokale KI-Modelle & Python-Laufzeit verwalten"),
                ))
                .child(
                    section_card(theme).child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(em(8.0))
                                    .child(icon("cpu", 16.0, theme.accent))
                                    .child(
                                        div()
                                            .text_size(em(14.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(theme.text)
                                            .child(tr(
                                                lang,
                                                "Lokale KI-Laufzeit (Python · llama.cpp · Diffusers)",
                                            )),
                                    )
                                    .child(badge(
                                        theme,
                                        if py_ready {
                                            tr(lang, "Bereit")
                                        } else {
                                            tr(lang, "Nicht eingerichtet")
                                        },
                                        if py_ready { theme.ok } else { theme.warn },
                                        if py_ready {
                                            theme.ok_soft
                                        } else {
                                            theme.warn_soft
                                        },
                                    )),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap(em(6.0))
                                    .child(
                                        btn(theme)
                                            .id("models-refresh-btn")
                                            .on_click(cx.listener(|this, _ev, _win, cx| {
                                                this.refresh_local_models(cx);
                                            }))
                                            .child(if app.models_busy {
                                                spinning_icon(
                                                    "models-refresh-spin",
                                                    "refresh-cw",
                                                    13.0,
                                                    theme.muted,
                                                )
                                                .into_any_element()
                                            } else {
                                                icon("refresh-cw", 13.0, theme.muted)
                                            })
                                            .child(if app.models_busy {
                                                tr(lang, "Lädt …")
                                            } else {
                                                tr(lang, "Aktualisieren")
                                            }),
                                    )
                                    .when(!py_ready, |d| {
                                        d.child(
                                            btn_primary(theme)
                                                .id("models-py-setup")
                                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                                    this.setup_python_env(cx);
                                                }))
                                                .child(icon("download", 13.0, theme.accent_fg))
                                                .child(tr(lang, "Einrichten")),
                                        )
                                    }),
                            ),
                    ),
                )
                .child(
                    section_card(theme)
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(em(7.0))
                                .child(icon("search", 14.0, theme.muted))
                                .child(
                                    div()
                                        .text_size(em(13.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.text)
                                        .child(tr(lang, "Hugging Face durchsuchen")),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(em(8.0))
                                .child(div().flex_1().child(app.hf_query_input.clone()))
                                .child(
                                    btn_primary(theme)
                                        .id("hf-search-btn")
                                        .on_click(cx.listener(|this, _ev, _win, cx| {
                                            this.search_hf_models(cx);
                                        }))
                                        .child(if app.models_busy {
                                            spinning_icon(
                                                "hf-search-spin",
                                                "loader-circle",
                                                13.0,
                                                theme.accent_fg,
                                            )
                                            .into_any_element()
                                        } else {
                                            icon("search", 13.0, theme.accent_fg)
                                        })
                                        .child(if app.models_busy {
                                            tr(lang, "Sucht …")
                                        } else {
                                            tr(lang, "Suchen")
                                        }),
                                ),
                        )
                        .when(
                            app.hf_searched && app.hf_results.is_empty() && !app.models_busy,
                            |d| {
                                d.child(
                                    div()
                                        .py(em(10.0))
                                        .text_size(em(12.0))
                                        .text_color(theme.subtle)
                                        .child(tr(
                                            lang,
                                            "Keine passenden Modelle auf Hugging Face gefunden.",
                                        )),
                                )
                            },
                        )
                        .children(app.hf_results.iter().take(15).map(|item| {
                            let repo = item["id"].as_str().unwrap_or_default().to_owned();
                            let downloads = item["downloads"].as_u64().unwrap_or(0);
                            let dl_repo = repo.clone();
                            div()
                                .w_full()
                                .px(em(10.0))
                                .py(em(8.0))
                                .rounded(theme.radius_sm)
                                .bg(theme.overlay)
                                .border_1()
                                .border_color(theme.border)
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(em(8.0))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .min_w_0()
                                        .child(
                                            div()
                                                .text_size(em(12.5))
                                                .text_color(theme.text)
                                                .truncate()
                                                .child(SharedString::from(repo.clone())),
                                        )
                                        .child(
                                            div()
                                                .text_size(em(11.0))
                                                .text_color(theme.subtle)
                                                .child(SharedString::from(format!(
                                                    "{downloads} Downloads"
                                                ))),
                                        ),
                                )
                                .child(
                                    btn(theme)
                                        .id(SharedString::from(format!("hf-dl-{repo}")))
                                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                                            this.download_hf_model(&dl_repo, cx);
                                        }))
                                        .child(icon("download", 13.0, theme.muted))
                                        .child("Laden"),
                                )
                        })),
                )
                .child(
                    section_card(theme)
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(em(7.0))
                                .child(icon("package", 14.0, theme.muted))
                                .child(
                                    div()
                                        .text_size(em(13.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.text)
                                        .child(SharedString::from(format!(
                                            "Installierte lokale Modelle ({})",
                                            app.local_models.len()
                                        ))),
                                ),
                        )
                        .when(app.local_models.is_empty(), |d| {
                            d.child(
                                div()
                                    .text_size(em(12.0))
                                    .text_color(theme.subtle)
                                    .child("Noch keine lokalen Modelle installiert."),
                            )
                        })
                        .children(app.local_models.iter().map(|m| {
                            let id = m["id"].as_str().unwrap_or_default().to_owned();
                            let name = m["name"]
                                .as_str()
                                .or_else(|| m["id"].as_str())
                                .unwrap_or("Modell")
                                .to_owned();
                            let kind = m["kind"].as_str().unwrap_or_default().to_owned();
                            let size_bytes = m["sizeBytes"].as_u64().unwrap_or(0);
                            let subtitle = if size_bytes > 0 {
                                let gb = size_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
                                if kind.is_empty() {
                                    format!("{gb:.2} GB")
                                } else {
                                    format!("{kind} · {gb:.2} GB")
                                }
                            } else {
                                kind
                            };
                            let del_id = id.clone();
                            div()
                                .w_full()
                                .px(em(10.0))
                                .py(em(8.0))
                                .rounded(theme.radius_sm)
                                .bg(theme.overlay)
                                .border_1()
                                .border_color(theme.border)
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(em(8.0))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .min_w_0()
                                        .child(
                                            div()
                                                .text_size(em(12.5))
                                                .text_color(theme.text)
                                                .truncate()
                                                .child(SharedString::from(name)),
                                        )
                                        .when(!subtitle.is_empty(), |col| {
                                            col.child(
                                                div()
                                                    .text_size(em(11.0))
                                                    .text_color(theme.subtle)
                                                    .child(SharedString::from(subtitle)),
                                            )
                                        }),
                                )
                                .child(
                                    btn_danger(theme)
                                        .id(SharedString::from(format!("loc-rm-{id}")))
                                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                                            this.delete_local_model(&del_id, cx);
                                        }))
                                        .child(icon("trash-2", 12.5, theme.bad))
                                        .child("Löschen"),
                                )
                        })),
                ),
        )
        .into_any_element()
}
