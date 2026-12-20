use crate::app::QuorumApp;
use crate::i18n::tr;
use crate::state::catalog::{
    all_models_for_provider, apply_mode_patch, canonical_model, current_mode_id,
    default_visible_model, effort_label, mode_icon, mode_label, model_display_label, model_efforts,
    modes_for_provider, provider_meta,
};
use crate::state::models::{Message, SpeedTier};
use crate::state::store::{DockPanel, SettingsTab, format_ago, now_ms, short_path};
use crate::state::usage::{current_meters, fmt_compact_tokens, format_time_hm};
use crate::theme::{em, with_alpha};
use crate::ui::brand::{provider_dot, provider_mark};
use crate::ui::icons::icon;
use crate::ui::markdown::{
    cached_image_exists, render_block, render_compaction, render_usage_footer,
};
use crate::ui::motion::{
    SPRING_SNAPPY, backdrop_in, chevron_indicator, msg_send_in, panel_slide_in, pop_in,
    pulsing_dot, pulsing_text, run_beam, spinning_icon, spring_phase,
};
use crate::ui::primitives::{
    anchored_above_popover, anchored_above_right_popover, animated_progress_bar, btn, btn_ghost,
    btn_primary, composer_shell, h_divider, icon_btn, icon_btn_danger, icon_for_btn,
    icon_for_danger_btn, island_float, section_eyebrow, simple_tooltip, status_dot,
    toggle_pill_animated,
};
use gpui::{
    AnimationExt, AnyElement, BoxShadow, ClipboardItem, Context, ExternalPaths, FontWeight,
    ScrollEvent, SharedString, div, point, prelude::*, px, relative,
};
use quorum_core::goal::{GoalState, GoalStatus};
use std::cell::RefCell;
use std::collections::HashMap;

const DEFAULT_VISIBLE_MESSAGES: usize = 30;

thread_local! {
    static CHAT_TOKEN_CACHE: RefCell<HashMap<String, (u64, usize, u64)>> =
        RefCell::new(HashMap::with_capacity(32));
}

fn cached_session_tokens(
    session: &crate::state::models::ChatSession,
    usage_tokens_rev: u64,
) -> u64 {
    let key_meta = (usage_tokens_rev, session.messages.len());
    if let Some(hit) = CHAT_TOKEN_CACHE.with(|cell| {
        cell.borrow()
            .get(&session.id)
            .filter(|(u, len, _)| (*u, *len) == key_meta)
            .map(|(_, _, tok)| *tok)
    }) {
        return hit;
    }
    let total: u64 = session
        .messages
        .iter()
        .filter_map(|m| m.usage.as_ref())
        .map(|u| u.input_tokens.unwrap_or(0) + u.output_tokens.unwrap_or(0))
        .sum();
    CHAT_TOKEN_CACHE.with(|cell| {
        let mut map = cell.borrow_mut();
        if map.len() >= 256 {
            map.clear();
        }
        map.insert(session.id.clone(), (key_meta.0, key_meta.1, total));
    });
    total
}

struct ComposerMeta {
    session_id: String,
    provider: String,
    model_label: String,
    mode_id: &'static str,
    mode_label: &'static str,
    modes: &'static [crate::state::catalog::ModeChoice],
    efforts: Vec<String>,
    current_effort: Option<String>,
    speed_tiers: Vec<SpeedTier>,
    current_speed: Option<String>,
    chat_kind: String,
    ultracode: bool,
    supports_direct: bool,
    supports_ultracode: bool,
    text_only: bool,
    cwd_short: String,
    msg_count: usize,
    chat_tokens: u64,
    running: bool,
    active_run_id: Option<String>,
    can_send: bool,
    goal: Option<GoalState>,
}

pub fn render_chat_view(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;

    let Some(session) = app.store.active_session() else {
        return div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(em(16.0))
            .pb(em(64.0))
            .child(
                div()
                    .text_size(em(24.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text)
                    .child("Mit Dateien und Werkzeugen am Projekt arbeiten"),
            )
            .child(
                btn_primary(theme)
                    .id("chat-empty-new")
                    .gap(em(7.0))
                    .on_click(cx.listener(|this, _ev, _win, cx| {
                        this.new_chat(None, None, cx);
                    }))
                    .child(icon("plus", 15.0, theme.accent_fg))
                    .child(tr(lang, "Neuer Chat")),
            )
            .into_any_element();
    };

    let session_id = session.id.clone();
    let provider = session.provider.clone();
    let meta = provider_meta(&provider);
    let running = app.store.is_session_running(&session_id);
    let active_run_id = app.store.active_run_id(&session_id);
    let queued = app
        .store
        .queued
        .get(&session_id)
        .cloned()
        .unwrap_or_default();

    let custom_models = app
        .store
        .data
        .settings
        .custom_models
        .get(&provider)
        .map(Vec::as_slice);
    let all_models = all_models_for_provider(&provider, &app.store.statuses, custom_models);
    let current_model_id = session
        .options
        .model
        .as_deref()
        .map(|id| canonical_model(&provider, id))
        .or_else(|| {
            default_visible_model(
                &provider,
                &app.store.statuses,
                custom_models,
                &app.store.data.settings.hidden_models,
                app.store.data.settings.show_older_models.unwrap_or(false),
            )
        });
    let current_model_info = current_model_id
        .as_deref()
        .and_then(|mid| all_models.iter().find(|m| m.id == mid));
    let model_label = current_model_info
        .map(model_display_label)
        .or_else(|| {
            current_model_id.as_deref().map(|mid| {
                let fallback = crate::state::models::ModelInfo {
                    id: mid.to_owned(),
                    label: mid.to_owned(),
                    ..Default::default()
                };
                model_display_label(&fallback)
            })
        })
        .unwrap_or_else(|| meta.name.to_owned());
    let efforts = model_efforts(&provider, current_model_info);
    let current_effort = session.options.effort.clone();
    let speed_tiers = current_model_info
        .map(|m| m.speed_tiers.clone())
        .unwrap_or_default();
    let current_speed = session.options.speed.clone();
    let modes = modes_for_provider(&provider);
    let mode_id = current_mode_id(&provider, &session.options);
    let active_mode_label = mode_label(&provider, mode_id);
    let chat_kind = session
        .options
        .chat_mode
        .as_deref()
        .map(|m| match m {
            "text" | "direct" => "text",
            "image" => "image",
            _ => "coding",
        })
        .unwrap_or("coding")
        .to_owned();
    let text_only = matches!(provider.as_str(), "ollama" | "local" | "api");
    let can_send = app.composer_has_text || !app.attachments.is_empty();

    let chat_tokens = cached_session_tokens(session, app.store.usage_tokens_rev);

    let composer_meta = ComposerMeta {
        session_id: session_id.clone(),
        provider: provider.clone(),
        model_label,
        mode_id,
        mode_label: active_mode_label,
        modes,
        efforts,
        current_effort,
        speed_tiers,
        current_speed,
        chat_kind: chat_kind.clone(),
        ultracode: session.options.ultracode.unwrap_or(false),
        supports_direct: meta.supports_direct,
        supports_ultracode: meta.supports_ultracode,
        text_only,
        cwd_short: short_path(&session.cwd),
        msg_count: session.message_count(),
        chat_tokens,
        running,
        active_run_id,
        can_send,
        goal: session.goal.clone(),
    };

    if session.messages_deferred {
        return div()
            .relative()
            .size_full()
            .flex()
            .min_h_0()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .min_h_0()
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap(em(9.0))
                            .text_size(em(12.5))
                            .text_color(theme.subtle)
                            .child(spinning_icon(
                                "chat-hydrate-spin",
                                "loader-circle",
                                15.0,
                                theme.accent,
                            ))
                            .child(tr(app.lang, "Chatverlauf wird geladen …")),
                    )
                    .child(
                        div()
                            .w_full()
                            .px(em(16.0))
                            .pb(em(14.0))
                            .pt(em(4.0))
                            .flex()
                            .flex_col()
                            .items_center()
                            .flex_shrink_0()
                            .child(render_composer_block(app, &composer_meta, false, cx)),
                    ),
            )
            .into_any_element();
    }

    if session.messages.is_empty() {
        let headline = match chat_kind.as_str() {
            "text" => "Fragen, schreiben und besprechen",
            "image" => "Bilder erzeugen und bearbeiten",
            _ => "Mit Dateien und Werkzeugen am Projekt arbeiten",
        };
        return div()
            .relative()
            .size_full()
            .flex()
            .min_h_0()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .px(em(16.0))
                    .pb(em(64.0))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .mb(em(28.0))
                            .text_size(em(24.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text)
                            .child(headline),
                    )
                    .child(render_composer_block(app, &composer_meta, true, cx))
                    .when(
                        chat_kind == "coding" && !text_only && !composer_meta.cwd_short.is_empty(),
                        |d| {
                            d.child(
                                div()
                                    .id("empty-chat-cwd-pill")
                                    .mt(em(16.0))
                                    .px(em(12.0))
                                    .py(em(5.0))
                                    .rounded_full()
                                    .border_1()
                                    .border_color(theme.border)
                                    .bg(with_alpha(theme.surface, 0.60))
                                    .flex()
                                    .items_center()
                                    .gap(em(7.0))
                                    .text_size(em(12.5))
                                    .text_color(theme.muted)
                                    .cursor_pointer()
                                    .hover(|s| {
                                        s.border_color(theme.border_strong)
                                            .bg(theme.hover)
                                            .text_color(theme.text)
                                    })
                                    .tooltip(simple_tooltip(*theme, session.cwd.clone(), None))
                                    .on_click(cx.listener(|this, _ev, _win, cx| {
                                        this.pick_cwd_for_active_chat(cx);
                                    }))
                                    .child(icon("folder", 14.0, theme.subtle))
                                    .child(SharedString::from(composer_meta.cwd_short.clone())),
                            )
                        },
                    ),
            )
            .when(app.store.options_open, |d| {
                d.child(render_options_panel(app, &session_id, cx))
            })
            .into_any_element();
    }

    let total_msgs = session.messages.len();
    let search_matches = app.active_chat_search_matches(cx);
    let focused_match_msg = if search_matches.is_empty() {
        None
    } else {
        let clamped = app
            .chat_search_match_idx
            .min(search_matches.len().saturating_sub(1));
        Some(search_matches[clamped])
    };
    let visible_limit = app
        .chat_visible_limit
        .get(&session_id)
        .copied()
        .unwrap_or(DEFAULT_VISIBLE_MESSAGES);
    let start_idx = total_msgs.saturating_sub(visible_limit);
    let hidden_msgs = start_idx;
    let last_idx = total_msgs.saturating_sub(1);
    let sid_load_more = session_id.clone();

    let max_y: f32 = app.chat_scroll.max_offset().y.into();
    let cur_y: f32 = app.chat_scroll.offset().y.into();
    let show_jump_bottom = !(app.chat_follow_bottom && app.pending_chat_scroll_bottom > 0)
        && max_y > 80.0
        && (max_y + cur_y) > 96.0;

    div()
        .relative()
        .size_full()
        .flex()
        .min_h_0()
        .on_drop(cx.listener(|this, paths: &ExternalPaths, _win, cx| {
            this.attach_external_paths(paths.paths(), cx);
        }))
        .child(
            div()
                .relative()
                .flex_1()
                .min_w_0()
                .h_full()
                .flex()
                .flex_col()
                .min_h_0()
                .child(
                    div()
                        .id("chat-messages-scroll")
                        .track_scroll(&app.chat_scroll)
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .overflow_y_scroll()
                        .on_scroll(cx.listener(|this, ev: &ScrollEvent, _win, cx| {
                            let dy: f32 = ev.delta.pixel_delta(px(20.0)).y.into();
                            let max_off: f32 = this.chat_scroll.max_offset().y.into();
                            let cur_off: f32 = this.chat_scroll.offset().y.into();
                            let next_follow = if dy > 0.5 && max_off > 20.0 {
                                false
                            } else {
                                max_off <= 4.0 || (max_off + cur_off - dy) <= 64.0
                            };
                            if !next_follow {
                                this.pending_chat_scroll_bottom = 0;
                            }
                            let next_scrolled_up = !next_follow && max_off > 80.0;
                            if this.chat_follow_bottom != next_follow
                                || this.chat_scrolled_up != next_scrolled_up
                            {
                                this.chat_follow_bottom = next_follow;
                                this.chat_scrolled_up = next_scrolled_up;
                                cx.notify();
                            }
                        }))
                        .px(em(16.0))
                        .py(em(24.0))
                        .flex()
                        .flex_col()
                        .items_center()
                        .child(
                            div()
                                .w_full()
                                .max_w(em(1024.0))
                                .flex()
                                .flex_col()
                                .gap(em(22.0))
                                .when(hidden_msgs > 0, |col| {
                                    col.child(
                                        div().w_full().flex().justify_center().child(
                                            btn(theme)
                                                .id("chat-load-older")
                                                .rounded_full()
                                                .px(em(14.0))
                                                .py(em(5.0))
                                                .text_size(em(11.5))
                                                .text_color(theme.muted)
                                                .on_click(cx.listener(
                                                    move |this, _ev, _win, cx| {
                                                        let entry = this
                                                            .chat_visible_limit
                                                            .entry(sid_load_more.clone())
                                                            .or_insert(DEFAULT_VISIBLE_MESSAGES);
                                                        *entry = entry.saturating_add(50);
                                                        cx.notify();
                                                    },
                                                ))
                                                .child(icon("history", 12.5, theme.subtle))
                                                .child(SharedString::from(format!(
                                                    "Ältere Nachrichten laden (+{hidden_msgs})"
                                                ))),
                                        ),
                                    )
                                })
                                .children(session.messages[start_idx..].iter().enumerate().map(
                                    |(offset, msg)| {
                                        let i = start_idx + offset;
                                        let is_live = running && i == last_idx;
                                        let is_hit = search_matches.contains(&i);
                                        let is_focus_hit = focused_match_msg == Some(i);
                                        let rendered =
                                            render_message(app, &session_id, msg, is_live, cx);
                                        if !is_hit {
                                            return rendered;
                                        }
                                        div()
                                            .w_full()
                                            .pl(em(10.0))
                                            .py(em(4.0))
                                            .rounded(theme.radius)
                                            .border_l_2()
                                            .border_color(if is_focus_hit {
                                                theme.accent
                                            } else {
                                                with_alpha(theme.accent, 0.40)
                                            })
                                            .bg(if is_focus_hit {
                                                with_alpha(theme.accent, 0.08)
                                            } else {
                                                with_alpha(theme.accent, 0.03)
                                            })
                                            .child(rendered)
                                            .into_any_element()
                                    },
                                )),
                        ),
                )
                .when(show_jump_bottom || app.chat_scrolled_up, |col| {
                    col.child(
                        div()
                            .w_full()
                            .pb(em(4.0))
                            .flex()
                            .justify_center()
                            .child(pop_in(
                                "chat-jump-bottom-pop",
                                btn(theme)
                                    .id("chat-jump-bottom-btn")
                                    .rounded_full()
                                    .px(em(12.0))
                                    .py(em(4.5))
                                    .bg(theme.overlay)
                                    .border_color(theme.border_strong)
                                    .text_size(em(11.5))
                                    .text_color(theme.text)
                                    .on_click(cx.listener(|this, _ev, _win, cx| {
                                        this.schedule_chat_scroll_bottom();
                                        cx.notify();
                                    }))
                                    .child(icon("arrow-down", 12.5, theme.accent))
                                    .child(tr(app.lang, "Nach unten")),
                            )),
                    )
                })
                .when(!queued.is_empty(), |d| {
                    d.child(
                        div()
                            .w_full()
                            .px(em(16.0))
                            .pb(em(6.0))
                            .flex()
                            .justify_center()
                            .child(
                                div()
                                    .w_full()
                                    .max_w(em(1024.0))
                                    .p(em(8.0))
                                    .rounded(theme.radius)
                                    .bg(theme.surface)
                                    .border_1()
                                    .border_color(theme.border)
                                    .flex()
                                    .flex_col()
                                    .gap(em(5.0))
                                    .child(
                                        div()
                                            .text_size(em(11.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(theme.subtle)
                                            .child(SharedString::from(format!(
                                                "{} ({})",
                                                tr(app.lang, "Warteschlange"),
                                                queued.len()
                                            ))),
                                    )
                                    .children(queued.into_iter().map(|item| {
                                        let sid_rm = session_id.clone();
                                        let sid_ed = session_id.clone();
                                        let qid = item.id.clone();
                                        let qid_ed = item.id.clone();
                                        div()
                                            .w_full()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .gap(em(6.0))
                                            .px(em(8.0))
                                            .py(em(4.0))
                                            .rounded(theme.radius_sm)
                                            .bg(theme.overlay)
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .text_size(em(12.0))
                                                    .text_color(theme.text)
                                                    .truncate()
                                                    .child(SharedString::from(item.text)),
                                            )
                                            .child(
                                                icon_btn(theme, 22.0)
                                                    .id(SharedString::from(format!(
                                                        "q-ed-{qid_ed}"
                                                    )))
                                                    .tooltip(simple_tooltip(
                                                        *theme,
                                                        tr(app.lang, "Bearbeiten"),
                                                        None,
                                                    ))
                                                    .on_click(cx.listener(
                                                        move |this, _ev, _win, cx| {
                                                            this.edit_queued_message(
                                                                &sid_ed, &qid_ed, cx,
                                                            );
                                                        },
                                                    ))
                                                    .child(icon_for_btn("pencil", 11.5, theme)),
                                            )
                                            .child(
                                                icon_btn_danger(theme, 22.0)
                                                    .id(SharedString::from(format!("q-rm-{qid}")))
                                                    .tooltip(simple_tooltip(
                                                        *theme,
                                                        tr(app.lang, "Aus Warteschlange entfernen"),
                                                        None,
                                                    ))
                                                    .on_click(cx.listener(
                                                        move |this, _ev, _win, cx| {
                                                            if let Some(list) =
                                                                this.store.queued.get_mut(&sid_rm)
                                                            {
                                                                list.retain(|q| q.id != qid);
                                                            }
                                                            cx.notify();
                                                        },
                                                    ))
                                                    .child(icon_for_danger_btn("x", 12.0, theme)),
                                            )
                                    })),
                            ),
                    )
                })
                .child(
                    div()
                        .w_full()
                        .px(em(16.0))
                        .pb(em(14.0))
                        .pt(em(4.0))
                        .flex()
                        .flex_col()
                        .items_center()
                        .flex_shrink_0()
                        .child(render_composer_block(app, &composer_meta, false, cx)),
                ),
        )
        .when(app.chat_search_open, |d| {
            d.child(render_chat_search_bar(app, &search_matches, cx))
        })
        .when(app.store.options_open, |d| {
            d.child(render_options_panel(app, &session_id, cx))
        })
        .into_any_element()
}

fn render_chat_search_bar(
    app: &QuorumApp,
    matches: &[usize],
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;
    let query_empty = app.chat_search_input.read(cx).text().trim().is_empty();
    let count_text = if query_empty {
        String::new()
    } else if matches.is_empty() {
        "0 / 0".to_owned()
    } else {
        let cur = app
            .chat_search_match_idx
            .min(matches.len().saturating_sub(1))
            + 1;
        format!("{cur} / {}", matches.len())
    };

    div()
        .absolute()
        .top(em(12.0))
        .right(em(16.0))
        .child(pop_in(
            "chat-search-bar-pop",
            island_float(theme)
                .w(em(340.0))
                .px(em(10.0))
                .py(em(6.0))
                .rounded(theme.radius)
                .flex()
                .items_center()
                .gap(em(6.0))
                .child(icon("search", 13.5, theme.subtle))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(app.chat_search_input.clone()),
                )
                .when(!count_text.is_empty(), |row| {
                    row.child(
                        div()
                            .font_family("JetBrains Mono")
                            .text_size(em(11.0))
                            .text_color(if matches.is_empty() {
                                theme.bad
                            } else {
                                theme.subtle
                            })
                            .flex_shrink_0()
                            .child(SharedString::from(count_text)),
                    )
                })
                .child(
                    icon_btn(theme, 22.0)
                        .id("chat-search-prev")
                        .tooltip(simple_tooltip(
                            *theme,
                            tr(lang, "Vorheriger Treffer"),
                            Some("Shift+↵"),
                        ))
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            this.step_chat_search(-1, cx);
                        }))
                        .child(icon_for_btn("chevron-up", 13.0, theme)),
                )
                .child(
                    icon_btn(theme, 22.0)
                        .id("chat-search-next")
                        .tooltip(simple_tooltip(
                            *theme,
                            tr(lang, "Nächster Treffer"),
                            Some("↵"),
                        ))
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            this.step_chat_search(1, cx);
                        }))
                        .child(icon_for_btn("chevron-down", 13.0, theme)),
                )
                .child(
                    icon_btn(theme, 22.0)
                        .id("chat-search-close")
                        .tooltip(simple_tooltip(*theme, tr(lang, "Schließen"), Some("Esc")))
                        .on_click(cx.listener(|this, _ev, win, cx| {
                            this.close_chat_search(win, cx);
                        }))
                        .child(icon_for_btn("x", 12.5, theme)),
                ),
        ))
        .into_any_element()
}

fn render_composer_block(
    app: &QuorumApp,
    meta: &ComposerMeta,
    centered: bool,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let max_width = if centered { em(768.0) } else { em(1024.0) };
    let (chat_ico, chat_label) = match meta.chat_kind.as_str() {
        "text" => ("message-square", "Text"),
        "image" => ("image", "Bild"),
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

    div()
        .w_full()
        .max_w(max_width)
        .flex()
        .flex_col()
        .gap(em(6.0))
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
                                    .font_family("JetBrains Mono")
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
                                this.apply_at_suggestion(val_click.clone(), cx);
                            }))
                            .child(icon(ico, 12.5, ico_col))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .font_family("JetBrains Mono")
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
                .when(meta.running, |d| {
                    d.child(run_beam("chat-composer-run-beam", theme.accent))
                })
                .when(!app.attachments.is_empty(), |d| {
                    d.child(
                        div()
                            .px(em(14.0))
                            .pt(em(10.0))
                            .flex()
                            .flex_wrap()
                            .gap(em(6.0))
                            .children(app.attachments.iter().enumerate().map(|(i, path)| {
                                div()
                                    .px(em(8.0))
                                    .py(em(3.0))
                                    .rounded_full()
                                    .bg(theme.surface)
                                    .border_1()
                                    .border_color(theme.border)
                                    .flex()
                                    .items_center()
                                    .gap(em(6.0))
                                    .text_size(em(11.0))
                                    .text_color(theme.muted)
                                    .child(icon("file", 11.5, theme.subtle))
                                    .child(SharedString::from(short_path(path)))
                                    .child(
                                        div()
                                            .id(SharedString::from(format!("att-rm-{i}")))
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                                if i < this.attachments.len() {
                                                    this.attachments.remove(i);
                                                    cx.notify();
                                                }
                                            }))
                                            .child(icon("x", 11.0, theme.subtle)),
                                    )
                            })),
                    )
                })
                .child(
                    div()
                        .w_full()
                        .px(em(14.0))
                        .pt(em(11.0))
                        .pb(em(4.0))
                        .child(app.composer.clone()),
                )
                .child(
                    div()
                        .w_full()
                        .border_t_1()
                        .border_color(with_alpha(theme.border, 0.6))
                        .px(em(10.0))
                        .py(em(7.0))
                        .flex()
                        .items_center()
                        .gap(em(3.0))
                        .child(
                            icon_btn(theme, 28.0)
                                .id("composer-attach-btn")
                                .tooltip(simple_tooltip(
                                    *theme,
                                    tr(app.lang, "Dateien oder Bilder anhängen"),
                                    None,
                                ))
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.pick_attachments(cx);
                                }))
                                .child(icon_for_btn("paperclip", 14.5, theme)),
                        )
                        .when(!meta.text_only, |row| {
                            row.child(
                                div()
                                    .relative()
                                    .child(
                                        btn_ghost(theme)
                                            .id("composer-chatmode-btn")
                                            .px(em(8.0))
                                            .py(em(4.0))
                                            .gap(em(5.0))
                                            .bg(if app.chat_mode_popover_open {
                                                theme.hover
                                            } else {
                                                gpui::transparent_black()
                                            })
                                            .on_click(cx.listener(|this, _ev, _win, cx| {
                                                let next = !this.chat_mode_popover_open;
                                                this.clear_composer_popover_flags();
                                                this.chat_mode_popover_open = next;
                                                cx.notify();
                                            }))
                                            .child(icon(chat_ico, 14.0, theme.muted))
                                            .child(
                                                div()
                                                    .text_size(em(12.5))
                                                    .text_color(theme.muted)
                                                    .child(chat_label),
                                            )
                                            .child(chevron_indicator(
                                                app.chat_mode_popover_open,
                                                theme.subtle,
                                            )),
                                    )
                                    .when(app.chat_mode_popover_open, |anchor| {
                                        anchor.child(anchored_above_popover(
                                            "chat-mode-pop",
                                            render_chat_mode_card(app, &meta.chat_kind, cx),
                                        ))
                                    }),
                            )
                        })
                        .child(
                            div()
                                .relative()
                                .child(
                                    btn_ghost(theme)
                                        .id("composer-model-btn")
                                        .px(em(8.0))
                                        .py(em(4.0))
                                        .gap(em(6.0))
                                        .bg(if app.model_picker_open {
                                            theme.hover
                                        } else {
                                            gpui::transparent_black()
                                        })
                                        .on_click(cx.listener(|this, _ev, win, cx| {
                                            this.open_model_picker(win, cx);
                                        }))
                                        .child(provider_dot(&meta.provider, 7.0))
                                        .child(
                                            div()
                                                .max_w(em(192.0))
                                                .text_size(em(12.5))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(theme.text)
                                                .truncate()
                                                .child(SharedString::from(
                                                    meta.model_label.clone(),
                                                )),
                                        )
                                        .child(chevron_indicator(
                                            app.model_picker_open,
                                            theme.subtle,
                                        )),
                                )
                                .when(app.model_picker_open, |anchor| {
                                    anchor.child(anchored_above_popover(
                                        "model-picker-pop",
                                        app.render_model_picker_card(cx),
                                    ))
                                }),
                        )
                        .when(
                            meta.chat_kind == "coding" && !meta.modes.is_empty(),
                            |row| {
                                let tone = if meta.mode_id == "full" {
                                    theme.bad
                                } else {
                                    theme.muted
                                };
                                row.child(
                                    div()
                                        .relative()
                                        .child(
                                            btn_ghost(theme)
                                                .id("composer-mode-btn")
                                                .px(em(8.0))
                                                .py(em(4.0))
                                                .gap(em(5.0))
                                                .bg(if app.mode_popover_open {
                                                    theme.hover
                                                } else {
                                                    gpui::transparent_black()
                                                })
                                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                                    let next = !this.mode_popover_open;
                                                    this.clear_composer_popover_flags();
                                                    this.mode_popover_open = next;
                                                    cx.notify();
                                                }))
                                                .child(icon(mode_ico, 14.0, tone))
                                                .child(
                                                    div()
                                                        .text_size(em(12.0))
                                                        .text_color(tone)
                                                        .child(meta.mode_label),
                                                )
                                                .child(chevron_indicator(
                                                    app.mode_popover_open,
                                                    theme.subtle,
                                                )),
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
                            let tone = if tune_hot { theme.accent } else { theme.muted };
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
                                            .px(em(8.0))
                                            .py(em(4.0))
                                            .gap(em(5.0))
                                            .bg(if app.effort_popover_open {
                                                theme.hover
                                            } else {
                                                gpui::transparent_black()
                                            })
                                            .on_click(cx.listener(|this, _ev, _win, cx| {
                                                let next = !this.effort_popover_open;
                                                this.clear_composer_popover_flags();
                                                this.effort_popover_open = next;
                                                cx.notify();
                                            }))
                                            .child(icon(tune_ico, 14.0, tone))
                                            .child(
                                                div()
                                                    .max_w(em(176.0))
                                                    .text_size(em(12.0))
                                                    .text_color(tone)
                                                    .truncate()
                                                    .child(SharedString::from(tune_label)),
                                            )
                                            .child(chevron_indicator(
                                                app.effort_popover_open,
                                                theme.subtle,
                                            )),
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
                            let active_goal = meta.goal.as_ref().filter(|g| g.status.is_active());
                            let goal_hot = app.goal_mode_armed || active_goal.is_some();
                            let goal_tone = if goal_hot { theme.accent } else { theme.muted };
                            let goal_lbl = if let Some(g) = active_goal {
                                format!("{} · {}", tr(app.lang, "Ziel"), g.format_progress())
                            } else if app.goal_mode_armed {
                                format!("{} ✓", tr(app.lang, "Ziel"))
                            } else {
                                tr(app.lang, "Ziel").to_owned()
                            };
                            row.child(
                                div()
                                    .relative()
                                    .child(
                                        btn_ghost(theme)
                                            .id("composer-goal-btn")
                                            .px(em(8.0))
                                            .py(em(4.0))
                                            .gap(em(5.0))
                                            .bg(if app.goal_popover_open {
                                                theme.hover
                                            } else if goal_hot {
                                                theme.accent_soft
                                            } else {
                                                gpui::transparent_black()
                                            })
                                            .on_click(cx.listener(|this, _ev, _win, cx| {
                                                let next = !this.goal_popover_open;
                                                this.clear_composer_popover_flags();
                                                this.goal_popover_open = next;
                                                cx.notify();
                                            }))
                                            .child(icon("flag", 13.5, goal_tone))
                                            .child(
                                                div()
                                                    .text_size(em(12.0))
                                                    .text_color(goal_tone)
                                                    .child(SharedString::from(goal_lbl)),
                                            )
                                            .child(chevron_indicator(
                                                app.goal_popover_open,
                                                theme.subtle,
                                            )),
                                    )
                                    .when(app.goal_popover_open, |anchor| {
                                        anchor.child(anchored_above_popover(
                                            "goal-popover-pop",
                                            render_goal_card(app, meta, cx),
                                        ))
                                    }),
                            )
                        })
                        .child(div().flex_1())
                        .when(app.composer_char_count >= 120, |row| {
                            let est_tokens = (app.composer_char_count / 4).max(1);
                            row.child(
                                div()
                                    .px(em(6.0))
                                    .text_size(em(10.5))
                                    .text_color(theme.subtle)
                                    .child(SharedString::from(format!("~{est_tokens} tok"))),
                            )
                        })
                        .when(meta.msg_count >= 4, |row| {
                            let sid_compact = meta.session_id.clone();
                            row.child(
                                icon_btn(theme, 28.0)
                                    .id("composer-compact-btn")
                                    .tooltip(simple_tooltip(
                                        *theme,
                                        tr(app.lang, "Kontext kompaktieren"),
                                        None,
                                    ))
                                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                                        this.compact_chat(&sid_compact, cx);
                                    }))
                                    .child(icon_for_btn("fold-vertical", 14.0, theme)),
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
                        .when_some(meta.active_run_id.clone(), |row, run_id| {
                            row.child(
                                div()
                                    .id("composer-stop-btn")
                                    .h(em(32.0))
                                    .w(em(44.0))
                                    .rounded_full()
                                    .bg(theme.bad_soft)
                                    .border_1()
                                    .border_color(with_alpha(theme.bad, 0.35))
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
                                    .child(icon("square", 13.0, theme.bad)),
                            )
                        })
                        .child(
                            div()
                                .id("composer-send-btn")
                                .h(em(32.0))
                                .w(em(44.0))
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
                                    16.0,
                                    theme.accent_fg,
                                ))
                                .with_spring(
                                    "composer-send-wake",
                                    spring_phase(SPRING_SNAPPY, meta.can_send),
                                    |el, phase| {
                                        let alpha = phase.interpolate_clamped(0.38_f32, 1.0_f32);
                                        el.opacity(alpha)
                                    },
                                ),
                        ),
                ),
        )
        .into_any_element()
}

fn render_composer_usage_control(
    app: &QuorumApp,
    meta: &ComposerMeta,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let now = now_ms();
    let provider = meta.provider.as_str();
    let metered = app.store.is_provider_enabled(provider)
        && matches!(provider, "claude" | "antigravity" | "codex" | "kimi");
    let cli = app.store.cli_usage.get(provider);
    let codex = app
        .store
        .usage_report
        .as_ref()
        .and_then(|r| r.codex_limits.as_ref());
    let meters = if metered {
        current_meters(provider, cli, codex, now)
    } else {
        Vec::new()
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

    let max_used = meters
        .iter()
        .filter(|m| !m.expired && m.used.is_finite())
        .map(|m| m.used)
        .fold(None, |acc: Option<f64>, val| {
            Some(acc.map_or(val, |a| a.max(val)))
        });
    let show_used = matches!(provider, "claude" | "kimi");
    let display_pct = max_used.map(|u| {
        if show_used {
            u.clamp(0.0, 100.0)
        } else {
            (100.0 - u).clamp(0.0, 100.0)
        }
    });
    let mini_color = |used: f64| {
        if used >= 85.0 {
            theme.bad
        } else if used >= 60.0 {
            theme.warn
        } else {
            theme.accent
        }
    };
    let pill_label = match display_pct {
        Some(pct) => format!("{}%", pct.round() as u32),
        None => format!("{} tok", fmt_compact_tokens(meta.chat_tokens)),
    };
    let prov_owned = meta.provider.clone();

    div()
        .relative()
        .child(
            btn_ghost(theme)
                .id("composer-usage-btn")
                .px(em(7.5))
                .py(em(4.0))
                .gap(em(5.5))
                .bg(if app.usage_popover_open {
                    theme.hover
                } else {
                    gpui::transparent_black()
                })
                .text_color(theme.subtle)
                .on_click(cx.listener(move |this, _ev, _win, cx| {
                    let next = !this.usage_popover_open;
                    this.clear_composer_popover_flags();
                    this.usage_popover_open = next;
                    if next {
                        this.refresh_limits_if_stale(&prov_owned, cx);
                    }
                    cx.notify();
                }))
                .child(icon("chart-no-axes-column", 13.0, theme.subtle))
                .when_some(display_pct.zip(max_used), |row, (pct, used)| {
                    row.child(div().w(em(28.0)).child(animated_progress_bar(
                        "composer-mini-usage",
                        theme,
                        pct as f32,
                        5.0,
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

            let card = island_float(theme)
                .w(em(272.0))
                .p(em(12.0))
                .rounded(theme.radius)
                .flex()
                .flex_col()
                .gap(em(10.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(em(8.0))
                        .child(
                            div()
                                .text_size(em(12.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text)
                                .child("Nutzung & Limits"),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(em(6.0))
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
                        .text_size(em(12.0))
                        .text_color(theme.muted)
                        .child(SharedString::from(format!(
                            "Chat-Verbrauch: {} Token",
                            fmt_compact_tokens(meta.chat_tokens)
                        ))),
                )
                .children(meters.iter().enumerate().map(|(idx, m)| {
                    let shown = if show_used {
                        m.used
                    } else {
                        (100.0 - m.used).clamp(0.0, 100.0)
                    };
                    let pct_text = if m.expired {
                        "Fenster abgelaufen".to_owned()
                    } else {
                        format!(
                            "{}% {}",
                            shown.round() as u32,
                            if show_used { "verbraucht" } else { "übrig" }
                        )
                    };
                    div()
                        .flex()
                        .flex_col()
                        .gap(em(4.0))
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
                                        .text_color(theme.text)
                                        .truncate()
                                        .child(SharedString::from(m.label.clone())),
                                )
                                .child(
                                    div()
                                        .flex_shrink_0()
                                        .text_color(theme.muted)
                                        .child(SharedString::from(pct_text)),
                                ),
                        )
                        .when(!m.expired, |d| {
                            d.child(animated_progress_bar(
                                SharedString::from(format!("comp-meter-{idx}")),
                                theme,
                                shown as f32,
                                5.5,
                                mini_color(m.used),
                            ))
                        })
                        .when_some(m.reset.clone(), |d, reset| {
                            d.child(
                                div()
                                    .text_size(em(10.0))
                                    .text_color(theme.subtle)
                                    .child(SharedString::from(reset)),
                            )
                        })
                }))
                .when(meters.is_empty(), |col| {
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
                        .map(|u| format!(" (gedrosselt bis {u})"))
                        .unwrap_or_default();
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
                                        "alle 10 s"
                                    } else {
                                        "jede Min."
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
    ];

    island_float(theme)
        .w(em(288.0))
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
                    this.store.update_active_options(|opts| {
                        opts.chat_mode = Some(id.to_owned());
                    });
                    this.chat_mode_popover_open = false;
                    cx.notify();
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

fn render_message(
    app: &QuorumApp,
    session_id: &str,
    msg: &Message,
    live: bool,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;
    let is_user = msg.role == "user";
    let msg_group = SharedString::from(format!("msg-g-{}", msg.id));
    let time_str = if msg.created_at > 0 {
        Some(format_time_hm(msg.created_at))
    } else {
        None
    };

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
        let user_images: Vec<String> = msg
            .blocks
            .iter()
            .filter_map(|b| match b {
                crate::state::models::Block::Image { path, .. } => Some(path.clone()),
                _ => None,
            })
            .collect();
        let sid_copy = session_id.to_owned();
        let mid_copy = msg.id.clone();
        let sid_edit = session_id.to_owned();
        let mid_edit = msg.id.clone();
        let sid_del = session_id.to_owned();
        let mid_del = msg.id.clone();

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
                    .px(em(16.0))
                    .py(em(10.0))
                    .rounded_tl(em(16.0))
                    .rounded_tr(em(16.0))
                    .rounded_bl(em(16.0))
                    .rounded_br(em(6.0))
                    .bg(theme.surface)
                    .border_1()
                    .border_color(with_alpha(theme.border_strong, 0.70))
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
                            user_images.into_iter().map(|path| {
                                if cached_image_exists(&path) {
                                    return gpui::img(std::path::PathBuf::from(path))
                                        .max_w(em(220.0))
                                        .max_h(em(160.0))
                                        .rounded(theme.radius_sm)
                                        .border_1()
                                        .border_color(theme.border)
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
                                .text_size(em(14.0))
                                .line_height(em(22.0))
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

    div()
        .group(msg_group.clone())
        .w_full()
        .flex()
        .flex_col()
        .gap(em(10.0))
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
        .children({
            let last_text_idx = if live {
                msg.blocks
                    .iter()
                    .rposition(|b| matches!(b, crate::state::models::Block::Text { .. }))
            } else {
                None
            };
            let entity_base = cx.entity().downgrade();
            msg.blocks.iter().enumerate().map(move |(bi, block)| {
                let key = format!("{}-{bi}", msg.id);
                let expanded = app.store.expanded_thinking.contains(&key);
                let toggle_key = key.clone();
                let entity = entity_base.clone();
                let block_live = match block {
                    crate::state::models::Block::Text { .. } => live && Some(bi) == last_text_idx,
                    _ => live,
                };
                render_block(
                    theme,
                    lang,
                    block,
                    key,
                    expanded,
                    block_live,
                    move |_win, cx| {
                        let _ = entity.update(cx, |this, cx| {
                            if !this.store.expanded_thinking.remove(&toggle_key) {
                                this.store.expanded_thinking.insert(toggle_key.clone());
                            }
                            cx.notify();
                        });
                    },
                )
            })
        })
        .when_some(msg.error.clone(), |d, err| {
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
        .when_some(msg.usage.as_ref(), |d, usage| {
            d.child(render_usage_footer(theme, usage))
        })
        .into_any_element()
}

fn render_options_panel(
    app: &QuorumApp,
    session_id: &str,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let sid = session_id.to_owned();

    let panel = div()
        .w(em(360.0))
        .h_full()
        .flex_shrink_0()
        .border_l_1()
        .border_color(theme.border)
        .bg(theme.island)
        .flex()
        .flex_col()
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
                        .gap(em(7.0))
                        .child(icon("sliders-horizontal", 14.0, theme.muted))
                        .child(
                            div()
                                .text_size(em(13.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text)
                                .child("CLI-Optionen"),
                        ),
                )
                .child(
                    icon_btn(theme, 26.0)
                        .id("opt-panel-close")
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            this.store.options_open = false;
                            cx.notify();
                        }))
                        .child(icon("x", 13.5, theme.muted)),
                ),
        )
        .child(
            div()
                .id("opt-panel-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p(em(14.0))
                .flex()
                .flex_col()
                .gap(em(14.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(em(5.0))
                        .child(
                            div()
                                .text_size(em(11.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.muted)
                                .child("System-Prompt (dieser Chat)"),
                        )
                        .child(app.system_prompt_input.clone())
                        .child({
                            let has_global = app
                                .store
                                .data
                                .settings
                                .system_prompt
                                .as_deref()
                                .is_some_and(|s| !s.trim().is_empty());
                            let active_prov = app
                                .store
                                .active_session()
                                .map(|s| s.provider.clone())
                                .unwrap_or_else(|| {
                                    app.store.data.settings.default_provider.clone()
                                });
                            let has_prov = app
                                .store
                                .data
                                .settings
                                .provider_defaults
                                .get(&active_prov)
                                .and_then(|o| o.system_prompt.as_deref())
                                .is_some_and(|s| !s.trim().is_empty());
                            let prov_name = provider_meta(&active_prov).name;
                            let prov_for_click = active_prov.clone();
                            div()
                                .mt(em(2.0))
                                .p(em(8.0))
                                .rounded(theme.radius_sm)
                                .bg(theme.surface)
                                .border_1()
                                .border_color(theme.border)
                                .flex()
                                .flex_col()
                                .gap(em(5.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap(em(6.0))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(em(5.0))
                                                .text_size(em(11.0))
                                                .text_color(if has_global {
                                                    theme.accent
                                                } else {
                                                    theme.subtle
                                                })
                                                .child(icon(
                                                    "globe",
                                                    11.5,
                                                    if has_global {
                                                        theme.accent
                                                    } else {
                                                        theme.subtle
                                                    },
                                                ))
                                                .child(if has_global {
                                                    "Globaler System-Prompt aktiv"
                                                } else {
                                                    "Kein globaler System-Prompt"
                                                }),
                                        )
                                        .child(
                                            btn_ghost(theme)
                                                .id("opt-edit-global-sp")
                                                .px(em(6.0))
                                                .py(em(2.0))
                                                .text_size(em(11.0))
                                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                                    this.open_settings(SettingsTab::Chat, cx);
                                                }))
                                                .child(tr(app.lang, "Anpassen")),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap(em(6.0))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(em(5.0))
                                                .text_size(em(11.0))
                                                .text_color(if has_prov {
                                                    theme.accent
                                                } else {
                                                    theme.subtle
                                                })
                                                .child(icon(
                                                    "sliders-horizontal",
                                                    11.5,
                                                    if has_prov {
                                                        theme.accent
                                                    } else {
                                                        theme.subtle
                                                    },
                                                ))
                                                .child(SharedString::from(if has_prov {
                                                    format!("{prov_name}-Prompt aktiv")
                                                } else {
                                                    format!("Kein {prov_name}-Prompt")
                                                })),
                                        )
                                        .child(
                                            btn_ghost(theme)
                                                .id("opt-edit-prov-sp")
                                                .px(em(6.0))
                                                .py(em(2.0))
                                                .text_size(em(11.0))
                                                .on_click(cx.listener(
                                                    move |this, _ev, _win, cx| {
                                                        this.open_provider_settings(
                                                            &prov_for_click,
                                                            cx,
                                                        );
                                                    },
                                                ))
                                                .child(tr(app.lang, "Anpassen")),
                                        ),
                                )
                        }),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(em(5.0))
                        .child(
                            div()
                                .text_size(em(11.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.muted)
                                .child("Zusätzliche CLI-Argumente"),
                        )
                        .child(app.extra_args_input.clone()),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(em(8.0))
                        .child(
                            btn_primary(theme)
                                .id("opt-save-btn")
                                .flex_1()
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    let sp = this.system_prompt_input.read(cx).text().to_owned();
                                    let ea = this.extra_args_input.read(cx).text().to_owned();
                                    if let Some(s) =
                                        this.store.data.sessions.iter_mut().find(|s| s.id == sid)
                                    {
                                        s.options.system_prompt =
                                            if sp.trim().is_empty() { None } else { Some(sp) };
                                        s.options.extra_args =
                                            if ea.trim().is_empty() { None } else { Some(ea) };
                                        this.store.mark_session_dirty(&sid);
                                    }
                                    this.set_toast("CLI-Optionen gespeichert.", cx);
                                }))
                                .child("Übernehmen"),
                        )
                        .child(
                            btn(theme)
                                .id("opt-pick-cwd")
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.pick_cwd_for_active_chat(cx);
                                }))
                                .child(icon("folder", 13.0, theme.muted))
                                .child("Ordner"),
                        ),
                ),
        );
    panel_slide_in("cli-options-slide", panel).into_any_element()
}

pub fn render_import_modal(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    if !app.store.import_modal_open {
        return div().into_any_element();
    }
    let theme = &app.theme;
    let lang = app.lang;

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
                    .w(em(640.0))
                    .max_w(relative(0.92))
                    .h(em(480.0))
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
                                            .on_click(cx.listener(|this, _ev, _win, cx| {
                                                this.open_import_modal(cx);
                                            }))
                                            .child(icon("refresh-cw", 12.5, theme.muted))
                                            .child("Aktualisieren"),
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
                            .id("import-list-scroll")
                            .flex_1()
                            .min_h_0()
                            .p(em(12.0))
                            .overflow_y_scroll()
                            .flex()
                            .flex_col()
                            .gap(em(6.0))
                            .when(app.import_loading, |d| {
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
                                        .child(tr(lang, "Suche CLI-Sitzungen …")),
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
                                !app.import_loading
                                    && app.import_error.is_none()
                                    && app.store.import_entries.is_empty(),
                                |d| {
                                    d.child(
                                        div()
                                            .p(em(20.0))
                                            .text_size(em(12.5))
                                            .text_color(theme.subtle)
                                            .child(
                                                "Keine importierbaren externen CLI-Sitzungen gefunden.",
                                            ),
                                    )
                                },
                            )
                            .children(app.store.import_entries.iter().map(|entry| {
                                let entry_owned = entry.clone();
                                div()
                                    .w_full()
                                    .px(em(12.0))
                                    .py(em(9.0))
                                    .rounded(theme.radius_sm)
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
                                            .gap(em(10.0))
                                            .min_w_0()
                                            .flex_1()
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
                                    .child(
                                        btn_primary(theme)
                                            .id(SharedString::from(format!(
                                                "imp-btn-{}-{}",
                                                entry.provider, entry.session_id
                                            )))
                                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                                this.import_single_entry(&entry_owned, cx);
                                            }))
                                            .child("Importieren"),
                                    )
                            })),
                    ),
            )),
    )
    .into_any_element()
}

fn render_live_agent_island(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> Option<AnyElement> {
    let summary = app.store.active_session_agents();
    let has_active_or_live_swarm =
        summary.active_count > 0 || (summary.swarm.is_some() && summary.waiting_count > 0);
    if !has_active_or_live_swarm {
        return None;
    }

    let theme = &app.theme;
    let is_swarm = summary.swarm.is_some();
    let heading = summary
        .swarm
        .as_ref()
        .and_then(|s| s.title.clone())
        .unwrap_or_else(|| {
            if is_swarm {
                "Antigravity Swarm".to_owned()
            } else {
                "Aktive Agenten".to_owned()
            }
        });

    let mut chips: Vec<(String, String, bool, bool, Option<String>)> = Vec::new();
    if let Some(ref swarm) = summary.swarm {
        for w in &swarm.workers {
            if w.status.is_active() || w.status == quorum_core::agents::AgentStatus::Waiting {
                let roster = w.roster_name.clone().unwrap_or_else(|| w.title.clone());
                chips.push((
                    format!("@{roster}"),
                    w.status.label_de().to_owned(),
                    w.status.is_active(),
                    true,
                    Some(roster),
                ));
            }
        }
    }
    for a in &summary.agents {
        if a.status.is_active() || a.status == quorum_core::agents::AgentStatus::Waiting {
            chips.push((
                a.title.clone(),
                a.status.label_de().to_owned(),
                a.status.is_active(),
                false,
                a.roster_name.clone(),
            ));
        }
    }

    let total_chips = chips.len();
    let overflow = total_chips.saturating_sub(5);

    Some(
        div()
            .w_full()
            .px(em(11.0))
            .py(em(7.0))
            .rounded(theme.radius)
            .bg(with_alpha(theme.surface, 0.92))
            .border_1()
            .border_color(if summary.active_count > 0 {
                with_alpha(theme.accent, 0.38)
            } else {
                theme.border_strong
            })
            .flex()
            .items_center()
            .justify_between()
            .gap(em(8.0))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .gap(em(6.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(em(5.0))
                            .when(summary.active_count > 0, |r| {
                                r.child(pulsing_dot("live-agent-island-dot", theme.accent, em(6.5)))
                            })
                            .child(icon(
                                if is_swarm { "network" } else { "bot" },
                                13.0,
                                theme.accent,
                            ))
                            .child(
                                div()
                                    .text_size(em(11.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.text)
                                    .child(SharedString::from(heading)),
                            ),
                    )
                    .children(chips.into_iter().take(5).enumerate().map(
                        |(idx, (label, status_lbl, active_now, _is_sw, handle))| {
                            let tone = if active_now { theme.accent } else { theme.warn };
                            let bg = if active_now {
                                theme.accent_soft
                            } else {
                                theme.warn_soft
                            };
                            let mention = handle.clone();
                            div()
                                .id(SharedString::from(format!("live-agent-chip-{idx}")))
                                .px(em(7.0))
                                .py(em(2.5))
                                .rounded_full()
                                .bg(bg)
                                .border_1()
                                .border_color(with_alpha(tone, 0.3))
                                .flex()
                                .items_center()
                                .gap(em(4.0))
                                .text_size(em(10.5))
                                .text_color(tone)
                                .when(mention.is_some(), |el| {
                                    let h = mention.clone().unwrap_or_default();
                                    el.cursor_pointer()
                                        .tooltip(simple_tooltip(
                                            *theme,
                                            format!("@{h} im Chat ansprechen"),
                                            None,
                                        ))
                                        .hover(|s| s.bg(theme.hover))
                                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                                            this.mention_agent_in_composer(&h, cx);
                                        }))
                                })
                                .child(SharedString::from(label))
                                .child(
                                    div()
                                        .text_size(em(9.5))
                                        .text_color(with_alpha(tone, 0.8))
                                        .child(SharedString::from(format!("· {status_lbl}"))),
                                )
                        },
                    ))
                    .when(overflow > 0, |row| {
                        row.child(
                            div()
                                .text_size(em(10.5))
                                .text_color(theme.subtle)
                                .child(SharedString::from(format!("+{overflow} weitere"))),
                        )
                    }),
            )
            .child(
                btn_ghost(theme)
                    .id("live-agent-open-dock")
                    .px(em(7.0))
                    .py(em(3.0))
                    .on_click(cx.listener(|this, _ev, _win, cx| {
                        this.toggle_dock(DockPanel::Agents, cx);
                    }))
                    .child(icon("bot", 12.0, theme.accent))
                    .child("Agenten"),
            )
            .into_any_element(),
    )
}

fn render_goal_banner(
    app: &QuorumApp,
    session_id: &str,
    goal: &GoalState,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;
    let verifying = app.goal_verifying_chat_id.as_deref() == Some(session_id);
    let accent_color = match goal.status {
        GoalStatus::Active => theme.accent,
        GoalStatus::Achieved => theme.ok,
        GoalStatus::Failed => theme.bad,
        GoalStatus::Stopped | GoalStatus::Blocked | GoalStatus::MaxReached => theme.warn,
    };
    let status_badge = if verifying {
        "Prüfe Verify …".to_owned()
    } else if goal.status.is_active() {
        format!("{} · {}", tr(lang, "Ziel"), goal.format_progress())
    } else {
        format!(
            "{} · {} ({})",
            tr(lang, "Ziel"),
            goal.status.label_de(),
            goal.format_progress()
        )
    };
    let sid_stop = session_id.to_owned();
    let sid_resume = session_id.to_owned();
    let sid_clear = session_id.to_owned();

    let status_icon: AnyElement = if verifying {
        spinning_icon("goal-verify-spin", "loader-circle", 13.0, theme.accent).into_any_element()
    } else if goal.status.is_active() {
        pulsing_dot("goal-active-dot", theme.accent, em(7.5)).into_any_element()
    } else if goal.status == GoalStatus::Achieved {
        icon("circle-check", 14.0, theme.ok).into_any_element()
    } else {
        icon("flag", 13.0, accent_color).into_any_element()
    };

    island_float(theme)
        .w_full()
        .px(em(12.0))
        .py(em(7.5))
        .rounded(theme.radius)
        .border_color(with_alpha(accent_color, 0.42))
        .flex()
        .items_center()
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
                        .min_w_0()
                        .child(status_icon)
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_size(em(11.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(accent_color)
                                .child(SharedString::from(status_badge)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(em(12.0))
                                .text_color(theme.text)
                                .truncate()
                                .child(SharedString::from(goal.objective.clone())),
                        )
                        .when_some(goal.verify_cmd.clone(), |row, cmd| {
                            row.child(
                                div()
                                    .flex_shrink_0()
                                    .max_w(em(180.0))
                                    .px(em(6.0))
                                    .py(em(1.5))
                                    .rounded(theme.radius_sm)
                                    .bg(theme.surface)
                                    .border_1()
                                    .border_color(theme.border)
                                    .font_family("JetBrains Mono")
                                    .text_size(em(10.0))
                                    .text_color(theme.subtle)
                                    .truncate()
                                    .child(SharedString::from(format!("✓ {cmd}"))),
                            )
                        }),
                )
                .when_some(goal.last_note.clone(), |col, note| {
                    col.child(
                        div()
                            .text_size(em(11.0))
                            .text_color(theme.subtle)
                            .truncate()
                            .child(SharedString::from(note)),
                    )
                }),
        )
        .child(
            div()
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap(em(5.0))
                .when(goal.status.is_active(), |row| {
                    row.child(
                        btn_ghost(theme)
                            .id("goal-banner-stop")
                            .px(em(8.0))
                            .py(em(3.5))
                            .gap(em(4.0))
                            .bg(theme.bad_soft)
                            .text_color(theme.bad)
                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                this.stop_goal_in_session(&sid_stop, cx);
                            }))
                            .child(icon("square", 11.0, theme.bad))
                            .child(div().text_size(em(11.5)).child(tr(lang, "Stoppen"))),
                    )
                })
                .when(
                    !goal.status.is_active() && goal.status != GoalStatus::Achieved,
                    |row| {
                        row.child(
                            btn_ghost(theme)
                                .id("goal-banner-resume")
                                .px(em(8.0))
                                .py(em(3.5))
                                .gap(em(4.0))
                                .bg(theme.accent_soft)
                                .text_color(theme.accent)
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    this.resume_goal_in_session(&sid_resume, cx);
                                }))
                                .child(icon("play", 11.0, theme.accent))
                                .child(div().text_size(em(11.5)).child(tr(lang, "Fortsetzen"))),
                        )
                    },
                )
                .when(!goal.status.is_active(), |row| {
                    row.child(
                        icon_btn(theme, 24.0)
                            .id("goal-banner-clear")
                            .tooltip(simple_tooltip(*theme, tr(lang, "Ausblenden"), None))
                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                this.clear_goal_in_session(&sid_clear, cx);
                            }))
                            .child(icon_for_btn("x", 12.5, theme)),
                    )
                }),
        )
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
