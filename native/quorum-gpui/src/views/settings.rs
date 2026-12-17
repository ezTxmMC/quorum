use crate::app::QuorumApp;
use crate::i18n::{Lang, tr};
use crate::state::catalog::{ordered_providers, provider_meta};
use crate::state::store::{Route, SettingsTab};
use crate::state::usage::format_time_hm;
use crate::theme::{ACCENT_PRESETS, Theme, ThemeMode, em, rgb_u32, with_alpha};
use crate::ui::ansi::{TERMINAL_THEMES, resolve_terminal_theme};
use crate::ui::brand::provider_mark;
use crate::ui::icons::icon;
use crate::ui::motion::{
    SPRING_SNAPPY, backdrop_in, blinking_caret, pop_in, spinning_icon, spring_scalar, tab_enter,
};
use crate::ui::primitives::{
    SegmentedOption, animated_progress_bar, badge, btn, btn_danger, btn_ghost, btn_primary,
    icon_btn, island_float, section_card, segmented_slider, toggle_switch_animated,
};
use gpui::{
    AnimationExt, AnyElement, Context, FontWeight, SharedString, div, prelude::*, relative,
};

struct SearchEntry {
    tab: SettingsTab,
    title: &'static str,
    keywords: &'static str,
}

const SETTINGS_INDEX: &[SearchEntry] = &[
    SearchEntry {
        tab: SettingsTab::General,
        title: "Darstellung",
        keywords: "theme dunkel hell sprache language akzentfarbe farbe design",
    },
    SearchEntry {
        tab: SettingsTab::General,
        title: "Leistung & Grafik",
        keywords: "hardwarebeschleunigung gpu vulkan grafik performance rendering",
    },
    SearchEntry {
        tab: SettingsTab::General,
        title: "Workspace",
        keywords: "projektordner ordner seitenleiste sidebar anheften",
    },
    SearchEntry {
        tab: SettingsTab::General,
        title: "Tastenkürzel",
        keywords: "shortcuts tasten kürzel keyboard strg",
    },
    SearchEntry {
        tab: SettingsTab::Chat,
        title: "Neue Chats & Modellauswahl",
        keywords: "ältere modelle nutzung chatbox letzter chat import",
    },
    SearchEntry {
        tab: SettingsTab::Providers,
        title: "Anbieter",
        keywords: "cli claude codex antigravity kimi opencode ollama api sortieren deaktivieren",
    },
    SearchEntry {
        tab: SettingsTab::Terminal,
        title: "Terminal & Shell",
        keywords: "bash zsh fish shell pfad schriftgröße font",
    },
    SearchEntry {
        tab: SettingsTab::Remote,
        title: "Quorum Remote",
        keywords: "remote android handy mobile lan ip relay code passwort argon2",
    },
    SearchEntry {
        tab: SettingsTab::Usage,
        title: "Nutzung & Kontingente",
        keywords: "token kosten verbrauch limits statistik kimi claude codex",
    },
    SearchEntry {
        tab: SettingsTab::Updates,
        title: "Software-Updates",
        keywords: "update version kanal release beta dev sha256",
    },
];

pub fn render_settings_modal(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let Some(active_tab) = app.store.settings_tab else {
        return div().into_any_element();
    };
    let theme = &app.theme;
    let lang = app.lang;
    let search_query = app.settings_search.read(cx).text().trim().to_lowercase();

    let tabs = [
        (
            SettingsTab::General,
            "sliders-horizontal",
            tr(lang, "Allgemein"),
        ),
        (SettingsTab::Chat, "message-circle", "Chat"),
        (SettingsTab::Providers, "plug", tr(lang, "Anbieter")),
        (
            SettingsTab::Terminal,
            "square-terminal",
            tr(lang, "Terminal"),
        ),
        (SettingsTab::Remote, "smartphone", "Remote"),
        (
            SettingsTab::Usage,
            "chart-no-axes-column",
            tr(lang, "Nutzung"),
        ),
        (SettingsTab::Updates, "sparkles", tr(lang, "Updates")),
    ];

    let active_tab_idx = tabs
        .iter()
        .position(|(tab, _, _)| *tab == active_tab)
        .unwrap_or(0);

    let search_hits: Vec<&SearchEntry> = if search_query.is_empty() {
        Vec::new()
    } else {
        SETTINGS_INDEX
            .iter()
            .filter(|e| {
                e.title.to_lowercase().contains(&search_query) || e.keywords.contains(&search_query)
            })
            .collect()
    };

    backdrop_in(
        "settings-modal-bg",
        div()
            .id("settings-backdrop")
            .absolute()
            .inset_0()
            .bg(with_alpha(theme.base, 0.58))
            .flex()
            .items_center()
            .justify_center()
            .on_click(cx.listener(|this, _ev, _win, cx| {
                this.store.settings_tab = None;
                cx.notify();
            }))
            .child(pop_in(
                "settings-modal-pop",
                island_float(theme)
                    .id("settings-modal-shell")
                    .w(em(980.0))
                    .max_w(relative(0.94))
                    .h(em(690.0))
                    .max_h(relative(0.90))
                    .rounded(em(14.0))
                    .flex()
                    .overflow_hidden()
                    .on_click(|_ev, _win, cx| cx.stop_propagation())
                    .child(
                        div()
                            .w(em(208.0))
                            .h_full()
                            .bg(with_alpha(theme.surface, 0.80))
                            .border_r_1()
                            .border_color(theme.border)
                            .p(em(12.0))
                            .flex()
                            .flex_col()
                            .gap(em(10.0))
                            .child(
                                div()
                                    .px(em(6.0))
                                    .text_size(em(13.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.text)
                                    .child(tr(lang, "Einstellungen")),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .px(em(8.0))
                                    .py(em(4.0))
                                    .rounded(theme.radius_sm)
                                    .bg(theme.input)
                                    .border_1()
                                    .border_color(theme.border)
                                    .flex()
                                    .items_center()
                                    .gap(em(6.0))
                                    .child(icon("search", 13.0, theme.subtle))
                                    .child(
                                        div().flex_1().min_w_0().child(app.settings_search.clone()),
                                    )
                                    .when(!search_query.is_empty(), |row| {
                                        row.child(
                                            div()
                                                .id("set-search-clear")
                                                .cursor_pointer()
                                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                                    this.settings_search
                                                        .update(cx, |i, cx| i.clear(cx));
                                                    cx.notify();
                                                }))
                                                .child(icon("x", 11.5, theme.subtle)),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_h_0()
                                    .flex()
                                    .flex_col()
                                    .gap(em(2.0))
                                    .when(!search_query.is_empty(), |nav| {
                                        nav.when(search_hits.is_empty(), |d| {
                                            d.child(
                                                div()
                                                    .px(em(8.0))
                                                    .py(em(6.0))
                                                    .text_size(em(11.5))
                                                    .text_color(theme.subtle)
                                                    .child("Keine Treffer."),
                                            )
                                        })
                                        .children(
                                            search_hits.into_iter().map(|hit| {
                                                let target_tab = hit.tab;
                                                div()
                                                    .id(SharedString::from(format!(
                                                        "set-hit-{}",
                                                        hit.title
                                                    )))
                                                    .w_full()
                                                    .px(em(9.0))
                                                    .py(em(7.0))
                                                    .rounded(theme.radius_sm)
                                                    .cursor_pointer()
                                                    .hover(|s| s.bg(theme.hover))
                                                    .on_click(cx.listener(
                                                        move |this, _ev, _win, cx| {
                                                            this.settings_search
                                                                .update(cx, |i, cx| i.clear(cx));
                                                            this.open_settings(target_tab, cx);
                                                        },
                                                    ))
                                                    .child(
                                                        div()
                                                            .text_size(em(12.0))
                                                            .text_color(theme.text)
                                                            .child(hit.title),
                                                    )
                                            }),
                                        )
                                    })
                                    .when(search_query.is_empty(), |nav| {
                                        let active_bg = theme.active;
                                        let accent = theme.accent;
                                        let max_idx = tabs.len().saturating_sub(1) as f32;
                                        nav.child(
                                            div()
                                                .relative()
                                                .w_full()
                                                .flex()
                                                .flex_col()
                                                .gap(em(2.0))
                                                .child(
                                                    div()
                                                        .absolute()
                                                        .left_0()
                                                        .right_0()
                                                        .h(em(32.0))
                                                        .rounded(theme.radius_sm)
                                                        .bg(active_bg)
                                                        .child(
                                                            div()
                                                                .absolute()
                                                                .left(em(0.0))
                                                                .top(em(7.0))
                                                                .bottom(em(7.0))
                                                                .w(em(2.5))
                                                                .rounded_full()
                                                                .bg(accent),
                                                        )
                                                        .with_spring(
                                                            "settings-nav-pill",
                                                            spring_scalar(
                                                                SPRING_SNAPPY,
                                                                active_tab_idx as f32,
                                                            ),
                                                            move |pill, pos| {
                                                                let y = pos
                                                                    .clamp(-0.08, max_idx + 0.08)
                                                                    * 34.0;
                                                                pill.top(em(y))
                                                            },
                                                        ),
                                                )
                                                .children(tabs.into_iter().map(
                                                    |(tab, ico, label)| {
                                                        let selected = tab == active_tab;
                                                        div()
                                                            .id(SharedString::from(format!(
                                                                "set-tab-{label}"
                                                            )))
                                                            .relative()
                                                            .w_full()
                                                            .h(em(32.0))
                                                            .px(em(10.0))
                                                            .rounded(theme.radius_sm)
                                                            .flex()
                                                            .items_center()
                                                            .gap(em(8.0))
                                                            .cursor_pointer()
                                                            .text_size(em(12.5))
                                                            .font_weight(if selected {
                                                                FontWeight::MEDIUM
                                                            } else {
                                                                FontWeight::NORMAL
                                                            })
                                                            .text_color(if selected {
                                                                theme.text
                                                            } else {
                                                                theme.muted
                                                            })
                                                            .hover(|s| {
                                                                s.bg(with_alpha(theme.hover, 0.70))
                                                                    .text_color(theme.text)
                                                            })
                                                            .on_click(cx.listener(
                                                                move |this, _ev, _win, cx| {
                                                                    this.open_settings(tab, cx);
                                                                },
                                                            ))
                                                            .child(icon(
                                                                ico,
                                                                14.0,
                                                                if selected {
                                                                    theme.accent
                                                                } else {
                                                                    theme.subtle
                                                                },
                                                            ))
                                                            .child(label)
                                                    },
                                                )),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .px(em(6.0))
                                    .font_family("JetBrains Mono")
                                    .text_size(em(10.5))
                                    .text_color(theme.subtle)
                                    .child(SharedString::from(format!(
                                        "Quorum v{}",
                                        env!("CARGO_PKG_VERSION")
                                    ))),
                            ),
                    )
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .bg(with_alpha(theme.island, 0.92))
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .id("settings-content-scroll")
                                    .flex_1()
                                    .min_h_0()
                                    .overflow_y_scroll()
                                    .p(em(24.0))
                                    .pr(em(48.0))
                                    .flex()
                                    .flex_col()
                                    .gap(em(18.0))
                                    .child(tab_enter(
                                        ("settings-tab-body", active_tab_idx),
                                        div().w_full().child(match active_tab {
                                            SettingsTab::General => render_general_tab(app, cx),
                                            SettingsTab::Chat => render_chat_tab(app, cx),
                                            SettingsTab::Providers => render_providers_tab(app, cx),
                                            SettingsTab::Terminal => render_terminal_tab(app, cx),
                                            SettingsTab::Remote => {
                                                render_remote_settings_tab(app, cx)
                                            }
                                            SettingsTab::Usage => {
                                                crate::views::usage::render_usage_tab(app, cx)
                                            }
                                            SettingsTab::Updates => render_updates_tab(app, cx),
                                        }),
                                    )),
                            )
                            .child(
                                icon_btn(theme, 28.0)
                                    .id("settings-close-btn")
                                    .absolute()
                                    .top(em(14.0))
                                    .right(em(14.0))
                                    .on_click(cx.listener(|this, _ev, _win, cx| {
                                        this.store.settings_tab = None;
                                        cx.notify();
                                    }))
                                    .child(icon("x", 15.0, theme.muted)),
                            ),
                    ),
            )),
    )
    .into_any_element()
}

fn tab_header(theme: &Theme, title: &'static str, subtitle: &'static str) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(em(2.0))
        .child(
            div()
                .text_size(em(17.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text)
                .child(title),
        )
        .child(
            div()
                .text_size(em(12.5))
                .text_color(theme.muted)
                .child(subtitle),
        )
        .into_any_element()
}

fn field_caption(theme: &Theme, label: &'static str) -> AnyElement {
    div()
        .mb(em(4.0))
        .text_size(em(11.5))
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.muted)
        .child(label)
        .into_any_element()
}

fn render_general_tab(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;
    let settings = &app.store.data.settings;
    let is_dark = app.theme.mode == ThemeMode::Dark;
    let shortcuts = [
        ("Strg+B", "Seitenleiste ein-/ausblenden"),
        ("Strg+N", "Neuer Chat"),
        ("Strg+`", "Terminal des Chats"),
        ("Strg+,", "Einstellungen öffnen"),
        ("Esc", "Dialog oder Menü schließen"),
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
                                .child(
                                    div()
                                        .px(em(6.0))
                                        .py(em(2.0))
                                        .rounded(em(5.0))
                                        .bg(theme.surface)
                                        .border_1()
                                        .border_color(theme.border)
                                        .font_family("JetBrains Mono")
                                        .text_size(em(10.5))
                                        .text_color(theme.muted)
                                        .child(keys),
                                )
                        })),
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
        .gap(em(16.0))
        .child(tab_header(
            theme,
            "Chat",
            "Standardverhalten für neue Chats, Modellauswahl und Import.",
        ))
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
                        this.store.dirty_profile = true;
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
                        this.store.dirty_profile = true;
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
                        this.store.dirty_profile = true;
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
                        this.store.dirty_profile = true;
                        cx.notify();
                    }),
                )),
        )
        .into_any_element()
}

fn render_providers_tab(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let order = ordered_providers(&app.store.data.settings.provider_order);
    let disabled = &app.store.data.settings.disabled_providers;

    div()
        .flex()
        .flex_col()
        .gap(em(14.0))
        .child(
            div()
                .flex()
                .items_start()
                .justify_between()
                .gap(em(12.0))
                .child(tab_header(
                    theme,
                    tr(app.lang, "Anbieter"),
                    "Reihenfolge festlegen, Anbieter aktivieren oder deaktivieren.",
                ))
                .child(
                    btn(theme)
                        .id("set-prov-redetect")
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            this.detect_providers(cx);
                        }))
                        .child(if app.usage_loading {
                            spinning_icon("usage-refresh-spin", "refresh-cw", 13.0, theme.muted)
                                .into_any_element()
                        } else {
                            icon("refresh-cw", 13.0, theme.muted)
                        })
                        .child("Anbieter prüfen"),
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
                .px(em(14.0))
                .py(em(10.0))
                .rounded(theme.radius_lg)
                .bg(with_alpha(theme.surface, 0.55))
                .border_1()
                .border_color(theme.border)
                .when(is_disabled, |d| d.opacity(0.55))
                .flex()
                .items_center()
                .justify_between()
                .gap(em(10.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(em(10.0))
                        .min_w_0()
                        .child(provider_mark(pid, 16.0))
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
                                                .text_size(em(13.0))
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
                                .child(div().text_size(em(11.0)).text_color(theme.subtle).child(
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
                        .gap(em(4.0))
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
                                icon_btn(theme, 26.0)
                                    .id(SharedString::from(format!("prov-up-{pid}")))
                                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                                        this.move_provider(&pid_up, -1, cx);
                                    }))
                                    .child(icon("arrow-up", 13.0, theme.muted)),
                            )
                        })
                        .when(idx + 1 < total, |d| {
                            d.child(
                                icon_btn(theme, 26.0)
                                    .id(SharedString::from(format!("prov-dn-{pid}")))
                                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                                        this.move_provider(&pid_down, 1, cx);
                                    }))
                                    .child(icon("arrow-down", 13.0, theme.muted)),
                            )
                        })
                        .child(
                            div()
                                .id(SharedString::from(format!("prov-en-{pid}")))
                                .ml(em(4.0))
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    this.toggle_provider_enabled(&pid_toggle, cx);
                                }))
                                .child(toggle_switch_animated(
                                    SharedString::from(format!("prov-switch-{pid}")),
                                    theme,
                                    !is_disabled,
                                    false,
                                )),
                        ),
                )
        }))
        .into_any_element()
}

fn render_terminal_tab(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let ts = &app.store.data.settings.terminal;
    let font_size = ts.font_size.unwrap_or(13.0);
    let line_height = ts.line_height.unwrap_or(1.35);
    let active_theme_id = ts.theme.as_deref().unwrap_or("app");
    let cursor_style = ts.cursor_style.as_deref().unwrap_or("block");
    let cursor_blink = ts.cursor_blink.unwrap_or(true);
    let active_shell = ts.shell.as_deref().unwrap_or("");
    let resolved = resolve_terminal_theme(Some(active_theme_id), theme);
    let cursor_idx = match cursor_style {
        "bar" => 1,
        "underline" => 2,
        _ => 0,
    };
    let shells = app.store.terminal_shells.clone();
    let shell_display = shells
        .iter()
        .find(|s| s.path == active_shell)
        .map(|s| s.name.clone())
        .unwrap_or_else(|| {
            if active_shell.is_empty() {
                "System-Standard".to_owned()
            } else {
                active_shell
                    .rsplit(['/', '\\'])
                    .next()
                    .unwrap_or(active_shell)
                    .to_owned()
            }
        });
    let entity_cursor = cx.entity().downgrade();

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
                    tr(app.lang, "Terminal"),
                    "Shell-Auswahl, Farbschema, Schrift und Cursor für alle Chat-Terminals.",
                ))
                .child(
                    btn_ghost(theme)
                        .id("term-reset-defaults")
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            this.store.data.settings.terminal =
                                crate::state::models::TerminalSettings::default();
                            this.settings_shell_input.update(cx, |i, cx| i.clear(cx));
                            this.store.mark_dirty();
                            this.set_toast("Terminal-Einstellungen zurückgesetzt.", cx);
                        }))
                        .child(icon("rotate-ccw", 12.5, theme.muted))
                        .child("Zurücksetzen"),
                ),
        )
        .child(
            div()
                .w_full()
                .p(em(14.0))
                .rounded(theme.radius_lg)
                .bg(resolved.bg)
                .border_1()
                .border_color(theme.border_strong)
                .font_family("JetBrains Mono")
                .text_size(em(font_size))
                .line_height(em(font_size * line_height))
                .text_color(resolved.fg)
                .flex()
                .flex_col()
                .gap(em(2.0))
                .child(
                    div()
                        .mb(em(4.0))
                        .text_size(em(10.5))
                        .opacity(0.60)
                        .child(SharedString::from(shell_display)),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .child(div().text_color(resolved.ansi[2]).child("user@quorum"))
                        .child(":")
                        .child(div().text_color(resolved.ansi[4]).child("~/projekt"))
                        .child("$ git status"),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(em(8.0))
                        .child(div().text_color(resolved.ansi[1]).child("modified:"))
                        .child("src/shell/terminal.rs"),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(em(6.0))
                        .child(div().text_color(resolved.ansi[3]).child("warning:"))
                        .child("2 files changed")
                        .child(render_preview_cursor(
                            cursor_style,
                            cursor_blink,
                            resolved.cursor,
                            font_size,
                        )),
                ),
        )
        .child(
            section_card(theme)
                .child(card_title(
                    theme,
                    "Shell",
                    Some("Wähle eine erkannte Shell oder gib einen eigenen Pfad an."),
                ))
                .when(!shells.is_empty(), |card| {
                    card.child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(em(6.0))
                            .child(shell_chip(
                                theme,
                                "term-shell-sys",
                                "System-Standard",
                                active_shell.is_empty(),
                                cx.listener(|this, _ev, _win, cx| {
                                    this.store.data.settings.terminal.shell = None;
                                    this.settings_shell_input.update(cx, |i, cx| i.clear(cx));
                                    this.store.mark_dirty();
                                    cx.notify();
                                }),
                            ))
                            .children(shells.into_iter().map(|sh| {
                                let selected = active_shell == sh.path;
                                let path_owned = sh.path.clone();
                                shell_chip(
                                    theme,
                                    SharedString::from(format!("term-shell-{}", sh.id)),
                                    SharedString::from(sh.name),
                                    selected,
                                    cx.listener(move |this, _ev, _win, cx| {
                                        this.store.data.settings.terminal.shell =
                                            Some(path_owned.clone());
                                        this.settings_shell_input.update(cx, |i, cx| {
                                            i.set_text(path_owned.clone(), cx);
                                        });
                                        this.store.mark_dirty();
                                        cx.notify();
                                    }),
                                )
                            })),
                    )
                })
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(em(8.0))
                        .child(div().flex_1().child(app.settings_shell_input.clone()))
                        .child(
                            btn(theme)
                                .id("term-save-shell")
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    let val =
                                        this.settings_shell_input.read(cx).text().trim().to_owned();
                                    this.store.data.settings.terminal.shell =
                                        if val.is_empty() { None } else { Some(val) };
                                    this.store.mark_dirty();
                                    this.set_toast("Terminal-Shell gespeichert.", cx);
                                }))
                                .child("Speichern"),
                        ),
                ),
        )
        .child(
            section_card(theme)
                .child(card_title(
                    theme,
                    "Farbschema",
                    Some("Wird live im Terminal-Drawer übernommen."),
                ))
                .child({
                    let mut entries: Vec<(&'static str, &'static str, gpui::Hsla, gpui::Hsla)> =
                        vec![("app", "App", theme.base, theme.text)];
                    for pal in TERMINAL_THEMES {
                        entries.push((
                            pal.id,
                            pal.label,
                            rgb_u32(pal.background).into(),
                            rgb_u32(pal.foreground).into(),
                        ));
                    }
                    div()
                        .w_full()
                        .flex()
                        .flex_col()
                        .gap(em(8.0))
                        .children(entries.chunks(4).map(|row| {
                            div().w_full().flex().gap(em(8.0)).children(row.iter().map(
                                |&(id, label, bg, fg)| {
                                    let selected = active_theme_id == id;
                                    div()
                                        .id(SharedString::from(format!("term-theme-{id}")))
                                        .flex_1()
                                        .px(em(10.0))
                                        .py(em(8.0))
                                        .rounded(theme.radius_sm)
                                        .bg(bg)
                                        .border_1()
                                        .border_color(if selected {
                                            theme.accent
                                        } else {
                                            theme.border
                                        })
                                        .font_family("JetBrains Mono")
                                        .text_size(em(11.5))
                                        .text_color(fg)
                                        .cursor_pointer()
                                        .hover(|s| s.border_color(theme.accent))
                                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                                            this.store.data.settings.terminal.theme =
                                                Some(id.to_owned());
                                            this.store.mark_dirty();
                                            cx.notify();
                                        }))
                                        .child(label)
                                },
                            ))
                        }))
                }),
        )
        .child(
            section_card(theme)
                .child(card_title(theme, "Schrift & Cursor", None))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .gap(em(16.0))
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .gap(em(6.0))
                                .child(field_caption(theme, "Cursor-Stil"))
                                .child(segmented_slider(
                                    "term-cursor-slider",
                                    theme,
                                    vec![
                                        SegmentedOption {
                                            id: "cur-block",
                                            label: "Block".into(),
                                            icon: None,
                                            dot: None,
                                        },
                                        SegmentedOption {
                                            id: "cur-bar",
                                            label: "Strich".into(),
                                            icon: None,
                                            dot: None,
                                        },
                                        SegmentedOption {
                                            id: "cur-under",
                                            label: "Unterstrich".into(),
                                            icon: None,
                                            dot: None,
                                        },
                                    ],
                                    cursor_idx,
                                    move |idx, _win, cx| {
                                        let _ = entity_cursor.update(cx, |app, cx| {
                                            let style = match idx {
                                                1 => "bar",
                                                2 => "underline",
                                                _ => "block",
                                            };
                                            app.store.data.settings.terminal.cursor_style =
                                                Some(style.to_owned());
                                            app.store.mark_dirty();
                                            cx.notify();
                                        });
                                    },
                                )),
                        )
                        .child(
                            div()
                                .flex_1()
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
                                                .text_size(em(12.0))
                                                .text_color(theme.muted)
                                                .child(SharedString::from(format!(
                                                    "Schriftgröße: {font_size:.1} px"
                                                ))),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .gap(em(4.0))
                                                .child(
                                                    icon_btn(theme, 26.0)
                                                        .id("term-font-minus")
                                                        .border_1()
                                                        .border_color(theme.border)
                                                        .bg(theme.surface)
                                                        .on_click(cx.listener(
                                                            |this, _ev, _win, cx| {
                                                                let cur = this
                                                                    .store
                                                                    .data
                                                                    .settings
                                                                    .terminal
                                                                    .font_size
                                                                    .unwrap_or(13.0);
                                                                this.store
                                                                    .data
                                                                    .settings
                                                                    .terminal
                                                                    .font_size =
                                                                    Some((cur - 0.5).max(9.0));
                                                                this.store.mark_dirty();
                                                                cx.notify();
                                                            },
                                                        ))
                                                        .child(icon("minus", 12.0, theme.text)),
                                                )
                                                .child(
                                                    icon_btn(theme, 26.0)
                                                        .id("term-font-plus")
                                                        .border_1()
                                                        .border_color(theme.border)
                                                        .bg(theme.surface)
                                                        .on_click(cx.listener(
                                                            |this, _ev, _win, cx| {
                                                                let cur = this
                                                                    .store
                                                                    .data
                                                                    .settings
                                                                    .terminal
                                                                    .font_size
                                                                    .unwrap_or(13.0);
                                                                this.store
                                                                    .data
                                                                    .settings
                                                                    .terminal
                                                                    .font_size =
                                                                    Some((cur + 0.5).min(22.0));
                                                                this.store.mark_dirty();
                                                                cx.notify();
                                                            },
                                                        ))
                                                        .child(icon("plus", 12.0, theme.text)),
                                                ),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .child(
                                            div()
                                                .text_size(em(12.0))
                                                .text_color(theme.muted)
                                                .child(SharedString::from(format!(
                                                    "Zeilenhöhe: {line_height:.2}"
                                                ))),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .gap(em(4.0))
                                                .child(
                                                    icon_btn(theme, 26.0)
                                                        .id("term-lh-minus")
                                                        .border_1()
                                                        .border_color(theme.border)
                                                        .bg(theme.surface)
                                                        .on_click(cx.listener(
                                                            |this, _ev, _win, cx| {
                                                                let cur = this
                                                                    .store
                                                                    .data
                                                                    .settings
                                                                    .terminal
                                                                    .line_height
                                                                    .unwrap_or(1.35);
                                                                this.store
                                                                    .data
                                                                    .settings
                                                                    .terminal
                                                                    .line_height =
                                                                    Some((cur - 0.05).max(1.0));
                                                                this.store.mark_dirty();
                                                                cx.notify();
                                                            },
                                                        ))
                                                        .child(icon("minus", 12.0, theme.text)),
                                                )
                                                .child(
                                                    icon_btn(theme, 26.0)
                                                        .id("term-lh-plus")
                                                        .border_1()
                                                        .border_color(theme.border)
                                                        .bg(theme.surface)
                                                        .on_click(cx.listener(
                                                            |this, _ev, _win, cx| {
                                                                let cur = this
                                                                    .store
                                                                    .data
                                                                    .settings
                                                                    .terminal
                                                                    .line_height
                                                                    .unwrap_or(1.35);
                                                                this.store
                                                                    .data
                                                                    .settings
                                                                    .terminal
                                                                    .line_height =
                                                                    Some((cur + 0.05).min(1.8));
                                                                this.store.mark_dirty();
                                                                cx.notify();
                                                            },
                                                        ))
                                                        .child(icon("plus", 12.0, theme.text)),
                                                ),
                                        ),
                                ),
                        ),
                )
                .child(inline_toggle(
                    theme,
                    "set-term-blink",
                    "Blinkender Cursor",
                    "Lässt den Eingabe-Cursor im Terminal sanft pulsieren.",
                    cursor_blink,
                    false,
                    cx.listener(|this, _ev, _win, cx| {
                        let next = !this
                            .store
                            .data
                            .settings
                            .terminal
                            .cursor_blink
                            .unwrap_or(true);
                        this.store.data.settings.terminal.cursor_blink = Some(next);
                        this.store.mark_dirty();
                        cx.notify();
                    }),
                )),
        )
        .into_any_element()
}

fn shell_chip(
    theme: &Theme,
    id: impl Into<gpui::ElementId>,
    label: impl Into<SharedString>,
    selected: bool,
    on_click: impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
) -> AnyElement {
    div()
        .id(id)
        .px(em(10.0))
        .py(em(5.0))
        .rounded_full()
        .border_1()
        .border_color(if selected { theme.accent } else { theme.border })
        .bg(if selected {
            theme.accent_soft
        } else {
            with_alpha(theme.base, 0.55)
        })
        .text_size(em(11.5))
        .font_weight(if selected {
            FontWeight::MEDIUM
        } else {
            FontWeight::NORMAL
        })
        .text_color(if selected { theme.text } else { theme.muted })
        .cursor_pointer()
        .hover(|s| s.border_color(theme.border_strong).text_color(theme.text))
        .on_click(on_click)
        .child(label.into())
        .into_any_element()
}

fn render_preview_cursor(
    style: &str,
    blink: bool,
    color: gpui::Hsla,
    font_size: f32,
) -> AnyElement {
    if style == "bar" {
        if blink {
            return blinking_caret("term-prev-caret-bar", color).into_any_element();
        }
        return div()
            .w(em(2.0))
            .h(em(font_size * 1.1))
            .bg(color)
            .into_any_element();
    }
    let (w, h) = if style == "underline" {
        (font_size * 0.6, 2.0)
    } else {
        (font_size * 0.55, font_size * 1.08)
    };
    let block = div().w(em(w)).h(em(h)).rounded(em(1.5)).bg(color);
    if blink {
        return block
            .with_animation(
                "term-prev-caret-block",
                gpui::Animation::new(std::time::Duration::from_millis(1060))
                    .repeat()
                    .with_easing(gpui::pulsating_between(0.2, 1.0))
                    .with_max_fps(20.0),
                |el, alpha| el.opacity(alpha.clamp(0.2, 1.0)),
            )
            .into_any_element();
    }
    block.into_any_element()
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
        .child(section_card(theme).child(inline_toggle(
            theme,
            "set-remote-enabled",
            "Remote-Host auf diesem PC aktivieren",
            "Erlaubt Verbindungen von Quorum Remote (Android & Desktop).",
            enabled,
            false,
            cx.listener(|this, _ev, _win, cx| {
                let next = !this.store.data.settings.remote.enabled.unwrap_or(false);
                this.store.data.settings.remote.enabled = Some(next);
                this.store.dirty_profile = true;
                this.apply_remote_host_config(cx);
            }),
        )))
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
                        .child(div().w(em(110.0)).child(app.host_port_input.clone()))
                        .child(div().flex_1().child(app.host_relay_url_input.clone()))
                        .child(div().w(em(150.0)).child(app.host_relay_code_input.clone())),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(inline_toggle(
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
                                this.store.dirty_profile = true;
                                this.apply_remote_host_config(cx);
                            }),
                        ))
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
                .child(
                    div()
                        .flex()
                        .gap(em(8.0))
                        .child(div().flex_1().child(app.host_password_input.clone()))
                        .child(
                            btn_primary(theme)
                                .id("set-remote-pw-save")
                                .on_click(cx.listener(|this, _ev, _win, cx| {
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
                        }),
                ),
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
                                .child(icon("smartphone", 13.5, theme.muted))
                                .child(
                                    div()
                                        .text_size(em(12.5))
                                        .text_color(theme.text)
                                        .child(SharedString::from(dev.name.clone())),
                                ),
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

fn render_updates_tab(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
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
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.check_updates(cx);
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
                        this.store.mark_dirty();
                        cx.notify();
                    }),
                )),
        )
        .child(render_update_status_card(app, cx))
        .when(downloading, |d| {
            let pct = upd.progress.unwrap_or(35.0);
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
                                    .child(SharedString::from(format!("{} %", pct.round() as u32))),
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
        "available" | "ready" => {
            let is_ready = status == "ready";
            let tone = if is_ready { theme.ok } else { theme.accent };
            let soft = if is_ready {
                theme.ok_soft
            } else {
                theme.accent_soft
            };
            let ver = upd.latest_version.as_deref().unwrap_or("Neu");
            div()
                .w_full()
                .p(em(14.0))
                .rounded(theme.radius_lg)
                .bg(with_alpha(soft, 0.55))
                .border_1()
                .border_color(with_alpha(tone, 0.35))
                .flex()
                .items_center()
                .justify_between()
                .gap(em(12.0))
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
                                .child(
                                    div().text_size(em(11.5)).text_color(theme.muted).child(
                                        SharedString::from(
                                            upd.notes
                                                .clone()
                                                .unwrap_or_else(|| format!("Kanal: {channel}")),
                                        ),
                                    ),
                                ),
                        ),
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

fn card_title(theme: &Theme, title: &'static str, hint: Option<&'static str>) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(em(2.0))
        .child(
            div()
                .text_size(em(13.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text)
                .child(title),
        )
        .when_some(hint, |d, text| {
            d.child(
                div()
                    .text_size(em(11.5))
                    .text_color(theme.subtle)
                    .child(text),
            )
        })
        .into_any_element()
}

// Matches Toggle in src/components/ui.tsx: 32x18 switch pill on the LEFT of label + hint.
fn inline_toggle(
    theme: &Theme,
    id: &'static str,
    title: &'static str,
    hint: &'static str,
    checked: bool,
    danger: bool,
    on_click: impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
) -> AnyElement {
    div()
        .id(id)
        .w_full()
        .px(em(6.0))
        .py(em(5.0))
        .rounded(theme.radius_sm)
        .flex()
        .items_center()
        .gap(em(12.0))
        .cursor_pointer()
        .hover(|s| s.bg(theme.hover))
        .on_click(on_click)
        .child(toggle_switch_animated(
            SharedString::from(format!("sw-{id}")),
            theme,
            checked,
            danger,
        ))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(em(12.5))
                        .text_color(theme.text)
                        .child(title),
                )
                .child(
                    div()
                        .text_size(em(11.0))
                        .text_color(theme.subtle)
                        .truncate()
                        .child(hint),
                ),
        )
        .into_any_element()
}
