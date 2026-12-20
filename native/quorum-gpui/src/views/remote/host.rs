use super::field_label;
use crate::app::QuorumApp;
use crate::state::store::{SettingsTab, ToastTone};
use crate::theme::{em, with_alpha};
use crate::ui::icons::icon;
use crate::ui::primitives::{
    badge, btn, btn_danger, btn_primary, icon_btn, section_card, simple_tooltip, status_dot,
};
use gpui::{AnyElement, ClipboardItem, Context, FontWeight, SharedString, div, prelude::*};

pub(super) fn render_host_live_panel(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let host = &app.store.remote_host;

    crate::ui::motion::smooth_scroll_y("remote-host-live-scroll")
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
