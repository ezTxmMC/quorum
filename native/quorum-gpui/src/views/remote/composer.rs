use super::chat::{RemoteComposerMeta, RemoteLimitEntry, RemoteModelEntry, RemoteProviderEntry};
use crate::app::QuorumApp;
use crate::i18n::{Lang, tr};
use crate::state::catalog::{effort_label, mode_icon, provider_meta};
use crate::state::store::{ToastTone, short_path};
use crate::state::usage::{fmt_compact_tokens, format_meter_label};
use crate::theme::{em, with_alpha};
use crate::ui::brand::{provider_color, provider_icon_name};
use crate::ui::icons::icon;
use crate::ui::motion::{
    SPRING_SNAPPY, chevron_spring, panel_slide_in, pulsing_dot, run_beam, smooth_scroll_y,
    spinning_icon, spring_phase,
};
use crate::ui::picker::short_provider_name;
use crate::ui::primitives::{
    anchored_above_popover, anchored_above_right_popover, animated_progress_bar, btn, btn_ghost,
    btn_primary, composer_shell, h_divider, icon_btn, icon_for_btn, island_float, section_eyebrow,
    simple_tooltip, status_dot, toggle_pill_animated,
};
use gpui::{AnimationExt, AnyElement, Context, FontWeight, SharedString, div, prelude::*, px};
use quorum_core::goal::{GoalState, GoalStatus};

pub(super) fn render_remote_composer_block(
    app: &QuorumApp,
    meta: &RemoteComposerMeta,
    centered: bool,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;
    let max_width = if centered {
        Some(theme.chat_width.centered_composer_max_em())
    } else {
        theme.chat_width.max_width_em()
    };
    let (chat_ico, chat_label) = match meta.chat_kind.as_str() {
        "text" => ("message-square", "Text"),
        "image" => ("image", "Bild"),
        "model" => ("box", "3D"),
        _ => ("code-2", "Coding"),
    };
    let mode_ico = mode_icon(&meta.mode_id);
    let active_speed_name = meta
        .current_speed
        .as_deref()
        .and_then(|sid| meta.speed_tiers.iter().find(|t| t.id == sid))
        .map(|t| t.name.as_str());
    let mut tune_parts: Vec<&str> = Vec::new();
    if !meta.efforts.is_empty() {
        let eff_txt = meta
            .current_effort
            .as_deref()
            .map_or("Auto", |val| effort_label(&meta.provider, val));
        tune_parts.push(eff_txt);
    }
    if let Some(speed_name) = active_speed_name {
        tune_parts.push(speed_name);
    }
    if meta.supports_ultracode && meta.ultracode {
        tune_parts.push("Ultracode");
    }
    let tune_label = if tune_parts.is_empty() {
        "Auto".to_owned()
    } else {
        tune_parts.join(" · ")
    };
    let tune_hot = active_speed_name.is_some() || (meta.supports_ultracode && meta.ultracode);
    let show_tune = meta.chat_kind != "image"
        && (!meta.efforts.is_empty() || !meta.speed_tiers.is_empty() || meta.supports_ultracode);
    let live_agents_bar = if !centered {
        render_remote_live_agent_island(app, meta)
    } else {
        None
    };

    div()
        .w_full()
        .when_some(max_width, |d, mw| d.max_w(em(mw)))
        .flex()
        .flex_col()
        .gap(em(6.0))
        .when(meta.compacting, |col| {
            col.child(
                div()
                    .w_full()
                    .px(em(12.0))
                    .py(em(7.0))
                    .rounded(theme.radius)
                    .bg(theme.accent_soft)
                    .border_1()
                    .border_color(with_alpha(theme.accent, 0.35))
                    .flex()
                    .items_center()
                    .gap(em(8.0))
                    .child(spinning_icon(
                        "rc-compacting-spin",
                        "loader-circle",
                        13.0,
                        theme.accent,
                    ))
                    .child(
                        div()
                            .text_size(em(12.0))
                            .text_color(theme.text)
                            .child(tr(lang, "Verlauf wird kompaktiert …")),
                    ),
            )
        })
        .when_some(meta.banner.as_ref(), |col, (kind, text)| {
            let sid_dismiss = meta.session_id.clone();
            let is_warn = matches!(kind.as_str(), "warn" | "warning" | "error" | "bad");
            let tone = if is_warn { theme.warn } else { theme.accent };
            let bg = if is_warn {
                theme.warn_soft
            } else {
                theme.accent_soft
            };
            col.child(
                div()
                    .w_full()
                    .px(em(12.0))
                    .py(em(7.0))
                    .rounded(theme.radius)
                    .bg(bg)
                    .border_1()
                    .border_color(with_alpha(tone, 0.35))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(em(8.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(em(7.0))
                            .flex_1()
                            .min_w_0()
                            .child(icon(
                                if is_warn { "triangle-alert" } else { "info" },
                                13.5,
                                tone,
                            ))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(em(12.0))
                                    .text_color(theme.text)
                                    .child(SharedString::from(text.clone())),
                            ),
                    )
                    .child(
                        icon_btn(theme, 22.0)
                            .id("rc-banner-dismiss")
                            .on_click(cx.listener(move |this, _ev, _win, _cx| {
                                this.send_remote_dismiss_banner(&sid_dismiss);
                            }))
                            .child(icon_for_btn("x", 11.5, theme)),
                    ),
            )
        })
        .when_some(live_agents_bar, |col, bar| col.child(bar))
        .when_some(meta.goal.as_ref(), |col, goal| {
            col.child(render_remote_goal_banner(app, &meta.session_id, goal, cx))
        })
        .child(
            composer_shell(theme)
                .relative()
                .w_full()
                .flex()
                .flex_col()
                .child(
                    div()
                        .w_full()
                        .px(em(16.0))
                        .pt(em(13.0))
                        .pb(em(6.0))
                        .child(app.remote_chat_input.clone()),
                )
                .child(
                    div()
                        .w_full()
                        .px(em(10.0))
                        .pt(em(2.0))
                        .pb(em(9.0))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(em(8.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap(em(4.0))
                                .child({
                                    let prov_col = provider_color(&meta.provider);
                                    div()
                                        .relative()
                                        .child(
                                            div()
                                                .id("rc-composer-model-btn")
                                                .px(em(9.0))
                                                .py(em(4.5))
                                                .rounded_full()
                                                .border_1()
                                                .border_color(if app.remote_ui.model_picker_open {
                                                    with_alpha(prov_col, 0.55)
                                                } else {
                                                    theme.border
                                                })
                                                .bg(if app.remote_ui.model_picker_open {
                                                    with_alpha(prov_col, 0.14)
                                                } else {
                                                    with_alpha(theme.surface, 0.72)
                                                })
                                                .flex()
                                                .items_center()
                                                .gap(em(6.0))
                                                .cursor_pointer()
                                                .hover(|s| {
                                                    s.bg(theme.hover)
                                                        .border_color(theme.border_strong)
                                                })
                                                .tooltip(simple_tooltip(
                                                    *theme,
                                                    tr(lang, "Modell wechseln"),
                                                    Some("Ctrl+M"),
                                                ))
                                                .on_click(cx.listener(|this, _ev, win, cx| {
                                                    this.toggle_remote_model_picker(win, cx);
                                                }))
                                                .child(icon(
                                                    provider_icon_name(&meta.provider),
                                                    12.5,
                                                    prov_col,
                                                ))
                                                .child(
                                                    div()
                                                        .max_w(em(172.0))
                                                        .text_size(em(12.0))
                                                        .font_weight(FontWeight::MEDIUM)
                                                        .text_color(theme.text)
                                                        .truncate()
                                                        .child(SharedString::from(
                                                            meta.model_label.clone(),
                                                        )),
                                                )
                                                .child(chevron_spring(
                                                    "rc-comp-model-chev",
                                                    app.remote_ui.model_picker_open,
                                                    12.0,
                                                    theme.subtle,
                                                )),
                                        )
                                        .when(app.remote_ui.model_picker_open, |anchor| {
                                            anchor.child(anchored_above_popover(
                                                "rc-model-picker-pop",
                                                render_remote_model_picker_card(app, meta, cx),
                                            ))
                                        })
                                })
                                .child({
                                    let running_now = meta.running;
                                    div()
                                        .relative()
                                        .child(
                                            btn_ghost(theme)
                                                .id("rc-composer-chatmode-btn")
                                                .px(em(7.5))
                                                .py(em(4.0))
                                                .rounded_full()
                                                .gap(em(4.5))
                                                .when(running_now, |d| d.opacity(0.5))
                                                .bg(if app.remote_ui.chat_mode_popover_open {
                                                    theme.hover
                                                } else {
                                                    gpui::transparent_black()
                                                })
                                                .on_click(cx.listener(
                                                    move |this, _ev, _win, cx| {
                                                        if running_now {
                                                            return;
                                                        }
                                                        let next =
                                                            !this.remote_ui.chat_mode_popover_open;
                                                        this.clear_composer_popover_flags();
                                                        this.remote_ui.chat_mode_popover_open =
                                                            next;
                                                        cx.notify();
                                                    },
                                                ))
                                                .child(icon(chat_ico, 13.0, theme.muted))
                                                .child(
                                                    div()
                                                        .text_size(em(11.5))
                                                        .text_color(theme.muted)
                                                        .child(chat_label),
                                                ),
                                        )
                                        .when(app.remote_ui.chat_mode_popover_open, |anchor| {
                                            anchor.child(anchored_above_popover(
                                                "rc-chat-mode-pop",
                                                render_remote_chat_mode_card(app, meta, cx),
                                            ))
                                        })
                                })
                                .when(
                                    meta.chat_kind == "coding" && !meta.modes.is_empty(),
                                    |row| {
                                        let is_full =
                                            meta.mode_id == "full" || meta.mode_id == "yolo";
                                        let tone = if is_full { theme.bad } else { theme.muted };
                                        row.child(
                                            div()
                                                .relative()
                                                .child(
                                                    btn_ghost(theme)
                                                        .id("rc-composer-mode-btn")
                                                        .px(em(7.5))
                                                        .py(em(4.0))
                                                        .rounded_full()
                                                        .gap(em(4.5))
                                                        .when(is_full, |d| {
                                                            d.border_1()
                                                                .border_color(with_alpha(
                                                                    theme.bad, 0.35,
                                                                ))
                                                                .bg(theme.bad_soft)
                                                        })
                                                        .when(
                                                            !is_full
                                                                && app.remote_ui.mode_popover_open,
                                                            |d| d.bg(theme.hover),
                                                        )
                                                        .on_click(cx.listener(
                                                            |this, _ev, _win, cx| {
                                                                let next = !this
                                                                    .remote_ui
                                                                    .mode_popover_open;
                                                                this.clear_composer_popover_flags();
                                                                this.remote_ui.mode_popover_open =
                                                                    next;
                                                                cx.notify();
                                                            },
                                                        ))
                                                        .child(icon(mode_ico, 13.0, tone))
                                                        .child(
                                                            div()
                                                                .text_size(em(11.5))
                                                                .text_color(tone)
                                                                .child(SharedString::from(
                                                                    meta.mode_label.clone(),
                                                                )),
                                                        ),
                                                )
                                                .when(app.remote_ui.mode_popover_open, |anchor| {
                                                    anchor.child(anchored_above_popover(
                                                        "rc-mode-choice-pop",
                                                        render_remote_mode_card(app, meta, cx),
                                                    ))
                                                }),
                                        )
                                    },
                                )
                                .when(show_tune, |row| {
                                    let is_custom = tune_hot || meta.current_effort.is_some();
                                    let tone = if is_custom { theme.accent } else { theme.muted };
                                    let tune_ico = if meta.supports_ultracode && meta.ultracode {
                                        "rocket"
                                    } else {
                                        "brain"
                                    };
                                    row.child(
                                        div()
                                            .relative()
                                            .child(
                                                btn_ghost(theme)
                                                    .id("rc-composer-effort-btn")
                                                    .px(em(7.5))
                                                    .py(em(4.0))
                                                    .rounded_full()
                                                    .gap(em(4.5))
                                                    .bg(if app.remote_ui.effort_popover_open {
                                                        theme.hover
                                                    } else if tune_hot {
                                                        theme.accent_soft
                                                    } else {
                                                        gpui::transparent_black()
                                                    })
                                                    .on_click(cx.listener(|this, _ev, _win, cx| {
                                                        let next =
                                                            !this.remote_ui.effort_popover_open;
                                                        this.clear_composer_popover_flags();
                                                        this.remote_ui.effort_popover_open = next;
                                                        cx.notify();
                                                    }))
                                                    .child(icon(tune_ico, 13.0, tone))
                                                    .child(
                                                        div()
                                                            .max_w(em(132.0))
                                                            .text_size(em(11.5))
                                                            .text_color(tone)
                                                            .truncate()
                                                            .child(SharedString::from(tune_label)),
                                                    ),
                                            )
                                            .when(app.remote_ui.effort_popover_open, |anchor| {
                                                anchor.child(anchored_above_popover(
                                                    "rc-tune-popover-pop",
                                                    render_remote_tune_card(app, meta, cx),
                                                ))
                                            }),
                                    )
                                })
                                .when(meta.chat_kind != "image", |row| {
                                    let active_goal =
                                        meta.goal.as_ref().filter(|g| g.status.is_active());
                                    let goal_hot =
                                        app.remote_ui.goal_mode_armed || active_goal.is_some();
                                    let goal_tone =
                                        if goal_hot { theme.accent } else { theme.muted };
                                    let goal_lbl = if let Some(g) = active_goal {
                                        Some(g.format_progress())
                                    } else if app.remote_ui.goal_mode_armed {
                                        Some(format!("{} ✓", tr(lang, "Ziel")))
                                    } else {
                                        None
                                    };
                                    row.child(
                                        div()
                                            .relative()
                                            .child(if let Some(lbl) = goal_lbl {
                                                btn_ghost(theme)
                                                    .id("rc-composer-goal-btn")
                                                    .px(em(7.5))
                                                    .py(em(4.0))
                                                    .rounded_full()
                                                    .gap(em(4.5))
                                                    .bg(theme.accent_soft)
                                                    .border_1()
                                                    .border_color(with_alpha(theme.accent, 0.35))
                                                    .tooltip(simple_tooltip(
                                                        *theme,
                                                        tr(lang, "Zielmodus umschalten (/goal)"),
                                                        None,
                                                    ))
                                                    .on_click(cx.listener(|this, _ev, _win, cx| {
                                                        let next =
                                                            !this.remote_ui.goal_popover_open;
                                                        this.clear_composer_popover_flags();
                                                        this.remote_ui.goal_popover_open = next;
                                                        cx.notify();
                                                    }))
                                                    .child(icon("flag", 12.5, goal_tone))
                                                    .child(
                                                        div()
                                                            .text_size(em(11.5))
                                                            .font_weight(FontWeight::MEDIUM)
                                                            .text_color(goal_tone)
                                                            .child(SharedString::from(lbl)),
                                                    )
                                                    .into_any_element()
                                            } else {
                                                icon_btn(theme, 28.0)
                                                    .id("rc-composer-goal-btn")
                                                    .rounded_full()
                                                    .bg(if app.remote_ui.goal_popover_open {
                                                        theme.hover
                                                    } else {
                                                        gpui::transparent_black()
                                                    })
                                                    .tooltip(simple_tooltip(
                                                        *theme,
                                                        tr(lang, "Zielmodus umschalten (/goal)"),
                                                        None,
                                                    ))
                                                    .on_click(cx.listener(|this, _ev, _win, cx| {
                                                        let next =
                                                            !this.remote_ui.goal_popover_open;
                                                        this.clear_composer_popover_flags();
                                                        this.remote_ui.goal_popover_open = next;
                                                        cx.notify();
                                                    }))
                                                    .child(icon_for_btn("flag", 13.5, theme))
                                                    .into_any_element()
                                            })
                                            .when(app.remote_ui.goal_popover_open, |anchor| {
                                                anchor.child(anchored_above_popover(
                                                    "rc-goal-popover-pop",
                                                    render_remote_goal_card(app, meta, cx),
                                                ))
                                            }),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .gap(em(4.0))
                                .when(app.remote_ui.composer_char_count >= 120, |row| {
                                    let est_tokens = (app.remote_ui.composer_char_count / 4).max(1);
                                    row.child(
                                        div()
                                            .px(em(4.0))
                                            .text_size(em(10.5))
                                            .text_color(theme.subtle)
                                            .child(SharedString::from(format!(
                                                "~{est_tokens} tok"
                                            ))),
                                    )
                                })
                                .when(
                                    app.store
                                        .data
                                        .settings
                                        .show_usage_in_composer
                                        .unwrap_or(true),
                                    |row| row.child(render_remote_usage_control(app, meta, cx)),
                                )
                                .when(meta.msg_count >= 4, |row| {
                                    let sid_compact = meta.session_id.clone();
                                    row.child(
                                        icon_btn(theme, 28.0)
                                            .id("rc-composer-compact-btn")
                                            .rounded_full()
                                            .tooltip(simple_tooltip(
                                                *theme,
                                                tr(lang, "Kontext kompaktieren"),
                                                None,
                                            ))
                                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                                this.send_remote_compact(&sid_compact);
                                                this.set_toast_tone(
                                                    "Kompaktierung auf Host gestartet.",
                                                    ToastTone::Info,
                                                    cx,
                                                );
                                            }))
                                            .child(icon_for_btn("fold-vertical", 13.5, theme)),
                                    )
                                })
                                .child(
                                    icon_btn(theme, 28.0)
                                        .id("rc-composer-options-btn")
                                        .rounded_full()
                                        .bg(if app.remote_ui.options_open {
                                            theme.active
                                        } else {
                                            gpui::transparent_black()
                                        })
                                        .tooltip(simple_tooltip(
                                            *theme,
                                            tr(lang, "Chat- & CLI-Optionen"),
                                            None,
                                        ))
                                        .on_click(cx.listener(|this, _ev, _win, cx| {
                                            this.toggle_remote_options(cx);
                                        }))
                                        .child(icon_for_btn("sliders-horizontal", 13.5, theme)),
                                )
                                .child(div().w(px(1.0)).h(em(16.0)).mx(em(2.0)).bg(theme.border))
                                .when(meta.running, |row| {
                                    let stop_sid = meta.session_id.clone();
                                    row.child(
                                        div()
                                            .id("rc-composer-stop-btn")
                                            .h(em(32.0))
                                            .w(em(32.0))
                                            .rounded_full()
                                            .bg(theme.bad_soft)
                                            .border_1()
                                            .border_color(with_alpha(theme.bad, 0.40))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .cursor_pointer()
                                            .tooltip(simple_tooltip(
                                                *theme,
                                                tr(lang, "Antwort stoppen"),
                                                Some("Esc"),
                                            ))
                                            .hover(|s| s.bg(with_alpha(theme.bad, 0.25)))
                                            .on_click(cx.listener(move |this, _ev, _win, _cx| {
                                                this.send_remote_stop(&stop_sid);
                                            }))
                                            .child(icon("square", 12.5, theme.bad)),
                                    )
                                })
                                .when(
                                    meta.running && meta.supports_direct && meta.can_send,
                                    |row| {
                                        row.child(
                                            icon_btn(theme, 28.0)
                                                .id("rc-composer-queue-btn")
                                                .rounded_full()
                                                .tooltip(simple_tooltip(
                                                    *theme,
                                                    tr(lang, "In Warteschlange einreihen"),
                                                    Some("Alt+Enter"),
                                                ))
                                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                                    this.send_remote_chat_prompt_with_mode(
                                                        true, cx,
                                                    );
                                                }))
                                                .child(icon_for_btn("list-plus", 14.0, theme)),
                                        )
                                    },
                                )
                                .child(
                                    div()
                                        .id("rc-composer-send-btn")
                                        .h(em(32.0))
                                        .w(em(32.0))
                                        .rounded_full()
                                        .bg(theme.accent)
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .tooltip(simple_tooltip(
                                            *theme,
                                            if meta.running && meta.supports_direct {
                                                tr(lang, "Direkt senden")
                                            } else if meta.running {
                                                tr(lang, "In Warteschlange")
                                            } else {
                                                tr(lang, "Senden")
                                            },
                                            Some("Enter"),
                                        ))
                                        .when(meta.can_send, |d| d.hover(|s| s.opacity(0.92)))
                                        .on_click(cx.listener(|this, _ev, _win, cx| {
                                            this.send_remote_chat_prompt(cx);
                                        }))
                                        .child(icon(
                                            if meta.running && meta.supports_direct {
                                                "send"
                                            } else if meta.running {
                                                "plus"
                                            } else {
                                                "arrow-up"
                                            },
                                            15.5,
                                            theme.accent_fg,
                                        ))
                                        .with_spring(
                                            "rc-composer-send-wake",
                                            spring_phase(SPRING_SNAPPY, meta.can_send),
                                            |el, phase| {
                                                let alpha =
                                                    phase.interpolate_clamped(0.38_f32, 1.0_f32);
                                                el.opacity(alpha)
                                            },
                                        ),
                                ),
                        ),
                )
                .when(meta.running, |d| {
                    d.child(run_beam(
                        "rc-composer-run-beam",
                        theme.accent,
                        theme.radius_composer_px,
                    ))
                }),
        )
        .into_any_element()
}

fn render_remote_live_agent_island(
    app: &QuorumApp,
    meta: &RemoteComposerMeta,
) -> Option<AnyElement> {
    let summary = meta.agents.as_ref()?;
    let has_live = summary.active_count > 0 || (summary.is_swarm && summary.waiting_count > 0);
    if !has_live {
        return None;
    }
    let theme = &app.theme;
    let heading = summary.swarm_title.clone().unwrap_or_else(|| {
        if summary.is_swarm {
            "Antigravity Swarm".to_owned()
        } else {
            "Aktive Agenten".to_owned()
        }
    });
    let active_items: Vec<_> = summary
        .items
        .iter()
        .filter(|i| i.active || i.waiting)
        .collect();
    let overflow = active_items.len().saturating_sub(5);

    Some(
        div()
            .w_full()
            .px(em(11.0))
            .py(em(7.0))
            .rounded(theme.radius)
            .bg(with_alpha(theme.surface, 0.92))
            .border_1()
            .border_color(if summary.active_count > 0 {
                with_alpha(theme.accent, 0.38)
            } else {
                theme.border_strong
            })
            .flex()
            .items_center()
            .flex_wrap()
            .gap(em(6.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(em(5.0))
                    .when(summary.active_count > 0, |r| {
                        r.child(pulsing_dot("rc-live-agent-dot", theme.accent, em(6.5)))
                    })
                    .child(icon(
                        if summary.is_swarm { "network" } else { "bot" },
                        13.0,
                        theme.accent,
                    ))
                    .child(
                        div()
                            .text_size(em(11.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text)
                            .child(SharedString::from(heading)),
                    ),
            )
            .children(active_items.into_iter().take(5).map(|item| {
                let tone = if item.active {
                    theme.accent
                } else {
                    theme.warn
                };
                let bg = if item.active {
                    theme.accent_soft
                } else {
                    theme.warn_soft
                };
                div()
                    .px(em(7.0))
                    .py(em(2.5))
                    .rounded_full()
                    .bg(bg)
                    .border_1()
                    .border_color(with_alpha(tone, 0.3))
                    .flex()
                    .items_center()
                    .gap(em(4.0))
                    .text_size(em(10.5))
                    .text_color(tone)
                    .child(SharedString::from(item.name.clone()))
                    .child(
                        div()
                            .text_size(em(9.5))
                            .text_color(with_alpha(tone, 0.8))
                            .child(SharedString::from(format!("· {}", item.status))),
                    )
            }))
            .when(overflow > 0, |row| {
                row.child(
                    div()
                        .text_size(em(10.5))
                        .text_color(theme.subtle)
                        .child(SharedString::from(format!("+{overflow} weitere"))),
                )
            })
            .into_any_element(),
    )
}

fn render_remote_goal_banner(
    app: &QuorumApp,
    session_id: &str,
    goal: &GoalState,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;
    let accent_color = match goal.status {
        GoalStatus::Active => theme.accent,
        GoalStatus::Achieved => theme.ok,
        GoalStatus::Failed => theme.bad,
        GoalStatus::Stopped | GoalStatus::Blocked | GoalStatus::MaxReached => theme.warn,
    };
    let status_badge = if goal.status.is_active() {
        format!("{} · {}", tr(lang, "Ziel"), goal.format_progress())
    } else {
        format!(
            "{} · {} ({})",
            tr(lang, "Ziel"),
            goal.status.label_de(),
            goal.format_progress()
        )
    };
    let sid_stop = session_id.to_owned();
    let sid_resume = session_id.to_owned();
    let sid_clear = session_id.to_owned();

    let status_icon: AnyElement = if goal.status.is_active() {
        pulsing_dot("rc-goal-active-dot", theme.accent, em(7.5)).into_any_element()
    } else if goal.status == GoalStatus::Achieved {
        icon("circle-check", 14.0, theme.ok)
    } else {
        icon("flag", 13.0, accent_color)
    };

    island_float(theme)
        .w_full()
        .px(em(12.0))
        .py(em(7.5))
        .rounded(theme.radius)
        .border_color(with_alpha(accent_color, 0.42))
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
                        .gap(em(7.0))
                        .min_w_0()
                        .child(status_icon)
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_size(em(11.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(accent_color)
                                .child(SharedString::from(status_badge)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(em(12.0))
                                .text_color(theme.text)
                                .truncate()
                                .child(SharedString::from(goal.objective.clone())),
                        )
                        .when_some(goal.verify_cmd.clone(), |row, cmd| {
                            row.child(
                                div()
                                    .flex_shrink_0()
                                    .max_w(em(180.0))
                                    .px(em(6.0))
                                    .py(em(1.5))
                                    .rounded(theme.radius_sm)
                                    .bg(theme.surface)
                                    .border_1()
                                    .border_color(theme.border)
                                    .font_family("JetBrains Mono")
                                    .text_size(em(10.0))
                                    .text_color(theme.subtle)
                                    .truncate()
                                    .child(SharedString::from(format!("✓ {cmd}"))),
                            )
                        }),
                )
                .when_some(goal.last_note.clone(), |col, note| {
                    col.child(
                        div()
                            .text_size(em(11.0))
                            .text_color(theme.subtle)
                            .truncate()
                            .child(SharedString::from(note)),
                    )
                }),
        )
        .child(
            div()
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap(em(5.0))
                .when(goal.status.is_active(), |row| {
                    row.child(
                        btn_ghost(theme)
                            .id("rc-goal-banner-stop")
                            .px(em(8.0))
                            .py(em(3.5))
                            .gap(em(4.0))
                            .bg(theme.bad_soft)
                            .text_color(theme.bad)
                            .on_click(cx.listener(move |this, _ev, _win, _cx| {
                                this.send_remote_goal_action(&sid_stop, "stop_goal");
                            }))
                            .child(icon("square", 11.0, theme.bad))
                            .child(div().text_size(em(11.5)).child(tr(lang, "Stoppen"))),
                    )
                })
                .when(
                    !goal.status.is_active() && goal.status != GoalStatus::Achieved,
                    |row| {
                        row.child(
                            btn_ghost(theme)
                                .id("rc-goal-banner-resume")
                                .px(em(8.0))
                                .py(em(3.5))
                                .gap(em(4.0))
                                .bg(theme.accent_soft)
                                .text_color(theme.accent)
                                .on_click(cx.listener(move |this, _ev, _win, _cx| {
                                    this.send_remote_goal_action(&sid_resume, "resume_goal");
                                }))
                                .child(icon("play", 11.0, theme.accent))
                                .child(div().text_size(em(11.5)).child(tr(lang, "Fortsetzen"))),
                        )
                    },
                )
                .when(!goal.status.is_active(), |row| {
                    row.child(
                        icon_btn(theme, 24.0)
                            .id("rc-goal-banner-clear")
                            .tooltip(simple_tooltip(*theme, tr(lang, "Ausblenden"), None))
                            .on_click(cx.listener(move |this, _ev, _win, _cx| {
                                this.send_remote_goal_action(&sid_clear, "clear_goal");
                            }))
                            .child(icon_for_btn("x", 12.5, theme)),
                    )
                }),
        )
        .into_any_element()
}

fn render_remote_model_picker_card(
    app: &QuorumApp,
    meta: &RemoteComposerMeta,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;
    let want_image = meta.chat_kind == "image";
    let raw_query = app.remote_ui.model_picker_search.read(cx).text().to_owned();
    let needle = raw_query.trim().to_lowercase();
    let query_tokens: Vec<&str> = needle.split_whitespace().collect();

    let providers: Vec<(&RemoteProviderEntry, Vec<&RemoteModelEntry>)> = meta
        .providers
        .iter()
        .filter_map(|prov| {
            let matching_models: Vec<&RemoteModelEntry> = prov
                .models
                .iter()
                .filter(|m| {
                    let is_img = m.image || m.image_engine.is_some();
                    if want_image != is_img {
                        return false;
                    }
                    if query_tokens.is_empty() {
                        return true;
                    }
                    let hay = format!(
                        "{} {} {} {} {}",
                        prov.name,
                        prov.vendor,
                        m.id,
                        m.label,
                        m.group.as_deref().unwrap_or("")
                    )
                    .to_lowercase();
                    query_tokens.iter().all(|tok| hay.contains(tok))
                })
                .collect();
            if want_image && matching_models.is_empty() {
                return None;
            }
            if !needle.is_empty() && matching_models.is_empty() {
                return None;
            }
            Some((prov, matching_models))
        })
        .collect();

    let tabbed = needle.is_empty() && providers.len() > 1;
    let selected_provider = providers
        .iter()
        .find(|(p, _)| p.id == app.remote_ui.model_picker_provider)
        .or_else(|| providers.iter().find(|(p, _)| p.id == meta.provider))
        .or_else(|| providers.first())
        .map(|(p, _)| p.id.as_str());
    let visible: Vec<_> = if tabbed {
        providers
            .iter()
            .filter(|(p, _)| Some(p.id.as_str()) == selected_provider)
            .collect()
    } else {
        providers.iter().collect()
    };
    let show_provider_inline = !needle.is_empty() && providers.len() > 1;

    island_float(theme)
        .id("rc-model-picker-dialog")
        .w(em(336.0))
        .max_w(gpui::relative(0.92))
        .rounded(theme.radius)
        .flex()
        .flex_col()
        .overflow_hidden()
        .child(
            div()
                .w_full()
                .flex()
                .items_center()
                .gap(em(7.0))
                .px(em(10.0))
                .py(em(6.0))
                .border_b_1()
                .border_color(theme.border)
                .child(icon("search", 13.0, theme.subtle))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(app.remote_ui.model_picker_search.clone()),
                )
                .when(!raw_query.is_empty(), |row| {
                    row.child(
                        icon_btn(theme, 20.0)
                            .id("rc-picker-clear-search")
                            .on_click(cx.listener(|this, _ev, _win, cx| {
                                this.remote_ui
                                    .model_picker_search
                                    .update(cx, |i, cx| i.clear(cx));
                                cx.notify();
                            }))
                            .child(icon("x", 11.5, theme.subtle)),
                    )
                }),
        )
        .when(tabbed, |card| {
            card.child(
                div()
                    .w_full()
                    .px(em(8.0))
                    .py(em(6.0))
                    .bg(with_alpha(theme.surface, 0.42))
                    .border_b_1()
                    .border_color(theme.border)
                    .flex()
                    .flex_wrap()
                    .gap(em(4.0))
                    .children(providers.iter().map(|(prov, _)| {
                        let pid = prov.id.clone();
                        let pid_click = pid.clone();
                        let color = provider_color(&pid);
                        let selected = Some(pid.as_str()) == selected_provider;
                        let owns_current = pid == meta.provider;
                        let tip = format!("{} · {}", prov.name, prov.vendor);

                        div()
                            .id(SharedString::from(format!("rc-pick-prov-{pid}")))
                            .px(em(8.0))
                            .py(em(4.0))
                            .rounded_full()
                            .border_1()
                            .border_color(if selected {
                                with_alpha(color, 0.55)
                            } else {
                                with_alpha(theme.border, 0.7)
                            })
                            .bg(if selected {
                                with_alpha(color, 0.16)
                            } else {
                                with_alpha(theme.base, 0.35)
                            })
                            .flex()
                            .items_center()
                            .gap(em(5.0))
                            .cursor_pointer()
                            .when(!prov.installed, |d| d.opacity(0.55))
                            .when(!selected, |d| {
                                d.hover(|s| s.bg(theme.hover).border_color(theme.border_strong))
                            })
                            .tooltip(simple_tooltip(*theme, tip, None))
                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                this.remote_ui.model_picker_provider = pid_click.clone();
                                cx.notify();
                            }))
                            .child(icon(
                                provider_icon_name(&pid),
                                11.5,
                                if selected {
                                    color
                                } else {
                                    with_alpha(color, 0.85)
                                },
                            ))
                            .child(
                                div()
                                    .text_size(em(11.5))
                                    .font_weight(if selected {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::MEDIUM
                                    })
                                    .text_color(if selected { theme.text } else { theme.muted })
                                    .child(short_provider_name(&pid)),
                            )
                            .when(owns_current && !selected, |pill| {
                                pill.child(status_dot(color, em(4.5)))
                            })
                    })),
            )
        })
        .child(
            smooth_scroll_y("rc-picker-model-list")
                .w_full()
                .max_h(em(264.0))
                .p(em(5.0))
                .flex()
                .flex_col()
                .gap(em(2.0))
                .when(visible.is_empty(), |list| {
                    list.child(
                        div()
                            .w_full()
                            .px(em(14.0))
                            .py(em(20.0))
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(em(6.0))
                            .child(div().text_size(em(12.0)).text_color(theme.muted).child(
                                if needle.is_empty() {
                                    tr(lang, "Keine aktiven Anbieter verfügbar.")
                                } else {
                                    tr(lang, "Keine Modelle gefunden")
                                },
                            )),
                    )
                })
                .children(visible.into_iter().flat_map(|(prov, models)| {
                    let sid = meta.session_id.clone();
                    let active_prov = meta.provider.clone();
                    let active_model = meta.model_id.clone();
                    let active_img = meta.image_engine.clone();
                    let prov_id = prov.id.clone();
                    let prov_col = provider_color(&prov_id);

                    let mut rows: Vec<AnyElement> = Vec::new();
                    if models.is_empty() {
                        let sid_p = sid.clone();
                        let pid_p = prov_id.clone();
                        let is_active = prov_id == active_prov;
                        rows.push(
                            div()
                                .id(SharedString::from(format!("rc-pick-default-{prov_id}")))
                                .w_full()
                                .px(em(9.0))
                                .py(em(7.0))
                                .rounded(theme.radius_sm)
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(em(8.0))
                                .cursor_pointer()
                                .bg(if is_active {
                                    theme.active
                                } else {
                                    gpui::transparent_black()
                                })
                                .hover(|s| s.bg(theme.hover))
                                .on_click(cx.listener(move |this, _ev, win, cx| {
                                    this.send_remote_set_model_full(&sid_p, &pid_p, "", None);
                                    this.remote_ui.model_picker_open = false;
                                    this.focus_composer(win, cx);
                                    cx.notify();
                                }))
                                .child(
                                    div().text_size(em(12.5)).text_color(theme.text).child(
                                        SharedString::from(format!("{} (Standard)", prov.name)),
                                    ),
                                )
                                .when(is_active, |r| r.child(icon("check", 14.0, theme.accent)))
                                .into_any_element(),
                        );
                        return rows;
                    }

                    let mut last_group: Option<&str> = None;
                    for model in models {
                        let grp = model.group.as_deref().unwrap_or("");
                        if !show_provider_inline && !grp.is_empty() && last_group != Some(grp) {
                            last_group = Some(grp);
                            let grp_title = match grp {
                                "opencode" => "OpenCode Zen",
                                "Custom" => "Eigene Modelle",
                                "__images__" => "Bildgenerierung",
                                other => other,
                            };
                            rows.push(
                                div()
                                    .px(em(8.0))
                                    .pt(em(6.0))
                                    .pb(em(2.0))
                                    .text_size(em(10.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(theme.subtle)
                                    .child(SharedString::from(grp_title.to_owned()))
                                    .into_any_element(),
                            );
                        }
                        let is_active = prov_id == active_prov
                            && (active_model.as_deref() == Some(model.id.as_str())
                                || (model.image_engine.is_some()
                                    && active_img == model.image_engine));
                        let sid_m = sid.clone();
                        let pid_m = prov_id.clone();
                        let mid_m = model.id.clone();
                        let img_m = model.image_engine.clone();
                        rows.push(
                            div()
                                .id(SharedString::from(format!(
                                    "rc-pick-m-{prov_id}-{}",
                                    model.id
                                )))
                                .w_full()
                                .px(em(9.0))
                                .py(em(6.5))
                                .rounded(theme.radius_sm)
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(em(8.0))
                                .cursor_pointer()
                                .bg(if is_active {
                                    theme.active
                                } else {
                                    gpui::transparent_black()
                                })
                                .hover(|s| s.bg(theme.hover))
                                .on_click(cx.listener(move |this, _ev, win, cx| {
                                    this.send_remote_set_model_full(
                                        &sid_m,
                                        &pid_m,
                                        &mid_m,
                                        img_m.as_deref(),
                                    );
                                    this.remote_ui.model_picker_open = false;
                                    this.focus_composer(win, cx);
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(em(7.0))
                                        .min_w_0()
                                        .flex_1()
                                        .when(show_provider_inline, |r| {
                                            r.child(icon(
                                                provider_icon_name(&prov_id),
                                                11.5,
                                                prov_col,
                                            ))
                                        })
                                        .child(
                                            div()
                                                .text_size(em(12.5))
                                                .font_weight(if is_active {
                                                    FontWeight::MEDIUM
                                                } else {
                                                    FontWeight::NORMAL
                                                })
                                                .text_color(theme.text)
                                                .truncate()
                                                .child(SharedString::from(model.label.clone())),
                                        ),
                                )
                                .when(is_active, |r| r.child(icon("check", 14.0, theme.accent)))
                                .into_any_element(),
                        );
                    }
                    rows
                })),
        )
        .into_any_element()
}

fn render_remote_chat_mode_card(
    app: &QuorumApp,
    meta: &RemoteComposerMeta,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let items = [
        (
            "text",
            "message-square",
            "Text",
            "Nur Gespräch ohne Projektzugriff",
        ),
        (
            "coding",
            "code-2",
            "Coding",
            "Mit Dateien, Shell und Werkzeugen",
        ),
        (
            "image",
            "image",
            "Bildgenerierung",
            "Bilder erzeugen und bearbeiten",
        ),
        (
            "model",
            "box",
            "Modellgenerierung",
            "3D-Modelle erstellen und iterieren",
        ),
    ];

    island_float(theme)
        .w(em(296.0))
        .p(em(5.0))
        .rounded(theme.radius)
        .flex()
        .flex_col()
        .gap(em(2.0))
        .children(items.into_iter().map(|(id, ico, label, hint)| {
            let selected = id == meta.chat_kind;
            let sid = meta.session_id.clone();
            div()
                .id(SharedString::from(format!("rc-chatkind-{id}")))
                .w_full()
                .px(em(10.0))
                .py(em(8.0))
                .rounded(theme.radius_sm)
                .flex()
                .items_center()
                .justify_between()
                .gap(em(10.0))
                .cursor_pointer()
                .bg(if selected {
                    theme.active
                } else {
                    gpui::transparent_black()
                })
                .hover(|s| s.bg(theme.hover))
                .on_click(cx.listener(move |this, _ev, _win, cx| {
                    this.send_remote_set_chat_mode(&sid, id);
                    this.remote_ui.chat_mode_popover_open = false;
                    cx.notify();
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(em(10.0))
                        .min_w_0()
                        .flex_1()
                        .child(icon(ico, 16.0, theme.muted))
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_size(em(12.5))
                                        .text_color(theme.text)
                                        .child(label),
                                )
                                .child(
                                    div()
                                        .text_size(em(11.0))
                                        .text_color(theme.subtle)
                                        .child(hint),
                                ),
                        ),
                )
                .when(selected, |row| row.child(icon("check", 14.0, theme.accent)))
        }))
        .into_any_element()
}

fn render_remote_mode_card(
    app: &QuorumApp,
    meta: &RemoteComposerMeta,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let sid = meta.session_id.clone();

    island_float(theme)
        .w(em(288.0))
        .p(em(5.0))
        .rounded(theme.radius)
        .flex()
        .flex_col()
        .gap(em(1.0))
        .child(
            section_eyebrow(theme, tr(app.lang, "BERECHTIGUNGEN FÜR DIESEN CHAT"))
                .px(em(10.0))
                .pt(em(6.0))
                .pb(em(4.0)),
        )
        .children(meta.modes.iter().map(|choice| {
            let selected = choice.id == meta.mode_id;
            let sid_click = sid.clone();
            let cid = choice.id.clone();
            let ico_color = if cid == "full" || cid == "yolo" {
                theme.bad
            } else {
                theme.muted
            };
            div()
                .id(SharedString::from(format!("rc-mode-choice-{cid}")))
                .w_full()
                .px(em(10.0))
                .py(em(6.5))
                .rounded(theme.radius_sm)
                .flex()
                .items_start()
                .justify_between()
                .gap(em(10.0))
                .cursor_pointer()
                .bg(if selected {
                    theme.active
                } else {
                    gpui::transparent_black()
                })
                .hover(|s| s.bg(theme.hover))
                .on_click(cx.listener(move |this, _ev, _win, cx| {
                    this.send_remote_set_permission_mode(&sid_click, &cid);
                    this.remote_ui.mode_popover_open = false;
                    cx.notify();
                }))
                .child(
                    div()
                        .pt(em(2.0))
                        .child(icon(mode_icon(&choice.id), 15.0, ico_color)),
                )
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_size(em(12.5))
                                .text_color(theme.text)
                                .child(SharedString::from(choice.label.clone())),
                        )
                        .when(!choice.hint.is_empty(), |col| {
                            col.child(
                                div()
                                    .text_size(em(11.0))
                                    .text_color(theme.subtle)
                                    .child(SharedString::from(choice.hint.clone())),
                            )
                        }),
                )
                .when(selected, |row| {
                    row.child(div().pt(em(2.0)).child(icon("check", 14.0, theme.accent)))
                })
        }))
        .child(div().my(em(4.0)).child(h_divider(theme)))
        .child(
            div()
                .id("rc-mode-open-options")
                .w_full()
                .px(em(10.0))
                .py(em(6.5))
                .rounded(theme.radius_sm)
                .flex()
                .items_center()
                .gap(em(8.0))
                .cursor_pointer()
                .text_color(theme.muted)
                .hover(|s| s.bg(theme.hover).text_color(theme.text))
                .on_click(cx.listener(|this, _ev, _win, cx| {
                    this.remote_ui.mode_popover_open = false;
                    this.remote_ui.options_open = true;
                    this.sync_remote_inputs_from_active(cx);
                    cx.notify();
                }))
                .child(icon("sliders-horizontal", 14.0, theme.muted))
                .child(div().text_size(em(12.5)).child("Weitere CLI-Optionen …")),
        )
        .into_any_element()
}

fn render_remote_tune_card(
    app: &QuorumApp,
    meta: &RemoteComposerMeta,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let has_efforts = !meta.efforts.is_empty();
    let has_speeds = !meta.speed_tiers.is_empty();
    let close_on_effort = !has_speeds && !meta.supports_ultracode;

    let mut effort_entries: Vec<Option<String>> = Vec::with_capacity(meta.efforts.len() + 1);
    effort_entries.push(None);
    for eff in &meta.efforts {
        effort_entries.push(Some(eff.clone()));
    }

    let mut speed_entries: Vec<(Option<String>, String)> =
        Vec::with_capacity(meta.speed_tiers.len() + 1);
    speed_entries.push((None, "Standard".to_owned()));
    for tier in &meta.speed_tiers {
        speed_entries.push((Some(tier.id.clone()), tier.name.clone()));
    }

    island_float(theme)
        .w(em(256.0))
        .p(em(5.0))
        .rounded(theme.radius)
        .flex()
        .flex_col()
        .gap(em(1.0))
        .when(has_efforts, |col| {
            col.child(
                div()
                    .px(em(10.0))
                    .pt(em(6.0))
                    .pb(em(4.0))
                    .text_size(em(10.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.subtle)
                    .child("DENKTIEFE"),
            )
            .children(effort_entries.into_iter().map(|entry| {
                let selected = meta.current_effort == entry;
                let key = entry.as_deref().unwrap_or("auto");
                let label = entry
                    .as_deref()
                    .map_or("Auto", |val| effort_label(&meta.provider, val));
                let sid = meta.session_id.clone();
                let next_val = entry.clone().unwrap_or_default();
                div()
                    .id(SharedString::from(format!("rc-eff-choice-{key}")))
                    .w_full()
                    .px(em(10.0))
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
                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                        this.send_remote_set_effort(&sid, &next_val);
                        if close_on_effort {
                            this.remote_ui.effort_popover_open = false;
                        }
                        cx.notify();
                    }))
                    .child(
                        div()
                            .text_size(em(12.5))
                            .text_color(theme.text)
                            .child(label),
                    )
                    .when(selected, |row| row.child(icon("check", 14.0, theme.accent)))
            }))
        })
        .when(has_speeds, |col| {
            col.when(has_efforts, |d| {
                d.child(div().my(em(4.0)).child(h_divider(theme)))
            })
            .child(
                div()
                    .px(em(10.0))
                    .pt(em(6.0))
                    .pb(em(4.0))
                    .text_size(em(10.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.subtle)
                    .child("GESCHWINDIGKEIT"),
            )
            .children(speed_entries.into_iter().map(|(tier_id, tier_name)| {
                let selected = meta.current_speed == tier_id;
                let key = tier_id.as_deref().unwrap_or("std");
                let sid = meta.session_id.clone();
                let next_val = tier_id.clone().unwrap_or_default();
                div()
                    .id(SharedString::from(format!("rc-speed-choice-{key}")))
                    .w_full()
                    .px(em(10.0))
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
                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                        this.send_remote_set_speed(&sid, &next_val);
                        cx.notify();
                    }))
                    .child(
                        div()
                            .text_size(em(12.5))
                            .text_color(theme.text)
                            .child(SharedString::from(tier_name)),
                    )
                    .when(selected, |row| row.child(icon("check", 14.0, theme.accent)))
            }))
        })
        .when(meta.supports_ultracode, |col| {
            let sid = meta.session_id.clone();
            let next_ultra = !meta.ultracode;
            col.when(has_efforts || has_speeds, |d| {
                d.child(div().my(em(4.0)).child(h_divider(theme)))
            })
            .child(
                div()
                    .id("rc-tune-ultracode-toggle")
                    .w_full()
                    .px(em(10.0))
                    .py(em(8.0))
                    .rounded(theme.radius_sm)
                    .flex()
                    .items_center()
                    .gap(em(10.0))
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.hover))
                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                        this.send_remote_set_ultracode(&sid, next_ultra);
                        cx.notify();
                    }))
                    .child(icon(
                        "rocket",
                        15.0,
                        if meta.ultracode {
                            theme.accent
                        } else {
                            theme.muted
                        },
                    ))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(em(12.5))
                                    .text_color(theme.text)
                                    .child("Ultracode"),
                            )
                            .child(
                                div()
                                    .text_size(em(11.0))
                                    .text_color(theme.subtle)
                                    .child("Claude Code orchestriert selbst mehrere Agenten"),
                            ),
                    )
                    .child(toggle_pill_animated(
                        "rc-tune-ultracode-switch",
                        theme,
                        meta.ultracode,
                    )),
            )
        })
        .into_any_element()
}

fn render_remote_goal_card(
    app: &QuorumApp,
    meta: &RemoteComposerMeta,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;
    let max_choices: &[(u32, &str)] = &[(5, "5"), (12, "12"), (25, "25"), (50, "50"), (0, "∞")];
    let active_sid = meta.session_id.clone();

    island_float(theme)
        .id("rc-goal-popover-card")
        .w(em(320.0))
        .p(em(12.0))
        .rounded(theme.radius)
        .flex()
        .flex_col()
        .gap(em(10.0))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(em(2.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(em(6.0))
                        .child(icon("flag", 14.0, theme.accent))
                        .child(
                            div()
                                .text_size(em(12.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text)
                                .child(tr(lang, "Zielmodus")),
                        ),
                )
                .child(div().text_size(em(11.0)).text_color(theme.subtle).child(tr(
                    lang,
                    "KI arbeitet autonom weiter, bis das genaue Ziel erreicht ist",
                ))),
        )
        .child(
            div()
                .id("rc-goal-arm-toggle-row")
                .px(em(9.0))
                .py(em(7.0))
                .rounded(theme.radius_sm)
                .bg(if app.remote_ui.goal_mode_armed {
                    theme.accent_soft
                } else {
                    theme.surface
                })
                .border_1()
                .border_color(if app.remote_ui.goal_mode_armed {
                    with_alpha(theme.accent, 0.4)
                } else {
                    theme.border
                })
                .flex()
                .items_center()
                .justify_between()
                .gap(em(8.0))
                .cursor_pointer()
                .on_click(cx.listener(|this, _ev, _win, cx| {
                    this.remote_ui.goal_mode_armed = !this.remote_ui.goal_mode_armed;
                    cx.notify();
                }))
                .child(
                    div()
                        .text_size(em(12.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(if app.remote_ui.goal_mode_armed {
                            theme.accent
                        } else {
                            theme.text
                        })
                        .child(tr(lang, "Nächste Nachricht als Ziel")),
                )
                .child(toggle_pill_animated(
                    "rc-goal-arm-pill",
                    theme,
                    app.remote_ui.goal_mode_armed,
                )),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(em(5.0))
                .child(
                    div()
                        .text_size(em(11.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.muted)
                        .child(tr(lang, "Max. Runden")),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(em(4.0))
                        .children(max_choices.iter().map(|&(count, label)| {
                            let selected = app.remote_ui.goal_max_iterations == count;
                            btn_ghost(theme)
                                .id(SharedString::from(format!("rc-goal-max-{count}")))
                                .flex_1()
                                .justify_center()
                                .py(em(4.0))
                                .bg(if selected {
                                    theme.accent_soft
                                } else {
                                    theme.surface
                                })
                                .border_1()
                                .border_color(if selected {
                                    with_alpha(theme.accent, 0.45)
                                } else {
                                    theme.border
                                })
                                .text_color(if selected { theme.accent } else { theme.muted })
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    this.remote_ui.goal_max_iterations = count;
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .text_size(em(11.5))
                                        .font_weight(if selected {
                                            FontWeight::SEMIBOLD
                                        } else {
                                            FontWeight::NORMAL
                                        })
                                        .child(label),
                                )
                        })),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(em(4.0))
                .child(
                    div()
                        .text_size(em(11.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.muted)
                        .child(tr(lang, "Prüfbefehl (optional)")),
                )
                .child(app.remote_ui.goal_verify_input.clone())
                .child(
                    div()
                        .text_size(em(10.5))
                        .text_color(theme.subtle)
                        .child("Muss mit Exit-Code 0 bestehen, bevor das Ziel abgeschlossen wird."),
                ),
        )
        .when_some(
            meta.goal.as_ref().filter(|g| g.status.is_active()),
            |col, _| {
                col.child(
                    btn(theme)
                        .id("rc-goal-pop-stop")
                        .w_full()
                        .justify_center()
                        .gap(em(6.0))
                        .bg(theme.bad_soft)
                        .border_color(with_alpha(theme.bad, 0.4))
                        .text_color(theme.bad)
                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                            this.send_remote_goal_action(&active_sid, "stop_goal");
                            this.remote_ui.goal_popover_open = false;
                            cx.notify();
                        }))
                        .child(icon("square", 12.0, theme.bad))
                        .child(tr(lang, "Aktives Ziel stoppen")),
                )
            },
        )
        .child(
            div()
                .pt(em(2.0))
                .border_t_1()
                .border_color(theme.border)
                .font_family("JetBrains Mono")
                .text_size(em(10.0))
                .text_color(theme.subtle)
                .child("/goal [--max N] [--verify \"cmd\"] <Ziel>"),
        )
        .into_any_element()
}

fn render_remote_usage_control(
    app: &QuorumApp,
    meta: &RemoteComposerMeta,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;
    let en = lang == Lang::En;
    let provider = meta.provider.as_str();
    let show_used = matches!(provider, "claude" | "kimi");
    let relevant: Vec<&RemoteLimitEntry> = meta
        .limits
        .iter()
        .filter(|l| l.provider == provider)
        .collect();
    let secondary: Vec<&RemoteLimitEntry> = meta
        .limits
        .iter()
        .filter(|l| l.provider != provider)
        .collect();
    let primary_used = relevant.first().map(|m| m.used_percent());
    let display_pct = primary_used.map(|u| {
        if show_used {
            u.clamp(0.0, 100.0)
        } else {
            (100.0 - u).clamp(0.0, 100.0)
        }
    });
    let mini_color = |used: f64| {
        if used >= 85.0 {
            theme.bad
        } else if used >= 60.0 {
            theme.warn
        } else {
            theme.accent
        }
    };
    let pill_label = display_pct.map_or_else(
        || format!("{} tok", fmt_compact_tokens(meta.chat_tokens)),
        |pct| format!("{}%", pct.round() as u32),
    );
    let scope_name = format!("{} · {}", provider_meta(provider).name, meta.model_label);
    let unit_txt = if show_used {
        if en { "used" } else { "verbraucht" }
    } else if en {
        "left"
    } else {
        "übrig"
    };
    let pill_tooltip = if relevant.is_empty() {
        format!(
            "{scope_name} · {} Token",
            fmt_compact_tokens(meta.chat_tokens)
        )
    } else {
        relevant
            .iter()
            .map(|m| {
                let used = m.used_percent();
                let shown = if show_used {
                    used.clamp(0.0, 100.0)
                } else {
                    (100.0 - used).clamp(0.0, 100.0)
                };
                let lbl = format_meter_label(&m.provider, &m.label, en);
                format!("{lbl}: {}% {unit_txt}", shown.round() as u32)
            })
            .collect::<Vec<_>>()
            .join(" · ")
    };

    let render_meter = |key_prefix: &'static str, idx: usize, m: &RemoteLimitEntry, muted: bool| {
        let used = m.used_percent();
        let m_show_used = matches!(m.provider.as_str(), "claude" | "kimi");
        let shown = if m_show_used {
            used.clamp(0.0, 100.0)
        } else {
            (100.0 - used).clamp(0.0, 100.0)
        };
        let u_txt = if m_show_used {
            if en { "used" } else { "verbraucht" }
        } else if en {
            "left"
        } else {
            "übrig"
        };
        let meter_title = format_meter_label(&m.provider, &m.label, en);
        div()
            .flex()
            .flex_col()
            .gap(em(4.0))
            .when(muted, |d| d.opacity(0.65))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(em(6.0))
                    .text_size(em(11.5))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_color(if muted { theme.muted } else { theme.text })
                            .truncate()
                            .child(SharedString::from(meter_title)),
                    )
                    .child(div().flex_shrink_0().text_color(theme.muted).child(
                        SharedString::from(format!("{}% {u_txt}", shown.round() as u32)),
                    )),
            )
            .child(animated_progress_bar(
                SharedString::from(format!("{key_prefix}-{idx}")),
                theme,
                shown as f32,
                5.0,
                mini_color(used),
            ))
            .when_some(m.reset.clone(), |d, reset| {
                d.child(
                    div()
                        .text_size(em(10.0))
                        .text_color(theme.subtle)
                        .child(SharedString::from(reset)),
                )
            })
    };

    div()
        .relative()
        .child(
            btn_ghost(theme)
                .id("rc-composer-usage-btn")
                .px(em(6.5))
                .py(em(3.5))
                .rounded_full()
                .gap(em(5.0))
                .bg(if app.remote_ui.usage_popover_open {
                    theme.hover
                } else {
                    gpui::transparent_black()
                })
                .text_color(theme.subtle)
                .tooltip(simple_tooltip(*theme, pill_tooltip, None))
                .on_click(cx.listener(|this, _ev, _win, cx| {
                    let next = !this.remote_ui.usage_popover_open;
                    this.clear_composer_popover_flags();
                    this.remote_ui.usage_popover_open = next;
                    cx.notify();
                }))
                .child(icon("chart-no-axes-column", 12.5, theme.subtle))
                .when_some(display_pct.zip(primary_used), |row, (pct, used)| {
                    row.child(div().w(em(22.0)).child(animated_progress_bar(
                        "rc-composer-mini-usage",
                        theme,
                        pct as f32,
                        4.5,
                        mini_color(used),
                    )))
                })
                .child(
                    div()
                        .text_size(em(10.5))
                        .child(SharedString::from(pill_label)),
                ),
        )
        .when(app.remote_ui.usage_popover_open, |anchor| {
            let has_any = !relevant.is_empty() || !secondary.is_empty();
            let card =
                island_float(theme)
                    .w(em(316.0))
                    .p(em(12.0))
                    .rounded(theme.radius)
                    .flex()
                    .flex_col()
                    .gap(em(9.0))
                    .child(
                        div()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(em(1.0))
                            .child(
                                div()
                                    .text_size(em(12.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.text)
                                    .child("Nutzung & Limits (Host)"),
                            )
                            .child(
                                div()
                                    .text_size(em(10.5))
                                    .text_color(theme.subtle)
                                    .truncate()
                                    .child(SharedString::from(scope_name)),
                            ),
                    )
                    .child(div().text_size(em(11.5)).text_color(theme.muted).child(
                        SharedString::from(format!(
                            "Chat-Verbrauch: {} Token",
                            fmt_compact_tokens(meta.chat_tokens)
                        )),
                    ))
                    .when(has_any, |col| {
                        col.child(
                            smooth_scroll_y("rc-usage-meters-scroll")
                                .w_full()
                                .max_h(em(240.0))
                                .flex()
                                .flex_col()
                                .gap(em(9.0))
                                .when(!relevant.is_empty() && !secondary.is_empty(), |inner| {
                                    inner.child(section_eyebrow(
                                        theme,
                                        tr(lang, "Aktiv für dieses Modell"),
                                    ))
                                })
                                .children(
                                    relevant
                                        .iter()
                                        .enumerate()
                                        .map(|(idx, m)| render_meter("rc-meter", idx, m, false)),
                                )
                                .when(!secondary.is_empty(), |inner| {
                                    inner
                                        .when(!relevant.is_empty(), |d| d.child(h_divider(theme)))
                                        .child(section_eyebrow(
                                            theme,
                                            tr(lang, "Weitere Kontingente"),
                                        ))
                                        .children(secondary.iter().enumerate().map(|(idx, m)| {
                                            render_meter("rc-sec-meter", idx, m, true)
                                        }))
                                }),
                        )
                    })
                    .when(!has_any, |col| {
                        col.child(
                            div()
                                .text_size(em(11.5))
                                .text_color(theme.subtle)
                                .child("Keine Host-Kontingentdaten gemeldet."),
                        )
                    })
                    .into_any_element();

            anchor.child(anchored_above_right_popover("rc-composer-usage-pop", card))
        })
        .into_any_element()
}

pub(super) fn render_remote_options_panel(
    app: &QuorumApp,
    meta: &RemoteComposerMeta,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;
    let prov_name = provider_meta(&meta.provider).name;
    let sid_cwd = meta.session_id.clone();
    let sid_sys = meta.session_id.clone();
    let sid_sys_clear = meta.session_id.clone();
    let sid_fork = meta.session_id.clone();
    let sid_compact = meta.session_id.clone();
    let sid_zip = meta.session_id.clone();

    let panel = div()
        .w(em(372.0))
        .h_full()
        .flex_shrink_0()
        .border_l_1()
        .border_color(theme.border)
        .bg(theme.island)
        .flex()
        .flex_col()
        .child(
            div()
                .w_full()
                .px(em(14.0))
                .py(em(10.0))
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
                        .child(icon("sliders-horizontal", 14.0, theme.accent))
                        .child(
                            div()
                                .text_size(em(13.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text)
                                .child(SharedString::from(format!("{prov_name} · Optionen"))),
                        ),
                )
                .child(
                    icon_btn(theme, 26.0)
                        .id("rc-opt-panel-close")
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            this.remote_ui.options_open = false;
                            cx.notify();
                        }))
                        .child(icon("x", 13.5, theme.muted)),
                ),
        )
        .child(
            smooth_scroll_y("rc-opt-panel-scroll")
                .flex_1()
                .min_h_0()
                .p(em(14.0))
                .flex()
                .flex_col()
                .gap(em(14.0))
                .when(!meta.modes.is_empty(), |col| {
                    col.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(em(6.0))
                            .child(section_eyebrow(theme, tr(lang, "BERECHTIGUNGEN")))
                            .child(div().flex().flex_wrap().gap(em(5.0)).children(
                                meta.modes.iter().map(|m| {
                                    let active = m.id == meta.mode_id;
                                    let sid = meta.session_id.clone();
                                    let mid = m.id.clone();
                                    btn(theme)
                                        .id(SharedString::from(format!("rc-opt-mode-{mid}")))
                                        .px(em(8.0))
                                        .py(em(4.0))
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
                                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                                            this.send_remote_set_permission_mode(&sid, &mid);
                                            cx.notify();
                                        }))
                                        .child(SharedString::from(m.label.clone()))
                                }),
                            )),
                    )
                })
                .when(!meta.efforts.is_empty(), |col| {
                    let mut opts: Vec<Option<String>> = vec![None];
                    opts.extend(meta.efforts.iter().cloned().map(Some));
                    col.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(em(6.0))
                            .child(section_eyebrow(theme, "DENKTIEFE"))
                            .child(div().flex().flex_wrap().gap(em(5.0)).children(
                                opts.into_iter().map(|eff| {
                                    let active = meta.current_effort == eff;
                                    let key = eff.as_deref().unwrap_or("auto");
                                    let lbl = eff
                                        .as_deref()
                                        .map_or("Auto", |v| effort_label(&meta.provider, v));
                                    let sid = meta.session_id.clone();
                                    let next_v = eff.clone().unwrap_or_default();
                                    btn(theme)
                                        .id(SharedString::from(format!("rc-opt-eff-{key}")))
                                        .px(em(8.0))
                                        .py(em(4.0))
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
                                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                                            this.send_remote_set_effort(&sid, &next_v);
                                            cx.notify();
                                        }))
                                        .child(lbl)
                                }),
                            )),
                    )
                })
                .when(!meta.speed_tiers.is_empty(), |col| {
                    let mut opts: Vec<(Option<String>, String)> =
                        vec![(None, "Standard".to_owned())];
                    opts.extend(
                        meta.speed_tiers
                            .iter()
                            .map(|t| (Some(t.id.clone()), t.name.clone())),
                    );
                    col.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(em(6.0))
                            .child(section_eyebrow(theme, "GESCHWINDIGKEIT"))
                            .child(div().flex().flex_wrap().gap(em(5.0)).children(
                                opts.into_iter().map(|(tid, tname)| {
                                    let active = meta.current_speed == tid;
                                    let key = tid.as_deref().unwrap_or("std");
                                    let sid = meta.session_id.clone();
                                    let next_v = tid.clone().unwrap_or_default();
                                    btn(theme)
                                        .id(SharedString::from(format!("rc-opt-spd-{key}")))
                                        .px(em(8.0))
                                        .py(em(4.0))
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
                                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                                            this.send_remote_set_speed(&sid, &next_v);
                                            cx.notify();
                                        }))
                                        .child(SharedString::from(tname))
                                }),
                            )),
                    )
                })
                .when(meta.supports_ultracode, |col| {
                    let sid = meta.session_id.clone();
                    let next_u = !meta.ultracode;
                    col.child(
                        div()
                            .id("rc-opt-ultracode")
                            .px(em(9.0))
                            .py(em(6.5))
                            .rounded(theme.radius_sm)
                            .bg(theme.surface)
                            .border_1()
                            .border_color(theme.border)
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(em(8.0))
                            .cursor_pointer()
                            .hover(|s| s.bg(theme.hover))
                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                this.send_remote_set_ultracode(&sid, next_u);
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .text_size(em(12.0))
                                    .text_color(theme.text)
                                    .child("Ultracode"),
                            )
                            .child(toggle_pill_animated(
                                "rc-opt-ultracode-pill",
                                theme,
                                meta.ultracode,
                            )),
                    )
                })
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(em(6.0))
                        .child(section_eyebrow(theme, "ARBEITSORDNER AUF HOST"))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(em(6.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .child(app.remote_ui.cwd_input.clone()),
                                )
                                .child(
                                    btn_primary(theme)
                                        .id("rc-opt-cwd-save")
                                        .px(em(10.0))
                                        .py(em(5.0))
                                        .text_size(em(11.5))
                                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                                            let val =
                                                this.remote_ui.cwd_input.read(cx).text().to_owned();
                                            this.send_remote_set_cwd(&sid_cwd, &val, cx);
                                        }))
                                        .child(tr(lang, "Speichern")),
                                ),
                        )
                        .when(!meta.projects.is_empty(), |col| {
                            col.child(div().flex().flex_wrap().gap(em(4.0)).children(
                                meta.projects.iter().take(8).enumerate().map(|(pi, proj)| {
                                    let active = meta.full_cwd == *proj;
                                    let sid_p = meta.session_id.clone();
                                    let p_val = proj.clone();
                                    let lbl = short_path(proj);
                                    btn(theme)
                                        .id(SharedString::from(format!("rc-opt-proj-{pi}")))
                                        .px(em(7.5))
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
                                        .tooltip(simple_tooltip(*theme, proj.clone(), None))
                                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                                            this.remote_ui.cwd_input.update(cx, |i, cx| {
                                                i.set_text(p_val.clone(), cx);
                                            });
                                            this.send_remote_set_cwd(&sid_p, &p_val, cx);
                                        }))
                                        .child(icon("folder", 11.0, theme.subtle))
                                        .child(SharedString::from(if lbl.is_empty() {
                                            proj.clone()
                                        } else {
                                            lbl
                                        }))
                                }),
                            ))
                        }),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(em(6.0))
                        .child(section_eyebrow(theme, "SYSTEM-PROMPT (CHAT)"))
                        .child(app.remote_ui.system_prompt_input.clone())
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_end()
                                .gap(em(6.0))
                                .child(
                                    btn_ghost(theme)
                                        .id("rc-opt-sys-clear")
                                        .text_size(em(11.5))
                                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                                            this.remote_ui
                                                .system_prompt_input
                                                .update(cx, |i, cx| i.clear(cx));
                                            this.send_remote_set_chat_system_prompt(
                                                &sid_sys_clear,
                                                "",
                                                cx,
                                            );
                                        }))
                                        .child("Leeren"),
                                )
                                .child(
                                    btn_primary(theme)
                                        .id("rc-opt-sys-save")
                                        .px(em(10.0))
                                        .py(em(5.0))
                                        .text_size(em(11.5))
                                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                                            let txt = this
                                                .remote_ui
                                                .system_prompt_input
                                                .read(cx)
                                                .text()
                                                .to_owned();
                                            this.send_remote_set_chat_system_prompt(
                                                &sid_sys, &txt, cx,
                                            );
                                        }))
                                        .child(tr(lang, "Übernehmen")),
                                ),
                        ),
                )
                .child(h_divider(theme))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(em(6.0))
                        .child(section_eyebrow(theme, "CHAT-AKTIONEN AUF HOST"))
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap(em(6.0))
                                .child(
                                    btn(theme)
                                        .id("rc-opt-fork")
                                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                                            this.send_remote_duplicate(&sid_fork);
                                            this.set_toast_tone(
                                                "Remote-Chat dupliziert.",
                                                ToastTone::Ok,
                                                cx,
                                            );
                                        }))
                                        .child(icon("git-branch", 12.5, theme.muted))
                                        .child("Duplizieren"),
                                )
                                .child(
                                    btn(theme)
                                        .id("rc-opt-compact")
                                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                                            this.send_remote_compact(&sid_compact);
                                            this.set_toast_tone(
                                                "Kompaktierung auf Host gestartet.",
                                                ToastTone::Info,
                                                cx,
                                            );
                                        }))
                                        .child(icon("fold-vertical", 12.5, theme.muted))
                                        .child("Kompaktieren"),
                                )
                                .when(!meta.full_cwd.is_empty(), |row| {
                                    row.child(
                                        btn(theme)
                                            .id("rc-opt-zip")
                                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                                this.send_remote_export_zip(&sid_zip);
                                                this.set_toast_tone(
                                                    "Sandbox-ZIP auf Host gestartet.",
                                                    ToastTone::Info,
                                                    cx,
                                                );
                                            }))
                                            .child(icon("folder-archive", 12.5, theme.muted))
                                            .child("Sandbox-ZIP"),
                                    )
                                }),
                        ),
                ),
        );

    panel_slide_in("rc-options-slide", panel).into_any_element()
}
