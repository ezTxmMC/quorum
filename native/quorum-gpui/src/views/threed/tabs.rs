use crate::app::QuorumApp;
use crate::i18n::tr;
use crate::theme::em;
use crate::ui::icons::icon;
use crate::ui::markdown::cached_image_exists;
use crate::ui::motion::smooth_scroll_y;
use crate::ui::primitives::{badge, btn, btn_ghost, btn_primary, section_card};
use gpui::{AnyElement, Context, FontWeight, SharedString, div, img, prelude::*, px};
use std::path::PathBuf;
use std::time::Instant;

fn format_bytes(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

pub(super) fn render_files_tab(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let files = app
        .threed
        .active
        .as_ref()
        .map_or_default(|p| p.files.clone());
    let dir = app.threed.active.as_ref().map_or_default(|p| p.dir.clone());
    smooth_scroll_y("3d-tab-files-scroll")
        .flex_1()
        .min_h_0()
        .p(em(16.0))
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
                        .text_size(em(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text)
                        .child("Projektdateien"),
                )
                .when(!dir.is_empty(), |r| {
                    let reveal_dir = dir.clone();
                    r.child(
                        btn(theme)
                            .id("3d-files-reveal-dir")
                            .on_click(cx.listener(move |_this, _ev, _win, _cx| {
                                let _ = crate::state::backend::Backend::reveal_path(&reveal_dir);
                            }))
                            .child(icon("folder-open", 12.5, theme.muted))
                            .child(tr(app.lang, "Projektordner öffnen")),
                    )
                }),
        )
        .when(files.is_empty(), |d| {
            d.child(
                div()
                    .text_size(em(12.5))
                    .text_color(theme.subtle)
                    .child("Keine Projektdateien gefunden."),
            )
        })
        .children(files.into_iter().map(|entry| {
            let reveal_path = entry.path.clone();
            let fmt_label = entry.format.clone().unwrap_or_else(|| entry.kind.clone());
            div()
                .w_full()
                .px(em(12.0))
                .py(em(8.0))
                .rounded(theme.radius_sm)
                .bg(theme.surface)
                .border_1()
                .border_color(theme.border)
                .flex()
                .items_center()
                .justify_between()
                .gap(em(8.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(em(8.0))
                        .min_w_0()
                        .child(badge(
                            theme,
                            fmt_label.to_ascii_uppercase(),
                            theme.accent,
                            theme.accent_soft,
                        ))
                        .child(
                            div()
                                .font_family("JetBrains Mono")
                                .text_size(em(12.0))
                                .text_color(theme.text)
                                .truncate()
                                .child(SharedString::from(entry.name)),
                        )
                        .child(
                            div()
                                .text_size(em(11.0))
                                .text_color(theme.subtle)
                                .child(SharedString::from(format_bytes(entry.size))),
                        ),
                )
                .child(
                    btn_ghost(theme)
                        .id(SharedString::from(format!("3d-wf-rev-{}", entry.id)))
                        .px(em(8.0))
                        .py(em(3.0))
                        .text_size(em(11.0))
                        .on_click(cx.listener(move |_this, _ev, _win, _cx| {
                            let _ = crate::state::backend::Backend::reveal_path(&reveal_path);
                        }))
                        .child(icon("folder-open", 12.0, theme.muted))
                        .child("Zeigen"),
                )
        }))
        .into_any_element()
}

pub(super) fn render_textures_tab(app: &QuorumApp) -> AnyElement {
    let theme = &app.theme;
    let textures = app
        .threed
        .active
        .as_ref()
        .map_or_default(|p| p.textures.clone());
    smooth_scroll_y("3d-tab-tex-scroll")
        .flex_1()
        .min_h_0()
        .p(em(16.0))
        .flex()
        .flex_col()
        .gap(em(10.0))
        .child(
            div()
                .text_size(em(13.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text)
                .child(SharedString::from(format!("Texturen ({})", textures.len()))),
        )
        .when(textures.is_empty(), |d| {
            d.child(
                div()
                    .text_size(em(12.5))
                    .text_color(theme.subtle)
                    .child("Keine Texturen im Modell vorhanden."),
            )
        })
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(em(12.0))
                .children(textures.into_iter().map(|tex| {
                    let dim = match (tex.width, tex.height) {
                        (Some(w), Some(h)) => format!("{w} × {h} px"),
                        _ => "Textur".to_owned(),
                    };
                    let preview = tex.preview_path.filter(|p| cached_image_exists(p));
                    div()
                        .w(em(172.0))
                        .p(em(10.0))
                        .rounded(theme.radius_sm)
                        .bg(theme.surface)
                        .border_1()
                        .border_color(theme.border)
                        .flex()
                        .flex_col()
                        .gap(em(6.0))
                        .child(
                            div()
                                .w(em(150.0))
                                .h(em(150.0))
                                .rounded(theme.radius_sm)
                                .bg(theme.base)
                                .border_1()
                                .border_color(theme.border)
                                .flex()
                                .items_center()
                                .justify_center()
                                .overflow_hidden()
                                .when_some(preview, |box_d, p| {
                                    box_d.child(
                                        img(PathBuf::from(p))
                                            .w(em(144.0))
                                            .h(em(144.0))
                                            .object_fit(gpui::ObjectFit::Contain),
                                    )
                                })
                                .when(tex.width.is_none() && tex.height.is_none(), |b| b),
                        )
                        .child(
                            div()
                                .text_size(em(12.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.text)
                                .truncate()
                                .child(SharedString::from(tex.name)),
                        )
                        .child(
                            div()
                                .text_size(em(11.0))
                                .text_color(theme.subtle)
                                .child(SharedString::from(dim)),
                        )
                })),
        )
        .into_any_element()
}

pub(super) fn render_animations_tab(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let animations = app
        .threed
        .active
        .as_ref()
        .map_or_default(|p| p.animations.clone());
    if animations.is_empty() {
        return div()
            .flex_1()
            .min_h_0()
            .p(em(24.0))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(em(8.0))
            .text_color(theme.subtle)
            .child(icon("clapperboard", 24.0, theme.subtle))
            .child("Noch keine gerenderten Animations-Vorschauen vorhanden.")
            .into_any_element();
    }
    let idx = app.threed.anim_selected.min(animations.len() - 1);
    let anim = &animations[idx];
    let frame_count = anim.frames.len();
    let frame_idx = if frame_count > 0 {
        app.threed.anim_frame % frame_count
    } else {
        0
    };
    let current_frame = anim
        .frames
        .get(frame_idx)
        .filter(|p| cached_image_exists(p))
        .cloned();

    smooth_scroll_y("3d-tab-anim-scroll")
        .flex_1()
        .min_h_0()
        .p(em(16.0))
        .flex()
        .flex_col()
        .gap(em(12.0))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(em(6.0))
                .children(animations.iter().enumerate().map(|(i, a)| {
                    let active = i == idx;
                    btn(theme)
                        .id(SharedString::from(format!("3d-anim-sel-{i}")))
                        .bg(if active {
                            theme.accent_soft
                        } else {
                            theme.surface
                        })
                        .text_color(if active { theme.accent } else { theme.text })
                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                            this.threed.anim_selected = i;
                            this.threed.anim_frame = 0;
                            cx.notify();
                        }))
                        .child(SharedString::from(format!(
                            "{} ({:.1}s · {})",
                            a.name, a.length, a.loop_mode
                        )))
                })),
        )
        .child(
            div()
                .flex_1()
                .min_h(em(280.0))
                .rounded(theme.radius)
                .bg(theme.base)
                .border_1()
                .border_color(theme.border)
                .flex()
                .items_center()
                .justify_center()
                .p(em(12.0))
                .when_some(current_frame, |d, p| {
                    d.child(
                        img(PathBuf::from(p))
                            .w(em(380.0))
                            .h(em(300.0))
                            .object_fit(gpui::ObjectFit::Contain)
                            .rounded(theme.radius_sm),
                    )
                })
                .when(frame_count == 0, |d| {
                    d.child(
                        div()
                            .text_size(em(12.0))
                            .text_color(theme.subtle)
                            .child("Keine Frames für diese Animation."),
                    )
                }),
        )
        .when(frame_count > 0, |d| {
            d.child(
                div()
                    .flex()
                    .items_center()
                    .gap(em(8.0))
                    .child(
                        btn_primary(theme)
                            .id("3d-anim-play-toggle")
                            .on_click(cx.listener(|this, _ev, _win, cx| {
                                this.threed.anim_playing = !this.threed.anim_playing;
                                this.threed.anim_last_tick = Instant::now();
                                cx.notify();
                            }))
                            .child(icon(
                                if app.threed.anim_playing {
                                    "pause"
                                } else {
                                    "play"
                                },
                                13.0,
                                theme.accent_fg,
                            ))
                            .child(if app.threed.anim_playing {
                                "Pause"
                            } else {
                                "Abspielen"
                            }),
                    )
                    .child(
                        btn(theme)
                            .id("3d-anim-prev")
                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                this.threed.anim_playing = false;
                                this.threed.anim_frame =
                                    (this.threed.anim_frame + frame_count - 1) % frame_count;
                                cx.notify();
                            }))
                            .child("←"),
                    )
                    .child(
                        div()
                            .text_size(em(12.0))
                            .font_family("JetBrains Mono")
                            .text_color(theme.muted)
                            .child(SharedString::from(format!(
                                "Frame {} / {}",
                                frame_idx + 1,
                                frame_count
                            ))),
                    )
                    .child(
                        btn(theme)
                            .id("3d-anim-next")
                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                this.threed.anim_playing = false;
                                this.threed.anim_frame = (this.threed.anim_frame + 1) % frame_count;
                                cx.notify();
                            }))
                            .child("→"),
                    )
                    .child(div().flex_1().flex().gap(em(3.0)).children(
                        (0..frame_count.min(24)).map(|fi| {
                            let cur = fi == frame_idx;
                            div()
                                .id(SharedString::from(format!("3d-anim-dot-{fi}")))
                                .flex_1()
                                .h(px(8.0))
                                .rounded_full()
                                .cursor_pointer()
                                .bg(if cur { theme.accent } else { theme.overlay })
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    this.threed.anim_playing = false;
                                    this.threed.anim_frame = fi;
                                    cx.notify();
                                }))
                        }),
                    )),
            )
        })
        .into_any_element()
}

pub(super) fn render_history_tab(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let project_id = app.threed.active.as_ref().map_or_default(|p| p.id.clone());
    let history = app
        .threed
        .active
        .as_ref()
        .map_or_default(|p| p.history.clone());
    let logs = app.threed.log.clone();

    smooth_scroll_y("3d-tab-hist-scroll")
        .flex_1()
        .min_h_0()
        .p(em(16.0))
        .flex()
        .flex_col()
        .gap(em(14.0))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(em(8.0))
                .child(
                    div()
                        .text_size(em(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text)
                        .child(SharedString::from(format!(
                            "Gespeicherte Stände ({})",
                            history.len()
                        ))),
                )
                .when(history.is_empty(), |d| {
                    d.child(
                        div()
                            .text_size(em(12.0))
                            .text_color(theme.subtle)
                            .child("Noch keine früheren Modellstände gespeichert."),
                    )
                })
                .children(history.into_iter().enumerate().map(|(idx, entry)| {
                    let pid = project_id.clone();
                    let file = entry.file.clone();
                    let time_label = if entry.at > 0 {
                        crate::state::usage::format_date_time(entry.at)
                    } else {
                        entry.file.clone()
                    };
                    div()
                        .w_full()
                        .px(em(12.0))
                        .py(em(8.0))
                        .rounded(theme.radius_sm)
                        .bg(theme.surface)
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
                                        .text_size(em(12.0))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(theme.text)
                                        .child(SharedString::from(time_label)),
                                )
                                .child(
                                    div()
                                        .font_family("JetBrains Mono")
                                        .text_size(em(10.5))
                                        .text_color(theme.subtle)
                                        .truncate()
                                        .child(SharedString::from(entry.file)),
                                ),
                        )
                        .child(
                            btn(theme)
                                .id(SharedString::from(format!("3d-hist-restore-{idx}")))
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    this.restore_threed_version(&pid, &file, cx);
                                }))
                                .child(icon("history", 12.5, theme.accent))
                                .child("Wiederherstellen"),
                        )
                })),
        )
        .when(!logs.is_empty(), |d| {
            d.child(
                section_card(theme)
                    .child(
                        div()
                            .text_size(em(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text)
                            .child("Laufprotokoll"),
                    )
                    .child(
                        div()
                            .font_family("JetBrains Mono")
                            .text_size(em(11.5))
                            .line_height(em(16.5))
                            .text_color(theme.muted)
                            .child(SharedString::from(logs.join("\n"))),
                    ),
            )
        })
        .into_any_element()
}
