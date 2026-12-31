use crate::app::QuorumApp;
use crate::i18n::tr;
use crate::state::catalog::image_engine_label;
use crate::state::store::{format_ago, short_path};
use crate::theme::{em, with_alpha};
use crate::ui::brand::provider_mark;
use crate::ui::file_links::{
    ParsedFileLink, code_lang_for_path, display_path_for_tooltip, format_line_badge,
    format_line_suffix,
};
use crate::ui::icons::icon;
use crate::ui::markdown::{
    CodeTokenKind, cached_image_dimensions, cached_image_exists, fit_image_box, tokenize_code,
};
use crate::ui::motion::{backdrop_in, pop_in, smooth_scroll_y, spinning_icon};
use crate::ui::primitives::{badge, btn, btn_primary, icon_btn, icon_for_btn, island_float};
use gpui::{
    AnyElement, ClipboardItem, Context, FontStyle, FontWeight, HighlightStyle, SharedString,
    StyledText, div, prelude::*, relative,
};
use std::ops::Range;
use std::path::Path;

pub fn render_lightbox_modal(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let Some(item) = app.lightbox.clone() else {
        return div().into_any_element();
    };
    let theme = &app.theme;
    let lang = app.lang;

    let body: AnyElement = match item {
        crate::app::LightboxItem::ImagePath { path, engine } => {
            let p_save = path.clone();
            let p_rev = path.clone();
            let p_cp = path.clone();
            div()
                .flex()
                .flex_col()
                .gap(em(12.0))
                .items_center()
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(em(10.0))
                        .child(
                            div()
                                .text_size(em(13.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text)
                                .truncate()
                                .child(SharedString::from(short_path(&path))),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(em(6.0))
                                .child(
                                    btn(theme)
                                        .id("lb-save-as")
                                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                                            this.save_image_as(&p_save, cx);
                                        }))
                                        .child(icon("download", 12.0, theme.muted))
                                        .child(tr(lang, "Speichern unter")),
                                )
                                .child(
                                    btn(theme)
                                        .id("lb-reveal")
                                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                                            this.reveal_path(&p_rev, cx);
                                        }))
                                        .child(icon("folder-open", 12.0, theme.muted))
                                        .child(tr(lang, "Ordner")),
                                )
                                .child(
                                    btn(theme)
                                        .id("lb-copy-path")
                                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                                            cx.write_to_clipboard(ClipboardItem::new_string(
                                                p_cp.clone(),
                                            ));
                                            this.set_toast("Bildpfad kopiert.", cx);
                                        }))
                                        .child(icon("copy", 12.0, theme.muted))
                                        .child(tr(lang, "Pfad")),
                                )
                                .child(
                                    icon_btn(theme, 26.0)
                                        .id("lb-close")
                                        .on_click(cx.listener(|this, _ev, _win, cx| {
                                            this.lightbox = None;
                                            cx.notify();
                                        }))
                                        .child(icon_for_btn("x", 14.0, theme)),
                                ),
                        ),
                )
                .when(cached_image_exists(&path), |c| {
                    let (img_w, img_h) =
                        fit_image_box(cached_image_dimensions(&path), 840.0, 620.0);
                    c.child(
                        div()
                            .w(em(img_w))
                            .h(em(img_h))
                            .flex_shrink_0()
                            .overflow_hidden()
                            .rounded(theme.radius)
                            .border_1()
                            .border_color(theme.border)
                            .child(
                                gpui::img(std::path::PathBuf::from(&path))
                                    .w_full()
                                    .h_full()
                                    .object_fit(gpui::ObjectFit::Contain),
                            ),
                    )
                })
                .when_some(engine, |c, eng| {
                    c.child(
                        div()
                            .text_size(em(11.5))
                            .text_color(theme.subtle)
                            .child(SharedString::from(image_engine_label(&eng).to_owned())),
                    )
                })
                .into_any_element()
        }
        crate::app::LightboxItem::TextFile {
            name,
            path,
            content,
            line_start,
            line_end,
            view_start_line,
            view_line_count,
        } => {
            let content_copy = content.clone();
            let active_cwd = app
                .store
                .active_session()
                .map(|s| s.cwd.as_str())
                .filter(|c| !c.trim().is_empty());
            let file_link_meta = path.as_ref().map(|p| ParsedFileLink {
                path: p.clone(),
                line_start,
                line_end,
                column: None,
            });
            let line_badge_text = file_link_meta.as_ref().and_then(format_line_badge);
            let display_subtitle = file_link_meta
                .as_ref()
                .map(|fl| display_path_for_tooltip(fl, active_cwd));
            let copy_path_payload = path.as_ref().map(|p| {
                let suffix = file_link_meta
                    .as_ref()
                    .and_then(format_line_suffix)
                    .unwrap_or_default();
                format!("{p}{suffix}")
            });

            let all_lines: Vec<&str> = content.lines().collect();
            let total_lines = all_lines.len().max(1);
            let start_idx = view_start_line
                .saturating_sub(1)
                .min(total_lines.saturating_sub(1));
            let end_idx = (start_idx + view_line_count.max(1)).min(all_lines.len());
            let visible_lines = if all_lines.is_empty() {
                Vec::new()
            } else {
                all_lines[start_idx..end_idx].to_vec()
            };
            let code_lang = path
                .as_deref()
                .map_or("", |p| code_lang_for_path(Path::new(p)));
            let visible_joined = visible_lines.join("\n");
            let tokens = tokenize_code(&visible_joined, code_lang);
            let palette = theme.code_palette();

            let mut line_offsets: Vec<(usize, usize)> = Vec::with_capacity(visible_lines.len());
            let mut cursor = 0usize;
            for line in &visible_lines {
                let end = cursor + line.len();
                line_offsets.push((cursor, end));
                cursor = end + 1;
            }

            let hl_start = line_start;
            let hl_end = line_end.or(line_start);
            let hidden_above = start_idx;
            let hidden_below = all_lines.len().saturating_sub(end_idx);
            let line_count_label = if lang == crate::i18n::Lang::En {
                format!("{total_lines} lines")
            } else {
                format!("{total_lines} Zeilen")
            };

            let mut tok_idx = 0usize;
            let rendered_rows: Vec<AnyElement> = visible_lines
                .iter()
                .enumerate()
                .map(|(offset, line_text)| {
                    let line_no = start_idx + offset + 1;
                    let (lb, le) = line_offsets[offset];
                    while tok_idx < tokens.len() && tokens[tok_idx].range.end <= lb {
                        tok_idx += 1;
                    }
                    let mut highlights: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
                    let mut scan = tok_idx;
                    while scan < tokens.len() && tokens[scan].range.start < le {
                        let tok = &tokens[scan];
                        let s = tok.range.start.max(lb) - lb;
                        let e = tok.range.end.min(le) - lb;
                        if s < e {
                            let color = match tok.kind {
                                CodeTokenKind::Keyword => palette.keyword,
                                CodeTokenKind::String => palette.string,
                                CodeTokenKind::Comment => palette.comment,
                                CodeTokenKind::Number => palette.number,
                                CodeTokenKind::TypeName => palette.type_name,
                            };
                            let font_style = if tok.kind == CodeTokenKind::Comment {
                                Some(FontStyle::Italic)
                            } else {
                                None
                            };
                            highlights.push((
                                s..e,
                                HighlightStyle {
                                    color: Some(color),
                                    font_style,
                                    ..Default::default()
                                },
                            ));
                        }
                        scan += 1;
                    }
                    let highlighted = hl_start
                        .zip(hl_end)
                        .is_some_and(|(s, e)| line_no >= s && line_no <= e);
                    let display_line = if line_text.is_empty() {
                        SharedString::from(" ")
                    } else {
                        SharedString::from((*line_text).to_owned())
                    };
                    let mut styled = StyledText::new(display_line);
                    if !highlights.is_empty() {
                        styled = styled.with_highlights(highlights);
                    }
                    div()
                        .w_full()
                        .flex()
                        .items_start()
                        .gap(em(10.0))
                        .px(em(10.0))
                        .py(em(1.0))
                        .when(highlighted, |r| {
                            r.bg(with_alpha(theme.accent_soft, 0.52))
                                .border_l_2()
                                .border_color(theme.accent)
                                .pl(em(8.0))
                        })
                        .child(
                            div()
                                .w(em(44.0))
                                .flex_shrink_0()
                                .flex()
                                .justify_end()
                                .text_size(em(11.0))
                                .text_color(if highlighted {
                                    theme.accent
                                } else {
                                    theme.subtle
                                })
                                .when(highlighted, |d| d.font_weight(FontWeight::SEMIBOLD))
                                .child(SharedString::from(line_no.to_string())),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(em(12.0))
                                .line_height(em(18.5))
                                .text_color(theme.text)
                                .child(styled),
                        )
                        .into_any_element()
                })
                .collect();

            div()
                .w(em(840.0))
                .max_w(relative(0.92))
                .flex()
                .flex_col()
                .gap(em(10.0))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_start()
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
                                        .child(icon(
                                            if code_lang.is_empty() {
                                                "file"
                                            } else {
                                                "code-2"
                                            },
                                            14.0,
                                            theme.accent,
                                        ))
                                        .child(
                                            div()
                                                .text_size(em(13.5))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(theme.text)
                                                .truncate()
                                                .child(SharedString::from(name)),
                                        )
                                        .when_some(line_badge_text, |row, lbl| {
                                            row.child(badge(
                                                theme,
                                                lbl,
                                                theme.accent,
                                                theme.accent_soft,
                                            ))
                                        }),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(em(8.0))
                                        .text_size(em(11.0))
                                        .text_color(theme.subtle)
                                        .when_some(display_subtitle, |row, sub| {
                                            row.child(
                                                div()
                                                    .font_family("JetBrains Mono")
                                                    .truncate()
                                                    .child(SharedString::from(sub)),
                                            )
                                            .child("·")
                                        })
                                        .child(SharedString::from(line_count_label)),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .flex_shrink_0()
                                .gap(em(6.0))
                                .when_some(path.clone(), |r, p| {
                                    let p_open = p.clone();
                                    let p_reveal = p;
                                    r.child(
                                        btn(theme)
                                            .id("lb-file-open")
                                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                                this.open_external_path(&p_open, cx);
                                            }))
                                            .child(icon("external-link", 12.0, theme.accent))
                                            .child(tr(lang, "Öffnen")),
                                    )
                                    .child(
                                        btn(theme)
                                            .id("lb-file-reveal")
                                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                                this.reveal_path(&p_reveal, cx);
                                            }))
                                            .child(icon("folder-open", 12.0, theme.muted))
                                            .child(tr(lang, "Ordner")),
                                    )
                                })
                                .when_some(copy_path_payload, |r, p_copy| {
                                    r.child(
                                        btn(theme)
                                            .id("lb-file-copy-path")
                                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                                cx.write_to_clipboard(ClipboardItem::new_string(
                                                    p_copy.clone(),
                                                ));
                                                this.set_toast(tr(lang, "Pfad kopiert."), cx);
                                            }))
                                            .child(icon("copy", 12.0, theme.muted))
                                            .child(tr(lang, "Pfad")),
                                    )
                                })
                                .child(
                                    btn(theme)
                                        .id("lb-file-copy")
                                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                                            cx.write_to_clipboard(ClipboardItem::new_string(
                                                content_copy.clone(),
                                            ));
                                            this.set_toast("Dateiinhalt kopiert.", cx);
                                        }))
                                        .child(icon("copy", 12.0, theme.muted))
                                        .child(tr(lang, "Kopieren")),
                                )
                                .child(
                                    icon_btn(theme, 26.0)
                                        .id("lb-file-close")
                                        .on_click(cx.listener(|this, _ev, _win, cx| {
                                            this.lightbox = None;
                                            cx.notify();
                                        }))
                                        .child(icon_for_btn("x", 14.0, theme)),
                                ),
                        ),
                )
                .child(
                    smooth_scroll_y("lb-file-scroll")
                        .w_full()
                        .max_h(em(560.0))
                        .overflow_x_scroll()
                        .py(em(8.0))
                        .rounded(theme.radius_sm)
                        .bg(theme.surface)
                        .border_1()
                        .border_color(theme.border)
                        .font_family("JetBrains Mono")
                        .flex()
                        .flex_col()
                        .when(hidden_above > 0, |col| {
                            let above_lbl = if lang == crate::i18n::Lang::En {
                                format!("Load earlier lines ({hidden_above} above)")
                            } else {
                                format!("Vorherige Zeilen laden ({hidden_above} darüber)")
                            };
                            col.child(
                                div()
                                    .id("lb-file-more-up")
                                    .w_full()
                                    .px(em(12.0))
                                    .py(em(5.0))
                                    .mb(em(4.0))
                                    .border_b_1()
                                    .border_color(with_alpha(theme.border, 0.7))
                                    .bg(with_alpha(theme.base, 0.35))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .gap(em(6.0))
                                    .text_size(em(11.5))
                                    .text_color(theme.accent)
                                    .cursor_pointer()
                                    .hover(|s| s.bg(theme.hover))
                                    .on_click(cx.listener(|this, _ev, _win, cx| {
                                        this.expand_lightbox_file_window(true, cx);
                                    }))
                                    .child(icon("chevron-up", 12.0, theme.accent))
                                    .child(SharedString::from(above_lbl)),
                            )
                        })
                        .children(rendered_rows)
                        .when(hidden_below > 0, |col| {
                            let below_lbl = if lang == crate::i18n::Lang::En {
                                format!("Load more lines (+{hidden_below} remaining)")
                            } else {
                                format!("Weitere Zeilen laden (+{hidden_below} verbleibend)")
                            };
                            col.child(
                                div()
                                    .id("lb-file-more-down")
                                    .w_full()
                                    .px(em(12.0))
                                    .py(em(5.0))
                                    .mt(em(4.0))
                                    .border_t_1()
                                    .border_color(with_alpha(theme.border, 0.7))
                                    .bg(with_alpha(theme.base, 0.35))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .gap(em(6.0))
                                    .text_size(em(11.5))
                                    .text_color(theme.accent)
                                    .cursor_pointer()
                                    .hover(|s| s.bg(theme.hover))
                                    .on_click(cx.listener(|this, _ev, _win, cx| {
                                        this.expand_lightbox_file_window(false, cx);
                                    }))
                                    .child(icon("chevron-down", 12.0, theme.accent))
                                    .child(SharedString::from(below_lbl)),
                            )
                        }),
                )
                .into_any_element()
        }
    };

    backdrop_in(
        "lightbox-bg",
        div()
            .id("lightbox-backdrop")
            .absolute()
            .inset_0()
            .bg(with_alpha(theme.base, 0.72))
            .flex()
            .items_center()
            .justify_center()
            .p(em(24.0))
            .on_click(cx.listener(|this, _ev, _win, cx| {
                this.lightbox = None;
                cx.notify();
            }))
            .child(pop_in(
                "lightbox-card",
                island_float(theme)
                    .id("lightbox-inner")
                    .max_w(relative(0.94))
                    .max_h(relative(0.92))
                    .p(em(16.0))
                    .rounded(theme.radius)
                    .on_click(|_ev, _win, cx| cx.stop_propagation())
                    .child(body),
            )),
    )
    .into_any_element()
}

pub fn render_import_modal(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    if !app.store.import_modal_open {
        return div().into_any_element();
    }
    let theme = &app.theme;
    let lang = app.lang;
    let filter_prov = app.import_filter_provider.as_str();
    let query = app.import_search.read(cx).text().trim().to_lowercase();

    let filtered: Vec<_> = app
        .store
        .import_entries
        .iter()
        .filter(|e| filter_prov == "all" || e.provider == filter_prov)
        .filter(|e| {
            if query.is_empty() {
                return true;
            }
            e.title.to_lowercase().contains(&query)
                || e.cwd.to_lowercase().contains(&query)
                || e.provider.to_lowercase().contains(&query)
        })
        .cloned()
        .collect();
    let new_entries: Vec<_> = filtered
        .iter()
        .filter(|e| !app.is_entry_imported(e))
        .cloned()
        .collect();
    let selected_entries: Vec<_> = new_entries
        .iter()
        .filter(|e| {
            app.import_selected
                .contains(&format!("{}:{}", e.provider, e.session_id))
        })
        .cloned()
        .collect();
    let sel_count = selected_entries.len();
    let new_count = new_entries.len();
    let busy = app.import_loading;

    backdrop_in(
        "import-modal-bg",
        div()
            .id("import-modal-backdrop")
            .absolute()
            .inset_0()
            .bg(with_alpha(theme.base, 0.55))
            .flex()
            .items_center()
            .justify_center()
            .on_click(cx.listener(|this, _ev, _win, cx| {
                this.store.import_modal_open = false;
                cx.notify();
            }))
            .child(pop_in(
                "import-modal-pop",
                island_float(theme)
                    .id("import-modal-card")
                    .w(em(740.0))
                    .max_w(relative(0.92))
                    .h(em(540.0))
                    .max_h(relative(0.88))
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .on_click(|_ev, _win, cx| cx.stop_propagation())
                    .child(
                        div()
                            .w_full()
                            .px(em(16.0))
                            .py(em(12.0))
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
                                    .child(icon("download", 15.0, theme.accent))
                                    .child(
                                        div()
                                            .text_size(em(14.5))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(theme.text)
                                            .child(tr(lang, "Sessions importieren")),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(em(6.0))
                                    .child(
                                        btn(theme)
                                            .id("import-refresh-btn")
                                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                                if !busy {
                                                    this.open_import_modal(cx);
                                                }
                                            }))
                                            .child(icon("refresh-cw", 12.5, theme.muted))
                                            .child(tr(lang, "Aktualisieren")),
                                    )
                                    .child(
                                        icon_btn(theme, 28.0)
                                            .id("import-close-btn")
                                            .on_click(cx.listener(|this, _ev, _win, cx| {
                                                this.store.import_modal_open = false;
                                                cx.notify();
                                            }))
                                            .child(icon("x", 14.0, theme.muted)),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .w_full()
                            .px(em(14.0))
                            .py(em(8.0))
                            .border_b_1()
                            .border_color(theme.border)
                            .flex()
                            .flex_col()
                            .gap(em(8.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(em(8.0))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_wrap()
                                            .items_center()
                                            .gap(em(4.0))
                                            .children(
                                                [
                                                    ("all", "Alle"),
                                                    ("claude", "Claude Code"),
                                                    ("codex", "GPT Codex"),
                                                    ("antigravity", "Antigravity"),
                                                    ("kimi", "Kimi Code"),
                                                ]
                                                .into_iter()
                                                .map(|(pid, lbl)| {
                                                    let active = filter_prov == pid;
                                                    btn(theme)
                                                        .id(SharedString::from(format!(
                                                            "imp-flt-{pid}"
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
                                                                this.import_filter_provider =
                                                                    pid.to_owned();
                                                                cx.notify();
                                                            },
                                                        ))
                                                        .child(lbl)
                                                }),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(em(5.0))
                                            .when(sel_count > 0, |r| {
                                                let batch = selected_entries.clone();
                                                r.child(
                                                    btn_primary(theme)
                                                        .id("imp-batch-sel")
                                                        .px(em(8.0))
                                                        .py(em(3.5))
                                                        .text_size(em(11.5))
                                                        .on_click(cx.listener(
                                                            move |this, _ev, _win, cx| {
                                                                this.import_selected.clear();
                                                                this.import_entries_batch(
                                                                    batch.clone(),
                                                                    true,
                                                                    cx,
                                                                );
                                                            },
                                                        ))
                                                        .child(SharedString::from(format!(
                                                            "Auswahl ({sel_count})"
                                                        ))),
                                                )
                                            })
                                            .when(new_count > 0, |r| {
                                                let batch_all = new_entries.clone();
                                                r.child(
                                                    btn(theme)
                                                        .id("imp-batch-all")
                                                        .px(em(8.0))
                                                        .py(em(3.5))
                                                        .text_size(em(11.5))
                                                        .on_click(cx.listener(
                                                            move |this, _ev, _win, cx| {
                                                                this.import_selected.clear();
                                                                this.import_entries_batch(
                                                                    batch_all.clone(),
                                                                    true,
                                                                    cx,
                                                                );
                                                            },
                                                        ))
                                                        .child(SharedString::from(format!(
                                                            "Alle neuen ({new_count})"
                                                        ))),
                                                )
                                            }),
                                    ),
                            )
                            .child(app.import_search.clone()),
                    )
                    .child(
                        smooth_scroll_y("import-list-scroll")
                            .flex_1()
                            .min_h_0()
                            .p(em(12.0))
                            .flex()
                            .flex_col()
                            .gap(em(6.0))
                            .when(busy, |d| {
                                d.child(
                                    div()
                                        .p(em(20.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .gap(em(8.0))
                                        .text_size(em(12.5))
                                        .text_color(theme.muted)
                                        .child(spinning_icon(
                                            "import-spin",
                                            "loader-circle",
                                            14.0,
                                            theme.accent,
                                        ))
                                        .child(tr(lang, "Suche / importiere CLI-Sitzungen …")),
                                )
                            })
                            .when_some(app.import_error.clone(), |d, err| {
                                d.child(
                                    div()
                                        .p(em(12.0))
                                        .rounded(theme.radius_sm)
                                        .bg(theme.bad_soft)
                                        .border_1()
                                        .border_color(with_alpha(theme.bad, 0.35))
                                        .text_size(em(12.0))
                                        .text_color(theme.bad)
                                        .child(SharedString::from(err)),
                                )
                            })
                            .when(
                                !busy && app.import_error.is_none() && filtered.is_empty(),
                                |d| {
                                    d.child(
                                        div()
                                            .p(em(20.0))
                                            .text_size(em(12.5))
                                            .text_color(theme.subtle)
                                            .child("Keine passenden CLI-Sitzungen gefunden."),
                                    )
                                },
                            )
                            .children(filtered.into_iter().map(|entry| {
                                let already = app.is_entry_imported(&entry);
                                let key = format!("{}:{}", entry.provider, entry.session_id);
                                let checked = app.import_selected.contains(&key);
                                let key_toggle = key.clone();
                                let entry_owned = entry.clone();
                                div()
                                    .w_full()
                                    .px(em(12.0))
                                    .py(em(9.0))
                                    .rounded(theme.radius_sm)
                                    .bg(theme.surface)
                                    .border_1()
                                    .border_color(if checked { theme.accent } else { theme.border })
                                    .when(already, |d| d.opacity(0.55))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(em(10.0))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(em(10.0))
                                            .min_w_0()
                                            .flex_1()
                                            .when(!already, |r| {
                                                r.child(
                                                    div()
                                                        .id(SharedString::from(format!(
                                                            "imp-chk-{key}"
                                                        )))
                                                        .cursor_pointer()
                                                        .on_click(cx.listener(
                                                            move |this, _ev, _win, cx| {
                                                                if !this
                                                                    .import_selected
                                                                    .remove(&key_toggle)
                                                                {
                                                                    this.import_selected
                                                                        .insert(key_toggle.clone());
                                                                }
                                                                cx.notify();
                                                            },
                                                        ))
                                                        .child(icon(
                                                            if checked {
                                                                "square-check"
                                                            } else {
                                                                "square"
                                                            },
                                                            14.5,
                                                            if checked {
                                                                theme.accent
                                                            } else {
                                                                theme.subtle
                                                            },
                                                        )),
                                                )
                                            })
                                            .child(provider_mark(&entry.provider, 13.0))
                                            .child(
                                                div()
                                                    .flex()
                                                    .flex_col()
                                                    .min_w_0()
                                                    .child(
                                                        div()
                                                            .text_size(em(12.5))
                                                            .font_weight(FontWeight::MEDIUM)
                                                            .text_color(theme.text)
                                                            .truncate()
                                                            .child(SharedString::from(
                                                                entry.title.clone(),
                                                            )),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_size(em(11.0))
                                                            .text_color(theme.subtle)
                                                            .truncate()
                                                            .child(SharedString::from(format!(
                                                                "{} · {}",
                                                                short_path(&entry.cwd),
                                                                format_ago(entry.updated_at)
                                                            ))),
                                                    ),
                                            ),
                                    )
                                    .child(if already {
                                        div()
                                            .text_size(em(11.0))
                                            .text_color(theme.subtle)
                                            .child("Importiert")
                                            .into_any_element()
                                    } else {
                                        btn_primary(theme)
                                            .id(SharedString::from(format!(
                                                "imp-btn-{}-{}",
                                                entry.provider, entry.session_id
                                            )))
                                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                                if !busy {
                                                    this.import_single_entry(&entry_owned, cx);
                                                }
                                            }))
                                            .child("Importieren")
                                            .into_any_element()
                                    })
                            })),
                    ),
            )),
    )
    .into_any_element()
}
