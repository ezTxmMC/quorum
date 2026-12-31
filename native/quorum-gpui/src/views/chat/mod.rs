mod composer;
mod message;
mod modals;
mod options;

pub(crate) use message::split_message_notices_and_error;
pub use modals::{render_import_modal, render_lightbox_modal};

use crate::app::QuorumApp;
use crate::i18n::tr;
use crate::state::catalog::{
    all_models_for_provider, canonical_model, current_mode_id, default_visible_model,
    image_engine_label, mode_label, model_display_label, model_efforts, modes_for_provider,
    provider_meta,
};
use crate::state::context::effective_chat_mode;
use crate::state::models::{ChatLimit, SpeedTier};
use crate::state::store::{DockPanel, short_path};
use crate::state::usage::session_chat_tokens;
use crate::theme::{em, with_alpha};
use crate::ui::icons::icon;
use crate::ui::motion::{
    banner_enter, chat_switch_enter, handle_smooth_scroll_event, pop_in, pulsing_dot,
    smooth_scroll_container, smooth_scroll_to_y, spinning_icon,
};
use crate::ui::primitives::{
    btn, btn_ghost, btn_primary, icon_btn, icon_btn_danger, icon_for_btn, icon_for_danger_btn,
    island_float, simple_tooltip,
};
use composer::render_composer_block;
use gpui::{
    AnyElement, Context, ExternalPaths, FontWeight, ScrollEvent, SharedString, div, prelude::*,
};
use message::render_message;
use options::render_options_panel;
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
    let total = session_chat_tokens(session);
    CHAT_TOKEN_CACHE.with(|cell| {
        let mut map = cell.borrow_mut();
        if map.len() >= 256 {
            map.clear();
        }
        map.insert(session.id.clone(), (key_meta.0, key_meta.1, total));
    });
    total
}

pub(super) struct ComposerMeta {
    pub(super) session_id: String,
    pub(super) provider: String,
    pub(super) model_id: Option<String>,
    pub(super) model_label: String,
    pub(super) image_engine: Option<String>,
    pub(super) mode_id: &'static str,
    pub(super) mode_label: &'static str,
    pub(super) modes: &'static [crate::state::catalog::ModeChoice],
    pub(super) efforts: Vec<String>,
    pub(super) current_effort: Option<String>,
    pub(super) speed_tiers: Vec<SpeedTier>,
    pub(super) current_speed: Option<String>,
    pub(super) chat_kind: String,
    pub(super) ultracode: bool,
    pub(super) supports_direct: bool,
    pub(super) supports_ultracode: bool,
    pub(super) cwd_short: String,
    pub(super) msg_count: usize,
    pub(super) chat_tokens: u64,
    pub(super) running: bool,
    pub(super) active_run_id: Option<String>,
    pub(super) can_send: bool,
    pub(super) goal: Option<GoalState>,
    pub(super) limit: Option<ChatLimit>,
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
    let chat_kind = effective_chat_mode(&session.options).to_owned();
    let model_label = if chat_kind == "image" {
        session
            .options
            .image_gen
            .as_deref()
            .filter(|e| !e.trim().is_empty())
            .map_or_else(
                || tr(lang, "Bildmodell wählen").to_owned(),
                |e| image_engine_label(e).to_owned(),
            )
    } else {
        current_model_info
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
            .unwrap_or_else(|| meta.name.to_owned())
    };
    let efforts = model_efforts(&provider, current_model_info);
    let current_effort = session.options.effort.clone();
    let speed_tiers = current_model_info.map_or_default(|m| m.speed_tiers.clone());
    let current_speed = session.options.speed.clone();
    let modes = modes_for_provider(&provider);
    let mode_id = current_mode_id(&provider, &session.options);
    let active_mode_label = mode_label(&provider, mode_id);
    let text_only = matches!(provider.as_str(), "ollama" | "local" | "api");
    let can_send = app.composer_has_text || !app.attachments.is_empty();

    let chat_tokens = cached_session_tokens(session, app.store.usage_tokens_rev);

    let composer_meta = ComposerMeta {
        session_id: session_id.clone(),
        provider: provider.clone(),
        model_id: current_model_id,
        model_label,
        image_engine: session.options.image_gen.clone(),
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
        cwd_short: short_path(&session.cwd),
        msg_count: session.message_count(),
        chat_tokens,
        running,
        active_run_id,
        can_send,
        goal: session.goal.clone(),
        limit: session.limit.clone(),
    };

    if session.messages_deferred {
        return div()
            .relative()
            .size_full()
            .flex()
            .min_h_0()
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _win, cx| {
                this.attach_external_paths(paths.paths(), cx);
            }))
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
            "text" => tr(lang, "Fragen, schreiben und besprechen"),
            "image" => tr(lang, "Bilder erzeugen und bearbeiten"),
            "model" => tr(lang, "3D-Modelle erstellen und anpassen"),
            _ => tr(lang, "Mit Dateien und Werkzeugen am Projekt arbeiten"),
        };
        return div()
            .relative()
            .size_full()
            .flex()
            .min_h_0()
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _win, cx| {
                this.attach_external_paths(paths.paths(), cx);
            }))
            .child(chat_switch_enter(
                SharedString::from(format!("chat-empty-in-{session_id}")),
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
                    .when(chat_kind == "coding" && !text_only, |d| {
                        let cwd_label = if composer_meta.cwd_short.is_empty() {
                            tr(lang, "Ordner wählen").to_owned()
                        } else {
                            composer_meta.cwd_short.clone()
                        };
                        let cwd_tip = if session.cwd.is_empty() {
                            tr(lang, "Arbeitsordner wählen").to_owned()
                        } else {
                            session.cwd.clone()
                        };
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
                                .tooltip(simple_tooltip(*theme, cwd_tip, None))
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.pick_cwd_for_active_chat(cx);
                                }))
                                .child(icon("folder", 14.0, theme.subtle))
                                .child(SharedString::from(cwd_label)),
                        )
                    }),
            ))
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
    let active_live_msg_id = app
        .store
        .runs
        .values()
        .find(|r| r.session_id == session_id)
        .map(|r| r.message_id.clone());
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
                .child({
                    let weak_app = cx.entity().downgrade();
                    smooth_scroll_container(
                        div().id("chat-messages-scroll"),
                        "chat-messages-scroll",
                        &app.chat_scroll,
                    )
                    .on_scrollbar_change(move |handle, _win, cx| {
                        let max_off: f32 = handle.max_offset().y.into();
                        let cur_off: f32 = handle.offset().y.into();
                        let next_follow = max_off <= 4.0 || (max_off + cur_off) <= 64.0;
                        let next_scrolled_up = !next_follow && max_off > 80.0;
                        let _ = weak_app.update(cx, |this, cx| {
                            if !next_follow {
                                this.pending_chat_scroll_bottom = 0;
                            }
                            if this.chat_follow_bottom != next_follow
                                || this.chat_scrolled_up != next_scrolled_up
                            {
                                this.chat_follow_bottom = next_follow;
                                this.chat_scrolled_up = next_scrolled_up;
                                cx.notify();
                            }
                        });
                    })
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .on_scroll(cx.listener(|this, ev: &ScrollEvent, win, cx| {
                        let outcome = handle_smooth_scroll_event(
                            "chat-messages-scroll",
                            &this.chat_scroll,
                            ev,
                            win,
                            cx,
                        );
                        let next_follow = if outcome.dy > 0.5 && outcome.max_y > 20.0 {
                            false
                        } else {
                            outcome.max_y <= 4.0 || (outcome.max_y + outcome.target_y) <= 64.0
                        };
                        if !next_follow {
                            this.pending_chat_scroll_bottom = 0;
                        }
                        let next_scrolled_up = !next_follow && outcome.max_y > 80.0;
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
                    .child(chat_switch_enter(
                        SharedString::from(format!("chat-body-in-{session_id}")),
                        div()
                            .w_full()
                            .when_some(theme.chat_width.max_width_em(), |d, mw| d.max_w(em(mw)))
                            .flex()
                            .flex_col()
                            .gap(em(theme.density.msg_gap_em()))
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
                                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                                let entry = this
                                                    .chat_visible_limit
                                                    .entry(sid_load_more.clone())
                                                    .or_insert(DEFAULT_VISIBLE_MESSAGES);
                                                *entry = entry.saturating_add(50);
                                                cx.notify();
                                            }))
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
                                    let is_live =
                                        active_live_msg_id.as_deref() == Some(msg.id.as_str());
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
                    ))
                })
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
                                    .on_click(cx.listener(|this, _ev, win, cx| {
                                        let max_off: f32 = this.chat_scroll.max_offset().y.into();
                                        this.chat_follow_bottom = true;
                                        this.chat_scrolled_up = false;
                                        this.pending_chat_scroll_bottom = 0;
                                        smooth_scroll_to_y(
                                            "chat-messages-scroll",
                                            &this.chat_scroll,
                                            -max_off,
                                            win,
                                        );
                                        cx.notify();
                                    }))
                                    .child(icon("arrow-down", 12.5, theme.accent))
                                    .child(tr(app.lang, "Zum Ende scrollen")),
                            )),
                    )
                })
                .when(!queued.is_empty(), |d| {
                    d.child(banner_enter(
                        "chat-queued-bar-in",
                        div()
                            .w_full()
                            .px(em(16.0))
                            .pb(em(6.0))
                            .flex()
                            .justify_center()
                            .child(
                                div()
                                    .w_full()
                                    .when_some(theme.chat_width.max_width_em(), |d, mw| {
                                        d.max_w(em(mw))
                                    })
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
                                        let sid_now = session_id.clone();
                                        let qid = item.id.clone();
                                        let qid_ed = item.id.clone();
                                        let qid_now = item.id.clone();
                                        let att_cnt = item.images.len()
                                            + item.attachments.len()
                                            + item.files.len();
                                        let display_text = if att_cnt > 0 {
                                            format!("{} (+{att_cnt})", item.text)
                                        } else {
                                            item.text
                                        };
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
                                                    .child(SharedString::from(display_text)),
                                            )
                                            .child(
                                                icon_btn(theme, 22.0)
                                                    .id(SharedString::from(format!(
                                                        "q-now-{qid_now}"
                                                    )))
                                                    .tooltip(simple_tooltip(
                                                        *theme,
                                                        tr(app.lang, "Jetzt senden"),
                                                        None,
                                                    ))
                                                    .on_click(cx.listener(
                                                        move |this, _ev, _win, cx| {
                                                            this.send_queued_now(
                                                                &sid_now, &qid_now, cx,
                                                            );
                                                        },
                                                    ))
                                                    .child(icon_for_btn("send", 11.5, theme)),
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
                    ))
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

pub(super) fn render_live_agent_island(
    app: &QuorumApp,
    cx: &mut Context<QuorumApp>,
) -> Option<AnyElement> {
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

pub(super) fn render_goal_banner(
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
