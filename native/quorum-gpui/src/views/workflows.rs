use crate::app::QuorumApp;
use crate::i18n::tr;
use crate::ui::icons::icon;
use crate::ui::primitives::{badge, btn, btn_danger, btn_primary, icon_btn, section_card};
use gpui::{AnyElement, Context, FontWeight, SharedString, div, prelude::*, px};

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
                .w(px(260.0))
                .h_full()
                .border_r_1()
                .border_color(theme.border)
                .p(px(12.0))
                .flex()
                .flex_col()
                .gap(px(8.0))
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
                    div().flex().gap(px(6.0)).child(
                        btn(theme)
                            .id("wf-refresh-btn")
                            .flex_1()
                            .on_click(cx.listener(|this, _ev, _win, cx| {
                                this.refresh_workflows(cx);
                            }))
                            .child(icon("refresh-cw", 13.0, theme.muted))
                            .child("Aktualisieren"),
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
                        .gap(px(4.0))
                        .when(app.store.workflows.is_empty(), |d| {
                            d.child(
                                div()
                                    .p(px(10.0))
                                    .text_size(px(12.0))
                                    .text_color(theme.subtle)
                                    .child("Noch keine Workflows angelegt."),
                            )
                        })
                        .children(app.store.workflows.iter().map(|wf| {
                            let is_active = active.is_some_and(|a| a.id == wf.id);
                            let wid = wf.id.clone();
                            let del_id = wf.id.clone();
                            div()
                                .w_full()
                                .px(px(9.0))
                                .py(px(7.0))
                                .rounded(theme.radius_sm)
                                .bg(if is_active {
                                    theme.active
                                } else {
                                    theme.surface
                                })
                                .border_1()
                                .border_color(theme.border)
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .id(SharedString::from(format!("wf-sel-{}", wf.id)))
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.0))
                                        .cursor_pointer()
                                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                                            this.store.active_workflow_id = Some(wid.clone());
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
                                                        .text_size(px(12.5))
                                                        .font_weight(FontWeight::MEDIUM)
                                                        .text_color(theme.text)
                                                        .truncate()
                                                        .child(SharedString::from(wf.name.clone())),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(10.5))
                                                        .text_color(theme.subtle)
                                                        .child(SharedString::from(format!(
                                                            "{} Knoten",
                                                            wf.nodes.len()
                                                        ))),
                                                ),
                                        ),
                                )
                                .child(
                                    icon_btn(theme, 24.0)
                                        .id(SharedString::from(format!("wf-del-{}", wf.id)))
                                        .hover(|s| s.bg(theme.bad_soft))
                                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                                            this.delete_workflow(&del_id, cx);
                                        }))
                                        .child(icon("trash-2", 12.5, theme.subtle)),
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
                .p(px(20.0))
                .flex()
                .flex_col()
                .gap(px(14.0))
                .when_none(&active, |d| {
                    d.child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .items_center()
                            .justify_center()
                            .gap(px(10.0))
                            .py(px(64.0))
                            .child(icon("workflow", 28.0, theme.accent))
                            .child(
                                div()
                                    .text_size(px(14.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.text)
                                    .child("Workflows"),
                            )
                            .child(div().text_size(px(12.5)).text_color(theme.subtle).child(
                                "Erstelle einen neuen Workflow oder wähle links einen aus.",
                            )),
                    )
                })
                .when_some(active.cloned(), |d, wf| {
                    let save_id = wf.id.clone();
                    let run_id = wf.id.clone();
                    let add_wf_id = wf.id.clone();
                    d.child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(icon("workflow", 17.0, theme.accent))
                                    .child(
                                        div()
                                            .text_size(px(16.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(theme.text)
                                            .child(SharedString::from(wf.name.clone())),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap(px(6.0))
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
                                    .child(
                                        btn_primary(theme)
                                            .id("wf-run-btn")
                                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                                this.run_workflow(&run_id, cx);
                                            }))
                                            .child(icon("play", 13.0, theme.accent_fg))
                                            .child(tr(lang, "Ausführen")),
                                    ),
                            ),
                    )
                    .child(
                        section_card(theme)
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.muted)
                                    .child("Knoten hinzufügen"),
                            )
                            .child(div().flex().flex_wrap().gap(px(6.0)).children(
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
                                    .text_size(px(12.5))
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
                                div()
                                    .w_full()
                                    .px(px(12.0))
                                    .py(px(9.0))
                                    .rounded(theme.radius_sm)
                                    .bg(theme.overlay)
                                    .border_1()
                                    .border_color(theme.border)
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(10.0))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(8.0))
                                            .child(badge(
                                                theme,
                                                format!("#{} {}", i + 1, node.kind),
                                                theme.accent,
                                                theme.accent_soft,
                                            ))
                                            .child(
                                                div()
                                                    .text_size(px(12.5))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(theme.text)
                                                    .child(SharedString::from(node.label.clone())),
                                            ),
                                    )
                                    .child(
                                        icon_btn(theme, 24.0)
                                            .id(SharedString::from(format!(
                                                "wf-rm-node-{}",
                                                node.id
                                            )))
                                            .hover(|s| s.bg(theme.bad_soft))
                                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                                this.remove_workflow_node(&wf_rm, &node_rm, cx);
                                            }))
                                            .child(icon("x", 12.5, theme.subtle)),
                                    )
                            })),
                    )
                    .child(
                        section_card(theme)
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.muted)
                                    .child("Start-Eingabe & Ausgabelog"),
                            )
                            .child(app.wf_input.clone())
                            .when(!app.wf_events.is_empty(), |box_d| {
                                box_d.child(
                                    div()
                                        .w_full()
                                        .p(px(10.0))
                                        .rounded(theme.radius_sm)
                                        .bg(theme.base)
                                        .border_1()
                                        .border_color(theme.border)
                                        .font_family("JetBrains Mono")
                                        .text_size(px(11.5))
                                        .text_color(theme.muted)
                                        .child(SharedString::from(app.wf_events.join("\n"))),
                                )
                            }),
                    )
                }),
        )
        .into_any_element()
}
