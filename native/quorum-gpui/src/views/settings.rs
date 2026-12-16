use crate::app::QuorumApp;
use crate::i18n::{Lang, tr};
use crate::state::catalog::{ordered_providers, provider_meta};
use crate::state::store::{Route, SettingsTab};
use crate::theme::{ACCENT_PRESETS, Theme, ThemeMode, rgb_u32, with_alpha};
use crate::ui::brand::provider_dot;
use crate::ui::markdown::fmt_tokens;
use crate::ui::primitives::{
    badge, btn, btn_danger, btn_ghost, btn_primary, island_float, section_card, toggle_pill,
};
use gpui::{AnyElement, Context, FontWeight, SharedString, div, prelude::*, px};

pub fn render_settings_modal(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let Some(active_tab) = app.store.settings_tab else {
        return div().into_any_element();
    };
    let theme = &app.theme;
    let lang = app.lang;

    let tabs = [
        (SettingsTab::General, tr(lang, "Allgemein")),
        (SettingsTab::Chat, "Chat"),
        (SettingsTab::Providers, tr(lang, "Anbieter")),
        (SettingsTab::Terminal, tr(lang, "Terminal")),
        (SettingsTab::Remote, "Remote"),
        (SettingsTab::Usage, tr(lang, "Nutzung")),
        (SettingsTab::Updates, tr(lang, "Updates")),
    ];

    div()
        .id("settings-backdrop")
        .absolute()
        .inset_0()
        .bg(with_alpha(theme.base, 0.62))
        .flex()
        .items_center()
        .justify_center()
        .on_click(cx.listener(|this, _ev, _win, cx| {
            this.store.settings_tab = None;
            cx.notify();
        }))
        .child(
            island_float(theme)
                .id("settings-modal-shell")
                .w(px(900.0))
                .h(px(640.0))
                .flex()
                .overflow_hidden()
                .on_click(|_ev, _win, cx| cx.stop_propagation())
                .child(
                    div()
                        .w(px(210.0))
                        .h_full()
                        .bg(theme.island)
                        .border_r_1()
                        .border_color(theme.border)
                        .p(px(12.0))
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_size(px(14.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text)
                                .px(px(6.0))
                                .child(tr(lang, "Einstellungen")),
                        )
                        .child(div().flex_1().flex().flex_col().gap(px(3.0)).children(
                            tabs.into_iter().map(|(tab, label)| {
                                let selected = tab == active_tab;
                                div()
                                    .id(SharedString::from(format!("set-tab-{label}")))
                                    .w_full()
                                    .px(px(10.0))
                                    .py(px(7.0))
                                    .rounded(theme.radius_sm)
                                    .cursor_pointer()
                                    .bg(if selected {
                                        theme.active
                                    } else {
                                        gpui::transparent_black()
                                    })
                                    .text_size(px(12.5))
                                    .font_weight(if selected {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::NORMAL
                                    })
                                    .text_color(if selected { theme.text } else { theme.muted })
                                    .hover(|s| s.bg(theme.hover).text_color(theme.text))
                                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                                        this.open_settings(tab, cx);
                                    }))
                                    .child(label)
                            }),
                        ))
                        .child(
                            div()
                                .px(px(6.0))
                                .text_size(px(10.5))
                                .text_color(theme.subtle)
                                .child(SharedString::from(format!(
                                    "Quorum GPUI v{}",
                                    env!("CARGO_PKG_VERSION")
                                ))),
                        ),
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
                                .w_full()
                                .px(px(18.0))
                                .py(px(12.0))
                                .border_b_1()
                                .border_color(theme.border)
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_size(px(15.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.text)
                                        .child(tab_title(lang, active_tab)),
                                )
                                .child(
                                    btn_ghost(theme)
                                        .id("settings-close-btn")
                                        .on_click(cx.listener(|this, _ev, _win, cx| {
                                            this.store.settings_tab = None;
                                            cx.notify();
                                        }))
                                        .child("✕"),
                                ),
                        )
                        .child(
                            div()
                                .id("settings-content-scroll")
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scroll()
                                .p(px(18.0))
                                .flex()
                                .flex_col()
                                .gap(px(14.0))
                                .child(match active_tab {
                                    SettingsTab::General => render_general_tab(app, cx),
                                    SettingsTab::Chat => render_chat_tab(app, cx),
                                    SettingsTab::Providers => render_providers_tab(app, cx),
                                    SettingsTab::Terminal => render_terminal_tab(app, cx),
                                    SettingsTab::Remote => render_remote_settings_tab(app, cx),
                                    SettingsTab::Usage => render_usage_tab(app, cx),
                                    SettingsTab::Updates => render_updates_tab(app, cx),
                                }),
                        ),
                ),
        )
        .into_any_element()
}

fn tab_title(lang: Lang, tab: SettingsTab) -> &'static str {
    match tab {
        SettingsTab::General => tr(lang, "Allgemein"),
        SettingsTab::Chat => "Chat",
        SettingsTab::Providers => tr(lang, "Anbieter"),
        SettingsTab::Terminal => tr(lang, "Terminal"),
        SettingsTab::Remote => "Remote-Einstellungen",
        SettingsTab::Usage => tr(lang, "Nutzung"),
        SettingsTab::Updates => tr(lang, "Updates"),
    }
}

fn render_general_tab(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;
    let settings = &app.store.data.settings;
    let is_dark = app.theme.mode == ThemeMode::Dark;

    div()
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(
            section_card(theme)
                .child(row_label(
                    theme,
                    "Darstellung",
                    "Sofortiger Wechsel ohne Neustart.",
                ))
                .child(
                    div()
                        .flex()
                        .gap(px(8.0))
                        .child(
                            btn(theme)
                                .id("set-theme-dark")
                                .bg(if is_dark {
                                    theme.accent_soft
                                } else {
                                    theme.overlay
                                })
                                .text_color(if is_dark { theme.accent } else { theme.text })
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.set_theme_mode("dark", cx);
                                }))
                                .child(tr(lang, "Dunkel")),
                        )
                        .child(
                            btn(theme)
                                .id("set-theme-light")
                                .bg(if !is_dark {
                                    theme.accent_soft
                                } else {
                                    theme.overlay
                                })
                                .text_color(if !is_dark { theme.accent } else { theme.text })
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.set_theme_mode("light", cx);
                                }))
                                .child(tr(lang, "Hell")),
                        ),
                ),
        )
        .child(
            section_card(theme)
                .child(row_label(
                    theme,
                    tr(lang, "Sprache"),
                    "Reaktiver Sprachwechsel (ohne Reload).",
                ))
                .child(
                    div()
                        .flex()
                        .gap(px(8.0))
                        .child(
                            btn(theme)
                                .id("set-lang-de")
                                .bg(if lang == Lang::De {
                                    theme.accent_soft
                                } else {
                                    theme.overlay
                                })
                                .text_color(if lang == Lang::De {
                                    theme.accent
                                } else {
                                    theme.text
                                })
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.set_language(Lang::De, cx);
                                }))
                                .child("Deutsch"),
                        )
                        .child(
                            btn(theme)
                                .id("set-lang-en")
                                .bg(if lang == Lang::En {
                                    theme.accent_soft
                                } else {
                                    theme.overlay
                                })
                                .text_color(if lang == Lang::En {
                                    theme.accent
                                } else {
                                    theme.text
                                })
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.set_language(Lang::En, cx);
                                }))
                                .child("English"),
                        ),
                ),
        )
        .child(
            section_card(theme)
                .child(row_label(
                    theme,
                    tr(lang, "Akzentfarbe"),
                    "Lumen-Akzent für Fokus, Buttons und aktive Markierungen.",
                ))
                .child(div().flex().flex_wrap().gap(px(8.0)).children(
                    ACCENT_PRESETS.into_iter().map(|(name, hex)| {
                        let active = settings.accent.eq_ignore_ascii_case(hex);
                        let color_u32 = crate::theme::parse_hex_rgb(hex).unwrap_or(0x7c8cff);
                        btn(theme)
                            .id(SharedString::from(format!("set-accent-{name}")))
                            .bg(if active { theme.active } else { theme.overlay })
                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                this.set_accent(hex, cx);
                            }))
                            .child(
                                div()
                                    .w(px(12.0))
                                    .h(px(12.0))
                                    .rounded_full()
                                    .bg(rgb_u32(color_u32)),
                            )
                            .child(name)
                    }),
                )),
        )
        .child(
            section_card(theme)
                .child(row_label(
                    theme,
                    "Standard-Projektordner",
                    "Wird für neue Chats ohne Auswahl verwendet.",
                ))
                .child(
                    div()
                        .flex()
                        .gap(px(8.0))
                        .child(div().flex_1().child(app.settings_cwd_input.clone()))
                        .child(
                            btn(theme)
                                .id("set-pick-cwd")
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.pick_default_cwd(cx);
                                }))
                                .child("Ordner …"),
                        ),
                ),
        )
        .child(
            section_card(theme).child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(row_label(
                        theme,
                        "GPU-Beschleunigung (Vulkan / Metal / DX12)",
                        "GPUI rendert nativ auf der GPU — 0 WebView-Overhead.",
                    ))
                    .child(badge(theme, "Nativ aktiv", theme.ok, theme.ok_soft)),
            ),
        )
        .into_any_element()
}

fn render_chat_tab(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let s = &app.store.data.settings;
    let show_older = s.show_older_models.unwrap_or(false);
    let show_usage = s.show_usage_in_composer.unwrap_or(true);
    let remember = s.remember_last_chat.unwrap_or(true);
    let auto_import = s.auto_import;

    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(toggle_row(
            theme,
            "set-chat-older",
            "Ältere / Legacy-Modelle anzeigen",
            "Blendet auch ältere Modellgenerationen in der Modellauswahl ein.",
            show_older,
            cx.listener(|this, _ev, _win, cx| {
                let next = !this.store.data.settings.show_older_models.unwrap_or(false);
                this.store.data.settings.show_older_models = Some(next);
                this.store.dirty_profile = true;
                cx.notify();
            }),
        ))
        .child(toggle_row(
            theme,
            "set-chat-usage",
            "Nutzungslimits im Composer anzeigen",
            "Zeigt verbleibende Kontingente direkt bei der Eingabe.",
            show_usage,
            cx.listener(|this, _ev, _win, cx| {
                let next = !this
                    .store
                    .data
                    .settings
                    .show_usage_in_composer
                    .unwrap_or(true);
                this.store.data.settings.show_usage_in_composer = Some(next);
                this.store.dirty_profile = true;
                cx.notify();
            }),
        ))
        .child(toggle_row(
            theme,
            "set-chat-remember",
            "Letzten Chat beim Start öffnen",
            "Stellt die zuletzt geöffnete Unterhaltung automatisch wieder her.",
            remember,
            cx.listener(|this, _ev, _win, cx| {
                let next = !this.store.data.settings.remember_last_chat.unwrap_or(true);
                this.store.data.settings.remember_last_chat = Some(next);
                this.store.dirty_profile = true;
                cx.notify();
            }),
        ))
        .child(toggle_row(
            theme,
            "set-chat-import",
            "Externe CLI-Verläufe automatisch importieren",
            "Synchronisiert lokale Claude-, Codex-, Antigravity- und Kimi-Sitzungen.",
            auto_import,
            cx.listener(|this, _ev, _win, cx| {
                this.store.data.settings.auto_import = !this.store.data.settings.auto_import;
                this.store.dirty_profile = true;
                cx.notify();
            }),
        ))
        .into_any_element()
}

fn render_providers_tab(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let order = ordered_providers(&app.store.data.settings.provider_order);
    let disabled = &app.store.data.settings.disabled_providers;

    div()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(theme.muted)
                        .child("Anbieter sortieren (↑/↓) oder deaktivieren:"),
                )
                .child(
                    btn(theme)
                        .id("set-prov-redetect")
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            this.detect_providers(cx);
                        }))
                        .child("↻ Anbieter prüfen"),
                ),
        )
        .children(order.iter().enumerate().map(|(idx, &pid)| {
            let meta = provider_meta(pid);
            let is_disabled = disabled.iter().any(|d| d == pid);
            let status = app.store.statuses.get(pid);
            let installed = status.is_some_and(|s| s.installed);
            let version_text = status
                .and_then(|s| s.version.as_deref())
                .filter(|v| !v.is_empty())
                .map(|v| {
                    if v.starts_with(|c: char| c.is_ascii_digit()) {
                        format!("v{v}")
                    } else {
                        v.to_owned()
                    }
                })
                .unwrap_or_else(|| "–".to_owned());
            let total = order.len();
            let pid_toggle = pid.to_owned();
            let pid_up = pid.to_owned();
            let pid_down = pid.to_owned();
            let pid_def = pid.to_owned();
            let is_default = app.store.data.settings.default_provider == pid;

            div()
                .w_full()
                .px(px(12.0))
                .py(px(9.0))
                .rounded(theme.radius)
                .bg(theme.surface)
                .border_1()
                .border_color(theme.border)
                .when(is_disabled, |d| d.opacity(0.55))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(10.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(9.0))
                        .min_w_0()
                        .child(provider_dot(pid, 8.0))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .min_w_0()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.0))
                                        .child(
                                            div()
                                                .text_size(px(13.0))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(theme.text)
                                                .child(meta.name),
                                        )
                                        .child(badge(
                                            theme,
                                            if installed { "Bereit" } else { "Fehlt" },
                                            if installed { theme.ok } else { theme.subtle },
                                            if installed {
                                                theme.ok_soft
                                            } else {
                                                theme.overlay
                                            },
                                        )),
                                )
                                .child(div().text_size(px(11.0)).text_color(theme.subtle).child(
                                    SharedString::from(format!(
                                        "{} · {}",
                                        meta.vendor, version_text
                                    )),
                                )),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .child(
                            btn_ghost(theme)
                                .id(SharedString::from(format!("prov-def-{pid}")))
                                .bg(if is_default {
                                    theme.accent_soft
                                } else {
                                    gpui::transparent_black()
                                })
                                .text_color(if is_default {
                                    theme.accent
                                } else {
                                    theme.subtle
                                })
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    this.store.data.settings.default_provider = pid_def.clone();
                                    this.store.dirty_profile = true;
                                    cx.notify();
                                }))
                                .child("Standard"),
                        )
                        .when(idx > 0, |d| {
                            d.child(
                                btn_ghost(theme)
                                    .id(SharedString::from(format!("prov-up-{pid}")))
                                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                                        this.move_provider(&pid_up, -1, cx);
                                    }))
                                    .child("↑"),
                            )
                        })
                        .when(idx + 1 < total, |d| {
                            d.child(
                                btn_ghost(theme)
                                    .id(SharedString::from(format!("prov-dn-{pid}")))
                                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                                        this.move_provider(&pid_down, 1, cx);
                                    }))
                                    .child("↓"),
                            )
                        })
                        .child(
                            div()
                                .id(SharedString::from(format!("prov-en-{pid}")))
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    this.toggle_provider_enabled(&pid_toggle, cx);
                                }))
                                .child(toggle_pill(theme, !is_disabled)),
                        ),
                )
        }))
        .into_any_element()
}

fn render_terminal_tab(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let font_size = app.store.data.settings.terminal.font_size.unwrap_or(13.0);

    section_card(theme)
        .child(row_label(
            theme,
            "Shell & Schriftgröße",
            "Gilt für das integrierte Chat-Terminal.",
        ))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(div().flex_1().child(app.settings_shell_input.clone()))
                .child(
                    btn(theme)
                        .id("term-save-shell")
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            let val = this.settings_shell_input.read(cx).text().trim().to_owned();
                            this.store.data.settings.terminal.shell =
                                if val.is_empty() { None } else { Some(val) };
                            this.store.dirty_profile = true;
                            this.set_toast("Terminal-Shell gespeichert.", cx);
                        }))
                        .child("Speichern"),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(theme.muted)
                        .child(SharedString::from(format!(
                            "Schriftgröße: {font_size:.1} px"
                        ))),
                )
                .child(
                    btn(theme)
                        .id("term-font-minus")
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            let cur = this.store.data.settings.terminal.font_size.unwrap_or(13.0);
                            this.store.data.settings.terminal.font_size =
                                Some((cur - 0.5).max(10.0));
                            this.store.dirty_profile = true;
                            cx.notify();
                        }))
                        .child("−"),
                )
                .child(
                    btn(theme)
                        .id("term-font-plus")
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            let cur = this.store.data.settings.terminal.font_size.unwrap_or(13.0);
                            this.store.data.settings.terminal.font_size =
                                Some((cur + 0.5).min(22.0));
                            this.store.dirty_profile = true;
                            cx.notify();
                        }))
                        .child("+"),
                ),
        )
        .into_any_element()
}

fn render_remote_settings_tab(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let remote = &app.store.data.settings.remote;
    let host = &app.store.remote_host;
    let enabled = remote.enabled.unwrap_or(false);
    let relay_enabled = remote.relay_enabled.unwrap_or(false);

    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            section_card(theme).child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(row_label(
                        theme,
                        "Host-Konfiguration & Sicherheit",
                        "Live-Kopplungscodes und Fernsteuerung findest du im Remote-Tab.",
                    ))
                    .child(
                        btn_primary(theme)
                            .id("set-jump-remote-tab")
                            .on_click(cx.listener(|this, _ev, _win, cx| {
                                this.store.settings_tab = None;
                                this.navigate(Route::Remote, cx);
                            }))
                            .child("Remote-Tab öffnen →"),
                    ),
            ),
        )
        .child(toggle_row(
            theme,
            "set-remote-enabled",
            "Remote-Host auf diesem PC aktivieren",
            "Erlaubt Verbindungen von Quorum Remote (Android & Desktop).",
            enabled,
            cx.listener(|this, _ev, _win, cx| {
                let next = !this.store.data.settings.remote.enabled.unwrap_or(false);
                this.store.data.settings.remote.enabled = Some(next);
                this.store.dirty_profile = true;
                this.apply_remote_host_config(cx);
            }),
        ))
        .child(
            section_card(theme)
                .child(row_label(
                    theme,
                    "LAN-Port & Relay-Server",
                    "Port für lokale Verbindungen und optionaler WebSocket-Relay.",
                ))
                .child(
                    div()
                        .flex()
                        .gap(px(8.0))
                        .child(div().w(px(110.0)).child(app.host_port_input.clone()))
                        .child(div().flex_1().child(app.host_relay_url_input.clone()))
                        .child(div().w(px(150.0)).child(app.host_relay_code_input.clone())),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .id("set-remote-relay-toggle")
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    let next = !this
                                        .store
                                        .data
                                        .settings
                                        .remote
                                        .relay_enabled
                                        .unwrap_or(false);
                                    this.store.data.settings.remote.relay_enabled = Some(next);
                                    this.store.dirty_profile = true;
                                    this.apply_remote_host_config(cx);
                                }))
                                .child(toggle_pill(theme, relay_enabled))
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(theme.text)
                                        .child("Relay-Bridge aktiv"),
                                ),
                        )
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
                        .child(row_label(
                            theme,
                            "Host-Passwort (Argon2id)",
                            "Ermöglicht direktes Verbinden ohne 6-stelligen Bestätigungscode.",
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
                .child(
                    div()
                        .flex()
                        .gap(px(8.0))
                        .child(div().flex_1().child(app.host_password_input.clone()))
                        .child(
                            btn_primary(theme)
                                .id("set-remote-pw-save")
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    let pw = this.host_password_input.read(cx).text().to_owned();
                                    this.set_remote_host_password(Some(pw), cx);
                                }))
                                .child("Setzen"),
                        )
                        .when(host.has_password, |d| {
                            d.child(
                                btn_danger(theme)
                                    .id("set-remote-pw-clear")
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
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text)
                        .child(SharedString::from(format!(
                            "Vertrauenswürdige Geräte ({})",
                            remote.trusted_devices.len()
                        ))),
                )
                .when(remote.trusted_devices.is_empty(), |d| {
                    d.child(
                        div()
                            .text_size(px(12.0))
                            .text_color(theme.subtle)
                            .child("Noch keine gekoppelten Geräte."),
                    )
                })
                .children(remote.trusted_devices.iter().map(|dev| {
                    let dev_id = dev.id.clone();
                    div()
                        .w_full()
                        .px(px(10.0))
                        .py(px(7.0))
                        .rounded(theme.radius_sm)
                        .bg(theme.overlay)
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(theme.text)
                                .child(SharedString::from(dev.name.clone())),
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

fn render_usage_tab(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let report = app.store.usage_report.as_ref();
    let days = report.map(|r| r.days.as_slice()).unwrap_or(&[]);

    let (claude_14, codex_14, kimi_14): (u64, u64, u64) = days.iter().fold((0, 0, 0), |acc, d| {
        (
            acc.0 + d.claude.input + d.claude.output,
            acc.1 + d.codex.input + d.codex.output,
            acc.2 + d.kimi.input + d.kimi.output,
        )
    });
    let max_day = days
        .iter()
        .map(|d| {
            d.claude.input
                + d.claude.output
                + d.codex.input
                + d.codex.output
                + d.kimi.input
                + d.kimi.output
        })
        .max()
        .unwrap_or(1)
        .max(1);

    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(theme.muted)
                        .child("14-Tage-Token-Verbrauch (Claude Code · Codex · Kimi Code)"),
                )
                .child(
                    btn(theme)
                        .id("usage-refresh-btn")
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            this.refresh_usage(cx);
                        }))
                        .child(if app.usage_loading {
                            "Lädt …"
                        } else {
                            "↻ Aktualisieren"
                        }),
                ),
        )
        .child(
            div()
                .w_full()
                .flex()
                .gap(px(10.0))
                .child(usage_kpi_card(
                    theme,
                    "Claude Code",
                    fmt_tokens(claude_14),
                    0xd97757,
                ))
                .child(usage_kpi_card(
                    theme,
                    "GPT Codex",
                    fmt_tokens(codex_14),
                    0x10a37f,
                ))
                .child(usage_kpi_card(
                    theme,
                    "Kimi Code",
                    fmt_tokens(kimi_14),
                    0x38bdf8,
                )),
        )
        .child(
            section_card(theme)
                .child(
                    div()
                        .text_size(px(12.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text)
                        .child("Tagesverlauf (letzte 14 Tage)"),
                )
                .child(
                    div()
                        .w_full()
                        .h(px(130.0))
                        .flex()
                        .items_end()
                        .gap(px(6.0))
                        .pt(px(8.0))
                        .children(days.iter().map(|day| {
                            let total = day.claude.input
                                + day.claude.output
                                + day.codex.input
                                + day.codex.output
                                + day.kimi.input
                                + day.kimi.output;
                            let h = ((total as f32 / max_day as f32) * 96.0).max(4.0);
                            let short_date = day.date.get(5..).unwrap_or(&day.date).to_owned();
                            div()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .items_center()
                                .justify_end()
                                .gap(px(4.0))
                                .child(div().w_full().h(px(h)).rounded(px(4.0)).bg(theme.accent))
                                .child(
                                    div()
                                        .text_size(px(9.5))
                                        .text_color(theme.subtle)
                                        .child(SharedString::from(short_date)),
                                )
                        })),
                ),
        )
        .into_any_element()
}

fn usage_kpi_card(theme: &Theme, title: &'static str, value: String, color: u32) -> AnyElement {
    div()
        .flex_1()
        .p(px(12.0))
        .rounded(theme.radius)
        .bg(theme.surface)
        .border_1()
        .border_color(theme.border)
        .flex()
        .flex_col()
        .gap(px(5.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(
                    div()
                        .w(px(8.0))
                        .h(px(8.0))
                        .rounded_full()
                        .bg(rgb_u32(color)),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(theme.muted)
                        .child(title),
                ),
        )
        .child(
            div()
                .text_size(px(20.0))
                .font_weight(FontWeight::BOLD)
                .text_color(theme.text)
                .child(SharedString::from(value)),
        )
        .into_any_element()
}

fn render_updates_tab(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let upd = &app.store.updater;
    let channel = app.store.data.settings.update_channel.as_str();

    section_card(theme)
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(row_label(
                    theme,
                    "Quorum-Updates",
                    "Schnelles natives Update mit SHA-256-Verifikation.",
                ))
                .child(badge(
                    theme,
                    format!("v{}", upd.current_version),
                    theme.accent,
                    theme.accent_soft,
                )),
        )
        .child(
            div().flex().items_center().gap(px(6.0)).children(
                [("release", "Stabil"), ("beta", "Beta"), ("dev", "Dev")]
                    .into_iter()
                    .map(|(id, label)| {
                        let selected = channel == id;
                        btn(theme)
                            .id(SharedString::from(format!("upd-ch-{id}")))
                            .bg(if selected {
                                theme.accent_soft
                            } else {
                                theme.overlay
                            })
                            .text_color(if selected { theme.accent } else { theme.text })
                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                this.set_update_channel(id, cx);
                            }))
                            .child(label)
                    }),
            ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    btn_primary(theme)
                        .id("upd-check-btn")
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            this.check_updates(cx);
                        }))
                        .child("Auf Updates prüfen"),
                )
                .when(upd.status == "available", |d| {
                    d.child(
                        btn(theme)
                            .id("upd-dl-btn")
                            .on_click(cx.listener(|this, _ev, _win, cx| {
                                this.download_update(cx);
                            }))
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
                            .child("Jetzt neu starten"),
                    )
                }),
        )
        .child(
            div()
                .text_size(px(12.0))
                .text_color(theme.muted)
                .child(SharedString::from(format!(
                    "Status: {}{}",
                    upd.status,
                    upd.latest_version
                        .as_deref()
                        .map(|v| format!(" · Neu: {v}"))
                        .unwrap_or_default()
                ))),
        )
        .when_some(upd.error.clone(), |d, err| {
            d.child(
                div()
                    .text_size(px(12.0))
                    .text_color(theme.bad)
                    .child(SharedString::from(err)),
            )
        })
        .into_any_element()
}

fn row_label(theme: &Theme, title: &'static str, hint: &'static str) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(2.0))
        .child(
            div()
                .text_size(px(13.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text)
                .child(title),
        )
        .child(
            div()
                .text_size(px(11.5))
                .text_color(theme.subtle)
                .child(hint),
        )
        .into_any_element()
}

fn toggle_row(
    theme: &Theme,
    id: &'static str,
    title: &'static str,
    hint: &'static str,
    active: bool,
    on_click: impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
) -> AnyElement {
    section_card(theme)
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(row_label(theme, title, hint))
                .child(
                    div()
                        .id(id)
                        .on_click(on_click)
                        .child(toggle_pill(theme, active)),
                ),
        )
        .into_any_element()
}
