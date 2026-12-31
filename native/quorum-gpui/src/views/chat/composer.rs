use super::{ComposerMeta, render_goal_banner, render_live_agent_island};
use crate::app::QuorumApp;
use crate::i18n::{Lang, tr};
use crate::state::catalog::{apply_mode_patch, effort_label, mode_icon, provider_meta};
use crate::state::store::{DockPanel, SettingsTab, now_ms, short_path};
use crate::state::usage::{
    ActiveMeter, SessionUsageQuery, fmt_compact_tokens, format_meter_label, format_time_hm,
    resolve_session_usage,
};
use crate::theme::{em, with_alpha};
use crate::ui::brand::{provider_color, provider_icon_name};
use crate::ui::file_links::is_image_path;
use crate::ui::icons::icon;
use crate::ui::markdown::cached_image_exists;
use crate::ui::motion::{
    SPRING_SNAPPY, banner_enter, chevron_spring, pop_in, pulsing_dot, run_beam, smooth_scroll_y,
    spinning_icon, spring_phase,
};
use crate::ui::primitives::{
    anchored_above_popover, anchored_above_right_popover, animated_progress_bar, btn, btn_ghost,
    composer_shell, h_divider, icon_btn, icon_for_btn, island_float, section_eyebrow,
    simple_tooltip, status_dot, toggle_pill_animated,
};
use gpui::{AnimationExt, AnyElement, Context, FontWeight, SharedString, div, prelude::*, px};
use std::path::Path;

pub(super) fn render_composer_block(
    app: &QuorumApp,
    meta: &ComposerMeta,
    centered: bool,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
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
    let mode_ico = mode_icon(meta.mode_id);
    let active_speed_name = meta
        .current_speed
        .as_deref()
        .and_then(|sid| meta.speed_tiers.iter().find(|t| t.id == sid))
        .map(|t| t.name.as_str());
    let mut tune_parts: Vec<&str> = Vec::new();
    if !meta.efforts.is_empty() {
        let eff_txt = match meta.current_effort.as_deref() {
            Some(val) => effort_label(&meta.provider, val),
            None => "Auto",
        };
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

    let slash_items = if app.composer_slash_open {
        app.slash_suggestions(cx)
    } else {
        Vec::new()
    };
    let at_items = app.at_mention_items();
    let live_agents_bar = if !centered && app.store.active_dock != Some(DockPanel::Agents) {
        render_live_agent_island(app, cx)
    } else {
        None
    };
    let active_banner = app.store.banners.get(&meta.session_id).cloned();
    let is_compacting = app.store.compacting.contains(&meta.session_id);
    let missing_provider_warn = app
        .store
        .statuses
        .get(&meta.provider)
        .filter(|st| !st.installed)
        .map(|_| {
            format!(
                "{} ist derzeit nicht installiert oder nicht erreichbar.",
                provider_meta(&meta.provider).name
            )
        });

    div()
        .w_full()
        .when_some(max_width, |d, mw| d.max_w(em(mw)))
        .flex()
        .flex_col()
        .gap(em(6.0))
        .when_some(missing_provider_warn, |col, warn_text| {
            let prov_open = meta.provider.clone();
            col.child(
                div()
                    .w_full()
                    .px(em(12.0))
                    .py(em(7.0))
                    .rounded(theme.radius)
                    .bg(theme.warn_soft)
                    .border_1()
                    .border_color(with_alpha(theme.warn, 0.35))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(em(8.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(em(7.0))
                            .child(icon("triangle-alert", 13.5, theme.warn))
                            .child(
                                div()
                                    .text_size(em(12.0))
                                    .text_color(theme.text)
                                    .child(SharedString::from(warn_text)),
                            ),
                    )
                    .child(
                        btn_ghost(theme)
                            .id("chat-missing-prov-setup")
                            .text_size(em(11.5))
                            .text_color(theme.accent)
                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                this.open_provider_settings(&prov_open, cx);
                            }))
                            .child(tr(app.lang, "Einrichten")),
                    ),
            )
        })
        .when(is_compacting, |col| {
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
                        "chat-compacting-spin",
                        "loader-circle",
                        13.0,
                        theme.accent,
                    ))
                    .child(
                        div()
                            .text_size(em(12.0))
                            .text_color(theme.text)
                            .child(tr(app.lang, "Verlauf wird kompaktiert …")),
                    ),
            )
        })
        .when_some(active_banner, |col, banner| {
            let sid_undo = meta.session_id.clone();
            let sid_dismiss = meta.session_id.clone();
            let is_warn = banner.kind == "warn" || banner.kind == "error";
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
                                    .child(SharedString::from(banner.text)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(em(4.0))
                            .flex_shrink_0()
                            .when(banner.undo_compact, |row| {
                                row.child(
                                    btn_ghost(theme)
                                        .id("chat-banner-undo-compact")
                                        .text_size(em(11.5))
                                        .text_color(theme.accent)
                                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                                            this.undo_compact(&sid_undo, cx);
                                        }))
                                        .child(icon("undo-2", 12.0, theme.accent))
                                        .child(tr(app.lang, "Rückgängig")),
                                )
                            })
                            .child(
                                icon_btn(theme, 22.0)
                                    .id("chat-banner-dismiss")
                                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                                        this.store.set_banner(&sid_dismiss, None);
                                        cx.notify();
                                    }))
                                    .child(icon_for_btn("x", 11.5, theme)),
                            ),
                    ),
            )
        })
        .when_some(live_agents_bar, |col, bar| col.child(bar))
        .when_some(meta.goal.as_ref(), |col, goal| {
            col.child(render_goal_banner(app, &meta.session_id, goal, cx))
        })
        .when(!slash_items.is_empty(), |col| {
            let selected = app
                .composer_slash_idx
                .min(slash_items.len().saturating_sub(1));
            col.child(pop_in(
                "composer-slash-pop",
                island_float(theme)
                    .w_full()
                    .p(em(5.0))
                    .rounded(theme.radius)
                    .flex()
                    .flex_col()
                    .gap(em(2.0))
                    .children(slash_items.into_iter().enumerate().map(|(idx, item)| {
                        let is_sel = idx == selected;
                        let cmd = item.cmd.clone();
                        div()
                            .id(SharedString::from(format!("slash-opt-{idx}")))
                            .w_full()
                            .px(em(9.0))
                            .py(em(5.5))
                            .rounded(theme.radius_sm)
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(em(10.0))
                            .cursor_pointer()
                            .bg(if is_sel {
                                theme.active
                            } else {
                                gpui::transparent_black()
                            })
                            .when(!is_sel, |d| d.hover(|s| s.bg(theme.hover)))
                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                this.apply_slash_suggestion(cmd.clone(), cx);
                            }))
                            .child(
                                div()
                                    .font_family(theme.code_font)
                                    .text_size(em(12.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(theme.accent)
                                    .child(SharedString::from(item.cmd)),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(em(11.5))
                                    .text_color(theme.muted)
                                    .truncate()
                                    .child(SharedString::from(item.desc)),
                            )
                    })),
            ))
        })
        .when(!at_items.is_empty(), |col| {
            let selected = app.composer_at_idx.min(at_items.len().saturating_sub(1));
            col.child(pop_in(
                "composer-at-pop",
                island_float(theme)
                    .w_full()
                    .p(em(5.0))
                    .rounded(theme.radius)
                    .flex()
                    .flex_col()
                    .gap(em(2.0))
                    .children(at_items.into_iter().enumerate().map(|(idx, item)| {
                        let is_sel = idx == selected;
                        let val_click = item.value.clone();
                        let (ico, ico_col) = match item.kind {
                            crate::app::AtMentionKind::SwarmWorker => ("network", theme.accent),
                            crate::app::AtMentionKind::Subagent => ("bot", theme.accent),
                            crate::app::AtMentionKind::File => ("file", theme.subtle),
                        };
                        div()
                            .id(SharedString::from(format!("at-opt-{idx}")))
                            .w_full()
                            .px(em(9.0))
                            .py(em(5.0))
                            .rounded(theme.radius_sm)
                            .flex()
                            .items_center()
                            .gap(em(8.0))
                            .cursor_pointer()
                            .bg(if is_sel {
                                theme.active
                            } else {
                                gpui::transparent_black()
                            })
                            .when(!is_sel, |d| d.hover(|s| s.bg(theme.hover)))
                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                this.apply_at_suggestion(&val_click, cx);
                            }))
                            .child(icon(ico, 12.5, ico_col))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .font_family(theme.code_font)
                                    .text_size(em(11.5))
                                    .text_color(theme.text)
                                    .truncate()
                                    .child(SharedString::from(item.label)),
                            )
                            .when_some(item.hint, |row, hint| {
                                row.child(
                                    div()
                                        .text_size(em(10.5))
                                        .text_color(theme.subtle)
                                        .child(SharedString::from(hint)),
                                )
                            })
                    })),
            ))
        })
        .child(
            composer_shell(theme)
                .relative()
                .w_full()
                .flex()
                .flex_col()
                .when(!app.attachments.is_empty(), |d| {
                    d.child(banner_enter(
                        "comp-attachments-in",
                        div()
                            .px(em(14.0))
                            .pt(em(10.0))
                            .pb(em(2.0))
                            .flex()
                            .flex_wrap()
                            .gap(em(6.0))
                            .children(app.attachments.iter().enumerate().map(|(i, path)| {
                                let is_img =
                                    is_image_path(Path::new(path)) && cached_image_exists(path);
                                div()
                                    .pl(em(7.0))
                                    .pr(em(5.0))
                                    .py(em(3.0))
                                    .rounded(theme.radius_sm)
                                    .bg(with_alpha(theme.surface, 0.85))
                                    .border_1()
                                    .border_color(theme.border)
                                    .flex()
                                    .items_center()
                                    .gap(em(6.0))
                                    .text_size(em(11.0))
                                    .text_color(theme.muted)
                                    .child(if is_img {
                                        gpui::img(std::path::PathBuf::from(path))
                                            .w(em(22.0))
                                            .h(em(22.0))
                                            .object_fit(gpui::ObjectFit::Cover)
                                            .rounded(em(4.0))
                                            .into_any_element()
                                    } else {
                                        icon("file", 11.5, theme.subtle)
                                    })
                                    .child(
                                        div()
                                            .max_w(em(160.0))
                                            .truncate()
                                            .child(SharedString::from(short_path(path))),
                                    )
                                    .child(
                                        icon_btn(theme, 18.0)
                                            .id(SharedString::from(format!("att-rm-{i}")))
                                            .rounded_full()
                                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                                if i < this.attachments.len() {
                                                    this.attachments.remove(i);
                                                    cx.notify();
                                                }
                                            }))
                                            .child(icon("x", 10.5, theme.subtle)),
                                    )
                            })),
                    ))
                })
                .child(
                    div()
                        .w_full()
                        .px(em(16.0))
                        .pt(em(13.0))
                        .pb(em(6.0))
                        .child(app.composer.clone()),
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
                                .child(
                                    icon_btn(theme, 28.0)
                                        .id("composer-attach-btn")
                                        .rounded_full()
                                        .tooltip(simple_tooltip(
                                            *theme,
                                            tr(app.lang, "Dateien oder Bilder anhängen"),
                                            None,
                                        ))
                                        .on_click(cx.listener(|this, _ev, _win, cx| {
                                            this.pick_attachments(cx);
                                        }))
                                        .child(icon_for_btn("paperclip", 14.0, theme)),
                                )
                                .child({
                                    let prov_col = provider_color(&meta.provider);
                                    div()
                                        .relative()
                                        .child(
                                            div()
                                                .id("composer-model-btn")
                                                .px(em(9.0))
                                                .py(em(4.5))
                                                .rounded_full()
                                                .border_1()
                                                .border_color(if app.model_picker_open {
                                                    with_alpha(prov_col, 0.55)
                                                } else {
                                                    theme.border
                                                })
                                                .bg(if app.model_picker_open {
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
                                                    tr(app.lang, "Modell wechseln"),
                                                    Some("Ctrl+M"),
                                                ))
                                                .on_click(cx.listener(|this, _ev, win, cx| {
                                                    this.open_model_picker(win, cx);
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
                                                    "comp-model-chev",
                                                    app.model_picker_open,
                                                    12.0,
                                                    theme.subtle,
                                                )),
                                        )
                                        .when(app.model_picker_open, |anchor| {
                                            anchor.child(anchored_above_popover(
                                                "model-picker-pop",
                                                app.render_model_picker_card(cx),
                                            ))
                                        })
                                })
                                .child(
                                    div()
                                        .relative()
                                        .child(
                                            btn_ghost(theme)
                                                .id("composer-chatmode-btn")
                                                .px(em(7.5))
                                                .py(em(4.0))
                                                .rounded_full()
                                                .gap(em(4.5))
                                                .when(meta.running, |d| d.opacity(0.5))
                                                .bg(if app.chat_mode_popover_open {
                                                    theme.hover
                                                } else {
                                                    gpui::transparent_black()
                                                })
                                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                                    if this
                                                        .store
                                                        .active_session_id
                                                        .as_deref()
                                                        .is_some_and(|id| {
                                                            this.store.is_session_running(id)
                                                        })
                                                    {
                                                        return;
                                                    }
                                                    let next = !this.chat_mode_popover_open;
                                                    this.clear_composer_popover_flags();
                                                    this.chat_mode_popover_open = next;
                                                    cx.notify();
                                                }))
                                                .child(icon(chat_ico, 13.0, theme.muted))
                                                .child(
                                                    div()
                                                        .text_size(em(11.5))
                                                        .text_color(theme.muted)
                                                        .child(chat_label),
                                                ),
                                        )
                                        .when(app.chat_mode_popover_open, |anchor| {
                                            anchor.child(anchored_above_popover(
                                                "chat-mode-pop",
                                                render_chat_mode_card(app, &meta.chat_kind, cx),
                                            ))
                                        }),
                                )
                                .when(
                                    meta.chat_kind == "coding" && !meta.modes.is_empty(),
                                    |row| {
                                        let is_full = meta.mode_id == "full";
                                        let tone = if is_full { theme.bad } else { theme.muted };
                                        row.child(
                                            div()
                                                .relative()
                                                .child(
                                                    btn_ghost(theme)
                                                        .id("composer-mode-btn")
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
                                                            !is_full && app.mode_popover_open,
                                                            |d| d.bg(theme.hover),
                                                        )
                                                        .on_click(cx.listener(
                                                            |this, _ev, _win, cx| {
                                                                let next = !this.mode_popover_open;
                                                                this.clear_composer_popover_flags();
                                                                this.mode_popover_open = next;
                                                                cx.notify();
                                                            },
                                                        ))
                                                        .child(icon(mode_ico, 13.0, tone))
                                                        .child(
                                                            div()
                                                                .text_size(em(11.5))
                                                                .text_color(tone)
                                                                .child(meta.mode_label),
                                                        ),
                                                )
                                                .when(app.mode_popover_open, |anchor| {
                                                    anchor.child(anchored_above_popover(
                                                        "mode-choice-pop",
                                                        render_mode_card(app, meta, cx),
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
                                                    .id("composer-effort-btn")
                                                    .px(em(7.5))
                                                    .py(em(4.0))
                                                    .rounded_full()
                                                    .gap(em(4.5))
                                                    .bg(if app.effort_popover_open {
                                                        theme.hover
                                                    } else if tune_hot {
                                                        theme.accent_soft
                                                    } else {
                                                        gpui::transparent_black()
                                                    })
                                                    .on_click(cx.listener(|this, _ev, _win, cx| {
                                                        let next = !this.effort_popover_open;
                                                        this.clear_composer_popover_flags();
                                                        this.effort_popover_open = next;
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
                                            .when(app.effort_popover_open, |anchor| {
                                                anchor.child(anchored_above_popover(
                                                    "tune-popover-pop",
                                                    render_tune_card(app, meta, cx),
                                                ))
                                            }),
                                    )
                                })
                                .when(meta.chat_kind != "image", |row| {
                                    let active_goal =
                                        meta.goal.as_ref().filter(|g| g.status.is_active());
                                    let goal_hot = app.goal_mode_armed || active_goal.is_some();
                                    let goal_tone =
                                        if goal_hot { theme.accent } else { theme.muted };
                                    let goal_lbl = if let Some(g) = active_goal {
                                        Some(g.format_progress())
                                    } else if app.goal_mode_armed {
                                        Some(format!("{} ✓", tr(app.lang, "Ziel")))
                                    } else {
                                        None
                                    };
                                    row.child(
                                        div()
                                            .relative()
                                            .child(if let Some(lbl) = goal_lbl {
                                                btn_ghost(theme)
                                                    .id("composer-goal-btn")
                                                    .px(em(7.5))
                                                    .py(em(4.0))
                                                    .rounded_full()
                                                    .gap(em(4.5))
                                                    .bg(theme.accent_soft)
                                                    .border_1()
                                                    .border_color(with_alpha(theme.accent, 0.35))
                                                    .tooltip(simple_tooltip(
                                                        *theme,
                                                        tr(
                                                            app.lang,
                                                            "Zielmodus umschalten (/goal)",
                                                        ),
                                                        None,
                                                    ))
                                                    .on_click(cx.listener(|this, _ev, _win, cx| {
                                                        let next = !this.goal_popover_open;
                                                        this.clear_composer_popover_flags();
                                                        this.goal_popover_open = next;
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
                                                    .id("composer-goal-btn")
                                                    .rounded_full()
                                                    .bg(if app.goal_popover_open {
                                                        theme.hover
                                                    } else {
                                                        gpui::transparent_black()
                                                    })
                                                    .tooltip(simple_tooltip(
                                                        *theme,
                                                        tr(
                                                            app.lang,
                                                            "Zielmodus umschalten (/goal)",
                                                        ),
                                                        None,
                                                    ))
                                                    .on_click(cx.listener(|this, _ev, _win, cx| {
                                                        let next = !this.goal_popover_open;
                                                        this.clear_composer_popover_flags();
                                                        this.goal_popover_open = next;
                                                        cx.notify();
                                                    }))
                                                    .child(icon_for_btn("flag", 13.5, theme))
                                                    .into_any_element()
                                            })
                                            .when(app.goal_popover_open, |anchor| {
                                                anchor.child(anchored_above_popover(
                                                    "goal-popover-pop",
                                                    render_goal_card(app, meta, cx),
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
                                .when(app.composer_char_count >= 120, |row| {
                                    let est_tokens = (app.composer_char_count / 4).max(1);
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
                                    |row| row.child(render_composer_usage_control(app, meta, cx)),
                                )
                                .when(meta.msg_count >= 4, |row| {
                                    let sid_compact = meta.session_id.clone();
                                    row.child(
                                        icon_btn(theme, 28.0)
                                            .id("composer-compact-btn")
                                            .rounded_full()
                                            .tooltip(simple_tooltip(
                                                *theme,
                                                tr(app.lang, "Kontext kompaktieren"),
                                                None,
                                            ))
                                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                                this.compact_chat(&sid_compact, cx);
                                            }))
                                            .child(icon_for_btn("fold-vertical", 13.5, theme)),
                                    )
                                })
                                .child(
                                    icon_btn(theme, 28.0)
                                        .id("composer-options-btn")
                                        .rounded_full()
                                        .bg(if app.store.options_open {
                                            theme.active
                                        } else {
                                            gpui::transparent_black()
                                        })
                                        .tooltip(simple_tooltip(
                                            *theme,
                                            tr(app.lang, "Chat- & CLI-Optionen"),
                                            None,
                                        ))
                                        .on_click(cx.listener(|this, _ev, _win, cx| {
                                            this.clear_composer_popover_flags();
                                            this.store.options_open = !this.store.options_open;
                                            if this.store.options_open {
                                                this.sync_option_inputs_from_active(cx);
                                            }
                                            cx.notify();
                                        }))
                                        .child(icon_for_btn("sliders-horizontal", 13.5, theme)),
                                )
                                .child(div().w(px(1.0)).h(em(16.0)).mx(em(2.0)).bg(theme.border))
                                .when_some(meta.active_run_id.clone(), |row, run_id| {
                                    row.child(
                                        div()
                                            .id("composer-stop-btn")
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
                                                tr(app.lang, "Antwort stoppen"),
                                                Some("Esc"),
                                            ))
                                            .hover(|s| s.bg(with_alpha(theme.bad, 0.25)))
                                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                                this.stop_run(&run_id, cx);
                                            }))
                                            .child(icon("square", 12.5, theme.bad)),
                                    )
                                })
                                .when(
                                    meta.running && meta.supports_direct && meta.can_send,
                                    |row| {
                                        row.child(
                                            icon_btn(theme, 28.0)
                                                .id("composer-queue-btn")
                                                .rounded_full()
                                                .tooltip(simple_tooltip(
                                                    *theme,
                                                    tr(app.lang, "In Warteschlange einreihen"),
                                                    Some("Alt+Enter"),
                                                ))
                                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                                    this.submit_composer_force_queue(cx);
                                                }))
                                                .child(icon_for_btn("list-plus", 14.0, theme)),
                                        )
                                    },
                                )
                                .child(
                                    div()
                                        .id("composer-send-btn")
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
                                                tr(app.lang, "Direkt senden")
                                            } else if meta.running {
                                                tr(app.lang, "In Warteschlange")
                                            } else {
                                                tr(app.lang, "Senden")
                                            },
                                            Some("Enter"),
                                        ))
                                        .when(meta.can_send, |d| d.hover(|s| s.opacity(0.92)))
                                        .on_click(cx.listener(|this, _ev, _win, cx| {
                                            this.submit_composer(cx);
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
                                            "composer-send-wake",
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
                        "chat-composer-run-beam",
                        theme.accent,
                        theme.radius_composer_px,
                    ))
                }),
        )
        .into_any_element()
}

fn render_composer_usage_control(
    app: &QuorumApp,
    meta: &ComposerMeta,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;
    let now = now_ms();
    let provider = meta.provider.as_str();
    let is_local_image = meta.chat_kind == "image"
        && meta
            .image_engine
            .as_deref()
            .is_some_and(|e| e.starts_with("ollama:"));
    let metered = !is_local_image
        && app.store.is_provider_enabled(provider)
        && matches!(provider, "claude" | "antigravity" | "codex" | "kimi");
    let cli = app.store.cli_usage.get(provider);
    let codex = app
        .store
        .usage_report
        .as_ref()
        .and_then(|r| r.codex_limits.as_ref());
    let selection = if metered {
        resolve_session_usage(&SessionUsageQuery {
            provider,
            model_id: meta.model_id.as_deref(),
            model_label: Some(meta.model_label.as_str()),
            effort: meta.current_effort.as_deref(),
            chat_mode: &meta.chat_kind,
            image_engine: meta.image_engine.as_deref(),
            limit: meta.limit.as_ref(),
            cli,
            codex,
            now_millis: now,
        })
    } else {
        crate::state::usage::SessionUsageSelection {
            relevant: Vec::new(),
            secondary: Vec::new(),
            active_used: None,
            primary_label: None,
            show_used: matches!(provider, "claude" | "kimi"),
        }
    };
    let busy = if !metered {
        false
    } else {
        match provider {
            "claude" | "antigravity" | "kimi" => app.store.cli_usage_busy.contains(provider),
            "codex" => app.usage_loading,
            _ => false,
        }
    };

    let show_used = selection.show_used;
    let active_used = selection.active_used;
    let display_pct = active_used.map(|u| {
        if show_used {
            u.clamp(0.0, 100.0)
        } else {
            (100.0 - u).clamp(0.0, 100.0)
        }
    });
    let limit_pct = meta.limit.as_ref().map(|l| l.percent.clamp(1.0, 100.0));
    let mini_color = |used: f64| {
        if let Some(lim) = limit_pct {
            let warn_at = (lim * 0.80).min((lim - 5.0).max(0.0));
            if used >= lim {
                return theme.bad;
            }
            if used >= warn_at {
                return theme.warn;
            }
            return theme.accent;
        }
        if used >= 85.0 {
            theme.bad
        } else if used >= 60.0 {
            theme.warn
        } else {
            theme.accent
        }
    };
    let limit_reached = active_used
        .zip(limit_pct)
        .is_some_and(|(used, lim)| used >= lim);
    let limit_warning = active_used
        .zip(limit_pct)
        .is_some_and(|(used, lim)| used >= (lim * 0.80).min((lim - 5.0).max(0.0)) && used < lim);
    let pill_label = match (display_pct, limit_pct) {
        (Some(pct), Some(lim)) if show_used => {
            format!("{}/{}%", pct.round() as u32, lim.round() as u32)
        }
        (Some(pct), _) => format!("{}%", pct.round() as u32),
        (None, _) => format!("{} tok", fmt_compact_tokens(meta.chat_tokens)),
    };
    let pill_text_color = if limit_reached {
        theme.bad
    } else if limit_warning {
        theme.warn
    } else {
        theme.subtle
    };
    let en = lang == Lang::En;
    let scope_name = format!("{} · {}", provider_meta(provider).name, meta.model_label);
    let unit_txt = if show_used {
        if en { "used" } else { "verbraucht" }
    } else if en {
        "left"
    } else {
        "übrig"
    };
    let pill_tooltip = match (display_pct, active_used) {
        (Some(_), Some(used)) => {
            let active_parts: Vec<String> = selection
                .relevant
                .iter()
                .filter(|m| !m.expired && m.used.is_finite())
                .map(|m| {
                    let shown = if show_used {
                        m.used.clamp(0.0, 100.0)
                    } else {
                        (100.0 - m.used).clamp(0.0, 100.0)
                    };
                    let lbl = format_meter_label(provider, &m.label, en);
                    format!("{lbl}: {}% {unit_txt}", shown.round() as u32)
                })
                .collect();
            let summary = if active_parts.is_empty() {
                let fallback_name = selection.primary_label.as_deref().map_or_else(
                    || meta.model_label.clone(),
                    |l| format_meter_label(provider, l, en),
                );
                format!("{fallback_name}: {}% {unit_txt}", used.round() as u32)
            } else {
                active_parts.join(" · ")
            };
            if let Some(lim) = limit_pct {
                format!("{summary} · Limit {}%", lim.round() as u32)
            } else {
                summary
            }
        }
        _ => format!(
            "{scope_name} · {} Token",
            fmt_compact_tokens(meta.chat_tokens)
        ),
    };
    let prov_owned = meta.provider.clone();

    let render_meter_item =
        |key_prefix: &'static str, idx: usize, meter: &ActiveMeter, muted_style: bool| {
            let shown = if show_used {
                meter.used
            } else {
                (100.0 - meter.used).clamp(0.0, 100.0)
            };
            let pct_text = if meter.expired {
                tr(lang, "Fenster abgelaufen").to_owned()
            } else {
                format!("{}% {unit_txt}", shown.round() as u32)
            };
            let meter_title = format_meter_label(provider, &meter.label, en);
            div()
                .flex()
                .flex_col()
                .gap(em(4.0))
                .when(muted_style, |d| d.opacity(0.65))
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
                                .text_color(if muted_style { theme.muted } else { theme.text })
                                .truncate()
                                .child(SharedString::from(meter_title)),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_color(theme.muted)
                                .child(SharedString::from(pct_text)),
                        ),
                )
                .when(!meter.expired, |d| {
                    d.child(animated_progress_bar(
                        SharedString::from(format!("{key_prefix}-{idx}")),
                        theme,
                        shown as f32,
                        5.0,
                        mini_color(meter.used),
                    ))
                })
                .when_some(meter.reset.clone(), |d, reset| {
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
                .id("composer-usage-btn")
                .px(em(6.5))
                .py(em(3.5))
                .rounded_full()
                .gap(em(5.0))
                .bg(if app.usage_popover_open {
                    theme.hover
                } else if limit_reached {
                    theme.bad_soft
                } else {
                    gpui::transparent_black()
                })
                .text_color(pill_text_color)
                .tooltip(simple_tooltip(*theme, pill_tooltip, None))
                .on_click(cx.listener(move |this, _ev, _win, cx| {
                    let next = !this.usage_popover_open;
                    this.clear_composer_popover_flags();
                    this.usage_popover_open = next;
                    if next {
                        this.refresh_limits_if_stale(&prov_owned, cx);
                    }
                    cx.notify();
                }))
                .child(icon("chart-no-axes-column", 12.5, pill_text_color))
                .when_some(display_pct.zip(active_used), |row, (pct, used)| {
                    row.child(div().w(em(22.0)).child(animated_progress_bar(
                        "composer-mini-usage",
                        theme,
                        pct as f32,
                        4.5,
                        mini_color(used),
                    )))
                })
                .child(div().text_size(em(10.5)).child(SharedString::from(pill_label))),
        )
        .when(app.usage_popover_open, |anchor| {
            let prov_refresh = meta.provider.clone();
            let stamp = if provider == "codex" {
                (app.store.codex_limits_at > 0).then_some(app.store.codex_limits_at)
            } else {
                cli.filter(|c| c.at > 0).map(|c| c.at)
            };
            let has_any_meters = !selection.relevant.is_empty() || !selection.secondary.is_empty();

            let card = island_float(theme)
                .w(em(316.0))
                .p(em(12.0))
                .rounded(theme.radius)
                .flex()
                .flex_col()
                .gap(em(9.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(em(8.0))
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
                                        .child("Nutzung & Limits"),
                                )
                                .child(
                                    div()
                                        .text_size(em(10.5))
                                        .text_color(theme.subtle)
                                        .truncate()
                                        .child(SharedString::from(scope_name)),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(em(6.0))
                                .flex_shrink_0()
                                .when(metered, |r| {
                                    r.child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(em(5.0))
                                            .text_size(em(10.5))
                                            .text_color(theme.subtle)
                                            .child(if busy {
                                                pulsing_dot(
                                                    "comp-usage-live",
                                                    theme.accent,
                                                    em(6.0),
                                                )
                                                .into_any_element()
                                            } else {
                                                status_dot(theme.ok, em(6.0)).into_any_element()
                                            })
                                            .child("Live"),
                                    )
                                    .child(
                                        icon_btn(theme, 22.0)
                                            .id("comp-usage-refresh")
                                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                                this.refresh_limits_force(&prov_refresh, cx);
                                            }))
                                            .child(if busy {
                                                spinning_icon(
                                                    "comp-usage-spin",
                                                    "loader-circle",
                                                    12.0,
                                                    theme.accent,
                                                )
                                                .into_any_element()
                                            } else {
                                                icon("refresh-cw", 12.0, theme.subtle)
                                            }),
                                    )
                                }),
                        ),
                )
                .child(
                    div()
                        .text_size(em(11.5))
                        .text_color(theme.muted)
                        .child(SharedString::from(format!(
                            "Chat-Verbrauch: {} Token",
                            fmt_compact_tokens(meta.chat_tokens)
                        ))),
                )
                .when_some(meta.limit.as_ref(), |col, lim| {
                    let win_lbl = match lim.window.as_str() {
                        "short" => tr(lang, "Kurzzeit (5h)"),
                        "weekly" => tr(lang, "Woche / Monat"),
                        _ => tr(lang, "Beliebig"),
                    };
                    let act_lbl = if lim.action == "stop" {
                        tr(lang, "Anhalten")
                    } else {
                        "Fallback"
                    };
                    let lim_tone = if limit_reached {
                        theme.bad
                    } else if limit_warning {
                        theme.warn
                    } else {
                        theme.accent
                    };
                    let lim_bg = if limit_reached {
                        theme.bad_soft
                    } else if limit_warning {
                        theme.warn_soft
                    } else {
                        theme.accent_soft
                    };
                    let used_prefix = active_used
                        .map_or_default(|u| format!("{}% / ", u.round() as u32));
                    col.child(
                        div()
                            .id("comp-usage-edit-limit")
                            .px(em(8.0))
                            .py(em(5.0))
                            .rounded(theme.radius_sm)
                            .bg(lim_bg)
                            .border_1()
                            .border_color(with_alpha(lim_tone, 0.35))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(em(6.0))
                            .cursor_pointer()
                            .hover(|s| s.opacity(0.90))
                            .on_click(cx.listener(|this, _ev, _win, cx| {
                                this.usage_popover_open = false;
                                this.open_fallback_dialog(false, cx);
                            }))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(em(5.5))
                                    .min_w_0()
                                    .child(icon("gauge", 12.0, lim_tone))
                                    .child(
                                        div()
                                            .text_size(em(11.0))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(theme.text)
                                            .truncate()
                                            .child(SharedString::from(format!(
                                                "Limit: {used_prefix}{}% · {win_lbl}",
                                                lim.percent.round() as u32
                                            ))),
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(em(10.0))
                                    .text_color(lim_tone)
                                    .flex_shrink_0()
                                    .child(act_lbl),
                            ),
                    )
                })
                .when(has_any_meters, |col| {
                    col.child(
                        smooth_scroll_y("comp-usage-meters-scroll")
                            .w_full()
                            .max_h(em(250.0))
                            .flex()
                            .flex_col()
                            .gap(em(9.0))
                            .when(
                                !selection.relevant.is_empty() && !selection.secondary.is_empty(),
                                |inner| {
                                    inner.child(section_eyebrow(
                                        theme,
                                        tr(lang, "Aktiv für dieses Modell"),
                                    ))
                                },
                            )
                            .children(
                                selection
                                    .relevant
                                    .iter()
                                    .enumerate()
                                    .map(|(idx, m)| render_meter_item("comp-meter", idx, m, false)),
                            )
                            .when(
                                selection.relevant.is_empty() && !selection.secondary.is_empty(),
                                |inner| {
                                    inner.child(
                                        div().text_size(em(11.0)).text_color(theme.subtle).child(
                                            if meta.limit.is_some() {
                                                "Kein Kontingent im gewählten Zeitfenster/Modell aktiv."
                                            } else {
                                                "Kein eigenes Kontingent für dieses Modell gemeldet."
                                            },
                                        ),
                                    )
                                },
                            )
                            .when(!selection.secondary.is_empty(), |inner| {
                                inner
                                    .child(h_divider(theme))
                                    .child(section_eyebrow(theme, tr(lang, "Weitere Kontingente")))
                                    .children(selection.secondary.iter().enumerate().map(
                                        |(idx, m)| {
                                            render_meter_item("comp-sec-meter", idx, m, true)
                                        },
                                    ))
                            }),
                    )
                })
                .when(!has_any_meters, |col| {
                    col.child(div().text_size(em(11.5)).text_color(theme.subtle).child(
                        if busy {
                            "Limits werden abgefragt …"
                        } else {
                            "Keine Kontingentdaten verfügbar. Token sind der gemessene Chat-Verbrauch."
                        },
                    ))
                })
                .when_some(cli.filter(|c| c.ok && c.partial), |col, c| {
                    let suffix = c
                        .partial_until
                        .as_deref()
                        .map_or_default(|u| format!(" (gedrosselt bis {u})"));
                    let pname = provider_meta(provider).name;
                    col.child(
                        div()
                            .text_size(em(10.5))
                            .text_color(theme.warn)
                            .child(SharedString::from(format!(
                                "{pname} liefert Modell-Limits gerade nicht{suffix}."
                            ))),
                    )
                })
                .child(h_divider(theme))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(em(6.0))
                        .child(div().text_size(em(10.0)).text_color(theme.subtle).child(
                            SharedString::from(match stamp {
                                Some(ts) => format!(
                                    "Stand {} · {}",
                                    format_time_hm(ts),
                                    if provider == "codex" {
                                        "alle 30 s"
                                    } else {
                                        "alle 90 s"
                                    }
                                ),
                                None => "Verbrauch & Details".to_owned(),
                            }),
                        ))
                        .child(
                            div()
                                .id("comp-usage-open-settings")
                                .cursor_pointer()
                                .text_size(em(10.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.accent)
                                .hover(|s| s.opacity(0.82))
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.usage_popover_open = false;
                                    this.open_settings(SettingsTab::Usage, cx);
                                }))
                                .child("Details →"),
                        ),
                )
                .into_any_element();

            anchor.child(anchored_above_right_popover("composer-usage-pop", card))
        })
        .into_any_element()
}

fn render_chat_mode_card(
    app: &QuorumApp,
    current: &str,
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
            let selected = id == current;
            div()
                .id(SharedString::from(format!("chatkind-{id}")))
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
                    this.switch_chat_mode_active(id, cx);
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

fn render_mode_card(
    app: &QuorumApp,
    meta: &ComposerMeta,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let prov = meta.provider.clone();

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
            let p = prov.clone();
            let cid = choice.id;
            let ico_color = if cid == "full" {
                theme.bad
            } else {
                theme.muted
            };
            div()
                .id(SharedString::from(format!("mode-choice-{cid}")))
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
                    this.store.update_active_options(|opts| {
                        apply_mode_patch(&p, cid, opts);
                    });
                    this.mode_popover_open = false;
                    cx.notify();
                }))
                .child(div().pt(em(2.0)).child(icon(choice.icon, 15.0, ico_color)))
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
                                .child(choice.label),
                        )
                        .child(
                            div()
                                .text_size(em(11.0))
                                .text_color(theme.subtle)
                                .child(choice.hint),
                        ),
                )
                .when(selected, |row| {
                    row.child(div().pt(em(2.0)).child(icon("check", 14.0, theme.accent)))
                })
        }))
        .child(div().my(em(4.0)).child(h_divider(theme)))
        .child(
            div()
                .id("mode-open-cli-options")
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
                    this.mode_popover_open = false;
                    this.store.options_open = true;
                    cx.notify();
                }))
                .child(icon("sliders-horizontal", 14.0, theme.muted))
                .child(div().text_size(em(12.5)).child("Weitere CLI-Optionen …")),
        )
        .into_any_element()
}

fn render_tune_card(
    app: &QuorumApp,
    meta: &ComposerMeta,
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
                let label = match entry.as_deref() {
                    Some(val) => effort_label(&meta.provider, val),
                    None => "Auto",
                };
                let next_val = entry.clone();
                div()
                    .id(SharedString::from(format!("eff-choice-{key}")))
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
                        let next = next_val.clone();
                        this.store.update_active_options(|opts| {
                            opts.effort = next;
                        });
                        if close_on_effort {
                            this.effort_popover_open = false;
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
                let next_val = tier_id.clone();
                div()
                    .id(SharedString::from(format!("speed-choice-{key}")))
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
                        let next = next_val.clone();
                        this.store.update_active_options(|opts| {
                            opts.speed = next;
                        });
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
            col.when(has_efforts || has_speeds, |d| {
                d.child(div().my(em(4.0)).child(h_divider(theme)))
            })
            .child(
                div()
                    .id("tune-ultracode-toggle")
                    .w_full()
                    .px(em(10.0))
                    .py(em(8.0))
                    .rounded(theme.radius_sm)
                    .flex()
                    .items_center()
                    .gap(em(10.0))
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.hover))
                    .on_click(cx.listener(|this, _ev, _win, cx| {
                        this.store.update_active_options(|opts| {
                            opts.ultracode = Some(!opts.ultracode.unwrap_or(false));
                        });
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
                        "tune-ultracode-switch",
                        theme,
                        meta.ultracode,
                    )),
            )
        })
        .into_any_element()
}

fn render_goal_card(
    app: &QuorumApp,
    meta: &ComposerMeta,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;
    let max_choices: &[(u32, &str)] = &[(5, "5"), (12, "12"), (25, "25"), (50, "50"), (0, "∞")];
    let active_sid = meta.session_id.clone();

    island_float(theme)
        .id("goal-popover-card")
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
                .id("goal-arm-toggle-row")
                .px(em(9.0))
                .py(em(7.0))
                .rounded(theme.radius_sm)
                .bg(if app.goal_mode_armed {
                    theme.accent_soft
                } else {
                    theme.surface
                })
                .border_1()
                .border_color(if app.goal_mode_armed {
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
                    this.goal_mode_armed = !this.goal_mode_armed;
                    cx.notify();
                }))
                .child(
                    div()
                        .text_size(em(12.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(if app.goal_mode_armed {
                            theme.accent
                        } else {
                            theme.text
                        })
                        .child(tr(lang, "Nächste Nachricht als Ziel")),
                )
                .child(toggle_pill_animated(
                    "goal-arm-pill",
                    theme,
                    app.goal_mode_armed,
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
                            let selected = app.goal_max_iterations == count;
                            btn_ghost(theme)
                                .id(SharedString::from(format!("goal-max-{count}")))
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
                                    this.goal_max_iterations = count;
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
                .child(app.goal_verify_input.clone())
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
                        .id("goal-pop-stop")
                        .w_full()
                        .justify_center()
                        .gap(em(6.0))
                        .bg(theme.bad_soft)
                        .border_color(with_alpha(theme.bad, 0.4))
                        .text_color(theme.bad)
                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                            this.stop_goal_in_session(&active_sid, cx);
                            this.goal_popover_open = false;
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
