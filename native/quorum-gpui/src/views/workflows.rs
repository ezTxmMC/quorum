use crate::app::QuorumApp;
use crate::i18n::tr;
use crate::state::catalog::provider_meta;
use crate::theme::{em, with_alpha};
use crate::ui::brand::provider_dot;
use crate::ui::icons::icon;
use crate::ui::motion::spinning_icon;
use crate::ui::primitives::{
    badge, btn, btn_danger, btn_primary, empty_state, icon_btn_danger, icon_for_danger_btn,
    section_card, simple_tooltip,
};
use gpui::{AnyElement, Context, FontWeight, SharedString, div, prelude::*};

pub fn render_workflows_view(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;
    let active = app
        .store
        .active_workflow_id
        .as_deref()
        .and_then(|id| app.store.workflows.iter().find(|w| w.id == id))
        .or_else(|| app.store.workflows.first());

    let node_kinds = [
        ("input", "Eingabe"),
        ("template", "Vorlage"),
        ("llm", "KI-Schritt"),
        ("image", "Bild"),
        ("condition", "Bedingung"),
        ("output", "Ausgabe"),
    ];

    div()
        .size_full()
        .flex()
        .min_h_0()
        .child(
            div()
                .w(em(260.0))
                .h_full()
                .border_r_1()
                .border_color(theme.border)
                .p(em(12.0))
                .flex()
                .flex_col()
                .gap(em(8.0))
                .child(
                    btn_primary(theme)
                        .id("wf-create-btn")
                        .w_full()
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            this.create_workflow(cx);
                        }))
                        .child(icon("plus", 14.5, theme.accent_fg))
                        .child(tr(lang, "Neuer Workflow")),
                )
                .child(
                    div().flex().gap(em(6.0)).child(
                        btn(theme)
                            .id("wf-refresh-btn")
                            .flex_1()
                            .on_click(cx.listener(|this, _ev, _win, cx| {
                                this.refresh_workflows(cx);
                            }))
                            .child(icon("refresh-cw", 13.0, theme.muted))
                            .child(tr(lang, "Aktualisieren")),
                    ),
                )
                .child(
                    div()
                        .id("wf-list-scroll")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap(em(4.0))
                        .when(app.store.workflows.is_empty(), |d| {
                            d.child(
                                div()
                                    .p(em(10.0))
                                    .text_size(em(12.0))
                                    .text_color(theme.subtle)
                                    .child(tr(lang, "Noch keine Workflows angelegt.")),
                            )
                        })
                        .children(app.store.workflows.iter().map(|wf| {
                            let is_active = active.is_some_and(|a| a.id == wf.id);
                            let wid = wf.id.clone();
                            let del_id = wf.id.clone();
                            div()
                                .w_full()
                                .px(em(9.0))
                                .py(em(7.0))
                                .rounded(theme.radius_sm)
                                .bg(if is_active {
                                    theme.accent_soft
                                } else {
                                    theme.surface
                                })
                                .border_1()
                                .border_color(if is_active {
                                    with_alpha(theme.accent, 0.45)
                                } else {
                                    theme.border
                                })
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(em(6.0))
                                .child(
                                    div()
                                        .id(SharedString::from(format!("wf-sel-{}", wf.id)))
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .items_center()
                                        .gap(em(8.0))
                                        .cursor_pointer()
                                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                                            this.store.active_workflow_id = Some(wid.clone());
                                            this.wf_selected_node_id = None;
                                            cx.notify();
                                        }))
                                        .child(icon(
                                            "workflow",
                                            14.0,
                                            if is_active {
                                                theme.accent
                                            } else {
                                                theme.subtle
                                            },
                                        ))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .child(
                                                    div()
                                                        .text_size(em(12.5))
                                                        .font_weight(FontWeight::MEDIUM)
                                                        .text_color(theme.text)
                                                        .truncate()
                                                        .child(SharedString::from(wf.name.clone())),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(em(10.5))
                                                        .text_color(theme.subtle)
                                                        .child(SharedString::from(format!(
                                                            "{} Knoten",
                                                            wf.nodes.len()
                                                        ))),
                                                ),
                                        ),
                                )
                                .child(
                                    icon_btn_danger(theme, 24.0)
                                        .id(SharedString::from(format!("wf-del-{}", wf.id)))
                                        .tooltip(simple_tooltip(
                                            *theme,
                                            tr(lang, "Workflow löschen"),
                                            None,
                                        ))
                                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                                            this.delete_workflow(&del_id, cx);
                                        }))
                                        .child(icon_for_danger_btn("trash-2", 12.5, theme)),
                                )
                        })),
                ),
        )
        .child(
            div()
                .id("wf-editor-scroll")
                .flex_1()
                .min_w_0()
                .h_full()
                .overflow_y_scroll()
                .p(em(20.0))
                .flex()
                .flex_col()
                .gap(em(14.0))
                .when_none(&active, |d| {
                    d.child(empty_state(
                        theme,
                        "workflow",
                        tr(lang, "Workflows"),
                        tr(
                            lang,
                            "Erstelle einen neuen Workflow oder wähle links einen aus.",
                        ),
                    ))
                })
                .when_some(active.cloned(), |d, wf| {
                    let save_id = wf.id.clone();
                    let run_id = wf.id.clone();
                    let add_wf_id = wf.id.clone();
                    let is_running = app.wf_running_id.is_some();
                    let selected_node = app
                        .wf_selected_node_id
                        .as_deref()
                        .and_then(|nid| wf.nodes.iter().find(|n| n.id == nid))
                        .cloned();
                    d.child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(em(10.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(em(8.0))
                                    .min_w_0()
                                    .child(icon("workflow", 17.0, theme.accent))
                                    .child(
                                        div()
                                            .text_size(em(16.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(theme.text)
                                            .truncate()
                                            .child(SharedString::from(wf.name.clone())),
                                    )
                                    .when(app.wf_dirty, |row| {
                                        row.child(badge(
                                            theme,
                                            tr(lang, "Ungespeichert"),
                                            theme.warn,
                                            theme.warn_soft,
                                        ))
                                    })
                                    .when(is_running, |row| {
                                        row.child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(em(4.0))
                                                .px(em(8.0))
                                                .py(em(2.0))
                                                .rounded_full()
                                                .bg(theme.accent_soft)
                                                .text_size(em(11.0))
                                                .text_color(theme.accent)
                                                .child(spinning_icon(
                                                    "wf-running-spin",
                                                    "loader-circle",
                                                    11.5,
                                                    theme.accent,
                                                ))
                                                .child(tr(lang, "Läuft …")),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap(em(6.0))
                                    .child(
                                        btn(theme)
                                            .id("wf-save-btn")
                                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                                this.save_workflow(&save_id, cx);
                                            }))
                                            .child(icon("check", 13.0, theme.muted))
                                            .child(tr(lang, "Speichern")),
                                    )
                                    .when_some(app.wf_running_id.clone(), |row, active_run| {
                                        row.child(
                                            btn_danger(theme)
                                                .id("wf-cancel-run")
                                                .on_click(cx.listener(
                                                    move |this, _ev, _win, cx| {
                                                        this.cancel_workflow_run(&active_run, cx);
                                                    },
                                                ))
                                                .child(icon("square", 12.0, theme.bad))
                                                .child(tr(lang, "Stoppen")),
                                        )
                                    })
                                    .when(!is_running, |row| {
                                        row.child(
                                            btn_primary(theme)
                                                .id("wf-run-btn")
                                                .on_click(cx.listener(
                                                    move |this, _ev, _win, cx| {
                                                        this.run_workflow(&run_id, cx);
                                                    },
                                                ))
                                                .child(icon("play", 13.0, theme.accent_fg))
                                                .child(tr(lang, "Ausführen")),
                                        )
                                    }),
                            ),
                    )
                    .child(
                        section_card(theme)
                            .child(
                                div()
                                    .text_size(em(12.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.muted)
                                    .child("Knoten hinzufügen"),
                            )
                            .child(div().flex().flex_wrap().gap(em(6.0)).children(
                                node_kinds.into_iter().map(|(kind, label)| {
                                    let target = add_wf_id.clone();
                                    btn(theme)
                                        .id(SharedString::from(format!("wf-add-{kind}")))
                                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                                            this.add_workflow_node(&target, kind, label, cx);
                                        }))
                                        .child(icon("plus", 12.5, theme.accent))
                                        .child(label)
                                }),
                            )),
                    )
                    .child(
                        section_card(theme)
                            .child(
                                div()
                                    .text_size(em(12.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.text)
                                    .child(SharedString::from(format!(
                                        "Pipeline ({} Schritte)",
                                        wf.nodes.len()
                                    ))),
                            )
                            .children(wf.nodes.iter().enumerate().map(|(i, node)| {
                                let wf_rm = wf.id.clone();
                                let node_rm = node.id.clone();
                                let node_sel = node.id.clone();
                                let is_sel =
                                    app.wf_selected_node_id.as_deref() == Some(node.id.as_str());
                                let sub_hint = match node.kind.as_str() {
                                    "llm" => node.config["engine"]["provider"]
                                        .as_str()
                                        .map(|p| provider_meta(p).name.to_owned()),
                                    "template" => node.config["template"]
                                        .as_str()
                                        .filter(|s| !s.is_empty())
                                        .map(ToOwned::to_owned),
                                    "condition" => node.config["pattern"]
                                        .as_str()
                                        .filter(|s| !s.is_empty())
                                        .map(|p| format!("Muster: {p}")),
                                    _ => None,
                                };
                                div()
                                    .id(SharedString::from(format!("wf-node-row-{}", node.id)))
                                    .w_full()
                                    .px(em(12.0))
                                    .py(em(9.0))
                                    .rounded(theme.radius_sm)
                                    .bg(if is_sel {
                                        with_alpha(theme.accent_soft, 0.55)
                                    } else {
                                        theme.overlay
                                    })
                                    .border_1()
                                    .border_color(if is_sel { theme.accent } else { theme.border })
                                    .hover(|s| s.border_color(theme.border_strong))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                                        this.select_wf_node(&node_sel, cx);
                                    }))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(em(10.0))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(em(8.0))
                                            .min_w_0()
                                            .child(badge(
                                                theme,
                                                format!("#{} {}", i + 1, node.kind),
                                                theme.accent,
                                                theme.accent_soft,
                                            ))
                                            .child(
                                                div()
                                                    .text_size(em(12.5))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(theme.text)
                                                    .truncate()
                                                    .child(SharedString::from(node.label.clone())),
                                            )
                                            .when_some(sub_hint, |row, hint| {
                                                row.child(
                                                    div()
                                                        .text_size(em(11.0))
                                                        .text_color(theme.subtle)
                                                        .truncate()
                                                        .child(SharedString::from(hint)),
                                                )
                                            }),
                                    )
                                    .child(
                                        icon_btn_danger(theme, 24.0)
                                            .id(SharedString::from(format!(
                                                "wf-rm-node-{}",
                                                node.id
                                            )))
                                            .tooltip(simple_tooltip(
                                                *theme,
                                                tr(lang, "Entfernen"),
                                                None,
                                            ))
                                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                                cx.stop_propagation();
                                                this.remove_workflow_node(&wf_rm, &node_rm, cx);
                                            }))
                                            .child(icon_for_danger_btn("x", 12.5, theme)),
                                    )
                            })),
                    )
                    .when_some(selected_node, |d, node| {
                        let prompt_caption = match node.kind.as_str() {
                            "template" => Some("Vorlage (Platzhalter: {{in}})"),
                            "condition" => Some("Suchmuster (enthält)"),
                            "input" => Some("Standard-Eingabewert"),
                            "llm" => Some("Systemanweisung (optional)"),
                            _ => None,
                        };
                        let current_prov = node.config["engine"]["provider"]
                            .as_str()
                            .unwrap_or("claude")
                            .to_owned();
                        let cli_providers = ["claude", "codex", "antigravity", "kimi", "opencode"];
                        d.child(
                            section_card(theme)
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .child(
                                            div()
                                                .text_size(em(12.5))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(theme.text)
                                                .child(SharedString::from(format!(
                                                    "Knoten bearbeiten · {}",
                                                    node.kind
                                                ))),
                                        )
                                        .child(
                                            div()
                                                .text_size(em(11.0))
                                                .text_color(theme.subtle)
                                                .child("Änderungen werden live übernommen"),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(em(4.0))
                                        .child(
                                            div()
                                                .text_size(em(11.0))
                                                .text_color(theme.subtle)
                                                .child("Bezeichnung"),
                                        )
                                        .child(app.wf_node_label_input.clone()),
                                )
                                .when(node.kind == "llm", |card| {
                                    card.child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(em(4.0))
                                            .child(
                                                div()
                                                    .text_size(em(11.0))
                                                    .text_color(theme.subtle)
                                                    .child("CLI-Anbieter"),
                                            )
                                            .child(div().flex().flex_wrap().gap(em(6.0)).children(
                                                cli_providers.into_iter().map(|pid| {
                                                    let active_p = current_prov == pid;
                                                    btn(theme)
                                                        .id(SharedString::from(format!(
                                                            "wf-node-prov-{pid}"
                                                        )))
                                                        .bg(if active_p {
                                                            theme.accent_soft
                                                        } else {
                                                            theme.surface
                                                        })
                                                        .text_color(if active_p {
                                                            theme.accent
                                                        } else {
                                                            theme.muted
                                                        })
                                                        .on_click(cx.listener(
                                                            move |this, _ev, _win, cx| {
                                                                this.update_selected_wf_node_provider(
                                                                    pid, cx,
                                                                );
                                                            },
                                                        ))
                                                        .child(provider_dot(pid, 7.0))
                                                        .child(provider_meta(pid).name)
                                                }),
                                            )),
                                    )
                                })
                                .when_some(prompt_caption, |card, caption| {
                                    card.child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(em(4.0))
                                            .child(
                                                div()
                                                    .text_size(em(11.0))
                                                    .text_color(theme.subtle)
                                                    .child(caption),
                                            )
                                            .child(app.wf_node_prompt_input.clone()),
                                    )
                                }),
                        )
                    })
                    .child(
                        section_card(theme)
                            .child(
                                div()
                                    .text_size(em(12.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.muted)
                                    .child("Start-Eingabe & Ausgabelog"),
                            )
                            .child(app.wf_input.clone())
                            .when(!app.wf_events.is_empty(), |box_d| {
                                box_d.child(
                                    div()
                                        .w_full()
                                        .p(em(10.0))
                                        .rounded(theme.radius_sm)
                                        .bg(theme.base)
                                        .border_1()
                                        .border_color(theme.border)
                                        .font_family("JetBrains Mono")
                                        .text_size(em(11.5))
                                        .text_color(theme.muted)
                                        .child(SharedString::from(app.wf_events.join("\n"))),
                                )
                            }),
                    )
                }),
        )
        .into_any_element()
}
