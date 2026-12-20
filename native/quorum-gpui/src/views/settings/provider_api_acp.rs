use super::field_caption;
use crate::app::QuorumApp;
use crate::i18n::tr;
use crate::state::catalog::{ACP_PRESETS, API_PRESETS};
use crate::theme::{em, with_alpha};
use crate::ui::icons::icon;
use crate::ui::primitives::{badge, btn, btn_danger, btn_ghost, btn_primary, h_divider};
use gpui::{AnyElement, Context, FontWeight, SharedString, div, prelude::*};

pub(super) fn render_api_connections_section(
    app: &QuorumApp,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;
    let connections = app.store.data.settings.api_connections.clone();
    let discovered = app.provider_ui.api_discovered.clone();

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(em(12.0))
        .child(h_divider(theme))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(em(8.0))
                .child(field_caption(
                    theme,
                    tr(lang, "API-Verbindungen (OpenAI-kompatibel)"),
                ))
                .child(
                    btn(theme)
                        .id("api-discover-btn")
                        .px(em(8.0))
                        .py(em(4.0))
                        .text_size(em(11.5))
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            this.discover_api_servers(cx);
                        }))
                        .child(icon("radar", 12.0, theme.accent))
                        .child(tr(lang, "Lokale Server suchen")),
                ),
        )
        .when(!discovered.is_empty(), |col| {
            col.child(
                div()
                    .p(em(8.0))
                    .rounded(theme.radius_sm)
                    .bg(theme.accent_soft)
                    .border_1()
                    .border_color(with_alpha(theme.accent, 0.35))
                    .flex()
                    .flex_wrap()
                    .gap(em(6.0))
                    .children(discovered.into_iter().enumerate().map(|(i, srv)| {
                        let name = srv["name"].as_str().unwrap_or("Lokaler Server").to_owned();
                        let url = srv["baseUrl"]
                            .as_str()
                            .or_else(|| srv["url"].as_str())
                            .unwrap_or_default()
                            .to_owned();
                        let n_click = name.clone();
                        let u_click = url.clone();
                        btn(theme)
                            .id(SharedString::from(format!("api-disc-{i}")))
                            .px(em(8.0))
                            .py(em(3.5))
                            .text_size(em(11.0))
                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                this.provider_ui
                                    .api_name_input
                                    .update(cx, |inp, cx| inp.set_text(n_click.clone(), cx));
                                this.provider_ui
                                    .api_url_input
                                    .update(cx, |inp, cx| inp.set_text(u_click.clone(), cx));
                                cx.notify();
                            }))
                            .child(icon("plus", 11.0, theme.accent))
                            .child(SharedString::from(format!("{name} ({url})")))
                    })),
            )
        })
        .children(connections.into_iter().map(|conn| {
            let cid = conn.id.clone();
            let cid_test = conn.id.clone();
            let cid_key_clr = conn.id.clone();
            let cid_rm = conn.id.clone();
            let has_key = app
                .provider_ui
                .api_key_status
                .get(&conn.id)
                .copied()
                .unwrap_or(false);
            div()
                .w_full()
                .p(em(10.0))
                .rounded(theme.radius_sm)
                .bg(theme.surface)
                .border_1()
                .border_color(theme.border)
                .flex()
                .flex_col()
                .gap(em(6.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(em(8.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(em(6.0))
                                        .child(
                                            div()
                                                .text_size(em(12.5))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(theme.text)
                                                .child(SharedString::from(conn.name.clone())),
                                        )
                                        .child(badge(
                                            theme,
                                            if has_key {
                                                "Key gespeichert"
                                            } else {
                                                "Kein Key"
                                            },
                                            if has_key { theme.ok } else { theme.subtle },
                                            if has_key {
                                                theme.ok_soft
                                            } else {
                                                theme.overlay
                                            },
                                        ))
                                        .child(
                                            div()
                                                .text_size(em(10.5))
                                                .text_color(theme.subtle)
                                                .child(SharedString::from(format!(
                                                    "{} Modelle",
                                                    conn.models.len()
                                                ))),
                                        ),
                                )
                                .child(
                                    div()
                                        .font_family("JetBrains Mono")
                                        .text_size(em(10.5))
                                        .text_color(theme.subtle)
                                        .truncate()
                                        .child(SharedString::from(conn.base_url.clone())),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(em(4.0))
                                .child(
                                    btn(theme)
                                        .id(SharedString::from(format!("api-test-{cid}")))
                                        .px(em(7.0))
                                        .py(em(3.5))
                                        .text_size(em(11.0))
                                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                                            this.inspect_api_connection(&cid_test, cx);
                                        }))
                                        .child(icon("plug-zap", 11.5, theme.accent))
                                        .child("Testen"),
                                )
                                .when(has_key, |r| {
                                    r.child(
                                        btn_ghost(theme)
                                            .id(SharedString::from(format!(
                                                "api-clrk-{cid_key_clr}"
                                            )))
                                            .px(em(6.0))
                                            .py(em(3.5))
                                            .text_size(em(11.0))
                                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                                this.save_api_key(&cid_key_clr, None, cx);
                                            }))
                                            .child("Key löschen"),
                                    )
                                })
                                .child(
                                    btn_danger(theme)
                                        .id(SharedString::from(format!("api-rm-{cid_rm}")))
                                        .px(em(7.0))
                                        .py(em(3.5))
                                        .text_size(em(11.0))
                                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                                            this.remove_api_connection(&cid_rm, cx);
                                        }))
                                        .child(icon("trash-2", 11.5, theme.bad)),
                                ),
                        ),
                )
        }))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(em(6.0))
                .child(field_caption(theme, tr(lang, "Vorlagen (Presets)")))
                .child(div().flex().flex_wrap().gap(em(5.0)).children(
                    API_PRESETS.iter().enumerate().map(|(pi, preset)| {
                        let pname = preset.name;
                        let purl = preset.base_url;
                        let pmodels = preset.models.join(", ");
                        let chip_label = if preset.local {
                            format!("{pname} (Lokal)")
                        } else {
                            pname.to_owned()
                        };
                        btn_ghost(theme)
                            .id(SharedString::from(format!("api-pre-{pi}")))
                            .px(em(8.0))
                            .py(em(3.5))
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.surface)
                            .text_size(em(11.0))
                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                this.provider_ui
                                    .api_name_input
                                    .update(cx, |i, cx| i.set_text(pname.to_owned(), cx));
                                this.provider_ui
                                    .api_url_input
                                    .update(cx, |i, cx| i.set_text(purl.to_owned(), cx));
                                if !pmodels.is_empty() {
                                    this.provider_ui
                                        .api_models_input
                                        .update(cx, |i, cx| i.set_text(pmodels.clone(), cx));
                                }
                                cx.notify();
                            }))
                            .child(SharedString::from(chip_label))
                    }),
                )),
        )
        .child(
            div()
                .p(em(10.0))
                .rounded(theme.radius_sm)
                .bg(theme.surface)
                .border_1()
                .border_color(theme.border)
                .flex()
                .flex_col()
                .gap(em(8.0))
                .child(
                    div()
                        .flex()
                        .gap(em(8.0))
                        .child(div().flex_1().child(app.provider_ui.api_name_input.clone()))
                        .child(div().flex_1().child(app.provider_ui.api_url_input.clone())),
                )
                .child(
                    div()
                        .flex()
                        .gap(em(8.0))
                        .child(div().flex_1().child(app.provider_ui.api_key_input.clone()))
                        .child(
                            div()
                                .flex_1()
                                .child(app.provider_ui.api_models_input.clone()),
                        ),
                )
                .child(
                    div().flex().justify_end().child(
                        btn_primary(theme)
                            .id("api-conn-add-btn")
                            .on_click(cx.listener(|this, _ev, _win, cx| {
                                this.add_api_connection_from_form(cx);
                            }))
                            .child(icon("plus", 12.5, theme.accent_fg))
                            .child(tr(lang, "Verbindung hinzufügen")),
                    ),
                ),
        )
        .into_any_element()
}

pub(super) fn render_acp_agents_section(
    app: &QuorumApp,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;
    let agents = app.store.data.settings.acp_agents.clone();

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(em(12.0))
        .child(h_divider(theme))
        .child(field_caption(
            theme,
            tr(lang, "ACP-Agenten (Agent Client Protocol)"),
        ))
        .children(agents.into_iter().map(|agent| {
            let aid = agent.id.clone();
            let args_preview = if agent.args.is_empty() {
                agent.command.clone()
            } else {
                format!("{} {}", agent.command, agent.args.join(" "))
            };
            div()
                .w_full()
                .px(em(10.0))
                .py(em(7.0))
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
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_size(em(12.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.text)
                                .child(SharedString::from(agent.name)),
                        )
                        .child(
                            div()
                                .font_family("JetBrains Mono")
                                .text_size(em(10.5))
                                .text_color(theme.subtle)
                                .truncate()
                                .child(SharedString::from(args_preview)),
                        ),
                )
                .child(
                    btn_danger(theme)
                        .id(SharedString::from(format!("acp-rm-{aid}")))
                        .px(em(7.0))
                        .py(em(3.5))
                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                            this.remove_acp_agent(&aid, cx);
                        }))
                        .child(icon("trash-2", 11.5, theme.bad)),
                )
        }))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(em(6.0))
                .child(field_caption(theme, tr(lang, "ACP-Vorlagen")))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(em(5.0))
                        .children(ACP_PRESETS.iter().map(|preset| {
                            let pname = preset.name;
                            let pcmd = preset.command;
                            let pargs: Vec<String> =
                                preset.args.iter().map(|s| (*s).to_owned()).collect();
                            btn_ghost(theme)
                                .id(SharedString::from(format!("acp-pre-{}", preset.id)))
                                .px(em(8.0))
                                .py(em(3.5))
                                .border_1()
                                .border_color(theme.border)
                                .bg(theme.surface)
                                .text_size(em(11.0))
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    this.add_acp_agent(
                                        pname.to_owned(),
                                        pcmd.to_owned(),
                                        pargs.clone(),
                                        cx,
                                    );
                                }))
                                .child(icon("plus", 10.5, theme.accent))
                                .child(pname)
                        })),
                ),
        )
        .child(
            div()
                .p(em(10.0))
                .rounded(theme.radius_sm)
                .bg(theme.surface)
                .border_1()
                .border_color(theme.border)
                .flex()
                .flex_col()
                .gap(em(8.0))
                .child(
                    div()
                        .flex()
                        .gap(em(8.0))
                        .child(div().flex_1().child(app.provider_ui.acp_name_input.clone()))
                        .child(div().flex_1().child(app.provider_ui.acp_cmd_input.clone()))
                        .child(div().flex_1().child(app.provider_ui.acp_args_input.clone())),
                )
                .child(
                    div().flex().justify_end().child(
                        btn_primary(theme)
                            .id("acp-add-btn")
                            .on_click(cx.listener(|this, _ev, _win, cx| {
                                this.add_acp_agent_from_form(cx);
                            }))
                            .child(icon("plus", 12.5, theme.accent_fg))
                            .child(tr(lang, "Agent hinzufügen")),
                    ),
                ),
        )
        .into_any_element()
}
