mod appearance;
mod general;
mod provider_api_acp;
mod provider_local_ollama;
mod provider_sandbox;
mod providers;
mod remote_updates;
mod security;
mod terminal;

use crate::app::QuorumApp;
use crate::i18n::tr;
use crate::state::store::SettingsTab;
use crate::theme::{Theme, em, with_alpha};
use crate::ui::icons::icon;
use crate::ui::motion::{
    SPRING_SNAPPY, backdrop_in, pop_in, smooth_scroll_y, spring_scalar, tab_enter,
};
use crate::ui::primitives::{icon_btn, island_float, toggle_switch_animated};
use crate::views::usage::render_usage_tab;
use appearance::render_appearance_tab;
use general::{render_chat_tab, render_general_tab};
use gpui::{
    AnimationExt, AnyElement, Context, FontWeight, SharedString, div, prelude::*, relative,
};
use providers::render_providers_tab;
use remote_updates::{render_remote_settings_tab, render_updates_tab};
use security::render_security_tab;
use terminal::render_terminal_tab;

struct SearchEntry {
    tab: SettingsTab,
    title: &'static str,
    keywords: &'static str,
}

const SETTINGS_INDEX: &[SearchEntry] = &[
    SearchEntry {
        tab: SettingsTab::General,
        title: "Sprache & Region",
        keywords: "sprache language deutsch english region",
    },
    SearchEntry {
        tab: SettingsTab::Appearance,
        title: "Farbschema & Paletten",
        keywords: "theme system dark light dunkel hell palette nord catppuccin midnight mitternacht rose salbei forest farbe design aussehen appearance",
    },
    SearchEntry {
        tab: SettingsTab::Appearance,
        title: "Akzentfarbe",
        keywords: "accent akzentfarbe hex farbe color indigo emerald cyan rose violet",
    },
    SearchEntry {
        tab: SettingsTab::Appearance,
        title: "Typografie, Schriftarten & Zoom",
        keywords: "font schrift schriftart code monospace zoom skalierung scale größe text",
    },
    SearchEntry {
        tab: SettingsTab::Appearance,
        title: "Ecken, Dichte & Chat-Layout",
        keywords: "ecken radius kantig weich rounded dichte kompakt spacious breite width bubble zeitstempel timestamps",
    },
    SearchEntry {
        tab: SettingsTab::Appearance,
        title: "Bewegung & Smooth Scroll",
        keywords: "animation bewegung reduce motion smooth scroll sanftes scrollen mausrad",
    },
    SearchEntry {
        tab: SettingsTab::General,
        title: "Leistung & Grafik",
        keywords: "hardwarebeschleunigung hardware acceleration gpu vulkan grafik performance rendering",
    },
    SearchEntry {
        tab: SettingsTab::General,
        title: "Workspace & Ausgeblendete Projekte",
        keywords: "projektordner folder workspace seitenleiste sidebar pin hidden projects ausgeblendete hotkey quick",
    },
    SearchEntry {
        tab: SettingsTab::General,
        title: "Tastenkürzel",
        keywords: "shortcuts tasten kürzel keyboard hotkeys strg ctrl",
    },
    SearchEntry {
        tab: SettingsTab::Chat,
        title: "Globaler System-Prompt",
        keywords: "overall global system prompt anweisungen instructions rules regeln alle chats",
    },
    SearchEntry {
        tab: SettingsTab::Chat,
        title: "Kompaktierung & Fallbacks",
        keywords: "compaction kompaktierung auto compact token threshold fallback limit standard provider",
    },
    SearchEntry {
        tab: SettingsTab::Chat,
        title: "Neue Chats & Import",
        keywords: "ältere older legacy modelle nutzung usage composer letzter chat remember import",
    },
    SearchEntry {
        tab: SettingsTab::Providers,
        title: "Anbieter, API, ACP, Ollama & Sandbox",
        keywords: "cli claude codex antigravity kimi opencode ollama local llama api acp sandbox install custom models hide sortieren deaktivieren system prompt modell effort modus binary pfad argumente",
    },
    SearchEntry {
        tab: SettingsTab::Security,
        title: "Docker, Zugriffsmodi & Experimental CodeArt",
        keywords: "docker container isolation zugriffsrechte zugriffsmodus container-only host info pc infos user-restricted docker socket sperre distro schutz unlimited root exploit codeart experimental selbst gecodete tools mcp",
    },
    SearchEntry {
        tab: SettingsTab::Terminal,
        title: "Terminal & Shell",
        keywords: "bash zsh fish shell pfad schriftgröße font nerd scrollback cursor theme",
    },
    SearchEntry {
        tab: SettingsTab::Remote,
        title: "Quorum Remote",
        keywords: "remote android handy mobile lan ip relay code passwort password argon2 devices",
    },
    SearchEntry {
        tab: SettingsTab::Usage,
        title: "Nutzung & Kontingente",
        keywords: "token kosten cost verbrauch usage limits statistik kimi claude codex credits",
    },
    SearchEntry {
        tab: SettingsTab::Updates,
        title: "Software-Updates",
        keywords: "update version kanal channel release beta dev sha256 notes",
    },
];

fn settings_tab_label(tab: SettingsTab, lang: crate::i18n::Lang) -> &'static str {
    match tab {
        SettingsTab::General => tr(lang, "Allgemein"),
        SettingsTab::Appearance => tr(lang, "Aussehen"),
        SettingsTab::Chat => "Chat",
        SettingsTab::Providers => tr(lang, "Anbieter"),
        SettingsTab::Security => tr(lang, "Sicherheit & Docker"),
        SettingsTab::Terminal => tr(lang, "Terminal"),
        SettingsTab::Remote => "Remote",
        SettingsTab::Usage => tr(lang, "Nutzung"),
        SettingsTab::Updates => tr(lang, "Updates"),
    }
}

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
        (SettingsTab::Appearance, "palette", tr(lang, "Aussehen")),
        (SettingsTab::Chat, "message-circle", "Chat"),
        (SettingsTab::Providers, "plug", tr(lang, "Anbieter")),
        (
            SettingsTab::Security,
            "shield",
            tr(lang, "Sicherheit & Docker"),
        ),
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
                    .rounded(theme.radius_lg)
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
                                                            .flex()
                                                            .flex_col()
                                                            .gap(em(1.0))
                                                            .child(
                                                                div()
                                                                    .text_size(em(12.0))
                                                                    .text_color(theme.text)
                                                                    .child(hit.title),
                                                            )
                                                            .child(
                                                                div()
                                                                    .text_size(em(10.0))
                                                                    .text_color(theme.subtle)
                                                                    .child(settings_tab_label(
                                                                        target_tab, lang,
                                                                    )),
                                                            ),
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
                                        app.store.updater.current_version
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
                                smooth_scroll_y("settings-content-scroll")
                                    .flex_1()
                                    .min_h_0()
                                    .p(em(24.0))
                                    .pr(em(48.0))
                                    .flex()
                                    .flex_col()
                                    .gap(em(18.0))
                                    .child(tab_enter(
                                        ("settings-tab-body", active_tab_idx),
                                        div().w_full().child(match active_tab {
                                            SettingsTab::General => render_general_tab(app, cx),
                                            SettingsTab::Appearance => {
                                                render_appearance_tab(app, cx)
                                            }
                                            SettingsTab::Chat => render_chat_tab(app, cx),
                                            SettingsTab::Providers => render_providers_tab(app, cx),
                                            SettingsTab::Security => render_security_tab(app, cx),
                                            SettingsTab::Terminal => render_terminal_tab(app, cx),
                                            SettingsTab::Remote => {
                                                render_remote_settings_tab(app, cx)
                                            }
                                            SettingsTab::Usage => render_usage_tab(app, cx),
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

pub(super) fn tab_header(theme: &Theme, title: &'static str, subtitle: &'static str) -> AnyElement {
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

pub(super) fn field_caption(theme: &Theme, label: &'static str) -> AnyElement {
    div()
        .mb(em(4.0))
        .text_size(em(11.5))
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.muted)
        .child(label)
        .into_any_element()
}

pub(super) fn card_title(
    theme: &Theme,
    title: &'static str,
    hint: Option<&'static str>,
) -> AnyElement {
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
pub(super) fn inline_toggle(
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
