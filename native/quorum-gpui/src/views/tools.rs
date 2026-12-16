use crate::app::QuorumApp;
use crate::state::catalog::{PROVIDER_ORDER, cli_commands, provider_meta};
use crate::theme::em;
use crate::ui::brand::{provider_dot, provider_mark};
use crate::ui::icons::icon;
use crate::ui::primitives::{badge, btn, btn_primary, section_card};
use gpui::{AnyElement, Context, FontWeight, SharedString, div, prelude::*};

pub fn render_tools_view(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let active_provider = app.tools_provider.as_str();
    let meta = provider_meta(active_provider);
    let status = app.store.statuses.get(active_provider);
    let installed = status.is_some_and(|s| s.installed);
    let version = status
        .and_then(|s| s.version.clone())
        .unwrap_or_else(|| "–".to_owned());
    let path = status
        .and_then(|s| s.path.clone())
        .unwrap_or_else(|| "Nicht gefunden".to_owned());
    let commands = cli_commands(active_provider);

    div()
        .id("tools-view-scroll")
        .size_full()
        .overflow_y_scroll()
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
                .child(div().flex().flex_wrap().gap(em(6.0)).children(
                    PROVIDER_ORDER.iter().take(5).map(|&pid| {
                        let pm = provider_meta(pid);
                        let selected = pid == active_provider;
                        btn(theme)
                            .id(SharedString::from(format!("tools-prov-{pid}")))
                            .bg(if selected {
                                theme.accent_soft
                            } else {
                                theme.surface
                            })
                            .text_color(if selected { theme.accent } else { theme.text })
                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                this.tools_provider = pid.to_owned();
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
                                            if installed { "Installiert" } else { "Fehlt" },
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
                                            this.detect_providers(cx);
                                        }))
                                        .child(icon("refresh-cw", 13.0, theme.muted))
                                        .child("Neu erkennen"),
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
                        .child(div().flex().flex_wrap().gap(em(6.0)).children(
                            commands.iter().map(|cmd| {
                                let args: Vec<String> =
                                    cmd.args.iter().map(|s| (*s).to_owned()).collect();
                                let prov = active_provider.to_owned();
                                btn(theme)
                                    .id(SharedString::from(format!(
                                        "cli-quick-{active_provider}-{}",
                                        cmd.id
                                    )))
                                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                                        this.run_cli_tool(&prov, args.clone(), cx);
                                    }))
                                    .child(icon("terminal", 12.5, theme.muted))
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
                                .gap(em(7.0))
                                .child(icon("square-terminal", 14.0, theme.muted))
                                .child(
                                    div()
                                        .text_size(em(12.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.text)
                                        .child("Eigener CLI-Befehl & Ausgabe"),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(em(8.0))
                                .child(div().flex_1().child(app.tools_cmd_input.clone()))
                                .child(
                                    btn_primary(theme)
                                        .id("tools-run-custom")
                                        .on_click(cx.listener(|this, _ev, _win, cx| {
                                            let raw =
                                                this.tools_cmd_input.read(cx).text().to_owned();
                                            let args: Vec<String> = raw
                                                .split_whitespace()
                                                .map(ToOwned::to_owned)
                                                .collect();
                                            let prov = this.tools_provider.clone();
                                            this.run_cli_tool(&prov, args, cx);
                                        }))
                                        .child(icon("play", 12.5, theme.accent_fg))
                                        .child("Ausführen"),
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
