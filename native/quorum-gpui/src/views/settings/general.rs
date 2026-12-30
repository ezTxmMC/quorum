use super::{card_title, field_caption, inline_toggle, tab_header};
use crate::app::QuorumApp;
use crate::i18n::{Lang, tr};
use crate::state::catalog::{enabled_providers, provider_meta};
use crate::state::models::CompactionSettings;
use crate::state::store::{SettingsTab, short_path};
use crate::theme::{em, with_alpha};
use crate::ui::brand::provider_dot;
use crate::ui::icons::icon;
use crate::ui::primitives::{
    SegmentedOption, badge, btn, btn_ghost, kbd_chip, section_card, segmented_slider,
};
use gpui::{AnyElement, Context, SharedString, div, prelude::*};

pub(super) fn render_general_tab(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;
    let settings = &app.store.data.settings;
    let shortcuts = [
        ("Strg+K", "Befehlspalette & Chat-Schnellwechsel"),
        ("Strg+N", "Neuer Chat"),
        ("Strg+T / Strg+W", "Neuer Tab / Tab schließen"),
        (
            "Strg+Umschalt+T",
            "Letzten geschlossenen Tab wiederherstellen",
        ),
        ("Strg+Tab / Strg+1–9", "Zwischen Chat-Tabs wechseln"),
        ("Strg+M", "Modellauswahl öffnen"),
        ("Strg+L", "Chat-Eingabe fokussieren"),
        (
            "Strg+F / Strg+Umschalt+F",
            "Chats durchsuchen / Im Chat suchen",
        ),
        (
            "Strg+Umschalt+C",
            "Letzte Antwort kopieren (im Terminal: Auswahl kopieren)",
        ),
        ("F2 / Doppelklick", "Chat umbenennen"),
        ("Mittelklick (Sidebar)", "Chat in neuem Tab öffnen"),
        ("Strg+B", "Seitenleiste ein-/ausblenden"),
        ("Strg+`", "Terminal des Chats umschalten"),
        ("Strg++ / − / 0", "Oberfläche skalieren / zurücksetzen"),
        ("Strg+,", "Einstellungen öffnen"),
        ("Strg+Q", "Quorum vollständig beenden"),
        ("Esc", "Menü / Suche / Dialog schließen oder Lauf stoppen"),
    ];
    let entity_lang = cx.entity().downgrade();

    div()
        .flex()
        .flex_col()
        .gap(em(16.0))
        .child(tab_header(
            theme,
            tr(lang, "Allgemein"),
            tr(lang, "Sprache, Leistung, Workspace und Tastenkürzel."),
        ))
        .child(
            section_card(theme)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(em(10.0))
                        .child(card_title(theme, tr(lang, "Sprache & Region"), None))
                        .child(
                            btn_ghost(theme)
                                .id("gen-open-appearance")
                                .text_color(theme.accent)
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.open_settings(SettingsTab::Appearance, cx);
                                }))
                                .child(icon("palette", 13.0, theme.accent))
                                .child(tr(lang, "Aussehen anpassen")),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_col()
                        .child(field_caption(theme, tr(lang, "Sprache")))
                        .child(segmented_slider(
                            "set-lang-slider",
                            theme,
                            vec![
                                SegmentedOption {
                                    id: "lang-de",
                                    label: "Deutsch".into(),
                                    icon: None,
                                    dot: None,
                                },
                                SegmentedOption {
                                    id: "lang-en",
                                    label: "English".into(),
                                    icon: None,
                                    dot: None,
                                },
                            ],
                            if lang == Lang::De { 0 } else { 1 },
                            move |idx, _win, cx| {
                                let _ = entity_lang.update(cx, |app, cx| {
                                    app.set_language(
                                        if idx == 0 { Lang::De } else { Lang::En },
                                        cx,
                                    );
                                });
                            },
                        )),
                ),
        )
        .child({
            let tray_enabled = settings.tray_enabled.unwrap_or(true);
            let close_to_tray = settings.close_to_tray.unwrap_or(true);
            let status = crate::shell::tray::tray_status_for(cx, close_to_tray);
            section_card(theme)
                .child(card_title(
                    theme,
                    tr(lang, "System-Tray & Hintergrundbetrieb"),
                    Some(tr(
                        lang,
                        "Mit `quorum --tray` startet Quorum direkt versteckt im System-Tray.",
                    )),
                ))
                .child(inline_toggle(
                    theme,
                    "set-tray-enabled",
                    tr(lang, "Im System-Tray anzeigen"),
                    tr(
                        lang,
                        "Zeigt das Quorum-Symbol in der Systemleiste zum schnellen Öffnen und Beenden.",
                    ),
                    tray_enabled,
                    false,
                    cx.listener(move |this, _ev, _win, cx| {
                        this.set_tray_enabled(!tray_enabled, cx);
                    }),
                ))
                .child(inline_toggle(
                    theme,
                    "set-close-to-tray",
                    tr(lang, "Beim Schließen im Tray weiterlaufen"),
                    tr(
                        lang,
                        "Fenster schließen blendet Quorum in den Tray aus; Strg+Q oder das Tray-Menü beendet die App vollständig.",
                    ),
                    close_to_tray,
                    !tray_enabled,
                    cx.listener(move |this, _ev, _win, cx| {
                        if !tray_enabled {
                            return;
                        }
                        this.set_close_to_tray(!close_to_tray, cx);
                    }),
                ))
                .when(
                    tray_enabled && status.tray_host_checked && !status.tray_host_available,
                    |card| {
                        card.child(
                            div()
                                .w_full()
                                .px(em(10.0))
                                .py(em(7.0))
                                .rounded(theme.radius_sm)
                                .bg(theme.warn_soft)
                                .border_1()
                                .border_color(with_alpha(theme.warn, 0.35))
                                .text_size(em(11.5))
                                .text_color(theme.warn)
                                .child(tr(
                                    lang,
                                    "Kein System-Tray-Host erkannt (z. B. GNOME ohne AppIndicator). Beim Schließen wird Quorum daher regulär beendet.",
                                )),
                        )
                    },
                )
        })
        .child({
            let hw_accel = settings.hardware_acceleration.unwrap_or(true);
            section_card(theme)
                .child(card_title(theme, "Leistung & Grafik", None))
                .child(inline_toggle(
                    theme,
                    "set-hw-accel",
                    "Hardwarebeschleunigung (GPU)",
                    "Nutzt GPUI Vulkan / Metal / DirectX Rendering für flüssige Animationen.",
                    hw_accel,
                    false,
                    cx.listener(move |this, _ev, _win, cx| {
                        this.store.data.settings.hardware_acceleration = Some(!hw_accel);
                        this.provider_ui.hw_accel_restart_needed = true;
                        this.store.mark_settings_dirty();
                        cx.notify();
                    }),
                ))
                .when(app.provider_ui.hw_accel_restart_needed, |card| {
                    card.child(
                        div()
                            .w_full()
                            .px(em(10.0))
                            .py(em(7.0))
                            .rounded(theme.radius_sm)
                            .bg(theme.warn_soft)
                            .border_1()
                            .border_color(with_alpha(theme.warn, 0.35))
                            .text_size(em(11.5))
                            .text_color(theme.warn)
                            .child("Neustart von Quorum erforderlich, damit die Grafikänderung wirksam wird."),
                    )
                })
        })
        .child({
            let hidden_projects = app.store.data.hidden.clone();
            section_card(theme)
                .child(card_title(theme, "Workspace", None))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(field_caption(theme, "Standard-Projektordner"))
                        .child(
                            div()
                                .flex()
                                .gap(em(8.0))
                                .child(div().flex_1().child(app.settings_cwd_input.clone()))
                                .child(
                                    btn(theme)
                                        .id("set-pick-cwd")
                                        .on_click(cx.listener(|this, _ev, _win, cx| {
                                            this.pick_default_cwd(cx);
                                        }))
                                        .child(icon("folder", 13.5, theme.muted))
                                        .child("Ordner …"),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(field_caption(theme, "Schnellstart-Tastenkürzel (Quick Hotkey)"))
                        .child(app.provider_ui.quick_hotkey_input.clone()),
                )
                .child(inline_toggle(
                    theme,
                    "set-sidebar-pin",
                    "Seitenleiste standardmäßig einblenden",
                    "Hält die Chat-Seitenleiste nach dem Start geöffnet.",
                    settings.sidebar_pinned,
                    false,
                    cx.listener(|this, _ev, _win, cx| {
                        this.toggle_sidebar(cx);
                    }),
                ))
                .when(!hidden_projects.is_empty(), |card| {
                    card.child(
                        div()
                            .pt(em(6.0))
                            .flex()
                            .flex_col()
                            .gap(em(6.0))
                            .child(field_caption(theme, "Ausgeblendete Projekte"))
                            .children(hidden_projects.into_iter().enumerate().map(|(i, path)| {
                                let p_restore = path.clone();
                                div()
                                    .px(em(10.0))
                                    .py(em(6.0))
                                    .rounded(theme.radius_sm)
                                    .bg(theme.surface)
                                    .border_1()
                                    .border_color(theme.border)
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(em(8.0))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .text_size(em(12.0))
                                            .text_color(theme.muted)
                                            .truncate()
                                            .child(SharedString::from(short_path(&path))),
                                    )
                                    .child(
                                        btn_ghost(theme)
                                            .id(SharedString::from(format!("set-unhide-proj-{i}")))
                                            .px(em(8.0))
                                            .py(em(3.0))
                                            .text_size(em(11.5))
                                            .text_color(theme.accent)
                                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                                this.store.restore_project(&p_restore);
                                                cx.notify();
                                            }))
                                            .child(tr(lang, "Wiederherstellen")),
                                    )
                            })),
                    )
                })
        })
        .child(
            section_card(theme)
                .child(card_title(theme, "Tastenkürzel", None))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(em(6.0))
                        .children(shortcuts.into_iter().map(|(keys, desc)| {
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_size(em(12.0))
                                        .text_color(theme.muted)
                                        .child(desc),
                                )
                                .child(kbd_chip(theme, keys))
                        })),
                ),
        )
        .into_any_element()
}

pub(super) fn render_chat_tab(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;
    let s = &app.store.data.settings;
    let show_older = s.show_older_models.unwrap_or(false);
    let show_usage = s.show_usage_in_composer.unwrap_or(true);
    let remember = s.remember_last_chat.unwrap_or(true);
    let auto_import = s.auto_import;
    let global_prompt_text = s.system_prompt.as_deref().unwrap_or("");
    let global_prompt_active = !global_prompt_text.trim().is_empty();
    let global_prompt_chars = global_prompt_text.chars().count();

    div()
        .flex()
        .flex_col()
        .gap(em(16.0))
        .child(tab_header(
            theme,
            "Chat",
            tr(
                lang,
                "Standardverhalten, globaler System-Prompt, Modellauswahl und Import.",
            ),
        ))
        .child(
            section_card(theme)
                .child(
                    div()
                        .flex()
                        .items_start()
                        .justify_between()
                        .gap(em(10.0))
                        .child(card_title(
                            theme,
                            tr(lang, "Globaler System-Prompt"),
                            Some(tr(
                                lang,
                                "Wird automatisch allen Chats und Anbietern vorangestellt (Global → Anbieter → Chat).",
                            )),
                        ))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(em(6.0))
                                .flex_shrink_0()
                                .when(global_prompt_active, |row| {
                                    row.child(badge(
                                        theme,
                                        tr(lang, "Aktiv"),
                                        theme.accent,
                                        theme.accent_soft,
                                    ))
                                    .child(
                                        btn_ghost(theme)
                                            .id("set-global-sp-clear")
                                            .px(em(8.0))
                                            .py(em(3.0))
                                            .text_size(em(11.5))
                                            .on_click(cx.listener(|this, _ev, _win, cx| {
                                                this.clear_global_system_prompt(cx);
                                            }))
                                            .child(icon("x", 11.5, theme.subtle))
                                            .child(tr(lang, "Leeren")),
                                    )
                                }),
                        ),
                )
                .child(app.global_system_prompt_input.clone())
                .when(global_prompt_active, |card| {
                    card.child(
                        div()
                            .text_size(em(11.0))
                            .text_color(theme.subtle)
                            .child(SharedString::from(format!(
                                "{global_prompt_chars} Zeichen · Sofort aktiv für alle neuen und bestehenden Chats"
                            ))),
                    )
                }),
        )
        .child({
            let enabled = enabled_providers(&s.provider_order, &s.disabled_providers);
            let default_prov = s.default_provider.clone();
            let auto_compact = s.compaction.as_ref().and_then(|c| c.auto).unwrap_or(true);
            let compact_thresh = s
                .compaction
                .as_ref()
                .and_then(|c| c.threshold_tokens)
                .unwrap_or(60_000);
            let fb_count = s.fallbacks.len();
            section_card(theme)
                .child(card_title(theme, "Neue Chats", None))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(em(6.0))
                        .child(field_caption(theme, "Standard-Anbieter für neue Chats"))
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap(em(6.0))
                                .children(enabled.into_iter().map(|pid| {
                                    let active = pid == default_prov;
                                    let pid_set = pid.to_owned();
                                    btn(theme)
                                        .id(SharedString::from(format!("set-def-prov-{pid}")))
                                        .px(em(9.0))
                                        .py(em(4.0))
                                        .text_size(em(11.5))
                                        .bg(if active {
                                            theme.accent_soft
                                        } else {
                                            theme.surface
                                        })
                                        .border_color(if active {
                                            theme.accent
                                        } else {
                                            theme.border
                                        })
                                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                                            this.store.data.settings.default_provider =
                                                pid_set.clone();
                                            this.store.mark_settings_dirty();
                                            this.detect_single_provider(&pid_set, false, cx);
                                            cx.notify();
                                        }))
                                        .child(provider_dot(pid, 6.5))
                                        .child(provider_meta(pid).name)
                                })),
                        ),
                )
                .child(inline_toggle(
                    theme,
                    "set-chat-older",
                    "Ältere / Legacy-Modelle anzeigen",
                    "Blendet auch ältere Modellgenerationen in der Modellauswahl ein.",
                    show_older,
                    false,
                    cx.listener(|this, _ev, _win, cx| {
                        let next = !this.store.data.settings.show_older_models.unwrap_or(false);
                        this.store.data.settings.show_older_models = Some(next);
                        this.store.mark_settings_dirty();
                        cx.notify();
                    }),
                ))
                .child(inline_toggle(
                    theme,
                    "set-chat-usage",
                    "Nutzungslimits im Composer anzeigen",
                    "Zeigt verbleibende Kontingente direkt bei der Eingabe.",
                    show_usage,
                    false,
                    cx.listener(|this, _ev, _win, cx| {
                        let next = !this
                            .store
                            .data
                            .settings
                            .show_usage_in_composer
                            .unwrap_or(true);
                        this.store.data.settings.show_usage_in_composer = Some(next);
                        this.store.mark_settings_dirty();
                        cx.notify();
                    }),
                ))
                .child(inline_toggle(
                    theme,
                    "set-chat-remember",
                    "Letzten Anbieter & Einstellungen für neue Chats merken",
                    "Übernimmt zuletzt gewählten Anbieter, Modell und Modus für neue Chats und stellt den letzten Chat beim Start wieder her.",
                    remember,
                    false,
                    cx.listener(|this, _ev, _win, cx| {
                        let next = !this.store.data.settings.remember_last_chat.unwrap_or(true);
                        this.store.data.settings.remember_last_chat = Some(next);
                        this.store.mark_settings_dirty();
                        cx.notify();
                    }),
                ))
                .child(inline_toggle(
                    theme,
                    "set-chat-autocompact",
                    "Automatische Verlaufskompaktierung",
                    "Fasst lange Verläufe für zustandslose Anbieter automatisch zusammen.",
                    auto_compact,
                    false,
                    cx.listener(move |this, _ev, _win, cx| {
                        let entry = this
                            .store
                            .data
                            .settings
                            .compaction
                            .get_or_insert_with(CompactionSettings::default);
                        entry.auto = Some(!auto_compact);
                        this.store.mark_settings_dirty();
                        cx.notify();
                    }),
                ))
                .when(auto_compact, |card| {
                    let thresholds = [
                        (20_000_u64, "20k"),
                        (40_000, "40k"),
                        (60_000, "60k"),
                        (100_000, "100k"),
                        (150_000, "150k"),
                        (200_000, "200k"),
                    ];
                    card.child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(em(8.0))
                            .child(
                                div()
                                    .text_size(em(11.5))
                                    .text_color(theme.muted)
                                    .child("Kompaktierungs-Schwelle (Token)"),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap(em(4.0))
                                    .children(thresholds.into_iter().map(|(tok, lbl)| {
                                        let active = compact_thresh == tok;
                                        btn(theme)
                                            .id(SharedString::from(format!("set-comp-th-{tok}")))
                                            .px(em(7.0))
                                            .py(em(3.0))
                                            .text_size(em(11.0))
                                            .bg(if active {
                                                theme.accent_soft
                                            } else {
                                                theme.surface
                                            })
                                            .border_color(if active {
                                                theme.accent
                                            } else {
                                                theme.border
                                            })
                                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                                let entry = this
                                                    .store
                                                    .data
                                                    .settings
                                                    .compaction
                                                    .get_or_insert_with(
                                                        CompactionSettings::default,
                                                    );
                                                entry.threshold_tokens = Some(tok);
                                                this.store.mark_settings_dirty();
                                                cx.notify();
                                            }))
                                            .child(lbl)
                                    })),
                            ),
                    )
                })
                .child(
                    div()
                        .pt(em(4.0))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(em(8.0))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_size(em(12.5))
                                        .text_color(theme.text)
                                        .child("Globale Fallback-Modelle"),
                                )
                                .child(
                                    div()
                                        .text_size(em(11.0))
                                        .text_color(theme.subtle)
                                        .child(SharedString::from(if fb_count == 0 {
                                            "Noch keine Standard-Fallbacks konfiguriert.".to_owned()
                                        } else {
                                            format!("{fb_count} Standard-Fallback(s) konfiguriert")
                                        })),
                                ),
                        )
                        .child(
                            btn(theme)
                                .id("set-open-global-fb")
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.store.settings_tab = None;
                                    this.open_fallback_dialog(true, cx);
                                }))
                                .child(icon("life-buoy", 13.0, theme.accent))
                                .child("Fallbacks verwalten"),
                        ),
                )
        })
        .child(
            section_card(theme)
                .child(card_title(theme, "Import", None))
                .child(inline_toggle(
                    theme,
                    "set-chat-import",
                    "Externe CLI-Verläufe automatisch importieren",
                    "Synchronisiert lokale Claude-, Codex-, Antigravity- und Kimi-Sitzungen.",
                    auto_import,
                    false,
                    cx.listener(|this, _ev, _win, cx| {
                        this.store.data.settings.auto_import =
                            !this.store.data.settings.auto_import;
                        this.store.mark_settings_dirty();
                        cx.notify();
                    }),
                )),
        )
        .into_any_element()
}
