use super::{card_title, field_caption, inline_toggle, tab_header};
use crate::app::QuorumApp;
use crate::i18n::{Lang, tr};
use crate::theme::{ACCENT_PRESETS, ThemeMode, em, rgb_u32, with_alpha};
use crate::ui::icons::icon;
use crate::ui::primitives::{
    SegmentedOption, badge, btn, btn_ghost, kbd_chip, section_card, segmented_slider,
};
use gpui::{AnyElement, Context, SharedString, div, prelude::*};

pub(super) fn render_general_tab(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;
    let settings = &app.store.data.settings;
    let is_dark = app.theme.mode == ThemeMode::Dark;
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
        ("Esc", "Menü / Suche / Dialog schließen oder Lauf stoppen"),
    ];
    let entity_theme = cx.entity().downgrade();
    let entity_lang = cx.entity().downgrade();

    div()
        .flex()
        .flex_col()
        .gap(em(16.0))
        .child(tab_header(
            theme,
            tr(lang, "Allgemein"),
            "Darstellung, Sprache, Workspace und Tastenkürzel.",
        ))
        .child(
            section_card(theme)
                .child(card_title(theme, "Darstellung", None))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .gap(em(14.0))
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .child(field_caption(theme, "Theme"))
                                .child(segmented_slider(
                                    "set-theme-slider",
                                    theme,
                                    vec![
                                        SegmentedOption {
                                            id: "theme-dark",
                                            label: tr(lang, "Dunkel").into(),
                                            icon: Some("moon"),
                                            dot: None,
                                        },
                                        SegmentedOption {
                                            id: "theme-light",
                                            label: tr(lang, "Hell").into(),
                                            icon: Some("sun"),
                                            dot: None,
                                        },
                                    ],
                                    if is_dark { 0 } else { 1 },
                                    move |idx, _win, cx| {
                                        let _ = entity_theme.update(cx, |app, cx| {
                                            app.set_theme_mode(
                                                if idx == 0 { "dark" } else { "light" },
                                                cx,
                                            );
                                        });
                                    },
                                )),
                        )
                        .child(
                            div()
                                .flex_1()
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
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(field_caption(theme, tr(lang, "Akzentfarbe")))
                        .child(div().flex().flex_wrap().gap(em(10.0)).children(
                            ACCENT_PRESETS.into_iter().map(|(name, hex)| {
                                let active = settings.accent.eq_ignore_ascii_case(hex);
                                let color_u32 =
                                    crate::theme::parse_hex_rgb(hex).unwrap_or(0x7c8cff);
                                div()
                                    .id(SharedString::from(format!("set-accent-{name}")))
                                    .w(em(28.0))
                                    .h(em(28.0))
                                    .rounded_full()
                                    .bg(rgb_u32(color_u32))
                                    .border_2()
                                    .border_color(if active {
                                        theme.text
                                    } else {
                                        gpui::transparent_black()
                                    })
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                                        this.set_accent(hex, cx);
                                    }))
                            }),
                        )),
                ),
        )
        .child(
            section_card(theme)
                .child(card_title(theme, "Leistung & Grafik", None))
                .child(
                    div()
                        .w_full()
                        .px(em(12.0))
                        .py(em(8.0))
                        .rounded(theme.radius_sm)
                        .bg(with_alpha(theme.base, 0.50))
                        .border_1()
                        .border_color(theme.border)
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(em(8.0))
                                .child(icon("cpu", 13.5, theme.ok))
                                .child(
                                    div()
                                        .text_size(em(11.5))
                                        .text_color(theme.muted)
                                        .child("GPU-Beschleunigung aktiv"),
                                ),
                        )
                        .child(
                            div()
                                .font_family("JetBrains Mono")
                                .text_size(em(10.5))
                                .text_color(theme.subtle)
                                .child("GPUI · Vulkan / WGPU nativ"),
                        ),
                ),
        )
        .child(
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
                )),
        )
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
        .child(
            section_card(theme)
                .child(card_title(theme, "Neue Chats", None))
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
                    "Letzten Chat beim Start öffnen",
                    "Stellt die zuletzt geöffnete Unterhaltung automatisch wieder her.",
                    remember,
                    false,
                    cx.listener(|this, _ev, _win, cx| {
                        let next = !this.store.data.settings.remember_last_chat.unwrap_or(true);
                        this.store.data.settings.remember_last_chat = Some(next);
                        this.store.mark_settings_dirty();
                        cx.notify();
                    }),
                )),
        )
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
