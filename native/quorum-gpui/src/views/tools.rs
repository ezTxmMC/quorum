use crate::app::QuorumApp;
use crate::i18n::tr;
use crate::state::catalog::{
    cli_commands, model_display_label, ordered_providers, provider_features, provider_meta,
};
use crate::state::store::ToastTone;
use crate::theme::{em, with_alpha};
use crate::ui::brand::{provider_dot, provider_mark};
use crate::ui::icons::icon;
use crate::ui::motion::spinning_icon;
use crate::ui::primitives::{
    badge, btn, btn_ghost, btn_primary, section_card, simple_tooltip, view_header,
};
use gpui::{AnyElement, ClipboardItem, Context, FontWeight, SharedString, div, prelude::*};

const CLI_PROVIDERS: &[&str] = &["claude", "codex", "antigravity", "kimi", "opencode"];

fn provider_bin(id: &str) -> &'static str {
    match id {
        "claude" => "claude",
        "codex" => "codex",
        "antigravity" => "agy",
        "kimi" => "kimi",
        "opencode" => "opencode",
        _ => "cli",
    }
}

pub fn render_tools_view(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;
    let providers: Vec<&'static str> = ordered_providers(&app.store.data.settings.provider_order)
        .into_iter()
        .filter(|p| CLI_PROVIDERS.contains(p))
        .collect();
    let active_provider = if CLI_PROVIDERS.contains(&app.tools_provider.as_str()) {
        app.tools_provider.as_str()
    } else {
        providers.first().copied().unwrap_or("claude")
    };
    let meta = provider_meta(active_provider);
    let status = app.store.statuses.get(active_provider);
    let installed = status.is_some_and(|s| s.installed);
    let version = status
        .and_then(|s| s.version.clone())
        .unwrap_or_else(|| "–".to_owned());
    let path = status
        .and_then(|s| s.path.clone())
        .unwrap_or_else(|| "Nicht gefunden".to_owned());
    let detected_models: Vec<String> = status
        .map(|s| s.models.iter().map(model_display_label).collect())
        .unwrap_or_default();
    let bin_name = provider_bin(active_provider);
    let features = provider_features(active_provider);
    let commands = cli_commands(active_provider);
    let detecting = app.providers_detecting > 0;
    let active_cwd = app.active_tools_cwd();

    crate::ui::motion::smooth_scroll_y("tools-view-scroll")
        .size_full()
        .p(em(24.0))
        .flex()
        .flex_col()
        .items_center()
        .child(
            div()
                .w_full()
                .max_w(em(860.0))
                .flex()
                .flex_col()
                .gap(em(16.0))
                .child(view_header(
                    theme,
                    "wrench",
                    tr(lang, "CLI-Werkzeuge"),
                    tr(lang, "Provider-CLIs prüfen, erkennen und direkt ausführen"),
                ))
                .child(div().flex().flex_wrap().gap(em(6.0)).children(
                    providers.into_iter().map(|pid| {
                        let pm = provider_meta(pid);
                        let selected = pid == active_provider;
                        let is_installed = app.store.statuses.get(pid).is_some_and(|s| s.installed);
                        btn(theme)
                            .id(SharedString::from(format!("tools-prov-{pid}")))
                            .bg(if selected {
                                theme.accent_soft
                            } else {
                                theme.surface
                            })
                            .border_color(if selected {
                                with_alpha(theme.accent, 0.45)
                            } else {
                                theme.border
                            })
                            .text_color(if selected { theme.accent } else { theme.text })
                            .when(!is_installed && !selected, |b| b.opacity(0.65))
                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                if this.tools_provider != pid {
                                    this.tools_provider = pid.to_owned();
                                    this.tools_output.clear();
                                    this.tools_last_exit_code = None;
                                }
                                cx.notify();
                            }))
                            .child(provider_dot(pid, 7.0))
                            .child(pm.name)
                    }),
                ))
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
                                        .gap(em(10.0))
                                        .child(provider_mark(active_provider, 16.0))
                                        .child(
                                            div()
                                                .text_size(em(15.0))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(theme.text)
                                                .child(meta.name),
                                        )
                                        .child(badge(
                                            theme,
                                            bin_name,
                                            theme.muted,
                                            theme.overlay,
                                        ))
                                        .child(badge(
                                            theme,
                                            if installed {
                                                tr(lang, "Installiert")
                                            } else {
                                                tr(lang, "Fehlt")
                                            },
                                            if installed { theme.ok } else { theme.bad },
                                            if installed {
                                                theme.ok_soft
                                            } else {
                                                theme.bad_soft
                                            },
                                        )),
                                )
                                .child(
                                    btn(theme)
                                        .id("tools-redetect")
                                        .on_click(cx.listener(|this, _ev, _win, cx| {
                                            this.detect_providers_force(cx);
                                        }))
                                        .child(if detecting {
                                            spinning_icon(
                                                "tools-detect-spin",
                                                "refresh-cw",
                                                13.0,
                                                theme.muted,
                                            )
                                            .into_any_element()
                                        } else {
                                            icon("refresh-cw", 13.0, theme.muted)
                                        })
                                        .child(if detecting {
                                            tr(lang, "Prüft …")
                                        } else {
                                            tr(lang, "Neu erkennen")
                                        }),
                                ),
                        )
                        .child(
                            div()
                                .font_family("JetBrains Mono")
                                .text_size(em(11.5))
                                .text_color(theme.subtle)
                                .child(SharedString::from(format!(
                                    "Version: {version} · Pfad: {path}"
                                ))),
                        )
                        .child(
                            div()
                                .font_family("JetBrains Mono")
                                .text_size(em(11.0))
                                .text_color(theme.subtle)
                                .truncate()
                                .child(SharedString::from(format!(
                                    "Arbeitsordner: {}",
                                    if active_cwd.is_empty() {
                                        "–"
                                    } else {
                                        active_cwd.as_str()
                                    }
                                ))),
                        )
                        .when(!features.is_empty(), |card| {
                            card.child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(em(5.0))
                                    .child(
                                        div()
                                            .text_size(em(11.0))
                                            .text_color(theme.subtle)
                                            .child("Hub-Funktionen:"),
                                    )
                                    .children(features.iter().map(|feat| {
                                        badge(theme, *feat, theme.accent, theme.accent_soft)
                                    })),
                            )
                        })
                        .when(!detected_models.is_empty(), |card| {
                            card.child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(em(5.0))
                                    .child(
                                        div()
                                            .text_size(em(11.0))
                                            .text_color(theme.subtle)
                                            .child(SharedString::from(format!(
                                                "Erkannte Modelle ({}):",
                                                detected_models.len()
                                            ))),
                                    )
                                    .children(detected_models.into_iter().take(12).map(|m| {
                                        badge(theme, m, theme.muted, theme.overlay)
                                    })),
                            )
                        })
                        .child(div().flex().flex_wrap().gap(em(6.0)).children(
                            commands.iter().map(|cmd| {
                                let args: Vec<String> =
                                    cmd.args.iter().map(|s| (*s).to_owned()).collect();
                                let prov = active_provider.to_owned();
                                let disabled = !installed || app.tools_running;
                                let tip = if !installed {
                                    "CLI nicht installiert".to_owned()
                                } else {
                                    format!("{} {} — {}", bin_name, cmd.args.join(" "), cmd.hint)
                                };
                                btn(theme)
                                    .id(SharedString::from(format!(
                                        "cli-quick-{active_provider}-{}",
                                        cmd.id
                                    )))
                                    .tooltip(simple_tooltip(*theme, tip, None))
                                    .when(disabled, |b| b.opacity(0.55))
                                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                                        if !installed {
                                            this.set_toast_tone(
                                                "Diese CLI ist auf diesem System nicht installiert.",
                                                ToastTone::Warn,
                                                cx,
                                            );
                                            return;
                                        }
                                        if this.tools_running {
                                            return;
                                        }
                                        this.run_cli_tool(&prov, args.clone(), cx);
                                    }))
                                    .child(icon(cmd.icon, 12.5, theme.muted))
                                    .child(cmd.label)
                            }),
                        )),
                )
                .child(
                    section_card(theme)
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(em(8.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(em(7.0))
                                        .child(icon("square-terminal", 14.0, theme.muted))
                                        .child(
                                            div()
                                                .text_size(em(12.5))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(theme.text)
                                                .child("Eigener CLI-Befehl & Ausgabe"),
                                        )
                                        .when_some(app.tools_last_exit_code, |row, (ok, code)| {
                                            let lbl = match code {
                                                Some(c) => format!("Exit {c}"),
                                                None if ok => "OK".to_owned(),
                                                None => "Fehler".to_owned(),
                                            };
                                            row.child(badge(
                                                theme,
                                                lbl,
                                                if ok { theme.ok } else { theme.bad },
                                                if ok { theme.ok_soft } else { theme.bad_soft },
                                            ))
                                        }),
                                )
                                .when(!app.tools_output.is_empty(), |row| {
                                    let out_copy = app.tools_output.clone();
                                    row.child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(em(4.0))
                                            .child(
                                                btn_ghost(theme)
                                                    .id("tools-copy-out")
                                                    .px(em(8.0))
                                                    .py(em(3.0))
                                                    .text_size(em(11.5))
                                                    .on_click(cx.listener(
                                                        move |this, _ev, _win, cx| {
                                                            cx.write_to_clipboard(
                                                                ClipboardItem::new_string(
                                                                    out_copy.clone(),
                                                                ),
                                                            );
                                                            this.set_toast_tone(
                                                                "Ausgabe kopiert.",
                                                                ToastTone::Ok,
                                                                cx,
                                                            );
                                                        },
                                                    ))
                                                    .child(icon("copy", 12.0, theme.muted))
                                                    .child("Kopieren"),
                                            )
                                            .child(
                                                btn_ghost(theme)
                                                    .id("tools-clear-out")
                                                    .px(em(8.0))
                                                    .py(em(3.0))
                                                    .text_size(em(11.5))
                                                    .on_click(cx.listener(|this, _ev, _win, cx| {
                                                        this.tools_output.clear();
                                                        this.tools_last_exit_code = None;
                                                        cx.notify();
                                                    }))
                                                    .child(icon("trash-2", 12.0, theme.subtle))
                                                    .child("Leeren"),
                                            ),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(em(8.0))
                                .child(
                                    div()
                                        .px(em(8.0))
                                        .py(em(5.0))
                                        .rounded(theme.radius_sm)
                                        .bg(theme.overlay)
                                        .border_1()
                                        .border_color(theme.border)
                                        .font_family("JetBrains Mono")
                                        .text_size(em(12.0))
                                        .text_color(theme.accent)
                                        .child(bin_name),
                                )
                                .child(div().flex_1().child(app.tools_cmd_input.clone()))
                                .child(
                                    btn_primary(theme)
                                        .id("tools-run-custom")
                                        .when(!installed || app.tools_running, |b| b.opacity(0.55))
                                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                                            if !installed {
                                                this.set_toast_tone(
                                                    "Diese CLI ist auf diesem System nicht installiert.",
                                                    ToastTone::Warn,
                                                    cx,
                                                );
                                                return;
                                            }
                                            if !this.tools_running {
                                                this.run_tools_command(cx);
                                            }
                                        }))
                                        .child(if app.tools_running {
                                            spinning_icon(
                                                "tools-run-spin",
                                                "loader-circle",
                                                12.5,
                                                theme.accent_fg,
                                            )
                                            .into_any_element()
                                        } else {
                                            icon("play", 12.5, theme.accent_fg)
                                        })
                                        .child(if app.tools_running {
                                            "Läuft …"
                                        } else {
                                            "Ausführen"
                                        }),
                                ),
                        )
                        .child(
                            div()
                                .w_full()
                                .min_h(em(180.0))
                                .p(em(10.0))
                                .rounded(theme.radius_sm)
                                .bg(theme.base)
                                .border_1()
                                .border_color(theme.border)
                                .font_family("JetBrains Mono")
                                .text_size(em(11.5))
                                .line_height(em(17.0))
                                .text_color(theme.text)
                                .child(SharedString::from(if app.tools_output.is_empty() {
                                    "Klicke oben einen Diagnose-Befehl an oder gib Argumente ein."
                                        .to_owned()
                                } else {
                                    app.tools_output.clone()
                                })),
                        ),
                ),
        )
        .into_any_element()
}
