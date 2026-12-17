use super::QuorumApp;
use crate::state::{
    backend::Backend,
    models::{ThreeDProjectInfo, WorkflowDef, WorkflowNode},
    store::now_ms,
};
use crate::views::threed::ThreeDDetail;
use gpui::Context;
use serde_json::{Value, json};
use std::{path::Path, sync::Arc, thread};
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
            if let Ok(val) = res
                && let Some(id) = val["id"].as_str().map(ToOwned::to_owned)
            {
                let _ = this.update(cx, |app, cx| {
                    app.refresh_threed_projects(cx);
                    app.load_threed_project(&id, cx);
                });
            }
        })
        .detach();
    }

    pub fn load_threed_project(&mut self, id: &str, cx: &mut Context<Self>) {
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
            let _ = cx
                .background_executor()
                .spawn(async move { backend.call("3d:delete", &[Value::String(id_owned)]) })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.threed.active = None;
                app.store.active_threed_id = None;
                app.refresh_threed_projects(cx);
            });
        })
        .detach();
    }

    pub fn run_threed_prompt(&mut self, cx: &mut Context<Self>) {
        let prompt = self.threed_prompt.read(cx).text().trim().to_owned();
        if prompt.is_empty() {
            return;
        }
        let Some(project_id) = self.store.active_threed_id.clone() else {
            self.set_toast("Bitte zuerst ein 3D-Projekt anlegen.", cx);
            return;
        };
        self.threed_prompt.update(cx, |i, cx| i.clear(cx));
        self.threed_prompt_has_text = false;
        self.threed.running = true;
        self.threed.log.push(format!("> {prompt}"));
        let provider = self.store.data.settings.default_provider.clone();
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
                            json!({ "provider": provider }),
                            json!(3),
                        ],
                    )
                })
                .await;
            if let Err(err) = res {
                let _ = this.update(cx, |app, cx| {
                    app.threed.running = false;
                    app.set_toast(format!("3D-Fehler: {err}"), cx);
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
        let wf = WorkflowDef {
            id: id.clone(),
            name: format!("Workflow {}", self.store.workflows.len() + 1),
            version: 1,
            updated_at: now_ms(),
            nodes: vec![
                WorkflowNode {
                    id: Uuid::new_v4().to_string(),
                    kind: "input".to_owned(),
                    label: "Eingabe".to_owned(),
                    config: json!({}),
                    inputs: Vec::new(),
                },
                WorkflowNode {
                    id: Uuid::new_v4().to_string(),
                    kind: "llm".to_owned(),
                    label: "KI-Antwort".to_owned(),
                    config: json!({ "provider": self.store.data.settings.default_provider }),
                    inputs: Vec::new(),
                },
                WorkflowNode {
                    id: Uuid::new_v4().to_string(),
                    kind: "output".to_owned(),
                    label: "Ausgabe".to_owned(),
                    config: json!({}),
                    inputs: Vec::new(),
                },
            ],
        };
        self.store.workflows.insert(0, wf);
        self.store.active_workflow_id = Some(id.clone());
        self.save_workflow(&id, cx);
        cx.notify();
    }

    pub fn add_workflow_node(
        &mut self,
        wf_id: &str,
        kind: &str,
        label: &str,
        cx: &mut Context<Self>,
    ) {
        if let Some(wf) = self.store.workflows.iter_mut().find(|w| w.id == wf_id) {
            wf.nodes.push(WorkflowNode {
                id: Uuid::new_v4().to_string(),
                kind: kind.to_owned(),
                label: label.to_owned(),
                config: json!({}),
                inputs: Vec::new(),
            });
            wf.updated_at = now_ms();
        }
        cx.notify();
    }

    pub fn remove_workflow_node(&mut self, wf_id: &str, node_id: &str, cx: &mut Context<Self>) {
        if let Some(wf) = self.store.workflows.iter_mut().find(|w| w.id == wf_id) {
            wf.nodes.retain(|n| n.id != node_id);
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
                Ok(_) => app.set_toast("Workflow gespeichert.", cx),
                Err(err) => app.set_toast(format!("Workflow-Speichern: {err}"), cx),
            });
        })
        .detach();
    }

    pub fn delete_workflow(&mut self, wf_id: &str, cx: &mut Context<Self>) {
        let id = wf_id.to_owned();
        self.store.workflows.retain(|w| w.id != id);
        if self.store.active_workflow_id.as_deref() == Some(wf_id) {
            self.store.active_workflow_id = self.store.workflows.first().map(|w| w.id.clone());
        }
        let backend = Arc::clone(&self.backend);
        thread::spawn(move || {
            let _ = backend.call("wf:delete", &[Value::String(id)]);
        });
        cx.notify();
    }

    pub fn run_workflow(&mut self, wf_id: &str, cx: &mut Context<Self>) {
        let Some(wf) = self.store.workflows.iter().find(|w| w.id == wf_id).cloned() else {
            return;
        };
        let input_text = self.wf_input.read(cx).text().to_owned();
        let target_id = wf.id.clone();
        self.wf_events.clear();
        self.wf_events
            .push(format!("Starte Workflow „{}“ …", wf.name));
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    backend.call(
                        "wf:run",
                        &[Value::String(target_id), json!({ "input": input_text })],
                    )
                })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(val) => {
                    if let Some(rid) = val.as_str() {
                        app.wf_running_id = Some(rid.to_owned());
                    }
                    cx.notify();
                }
                Err(err) => {
                    app.wf_running_id = None;
                    app.wf_events.push(format!("Fehler: {err}"));
                    cx.notify();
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
        cx.notify();
    }

    pub fn refresh_local_models(&mut self, cx: &mut Context<Self>) {
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let py = backend.call("py:status", &[]).ok();
                    let list = backend.call("models:list", &[]).ok();
                    (py, list)
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.py_status = res.0;
                if let Some(val) = res.1
                    && let Some(arr) = val.as_array()
                {
                    app.local_models = arr.clone();
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn setup_python_env(&mut self, cx: &mut Context<Self>) {
        let backend = Arc::clone(&self.backend);
        self.set_toast("Python-Laufzeit wird eingerichtet …", cx);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { backend.call("py:setup", &[]) })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.refresh_local_models(cx);
                match res {
                    Ok(_) => app.set_toast("Python-Laufzeit bereit.", cx),
                    Err(err) => app.set_toast(format!("Setup-Fehler: {err}"), cx),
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
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { backend.call("models:search", &[Value::String(query)]) })
                .await;
            if let Ok(val) = res
                && let Some(arr) = val.as_array()
            {
                let items = arr.clone();
                let _ = this.update(cx, |app, cx| {
                    app.hf_results = items;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn download_hf_model(&mut self, repo_id: &str, cx: &mut Context<Self>) {
        let repo = repo_id.to_owned();
        let backend = Arc::clone(&self.backend);
        self.set_toast(format!("Download gestartet: {repo}"), cx);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { backend.call("models:download", &[json!({ "repoId": repo })]) })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.refresh_local_models(cx);
                if let Err(err) = res {
                    app.set_toast(format!("Download: {err}"), cx);
                }
            });
        })
        .detach();
    }

    pub fn delete_local_model(&mut self, id: &str, cx: &mut Context<Self>) {
        let mid = id.to_owned();
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let _ = cx
                .background_executor()
                .spawn(async move { backend.call("models:delete", &[Value::String(mid)]) })
                .await;
            let _ = this.update(cx, |app, cx| app.refresh_local_models(cx));
        })
        .detach();
    }

    pub fn run_cli_tool(&mut self, provider: &str, args: Vec<String>, cx: &mut Context<Self>) {
        let prov = provider.to_owned();
        let cwd = self.store.data.settings.default_cwd.clone();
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
            let _ = this.update(cx, |app, cx| match res {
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
            });
        })
        .detach();
        cx.notify();
    }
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
