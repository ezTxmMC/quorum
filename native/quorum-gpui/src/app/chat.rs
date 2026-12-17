use super::QuorumApp;
use crate::state::{
    catalog::{all_models_for_provider, apply_mode_patch, canonical_model, select_model_options},
    models::{ChatSession, FsEntry, ImportEntry, QueuedMessage, SharedSession},
    store::{DockPanel, SettingsTab, now_ms},
};
use crate::ui::picker::{
    ModelPickerCallbacks, ModelPickerFilter, ModelPickerProps, first_matching_model,
    render_model_picker_popover,
};
use gpui::{AnyElement, Context, Focusable, PathPromptOptions, Window};
use serde_json::Value;
use std::{
    rc::Rc,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};
use uuid::Uuid;

impl QuorumApp {
    pub fn new_chat(
        &mut self,
        cwd: Option<String>,
        provider: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.clear_composer_popover_flags();
        self.store.create_session(cwd, provider);
        self.sync_option_inputs_from_active(cx);
        cx.notify();
    }

    pub fn select_chat(&mut self, id: &str, open_tab: bool, cx: &mut Context<Self>) {
        self.clear_composer_popover_flags();
        self.store.select_session(id, open_tab);
        self.sync_option_inputs_from_active(cx);
        if let Some(panel) = self.store.active_dock {
            self.refresh_dock(panel, cx);
        }
        cx.notify();
    }

    pub fn delete_chat(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(run_id) = self.store.active_run_id(id) {
            self.stop_run(&run_id, cx);
        }
        self.store.delete_session(id);
        cx.notify();
    }

    pub fn pick_and_create_project_chat(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Projektordner wählen".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(dir) = paths
                .into_iter()
                .next()
                .and_then(|p| p.to_str().map(ToOwned::to_owned))
            else {
                return;
            };
            let _ = this.update(cx, |app, cx| {
                if !app.store.data.recent_projects.contains(&dir) {
                    app.store.data.recent_projects.insert(0, dir.clone());
                }
                app.new_chat(Some(dir), None, cx);
            });
        })
        .detach();
    }

    pub fn pick_cwd_for_active_chat(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Arbeitsordner für diesen Chat wählen".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(dir) = paths
                .into_iter()
                .next()
                .and_then(|p| p.to_str().map(ToOwned::to_owned))
            else {
                return;
            };
            let _ = this.update(cx, |app, cx| {
                if let Some(s) = app.store.active_session_mut() {
                    s.cwd = dir.clone();
                    s.updated_at = now_ms();
                    app.store.mark_sessions_dirty();
                }
                if !app.store.data.recent_projects.contains(&dir) {
                    app.store.data.recent_projects.insert(0, dir);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn pick_default_cwd(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Standard-Projektordner wählen".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(dir) = paths
                .into_iter()
                .next()
                .and_then(|p| p.to_str().map(ToOwned::to_owned))
            else {
                return;
            };
            let _ = this.update(cx, |app, cx| {
                app.store.data.settings.default_cwd = dir.clone();
                app.settings_cwd_input
                    .update(cx, |i, cx| i.set_text(dir, cx));
                app.store.dirty_profile = true;
                cx.notify();
            });
        })
        .detach();
    }

    pub fn pick_attachments(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Dateien oder Bilder anhängen".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let files: Vec<String> = paths
                .into_iter()
                .filter_map(|p| p.to_str().map(ToOwned::to_owned))
                .collect();
            if files.is_empty() {
                return;
            }
            let _ = this.update(cx, |app, cx| {
                app.attachments.extend(files);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn clear_composer_popover_flags(&mut self) {
        self.model_picker_open = false;
        self.chat_mode_popover_open = false;
        self.mode_popover_open = false;
        self.effort_popover_open = false;
        self.usage_popover_open = false;
        self.terminal_shell_menu_open = false;
    }

    pub fn close_composer_popovers(&mut self, cx: &mut Context<Self>) {
        if !self.model_picker_open
            && !self.chat_mode_popover_open
            && !self.mode_popover_open
            && !self.effort_popover_open
            && !self.usage_popover_open
            && !self.terminal_shell_menu_open
        {
            return;
        }
        self.clear_composer_popover_flags();
        cx.notify();
    }

    pub(super) fn open_model_picker_state(&mut self, cx: &mut Context<Self>) {
        if let Some(s) = self.store.active_session() {
            self.picker_provider = s.provider.clone();
        } else {
            self.picker_provider = self.store.data.settings.default_provider.clone();
        }
        self.picker_search.update(cx, |input, cx| input.clear(cx));
        self.clear_composer_popover_flags();
        self.model_picker_open = true;
        cx.notify();
    }

    pub fn open_model_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.model_picker_open {
            self.close_composer_popovers(cx);
            return;
        }
        self.open_model_picker_state(cx);
        let focus = self.picker_search.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
    }

    pub fn pick_model(&mut self, provider: String, model_id: String, cx: &mut Context<Self>) {
        let canonical = canonical_model(&provider, &model_id);
        let custom = self
            .store
            .data
            .settings
            .custom_models
            .get(&provider)
            .map(Vec::as_slice);
        let info = all_models_for_provider(&provider, &self.store.statuses, custom)
            .into_iter()
            .find(|m| m.id == canonical);
        let defaults = self.store.data.settings.provider_defaults.clone();
        if let Some(session) = self.store.active_session_mut() {
            let next_options = select_model_options(
                &session.provider,
                &session.options,
                &provider,
                &model_id,
                info.as_ref(),
                &defaults,
            );
            session.provider = provider;
            session.options = next_options;
            session.updated_at = now_ms();
            self.store.mark_sessions_dirty();
        }
        self.sync_option_inputs_from_active(cx);
        self.model_picker_open = false;
        cx.notify();
    }

    pub fn pick_first_matching_model(&mut self, cx: &mut Context<Self>) {
        let active_provider = self
            .store
            .active_session()
            .map(|s| s.provider.clone())
            .unwrap_or_else(|| self.store.data.settings.default_provider.clone());
        let active_model = self
            .store
            .active_session()
            .and_then(|s| s.options.model.clone());
        let query = self.picker_search.read(cx).text().to_owned();
        let filter = ModelPickerFilter {
            selected_provider: &self.picker_provider,
            active_provider: &active_provider,
            active_model: active_model.as_deref(),
            provider_order: &self.store.data.settings.provider_order,
            disabled_providers: &self.store.data.settings.disabled_providers,
            hidden_models: &self.store.data.settings.hidden_models,
            custom_models: &self.store.data.settings.custom_models,
            statuses: &self.store.statuses,
            show_older: self.store.data.settings.show_older_models.unwrap_or(false),
            show_hidden: self.picker_show_hidden,
            query: &query,
        };
        if let Some((provider, model_id)) = first_matching_model(&filter) {
            self.pick_model(provider, model_id, cx);
        }
    }

    pub fn render_model_picker_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let active_provider = self
            .store
            .active_session()
            .map(|s| s.provider.clone())
            .unwrap_or_else(|| self.store.data.settings.default_provider.clone());
        let active_model = self
            .store
            .active_session()
            .and_then(|s| s.options.model.clone());
        let picker_query = self.picker_search.read(cx).text().to_owned();

        let props = ModelPickerProps {
            theme: &self.theme,
            filter: ModelPickerFilter {
                selected_provider: &self.picker_provider,
                active_provider: &active_provider,
                active_model: active_model.as_deref(),
                provider_order: &self.store.data.settings.provider_order,
                disabled_providers: &self.store.data.settings.disabled_providers,
                hidden_models: &self.store.data.settings.hidden_models,
                custom_models: &self.store.data.settings.custom_models,
                statuses: &self.store.statuses,
                show_older: self.store.data.settings.show_older_models.unwrap_or(false),
                show_hidden: self.picker_show_hidden,
                query: &picker_query,
            },
            search_input: self.picker_search.clone(),
        };

        let entity_clear = cx.entity().downgrade();
        let entity_prov = cx.entity().downgrade();
        let entity_model = cx.entity().downgrade();
        let entity_hide = cx.entity().downgrade();
        let entity_older = cx.entity().downgrade();
        let entity_show_hidden = cx.entity().downgrade();
        let entity_manage = cx.entity().downgrade();

        let callbacks = ModelPickerCallbacks {
            on_clear_search: Rc::new(move |win, cx| {
                let _ = entity_clear.update(cx, |app, cx| {
                    app.picker_search.update(cx, |input, cx| input.clear(cx));
                    let focus = app.picker_search.read(cx).focus_handle(cx);
                    win.focus(&focus, cx);
                    cx.notify();
                });
            }),
            on_pick_provider: Rc::new(move |prov, _win, cx| {
                let _ = entity_prov.update(cx, |app, cx| {
                    app.picker_provider = prov;
                    cx.notify();
                });
            }),
            on_pick_model: Rc::new(move |prov, model_id, _win, cx| {
                let _ = entity_model.update(cx, |app, cx| {
                    app.pick_model(prov, model_id, cx);
                });
            }),
            on_toggle_hide_model: Rc::new(move |prov, model_id, _win, cx| {
                let _ = entity_hide.update(cx, |app, cx| {
                    let list = app
                        .store
                        .data
                        .settings
                        .hidden_models
                        .entry(prov)
                        .or_default();
                    if let Some(pos) = list.iter().position(|m| m == &model_id) {
                        list.remove(pos);
                    } else {
                        list.push(model_id);
                    }
                    app.store.mark_sessions_dirty();
                    cx.notify();
                });
            }),
            on_toggle_older: Rc::new(move |_win, cx| {
                let _ = entity_older.update(cx, |app, cx| {
                    let next = !app.store.data.settings.show_older_models.unwrap_or(false);
                    app.store.data.settings.show_older_models = Some(next);
                    app.store.mark_sessions_dirty();
                    cx.notify();
                });
            }),
            on_toggle_show_hidden: Rc::new(move |_win, cx| {
                let _ = entity_show_hidden.update(cx, |app, cx| {
                    app.picker_show_hidden = !app.picker_show_hidden;
                    cx.notify();
                });
            }),
            on_open_manage: Rc::new(move |_win, cx| {
                let _ = entity_manage.update(cx, |app, cx| {
                    app.model_picker_open = false;
                    app.open_settings(SettingsTab::Providers, cx);
                });
            }),
        };

        render_model_picker_popover(&props, callbacks)
    }

    pub fn submit_composer(&mut self, cx: &mut Context<Self>) {
        let raw = self.composer.read(cx).text().trim().to_owned();
        if raw.is_empty() {
            return;
        }
        self.composer.update(cx, |input, cx| input.clear(cx));
        self.composer_has_text = false;

        if let Some(handled) = self.try_slash_command(&raw, cx)
            && handled
        {
            return;
        }

        let sid = self
            .store
            .active_session_id
            .clone()
            .unwrap_or_else(|| self.store.create_session(None, None));
        let mut full_text = raw;
        if !self.attachments.is_empty() {
            let list = std::mem::take(&mut self.attachments)
                .into_iter()
                .map(|p| format!("[Anhang: {p}]"))
                .collect::<Vec<_>>()
                .join("\n");
            full_text = format!("{list}\n\n{full_text}");
        }
        self.send_to_session(&sid, full_text, cx);
    }

    fn try_slash_command(&mut self, raw: &str, cx: &mut Context<Self>) -> Option<bool> {
        if !raw.starts_with('/') {
            return None;
        }
        let mut parts = raw.split_whitespace();
        let cmd = parts.next()?;
        let arg = parts.next().unwrap_or_default();
        match cmd {
            "/new" => {
                self.new_chat(None, None, cx);
                Some(true)
            }
            "/plan" => {
                if let Some(prov) = self.store.active_session().map(|s| s.provider.clone()) {
                    let target = if prov == "antigravity" {
                        "review"
                    } else {
                        "plan"
                    };
                    self.store.update_active_options(|opts| {
                        apply_mode_patch(&prov, target, opts);
                    });
                    self.set_toast("Plan-Modus aktiviert.", cx);
                }
                Some(true)
            }
            "/effort" if !arg.is_empty() => {
                let next = arg.to_owned();
                self.store.update_active_options(|opts| {
                    opts.effort = Some(next);
                });
                self.set_toast(format!("Effort gesetzt: {arg}"), cx);
                Some(true)
            }
            "/diff" => {
                self.toggle_dock(DockPanel::Changes, cx);
                Some(true)
            }
            _ => None,
        }
    }

    pub fn send_to_session(&mut self, sid: &str, text: String, cx: &mut Context<Self>) {
        if self.store.is_session_running(sid) {
            self.store
                .queued
                .entry(sid.to_owned())
                .or_default()
                .push(QueuedMessage {
                    id: Uuid::new_v4().to_string(),
                    text,
                });
            cx.notify();
            return;
        }

        let Some((_run, mut req, session_handle, user_msg_id)) = self.store.prepare_send(sid, text)
        else {
            return;
        };
        self.last_sent_msg_id = Some(user_msg_id);
        self.chat_scroll.scroll_to_bottom();
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    if let Ok(snap) = serde_json::to_value(&session_handle) {
                        req["chatSnapshot"] = snap;
                    }
                    backend.call("hub:run", &[req])
                })
                .await;
            if let Err(err) = res {
                let _ = this.update(cx, |app, cx| {
                    app.set_toast(format!("Start fehlgeschlagen: {err}"), cx);
                });
            }
        })
        .detach();
        cx.notify();
    }

    pub(super) fn drain_next_queued(&mut self, sid: &str, cx: &mut Context<Self>) {
        let next = self.store.queued.get_mut(sid).and_then(|q| {
            if q.is_empty() {
                None
            } else {
                Some(q.remove(0))
            }
        });
        if let Some(msg) = next {
            self.send_to_session(sid, msg.text, cx);
        }
    }

    pub fn stop_run(&mut self, run_id: &str, cx: &mut Context<Self>) {
        let rid = run_id.to_owned();
        let backend = Arc::clone(&self.backend);
        thread::spawn(move || {
            let _ = backend.call("hub:cancel", &[Value::String(rid)]);
        });
        self.store.runs.remove(run_id);
        cx.notify();
    }

    pub fn compact_chat(&mut self, sid: &str, cx: &mut Context<Self>) {
        let Some(session) = self
            .store
            .data
            .sessions
            .iter()
            .find(|s| s.id == sid)
            .cloned()
        else {
            return;
        };
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let val = serde_json::to_value(&session).map_err(|e| e.to_string())?;
                    backend.call("chat:compact", &[val])
                })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(_) => app.set_toast("Verlauf kompaktiert.", cx),
                Err(err) => app.set_toast(format!("Kompaktierung: {err}"), cx),
            });
        })
        .detach();
    }

    pub fn toggle_dock(&mut self, panel: DockPanel, cx: &mut Context<Self>) {
        self.dock_anim_until = Some(Instant::now() + Duration::from_millis(380));
        if self.store.active_dock == Some(panel) {
            self.dock_last_panel = Some(panel);
            self.store.active_dock = None;
            cx.notify();
            return;
        }
        self.dock_last_panel = Some(panel);
        self.store.active_dock = Some(panel);
        self.refresh_dock(panel, cx);
        cx.notify();
    }

    pub fn refresh_dock(&mut self, panel: DockPanel, cx: &mut Context<Self>) {
        let Some(cwd) = self.store.active_session().map(|s| s.cwd.clone()) else {
            return;
        };
        if cwd.is_empty() {
            return;
        }
        let backend = Arc::clone(&self.backend);
        match panel {
            DockPanel::Files => {
                let target_cwd = cwd.clone();
                cx.spawn(async move |this, cx| {
                    let res = cx
                        .background_executor()
                        .spawn(async move { backend.call("fs:list", &[Value::String(target_cwd)]) })
                        .await;
                    if let Ok(val) = res
                        && let Ok(entries) = serde_json::from_value::<Vec<FsEntry>>(val)
                    {
                        let _ = this.update(cx, |app, cx| {
                            app.store.files_cache.insert(cwd, entries);
                            cx.notify();
                        });
                    }
                })
                .detach();
            }
            DockPanel::Changes => {
                cx.spawn(async move |this, cx| {
                    let res = cx
                        .background_executor()
                        .spawn(async move {
                            let st = backend.call("git:status", &[Value::String(cwd.clone())])?;
                            let diff = backend
                                .call("git:diff", &[Value::String(cwd)])
                                .unwrap_or(Value::String(String::new()));
                            Ok::<(Value, Value), String>((st, diff))
                        })
                        .await;
                    let _ = this.update(cx, |app, cx| match res {
                        Ok((st, diff)) => {
                            app.store.git_changes.branch =
                                st["branch"].as_str().unwrap_or_default().to_owned();
                            app.store.git_changes.files = st["files"]
                                .as_array()
                                .map(|arr| {
                                    arr.iter()
                                        .map(|f| {
                                            (
                                                f["status"].as_str().unwrap_or("M").to_owned(),
                                                f["path"].as_str().unwrap_or_default().to_owned(),
                                            )
                                        })
                                        .collect()
                                })
                                .unwrap_or_default();
                            app.store.git_changes.diff = diff
                                .as_str()
                                .or_else(|| diff["diff"].as_str())
                                .unwrap_or_default()
                                .to_owned();
                            app.store.git_changes.error = None;
                            cx.notify();
                        }
                        Err(err) => {
                            app.store.git_changes.error = Some(err);
                            cx.notify();
                        }
                    });
                })
                .detach();
            }
            DockPanel::Agents => {}
        }
    }

    pub fn open_import_modal(&mut self, cx: &mut Context<Self>) {
        self.store.import_modal_open = true;
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { backend.call("import:list", &[]) })
                .await;
            if let Ok(val) = res
                && let Ok(list) = serde_json::from_value::<Vec<ImportEntry>>(val)
            {
                let _ = this.update(cx, |app, cx| {
                    app.store.import_entries = list;
                    cx.notify();
                });
            }
        })
        .detach();
        cx.notify();
    }

    pub fn import_single_entry(&mut self, entry: &ImportEntry, cx: &mut Context<Self>) {
        let Ok(payload) = serde_json::to_value(entry) else {
            return;
        };
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { backend.call("import:load", &[payload]) })
                .await;
            if let Ok(val) = res
                && let Ok(session) = serde_json::from_value::<ChatSession>(val)
            {
                let _ = this.update(cx, |app, cx| {
                    let id = session.id.clone();
                    app.store.data.sessions.retain(|s| s.id != id);
                    app.store
                        .data
                        .sessions
                        .insert(0, SharedSession::new(session));
                    app.store.select_session(&id, true);
                    app.store.import_modal_open = false;
                    app.store.mark_sessions_dirty();
                    app.set_toast("Sitzung importiert.", cx);
                });
            }
        })
        .detach();
    }
}
