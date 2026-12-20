use super::composer::extract_message_plain_text;
use super::{QuorumApp, TermOp};
use crate::state::{
    catalog::{all_models_for_provider, canonical_model, provider_meta, select_model_options},
    models::{ChatSession, FsEntry, ImportEntry, Message, QueuedMessage, SharedSession},
    store::{DockPanel, SettingsTab, ToastTone, now_ms},
};
use crate::ui::picker::{
    ModelPickerCallbacks, ModelPickerFilter, ModelPickerProps, render_model_picker_popover,
    selectable_models,
};
use gpui::{AnyElement, ClipboardItem, Context, Focusable, PathPromptOptions, Window};
use quorum_core::goal::{
    DEFAULT_VERIFY_TIMEOUT_SECS, GoalState, GoalStatus, GoalStepDecision, GoalVerdict,
    build_initial_goal_prompt, evaluate_goal_turn, parse_goal_verdict, run_verify_command,
    visible_initial_goal_message,
};
use serde_json::{Value, json};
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
        self.stash_active_attachments();
        self.stash_active_draft(cx);
        let id = self.store.create_session_with_tab(cwd, provider, false);
        self.restore_active_attachments();
        self.restore_active_draft(cx);
        self.store.data.settings.last_active_chat_id = Some(id);
        self.chat_follow_bottom = true;
        self.chat_scrolled_up = false;
        self.pending_composer_focus = true;
        self.sync_option_inputs_from_active(cx);
        self.refresh_workspace_slash_commands(cx);
        cx.notify();
    }

    pub fn new_chat_in_tab(
        &mut self,
        cwd: Option<String>,
        provider: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.clear_composer_popover_flags();
        self.stash_active_attachments();
        self.stash_active_draft(cx);
        let id = self.store.create_session_with_tab(cwd, provider, true);
        self.restore_active_attachments();
        self.restore_active_draft(cx);
        self.store.data.settings.last_active_chat_id = Some(id);
        self.chat_follow_bottom = true;
        self.chat_scrolled_up = false;
        self.pending_composer_focus = true;
        self.sync_option_inputs_from_active(cx);
        self.refresh_workspace_slash_commands(cx);
        cx.notify();
    }

    pub fn select_chat(&mut self, id: &str, open_tab: bool, cx: &mut Context<Self>) {
        let already_active = self.store.active_session_id.as_deref() == Some(id);
        let on_chat_route = self.store.route == crate::state::store::Route::Chat;
        if already_active && on_chat_route && !open_tab {
            if self.store.is_session_deferred(id) {
                self.hydrate_session_async(id.to_owned(), cx);
            }
            return;
        }
        let prev_cwd = self.store.active_session().map(|s| s.cwd.clone());
        self.clear_composer_popover_flags();
        self.stash_active_attachments();
        self.stash_active_draft(cx);
        self.store.select_session(id, open_tab);
        self.restore_active_attachments();
        self.restore_active_draft(cx);
        if self.store.data.settings.last_active_chat_id.as_deref() != Some(id) {
            self.store.data.settings.last_active_chat_id = Some(id.to_owned());
            self.store.mark_dirty();
        }
        self.chat_search_match_idx = 0;
        let next_cwd = self.store.active_session().map(|s| s.cwd.clone());
        if prev_cwd != next_cwd {
            self.dock_preview_file = None;
        }
        self.schedule_chat_scroll_bottom();
        self.pending_composer_focus = true;
        if self.store.is_session_deferred(id) {
            self.hydrate_session_async(id.to_owned(), cx);
        }
        self.sync_option_inputs_from_active(cx);
        self.refresh_workspace_slash_commands(cx);
        if let Some(panel) = self.store.active_dock {
            self.refresh_dock(panel, cx);
        }
        cx.notify();
    }

    fn stash_active_draft(&mut self, cx: &mut Context<Self>) {
        let Some(prev_id) = self.store.active_session_id.clone() else {
            return;
        };
        let text = self.composer.read(cx).text().to_owned();
        if text.trim().is_empty() {
            self.drafts_by_chat.remove(&prev_id);
        } else {
            self.drafts_by_chat.insert(prev_id, text);
        }
    }

    fn restore_active_draft(&mut self, cx: &mut Context<Self>) {
        let draft = self
            .store
            .active_session_id
            .as_ref()
            .and_then(|id| self.drafts_by_chat.remove(id))
            .unwrap_or_default();
        self.composer_has_text = !draft.trim().is_empty();
        self.composer_char_count = draft.chars().count();
        self.composer_slash_open = false;
        self.composer_at_open = false;
        self.composer.update(cx, |i, cx| i.set_text(draft, cx));
    }

    pub fn duplicate_active_chat(&mut self, cx: &mut Context<Self>) {
        let Some(sid) = self.store.active_session_id.clone() else {
            return;
        };
        self.duplicate_chat(&sid, cx);
    }

    pub fn duplicate_chat(&mut self, id: &str, cx: &mut Context<Self>) {
        self.ensure_session_hydrated_sync(id);
        let Some(src) = self
            .store
            .data
            .sessions
            .iter()
            .find(|s| s.id == id)
            .map(|s| (**s).clone())
        else {
            return;
        };
        let new_id = Uuid::new_v4().to_string();
        let now = now_ms();
        let next_title = format!(
            "{} (Kopie)",
            if src.title.trim().is_empty() {
                "Chat"
            } else {
                src.title.trim()
            }
        );
        let mut copy = src;
        copy.id = new_id.clone();
        copy.title = next_title;
        copy.pinned = Some(false);
        copy.goal = None;
        copy.provider_sessions.clear();
        copy.created_at = now;
        copy.updated_at = now;
        copy.messages_deferred = false;
        copy.deferred_message_count = copy.messages.len();

        self.store.data.sessions.insert(0, SharedSession::new(copy));
        self.store.mark_session_dirty(&new_id);
        self.select_chat(&new_id, true, cx);
        self.set_toast_tone("Chat dupliziert (neuer Tab).", ToastTone::Ok, cx);
    }

    pub fn reopen_closed_tab(&mut self, cx: &mut Context<Self>) {
        while let Some(candidate) = self.closed_tabs.pop() {
            let exists = self.store.data.sessions.iter().any(|s| s.id == candidate);
            let already_open = self.store.open_tabs.iter().any(|t| t == &candidate);
            if exists && !already_open {
                self.select_chat(&candidate, true, cx);
                self.set_toast_tone("Tab wiederhergestellt.", ToastTone::Info, cx);
                return;
            }
        }
        self.set_toast_tone(
            "Kein geschlossener Tab zum Wiederherstellen.",
            ToastTone::Info,
            cx,
        );
    }

    pub fn copy_last_assistant_reply(&mut self, cx: &mut Context<Self>) {
        if let Some(active_id) = self.store.active_session_id.clone() {
            self.ensure_session_hydrated_sync(&active_id);
        }
        let Some(text) = self.store.active_session().and_then(|session| {
            session
                .messages
                .iter()
                .rev()
                .find(|m| m.role == "assistant")
                .map(extract_message_plain_text)
                .filter(|t| !t.trim().is_empty())
        }) else {
            self.set_toast_tone("Noch keine Antwort zum Kopieren.", ToastTone::Info, cx);
            return;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.set_toast_tone("Letzte Antwort kopiert.", ToastTone::Ok, cx);
    }

    pub fn edit_queued_message(&mut self, sid: &str, qid: &str, cx: &mut Context<Self>) {
        let removed = self.store.queued.get_mut(sid).and_then(|list| {
            let pos = list.iter().position(|q| q.id == qid)?;
            Some(list.remove(pos))
        });
        let Some(item) = removed else {
            return;
        };
        let existing = self.composer.read(cx).text().to_owned();
        let next = if existing.trim().is_empty() {
            item.text
        } else {
            format!("{}\n{}", item.text, existing)
        };
        self.composer_has_text = !next.trim().is_empty();
        self.composer_char_count = next.chars().count();
        self.composer.update(cx, |i, cx| i.set_text(next, cx));
        self.pending_composer_focus = true;
        cx.notify();
    }

    pub fn open_chat_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(active_id) = self.store.active_session_id.clone() {
            self.ensure_session_hydrated_sync(&active_id);
        }
        self.store.route = crate::state::store::Route::Chat;
        self.clear_composer_popover_flags();
        self.chat_search_open = true;
        self.chat_search_input.update(cx, |i, cx| i.select_all(cx));
        let focus = self.chat_search_input.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        self.on_chat_search_changed(cx);
    }

    pub fn close_chat_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.chat_search_open {
            return;
        }
        self.chat_search_open = false;
        self.chat_search_match_idx = 0;
        self.focus_composer(window, cx);
        cx.notify();
    }

    pub fn on_chat_search_changed(&mut self, cx: &mut Context<Self>) {
        let matches = self.active_chat_search_matches(cx);
        if matches.is_empty() {
            self.chat_search_match_idx = 0;
        } else {
            self.chat_search_match_idx = matches.len().saturating_sub(1);
            self.ensure_match_visible(matches[self.chat_search_match_idx]);
        }
        cx.notify();
    }

    pub fn step_chat_search(&mut self, delta: isize, cx: &mut Context<Self>) {
        let matches = self.active_chat_search_matches(cx);
        if matches.is_empty() {
            self.chat_search_match_idx = 0;
            cx.notify();
            return;
        }
        let len = matches.len() as isize;
        let next = (self.chat_search_match_idx as isize + delta).rem_euclid(len) as usize;
        self.chat_search_match_idx = next;
        self.ensure_match_visible(matches[next]);
        cx.notify();
    }

    pub fn active_chat_search_matches(&self, cx: &Context<Self>) -> Vec<usize> {
        if !self.chat_search_open {
            return Vec::new();
        }
        let query = self.chat_search_input.read(cx).text().trim().to_owned();
        if query.is_empty() {
            return Vec::new();
        }
        let Some(session) = self.store.active_session() else {
            return Vec::new();
        };
        chat_search_matching_indices(session, &query)
    }

    fn ensure_match_visible(&mut self, msg_idx: usize) {
        let Some((sid, total)) = self
            .store
            .active_session()
            .map(|s| (s.id.clone(), s.messages.len()))
        else {
            return;
        };
        let needed = total.saturating_sub(msg_idx).saturating_add(4);
        let entry = self.chat_visible_limit.entry(sid).or_insert(30);
        if needed > *entry {
            *entry = needed;
        }
    }

    pub fn hydrate_session_async(&mut self, id: String, cx: &mut Context<Self>) {
        if !self.store.is_session_deferred(&id) {
            return;
        }
        if self.hydrating_sessions.contains(&id) {
            return;
        }
        self.hydrating_sessions.insert(id.clone());
        let load_future = self.backend.load_session_async(id.clone());
        cx.spawn(async move |this, cx| {
            let res = load_future.await;
            let _ = this.update(cx, |app, cx| {
                app.hydrating_sessions.remove(&id);
                let is_active = app.store.active_session_id.as_deref() == Some(id.as_str());
                match res {
                    Ok(Some(loaded)) => {
                        if app.store.apply_hydrated_session(loaded) && is_active {
                            app.schedule_chat_scroll_bottom();
                            if let Some(panel) = app.store.active_dock {
                                app.refresh_dock(panel, cx);
                            }
                        }
                    }
                    Ok(None) => {
                        app.store.clear_deferred_flag(&id);
                    }
                    Err(err) => {
                        eprintln!("Quorum GPUI load_session({id}) error: {err}");
                        app.store.clear_deferred_flag(&id);
                        if is_active {
                            app.set_toast_tone(
                                format!("Chat konnte nicht geladen werden: {err}"),
                                ToastTone::Bad,
                                cx,
                            );
                            return;
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Synchronously loads a deferred session before mutating it (single SQLite PK lookup, <2ms).
    pub fn ensure_session_hydrated_sync(&mut self, id: &str) {
        if !self.store.is_session_deferred(id) {
            return;
        }
        match self.backend.load_session(id) {
            Ok(Some(loaded)) => {
                self.store.apply_hydrated_session(loaded);
            }
            Ok(None) => {
                self.store.clear_deferred_flag(id);
            }
            Err(err) => {
                eprintln!("Quorum GPUI sync load_session({id}) error: {err}");
                self.store.clear_deferred_flag(id);
            }
        }
        self.hydrating_sessions.remove(id);
    }

    pub fn toggle_pin_chat(&mut self, id: &str, cx: &mut Context<Self>) {
        self.ensure_session_hydrated_sync(id);
        self.store.toggle_pin(id);
        cx.notify();
    }

    pub fn hydrate_all_deferred_sessions_async(&mut self, cx: &mut Context<Self>) {
        if self.usage_hydrating_sessions || !self.store.has_deferred_sessions() {
            return;
        }
        self.usage_hydrating_sessions = true;
        let load_future = self.backend.load_all_sessions_async();
        cx.spawn(async move |this, cx| {
            let res = load_future.await;
            let _ = this.update(cx, |app, cx| {
                app.usage_hydrating_sessions = false;
                if let Ok(sessions) = res {
                    let mut changed = false;
                    for loaded in sessions {
                        if app.store.apply_hydrated_session(loaded) {
                            changed = true;
                        }
                    }
                    if changed {
                        app.store.usage_report_rev = app.store.usage_report_rev.wrapping_add(1);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn stash_active_attachments(&mut self) {
        if let Some(prev_id) = self.store.active_session_id.clone() {
            let list = std::mem::take(&mut self.attachments);
            if list.is_empty() {
                self.attachments_by_chat.remove(&prev_id);
            } else {
                self.attachments_by_chat.insert(prev_id, list);
            }
        }
    }

    fn restore_active_attachments(&mut self) {
        self.attachments = self
            .store
            .active_session_id
            .as_ref()
            .and_then(|id| self.attachments_by_chat.remove(id))
            .unwrap_or_default();
    }

    pub fn close_chat_tab(&mut self, session_id: &str, cx: &mut Context<Self>) {
        self.stash_active_attachments();
        self.stash_active_draft(cx);
        self.closed_tabs.retain(|t| t != session_id);
        self.closed_tabs.push(session_id.to_owned());
        if self.closed_tabs.len() > 20 {
            self.closed_tabs.remove(0);
        }
        self.store.close_tab(session_id);
        self.restore_active_attachments();
        self.restore_active_draft(cx);
        if let Some(next_id) = self.store.active_session_id.clone()
            && self.store.is_session_deferred(&next_id)
        {
            self.hydrate_session_async(next_id, cx);
        }
        self.schedule_chat_scroll_bottom();
        self.sync_option_inputs_from_active(cx);
        cx.notify();
    }

    pub fn delete_chat(&mut self, id: &str, cx: &mut Context<Self>) {
        // Hydrate before removal so Undo restores the full message history cleanly.
        self.ensure_session_hydrated_sync(id);
        let deleting_active = self.store.active_session_id.as_deref() == Some(id);
        self.drafts_by_chat.remove(id);
        self.closed_tabs.retain(|t| t != id);
        if let Some(run_id) = self.store.active_run_id(id) {
            self.stop_run(&run_id, cx);
        }
        // Kill live PTYs owned by this chat and clean per-chat caches to prevent resource leaks.
        if let Some(term) = self.store.terminal_by_chat.remove(id) {
            for tab in term.tabs {
                let _ = self.term_tx.send(TermOp::Kill { id: tab.id });
            }
        }
        self.chat_visible_limit.remove(id);
        self.attachments_by_chat.remove(id);
        if deleting_active {
            self.attachments.clear();
        }
        let forget_id = id.to_owned();
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |_this, _cx| {
            let _ = backend
                .call_async("chat:forget", &[Value::String(forget_id)])
                .await;
        })
        .detach();
        if let Some(removed) = self.store.delete_session(id) {
            if deleting_active {
                self.restore_active_attachments();
                self.restore_active_draft(cx);
                self.sync_option_inputs_from_active(cx);
                self.schedule_chat_scroll_bottom();
            }
            if let Some(next_id) = self.store.active_session_id.clone()
                && self.store.is_session_deferred(&next_id)
            {
                self.hydrate_session_async(next_id, cx);
            }
            let title = removed.title.clone();
            self.deleted_session_backup = Some(removed);
            self.set_undo_toast(format!("Chat „{title}“ gelöscht."), "Rückgängig", cx);
        } else {
            cx.notify();
        }
    }

    pub fn undo_delete_chat(&mut self, cx: &mut Context<Self>) {
        let Some(backup) = self.deleted_session_backup.take() else {
            return;
        };
        let title = backup.title.clone();
        self.stash_active_attachments();
        self.stash_active_draft(cx);
        self.store.restore_session(backup);
        self.restore_active_attachments();
        self.restore_active_draft(cx);
        self.schedule_chat_scroll_bottom();
        self.sync_option_inputs_from_active(cx);
        self.set_toast_tone(
            format!("Chat „{title}“ wiederhergestellt."),
            ToastTone::Ok,
            cx,
        );
    }

    pub fn start_chat_rename(
        &mut self,
        session_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(title) = self
            .store
            .data
            .sessions
            .iter()
            .find(|s| s.id == session_id)
            .map(|s| s.title.clone())
        else {
            return;
        };
        self.renaming_chat_id = Some(session_id.to_owned());
        self.rename_input.update(cx, |input, cx| {
            input.set_text(title, cx);
            input.select_all(cx);
        });
        let focus = self.rename_input.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        cx.notify();
    }

    pub fn commit_chat_rename(&mut self, title: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sid) = self.renaming_chat_id.take() else {
            return;
        };
        self.ensure_session_hydrated_sync(&sid);
        if self.store.rename_session(&sid, title) {
            self.set_toast_tone("Chat umbenannt.", ToastTone::Ok, cx);
        }
        self.focus_composer(window, cx);
        cx.notify();
    }

    pub fn cancel_chat_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.renaming_chat_id.take().is_none() {
            return;
        }
        self.focus_composer(window, cx);
        cx.notify();
    }

    fn refresh_workspace_slash_commands(&mut self, cx: &mut Context<Self>) {
        let Some(cwd) = self.store.active_session().map(|s| s.cwd.clone()) else {
            return;
        };
        if cwd.is_empty() || self.workspace_slash_cwd.as_deref() == Some(cwd.as_str()) {
            return;
        }
        self.workspace_slash_cwd = Some(cwd.clone());
        let expected_cwd = cwd.clone();
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let Ok(val) = backend.call_async("fs:slash", &[Value::String(cwd)]).await else {
                return;
            };
            let cmds: Vec<String> = val
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| {
                            v.as_str()
                                .or_else(|| v["name"].as_str())
                                .map(ToOwned::to_owned)
                        })
                        .collect()
                })
                .unwrap_or_default();
            let _ = this.update(cx, |app, _cx| {
                if app.workspace_slash_cwd.as_deref() == Some(expected_cwd.as_str()) {
                    app.workspace_slash_cmds = cmds;
                }
            });
        })
        .detach();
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
                if let Some(active_id) = app.store.active_session_id.clone() {
                    app.ensure_session_hydrated_sync(&active_id);
                }
                if let Some(s) = app.store.active_session_mut() {
                    s.cwd = dir.clone();
                    s.updated_at = now_ms();
                    app.store.mark_sessions_dirty();
                }
                if !app.store.data.recent_projects.contains(&dir) {
                    app.store.data.recent_projects.insert(0, dir);
                }
                app.workspace_slash_cwd = None;
                app.refresh_workspace_slash_commands(cx);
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
                app.store.mark_settings_dirty();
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
        self.goal_popover_open = false;
        self.terminal_shell_menu_open = false;
    }

    pub fn close_composer_popovers(&mut self, cx: &mut Context<Self>) {
        if !self.model_picker_open
            && !self.chat_mode_popover_open
            && !self.mode_popover_open
            && !self.effort_popover_open
            && !self.usage_popover_open
            && !self.goal_popover_open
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
        self.picker_selected = 0;
        self.picker_search.update(cx, |input, cx| input.clear(cx));
        self.clear_composer_popover_flags();
        self.model_picker_open = true;
        cx.notify();
    }

    pub fn open_model_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.model_picker_open {
            self.close_composer_popovers(cx);
            self.focus_composer(window, cx);
            return;
        }
        self.open_model_picker_state(cx);
        let focus = self.picker_search.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
    }

    pub fn move_picker_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        let list = self.current_picker_models(cx);
        if list.is_empty() {
            self.picker_selected = 0;
            return;
        }
        self.picker_selected =
            (self.picker_selected as isize + delta).rem_euclid(list.len() as isize) as usize;
        cx.notify();
    }

    fn current_picker_models(&self, cx: &Context<Self>) -> Vec<(String, String)> {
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
        selectable_models(&filter)
    }

    pub fn pick_model(&mut self, provider: String, model_id: String, cx: &mut Context<Self>) {
        if let Some(active_id) = self.store.active_session_id.clone() {
            self.ensure_session_hydrated_sync(&active_id);
        }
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
        self.pending_composer_focus = true;
        cx.notify();
    }

    pub fn pick_selected_model(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let list = self.current_picker_models(cx);
        if let Some((provider, model_id)) = list
            .get(self.picker_selected)
            .or_else(|| list.first())
            .cloned()
        {
            self.pick_model(provider, model_id, cx);
            self.focus_composer(window, cx);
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
            lang: self.lang,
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
            selected_index: self.picker_selected,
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
                    app.picker_selected = 0;
                    cx.notify();
                });
            }),
            on_pick_model: Rc::new(move |prov, model_id, win, cx| {
                let _ = entity_model.update(cx, |app, cx| {
                    app.pick_model(prov, model_id, cx);
                    app.focus_composer(win, cx);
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
                    app.store.mark_settings_dirty();
                    cx.notify();
                });
            }),
            on_toggle_older: Rc::new(move |_win, cx| {
                let _ = entity_older.update(cx, |app, cx| {
                    let next = !app.store.data.settings.show_older_models.unwrap_or(false);
                    app.store.data.settings.show_older_models = Some(next);
                    app.store.mark_settings_dirty();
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
        if raw.is_empty() && self.attachments.is_empty() {
            return;
        }
        self.composer.update(cx, |input, cx| input.clear(cx));
        self.composer_has_text = false;
        self.composer_char_count = 0;
        self.composer_slash_open = false;
        self.composer_at_open = false;
        self.prompt_history_idx = None;
        self.prompt_history_draft.clear();

        if !raw.is_empty() {
            if self.prompt_history.last().map(String::as_str) != Some(raw.as_str()) {
                if self.prompt_history.len() >= 100 {
                    self.prompt_history.remove(0);
                }
                self.prompt_history.push(raw.clone());
            }
            if let Some(handled) = self.try_slash_command(&raw, cx)
                && handled
            {
                return;
            }
        }

        let sid = self
            .store
            .active_session_id
            .clone()
            .unwrap_or_else(|| self.store.create_session(None, None));
        let attached = std::mem::take(&mut self.attachments);
        if self.goal_mode_armed && !raw.is_empty() {
            self.goal_mode_armed = false;
            self.start_goal_in_session(&sid, raw, None, None, attached, cx);
            return;
        }
        self.send_to_session(&sid, raw, attached, cx);
    }

    pub fn send_to_session(
        &mut self,
        sid: &str,
        text: String,
        attachments: Vec<String>,
        cx: &mut Context<Self>,
    ) {
        self.send_to_session_with_display(sid, text.clone(), text, attachments, cx);
    }

    pub fn send_to_session_with_display(
        &mut self,
        sid: &str,
        visible_text: String,
        prompt_text: String,
        attachments: Vec<String>,
        cx: &mut Context<Self>,
    ) {
        self.ensure_session_hydrated_sync(sid);
        let text = prompt_text;
        if let Some(run_id) = self.store.active_run_id(sid) {
            let supports_direct = self
                .store
                .data
                .sessions
                .iter()
                .find(|s| s.id == sid)
                .is_some_and(|s| provider_meta(&s.provider).supports_direct);
            if supports_direct && !text.is_empty() {
                let backend = Arc::clone(&self.backend);
                let rid = run_id;
                let non_image_notes: Vec<String> = attachments
                    .iter()
                    .filter(|p| !is_inline_image_path(p))
                    .map(|p| format!("[Anhang: {p}]"))
                    .collect();
                let inject_text = if non_image_notes.is_empty() {
                    text.clone()
                } else {
                    format!("{}\n\n{text}", non_image_notes.join("\n"))
                };
                let image_paths: Vec<String> = attachments
                    .into_iter()
                    .filter(|p| is_inline_image_path(p))
                    .collect();
                cx.spawn(async move |this, cx| {
                    let att_vals = if image_paths.is_empty() {
                        Vec::new()
                    } else {
                        cx.background_executor()
                            .spawn(async move { encode_inline_image_attachments(&image_paths) })
                            .await
                    };
                    let res = backend
                        .call_async(
                            "hub:inject",
                            &[
                                Value::String(rid),
                                Value::String(inject_text),
                                Value::Array(att_vals),
                            ],
                        )
                        .await;
                    if let Err(err) = res {
                        let _ = this.update(cx, |app, cx| {
                            app.set_toast_tone(
                                format!("Direkt-Nachricht fehlgeschlagen: {err}"),
                                ToastTone::Warn,
                                cx,
                            );
                        });
                    }
                })
                .detach();
                self.set_toast_tone(
                    "Nachricht direkt an laufenden Agenten gesendet.",
                    ToastTone::Info,
                    cx,
                );
                return;
            }

            let queued_text = if attachments.is_empty() {
                text
            } else {
                let notes = attachments
                    .iter()
                    .map(|p| format!("[Anhang: {p}]"))
                    .collect::<Vec<_>>()
                    .join("\n");
                if text.is_empty() {
                    notes
                } else {
                    format!("{notes}\n\n{text}")
                }
            };
            self.store
                .queued
                .entry(sid.to_owned())
                .or_default()
                .push(QueuedMessage {
                    id: Uuid::new_v4().to_string(),
                    text: queued_text,
                });
            cx.notify();
            return;
        }

        let Some((run, mut req, compact_snapshot, user_msg_id)) = self
            .store
            .prepare_send_with_display(sid, visible_text, text, &attachments)
        else {
            return;
        };
        let run_id_for_err = run.run_id;
        req["chatSnapshot"] = compact_snapshot;
        self.last_sent_msg_id = Some(user_msg_id);
        self.schedule_chat_scroll_bottom();
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = backend.call_async("hub:run", &[req]).await;
            if let Err(err) = res {
                let _ = this.update(cx, |app, cx| {
                    app.store.fail_active_run(&run_id_for_err, err.clone());
                    app.set_toast_tone(format!("Start fehlgeschlagen: {err}"), ToastTone::Bad, cx);
                });
            }
        })
        .detach();
        cx.notify();
    }

    pub(super) fn drain_next_queued(&mut self, sid: &str, cx: &mut Context<Self>) -> bool {
        let next = self.store.queued.get_mut(sid).and_then(|q| {
            if q.is_empty() {
                None
            } else {
                Some(q.remove(0))
            }
        });
        if let Some(msg) = next {
            self.send_to_session(sid, msg.text, Vec::new(), cx);
            return true;
        }
        false
    }

    pub fn start_goal_in_session(
        &mut self,
        sid: &str,
        objective: String,
        max_iterations: Option<u32>,
        verify_cmd: Option<String>,
        attachments: Vec<String>,
        cx: &mut Context<Self>,
    ) {
        let cleaned_obj = objective.trim().to_owned();
        if cleaned_obj.is_empty() {
            self.set_toast_tone("Bitte ein klares Ziel angeben.", ToastTone::Warn, cx);
            return;
        }
        let max_iter = max_iterations.unwrap_or(self.goal_max_iterations);
        let input_verify = self.goal_verify_input.read(cx).text().trim().to_owned();
        let effective_verify =
            verify_cmd.or_else(|| (!input_verify.is_empty()).then_some(input_verify));
        let state = GoalState::new(cleaned_obj, effective_verify, max_iter);
        let visible = visible_initial_goal_message(&state);
        let prompt = build_initial_goal_prompt(&state);

        self.ensure_session_hydrated_sync(sid);
        if let Some(sess) = self.store.data.sessions.iter_mut().find(|s| s.id == sid) {
            sess.goal = Some(state);
            sess.updated_at = now_ms();
            self.store.mark_session_dirty(sid);
        }
        self.goal_popover_open = false;
        self.set_toast_tone(
            "Zielmodus gestartet — KI arbeitet bis zum Ziel.",
            ToastTone::Ok,
            cx,
        );
        self.send_to_session_with_display(sid, visible, prompt, attachments, cx);
    }

    pub fn stop_goal_in_session(&mut self, sid: &str, cx: &mut Context<Self>) {
        self.ensure_session_hydrated_sync(sid);
        if let Some(sess) = self.store.data.sessions.iter_mut().find(|s| s.id == sid)
            && let Some(goal) = &mut sess.goal
            && goal.status.is_active()
        {
            goal.status = GoalStatus::Stopped;
            goal.last_note = Some("Vom Nutzer gestoppt.".to_owned());
            goal.updated_at = now_ms();
            self.store.mark_session_dirty(sid);
        }
        if let Some(run_id) = self.store.active_run_id(sid) {
            self.stop_run(&run_id, cx);
            return;
        }
        self.set_toast_tone("Zielmodus gestoppt.", ToastTone::Warn, cx);
    }

    pub fn resume_goal_in_session(&mut self, sid: &str, cx: &mut Context<Self>) {
        self.ensure_session_hydrated_sync(sid);
        let next_step = {
            let Some(sess) = self.store.data.sessions.iter_mut().find(|s| s.id == sid) else {
                return;
            };
            let Some(goal) = &mut sess.goal else {
                self.set_toast_tone("Kein Ziel in diesem Chat vorhanden.", ToastTone::Info, cx);
                return;
            };
            if goal.status == GoalStatus::MaxReached && goal.max_iterations > 0 {
                goal.max_iterations = goal.max_iterations.saturating_add(5);
            }
            goal.status = GoalStatus::Active;
            goal.consecutive_errors = 0;
            goal.iteration = goal.iteration.saturating_add(1);
            goal.last_note = Some(format!("Fortgesetzt ({})", goal.format_progress()));
            goal.updated_at = now_ms();
            let prompt = quorum_core::goal::build_followup_goal_prompt(goal, None, None);
            let visible = quorum_core::goal::visible_followup_goal_message(goal, None, None);
            (visible, prompt)
        };
        self.store.mark_sessions_dirty();
        self.set_toast_tone("Zielmodus fortgesetzt.", ToastTone::Ok, cx);
        self.send_to_session_with_display(sid, next_step.0, next_step.1, Vec::new(), cx);
    }

    pub fn clear_goal_in_session(&mut self, sid: &str, cx: &mut Context<Self>) {
        self.ensure_session_hydrated_sync(sid);
        if let Some(sess) = self.store.data.sessions.iter_mut().find(|s| s.id == sid) {
            sess.goal = None;
            self.store.mark_session_dirty(sid);
            cx.notify();
        }
    }

    pub(super) fn on_chat_run_finished(&mut self, sid: &str, cx: &mut Context<Self>) {
        if self.drain_next_queued(sid, cx) {
            return;
        }
        let Some((goal_snapshot, cwd, assistant_text, run_ok, run_error)) = self
            .store
            .data
            .sessions
            .iter()
            .find(|s| s.id == sid)
            .and_then(|s| {
                let g = s.goal.clone()?;
                if !g.status.is_active() {
                    return None;
                }
                let last_asst = s.messages.iter().rev().find(|m| m.role == "assistant");
                let text = last_asst
                    .map(extract_message_plain_text)
                    .unwrap_or_default();
                let err = last_asst.and_then(|m| m.error.clone());
                let ok = err.is_none();
                Some((g, s.cwd.clone(), text, ok, err))
            })
        else {
            return;
        };

        let needs_verify = run_ok
            && matches!(
                parse_goal_verdict(&assistant_text),
                GoalVerdict::Achieved { .. }
            )
            && goal_snapshot.verify_cmd.is_some();

        if needs_verify && let Some(verify_cmd) = goal_snapshot.verify_cmd.clone() {
            let sid_owned = sid.to_owned();
            let dir = if cwd.trim().is_empty() {
                std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."))
            } else {
                std::path::PathBuf::from(&cwd)
            };
            self.goal_verifying_chat_id = Some(sid_owned.clone());
            self.set_toast_tone(
                format!("Prüfe Ziel-Befehl `{verify_cmd}` …"),
                ToastTone::Info,
                cx,
            );
            let (done_tx, done_rx) = crate::state::queue::event_channel();
            let _ = thread::Builder::new()
                .name("quorum-goal-verify".to_owned())
                .spawn(move || {
                    let output = run_verify_command(&verify_cmd, &dir, DEFAULT_VERIFY_TIMEOUT_SECS);
                    done_tx.send(output);
                });
            cx.spawn(async move |this, cx| {
                let Some(mut results) = done_rx.recv_batch().await else {
                    return;
                };
                let Some(output) = results.pop() else {
                    return;
                };
                let _ = this.update(cx, |app, cx| {
                    if app.goal_verifying_chat_id.as_deref() == Some(sid_owned.as_str()) {
                        app.goal_verifying_chat_id = None;
                    }
                    app.apply_goal_step(
                        &sid_owned,
                        &assistant_text,
                        run_ok,
                        run_error.as_deref(),
                        Some(&output),
                        cx,
                    );
                });
            })
            .detach();
            return;
        }

        self.apply_goal_step(sid, &assistant_text, run_ok, run_error.as_deref(), None, cx);
    }

    fn apply_goal_step(
        &mut self,
        sid: &str,
        assistant_text: &str,
        run_ok: bool,
        run_error: Option<&str>,
        verify_result: Option<&quorum_core::goal::VerifyOutput>,
        cx: &mut Context<Self>,
    ) {
        let decision = {
            let Some(sess) = self.store.data.sessions.iter_mut().find(|s| s.id == sid) else {
                return;
            };
            let Some(goal) = &mut sess.goal else {
                return;
            };
            if !goal.status.is_active() {
                return;
            }
            evaluate_goal_turn(goal, assistant_text, run_ok, run_error, verify_result)
        };
        self.store.mark_sessions_dirty();

        match decision {
            GoalStepDecision::Continue {
                prompt,
                visible_message,
            } => {
                self.send_to_session_with_display(sid, visible_message, prompt, Vec::new(), cx);
            }
            GoalStepDecision::Finished { status, summary } => {
                let tone = match status {
                    GoalStatus::Achieved => ToastTone::Ok,
                    GoalStatus::Failed => ToastTone::Bad,
                    _ => ToastTone::Warn,
                };
                self.set_toast_tone(summary, tone, cx);
            }
        }
    }

    pub fn stop_run(&mut self, run_id: &str, cx: &mut Context<Self>) {
        let rid = run_id.to_owned();
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = backend
                .call_async("hub:cancel", &[Value::String(rid)])
                .await;
            if let Err(err) = res {
                let _ = this.update(cx, |app, cx| {
                    app.set_toast_tone(format!("Abbruch-Fehler: {err}"), ToastTone::Warn, cx);
                });
            }
        })
        .detach();
        let finished_sid = self.store.finish_cancelled_run(run_id);
        let mut stopped_goal = false;
        if let Some(sid) = &finished_sid
            && let Some(sess) = self.store.data.sessions.iter_mut().find(|s| &s.id == sid)
            && let Some(goal) = &mut sess.goal
            && goal.status.is_active()
        {
            goal.status = GoalStatus::Stopped;
            goal.last_note = Some("Vom Nutzer gestoppt.".to_owned());
            goal.updated_at = now_ms();
            self.store.mark_sessions_dirty();
            stopped_goal = true;
        }
        self.set_toast_tone(
            if stopped_goal {
                "Antwort & Zielmodus gestoppt."
            } else {
                "Antwort gestoppt."
            },
            ToastTone::Warn,
            cx,
        );
        if let Some(sid) = finished_sid {
            let _ = self.drain_next_queued(&sid, cx);
        }
    }

    pub fn compact_active_chat(&mut self, cx: &mut Context<Self>) {
        let Some(sid) = self.store.active_session_id.clone() else {
            return;
        };
        self.compact_chat(&sid, cx);
    }

    pub fn compact_chat(&mut self, sid: &str, cx: &mut Context<Self>) {
        self.ensure_session_hydrated_sync(sid);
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
        let target_id = sid.to_owned();
        let lang_code = self.lang.code().to_owned();
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let payload_res = cx
                .background_executor()
                .spawn(async move { serde_json::to_value(&session).map_err(|e| e.to_string()) })
                .await;
            let res = match payload_res {
                Ok(val) => {
                    backend
                        .call_async("chat:compact", &[val, Value::String(lang_code)])
                        .await
                }
                Err(err) => Err(err),
            };
            let _ = this.update(cx, |app, cx| match res {
                Ok(val) => {
                    if let Ok(messages) =
                        serde_json::from_value::<Vec<Message>>(val["messages"].clone())
                        && let Some(sess) = app
                            .store
                            .data
                            .sessions
                            .iter_mut()
                            .find(|s| s.id == target_id)
                    {
                        sess.messages = messages;
                        sess.provider_sessions.clear();
                        sess.updated_at = now_ms();
                        app.store.mark_session_dirty(&target_id);
                        app.set_toast_tone("Verlauf kompaktiert.", ToastTone::Ok, cx);
                    } else if let Some(note) = val["note"].as_str() {
                        app.set_toast_tone(note.to_owned(), ToastTone::Info, cx);
                    } else {
                        app.set_toast_tone("Verlauf bereits kompakt.", ToastTone::Info, cx);
                    }
                }
                Err(err) => app.set_toast_tone(format!("Kompaktierung: {err}"), ToastTone::Bad, cx),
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
                    let res = backend
                        .call_async("fs:list", &[Value::String(target_cwd)])
                        .await;
                    if let Ok(val) = res
                        && let Ok(entries) = serde_json::from_value::<Vec<FsEntry>>(val)
                    {
                        let _ = this.update(cx, |app, cx| {
                            app.store.insert_files_cache(cwd, entries);
                            cx.notify();
                        });
                    }
                })
                .detach();
            }
            DockPanel::Changes => {
                cx.spawn(async move |this, cx| {
                    let res = match backend
                        .call_async("git:status", &[Value::String(cwd.clone())])
                        .await
                    {
                        Ok(st) => {
                            let diff = backend
                                .call_async("git:diff", &[Value::String(cwd)])
                                .await
                                .unwrap_or(Value::String(String::new()));
                            Ok::<(Value, Value), String>((st, diff))
                        }
                        Err(err) => Err(err),
                    };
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

    pub fn preview_dock_file(&mut self, path: String, cx: &mut Context<Self>) {
        let req_path = path.clone();
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = backend
                .call_async("fs:read", &[Value::String(req_path)])
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(val) => {
                    let text = val["text"].as_str().unwrap_or_default();
                    let snippet: String = text.chars().take(12_000).collect();
                    app.dock_preview_file = Some((path, snippet));
                    cx.notify();
                }
                Err(err) => app.set_toast_tone(format!("Datei lesen: {err}"), ToastTone::Warn, cx),
            });
        })
        .detach();
    }

    pub fn open_import_modal(&mut self, cx: &mut Context<Self>) {
        self.store.import_modal_open = true;
        self.import_loading = true;
        self.import_error = None;
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = backend.call_async("import:list", &[]).await;
            let _ = this.update(cx, |app, cx| {
                app.import_loading = false;
                match res {
                    Ok(val) => match serde_json::from_value::<Vec<ImportEntry>>(val) {
                        Ok(list) => app.store.import_entries = list,
                        Err(err) => app.import_error = Some(err.to_string()),
                    },
                    Err(err) => app.import_error = Some(err),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn import_single_entry(&mut self, entry: &ImportEntry, cx: &mut Context<Self>) {
        let Ok(payload) = serde_json::to_value(entry) else {
            return;
        };
        let fallback_entry = entry.clone();
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = backend
                .call_async("import:load", &[Value::Array(vec![payload])])
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(val) => {
                    let Some(session) = build_imported_session(&val, &fallback_entry) else {
                        app.set_toast_tone(
                            "Importierte Sitzung enthielt keine Nachrichten.",
                            ToastTone::Warn,
                            cx,
                        );
                        return;
                    };
                    let id = session.id.clone();
                    app.store.data.sessions.retain(|s| s.id != id);
                    app.store
                        .data
                        .sessions
                        .insert(0, SharedSession::new(session));
                    app.store.import_modal_open = false;
                    app.store.mark_session_dirty(&id);
                    app.select_chat(&id, true, cx);
                    app.set_toast_tone("Sitzung importiert.", ToastTone::Ok, cx);
                }
                Err(err) => {
                    app.set_toast_tone(format!("Import fehlgeschlagen: {err}"), ToastTone::Bad, cx);
                }
            });
        })
        .detach();
    }

    pub fn mention_agent_in_composer(&mut self, handle: &str, cx: &mut Context<Self>) {
        let cleaned = handle.trim().trim_start_matches('@');
        if cleaned.is_empty() {
            return;
        }
        let prefix = format!("@{cleaned} ");
        let current = self.composer.read(cx).text().to_owned();
        let next = if current.trim_start().starts_with(&prefix) {
            current
        } else if current.trim().is_empty() {
            prefix
        } else {
            format!("{prefix}{current}")
        };
        self.composer_has_text = true;
        self.composer_char_count = next.chars().count();
        self.composer
            .update(cx, |input, cx| input.set_text(next, cx));
        self.pending_composer_focus = true;
        cx.notify();
    }

    pub fn stop_specific_agent(&mut self, handle: &str, is_swarm: bool, cx: &mut Context<Self>) {
        let Some(sid) = self.store.active_session_id.clone() else {
            return;
        };
        if is_swarm {
            let cleaned = handle.trim().trim_start_matches('@');
            if cleaned.is_empty() {
                return;
            }
            let instruction = format!(
                "Beende bitte den Swarm-Worker @{cleaned} (swarm action=\"kill\", name=\"{cleaned}\")."
            );
            self.send_to_session(&sid, instruction, Vec::new(), cx);
            self.set_toast_tone(
                format!("Stopp-Anweisung für @{cleaned} gesendet."),
                ToastTone::Info,
                cx,
            );
            return;
        }
        if let Some(run_id) = self.store.active_run_id(&sid) {
            self.stop_run(&run_id, cx);
            return;
        }
        let cleaned = handle.trim();
        if !cleaned.is_empty() {
            let instruction = format!("Stoppe bitte den Subagenten {cleaned}.");
            self.send_to_session(&sid, instruction, Vec::new(), cx);
            self.set_toast_tone("Stopp-Anweisung gesendet.", ToastTone::Info, cx);
        }
    }

    pub fn request_swarm_status(&mut self, cx: &mut Context<Self>) {
        let Some(sid) = self.store.active_session_id.clone() else {
            return;
        };
        self.send_to_session(
            &sid,
            "Prüfe kurz den aktuellen Swarm-Status (swarm action=\"status\").".to_owned(),
            Vec::new(),
            cx,
        );
        self.set_toast_tone("Swarm-Status angefragt.", ToastTone::Info, cx);
    }

    pub fn copy_agent_text(&mut self, text: &str, label: &str, cx: &mut Context<Self>) {
        if text.trim().is_empty() {
            return;
        }
        cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
        self.set_toast_tone(format!("{label} kopiert."), ToastTone::Ok, cx);
    }
}

/// Returns indices of messages in `session` whose text, thinking or tool content matches `query`.
pub fn chat_search_matching_indices(session: &ChatSession, query: &str) -> Vec<usize> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return Vec::new();
    }
    session
        .messages
        .iter()
        .enumerate()
        .filter_map(|(idx, msg)| message_matches_needle(msg, &needle).then_some(idx))
        .collect()
}

fn message_matches_needle(msg: &Message, needle: &str) -> bool {
    if msg
        .error
        .as_deref()
        .is_some_and(|e| e.to_lowercase().contains(needle))
    {
        return true;
    }
    for block in &msg.blocks {
        let hit = match block {
            crate::state::models::Block::Text { text }
            | crate::state::models::Block::Thinking { text }
            | crate::state::models::Block::Inject { text } => text.to_lowercase().contains(needle),
            crate::state::models::Block::Tool { name, output, .. } => {
                name.to_lowercase().contains(needle)
                    || output
                        .as_deref()
                        .is_some_and(|o| o.to_lowercase().contains(needle))
            }
            crate::state::models::Block::Image { path, .. } => path.to_lowercase().contains(needle),
            crate::state::models::Block::Model { project_id } => {
                project_id.to_lowercase().contains(needle)
            }
            crate::state::models::Block::Unknown(_) => false,
        };
        if hit {
            return true;
        }
    }
    false
}

fn is_inline_image_path(path: &str) -> bool {
    let Some(ext) = std::path::Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
    else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "png" | "jpg" | "jpeg" | "gif" | "webp"
    )
}

fn image_mime_for_path(path: &str) -> &'static str {
    let ext = std::path::Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    match ext.as_deref() {
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        _ => "image/png",
    }
}

fn encode_inline_image_attachments(paths: &[String]) -> Vec<Value> {
    let mut out = Vec::new();
    for path in paths {
        let Ok(bytes) = std::fs::read(path) else {
            continue;
        };
        let name = std::path::Path::new(path)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("image.png");
        let data = encode_base64(&bytes);
        out.push(json!({
            "id": Uuid::new_v4().to_string(),
            "name": name,
            "mime": image_mime_for_path(path),
            "data": data,
        }));
    }
    out
}

fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    let (chunks, rem) = input.as_chunks::<3>();
    for chunk in chunks {
        let n = ((chunk[0] as u32) << 16) | ((chunk[1] as u32) << 8) | (chunk[2] as u32);
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(TABLE[((n >> 6) & 63) as usize] as char);
        out.push(TABLE[(n & 63) as usize] as char);
    }
    if rem.len() == 1 {
        let n = (rem[0] as u32) << 16;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push('=');
        out.push('=');
    } else if rem.len() == 2 {
        let n = ((rem[0] as u32) << 16) | ((rem[1] as u32) << 8);
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(TABLE[((n >> 6) & 63) as usize] as char);
        out.push('=');
    }
    out
}

fn build_imported_session(raw: &Value, fallback: &ImportEntry) -> Option<ChatSession> {
    if let Ok(mut direct) = serde_json::from_value::<ChatSession>(raw.clone())
        && !direct.id.is_empty()
    {
        direct.messages_deferred = false;
        direct.deferred_message_count = direct.messages.len();
        return Some(direct);
    }
    let first = raw.as_array()?.first()?;
    let messages: Vec<Message> = serde_json::from_value(first["messages"].clone()).ok()?;
    if messages.is_empty() {
        return None;
    }
    let entry: ImportEntry =
        serde_json::from_value(first["entry"].clone()).unwrap_or_else(|_| fallback.clone());
    let created_at = messages
        .first()
        .map(|m| m.created_at)
        .filter(|&ts| ts > 0)
        .unwrap_or(entry.updated_at);
    let updated_at = entry
        .updated_at
        .max(messages.last().map(|m| m.created_at).unwrap_or(0));
    let mut provider_sessions = std::collections::HashMap::new();
    if !entry.session_id.is_empty() {
        provider_sessions.insert(entry.provider.clone(), entry.session_id.clone());
    }
    let message_count = messages.len();
    Some(ChatSession {
        id: format!("import:{}:{}", entry.provider, entry.session_id),
        title: if entry.title.trim().is_empty() {
            "Importierter Chat".to_owned()
        } else {
            entry.title
        },
        cwd: entry.cwd,
        provider: entry.provider,
        options: crate::state::models::ProviderOptions {
            chat_mode: Some("coding".to_owned()),
            ..Default::default()
        },
        pinned: Some(false),
        goal: None,
        provider_sessions,
        messages,
        created_at,
        updated_at,
        extra: std::collections::HashMap::new(),
        messages_deferred: false,
        deferred_message_count: message_count,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::models::Block;

    #[test]
    fn chat_search_matches_text_thinking_and_tool_outputs_case_insensitively() {
        let session = ChatSession {
            id: "s1".to_owned(),
            messages: vec![
                Message {
                    id: "m0".to_owned(),
                    role: "user".to_owned(),
                    blocks: vec![Block::Text {
                        text: "Check Cargo.toml dependencies".to_owned(),
                    }],
                    ..Default::default()
                },
                Message {
                    id: "m1".to_owned(),
                    role: "assistant".to_owned(),
                    blocks: vec![
                        Block::Thinking {
                            text: "Inspecting Pureline rules".to_owned(),
                        },
                        Block::Tool {
                            id: "t1".to_owned(),
                            name: "bash".to_owned(),
                            input: Value::Null,
                            output: Some("cargo test ok".to_owned()),
                            running: Some(false),
                            is_error: Some(false),
                            parent_id: None,
                            extra: std::collections::HashMap::new(),
                        },
                    ],
                    ..Default::default()
                },
            ],
            ..Default::default()
        };

        assert_eq!(chat_search_matching_indices(&session, "cargo"), vec![0, 1]);
        assert_eq!(chat_search_matching_indices(&session, "PURELINE"), vec![1]);
        assert!(chat_search_matching_indices(&session, "nonexistent").is_empty());
        assert!(chat_search_matching_indices(&session, "   ").is_empty());
    }

    #[test]
    fn builds_chat_session_from_imported_session_array_and_encodes_base64() {
        let entry = ImportEntry {
            provider: "claude".to_owned(),
            session_id: "sess-42".to_owned(),
            cwd: "/tmp/project".to_owned(),
            title: "Imported Title".to_owned(),
            updated_at: 1_700_000_000_000,
            file: "/tmp/sess-42.jsonl".to_owned(),
        };
        let payload = json!([{
            "entry": entry,
            "messages": [
                { "id": "m1", "role": "user", "blocks": [{ "kind": "text", "text": "Hi" }], "createdAt": 1_700_000_000_000_u64 },
                { "id": "m2", "role": "assistant", "provider": "claude", "blocks": [{ "kind": "text", "text": "Hallo!" }], "createdAt": 1_700_000_001_000_u64 }
            ]
        }]);
        let session = build_imported_session(&payload, &entry);
        assert!(session.is_some());
        let session = session.unwrap_or_default();
        assert_eq!(session.id, "import:claude:sess-42");
        assert_eq!(session.provider, "claude");
        assert_eq!(
            session.provider_sessions.get("claude").map(String::as_str),
            Some("sess-42")
        );
        assert_eq!(session.messages.len(), 2);
        assert!(!session.messages_deferred);

        assert_eq!(encode_base64(b"Quorum"), "UXVvcnVt");
        assert_eq!(encode_base64(b"a"), "YQ==");
        assert_eq!(encode_base64(b"ab"), "YWI=");
    }
}
