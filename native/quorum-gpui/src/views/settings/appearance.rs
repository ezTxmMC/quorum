use super::{card_title, field_caption, inline_toggle, tab_header};
use crate::app::QuorumApp;
use crate::i18n::tr;
use crate::theme::{
    ACCENT_PRESETS, CODE_FONT_PRESETS, ChatWidth, CornerStyle, MAX_CHAT_FONT_SIZE,
    MIN_CHAT_FONT_SIZE, PALETTE_PRESETS, Theme, ThemeMode, UI_FONT_PRESETS, UiDensity, contrast_fg,
    em, parse_hex_rgb, rgb_u32, with_alpha,
};
use crate::ui::icons::icon;
use crate::ui::primitives::{
    SegmentedOption, btn_ghost, icon_btn, section_card, segmented_slider, status_dot,
};
use gpui::{AnyElement, Context, FontWeight, SharedString, div, prelude::*};

pub(super) fn render_appearance_tab(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;

    div()
        .flex()
        .flex_col()
        .gap(em(16.0))
        .child(
            div()
                .flex()
                .items_start()
                .justify_between()
                .gap(em(12.0))
                .child(tab_header(
                    theme,
                    tr(lang, "Aussehen"),
                    tr(
                        lang,
                        "Farbschema, Paletten, Akzentfarbe, Typografie, Layout und Animationen.",
                    ),
                ))
                .child(
                    btn_ghost(theme)
                        .id("appearance-reset-defaults")
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            this.reset_appearance_defaults(cx);
                        }))
                        .child(icon("rotate-ccw", 12.5, theme.muted))
                        .child(tr(lang, "Zurücksetzen")),
                ),
        )
        .child(render_appearance_preview(app))
        .child(render_theme_card(app, cx))
        .child(render_accent_card(app, cx))
        .child(render_typography_card(app, cx))
        .child(render_layout_card(app, cx))
        .child(render_motion_card(app, cx))
        .into_any_element()
}

fn render_appearance_preview(app: &QuorumApp) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;
    let palette_label = PALETTE_PRESETS
        .iter()
        .find(|p| p.id == theme.palette)
        .map_or("Quorum", |p| tr(lang, p.label));
    let mode_label = match theme.mode {
        ThemeMode::Dark => tr(lang, "Dunkel"),
        ThemeMode::Light => tr(lang, "Hell"),
    };
    let zoom_pct = (app.ui_zoom * 100.0).round() as u32;
    let preview_meta = format!("{palette_label} · {mode_label} · {zoom_pct}%");

    let user_bg = if theme.accent_user_bubbles {
        with_alpha(theme.accent, 0.14)
    } else {
        theme.surface
    };
    let user_border = if theme.accent_user_bubbles {
        with_alpha(theme.accent, 0.36)
    } else {
        with_alpha(theme.border_strong, 0.70)
    };
    let preview_font = (theme.chat_font_size - 1.5).clamp(11.0, 15.5);
    let preview_code_font = (preview_font - 1.0).max(10.0);

    div()
        .w_full()
        .p(em(10.0))
        .rounded(theme.radius_lg)
        .bg(theme.base)
        .border_1()
        .border_color(theme.border_strong)
        .child(
            div()
                .w_full()
                .p(em(12.0))
                .rounded(theme.radius_island)
                .bg(theme.island)
                .border_1()
                .border_color(theme.island_edge)
                .flex()
                .flex_col()
                .gap(em(10.0))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(em(6.0))
                                .child(status_dot(theme.accent, em(7.0)))
                                .child(
                                    div()
                                        .text_size(em(11.0))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(theme.muted)
                                        .child(tr(lang, "Live-Vorschau")),
                                ),
                        )
                        .child(
                            div()
                                .px(em(7.0))
                                .py(em(2.0))
                                .rounded_full()
                                .bg(theme.surface)
                                .border_1()
                                .border_color(theme.border)
                                .font_family(theme.code_font)
                                .text_size(em(10.0))
                                .text_color(theme.subtle)
                                .child(SharedString::from(preview_meta)),
                        ),
                )
                .child(
                    div().w_full().flex().justify_end().child(
                        div()
                            .px(em(theme.density.bubble_px() * 0.8))
                            .py(em(theme.density.bubble_py() * 0.72))
                            .rounded_tl(theme.radius_island)
                            .rounded_tr(theme.radius_island)
                            .rounded_bl(theme.radius_island)
                            .rounded_br(theme.radius_sm)
                            .bg(user_bg)
                            .border_1()
                            .border_color(user_border)
                            .text_size(em(preview_font))
                            .text_color(theme.text)
                            .child(tr(lang, "Zeige mir den aktuellen Build-Status.")),
                    ),
                )
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(em(10.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap(em(6.0))
                                .child(
                                    div()
                                        .text_size(em(preview_font))
                                        .text_color(theme.text)
                                        .child(tr(lang, "Alle Prüfungen grün:")),
                                )
                                .child(
                                    div()
                                        .px(em(6.0))
                                        .py(em(1.5))
                                        .rounded(theme.radius_sm)
                                        .bg(theme.overlay)
                                        .border_1()
                                        .border_color(theme.border)
                                        .font_family(theme.code_font)
                                        .text_size(em(preview_code_font))
                                        .text_color(theme.accent)
                                        .child("cargo test --locked"),
                                )
                                .when(theme.show_timestamps, |row| {
                                    row.child(
                                        div()
                                            .text_size(em(10.0))
                                            .text_color(theme.subtle)
                                            .child("14:22"),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .px(em(9.0))
                                .py(em(3.5))
                                .rounded(theme.radius_sm)
                                .bg(theme.accent)
                                .text_size(em(11.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.accent_fg)
                                .flex_shrink_0()
                                .child(tr(lang, "Senden")),
                        ),
                ),
        )
        .into_any_element()
}

fn render_theme_card(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;
    let theme_setting = app.store.data.settings.theme.as_str();
    let mode_idx = if theme_setting.eq_ignore_ascii_case("system") {
        0
    } else if theme_setting.eq_ignore_ascii_case("light") {
        2
    } else {
        1
    };
    let entity_mode = cx.entity().downgrade();
    let is_light = theme.mode == ThemeMode::Light;

    section_card(theme)
        .child(card_title(
            theme,
            tr(lang, "Farbschema & Palette"),
            Some(tr(
                lang,
                "Wähle Hell, Dunkel oder System sowie eine abgestimmte Oberflächen-Palette.",
            )),
        ))
        .child(
            div()
                .flex()
                .flex_col()
                .child(field_caption(theme, tr(lang, "Modus")))
                .child(segmented_slider(
                    "app-theme-mode-slider",
                    theme,
                    vec![
                        SegmentedOption {
                            id: "mode-system",
                            label: "System".into(),
                            icon: Some("monitor"),
                            dot: None,
                        },
                        SegmentedOption {
                            id: "mode-dark",
                            label: tr(lang, "Dunkel").into(),
                            icon: Some("moon"),
                            dot: None,
                        },
                        SegmentedOption {
                            id: "mode-light",
                            label: tr(lang, "Hell").into(),
                            icon: Some("sun"),
                            dot: None,
                        },
                    ],
                    mode_idx,
                    move |idx, _win, cx| {
                        let next = match idx {
                            0 => "system",
                            2 => "light",
                            _ => "dark",
                        };
                        let _ = entity_mode.update(cx, |app, cx| {
                            app.set_theme_mode(next, cx);
                        });
                    },
                )),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(em(6.0))
                .child(field_caption(theme, tr(lang, "Farbpalette")))
                .child(div().w_full().flex().flex_col().gap(em(8.0)).children(
                    PALETTE_PRESETS.chunks(3).map(|row| {
                        div()
                            .w_full()
                            .flex()
                            .gap(em(8.0))
                            .children(row.iter().map(|preset| {
                                let selected = theme.palette == preset.id;
                                let swatches = if is_light {
                                    preset.light_swatches
                                } else {
                                    preset.dark_swatches
                                };
                                let key = preset.key;
                                div()
                                    .id(SharedString::from(format!("app-pal-{key}")))
                                    .flex_1()
                                    .min_w_0()
                                    .p(em(9.0))
                                    .rounded(theme.radius)
                                    .bg(if selected {
                                        theme.accent_soft
                                    } else {
                                        with_alpha(theme.base, 0.55)
                                    })
                                    .border_1()
                                    .border_color(if selected {
                                        theme.accent
                                    } else {
                                        theme.border
                                    })
                                    .cursor_pointer()
                                    .hover(|s| s.border_color(theme.border_strong))
                                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                                        this.update_appearance(
                                            |a| a.palette = Some(key.to_owned()),
                                            cx,
                                        );
                                    }))
                                    .flex()
                                    .flex_col()
                                    .gap(em(7.0))
                                    .child(
                                        div()
                                            .w_full()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .gap(em(6.0))
                                            .child(
                                                div()
                                                    .text_size(em(12.0))
                                                    .font_weight(if selected {
                                                        FontWeight::SEMIBOLD
                                                    } else {
                                                        FontWeight::MEDIUM
                                                    })
                                                    .text_color(theme.text)
                                                    .truncate()
                                                    .child(tr(lang, preset.label)),
                                            )
                                            .when(selected, |d| {
                                                d.child(icon("check", 12.5, theme.accent))
                                            }),
                                    )
                                    .child(div().flex().items_center().gap(em(5.0)).children(
                                        swatches.into_iter().map(|hex| {
                                            div()
                                                .w(em(16.0))
                                                .h(em(16.0))
                                                .rounded_full()
                                                .bg(rgb_u32(hex))
                                                .border_1()
                                                .border_color(theme.border_strong)
                                        }),
                                    ))
                            }))
                    }),
                )),
        )
        .into_any_element()
}

fn render_accent_card(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;
    let current_accent = app.store.data.settings.accent.as_str();
    let raw_input = app
        .appearance_accent_input
        .read(cx)
        .text()
        .trim()
        .to_owned();
    let parsed_input = parse_hex_rgb(&raw_input);
    let invalid_input = !raw_input.is_empty() && parsed_input.is_none();
    let preview_rgb = parsed_input
        .or_else(|| parse_hex_rgb(current_accent))
        .unwrap_or(0x7c8cff);

    section_card(theme)
        .child(card_title(
            theme,
            tr(lang, "Akzentfarbe"),
            Some(tr(
                lang,
                "Für aktive Elemente, Hervorhebungen, Fortschrittsbalken und Links.",
            )),
        ))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(em(10.0))
                .children(ACCENT_PRESETS.into_iter().map(|(name, hex)| {
                    let active = current_accent.eq_ignore_ascii_case(hex);
                    let color_u32 = parse_hex_rgb(hex).unwrap_or(0x7c8cff);
                    let check_fg = contrast_fg(color_u32);
                    div()
                        .id(SharedString::from(format!("app-accent-{name}")))
                        .w(em(28.0))
                        .h(em(28.0))
                        .rounded_full()
                        .bg(rgb_u32(color_u32))
                        .border_2()
                        .border_color(if active {
                            theme.text
                        } else {
                            gpui::transparent_black()
                        })
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                            this.set_accent(hex, cx);
                        }))
                        .when(active, |d| d.child(icon("check", 13.0, check_fg)))
                })),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(em(4.0))
                .child(field_caption(theme, tr(lang, "Eigener Hex-Farbwert")))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(em(8.0))
                        .child(
                            div()
                                .w(em(24.0))
                                .h(em(24.0))
                                .rounded_full()
                                .bg(rgb_u32(preview_rgb))
                                .border_1()
                                .border_color(theme.border_strong)
                                .flex_shrink_0(),
                        )
                        .child(
                            div()
                                .w(em(160.0))
                                .child(app.appearance_accent_input.clone()),
                        )
                        .when(invalid_input, |row| {
                            row.child(
                                div()
                                    .text_size(em(11.0))
                                    .text_color(theme.warn)
                                    .child(tr(lang, "Format: #RRGGBB")),
                            )
                        }),
                ),
        )
        .into_any_element()
}

fn render_typography_card(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;
    let zoom_pct = (app.ui_zoom * 100.0).round() as u32;
    let chat_size = theme.chat_font_size;
    let zoom_presets: [u32; 6] = [85, 90, 100, 110, 125, 140];
    let size_presets: [f32; 6] = [12.0, 13.0, 14.0, 15.0, 16.0, 18.0];

    section_card(theme)
        .child(card_title(
            theme,
            tr(lang, "Typografie & Skalierung"),
            Some(tr(
                lang,
                "Oberflächen-Zoom (Strg++ / − / 0), Chat-Textgröße sowie UI- und Code-Schriftarten.",
            )),
        ))
        .child(
            div()
                .w_full()
                .flex()
                .gap(em(16.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(em(8.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_size(em(12.0))
                                        .text_color(theme.muted)
                                        .child(SharedString::from(format!(
                                            "{}: {zoom_pct}%",
                                            tr(lang, "Oberflächen-Zoom")
                                        ))),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .gap(em(4.0))
                                        .child(
                                            icon_btn(theme, 26.0)
                                                .id("app-zoom-minus")
                                                .border_1()
                                                .border_color(theme.border)
                                                .bg(theme.surface)
                                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                                    this.set_ui_zoom(
                                                        this.ui_zoom - 0.05,
                                                        false,
                                                        cx,
                                                    );
                                                }))
                                                .child(icon("minus", 12.0, theme.text)),
                                        )
                                        .child(
                                            icon_btn(theme, 26.0)
                                                .id("app-zoom-plus")
                                                .border_1()
                                                .border_color(theme.border)
                                                .bg(theme.surface)
                                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                                    this.set_ui_zoom(
                                                        this.ui_zoom + 0.05,
                                                        false,
                                                        cx,
                                                    );
                                                }))
                                                .child(icon("plus", 12.0, theme.text)),
                                        ),
                                ),
                        )
                        .child(
                            div().flex().flex_wrap().gap(em(5.0)).children(
                                zoom_presets.into_iter().map(|pct| {
                                    let selected = zoom_pct == pct;
                                    choice_chip(
                                        theme,
                                        SharedString::from(format!("app-zoom-{pct}")),
                                        SharedString::from(format!("{pct}%")),
                                        None,
                                        selected,
                                        cx.listener(move |this, _ev, _win, cx| {
                                            this.set_ui_zoom(pct as f32 / 100.0, false, cx);
                                        }),
                                    )
                                }),
                            ),
                        ),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(em(8.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_size(em(12.0))
                                        .text_color(theme.muted)
                                        .child(SharedString::from(format!(
                                            "{}: {chat_size:.1} px",
                                            tr(lang, "Chat-Schriftgröße")
                                        ))),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .gap(em(4.0))
                                        .child(
                                            icon_btn(theme, 26.0)
                                                .id("app-chat-fs-minus")
                                                .border_1()
                                                .border_color(theme.border)
                                                .bg(theme.surface)
                                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                                    let next = (this.theme.chat_font_size - 0.5)
                                                        .max(MIN_CHAT_FONT_SIZE);
                                                    this.update_appearance(
                                                        |a| a.chat_font_size = Some(next),
                                                        cx,
                                                    );
                                                }))
                                                .child(icon("minus", 12.0, theme.text)),
                                        )
                                        .child(
                                            icon_btn(theme, 26.0)
                                                .id("app-chat-fs-plus")
                                                .border_1()
                                                .border_color(theme.border)
                                                .bg(theme.surface)
                                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                                    let next = (this.theme.chat_font_size + 0.5)
                                                        .min(MAX_CHAT_FONT_SIZE);
                                                    this.update_appearance(
                                                        |a| a.chat_font_size = Some(next),
                                                        cx,
                                                    );
                                                }))
                                                .child(icon("plus", 12.0, theme.text)),
                                        ),
                                ),
                        )
                        .child(
                            div().flex().flex_wrap().gap(em(5.0)).children(
                                size_presets.into_iter().map(|sz| {
                                    let selected = (chat_size - sz).abs() < 0.05;
                                    let sz_int = sz as u32;
                                    choice_chip(
                                        theme,
                                        SharedString::from(format!("app-fs-{sz_int}")),
                                        SharedString::from(format!("{sz_int} px")),
                                        None,
                                        selected,
                                        cx.listener(move |this, _ev, _win, cx| {
                                            this.update_appearance(
                                                |a| a.chat_font_size = Some(sz),
                                                cx,
                                            );
                                        }),
                                    )
                                }),
                            ),
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(em(6.0))
                .child(field_caption(theme, tr(lang, "Oberflächen-Schriftart")))
                .child(
                    div().flex().flex_wrap().gap(em(6.0)).children(
                        UI_FONT_PRESETS.into_iter().map(|(label, family)| {
                            let selected = theme.ui_font == family;
                            choice_chip(
                                theme,
                                SharedString::from(format!("app-uifont-{family}")),
                                label,
                                Some(family),
                                selected,
                                cx.listener(move |this, _ev, _win, cx| {
                                    this.update_appearance(
                                        |a| a.font_family = Some(family.to_owned()),
                                        cx,
                                    );
                                }),
                            )
                        }),
                    ),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(em(6.0))
                .child(field_caption(theme, tr(lang, "Code-Schriftart")))
                .child(
                    div().flex().flex_wrap().gap(em(6.0)).children(
                        CODE_FONT_PRESETS.into_iter().map(|(label, family)| {
                            let selected = theme.code_font == family;
                            choice_chip(
                                theme,
                                SharedString::from(format!("app-codefont-{family}")),
                                label,
                                Some(family),
                                selected,
                                cx.listener(move |this, _ev, _win, cx| {
                                    this.update_appearance(
                                        |a| a.code_font_family = Some(family.to_owned()),
                                        cx,
                                    );
                                }),
                            )
                        }),
                    ),
                ),
        )
        .into_any_element()
}

fn render_layout_card(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;
    let entity_corners = cx.entity().downgrade();
    let entity_density = cx.entity().downgrade();
    let entity_width = cx.entity().downgrade();
    let accent_bubbles = theme.accent_user_bubbles;
    let show_timestamps = theme.show_timestamps;

    section_card(theme)
        .child(card_title(
            theme,
            tr(lang, "Oberfläche & Chat-Layout"),
            Some(tr(
                lang,
                "Rundungen, Abstände, Lesebreite und Darstellung der Chat-Nachrichten.",
            )),
        ))
        .child(
            div()
                .w_full()
                .flex()
                .gap(em(14.0))
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .child(field_caption(theme, tr(lang, "Ecken-Stil")))
                        .child(segmented_slider(
                            "app-corners-slider",
                            theme,
                            vec![
                                SegmentedOption {
                                    id: "cor-sharp",
                                    label: tr(lang, "Kantig").into(),
                                    icon: None,
                                    dot: None,
                                },
                                SegmentedOption {
                                    id: "cor-default",
                                    label: "Standard".into(),
                                    icon: None,
                                    dot: None,
                                },
                                SegmentedOption {
                                    id: "cor-rounded",
                                    label: tr(lang, "Weich").into(),
                                    icon: None,
                                    dot: None,
                                },
                            ],
                            theme.corners.index(),
                            move |idx, _win, cx| {
                                let style = CornerStyle::from_index(idx);
                                let _ = entity_corners.update(cx, |app, cx| {
                                    app.update_appearance(
                                        |a| a.corner_radius = Some(style.as_str().to_owned()),
                                        cx,
                                    );
                                });
                            },
                        )),
                )
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .child(field_caption(theme, tr(lang, "Abstände & Dichte")))
                        .child(segmented_slider(
                            "app-density-slider",
                            theme,
                            vec![
                                SegmentedOption {
                                    id: "den-compact",
                                    label: tr(lang, "Kompakt").into(),
                                    icon: None,
                                    dot: None,
                                },
                                SegmentedOption {
                                    id: "den-default",
                                    label: "Standard".into(),
                                    icon: None,
                                    dot: None,
                                },
                                SegmentedOption {
                                    id: "den-spacious",
                                    label: tr(lang, "Großzügig").into(),
                                    icon: None,
                                    dot: None,
                                },
                            ],
                            theme.density.index(),
                            move |idx, _win, cx| {
                                let density = UiDensity::from_index(idx);
                                let _ = entity_density.update(cx, |app, cx| {
                                    app.update_appearance(
                                        |a| a.density = Some(density.as_str().to_owned()),
                                        cx,
                                    );
                                });
                            },
                        )),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .child(field_caption(theme, tr(lang, "Chat-Breite")))
                .child(segmented_slider(
                    "app-chat-width-slider",
                    theme,
                    vec![
                        SegmentedOption {
                            id: "cw-narrow",
                            label: tr(lang, "Schmal").into(),
                            icon: None,
                            dot: None,
                        },
                        SegmentedOption {
                            id: "cw-default",
                            label: "Standard".into(),
                            icon: None,
                            dot: None,
                        },
                        SegmentedOption {
                            id: "cw-wide",
                            label: tr(lang, "Breit").into(),
                            icon: None,
                            dot: None,
                        },
                        SegmentedOption {
                            id: "cw-full",
                            label: tr(lang, "Voll").into(),
                            icon: None,
                            dot: None,
                        },
                    ],
                    theme.chat_width.index(),
                    move |idx, _win, cx| {
                        let width = ChatWidth::from_index(idx);
                        let _ = entity_width.update(cx, |app, cx| {
                            app.update_appearance(
                                |a| a.chat_width = Some(width.as_str().to_owned()),
                                cx,
                            );
                        });
                    },
                )),
        )
        .child(inline_toggle(
            theme,
            "app-accent-bubbles",
            tr(lang, "Akzentfarbe für eigene Nachrichten"),
            tr(
                lang,
                "Hebt eigene Chat-Nachrichten dezent in der gewählten Akzentfarbe hervor.",
            ),
            accent_bubbles,
            false,
            cx.listener(move |this, _ev, _win, cx| {
                this.update_appearance(|a| a.accent_user_bubbles = Some(!accent_bubbles), cx);
            }),
        ))
        .child(inline_toggle(
            theme,
            "app-show-timestamps",
            tr(lang, "Zeitstempel anzeigen"),
            tr(lang, "Zeigt Uhrzeiten an Nachrichten im Chatverlauf an."),
            show_timestamps,
            false,
            cx.listener(move |this, _ev, _win, cx| {
                this.update_appearance(|a| a.show_timestamps = Some(!show_timestamps), cx);
            }),
        ))
        .into_any_element()
}

fn render_motion_card(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;
    let appearance = &app.store.data.settings.appearance;
    let smooth_scroll = appearance.smooth_scroll.unwrap_or(true);
    let reduce_motion = appearance.reduce_motion.unwrap_or(false);

    section_card(theme)
        .child(card_title(theme, tr(lang, "Bewegung & Scrollen"), None))
        .child(inline_toggle(
            theme,
            "app-smooth-scroll",
            tr(lang, "Sanftes Scrollen (Smooth Scroll)"),
            tr(
                lang,
                "Weiche, VSync-gekoppelte Scroll-Bewegung für das Mausrad.",
            ),
            smooth_scroll,
            false,
            cx.listener(move |this, _ev, _win, cx| {
                this.update_appearance(|a| a.smooth_scroll = Some(!smooth_scroll), cx);
            }),
        ))
        .child(inline_toggle(
            theme,
            "app-reduce-motion",
            tr(lang, "Animationen reduzieren"),
            tr(
                lang,
                "Verzichtet auf Übergangs- und Einblende-Animationen für eine ruhigere Oberfläche.",
            ),
            reduce_motion,
            false,
            cx.listener(move |this, _ev, _win, cx| {
                this.update_appearance(|a| a.reduce_motion = Some(!reduce_motion), cx);
            }),
        ))
        .into_any_element()
}

fn choice_chip(
    theme: &Theme,
    id: impl Into<gpui::ElementId>,
    label: impl Into<SharedString>,
    font_family: Option<&'static str>,
    selected: bool,
    on_click: impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
) -> AnyElement {
    div()
        .id(id)
        .px(em(10.0))
        .py(em(5.0))
        .rounded_full()
        .border_1()
        .border_color(if selected { theme.accent } else { theme.border })
        .bg(if selected {
            theme.accent_soft
        } else {
            with_alpha(theme.base, 0.55)
        })
        .when_some(font_family, |d, family| d.font_family(family))
        .text_size(em(11.5))
        .font_weight(if selected {
            FontWeight::MEDIUM
        } else {
            FontWeight::NORMAL
        })
        .text_color(if selected { theme.text } else { theme.muted })
        .cursor_pointer()
        .hover(|s| s.border_color(theme.border_strong).text_color(theme.text))
        .on_click(on_click)
        .child(label.into())
        .into_any_element()
}
