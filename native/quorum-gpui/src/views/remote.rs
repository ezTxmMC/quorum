use crate::app::QuorumApp;
use crate::i18n::tr;
use crate::state::catalog::provider_meta;
use crate::state::remote_client::{RemoteClientMode, RemoteClientStatus, SavedRemoteHost};
use crate::state::store::{SettingsTab, ToastTone};
use crate::state::usage::fmt_compact_tokens;
use crate::theme::{em, with_alpha};
use crate::ui::brand::provider_mark;
use crate::ui::icons::icon;
use crate::ui::markdown::{cached_image_exists, render_markdown};
use crate::ui::motion::{pop_in, pulsing_dot, spinning_icon, tab_enter};
use crate::ui::primitives::{
    SegmentedOption, badge, btn, btn_danger, btn_ghost, btn_primary, icon_btn, icon_btn_danger,
    icon_for_danger_btn, island_float, section_card, segmented_slider, simple_tooltip, status_dot,
};
use crate::ui::text_input::TextInput;
use gpui::{
    AnyElement, ClipboardItem, Context, Entity, FontWeight, ScrollHandle, SharedString, div, img,
    prelude::*,
};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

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
                        .when(conn_mode == RemoteConnMode::Direct, |d| {
                            d.child(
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
                        })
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
                                            if conn_mode == RemoteConnMode::Relay {
                                                "Host-Passwort (optional bei Relay)"
                                            } else if auth_mode == RemoteAuthMode::Password {
                                                "Host-Passwort (Argon2id)"
                                            } else {
                                                "6-stelliger Kopplungscode (optional)"
                                            },
                                        ))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(em(6.0))
                                                .child(div().flex_1().child(
                                                    if conn_mode == RemoteConnMode::Relay
                                                        || auth_mode == RemoteAuthMode::Password
                                                    {
                                                        app.remote_pair_password_input.clone()
                                                    } else {
                                                        app.remote_pair_code_input.clone()
                                                    },
                                                ))
                                                .when(
                                                    conn_mode == RemoteConnMode::Relay
                                                        || auth_mode == RemoteAuthMode::Password,
                                                    |row| {
                                                        let visible =
                                                            app.provider_ui.remote_password_visible;
                                                        row.child(
                                                            icon_btn(theme, 30.0)
                                                                .id("rc-pw-eye")
                                                                .border_1()
                                                                .border_color(theme.border)
                                                                .bg(theme.surface)
                                                                .tooltip(simple_tooltip(
                                                                    *theme,
                                                                    if visible {
                                                                        "Passwort verbergen"
                                                                    } else {
                                                                        "Passwort anzeigen"
                                                                    },
                                                                    None,
                                                                ))
                                                                .on_click(cx.listener(
                                                                    |this, _ev, _win, cx| {
                                                                        this.toggle_remote_pair_password_visibility(cx);
                                                                    },
                                                                ))
                                                                .child(icon(
                                                                    if visible {
                                                                        "eye-off"
                                                                    } else {
                                                                        "eye"
                                                                    },
                                                                    13.5,
                                                                    theme.muted,
                                                                )),
                                                        )
                                                    },
                                                ),
                                        ),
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
    let host_edit = host.clone();
    let paired = host.token.as_deref().is_some_and(|t| !t.is_empty());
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
                                .flex()
                                .items_center()
                                .gap(em(6.0))
                                .child(
                                    div()
                                        .text_size(em(12.5))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(theme.text)
                                        .truncate()
                                        .child(SharedString::from(host.label.clone())),
                                )
                                .when(paired, |r| {
                                    r.child(badge(theme, "Gekoppelt", theme.ok, theme.ok_soft))
                                }),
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
                    icon_btn(theme, 26.0)
                        .id(SharedString::from(format!("rc-saved-edit-{}", host.id)))
                        .tooltip(simple_tooltip(*theme, "In Formular bearbeiten", None))
                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                            this.edit_saved_remote_host(&host_edit, cx);
                        }))
                        .child(icon("pencil", 12.5, theme.muted)),
                )
                .child(
                    btn_primary(theme)
                        .id(SharedString::from(format!("rc-saved-conn-{}", host.id)))
                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                            this.connect_saved_remote_host(&host_connect, cx);
                        }))
                        .child(tr(app.lang, "Verbinden")),
                )
                .child(
                    icon_btn_danger(theme, 26.0)
                        .id(SharedString::from(format!("rc-saved-rm-{}", host.id)))
                        .tooltip(simple_tooltip(*theme, tr(app.lang, "Entfernen"), None))
                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                            this.remote_client.remove_saved_host(&rm_id);
                            cx.notify();
                        }))
                        .child(icon_for_danger_btn("trash-2", 13.0, theme)),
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
    let selected_session = selected_id.as_deref().and_then(|sid| {
        sessions
            .iter()
            .find(|s| s["id"].as_str() == Some(sid))
            .cloned()
    });
    let selected_detail = app.remote_ui.client_state.as_ref().and_then(|state| {
        let projected = state.get("selectedDetail").filter(|d| d.is_object());
        if let Some(detail) = projected {
            let matches_selected = selected_id
                .as_deref()
                .is_none_or(|sid| detail["id"].as_str() == Some(sid));
            if matches_selected {
                return Some(detail);
            }
        }
        selected_id
            .as_deref()
            .and_then(|sid| state.get("details")?.get(sid))
    });
    let detail_messages = selected_detail
        .and_then(|d| d["messages"].as_array())
        .cloned()
        .unwrap_or_default();
    let detail_queued = selected_detail
        .and_then(|d| d["queued"].as_array())
        .cloned()
        .unwrap_or_default();
    let detail_banner = selected_detail
        .and_then(|d| d.get("banner"))
        .filter(|b| b.is_object())
        .cloned();
    let selected_running = selected_session
        .as_ref()
        .and_then(|s| s["running"].as_bool())
        .unwrap_or(false);
    let selected_compacting = selected_session
        .as_ref()
        .and_then(|s| s["compacting"].as_bool())
        .unwrap_or(false);
    let stop_sid = selected_id.clone();
    let query = app
        .remote_ui
        .sidebar_search
        .read(cx)
        .text()
        .trim()
        .to_lowercase();
    let filtered: Vec<Value> = sessions
        .into_iter()
        .filter(|s| {
            if query.is_empty() {
                return true;
            }
            let title = s["title"].as_str().unwrap_or_default().to_lowercase();
            let cwd = s["cwd"].as_str().unwrap_or_default().to_lowercase();
            let prov = s["provider"].as_str().unwrap_or_default().to_lowercase();
            title.contains(&query) || cwd.contains(&query) || prov.contains(&query)
        })
        .collect();
    let pinned_list: Vec<Value> = filtered
        .iter()
        .filter(|s| s["pinned"].as_bool().unwrap_or(false))
        .cloned()
        .collect();
    let mut grouped_projects: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    for s in filtered
        .iter()
        .filter(|s| !s["pinned"].as_bool().unwrap_or(false))
    {
        let cwd = s["cwd"].as_str().unwrap_or_default().trim();
        let proj = if cwd.is_empty() {
            "Ohne Ordner".to_owned()
        } else {
            Path::new(cwd)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(cwd)
                .to_owned()
        };
        grouped_projects.entry(proj).or_default().push(s.clone());
    }
    let no_sessions = filtered.is_empty();
    let no_messages = detail_messages.is_empty();
    let host_limits_text = app
        .remote_ui
        .client_state
        .as_ref()
        .and_then(|st| st.get("limits").or_else(|| st.get("usage")))
        .and_then(|lim| {
            if let Some(arr) = lim["meters"].as_array() {
                let parts: Vec<String> = arr
                    .iter()
                    .take(2)
                    .filter_map(|m| {
                        let lbl = m["label"].as_str()?;
                        let pct = m["percent"].as_f64()?;
                        Some(format!("{lbl} {pct:.0}%"))
                    })
                    .collect();
                return (!parts.is_empty()).then(|| parts.join(" · "));
            }
            None
        });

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
                        )
                        .when_some(host_limits_text, |row, lim_txt| {
                            row.child(badge(theme, lim_txt, theme.muted, theme.surface))
                        }),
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
                        .w(em(268.0))
                        .h_full()
                        .border_r_1()
                        .border_color(theme.border)
                        .p(em(8.0))
                        .flex()
                        .flex_col()
                        .gap(em(6.0))
                        .overflow_y_scroll()
                        .child(
                            btn_primary(theme)
                                .id("rc-new-remote-chat")
                                .w_full()
                                .on_click(cx.listener(|this, _ev, _win, _cx| {
                                    this.send_remote_new_session();
                                }))
                                .child(icon("plus", 14.0, theme.accent_fg))
                                .child("Neuer Remote-Chat"),
                        )
                        .child(app.remote_ui.sidebar_search.clone())
                        .when(no_sessions, |d| {
                            d.child(
                                div()
                                    .p(em(10.0))
                                    .text_size(em(12.0))
                                    .text_color(theme.subtle)
                                    .child(if query.is_empty() {
                                        "Noch keine Remote-Chats vorhanden."
                                    } else {
                                        "Keine Treffer."
                                    }),
                            )
                        })
                        .when(!pinned_list.is_empty(), |col| {
                            col.child(
                                div()
                                    .px(em(6.0))
                                    .pt(em(4.0))
                                    .text_size(em(10.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.subtle)
                                    .child("ANGEHEFTET"),
                            )
                            .children(pinned_list.into_iter().map(|s| {
                                render_remote_session_row(app, s, selected_id.as_deref(), cx)
                            }))
                        })
                        .children(grouped_projects.into_iter().map(|(proj, list)| {
                            div()
                                .flex()
                                .flex_col()
                                .gap(em(2.0))
                                .child(
                                    div()
                                        .px(em(6.0))
                                        .pt(em(6.0))
                                        .text_size(em(10.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.subtle)
                                        .truncate()
                                        .child(SharedString::from(proj)),
                                )
                                .children(list.into_iter().map(|s| {
                                    render_remote_session_row(app, s, selected_id.as_deref(), cx)
                                }))
                        })),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .flex()
                        .flex_col()
                        .when_some(selected_session.clone(), |col, sess| {
                            col.child(render_remote_chat_header(
                                app,
                                &sess,
                                selected_running,
                                selected_compacting,
                                cx,
                            ))
                            .when_some(detail_banner.clone(), |col2, banner| {
                                let b_sid = selected_id.clone().unwrap_or_default();
                                let b_text = banner["text"]
                                    .as_str()
                                    .or_else(|| banner["message"].as_str())
                                    .unwrap_or_default()
                                    .to_owned();
                                let b_tone = banner["tone"].as_str().unwrap_or("info");
                                let (fg, bg) = match b_tone {
                                    "bad" | "error" => (theme.bad, theme.bad_soft),
                                    "warn" | "warning" => (theme.warn, theme.warn_soft),
                                    "ok" => (theme.ok, theme.ok_soft),
                                    _ => (theme.accent, theme.accent_soft),
                                };
                                col2.child(
                                    div()
                                        .w_full()
                                        .px(em(14.0))
                                        .py(em(7.0))
                                        .bg(bg)
                                        .border_b_1()
                                        .border_color(with_alpha(fg, 0.3))
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap(em(8.0))
                                        .child(
                                            div()
                                                .text_size(em(12.0))
                                                .text_color(fg)
                                                .child(SharedString::from(b_text)),
                                        )
                                        .child(
                                            icon_btn(theme, 22.0)
                                                .id("rc-banner-dismiss")
                                                .on_click(cx.listener(move |this, _ev, _win, _cx| {
                                                    if !b_sid.is_empty() {
                                                        this.send_remote_dismiss_banner(&b_sid);
                                                    }
                                                }))
                                                .child(icon("x", 12.0, fg)),
                                        ),
                                )
                            })
                            .when(sess["goal"].is_object(), |col2| {
                                col2.child(render_remote_goal_banner(app, &sess, cx))
                            })
                        })
                        .child(
                            div()
                                .id("rc-messages-scroll")
                                .track_scroll(&app.remote_ui.messages_scroll)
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
                                    render_remote_message(app, &msg, mi, cx)
                                })),
                        )
                        .when(!detail_queued.is_empty(), |col| {
                            let q_sid = selected_id.clone().unwrap_or_default();
                            col.child(render_remote_queue_strip(
                                app,
                                &q_sid,
                                &detail_queued,
                                cx,
                            ))
                        })
                        .when_some(selected_session.clone(), |col, sess| {
                            col.child(render_remote_composer_controls(app, &sess, cx))
                        })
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

fn render_remote_session_row(
    app: &QuorumApp,
    s: Value,
    selected_id: Option<&str>,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let id = s["id"].as_str().unwrap_or_default().to_owned();
    let title = s["title"].as_str().unwrap_or("Chat").to_owned();
    let prov = s["provider"].as_str().unwrap_or("claude").to_owned();
    let pinned = s["pinned"].as_bool().unwrap_or(false);
    let running = s["running"].as_bool().unwrap_or(false);
    let goal_active = s["goal"]["status"].as_str() == Some("active");
    let active = selected_id == Some(id.as_str());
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
            this.remote_ui.cwd_editing = false;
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
        .when(goal_active, |row| {
            row.child(icon("flag", 11.0, theme.accent))
        })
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
                .group_hover(group_name, |st| st.opacity(1.0))
                .child(
                    icon_btn(theme, 20.0)
                        .id(SharedString::from(format!("rc-pin-{id}")))
                        .tooltip(simple_tooltip(
                            *theme,
                            if pinned {
                                tr(app.lang, "Lösen")
                            } else {
                                tr(app.lang, "Anheften")
                            },
                            None,
                        ))
                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                            cx.stop_propagation();
                            this.send_remote_pin(&pin_id, !pinned);
                        }))
                        .child(icon(
                            if pinned { "pin-off" } else { "pin" },
                            11.0,
                            if pinned { theme.accent } else { theme.subtle },
                        )),
                )
                .child(
                    icon_btn_danger(theme, 20.0)
                        .id(SharedString::from(format!("rc-del-{id}")))
                        .tooltip(simple_tooltip(*theme, tr(app.lang, "Löschen"), None))
                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                            cx.stop_propagation();
                            this.send_remote_delete(&del_id);
                            cx.notify();
                        }))
                        .child(icon_for_danger_btn("trash-2", 11.0, theme)),
                ),
        )
        .into_any_element()
}

fn render_remote_composer_controls(
    app: &QuorumApp,
    sess: &Value,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let sid = sess["id"].as_str().unwrap_or_default().to_owned();
    let cur_prov = sess["provider"].as_str().unwrap_or("claude").to_owned();
    let cur_chat_mode = sess["chatMode"]
        .as_str()
        .or_else(|| sess["options"]["chatMode"].as_str())
        .unwrap_or("coding");
    let cur_perm = sess["permissionMode"]
        .as_str()
        .or_else(|| sess["mode"].as_str())
        .unwrap_or("default");
    let cur_effort = sess["effort"]
        .as_str()
        .or_else(|| sess["options"]["effort"].as_str())
        .unwrap_or("medium");
    let cur_speed = sess["speed"]
        .as_str()
        .or_else(|| sess["options"]["speed"].as_str())
        .unwrap_or("normal");
    let cur_ultra = sess["ultracode"]
        .as_bool()
        .or_else(|| sess["options"]["ultracode"].as_bool())
        .unwrap_or(false);

    let provs = [
        "claude",
        "codex",
        "antigravity",
        "kimi",
        "opencode",
        "ollama",
    ];
    let next_prov = provs
        .iter()
        .position(|p| *p == cur_prov.as_str())
        .map(|i| provs[(i + 1) % provs.len()])
        .unwrap_or("claude");
    let modes = ["coding", "text", "image", "model"];
    let next_mode = modes
        .iter()
        .position(|m| *m == cur_chat_mode)
        .map(|i| modes[(i + 1) % modes.len()])
        .unwrap_or("coding");
    let perms = ["default", "plan", "auto", "yolo"];
    let next_perm = perms
        .iter()
        .position(|p| *p == cur_perm)
        .map(|i| perms[(i + 1) % perms.len()])
        .unwrap_or("default");
    let efforts = ["low", "medium", "high", "max"];
    let next_effort = efforts
        .iter()
        .position(|e| *e == cur_effort)
        .map(|i| efforts[(i + 1) % efforts.len()])
        .unwrap_or("medium");
    let next_speed = if cur_speed == "fast" {
        "normal"
    } else {
        "fast"
    };

    let sid_p = sid.clone();
    let sid_m = sid.clone();
    let sid_pm = sid.clone();
    let sid_e = sid.clone();
    let sid_s = sid.clone();
    let sid_u = sid;

    div()
        .w_full()
        .px(em(10.0))
        .py(em(5.0))
        .border_t_1()
        .border_color(with_alpha(theme.border, 0.7))
        .bg(with_alpha(theme.surface, 0.6))
        .flex()
        .flex_wrap()
        .items_center()
        .gap(em(5.0))
        .child(
            btn(theme)
                .id("rc-ctl-prov")
                .px(em(7.0))
                .py(em(2.0))
                .text_size(em(11.0))
                .tooltip(simple_tooltip(*theme, "Anbieter auf Host wechseln", None))
                .on_click(cx.listener(move |this, _ev, _win, _cx| {
                    this.send_remote_set_model(&sid_p, next_prov, "");
                }))
                .child(provider_mark(&cur_prov, 11.0))
                .child(provider_meta(&cur_prov).name),
        )
        .child(
            btn(theme)
                .id("rc-ctl-mode")
                .px(em(7.0))
                .py(em(2.0))
                .text_size(em(11.0))
                .tooltip(simple_tooltip(*theme, "Chat-Modus umschalten", None))
                .on_click(cx.listener(move |this, _ev, _win, _cx| {
                    this.send_remote_set_chat_mode(&sid_m, next_mode);
                }))
                .child(SharedString::from(format!("Modus: {cur_chat_mode}"))),
        )
        .child(
            btn(theme)
                .id("rc-ctl-perm")
                .px(em(7.0))
                .py(em(2.0))
                .text_size(em(11.0))
                .tooltip(simple_tooltip(
                    *theme,
                    "Berechtigungsmodus umschalten",
                    None,
                ))
                .on_click(cx.listener(move |this, _ev, _win, _cx| {
                    this.send_remote_set_permission_mode(&sid_pm, next_perm);
                }))
                .child(SharedString::from(format!("Rechte: {cur_perm}"))),
        )
        .child(
            btn(theme)
                .id("rc-ctl-effort")
                .px(em(7.0))
                .py(em(2.0))
                .text_size(em(11.0))
                .tooltip(simple_tooltip(*theme, "Denktiefe umschalten", None))
                .on_click(cx.listener(move |this, _ev, _win, _cx| {
                    this.send_remote_set_effort(&sid_e, next_effort);
                }))
                .child(SharedString::from(format!("Effort: {cur_effort}"))),
        )
        .child(
            btn(theme)
                .id("rc-ctl-speed")
                .px(em(7.0))
                .py(em(2.0))
                .text_size(em(11.0))
                .bg(if cur_speed == "fast" {
                    theme.accent_soft
                } else {
                    theme.surface
                })
                .text_color(if cur_speed == "fast" {
                    theme.accent
                } else {
                    theme.muted
                })
                .tooltip(simple_tooltip(*theme, "Tempo umschalten", None))
                .on_click(cx.listener(move |this, _ev, _win, _cx| {
                    this.send_remote_set_speed(&sid_s, next_speed);
                }))
                .child(if cur_speed == "fast" {
                    "Fast ⚡"
                } else {
                    "Normal"
                }),
        )
        .child(
            btn(theme)
                .id("rc-ctl-ultra")
                .px(em(7.0))
                .py(em(2.0))
                .text_size(em(11.0))
                .bg(if cur_ultra {
                    theme.accent_soft
                } else {
                    theme.surface
                })
                .text_color(if cur_ultra { theme.accent } else { theme.muted })
                .tooltip(simple_tooltip(*theme, "Ultracode umschalten", None))
                .on_click(cx.listener(move |this, _ev, _win, _cx| {
                    this.send_remote_set_ultracode(&sid_u, !cur_ultra);
                }))
                .child("Ultracode"),
        )
        .into_any_element()
}

fn render_remote_chat_header(
    app: &QuorumApp,
    sess: &serde_json::Value,
    running: bool,
    compacting: bool,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let sid = sess["id"].as_str().unwrap_or_default().to_owned();
    let title = sess["title"].as_str().unwrap_or("Chat").to_owned();
    let prov = sess["provider"].as_str().unwrap_or("claude").to_owned();
    let model_label = sess["modelLabel"]
        .as_str()
        .or_else(|| sess["model"].as_str())
        .unwrap_or(&prov)
        .to_owned();
    let effort = sess["effort"]
        .as_str()
        .filter(|e| !e.is_empty())
        .map(ToOwned::to_owned);
    let cwd = sess["cwd"].as_str().unwrap_or_default().trim().to_owned();
    let has_cwd = !cwd.is_empty();
    let cwd_short = if cwd.is_empty() {
        "Ordner setzen".to_owned()
    } else {
        Path::new(&cwd)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&cwd)
            .to_owned()
    };
    let cwd_for_edit = cwd.clone();
    let cwd_sid = sid.clone();
    let fork_id = sid.clone();
    let zip_id = sid.clone();
    let compact_id = sid;

    div()
        .w_full()
        .flex()
        .flex_col()
        .border_b_1()
        .border_color(theme.border)
        .bg(theme.surface)
        .child(
            div()
                .w_full()
                .px(em(14.0))
                .py(em(8.0))
                .flex()
                .items_center()
                .justify_between()
                .gap(em(10.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(em(8.0))
                        .min_w_0()
                        .flex_1()
                        .child(provider_mark(&prov, 14.0))
                        .child(
                            div()
                                .text_size(em(13.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text)
                                .truncate()
                                .child(SharedString::from(title)),
                        )
                        .child(badge(theme, model_label, theme.muted, theme.overlay))
                        .when_some(effort, |row, eff| {
                            row.child(badge(theme, eff, theme.accent, theme.accent_soft))
                        })
                        .when(running, |row| {
                            row.child(badge(theme, "Läuft", theme.accent, theme.accent_soft))
                        })
                        .when(compacting, |row| {
                            row.child(badge(theme, "Kompaktiert …", theme.warn, theme.warn_soft))
                        })
                        .child(
                            btn_ghost(theme)
                                .id("rc-hdr-cwd-btn")
                                .px(em(7.0))
                                .py(em(2.0))
                                .text_size(em(11.0))
                                .tooltip(simple_tooltip(
                                    *theme,
                                    if cwd.is_empty() {
                                        "Arbeitsordner auf Host festlegen".to_owned()
                                    } else {
                                        format!("{cwd} (klicken zum Ändern)")
                                    },
                                    None,
                                ))
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    this.remote_ui.cwd_editing = !this.remote_ui.cwd_editing;
                                    if this.remote_ui.cwd_editing {
                                        this.remote_ui.cwd_input.update(cx, |i, cx| {
                                            i.set_text(cwd_for_edit.clone(), cx)
                                        });
                                    }
                                    cx.notify();
                                }))
                                .child(icon("folder", 11.5, theme.subtle))
                                .child(SharedString::from(cwd_short)),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(em(4.0))
                        .child(
                            icon_btn(theme, 26.0)
                                .id("rc-hdr-fork")
                                .tooltip(simple_tooltip(*theme, "Chat duplizieren (Fork)", None))
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    this.send_remote_duplicate(&fork_id);
                                    this.set_toast_tone(
                                        "Remote-Chat dupliziert.",
                                        ToastTone::Ok,
                                        cx,
                                    );
                                }))
                                .child(icon("git-branch", 13.0, theme.muted)),
                        )
                        .when(has_cwd, |row| {
                            row.child(
                                icon_btn(theme, 26.0)
                                    .id("rc-hdr-zip")
                                    .tooltip(simple_tooltip(
                                        *theme,
                                        "Workspace als Sandbox-ZIP auf Host erstellen",
                                        None,
                                    ))
                                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                                        this.send_remote_export_zip(&zip_id);
                                        this.set_toast_tone(
                                            "Sandbox-ZIP auf Host gestartet.",
                                            ToastTone::Info,
                                            cx,
                                        );
                                    }))
                                    .child(icon("folder-archive", 13.0, theme.muted)),
                            )
                        })
                        .child(
                            icon_btn(theme, 26.0)
                                .id("rc-hdr-compact")
                                .tooltip(simple_tooltip(*theme, "Verlauf kompaktieren", None))
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    this.send_remote_compact(&compact_id);
                                    this.set_toast_tone(
                                        "Kompaktierung auf Host gestartet.",
                                        ToastTone::Info,
                                        cx,
                                    );
                                }))
                                .child(icon("minimize-2", 13.0, theme.muted)),
                        ),
                ),
        )
        .when(app.remote_ui.cwd_editing, |wrap| {
            wrap.child(
                div()
                    .px(em(14.0))
                    .pb(em(8.0))
                    .flex()
                    .items_center()
                    .gap(em(6.0))
                    .child(div().flex_1().child(app.remote_ui.cwd_input.clone()))
                    .child(
                        btn_primary(theme)
                            .id("rc-cwd-save")
                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                let val = this.remote_ui.cwd_input.read(cx).text().to_owned();
                                this.send_remote_set_cwd(&cwd_sid, &val, cx);
                            }))
                            .child("Übernehmen"),
                    )
                    .child(
                        btn_ghost(theme)
                            .id("rc-cwd-cancel")
                            .on_click(cx.listener(|this, _ev, _win, cx| {
                                this.remote_ui.cwd_editing = false;
                                cx.notify();
                            }))
                            .child("Abbrechen"),
                    ),
            )
        })
        .into_any_element()
}

fn render_remote_goal_banner(
    app: &QuorumApp,
    sess: &serde_json::Value,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let sid = sess["id"].as_str().unwrap_or_default().to_owned();
    let goal = &sess["goal"];
    let status = goal["status"].as_str().unwrap_or("active");
    let objective = goal["objective"].as_str().unwrap_or_default().to_owned();
    let last_note = goal["lastNote"]
        .as_str()
        .filter(|n| !n.is_empty())
        .map(ToOwned::to_owned);
    let iter = goal["iteration"].as_u64().unwrap_or(1);
    let max_iter = goal["maxIterations"].as_u64().unwrap_or(0);
    let round_text = if max_iter > 0 {
        format!("Runde {iter}/{max_iter}")
    } else {
        format!("Runde {iter} · ∞")
    };
    let (status_label, tone_fg, tone_bg) = match status {
        "achieved" => ("Ziel erreicht", theme.ok, theme.ok_soft),
        "stopped" => ("Gestoppt", theme.warn, theme.warn_soft),
        "blocked" => ("Blockiert", theme.warn, theme.warn_soft),
        "max-reached" | "max_reached" => ("Rundenlimit", theme.warn, theme.warn_soft),
        "failed" => ("Fehlgeschlagen", theme.bad, theme.bad_soft),
        _ => ("Ziel aktiv", theme.accent, theme.accent_soft),
    };
    let is_active = status == "active";
    let can_resume = !is_active && status != "achieved";
    let stop_sid = sid.clone();
    let resume_sid = sid.clone();
    let clear_sid = sid;

    div()
        .w_full()
        .px(em(14.0))
        .py(em(8.0))
        .bg(theme.overlay)
        .border_b_1()
        .border_color(with_alpha(tone_fg, 0.3))
        .flex()
        .items_center()
        .justify_between()
        .gap(em(10.0))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(em(3.0))
                .min_w_0()
                .flex_1()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(em(6.0))
                        .child(icon("flag", 12.0, tone_fg))
                        .child(badge(theme, status_label, tone_fg, tone_bg))
                        .child(
                            div()
                                .text_size(em(11.0))
                                .text_color(theme.subtle)
                                .child(SharedString::from(round_text)),
                        ),
                )
                .child(
                    div()
                        .text_size(em(12.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text)
                        .child(SharedString::from(objective)),
                )
                .when_some(last_note, |col, note| {
                    col.child(
                        div()
                            .text_size(em(11.5))
                            .text_color(theme.muted)
                            .child(SharedString::from(note)),
                    )
                }),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(em(6.0))
                .when(is_active, |row| {
                    row.child(
                        btn_danger(theme)
                            .id("rc-goal-stop")
                            .on_click(cx.listener(move |this, _ev, _win, _cx| {
                                this.send_remote_goal_action(&stop_sid, "stop_goal");
                            }))
                            .child(icon("square", 11.0, theme.bad))
                            .child("Stopp"),
                    )
                })
                .when(can_resume, |row| {
                    row.child(
                        btn_primary(theme)
                            .id("rc-goal-resume")
                            .on_click(cx.listener(move |this, _ev, _win, _cx| {
                                this.send_remote_goal_action(&resume_sid, "resume_goal");
                            }))
                            .child(icon("play", 11.0, theme.accent_fg))
                            .child("Weiter"),
                    )
                })
                .child(
                    icon_btn(theme, 24.0)
                        .id("rc-goal-clear")
                        .tooltip(simple_tooltip(*theme, "Ziel entfernen", None))
                        .on_click(cx.listener(move |this, _ev, _win, _cx| {
                            this.send_remote_goal_action(&clear_sid, "clear_goal");
                        }))
                        .child(icon("x", 12.0, theme.muted)),
                ),
        )
        .into_any_element()
}

fn render_remote_message(
    app: &QuorumApp,
    msg: &serde_json::Value,
    mi: usize,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let role = msg["role"].as_str().unwrap_or("assistant");
    let msg_id = msg["id"].as_str().unwrap_or("");
    let blocks = msg["blocks"].as_array();

    if role == "system" {
        let key = format!("rc-sys-{msg_id}-{mi}");
        let expanded = app.remote_ui.expanded_blocks.contains(&key);
        let toggle_key = key.clone();
        let text = blocks
            .map(|arr| {
                arr.iter()
                    .filter_map(|b| b["text"].as_str())
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .unwrap_or_default();
        let comp = msg.get("compaction");
        let title = if let Some(c) = comp.filter(|v| v.is_object()) {
            let n = c["messages"].as_u64().unwrap_or(0);
            format!("Kompaktierte Zusammenfassung ({n} Nachrichten)")
        } else {
            "System-Zusammenfassung".to_owned()
        };
        return div()
            .w_full()
            .px(em(12.0))
            .py(em(8.0))
            .rounded(theme.radius_sm)
            .bg(theme.overlay)
            .border_1()
            .border_color(theme.border)
            .flex()
            .flex_col()
            .gap(em(6.0))
            .child(
                div()
                    .id(SharedString::from(key))
                    .flex()
                    .items_center()
                    .justify_between()
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                        if !this.remote_ui.expanded_blocks.remove(&toggle_key) {
                            this.remote_ui.expanded_blocks.insert(toggle_key.clone());
                        }
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(em(6.0))
                            .child(icon("minimize-2", 12.0, theme.accent))
                            .child(
                                div()
                                    .text_size(em(12.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(theme.muted)
                                    .child(SharedString::from(title)),
                            ),
                    )
                    .child(icon(
                        if expanded {
                            "chevron-up"
                        } else {
                            "chevron-down"
                        },
                        12.0,
                        theme.subtle,
                    )),
            )
            .when(expanded && !text.is_empty(), |col| {
                col.child(render_markdown(
                    theme,
                    app.lang,
                    &text,
                    &format!("rc-sys-md-{msg_id}-{mi}"),
                    false,
                ))
            })
            .into_any_element();
    }

    if role == "user" {
        let text = blocks
            .map(|arr| {
                arr.iter()
                    .filter_map(|b| b["text"].as_str())
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .unwrap_or_default();
        return div()
            .w_full()
            .flex()
            .justify_end()
            .child(
                div()
                    .max_w(em(680.0))
                    .px(em(14.0))
                    .py(em(10.0))
                    .rounded(theme.radius_lg)
                    .bg(theme.overlay)
                    .border_1()
                    .border_color(theme.border_strong)
                    .text_size(em(13.5))
                    .text_color(theme.text)
                    .child(SharedString::from(text)),
            )
            .into_any_element();
    }

    let mut children: Vec<AnyElement> = Vec::new();
    if let Some(arr) = blocks {
        for (bi, block) in arr.iter().enumerate() {
            let kind = block["kind"].as_str().unwrap_or("text");
            let bkey = format!("rc-blk-{msg_id}-{mi}-{bi}");
            let is_open = app.remote_ui.expanded_blocks.contains(&bkey);
            match kind {
                "text" => {
                    if let Some(text) = block["text"].as_str()
                        && !text.is_empty()
                    {
                        children.push(render_markdown(
                            theme,
                            app.lang,
                            text,
                            &format!("rc-{msg_id}-{mi}-{bi}"),
                            false,
                        ));
                    }
                }
                "inject" => {
                    if let Some(text) = block["text"].as_str()
                        && !text.trim().is_empty()
                    {
                        children.push(
                            div()
                                .w_full()
                                .flex()
                                .justify_end()
                                .child(
                                    div()
                                        .max_w(em(560.0))
                                        .px(em(10.0))
                                        .py(em(6.0))
                                        .rounded(theme.radius_sm)
                                        .bg(theme.accent_soft)
                                        .border_1()
                                        .border_color(with_alpha(theme.accent, 0.35))
                                        .flex()
                                        .items_center()
                                        .gap(em(6.0))
                                        .child(badge(theme, "Direkt", theme.accent, theme.surface))
                                        .child(
                                            div()
                                                .text_size(em(12.0))
                                                .text_color(theme.text)
                                                .child(SharedString::from(text.to_owned())),
                                        ),
                                )
                                .into_any_element(),
                        );
                    }
                }
                "image" => {
                    let path = block["path"]
                        .as_str()
                        .filter(|p| cached_image_exists(p))
                        .map(ToOwned::to_owned);
                    let alt = block["alt"]
                        .as_str()
                        .or_else(|| block["prompt"].as_str())
                        .unwrap_or("Bild")
                        .to_owned();
                    children.push(
                        div()
                            .flex()
                            .flex_col()
                            .gap(em(4.0))
                            .when_some(path, |col, p| {
                                col.child(
                                    img(PathBuf::from(p))
                                        .max_w(em(380.0))
                                        .max_h(em(380.0))
                                        .rounded(theme.radius_sm),
                                )
                            })
                            .child(
                                div()
                                    .text_size(em(11.0))
                                    .text_color(theme.subtle)
                                    .child(SharedString::from(format!("🖼 {alt}"))),
                            )
                            .into_any_element(),
                    );
                }
                "thinking" => {
                    if let Some(text) = block["text"].as_str()
                        && !text.trim().is_empty()
                    {
                        let preview: String = text.trim().chars().take(160).collect();
                        let toggle_k = bkey.clone();
                        children.push(
                            div()
                                .rounded(theme.radius_sm)
                                .bg(theme.overlay)
                                .border_1()
                                .border_color(theme.border)
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .id(SharedString::from(bkey))
                                        .px(em(10.0))
                                        .py(em(7.0))
                                        .cursor_pointer()
                                        .flex()
                                        .items_center()
                                        .gap(em(6.0))
                                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                                            if !this.remote_ui.expanded_blocks.remove(&toggle_k) {
                                                this.remote_ui
                                                    .expanded_blocks
                                                    .insert(toggle_k.clone());
                                            }
                                            cx.notify();
                                        }))
                                        .child(icon("sparkles", 12.0, theme.subtle))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .text_size(em(11.5))
                                                .text_color(theme.subtle)
                                                .truncate()
                                                .child(SharedString::from(if is_open {
                                                    "Gedankengang".to_owned()
                                                } else {
                                                    preview
                                                })),
                                        )
                                        .child(icon(
                                            if is_open {
                                                "chevron-up"
                                            } else {
                                                "chevron-down"
                                            },
                                            11.5,
                                            theme.subtle,
                                        )),
                                )
                                .when(is_open, |col| {
                                    col.child(
                                        div()
                                            .px(em(10.0))
                                            .pb(em(8.0))
                                            .text_size(em(11.5))
                                            .text_color(theme.muted)
                                            .child(SharedString::from(text.to_owned())),
                                    )
                                })
                                .into_any_element(),
                        );
                    }
                }
                "tool" => {
                    let name = block["name"].as_str().unwrap_or("Werkzeug");
                    let status = block["status"].as_str().unwrap_or_else(|| {
                        if block["running"].as_bool().unwrap_or(false) {
                            "running"
                        } else if block["isError"].as_bool().unwrap_or(false) {
                            "error"
                        } else {
                            "done"
                        }
                    });
                    let (icon_name, icon_color) = match status {
                        "running" => ("wrench", theme.accent),
                        "error" => ("x", theme.bad),
                        _ => ("check", theme.ok),
                    };
                    let input_str = block
                        .get("input")
                        .filter(|v| !v.is_null())
                        .map(|v| serde_json::to_string_pretty(v).unwrap_or_default())
                        .unwrap_or_default();
                    let output_str = block["output"].as_str().unwrap_or_default().to_owned();
                    let has_body = !input_str.is_empty() || !output_str.is_empty();
                    let toggle_k = bkey.clone();
                    children.push(
                        div()
                            .rounded(theme.radius_sm)
                            .bg(theme.overlay)
                            .border_1()
                            .border_color(theme.border)
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .id(SharedString::from(bkey))
                                    .px(em(10.0))
                                    .py(em(6.0))
                                    .when(has_body, |d| d.cursor_pointer())
                                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                                        if has_body {
                                            if !this.remote_ui.expanded_blocks.remove(&toggle_k) {
                                                this.remote_ui
                                                    .expanded_blocks
                                                    .insert(toggle_k.clone());
                                            }
                                            cx.notify();
                                        }
                                    }))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(em(7.0))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(em(7.0))
                                            .child(icon(icon_name, 12.0, icon_color))
                                            .child(
                                                div()
                                                    .text_size(em(12.0))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(theme.muted)
                                                    .child(SharedString::from(name.to_owned())),
                                            ),
                                    )
                                    .when(has_body, |r| {
                                        r.child(icon(
                                            if is_open {
                                                "chevron-up"
                                            } else {
                                                "chevron-down"
                                            },
                                            11.5,
                                            theme.subtle,
                                        ))
                                    }),
                            )
                            .when(is_open && has_body, |col| {
                                col.child(
                                    div()
                                        .px(em(10.0))
                                        .pb(em(8.0))
                                        .flex()
                                        .flex_col()
                                        .gap(em(4.0))
                                        .font_family("JetBrains Mono")
                                        .text_size(em(11.0))
                                        .text_color(theme.subtle)
                                        .when(!input_str.is_empty(), |c| {
                                            c.child(SharedString::from(input_str))
                                        })
                                        .when(!output_str.is_empty(), |c| {
                                            let cut: String =
                                                output_str.chars().take(1200).collect();
                                            c.child(
                                                div()
                                                    .text_color(theme.muted)
                                                    .child(SharedString::from(cut)),
                                            )
                                        }),
                                )
                            })
                            .into_any_element(),
                    );
                }
                _ => {}
            }
        }
    }

    if let Some(usage) = msg.get("usage").filter(|u| u.is_object()) {
        let inp = usage["inputTokens"].as_u64().unwrap_or(0);
        let out = usage["outputTokens"].as_u64().unwrap_or(0);
        let dur_ms = usage["durationMs"].as_u64().unwrap_or(0);
        let cost = usage["costUsd"].as_f64().unwrap_or(0.0);
        let mut parts = Vec::new();
        if inp > 0 || out > 0 {
            parts.push(format!(
                "{} in · {} out",
                fmt_compact_tokens(inp),
                fmt_compact_tokens(out)
            ));
        }
        if dur_ms > 0 {
            parts.push(format!("{:.1}s", dur_ms as f64 / 1000.0));
        }
        if cost > 0.0 {
            parts.push(format!("${cost:.4}"));
        }
        if !parts.is_empty() {
            children.push(
                div()
                    .pt(em(2.0))
                    .text_size(em(10.5))
                    .text_color(theme.subtle)
                    .child(SharedString::from(parts.join(" · ")))
                    .into_any_element(),
            );
        }
    }

    if let Some(err) = msg["error"].as_str().filter(|e| !e.is_empty()) {
        children.push(
            div()
                .px(em(10.0))
                .py(em(7.0))
                .rounded(theme.radius_sm)
                .bg(theme.bad_soft)
                .border_1()
                .border_color(with_alpha(theme.bad, 0.3))
                .text_size(em(12.0))
                .text_color(theme.bad)
                .child(SharedString::from(err.to_owned()))
                .into_any_element(),
        );
    }

    div()
        .w_full()
        .flex()
        .child(
            div()
                .max_w(em(720.0))
                .px(em(14.0))
                .py(em(10.0))
                .rounded(theme.radius_lg)
                .bg(theme.surface)
                .border_1()
                .border_color(theme.border)
                .flex()
                .flex_col()
                .gap(em(8.0))
                .children(children),
        )
        .into_any_element()
}

fn render_remote_queue_strip(
    app: &QuorumApp,
    sid: &str,
    queued: &[serde_json::Value],
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    div()
        .w_full()
        .px(em(12.0))
        .py(em(8.0))
        .border_t_1()
        .border_color(theme.border)
        .bg(theme.overlay)
        .flex()
        .flex_col()
        .gap(em(4.0))
        .child(
            div()
                .text_size(em(10.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.subtle)
                .child(SharedString::from(format!(
                    "IN DER WARTESCHLANGE ({})",
                    queued.len()
                ))),
        )
        .children(queued.iter().map(|q| {
            let qid = q["id"].as_str().unwrap_or_default().to_owned();
            let qtext = q["text"].as_str().unwrap_or_default().to_owned();
            let send_sid = sid.to_owned();
            let send_qid = qid.clone();
            let drop_sid = sid.to_owned();
            let drop_qid = qid.clone();
            div()
                .w_full()
                .px(em(8.0))
                .py(em(4.0))
                .rounded(theme.radius_sm)
                .bg(theme.surface)
                .flex()
                .items_center()
                .gap(em(6.0))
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
                        .id(SharedString::from(format!("rc-q-send-{qid}")))
                        .tooltip(simple_tooltip(*theme, "Jetzt senden", None))
                        .on_click(cx.listener(move |this, _ev, _win, _cx| {
                            this.send_remote_send_queued_now(&send_sid, &send_qid);
                        }))
                        .child(icon("send", 11.5, theme.accent)),
                )
                .child(
                    icon_btn(theme, 22.0)
                        .id(SharedString::from(format!("rc-q-rm-{qid}")))
                        .tooltip(simple_tooltip(*theme, "Entfernen", None))
                        .on_click(cx.listener(move |this, _ev, _win, _cx| {
                            this.send_remote_unqueue(&drop_sid, &drop_qid);
                        }))
                        .child(icon("x", 11.5, theme.muted)),
                )
        }))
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
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_size(em(13.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.text)
                                        .child("Host-Konfiguration"),
                                )
                                .child({
                                    let enabled =
                                        app.store.data.settings.remote.enabled.unwrap_or(false);
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(em(8.0))
                                        .child(
                                            div()
                                                .text_size(em(12.0))
                                                .text_color(theme.muted)
                                                .child("Remote-Host aktiv"),
                                        )
                                        .child(
                                            btn(theme)
                                                .id("host-inline-enabled")
                                                .px(em(10.0))
                                                .py(em(4.0))
                                                .bg(if enabled {
                                                    theme.ok_soft
                                                } else {
                                                    theme.surface
                                                })
                                                .text_color(if enabled {
                                                    theme.ok
                                                } else {
                                                    theme.muted
                                                })
                                                .on_click(cx.listener(
                                                    move |this, _ev, _win, cx| {
                                                        this.store.data.settings.remote.enabled =
                                                            Some(!enabled);
                                                        this.store.mark_settings_dirty();
                                                        this.apply_remote_host_config(cx);
                                                        cx.notify();
                                                    },
                                                ))
                                                .child(if enabled { "Aktiv" } else { "Aus" }),
                                        )
                                }),
                        )
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .items_end()
                                .gap(em(8.0))
                                .child(
                                    div()
                                        .w(em(110.0))
                                        .flex()
                                        .flex_col()
                                        .gap(em(4.0))
                                        .child(field_label(theme, "Port"))
                                        .child(app.host_port_input.clone()),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .flex()
                                        .flex_col()
                                        .gap(em(4.0))
                                        .child(field_label(theme, "Relay-URL"))
                                        .child(app.host_relay_url_input.clone()),
                                )
                                .child(
                                    div()
                                        .w(em(150.0))
                                        .flex()
                                        .flex_col()
                                        .gap(em(4.0))
                                        .child(field_label(theme, "Relay-Code"))
                                        .child(app.host_relay_code_input.clone()),
                                )
                                .child(
                                    btn_primary(theme)
                                        .id("host-inline-net-save")
                                        .on_click(cx.listener(|this, _ev, _win, cx| {
                                            this.save_remote_network_settings(cx);
                                        }))
                                        .child("Speichern"),
                                ),
                        )
                        .child({
                            let relay_on = app
                                .store
                                .data
                                .settings
                                .remote
                                .relay_enabled
                                .unwrap_or(false);
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_size(em(12.0))
                                        .text_color(theme.muted)
                                        .child("Relay-Server aktivieren (Zugriff über Internet)"),
                                )
                                .child(
                                    btn(theme)
                                        .id("host-inline-relay-toggle")
                                        .px(em(10.0))
                                        .py(em(4.0))
                                        .bg(if relay_on {
                                            theme.accent_soft
                                        } else {
                                            theme.surface
                                        })
                                        .text_color(if relay_on {
                                            theme.accent
                                        } else {
                                            theme.muted
                                        })
                                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                                            this.store.data.settings.remote.relay_enabled =
                                                Some(!relay_on);
                                            this.store.mark_settings_dirty();
                                            this.apply_remote_host_config(cx);
                                            cx.notify();
                                        }))
                                        .child(if relay_on { "Aktiv" } else { "Aus" }),
                                )
                        })
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .items_end()
                                .gap(em(8.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .flex()
                                        .flex_col()
                                        .gap(em(4.0))
                                        .child(field_label(theme, "Host-Passwort (optional)"))
                                        .child(app.host_password_input.clone()),
                                )
                                .child(
                                    btn(theme)
                                        .id("host-inline-pw-save")
                                        .on_click(cx.listener(|this, _ev, _win, cx| {
                                            this.save_remote_password(cx);
                                        }))
                                        .child("Setzen"),
                                )
                                .when(host.has_password, |r| {
                                    r.child(
                                        btn_danger(theme)
                                            .id("host-inline-pw-clear")
                                            .on_click(cx.listener(|this, _ev, _win, cx| {
                                                this.set_remote_host_password(None, cx);
                                            }))
                                            .child("Entfernen"),
                                    )
                                }),
                        ),
                )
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
