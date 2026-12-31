use super::composer::{render_remote_composer_block, render_remote_options_panel};
use super::message::{parse_remote_message, render_remote_message};
use crate::app::QuorumApp;
use crate::i18n::tr;
use crate::state::catalog::{mode_label, modes_for_provider, provider_meta};
use crate::state::context::estimate_tokens;
use crate::state::models::{Message, SpeedTier};
use crate::state::store::short_path;
use crate::theme::{em, with_alpha};
use crate::ui::icons::icon;
use crate::ui::motion::{
    banner_enter, chat_switch_enter, handle_smooth_scroll_event, pop_in, smooth_scroll_container,
    smooth_scroll_to_y,
};
use crate::ui::primitives::{
    btn, btn_primary, icon_btn, icon_btn_danger, icon_for_btn, icon_for_danger_btn, simple_tooltip,
};
use gpui::{AnyElement, Context, FontWeight, ScrollEvent, SharedString, div, prelude::*};
use quorum_core::goal::{GoalState, GoalStatus};
use serde_json::Value;

const DEFAULT_VISIBLE_MESSAGES: usize = 30;

#[derive(Clone, Debug)]
pub struct RemoteTopbarInfo {
    pub session_id: String,
    pub title: String,
    pub folder: String,
    pub full_cwd: String,
    pub has_messages: bool,
    pub text_only: bool,
    pub agents_pill: Option<(&'static str, String, bool)>,
}

pub(super) struct RemoteModeEntry {
    pub(super) id: String,
    pub(super) label: String,
    pub(super) hint: String,
}

pub(super) struct RemoteModelEntry {
    pub(super) id: String,
    pub(super) label: String,
    pub(super) group: Option<String>,
    pub(super) efforts: Vec<String>,
    pub(super) speed_tiers: Vec<SpeedTier>,
    pub(super) image: bool,
    pub(super) image_engine: Option<String>,
}

pub(super) struct RemoteProviderEntry {
    pub(super) id: String,
    pub(super) name: String,
    pub(super) vendor: String,
    pub(super) installed: bool,
    pub(super) text_only: bool,
    pub(super) supports_direct: bool,
    pub(super) supports_ultracode: bool,
    pub(super) modes: Vec<RemoteModeEntry>,
    pub(super) models: Vec<RemoteModelEntry>,
}

pub(super) struct RemoteLimitEntry {
    pub(super) provider: String,
    pub(super) label: String,
    pub(super) percent: f64,
    pub(super) kind: String,
    pub(super) reset: Option<String>,
}

impl RemoteLimitEntry {
    pub(super) fn used_percent(&self) -> f64 {
        if self.kind == "remaining" {
            return (100.0 - self.percent).clamp(0.0, 100.0);
        }
        self.percent.clamp(0.0, 100.0)
    }
}

pub(super) struct RemoteAgentItem {
    pub(super) name: String,
    pub(super) status: String,
    pub(super) active: bool,
    pub(super) waiting: bool,
}

pub(super) struct RemoteAgentsInfo {
    pub(super) active_count: usize,
    pub(super) waiting_count: usize,
    pub(super) is_swarm: bool,
    pub(super) swarm_title: Option<String>,
    pub(super) items: Vec<RemoteAgentItem>,
}

pub(super) struct RemoteComposerMeta {
    pub(super) session_id: String,
    pub(super) provider: String,
    pub(super) model_id: Option<String>,
    pub(super) model_label: String,
    pub(super) image_engine: Option<String>,
    pub(super) mode_id: String,
    pub(super) mode_label: String,
    pub(super) modes: Vec<RemoteModeEntry>,
    pub(super) efforts: Vec<String>,
    pub(super) current_effort: Option<String>,
    pub(super) speed_tiers: Vec<SpeedTier>,
    pub(super) current_speed: Option<String>,
    pub(super) chat_kind: String,
    pub(super) ultracode: bool,
    pub(super) supports_direct: bool,
    pub(super) supports_ultracode: bool,
    pub(super) full_cwd: String,
    pub(super) msg_count: usize,
    pub(super) chat_tokens: u64,
    pub(super) running: bool,
    pub(super) compacting: bool,
    pub(super) can_send: bool,
    pub(super) goal: Option<GoalState>,
    pub(super) banner: Option<(String, String)>,
    pub(super) agents: Option<RemoteAgentsInfo>,
    pub(super) providers: Vec<RemoteProviderEntry>,
    pub(super) limits: Vec<RemoteLimitEntry>,
    pub(super) projects: Vec<String>,
}

pub fn active_remote_session_header(app: &QuorumApp) -> Option<RemoteTopbarInfo> {
    let state = app.remote_ui.client_state.as_ref()?;
    let sessions = state["sessions"].as_array()?;
    let selected_id = app.remote_ui.client_session_id.as_deref().or_else(|| {
        state["selectedSessionId"]
            .as_str()
            .or_else(|| sessions.first()?.get("id")?.as_str())
    })?;
    let sess = sessions
        .iter()
        .find(|s| s["id"].as_str() == Some(selected_id))?;

    let title = sess["title"].as_str().unwrap_or("Chat").to_owned();
    let full_cwd = sess["cwd"].as_str().unwrap_or_default().trim().to_owned();
    let folder = short_path(&full_cwd);
    let prov = sess["provider"].as_str().unwrap_or("claude");
    let text_only = matches!(prov, "ollama" | "local" | "api");
    let detail_count = selected_detail_from_state(state, selected_id)
        .and_then(|d| d["messages"].as_array())
        .map_or(0, Vec::len);
    let has_messages = detail_count > 0 || sess["messageCount"].as_u64().unwrap_or(0) > 0;
    let agents_pill = parse_remote_agents(sess.get("agentsSummary")).and_then(|info| {
        if info.active_count > 0 {
            let lbl = if info.is_swarm {
                format!("Swarm · {}", info.active_count)
            } else if info.active_count == 1 {
                "1 Agent".to_owned()
            } else {
                format!("{} Agenten", info.active_count)
            };
            return Some((if info.is_swarm { "network" } else { "bot" }, lbl, true));
        }
        if info.is_swarm && !info.items.is_empty() {
            return Some(("network", format!("Swarm · {}", info.items.len()), false));
        }
        None
    });

    Some(RemoteTopbarInfo {
        session_id: selected_id.to_owned(),
        title,
        folder,
        full_cwd,
        has_messages,
        text_only,
        agents_pill,
    })
}

pub(super) fn render_connected_remote_chats(
    app: &QuorumApp,
    _host_name: &str,
    _via: &str,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;
    let state = app.remote_ui.client_state.as_ref();
    let sessions = state
        .and_then(|s| s["sessions"].as_array())
        .cloned()
        .unwrap_or_default();
    let selected_id = app.remote_ui.client_session_id.clone().or_else(|| {
        state
            .and_then(|s| s["selectedSessionId"].as_str())
            .or_else(|| sessions.first().and_then(|s| s["id"].as_str()))
            .map(ToOwned::to_owned)
    });
    let selected_session = selected_id.as_deref().and_then(|sid| {
        sessions
            .iter()
            .find(|s| s["id"].as_str() == Some(sid))
            .cloned()
    });

    let Some(sess) = selected_session else {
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
                    .child(tr(lang, "Mit Dateien und Werkzeugen am Projekt arbeiten")),
            )
            .child(
                btn_primary(theme)
                    .id("rc-empty-new-chat")
                    .gap(em(7.0))
                    .on_click(cx.listener(|this, _ev, _win, _cx| {
                        this.send_remote_new_session();
                    }))
                    .child(icon("plus", 15.0, theme.accent_fg))
                    .child(tr(lang, "Neuer Chat")),
            )
            .into_any_element();
    };

    let sid = sess["id"].as_str().unwrap_or_default().to_owned();
    let selected_detail = state.and_then(|st| selected_detail_from_state(st, &sid));
    let raw_messages = selected_detail
        .and_then(|d| d["messages"].as_array())
        .cloned()
        .unwrap_or_default();
    let messages: Vec<Message> = raw_messages
        .iter()
        .enumerate()
        .map(|(idx, raw)| parse_remote_message(raw, idx))
        .collect();
    let detail_queued = selected_detail
        .and_then(|d| d["queued"].as_array())
        .cloned()
        .unwrap_or_default();
    let meta = build_remote_composer_meta(app, state, &sess, selected_detail, &messages);
    let text_only = meta
        .providers
        .iter()
        .find(|p| p.id == meta.provider)
        .map_or_else(
            || matches!(meta.provider.as_str(), "ollama" | "local" | "api"),
            |p| p.text_only,
        );

    if messages.is_empty() {
        let headline = match meta.chat_kind.as_str() {
            "text" => tr(lang, "Fragen, schreiben und besprechen"),
            "image" => tr(lang, "Bilder erzeugen und bearbeiten"),
            "model" => tr(lang, "3D-Modelle erstellen und anpassen"),
            _ => tr(lang, "Mit Dateien und Werkzeugen am Projekt arbeiten"),
        };
        let cwd_short = short_path(&meta.full_cwd);
        return div()
            .relative()
            .size_full()
            .flex()
            .min_h_0()
            .child(chat_switch_enter(
                SharedString::from(format!("rc-chat-empty-in-{sid}")),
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
                    .child(render_remote_composer_block(app, &meta, true, cx))
                    .when(meta.chat_kind == "coding" && !text_only, |d| {
                        let cwd_label = if cwd_short.is_empty() {
                            tr(lang, "Ordner wählen").to_owned()
                        } else {
                            cwd_short.clone()
                        };
                        let cwd_tip = if meta.full_cwd.is_empty() {
                            tr(lang, "Arbeitsordner wählen").to_owned()
                        } else {
                            meta.full_cwd.clone()
                        };
                        d.child(
                            div()
                                .id("rc-empty-chat-cwd-pill")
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
                                .on_click(cx.listener(|this, _ev, win, cx| {
                                    this.open_remote_cwd_editor(win, cx);
                                }))
                                .child(icon("folder", 14.0, theme.subtle))
                                .child(SharedString::from(cwd_label)),
                        )
                    }),
            ))
            .when(app.remote_ui.options_open, |d| {
                d.child(render_remote_options_panel(app, &meta, cx))
            })
            .into_any_element();
    }

    let total_msgs = messages.len();
    let visible_limit = app
        .remote_ui
        .visible_limit
        .get(&sid)
        .copied()
        .unwrap_or(DEFAULT_VISIBLE_MESSAGES);
    let start_idx = total_msgs.saturating_sub(visible_limit);
    let hidden_msgs = start_idx;
    let sid_load_more = sid.clone();
    let last_assistant_idx = if meta.running {
        messages.iter().rposition(|m| m.role == "assistant")
    } else {
        None
    };

    let max_y: f32 = app.remote_ui.messages_scroll.max_offset().y.into();
    let cur_y: f32 = app.remote_ui.messages_scroll.offset().y.into();
    let show_jump_bottom = !app.remote_ui.follow_bottom && max_y > 80.0 && (max_y + cur_y) > 96.0;

    div()
        .relative()
        .size_full()
        .flex()
        .min_h_0()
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
                        div().id("rc-messages-scroll"),
                        "rc-messages-scroll",
                        &app.remote_ui.messages_scroll,
                    )
                    .on_scrollbar_change(move |handle, _win, cx| {
                        let max_off: f32 = handle.max_offset().y.into();
                        let cur_off: f32 = handle.offset().y.into();
                        let next_follow = max_off <= 4.0 || (max_off + cur_off) <= 64.0;
                        let next_scrolled_up = !next_follow && max_off > 80.0;
                        let _ = weak_app.update(cx, |this, cx| {
                            if this.remote_ui.follow_bottom != next_follow
                                || this.remote_ui.scrolled_up != next_scrolled_up
                            {
                                this.remote_ui.follow_bottom = next_follow;
                                this.remote_ui.scrolled_up = next_scrolled_up;
                                cx.notify();
                            }
                        });
                    })
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .on_scroll(cx.listener(|this, ev: &ScrollEvent, win, cx| {
                        let outcome = handle_smooth_scroll_event(
                            "rc-messages-scroll",
                            &this.remote_ui.messages_scroll,
                            ev,
                            win,
                            cx,
                        );
                        let next_follow = if outcome.dy > 0.5 && outcome.max_y > 20.0 {
                            false
                        } else {
                            outcome.max_y <= 4.0 || (outcome.max_y + outcome.target_y) <= 64.0
                        };
                        let next_scrolled_up = !next_follow && outcome.max_y > 80.0;
                        if this.remote_ui.follow_bottom != next_follow
                            || this.remote_ui.scrolled_up != next_scrolled_up
                        {
                            this.remote_ui.follow_bottom = next_follow;
                            this.remote_ui.scrolled_up = next_scrolled_up;
                            cx.notify();
                        }
                    }))
                    .px(em(16.0))
                    .py(em(24.0))
                    .flex()
                    .flex_col()
                    .items_center()
                    .child(chat_switch_enter(
                        SharedString::from(format!("rc-chat-body-in-{sid}")),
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
                                            .id("rc-chat-load-older")
                                            .rounded_full()
                                            .px(em(14.0))
                                            .py(em(5.0))
                                            .text_size(em(11.5))
                                            .text_color(theme.muted)
                                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                                let entry = this
                                                    .remote_ui
                                                    .visible_limit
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
                            .children(messages[start_idx..].iter().enumerate().map(
                                |(offset, msg)| {
                                    let idx = start_idx + offset;
                                    let is_live = last_assistant_idx == Some(idx);
                                    render_remote_message(app, &sid, msg, is_live, cx)
                                },
                            )),
                    ))
                })
                .when(show_jump_bottom || app.remote_ui.scrolled_up, |col| {
                    col.child(
                        div()
                            .w_full()
                            .pb(em(4.0))
                            .flex()
                            .justify_center()
                            .child(pop_in(
                                "rc-chat-jump-bottom-pop",
                                btn(theme)
                                    .id("rc-chat-jump-bottom-btn")
                                    .rounded_full()
                                    .px(em(12.0))
                                    .py(em(4.5))
                                    .bg(theme.overlay)
                                    .border_color(theme.border_strong)
                                    .text_size(em(11.5))
                                    .text_color(theme.text)
                                    .on_click(cx.listener(|this, _ev, win, cx| {
                                        let max_off: f32 =
                                            this.remote_ui.messages_scroll.max_offset().y.into();
                                        this.remote_ui.follow_bottom = true;
                                        this.remote_ui.scrolled_up = false;
                                        smooth_scroll_to_y(
                                            "rc-messages-scroll",
                                            &this.remote_ui.messages_scroll,
                                            -max_off,
                                            win,
                                        );
                                        cx.notify();
                                    }))
                                    .child(icon("arrow-down", 12.5, theme.accent))
                                    .child(tr(lang, "Zum Ende scrollen")),
                            )),
                    )
                })
                .when(!detail_queued.is_empty(), |col| {
                    col.child(render_remote_queued_bar(app, &sid, &detail_queued, cx))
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
                        .child(render_remote_composer_block(app, &meta, false, cx)),
                ),
        )
        .when(app.remote_ui.options_open, |d| {
            d.child(render_remote_options_panel(app, &meta, cx))
        })
        .into_any_element()
}

fn render_remote_queued_bar(
    app: &QuorumApp,
    session_id: &str,
    queued: &[Value],
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;

    banner_enter(
        "rc-chat-queued-bar-in",
        div()
            .w_full()
            .px(em(16.0))
            .pb(em(6.0))
            .flex()
            .justify_center()
            .child(
                div()
                    .w_full()
                    .when_some(theme.chat_width.max_width_em(), |d, mw| d.max_w(em(mw)))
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
                                tr(lang, "Warteschlange"),
                                queued.len()
                            ))),
                    )
                    .children(queued.iter().map(|q| {
                        let qid = q["id"].as_str().unwrap_or_default().to_owned();
                        let qtext = q["text"].as_str().unwrap_or_default().to_owned();
                        let send_sid = session_id.to_owned();
                        let send_qid = qid.clone();
                        let drop_sid = session_id.to_owned();
                        let drop_qid = qid.clone();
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
                                    .child(SharedString::from(qtext)),
                            )
                            .child(
                                icon_btn(theme, 22.0)
                                    .id(SharedString::from(format!("rc-q-now-{qid}")))
                                    .tooltip(simple_tooltip(*theme, tr(lang, "Jetzt senden"), None))
                                    .on_click(cx.listener(move |this, _ev, _win, _cx| {
                                        this.send_remote_send_queued_now(&send_sid, &send_qid);
                                    }))
                                    .child(icon_for_btn("send", 11.5, theme)),
                            )
                            .child(
                                icon_btn_danger(theme, 22.0)
                                    .id(SharedString::from(format!("rc-q-rm-{qid}")))
                                    .tooltip(simple_tooltip(
                                        *theme,
                                        tr(lang, "Aus Warteschlange entfernen"),
                                        None,
                                    ))
                                    .on_click(cx.listener(move |this, _ev, _win, _cx| {
                                        this.send_remote_unqueue(&drop_sid, &drop_qid);
                                    }))
                                    .child(icon_for_danger_btn("x", 12.0, theme)),
                            )
                    })),
            ),
    )
    .into_any_element()
}

fn selected_detail_from_state<'a>(state: &'a Value, selected_id: &str) -> Option<&'a Value> {
    if let Some(detail) = state.get("selectedDetail").filter(|d| d.is_object())
        && detail["id"].as_str() == Some(selected_id)
    {
        return Some(detail);
    }
    state.get("details")?.get(selected_id)
}

fn parse_remote_providers(state: Option<&Value>) -> Vec<RemoteProviderEntry> {
    let Some(arr) = state.and_then(|s| s["providers"].as_array()) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|p| {
            let id = p["id"].as_str()?.to_owned();
            let fallback = provider_meta(&id);
            let name = p["name"].as_str().unwrap_or(fallback.name).to_owned();
            let vendor = p["vendor"].as_str().unwrap_or(fallback.vendor).to_owned();
            let installed = p["installed"].as_bool().unwrap_or(true);
            let text_only = p["textOnly"]
                .as_bool()
                .unwrap_or_else(|| matches!(id.as_str(), "ollama" | "local" | "api"));
            let supports_direct = p["supportsDirect"]
                .as_bool()
                .unwrap_or(fallback.supports_direct);
            let supports_ultracode = p["supportsUltracode"]
                .as_bool()
                .unwrap_or(fallback.supports_ultracode);
            let modes = p["modes"].as_array().map_or_else(Vec::new, |m_arr| {
                m_arr
                    .iter()
                    .filter_map(|m| {
                        Some(RemoteModeEntry {
                            id: m["id"].as_str()?.to_owned(),
                            label: m["label"].as_str().unwrap_or_default().to_owned(),
                            hint: m["hint"].as_str().unwrap_or_default().to_owned(),
                        })
                    })
                    .collect()
            });
            let models = p["models"].as_array().map_or_else(Vec::new, |m_arr| {
                m_arr
                    .iter()
                    .filter_map(|m| {
                        let mid = m["id"].as_str()?.to_owned();
                        let label = m["label"].as_str().unwrap_or(&mid).to_owned();
                        let group = m["group"]
                            .as_str()
                            .filter(|g| !g.is_empty())
                            .map(ToOwned::to_owned);
                        let efforts = m["efforts"].as_array().map_or_else(Vec::new, |ea| {
                            ea.iter()
                                .filter_map(|e| e.as_str().map(ToOwned::to_owned))
                                .collect()
                        });
                        let speed_tiers = m["speedTiers"].as_array().map_or_else(Vec::new, |sa| {
                            sa.iter()
                                .filter_map(|s| serde_json::from_value::<SpeedTier>(s.clone()).ok())
                                .collect()
                        });
                        Some(RemoteModelEntry {
                            id: mid,
                            label,
                            group,
                            efforts,
                            speed_tiers,
                            image: m["image"].as_bool().unwrap_or(false),
                            image_engine: m["imageEngine"]
                                .as_str()
                                .filter(|e| !e.is_empty())
                                .map(ToOwned::to_owned),
                        })
                    })
                    .collect()
            });
            Some(RemoteProviderEntry {
                id,
                name,
                vendor,
                installed,
                text_only,
                supports_direct,
                supports_ultracode,
                modes,
                models,
            })
        })
        .collect()
}

fn parse_remote_limits(state: Option<&Value>) -> Vec<RemoteLimitEntry> {
    let Some(arr) = state.and_then(|s| s["limits"].as_array()) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|entry| {
            Some(RemoteLimitEntry {
                provider: entry["provider"].as_str()?.to_owned(),
                label: entry["label"].as_str()?.to_owned(),
                percent: entry["percent"].as_f64()?,
                kind: entry["kind"].as_str().unwrap_or("used").to_owned(),
                reset: entry["reset"]
                    .as_str()
                    .filter(|r| !r.is_empty())
                    .map(ToOwned::to_owned),
            })
        })
        .collect()
}

fn parse_remote_goal(val: Option<&Value>) -> Option<GoalState> {
    let obj = val?.as_object()?;
    let objective = obj.get("objective")?.as_str()?.to_owned();
    let status = match obj
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or("active")
    {
        "achieved" => GoalStatus::Achieved,
        "stopped" => GoalStatus::Stopped,
        "blocked" => GoalStatus::Blocked,
        "max-reached" | "max_reached" => GoalStatus::MaxReached,
        "failed" => GoalStatus::Failed,
        _ => GoalStatus::Active,
    };
    Some(GoalState {
        objective,
        verify_cmd: obj
            .get("verifyCmd")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map(ToOwned::to_owned),
        status,
        iteration: obj
            .get("iteration")
            .and_then(Value::as_u64)
            .unwrap_or(1)
            .min(u32::MAX as u64) as u32,
        max_iterations: obj
            .get("maxIterations")
            .and_then(Value::as_u64)
            .unwrap_or(0)
            .min(u32::MAX as u64) as u32,
        consecutive_errors: 0,
        last_note: obj
            .get("lastNote")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map(ToOwned::to_owned),
        started_at: 0,
        updated_at: 0,
    })
}

fn parse_remote_agents(val: Option<&Value>) -> Option<RemoteAgentsInfo> {
    let obj = val?.as_object()?;
    let items: Vec<RemoteAgentItem> =
        obj.get("items")
            .and_then(Value::as_array)
            .map_or_else(Vec::new, |arr| {
                arr.iter()
                    .filter_map(|item| {
                        let status = item["status"].as_str().unwrap_or_default().to_owned();
                        let active = item["active"].as_bool().unwrap_or_else(|| {
                            let low = status.to_lowercase();
                            low.contains("aktiv")
                                || low.contains("läuft")
                                || low.contains("working")
                        });
                        let waiting = item["waiting"].as_bool().unwrap_or_else(|| {
                            let low = status.to_lowercase();
                            low.contains("wart") || low.contains("waiting")
                        });
                        Some(RemoteAgentItem {
                            name: item["name"].as_str()?.to_owned(),
                            status,
                            active,
                            waiting,
                        })
                    })
                    .collect()
            });
    let swarm_title = obj
        .get("swarmTitle")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    let is_swarm = swarm_title.is_some()
        || obj
            .get("items")
            .and_then(Value::as_array)
            .is_some_and(|arr| arr.iter().any(|i| i["kind"].as_str() == Some("swarm")));
    Some(RemoteAgentsInfo {
        active_count: obj.get("activeCount").and_then(Value::as_u64).unwrap_or(0) as usize,
        waiting_count: obj.get("waitingCount").and_then(Value::as_u64).unwrap_or(0) as usize,
        is_swarm,
        swarm_title,
        items,
    })
}

fn build_remote_composer_meta(
    app: &QuorumApp,
    state: Option<&Value>,
    sess: &Value,
    detail: Option<&Value>,
    messages: &[Message],
) -> RemoteComposerMeta {
    let session_id = sess["id"].as_str().unwrap_or_default().to_owned();
    let provider = sess["provider"].as_str().unwrap_or("claude").to_owned();
    let providers = parse_remote_providers(state);
    let prov_entry = providers.iter().find(|p| p.id == provider);
    let prov_fallback = provider_meta(&provider);

    let model_id = sess["model"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    let image_engine = sess["imageGen"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    let model_entry = prov_entry.and_then(|p| {
        model_id
            .as_deref()
            .and_then(|mid| p.models.iter().find(|m| m.id == mid))
            .or_else(|| {
                image_engine.as_deref().and_then(|eng| {
                    p.models
                        .iter()
                        .find(|m| m.image_engine.as_deref() == Some(eng))
                })
            })
            .or_else(|| p.models.first())
    });
    let model_label = sess["modelLabel"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .or_else(|| model_entry.map(|m| m.label.clone()))
        .unwrap_or_else(|| prov_fallback.name.to_owned());

    let mode_id = sess["permissionMode"]
        .as_str()
        .or_else(|| sess["mode"].as_str())
        .unwrap_or("default")
        .to_owned();
    let modes: Vec<RemoteModeEntry> = prov_entry.filter(|p| !p.modes.is_empty()).map_or_else(
        || {
            modes_for_provider(&provider)
                .iter()
                .map(|m| RemoteModeEntry {
                    id: m.id.to_owned(),
                    label: m.label.to_owned(),
                    hint: m.hint.to_owned(),
                })
                .collect()
        },
        |p| {
            p.modes
                .iter()
                .map(|m| RemoteModeEntry {
                    id: m.id.clone(),
                    label: m.label.clone(),
                    hint: m.hint.clone(),
                })
                .collect()
        },
    );
    let mode_label_str = modes.iter().find(|m| m.id == mode_id).map_or_else(
        || mode_label(&provider, &mode_id).to_owned(),
        |m| m.label.clone(),
    );

    let efforts = model_entry.map_or_else(Vec::new, |m| m.efforts.clone());
    let speed_tiers = model_entry.map_or_else(Vec::new, |m| m.speed_tiers.clone());
    let current_effort = sess["effort"]
        .as_str()
        .or_else(|| sess["options"]["effort"].as_str())
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    let current_speed = sess["speed"]
        .as_str()
        .or_else(|| sess["options"]["speed"].as_str())
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    let chat_kind = sess["chatMode"]
        .as_str()
        .or_else(|| sess["options"]["chatMode"].as_str())
        .unwrap_or("coding")
        .to_owned();
    let ultracode = sess["ultracode"]
        .as_bool()
        .or_else(|| sess["options"]["ultracode"].as_bool())
        .unwrap_or(false);
    let supports_direct = prov_entry.map_or(prov_fallback.supports_direct, |p| p.supports_direct);
    let supports_ultracode =
        prov_entry.map_or(prov_fallback.supports_ultracode, |p| p.supports_ultracode);
    let full_cwd = sess["cwd"].as_str().unwrap_or_default().trim().to_owned();
    let msg_count = messages
        .len()
        .max(sess["messageCount"].as_u64().unwrap_or(0) as usize);
    let chat_tokens = estimate_tokens(messages);
    let banner = detail
        .and_then(|d| d.get("banner"))
        .filter(|b| b.is_object())
        .and_then(|b| {
            let txt = b["text"]
                .as_str()
                .or_else(|| b["message"].as_str())
                .filter(|s| !s.trim().is_empty())?;
            let kind = b["kind"]
                .as_str()
                .or_else(|| b["tone"].as_str())
                .unwrap_or("info");
            Some((kind.to_owned(), txt.to_owned()))
        });
    let projects = state
        .and_then(|s| s["projects"].as_array())
        .map_or_else(Vec::new, |arr| {
            arr.iter()
                .filter_map(|p| {
                    p.as_str()
                        .filter(|s| !s.trim().is_empty())
                        .map(ToOwned::to_owned)
                })
                .collect()
        });

    RemoteComposerMeta {
        session_id,
        provider,
        model_id,
        model_label,
        image_engine,
        mode_id,
        mode_label: mode_label_str,
        modes,
        efforts,
        current_effort,
        speed_tiers,
        current_speed,
        chat_kind,
        ultracode,
        supports_direct,
        supports_ultracode,
        full_cwd,
        msg_count,
        chat_tokens,
        running: sess["running"].as_bool().unwrap_or(false),
        compacting: sess["compacting"].as_bool().unwrap_or(false),
        can_send: app.remote_ui.composer_has_text,
        goal: parse_remote_goal(sess.get("goal")),
        banner,
        agents: parse_remote_agents(sess.get("agentsSummary")),
        providers,
        limits: parse_remote_limits(state),
        projects,
    }
}

#[cfg(test)]
mod tests {
    use super::{RemoteLimitEntry, parse_remote_goal};
    use quorum_core::goal::GoalStatus;
    use serde_json::json;

    #[test]
    fn parses_remote_goal_variants_and_infinite_max_iterations() {
        let g = parse_remote_goal(Some(&json!({
            "objective": "Make tests pass",
            "status": "max_reached",
            "iteration": 4,
            "maxIterations": 0,
            "verifyCmd": "cargo test",
            "lastNote": "Checking"
        })))
        .expect("goal should parse");

        assert_eq!(g.objective, "Make tests pass");
        assert_eq!(g.status, GoalStatus::MaxReached);
        assert_eq!(g.iteration, 4);
        assert_eq!(g.max_iterations, 0);
        assert_eq!(g.format_progress(), "Runde 4/∞");
        assert_eq!(g.verify_cmd.as_deref(), Some("cargo test"));
    }

    #[test]
    fn normalizes_remaining_and_used_remote_limit_percentages() {
        let used = RemoteLimitEntry {
            provider: "claude".to_owned(),
            label: "5h".to_owned(),
            percent: 42.0,
            kind: "used".to_owned(),
            reset: None,
        };
        assert_eq!(used.used_percent(), 42.0);

        let rem = RemoteLimitEntry {
            provider: "antigravity".to_owned(),
            label: "Gemini".to_owned(),
            percent: 75.0,
            kind: "remaining".to_owned(),
            reset: None,
        };
        assert_eq!(rem.used_percent(), 25.0);
    }
}
