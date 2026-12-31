use crate::app::QuorumApp;
use crate::i18n::{Lang, tr};
use crate::state::catalog::{image_engine_label, provider_meta};
use crate::state::context::{
    LiveActivityKind, activity_label, current_live_activity, format_background_task_breakdown,
    message_plain_text, summarize_background_tasks,
};
use crate::state::models::{Block, Message};
use crate::state::store::short_path;
use crate::state::usage::{fmt_compact_tokens, format_time_hm};
use crate::theme::{em, with_alpha};
use crate::ui::brand::provider_mark;
use crate::ui::icons::icon;
use crate::ui::markdown::{
    BlockRenderOpts, MarkdownContext, cached_image_dimensions, cached_image_exists, fit_image_box,
    render_block, render_compaction, render_markdown_with_context, render_usage_footer,
};
use crate::ui::motion::{pulsing_text, spinning_icon};
use crate::ui::primitives::{btn_ghost, icon_btn, icon_for_btn, simple_tooltip};
use crate::views::chat::split_message_notices_and_error;
use gpui::{
    AnyElement, BoxShadow, ClipboardItem, Context, FontWeight, SharedString, div, point,
    prelude::*, px,
};
use serde_json::Value;
use std::path::PathBuf;

/// Converts a projected remote message JSON payload into a typed `Message` so the remote chat
/// view renders 1:1 with the local chat view using the exact same block and markdown components.
pub(super) fn parse_remote_message(raw: &Value, index: usize) -> Message {
    let mut msg = serde_json::from_value::<Message>(raw.clone()).unwrap_or_default();
    if msg.id.is_empty() {
        msg.id = format!("rc-msg-{index}");
    }
    if msg.role.is_empty() {
        msg.role = "assistant".to_owned();
    }
    for block in &mut msg.blocks {
        let Block::Tool {
            input,
            running,
            is_error,
            extra,
            ..
        } = block
        else {
            continue;
        };
        if let Value::String(text) = input {
            let trimmed = text.trim();
            if (trimmed.starts_with('{') || trimmed.starts_with('['))
                && let Ok(parsed) = serde_json::from_str::<Value>(trimmed)
            {
                *input = parsed;
            }
        }
        let status = extra.get("status").and_then(Value::as_str);
        if running.is_none() && status == Some("running") {
            *running = Some(true);
        }
        if is_error.is_none() && status == Some("error") {
            *is_error = Some(true);
        }
    }
    msg
}

pub(super) fn render_remote_message(
    app: &QuorumApp,
    session_id: &str,
    msg: &Message,
    live: bool,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;
    let msg_group = SharedString::from(format!("rc-msg-g-{}", msg.id));
    let md_ctx = MarkdownContext {
        cwd: None,
        on_open_file: None,
    };
    let time_str =
        (theme.show_timestamps && msg.created_at > 0).then(|| format_time_hm(msg.created_at));

    if msg.role == "system" {
        return render_remote_system_message(app, msg, &md_ctx, cx);
    }
    if msg.role == "user" {
        return render_remote_user_message(app, msg, msg_group, time_str, cx);
    }

    let prov = msg.provider.as_deref().unwrap_or("claude");
    let prov_name = provider_meta(prov).name;
    let model_chip = msg.model.clone();
    let copy_text = message_plain_text(msg);
    let stop_sid = session_id.to_owned();
    let (msg_notices, msg_error) = split_message_notices_and_error(msg);

    div()
        .group(msg_group.clone())
        .w_full()
        .flex()
        .flex_col()
        .gap(em(10.0))
        .when_some(msg.handoff.as_ref(), |col, ho| {
            let from_name = provider_meta(&ho.from).name;
            let to_name = provider_meta(prov).name;
            let label = format!(
                "{from_name} → {to_name} · {} · {} Nachr. · ~{} Tok",
                tr(lang, "Übergabe"),
                ho.messages,
                fmt_compact_tokens(ho.tokens)
            );
            col.child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(em(8.0))
                    .child(div().flex_1().h(px(1.0)).bg(theme.border))
                    .child(
                        div()
                            .px(em(10.0))
                            .py(em(3.0))
                            .rounded_full()
                            .bg(theme.surface)
                            .border_1()
                            .border_color(theme.border)
                            .flex()
                            .items_center()
                            .gap(em(5.0))
                            .text_size(em(10.5))
                            .text_color(theme.subtle)
                            .child(icon("arrow-right-left", 11.0, theme.accent))
                            .child(SharedString::from(label)),
                    )
                    .child(div().flex_1().h(px(1.0)).bg(theme.border)),
            )
        })
        .child(
            div()
                .w_full()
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
                        .child(provider_mark(prov, 12.0))
                        .child(
                            div()
                                .text_size(em(11.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.muted)
                                .child(prov_name),
                        )
                        .when_some(model_chip, |row, model| {
                            row.child(
                                div()
                                    .px(em(6.0))
                                    .py(em(1.0))
                                    .rounded(em(4.0))
                                    .bg(theme.surface)
                                    .text_size(em(10.0))
                                    .font_family("JetBrains Mono")
                                    .text_color(theme.subtle)
                                    .truncate()
                                    .child(SharedString::from(model)),
                            )
                        })
                        .when_some(time_str, |row, ts| {
                            row.child(
                                div()
                                    .text_size(em(10.5))
                                    .text_color(theme.subtle)
                                    .child(SharedString::from(ts)),
                            )
                        }),
                )
                .when(!live && !copy_text.is_empty(), |row| {
                    let copy_val = copy_text.clone();
                    row.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(em(2.0))
                            .opacity(0.0)
                            .group_hover(msg_group, |s| s.opacity(1.0))
                            .child(
                                icon_btn(theme, 22.0)
                                    .id(SharedString::from(format!("rc-asst-copy-{}", msg.id)))
                                    .tooltip(simple_tooltip(*theme, tr(lang, "Kopieren"), None))
                                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            copy_val.clone(),
                                        ));
                                        this.set_toast("Nachricht kopiert.", cx);
                                    }))
                                    .child(icon_for_btn("copy", 11.5, theme)),
                            ),
                    )
                }),
        )
        .when_some(msg.compaction.as_ref(), |d, comp| {
            d.child(render_compaction(theme, lang, comp))
        })
        .when(msg.blocks.is_empty() && msg.error.is_none() && live, |d| {
            d.child(pulsing_text(
                SharedString::from(format!("rc-thinking-live-{}", msg.id)),
                div()
                    .text_size(em(12.5))
                    .text_color(theme.subtle)
                    .child(tr(lang, "Denkt nach …")),
            ))
        })
        .when(!live, |col| {
            let bg_stats = summarize_background_tasks(&msg.blocks);
            if bg_stats.total == 0 {
                return col;
            }
            let bg_key = format!("rc-bg-tasks-{}", msg.id);
            let bg_expanded = app.remote_ui.expanded_tools.contains(&bg_key);
            let bg_toggle_key = bg_key.clone();
            let bg_row_toggle_key = bg_key.clone();
            let en = lang == Lang::En;
            let count_label = if bg_stats.total == 1 {
                format!("1 {}", tr(lang, "Hintergrundaufgabe"))
            } else {
                format!("{} {}", bg_stats.total, tr(lang, "Hintergrundaufgaben"))
            };
            let breakdown = format_background_task_breakdown(&bg_stats, en);
            let has_err = bg_stats.errors > 0;
            let entity_tools = cx.entity().downgrade();

            col.child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(em(4.0))
                    .child(
                        div()
                            .w_full()
                            .px(em(10.0))
                            .py(em(5.0))
                            .rounded(theme.radius_sm)
                            .bg(with_alpha(theme.surface, 0.55))
                            .border_1()
                            .border_color(if has_err {
                                with_alpha(theme.bad, 0.35)
                            } else {
                                theme.border
                            })
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(em(8.0))
                            .child(
                                div()
                                    .id(SharedString::from(format!("rc-bg-tasks-open-{}", msg.id)))
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .items_center()
                                    .gap(em(7.0))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                                        if !this.remote_ui.expanded_tools.remove(&bg_row_toggle_key)
                                        {
                                            this.remote_ui
                                                .expanded_tools
                                                .insert(bg_row_toggle_key.clone());
                                        }
                                        cx.notify();
                                    }))
                                    .child(icon(
                                        if has_err { "circle-alert" } else { "check" },
                                        12.5,
                                        if has_err { theme.bad } else { theme.ok },
                                    ))
                                    .child(
                                        div()
                                            .text_size(em(11.5))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(theme.text)
                                            .flex_shrink_0()
                                            .child(SharedString::from(count_label)),
                                    )
                                    .when(!breakdown.is_empty(), |r| {
                                        r.child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .text_size(em(11.0))
                                                .text_color(theme.subtle)
                                                .truncate()
                                                .child(SharedString::from(breakdown)),
                                        )
                                    }),
                            )
                            .child(
                                icon_btn(theme, 22.0)
                                    .id(SharedString::from(format!(
                                        "rc-bg-tasks-toggle-{}",
                                        msg.id
                                    )))
                                    .tooltip(simple_tooltip(*theme, tr(lang, "Aufgaben"), None))
                                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                                        if !this.remote_ui.expanded_tools.remove(&bg_toggle_key) {
                                            this.remote_ui
                                                .expanded_tools
                                                .insert(bg_toggle_key.clone());
                                        }
                                        cx.notify();
                                    }))
                                    .child(icon(
                                        if bg_expanded {
                                            "chevron-down"
                                        } else {
                                            "chevron-right"
                                        },
                                        11.5,
                                        theme.subtle,
                                    )),
                            ),
                    )
                    .when(bg_expanded, |list| {
                        list.children(msg.blocks.iter().enumerate().filter_map(|(bi, block)| {
                            if !matches!(block, Block::Tool { .. }) {
                                return None;
                            }
                            let key = format!("rc-{}-{bi}", msg.id);
                            let expanded = app.remote_ui.expanded_tools.contains(&key);
                            let toggle_key = key.clone();
                            let ent = entity_tools.clone();
                            Some(render_block(
                                theme,
                                lang,
                                block,
                                BlockRenderOpts {
                                    key: &key,
                                    expanded,
                                    live: false,
                                },
                                &md_ctx,
                                move |_win, cx| {
                                    let _ = ent.update(cx, |this, cx| {
                                        if !this.remote_ui.expanded_tools.remove(&toggle_key) {
                                            this.remote_ui
                                                .expanded_tools
                                                .insert(toggle_key.clone());
                                        }
                                        cx.notify();
                                    });
                                },
                            ))
                        }))
                    }),
            )
        })
        .children({
            let last_text_idx = if live {
                msg.blocks
                    .iter()
                    .rposition(|b| matches!(b, Block::Text { .. }))
            } else {
                None
            };
            let last_thinking_idx = if live {
                msg.blocks
                    .iter()
                    .rposition(|b| matches!(b, Block::Thinking { .. }))
            } else {
                None
            };
            let entity_base = cx.entity().downgrade();
            msg.blocks
                .iter()
                .enumerate()
                .filter(move |&(bi, b)| {
                    if matches!(b, Block::Unknown(_) | Block::Tool { .. }) {
                        return false;
                    }
                    if live && matches!(b, Block::Thinking { .. }) && Some(bi) != last_thinking_idx
                    {
                        return false;
                    }
                    true
                })
                .map(move |(bi, block)| {
                    let key = format!("rc-{}-{bi}", msg.id);
                    if let Block::Model { project_id } = block {
                        return div()
                            .w_full()
                            .px(em(12.0))
                            .py(em(9.0))
                            .rounded(theme.radius)
                            .bg(theme.surface)
                            .border_1()
                            .border_color(theme.border)
                            .flex()
                            .items_center()
                            .gap(em(8.0))
                            .child(icon("box", 15.0, theme.accent))
                            .child(
                                div()
                                    .text_size(em(12.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(theme.text)
                                    .child(SharedString::from(format!("3D-Modell ({project_id})"))),
                            )
                            .into_any_element();
                    }
                    if let Block::Image { path, engine } = block {
                        let exists = cached_image_exists(path);
                        let p_open = path.clone();
                        let e_open = engine.clone();
                        let p_copy = path.clone();
                        let ent_open = entity_base.clone();
                        let ent_copy = entity_base.clone();
                        return div()
                            .flex()
                            .flex_col()
                            .gap(em(6.0))
                            .when(exists, |d| {
                                let (img_w, img_h) =
                                    fit_image_box(cached_image_dimensions(path), 440.0, 340.0);
                                d.child(
                                    div()
                                        .id(SharedString::from(format!("rc-gen-img-{key}")))
                                        .w(em(img_w))
                                        .h(em(img_h))
                                        .flex_shrink_0()
                                        .overflow_hidden()
                                        .rounded(theme.radius)
                                        .border_1()
                                        .border_color(theme.border)
                                        .cursor_pointer()
                                        .on_click(move |_ev, _win, cx| {
                                            let _ = ent_open.update(cx, |this, cx| {
                                                this.open_lightbox_image(
                                                    p_open.clone(),
                                                    e_open.clone(),
                                                    cx,
                                                );
                                            });
                                        })
                                        .child(
                                            gpui::img(PathBuf::from(path))
                                                .w_full()
                                                .h_full()
                                                .object_fit(gpui::ObjectFit::Contain),
                                        ),
                                )
                            })
                            .when(!exists, |d| {
                                d.child(
                                    div()
                                        .px(em(10.0))
                                        .py(em(6.0))
                                        .rounded(theme.radius_sm)
                                        .bg(theme.surface)
                                        .text_size(em(11.5))
                                        .text_color(theme.subtle)
                                        .child(SharedString::from(format!("Bild: {path}"))),
                                )
                            })
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(em(6.0))
                                    .when_some(engine.as_deref(), |row, eng| {
                                        row.child(
                                            div()
                                                .text_size(em(10.5))
                                                .text_color(theme.subtle)
                                                .child(SharedString::from(image_engine_label(eng))),
                                        )
                                    })
                                    .child(
                                        btn_ghost(theme)
                                            .id(SharedString::from(format!("rc-img-cp-{key}")))
                                            .px(em(6.0))
                                            .py(em(2.0))
                                            .text_size(em(10.5))
                                            .on_click(move |_ev, _win, cx| {
                                                let _ = ent_copy.update(cx, |this, cx| {
                                                    cx.write_to_clipboard(
                                                        ClipboardItem::new_string(p_copy.clone()),
                                                    );
                                                    this.set_toast("Bildpfad kopiert.", cx);
                                                });
                                            })
                                            .child(icon("copy", 11.0, theme.subtle))
                                            .child(tr(lang, "Pfad")),
                                    ),
                            )
                            .into_any_element();
                    }
                    let expanded = app.remote_ui.expanded_blocks.contains(&key);
                    let toggle_key = key.clone();
                    let entity = entity_base.clone();
                    let block_live = if matches!(block, Block::Text { .. }) {
                        live && Some(bi) == last_text_idx
                    } else {
                        live
                    };
                    render_block(
                        theme,
                        lang,
                        block,
                        BlockRenderOpts {
                            key: &key,
                            expanded,
                            live: block_live,
                        },
                        &md_ctx,
                        move |_win, cx| {
                            let _ = entity.update(cx, |this, cx| {
                                if !this.remote_ui.expanded_blocks.remove(&toggle_key) {
                                    this.remote_ui.expanded_blocks.insert(toggle_key.clone());
                                }
                                cx.notify();
                            });
                        },
                    )
                })
        })
        .when(live, |col| {
            let act = current_live_activity(&msg.blocks);
            let bg_stats = summarize_background_tasks(&msg.blocks);
            let en = lang == Lang::En;
            let verb = activity_label(act.kind, en);
            let act_ico = match act.kind {
                LiveActivityKind::Command => "terminal",
                LiveActivityKind::Search => "search",
                LiveActivityKind::Edit => "file-pen-line",
                LiveActivityKind::Read => "file",
                LiveActivityKind::Thinking => "brain",
                _ => "loader-circle",
            };
            let tasks_chip = if bg_stats.total == 1 {
                if en {
                    "1 task".to_owned()
                } else {
                    "1 Aufgabe".to_owned()
                }
            } else {
                format!("{} {}", bg_stats.total, tr(lang, "Aufgaben"))
            };
            col.child(
                div()
                    .w_full()
                    .px(em(10.0))
                    .py(em(6.0))
                    .rounded(theme.radius_sm)
                    .bg(with_alpha(theme.accent_soft, 0.55))
                    .border_1()
                    .border_color(with_alpha(theme.accent, 0.30))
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
                            .child(spinning_icon(
                                SharedString::from(format!("rc-live-act-spin-{}", msg.id)),
                                act_ico,
                                13.0,
                                theme.accent,
                            ))
                            .child(
                                div()
                                    .text_size(em(11.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(theme.accent)
                                    .flex_shrink_0()
                                    .child(verb),
                            )
                            .when(!act.summary.is_empty(), |r| {
                                r.child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .font_family("JetBrains Mono")
                                        .text_size(em(11.0))
                                        .text_color(theme.muted)
                                        .truncate()
                                        .child(SharedString::from(act.summary)),
                                )
                            })
                            .when(act.count > 1, |r| {
                                r.child(
                                    div()
                                        .px(em(6.0))
                                        .py(em(1.0))
                                        .rounded_full()
                                        .bg(theme.surface)
                                        .text_size(em(10.0))
                                        .text_color(theme.subtle)
                                        .child(SharedString::from(format!("+{}", act.count - 1))),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .flex_shrink_0()
                            .gap(em(6.0))
                            .when(bg_stats.total > 0, |r| {
                                r.child(
                                    div()
                                        .px(em(6.5))
                                        .py(em(2.0))
                                        .rounded(theme.radius_sm)
                                        .bg(theme.surface)
                                        .flex()
                                        .items_center()
                                        .gap(em(4.0))
                                        .text_size(em(10.5))
                                        .text_color(theme.muted)
                                        .child(icon("bot", 11.0, theme.muted))
                                        .child(SharedString::from(tasks_chip)),
                                )
                            })
                            .when(!stop_sid.is_empty(), |r| {
                                r.child(
                                    btn_ghost(theme)
                                        .id(SharedString::from(format!(
                                            "rc-live-act-stop-{}",
                                            msg.id
                                        )))
                                        .px(em(7.0))
                                        .py(em(2.5))
                                        .text_size(em(11.0))
                                        .text_color(theme.bad)
                                        .on_click(cx.listener(move |this, _ev, _win, _cx| {
                                            this.send_remote_stop(&stop_sid);
                                        }))
                                        .child(icon("square", 10.5, theme.bad))
                                        .child(tr(lang, "Stopp")),
                                )
                            }),
                    ),
            )
        })
        .children(msg_notices.into_iter().map(|(level, text)| {
            let is_warn = level == "warn";
            let (bg, border, fg, ico_name, ico_col) = if is_warn {
                (
                    theme.warn_soft,
                    with_alpha(theme.warn, 0.35),
                    theme.warn,
                    "triangle-alert",
                    theme.warn,
                )
            } else {
                (
                    with_alpha(theme.accent_soft, 0.45),
                    with_alpha(theme.accent, 0.25),
                    theme.muted,
                    "info",
                    theme.accent,
                )
            };
            div()
                .w_full()
                .px(em(11.0))
                .py(em(7.0))
                .rounded(theme.radius)
                .bg(bg)
                .border_1()
                .border_color(border)
                .flex()
                .items_center()
                .gap(em(8.0))
                .child(icon(ico_name, 13.0, ico_col))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(em(12.0))
                        .text_color(fg)
                        .child(SharedString::from(text)),
                )
        }))
        .when_some(msg_error, |d, err| {
            let err_copy = err.clone();
            d.child(
                div()
                    .w_full()
                    .px(em(12.0))
                    .py(em(9.0))
                    .rounded(theme.radius)
                    .bg(theme.bad_soft)
                    .border_1()
                    .border_color(with_alpha(theme.bad, 0.35))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(em(10.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(em(12.5))
                            .text_color(theme.bad)
                            .child(SharedString::from(err)),
                    )
                    .child(
                        btn_ghost(theme)
                            .id(SharedString::from(format!("rc-err-copy-{}", msg.id)))
                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(err_copy.clone()));
                                this.set_toast("Fehlermeldung kopiert.", cx);
                            }))
                            .child(icon("copy", 12.0, theme.muted)),
                    ),
            )
        })
        .when_some(
            msg.usage
                .as_ref()
                .and_then(|u| render_usage_footer(theme, u, msg.model.as_deref(), prov)),
            |d, footer| d.child(footer),
        )
        .into_any_element()
}

fn render_remote_system_message(
    app: &QuorumApp,
    msg: &Message,
    md_ctx: &MarkdownContext,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;
    let key = format!("rc-compact-{}", msg.id);
    let open = app.remote_ui.expanded_blocks.contains(&key);
    let key_toggle = key.clone();
    let body = msg
        .blocks
        .iter()
        .filter_map(|b| match b {
            Block::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n\n");
    let comp_label = if let Some(c) = msg.compaction.as_ref() {
        let kind_lbl = if c.auto.unwrap_or(false) {
            tr(lang, "Automatisch kompaktiert")
        } else {
            tr(lang, "Verlauf kompaktiert")
        };
        let saved = c.tokens_before.saturating_sub(c.tokens_after);
        if saved > 0 {
            format!(
                "{kind_lbl} · {} Nachr. · −{} Tok",
                c.messages,
                fmt_compact_tokens(saved)
            )
        } else {
            format!("{kind_lbl} · {} Nachr.", c.messages)
        }
    } else {
        tr(lang, "System-Zusammenfassung").to_owned()
    };

    div()
        .w_full()
        .rounded(theme.radius)
        .border_1()
        .border_color(with_alpha(theme.accent, 0.35))
        .bg(with_alpha(theme.surface, 0.45))
        .overflow_hidden()
        .child(
            div()
                .id(SharedString::from(format!("rc-sys-card-{}", msg.id)))
                .w_full()
                .px(em(12.0))
                .py(em(8.0))
                .flex()
                .items_center()
                .justify_between()
                .gap(em(8.0))
                .cursor_pointer()
                .hover(|s| s.bg(theme.hover))
                .on_click(cx.listener(move |this, _ev, _win, cx| {
                    if !this.remote_ui.expanded_blocks.remove(&key_toggle) {
                        this.remote_ui.expanded_blocks.insert(key_toggle.clone());
                    }
                    cx.notify();
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(em(7.0))
                        .child(icon("fold-vertical", 13.5, theme.accent))
                        .child(
                            div()
                                .text_size(em(12.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.muted)
                                .child(SharedString::from(comp_label)),
                        ),
                )
                .child(icon(
                    if open {
                        "chevron-down"
                    } else {
                        "chevron-right"
                    },
                    12.5,
                    theme.subtle,
                )),
        )
        .when(open && !body.is_empty(), |col| {
            col.child(
                div()
                    .w_full()
                    .px(em(14.0))
                    .py(em(10.0))
                    .border_t_1()
                    .border_color(with_alpha(theme.border, 0.7))
                    .child(render_markdown_with_context(
                        theme, lang, &body, &key, false, md_ctx,
                    )),
            )
        })
        .into_any_element()
}

fn render_remote_user_message(
    app: &QuorumApp,
    msg: &Message,
    msg_group: SharedString,
    time_str: Option<String>,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;
    let user_text = msg
        .blocks
        .iter()
        .filter_map(|b| match b {
            Block::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n");
    let mut user_images = msg.images.clone();
    for b in &msg.blocks {
        if let Block::Image { path, .. } = b
            && !user_images.contains(path)
        {
            user_images.push(path.clone());
        }
    }
    let copy_text = user_text.clone();
    let bubble_bg = if theme.accent_user_bubbles {
        with_alpha(theme.accent, 0.14)
    } else {
        theme.surface
    };
    let bubble_border = if theme.accent_user_bubbles {
        with_alpha(theme.accent, 0.36)
    } else {
        with_alpha(theme.border_strong, 0.70)
    };
    let user_font_size = theme.chat_font_size;
    let user_line_height = user_font_size * (22.0 / 14.0);

    div()
        .group(msg_group.clone())
        .w_full()
        .flex()
        .flex_col()
        .items_end()
        .gap(em(4.0))
        .child(
            div()
                .max_w(em(760.0))
                .px(em(theme.density.bubble_px()))
                .py(em(theme.density.bubble_py()))
                .rounded_tl(theme.radius_island)
                .rounded_tr(theme.radius_island)
                .rounded_bl(theme.radius_island)
                .rounded_br(theme.radius_sm)
                .bg(bubble_bg)
                .border_1()
                .border_color(bubble_border)
                .shadow(vec![BoxShadow {
                    color: theme.sheen,
                    offset: point(px(0.0), px(1.0)),
                    blur_radius: px(0.0),
                    spread_radius: px(0.0),
                    inset: true,
                }])
                .flex()
                .flex_col()
                .gap(em(8.0))
                .when(!user_images.is_empty(), |col| {
                    col.child(div().flex().flex_wrap().gap(em(6.0)).children(
                        user_images.into_iter().enumerate().map(|(ii, path)| {
                            let p_open = path.clone();
                            if cached_image_exists(&path) {
                                let (img_w, img_h) =
                                    fit_image_box(cached_image_dimensions(&path), 220.0, 160.0);
                                return div()
                                    .id(SharedString::from(format!("rc-uimg-{}-{ii}", msg.id)))
                                    .w(em(img_w))
                                    .h(em(img_h))
                                    .flex_shrink_0()
                                    .overflow_hidden()
                                    .rounded(theme.radius_sm)
                                    .border_1()
                                    .border_color(theme.border)
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                                        this.open_lightbox_image(p_open.clone(), None, cx);
                                    }))
                                    .child(
                                        gpui::img(PathBuf::from(path))
                                            .w_full()
                                            .h_full()
                                            .object_fit(gpui::ObjectFit::Contain),
                                    )
                                    .into_any_element();
                            }
                            div()
                                .px(em(8.0))
                                .py(em(4.0))
                                .rounded(theme.radius_sm)
                                .bg(theme.overlay)
                                .border_1()
                                .border_color(theme.border)
                                .flex()
                                .items_center()
                                .gap(em(5.0))
                                .text_size(em(11.0))
                                .text_color(theme.subtle)
                                .child(icon("image", 12.0, theme.subtle))
                                .child(SharedString::from(short_path(&path)))
                                .into_any_element()
                        }),
                    ))
                })
                .when(!user_text.is_empty(), |col| {
                    col.child(
                        div()
                            .text_size(em(user_font_size))
                            .line_height(em(user_line_height))
                            .text_color(theme.text)
                            .child(SharedString::from(user_text)),
                    )
                }),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(em(4.0))
                .opacity(0.0)
                .group_hover(msg_group, |s| s.opacity(1.0))
                .when_some(time_str, |row, ts| {
                    row.child(
                        div()
                            .mr(em(4.0))
                            .text_size(em(10.5))
                            .text_color(theme.subtle)
                            .child(SharedString::from(ts)),
                    )
                })
                .when(!copy_text.is_empty(), |row| {
                    row.child(
                        icon_btn(theme, 22.0)
                            .id(SharedString::from(format!("rc-msg-copy-{}", msg.id)))
                            .tooltip(simple_tooltip(*theme, tr(lang, "Kopieren"), None))
                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(copy_text.clone()));
                                this.set_toast("Nachricht kopiert.", cx);
                            }))
                            .child(icon_for_btn("copy", 11.5, theme)),
                    )
                }),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::parse_remote_message;
    use crate::state::models::Block;
    use serde_json::json;

    #[test]
    fn parses_remote_tool_json_input_and_notices() {
        let raw = json!({
            "id": "m1",
            "role": "assistant",
            "provider": "claude",
            "model": "claude-sonnet-4-6",
            "createdAt": 1700000000000u64,
            "notices": [{ "level": "info", "text": "Experimental CodeArt aktiv" }],
            "blocks": [
                {
                    "kind": "tool",
                    "id": "t1",
                    "name": "Bash",
                    "status": "running",
                    "input": "{\"command\":\"cargo test\"}",
                    "output": null
                },
                { "kind": "text", "text": "Hallo Remote" }
            ]
        });

        let parsed = parse_remote_message(&raw, 0);
        assert_eq!(parsed.id, "m1");
        assert_eq!(parsed.notices.len(), 1);
        assert_eq!(parsed.notices[0].level, "info");
        match &parsed.blocks[0] {
            Block::Tool {
                name,
                input,
                running,
                ..
            } => {
                assert_eq!(name, "Bash");
                assert_eq!(input["command"], "cargo test");
                assert_eq!(*running, Some(true));
            }
            other => panic!("expected tool block, got {other:?}"),
        }
    }
}
