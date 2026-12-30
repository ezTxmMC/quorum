use super::{
    participant_accent, participant_color_rail, render_conversation_image_card,
    render_generating_image_card, render_stance_pill,
};
use crate::app::QuorumApp;
use crate::i18n::{Lang, tr};
use crate::state::conversation::{
    ConversationSession, ConversationStatus, ConversationTurn, ParticipantStance,
    evaluate_consensus, format_elapsed,
};
use crate::theme::{Theme, em, with_alpha};
use crate::ui::brand::provider_mark;
use crate::ui::icons::icon;
use crate::ui::markdown::{MarkdownContext, fmt_tokens, render_markdown_with_context};
use crate::ui::motion::{
    attach_smooth_scroll_y, disclosure_chevron, disclosure_enter, msg_send_in, pulsing_text,
    smooth_scroll_y_nested, spinning_icon,
};
use crate::ui::primitives::{
    animated_progress_bar, badge, btn_primary, composer_shell, status_dot,
};
use gpui::{AnyElement, Context, FontWeight, SharedString, div, prelude::*};

pub fn render_stream_view(
    app: &QuorumApp,
    conv: &ConversationSession,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = app.theme;
    let lang = app.lang;
    let consensus = evaluate_consensus(conv);
    let md_ctx = MarkdownContext {
        cwd: conv.cwd.clone(),
        on_open_file: None,
    };

    let active_turn_id: Option<String> = app
        .conversation_runs
        .values()
        .find(|r| r.conversation_id == conv.id && !r.is_synthesis)
        .map(|r| r.turn_id.clone());

    let time_pct: Option<f32> = conv.duration_limit_secs.map(|limit| {
        if limit == 0 {
            100.0
        } else {
            ((conv.elapsed_secs as f32 / limit as f32) * 100.0).clamp(0.0, 100.0)
        }
    });

    div()
        .size_full()
        .flex()
        .flex_col()
        .overflow_hidden()
        // Roundtable roster + consensus & timer bar
        .child(
            div()
                .w_full()
                .px(em(16.0))
                .py(em(10.0))
                .border_b_1()
                .border_color(with_alpha(theme.border, 0.8))
                .bg(with_alpha(theme.base, 0.22))
                .flex()
                .flex_col()
                .gap(em(9.0))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(em(7.0))
                        .children(conv.participants.iter().enumerate().map(|(idx, p)| {
                            let is_speaking = conv.status == ConversationStatus::Running
                                && conv.active_participant_index == Some(idx);
                            let (stance, ready) = consensus
                                .stances
                                .iter()
                                .find(|(pid, _, _)| pid == &p.id)
                                .map_or((ParticipantStance::Pending, false), |(_, s, r)| (*s, *r));
                            let accent = participant_accent(p.color_hex);

                            div()
                                .px(em(9.0))
                                .py(em(5.0))
                                .rounded_full()
                                .border_1()
                                .border_color(if is_speaking {
                                    with_alpha(accent, 0.72)
                                } else {
                                    theme.border
                                })
                                .bg(if is_speaking {
                                    with_alpha(accent, 0.16)
                                } else {
                                    with_alpha(theme.surface, 0.65)
                                })
                                .flex()
                                .items_center()
                                .gap(em(6.5))
                                .child(if is_speaking {
                                    spinning_icon(
                                        SharedString::from(format!("conv-spk-{idx}")),
                                        "loader-circle",
                                        12.5,
                                        accent,
                                    )
                                    .into_any_element()
                                } else {
                                    status_dot(accent, em(7.0)).into_any_element()
                                })
                                .child(provider_mark(&p.provider, 13.5))
                                .child(
                                    div()
                                        .text_size(em(11.5))
                                        .font_weight(if is_speaking {
                                            FontWeight::SEMIBOLD
                                        } else {
                                            FontWeight::MEDIUM
                                        })
                                        .text_color(theme.text)
                                        .child(SharedString::from(p.name.clone())),
                                )
                                .when(!p.role.trim().is_empty(), |row| {
                                    row.child(
                                        div()
                                            .text_size(em(10.5))
                                            .text_color(theme.subtle)
                                            .child(SharedString::from(p.role.clone())),
                                    )
                                })
                                .child(render_stance_pill(&theme, lang, stance, ready))
                        })),
                )
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .gap(em(14.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w(em(140.0))
                                .flex()
                                .flex_col()
                                .gap(em(3.5))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .text_size(em(10.5))
                                        .text_color(theme.subtle)
                                        .child(tr(lang, "Konsens-Fortschritt"))
                                        .child(
                                            div()
                                                .font_family(theme.code_font)
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(if consensus.reached {
                                                    theme.ok
                                                } else {
                                                    theme.text
                                                })
                                                .child(SharedString::from(format!(
                                                    "{}% ({}/{})",
                                                    consensus.consensus_pct,
                                                    consensus.agreed_count,
                                                    conv.participants.len()
                                                ))),
                                        ),
                                )
                                .child(animated_progress_bar(
                                    "conv-consensus-bar",
                                    &theme,
                                    consensus.consensus_pct as f32,
                                    5.0,
                                    if consensus.reached {
                                        theme.ok
                                    } else {
                                        theme.accent
                                    },
                                )),
                        )
                        .when_some(time_pct, |row, pct| {
                            let limit = conv.duration_limit_secs.unwrap_or(0);
                            row.child(
                                div()
                                    .w(em(190.0))
                                    .flex_shrink_0()
                                    .flex()
                                    .flex_col()
                                    .gap(em(3.5))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .text_size(em(10.5))
                                            .text_color(theme.subtle)
                                            .child(tr(lang, "Zeitbudget"))
                                            .child(
                                                div()
                                                    .font_family(theme.code_font)
                                                    .text_color(if pct >= 85.0 {
                                                        theme.warn
                                                    } else {
                                                        theme.muted
                                                    })
                                                    .child(SharedString::from(format!(
                                                        "{} / {}",
                                                        format_elapsed(conv.elapsed_secs),
                                                        format_elapsed(limit)
                                                    ))),
                                            ),
                                    )
                                    .child(animated_progress_bar(
                                        "conv-timer-bar",
                                        &theme,
                                        pct,
                                        5.0,
                                        if pct >= 85.0 {
                                            theme.warn
                                        } else {
                                            with_alpha(theme.accent, 0.72)
                                        },
                                    )),
                            )
                        }),
                ),
        )
        // Live turn feed
        .child(
            attach_smooth_scroll_y(
                div().id("conv-stream-scroll"),
                "conv-stream-scroll",
                &app.conv_ui.stream_scroll,
            )
            .flex_1()
            .min_h_0()
            .w_full()
            .px(em(18.0))
            .py(em(16.0))
            .child(
                div()
                    .w_full()
                    .max_w(em(840.0))
                    .mx_auto()
                    .pb(em(20.0))
                    .flex()
                    .flex_col()
                    .gap(em(12.0))
                    // Topic Context Banner
                    .child(
                        div()
                            .w_full()
                            .px(em(14.0))
                            .py(em(10.0))
                            .rounded(theme.radius)
                            .border_1()
                            .border_color(with_alpha(theme.accent, 0.25))
                            .bg(with_alpha(theme.accent_soft, 0.42))
                            .flex()
                            .flex_col()
                            .gap(em(4.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(em(6.0))
                                    .text_size(em(10.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.accent)
                                    .child(icon("flag", 11.5, theme.accent))
                                    .child(tr(lang, "THEMA DER DISKUSSION")),
                            )
                            .child(
                                div()
                                    .text_size(em(13.0))
                                    .line_height(em(20.0))
                                    .text_color(theme.text)
                                    .child(SharedString::from(conv.topic.clone())),
                            ),
                    )
                    .children({
                        let latest_img_id = conv.latest_image().map(|img| img.id.as_str());
                        let is_busy = conv.status.is_active();
                        let mut timeline: Vec<AnyElement> = Vec::new();
                        for (idx, turn) in conv.turns.iter().enumerate() {
                            let is_live = active_turn_id.as_deref() == Some(turn.id.as_str());
                            let think_open =
                                app.conv_ui.expanded_thinking.contains(&turn.id) || is_live;
                            timeline.push(render_turn_card(
                                TurnRenderCtx {
                                    theme: &theme,
                                    lang,
                                    md_ctx: &md_ctx,
                                    idx,
                                    is_live,
                                    think_open,
                                },
                                turn,
                                cx,
                            ));
                            let turn_end = idx + 1;
                            for img in conv
                                .images
                                .iter()
                                .filter(|i| i.after_turn_count == turn_end)
                            {
                                let is_latest = latest_img_id == Some(img.id.as_str());
                                timeline.push(render_conversation_image_card(
                                    app,
                                    img,
                                    is_latest,
                                    is_busy,
                                    "conv-stream-img",
                                    cx,
                                ));
                            }
                        }
                        for img in conv.images.iter().filter(|i| {
                            i.after_turn_count == 0 || i.after_turn_count > conv.turns.len()
                        }) {
                            let is_latest = latest_img_id == Some(img.id.as_str());
                            timeline.push(render_conversation_image_card(
                                app,
                                img,
                                is_latest,
                                is_busy,
                                "conv-stream-img",
                                cx,
                            ));
                        }
                        timeline
                    })
                    .when(conv.status == ConversationStatus::GeneratingImage, |col| {
                        col.child(render_generating_image_card(&theme, lang))
                    })
                    .when_some(conv.last_error.clone(), |col, err| {
                        col.child(
                            div()
                                .w_full()
                                .px(em(12.0))
                                .py(em(9.0))
                                .rounded(theme.radius_sm)
                                .border_1()
                                .border_color(with_alpha(theme.bad, 0.35))
                                .bg(theme.bad_soft)
                                .flex()
                                .items_center()
                                .gap(em(8.0))
                                .text_size(em(12.0))
                                .text_color(theme.bad)
                                .child(icon("circle-alert", 14.0, theme.bad))
                                .child(SharedString::from(err)),
                        )
                    }),
            ),
        )
        // Bottom Moderator Interjection Bar
        .child(
            div()
                .w_full()
                .px(em(16.0))
                .py(em(10.0))
                .border_t_1()
                .border_color(theme.border)
                .bg(with_alpha(theme.surface, 0.35))
                .child(
                    composer_shell(&theme)
                        .w_full()
                        .max_w(em(840.0))
                        .mx_auto()
                        .px(em(12.0))
                        .py(em(7.0))
                        .flex()
                        .items_center()
                        .gap(em(10.0))
                        .child(icon("messages-square", 15.0, theme.accent))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(app.conv_ui.interject_input.clone()),
                        )
                        .child(
                            btn_primary(&theme)
                                .id("conv-interject-send")
                                .px(em(12.0))
                                .py(em(5.5))
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.interject_conversation(cx);
                                }))
                                .child(icon("send", 12.0, theme.accent_fg))
                                .child(tr(lang, "Einwerfen")),
                        ),
                ),
        )
        .into_any_element()
}

#[derive(Clone, Copy)]
struct TurnRenderCtx<'a> {
    theme: &'a Theme,
    lang: Lang,
    md_ctx: &'a MarkdownContext,
    idx: usize,
    is_live: bool,
    think_open: bool,
}

fn render_turn_card(
    ctx: TurnRenderCtx<'_>,
    turn: &ConversationTurn,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let TurnRenderCtx {
        theme,
        lang,
        md_ctx,
        idx,
        is_live,
        think_open,
    } = ctx;
    if turn.is_moderator() {
        return div()
            .w_full()
            .flex()
            .justify_end()
            .child(
                div()
                    .max_w(em(640.0))
                    .px(em(14.0))
                    .py(em(10.0))
                    .rounded(theme.radius_lg)
                    .border_1()
                    .border_color(with_alpha(theme.accent, 0.38))
                    .bg(theme.accent_soft)
                    .flex()
                    .flex_col()
                    .gap(em(4.5))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(em(6.0))
                            .text_size(em(11.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.accent)
                            .child(icon("send", 11.0, theme.accent))
                            .child(SharedString::from(turn.speaker_name.clone())),
                    )
                    .child(
                        div()
                            .text_size(em(13.0))
                            .line_height(em(20.0))
                            .text_color(theme.text)
                            .child(SharedString::from(turn.text.clone())),
                    ),
            )
            .into_any_element();
    }

    let accent = participant_accent(turn.color_hex);
    let mut meta_parts: Vec<String> = Vec::new();
    if turn.duration_ms > 0 {
        meta_parts.push(format!("{:.1}s", turn.duration_ms as f64 / 1000.0));
    }
    if turn.output_tokens > 0 {
        meta_parts.push(format!("↓ {}", fmt_tokens(turn.output_tokens)));
    }
    let meta_str = meta_parts.join(" · ");
    let think_id = turn.id.clone();

    msg_send_in(
        SharedString::from(format!("conv-turn-card-in-{}", turn.id)),
        div()
            .w_full()
            .p(em(13.0))
            .rounded(theme.radius_lg)
            .border_1()
            .border_color(if is_live {
                with_alpha(accent, 0.55)
            } else if turn.error.is_some() {
                with_alpha(theme.bad, 0.40)
            } else {
                theme.border
            })
            .bg(with_alpha(theme.surface, 0.62))
            .flex()
            .items_stretch()
            .gap(em(12.0))
            .child(participant_color_rail(turn.color_hex))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(em(8.0))
                    // Speaker header
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .gap(em(8.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(em(7.5))
                                    .child(provider_mark(&turn.provider, 15.0))
                                    .child(
                                        div()
                                            .text_size(em(13.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(theme.text)
                                            .child(SharedString::from(turn.speaker_name.clone())),
                                    )
                                    .when(!turn.speaker_role.trim().is_empty(), |row| {
                                        row.child(badge(
                                            theme,
                                            turn.speaker_role.clone(),
                                            accent,
                                            with_alpha(accent, 0.14),
                                        ))
                                    })
                                    .child(
                                        div()
                                            .px(em(6.0))
                                            .py(em(1.5))
                                            .rounded(theme.radius_sm)
                                            .bg(with_alpha(theme.base, 0.55))
                                            .font_family(theme.code_font)
                                            .text_size(em(10.0))
                                            .text_color(theme.subtle)
                                            .child(SharedString::from(format!(
                                                "R{}",
                                                turn.round.max(1)
                                            ))),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(em(8.0))
                                    .when(!meta_str.is_empty(), |row| {
                                        row.child(
                                            div()
                                                .font_family(theme.code_font)
                                                .text_size(em(10.5))
                                                .text_color(theme.subtle)
                                                .child(SharedString::from(meta_str)),
                                        )
                                    })
                                    .child(if is_live {
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(em(5.0))
                                            .child(spinning_icon(
                                                SharedString::from(format!("conv-turn-spin-{idx}")),
                                                "loader-circle",
                                                12.0,
                                                accent,
                                            ))
                                            .child(pulsing_text(
                                                SharedString::from(format!("conv-turn-live-{idx}")),
                                                div()
                                                    .text_size(em(11.0))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(accent)
                                                    .child(tr(lang, "Argumentiert …")),
                                            ))
                                            .into_any_element()
                                    } else {
                                        render_stance_pill(
                                            theme,
                                            lang,
                                            turn.stance,
                                            turn.consensus_ready,
                                        )
                                    }),
                            ),
                    )
                    // Optional thinking trace
                    .when(!turn.thinking.trim().is_empty(), |col| {
                        let count = turn.thinking.chars().count();
                        col.child(
                            div()
                                .w_full()
                                .rounded(theme.radius_sm)
                                .border_1()
                                .border_color(with_alpha(theme.border, 0.8))
                                .bg(with_alpha(theme.base, 0.30))
                                .overflow_hidden()
                                .child(
                                    div()
                                        .id(SharedString::from(format!("conv-think-{idx}")))
                                        .w_full()
                                        .px(em(10.0))
                                        .py(em(5.5))
                                        .flex()
                                        .items_center()
                                        .gap(em(6.5))
                                        .cursor_pointer()
                                        .hover(|s| s.bg(with_alpha(theme.hover, 0.5)))
                                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                                            this.toggle_conversation_turn_thinking(
                                                think_id.clone(),
                                                cx,
                                            );
                                        }))
                                        .child(icon(
                                            "brain",
                                            12.5,
                                            if is_live { accent } else { theme.subtle },
                                        ))
                                        .child(
                                            div()
                                                .text_size(em(11.5))
                                                .text_color(theme.subtle)
                                                .child(SharedString::from(format!(
                                                    "{} ({count})",
                                                    tr(lang, "Gedankengang")
                                                ))),
                                        )
                                        .child(disclosure_chevron(
                                            SharedString::from(format!("conv-think-chev-{idx}")),
                                            think_open,
                                            11.5,
                                            theme.subtle,
                                        )),
                                )
                                .when(think_open, |d| {
                                    d.child(disclosure_enter(
                                        SharedString::from(format!("conv-think-open-{idx}")),
                                        smooth_scroll_y_nested(SharedString::from(format!(
                                            "conv-think-body-{idx}"
                                        )))
                                        .w_full()
                                        .max_h(em(160.0))
                                        .px(em(10.0))
                                        .py(em(7.0))
                                        .border_t_1()
                                        .border_color(with_alpha(theme.border, 0.7))
                                        .text_size(em(12.0))
                                        .line_height(em(18.0))
                                        .text_color(theme.muted)
                                        .child(SharedString::from(turn.thinking.clone())),
                                    ))
                                }),
                        )
                    })
                    // Turn body
                    .child(if let Some(ref err) = turn.error {
                        div()
                            .text_size(em(12.0))
                            .text_color(theme.bad)
                            .child(SharedString::from(err.clone()))
                            .into_any_element()
                    } else if turn.text.trim().is_empty() && is_live {
                        pulsing_text(
                            SharedString::from(format!("conv-wait-body-{idx}")),
                            div()
                                .text_size(em(12.5))
                                .text_color(theme.subtle)
                                .child(tr(lang, "Formuliert Beitrag …")),
                        )
                        .into_any_element()
                    } else {
                        render_markdown_with_context(
                            theme,
                            lang,
                            &turn.text,
                            &format!("conv-turn-{}", turn.id),
                            is_live,
                            md_ctx,
                        )
                    }),
            ),
    )
}
