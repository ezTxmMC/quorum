use crate::app::QuorumApp;
use crate::i18n::tr;
use crate::state::remote_client::{RemoteClientMode, RemoteClientStatus, SavedRemoteHost};
use crate::state::store::{SettingsTab, ToastTone};
use crate::theme::{em, with_alpha};
use crate::ui::brand::provider_mark;
use crate::ui::icons::icon;
use crate::ui::markdown::render_markdown;
use crate::ui::motion::{pop_in, pulsing_dot, spinning_icon, tab_enter};
use crate::ui::primitives::{
    SegmentedOption, badge, btn, btn_danger, btn_ghost, btn_primary, icon_btn, icon_btn_danger,
    icon_for_danger_btn, island_float, section_card, segmented_slider, simple_tooltip, status_dot,
};
use gpui::{AnyElement, ClipboardItem, Context, FontWeight, SharedString, div, prelude::*};
use serde_json::Value;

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
}

impl RemoteUiState {
    pub fn new() -> Self {
        Self {
            sub_tab: RemoteSubTab::Client,
            conn_mode: RemoteConnMode::Direct,
            auth_mode: RemoteAuthMode::Password,
            client_status: RemoteClientStatus::Disconnected,
            client_state: None,
            client_session_id: None,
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
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(em(3.0))
                        .p(em(3.0))
                        .rounded(theme.radius)
                        .bg(theme.surface)
                        .border_1()
                        .border_color(theme.border)
                        .child(
                            btn_ghost(theme)
                                .id("remote-sub-client")
                                .px(em(10.0))
                                .py(em(5.0))
                                .gap(em(6.0))
                                .bg(if sub == RemoteSubTab::Client {
                                    theme.overlay
                                } else {
                                    gpui::transparent_black()
                                })
                                .text_color(if sub == RemoteSubTab::Client {
                                    theme.text
                                } else {
                                    theme.muted
                                })
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.remote_ui.sub_tab = RemoteSubTab::Client;
                                    cx.notify();
                                }))
                                .child(icon(
                                    "monitor",
                                    13.5,
                                    if sub == RemoteSubTab::Client {
                                        theme.accent
                                    } else {
                                        theme.subtle
                                    },
                                ))
                                .child(tr(lang, "Mit Host verbinden"))
                                .when(client_connected, |d| d.child(status_dot(theme.ok, em(6.0)))),
                        )
                        .child(
                            btn_ghost(theme)
                                .id("remote-sub-host")
                                .px(em(10.0))
                                .py(em(5.0))
                                .gap(em(6.0))
                                .bg(if sub == RemoteSubTab::Host {
                                    theme.overlay
                                } else {
                                    gpui::transparent_black()
                                })
                                .text_color(if sub == RemoteSubTab::Host {
                                    theme.text
                                } else {
                                    theme.muted
                                })
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.remote_ui.sub_tab = RemoteSubTab::Host;
                                    this.refresh_remote_host(cx);
                                }))
                                .child(icon(
                                    "radio",
                                    13.5,
                                    if sub == RemoteSubTab::Host {
                                        theme.accent
                                    } else {
                                        theme.subtle
                                    },
                                ))
                                .child(tr(lang, "Dieser PC (Host)"))
                                .when(pending_count > 0, |d| {
                                    d.child(badge(
                                        theme,
                                        pending_count.to_string(),
                                        theme.warn,
                                        theme.warn_soft,
                                    ))
                                }),
                        ),
                )
                .child(
                    btn(theme)
                        .id("remote-download-apk")
                        .on_click(cx.listener(|_this, _ev, _win, cx| {
                            cx.open_url(RELEASES_URL);
                        }))
                        .child(icon("smartphone", 13.5, theme.muted))
                        .child("Android-App laden"),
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

fn render_client_workspace(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    if let RemoteClientStatus::Connected { host_name, via } = &app.remote_ui.client_status {
        return render_connected_remote_chats(app, host_name, via, cx);
    }

    let theme = &app.theme;
    let lang = app.lang;
    let conn_mode = app.remote_ui.conn_mode;
    let auth_mode = app.remote_ui.auth_mode;
    let saved = app.remote_client.saved_hosts.clone();

    div()
        .id("remote-client-setup-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .p(em(24.0))
        .flex()
        .flex_col()
        .items_center()
        .child(
            div()
                .w_full()
                .max_w(em(740.0))
                .flex()
                .flex_col()
                .gap(em(16.0))
                .child(render_client_status_banner(app, cx))
                .when(!saved.is_empty(), |d| {
                    d.child(
                        section_card(theme)
                            .child(
                                div()
                                    .text_size(em(13.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.text)
                                    .child("Gespeicherte Hosts"),
                            )
                            .children(
                                saved
                                    .into_iter()
                                    .map(|host| render_saved_host_row(app, host, cx)),
                            ),
                    )
                })
                .child(
                    section_card(theme)
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(em(8.0))
                                .child(icon("monitor", 15.0, theme.accent))
                                .child(
                                    div()
                                        .text_size(em(13.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.text)
                                        .child("Mit anderem Quorum Desktop verbinden"),
                                ),
                        )
                        .child(div().w(em(320.0)).child({
                            let entity_conn = cx.entity().downgrade();
                            segmented_slider(
                                "rc-conn-slider",
                                theme,
                                vec![
                                    SegmentedOption {
                                        id: "rc-mode-direct",
                                        label: tr(lang, "Direkt (LAN)").into(),
                                        icon: Some("wifi"),
                                        dot: None,
                                    },
                                    SegmentedOption {
                                        id: "rc-mode-relay",
                                        label: tr(lang, "Relay-Server").into(),
                                        icon: Some("globe"),
                                        dot: None,
                                    },
                                ],
                                if conn_mode == RemoteConnMode::Direct {
                                    0
                                } else {
                                    1
                                },
                                move |idx, _win, cx| {
                                    let _ = entity_conn.update(cx, |app, cx| {
                                        app.remote_ui.conn_mode = if idx == 0 {
                                            RemoteConnMode::Direct
                                        } else {
                                            RemoteConnMode::Relay
                                        };
                                        cx.notify();
                                    });
                                },
                            )
                        }))
                        .when(conn_mode == RemoteConnMode::Direct, |d| {
                            d.child(
                                div()
                                    .w_full()
                                    .flex()
                                    .gap(em(8.0))
                                    .child(
                                        div()
                                            .flex_1()
                                            .flex()
                                            .flex_col()
                                            .gap(em(4.0))
                                            .child(field_label(theme, "IP-Adresse / Hostname"))
                                            .child(app.remote_host_input.clone()),
                                    )
                                    .child(
                                        div()
                                            .w(em(120.0))
                                            .flex()
                                            .flex_col()
                                            .gap(em(4.0))
                                            .child(field_label(theme, "Port"))
                                            .child(app.remote_port_input.clone()),
                                    ),
                            )
                        })
                        .when(conn_mode == RemoteConnMode::Relay, |d| {
                            d.child(
                                div()
                                    .w_full()
                                    .flex()
                                    .gap(em(8.0))
                                    .child(
                                        div()
                                            .flex_1()
                                            .flex()
                                            .flex_col()
                                            .gap(em(4.0))
                                            .child(field_label(theme, "Relay-URL"))
                                            .child(app.remote_relay_url_input.clone()),
                                    )
                                    .child(
                                        div()
                                            .w(em(180.0))
                                            .flex()
                                            .flex_col()
                                            .gap(em(4.0))
                                            .child(field_label(theme, "Relay-Code"))
                                            .child(app.remote_relay_code_input.clone()),
                                    ),
                            )
                        })
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(em(6.0))
                                .child(
                                    btn(theme)
                                        .id("rc-auth-password")
                                        .bg(if auth_mode == RemoteAuthMode::Password {
                                            theme.accent_soft
                                        } else {
                                            theme.surface
                                        })
                                        .text_color(if auth_mode == RemoteAuthMode::Password {
                                            theme.accent
                                        } else {
                                            theme.muted
                                        })
                                        .on_click(cx.listener(|this, _ev, _win, cx| {
                                            this.remote_ui.auth_mode = RemoteAuthMode::Password;
                                            cx.notify();
                                        }))
                                        .child(icon(
                                            "key-round",
                                            13.0,
                                            if auth_mode == RemoteAuthMode::Password {
                                                theme.accent
                                            } else {
                                                theme.subtle
                                            },
                                        ))
                                        .child(tr(lang, "Passwort (ohne Code)")),
                                )
                                .child(
                                    btn(theme)
                                        .id("rc-auth-code")
                                        .bg(if auth_mode == RemoteAuthMode::Code {
                                            theme.accent_soft
                                        } else {
                                            theme.surface
                                        })
                                        .text_color(if auth_mode == RemoteAuthMode::Code {
                                            theme.accent
                                        } else {
                                            theme.muted
                                        })
                                        .on_click(cx.listener(|this, _ev, _win, cx| {
                                            this.remote_ui.auth_mode = RemoteAuthMode::Code;
                                            cx.notify();
                                        }))
                                        .child(icon(
                                            "shield-check",
                                            13.0,
                                            if auth_mode == RemoteAuthMode::Code {
                                                theme.accent
                                            } else {
                                                theme.subtle
                                            },
                                        ))
                                        .child(tr(lang, "Code / Popup")),
                                ),
                        )
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .gap(em(8.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .flex()
                                        .flex_col()
                                        .gap(em(4.0))
                                        .child(field_label(
                                            theme,
                                            if auth_mode == RemoteAuthMode::Password {
                                                "Host-Passwort (Argon2id)"
                                            } else {
                                                "6-stelliger Kopplungscode (optional)"
                                            },
                                        ))
                                        .child(if auth_mode == RemoteAuthMode::Password {
                                            app.remote_pair_password_input.clone()
                                        } else {
                                            app.remote_pair_code_input.clone()
                                        }),
                                )
                                .child(
                                    div()
                                        .w(em(210.0))
                                        .flex()
                                        .flex_col()
                                        .gap(em(4.0))
                                        .child(field_label(theme, "Gerätename"))
                                        .child(app.remote_device_name_input.clone()),
                                ),
                        )
                        .child(
                            div().flex().justify_end().child(
                                btn_primary(theme)
                                    .id("rc-connect-btn")
                                    .on_click(cx.listener(|this, _ev, _win, cx| {
                                        this.connect_remote_from_form(cx);
                                    }))
                                    .child(icon("plug", 13.5, theme.accent_fg))
                                    .child(tr(lang, "Verbinden")),
                            ),
                        ),
                ),
        )
        .into_any_element()
}

fn render_client_status_banner(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    match &app.remote_ui.client_status {
        RemoteClientStatus::Disconnected => div().into_any_element(),
        RemoteClientStatus::Connecting { label } => div()
            .w_full()
            .p(em(12.0))
            .rounded(theme.radius)
            .bg(theme.accent_soft)
            .border_1()
            .border_color(with_alpha(theme.accent, 0.35))
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(em(8.0))
                    .child(spinning_icon(
                        "rc-connecting-spin",
                        "loader-circle",
                        14.0,
                        theme.accent,
                    ))
                    .child(
                        div()
                            .text_size(em(12.5))
                            .text_color(theme.accent)
                            .child(SharedString::from(format!("Verbinde mit {label} …"))),
                    ),
            )
            .child(
                btn_ghost(theme)
                    .id("rc-cancel-connecting")
                    .on_click(cx.listener(|this, _ev, _win, cx| {
                        this.disconnect_remote_client(cx);
                    }))
                    .child("Abbrechen"),
            )
            .into_any_element(),
        RemoteClientStatus::PendingConfirm {
            confirm_code,
            host_name,
        } => div()
            .w_full()
            .p(em(14.0))
            .rounded(theme.radius)
            .bg(theme.warn_soft)
            .border_1()
            .border_color(with_alpha(theme.warn, 0.4))
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(em(4.0))
                    .child(
                        div()
                            .text_size(em(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.warn)
                            .child(SharedString::from(format!(
                                "Bestätigung auf „{host_name}“ ausstehend"
                            ))),
                    )
                    .child(
                        div()
                            .font_family("JetBrains Mono")
                            .text_size(em(22.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(theme.text)
                            .child(SharedString::from(confirm_code.clone())),
                    ),
            )
            .child(
                btn(theme)
                    .id("rc-cancel-pending")
                    .on_click(cx.listener(|this, _ev, _win, cx| {
                        this.disconnect_remote_client(cx);
                    }))
                    .child("Abbrechen"),
            )
            .into_any_element(),
        RemoteClientStatus::Error { message } => div()
            .w_full()
            .p(em(12.0))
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
                    .flex()
                    .items_center()
                    .gap(em(8.0))
                    .flex_1()
                    .min_w_0()
                    .child(icon("circle-alert", 14.0, theme.bad))
                    .child(
                        div()
                            .text_size(em(12.5))
                            .text_color(theme.bad)
                            .child(SharedString::from(message.clone())),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(em(6.0))
                    .child(
                        btn(theme)
                            .id("rc-err-retry")
                            .on_click(cx.listener(|this, _ev, _win, cx| {
                                this.connect_remote_from_form(cx);
                            }))
                            .child(icon("refresh-cw", 12.5, theme.muted))
                            .child("Erneut versuchen"),
                    )
                    .child(
                        btn_ghost(theme)
                            .id("rc-err-dismiss")
                            .on_click(cx.listener(|this, _ev, _win, cx| {
                                this.remote_ui.client_status = RemoteClientStatus::Disconnected;
                                cx.notify();
                            }))
                            .child(icon("x", 13.0, theme.muted)),
                    ),
            )
            .into_any_element(),
        RemoteClientStatus::Connected { .. } => div().into_any_element(),
    }
}

fn render_saved_host_row(
    app: &QuorumApp,
    host: SavedRemoteHost,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let subtitle = match &host.mode {
        RemoteClientMode::Direct { host: h, port } => format!("LAN · {h}:{port}"),
        RemoteClientMode::Relay { code, .. } => format!("Relay · {code}"),
    };
    let host_connect = host.clone();
    let rm_id = host.id.clone();

    div()
        .w_full()
        .px(em(10.0))
        .py(em(8.0))
        .rounded(theme.radius_sm)
        .bg(theme.overlay)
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
                .gap(em(9.0))
                .min_w_0()
                .child(icon("monitor", 14.0, theme.muted))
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
                                .child(SharedString::from(host.label.clone())),
                        )
                        .child(
                            div()
                                .text_size(em(11.0))
                                .text_color(theme.subtle)
                                .child(SharedString::from(subtitle)),
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(em(6.0))
                .child(
                    btn_primary(theme)
                        .id(SharedString::from(format!("rc-saved-conn-{}", host.id)))
                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                            this.connect_saved_remote_host(&host_connect, cx);
                        }))
                        .child("Verbinden"),
                )
                .child(
                    icon_btn_danger(theme, 26.0)
                        .id(SharedString::from(format!("rc-saved-rm-{}", host.id)))
                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                            this.remote_client.remove_saved_host(&rm_id);
                            cx.notify();
                        }))
                        .child(icon("trash-2", 13.0, theme.subtle)),
                ),
        )
        .into_any_element()
}

fn render_connected_remote_chats(
    app: &QuorumApp,
    host_name: &str,
    via: &str,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let sessions = app
        .remote_ui
        .client_state
        .as_ref()
        .and_then(|s| s["sessions"].as_array())
        .cloned()
        .unwrap_or_default();
    let selected_id = app.remote_ui.client_session_id.clone().or_else(|| {
        sessions
            .first()
            .and_then(|s| s["id"].as_str().map(ToOwned::to_owned))
    });
    let detail_messages = selected_id
        .as_deref()
        .and_then(|sid| {
            app.remote_ui
                .client_state
                .as_ref()?
                .get("details")?
                .get(sid)
        })
        .and_then(|d| d["messages"].as_array())
        .cloned()
        .unwrap_or_default();
    let selected_running = selected_id.as_deref().is_some_and(|sid| {
        sessions
            .iter()
            .find(|s| s["id"].as_str() == Some(sid))
            .and_then(|s| s["running"].as_bool())
            .unwrap_or(false)
    });
    let stop_sid = selected_id.clone();
    let no_sessions = sessions.is_empty();
    let no_messages = detail_messages.is_empty();

    div()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .child(
            div()
                .w_full()
                .px(em(14.0))
                .py(em(8.0))
                .bg(theme.ok_soft)
                .border_b_1()
                .border_color(with_alpha(theme.ok, 0.28))
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(em(8.0))
                        .child(status_dot(theme.ok, em(8.0)))
                        .child(
                            div()
                                .text_size(em(12.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text)
                                .child(SharedString::from(format!(
                                    "Verbunden mit {host_name} ({via})"
                                ))),
                        ),
                )
                .child(
                    btn_danger(theme)
                        .id("rc-disconnect-btn")
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            this.disconnect_remote_client(cx);
                        }))
                        .child(icon("unplug", 13.0, theme.bad))
                        .child("Trennen"),
                ),
        )
        .child(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .child(
                    div()
                        .id("rc-sessions-col")
                        .w(em(260.0))
                        .h_full()
                        .border_r_1()
                        .border_color(theme.border)
                        .p(em(8.0))
                        .flex()
                        .flex_col()
                        .gap(em(4.0))
                        .overflow_y_scroll()
                        .child(
                            btn_primary(theme)
                                .id("rc-new-remote-chat")
                                .w_full()
                                .on_click(cx.listener(|this, _ev, _win, _cx| {
                                    this.remote_client
                                        .send_command(serde_json::json!({ "kind": "new_session" }));
                                }))
                                .child(icon("plus", 14.0, theme.accent_fg))
                                .child("Neuer Remote-Chat"),
                        )
                        .when(no_sessions, |d| {
                            d.child(
                                div()
                                    .p(em(10.0))
                                    .text_size(em(12.0))
                                    .text_color(theme.subtle)
                                    .child("Noch keine Remote-Chats vorhanden."),
                            )
                        })
                        .children(sessions.into_iter().map(|s| {
                            let id = s["id"].as_str().unwrap_or_default().to_owned();
                            let title = s["title"].as_str().unwrap_or("Chat").to_owned();
                            let prov = s["provider"].as_str().unwrap_or("claude").to_owned();
                            let pinned = s["pinned"].as_bool().unwrap_or(false);
                            let running = s["running"].as_bool().unwrap_or(false);
                            let active = selected_id.as_deref() == Some(id.as_str());
                            let click_id = id.clone();
                            let pin_id = id.clone();
                            let del_id = id.clone();
                            let group_name = SharedString::from(format!("rc-row-{id}"));
                            div()
                                .id(SharedString::from(format!("rc-sess-{id}")))
                                .group(group_name.clone())
                                .w_full()
                                .px(em(8.0))
                                .py(em(6.0))
                                .rounded(theme.radius_sm)
                                .bg(if active {
                                    theme.active
                                } else {
                                    gpui::transparent_black()
                                })
                                .hover(|st| st.bg(theme.hover))
                                .flex()
                                .items_center()
                                .gap(em(6.0))
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    this.remote_ui.client_session_id = Some(click_id.clone());
                                    this.remote_client.send_select_session(&click_id);
                                    cx.notify();
                                }))
                                .child(provider_mark(&prov, 12.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_size(em(12.0))
                                        .text_color(theme.text)
                                        .truncate()
                                        .child(SharedString::from(title)),
                                )
                                .when(running, |row| {
                                    row.child(pulsing_dot(
                                        SharedString::from(format!("rc-run-{id}")),
                                        theme.accent,
                                        em(6.5),
                                    ))
                                })
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(em(2.0))
                                        .opacity(if pinned { 1.0 } else { 0.0 })
                                        .group_hover(group_name, |s| s.opacity(1.0))
                                        .child(
                                            icon_btn(theme, 20.0)
                                                .id(SharedString::from(format!("rc-pin-{id}")))
                                                .on_click(cx.listener(
                                                    move |this, _ev, _win, cx| {
                                                        cx.stop_propagation();
                                                        this.send_remote_pin(&pin_id);
                                                    },
                                                ))
                                                .child(icon(
                                                    "pin",
                                                    11.0,
                                                    if pinned { theme.accent } else { theme.subtle },
                                                )),
                                        )
                                        .child(
                                            icon_btn_danger(theme, 20.0)
                                                .id(SharedString::from(format!("rc-del-{id}")))
                                                .on_click(cx.listener(
                                                    move |this, _ev, _win, cx| {
                                                        cx.stop_propagation();
                                                        this.send_remote_delete(&del_id);
                                                        cx.notify();
                                                    },
                                                ))
                                                .child(icon_for_danger_btn("trash-2", 11.0, theme)),
                                        ),
                                )
                        })),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .id("rc-messages-scroll")
                                .flex_1()
                                .min_h_0()
                                .p(em(16.0))
                                .overflow_y_scroll()
                                .flex()
                                .flex_col()
                                .gap(em(12.0))
                                .when(no_messages, |d| {
                                    d.child(
                                        div()
                                            .flex_1()
                                            .py(em(48.0))
                                            .flex()
                                            .flex_col()
                                            .items_center()
                                            .justify_center()
                                            .gap(em(6.0))
                                            .child(icon("message-circle", 22.0, theme.subtle))
                                            .child(
                                                div()
                                                    .text_size(em(12.5))
                                                    .text_color(theme.subtle)
                                                    .child(
                                                        "Noch keine Nachrichten in diesem Remote-Chat.",
                                                    ),
                                            ),
                                    )
                                })
                                .children(detail_messages.into_iter().enumerate().map(|(mi, msg)| {
                                    let role = msg["role"].as_str().unwrap_or("assistant");
                                    let msg_id = msg["id"].as_str().unwrap_or("");
                                    let text = msg["blocks"]
                                        .as_array()
                                        .map(|arr| {
                                            arr.iter()
                                                .filter_map(|b| b["text"].as_str())
                                                .collect::<Vec<_>>()
                                                .join("\n")
                                        })
                                        .unwrap_or_default();
                                    let body: AnyElement = if role == "user" {
                                        div()
                                            .text_size(em(13.5))
                                            .text_color(theme.text)
                                            .child(SharedString::from(text))
                                            .into_any_element()
                                    } else {
                                        render_markdown(
                                            theme,
                                            app.lang,
                                            &text,
                                            &format!("rc-{msg_id}-{mi}"),
                                            false,
                                        )
                                    };
                                    div()
                                        .w_full()
                                        .flex()
                                        .when(role == "user", |d| d.justify_end())
                                        .child(
                                            div()
                                                .max_w(em(680.0))
                                                .px(em(14.0))
                                                .py(em(10.0))
                                                .rounded(em(14.0))
                                                .bg(theme.surface)
                                                .border_1()
                                                .border_color(theme.border)
                                                .child(body),
                                        )
                                })),
                        )
                        .child(
                            div()
                                .w_full()
                                .p(em(10.0))
                                .border_t_1()
                                .border_color(theme.border)
                                .flex()
                                .items_center()
                                .gap(em(8.0))
                                .child(div().flex_1().child(app.remote_chat_input.clone()))
                                .when(selected_running, |row| {
                                    let stop_target = stop_sid.clone().unwrap_or_default();
                                    row.child(
                                        div()
                                            .id("rc-stop-msg")
                                            .h(em(32.0))
                                            .w(em(40.0))
                                            .rounded_full()
                                            .bg(theme.bad_soft)
                                            .border_1()
                                            .border_color(with_alpha(theme.bad, 0.35))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |this, _ev, _win, _cx| {
                                                if !stop_target.is_empty() {
                                                    this.send_remote_stop(&stop_target);
                                                }
                                            }))
                                            .child(icon("square", 12.5, theme.bad)),
                                    )
                                })
                                .child(
                                    div()
                                        .id("rc-send-msg")
                                        .h(em(32.0))
                                        .w(em(44.0))
                                        .rounded_full()
                                        .bg(theme.accent)
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _ev, _win, cx| {
                                            this.send_remote_chat_prompt(cx);
                                        }))
                                        .child(icon("arrow-up", 16.0, theme.accent_fg)),
                                ),
                        ),
                ),
        )
        .into_any_element()
}

fn render_host_live_panel(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let host = &app.store.remote_host;

    div()
        .id("remote-host-live-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .p(em(24.0))
        .flex()
        .flex_col()
        .items_center()
        .child(
            div()
                .w_full()
                .max_w(em(740.0))
                .flex()
                .flex_col()
                .gap(em(16.0))
                .child(
                    section_card(theme)
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(em(8.0))
                                        .child(status_dot(
                                            if host.listening {
                                                theme.ok
                                            } else {
                                                theme.subtle
                                            },
                                            em(9.0),
                                        ))
                                        .child(
                                            div()
                                                .text_size(em(14.0))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(theme.text)
                                                .child(if host.listening {
                                                    "Remote-Host aktiv"
                                                } else {
                                                    "Remote-Host gestoppt"
                                                }),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(em(6.0))
                                        .when(host.has_password, |d| {
                                            d.child(badge(
                                                theme,
                                                "Passwort aktiv",
                                                theme.ok,
                                                theme.ok_soft,
                                            ))
                                        })
                                        .child(
                                            btn(theme)
                                                .id("remote-open-settings")
                                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                                    this.open_settings(SettingsTab::Remote, cx);
                                                }))
                                                .child(icon("settings-2", 13.0, theme.muted))
                                                .child("Host-Einstellungen"),
                                        )
                                        .child(
                                            icon_btn(theme, 28.0)
                                                .id("host-live-refresh")
                                                .border_1()
                                                .border_color(theme.border)
                                                .bg(theme.surface)
                                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                                    this.refresh_remote_host(cx);
                                                }))
                                                .child(icon("refresh-cw", 13.0, theme.muted)),
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .p(em(12.0))
                                .rounded(theme.radius_sm)
                                .bg(theme.overlay)
                                .border_1()
                                .border_color(theme.border)
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(em(2.0))
                                        .child(field_label(theme, "Aktueller Kopplungscode"))
                                        .child(
                                            div()
                                                .font_family("JetBrains Mono")
                                                .text_size(em(24.0))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(theme.accent)
                                                .child(SharedString::from(
                                                    if host.pairing_code.is_empty() {
                                                        "------".to_owned()
                                                    } else {
                                                        host.pairing_code.clone()
                                                    },
                                                )),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(em(6.0))
                                        .when(!host.pairing_code.is_empty(), |row| {
                                            let code_copy = host.pairing_code.clone();
                                            row.child(
                                                btn(theme)
                                                    .id("host-copy-code")
                                                    .on_click(cx.listener(
                                                        move |this, _ev, _win, cx| {
                                                            cx.write_to_clipboard(
                                                                ClipboardItem::new_string(
                                                                    code_copy.clone(),
                                                                ),
                                                            );
                                                            this.set_toast_tone(
                                                                "Kopplungscode kopiert.",
                                                                ToastTone::Ok,
                                                                cx,
                                                            );
                                                        },
                                                    ))
                                                    .child(icon("copy", 13.0, theme.muted))
                                                    .child("Kopieren"),
                                            )
                                        })
                                        .child(
                                            btn(theme)
                                                .id("host-regen-code")
                                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                                    this.regenerate_remote_code(cx);
                                                }))
                                                .child(icon("refresh-cw", 13.0, theme.muted))
                                                .child("Neuer Code"),
                                        ),
                                ),
                        )
                        .when_some(host.error.clone(), |d, err| {
                            d.child(
                                div()
                                    .w_full()
                                    .px(em(10.0))
                                    .py(em(8.0))
                                    .rounded(theme.radius_sm)
                                    .bg(theme.bad_soft)
                                    .border_1()
                                    .border_color(with_alpha(theme.bad, 0.35))
                                    .flex()
                                    .items_center()
                                    .gap(em(8.0))
                                    .child(icon("circle-alert", 13.5, theme.bad))
                                    .child(
                                        div()
                                            .text_size(em(12.0))
                                            .text_color(theme.bad)
                                            .child(SharedString::from(err)),
                                    ),
                            )
                        })
                        .when(host.relay_enabled, |d| {
                            let relay_code = host.relay_code.clone();
                            let relay_err = host.relay_error.clone();
                            d.child(
                                div()
                                    .w_full()
                                    .px(em(10.0))
                                    .py(em(8.0))
                                    .rounded(theme.radius_sm)
                                    .bg(theme.overlay)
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
                                            .child(status_dot(
                                                if host.relay_connected {
                                                    theme.ok
                                                } else {
                                                    theme.warn
                                                },
                                                em(7.5),
                                            ))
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
                                                            .child(if host.relay_connected {
                                                                "Relay verbunden"
                                                            } else {
                                                                "Relay wird verbunden …"
                                                            }),
                                                    )
                                                    .when_some(relay_err, |col, err| {
                                                        col.child(
                                                            div()
                                                                .text_size(em(11.0))
                                                                .text_color(theme.bad)
                                                                .child(SharedString::from(err)),
                                                        )
                                                    }),
                                            ),
                                    )
                                    .when(!relay_code.is_empty(), |row| {
                                        let rc_copy = relay_code.clone();
                                        row.child(
                                            btn(theme)
                                                .id("host-copy-relay")
                                                .on_click(cx.listener(
                                                    move |this, _ev, _win, cx| {
                                                        cx.write_to_clipboard(
                                                            ClipboardItem::new_string(
                                                                rc_copy.clone(),
                                                            ),
                                                        );
                                                        this.set_toast_tone(
                                                            "Relay-Code kopiert.",
                                                            ToastTone::Ok,
                                                            cx,
                                                        );
                                                    },
                                                ))
                                                .child(icon("copy", 12.0, theme.muted))
                                                .child(SharedString::from(relay_code)),
                                        )
                                    }),
                            )
                        })
                        .when(!host.addresses.is_empty(), |d| {
                            d.child(div().flex().flex_wrap().gap(em(6.0)).children(
                                host.addresses.iter().enumerate().map(|(i, ip)| {
                                    let addr = format!("{ip}:{}", host.port);
                                    let copy_addr = addr.clone();
                                    div()
                                        .id(SharedString::from(format!("host-ip-{i}")))
                                        .px(em(8.0))
                                        .py(em(3.0))
                                        .rounded_full()
                                        .bg(theme.overlay)
                                        .border_1()
                                        .border_color(theme.border)
                                        .hover(|s| {
                                            s.bg(theme.hover).border_color(theme.border_strong)
                                        })
                                        .cursor_pointer()
                                        .tooltip(simple_tooltip(
                                            *theme,
                                            "Klicken zum Kopieren",
                                            None,
                                        ))
                                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                                            cx.write_to_clipboard(ClipboardItem::new_string(
                                                copy_addr.clone(),
                                            ));
                                            this.set_toast_tone(
                                                format!("Adresse kopiert: {copy_addr}"),
                                                ToastTone::Ok,
                                                cx,
                                            );
                                        }))
                                        .flex()
                                        .items_center()
                                        .gap(em(5.0))
                                        .font_family("JetBrains Mono")
                                        .text_size(em(11.0))
                                        .text_color(theme.text)
                                        .child(SharedString::from(addr))
                                        .child(icon("copy", 10.5, theme.subtle))
                                }),
                            ))
                        }),
                )
                .when(!host.pending_pairs.is_empty(), |d| {
                    d.child(
                        section_card(theme)
                            .child(
                                div()
                                    .text_size(em(13.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.warn)
                                    .child("Offene Kopplungsanfragen"),
                            )
                            .children(host.pending_pairs.iter().map(|req| {
                                let rid_ok = req.request_id.clone();
                                let rid_no = req.request_id.clone();
                                div()
                                    .w_full()
                                    .p(em(10.0))
                                    .rounded(theme.radius_sm)
                                    .bg(theme.warn_soft)
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .child(
                                                div()
                                                    .text_size(em(13.0))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(theme.text)
                                                    .child(SharedString::from(
                                                        req.device_name.clone(),
                                                    )),
                                            )
                                            .child(
                                                div()
                                                    .font_family("JetBrains Mono")
                                                    .text_size(em(12.0))
                                                    .text_color(theme.warn)
                                                    .child(SharedString::from(format!(
                                                        "Code: {} · via {}",
                                                        req.confirm_code, req.via
                                                    ))),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .gap(em(6.0))
                                            .child(
                                                btn_primary(theme)
                                                    .id(SharedString::from(format!(
                                                        "pair-ok-{}",
                                                        req.request_id
                                                    )))
                                                    .on_click(cx.listener(
                                                        move |this, _ev, _win, cx| {
                                                            this.respond_remote_pair(
                                                                &rid_ok, true, cx,
                                                            );
                                                        },
                                                    ))
                                                    .child("Zulassen"),
                                            )
                                            .child(
                                                btn_danger(theme)
                                                    .id(SharedString::from(format!(
                                                        "pair-no-{}",
                                                        req.request_id
                                                    )))
                                                    .on_click(cx.listener(
                                                        move |this, _ev, _win, cx| {
                                                            this.respond_remote_pair(
                                                                &rid_no, false, cx,
                                                            );
                                                        },
                                                    ))
                                                    .child("Ablehnen"),
                                            ),
                                    )
                            })),
                    )
                })
                .child(
                    section_card(theme)
                        .child(
                            div()
                                .text_size(em(13.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text)
                                .child(SharedString::from(format!(
                                    "Aktive Verbindungen ({})",
                                    host.clients.len()
                                ))),
                        )
                        .when(host.clients.is_empty(), |d| {
                            d.child(
                                div()
                                    .text_size(em(12.0))
                                    .text_color(theme.subtle)
                                    .child("Derzeit kein Remote-Gerät verbunden."),
                            )
                        })
                        .children(host.clients.iter().map(|c| {
                            div()
                                .w_full()
                                .px(em(10.0))
                                .py(em(7.0))
                                .rounded(theme.radius_sm)
                                .bg(theme.overlay)
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(em(8.0))
                                        .child(icon("smartphone", 13.5, theme.ok))
                                        .child(
                                            div()
                                                .text_size(em(12.5))
                                                .text_color(theme.text)
                                                .child(SharedString::from(c.device_name.clone())),
                                        ),
                                )
                                .child(badge(theme, c.via.clone(), theme.ok, theme.ok_soft))
                        })),
                ),
        )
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

fn field_label(theme: &crate::theme::Theme, text: &'static str) -> AnyElement {
    div()
        .text_size(em(11.0))
        .text_color(theme.subtle)
        .child(text)
        .into_any_element()
}
