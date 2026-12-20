use crate::app::QuorumApp;
use crate::i18n::tr;
use crate::state::catalog::{
    all_models_for_provider, enabled_providers, model_display_label, provider_meta,
};
use crate::state::models::{ChatLimit, FallbackModel};
use crate::theme::{em, with_alpha};
use crate::ui::brand::provider_dot;
use crate::ui::icons::icon;
use crate::ui::motion::{backdrop_in, pop_in};
use crate::ui::primitives::{
    btn, btn_ghost, h_divider, icon_btn, icon_btn_danger, icon_for_btn, icon_for_danger_btn,
    island_float, section_eyebrow, toggle_pill_animated,
};
use gpui::{AnyElement, Context, FontWeight, SharedString, div, prelude::*};

pub fn render_fallback_dialog(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    if !app.fallback_dialog_open {
        return div().into_any_element();
    }
    let theme = &app.theme;
    let lang = app.lang;
    let global = app.fallback_scope_global;
    let active_session = app.store.active_session();
    let has_chat = active_session.is_some();
    let chat_overrides = active_session.is_some_and(|s| s.fallbacks.is_some());
    let chat_limit = active_session.and_then(|s| s.limit.clone());

    let list: Vec<FallbackModel> = if global {
        app.store.data.settings.fallbacks.clone()
    } else if let Some(sess) = active_session {
        sess.fallbacks
            .clone()
            .unwrap_or_else(|| app.store.data.settings.fallbacks.clone())
    } else {
        app.store.data.settings.fallbacks.clone()
    };

    let query = app
        .fallback_picker_search
        .read(cx)
        .text()
        .trim()
        .to_lowercase();
    let enabled = enabled_providers(
        &app.store.data.settings.provider_order,
        &app.store.data.settings.disabled_providers,
    );
    let mut candidates: Vec<(String, String, String)> = Vec::new();
    for pid in enabled {
        if !app.store.statuses.is_empty()
            && !app.store.statuses.get(pid).is_some_and(|st| st.installed)
        {
            continue;
        }
        let meta = provider_meta(pid);
        let custom = app
            .store
            .data
            .settings
            .custom_models
            .get(pid)
            .map(Vec::as_slice);
        let models = all_models_for_provider(pid, &app.store.statuses, custom);
        if models.is_empty() {
            let label = format!("{} (Standard)", meta.name);
            if query.is_empty() || label.to_lowercase().contains(&query) {
                candidates.push((pid.to_owned(), String::new(), label));
            }
            continue;
        }
        for m in models {
            if m.legacy.unwrap_or(false) && query.is_empty() {
                continue;
            }
            let mlabel = model_display_label(&m);
            let hay = format!("{} {} {}", meta.name, m.id, mlabel).to_lowercase();
            if query.is_empty() || hay.contains(&query) {
                candidates.push((pid.to_owned(), m.id, format!("{} · {mlabel}", meta.name)));
            }
        }
    }
    candidates.truncate(32);

    let limit_enabled = chat_limit.is_some();
    let active_limit = chat_limit.unwrap_or(ChatLimit {
        percent: 85.0,
        window: "any".to_owned(),
        action: "fallback".to_owned(),
    });

    backdrop_in(
        "fallback-dialog-bg",
        div()
            .id("fallback-dialog-backdrop")
            .absolute()
            .inset_0()
            .bg(with_alpha(theme.base, 0.58))
            .flex()
            .items_center()
            .justify_center()
            .p(em(20.0))
            .on_click(cx.listener(|this, _ev, _win, cx| {
                this.fallback_dialog_open = false;
                cx.notify();
            }))
            .child(pop_in(
                "fallback-dialog-card",
                island_float(theme)
                    .id("fallback-dialog-inner")
                    .w(em(520.0))
                    .max_w(gpui::relative(0.95))
                    .max_h(gpui::relative(0.86))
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
                                    .child(icon("life-buoy", 16.0, theme.accent))
                                    .child(
                                        div()
                                            .text_size(em(14.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(theme.text)
                                            .child(tr(lang, "Fallback & Nutzungslimit")),
                                    ),
                            )
                            .child(
                                icon_btn(theme, 26.0)
                                    .id("fallback-dialog-close")
                                    .on_click(cx.listener(|this, _ev, _win, cx| {
                                        this.fallback_dialog_open = false;
                                        cx.notify();
                                    }))
                                    .child(icon_for_btn("x", 14.0, theme)),
                            ),
                    )
                    .child(
                        div()
                            .id("fallback-dialog-scroll")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .p(em(16.0))
                            .flex()
                            .flex_col()
                            .gap(em(14.0))
                            .when(has_chat, |col| {
                                col.child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(em(6.0))
                                        .child(
                                            btn(theme)
                                                .id("fb-scope-chat")
                                                .bg(if !global {
                                                    theme.accent_soft
                                                } else {
                                                    theme.surface
                                                })
                                                .border_color(if !global {
                                                    theme.accent
                                                } else {
                                                    theme.border
                                                })
                                                .text_color(if !global {
                                                    theme.accent
                                                } else {
                                                    theme.muted
                                                })
                                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                                    this.fallback_scope_global = false;
                                                    cx.notify();
                                                }))
                                                .child(tr(lang, "Dieser Chat")),
                                        )
                                        .child(
                                            btn(theme)
                                                .id("fb-scope-global")
                                                .bg(if global {
                                                    theme.accent_soft
                                                } else {
                                                    theme.surface
                                                })
                                                .border_color(if global {
                                                    theme.accent
                                                } else {
                                                    theme.border
                                                })
                                                .text_color(if global {
                                                    theme.accent
                                                } else {
                                                    theme.muted
                                                })
                                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                                    this.fallback_scope_global = true;
                                                    cx.notify();
                                                }))
                                                .child(tr(lang, "Standard (Alle Chats)")),
                                        )
                                        .when(!global && chat_overrides, |row| {
                                            row.child(div().flex_1()).child(
                                                btn_ghost(theme)
                                                    .id("fb-reset-chat")
                                                    .text_size(em(11.5))
                                                    .text_color(theme.subtle)
                                                    .on_click(cx.listener(|this, _ev, _win, cx| {
                                                        this.reset_chat_fallbacks_to_global(cx);
                                                    }))
                                                    .child(tr(lang, "Standard übernehmen")),
                                            )
                                        }),
                                )
                            })
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(em(6.0))
                                    .child(section_eyebrow(
                                        theme,
                                        tr(lang, "FALLBACK-REIHENFOLGE BEI LIMIT-FEHLERN"),
                                    ))
                                    .when(list.is_empty(), |c| {
                                        c.child(
                                            div()
                                                .px(em(12.0))
                                                .py(em(10.0))
                                                .rounded(theme.radius_sm)
                                                .bg(theme.surface)
                                                .border_1()
                                                .border_color(theme.border)
                                                .text_size(em(12.0))
                                                .text_color(theme.subtle)
                                                .child(tr(
                                                    lang,
                                                    "Keine Fallback-Modelle konfiguriert. Wähle unten ein Modell aus.",
                                                )),
                                        )
                                    })
                                    .children(list.iter().enumerate().map(|(idx, fb)| {
                                        let len = list.len();
                                        let label = if !fb.model.is_empty() {
                                            format!(
                                                "{} · {}",
                                                provider_meta(&fb.provider).name,
                                                fb.model
                                            )
                                        } else {
                                            format!(
                                                "{} (Standard)",
                                                provider_meta(&fb.provider).name
                                            )
                                        };
                                        div()
                                            .px(em(10.0))
                                            .py(em(6.0))
                                            .rounded(theme.radius_sm)
                                            .bg(theme.surface)
                                            .border_1()
                                            .border_color(theme.border)
                                            .flex()
                                            .items_center()
                                            .gap(em(8.0))
                                            .child(
                                                div()
                                                    .w(em(18.0))
                                                    .text_size(em(11.0))
                                                    .text_color(theme.subtle)
                                                    .child(SharedString::from(format!("{}.", idx + 1))),
                                            )
                                            .child(provider_dot(&fb.provider, 7.0))
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .text_size(em(12.5))
                                                    .text_color(theme.text)
                                                    .truncate()
                                                    .child(SharedString::from(label)),
                                            )
                                            .when(idx > 0, |row| {
                                                row.child(
                                                    icon_btn(theme, 22.0)
                                                        .id(SharedString::from(format!("fb-up-{idx}")))
                                                        .on_click(cx.listener(
                                                            move |this, _ev, _win, cx| {
                                                                this.move_fallback_entry(
                                                                    global, idx, -1, cx,
                                                                );
                                                            },
                                                        ))
                                                        .child(icon_for_btn("chevron-up", 12.0, theme)),
                                                )
                                            })
                                            .when(idx + 1 < len, |row| {
                                                row.child(
                                                    icon_btn(theme, 22.0)
                                                        .id(SharedString::from(format!("fb-dn-{idx}")))
                                                        .on_click(cx.listener(
                                                            move |this, _ev, _win, cx| {
                                                                this.move_fallback_entry(
                                                                    global, idx, 1, cx,
                                                                );
                                                            },
                                                        ))
                                                        .child(icon_for_btn(
                                                            "chevron-down",
                                                            12.0,
                                                            theme,
                                                        )),
                                                )
                                            })
                                            .child(
                                                icon_btn_danger(theme, 22.0)
                                                    .id(SharedString::from(format!("fb-rm-{idx}")))
                                                    .on_click(cx.listener(
                                                        move |this, _ev, _win, cx| {
                                                            this.remove_fallback_entry(
                                                                global, idx, cx,
                                                            );
                                                        },
                                                    ))
                                                    .child(icon_for_danger_btn("x", 12.0, theme)),
                                            )
                                    })),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(em(6.0))
                                    .child(section_eyebrow(theme, tr(lang, "MODELL HINZUFÜGEN")))
                                    .child(app.fallback_picker_search.clone())
                                    .child(
                                        div()
                                            .id("fb-candidates-list")
                                            .max_h(em(168.0))
                                            .overflow_y_scroll()
                                            .rounded(theme.radius_sm)
                                            .border_1()
                                            .border_color(theme.border)
                                            .bg(with_alpha(theme.surface, 0.55))
                                            .p(em(4.0))
                                            .flex()
                                            .flex_col()
                                            .gap(em(2.0))
                                            .children(candidates.into_iter().enumerate().map(
                                                |(idx, (prov, mid, label))| {
                                                    let prov_click = prov.clone();
                                                    let mid_click = mid.clone();
                                                    div()
                                                        .id(SharedString::from(format!(
                                                            "fb-add-{idx}"
                                                        )))
                                                        .px(em(8.0))
                                                        .py(em(5.0))
                                                        .rounded(theme.radius_sm)
                                                        .flex()
                                                        .items_center()
                                                        .gap(em(7.0))
                                                        .cursor_pointer()
                                                        .hover(|s| s.bg(theme.hover))
                                                        .on_click(cx.listener(
                                                            move |this, _ev, _win, cx| {
                                                                this.add_fallback_entry(
                                                                    global,
                                                                    prov_click.clone(),
                                                                    mid_click.clone(),
                                                                    cx,
                                                                );
                                                            },
                                                        ))
                                                        .child(provider_dot(&prov, 6.5))
                                                        .child(
                                                            div()
                                                                .flex_1()
                                                                .min_w_0()
                                                                .text_size(em(12.0))
                                                                .text_color(theme.text)
                                                                .truncate()
                                                                .child(SharedString::from(label)),
                                                        )
                                                        .child(icon("plus", 12.0, theme.subtle))
                                                },
                                            )),
                                    ),
                            )
                            .when(has_chat && !global, |col| {
                                let lim_toggle = active_limit.clone();
                                let lim_minus = active_limit.clone();
                                let lim_plus = active_limit.clone();
                                let lim_win_any = active_limit.clone();
                                let lim_win_short = active_limit.clone();
                                let lim_win_weekly = active_limit.clone();
                                let lim_act_fb = active_limit.clone();
                                let lim_act_stop = active_limit.clone();
                                col.child(h_divider(theme))
                                    .child(section_eyebrow(
                                        theme,
                                        tr(lang, "PROAKTIVES NUTZUNGSLIMIT FÜR DIESEN CHAT"),
                                    ))
                                    .child(
                                        div()
                                            .id("fb-limit-toggle")
                                            .px(em(10.0))
                                            .py(em(8.0))
                                            .rounded(theme.radius_sm)
                                            .bg(theme.surface)
                                            .border_1()
                                            .border_color(theme.border)
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                                if limit_enabled {
                                                    this.set_active_chat_limit(None, cx);
                                                } else {
                                                    this.set_active_chat_limit(
                                                        Some(lim_toggle.clone()),
                                                        cx,
                                                    );
                                                }
                                            }))
                                            .child(
                                                div()
                                                    .text_size(em(12.5))
                                                    .text_color(theme.text)
                                                    .child(tr(lang, "Kontingent-Schwelle aktivieren")),
                                            )
                                            .child(toggle_pill_animated(
                                                "fb-limit-switch",
                                                theme,
                                                limit_enabled,
                                            )),
                                    )
                                    .when(limit_enabled, |c| {
                                        let presets = [25_u32, 50, 75, 85, 95, 100];
                                        let cur_pct = active_limit.percent.round() as u32;
                                        c.child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .justify_between()
                                                .gap(em(8.0))
                                                .child(
                                                    div()
                                                        .text_size(em(12.0))
                                                        .text_color(theme.muted)
                                                        .child(SharedString::from(format!(
                                                            "Grenze: {cur_pct}%"
                                                        ))),
                                                )
                                                .child(
                                                    div()
                                                        .flex()
                                                        .items_center()
                                                        .gap(em(4.0))
                                                        .child(
                                                            icon_btn(theme, 24.0)
                                                                .id("fb-lim-dec")
                                                                .on_click(cx.listener(
                                                                    move |this, _ev, _win, cx| {
                                                                        let mut next = lim_minus.clone();
                                                                        next.percent = (next.percent - 5.0)
                                                                            .clamp(5.0, 100.0);
                                                                        this.set_active_chat_limit(
                                                                            Some(next),
                                                                            cx,
                                                                        );
                                                                    },
                                                                ))
                                                                .child(icon_for_btn(
                                                                    "minus", 12.0, theme,
                                                                )),
                                                        )
                                                        .children(presets.into_iter().map(|pct| {
                                                            let mut next = active_limit.clone();
                                                            next.percent = f64::from(pct);
                                                            let active = cur_pct == pct;
                                                            btn(theme)
                                                                .id(SharedString::from(format!(
                                                                    "fb-pct-{pct}"
                                                                )))
                                                                .px(em(7.0))
                                                                .py(em(3.0))
                                                                .text_size(em(11.0))
                                                                .bg(if active {
                                                                    theme.accent_soft
                                                                } else {
                                                                    theme.surface
                                                                })
                                                                .border_color(if active {
                                                                    theme.accent
                                                                } else {
                                                                    theme.border
                                                                })
                                                                .on_click(cx.listener(
                                                                    move |this, _ev, _win, cx| {
                                                                        this.set_active_chat_limit(
                                                                            Some(next.clone()),
                                                                            cx,
                                                                        );
                                                                    },
                                                                ))
                                                                .child(SharedString::from(format!(
                                                                    "{pct}%"
                                                                )))
                                                        }))
                                                        .child(
                                                            icon_btn(theme, 24.0)
                                                                .id("fb-lim-inc")
                                                                .on_click(cx.listener(
                                                                    move |this, _ev, _win, cx| {
                                                                        let mut next = lim_plus.clone();
                                                                        next.percent = (next.percent + 5.0)
                                                                            .clamp(5.0, 100.0);
                                                                        this.set_active_chat_limit(
                                                                            Some(next),
                                                                            cx,
                                                                        );
                                                                    },
                                                                ))
                                                                .child(icon_for_btn(
                                                                    "plus", 12.0, theme,
                                                                )),
                                                        ),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .justify_between()
                                                .gap(em(8.0))
                                                .child(
                                                    div()
                                                        .text_size(em(12.0))
                                                        .text_color(theme.muted)
                                                        .child(tr(lang, "Zeitfenster")),
                                                )
                                                .child(
                                                    div()
                                                        .flex()
                                                        .items_center()
                                                        .gap(em(4.0))
                                                        .children([
                                                            ("any", "Beliebig", lim_win_any),
                                                            ("short", "Kurzzeit", lim_win_short),
                                                            ("weekly", "Wöchentlich", lim_win_weekly),
                                                        ]
                                                        .into_iter()
                                                        .map(|(wid, lbl, mut next)| {
                                                            let active = active_limit.window == wid;
                                                            next.window = wid.to_owned();
                                                            btn(theme)
                                                                .id(SharedString::from(format!(
                                                                    "fb-win-{wid}"
                                                                )))
                                                                .px(em(8.0))
                                                                .py(em(3.5))
                                                                .text_size(em(11.5))
                                                                .bg(if active {
                                                                    theme.accent_soft
                                                                } else {
                                                                    theme.surface
                                                                })
                                                                .border_color(if active {
                                                                    theme.accent
                                                                } else {
                                                                    theme.border
                                                                })
                                                                .on_click(cx.listener(
                                                                    move |this, _ev, _win, cx| {
                                                                        this.set_active_chat_limit(
                                                                            Some(next.clone()),
                                                                            cx,
                                                                        );
                                                                    },
                                                                ))
                                                                .child(tr(lang, lbl))
                                                        })),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .justify_between()
                                                .gap(em(8.0))
                                                .child(
                                                    div()
                                                        .text_size(em(12.0))
                                                        .text_color(theme.muted)
                                                        .child(tr(lang, "Aktion")),
                                                )
                                                .child(
                                                    div()
                                                        .flex()
                                                        .items_center()
                                                        .gap(em(4.0))
                                                        .children([
                                                            ("fallback", "Fallback nutzen", lim_act_fb),
                                                            ("stop", "Anhalten", lim_act_stop),
                                                        ]
                                                        .into_iter()
                                                        .map(|(aid, lbl, mut next)| {
                                                            let active = active_limit.action == aid;
                                                            next.action = aid.to_owned();
                                                            btn(theme)
                                                                .id(SharedString::from(format!(
                                                                    "fb-act-{aid}"
                                                                )))
                                                                .px(em(8.0))
                                                                .py(em(3.5))
                                                                .text_size(em(11.5))
                                                                .bg(if active {
                                                                    theme.accent_soft
                                                                } else {
                                                                    theme.surface
                                                                })
                                                                .border_color(if active {
                                                                    theme.accent
                                                                } else {
                                                                    theme.border
                                                                })
                                                                .on_click(cx.listener(
                                                                    move |this, _ev, _win, cx| {
                                                                        this.set_active_chat_limit(
                                                                            Some(next.clone()),
                                                                            cx,
                                                                        );
                                                                    },
                                                                ))
                                                                .child(tr(lang, lbl))
                                                        })),
                                                ),
                                        )
                                    })
                            }),
                    ),
            )),
    )
    .into_any_element()
}
