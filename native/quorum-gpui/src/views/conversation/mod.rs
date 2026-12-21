mod result;
mod setup;
mod stream;

use crate::app::{ConversationViewMode, QuorumApp};
use crate::i18n::{Lang, tr};
use crate::state::catalog::{
    all_models_for_provider, enabled_providers, is_model_hidden, model_display_label, provider_meta,
};
use crate::state::conversation::{
    ConversationSession, ConversationStatus, ParticipantStance, ROLE_SUGGESTIONS,
    evaluate_consensus, format_elapsed,
};
use crate::theme::{Theme, em, rgb_u32, with_alpha};
use crate::ui::brand::provider_mark;
use crate::ui::icons::icon;
use crate::ui::motion::{pop_in, smooth_scroll_y, spinning_icon};
use crate::ui::primitives::{
    SegmentedOption, badge, btn, btn_ghost, btn_primary, icon_btn, icon_for_btn, island_float,
    segmented_slider, simple_tooltip, status_dot,
};
use gpui::{AnyElement, Context, FontWeight, MouseButton, SharedString, div, prelude::*, px};

pub fn render_conversation_view(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = app.theme;
    let lang = app.lang;

    let Some(conv) = app.store.active_conversation().cloned() else {
        return div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(em(12.0))
            .child(icon("messages-square", 28.0, theme.accent))
            .child(
                div()
                    .text_size(em(15.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text)
                    .child(tr(lang, "KI-Diskussion")),
            )
            .child(
                btn_primary(&theme)
                    .id("conv-empty-create")
                    .on_click(cx.listener(|this, _ev, _win, cx| {
                        this.create_new_conversation(cx);
                    }))
                    .child(icon("plus", 13.0, theme.accent_fg))
                    .child(tr(lang, "Neue Diskussion")),
            )
            .into_any_element();
    };

    let is_draft_setup = conv.status == ConversationStatus::Draft && conv.turns.is_empty();
    let has_result = conv.result.is_some();

    let body: AnyElement = if is_draft_setup {
        setup::render_setup_view(app, &conv, cx)
    } else {
        let effective_mode = match app.conv_ui.view_mode {
            ConversationViewMode::Result if has_result => ConversationViewMode::Result,
            ConversationViewMode::Split if has_result => ConversationViewMode::Split,
            ConversationViewMode::Raw if has_result => ConversationViewMode::Raw,
            _ => ConversationViewMode::Transcript,
        };

        let content_area: AnyElement = match effective_mode {
            ConversationViewMode::Result => result::render_result_view(app, &conv, cx),
            ConversationViewMode::Raw => result::render_raw_view(app, &conv, cx),
            ConversationViewMode::Transcript => stream::render_stream_view(app, &conv, cx),
            ConversationViewMode::Split => div()
                .flex_1()
                .min_h_0()
                .w_full()
                .flex()
                .overflow_hidden()
                .child(
                    div()
                        .w(gpui::relative(0.42))
                        .min_w(em(300.0))
                        .h_full()
                        .border_r_1()
                        .border_color(theme.border)
                        .flex()
                        .flex_col()
                        .overflow_hidden()
                        .child(stream::render_stream_view(app, &conv, cx)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .flex()
                        .flex_col()
                        .overflow_hidden()
                        .child(result::render_result_view(app, &conv, cx)),
                )
                .into_any_element(),
        };

        div()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .when(!app.conv_ui.focus_reader, |col| {
                col.child(render_arena_header(app, &conv, effective_mode, cx))
            })
            .child(div().flex_1().min_h_0().w_full().flex().child(content_area))
            .into_any_element()
    };

    div()
        .relative()
        .size_full()
        .flex()
        .flex_col()
        .overflow_hidden()
        .child(body)
        .when_some(
            app.conv_ui.picker_participant_id.clone(),
            |layer, target_id| layer.child(render_participant_picker_modal(app, &target_id, cx)),
        )
        .when_some(
            app.conv_ui.editing_role_participant_id.clone(),
            |layer, pid| layer.child(render_role_editor_modal(app, &conv, &pid, cx)),
        )
        .into_any_element()
}

fn render_arena_header(
    app: &QuorumApp,
    conv: &ConversationSession,
    active_mode: ConversationViewMode,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = app.theme;
    let lang = app.lang;
    let has_result = conv.result.is_some();
    let consensus = evaluate_consensus(conv);

    let elapsed_label = match conv.duration_limit_secs {
        Some(limit) => format!(
            "{} / {}",
            format_elapsed(conv.elapsed_secs),
            format_elapsed(limit)
        ),
        None => format_elapsed(conv.elapsed_secs),
    };
    let round_label = format!(
        "{} {}/{}",
        tr(lang, "Runde"),
        conv.current_round.max(1),
        conv.max_rounds.max(1)
    );

    let mode_idx = match active_mode {
        ConversationViewMode::Result => 0,
        ConversationViewMode::Split => 1,
        ConversationViewMode::Transcript => 2,
        ConversationViewMode::Raw => 3,
    };
    let entity = cx.entity().clone();
    let mode_slider: Option<AnyElement> = has_result.then(|| {
        let options = vec![
            SegmentedOption {
                id: "conv-view-result",
                label: SharedString::from(tr(lang, "Ansicht")),
                icon: Some("eye"),
                dot: None,
            },
            SegmentedOption {
                id: "conv-view-split",
                label: SharedString::from("Split"),
                icon: Some("layout-panel-left"),
                dot: None,
            },
            SegmentedOption {
                id: "conv-view-stream",
                label: SharedString::from(tr(lang, "Diskussion")),
                icon: Some("messages-square"),
                dot: None,
            },
            SegmentedOption {
                id: "conv-view-raw",
                label: SharedString::from(tr(lang, "Quelltext")),
                icon: Some("code-2"),
                dot: None,
            },
        ];
        div()
            .w(em(352.0))
            .flex_shrink_0()
            .child(segmented_slider(
                "conv-mode-slider",
                &theme,
                options,
                mode_idx,
                move |idx, _win, cx| {
                    let next = match idx {
                        0 => ConversationViewMode::Result,
                        1 => ConversationViewMode::Split,
                        2 => ConversationViewMode::Transcript,
                        _ => ConversationViewMode::Raw,
                    };
                    entity.update(cx, |this, cx| {
                        this.set_conversation_view_mode(next, cx);
                    });
                },
            ))
            .into_any_element()
    });

    div()
        .w_full()
        .px(em(16.0))
        .py(em(10.0))
        .border_b_1()
        .border_color(theme.border)
        .bg(with_alpha(theme.surface, 0.45))
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(em(10.0))
        .child(
            div()
                .flex_1()
                .min_w(em(200.0))
                .flex()
                .items_center()
                .gap(em(10.0))
                .child(render_status_pill(&theme, lang, conv.status))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(em(1.5))
                        .child(
                            div()
                                .text_size(em(13.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text)
                                .truncate()
                                .child(SharedString::from(conv.title.clone())),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(em(8.0))
                                .text_size(em(11.0))
                                .text_color(theme.subtle)
                                .child(SharedString::from(round_label))
                                .child("·")
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(em(3.5))
                                        .font_family(theme.code_font)
                                        .child(icon("clock", 11.0, theme.subtle))
                                        .child(SharedString::from(elapsed_label)),
                                )
                                .child("·")
                                .child(SharedString::from(format!(
                                    "{} {}%",
                                    tr(lang, "Konsens"),
                                    consensus.consensus_pct
                                ))),
                        ),
                ),
        )
        .when_some(mode_slider, |row, slider| row.child(slider))
        .child(
            div()
                .flex()
                .items_center()
                .gap(em(6.0))
                .when(conv.status == ConversationStatus::Running, |row| {
                    row.child(
                        btn(&theme)
                            .id("conv-hdr-pause")
                            .on_click(cx.listener(|this, _ev, _win, cx| {
                                this.pause_conversation(cx);
                            }))
                            .child(icon("pause", 12.5, theme.warn))
                            .child(tr(lang, "Pausieren")),
                    )
                    .child(
                        btn_primary(&theme)
                            .id("conv-hdr-synth")
                            .on_click(cx.listener(|this, _ev, _win, cx| {
                                this.force_synthesize_conversation(cx);
                            }))
                            .child(icon("sparkles", 12.5, theme.accent_fg))
                            .child(tr(lang, "Jetzt zusammenfassen")),
                    )
                })
                .when(conv.status == ConversationStatus::Synthesizing, |row| {
                    row.child(
                        btn(&theme)
                            .id("conv-hdr-stop-synth")
                            .on_click(cx.listener(|this, _ev, _win, cx| {
                                this.pause_conversation(cx);
                            }))
                            .child(icon("square", 11.5, theme.bad))
                            .child(tr(lang, "Stoppen")),
                    )
                })
                .when(
                    matches!(
                        conv.status,
                        ConversationStatus::Paused
                            | ConversationStatus::Completed
                            | ConversationStatus::Error
                    ),
                    |row| {
                        row.child(
                            btn(&theme)
                                .id("conv-hdr-resume")
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.start_or_resume_conversation(cx);
                                }))
                                .child(icon("play", 12.0, theme.ok))
                                .child(if conv.status == ConversationStatus::Completed {
                                    tr(lang, "Weiterdiskutieren")
                                } else {
                                    tr(lang, "Fortsetzen")
                                }),
                        )
                        .when(!conv.turns.is_empty(), |r| {
                            r.child(
                                btn_ghost(&theme)
                                    .id("conv-hdr-resynth")
                                    .on_click(cx.listener(|this, _ev, _win, cx| {
                                        this.force_synthesize_conversation(cx);
                                    }))
                                    .child(icon("sparkles", 12.0, theme.accent))
                                    .child(if has_result {
                                        tr(lang, "Neu generieren")
                                    } else {
                                        tr(lang, "Zusammenfassen")
                                    }),
                            )
                        })
                    },
                ),
        )
        .into_any_element()
}

pub(super) fn render_status_pill(
    theme: &Theme,
    lang: Lang,
    status: ConversationStatus,
) -> AnyElement {
    let (tone, bg) = match status {
        ConversationStatus::Running => (theme.accent, theme.accent_soft),
        ConversationStatus::Synthesizing => (theme.warn, theme.warn_soft),
        ConversationStatus::Completed => (theme.ok, theme.ok_soft),
        ConversationStatus::Error => (theme.bad, theme.bad_soft),
        ConversationStatus::Paused | ConversationStatus::Draft => (theme.muted, theme.surface),
    };
    let leading: AnyElement = if status.is_active() {
        spinning_icon("conv-status-spin", "loader-circle", 12.0, tone).into_any_element()
    } else if status == ConversationStatus::Completed {
        icon("check-circle-2", 12.0, tone)
    } else {
        status_dot(tone, em(7.0)).into_any_element()
    };

    div()
        .flex()
        .items_center()
        .gap(em(5.5))
        .px(em(9.0))
        .py(em(4.0))
        .rounded_full()
        .bg(bg)
        .border_1()
        .border_color(with_alpha(tone, 0.30))
        .text_size(em(11.0))
        .font_weight(FontWeight::MEDIUM)
        .text_color(tone)
        .flex_shrink_0()
        .child(leading)
        .child(SharedString::from(status.label(lang)))
        .into_any_element()
}

pub(super) fn render_stance_pill(
    theme: &Theme,
    lang: Lang,
    stance: ParticipantStance,
    consensus_ready: bool,
) -> AnyElement {
    let (tone, bg) = match stance {
        ParticipantStance::Agree => (theme.ok, theme.ok_soft),
        ParticipantStance::Partial => (theme.warn, theme.warn_soft),
        ParticipantStance::Disagree => (theme.bad, theme.bad_soft),
        ParticipantStance::Pending => (theme.subtle, with_alpha(theme.surface, 0.8)),
    };
    div()
        .flex()
        .items_center()
        .gap(em(4.0))
        .px(em(7.0))
        .py(em(2.0))
        .rounded_full()
        .bg(bg)
        .border_1()
        .border_color(with_alpha(tone, 0.28))
        .text_size(em(10.5))
        .font_weight(FontWeight::MEDIUM)
        .text_color(tone)
        .flex_shrink_0()
        .child(icon(stance.icon(), 11.0, tone))
        .child(SharedString::from(stance.label(lang)))
        .when(consensus_ready, |d| {
            d.child(icon("sparkles", 10.5, theme.ok))
        })
        .into_any_element()
}

fn render_participant_picker_modal(
    app: &QuorumApp,
    target_id: &str,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = app.theme;
    let lang = app.lang;
    let providers = enabled_providers(
        &app.store.data.settings.provider_order,
        &app.store.data.settings.disabled_providers,
    );
    let active_prov = if providers.iter().any(|p| *p == app.conv_ui.picker_provider) {
        app.conv_ui.picker_provider.clone()
    } else {
        providers.first().copied().unwrap_or("claude").to_owned()
    };

    let custom = app
        .store
        .data
        .settings
        .custom_models
        .get(&active_prov)
        .map(Vec::as_slice);
    let models: Vec<_> = all_models_for_provider(&active_prov, &app.store.statuses, custom)
        .into_iter()
        .filter(|m| {
            !m.image.unwrap_or(false)
                && !is_model_hidden(&active_prov, &m.id, &app.store.data.settings.hidden_models)
        })
        .collect();

    let target_owned = target_id.to_owned();
    let title = if target_id == "__new__" {
        tr(lang, "Modell zur Diskussion hinzufügen")
    } else {
        tr(lang, "Teilnehmer-Modell wählen")
    };

    div()
        .id("conv-picker-backdrop")
        .absolute()
        .inset_0()
        .occlude()
        .bg(with_alpha(theme.base, 0.52))
        .flex()
        .items_center()
        .justify_center()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _ev, _win, cx| {
                this.close_conversation_popovers(cx);
            }),
        )
        .child(pop_in(
            "conv-model-picker-card",
            island_float(&theme)
                .w(em(580.0))
                .max_w(gpui::relative(0.92))
                .h(em(420.0))
                .flex()
                .flex_col()
                .overflow_hidden()
                .on_mouse_down(MouseButton::Left, |_ev, _win, cx| {
                    cx.stop_propagation();
                })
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
                                .gap(em(8.0))
                                .child(icon("cpu", 14.5, theme.accent))
                                .child(
                                    div()
                                        .text_size(em(13.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.text)
                                        .child(title),
                                ),
                        )
                        .child(
                            icon_btn(&theme, 24.0)
                                .id("conv-picker-close")
                                .tooltip(simple_tooltip(theme, tr(lang, "Schließen"), None))
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.close_conversation_popovers(cx);
                                }))
                                .child(icon_for_btn("x", 13.0, &theme)),
                        ),
                )
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .flex()
                        .overflow_hidden()
                        .child(
                            smooth_scroll_y("conv-picker-provs")
                                .w(em(186.0))
                                .h_full()
                                .border_r_1()
                                .border_color(theme.border)
                                .p(em(8.0))
                                .flex()
                                .flex_col()
                                .gap(em(3.0))
                                .children(providers.into_iter().map(|prov_id| {
                                    let meta = provider_meta(prov_id);
                                    let selected = prov_id == active_prov;
                                    let installed = app
                                        .store
                                        .statuses
                                        .get(prov_id)
                                        .is_some_and(|s| s.installed);
                                    let pid_click = prov_id.to_owned();
                                    div()
                                        .id(SharedString::from(format!("conv-pprov-{prov_id}")))
                                        .w_full()
                                        .px(em(9.0))
                                        .py(em(7.0))
                                        .rounded(theme.radius_sm)
                                        .bg(if selected {
                                            theme.accent_soft
                                        } else {
                                            gpui::transparent_black()
                                        })
                                        .border_1()
                                        .border_color(if selected {
                                            with_alpha(theme.accent, 0.35)
                                        } else {
                                            gpui::transparent_black()
                                        })
                                        .flex()
                                        .items_center()
                                        .gap(em(8.0))
                                        .cursor_pointer()
                                        .hover(|s| s.bg(theme.hover))
                                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                                            this.select_conversation_picker_provider(
                                                pid_click.clone(),
                                                cx,
                                            );
                                        }))
                                        .child(provider_mark(prov_id, 15.0))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .text_size(em(12.0))
                                                .font_weight(if selected {
                                                    FontWeight::SEMIBOLD
                                                } else {
                                                    FontWeight::NORMAL
                                                })
                                                .text_color(if selected {
                                                    theme.text
                                                } else {
                                                    theme.muted
                                                })
                                                .truncate()
                                                .child(meta.name),
                                        )
                                        .when(installed, |d| d.child(status_dot(theme.ok, em(5.5))))
                                })),
                        )
                        .child(
                            smooth_scroll_y("conv-picker-models")
                                .flex_1()
                                .min_w_0()
                                .h_full()
                                .p(em(8.0))
                                .flex()
                                .flex_col()
                                .gap(em(4.0))
                                .when(models.is_empty(), |col| {
                                    col.child(
                                        div()
                                            .p(em(16.0))
                                            .text_size(em(12.0))
                                            .text_color(theme.subtle)
                                            .child(tr(
                                                lang,
                                                "Keine Modelle für diesen Anbieter gefunden.",
                                            )),
                                    )
                                })
                                .children(models.into_iter().enumerate().map(|(idx, m)| {
                                    let label = model_display_label(&m);
                                    let prov_c = active_prov.clone();
                                    let mid_c = m.id.clone();
                                    let lbl_c = label.clone();
                                    let tgt_c = target_owned.clone();
                                    let is_legacy = m.legacy.unwrap_or(false);
                                    div()
                                        .id(SharedString::from(format!("conv-pm-{idx}")))
                                        .w_full()
                                        .px(em(10.0))
                                        .py(em(7.5))
                                        .rounded(theme.radius_sm)
                                        .border_1()
                                        .border_color(with_alpha(theme.border, 0.5))
                                        .bg(with_alpha(theme.surface, 0.4))
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap(em(8.0))
                                        .cursor_pointer()
                                        .hover(|s| {
                                            s.bg(theme.hover).border_color(theme.border_strong)
                                        })
                                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                                            this.pick_conversation_participant_model(
                                                &tgt_c,
                                                prov_c.clone(),
                                                mid_c.clone(),
                                                lbl_c.clone(),
                                                cx,
                                            );
                                        }))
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
                                                        .font_weight(FontWeight::MEDIUM)
                                                        .text_color(theme.text)
                                                        .truncate()
                                                        .child(SharedString::from(label)),
                                                )
                                                .child(
                                                    div()
                                                        .font_family(theme.code_font)
                                                        .text_size(em(10.5))
                                                        .text_color(theme.subtle)
                                                        .truncate()
                                                        .child(SharedString::from(m.id)),
                                                ),
                                        )
                                        .when(is_legacy, |d| {
                                            d.child(badge(
                                                &theme,
                                                tr(lang, "Älter"),
                                                theme.subtle,
                                                theme.surface,
                                            ))
                                        })
                                })),
                        ),
                ),
        ))
        .into_any_element()
}

fn render_role_editor_modal(
    app: &QuorumApp,
    conv: &ConversationSession,
    pid: &str,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = app.theme;
    let lang = app.lang;
    let participant = conv.participants.iter().find(|p| p.id == pid);
    let speaker_name = participant.map_or("Modell", |p| p.name.as_str()).to_owned();
    let accent: gpui::Hsla = participant.map_or(theme.accent, |p| participant_accent(p.color_hex));
    let pid_owned = pid.to_owned();

    div()
        .id("conv-role-backdrop")
        .absolute()
        .inset_0()
        .occlude()
        .bg(with_alpha(theme.base, 0.48))
        .flex()
        .items_center()
        .justify_center()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _ev, _win, cx| {
                this.close_conversation_popovers(cx);
            }),
        )
        .child(pop_in(
            "conv-role-editor-card",
            island_float(&theme)
                .w(em(400.0))
                .max_w(gpui::relative(0.9))
                .p(em(16.0))
                .flex()
                .flex_col()
                .gap(em(12.0))
                .on_mouse_down(MouseButton::Left, |_ev, _win, cx| {
                    cx.stop_propagation();
                })
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(em(8.0))
                                .child(status_dot(accent, em(8.0)))
                                .child(
                                    div()
                                        .text_size(em(13.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.text)
                                        .child(SharedString::from(format!(
                                            "{}: {speaker_name}",
                                            tr(lang, "Rolle / Perspektive")
                                        ))),
                                ),
                        )
                        .child(
                            icon_btn(&theme, 22.0)
                                .id("conv-role-close")
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.close_conversation_popovers(cx);
                                }))
                                .child(icon_for_btn("x", 12.0, &theme)),
                        ),
                )
                .child(app.conv_ui.role_input.clone())
                .child(div().flex().flex_wrap().gap(em(6.0)).children(
                    ROLE_SUGGESTIONS.iter().enumerate().map(|(i, &(de, en))| {
                        let label = if lang == Lang::En { en } else { de };
                        let pid_c = pid_owned.clone();
                        let role_c = label.to_owned();
                        div()
                            .id(SharedString::from(format!("conv-role-preset-{i}")))
                            .px(em(9.0))
                            .py(em(4.5))
                            .rounded_full()
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.surface)
                            .text_size(em(11.5))
                            .text_color(theme.text)
                            .cursor_pointer()
                            .hover(|s| s.bg(theme.hover).border_color(accent))
                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                this.set_participant_role(&pid_c, role_c.clone(), cx);
                            }))
                            .child(label)
                    }),
                ))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_end()
                        .gap(em(8.0))
                        .child(
                            btn_ghost(&theme)
                                .id("conv-role-cancel")
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.close_conversation_popovers(cx);
                                }))
                                .child(tr(lang, "Abbrechen")),
                        )
                        .child(
                            btn_primary(&theme)
                                .id("conv-role-save")
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.commit_participant_role(cx);
                                }))
                                .child(tr(lang, "Übernehmen")),
                        ),
                ),
        ))
        .into_any_element()
}

pub(super) fn participant_accent(color_hex: u32) -> gpui::Hsla {
    rgb_u32(color_hex).into()
}

pub(super) fn participant_color_rail(color_hex: u32) -> gpui::Div {
    div()
        .w(px(3.0))
        .self_stretch()
        .rounded_full()
        .bg(participant_accent(color_hex))
        .flex_shrink_0()
}
