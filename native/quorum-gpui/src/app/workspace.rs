use super::QuorumApp;
use crate::state::{
    backend::Backend,
    catalog::{canonical_model, default_visible_model},
    models::{ThreeDProjectInfo, WorkflowDef, WorkflowNode},
    store::{ToastTone, decode_base64, now_ms},
};
use crate::views::threed::{
    ThreeDAnimation, ThreeDDetail, ThreeDHistoryEntry, ThreeDTexture, ThreeDViewMode,
    ThreeDWorkfile,
};
use crate::views::workflows::validate_workflow_nodes;
use gpui::{Context, PathPromptOptions};
use quorum_core::workspace::sandbox_zip::{SandboxZipOptions, create_sandbox_zip};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};
use uuid::Uuid;

impl QuorumApp {
    pub fn refresh_threed_projects(&mut self, cx: &mut Context<Self>) {
        let backend = Arc::clone(&self.backend);
        let current_active = self.store.active_threed_id.clone();
        cx.spawn(async move |this, cx| {
            let res = backend.call_async("3d:list", &[]).await;
            if let Ok(val) = res
                && let Ok(list) = serde_json::from_value::<Vec<ThreeDProjectInfo>>(val)
            {
                let active_id = current_active
                    .filter(|id| list.iter().any(|p| &p.id == id))
                    .or_else(|| list.first().map(|p| p.id.clone()));
                let running = if let Some(ref aid) = active_id {
                    backend
                        .call_async("3d:running", &[Value::String(aid.clone())])
                        .await
                        .ok()
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false)
                } else {
                    false
                };
                let _ = this.update(cx, |app, cx| {
                    app.store.threed_projects = list;
                    app.threed.running = running;
                    if let Some(aid) = active_id
                        && (app.store.active_threed_id.as_deref() != Some(aid.as_str())
                            || app.threed.active.is_none())
                    {
                        app.load_threed_project(&aid, cx);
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
            let res = backend
                .call_async("3d:create", &[Value::String("Neues 3D-Modell".to_owned())])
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
        self.refresh_threed_tools(cx);
        cx.notify();
    }

    pub fn refresh_threed_tools(&mut self, cx: &mut Context<Self>) {
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = backend.call_async("3d:tools", &[]).await;
            let _ = this.update(cx, |app, cx| {
                if let Ok(val) = res {
                    app.threed_tools_status = Some(val);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn install_threed_tool(&mut self, id: &str, with_mcp: bool, cx: &mut Context<Self>) {
        let tid = id.to_owned();
        let backend = Arc::clone(&self.backend);
        self.threed_tool_progress.insert(
            tid.clone(),
            json!({ "tool": tid, "stage": "starting", "message": "Installation wird gestartet …" }),
        );
        cx.spawn(async move |this, cx| {
            let res = backend
                .call_async(
                    "3d:tool-install",
                    &[Value::String(tid.clone()), json!({ "mcp": with_mcp })],
                )
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(_) => {
                    app.set_toast_tone(
                        format!("Installation von {tid} gestartet."),
                        ToastTone::Info,
                        cx,
                    );
                }
                Err(err) => {
                    app.threed_tool_progress.remove(&tid);
                    app.set_toast_tone(format!("3D-Installation: {err}"), ToastTone::Bad, cx);
                }
            });
        })
        .detach();
        cx.notify();
    }

    pub fn cancel_threed_tool_install(&mut self, id: &str, cx: &mut Context<Self>) {
        let tid = id.to_owned();
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let _ = backend
                .call_async("3d:tool-cancel", &[Value::String(tid.clone())])
                .await;
            let _ = this.update(cx, |app, cx| {
                app.threed_tool_progress.remove(&tid);
                app.refresh_threed_tools(cx);
                app.set_toast_tone("Installation abgebrochen.", ToastTone::Warn, cx);
            });
        })
        .detach();
    }

    pub fn remove_threed_tool(&mut self, id: &str, cx: &mut Context<Self>) {
        let tid = id.to_owned();
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = backend
                .call_async("3d:tool-remove", &[Value::String(tid.clone())])
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(val) => {
                    app.threed_tools_status = Some(val);
                    app.set_toast_tone(format!("{tid} entfernt."), ToastTone::Info, cx);
                }
                Err(err) => app.set_toast_tone(format!("Entfernen: {err}"), ToastTone::Bad, cx),
            });
        })
        .detach();
    }

    pub fn toggle_threed_mcp(&mut self, enabled: bool, cx: &mut Context<Self>) {
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = backend
                .call_async("3d:tool-mcp", &[Value::Bool(enabled)])
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(val) => {
                    app.threed_tools_status = Some(val);
                    app.set_toast_tone(
                        if enabled {
                            "Blockbench MCP-Plugin aktiviert."
                        } else {
                            "Blockbench MCP-Plugin entfernt."
                        },
                        ToastTone::Ok,
                        cx,
                    );
                }
                Err(err) => app.set_toast_tone(format!("MCP-Plugin: {err}"), ToastTone::Bad, cx),
            });
        })
        .detach();
    }

    pub fn open_threed_live_viewer(&mut self, cx: &mut Context<Self>) {
        let Some(project_id) = self.store.active_threed_id.clone() else {
            return;
        };
        self.threed.view_mode = ThreeDViewMode::Live;
        self.threed.live_error = None;
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = backend
                .call_async("3d:viewer-open", &[Value::String(project_id)])
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(_) => {
                    app.threed.viewer_open = true;
                    cx.notify();
                }
                Err(err) => {
                    app.threed.viewer_open = false;
                    app.threed.live_error = Some(err.clone());
                    app.set_toast_tone(format!("Live-Ansicht: {err}"), ToastTone::Bad, cx);
                }
            });
        })
        .detach();
        cx.notify();
    }

    pub fn close_threed_live_viewer(&mut self, cx: &mut Context<Self>) {
        let Some(project_id) = self.store.active_threed_id.clone() else {
            self.threed.viewer_open = false;
            return;
        };
        self.threed.viewer_open = false;
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |_this, _cx| {
            let _ = backend
                .call_async("3d:viewer-close", &[Value::String(project_id)])
                .await;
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
            let res = backend
                .call_async(channel, &[Value::String(project_id)])
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(_) => app.set_toast_tone("Externes 3D-Programm gestartet.", ToastTone::Ok, cx),
                Err(err) => app.set_toast_tone(format!("3D-Programm: {err}"), ToastTone::Bad, cx),
            });
        })
        .detach();
    }

    pub fn load_threed_project(&mut self, id: &str, cx: &mut Context<Self>) {
        let switching = self.store.active_threed_id.as_deref() != Some(id);
        if switching {
            self.threed.log.clear();
            self.threed.anim_selected = 0;
            self.threed.anim_frame = 0;
            self.threed.anim_playing = false;
        }
        self.store.active_threed_id = Some(id.to_owned());
        let id_owned = id.to_owned();
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = backend
                .call_async("3d:get", &[Value::String(id_owned.clone())])
                .await;
            let wf_res = backend
                .call_async("3d:workfiles", &[Value::String(id_owned.clone())])
                .await;
            let run_res = backend
                .call_async("3d:running", &[Value::String(id_owned.clone())])
                .await;
            if let Ok(val) = res {
                let id_for_detail = id_owned.clone();
                let wf_val = wf_res.ok().unwrap_or(Value::Null);
                let is_running = run_res.ok().and_then(|v| v.as_bool()).unwrap_or(false);
                let detail = cx
                    .background_executor()
                    .spawn(async move { build_threed_detail(&id_for_detail, &val, &wf_val) })
                    .await;
                let _ = this.update(cx, |app, cx| {
                    if app.store.active_threed_id.as_deref() == Some(id_owned.as_str()) {
                        app.threed.active = Some(detail);
                        app.threed.running = is_running;
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    pub fn restore_threed_version(&mut self, id: &str, file: &str, cx: &mut Context<Self>) {
        let pid = id.to_owned();
        let fname = file.to_owned();
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = backend
                .call_async(
                    "3d:restore",
                    &[Value::String(pid.clone()), Value::String(fname)],
                )
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(_) => {
                    app.load_threed_project(&pid, cx);
                    app.set_toast_tone("Modellstand wiederhergestellt.", ToastTone::Ok, cx);
                }
                Err(err) => {
                    app.set_toast_tone(format!("Wiederherstellen: {err}"), ToastTone::Bad, cx);
                }
            });
        })
        .detach();
    }

    pub fn delete_threed_project(&mut self, id: &str, cx: &mut Context<Self>) {
        let id_owned = id.to_owned();
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = backend
                .call_async("3d:delete", &[Value::String(id_owned)])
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
        self.threed_prompt.update(cx, |i, cx| i.clear(cx));
        self.threed_prompt_has_text = false;
        self.threed.running = true;
        self.threed.log_expanded = true;
        self.threed.log.push(format!("> {prompt}"));

        let provider = self
            .threed
            .provider
            .clone()
            .unwrap_or_else(|| self.store.data.settings.default_provider.clone());
        let mut prov_opts = self
            .store
            .data
            .settings
            .provider_defaults
            .get(&provider)
            .cloned()
            .unwrap_or_default();
        if let Some(m) = self.threed.model.clone() {
            prov_opts.model = Some(m);
        } else if prov_opts.model.is_none() {
            let custom = self
                .store
                .data
                .settings
                .custom_models
                .get(&provider)
                .map(Vec::as_slice);
            prov_opts.model = default_visible_model(
                &provider,
                &self.store.statuses,
                custom,
                &self.store.data.settings.hidden_models,
                self.store.data.settings.show_older_models.unwrap_or(false),
            )
            .map(|m| canonical_model(&provider, &m));
        }
        let engine = if provider == "local" {
            if let Some(mid) = prov_opts.model.clone() {
                json!({ "type": "local", "modelId": mid })
            } else {
                json!({
                    "type": "provider",
                    "provider": provider,
                    "options": serde_json::to_value(&prov_opts).unwrap_or_else(|_| json!({})),
                })
            }
        } else {
            json!({
                "type": "provider",
                "provider": provider,
                "options": serde_json::to_value(&prov_opts).unwrap_or_else(|_| json!({})),
            })
        };

        let existing_id = self.store.active_threed_id.clone();
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let project_id = if let Some(pid) = existing_id {
                pid
            } else {
                let title: String = prompt.chars().take(48).collect();
                match backend
                    .call_async("3d:create", &[Value::String(title)])
                    .await
                {
                    Ok(val) => {
                        let Some(id) = val["id"].as_str().map(ToOwned::to_owned) else {
                            let _ = this.update(cx, |app, cx| {
                                app.threed.running = false;
                                app.set_toast_tone(
                                    "3D-Projekt konnte nicht erstellt werden.",
                                    ToastTone::Bad,
                                    cx,
                                );
                            });
                            return;
                        };
                        let id_copy = id.clone();
                        let _ = this.update(cx, |app, cx| {
                            app.store.active_threed_id = Some(id_copy.clone());
                            app.refresh_threed_projects(cx);
                            app.load_threed_project(&id_copy, cx);
                        });
                        id
                    }
                    Err(err) => {
                        let _ = this.update(cx, |app, cx| {
                            app.threed.running = false;
                            app.set_toast_tone(format!("3D-Projekt: {err}"), ToastTone::Bad, cx);
                        });
                        return;
                    }
                }
            };

            let res = backend
                .call_async(
                    "3d:run",
                    &[
                        Value::String(project_id),
                        Value::String(prompt),
                        engine,
                        json!(6),
                    ],
                )
                .await;
            if let Err(err) = res {
                let _ = this.update(cx, |app, cx| {
                    app.threed.running = false;
                    app.threed.log.push(format!("Fehler: {err}"));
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
        self.threed.running = false;
        cx.spawn(async move |_this, _cx| {
            let _ = backend
                .call_async("3d:cancel", &[Value::String(project_id)])
                .await;
        })
        .detach();
        cx.notify();
    }

    pub fn export_threed_project(&mut self, cx: &mut Context<Self>) {
        let Some(project_id) = self.store.active_threed_id.clone() else {
            return;
        };
        let format = self
            .store
            .data
            .settings
            .threed
            .as_ref()
            .and_then(|t| t.default_export_format.clone())
            .unwrap_or_else(|| "glb".to_owned());
        let fmt_upper = format.to_ascii_uppercase();
        let backend = Arc::clone(&self.backend);
        self.set_toast_tone(format!("Exportiere als {fmt_upper} …"), ToastTone::Info, cx);
        cx.spawn(async move |this, cx| {
            let res = backend
                .call_async(
                    "3d:export",
                    &[Value::String(project_id.clone()), Value::String(format)],
                )
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(val) => {
                    app.load_threed_project(&project_id, cx);
                    if let Some(p) = val.as_str() {
                        app.set_toast_tone(
                            format!("3D-Export ({fmt_upper}) gespeichert: {p}"),
                            ToastTone::Ok,
                            cx,
                        );
                    } else {
                        app.set_toast_tone(
                            format!("3D-Projekt als {fmt_upper} exportiert."),
                            ToastTone::Ok,
                            cx,
                        );
                    }
                }
                Err(err) => app.set_toast_tone(format!("Export: {err}"), ToastTone::Bad, cx),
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
            let res = backend.call_async("wf:list", &[]).await;
            if let Ok(val) = res
                && let Ok(list) = serde_json::from_value::<Vec<WorkflowDef>>(val)
            {
                let _ = this.update(cx, |app, cx| {
                    let target_id = app
                        .store
                        .active_workflow_id
                        .clone()
                        .filter(|id| list.iter().any(|w| &w.id == id))
                        .or_else(|| list.first().map(|w| w.id.clone()));
                    app.store.workflows = list;
                    app.store.active_workflow_id = target_id.clone();
                    if let Some(wid) = target_id
                        && let Some(wf) = app.store.workflows.iter().find(|w| w.id == wid)
                    {
                        let name = wf.name.clone();
                        app.wf_ui
                            .name_input
                            .update(cx, |i, cx| i.set_text(name, cx));
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn select_workflow(&mut self, wf_id: &str, cx: &mut Context<Self>) {
        self.store.active_workflow_id = Some(wf_id.to_owned());
        self.wf_selected_node_id = None;
        self.wf_ui.history_open = false;
        self.wf_ui.node_statuses.clear();
        self.wf_ui.last_artifacts.clear();
        self.wf_ui.run_inputs.clear();
        self.wf_ui.active_run_input_node = None;
        if let Some(wf) = self.store.workflows.iter().find(|w| w.id == wf_id) {
            let name = wf.name.clone();
            let first_input = wf.nodes.iter().find(|n| n.kind == "input").cloned();
            self.wf_ui
                .name_input
                .update(cx, |i, cx| i.set_text(name, cx));
            if let Some(in_node) = first_input {
                self.wf_ui.active_run_input_node = Some(in_node.id.clone());
                let def_val = in_node.config["value"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned();
                self.wf_input.update(cx, |i, cx| i.set_text(def_val, cx));
            }
        }
        cx.notify();
    }

    pub fn rename_active_workflow(&mut self, name: &str, cx: &mut Context<Self>) {
        let Some(wid) = self.store.active_workflow_id.clone() else {
            return;
        };
        if let Some(wf) = self.store.workflows.iter_mut().find(|w| w.id == wid)
            && wf.name != name
        {
            wf.name = name.to_owned();
            wf.updated_at = now_ms();
            self.wf_dirty = true;
            cx.notify();
        }
    }

    pub fn create_workflow(&mut self, cx: &mut Context<Self>) {
        let id = Uuid::new_v4().to_string();
        let input_id = Uuid::new_v4().to_string();
        let llm_id = Uuid::new_v4().to_string();
        let output_id = Uuid::new_v4().to_string();
        let provider = cli_workflow_provider(&self.store.data.settings.default_provider);
        let name = format!("Workflow {}", self.store.workflows.len() + 1);
        let wf = WorkflowDef {
            id: id.clone(),
            name: name.clone(),
            version: 1,
            updated_at: now_ms(),
            history: Vec::new(),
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
        self.wf_ui
            .name_input
            .update(cx, |i, cx| i.set_text(name, cx));
        self.wf_ui.active_run_input_node = Some(input_id);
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
            let neg = node.config["negative"]
                .as_str()
                .unwrap_or_default()
                .to_owned();
            self.wf_node_label_input
                .update(cx, |i, cx| i.set_text(label, cx));
            self.wf_node_prompt_input
                .update(cx, |i, cx| i.set_text(prompt, cx));
            self.wf_ui
                .image_negative_input
                .update(cx, |i, cx| i.set_text(neg, cx));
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

    pub fn update_selected_wf_node_local_model(&mut self, model_id: &str, cx: &mut Context<Self>) {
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
                "type": "local",
                "modelId": model_id,
            });
            wf.updated_at = now_ms();
            self.wf_dirty = true;
            cx.notify();
        }
    }

    pub fn update_selected_wf_node_image_model(&mut self, model_id: &str, cx: &mut Context<Self>) {
        self.update_selected_wf_node_image_param("modelId", Value::String(model_id.to_owned()), cx);
    }

    pub fn update_selected_wf_node_image_param(
        &mut self,
        key: &str,
        val: Value,
        cx: &mut Context<Self>,
    ) {
        let Some(wid) = self.store.active_workflow_id.clone() else {
            return;
        };
        let Some(nid) = self.wf_selected_node_id.clone() else {
            return;
        };
        if let Some(wf) = self.store.workflows.iter_mut().find(|w| w.id == wid)
            && let Some(node) = wf.nodes.iter_mut().find(|n| n.id == nid)
        {
            node.config[key] = val;
            wf.updated_at = now_ms();
            self.wf_dirty = true;
            cx.notify();
        }
    }

    pub fn update_selected_wf_node_condition_mode(&mut self, mode: &str, cx: &mut Context<Self>) {
        let Some(wid) = self.store.active_workflow_id.clone() else {
            return;
        };
        let Some(nid) = self.wf_selected_node_id.clone() else {
            return;
        };
        if let Some(wf) = self.store.workflows.iter_mut().find(|w| w.id == wid)
            && let Some(node) = wf.nodes.iter_mut().find(|n| n.id == nid)
        {
            node.config["mode"] = Value::String(mode.to_owned());
            wf.updated_at = now_ms();
            self.wf_dirty = true;
            cx.notify();
        }
    }

    pub fn update_selected_wf_node_subworkflow(&mut self, sub_id: &str, cx: &mut Context<Self>) {
        let Some(wid) = self.store.active_workflow_id.clone() else {
            return;
        };
        let Some(nid) = self.wf_selected_node_id.clone() else {
            return;
        };
        if let Some(wf) = self.store.workflows.iter_mut().find(|w| w.id == wid)
            && let Some(node) = wf.nodes.iter_mut().find(|n| n.id == nid)
        {
            node.config["workflowId"] = Value::String(sub_id.to_owned());
            wf.updated_at = now_ms();
            self.wf_dirty = true;
            cx.notify();
        }
    }

    pub fn update_selected_wf_node_reliability(
        &mut self,
        retries: Option<u32>,
        continue_on_error: Option<bool>,
        cx: &mut Context<Self>,
    ) {
        let Some(wid) = self.store.active_workflow_id.clone() else {
            return;
        };
        let Some(nid) = self.wf_selected_node_id.clone() else {
            return;
        };
        if let Some(wf) = self.store.workflows.iter_mut().find(|w| w.id == wid)
            && let Some(node) = wf.nodes.iter_mut().find(|n| n.id == nid)
        {
            if let Some(r) = retries {
                node.config["retries"] = json!(r);
            }
            if let Some(c) = continue_on_error {
                node.config["continueOnError"] = Value::Bool(c);
            }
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
        let first_img_model = self
            .local_models
            .iter()
            .find(|m| {
                m["capabilities"]
                    .as_array()
                    .is_some_and(|c| c.iter().any(|x| x.as_str() == Some("image")))
                    || m["format"].as_str() == Some("diffusers")
            })
            .and_then(|m| m["id"].as_str())
            .unwrap_or_default()
            .to_owned();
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
                "image" => json!({
                    "modelId": first_img_model,
                    "steps": 20,
                    "width": 512,
                    "height": 512,
                    "negative": "",
                }),
                "template" => json!({ "template": "{{in}}" }),
                "condition" => json!({ "mode": "contains", "pattern": "" }),
                "workflow" => json!({ "workflowId": "" }),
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
            // Re-link downstream nodes to removed node's primary incoming link if available.
            let removed_in = wf
                .nodes
                .iter()
                .find(|n| n.id == node_id)
                .and_then(|n| n.inputs.first().cloned());
            wf.nodes.retain(|n| n.id != node_id);
            for node in &mut wf.nodes {
                let had = node
                    .inputs
                    .iter()
                    .any(|inp| inp["from"].as_str() == Some(node_id));
                node.inputs
                    .retain(|inp| inp["from"].as_str() != Some(node_id));
                if had
                    && node.inputs.is_empty()
                    && let Some(ref bridge) = removed_in
                    && bridge["from"].as_str() != Some(node.id.as_str())
                {
                    node.inputs.push(bridge.clone());
                }
            }
            wf.updated_at = now_ms();
            self.wf_dirty = true;
        }
        if self.wf_selected_node_id.as_deref() == Some(node_id) {
            self.wf_selected_node_id = None;
        }
        cx.notify();
    }

    pub fn move_workflow_node(
        &mut self,
        wf_id: &str,
        node_id: &str,
        delta: isize,
        cx: &mut Context<Self>,
    ) {
        if let Some(wf) = self.store.workflows.iter_mut().find(|w| w.id == wf_id)
            && let Some(pos) = wf.nodes.iter().position(|n| n.id == node_id)
        {
            let target =
                (pos as isize + delta).clamp(0, wf.nodes.len().saturating_sub(1) as isize) as usize;
            if target != pos {
                let item = wf.nodes.remove(pos);
                wf.nodes.insert(target, item);
                wf.updated_at = now_ms();
                self.wf_dirty = true;
                cx.notify();
            }
        }
    }

    pub fn toggle_workflow_link(
        &mut self,
        wf_id: &str,
        node_id: &str,
        from_id: &str,
        port: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        if let Some(wf) = self.store.workflows.iter_mut().find(|w| w.id == wf_id)
            && let Some(node) = wf.nodes.iter_mut().find(|n| n.id == node_id)
        {
            let exists = node
                .inputs
                .iter()
                .position(|l| l["from"].as_str() == Some(from_id) && l["port"].as_str() == port);
            if let Some(idx) = exists {
                node.inputs.remove(idx);
            } else if let Some(p) = port {
                node.inputs.push(json!({ "from": from_id, "port": p }));
            } else {
                node.inputs.push(json!({ "from": from_id }));
            }
            wf.updated_at = now_ms();
            self.wf_dirty = true;
            cx.notify();
        }
    }

    pub fn select_wf_run_input_node(&mut self, node_id: &str, cx: &mut Context<Self>) {
        // Save current text for previously selected input node.
        if let Some(prev) = self.wf_ui.active_run_input_node.clone() {
            let cur_text = self.wf_input.read(cx).text().to_owned();
            self.wf_ui.run_inputs.insert(prev, cur_text);
        }
        self.wf_ui.active_run_input_node = Some(node_id.to_owned());
        let next_text = self
            .wf_ui
            .run_inputs
            .get(node_id)
            .cloned()
            .or_else(|| {
                let wid = self.store.active_workflow_id.as_deref()?;
                let wf = self.store.workflows.iter().find(|w| w.id == wid)?;
                let node = wf.nodes.iter().find(|n| n.id == node_id)?;
                node.config["value"].as_str().map(ToOwned::to_owned)
            })
            .unwrap_or_default();
        self.wf_input.update(cx, |i, cx| i.set_text(next_text, cx));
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
            let res = backend.call_async("wf:save", &[val]).await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(saved) => {
                    app.wf_dirty = false;
                    if let Ok(updated) = serde_json::from_value::<WorkflowDef>(saved)
                        && let Some(slot) =
                            app.store.workflows.iter_mut().find(|w| w.id == updated.id)
                    {
                        *slot = updated;
                    }
                    app.set_toast_tone("Workflow gespeichert.", ToastTone::Ok, cx);
                }
                Err(err) => {
                    app.set_toast_tone(format!("Workflow-Speichern: {err}"), ToastTone::Bad, cx);
                }
            });
        })
        .detach();
    }

    pub fn restore_workflow_version(&mut self, wf_id: &str, version: u32, cx: &mut Context<Self>) {
        let wid = wf_id.to_owned();
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = backend
                .call_async("wf:restore", &[Value::String(wid.clone()), json!(version)])
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(val) => {
                    if let Ok(updated) = serde_json::from_value::<WorkflowDef>(val)
                        && let Some(slot) = app.store.workflows.iter_mut().find(|w| w.id == wid)
                    {
                        *slot = updated;
                    }
                    app.wf_dirty = false;
                    app.wf_selected_node_id = None;
                    app.set_toast_tone(
                        format!("Version {version} wiederhergestellt."),
                        ToastTone::Ok,
                        cx,
                    );
                }
                Err(err) => {
                    app.set_toast_tone(format!("Wiederherstellen: {err}"), ToastTone::Bad, cx);
                }
            });
        })
        .detach();
    }

    pub fn import_workflow_dialog(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Workflow-Datei (.json) importieren".into()),
        });
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(file) = paths
                .into_iter()
                .next()
                .and_then(|p| p.to_str().map(ToOwned::to_owned))
            else {
                return;
            };
            let res = backend
                .call_async("wf:import", &[Value::String(file)])
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(val) => {
                    if let Ok(wf) = serde_json::from_value::<WorkflowDef>(val) {
                        let id = wf.id.clone();
                        app.store.workflows.insert(0, wf);
                        app.select_workflow(&id, cx);
                    } else {
                        app.refresh_workflows(cx);
                    }
                    app.set_toast_tone("Workflow importiert.", ToastTone::Ok, cx);
                }
                Err(err) => app.set_toast_tone(format!("Import: {err}"), ToastTone::Bad, cx),
            });
        })
        .detach();
    }

    pub fn export_workflow(&mut self, wf_id: &str, cx: &mut Context<Self>) {
        let wid = wf_id.to_owned();
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = backend.call_async("wf:export", &[Value::String(wid)]).await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(val) => {
                    if let Some(path) = val.as_str() {
                        let _ = Backend::reveal_path(path);
                        app.set_toast_tone(
                            format!("Workflow exportiert: {path}"),
                            ToastTone::Ok,
                            cx,
                        );
                    } else {
                        app.set_toast_tone("Workflow exportiert.", ToastTone::Ok, cx);
                    }
                }
                Err(err) => app.set_toast_tone(format!("Export: {err}"), ToastTone::Bad, cx),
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
            let res = backend.call_async("wf:delete", &[Value::String(id)]).await;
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
        let issues = validate_workflow_nodes(&wf.nodes);
        if let Some((_, first)) = issues.first() {
            self.set_toast_tone(format!("Workflow ungültig: {first}"), ToastTone::Warn, cx);
            return;
        }
        let input_text = self.wf_input.read(cx).text().to_owned();
        if let Some(active_in) = self.wf_ui.active_run_input_node.clone() {
            self.wf_ui.run_inputs.insert(active_in, input_text.clone());
        }
        let target_id = wf.id.clone();
        let mut inputs_map = serde_json::Map::new();
        for node in &wf.nodes {
            if node.kind == "input" {
                let val = self
                    .wf_ui
                    .run_inputs
                    .get(&node.id)
                    .cloned()
                    .unwrap_or_else(|| {
                        if !input_text.is_empty() {
                            input_text.clone()
                        } else {
                            node.config["value"].as_str().unwrap_or_default().to_owned()
                        }
                    });
                inputs_map.insert(node.id.clone(), Value::String(val));
            }
        }
        let dirty_snapshot = if self.wf_dirty {
            serde_json::to_value(&wf).ok()
        } else {
            None
        };
        self.wf_events.clear();
        self.wf_ui.node_statuses.clear();
        self.wf_ui.last_artifacts.clear();
        self.wf_events
            .push(format!("Starte Workflow „{}“ …", wf.name));
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            if let Some(val) = dirty_snapshot {
                let _ = backend.call_async("wf:save", &[val]).await;
            }
            let res = backend
                .call_async(
                    "wf:run",
                    &[Value::String(target_id), Value::Object(inputs_map)],
                )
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
        self.wf_running_id = None;
        cx.spawn(async move |_this, _cx| {
            let _ = backend.call_async("wf:cancel", &[Value::String(rid)]).await;
        })
        .detach();
        self.set_toast_tone("Workflow gestoppt.", ToastTone::Warn, cx);
    }

    pub fn refresh_local_models(&mut self, cx: &mut Context<Self>) {
        self.models_busy = true;
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let py = backend.call_async("py:status", &[]).await;
            let list = backend.call_async("models:list", &[]).await;
            let loaded = backend.call_async("models:loaded", &[]).await;
            let dls = backend.call_async("models:downloads", &[]).await;
            let _ = this.update(cx, |app, cx| {
                app.models_busy = false;
                if let Ok(py_val) = py {
                    app.py_status = Some(py_val);
                }
                if let Ok(val) = list
                    && let Some(arr) = val.as_array()
                {
                    app.local_models = arr.clone();
                }
                if let Ok(val) = loaded
                    && let Some(arr) = val.as_array()
                {
                    app.models_ui.loaded_ids = arr
                        .iter()
                        .filter_map(|v| {
                            v["id"]
                                .as_str()
                                .or_else(|| v["modelId"].as_str())
                                .or_else(|| v.as_str())
                                .map(ToOwned::to_owned)
                        })
                        .collect();
                }
                if let Ok(val) = dls
                    && let Some(arr) = val.as_array()
                {
                    for dl in arr {
                        if let Some(id) = dl["id"].as_str() {
                            app.model_downloads.insert(id.to_owned(), dl.clone());
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn setup_python_env(&mut self, cx: &mut Context<Self>) {
        self.models_busy = true;
        self.models_ui.py_logs_open = true;
        self.py_logs.clear();
        let backend = Arc::clone(&self.backend);
        self.set_toast_tone("Python-Laufzeit wird eingerichtet …", ToastTone::Info, cx);
        cx.spawn(async move |this, cx| {
            let res = backend.call_async("py:setup", &[]).await;
            let _ = this.update(cx, |app, cx| {
                app.models_busy = false;
                app.refresh_local_models(cx);
                match res {
                    Ok(val) => {
                        if val["ok"].as_bool() == Some(false) {
                            let msg = val["error"].as_str().unwrap_or("Unbekannter Setup-Fehler");
                            app.set_toast_tone(format!("Setup-Fehler: {msg}"), ToastTone::Bad, cx);
                        } else {
                            app.set_toast_tone("Python-Laufzeit bereit.", ToastTone::Ok, cx);
                        }
                    }
                    Err(err) => {
                        app.set_toast_tone(format!("Setup-Fehler: {err}"), ToastTone::Bad, cx)
                    }
                }
            });
        })
        .detach();
    }

    pub fn set_hf_filter(&mut self, filter: &str, cx: &mut Context<Self>) {
        self.models_ui.hf_filter = filter.to_owned();
        if !self.hf_query_input.read(cx).text().trim().is_empty() || self.hf_searched {
            self.search_hf_models(cx);
        } else {
            cx.notify();
        }
    }

    pub fn search_hf_models(&mut self, cx: &mut Context<Self>) {
        let query = self.hf_query_input.read(cx).text().trim().to_owned();
        let filter = self.models_ui.hf_filter.clone();
        if query.is_empty() && filter == "all" {
            return;
        }
        self.models_busy = true;
        self.hf_searched = true;
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let args = if filter == "all" {
                vec![Value::String(query)]
            } else {
                vec![Value::String(query), Value::String(filter)]
            };
            let res = backend.call_async("models:search", &args).await;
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

    pub fn inspect_hf_repo(&mut self, repo: &str, cx: &mut Context<Self>) {
        let repo_owned = repo.to_owned();
        self.models_ui.inspect_loading = true;
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = backend
                .call_async("models:info", &[Value::String(repo_owned)])
                .await;
            let _ = this.update(cx, |app, cx| {
                app.models_ui.inspect_loading = false;
                match res {
                    Ok(val) => {
                        let files = val["files"].as_array().cloned().unwrap_or_default();
                        app.models_ui.selected_files.clear();
                        let gguf: Vec<String> = files
                            .iter()
                            .filter_map(|f| f["path"].as_str())
                            .filter(|p| p.to_ascii_lowercase().ends_with(".gguf"))
                            .map(ToOwned::to_owned)
                            .collect();
                        if let Some(best) = gguf
                            .iter()
                            .find(|p| p.to_ascii_lowercase().contains("q4_k_m"))
                            .or_else(|| gguf.first())
                        {
                            app.models_ui.selected_files.insert(best.clone());
                        }
                        app.models_ui.inspected_repo = Some(val);
                        cx.notify();
                    }
                    Err(err) => {
                        app.set_toast_tone(format!("Repo-Info: {err}"), ToastTone::Bad, cx);
                    }
                }
            });
        })
        .detach();
    }

    pub fn download_hf_model(&mut self, repo_id: &str, cx: &mut Context<Self>) {
        self.download_hf_files(repo_id, Vec::new(), cx);
    }

    pub fn download_hf_files(&mut self, repo_id: &str, files: Vec<String>, cx: &mut Context<Self>) {
        let repo = repo_id.to_owned();
        let backend = Arc::clone(&self.backend);
        self.set_toast_tone(format!("Download gestartet: {repo}"), ToastTone::Info, cx);
        cx.spawn(async move |this, cx| {
            let payload = if files.is_empty() {
                json!({ "repoId": repo })
            } else {
                json!({ "repoId": repo, "files": files })
            };
            let res = backend.call_async("models:download", &[payload]).await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(_) => {
                    app.models_ui.inspected_repo = None;
                    app.models_ui.selected_files.clear();
                    cx.notify();
                }
                Err(err) => app.set_toast_tone(format!("Download: {err}"), ToastTone::Bad, cx),
            });
        })
        .detach();
    }

    pub fn pause_model_download(&mut self, id: &str, cx: &mut Context<Self>) {
        let mid = id.to_owned();
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let _ = backend
                .call_async("models:pause", &[Value::String(mid)])
                .await;
            let _ = this.update(cx, |app, cx| app.refresh_local_models(cx));
        })
        .detach();
    }

    pub fn cancel_model_download(&mut self, id: &str, cx: &mut Context<Self>) {
        let mid = id.to_owned();
        self.model_downloads.remove(id);
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let _ = backend
                .call_async("models:cancel", &[Value::String(mid)])
                .await;
            let _ = this.update(cx, |app, cx| app.refresh_local_models(cx));
        })
        .detach();
        cx.notify();
    }

    pub fn import_local_model_dialog(&mut self, pick_folder: bool, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: !pick_folder,
            directories: pick_folder,
            multiple: false,
            prompt: Some(
                if pick_folder {
                    "Lokalen Modell-Ordner wählen"
                } else {
                    "Lokale Modell-Datei (.gguf) wählen"
                }
                .into(),
            ),
        });
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(path) = paths
                .into_iter()
                .next()
                .and_then(|p| p.to_str().map(ToOwned::to_owned))
            else {
                return;
            };
            let res = backend
                .call_async("models:import", &[Value::String(path)])
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(_) => {
                    app.refresh_local_models(cx);
                    app.set_toast_tone("Lokales Modell importiert.", ToastTone::Ok, cx);
                }
                Err(err) => app.set_toast_tone(format!("Import: {err}"), ToastTone::Bad, cx),
            });
        })
        .detach();
    }

    pub fn load_local_model(&mut self, id: &str, cx: &mut Context<Self>) {
        let mid = id.to_owned();
        let backend = Arc::clone(&self.backend);
        self.set_toast_tone("Lade Modell in Speicher …", ToastTone::Info, cx);
        cx.spawn(async move |this, cx| {
            let res = backend
                .call_async("models:load", &[Value::String(mid.clone())])
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(_) => {
                    app.models_ui.loaded_ids.insert(mid);
                    app.set_toast_tone("Modell geladen.", ToastTone::Ok, cx);
                }
                Err(err) => app.set_toast_tone(format!("Laden: {err}"), ToastTone::Bad, cx),
            });
        })
        .detach();
    }

    pub fn unload_local_model(&mut self, id: &str, cx: &mut Context<Self>) {
        let mid = id.to_owned();
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = backend
                .call_async("models:unload", &[Value::String(mid.clone())])
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(_) => {
                    app.models_ui.loaded_ids.remove(&mid);
                    app.set_toast_tone("Modell entladen.", ToastTone::Info, cx);
                }
                Err(err) => app.set_toast_tone(format!("Entladen: {err}"), ToastTone::Bad, cx),
            });
        })
        .detach();
    }

    pub fn patch_local_model_config(&mut self, id: &str, patch: Value, cx: &mut Context<Self>) {
        let mid = id.to_owned();
        let mut merged = self
            .local_models
            .iter()
            .find(|m| m["id"].as_str() == Some(id))
            .and_then(|m| m.get("load").cloned())
            .filter(Value::is_object)
            .unwrap_or_else(|| json!({}));
        if let (Some(dst), Some(src)) = (merged.as_object_mut(), patch.as_object()) {
            for (k, v) in src {
                dst.insert(k.clone(), v.clone());
            }
        }
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = backend
                .call_async("models:config", &[Value::String(mid), merged])
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(_) => {
                    app.refresh_local_models(cx);
                    app.set_toast_tone("Modell-Konfiguration gespeichert.", ToastTone::Ok, cx);
                }
                Err(err) => app.set_toast_tone(format!("Konfiguration: {err}"), ToastTone::Bad, cx),
            });
        })
        .detach();
    }

    pub fn run_local_model_test(&mut self, id: &str, is_image: bool, cx: &mut Context<Self>) {
        let prompt = self
            .models_ui
            .test_prompt_input
            .read(cx)
            .text()
            .trim()
            .to_owned();
        if prompt.is_empty() {
            return;
        }
        let run_id = Uuid::new_v4().to_string();
        let mid = id.to_owned();
        self.models_ui.test_running_id = Some(run_id.clone());
        self.models_ui.test_output.clear();
        self.models_ui.test_image_path = None;
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            if is_image {
                let res = backend
                    .call_async(
                        "models:image",
                        &[
                            Value::String(run_id),
                            Value::String(mid),
                            json!({ "prompt": prompt, "steps": 20, "width": 512, "height": 512 }),
                        ],
                    )
                    .await;
                let _ = this.update(cx, |app, cx| {
                    app.models_ui.test_running_id = None;
                    match res {
                        Ok(val) => {
                            if let Some(p) = val["imagePath"]
                                .as_str()
                                .or_else(|| val["path"].as_str())
                                .or_else(|| val.as_str())
                            {
                                app.models_ui.test_image_path = Some(p.to_owned());
                            } else if let Some(err) = val["error"].as_str() {
                                app.models_ui.test_output = format!("Fehler: {err}");
                            }
                            cx.notify();
                        }
                        Err(err) => {
                            app.models_ui.test_output = format!("Fehler: {err}");
                            cx.notify();
                        }
                    }
                });
            } else {
                let res = backend
                    .call_async(
                        "models:chat",
                        &[
                            Value::String(run_id),
                            Value::String(mid),
                            json!([{ "role": "user", "content": prompt }]),
                        ],
                    )
                    .await;
                if let Err(err) = res {
                    let _ = this.update(cx, |app, cx| {
                        app.models_ui.test_running_id = None;
                        app.models_ui.test_output = format!("Fehler: {err}");
                        cx.notify();
                    });
                }
            }
        })
        .detach();
        cx.notify();
    }

    pub fn cancel_local_model_test(&mut self, cx: &mut Context<Self>) {
        let Some(run_id) = self.models_ui.test_running_id.take() else {
            return;
        };
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |_this, _cx| {
            let _ = backend
                .call_async("models:chat-cancel", &[Value::String(run_id)])
                .await;
        })
        .detach();
        cx.notify();
    }

    pub fn delete_local_model(&mut self, id: &str, cx: &mut Context<Self>) {
        let mid = id.to_owned();
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = backend
                .call_async("models:delete", &[Value::String(mid)])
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

    pub fn active_tools_cwd(&self) -> String {
        self.store
            .active_session()
            .map(|s| s.cwd.clone())
            .filter(|p| !p.trim().is_empty())
            .or_else(|| {
                self.store
                    .data
                    .projects
                    .first()
                    .cloned()
                    .filter(|p| !p.trim().is_empty())
            })
            .unwrap_or_else(|| self.store.data.settings.default_cwd.clone())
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
        let cwd = self.active_tools_cwd();
        self.tools_running = true;
        self.tools_last_exit_code = None;
        self.tools_output = format!("Führe {prov} {} aus …", args.join(" "));
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = backend
                .call_async(
                    "cli:exec",
                    &[Value::String(prov), json!(args), Value::String(cwd)],
                )
                .await;
            let _ = this.update(cx, |app, cx| {
                app.tools_running = false;
                match res {
                    Ok(val) => {
                        let ok = val["ok"].as_bool().unwrap_or(true);
                        let code = val["code"].as_i64();
                        app.tools_last_exit_code = Some((ok, code));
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
                        app.tools_last_exit_code = Some((false, None));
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

fn build_threed_detail(id: &str, val: &Value, workfiles_val: &Value) -> ThreeDDetail {
    let mesh = val
        .get("model")
        .or_else(|| val.get("bbmodel"))
        .and_then(|m| Backend::compile_3d_in_process(m).ok())
        .map(Arc::new);

    let renders: Vec<String> = val["renders"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|r| {
                    r.as_str()
                        .or_else(|| r["path"].as_str())
                        .map(ToOwned::to_owned)
                })
                .collect()
        })
        .unwrap_or_default();

    let render_path = renders
        .iter()
        .find(|p| p.ends_with("-iso.png"))
        .or_else(|| renders.first())
        .cloned();

    let files: Vec<ThreeDWorkfile> = workfiles_val
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|w| {
                    Some(ThreeDWorkfile {
                        id: w["id"].as_str().unwrap_or_default().to_owned(),
                        name: w["name"].as_str()?.to_owned(),
                        path: w["path"].as_str()?.to_owned(),
                        kind: w["type"].as_str().unwrap_or("file").to_owned(),
                        format: w["format"].as_str().map(ToOwned::to_owned),
                        size: w["size"].as_u64().unwrap_or(0),
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let dir = files
        .iter()
        .find(|f| f.kind == "bbmodel")
        .or_else(|| files.first())
        .and_then(|f| Path::new(&f.path).parent()?.to_str().map(ToOwned::to_owned))
        .or_else(|| {
            val["exportFile"].as_str().and_then(|p| {
                Path::new(p)
                    .parent()?
                    .parent()?
                    .to_str()
                    .map(ToOwned::to_owned)
            })
        })
        .unwrap_or_default();

    let palette_file = (!dir.is_empty())
        .then(|| Path::new(&dir).join("palette.png"))
        .filter(|p| p.is_file())
        .and_then(|p| p.to_str().map(ToOwned::to_owned));

    let textures: Vec<ThreeDTexture> = val["model"]["textures"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .enumerate()
                .map(|(i, t)| {
                    let name = t["name"].as_str().unwrap_or("Textur").to_owned();
                    let width = t["width"]
                        .as_u64()
                        .or_else(|| t["uv_width"].as_u64())
                        .map(|v| v as u32);
                    let height = t["height"]
                        .as_u64()
                        .or_else(|| t["uv_height"].as_u64())
                        .map(|v| v as u32);
                    let preview_path = t["source"]
                        .as_str()
                        .and_then(|src| materialize_data_url_png(id, i, src))
                        .or_else(|| if i == 0 { palette_file.clone() } else { None });
                    ThreeDTexture {
                        name,
                        width,
                        height,
                        preview_path,
                    }
                })
                .collect()
        })
        .unwrap_or_default();

    let animations: Vec<ThreeDAnimation> = val["animationPreviews"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|a| {
                    let name = a["name"].as_str()?.to_owned();
                    let length = a["length"].as_f64().unwrap_or(0.0);
                    let loop_mode = a["loop"].as_str().unwrap_or("loop").to_owned();
                    let frames = a["frames"]
                        .as_array()
                        .map(|f| {
                            f.iter()
                                .filter_map(|x| x.as_str().map(ToOwned::to_owned))
                                .collect()
                        })
                        .unwrap_or_default();
                    Some(ThreeDAnimation {
                        name,
                        length,
                        loop_mode,
                        frames,
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let history: Vec<ThreeDHistoryEntry> = val["history"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|h| {
                    if let Some(s) = h.as_str() {
                        return Some(ThreeDHistoryEntry {
                            file: s.to_owned(),
                            at: 0,
                        });
                    }
                    let file = h["file"].as_str()?.to_owned();
                    let at = h["at"].as_u64().unwrap_or(0);
                    Some(ThreeDHistoryEntry { file, at })
                })
                .collect()
        })
        .unwrap_or_default();

    ThreeDDetail {
        id: id.to_owned(),
        name: val["model"]["name"]
            .as_str()
            .or_else(|| val["name"].as_str())
            .unwrap_or("3D-Projekt")
            .to_owned(),
        dir,
        files,
        textures,
        animations,
        renders,
        render_path,
        mesh,
        history,
    }
}

fn materialize_data_url_png(project_id: &str, idx: usize, src: &str) -> Option<String> {
    let b64 = src.split_once(";base64,").map(|(_, b)| b)?;
    let bytes = decode_base64(b64)?;
    let path = std::env::temp_dir().join(format!("quorum-3d-tex-{project_id}-{idx}.png"));
    std::fs::write(&path, bytes).ok()?;
    path.to_str().map(ToOwned::to_owned)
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
