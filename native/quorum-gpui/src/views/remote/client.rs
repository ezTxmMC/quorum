use super::chat::render_connected_remote_chats;
use super::{RemoteAuthMode, RemoteConnMode, field_label};
use crate::app::QuorumApp;
use crate::i18n::tr;
use crate::state::remote_client::{RemoteClientMode, RemoteClientStatus, SavedRemoteHost};
use crate::theme::{em, with_alpha};
use crate::ui::icons::icon;
use crate::ui::motion::spinning_icon;
use crate::ui::primitives::{
    SegmentedOption, badge, btn, btn_ghost, btn_primary, icon_btn, icon_btn_danger,
    icon_for_danger_btn, section_card, segmented_slider, simple_tooltip,
};
use gpui::{AnyElement, Context, FontWeight, SharedString, div, prelude::*};

pub(super) fn render_client_workspace(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    if let RemoteClientStatus::Connected { host_name, via } = &app.remote_ui.client_status {
        return render_connected_remote_chats(app, host_name, via, cx);
    }

    let theme = &app.theme;
    let lang = app.lang;
    let conn_mode = app.remote_ui.conn_mode;
    let auth_mode = app.remote_ui.auth_mode;
    let saved = app.remote_client.saved_hosts.clone();

    crate::ui::motion::smooth_scroll_y("remote-client-setup-scroll")
        .flex_1()
        .min_h_0()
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
                                    .iter()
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
        RemoteClientStatus::Connecting { label, detail } => div()
            .w_full()
            .p(em(12.0))
            .rounded(theme.radius)
            .bg(theme.accent_soft)
            .border_1()
            .border_color(with_alpha(theme.accent, 0.35))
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
                    .child(spinning_icon(
                        "rc-connecting-spin",
                        "loader-circle",
                        14.0,
                        theme.accent,
                    ))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(em(2.0))
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(em(12.5))
                                    .text_color(theme.accent)
                                    .child(SharedString::from(format!("Verbinde mit {label} …"))),
                            )
                            .when_some(detail.clone(), |col, reason| {
                                col.child(
                                    div()
                                        .text_size(em(11.0))
                                        .text_color(theme.muted)
                                        .child(SharedString::from(reason)),
                                )
                            }),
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
    host: &SavedRemoteHost,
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
