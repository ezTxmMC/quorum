use crate::app::QuorumApp;
use crate::i18n::{Lang, tr};
use crate::state::catalog::{ordered_providers, provider_meta};
use crate::state::store::{Route, SettingsTab};
use crate::theme::{ACCENT_PRESETS, Theme, ThemeMode, em, rgb_u32, with_alpha};
use crate::ui::brand::provider_mark;
use crate::ui::icons::icon;
use crate::ui::markdown::fmt_tokens;
use crate::ui::motion::{backdrop_in, pop_in, spinning_icon};
use crate::ui::primitives::{
    badge, btn, btn_danger, btn_ghost, btn_primary, icon_btn, island_float, section_card,
    toggle_switch_animated,
};
use gpui::{AnyElement, Context, FontWeight, SharedString, div, prelude::*, relative};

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
                                        nav.children(tabs.into_iter().map(|(tab, ico, label)| {
                                            let selected = tab == active_tab;
                                            div()
                                                .id(SharedString::from(format!("set-tab-{label}")))
                                                .w_full()
                                                .px(em(9.0))
                                                .py(em(7.0))
                                                .rounded(theme.radius_sm)
                                                .flex()
                                                .items_center()
                                                .gap(em(8.0))
                                                .cursor_pointer()
                                                .bg(if selected {
                                                    theme.active
                                                } else {
                                                    gpui::transparent_black()
                                                })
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
                                                .hover(|s| s.bg(theme.hover).text_color(theme.text))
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
                                        }))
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
                                    .child(match active_tab {
                                        SettingsTab::General => render_general_tab(app, cx),
                                        SettingsTab::Chat => render_chat_tab(app, cx),
                                        SettingsTab::Providers => render_providers_tab(app, cx),
                                        SettingsTab::Terminal => render_terminal_tab(app, cx),
                                        SettingsTab::Remote => render_remote_settings_tab(app, cx),
                                        SettingsTab::Usage => render_usage_tab(app, cx),
                                        SettingsTab::Updates => render_updates_tab(app, cx),
                                    }),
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
        ("Strg+,", "Einstellungen öffnen"),
        ("Esc", "Dialog oder Menü schließen"),
    ];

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
                                .child(
                                    div()
                                        .w_full()
                                        .p(em(2.0))
                                        .rounded(theme.radius_sm)
                                        .bg(with_alpha(theme.base, 0.60))
                                        .border_1()
                                        .border_color(theme.border)
                                        .flex()
                                        .gap(em(2.0))
                                        .child(
                                            div()
                                                .id("set-theme-dark")
                                                .flex_1()
                                                .py(em(6.0))
                                                .rounded(em(5.0))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .gap(em(6.0))
                                                .cursor_pointer()
                                                .text_size(em(12.0))
                                                .font_weight(FontWeight::MEDIUM)
                                                .bg(if is_dark {
                                                    theme.overlay
                                                } else {
                                                    gpui::transparent_black()
                                                })
                                                .text_color(if is_dark {
                                                    theme.text
                                                } else {
                                                    theme.subtle
                                                })
                                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                                    this.set_theme_mode("dark", cx);
                                                }))
                                                .child(icon(
                                                    "moon",
                                                    13.0,
                                                    if is_dark { theme.text } else { theme.subtle },
                                                ))
                                                .child(tr(lang, "Dunkel")),
                                        )
                                        .child(
                                            div()
                                                .id("set-theme-light")
                                                .flex_1()
                                                .py(em(6.0))
                                                .rounded(em(5.0))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .gap(em(6.0))
                                                .cursor_pointer()
                                                .text_size(em(12.0))
                                                .font_weight(FontWeight::MEDIUM)
                                                .bg(if !is_dark {
                                                    theme.overlay
                                                } else {
                                                    gpui::transparent_black()
                                                })
                                                .text_color(if !is_dark {
                                                    theme.text
                                                } else {
                                                    theme.subtle
                                                })
                                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                                    this.set_theme_mode("light", cx);
                                                }))
                                                .child(icon(
                                                    "sun",
                                                    13.0,
                                                    if !is_dark {
                                                        theme.text
                                                    } else {
                                                        theme.subtle
                                                    },
                                                ))
                                                .child(tr(lang, "Hell")),
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .child(field_caption(theme, tr(lang, "Sprache")))
                                .child(
                                    div()
                                        .w_full()
                                        .p(em(2.0))
                                        .rounded(theme.radius_sm)
                                        .bg(with_alpha(theme.base, 0.60))
                                        .border_1()
                                        .border_color(theme.border)
                                        .flex()
                                        .gap(em(2.0))
                                        .child(
                                            div()
                                                .id("set-lang-de")
                                                .flex_1()
                                                .py(em(6.0))
                                                .rounded(em(5.0))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .cursor_pointer()
                                                .text_size(em(12.0))
                                                .font_weight(FontWeight::MEDIUM)
                                                .bg(if lang == Lang::De {
                                                    theme.overlay
                                                } else {
                                                    gpui::transparent_black()
                                                })
                                                .text_color(if lang == Lang::De {
                                                    theme.text
                                                } else {
                                                    theme.subtle
                                                })
                                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                                    this.set_language(Lang::De, cx);
                                                }))
                                                .child("Deutsch"),
                                        )
                                        .child(
                                            div()
                                                .id("set-lang-en")
                                                .flex_1()
                                                .py(em(6.0))
                                                .rounded(em(5.0))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .cursor_pointer()
                                                .text_size(em(12.0))
                                                .font_weight(FontWeight::MEDIUM)
                                                .bg(if lang == Lang::En {
                                                    theme.overlay
                                                } else {
                                                    gpui::transparent_black()
                                                })
                                                .text_color(if lang == Lang::En {
                                                    theme.text
                                                } else {
                                                    theme.subtle
                                                })
                                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                                    this.set_language(Lang::En, cx);
                                                }))
                                                .child("English"),
                                        ),
                                ),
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
    let font_size = app.store.data.settings.terminal.font_size.unwrap_or(13.0);

    div()
        .flex()
        .flex_col()
        .gap(em(16.0))
        .child(tab_header(
            theme,
            tr(app.lang, "Terminal"),
            "Shell-Programm und Darstellung des integrierten Chat-Terminals.",
        ))
        .child(
            section_card(theme)
                .child(card_title(
                    theme,
                    "Shell & Schriftgröße",
                    Some("Gilt für das integrierte Chat-Terminal."),
                ))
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
                        .gap(em(8.0))
                        .child(div().text_size(em(12.5)).text_color(theme.muted).child(
                            SharedString::from(format!("Schriftgröße: {font_size:.1} px")),
                        ))
                        .child(
                            icon_btn(theme, 28.0)
                                .id("term-font-minus")
                                .border_1()
                                .border_color(theme.border)
                                .bg(theme.surface)
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    let cur =
                                        this.store.data.settings.terminal.font_size.unwrap_or(13.0);
                                    this.store.data.settings.terminal.font_size =
                                        Some((cur - 0.5).max(10.0));
                                    this.store.dirty_profile = true;
                                    cx.notify();
                                }))
                                .child(icon("minus", 13.0, theme.text)),
                        )
                        .child(
                            icon_btn(theme, 28.0)
                                .id("term-font-plus")
                                .border_1()
                                .border_color(theme.border)
                                .bg(theme.surface)
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    let cur =
                                        this.store.data.settings.terminal.font_size.unwrap_or(13.0);
                                    this.store.data.settings.terminal.font_size =
                                        Some((cur + 0.5).min(22.0));
                                    this.store.dirty_profile = true;
                                    cx.notify();
                                }))
                                .child(icon("plus", 13.0, theme.text)),
                        ),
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
        .gap(em(16.0))
        .child(
            div()
                .flex()
                .items_start()
                .justify_between()
                .gap(em(12.0))
                .child(tab_header(
                    theme,
                    tr(app.lang, "Nutzung"),
                    "14-Tage-Token-Verbrauch über Claude Code, GPT Codex und Kimi Code.",
                ))
                .child(
                    btn(theme)
                        .id("usage-refresh-btn")
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            this.refresh_usage(cx);
                        }))
                        .child(if app.usage_loading {
                            spinning_icon("usage-refresh-spin", "refresh-cw", 13.0, theme.muted)
                                .into_any_element()
                        } else {
                            icon("refresh-cw", 13.0, theme.muted)
                        })
                        .child(if app.usage_loading {
                            "Lädt …"
                        } else {
                            "Aktualisieren"
                        }),
                ),
        )
        .child(
            div()
                .w_full()
                .flex()
                .gap(em(10.0))
                .child(usage_kpi_card(
                    theme,
                    "claude",
                    "Claude Code",
                    fmt_tokens(claude_14),
                ))
                .child(usage_kpi_card(
                    theme,
                    "codex",
                    "GPT Codex",
                    fmt_tokens(codex_14),
                ))
                .child(usage_kpi_card(
                    theme,
                    "kimi",
                    "Kimi Code",
                    fmt_tokens(kimi_14),
                )),
        )
        .child(
            section_card(theme)
                .child(card_title(theme, "Tagesverlauf (letzte 14 Tage)", None))
                .child(
                    div()
                        .w_full()
                        .h(em(136.0))
                        .flex()
                        .items_end()
                        .gap(em(6.0))
                        .pt(em(8.0))
                        .when(days.is_empty(), |d| {
                            d.items_center().justify_center().child(
                                div().text_size(em(12.0)).text_color(theme.subtle).child(
                                    if app.usage_loading {
                                        "Lade Verbrauchsdaten …"
                                    } else {
                                        "Noch keine Verbrauchsdaten für die letzten 14 Tage."
                                    },
                                ),
                            )
                        })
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
                                .gap(em(4.0))
                                .child(div().w_full().h(em(h)).rounded(em(4.0)).bg(theme.accent))
                                .child(
                                    div()
                                        .text_size(em(9.5))
                                        .text_color(theme.subtle)
                                        .child(SharedString::from(short_date)),
                                )
                        })),
                ),
        )
        .into_any_element()
}

fn usage_kpi_card(
    theme: &Theme,
    provider_id: &'static str,
    title: &'static str,
    value: String,
) -> AnyElement {
    div()
        .flex_1()
        .p(em(14.0))
        .rounded(theme.radius_lg)
        .bg(with_alpha(theme.surface, 0.55))
        .border_1()
        .border_color(theme.border)
        .flex()
        .flex_col()
        .gap(em(8.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(em(7.0))
                .child(provider_mark(provider_id, 13.0))
                .child(
                    div()
                        .text_size(em(12.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.muted)
                        .child(title),
                ),
        )
        .child(
            div()
                .text_size(em(21.0))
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

    div()
        .flex()
        .flex_col()
        .gap(em(16.0))
        .child(tab_header(
            theme,
            "Software-Updates",
            "Release-Kanal wählen und Updates mit SHA-256-Prüfung installieren.",
        ))
        .child(
            section_card(theme)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(card_title(
                            theme,
                            "Quorum-Updates",
                            Some("Schnelles natives Update mit SHA-256-Verifikation."),
                        ))
                        .child(badge(
                            theme,
                            format!("v{}", upd.current_version),
                            theme.accent,
                            theme.accent_soft,
                        )),
                )
                .child(
                    div()
                        .p(em(2.0))
                        .rounded(theme.radius_sm)
                        .bg(with_alpha(theme.base, 0.60))
                        .border_1()
                        .border_color(theme.border)
                        .flex()
                        .gap(em(2.0))
                        .children(
                            [("release", "Stabil"), ("beta", "Beta"), ("dev", "Dev")]
                                .into_iter()
                                .map(|(id, label)| {
                                    let selected = channel == id;
                                    div()
                                        .id(SharedString::from(format!("upd-ch-{id}")))
                                        .flex_1()
                                        .py(em(6.0))
                                        .rounded(em(5.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .text_size(em(12.0))
                                        .font_weight(FontWeight::MEDIUM)
                                        .bg(if selected {
                                            theme.overlay
                                        } else {
                                            gpui::transparent_black()
                                        })
                                        .text_color(if selected {
                                            theme.text
                                        } else {
                                            theme.subtle
                                        })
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
                        .gap(em(8.0))
                        .child(
                            btn_primary(theme)
                                .id("upd-check-btn")
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.check_updates(cx);
                                }))
                                .child(icon("refresh-cw", 13.0, theme.accent_fg))
                                .child("Auf Updates prüfen"),
                        )
                        .when(upd.status == "available", |d| {
                            d.child(
                                btn(theme)
                                    .id("upd-dl-btn")
                                    .on_click(cx.listener(|this, _ev, _win, cx| {
                                        this.download_update(cx);
                                    }))
                                    .child(icon("download", 13.0, theme.muted))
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
                                    .child(icon("sparkles", 13.0, theme.accent_fg))
                                    .child("Jetzt neu starten"),
                            )
                        }),
                )
                .child(
                    div()
                        .text_size(em(12.0))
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
                            .text_size(em(12.0))
                            .text_color(theme.bad)
                            .child(SharedString::from(err)),
                    )
                }),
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
