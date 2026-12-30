use super::{
    participant_accent, render_conversation_image_card, render_generating_image_card,
    render_stance_pill,
};
use crate::app::{ConversationViewMode, QuorumApp};
use crate::i18n::{Lang, tr};
use crate::state::conversation::{
    ConversationResult, ConversationSession, ConversationStatus, ParticipantStance,
    evaluate_consensus, format_elapsed,
};
use crate::theme::{Theme, em, with_alpha};
use crate::ui::brand::provider_mark;
use crate::ui::icons::icon;
use crate::ui::markdown::{
    MarkdownContext, MarkdownDocStats, MarkdownTocEntry, analyze_markdown_document, fmt_tokens,
    render_markdown_document, render_raw_markdown_source,
};
use crate::ui::motion::{attach_smooth_scroll_y, pulsing_text, smooth_scroll_y, spinning_icon};
use crate::ui::primitives::{
    animated_progress_bar, btn, btn_ghost, btn_primary, composer_shell, icon_btn, icon_for_btn,
    section_eyebrow, simple_tooltip, status_dot,
};
use gpui::{AnyElement, Context, FontWeight, SharedString, div, prelude::*, px};

pub fn render_result_view(
    app: &QuorumApp,
    conv: &ConversationSession,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = app.theme;
    let lang = app.lang;
    let Some(res) = conv.result.as_ref() else {
        return div().size_full().into_any_element();
    };

    let is_live = conv.status == ConversationStatus::Synthesizing;
    let (toc, stats) = analyze_markdown_document(&res.markdown);
    let show_sidebar = app.conv_ui.show_toc && !app.conv_ui.focus_reader;
    let md_ctx = MarkdownContext {
        cwd: conv.cwd.clone(),
        on_open_file: None,
    };

    div()
        .size_full()
        .flex()
        .flex_col()
        .overflow_hidden()
        .child(render_result_toolbar(app, conv, res, is_live, cx))
        .child(
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .flex()
                .overflow_hidden()
                // Center Editorial Markdown Paper
                .child(
                    attach_smooth_scroll_y(
                        div().id("conv-result-scroll"),
                        "conv-result-scroll",
                        &app.conv_ui.result_scroll,
                    )
                    .flex_1()
                        .min_w_0()
                        .h_full()
                        .px(em(if app.conv_ui.focus_reader { 36.0 } else { 24.0 }))
                        .py(em(20.0))
                        .child(
                            div()
                                .w_full()
                                .max_w(em(if app.conv_ui.focus_reader { 880.0 } else { 820.0 }))
                                .mx_auto()
                                .pb(em(44.0))
                                .flex()
                                .flex_col()
                                .gap(em(16.0))
                                .when(!app.conv_ui.focus_reader, |col| {
                                    col.child(render_verdict_hero(&theme, lang, conv, res, is_live))
                                })
                                .when(conv.status == ConversationStatus::GeneratingImage, |col| {
                                    col.child(render_generating_image_card(&theme, lang))
                                })
                                .when(!conv.images.is_empty(), |col| {
                                    let latest_img_id =
                                        conv.latest_image().map(|img| img.id.as_str());
                                    let is_busy = conv.status.is_active();
                                    col.children(conv.images.iter().rev().map(|img| {
                                        let is_latest = latest_img_id == Some(img.id.as_str());
                                        render_conversation_image_card(
                                            app,
                                            img,
                                            is_latest,
                                            is_busy,
                                            "conv-res-img",
                                            cx,
                                        )
                                    }))
                                })
                                .child(
                                    div()
                                        .w_full()
                                        .px(em(28.0))
                                        .py(em(24.0))
                                        .rounded(theme.radius_island)
                                        .border_1()
                                        .border_color(if is_live {
                                            with_alpha(theme.accent, 0.38)
                                        } else {
                                            theme.border
                                        })
                                        .bg(with_alpha(theme.surface, 0.58))
                                        .child(if res.markdown.trim().is_empty() && is_live {
                                            div()
                                                .py(em(36.0))
                                                .flex()
                                                .flex_col()
                                                .items_center()
                                                .justify_center()
                                                .gap(em(10.0))
                                                .child(spinning_icon(
                                                    "conv-synth-hero-spin",
                                                    "loader-circle",
                                                    22.0,
                                                    theme.accent,
                                                ))
                                                .child(pulsing_text(
                                                    "conv-synth-wait-lbl",
                                                    div()
                                                        .text_size(em(13.5))
                                                        .font_weight(FontWeight::MEDIUM)
                                                        .text_color(theme.muted)
                                                        .child(tr(
                                                            lang,
                                                            "Erstelle strukturiertes Markdown-Ergebnis …",
                                                        )),
                                                ))
                                                .into_any_element()
                                        } else {
                                            render_markdown_document(
                                                &theme,
                                                lang,
                                                &res.markdown,
                                                &format!("conv-res-{}", conv.id),
                                                is_live,
                                                &md_ctx,
                                                app.conv_ui.highlighted_heading,
                                            )
                                        }),
                                ),
                        ),
                )
                // Right Insights & Outline Sidebar
                .when(show_sidebar, |row| {
                    row.child(render_result_sidebar(app, conv, &toc, &stats, cx))
                }),
        )
        // Allow following up directly from the Report view (skipped in Split mode where stream
        // already mounts the same input entity).
        .when(
            app.conv_ui.view_mode == ConversationViewMode::Result && !app.conv_ui.focus_reader,
            |col| {
                col.child(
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
                                .max_w(em(820.0))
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
                                        .id("conv-res-interject-send")
                                        .px(em(12.0))
                                        .py(em(5.5))
                                        .on_click(cx.listener(|this, _ev, _win, cx| {
                                            this.interject_conversation(cx);
                                        }))
                                        .child(icon("send", 12.0, theme.accent_fg))
                                        .child(tr(lang, "In Gruppe diskutieren")),
                                ),
                        ),
                )
            },
        )
        .into_any_element()
}

pub fn render_raw_view(
    app: &QuorumApp,
    conv: &ConversationSession,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = app.theme;
    let Some(res) = conv.result.as_ref() else {
        return div().size_full().into_any_element();
    };
    let is_live = conv.status == ConversationStatus::Synthesizing;

    div()
        .size_full()
        .flex()
        .flex_col()
        .overflow_hidden()
        .child(render_result_toolbar(app, conv, res, is_live, cx))
        .child(
            smooth_scroll_y("conv-raw-scroll")
                .flex_1()
                .min_h_0()
                .w_full()
                .px(em(22.0))
                .py(em(18.0))
                .child(
                    div()
                        .w_full()
                        .max_w(em(940.0))
                        .mx_auto()
                        .pb(em(36.0))
                        .child(render_raw_markdown_source(
                            &theme,
                            app.lang,
                            &res.markdown,
                            &format!("conv-raw-{}", conv.id),
                        )),
                ),
        )
        .into_any_element()
}

fn render_result_toolbar(
    app: &QuorumApp,
    conv: &ConversationSession,
    res: &ConversationResult,
    is_live: bool,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = app.theme;
    let lang = app.lang;
    let has_md = !res.markdown.trim().is_empty();
    let (inp_tok, out_tok) = conv.total_tokens();
    let synth_credit = if lang == Lang::En {
        format!("Authored by {}", res.synthesizer_name)
    } else {
        format!("Verfasst von {}", res.synthesizer_name)
    };

    div()
        .w_full()
        .px(em(16.0))
        .py(em(8.0))
        .border_b_1()
        .border_color(with_alpha(theme.border, 0.8))
        .bg(with_alpha(theme.base, 0.24))
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(em(8.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(em(8.0))
                .child(provider_mark(&res.synthesizer_provider, 14.0))
                .child(
                    div()
                        .text_size(em(11.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.muted)
                        .child(SharedString::from(synth_credit)),
                )
                .when(inp_tok + out_tok > 0, |row| {
                    row.child(
                        div()
                            .font_family(theme.code_font)
                            .text_size(em(10.5))
                            .text_color(theme.subtle)
                            .child(SharedString::from(format!(
                                "· ↑ {} ↓ {}",
                                fmt_tokens(inp_tok),
                                fmt_tokens(out_tok)
                            ))),
                    )
                }),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(em(6.0))
                .when(has_md, |row| {
                    row.child(
                        btn(&theme)
                            .id("conv-res-copy")
                            .on_click(cx.listener(|this, _ev, _win, cx| {
                                this.copy_conversation_markdown(cx);
                            }))
                            .child(icon("copy", 12.5, theme.muted))
                            .child(tr(lang, "Markdown kopieren")),
                    )
                    .child(
                        btn(&theme)
                            .id("conv-res-export")
                            .on_click(cx.listener(|this, _ev, _win, cx| {
                                this.export_conversation_markdown(cx);
                            }))
                            .child(icon("file-down", 12.5, theme.accent))
                            .child(tr(lang, "Als .md exportieren")),
                    )
                    .child(
                        btn_primary(&theme)
                            .id("conv-res-open-chat")
                            .on_click(cx.listener(|this, _ev, win, cx| {
                                this.open_conversation_result_in_chat(win, cx);
                            }))
                            .child(icon("message-circle", 12.5, theme.accent_fg))
                            .child(tr(lang, "Im Chat nutzen")),
                    )
                })
                .when(!is_live, |row| {
                    row.child(
                        icon_btn(&theme, 28.0)
                            .id("conv-res-focus")
                            .tooltip(simple_tooltip(
                                theme,
                                if app.conv_ui.focus_reader {
                                    tr(lang, "Lesemodus beenden")
                                } else {
                                    tr(lang, "Fokus-Lesemodus")
                                },
                                None,
                            ))
                            .when(app.conv_ui.focus_reader, |b| b.bg(theme.accent_soft))
                            .on_click(cx.listener(|this, _ev, _win, cx| {
                                this.toggle_conversation_focus_reader(cx);
                            }))
                            .child(icon(
                                if app.conv_ui.focus_reader {
                                    "minimize-2"
                                } else {
                                    "maximize-2"
                                },
                                13.0,
                                if app.conv_ui.focus_reader {
                                    theme.accent
                                } else {
                                    theme.muted
                                },
                            )),
                    )
                    .when(!app.conv_ui.focus_reader, |r| {
                        r.child(
                            icon_btn(&theme, 28.0)
                                .id("conv-res-toc-toggle")
                                .tooltip(simple_tooltip(
                                    theme,
                                    tr(lang, "Gliederung & Statistik ein-/ausblenden"),
                                    None,
                                ))
                                .when(app.conv_ui.show_toc, |b| b.bg(theme.accent_soft))
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.toggle_conversation_toc(cx);
                                }))
                                .child(icon(
                                    "panel-right",
                                    13.5,
                                    if app.conv_ui.show_toc {
                                        theme.accent
                                    } else {
                                        theme.muted
                                    },
                                )),
                        )
                    })
                }),
        )
        .into_any_element()
}

fn render_verdict_hero(
    theme: &Theme,
    lang: Lang,
    conv: &ConversationSession,
    res: &ConversationResult,
    is_live: bool,
) -> AnyElement {
    let (tone, soft_bg, ico, headline) = if is_live {
        (
            theme.accent,
            theme.accent_soft,
            "sparkles",
            tr(lang, "Synthese läuft"),
        )
    } else if res.consensus_reached {
        (
            theme.ok,
            theme.ok_soft,
            "check-circle-2",
            tr(lang, "Gemeinsame Einigung erzielt"),
        )
    } else {
        (
            theme.accent,
            theme.accent_soft,
            "clipboard-check",
            tr(lang, "Diskussions-Ergebnis"),
        )
    };

    let rounds = conv.completed_rounds().max(conv.current_round).max(1);
    let elapsed = format_elapsed(conv.elapsed_secs);

    div()
        .w_full()
        .px(em(20.0))
        .py(em(16.0))
        .rounded(theme.radius_island)
        .border_1()
        .border_color(with_alpha(tone, 0.32))
        .border_l(px(3.5))
        .bg(with_alpha(soft_bg, 0.48))
        .flex()
        .flex_col()
        .gap(em(10.0))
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
                        .gap(em(8.0))
                        .child(if is_live {
                            spinning_icon("conv-verdict-spin", "loader-circle", 15.0, tone)
                                .into_any_element()
                        } else {
                            icon(ico, 15.5, tone)
                        })
                        .child(
                            div()
                                .text_size(em(13.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(tone)
                                .child(headline),
                        )
                        .when(!res.reason.trim().is_empty(), |row| {
                            row.child(
                                div()
                                    .px(em(8.0))
                                    .py(em(2.0))
                                    .rounded_full()
                                    .bg(with_alpha(theme.base, 0.55))
                                    .text_size(em(11.0))
                                    .text_color(theme.muted)
                                    .child(SharedString::from(res.reason.clone())),
                            )
                        }),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(em(10.0))
                        .font_family(theme.code_font)
                        .text_size(em(11.0))
                        .text_color(theme.muted)
                        .child(SharedString::from(format!(
                            "{rounds} {}",
                            tr(lang, "Runden")
                        )))
                        .child("·")
                        .child(SharedString::from(elapsed))
                        .child("·")
                        .child(SharedString::from(format!(
                            "{} {}",
                            conv.model_turn_count(),
                            tr(lang, "Beiträge")
                        ))),
                ),
        )
        .child(
            div()
                .text_size(em(12.5))
                .line_height(em(19.0))
                .text_color(theme.text)
                .child(SharedString::from(conv.topic.clone())),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(em(6.0))
                .children(conv.participants.iter().map(|p| {
                    let accent = participant_accent(p.color_hex);
                    div()
                        .px(em(8.0))
                        .py(em(3.0))
                        .rounded_full()
                        .bg(with_alpha(theme.base, 0.52))
                        .border_1()
                        .border_color(with_alpha(accent, 0.30))
                        .flex()
                        .items_center()
                        .gap(em(5.5))
                        .child(status_dot(accent, em(6.0)))
                        .child(provider_mark(&p.provider, 12.0))
                        .child(
                            div()
                                .text_size(em(11.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.text)
                                .child(SharedString::from(p.name.clone())),
                        )
                        .when(!p.role.trim().is_empty(), |r| {
                            r.child(
                                div()
                                    .text_size(em(10.5))
                                    .text_color(theme.subtle)
                                    .child(SharedString::from(format!("· {}", p.role))),
                            )
                        })
                })),
        )
        .into_any_element()
}

fn render_result_sidebar(
    app: &QuorumApp,
    conv: &ConversationSession,
    toc: &[MarkdownTocEntry],
    stats: &MarkdownDocStats,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = app.theme;
    let lang = app.lang;
    let consensus = evaluate_consensus(conv);
    let task_pct = if stats.tasks_total == 0 {
        0.0
    } else {
        (stats.tasks_checked as f32 / stats.tasks_total as f32) * 100.0
    };

    smooth_scroll_y("conv-result-toc-scroll")
        .w(em(264.0))
        .flex_shrink_0()
        .h_full()
        .border_l_1()
        .border_color(theme.border)
        .bg(with_alpha(theme.base, 0.22))
        .p(em(14.0))
        .child(
            div()
                .w_full()
                .pb(em(24.0))
                .flex()
                .flex_col()
                .gap(em(16.0))
                // 1. Table of Contents
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_col()
                        .gap(em(6.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(section_eyebrow(&theme, tr(lang, "INHALTSVERZEICHNIS")))
                                .when(app.conv_ui.highlighted_heading.is_some(), |r| {
                                    r.child(
                                        btn_ghost(&theme)
                                            .id("conv-toc-clear")
                                            .px(em(5.0))
                                            .py(em(1.0))
                                            .text_size(em(10.0))
                                            .on_click(cx.listener(|this, _ev, _win, cx| {
                                                this.conv_ui.highlighted_heading = None;
                                                cx.notify();
                                            }))
                                            .child(icon_for_btn("x", 10.0, &theme)),
                                    )
                                }),
                        )
                        .when(toc.is_empty(), |col| {
                            col.child(
                                div()
                                    .text_size(em(11.5))
                                    .text_color(theme.subtle)
                                    .child(tr(lang, "Keine Überschriften erkannt.")),
                            )
                        })
                        .children(toc.iter().enumerate().map(|(i, entry)| {
                            let active = app.conv_ui.highlighted_heading == Some(entry.node_index);
                            let indent = f32::from(entry.level.saturating_sub(1)) * 10.0;
                            let target_idx = entry.node_index;
                            div()
                                .id(SharedString::from(format!("conv-toc-{i}")))
                                .w_full()
                                .pl(em(8.0 + indent))
                                .pr(em(8.0))
                                .py(em(4.5))
                                .rounded(theme.radius_sm)
                                .border_l_2()
                                .border_color(if active {
                                    theme.accent
                                } else {
                                    with_alpha(theme.border, 0.55)
                                })
                                .bg(if active {
                                    theme.accent_soft
                                } else {
                                    gpui::transparent_black()
                                })
                                .text_size(em(if entry.level <= 2 { 11.8 } else { 11.0 }))
                                .font_weight(if entry.level == 1 || active {
                                    FontWeight::SEMIBOLD
                                } else {
                                    FontWeight::NORMAL
                                })
                                .text_color(if active {
                                    theme.accent
                                } else if entry.level <= 2 {
                                    theme.text
                                } else {
                                    theme.muted
                                })
                                .cursor_pointer()
                                .hover(|s| s.bg(theme.hover).text_color(theme.text))
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    this.highlight_conversation_heading(target_idx, cx);
                                }))
                                .truncate()
                                .child(SharedString::from(entry.title.clone()))
                        })),
                )
                // 2. Document Analytics & Markdown Features Summary
                .child(
                    div()
                        .w_full()
                        .p(em(12.0))
                        .rounded(theme.radius)
                        .border_1()
                        .border_color(theme.border)
                        .bg(with_alpha(theme.surface, 0.55))
                        .flex()
                        .flex_col()
                        .gap(em(9.0))
                        .child(section_eyebrow(&theme, tr(lang, "DOKUMENT-ÜBERSICHT")))
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .flex_wrap()
                                .gap(em(6.0))
                                .child(stat_tile(
                                    &theme,
                                    tr(lang, "Wörter"),
                                    stats.words.to_string(),
                                ))
                                .child(stat_tile(
                                    &theme,
                                    tr(lang, "Lesezeit"),
                                    format!("~{} min", stats.reading_minutes.max(1)),
                                ))
                                .child(stat_tile(
                                    &theme,
                                    tr(lang, "Abschnitte"),
                                    stats.headings.to_string(),
                                ))
                                .child(stat_tile(
                                    &theme,
                                    tr(lang, "Callouts"),
                                    stats.callouts.to_string(),
                                ))
                                .child(stat_tile(
                                    &theme,
                                    tr(lang, "Tabellen"),
                                    stats.tables.to_string(),
                                ))
                                .child(stat_tile(
                                    &theme,
                                    tr(lang, "Code & Details"),
                                    format!("{}", stats.code_blocks + stats.details_blocks),
                                )),
                        )
                        .when(stats.tasks_total > 0, |col| {
                            col.child(
                                div()
                                    .pt(em(4.0))
                                    .flex()
                                    .flex_col()
                                    .gap(em(4.0))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .text_size(em(10.5))
                                            .text_color(theme.subtle)
                                            .child(tr(lang, "Checkliste"))
                                            .child(
                                                div()
                                                    .font_family(theme.code_font)
                                                    .text_color(theme.text)
                                                    .child(SharedString::from(format!(
                                                        "{}/{}",
                                                        stats.tasks_checked, stats.tasks_total
                                                    ))),
                                            ),
                                    )
                                    .child(animated_progress_bar(
                                        "conv-doc-tasks-bar",
                                        &theme,
                                        task_pct,
                                        4.5,
                                        theme.ok,
                                    )),
                            )
                        }),
                )
                // 3. Per-Model Final Consensus Breakdown
                .child(
                    div()
                        .w_full()
                        .p(em(12.0))
                        .rounded(theme.radius)
                        .border_1()
                        .border_color(theme.border)
                        .bg(with_alpha(theme.surface, 0.55))
                        .flex()
                        .flex_col()
                        .gap(em(8.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(section_eyebrow(&theme, tr(lang, "MODELL-KONSENS")))
                                .child(
                                    div()
                                        .font_family(theme.code_font)
                                        .text_size(em(11.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(if consensus.reached {
                                            theme.ok
                                        } else {
                                            theme.accent
                                        })
                                        .child(SharedString::from(format!(
                                            "{}%",
                                            consensus.consensus_pct
                                        ))),
                                ),
                        )
                        .child(animated_progress_bar(
                            "conv-res-cons-bar",
                            &theme,
                            consensus.consensus_pct as f32,
                            4.5,
                            if consensus.reached {
                                theme.ok
                            } else {
                                theme.accent
                            },
                        ))
                        .children(conv.participants.iter().map(|p| {
                            let (stance, ready) = consensus
                                .stances
                                .iter()
                                .find(|(pid, _, _)| pid == &p.id)
                                .map_or((ParticipantStance::Pending, false), |(_, s, r)| (*s, *r));
                            div()
                                .w_full()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(em(6.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .items_center()
                                        .gap(em(6.0))
                                        .child(status_dot(participant_accent(p.color_hex), em(6.0)))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .text_size(em(11.5))
                                                .text_color(theme.text)
                                                .truncate()
                                                .child(SharedString::from(p.name.clone())),
                                        ),
                                )
                                .child(render_stance_pill(&theme, lang, stance, ready))
                        })),
                ),
        )
        .into_any_element()
}

fn stat_tile(theme: &Theme, label: &str, value: String) -> gpui::Div {
    div()
        .w(em(102.0))
        .flex_1()
        .px(em(8.0))
        .py(em(6.0))
        .rounded(theme.radius_sm)
        .bg(with_alpha(theme.base, 0.45))
        .border_1()
        .border_color(with_alpha(theme.border, 0.7))
        .flex()
        .flex_col()
        .gap(em(1.5))
        .child(
            div()
                .text_size(em(10.0))
                .text_color(theme.subtle)
                .child(SharedString::from(label.to_owned())),
        )
        .child(
            div()
                .font_family(theme.code_font)
                .text_size(em(12.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text)
                .child(SharedString::from(value)),
        )
}
