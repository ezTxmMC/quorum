use super::{card_title, field_caption, inline_toggle, tab_header};
use crate::app::QuorumApp;
use crate::state::store::Route;
use crate::state::usage::format_time_hm;
use crate::theme::{em, with_alpha};
use crate::ui::icons::icon;
use crate::ui::markdown::render_markdown;
use crate::ui::motion::{spinning_icon, tab_enter};
use crate::ui::primitives::{
    SegmentedOption, animated_progress_bar, badge, btn, btn_danger, btn_ghost, btn_primary,
    icon_btn, section_card, segmented_slider, status_dot,
};
use gpui::{AnyElement, ClipboardItem, Context, FontWeight, SharedString, div, prelude::*};

pub(super) fn render_remote_settings_tab(
    app: &QuorumApp,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let remote = &app.store.data.settings.remote;
    let host = &app.store.remote_host;
    let enabled = remote.enabled.unwrap_or(false);
    let relay_enabled = remote.relay_enabled.unwrap_or(false);

    div()
        .flex()
        .flex_col()
        .gap(em(16.0))
        .child(
            div()
                .flex()
                .items_start()
                .justify_between()
                .gap(em(12.0))
                .child(tab_header(
                    theme,
                    "Quorum Remote",
                    "Host-Konfiguration, Netzwerk, Argon2id-Passwort und gekoppelte Geräte.",
                ))
                .child(
                    btn_primary(theme)
                        .id("set-jump-remote-tab")
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            this.store.settings_tab = None;
                            this.navigate(Route::Remote, cx);
                        }))
                        .child(icon("smartphone", 13.5, theme.accent_fg))
                        .child("Remote-Tab öffnen"),
                ),
        )
        .child(
            section_card(theme).child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(em(8.0))
                    .child(div().flex_1().child(inline_toggle(
                        theme,
                        "set-remote-enabled",
                        "Remote-Host auf diesem PC aktivieren",
                        "Erlaubt Verbindungen von Quorum Remote (Android & Desktop).",
                        enabled,
                        false,
                        cx.listener(|this, _ev, _win, cx| {
                            let next = !this.store.data.settings.remote.enabled.unwrap_or(false);
                            this.store.data.settings.remote.enabled = Some(next);
                            this.store.mark_settings_dirty();
                            this.apply_remote_host_config(cx);
                            cx.notify();
                        }),
                    )))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(em(6.0))
                            .child(badge(
                                theme,
                                if host.listening {
                                    format!("Aktiv :{}", host.port)
                                } else {
                                    "Inaktiv".to_owned()
                                },
                                if host.listening {
                                    theme.ok
                                } else {
                                    theme.subtle
                                },
                                if host.listening {
                                    theme.ok_soft
                                } else {
                                    theme.overlay
                                },
                            ))
                            .when(relay_enabled, |r| {
                                r.child(badge(
                                    theme,
                                    if host.relay_connected {
                                        "Relay verbunden"
                                    } else {
                                        "Relay getrennt"
                                    },
                                    if host.relay_connected {
                                        theme.ok
                                    } else {
                                        theme.warn
                                    },
                                    if host.relay_connected {
                                        theme.ok_soft
                                    } else {
                                        theme.warn_soft
                                    },
                                ))
                            }),
                    ),
            ),
        )
        .child(
            section_card(theme)
                .child(card_title(
                    theme,
                    "LAN-Port & Relay-Server",
                    Some("Port für lokale Verbindungen und optionaler WebSocket-Relay."),
                ))
                .child(
                    div()
                        .flex()
                        .gap(em(8.0))
                        .child(
                            div()
                                .w(em(110.0))
                                .flex()
                                .flex_col()
                                .child(field_caption(theme, "LAN-Port"))
                                .child(app.host_port_input.clone()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(field_caption(theme, "Relay-URL"))
                                .child(app.host_relay_url_input.clone()),
                        )
                        .child(
                            div()
                                .w(em(180.0))
                                .flex()
                                .flex_col()
                                .child(field_caption(theme, "Relay-Code"))
                                .child(
                                    div()
                                        .flex()
                                        .gap(em(4.0))
                                        .child(
                                            div().flex_1().child(app.host_relay_code_input.clone()),
                                        )
                                        .child(
                                            icon_btn(theme, 28.0)
                                                .id("set-remote-copy-relay")
                                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                                    let code = this
                                                        .host_relay_code_input
                                                        .read(cx)
                                                        .text()
                                                        .trim()
                                                        .to_owned();
                                                    if !code.is_empty() {
                                                        cx.write_to_clipboard(
                                                            ClipboardItem::new_string(code),
                                                        );
                                                        this.set_toast("Relay-Code kopiert.", cx);
                                                    }
                                                }))
                                                .child(icon("copy", 12.5, theme.muted)),
                                        ),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(em(8.0))
                        .child(div().flex_1().min_w_0().child(inline_toggle(
                            theme,
                            "set-remote-relay-toggle",
                            "Relay-Bridge aktiv",
                            "Verbindet diesen PC über einen externen Relay-Server.",
                            relay_enabled,
                            false,
                            cx.listener(|this, _ev, _win, cx| {
                                let next = !this
                                    .store
                                    .data
                                    .settings
                                    .remote
                                    .relay_enabled
                                    .unwrap_or(false);
                                this.store.data.settings.remote.relay_enabled = Some(next);
                                this.store.mark_settings_dirty();
                                this.apply_remote_host_config(cx);
                                cx.notify();
                            }),
                        )))
                        .child(
                            btn(theme)
                                .id("set-remote-save-net")
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.save_remote_network_settings(cx);
                                }))
                                .child("Übernehmen"),
                        ),
                ),
        )
        .child(
            section_card(theme)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(card_title(
                            theme,
                            "Host-Passwort (Argon2id)",
                            Some(
                                "Ermöglicht direktes Verbinden ohne 6-stelligen Bestätigungscode.",
                            ),
                        ))
                        .child(badge(
                            theme,
                            if host.has_password {
                                "Gesetzt"
                            } else {
                                "Nicht gesetzt"
                            },
                            if host.has_password {
                                theme.ok
                            } else {
                                theme.subtle
                            },
                            if host.has_password {
                                theme.ok_soft
                            } else {
                                theme.overlay
                            },
                        )),
                )
                .child({
                    let pw_empty = app.host_password_input.read(cx).text().trim().is_empty();
                    let pw_vis = app.provider_ui.host_password_visible;
                    div()
                        .flex()
                        .items_center()
                        .gap(em(8.0))
                        .child(div().flex_1().child(app.host_password_input.clone()))
                        .child(
                            icon_btn(theme, 28.0)
                                .id("set-remote-pw-vis")
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    let next = !this.provider_ui.host_password_visible;
                                    this.provider_ui.host_password_visible = next;
                                    this.host_password_input.update(cx, |i, cx| {
                                        i.set_password(!next);
                                        cx.notify();
                                    });
                                    cx.notify();
                                }))
                                .child(icon(
                                    if pw_vis { "eye-off" } else { "eye" },
                                    13.0,
                                    theme.muted,
                                )),
                        )
                        .child(
                            btn_primary(theme)
                                .id("set-remote-pw-save")
                                .when(pw_empty, |b| b.opacity(0.45))
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    if pw_empty {
                                        return;
                                    }
                                    let pw = this.host_password_input.read(cx).text().to_owned();
                                    this.set_remote_host_password(Some(pw), cx);
                                }))
                                .child(icon("key-round", 13.0, theme.accent_fg))
                                .child("Setzen"),
                        )
                        .when(host.has_password, |d| {
                            d.child(
                                btn_danger(theme)
                                    .id("set-remote-pw-clear")
                                    .on_click(cx.listener(|this, _ev, _win, cx| {
                                        this.set_remote_host_password(None, cx);
                                    }))
                                    .child(icon("trash-2", 13.0, theme.bad))
                                    .child("Entfernen"),
                            )
                        })
                }),
        )
        .child(
            section_card(theme)
                .child(card_title(
                    theme,
                    "Vertrauenswürdige Geräte",
                    Some("Dauerhaft gekoppelte Clients mit direktem Zugriff."),
                ))
                .when(remote.trusted_devices.is_empty(), |d| {
                    d.child(
                        div()
                            .text_size(em(12.0))
                            .text_color(theme.subtle)
                            .child("Noch keine gekoppelten Geräte."),
                    )
                })
                .children(remote.trusted_devices.iter().map(|dev| {
                    let dev_id = dev.id.clone();
                    let online = host.clients.iter().any(|c| {
                        c.device_id == dev.id || c.device_name.eq_ignore_ascii_case(&dev.name)
                    });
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
                                .child(status_dot(
                                    if online { theme.ok } else { theme.subtle },
                                    em(7.0),
                                ))
                                .child(icon("smartphone", 13.5, theme.muted))
                                .child(
                                    div()
                                        .text_size(em(12.5))
                                        .text_color(theme.text)
                                        .child(SharedString::from(dev.name.clone())),
                                )
                                .when(online, |r| {
                                    r.child(badge(theme, "Online", theme.ok, theme.ok_soft))
                                }),
                        )
                        .child(
                            btn_danger(theme)
                                .id(SharedString::from(format!("dev-revoke-{}", dev.id)))
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    this.revoke_remote_device(&dev_id, cx);
                                }))
                                .child("Widerrufen"),
                        )
                })),
        )
        .into_any_element()
}

pub(super) fn render_updates_tab(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let upd = &app.store.updater;
    let channel = app.store.data.settings.update_channel.as_str();
    let auto_check = app.store.data.settings.auto_check_update;
    let channel_idx = match channel {
        "beta" => 1,
        "dev" => 2,
        _ => 0,
    };
    let (ch_tone, ch_bg, ch_desc) = match channel {
        "beta" => (
            theme.accent,
            theme.accent_soft,
            "Vorabversionen mit neuen Features vor dem stabilen Release.",
        ),
        "dev" => (
            theme.warn,
            theme.warn_soft,
            "Bleeding Edge – direkt aus den neuesten Commits gebaut.",
        ),
        _ => (
            theme.ok,
            theme.ok_soft,
            "Geprüfte stabile Releases mit maximaler Zuverlässigkeit.",
        ),
    };
    let checking = upd.status == "checking";
    let downloading = upd.status == "downloading";
    let installing = upd.status == "installing";
    let busy = checking || downloading || installing;
    let entity_ch = cx.entity().downgrade();

    div()
        .flex()
        .flex_col()
        .gap(em(16.0))
        .child(
            div()
                .flex()
                .items_start()
                .justify_between()
                .gap(em(12.0))
                .child(tab_header(
                    theme,
                    "Software-Updates",
                    "Aktualisierungen über GitHub Releases mit SHA-256-Prüfung.",
                ))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(em(6.0))
                        .child(badge(
                            theme,
                            format!("v{}", upd.current_version),
                            theme.muted,
                            theme.surface,
                        ))
                        .child(tab_enter(
                            ("upd-ch-badge", channel_idx),
                            badge(theme, channel.to_uppercase(), ch_tone, ch_bg),
                        )),
                ),
        )
        .child(
            section_card(theme)
                .child(card_title(
                    theme,
                    "Update-Kanal",
                    Some("Bestimmt, welche Releases bezogen werden."),
                ))
                .child(segmented_slider(
                    "upd-channel-slider",
                    theme,
                    vec![
                        SegmentedOption {
                            id: "upd-ch-release",
                            label: "Stabil".into(),
                            icon: None,
                            dot: Some(theme.ok),
                        },
                        SegmentedOption {
                            id: "upd-ch-beta",
                            label: "Beta".into(),
                            icon: None,
                            dot: Some(theme.accent),
                        },
                        SegmentedOption {
                            id: "upd-ch-dev",
                            label: "Dev".into(),
                            icon: None,
                            dot: Some(theme.warn),
                        },
                    ],
                    channel_idx,
                    move |idx, _win, cx| {
                        let next = match idx {
                            1 => "beta",
                            2 => "dev",
                            _ => "release",
                        };
                        let _ = entity_ch.update(cx, |app, cx| {
                            app.set_update_channel(next, cx);
                        });
                    },
                ))
                .child(tab_enter(
                    ("upd-ch-desc", channel_idx),
                    div()
                        .w_full()
                        .px(em(12.0))
                        .py(em(8.0))
                        .rounded(theme.radius_sm)
                        .bg(with_alpha(ch_bg, 0.55))
                        .border_1()
                        .border_color(with_alpha(ch_tone, 0.25))
                        .flex()
                        .items_center()
                        .gap(em(8.0))
                        .child(icon("sparkles", 13.5, ch_tone))
                        .child(
                            div()
                                .text_size(em(12.0))
                                .text_color(theme.text)
                                .child(ch_desc),
                        ),
                ))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(em(8.0))
                        .child(
                            btn_primary(theme)
                                .id("upd-check-btn")
                                .when(busy, |b| b.opacity(0.55))
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    if !busy {
                                        this.check_updates(cx);
                                    }
                                }))
                                .child(if checking {
                                    spinning_icon(
                                        "upd-check-spin",
                                        "loader-circle",
                                        13.5,
                                        theme.accent_fg,
                                    )
                                    .into_any_element()
                                } else {
                                    icon("refresh-cw", 13.5, theme.accent_fg)
                                })
                                .child(if checking {
                                    "Suche nach Updates …"
                                } else {
                                    "Auf Updates prüfen"
                                }),
                        )
                        .when(upd.status == "available", |d| {
                            d.child(
                                btn(theme)
                                    .id("upd-dl-btn")
                                    .on_click(cx.listener(|this, _ev, _win, cx| {
                                        this.download_update(cx);
                                    }))
                                    .child(icon("download", 13.5, theme.accent))
                                    .child("Herunterladen"),
                            )
                        })
                        .when(upd.status == "ready", |d| {
                            d.child(
                                btn_primary(theme)
                                    .id("upd-install-btn")
                                    .on_click(cx.listener(|this, _ev, _win, cx| {
                                        this.install_update(cx);
                                    }))
                                    .child(icon("sparkles", 13.5, theme.accent_fg))
                                    .child("Jetzt neu starten"),
                            )
                        }),
                )
                .child(inline_toggle(
                    theme,
                    "set-upd-auto",
                    "Automatisch nach Updates suchen",
                    "Prüft beim Starten der App im Hintergrund auf neue Releases.",
                    auto_check,
                    false,
                    cx.listener(|this, _ev, _win, cx| {
                        this.store.data.settings.auto_check_update =
                            !this.store.data.settings.auto_check_update;
                        this.store.mark_settings_dirty();
                        cx.notify();
                    }),
                )),
        )
        .child(render_update_status_card(app, cx))
        .when(downloading, |d| {
            let pct = upd.progress.unwrap_or(0.0);
            let mut stats_parts = Vec::new();
            if let (Some(tr_b), Some(tot_b)) = (upd.transferred, upd.total_bytes)
                && tot_b > 0
            {
                stats_parts.push(format!(
                    "{:.1} / {:.1} MB",
                    tr_b as f64 / 1_048_576.0,
                    tot_b as f64 / 1_048_576.0
                ));
            }
            if let Some(bps) = upd.bytes_per_second
                && bps > 0
            {
                stats_parts.push(format!("{:.1} MB/s", bps as f64 / 1_048_576.0));
            }
            stats_parts.push(format!("{} %", pct.round() as u32));
            let stats_lbl = stats_parts.join(" · ");
            d.child(tab_enter(
                "upd-dl-progress-card",
                section_card(theme)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(em(12.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(theme.text)
                                    .child("Update wird heruntergeladen …"),
                            )
                            .child(
                                div()
                                    .font_family("JetBrains Mono")
                                    .text_size(em(11.5))
                                    .text_color(theme.accent)
                                    .child(SharedString::from(stats_lbl)),
                            ),
                    )
                    .child(animated_progress_bar(
                        "upd-dl-progress-bar",
                        theme,
                        pct,
                        8.0,
                        theme.accent,
                    )),
            ))
        })
        .into_any_element()
}

fn render_update_status_card(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let upd = &app.store.updater;
    let channel = app.store.data.settings.update_channel.as_str();
    let status = upd.status.as_str();

    let card = match status {
        "checking" => div()
            .w_full()
            .p(em(14.0))
            .rounded(theme.radius_lg)
            .bg(with_alpha(theme.surface, 0.70))
            .border_1()
            .border_color(theme.border)
            .flex()
            .items_center()
            .gap(em(12.0))
            .child(spinning_icon(
                "upd-card-spin",
                "loader-circle",
                18.0,
                theme.accent,
            ))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(em(2.0))
                    .child(
                        div()
                            .text_size(em(13.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.text)
                            .child("Prüfe auf GitHub Releases …"),
                    )
                    .child(div().text_size(em(11.5)).text_color(theme.subtle).child(
                        SharedString::from(format!("github.com/ezTxmMC/quorum · Kanal {channel}")),
                    )),
            )
            .into_any_element(),
        "up-to-date" => div()
            .w_full()
            .p(em(14.0))
            .rounded(theme.radius_lg)
            .bg(with_alpha(theme.ok_soft, 0.55))
            .border_1()
            .border_color(with_alpha(theme.ok, 0.30))
            .flex()
            .items_center()
            .justify_between()
            .gap(em(12.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(em(12.0))
                    .child(icon("check-circle-2", 19.0, theme.ok))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(em(2.0))
                            .child(
                                div()
                                    .text_size(em(13.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(theme.ok)
                                    .child("Quorum ist auf dem neuesten Stand"),
                            )
                            .child(div().text_size(em(11.5)).text_color(theme.muted).child(
                                SharedString::from(format!(
                                    "Installierte Version: v{} ({channel})",
                                    upd.current_version
                                )),
                            )),
                    ),
            )
            .when_some(upd.last_checked_at, |row, ts| {
                row.child(div().text_size(em(11.0)).text_color(theme.subtle).child(
                    SharedString::from(format!("Geprüft {}", format_time_hm(ts))),
                ))
            })
            .into_any_element(),
        "installing" => div()
            .w_full()
            .p(em(14.0))
            .rounded(theme.radius_lg)
            .bg(with_alpha(theme.accent_soft, 0.65))
            .border_1()
            .border_color(with_alpha(theme.accent, 0.35))
            .flex()
            .items_center()
            .gap(em(12.0))
            .child(spinning_icon(
                "upd-inst-spin",
                "loader-circle",
                18.0,
                theme.accent,
            ))
            .child(
                div()
                    .text_size(em(13.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.text)
                    .child("Update wird installiert und Quorum neu gestartet …"),
            )
            .into_any_element(),
        "available" | "ready" => {
            let is_ready = status == "ready";
            let tone = if is_ready { theme.ok } else { theme.accent };
            let soft = if is_ready {
                theme.ok_soft
            } else {
                theme.accent_soft
            };
            let ver = upd.latest_version.as_deref().unwrap_or("Neu");
            let mut meta_parts = Vec::new();
            if let Some(ref tag) = upd.tag {
                meta_parts.push(tag.clone());
            }
            if let Some(sz) = upd.asset_size
                && sz > 0
            {
                meta_parts.push(format!("{:.1} MB", sz as f64 / 1_048_576.0));
            }
            if let Some(ref pub_at) = upd.published_at {
                let date_part = pub_at.split('T').next().unwrap_or(pub_at);
                meta_parts.push(date_part.to_owned());
            }
            let meta_line = meta_parts.join(" · ");
            div()
                .w_full()
                .p(em(14.0))
                .rounded(theme.radius_lg)
                .bg(with_alpha(soft, 0.55))
                .border_1()
                .border_color(with_alpha(tone, 0.35))
                .flex()
                .flex_col()
                .gap(em(10.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(em(12.0))
                        .child(icon("sparkles", 18.0, tone))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(em(2.0))
                                .child(
                                    div()
                                        .text_size(em(13.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(tone)
                                        .child(SharedString::from(if is_ready {
                                            format!("Version {ver} bereit zum Neustart")
                                        } else {
                                            format!("Update verfügbar: {ver}")
                                        })),
                                )
                                .when(!meta_line.is_empty(), |c| {
                                    c.child(
                                        div()
                                            .font_family("JetBrains Mono")
                                            .text_size(em(10.5))
                                            .text_color(theme.subtle)
                                            .child(SharedString::from(meta_line)),
                                    )
                                }),
                        ),
                )
                .when_some(
                    upd.notes.as_deref().filter(|n| !n.trim().is_empty()),
                    |col, notes| {
                        col.child(
                            div()
                                .id("upd-notes-scroll")
                                .max_h(em(220.0))
                                .overflow_y_scroll()
                                .p(em(10.0))
                                .rounded(theme.radius_sm)
                                .bg(with_alpha(theme.base, 0.45))
                                .border_1()
                                .border_color(theme.border)
                                .child(render_markdown(theme, app.lang, notes, "upd-notes", false)),
                        )
                    },
                )
                .into_any_element()
        }
        "error" => {
            div()
                .w_full()
                .p(em(14.0))
                .rounded(theme.radius_lg)
                .bg(with_alpha(theme.bad_soft, 0.60))
                .border_1()
                .border_color(with_alpha(theme.bad, 0.35))
                .flex()
                .items_center()
                .justify_between()
                .gap(em(12.0))
                .child(
                    div()
                        .flex()
                        .items_start()
                        .gap(em(10.0))
                        .flex_1()
                        .min_w_0()
                        .child(icon("alert-circle", 17.0, theme.bad))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(em(2.0))
                                .child(
                                    div()
                                        .text_size(em(12.5))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(theme.bad)
                                        .child("Update-Fehler"),
                                )
                                .child(div().text_size(em(11.5)).text_color(theme.muted).child(
                                    SharedString::from(upd.error.clone().unwrap_or_default()),
                                )),
                        ),
                )
                .child(
                    btn_ghost(theme)
                        .id("upd-retry-btn")
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            this.check_updates(cx);
                        }))
                        .child("Erneut versuchen"),
                )
                .into_any_element()
        }
        _ => div()
            .w_full()
            .p(em(12.0))
            .rounded(theme.radius_lg)
            .bg(with_alpha(theme.surface, 0.45))
            .border_1()
            .border_color(theme.border)
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .text_size(em(12.0))
                    .text_color(theme.muted)
                    .child(SharedString::from(format!(
                        "Installiert: v{} · Kanal: {channel}",
                        upd.current_version
                    ))),
            )
            .child(
                div()
                    .text_size(em(11.0))
                    .text_color(theme.subtle)
                    .child("Bereit zur Prüfung"),
            )
            .into_any_element(),
    };

    tab_enter(
        SharedString::from(format!("upd-status-{status}")),
        div().w_full().child(card),
    )
    .into_any_element()
}
