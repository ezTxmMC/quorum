use super::QuorumApp;
use crate::state::{
    backend::Backend,
    models::{ThreeDProjectInfo, WorkflowDef, WorkflowNode},
    store::{ToastTone, now_ms},
};
use crate::views::threed::ThreeDDetail;
use gpui::Context;
use quorum_core::workspace::sandbox_zip::{SandboxZipOptions, create_sandbox_zip};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    thread,
};
use uuid::Uuid;

impl QuorumApp {
    pub fn refresh_threed_projects(&mut self, cx: &mut Context<Self>) {
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { backend.call("3d:list", &[]) })
                .await;
            if let Ok(val) = res
                && let Ok(list) = serde_json::from_value::<Vec<ThreeDProjectInfo>>(val)
            {
                let first_id = list.first().map(|p| p.id.clone());
                let _ = this.update(cx, |app, cx| {
                    app.store.threed_projects = list;
                    if app.store.active_threed_id.is_none()
                        && let Some(fid) = first_id
                    {
                        app.load_threed_project(&fid, cx);
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn create_threed_project(&mut self, cx: &mut Context<Self>) {
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    backend.call("3d:create", &[Value::String("Neues 3D-Modell".to_owned())])
                })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(val) => {
                    if let Some(id) = val["id"].as_str().map(ToOwned::to_owned) {
                        app.refresh_threed_projects(cx);
                        app.load_threed_project(&id, cx);
                        app.set_toast_tone("3D-Projekt angelegt.", ToastTone::Ok, cx);
                    }
                }
                Err(err) => app.set_toast_tone(format!("3D-Projekt: {err}"), ToastTone::Bad, cx),
            });
        })
        .detach();
    }

    pub fn open_threed_tools_modal(&mut self, cx: &mut Context<Self>) {
        self.threed_tools_open = true;
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { backend.call("3d:tools", &[]) })
                .await;
            let _ = this.update(cx, |app, cx| {
                if let Ok(val) = res {
                    app.threed_tools_status = Some(val);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn open_threed_external(&mut self, channel: &'static str, cx: &mut Context<Self>) {
        let Some(project_id) = self.store.active_threed_id.clone() else {
            self.set_toast_tone("Kein aktives 3D-Projekt ausgewählt.", ToastTone::Warn, cx);
            return;
        };
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { backend.call(channel, &[Value::String(project_id)]) })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(_) => app.set_toast_tone("Externes 3D-Programm gestartet.", ToastTone::Ok, cx),
                Err(err) => app.set_toast_tone(format!("3D-Programm: {err}"), ToastTone::Bad, cx),
            });
        })
        .detach();
    }

    pub fn load_threed_project(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.store.active_threed_id.as_deref() != Some(id) {
            self.threed.log.clear();
        }
        self.store.active_threed_id = Some(id.to_owned());
        let id_owned = id.to_owned();
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { backend.call("3d:get", &[Value::String(id_owned)]) })
                .await;
            if let Ok(val) = res {
                let mesh = val
                    .get("model")
                    .or_else(|| val.get("bbmodel"))
                    .and_then(|m| Backend::compile_3d_in_process(m).ok())
                    .map(Arc::new);
                let render_path = val["renders"]
                    .as_array()
                    .and_then(|arr| arr.last())
                    .and_then(|r| r.as_str().or_else(|| r["path"].as_str()))
                    .map(ToOwned::to_owned);
                let detail = ThreeDDetail {
                    name: val["model"]["name"]
                        .as_str()
                        .or_else(|| val["name"].as_str())
                        .unwrap_or("3D-Projekt")
                        .to_owned(),
                    dir: val["exportFile"]
                        .as_str()
                        .and_then(|p| Path::new(p).parent()?.to_str())
                        .unwrap_or_default()
                        .to_owned(),
                    files: json_string_vec(&val["renders"]),
                    textures: json_string_vec(&val["model"]["textures"]),
                    animations: json_string_vec(&val["animationPreviews"]),
                    render_path,
                    mesh,
                    history: json_string_vec(&val["history"]),
                };
                let _ = this.update(cx, |app, cx| {
                    app.threed.active = Some(detail);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn delete_threed_project(&mut self, id: &str, cx: &mut Context<Self>) {
        let id_owned = id.to_owned();
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { backend.call("3d:delete", &[Value::String(id_owned)]) })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(_) => {
                    app.threed.active = None;
                    app.threed.log.clear();
                    app.store.active_threed_id = None;
                    app.refresh_threed_projects(cx);
                    app.set_toast_tone("3D-Projekt gelöscht.", ToastTone::Info, cx);
                }
                Err(err) => app.set_toast_tone(format!("Löschen: {err}"), ToastTone::Bad, cx),
            });
        })
        .detach();
    }

    pub fn run_threed_prompt(&mut self, cx: &mut Context<Self>) {
        if self.threed.running {
            self.set_toast_tone("Ein 3D-Lauf ist bereits aktiv.", ToastTone::Warn, cx);
            return;
        }
        let prompt = self.threed_prompt.read(cx).text().trim().to_owned();
        if prompt.is_empty() {
            return;
        }
        let Some(project_id) = self.store.active_threed_id.clone() else {
            self.set_toast_tone("Bitte zuerst ein 3D-Projekt anlegen.", ToastTone::Warn, cx);
            return;
        };
        self.threed_prompt.update(cx, |i, cx| i.clear(cx));
        self.threed_prompt_has_text = false;
        self.threed.running = true;
        self.threed.log.push(format!("> {prompt}"));
        let (provider, model) = self
            .store
            .active_session()
            .map(|s| (s.provider.clone(), s.options.model.clone()))
            .unwrap_or_else(|| (self.store.data.settings.default_provider.clone(), None));
        let mut opts = json!({ "provider": provider });
        if let Some(m) = model {
            opts["model"] = Value::String(m);
        }
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    backend.call(
                        "3d:run",
                        &[
                            Value::String(project_id),
                            Value::String(prompt),
                            opts,
                            json!(3),
                        ],
                    )
                })
                .await;
            if let Err(err) = res {
                let _ = this.update(cx, |app, cx| {
                    app.threed.running = false;
                    app.set_toast_tone(format!("3D-Fehler: {err}"), ToastTone::Bad, cx);
                });
            }
        })
        .detach();
        cx.notify();
    }

    pub fn cancel_threed_run(&mut self, cx: &mut Context<Self>) {
        let Some(project_id) = self.store.active_threed_id.clone() else {
            return;
        };
        let backend = Arc::clone(&self.backend);
        thread::spawn(move || {
            let _ = backend.call("3d:cancel", &[Value::String(project_id)]);
        });
        self.threed.running = false;
        cx.notify();
    }

    pub fn export_threed_project(&mut self, cx: &mut Context<Self>) {
        let Some(project_id) = self.store.active_threed_id.clone() else {
            return;
        };
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    backend.call(
                        "3d:export",
                        &[Value::String(project_id), Value::String("glb".to_owned())],
                    )
                })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(_) => app.set_toast("3D-Projekt exportiert.", cx),
                Err(err) => app.set_toast(format!("Export: {err}"), cx),
            });
        })
        .detach();
    }

    pub fn export_workspace_zip(&mut self, cx: &mut Context<Self>) {
        let cwd = self
            .store
            .active_session()
            .map(|s| s.cwd.clone())
            .filter(|p| !p.trim().is_empty())
            .unwrap_or_else(|| self.store.data.settings.default_cwd.clone());
        self.export_workspace_zip_for_cwd(cwd, cx);
    }

    pub fn export_workspace_zip_for_cwd(&mut self, cwd: String, cx: &mut Context<Self>) {
        let workspace = PathBuf::from(&cwd);
        if !workspace.is_dir() {
            self.set_toast_tone("Kein gültiger Projektordner aktiv.", ToastTone::Warn, cx);
            return;
        }
        self.set_toast_tone("Erstelle ZIP in .quorum-Sandbox …", ToastTone::Info, cx);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    create_sandbox_zip(&workspace, &SandboxZipOptions::default())
                        .map_err(|e| e.to_string())
                })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(report) => {
                    let file_name = Path::new(&report.output_path)
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("workspace.zip");
                    let size_kb = (report.compressed_bytes as f64) / 1024.0;
                    let size_label = if size_kb >= 1024.0 {
                        format!("{:.1} MB", size_kb / 1024.0)
                    } else {
                        format!("{:.0} KB", size_kb.max(1.0))
                    };
                    app.set_toast_tone(
                        format!(
                            "Sandbox-ZIP erstellt: {file_name} ({} Dateien, {size_label})",
                            report.file_count
                        ),
                        ToastTone::Ok,
                        cx,
                    );
                }
                Err(err) => {
                    app.set_toast_tone(format!("Sandbox-ZIP: {err}"), ToastTone::Bad, cx);
                }
            });
        })
        .detach();
    }

    pub fn refresh_workflows(&mut self, cx: &mut Context<Self>) {
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { backend.call("wf:list", &[]) })
                .await;
            if let Ok(val) = res
                && let Ok(list) = serde_json::from_value::<Vec<WorkflowDef>>(val)
            {
                let _ = this.update(cx, |app, cx| {
                    if app.store.active_workflow_id.is_none() {
                        app.store.active_workflow_id = list.first().map(|w| w.id.clone());
                    }
                    app.store.workflows = list;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn create_workflow(&mut self, cx: &mut Context<Self>) {
        let id = Uuid::new_v4().to_string();
        let input_id = Uuid::new_v4().to_string();
        let llm_id = Uuid::new_v4().to_string();
        let output_id = Uuid::new_v4().to_string();
        let provider = cli_workflow_provider(&self.store.data.settings.default_provider);
        let wf = WorkflowDef {
            id: id.clone(),
            name: format!("Workflow {}", self.store.workflows.len() + 1),
            version: 1,
            updated_at: now_ms(),
            nodes: vec![
                WorkflowNode {
                    id: input_id.clone(),
                    kind: "input".to_owned(),
                    label: "Eingabe".to_owned(),
                    config: json!({ "value": "" }),
                    inputs: Vec::new(),
                },
                WorkflowNode {
                    id: llm_id.clone(),
                    kind: "llm".to_owned(),
                    label: "KI-Antwort".to_owned(),
                    config: json!({
                        "engine": { "type": "cli", "provider": provider },
                        "system": "",
                    }),
                    inputs: vec![json!({ "from": input_id })],
                },
                WorkflowNode {
                    id: output_id,
                    kind: "output".to_owned(),
                    label: "Ausgabe".to_owned(),
                    config: json!({}),
                    inputs: vec![json!({ "from": llm_id })],
                },
            ],
        };
        self.store.workflows.insert(0, wf);
        self.store.active_workflow_id = Some(id.clone());
        self.select_wf_node(&llm_id, cx);
        self.save_workflow(&id, cx);
        cx.notify();
    }

    pub fn select_wf_node(&mut self, node_id: &str, cx: &mut Context<Self>) {
        self.wf_selected_node_id = Some(node_id.to_owned());
        let active_wf = self
            .store
            .active_workflow_id
            .as_deref()
            .and_then(|wid| self.store.workflows.iter().find(|w| w.id == wid));
        if let Some(node) = active_wf.and_then(|wf| wf.nodes.iter().find(|n| n.id == node_id)) {
            let label = node.label.clone();
            let prompt = match node.kind.as_str() {
                "template" => node.config["template"].as_str(),
                "condition" => node.config["pattern"].as_str(),
                "input" => node.config["value"].as_str(),
                _ => node.config["system"]
                    .as_str()
                    .or_else(|| node.config["prompt"].as_str()),
            }
            .unwrap_or_default()
            .to_owned();
            self.wf_node_label_input
                .update(cx, |i, cx| i.set_text(label, cx));
            self.wf_node_prompt_input
                .update(cx, |i, cx| i.set_text(prompt, cx));
        }
        cx.notify();
    }

    pub fn update_selected_wf_node_label(&mut self, label: &str, cx: &mut Context<Self>) {
        let Some(wid) = self.store.active_workflow_id.clone() else {
            return;
        };
        let Some(nid) = self.wf_selected_node_id.clone() else {
            return;
        };
        if let Some(wf) = self.store.workflows.iter_mut().find(|w| w.id == wid)
            && let Some(node) = wf.nodes.iter_mut().find(|n| n.id == nid)
        {
            node.label = label.to_owned();
            wf.updated_at = now_ms();
            self.wf_dirty = true;
            cx.notify();
        }
    }

    pub fn update_selected_wf_node_prompt(&mut self, prompt: &str, cx: &mut Context<Self>) {
        let Some(wid) = self.store.active_workflow_id.clone() else {
            return;
        };
        let Some(nid) = self.wf_selected_node_id.clone() else {
            return;
        };
        if let Some(wf) = self.store.workflows.iter_mut().find(|w| w.id == wid)
            && let Some(node) = wf.nodes.iter_mut().find(|n| n.id == nid)
        {
            let key = match node.kind.as_str() {
                "template" => "template",
                "condition" => "pattern",
                "input" => "value",
                _ => "system",
            };
            node.config[key] = Value::String(prompt.to_owned());
            wf.updated_at = now_ms();
            self.wf_dirty = true;
            cx.notify();
        }
    }

    pub fn update_selected_wf_node_provider(&mut self, provider: &str, cx: &mut Context<Self>) {
        let Some(wid) = self.store.active_workflow_id.clone() else {
            return;
        };
        let Some(nid) = self.wf_selected_node_id.clone() else {
            return;
        };
        if let Some(wf) = self.store.workflows.iter_mut().find(|w| w.id == wid)
            && let Some(node) = wf.nodes.iter_mut().find(|n| n.id == nid)
        {
            node.config["engine"] = json!({
                "type": "cli",
                "provider": cli_workflow_provider(provider),
            });
            wf.updated_at = now_ms();
            self.wf_dirty = true;
            cx.notify();
        }
    }

    pub fn add_workflow_node(
        &mut self,
        wf_id: &str,
        kind: &str,
        label: &str,
        cx: &mut Context<Self>,
    ) {
        let new_id = Uuid::new_v4().to_string();
        let default_prov = cli_workflow_provider(&self.store.data.settings.default_provider);
        if let Some(wf) = self.store.workflows.iter_mut().find(|w| w.id == wf_id) {
            let prev = wf
                .nodes
                .iter()
                .rev()
                .find(|n| n.kind != "output")
                .map(|n| (n.id.clone(), n.kind.clone()));
            let config = match kind {
                "llm" => json!({
                    "engine": { "type": "cli", "provider": default_prov },
                    "system": "",
                }),
                "template" => json!({ "template": "{{in}}" }),
                "condition" => json!({ "mode": "contains", "pattern": "" }),
                "input" => json!({ "value": "" }),
                _ => json!({}),
            };
            let inputs = if kind == "input" {
                Vec::new()
            } else if let Some((prev_id, prev_kind)) = prev {
                if prev_kind == "condition" && kind != "condition" {
                    vec![json!({ "from": prev_id, "port": "true" })]
                } else if prev_kind != "condition" {
                    vec![json!({ "from": prev_id })]
                } else {
                    Vec::new()
                }
            } else {
                Vec::new()
            };
            let insert_pos = wf
                .nodes
                .iter()
                .position(|n| n.kind == "output")
                .unwrap_or(wf.nodes.len());
            wf.nodes.insert(
                insert_pos,
                WorkflowNode {
                    id: new_id.clone(),
                    kind: kind.to_owned(),
                    label: label.to_owned(),
                    config,
                    inputs,
                },
            );
            // Re-wire output node to take the newly added step if present.
            if kind != "output"
                && let Some(out_node) = wf.nodes.iter_mut().find(|n| n.kind == "output")
            {
                let link = if kind == "condition" {
                    json!({ "from": new_id, "port": "true" })
                } else {
                    json!({ "from": new_id })
                };
                out_node.inputs = vec![link];
            }
            wf.updated_at = now_ms();
            self.wf_dirty = true;
        }
        self.select_wf_node(&new_id, cx);
        cx.notify();
    }

    pub fn remove_workflow_node(&mut self, wf_id: &str, node_id: &str, cx: &mut Context<Self>) {
        if let Some(wf) = self.store.workflows.iter_mut().find(|w| w.id == wf_id) {
            wf.nodes.retain(|n| n.id != node_id);
            for node in &mut wf.nodes {
                node.inputs
                    .retain(|inp| inp["from"].as_str() != Some(node_id));
            }
            wf.updated_at = now_ms();
            self.wf_dirty = true;
        }
        if self.wf_selected_node_id.as_deref() == Some(node_id) {
            self.wf_selected_node_id = None;
        }
        cx.notify();
    }

    pub fn save_workflow(&mut self, wf_id: &str, cx: &mut Context<Self>) {
        let Some(wf) = self.store.workflows.iter().find(|w| w.id == wf_id).cloned() else {
            return;
        };
        let Ok(val) = serde_json::to_value(&wf) else {
            return;
        };
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { backend.call("wf:save", &[val]) })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(_) => {
                    app.wf_dirty = false;
                    app.set_toast_tone("Workflow gespeichert.", ToastTone::Ok, cx);
                }
                Err(err) => {
                    app.set_toast_tone(format!("Workflow-Speichern: {err}"), ToastTone::Bad, cx);
                }
            });
        })
        .detach();
    }

    pub fn delete_workflow(&mut self, wf_id: &str, cx: &mut Context<Self>) {
        let id = wf_id.to_owned();
        self.store.workflows.retain(|w| w.id != id);
        if self.store.active_workflow_id.as_deref() == Some(wf_id) {
            self.store.active_workflow_id = self.store.workflows.first().map(|w| w.id.clone());
            self.wf_selected_node_id = None;
        }
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { backend.call("wf:delete", &[Value::String(id)]) })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(_) => app.set_toast_tone("Workflow gelöscht.", ToastTone::Info, cx),
                Err(err) => {
                    app.set_toast_tone(format!("Workflow-Löschen: {err}"), ToastTone::Bad, cx)
                }
            });
        })
        .detach();
        cx.notify();
    }

    pub fn run_workflow(&mut self, wf_id: &str, cx: &mut Context<Self>) {
        if self.wf_running_id.is_some() {
            self.set_toast_tone("Workflow läuft bereits.", ToastTone::Warn, cx);
            return;
        }
        let Some(wf) = self.store.workflows.iter().find(|w| w.id == wf_id).cloned() else {
            return;
        };
        let input_text = self.wf_input.read(cx).text().to_owned();
        let target_id = wf.id.clone();
        let mut inputs_map = serde_json::Map::new();
        for node in &wf.nodes {
            if node.kind == "input" {
                inputs_map.insert(node.id.clone(), Value::String(input_text.clone()));
            }
        }
        let dirty_snapshot = if self.wf_dirty {
            serde_json::to_value(&wf).ok()
        } else {
            None
        };
        self.wf_events.clear();
        self.wf_events
            .push(format!("Starte Workflow „{}“ …", wf.name));
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    if let Some(val) = dirty_snapshot {
                        let _ = backend.call("wf:save", &[val]);
                    }
                    backend.call(
                        "wf:run",
                        &[Value::String(target_id), Value::Object(inputs_map)],
                    )
                })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(val) => {
                    app.wf_dirty = false;
                    if let Some(rid) = val.as_str() {
                        app.wf_running_id = Some(rid.to_owned());
                    }
                    cx.notify();
                }
                Err(err) => {
                    app.wf_running_id = None;
                    app.wf_events.push(format!("Fehler: {err}"));
                    app.set_toast_tone(format!("Workflow-Start: {err}"), ToastTone::Bad, cx);
                }
            });
        })
        .detach();
        cx.notify();
    }

    pub fn cancel_workflow_run(&mut self, run_id: &str, cx: &mut Context<Self>) {
        let rid = run_id.to_owned();
        let backend = Arc::clone(&self.backend);
        thread::spawn(move || {
            let _ = backend.call("wf:cancel", &[Value::String(rid)]);
        });
        self.wf_running_id = None;
        self.set_toast_tone("Workflow gestoppt.", ToastTone::Warn, cx);
    }

    pub fn refresh_local_models(&mut self, cx: &mut Context<Self>) {
        self.models_busy = true;
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let py = backend.call("py:status", &[]);
                    let list = backend.call("models:list", &[]);
                    (py, list)
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.models_busy = false;
                if let Ok(py) = res.0 {
                    app.py_status = Some(py);
                }
                if let Ok(val) = res.1
                    && let Some(arr) = val.as_array()
                {
                    app.local_models = arr.clone();
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn setup_python_env(&mut self, cx: &mut Context<Self>) {
        self.models_busy = true;
        let backend = Arc::clone(&self.backend);
        self.set_toast_tone("Python-Laufzeit wird eingerichtet …", ToastTone::Info, cx);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { backend.call("py:setup", &[]) })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.models_busy = false;
                app.refresh_local_models(cx);
                match res {
                    Ok(_) => app.set_toast_tone("Python-Laufzeit bereit.", ToastTone::Ok, cx),
                    Err(err) => {
                        app.set_toast_tone(format!("Setup-Fehler: {err}"), ToastTone::Bad, cx)
                    }
                }
            });
        })
        .detach();
    }

    pub fn search_hf_models(&mut self, cx: &mut Context<Self>) {
        let query = self.hf_query_input.read(cx).text().trim().to_owned();
        if query.is_empty() {
            return;
        }
        self.models_busy = true;
        self.hf_searched = true;
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { backend.call("models:search", &[Value::String(query)]) })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.models_busy = false;
                match res {
                    Ok(val) => {
                        app.hf_results = val.as_array().cloned().unwrap_or_default();
                        cx.notify();
                    }
                    Err(err) => {
                        app.set_toast_tone(
                            format!("Suche fehlgeschlagen: {err}"),
                            ToastTone::Bad,
                            cx,
                        );
                    }
                }
            });
        })
        .detach();
        cx.notify();
    }

    pub fn download_hf_model(&mut self, repo_id: &str, cx: &mut Context<Self>) {
        let repo = repo_id.to_owned();
        self.models_busy = true;
        let backend = Arc::clone(&self.backend);
        self.set_toast_tone(format!("Download gestartet: {repo}"), ToastTone::Info, cx);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { backend.call("models:download", &[json!({ "repoId": repo })]) })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.models_busy = false;
                app.refresh_local_models(cx);
                match res {
                    Ok(_) => app.set_toast_tone("Modell heruntergeladen.", ToastTone::Ok, cx),
                    Err(err) => app.set_toast_tone(format!("Download: {err}"), ToastTone::Bad, cx),
                }
            });
        })
        .detach();
    }

    pub fn delete_local_model(&mut self, id: &str, cx: &mut Context<Self>) {
        let mid = id.to_owned();
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { backend.call("models:delete", &[Value::String(mid)]) })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.refresh_local_models(cx);
                match res {
                    Ok(_) => app.set_toast_tone("Modell gelöscht.", ToastTone::Info, cx),
                    Err(err) => app.set_toast_tone(format!("Löschen: {err}"), ToastTone::Bad, cx),
                }
            });
        })
        .detach();
    }

    pub fn run_tools_command(&mut self, cx: &mut Context<Self>) {
        let raw = self.tools_cmd_input.read(cx).text().trim().to_owned();
        if raw.is_empty() {
            self.set_toast_tone(
                "Bitte Argumente eingeben (z. B. --version).",
                ToastTone::Warn,
                cx,
            );
            return;
        }
        let args = split_shell_args(&raw);
        let prov = self.tools_provider.clone();
        self.run_cli_tool(&prov, args, cx);
    }

    pub fn run_cli_tool(&mut self, provider: &str, args: Vec<String>, cx: &mut Context<Self>) {
        let prov = provider.to_owned();
        let cwd = self.store.data.settings.default_cwd.clone();
        self.tools_running = true;
        self.tools_output = format!("Führe {prov} {} aus …", args.join(" "));
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    backend.call(
                        "cli:exec",
                        &[Value::String(prov), json!(args), Value::String(cwd)],
                    )
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.tools_running = false;
                match res {
                    Ok(val) => {
                        let out = val["stdout"].as_str().unwrap_or_default();
                        let err = val["stderr"].as_str().unwrap_or_default();
                        app.tools_output = if err.is_empty() {
                            out.to_owned()
                        } else if out.is_empty() {
                            err.to_owned()
                        } else {
                            format!("{out}\n--- stderr ---\n{err}")
                        };
                        cx.notify();
                    }
                    Err(err) => {
                        app.tools_output = format!("Fehler: {err}");
                        cx.notify();
                    }
                }
            });
        })
        .detach();
        cx.notify();
    }
}

fn cli_workflow_provider(provider: &str) -> &'static str {
    match provider {
        "claude" => "claude",
        "codex" => "codex",
        "antigravity" => "antigravity",
        "kimi" => "kimi",
        "opencode" => "opencode",
        _ => "claude",
    }
}

fn split_shell_args(raw: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    for ch in raw.chars() {
        match quote {
            Some(q) if ch == q => quote = None,
            Some(_) => cur.push(ch),
            None if ch == '"' || ch == '\'' => quote = Some(ch),
            None if ch.is_whitespace() => {
                if !cur.is_empty() {
                    args.push(std::mem::take(&mut cur));
                }
            }
            None => cur.push(ch),
        }
    }
    if !cur.is_empty() {
        args.push(cur);
    }
    args
}

fn json_string_vec(val: &Value) -> Vec<String> {
    val.as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|v| {
                    v.as_str()
                        .or_else(|| v["name"].as_str())
                        .or_else(|| v["path"].as_str())
                        .or_else(|| v["prompt"].as_str())
                        .map(ToOwned::to_owned)
                })
                .collect()
        })
        .unwrap_or_default()
}
