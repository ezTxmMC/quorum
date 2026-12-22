use super::{participant_accent, participant_color_rail};
use crate::app::QuorumApp;
use crate::i18n::{Lang, tr};
use crate::state::catalog::{image_engines, provider_meta};
use crate::state::conversation::{
    ConversationParticipant, ConversationSession, ConversationStyle, DurationPreset,
    MAX_PARTICIPANTS, MIN_PARTICIPANTS,
};
use crate::theme::{Theme, em, with_alpha};
use crate::ui::brand::provider_mark;
use crate::ui::icons::icon;
use crate::ui::motion::smooth_scroll_y;
use crate::ui::primitives::{
    badge, btn, btn_primary, composer_shell, icon_btn, icon_btn_danger, icon_for_btn,
    icon_for_danger_btn, section_card, section_eyebrow, simple_tooltip, toggle_pill_animated,
    view_header,
};
use gpui::{AnyElement, Context, FontWeight, SharedString, div, prelude::*};

const TOPIC_EXAMPLES_DE: &[(&str, &str)] = &[
    (
        "Architektur",
        "Sollen wir für eine lokale Desktop-App SQLite im WAL-Modus oder Embedded Postgres einsetzen? Vergleicht Performance, Wartung und Migrationspfad.",
    ),
    (
        "Produkt-Strategie",
        "Entwickelt eine überzeugende Launch- und Pricing-Strategie für ein Open-Core-Entwicklertool mit lokalem KI-Fokus.",
    ),
    (
        "Code-Design",
        "Wie strukturieren wir ein modulares Plugin-System in Rust, das sowohl sicher als auch ergonomisch für Drittentwickler ist?",
    ),
];

const TOPIC_EXAMPLES_EN: &[(&str, &str)] = &[
    (
        "Architecture",
        "Should a local-first desktop app use SQLite in WAL mode or embedded Postgres? Compare latency, maintenance, and migration path.",
    ),
    (
        "Product Strategy",
        "Design a compelling launch and pricing strategy for an open-core local AI developer workspace.",
    ),
    (
        "Code Design",
        "How should we architect a modular plugin system in Rust that is safe, fast, and ergonomic for third-party authors?",
    ),
];

pub fn render_setup_view(
    app: &QuorumApp,
    conv: &ConversationSession,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = app.theme;
    let lang = app.lang;
    let topic_empty = conv.topic.trim().is_empty();
    let can_start = !topic_empty && conv.participants.len() >= MIN_PARTICIPANTS;
    let synth_id = conv.synthesizer().map(|p| p.id.clone());
    let available_engines = image_engines(&app.store.statuses);
    let selected_engine = app.resolved_conversation_image_engine(conv);
    let examples = if lang == Lang::En {
        TOPIC_EXAMPLES_EN
    } else {
        TOPIC_EXAMPLES_DE
    };

    smooth_scroll_y("conv-setup-scroll")
        .size_full()
        .px(em(24.0))
        .py(em(22.0))
        .child(
            div()
                .w_full()
                .max_w(em(880.0))
                .mx_auto()
                .pb(em(36.0))
                .flex()
                .flex_col()
                .gap(em(16.0))
                .child(view_header(
                    &theme,
                    "messages-square",
                    tr(lang, "KI-Diskussionsrunde"),
                    tr(
                        lang,
                        "Lass mehrere KI-Modelle über dein Thema debattieren, sich einigen und ein strukturiertes Markdown-Ergebnis erstellen.",
                    ),
                ))
                // 1. Topic Input Card
                .child(
                    composer_shell(&theme)
                        .w_full()
                        .p(em(16.0))
                        .flex()
                        .flex_col()
                        .gap(em(10.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(em(6.0))
                                        .text_size(em(12.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.text)
                                        .child(icon("sparkles", 13.5, theme.accent))
                                        .child(tr(lang, "Diskussionsthema")),
                                )
                                .when(!topic_empty, |d| {
                                    d.child(
                                        div()
                                            .text_size(em(11.0))
                                            .text_color(theme.subtle)
                                            .child(SharedString::from(format!(
                                                "{} {}",
                                                conv.topic.split_whitespace().count(),
                                                tr(lang, "Wörter")
                                            ))),
                                    )
                                }),
                        )
                        .child(app.conv_ui.topic_input.clone())
                        .when(topic_empty, |col| {
                            col.child(
                                div()
                                    .pt(em(4.0))
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(em(6.0))
                                    .child(
                                        div()
                                            .text_size(em(11.0))
                                            .text_color(theme.subtle)
                                            .child(tr(lang, "Beispiele:")),
                                    )
                                    .children(examples.iter().enumerate().map(|(i, &(label, text))| {
                                        let sample = text.to_owned();
                                        div()
                                            .id(SharedString::from(format!("conv-ex-{i}")))
                                            .px(em(9.0))
                                            .py(em(4.0))
                                            .rounded_full()
                                            .border_1()
                                            .border_color(theme.border)
                                            .bg(with_alpha(theme.surface, 0.7))
                                            .text_size(em(11.0))
                                            .text_color(theme.muted)
                                            .cursor_pointer()
                                            .hover(|s| {
                                                s.bg(theme.hover)
                                                    .border_color(theme.accent)
                                                    .text_color(theme.text)
                                            })
                                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                                this.conv_ui.topic_input.update(cx, |inp, cx| {
                                                    inp.set_text(sample.clone(), cx);
                                                });
                                                this.on_conversation_topic_changed(&sample, cx);
                                            }))
                                            .child(label)
                                    })),
                            )
                        }),
                )
                // 2. Participants Card
                .child(
                    section_card(&theme)
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(em(10.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(em(8.0))
                                        .child(section_eyebrow(
                                            &theme,
                                            tr(lang, "TEILNEHMENDE KI-MODELLE"),
                                        ))
                                        .child(badge(
                                            &theme,
                                            format!("{}/{}", conv.participants.len(), MAX_PARTICIPANTS),
                                            theme.accent,
                                            theme.accent_soft,
                                        )),
                                )
                                .when(conv.participants.len() < MAX_PARTICIPANTS, |row| {
                                    let default_prov = app
                                        .store
                                        .data
                                        .settings
                                        .default_provider
                                        .clone();
                                    row.child(
                                        btn(&theme)
                                            .id("conv-add-participant")
                                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                                this.open_conversation_model_picker(
                                                    "__new__".to_owned(),
                                                    default_prov.clone(),
                                                    cx,
                                                );
                                            }))
                                            .child(icon("plus", 12.5, theme.accent))
                                            .child(tr(lang, "Modell hinzufügen")),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .flex_wrap()
                                .gap(em(10.0))
                                .children(conv.participants.iter().enumerate().map(|(idx, p)| {
                                    let is_synth = synth_id.as_deref() == Some(p.id.as_str());
                                    render_participant_card(
                                        &theme,
                                        lang,
                                        p,
                                        idx,
                                        is_synth,
                                        conv.participants.len() > MIN_PARTICIPANTS,
                                        cx,
                                    )
                                })),
                        ),
                )
                // 3. Duration & Style Card
                .child(
                    section_card(&theme)
                        .child(section_eyebrow(&theme, tr(lang, "DAUER & DISKUSSIONSSTIL")))
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .flex_wrap()
                                .gap(em(8.0))
                                .children(DurationPreset::selectable().iter().map(|&preset| {
                                    let active = conv.duration_preset == preset;
                                    div()
                                        .id(SharedString::from(format!(
                                            "conv-preset-{}",
                                            preset.icon()
                                        )))
                                        .flex_1()
                                        .min_w(em(168.0))
                                        .p(em(11.0))
                                        .rounded(theme.radius)
                                        .border_1()
                                        .border_color(if active {
                                            with_alpha(theme.accent, 0.7)
                                        } else {
                                            theme.border
                                        })
                                        .bg(if active {
                                            with_alpha(theme.accent_soft, 0.72)
                                        } else {
                                            with_alpha(theme.base, 0.35)
                                        })
                                        .cursor_pointer()
                                        .hover(|s| {
                                            s.bg(if active {
                                                with_alpha(theme.accent_soft, 0.85)
                                            } else {
                                                theme.hover
                                            })
                                        })
                                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                                            this.set_conversation_preset(preset, cx);
                                        }))
                                        .flex()
                                        .flex_col()
                                        .gap(em(4.0))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .justify_between()
                                                .child(
                                                    div()
                                                        .flex()
                                                        .items_center()
                                                        .gap(em(6.0))
                                                        .text_size(em(12.5))
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(theme.text)
                                                        .child(icon(
                                                            preset.icon(),
                                                            13.0,
                                                            if active {
                                                                theme.accent
                                                            } else {
                                                                theme.muted
                                                            },
                                                        ))
                                                        .child(preset.label(lang)),
                                                )
                                                .when(active, |d| {
                                                    d.child(icon(
                                                        "check-circle-2",
                                                        13.0,
                                                        theme.accent,
                                                    ))
                                                }),
                                        )
                                        .child(
                                            div()
                                                .text_size(em(11.0))
                                                .text_color(theme.subtle)
                                                .child(preset.subtitle(lang)),
                                        )
                                })),
                        )
                        // Fine-tuning row
                        .child(
                            div()
                                .w_full()
                                .pt(em(4.0))
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap(em(14.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(em(7.0))
                                        .child(
                                            div()
                                                .text_size(em(11.5))
                                                .text_color(theme.muted)
                                                .child(tr(lang, "Minuten:")),
                                        )
                                        .child(
                                            div()
                                                .w(em(56.0))
                                                .child(app.conv_ui.custom_minutes_input.clone()),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(em(6.0))
                                        .child(
                                            div()
                                                .text_size(em(11.5))
                                                .text_color(theme.muted)
                                                .child(tr(lang, "Max. Runden:")),
                                        )
                                        .child(
                                            icon_btn(&theme, 24.0)
                                                .id("conv-rounds-dec")
                                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                                    this.adjust_conversation_max_rounds(-1, cx);
                                                }))
                                                .child(icon_for_btn("minus", 12.0, &theme)),
                                        )
                                        .child(
                                            div()
                                                .min_w(em(22.0))
                                                .text_center()
                                                .font_family(theme.code_font)
                                                .text_size(em(12.5))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(theme.text)
                                                .child(SharedString::from(
                                                    conv.max_rounds.to_string(),
                                                )),
                                        )
                                        .child(
                                            icon_btn(&theme, 24.0)
                                                .id("conv-rounds-inc")
                                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                                    this.adjust_conversation_max_rounds(1, cx);
                                                }))
                                                .child(icon_for_btn("plus", 12.0, &theme)),
                                        ),
                                )
                                .child(
                                    div()
                                        .id("conv-toggle-early-consensus")
                                        .flex()
                                        .items_center()
                                        .gap(em(8.0))
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _ev, _win, cx| {
                                            this.toggle_conversation_early_consensus(cx);
                                        }))
                                        .child(toggle_pill_animated(
                                            "conv-early-cons-pill",
                                            &theme,
                                            conv.early_consensus,
                                        ))
                                        .child(
                                            div()
                                                .text_size(em(11.5))
                                                .text_color(theme.text)
                                                .child(tr(
                                                    lang,
                                                    "Bei Einigung direkt Markdown erstellen",
                                                )),
                                        ),
                                )
                                .child(
                                    div()
                                        .id("conv-toggle-project-ctx")
                                        .flex()
                                        .items_center()
                                        .gap(em(8.0))
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _ev, _win, cx| {
                                            this.toggle_conversation_project_context(cx);
                                        }))
                                        .child(toggle_pill_animated(
                                            "conv-proj-ctx-pill",
                                            &theme,
                                            conv.include_project_context,
                                        ))
                                        .child(
                                            div()
                                                .text_size(em(11.5))
                                                .text_color(theme.text)
                                                .child(tr(lang, "Projektkontext (nur lesen)")),
                                        ),
                                ),
                        )
                        // Style selector
                        .child(
                            div()
                                .w_full()
                                .pt(em(6.0))
                                .border_t_1()
                                .border_color(with_alpha(theme.border, 0.7))
                                .flex()
                                .flex_wrap()
                                .gap(em(8.0))
                                .children(ConversationStyle::all().iter().map(|&style| {
                                    let active = conv.style == style;
                                    div()
                                        .id(SharedString::from(format!(
                                            "conv-style-{}",
                                            style.label(Lang::En)
                                        )))
                                        .flex_1()
                                        .min_w(em(170.0))
                                        .px(em(10.0))
                                        .py(em(8.0))
                                        .rounded(theme.radius_sm)
                                        .border_1()
                                        .border_color(if active {
                                            with_alpha(theme.accent, 0.6)
                                        } else {
                                            theme.border
                                        })
                                        .bg(if active {
                                            theme.accent_soft
                                        } else {
                                            with_alpha(theme.base, 0.3)
                                        })
                                        .cursor_pointer()
                                        .hover(|s| s.bg(theme.hover))
                                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                                            this.set_conversation_style(style, cx);
                                        }))
                                        .flex()
                                        .flex_col()
                                        .gap(em(2.5))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(em(6.0))
                                                .text_size(em(12.0))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(if active {
                                                    theme.accent
                                                } else {
                                                    theme.text
                                                })
                                                .child(icon(
                                                    style.icon(),
                                                    12.5,
                                                    if active { theme.accent } else { theme.muted },
                                                ))
                                                .child(style.label(lang)),
                                        )
                                        .child(
                                            div()
                                                .text_size(em(10.5))
                                                .text_color(theme.subtle)
                                                .child(style.hint(lang)),
                                        )
                                })),
                        ),
                )
                // 4. Optional Image Generation Card
                .child(
                    section_card(&theme)
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .justify_between()
                                .gap(em(10.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(em(8.0))
                                        .child(section_eyebrow(
                                            &theme,
                                            tr(lang, "BILDGENERIERUNG (OPTIONAL)"),
                                        )),
                                )
                                .child(
                                    div()
                                        .id("conv-toggle-image-gen")
                                        .flex()
                                        .items_center()
                                        .gap(em(8.0))
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _ev, _win, cx| {
                                            this.toggle_conversation_image_gen(cx);
                                        }))
                                        .child(toggle_pill_animated(
                                            "conv-image-gen-pill",
                                            &theme,
                                            conv.image_gen_enabled,
                                        ))
                                        .child(
                                            div()
                                                .text_size(em(11.5))
                                                .text_color(theme.text)
                                                .child(tr(
                                                    lang,
                                                    "Bilder mit Modell-Meinung erstellen",
                                                )),
                                        ),
                                ),
                        )
                        .when(conv.image_gen_enabled, |card| {
                            card.child(if available_engines.is_empty() {
                                div()
                                    .px(em(11.0))
                                    .py(em(8.0))
                                    .rounded(theme.radius_sm)
                                    .border_1()
                                    .border_color(with_alpha(theme.warn, 0.35))
                                    .bg(theme.warn_soft)
                                    .text_size(em(11.5))
                                    .text_color(theme.warn)
                                    .child(tr(
                                        lang,
                                        "Keine Bild-Engine gefunden. Installiere Codex, Antigravity oder ein Ollama-Bildmodell.",
                                    ))
                                    .into_any_element()
                            } else {
                                div()
                                    .w_full()
                                    .flex()
                                    .flex_col()
                                    .gap(em(10.0))
                                    .child(
                                        div()
                                            .w_full()
                                            .flex()
                                            .flex_wrap()
                                            .gap(em(8.0))
                                            .children(available_engines.iter().enumerate().map(
                                                |(idx, eng)| {
                                                    let active = selected_engine.as_deref()
                                                        == Some(eng.id.as_str());
                                                    let eid = eng.id.clone();
                                                    div()
                                                        .id(SharedString::from(format!(
                                                            "conv-img-eng-{idx}"
                                                        )))
                                                        .px(em(10.0))
                                                        .py(em(7.0))
                                                        .rounded(theme.radius_sm)
                                                        .border_1()
                                                        .border_color(if active {
                                                            with_alpha(theme.accent, 0.7)
                                                        } else {
                                                            theme.border
                                                        })
                                                        .bg(if active {
                                                            theme.accent_soft
                                                        } else {
                                                            with_alpha(theme.base, 0.35)
                                                        })
                                                        .cursor_pointer()
                                                        .hover(|s| s.bg(theme.hover))
                                                        .on_click(cx.listener(
                                                            move |this, _ev, _win, cx| {
                                                                this.set_conversation_image_engine(
                                                                    eid.clone(),
                                                                    cx,
                                                                );
                                                            },
                                                        ))
                                                        .flex()
                                                        .items_center()
                                                        .gap(em(6.0))
                                                        .child(icon(
                                                            "image",
                                                            12.5,
                                                            if active {
                                                                theme.accent
                                                            } else {
                                                                theme.muted
                                                            },
                                                        ))
                                                        .child(
                                                            div()
                                                                .text_size(em(11.5))
                                                                .font_weight(if active {
                                                                    FontWeight::SEMIBOLD
                                                                } else {
                                                                    FontWeight::MEDIUM
                                                                })
                                                                .text_color(theme.text)
                                                                .child(SharedString::from(
                                                                    eng.label.clone(),
                                                                )),
                                                        )
                                                        .child(
                                                            div()
                                                                .text_size(em(10.0))
                                                                .text_color(theme.subtle)
                                                                .child(SharedString::from(
                                                                    eng.via.clone(),
                                                                )),
                                                        )
                                                },
                                            )),
                                    )
                                    .child(
                                        div()
                                            .id("conv-toggle-auto-img")
                                            .flex()
                                            .items_center()
                                            .gap(em(8.0))
                                            .cursor_pointer()
                                            .on_click(cx.listener(|this, _ev, _win, cx| {
                                                this.toggle_conversation_auto_image(cx);
                                            }))
                                            .child(toggle_pill_animated(
                                                "conv-auto-img-pill",
                                                &theme,
                                                conv.auto_generate_image,
                                            ))
                                            .child(
                                                div()
                                                    .text_size(em(11.5))
                                                    .text_color(theme.muted)
                                                    .child(tr(
                                                        lang,
                                                        "Nach Zusammenfassung automatisch erstes Bild erzeugen (danach können Modelle bewerten & anpassen)",
                                                    )),
                                            ),
                                    )
                                    .into_any_element()
                            })
                        }),
                )
                // 5. Launch Footer
                .child(
                    div()
                        .w_full()
                        .px(em(4.0))
                        .pt(em(4.0))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(em(12.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(em(8.0))
                                .text_size(em(12.0))
                                .text_color(theme.subtle)
                                .child(icon("clipboard-check", 14.0, theme.ok))
                                .child(SharedString::from(if lang == Lang::En {
                                    format!(
                                        "{} models · Markdown report authored by {}",
                                        conv.participants.len(),
                                        conv.synthesizer()
                                            .map_or("first model", |p| p.name.as_str())
                                    )
                                } else {
                                    format!(
                                        "{} Modelle · Markdown-Ergebnis durch {}",
                                        conv.participants.len(),
                                        conv.synthesizer()
                                            .map_or("erstes Modell", |p| p.name.as_str())
                                    )
                                })),
                        )
                        .child(
                            btn_primary(&theme)
                                .id("conv-start-btn")
                                .px(em(18.0))
                                .py(em(9.0))
                                .rounded(theme.radius)
                                .when(!can_start, |d| d.opacity(0.55))
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.start_or_resume_conversation(cx);
                                }))
                                .child(icon("play", 14.0, theme.accent_fg))
                                .child(tr(lang, "Diskussion starten")),
                        ),
                ),
        )
        .into_any_element()
}

fn render_participant_card(
    theme: &Theme,
    lang: Lang,
    p: &ConversationParticipant,
    idx: usize,
    is_synth: bool,
    can_remove: bool,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let accent = participant_accent(p.color_hex);
    let prov = provider_meta(&p.provider);
    let pid_model = p.id.clone();
    let prov_model = p.provider.clone();
    let pid_role = p.id.clone();
    let pid_synth = p.id.clone();
    let pid_rm = p.id.clone();
    let role_label = if p.role.trim().is_empty() {
        tr(lang, "Rolle wählen").to_owned()
    } else {
        p.role.clone()
    };

    div()
        .flex_1()
        .min_w(em(252.0))
        .p(em(11.0))
        .rounded(theme.radius)
        .border_1()
        .border_color(if is_synth {
            with_alpha(accent, 0.45)
        } else {
            theme.border
        })
        .bg(with_alpha(theme.base, 0.36))
        .flex()
        .items_stretch()
        .gap(em(10.0))
        .child(participant_color_rail(p.color_hex))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(em(8.0))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(em(6.0))
                        .child(
                            div()
                                .id(SharedString::from(format!("conv-p-pick-{idx}")))
                                .flex_1()
                                .min_w_0()
                                .px(em(6.0))
                                .py(em(4.0))
                                .rounded(theme.radius_sm)
                                .flex()
                                .items_center()
                                .gap(em(8.0))
                                .cursor_pointer()
                                .hover(|s| s.bg(theme.hover))
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    this.open_conversation_model_picker(
                                        pid_model.clone(),
                                        prov_model.clone(),
                                        cx,
                                    );
                                }))
                                .child(provider_mark(&p.provider, 17.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .flex_col()
                                        .child(
                                            div()
                                                .text_size(em(12.5))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(theme.text)
                                                .truncate()
                                                .child(SharedString::from(p.name.clone())),
                                        )
                                        .child(
                                            div()
                                                .text_size(em(10.5))
                                                .text_color(theme.subtle)
                                                .truncate()
                                                .child(prov.name),
                                        ),
                                )
                                .child(icon("chevron-down", 12.0, theme.subtle)),
                        )
                        .when(can_remove, |row| {
                            row.child(
                                icon_btn_danger(theme, 22.0)
                                    .id(SharedString::from(format!("conv-p-rm-{idx}")))
                                    .tooltip(simple_tooltip(*theme, tr(lang, "Entfernen"), None))
                                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                                        this.remove_conversation_participant(&pid_rm, cx);
                                    }))
                                    .child(icon_for_danger_btn("x", 12.0, theme)),
                            )
                        }),
                )
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(em(6.0))
                        .child(
                            div()
                                .id(SharedString::from(format!("conv-p-role-{idx}")))
                                .px(em(8.0))
                                .py(em(3.0))
                                .rounded_full()
                                .border_1()
                                .border_color(with_alpha(accent, 0.35))
                                .bg(with_alpha(accent, 0.14))
                                .flex()
                                .items_center()
                                .gap(em(4.5))
                                .text_size(em(11.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(accent)
                                .cursor_pointer()
                                .hover(|s| s.bg(with_alpha(accent, 0.24)))
                                .on_click(cx.listener(move |this, _ev, win, cx| {
                                    this.begin_edit_participant_role(pid_role.clone(), win, cx);
                                }))
                                .child(icon("pencil", 10.0, accent))
                                .child(SharedString::from(role_label)),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("conv-p-synth-{idx}")))
                                .px(em(7.5))
                                .py(em(3.0))
                                .rounded_full()
                                .border_1()
                                .border_color(if is_synth {
                                    with_alpha(theme.ok, 0.40)
                                } else {
                                    theme.border
                                })
                                .bg(if is_synth {
                                    theme.ok_soft
                                } else {
                                    gpui::transparent_black()
                                })
                                .flex()
                                .items_center()
                                .gap(em(4.0))
                                .text_size(em(10.5))
                                .text_color(if is_synth { theme.ok } else { theme.subtle })
                                .cursor_pointer()
                                .hover(|s| s.bg(theme.hover).text_color(theme.text))
                                .tooltip(simple_tooltip(
                                    *theme,
                                    tr(lang, "Dieses Modell schreibt das finale Markdown-Dokument"),
                                    None,
                                ))
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    this.set_conversation_synthesizer(pid_synth.clone(), cx);
                                }))
                                .child(icon(
                                    "sparkles",
                                    10.5,
                                    if is_synth { theme.ok } else { theme.subtle },
                                ))
                                .child(tr(lang, "Autor")),
                        ),
                ),
        )
        .into_any_element()
}
