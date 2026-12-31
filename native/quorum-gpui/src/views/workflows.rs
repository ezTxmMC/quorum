use crate::app::QuorumApp;
use crate::i18n::tr;
use crate::state::catalog::provider_meta;
use crate::state::models::WorkflowNode;
use crate::theme::{em, with_alpha};
use crate::ui::brand::provider_dot;
use crate::ui::icons::icon;
use crate::ui::markdown::{cached_image_dimensions, cached_image_exists, fit_image_box};
use crate::ui::motion::spinning_icon;
use crate::ui::primitives::{
    badge, btn, btn_danger, btn_ghost, btn_primary, empty_state, icon_btn, icon_btn_danger,
    icon_for_danger_btn, section_card, simple_tooltip,
};
use crate::ui::text_input::TextInput;
use gpui::{AnyElement, Context, Entity, FontWeight, SharedString, div, img, prelude::*};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

pub struct WorkflowUiState {
    pub name_input: Entity<TextInput>,
    pub image_negative_input: Entity<TextInput>,
    pub node_statuses: HashMap<String, Value>,
    pub last_artifacts: Vec<Value>,
    pub history_open: bool,
    pub run_inputs: HashMap<String, String>,
    pub active_run_input_node: Option<String>,
}

fn node_input_type(kind: &str) -> Option<&'static str> {
    match kind {
        "template" | "llm" | "image" | "condition" => Some("text"),
        "output" | "workflow" => Some("any"),
        _ => None,
    }
}

fn node_output_type(kind: &str) -> Option<&'static str> {
    match kind {
        "input" | "template" | "llm" | "condition" | "workflow" => Some("text"),
        "image" => Some("image"),
        _ => None,
    }
}

pub fn validate_workflow_nodes(nodes: &[WorkflowNode]) -> Vec<(Option<String>, String)> {
    let mut issues = Vec::new();
    if nodes.is_empty() {
        issues.push((None, "Der Workflow hat keine Knoten.".to_owned()));
        return issues;
    }
    if nodes.len() > 60 {
        issues.push((None, "Höchstens 60 Knoten erlaubt.".to_owned()));
    }
    let mut by_id: HashMap<&str, &WorkflowNode> = HashMap::new();
    for n in nodes {
        if by_id.insert(n.id.as_str(), n).is_some() {
            issues.push((Some(n.id.clone()), "Doppelte Knoten-ID.".to_owned()));
        }
    }
    for n in nodes {
        let mut push = |msg: String| issues.push((Some(n.id.clone()), msg));
        if n.kind == "input" && !n.inputs.is_empty() {
            push("Eingaben haben keine Eingänge.".to_owned());
        }
        if !matches!(n.kind.as_str(), "input" | "workflow") && n.inputs.is_empty() {
            push(format!("„{}“ hat keinen Eingang.", n.label));
        }
        if n.kind == "llm" && n.config.get("engine").is_none_or(Value::is_null) {
            push(format!("„{}“: Kein Modell oder Anbieter gewählt.", n.label));
        }
        if n.kind == "image"
            && n.config["modelId"]
                .as_str()
                .unwrap_or_default()
                .trim()
                .is_empty()
        {
            push(format!("„{}“: Kein Bildmodell gewählt.", n.label));
        }
        if n.kind == "workflow"
            && n.config["workflowId"]
                .as_str()
                .unwrap_or_default()
                .trim()
                .is_empty()
        {
            push(format!("„{}“: Kein Unter-Workflow gewählt.", n.label));
        }
        if n.kind == "condition" && n.inputs.iter().any(|l| l["port"].as_str().is_some()) {
            push("Eingänge einer Bedingung haben keine Ports.".to_owned());
        }
        for link in &n.inputs {
            let from = link["from"].as_str().unwrap_or_default();
            let port = link["port"].as_str();
            let Some(src) = by_id.get(from) else {
                push(format!("Eingang von unbekanntem Knoten {from}."));
                continue;
            };
            if port.is_some() && src.kind != "condition" {
                push("Port true/false gibt es nur bei Bedingungen.".to_owned());
                continue;
            }
            if src.kind == "condition" && port.is_none() {
                push(format!(
                    "„{}“: Ausgang einer Bedingung braucht Port true oder false.",
                    n.label
                ));
                continue;
            }
            if src.kind == "output" {
                push("Ausgaben können nicht als Eingang dienen.".to_owned());
                continue;
            }
            if let (Some(out_t), Some(want_t)) =
                (node_output_type(&src.kind), node_input_type(&n.kind))
                && want_t != "any"
                && out_t != want_t
            {
                push(format!("Typ passt nicht ({out_t} → {want_t})."));
            }
        }
    }
    // Cycle detection via DFS
    let mut state: HashMap<&str, u8> = HashMap::new();
    fn visit<'a>(
        id: &'a str,
        by_id: &HashMap<&'a str, &'a WorkflowNode>,
        state: &mut HashMap<&'a str, u8>,
    ) -> Option<&'a str> {
        match state.get(id).copied().unwrap_or(0) {
            1 => return Some(id),
            2 => return None,
            _ => {}
        }
        state.insert(id, 1);
        if let Some(node) = by_id.get(id) {
            for link in &node.inputs {
                if let Some(from) = link["from"].as_str()
                    && by_id.contains_key(from)
                    && let Some(hit) = visit(from, by_id, state)
                {
                    return Some(hit);
                }
            }
        }
        state.insert(id, 2);
        None
    }
    for n in nodes {
        if let Some(hit) = visit(n.id.as_str(), &by_id, &mut state) {
            issues.push((
                Some(hit.to_owned()),
                "Der Workflow enthält einen Kreis.".to_owned(),
            ));
            break;
        }
    }
    issues
}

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
        ("workflow", "Unter-Workflow"),
        ("output", "Ausgabe"),
    ];

    div()
        .size_full()
        .flex()
        .min_h_0()
        .child(
            div()
                .w(em(264.0))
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
                    div()
                        .flex()
                        .gap(em(6.0))
                        .child(
                            btn(theme)
                                .id("wf-import-btn")
                                .flex_1()
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.import_workflow_dialog(cx);
                                }))
                                .child(icon("upload", 12.5, theme.muted))
                                .child("Import"),
                        )
                        .child(
                            btn(theme)
                                .id("wf-refresh-btn")
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.refresh_workflows(cx);
                                }))
                                .tooltip(simple_tooltip(*theme, tr(lang, "Aktualisieren"), None))
                                .child(icon("refresh-cw", 13.0, theme.muted)),
                        ),
                )
                .child(
                    crate::ui::motion::smooth_scroll_y("wf-list-scroll")
                        .flex_1()
                        .min_h_0()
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
                                            this.select_workflow(&wid, cx);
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
                                                            "v{} · {} Knoten",
                                                            wf.version,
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
            crate::ui::motion::smooth_scroll_y("wf-editor-scroll")
                .flex_1()
                .min_w_0()
                .h_full()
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
                    let export_id = wf.id.clone();
                    let run_id = wf.id.clone();
                    let add_wf_id = wf.id.clone();
                    let is_running = app.wf_running_id.is_some();
                    let issues = validate_workflow_nodes(&wf.nodes);
                    let issue_node_ids: HashSet<String> =
                        issues.iter().filter_map(|(nid, _)| nid.clone()).collect();
                    let selected_node = app
                        .wf_selected_node_id
                        .as_deref()
                        .and_then(|nid| wf.nodes.iter().find(|n| n.id == nid))
                        .cloned();
                    let input_nodes: Vec<WorkflowNode> = wf
                        .nodes
                        .iter()
                        .filter(|n| n.kind == "input")
                        .cloned()
                        .collect();
                    let node_count = wf.nodes.len();
                    let node_names: HashMap<String, String> = wf
                        .nodes
                        .iter()
                        .map(|n| (n.id.clone(), n.label.clone()))
                        .collect();

                    d.child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(em(10.0))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .items_center()
                                    .gap(em(8.0))
                                    .child(icon("workflow", 17.0, theme.accent))
                                    .child(div().w(em(240.0)).child(app.wf_ui.name_input.clone()))
                                    .child(badge(
                                        theme,
                                        format!("v{}", wf.version),
                                        theme.muted,
                                        theme.surface,
                                    ))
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
                                    .items_center()
                                    .gap(em(6.0))
                                    .when(!wf.history.is_empty(), |row| {
                                        row.child(
                                            btn(theme)
                                                .id("wf-hist-btn")
                                                .bg(if app.wf_ui.history_open {
                                                    theme.accent_soft
                                                } else {
                                                    theme.surface
                                                })
                                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                                    this.wf_ui.history_open =
                                                        !this.wf_ui.history_open;
                                                    cx.notify();
                                                }))
                                                .child(icon("history", 12.5, theme.muted))
                                                .child(SharedString::from(format!(
                                                    "Versionen ({})",
                                                    wf.history.len()
                                                ))),
                                        )
                                    })
                                    .child(
                                        btn(theme)
                                            .id("wf-export-btn")
                                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                                this.export_workflow(&export_id, cx);
                                            }))
                                            .child(icon("download", 12.5, theme.muted))
                                            .child("Export"),
                                    )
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
                                        let has_err = !issues.is_empty();
                                        row.child(
                                            btn_primary(theme)
                                                .id("wf-run-btn")
                                                .when(has_err, |b| b.opacity(0.55))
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
                    .when(!issues.is_empty(), |d| {
                        d.child(
                            div()
                                .w_full()
                                .px(em(12.0))
                                .py(em(9.0))
                                .rounded(theme.radius_sm)
                                .bg(theme.warn_soft)
                                .border_1()
                                .border_color(with_alpha(theme.warn, 0.45))
                                .flex()
                                .flex_col()
                                .gap(em(4.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(em(6.0))
                                        .text_size(em(12.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.warn)
                                        .child(icon("triangle-alert", 13.5, theme.warn))
                                        .child(SharedString::from(format!(
                                            "Validierungshinweise ({})",
                                            issues.len()
                                        ))),
                                )
                                .children(issues.iter().take(6).map(|(_, msg)| {
                                    div()
                                        .text_size(em(11.5))
                                        .text_color(theme.text)
                                        .child(SharedString::from(format!("• {msg}")))
                                })),
                        )
                    })
                    .when(app.wf_ui.history_open && !wf.history.is_empty(), |d| {
                        let wf_id_h = wf.id.clone();
                        d.child(
                            section_card(theme)
                                .child(
                                    div()
                                        .text_size(em(12.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.text)
                                        .child("Frühere Versionen"),
                                )
                                .children(wf.history.iter().enumerate().map(|(idx, h)| {
                                    let ver = h.version;
                                    let at = h.saved_at;
                                    let nodes_len = h.nodes.len();
                                    let target_wf = wf_id_h.clone();
                                    div()
                                        .w_full()
                                        .px(em(10.0))
                                        .py(em(6.0))
                                        .rounded(theme.radius_sm)
                                        .bg(theme.overlay)
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .child(
                                            div().text_size(em(12.0)).text_color(theme.text).child(
                                                SharedString::from(format!(
                                                    "Version {ver} · {nodes_len} Knoten · {}",
                                                    crate::state::usage::format_date_time(at)
                                                )),
                                            ),
                                        )
                                        .child(
                                            btn(theme)
                                                .id(SharedString::from(format!("wf-rest-{idx}")))
                                                .px(em(8.0))
                                                .py(em(3.0))
                                                .text_size(em(11.0))
                                                .on_click(cx.listener(
                                                    move |this, _ev, _win, cx| {
                                                        this.restore_workflow_version(
                                                            &target_wf, ver, cx,
                                                        );
                                                    },
                                                ))
                                                .child("Wiederherstellen"),
                                        )
                                })),
                        )
                    })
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
                                let wf_up = wf.id.clone();
                                let wf_dn = wf.id.clone();
                                let node_rm = node.id.clone();
                                let node_up = node.id.clone();
                                let node_dn = node.id.clone();
                                let node_sel = node.id.clone();
                                let is_sel =
                                    app.wf_selected_node_id.as_deref() == Some(node.id.as_str());
                                let has_issue = issue_node_ids.contains(&node.id);
                                let run_state = app.wf_ui.node_statuses.get(&node.id);
                                let run_status = run_state
                                    .and_then(|s| s["status"].as_str())
                                    .map(ToOwned::to_owned);
                                let sub_hint = match node.kind.as_str() {
                                    "llm" => {
                                        if node.config["engine"]["type"].as_str() == Some("local") {
                                            node.config["engine"]["modelId"]
                                                .as_str()
                                                .map(|m| format!("Lokal: {m}"))
                                        } else {
                                            node.config["engine"]["provider"]
                                                .as_str()
                                                .map(|p| provider_meta(p).name.to_owned())
                                        }
                                    }
                                    "image" => node.config["modelId"]
                                        .as_str()
                                        .filter(|s| !s.is_empty())
                                        .map(|m| format!("Bild: {m}")),
                                    "workflow" => {
                                        node.config["workflowId"].as_str().and_then(|sid| {
                                            app.store
                                                .workflows
                                                .iter()
                                                .find(|w| w.id == sid)
                                                .map(|w| format!("→ {}", w.name))
                                        })
                                    }
                                    "template" => node.config["template"]
                                        .as_str()
                                        .filter(|s| !s.is_empty())
                                        .map(ToOwned::to_owned),
                                    "condition" => {
                                        let mode =
                                            node.config["mode"].as_str().unwrap_or("contains");
                                        let pat = node.config["pattern"].as_str().unwrap_or("");
                                        Some(format!("{mode}: {pat}"))
                                    }
                                    _ => None,
                                };
                                let in_links: Vec<String> = node
                                    .inputs
                                    .iter()
                                    .filter_map(|l| {
                                        let from = l["from"].as_str()?;
                                        let name =
                                            node_names.get(from).map_or(from, String::as_str);
                                        if let Some(p) = l["port"].as_str() {
                                            Some(format!("{name}:{p}"))
                                        } else {
                                            Some(name.to_owned())
                                        }
                                    })
                                    .collect();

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
                                    .border_color(if is_sel {
                                        theme.accent
                                    } else if has_issue {
                                        with_alpha(theme.warn, 0.65)
                                    } else {
                                        theme.border
                                    })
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
                                            .flex_wrap()
                                            .gap(em(7.0))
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
                                            })
                                            .when(!in_links.is_empty(), |row| {
                                                row.child(badge(
                                                    theme,
                                                    format!("← {}", in_links.join(", ")),
                                                    theme.muted,
                                                    theme.surface,
                                                ))
                                            })
                                            .when_some(run_status, |row, st| {
                                                let (fg, bg) = match st.as_str() {
                                                    "done" => (theme.ok, theme.ok_soft),
                                                    "failed" => (theme.bad, theme.bad_soft),
                                                    "running" => (theme.accent, theme.accent_soft),
                                                    "skipped" => (theme.subtle, theme.surface),
                                                    _ => (theme.muted, theme.surface),
                                                };
                                                row.child(badge(theme, st, fg, bg))
                                            }),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(em(3.0))
                                            .when(i > 0, |r| {
                                                r.child(
                                                    icon_btn(theme, 22.0)
                                                        .id(SharedString::from(format!(
                                                            "wf-up-node-{}",
                                                            node.id
                                                        )))
                                                        .tooltip(simple_tooltip(
                                                            *theme,
                                                            tr(lang, "Nach oben"),
                                                            None,
                                                        ))
                                                        .on_click(cx.listener(
                                                            move |this, _ev, _win, cx| {
                                                                cx.stop_propagation();
                                                                this.move_workflow_node(
                                                                    &wf_up, &node_up, -1, cx,
                                                                );
                                                            },
                                                        ))
                                                        .child(icon(
                                                            "chevron-up",
                                                            12.0,
                                                            theme.muted,
                                                        )),
                                                )
                                            })
                                            .when(i + 1 < node_count, |r| {
                                                r.child(
                                                    icon_btn(theme, 22.0)
                                                        .id(SharedString::from(format!(
                                                            "wf-dn-node-{}",
                                                            node.id
                                                        )))
                                                        .tooltip(simple_tooltip(
                                                            *theme,
                                                            tr(lang, "Nach unten verschieben"),
                                                            None,
                                                        ))
                                                        .on_click(cx.listener(
                                                            move |this, _ev, _win, cx| {
                                                                cx.stop_propagation();
                                                                this.move_workflow_node(
                                                                    &wf_dn, &node_dn, 1, cx,
                                                                );
                                                            },
                                                        ))
                                                        .child(icon(
                                                            "chevron-down",
                                                            12.0,
                                                            theme.muted,
                                                        )),
                                                )
                                            })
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
                                                    .on_click(cx.listener(
                                                        move |this, _ev, _win, cx| {
                                                            cx.stop_propagation();
                                                            this.remove_workflow_node(
                                                                &wf_rm, &node_rm, cx,
                                                            );
                                                        },
                                                    ))
                                                    .child(icon_for_danger_btn("x", 12.5, theme)),
                                            ),
                                    )
                            })),
                    )
                    .when_some(selected_node, |d, node| {
                        d.child(render_selected_node_editor(
                            app, &wf.id, &wf.nodes, &node, cx,
                        ))
                    })
                    .child(
                        section_card(theme)
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .text_size(em(12.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(theme.muted)
                                            .child("Start-Eingaben & Ausgabelog"),
                                    )
                                    .when(input_nodes.len() > 1, |r| {
                                        let active_inp =
                                            app.wf_ui.active_run_input_node.as_deref().or_else(
                                                || input_nodes.first().map(|n| n.id.as_str()),
                                            );
                                        r.child(div().flex().flex_wrap().gap(em(4.0)).children(
                                            input_nodes.iter().map(|in_node| {
                                                let cur = active_inp == Some(in_node.id.as_str());
                                                let nid = in_node.id.clone();
                                                btn(theme)
                                                    .id(SharedString::from(format!(
                                                        "wf-run-inp-{}",
                                                        in_node.id
                                                    )))
                                                    .px(em(7.0))
                                                    .py(em(2.0))
                                                    .text_size(em(11.0))
                                                    .bg(if cur {
                                                        theme.accent_soft
                                                    } else {
                                                        theme.surface
                                                    })
                                                    .text_color(if cur {
                                                        theme.accent
                                                    } else {
                                                        theme.muted
                                                    })
                                                    .on_click(cx.listener(
                                                        move |this, _ev, _win, cx| {
                                                            this.select_wf_run_input_node(&nid, cx);
                                                        },
                                                    ))
                                                    .child(SharedString::from(
                                                        in_node.label.clone(),
                                                    ))
                                            }),
                                        ))
                                    }),
                            )
                            .child(app.wf_input.clone())
                            .when(!app.wf_ui.last_artifacts.is_empty(), |box_d| {
                                box_d.child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(em(8.0))
                                        .child(
                                            div()
                                                .text_size(em(12.0))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(theme.ok)
                                                .child(SharedString::from(format!(
                                                    "Ergebnisse ({})",
                                                    app.wf_ui.last_artifacts.len()
                                                ))),
                                        )
                                        .children(app.wf_ui.last_artifacts.iter().map(|art| {
                                            let label = art["label"]
                                                .as_str()
                                                .unwrap_or("Ausgabe")
                                                .to_owned();
                                            let text = art["text"].as_str().map(ToOwned::to_owned);
                                            let img_path = art["imagePath"]
                                                .as_str()
                                                .filter(|p| cached_image_exists(p))
                                                .map(ToOwned::to_owned);
                                            div()
                                                .w_full()
                                                .p(em(10.0))
                                                .rounded(theme.radius_sm)
                                                .bg(theme.overlay)
                                                .border_1()
                                                .border_color(with_alpha(theme.ok, 0.35))
                                                .flex()
                                                .flex_col()
                                                .gap(em(6.0))
                                                .child(
                                                    div()
                                                        .text_size(em(11.5))
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(theme.text)
                                                        .child(SharedString::from(label)),
                                                )
                                                .when_some(text, |col, t| {
                                                    col.child(
                                                        div()
                                                            .text_size(em(12.0))
                                                            .text_color(theme.text)
                                                            .child(SharedString::from(t)),
                                                    )
                                                })
                                                .when_some(img_path, |col, p| {
                                                    let (img_w, img_h) = fit_image_box(
                                                        cached_image_dimensions(&p),
                                                        360.0,
                                                        360.0,
                                                    );
                                                    col.child(
                                                        div()
                                                            .w(em(img_w))
                                                            .h(em(img_h))
                                                            .flex_shrink_0()
                                                            .overflow_hidden()
                                                            .rounded(theme.radius_sm)
                                                            .child(
                                                                img(PathBuf::from(p))
                                                                    .w_full()
                                                                    .h_full()
                                                                    .object_fit(
                                                                        gpui::ObjectFit::Contain,
                                                                    ),
                                                            ),
                                                    )
                                                })
                                        })),
                                )
                            })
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

fn render_selected_node_editor(
    app: &QuorumApp,
    wf_id: &str,
    all_nodes: &[WorkflowNode],
    node: &WorkflowNode,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let prompt_caption = match node.kind.as_str() {
        "template" => Some("Vorlage (Platzhalter: {{in}})"),
        "condition" => Some("Suchmuster"),
        "input" => Some("Standard-Eingabewert"),
        "llm" => Some("Systemanweisung (optional)"),
        _ => None,
    };
    let engine_type = node.config["engine"]["type"].as_str().unwrap_or("cli");
    let current_prov = node.config["engine"]["provider"]
        .as_str()
        .unwrap_or("claude")
        .to_owned();
    let current_local_model = node.config["engine"]["modelId"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    let current_img_model = node.config["modelId"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    let current_cond_mode = node.config["mode"]
        .as_str()
        .unwrap_or("contains")
        .to_owned();
    let current_sub_wf = node.config["workflowId"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    let retries = node.config["retries"].as_u64().unwrap_or(0) as u32;
    let continue_on_err = node.config["continueOnError"].as_bool().unwrap_or(false);
    let img_steps = node.config["steps"].as_u64().unwrap_or(20);
    let img_w = node.config["width"].as_u64().unwrap_or(512);
    let img_h = node.config["height"].as_u64().unwrap_or(512);

    let cli_providers = ["claude", "codex", "antigravity", "kimi", "opencode"];
    let local_text_models: Vec<(String, String)> = app
        .local_models
        .iter()
        .filter(|m| {
            m["capabilities"]
                .as_array()
                .is_none_or(|c| c.iter().any(|x| x.as_str() == Some("text")))
        })
        .filter_map(|m| {
            let id = m["id"].as_str()?.to_owned();
            let name = m["name"].as_str().unwrap_or(&id).to_owned();
            Some((id, name))
        })
        .collect();
    let local_image_models: Vec<(String, String)> = app
        .local_models
        .iter()
        .filter(|m| {
            m["capabilities"]
                .as_array()
                .is_some_and(|c| c.iter().any(|x| x.as_str() == Some("image")))
                || m["format"].as_str() == Some("diffusers")
        })
        .filter_map(|m| {
            let id = m["id"].as_str()?.to_owned();
            let name = m["name"].as_str().unwrap_or(&id).to_owned();
            Some((id, name))
        })
        .collect();
    let other_workflows: Vec<(String, String)> = app
        .store
        .workflows
        .iter()
        .filter(|w| w.id != wf_id)
        .map(|w| (w.id.clone(), w.name.clone()))
        .collect();

    let candidate_sources: Vec<WorkflowNode> = all_nodes
        .iter()
        .filter(|cand| cand.id != node.id && cand.kind != "output")
        .cloned()
        .collect();
    let wf_id_links = wf_id.to_owned();
    let node_id_links = node.id.clone();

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
        .when(node.kind != "input" && !candidate_sources.is_empty(), |card| {
            card.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(em(4.0))
                    .child(
                        div()
                            .text_size(em(11.0))
                            .text_color(theme.subtle)
                            .child("Eingangs-Verbindungen (Kanten)"),
                    )
                    .child(div().flex().flex_wrap().gap(em(5.0)).children(
                        candidate_sources.iter().flat_map(|src| {
                            let ports: Vec<Option<&'static str>> = if src.kind == "condition" {
                                vec![Some("true"), Some("false")]
                            } else {
                                vec![None]
                            };
                            ports.into_iter().map(|port| {
                                let linked = node.inputs.iter().any(|l| {
                                    l["from"].as_str() == Some(src.id.as_str())
                                        && l["port"].as_str() == port
                                });
                                let wf_t = wf_id_links.clone();
                                let nid_t = node_id_links.clone();
                                let from_t = src.id.clone();
                                let label = if let Some(p) = port {
                                    format!("{} ({p})", src.label)
                                } else {
                                    src.label.clone()
                                };
                                btn(theme)
                                    .id(SharedString::from(format!(
                                        "wf-link-{}-{}-{}",
                                        node.id,
                                        src.id,
                                        port.unwrap_or("out")
                                    )))
                                    .px(em(8.0))
                                    .py(em(3.0))
                                    .text_size(em(11.0))
                                    .bg(if linked {
                                        theme.accent_soft
                                    } else {
                                        theme.surface
                                    })
                                    .text_color(if linked {
                                        theme.accent
                                    } else {
                                        theme.muted
                                    })
                                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                                        this.toggle_workflow_link(&wf_t, &nid_t, &from_t, port, cx);
                                    }))
                                    .child(icon(
                                        if linked { "check" } else { "link" },
                                        11.0,
                                        if linked { theme.accent } else { theme.subtle },
                                    ))
                                    .child(SharedString::from(label))
                            })
                        }),
                    )),
            )
        })
        .when(node.kind == "llm", |card| {
            card.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(em(6.0))
                    .child(
                        div()
                            .text_size(em(11.0))
                            .text_color(theme.subtle)
                            .child("CLI-Anbieter"),
                    )
                    .child(div().flex().flex_wrap().gap(em(6.0)).children(
                        cli_providers.into_iter().map(|pid| {
                            let active_p = engine_type == "cli" && current_prov == pid;
                            btn(theme)
                                .id(SharedString::from(format!("wf-node-prov-{pid}")))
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
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    this.update_selected_wf_node_provider(pid, cx);
                                }))
                                .child(provider_dot(pid, 7.0))
                                .child(provider_meta(pid).name)
                        }),
                    ))
                    .when(!local_text_models.is_empty(), |col| {
                        col.child(
                            div()
                                .text_size(em(11.0))
                                .text_color(theme.subtle)
                                .child("Oder lokales Modell"),
                        )
                        .child(div().flex().flex_wrap().gap(em(5.0)).children(
                            local_text_models.into_iter().map(|(mid, name)| {
                                let active_m =
                                    engine_type == "local" && current_local_model == mid;
                                let pick_id = mid.clone();
                                btn(theme)
                                    .id(SharedString::from(format!("wf-node-loc-{mid}")))
                                    .bg(if active_m {
                                        theme.accent_soft
                                    } else {
                                        theme.surface
                                    })
                                    .text_color(if active_m {
                                        theme.accent
                                    } else {
                                        theme.muted
                                    })
                                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                                        this.update_selected_wf_node_local_model(&pick_id, cx);
                                    }))
                                    .child(icon("cpu", 11.5, theme.muted))
                                    .child(SharedString::from(name))
                            }),
                        ))
                    }),
            )
        })
        .when(node.kind == "image", |card| {
            card.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(em(6.0))
                    .child(
                        div()
                            .text_size(em(11.0))
                            .text_color(theme.subtle)
                            .child("Lokales Bildmodell (Diffusers)"),
                    )
                    .when(local_image_models.is_empty(), |col| {
                        col.child(
                            div()
                                .text_size(em(11.5))
                                .text_color(theme.warn)
                                .child("Keine lokalen Bildmodelle installiert (unter Modelle laden)."),
                        )
                    })
                    .child(div().flex().flex_wrap().gap(em(5.0)).children(
                        local_image_models.into_iter().map(|(mid, name)| {
                            let active_m = current_img_model == mid;
                            let pick_id = mid.clone();
                            btn(theme)
                                .id(SharedString::from(format!("wf-img-mod-{mid}")))
                                .bg(if active_m {
                                    theme.accent_soft
                                } else {
                                    theme.surface
                                })
                                .text_color(if active_m {
                                    theme.accent
                                } else {
                                    theme.muted
                                })
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    this.update_selected_wf_node_image_model(&pick_id, cx);
                                }))
                                .child(SharedString::from(name))
                        }),
                    ))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(em(8.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(em(4.0))
                                    .child(
                                        div()
                                            .text_size(em(11.0))
                                            .text_color(theme.subtle)
                                            .child("Schritte:"),
                                    )
                                    .children([10_u64, 20, 30, 50].into_iter().map(|st| {
                                        let cur = img_steps == st;
                                        btn(theme)
                                            .id(SharedString::from(format!("wf-img-st-{st}")))
                                            .px(em(7.0))
                                            .py(em(2.0))
                                            .text_size(em(11.0))
                                            .bg(if cur { theme.accent_soft } else { theme.surface })
                                            .text_color(if cur { theme.accent } else { theme.muted })
                                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                                this.update_selected_wf_node_image_param(
                                                    "steps",
                                                    json!(st),
                                                    cx,
                                                );
                                            }))
                                            .child(SharedString::from(st.to_string()))
                                    })),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(em(4.0))
                                    .child(
                                        div()
                                            .text_size(em(11.0))
                                            .text_color(theme.subtle)
                                            .child("Größe:"),
                                    )
                                    .children([(512_u64, 512_u64), (768, 768), (1024, 1024)].into_iter().map(
                                        |(w, h)| {
                                            let cur = img_w == w && img_h == h;
                                            btn(theme)
                                                .id(SharedString::from(format!("wf-img-sz-{w}")))
                                                .px(em(7.0))
                                                .py(em(2.0))
                                                .text_size(em(11.0))
                                                .bg(if cur { theme.accent_soft } else { theme.surface })
                                                .text_color(if cur { theme.accent } else { theme.muted })
                                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                                    this.update_selected_wf_node_image_param(
                                                        "width",
                                                        json!(w),
                                                        cx,
                                                    );
                                                    this.update_selected_wf_node_image_param(
                                                        "height",
                                                        json!(h),
                                                        cx,
                                                    );
                                                }))
                                                .child(SharedString::from(format!("{w}×{h}")))
                                        },
                                    )),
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
                                    .child("Negativ-Prompt (optional)"),
                            )
                            .child(app.wf_ui.image_negative_input.clone()),
                    ),
            )
        })
        .when(node.kind == "condition", |card| {
            card.child(
                div()
                    .flex()
                    .items_center()
                    .gap(em(6.0))
                    .child(
                        div()
                            .text_size(em(11.0))
                            .text_color(theme.subtle)
                            .child("Prüfmodus:"),
                    )
                    .children([("contains", "Enthält Text"), ("regex", "Regex")].into_iter().map(
                        |(mode, label)| {
                            let cur = current_cond_mode == mode;
                            btn(theme)
                                .id(SharedString::from(format!("wf-cond-mode-{mode}")))
                                .px(em(8.0))
                                .py(em(3.0))
                                .text_size(em(11.0))
                                .bg(if cur { theme.accent_soft } else { theme.surface })
                                .text_color(if cur { theme.accent } else { theme.muted })
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    this.update_selected_wf_node_condition_mode(mode, cx);
                                }))
                                .child(label)
                        },
                    )),
            )
        })
        .when(node.kind == "workflow", |card| {
            card.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(em(4.0))
                    .child(
                        div()
                            .text_size(em(11.0))
                            .text_color(theme.subtle)
                            .child("Ziel-Workflow"),
                    )
                    .when(other_workflows.is_empty(), |col| {
                        col.child(
                            div()
                                .text_size(em(11.5))
                                .text_color(theme.subtle)
                                .child("Keine weiteren Workflows vorhanden."),
                        )
                    })
                    .child(div().flex().flex_wrap().gap(em(5.0)).children(
                        other_workflows.into_iter().map(|(sid, sname)| {
                            let cur = current_sub_wf == sid;
                            let pick_id = sid.clone();
                            btn(theme)
                                .id(SharedString::from(format!("wf-sub-{sid}")))
                                .bg(if cur { theme.accent_soft } else { theme.surface })
                                .text_color(if cur { theme.accent } else { theme.muted })
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    this.update_selected_wf_node_subworkflow(&pick_id, cx);
                                }))
                                .child(SharedString::from(sname))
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
        })
        .when(!matches!(node.kind.as_str(), "input" | "output"), |card| {
            card.child(
                div()
                    .pt(em(4.0))
                    .border_t_1()
                    .border_color(theme.border)
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(em(8.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(em(4.0))
                            .child(
                                div()
                                    .text_size(em(11.0))
                                    .text_color(theme.subtle)
                                    .child("Wiederholungen:"),
                            )
                            .children([0_u32, 1, 2, 3].into_iter().map(|r| {
                                let cur = retries == r;
                                btn(theme)
                                    .id(SharedString::from(format!("wf-retry-{r}")))
                                    .px(em(7.0))
                                    .py(em(2.0))
                                    .text_size(em(11.0))
                                    .bg(if cur { theme.accent_soft } else { theme.surface })
                                    .text_color(if cur { theme.accent } else { theme.muted })
                                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                                        this.update_selected_wf_node_reliability(Some(r), None, cx);
                                    }))
                                    .child(SharedString::from(r.to_string()))
                            })),
                    )
                    .child(
                        btn_ghost(theme)
                            .id("wf-continue-err-toggle")
                            .px(em(8.0))
                            .py(em(3.0))
                            .text_size(em(11.0))
                            .bg(if continue_on_err {
                                theme.accent_soft
                            } else {
                                gpui::transparent_black()
                            })
                            .text_color(if continue_on_err {
                                theme.accent
                            } else {
                                theme.muted
                            })
                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                this.update_selected_wf_node_reliability(
                                    None,
                                    Some(!continue_on_err),
                                    cx,
                                );
                            }))
                            .child(icon(
                                if continue_on_err { "check-square" } else { "square" },
                                12.0,
                                if continue_on_err {
                                    theme.accent
                                } else {
                                    theme.subtle
                                },
                            ))
                            .child("Bei Fehler fortfahren"),
                    ),
            )
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_valid_pipeline_type_mismatch_and_cycles() {
        let valid = vec![
            WorkflowNode {
                id: "n1".to_owned(),
                kind: "input".to_owned(),
                label: "In".to_owned(),
                config: json!({ "value": "hi" }),
                inputs: vec![],
            },
            WorkflowNode {
                id: "n2".to_owned(),
                kind: "llm".to_owned(),
                label: "LLM".to_owned(),
                config: json!({ "engine": { "type": "cli", "provider": "claude" } }),
                inputs: vec![json!({ "from": "n1" })],
            },
            WorkflowNode {
                id: "n3".to_owned(),
                kind: "output".to_owned(),
                label: "Out".to_owned(),
                config: json!({}),
                inputs: vec![json!({ "from": "n2" })],
            },
        ];
        assert!(validate_workflow_nodes(&valid).is_empty());

        let cyclic = vec![
            WorkflowNode {
                id: "a".to_owned(),
                kind: "template".to_owned(),
                label: "A".to_owned(),
                config: json!({ "template": "{{in}}" }),
                inputs: vec![json!({ "from": "b" })],
            },
            WorkflowNode {
                id: "b".to_owned(),
                kind: "template".to_owned(),
                label: "B".to_owned(),
                config: json!({ "template": "{{in}}" }),
                inputs: vec![json!({ "from": "a" })],
            },
        ];
        let issues = validate_workflow_nodes(&cyclic);
        assert!(issues.iter().any(|(_, m)| m.contains("Kreis")));

        let bad_type = vec![
            WorkflowNode {
                id: "i1".to_owned(),
                kind: "input".to_owned(),
                label: "In".to_owned(),
                config: json!({}),
                inputs: vec![],
            },
            WorkflowNode {
                id: "img".to_owned(),
                kind: "image".to_owned(),
                label: "Img".to_owned(),
                config: json!({ "modelId": "sdxl" }),
                inputs: vec![json!({ "from": "i1" })],
            },
            WorkflowNode {
                id: "tpl".to_owned(),
                kind: "template".to_owned(),
                label: "Tpl".to_owned(),
                config: json!({ "template": "{{in}}" }),
                inputs: vec![json!({ "from": "img" })],
            },
        ];
        let type_issues = validate_workflow_nodes(&bad_type);
        assert!(type_issues.iter().any(|(_, m)| m.contains("image → text")));
    }
}
