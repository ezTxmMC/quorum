mod chat;
mod client;
mod host;

use crate::app::QuorumApp;
use crate::i18n::tr;
use crate::state::remote_client::RemoteClientStatus;
use crate::theme::{em, with_alpha};
use crate::ui::icons::icon;
use crate::ui::motion::{pop_in, tab_enter};
use crate::ui::primitives::{
    SegmentedOption, badge, btn, btn_danger, btn_primary, island_float, segmented_slider,
};
use crate::ui::text_input::TextInput;
use client::render_client_workspace;
use gpui::{AnyElement, Context, Entity, FontWeight, ScrollHandle, SharedString, div, prelude::*};
use host::render_host_live_panel;
use serde_json::Value;
use std::collections::HashSet;

const RELEASES_URL: &str = "https://github.com/ezTxmMC/quorum/releases";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemoteSubTab {
    Client,
    Host,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemoteConnMode {
    Direct,
    Relay,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemoteAuthMode {
    Password,
    Code,
}

pub struct RemoteUiState {
    pub sub_tab: RemoteSubTab,
    pub conn_mode: RemoteConnMode,
    pub auth_mode: RemoteAuthMode,
    pub client_status: RemoteClientStatus,
    pub client_state: Option<Value>,
    pub client_session_id: Option<String>,
    pub sidebar_search: Entity<TextInput>,
    pub cwd_input: Entity<TextInput>,
    pub cwd_editing: bool,
    pub messages_scroll: ScrollHandle,
    pub expanded_blocks: HashSet<String>,
    pub last_msg_count: usize,
}

impl RemoteUiState {
    pub fn new(sidebar_search: Entity<TextInput>, cwd_input: Entity<TextInput>) -> Self {
        Self {
            sub_tab: RemoteSubTab::Client,
            conn_mode: RemoteConnMode::Direct,
            auth_mode: RemoteAuthMode::Password,
            client_status: RemoteClientStatus::Disconnected,
            client_state: None,
            client_session_id: None,
            sidebar_search,
            cwd_input,
            cwd_editing: false,
            messages_scroll: ScrollHandle::new(),
            expanded_blocks: HashSet::new(),
            last_msg_count: 0,
        }
    }
}

pub fn render_remote_view(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;
    let sub = app.remote_ui.sub_tab;
    let pending_count = app.store.remote_host.pending_pairs.len();
    let client_connected = matches!(
        app.remote_ui.client_status,
        RemoteClientStatus::Connected { .. }
    );

    div()
        .size_full()
        .flex()
        .flex_col()
        .min_h_0()
        .child(
            div()
                .w_full()
                .px(em(16.0))
                .py(em(8.0))
                .border_b_1()
                .border_color(with_alpha(theme.border, 0.8))
                .flex()
                .items_center()
                .justify_between()
                .gap(em(12.0))
                .child(div().w(em(360.0)).child(segmented_slider(
                    "remote-subtab-slider",
                    theme,
                    vec![
                        SegmentedOption {
                            id: "remote-sub-client",
                            label: tr(lang, "Mit Host verbinden").into(),
                            icon: Some("monitor"),
                            dot: client_connected.then_some(theme.ok),
                        },
                        SegmentedOption {
                            id: "remote-sub-host",
                            label: if pending_count > 0 {
                                format!("{} ({pending_count})", tr(lang, "Dieser PC (Host)")).into()
                            } else {
                                tr(lang, "Dieser PC (Host)").into()
                            },
                            icon: Some("radio"),
                            dot: (pending_count > 0).then_some(theme.warn),
                        },
                    ],
                    if sub == RemoteSubTab::Client { 0 } else { 1 },
                    {
                        let weak = cx.entity().downgrade();
                        move |idx, _win, cx| {
                            let _ = weak.update(cx, |this, cx| {
                                if idx == 0 {
                                    this.remote_ui.sub_tab = RemoteSubTab::Client;
                                    cx.notify();
                                } else {
                                    this.remote_ui.sub_tab = RemoteSubTab::Host;
                                    this.refresh_remote_host(cx);
                                }
                            });
                        }
                    },
                )))
                .child(
                    btn(theme)
                        .id("remote-download-apk")
                        .on_click(cx.listener(|_this, _ev, _win, cx| {
                            cx.open_url(RELEASES_URL);
                        }))
                        .child(icon("smartphone", 13.5, theme.muted))
                        .child(tr(lang, "Android-App laden")),
                ),
        )
        .child(tab_enter(
            (
                "remote-sub-body",
                if sub == RemoteSubTab::Client {
                    0_usize
                } else {
                    1_usize
                },
            ),
            div().flex_1().min_h_0().w_full().flex().flex_col().child(
                if sub == RemoteSubTab::Client {
                    render_client_workspace(app, cx)
                } else {
                    render_host_live_panel(app, cx)
                },
            ),
        ))
        .into_any_element()
}

pub fn render_pair_banner(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let Some(req) = app.store.remote_host.pending_pairs.first() else {
        return div().into_any_element();
    };
    let theme = &app.theme;
    let extra_pairs = app.store.remote_host.pending_pairs.len().saturating_sub(1);
    let rid_ok = req.request_id.clone();
    let rid_no = req.request_id.clone();

    let card = island_float(theme)
        .w(em(340.0))
        .p(em(12.0))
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
                        .flex()
                        .items_center()
                        .gap(em(6.0))
                        .child(icon("smartphone", 14.0, theme.warn))
                        .child(
                            div()
                                .text_size(em(12.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text)
                                .child("Remote-Kopplungsanfrage"),
                        )
                        .when(extra_pairs > 0, |row| {
                            row.child(badge(
                                theme,
                                format!("+{extra_pairs} weitere"),
                                theme.muted,
                                theme.surface,
                            ))
                        }),
                )
                .child(badge(
                    theme,
                    req.confirm_code.clone(),
                    theme.warn,
                    theme.warn_soft,
                )),
        )
        .child(
            div()
                .text_size(em(12.0))
                .text_color(theme.muted)
                .child(SharedString::from(format!(
                    "„{}“ möchte sich verbinden ({}).",
                    req.device_name, req.via
                ))),
        )
        .child(
            div()
                .flex()
                .justify_end()
                .gap(em(6.0))
                .child(
                    btn_danger(theme)
                        .id("banner-pair-deny")
                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                            this.respond_remote_pair(&rid_no, false, cx);
                        }))
                        .child("Ablehnen"),
                )
                .child(
                    btn_primary(theme)
                        .id("banner-pair-allow")
                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                            this.respond_remote_pair(&rid_ok, true, cx);
                        }))
                        .child("Zulassen"),
                ),
        );

    div()
        .absolute()
        .top(em(52.0))
        .right(em(18.0))
        .child(pop_in(
            SharedString::from(format!("pair-banner-{}", req.request_id)),
            card,
        ))
        .into_any_element()
}

pub(super) fn field_label(theme: &crate::theme::Theme, text: &'static str) -> AnyElement {
    div()
        .text_size(em(11.0))
        .text_color(theme.subtle)
        .child(text)
        .into_any_element()
}
