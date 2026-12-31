use crate::app::QuorumApp;
use crate::i18n::tr;
use crate::state::catalog::{image_engine_label, provider_meta};
use crate::state::context::{
    LiveActivityKind, activity_label, current_live_activity, format_background_task_breakdown,
    summarize_background_tasks,
};
use crate::state::models::Message;
use crate::state::store::short_path;
use crate::state::usage::{fmt_compact_tokens, format_time_hm};
use crate::theme::{em, with_alpha};
use crate::ui::brand::provider_mark;
use crate::ui::icons::icon;
use crate::ui::markdown::{
    BlockRenderOpts, MarkdownContext, cached_image_dimensions, cached_image_exists, fit_image_box,
    render_block, render_compaction, render_markdown_with_context, render_usage_footer,
};
use crate::ui::motion::{msg_send_in, pulsing_text, spinning_icon};
use crate::ui::primitives::{
    btn, btn_ghost, icon_btn, icon_btn_danger, icon_for_btn, icon_for_danger_btn, simple_tooltip,
};
use gpui::{
    AnyElement, BoxShadow, ClipboardItem, Context, FontWeight, SharedString, div, point,
    prelude::*, px,
};
use std::sync::Arc;

pub(super) fn build_chat_markdown_context(
    app: &QuorumApp,
    cx: &Context<QuorumApp>,
) -> MarkdownContext {
    let cwd = app
        .store
        .active_session()
        .map(|s| s.cwd.as_str())
        .filter(|c| !c.trim().is_empty())
        .or_else(|| {
            let d = app.store.data.settings.default_cwd.as_str();
            (!d.trim().is_empty()).then_some(d)
        })
        .map(ToOwned::to_owned);
    let weak = cx.entity().downgrade();
    MarkdownContext {
        cwd,
        on_open_file: Some(Arc::new(move |link, _window, cx| {
            let _ = weak.update(cx, |this, cx| {
                this.open_file_link(&link, cx);
            });
        })),
    }
}

pub(super) fn render_message(
    app: &QuorumApp,
    session_id: &str,
    msg: &Message,
    live: bool,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;
    let is_user = msg.role == "user";
    let is_system = msg.role == "system";
    let msg_group = SharedString::from(format!("msg-g-{}", msg.id));
    let md_ctx = build_chat_markdown_context(app, cx);
    let time_str = if theme.show_timestamps && msg.created_at > 0 {
        Some(format_time_hm(msg.created_at))
    } else {
        None
    };

    if is_system {
        let key = format!("compact-{}", msg.id);
        let open = app.store.expanded_thinking.contains(&key);
        let key_toggle = key.clone();
        let body = msg
            .blocks
            .iter()
            .filter_map(|b| match b {
                crate::state::models::Block::Text { text } => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n\n");
        let comp_label = match msg.compaction.as_ref() {
            Some(c) => {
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
            }
            None => tr(lang, "System-Zusammenfassung").to_owned(),
        };
        return div()
            .w_full()
            .rounded(theme.radius)
            .border_1()
            .border_color(with_alpha(theme.accent, 0.35))
            .bg(with_alpha(theme.surface, 0.45))
            .overflow_hidden()
            .child(
                div()
                    .id(SharedString::from(format!("sys-card-{}", msg.id)))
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
                        if !this.store.expanded_thinking.remove(&key_toggle) {
                            this.store.expanded_thinking.insert(key_toggle.clone());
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
                            theme, lang, &body, &key, false, &md_ctx,
                        )),
                )
            })
            .into_any_element();
    }

    if is_user {
        let user_text = msg
            .blocks
            .iter()
            .filter_map(|b| match b {
                crate::state::models::Block::Text { text } => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n");
        let mut user_images: Vec<String> = msg.images.clone();
        for b in &msg.blocks {
            if let crate::state::models::Block::Image { path, .. } = b
                && !user_images.contains(path)
            {
                user_images.push(path.clone());
            }
        }
        let user_files = msg.files.clone();
        let user_inline_atts = msg.attachments.clone();
        let sid_copy = session_id.to_owned();
        let mid_copy = msg.id.clone();
        let sid_edit = session_id.to_owned();
        let mid_edit = msg.id.clone();
        let sid_del = session_id.to_owned();
        let mid_del = msg.id.clone();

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

        let bubble = div()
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
                                        .id(SharedString::from(format!("uimg-{}-{ii}", msg.id)))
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
                                            gpui::img(std::path::PathBuf::from(path))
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
                    .when(
                        !user_files.is_empty() || !user_inline_atts.is_empty(),
                        |col| {
                            col.child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap(em(5.0))
                                    .children(user_files.into_iter().enumerate().map(|(fi, f)| {
                                        let fname = f.name.clone();
                                        let fpath = f.path.clone();
                                        let ftext = f.text.clone();
                                        div()
                                            .id(SharedString::from(format!(
                                                "ufile-{}-{fi}",
                                                msg.id
                                            )))
                                            .px(em(8.0))
                                            .py(em(3.5))
                                            .rounded(theme.radius_sm)
                                            .bg(theme.overlay)
                                            .border_1()
                                            .border_color(theme.border)
                                            .flex()
                                            .items_center()
                                            .gap(em(5.0))
                                            .text_size(em(11.0))
                                            .text_color(theme.muted)
                                            .cursor_pointer()
                                            .hover(|s| s.bg(theme.hover).text_color(theme.text))
                                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                                this.open_lightbox_file(
                                                    fname.clone(),
                                                    fpath.clone(),
                                                    ftext.clone(),
                                                    cx,
                                                );
                                            }))
                                            .child(icon("file", 11.5, theme.subtle))
                                            .child(SharedString::from(f.name))
                                    }))
                                    .children(user_inline_atts.into_iter().map(|att| {
                                        div()
                                            .px(em(8.0))
                                            .py(em(3.5))
                                            .rounded(theme.radius_sm)
                                            .bg(theme.overlay)
                                            .border_1()
                                            .border_color(theme.border)
                                            .flex()
                                            .items_center()
                                            .gap(em(5.0))
                                            .text_size(em(11.0))
                                            .text_color(theme.muted)
                                            .child(icon("image", 11.5, theme.subtle))
                                            .child(SharedString::from(att.name))
                                    })),
                            )
                        },
                    )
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
                    .child(
                        icon_btn(theme, 22.0)
                            .id(SharedString::from(format!("msg-copy-{}", msg.id)))
                            .tooltip(simple_tooltip(*theme, tr(lang, "Kopieren"), None))
                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                this.copy_message_text(&sid_copy, &mid_copy, cx);
                            }))
                            .child(icon_for_btn("copy", 11.5, theme)),
                    )
                    .child(
                        icon_btn(theme, 22.0)
                            .id(SharedString::from(format!("msg-edit-{}", msg.id)))
                            .tooltip(simple_tooltip(*theme, tr(lang, "Bearbeiten"), None))
                            .on_click(cx.listener(move |this, _ev, win, cx| {
                                this.edit_user_message(&sid_edit, &mid_edit, win, cx);
                            }))
                            .child(icon_for_btn("pencil", 11.5, theme)),
                    )
                    .child(
                        icon_btn_danger(theme, 22.0)
                            .id(SharedString::from(format!("msg-del-{}", msg.id)))
                            .tooltip(simple_tooltip(*theme, tr(lang, "Löschen"), None))
                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                this.delete_chat_message(&sid_del, &mid_del, cx);
                            }))
                            .child(icon_for_danger_btn("trash-2", 11.5, theme)),
                    ),
            );
        if app.last_sent_msg_id.as_deref() == Some(msg.id.as_str()) {
            return msg_send_in(SharedString::from(format!("msg-send-{}", msg.id)), bubble)
                .into_any_element();
        }
        return bubble.into_any_element();
    }

    let prov = msg.provider.as_deref().unwrap_or("claude");
    let prov_name = provider_meta(prov).name;
    let model_chip = msg.model.clone();
    let sid_copy = session_id.to_owned();
    let mid_copy = msg.id.clone();
    let sid_regen = session_id.to_owned();
    let mid_regen = msg.id.clone();
    let sid_del = session_id.to_owned();
    let mid_del = msg.id.clone();

    let active_run_id = live.then(|| app.store.active_run_id(session_id)).flatten();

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
                .when(!live, |row| {
                    row.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(em(2.0))
                            .opacity(0.0)
                            .group_hover(msg_group, |s| s.opacity(1.0))
                            .child(
                                icon_btn(theme, 22.0)
                                    .id(SharedString::from(format!("asst-copy-{}", msg.id)))
                                    .tooltip(simple_tooltip(*theme, tr(lang, "Kopieren"), None))
                                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                                        this.copy_message_text(&sid_copy, &mid_copy, cx);
                                    }))
                                    .child(icon_for_btn("copy", 11.5, theme)),
                            )
                            .child(
                                icon_btn(theme, 22.0)
                                    .id(SharedString::from(format!("asst-regen-{}", msg.id)))
                                    .tooltip(simple_tooltip(
                                        *theme,
                                        tr(lang, "Neu generieren"),
                                        None,
                                    ))
                                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                                        this.regenerate_message(&sid_regen, &mid_regen, cx);
                                    }))
                                    .child(icon_for_btn("rotate-cw", 11.5, theme)),
                            )
                            .child(
                                icon_btn_danger(theme, 22.0)
                                    .id(SharedString::from(format!("asst-del-{}", msg.id)))
                                    .tooltip(simple_tooltip(*theme, tr(lang, "Löschen"), None))
                                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                                        this.delete_chat_message(&sid_del, &mid_del, cx);
                                    }))
                                    .child(icon_for_danger_btn("trash-2", 11.5, theme)),
                            ),
                    )
                }),
        )
        .when_some(msg.compaction.as_ref(), |d, comp| {
            d.child(render_compaction(theme, app.lang, comp))
        })
        .when(msg.blocks.is_empty() && msg.error.is_none() && live, |d| {
            d.child(pulsing_text(
                SharedString::from(format!("thinking-live-{}", msg.id)),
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
            let bg_key = format!("msg-bg-tasks-{}", msg.id);
            let bg_expanded = app.store.expanded_tools.contains(&bg_key);
            let bg_toggle_key = bg_key.clone();
            let en = lang == crate::i18n::Lang::En;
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
                                    .id(SharedString::from(format!("bg-tasks-open-{}", msg.id)))
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .items_center()
                                    .gap(em(7.0))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _ev, _win, cx| {
                                        this.open_background_tasks_dock(cx);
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
                                div()
                                    .flex()
                                    .items_center()
                                    .flex_shrink_0()
                                    .gap(em(4.0))
                                    .child(
                                        btn_ghost(theme)
                                            .id(SharedString::from(format!(
                                                "bg-tasks-dock-{}",
                                                msg.id
                                            )))
                                            .px(em(6.0))
                                            .py(em(2.0))
                                            .text_size(em(10.5))
                                            .on_click(cx.listener(|this, _ev, _win, cx| {
                                                this.open_background_tasks_dock(cx);
                                            }))
                                            .child(icon("bot", 11.0, theme.muted))
                                            .child(tr(lang, "Im Panel")),
                                    )
                                    .child(
                                        icon_btn(theme, 22.0)
                                            .id(SharedString::from(format!(
                                                "bg-tasks-toggle-{}",
                                                msg.id
                                            )))
                                            .tooltip(simple_tooltip(
                                                *theme,
                                                tr(lang, "Aufgaben"),
                                                None,
                                            ))
                                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                                if !this.store.expanded_tools.remove(&bg_toggle_key)
                                                {
                                                    this.store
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
                            ),
                    )
                    .when(bg_expanded, |list| {
                        list.children(msg.blocks.iter().enumerate().filter_map(|(bi, block)| {
                            if !matches!(block, crate::state::models::Block::Tool { .. }) {
                                return None;
                            }
                            let key = format!("{}-{bi}", msg.id);
                            let expanded = app.store.expanded_tools.contains(&key);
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
                                        if !this.store.expanded_tools.remove(&toggle_key) {
                                            this.store.expanded_tools.insert(toggle_key.clone());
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
                    .rposition(|b| matches!(b, crate::state::models::Block::Text { .. }))
            } else {
                None
            };
            let last_thinking_idx = if live {
                msg.blocks
                    .iter()
                    .rposition(|b| matches!(b, crate::state::models::Block::Thinking { .. }))
            } else {
                None
            };
            let entity_base = cx.entity().downgrade();
            msg.blocks
                .iter()
                .enumerate()
                .filter(move |&(bi, b)| {
                    if matches!(
                        b,
                        crate::state::models::Block::Unknown(_)
                            | crate::state::models::Block::Tool { .. }
                    ) {
                        return false;
                    }
                    if live
                        && matches!(b, crate::state::models::Block::Thinking { .. })
                        && Some(bi) != last_thinking_idx
                    {
                        return false;
                    }
                    true
                })
                .map(move |(bi, block)| {
                    let key = format!("{}-{bi}", msg.id);
                    if let crate::state::models::Block::Model { project_id } = block {
                        let pid = project_id.clone();
                        let ent = entity_base.clone();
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
                            .justify_between()
                            .gap(em(10.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(em(8.0))
                                    .child(icon("box", 15.0, theme.accent))
                                    .child(
                                        div()
                                            .text_size(em(12.5))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(theme.text)
                                            .child(SharedString::from(format!(
                                                "3D-Modell ({})",
                                                project_id
                                            ))),
                                    ),
                            )
                            .child(
                                btn(theme)
                                    .id(SharedString::from(format!("open-3d-{key}")))
                                    .on_click(move |_ev, _win, cx| {
                                        let _ = ent.update(cx, |this, cx| {
                                            this.open_threed_project_from_chat(&pid, cx);
                                        });
                                    })
                                    .child(icon("external-link", 12.0, theme.accent))
                                    .child(tr(lang, "3D-Modell öffnen")),
                            )
                            .into_any_element();
                    }
                    if let crate::state::models::Block::Image { path, engine } = block {
                        let exists = cached_image_exists(path);
                        let p_open = path.clone();
                        let e_open = engine.clone();
                        let p_save = path.clone();
                        let p_reveal = path.clone();
                        let p_copy = path.clone();
                        let ent_open = entity_base.clone();
                        let ent_save = entity_base.clone();
                        let ent_rev = entity_base.clone();
                        let ent_copy = entity_base.clone();
                        return div()
                            .flex()
                            .flex_col()
                            .gap(em(6.0))
                            .when(exists, |d| {
                                d.child({
                                    let (img_w, img_h) =
                                        fit_image_box(cached_image_dimensions(path), 440.0, 340.0);
                                    div()
                                        .id(SharedString::from(format!("gen-img-{key}")))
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
                                            gpui::img(std::path::PathBuf::from(path))
                                                .w_full()
                                                .h_full()
                                                .object_fit(gpui::ObjectFit::Contain),
                                        )
                                })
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
                                                .child(SharedString::from(
                                                    image_engine_label(eng).to_owned(),
                                                )),
                                        )
                                    })
                                    .child(
                                        btn_ghost(theme)
                                            .id(SharedString::from(format!("img-save-{key}")))
                                            .px(em(6.0))
                                            .py(em(2.0))
                                            .text_size(em(10.5))
                                            .on_click(move |_ev, _win, cx| {
                                                let _ = ent_save.update(cx, |this, cx| {
                                                    this.save_image_as(&p_save, cx);
                                                });
                                            })
                                            .child(icon("download", 11.0, theme.subtle))
                                            .child(tr(lang, "Speichern unter")),
                                    )
                                    .child(
                                        btn_ghost(theme)
                                            .id(SharedString::from(format!("img-rev-{key}")))
                                            .px(em(6.0))
                                            .py(em(2.0))
                                            .text_size(em(10.5))
                                            .on_click(move |_ev, _win, cx| {
                                                let _ = ent_rev.update(cx, |this, cx| {
                                                    this.reveal_path(&p_reveal, cx);
                                                });
                                            })
                                            .child(icon("folder-open", 11.0, theme.subtle))
                                            .child(tr(lang, "Im Ordner zeigen")),
                                    )
                                    .child(
                                        btn_ghost(theme)
                                            .id(SharedString::from(format!("img-cp-{key}")))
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
                    let is_tool = matches!(block, crate::state::models::Block::Tool { .. });
                    let expanded = if is_tool {
                        app.store.expanded_tools.contains(&key)
                    } else {
                        app.store.expanded_thinking.contains(&key)
                    };
                    let toggle_key = key.clone();
                    let entity = entity_base.clone();
                    let block_live = match block {
                        crate::state::models::Block::Text { .. } => {
                            live && Some(bi) == last_text_idx
                        }
                        _ => live,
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
                                let set = if is_tool {
                                    &mut this.store.expanded_tools
                                } else {
                                    &mut this.store.expanded_thinking
                                };
                                if !set.remove(&toggle_key) {
                                    set.insert(toggle_key.clone());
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
            let en = lang == crate::i18n::Lang::En;
            let verb = activity_label(act.kind, en);
            let act_ico = match act.kind {
                LiveActivityKind::Command => "terminal",
                LiveActivityKind::Search => "search",
                LiveActivityKind::Edit => "file-pen-line",
                LiveActivityKind::Read => "file",
                LiveActivityKind::Thinking => "brain",
                _ => "loader-circle",
            };
            let tasks_chip_label = if bg_stats.total == 1 {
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
                                SharedString::from(format!("live-act-spin-{}", msg.id)),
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
                                    btn_ghost(theme)
                                        .id(SharedString::from(format!(
                                            "live-act-tasks-{}",
                                            msg.id
                                        )))
                                        .px(em(6.5))
                                        .py(em(2.0))
                                        .text_size(em(10.5))
                                        .on_click(cx.listener(|this, _ev, _win, cx| {
                                            this.open_background_tasks_dock(cx);
                                        }))
                                        .child(icon("bot", 11.0, theme.muted))
                                        .child(SharedString::from(tasks_chip_label)),
                                )
                            })
                            .when_some(active_run_id, |r, rid| {
                                r.child(
                                    btn_ghost(theme)
                                        .id(SharedString::from(format!("live-act-stop-{}", msg.id)))
                                        .px(em(7.0))
                                        .py(em(2.5))
                                        .text_size(em(11.0))
                                        .text_color(theme.bad)
                                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                                            this.stop_run(&rid, cx);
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
            let sid_retry = session_id.to_owned();
            let mid_retry = msg.id.clone();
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
                        div()
                            .flex()
                            .items_center()
                            .gap(em(4.0))
                            .flex_shrink_0()
                            .child(
                                btn_ghost(theme)
                                    .id(SharedString::from(format!("err-copy-{}", msg.id)))
                                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            err_copy.clone(),
                                        ));
                                        this.set_toast("Fehlermeldung kopiert.", cx);
                                    }))
                                    .child(icon("copy", 12.0, theme.muted)),
                            )
                            .child(
                                btn(theme)
                                    .id(SharedString::from(format!("err-retry-{}", msg.id)))
                                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                                        this.regenerate_message(&sid_retry, &mid_retry, cx);
                                    }))
                                    .child(icon("rotate-cw", 12.0, theme.text))
                                    .child(tr(lang, "Wiederholen")),
                            ),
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

/// Trennt Info-/Warn-Hinweise (inkl. Alt-Nachrichten mit `⚠ `-Präfix im Fehlerfeld)
/// sauber von echten Fehlermeldungen, damit Hinweise nicht als rote Fehlerbox mit „Wiederholen“ erscheinen.
pub(crate) fn split_message_notices_and_error(
    msg: &Message,
) -> (Vec<(String, String)>, Option<String>) {
    let mut notices: Vec<(String, String)> = msg
        .notices
        .iter()
        .filter(|n| !n.text.trim().is_empty())
        .map(|n| (n.level.clone(), n.text.clone()))
        .collect();
    let mut error_lines: Vec<&str> = Vec::new();
    if let Some(raw) = msg.error.as_deref() {
        for line in raw.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Some(stripped) = trimmed.strip_prefix("⚠").map(str::trim) {
                let level = if stripped.starts_with("Experimental CodeArt aktiv") {
                    "info"
                } else {
                    "warn"
                };
                if !stripped.is_empty() && !notices.iter().any(|(_, t)| t == stripped) {
                    notices.push((level.to_owned(), stripped.to_owned()));
                }
                continue;
            }
            let legacy_level = if trimmed.starts_with("Experimental CodeArt aktiv") {
                Some("info")
            } else if trimmed.starts_with("CodeArt hat das Limit von ") {
                Some("warn")
            } else {
                None
            };
            if let Some(level) = legacy_level {
                if !notices.iter().any(|(_, t)| t == trimmed) {
                    notices.push((level.to_owned(), trimmed.to_owned()));
                }
                continue;
            }
            error_lines.push(trimmed);
        }
    }
    let error = (!error_lines.is_empty()).then(|| error_lines.join("\n"));
    (notices, error)
}

#[cfg(test)]
mod tests {
    use super::split_message_notices_and_error;
    use crate::state::models::{Message, MessageNotice};

    #[test]
    fn splits_structured_and_legacy_notices_from_real_errors() {
        let mut msg = Message {
            notices: vec![MessageNotice {
                level: "info".to_owned(),
                text: "Experimental CodeArt aktiv (User-Zugriff)".to_owned(),
            }],
            error: Some(
                "⚠ Experimental CodeArt aktiv (User-Zugriff)\n⚠ Rundenlimit erreicht\nAPI 500"
                    .to_owned(),
            ),
            ..Default::default()
        };

        let (notices, err) = split_message_notices_and_error(&msg);
        assert_eq!(notices.len(), 2);
        assert_eq!(
            notices[0],
            (
                "info".to_owned(),
                "Experimental CodeArt aktiv (User-Zugriff)".to_owned()
            )
        );
        assert_eq!(
            notices[1],
            ("warn".to_owned(), "Rundenlimit erreicht".to_owned())
        );
        assert_eq!(err.as_deref(), Some("API 500"));

        msg.notices.clear();
        msg.error = Some("⚠ Experimental CodeArt aktiv (Container)".to_owned());
        let (legacy_only, no_err) = split_message_notices_and_error(&msg);
        assert_eq!(
            legacy_only,
            vec![(
                "info".to_owned(),
                "Experimental CodeArt aktiv (Container)".to_owned()
            )]
        );
        assert_eq!(no_err, None);

        msg.error = Some(
            "Experimental CodeArt aktiv (User-Zugriff)\nCodeArt hat das Limit von 12 automatischen Tool-Runden erreicht."
                .to_owned(),
        );
        let (unprefixed_notices, unprefixed_err) = split_message_notices_and_error(&msg);
        assert_eq!(
            unprefixed_notices,
            vec![
                (
                    "info".to_owned(),
                    "Experimental CodeArt aktiv (User-Zugriff)".to_owned()
                ),
                (
                    "warn".to_owned(),
                    "CodeArt hat das Limit von 12 automatischen Tool-Runden erreicht.".to_owned()
                ),
            ]
        );
        assert_eq!(unprefixed_err, None);
    }
}
