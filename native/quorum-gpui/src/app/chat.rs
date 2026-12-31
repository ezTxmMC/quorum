use super::compaction_fallback::LimitCheckOutcome;
use super::composer::extract_message_plain_text;
use super::{QuorumApp, TermOp};
use crate::state::{
    backend::Backend,
    catalog::{
        all_models_for_provider_with_images, canonical_model, default_options_for_provider,
        image_engines, provider_meta, select_model_options,
    },
    context::{effective_chat_mode, is_usage_limit_error},
    models::{
        ChatSession, FsEntry, ImportEntry, Message, MessageFile, QueuedMessage, SharedSession,
    },
    store::{
        ChatBanner, DockPanel, Route, SendRequestOptions, SettingsTab, ToastTone, encode_base64,
        now_ms,
    },
};
use crate::ui::file_links::{ParsedFileLink, basename_for_path, is_image_path, resolve_file_path};
use crate::ui::picker::{
    ModelPickerCallbacks, ModelPickerFilter, ModelPickerKind, ModelPickerProps, picker_providers,
    render_model_picker_popover, selectable_models,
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
        let already_in_tabs = self.store.open_tabs.iter().any(|t| t == id);
        if already_active && on_chat_route && (!open_tab || already_in_tabs) {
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
        self.terminal_sel_anchor = None;
        self.terminal_sel_head = None;
        self.dock_git_selected_file = None;
        self.sync_active_chat_terminal_size();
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
        if self
            .store
            .data
            .settings
            .show_usage_in_composer
            .unwrap_or(true)
            && let Some(prov) = self.store.active_session().map(|s| s.provider.clone())
        {
            self.refresh_limits_if_stale(&prov, cx);
        }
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

    pub fn reorder_pinned_chat(
        &mut self,
        dragged_id: &str,
        target_id: &str,
        insert_after: bool,
        cx: &mut Context<Self>,
    ) {
        self.pinned_drag_id = None;
        self.pinned_drag_target = None;
        let _ = self
            .store
            .reorder_pinned(dragged_id, target_id, insert_after);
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
            let cmds: Vec<String> = val.as_array().map_or_default(|arr| {
                arr.iter()
                    .filter_map(|v| {
                        v.as_str()
                            .or_else(|| v["name"].as_str())
                            .map(ToOwned::to_owned)
                    })
                    .collect()
            });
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
                app.store.add_project(&dir);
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
                    app.store.move_session(&active_id, &dir);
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
        self.remote_ui.clear_popovers();
    }

    pub fn close_composer_popovers(&mut self, cx: &mut Context<Self>) {
        if !self.model_picker_open
            && !self.chat_mode_popover_open
            && !self.mode_popover_open
            && !self.effort_popover_open
            && !self.usage_popover_open
            && !self.goal_popover_open
            && !self.terminal_shell_menu_open
            && !self.remote_ui.has_any_popover()
        {
            return;
        }
        self.clear_composer_popover_flags();
        cx.notify();
    }

    pub(super) fn open_model_picker_state(&mut self, cx: &mut Context<Self>) {
        if self.store.route == Route::ThreeD {
            self.picker_provider = self
                .threed
                .provider
                .clone()
                .unwrap_or_else(|| self.store.data.settings.default_provider.clone());
        } else if let Some(s) = self.store.active_session() {
            self.picker_provider = s.provider.clone();
        } else {
            self.picker_provider = self.store.data.settings.default_provider.clone();
        }
        self.picker_show_older = self.store.data.settings.show_older_models.unwrap_or(false);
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

    pub fn move_picker_provider(&mut self, delta: isize, cx: &mut Context<Self>) {
        let active_provider = self.active_picker_provider();
        let (kind, active_model) = self.active_picker_kind_and_model();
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
            show_older: self.picker_show_older,
            kind,
            only_provider: None,
            query: &query,
        };
        let providers = picker_providers(&filter);
        if providers.len() <= 1 {
            return;
        }
        let cur = providers
            .iter()
            .position(|&p| p == self.picker_provider)
            .unwrap_or(0);
        let next = (cur as isize + delta).rem_euclid(providers.len() as isize) as usize;
        self.picker_provider = providers[next].to_owned();
        self.picker_selected = 0;
        cx.notify();
    }

    fn active_picker_provider(&self) -> String {
        if self.store.route == Route::ThreeD {
            return self
                .threed
                .provider
                .clone()
                .unwrap_or_else(|| self.store.data.settings.default_provider.clone());
        }
        self.store.active_session().map_or_else(
            || self.store.data.settings.default_provider.clone(),
            |s| s.provider.clone(),
        )
    }

    fn active_picker_kind_and_model(&self) -> (ModelPickerKind, Option<String>) {
        if self.store.route == Route::ThreeD {
            return (ModelPickerKind::Text, self.threed.model.clone());
        }
        if let Some(s) = self.store.active_session()
            && effective_chat_mode(&s.options) == "image"
        {
            return (ModelPickerKind::Image, s.options.image_gen.clone());
        }
        (
            ModelPickerKind::Text,
            self.store
                .active_session()
                .and_then(|s| s.options.model.clone()),
        )
    }

    fn current_picker_models(&self, cx: &Context<Self>) -> Vec<(String, String)> {
        let active_provider = self.active_picker_provider();
        let (kind, active_model) = self.active_picker_kind_and_model();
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
            show_older: self.picker_show_older,
            kind,
            only_provider: None,
            query: &query,
        };
        selectable_models(&filter)
    }

    pub fn pick_model(&mut self, provider: String, model_id: String, cx: &mut Context<Self>) {
        if self.store.route == Route::ThreeD {
            self.threed.provider = Some(provider);
            self.threed.model = Some(model_id);
            self.model_picker_open = false;
            cx.notify();
            return;
        }
        if let Some(active_id) = self.store.active_session_id.clone() {
            self.ensure_session_hydrated_sync(&active_id);
        }
        let is_image_mode = self
            .store
            .active_session()
            .is_some_and(|s| effective_chat_mode(&s.options) == "image");
        let canonical = canonical_model(&provider, &model_id);
        let custom = self
            .store
            .data
            .settings
            .custom_models
            .get(&provider)
            .map(Vec::as_slice);
        let info = all_models_for_provider_with_images(
            &provider,
            &self.store.statuses,
            custom,
            is_image_mode,
        )
        .into_iter()
        .find(|m| m.id == canonical || m.id == model_id);
        let defaults = self.store.data.settings.provider_defaults.clone();
        let active_id = self.store.active_session_id.clone();
        if let Some(session) = self.store.active_session_mut() {
            if is_image_mode || info.as_ref().is_some_and(|m| m.image.unwrap_or(false)) {
                let engine = info
                    .as_ref()
                    .and_then(|m| m.image_engine.clone())
                    .unwrap_or_else(|| model_id.clone());
                session.provider = provider;
                session.options.chat_mode = Some("image".to_owned());
                session.options.image_gen = Some(engine);
                session.options.model = None;
                session.options.effort = None;
                session.options.speed = None;
            } else {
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
            }
            session.updated_at = now_ms();
            self.store.mark_sessions_dirty();
        }
        let picked_provider = self.store.active_session().map(|s| s.provider.clone());
        if let Some(sid) = active_id {
            self.store.remember_choice(&sid);
        }
        self.sync_option_inputs_from_active(cx);
        if let Some(prov) = picked_provider {
            self.refresh_limits_if_stale(&prov, cx);
        }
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
        let active_provider = self.active_picker_provider();
        let (kind, active_model) = self.active_picker_kind_and_model();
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
                show_older: self.picker_show_older,
                kind,
                only_provider: None,
                query: &picker_query,
            },
            search_input: self.picker_search.clone(),
            selected_index: self.picker_selected,
        };

        let entity_clear = cx.entity().downgrade();
        let entity_prov = cx.entity().downgrade();
        let entity_model = cx.entity().downgrade();
        let entity_older = cx.entity().downgrade();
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
            on_toggle_older: Rc::new(move |_win, cx| {
                let _ = entity_older.update(cx, |app, cx| {
                    app.picker_show_older = !app.picker_show_older;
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

        render_model_picker_popover(&props, &callbacks)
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
            self.start_goal_in_session(&sid, &raw, None, None, attached, cx);
            return;
        }
        self.send_to_session(&sid, raw, attached, cx);
    }

    pub fn submit_composer_force_queue(&mut self, cx: &mut Context<Self>) {
        let raw = self.composer.read(cx).text().trim().to_owned();
        if raw.is_empty() && self.attachments.is_empty() {
            return;
        }
        let sid = self
            .store
            .active_session_id
            .clone()
            .unwrap_or_else(|| self.store.create_session(None, None));
        if !self.store.is_session_running(&sid) && !self.store.compacting.contains(&sid) {
            self.submit_composer(cx);
            return;
        }
        self.composer.update(cx, |input, cx| input.clear(cx));
        self.composer_has_text = false;
        self.composer_char_count = 0;
        self.composer_slash_open = false;
        self.composer_at_open = false;
        let attached = std::mem::take(&mut self.attachments);
        self.enqueue_message(&sid, raw, &attached);
        cx.notify();
    }

    pub fn send_queued_now(&mut self, sid: &str, qid: &str, cx: &mut Context<Self>) {
        let popped = self.store.queued.get_mut(sid).and_then(|list| {
            let pos = list.iter().position(|q| q.id == qid)?;
            Some(list.remove(pos))
        });
        if self.store.queued.get(sid).is_some_and(Vec::is_empty) {
            self.store.queued.remove(sid);
        }
        if let Some(item) = popped {
            self.store.remote_rev = self.store.remote_rev.wrapping_add(1);
            let mut paths = item.images;
            for f in item.files {
                if let Some(p) = f.path {
                    paths.push(p);
                }
            }
            self.send_to_session(sid, item.text, paths, cx);
        }
        cx.notify();
    }

    fn enqueue_message(&mut self, sid: &str, text: String, attachments: &[String]) {
        let mut q_images = Vec::new();
        let mut q_files = Vec::new();
        for path in attachments {
            if is_inline_image_path(path) {
                q_images.push(path.clone());
            } else {
                let name = std::path::Path::new(path)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or(path)
                    .to_owned();
                q_files.push(MessageFile {
                    name,
                    path: Some(path.clone()),
                    text: None,
                });
            }
        }
        self.store
            .queued
            .entry(sid.to_owned())
            .or_default()
            .push(QueuedMessage {
                id: Uuid::new_v4().to_string(),
                text,
                images: q_images,
                attachments: Vec::new(),
                files: q_files,
            });
        self.store.remote_rev = self.store.remote_rev.wrapping_add(1);
    }

    pub fn open_lightbox_image(
        &mut self,
        path: String,
        engine: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.lightbox = Some(super::LightboxItem::ImagePath { path, engine });
        cx.notify();
    }

    pub fn open_lightbox_file(
        &mut self,
        name: String,
        path: Option<String>,
        inline_text: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if let Some(content) = inline_text {
            let total_lines = content.lines().count().max(1);
            self.lightbox = Some(super::LightboxItem::TextFile {
                name,
                path,
                content,
                line_start: None,
                line_end: None,
                view_start_line: 1,
                view_line_count: total_lines.min(350),
            });
            cx.notify();
            return;
        }
        let Some(p) = path.clone() else {
            return;
        };
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let content = match backend
                .call_async("fs:read", &[Value::String(p.clone())])
                .await
            {
                Ok(val) => val["text"].as_str().unwrap_or_default().to_owned(),
                Err(err) => format!("Fehler beim Lesen: {err}"),
            };
            let _ = this.update(cx, |app, cx| {
                let total_lines = content.lines().count().max(1);
                app.lightbox = Some(super::LightboxItem::TextFile {
                    name,
                    path: Some(p),
                    content,
                    line_start: None,
                    line_end: None,
                    view_start_line: 1,
                    view_line_count: total_lines.min(350),
                });
                cx.notify();
            });
        })
        .detach();
    }

    pub fn open_external_path(&mut self, path: &str, cx: &mut Context<Self>) {
        if let Err(err) = Backend::open_path(path) {
            self.set_toast_tone(format!("Öffnen fehlgeschlagen: {err}"), ToastTone::Warn, cx);
        }
    }

    pub fn expand_lightbox_file_window(&mut self, upward: bool, cx: &mut Context<Self>) {
        let Some(super::LightboxItem::TextFile {
            content,
            view_start_line,
            view_line_count,
            ..
        }) = self.lightbox.as_mut()
        else {
            return;
        };
        let total_lines = content.lines().count().max(1);
        if upward {
            let prev_start = (*view_start_line).max(1);
            let next_start = prev_start.saturating_sub(150).max(1);
            let added = prev_start.saturating_sub(next_start);
            *view_start_line = next_start;
            *view_line_count = (*view_line_count + added).min(total_lines);
        } else {
            *view_line_count = (*view_line_count + 150).min(total_lines);
        }
        cx.notify();
    }

    pub fn open_file_link(&mut self, link: &ParsedFileLink, cx: &mut Context<Self>) {
        let cwd = self
            .store
            .active_session()
            .map(|s| s.cwd.as_str())
            .filter(|c| !c.trim().is_empty())
            .or_else(|| {
                let d = self.store.data.settings.default_cwd.as_str();
                (!d.trim().is_empty()).then_some(d)
            })
            .map(ToOwned::to_owned);
        let resolved = resolve_file_path(link, cwd.as_deref());
        let line_start = link.line_start;
        let line_end = link.line_end;

        enum FileLinkOutcome {
            Directory(String),
            Image(String),
            External(String),
            Text {
                name: String,
                path: String,
                content: String,
            },
        }

        let load_task = cx.background_executor().spawn(async move {
            let load = || -> Result<FileLinkOutcome, String> {
                let resolved_str = resolved.to_string_lossy().into_owned();
                let meta = std::fs::metadata(&resolved)
                    .map_err(|_| format!("Datei nicht gefunden: {resolved_str}"))?;
                if meta.is_dir() {
                    return Ok(FileLinkOutcome::Directory(resolved_str));
                }
                if is_image_path(&resolved) {
                    return Ok(FileLinkOutcome::Image(resolved_str));
                }

                const MAX_BYTES: u64 = 2 * 1024 * 1024;
                let file =
                    std::fs::File::open(&resolved).map_err(|err| format!("Datei öffnen: {err}"))?;
                let mut buf = Vec::new();
                std::io::Read::read_to_end(&mut std::io::Read::take(file, MAX_BYTES + 1), &mut buf)
                    .map_err(|err| format!("Datei lesen: {err}"))?;

                let probe_len = buf.len().min(4096);
                if buf[..probe_len].contains(&0) {
                    return Ok(FileLinkOutcome::External(resolved_str));
                }

                let truncated = (buf.len() as u64) > MAX_BYTES;
                if truncated {
                    buf.truncate(MAX_BYTES as usize);
                }
                let mut content = String::from_utf8_lossy(&buf).into_owned();
                if truncated {
                    content.push_str("\n\n… (auf 2 MB gekürzt)");
                }
                let name = basename_for_path(&resolved_str);
                Ok(FileLinkOutcome::Text {
                    name,
                    path: resolved_str,
                    content,
                })
            };
            load()
        });

        cx.spawn(async move |this, cx| {
            let outcome = load_task.await;
            let _ = this.update(cx, |app, cx| match outcome {
                Ok(FileLinkOutcome::Directory(dir)) => app.reveal_path(&dir, cx),
                Ok(FileLinkOutcome::Image(img)) => app.open_lightbox_image(img, None, cx),
                Ok(FileLinkOutcome::External(file_path)) => app.open_external_path(&file_path, cx),
                Ok(FileLinkOutcome::Text {
                    name,
                    path,
                    content,
                }) => {
                    let total_lines = content.lines().count().max(1);
                    let (view_start_line, view_line_count) = if total_lines <= 350 {
                        (1, total_lines)
                    } else if let Some(ls) = line_start {
                        let clamped = ls.min(total_lines).max(1);
                        let span = line_end.map_or(0, |le| le.saturating_sub(clamped));
                        (
                            clamped.saturating_sub(24).max(1),
                            (span + 160).clamp(180, 320),
                        )
                    } else {
                        (1, 240)
                    };
                    app.lightbox = Some(super::LightboxItem::TextFile {
                        name,
                        path: Some(path),
                        content,
                        line_start,
                        line_end,
                        view_start_line,
                        view_line_count,
                    });
                    cx.notify();
                }
                Err(err) => app.set_toast_tone(err, ToastTone::Warn, cx),
            });
        })
        .detach();
    }

    pub fn save_image_as(&mut self, path: &str, cx: &mut Context<Self>) {
        let p = path.to_owned();
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = backend
                .call_async("image:saveAs", &[Value::String(p)])
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(val) if val["ok"].as_bool().unwrap_or(false) => {
                    let dest = val["path"].as_str().unwrap_or_default();
                    app.set_toast_tone(format!("Gespeichert: {dest}"), ToastTone::Ok, cx);
                }
                Ok(val) if val["canceled"].as_bool().unwrap_or(false) => {}
                Ok(val) => {
                    let err = val["error"].as_str().unwrap_or("Speichern fehlgeschlagen");
                    app.set_toast_tone(err.to_owned(), ToastTone::Warn, cx);
                }
                Err(err) => app.set_toast_tone(format!("Speichern: {err}"), ToastTone::Bad, cx),
            });
        })
        .detach();
    }

    pub fn reveal_path(&mut self, path: &str, cx: &mut Context<Self>) {
        let p = path.to_owned();
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            if let Err(err) = backend.call_async("fs:reveal", &[Value::String(p)]).await {
                let _ = this.update(cx, |app, cx| {
                    app.set_toast_tone(format!("Ordner öffnen: {err}"), ToastTone::Warn, cx);
                });
            }
        })
        .detach();
    }

    pub fn add_dir_for_active_chat(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Zusätzlichen Ordner hinzufügen".into()),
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
                app.store.update_active_options(|opts| {
                    if !opts.add_dirs.iter().any(|d| d == &dir) {
                        opts.add_dirs.push(dir);
                    }
                });
                cx.notify();
            });
        })
        .detach();
    }

    pub fn remove_add_dir(&mut self, idx: usize, cx: &mut Context<Self>) {
        self.store.update_active_options(|opts| {
            if idx < opts.add_dirs.len() {
                opts.add_dirs.remove(idx);
            }
        });
        cx.notify();
    }

    pub fn pick_option_file_for_active_chat(
        &mut self,
        field: &'static str,
        cx: &mut Context<Self>,
    ) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Datei wählen".into()),
        });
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
            let _ = this.update(cx, |app, cx| {
                app.store.update_active_options(|opts| match field {
                    "mcpConfig" => opts.mcp_config = Some(file.clone()),
                    "jsonSchema" => opts.json_schema = Some(file.clone()),
                    _ => {}
                });
                app.sync_option_inputs_from_active(cx);
                cx.notify();
            });
        })
        .detach();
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
                .is_some_and(|s| {
                    provider_meta(&s.provider).supports_direct
                        && matches!(effective_chat_mode(&s.options), "coding" | "text")
                        && s.options.live_input.unwrap_or(true)
                });
            if supports_direct && !text.is_empty() {
                let backend = Arc::clone(&self.backend);
                let rid = run_id;
                let sid_fallback = sid.to_owned();
                let raw_text_fallback = text.clone();
                let raw_att_fallback = attachments.clone();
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
                    let accepted = matches!(res, Ok(Value::Bool(true)));
                    if !accepted {
                        let _ = this.update(cx, |app, cx| {
                            if app.store.is_session_running(&sid_fallback) {
                                app.enqueue_message(
                                    &sid_fallback,
                                    raw_text_fallback,
                                    &raw_att_fallback,
                                );
                                app.set_toast_tone(
                                    "Direkt-Eingabe nicht aktiv — Nachricht eingereiht.",
                                    ToastTone::Info,
                                    cx,
                                );
                            } else {
                                app.send_to_session(
                                    &sid_fallback,
                                    raw_text_fallback,
                                    raw_att_fallback,
                                    cx,
                                );
                            }
                            cx.notify();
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

            self.enqueue_message(sid, text, &attachments);
            cx.notify();
            return;
        }

        if self.store.compacting.contains(sid) {
            self.enqueue_message(sid, text, &attachments);
            cx.notify();
            return;
        }

        // Verify image mode has a ready engine before sending.
        let image_block_reason = self
            .store
            .data
            .sessions
            .iter()
            .find(|s| s.id == sid)
            .and_then(|s| {
                if effective_chat_mode(&s.options) != "image" {
                    return None;
                }
                let engine = s
                    .options
                    .image_gen
                    .as_deref()
                    .filter(|e| !e.trim().is_empty());
                let engines = image_engines(&self.store.statuses);
                let ready = engine.is_some_and(|e| {
                    self.store.statuses.is_empty() || engines.iter().any(|x| x.id == e)
                });
                if ready {
                    None
                } else {
                    Some("Bitte wähle zuerst ein verfügbares Bildmodell aus.".to_owned())
                }
            });
        if let Some(reason) = image_block_reason {
            self.store.set_banner(
                sid,
                Some(ChatBanner {
                    kind: "warn".to_owned(),
                    text: reason,
                    undo_compact: false,
                }),
            );
            if self.store.active_session_id.as_deref() == Some(sid) {
                self.composer
                    .update(cx, |i, cx| i.set_text(visible_text, cx));
                self.composer_has_text = !self.composer.read(cx).text().trim().is_empty();
                self.attachments = attachments;
            }
            cx.notify();
            return;
        }

        if let LimitCheckOutcome::Blocked = self.check_chat_limit(sid, cx) {
            if self.store.active_session_id.as_deref() == Some(sid) {
                self.composer
                    .update(cx, |i, cx| i.set_text(visible_text, cx));
                self.composer_has_text = !self.composer.read(cx).text().trim().is_empty();
                self.attachments = attachments;
            }
            cx.notify();
            return;
        }

        let mut images = Vec::new();
        let mut files = Vec::new();
        for path in &attachments {
            if is_inline_image_path(path) {
                images.push(path.clone());
            } else {
                let name = std::path::Path::new(path)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or(path)
                    .to_owned();
                let inline_text = std::fs::metadata(path)
                    .ok()
                    .filter(|m| m.is_file() && m.len() <= 200 * 1024)
                    .and_then(|_| std::fs::read_to_string(path).ok())
                    .filter(|s| !s.contains('\0'));
                files.push(MessageFile {
                    name,
                    path: Some(path.clone()),
                    text: inline_text,
                });
            }
        }
        let send_opts = SendRequestOptions {
            visible_text,
            prompt_text: text,
            images,
            attachments: Vec::new(),
            files,
            review: None,
            continue_last: false,
            fork: false,
            lang_en: self.lang == crate::i18n::Lang::En,
        };
        match self.maybe_auto_compact_before_send(sid, send_opts, cx) {
            Ok(()) => {}
            Err(opts) => self.dispatch_prepared_send(sid, *opts, cx),
        }
    }

    pub(super) fn dispatch_prepared_send(
        &mut self,
        sid: &str,
        send_opts: SendRequestOptions,
        cx: &mut Context<Self>,
    ) {
        let Some((run, mut req, compact_snapshot, user_msg_id)) =
            self.store.prepare_send_extended(sid, send_opts)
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
        if self.store.queued.get(sid).is_some_and(Vec::is_empty) {
            self.store.queued.remove(sid);
        }
        if let Some(msg) = next {
            let mut paths = msg.images;
            for f in msg.files {
                if let Some(p) = f.path {
                    paths.push(p);
                }
            }
            self.send_to_session(sid, msg.text, paths, cx);
            return true;
        }
        false
    }

    pub fn start_goal_in_session(
        &mut self,
        sid: &str,
        objective: &str,
        max_iterations: Option<u32>,
        verify_cmd: Option<String>,
        attachments: Vec<String>,
        cx: &mut Context<Self>,
    ) {
        let cleaned_obj = objective.trim();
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
        // Automatic fallback retry when a provider returns a usage/rate limit error.
        let limit_err = self
            .store
            .data
            .sessions
            .iter()
            .find(|s| s.id == sid)
            .and_then(|s| s.messages.iter().rev().find(|m| m.role == "assistant"))
            .and_then(|m| {
                let err = m.error.as_deref()?;
                if is_usage_limit_error(err) && !self.fallback_retried_msg_ids.contains(&m.id) {
                    Some((m.id.clone(), err.to_owned()))
                } else {
                    None
                }
            });
        if let Some((msg_id, err)) = limit_err {
            self.fallback_retried_msg_ids.insert(msg_id);
            if self.switch_to_fallback(sid, &err, true, cx) {
                return;
            }
        }

        // Proactive chat usage limit check after each turn.
        let _ = self.check_chat_limit(sid, cx);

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
                let text = last_asst.map_or_default(extract_message_plain_text);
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
            // Stopping a run clears pending queued messages rather than immediately starting the next one.
            self.store.queued.remove(&sid);
            self.store.remote_rev = self.store.remote_rev.wrapping_add(1);
            cx.notify();
        }
    }

    pub fn compact_active_chat(&mut self, cx: &mut Context<Self>) {
        let Some(sid) = self.store.active_session_id.clone() else {
            return;
        };
        self.compact_chat(&sid, cx);
    }

    pub fn compact_chat(&mut self, sid: &str, cx: &mut Context<Self>) {
        let _ = self.compact_chat_with_focus(sid, None, true, cx);
    }

    pub(super) fn compact_chat_deterministic(&mut self, sid: &str, cx: &mut Context<Self>) {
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

    pub fn open_background_tasks_dock(&mut self, cx: &mut Context<Self>) {
        self.expanded_dock_tools.remove("__dock_tools_closed");
        self.expanded_dock_tools
            .insert("__dock_tools_open".to_owned());
        if self.store.active_dock != Some(DockPanel::Agents) {
            self.toggle_dock(DockPanel::Agents, cx);
        } else {
            cx.notify();
        }
    }

    pub fn refresh_dock(&mut self, panel: DockPanel, cx: &mut Context<Self>) {
        let Some(cwd) = self.store.active_session().map(|s| s.cwd.clone()) else {
            return;
        };
        if cwd.trim().is_empty() {
            return;
        }
        let backend = Arc::clone(&self.backend);
        match panel {
            DockPanel::Files => {
                self.dock_files_error = None;
                self.load_dock_dir(cwd, cx);
            }
            DockPanel::Changes => {
                let selected_file = self.dock_git_selected_file.clone();
                cx.spawn(async move |this, cx| {
                    let res = match backend
                        .call_async("git:status", &[Value::String(cwd.clone())])
                        .await
                    {
                        Ok(st) => {
                            let is_repo = st["isRepo"].as_bool().unwrap_or(true);
                            let diff = if is_repo {
                                let args = if let Some(ref file) = selected_file {
                                    vec![Value::String(cwd), Value::String(file.clone())]
                                } else {
                                    vec![Value::String(cwd)]
                                };
                                backend
                                    .call_async("git:diff", &args)
                                    .await
                                    .unwrap_or(Value::String(String::new()))
                            } else {
                                Value::String(String::new())
                            };
                            Ok::<(Value, Value), String>((st, diff))
                        }
                        Err(err) => Err(err),
                    };
                    let _ = this.update(cx, |app, cx| match res {
                        Ok((st, diff)) => {
                            if st["isRepo"].as_bool() == Some(false) {
                                app.store.git_changes.branch.clear();
                                app.store.git_changes.files.clear();
                                app.store.git_changes.diff.clear();
                                app.store.git_changes.error =
                                    Some("Kein Git-Repository.".to_owned());
                                cx.notify();
                                return;
                            }
                            app.store.git_changes.branch =
                                st["branch"].as_str().unwrap_or_default().to_owned();
                            app.store.git_changes.files =
                                st["files"].as_array().map_or_default(|arr| {
                                    arr.iter()
                                        .map(|f| {
                                            (
                                                f["status"].as_str().unwrap_or("M").to_owned(),
                                                f["path"].as_str().unwrap_or_default().to_owned(),
                                            )
                                        })
                                        .collect()
                                });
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

    pub fn load_dock_dir(&mut self, dir: String, cx: &mut Context<Self>) {
        let req = dir.clone();
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = backend.call_async("fs:list", &[Value::String(req)]).await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(val) => match serde_json::from_value::<Vec<FsEntry>>(val) {
                    Ok(entries) => {
                        app.dock_files_error = None;
                        app.store.insert_files_cache(dir, entries);
                        cx.notify();
                    }
                    Err(err) => {
                        app.dock_files_error = Some(format!("Verzeichnis lesen: {err}"));
                        cx.notify();
                    }
                },
                Err(err) => {
                    app.dock_files_error = Some(err);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn toggle_dock_dir(&mut self, dir: String, cx: &mut Context<Self>) {
        if !self.dock_expanded_dirs.remove(&dir) {
            self.dock_expanded_dirs.insert(dir.clone());
            self.load_dock_dir(dir, cx);
        }
        cx.notify();
    }

    pub fn select_git_diff_file(&mut self, file: Option<String>, cx: &mut Context<Self>) {
        self.dock_git_selected_file = file;
        self.refresh_dock(DockPanel::Changes, cx);
        cx.notify();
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

    pub fn is_entry_imported(&self, entry: &ImportEntry) -> bool {
        self.store.data.sessions.iter().any(|s| {
            s.provider_sessions
                .get(&entry.provider)
                .is_some_and(|sid| sid == &entry.session_id)
        })
    }

    pub fn import_single_entry(&mut self, entry: &ImportEntry, cx: &mut Context<Self>) {
        self.import_entries_batch(vec![entry.clone()], true, cx);
    }

    pub fn import_entries_batch(
        &mut self,
        entries: Vec<ImportEntry>,
        open_first: bool,
        cx: &mut Context<Self>,
    ) {
        if entries.is_empty() || self.import_loading {
            return;
        }
        let fresh: Vec<ImportEntry> = entries
            .into_iter()
            .filter(|e| !self.is_entry_imported(e))
            .collect();
        if fresh.is_empty() {
            if open_first {
                self.set_toast_tone("Sitzung ist bereits importiert.", ToastTone::Info, cx);
            }
            return;
        }
        self.import_loading = true;
        let defaults = self.store.data.settings.provider_defaults.clone();
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let mut imported_sessions: Vec<ChatSession> = Vec::new();
            let mut first_err: Option<String> = None;
            for chunk in fresh.chunks(10) {
                let payloads: Vec<Value> = chunk
                    .iter()
                    .filter_map(|e| serde_json::to_value(e).ok())
                    .collect();
                if payloads.is_empty() {
                    continue;
                }
                match backend
                    .call_async("import:load", &[Value::Array(payloads)])
                    .await
                {
                    Ok(val) => {
                        imported_sessions.extend(build_imported_sessions(&val, chunk, &defaults));
                    }
                    Err(err) => {
                        if first_err.is_none() {
                            first_err = Some(err);
                        }
                    }
                }
            }
            let _ = this.update(cx, |app, cx| {
                app.import_loading = false;
                if imported_sessions.is_empty() {
                    if let Some(err) = first_err {
                        app.set_toast_tone(
                            format!("Import fehlgeschlagen: {err}"),
                            ToastTone::Bad,
                            cx,
                        );
                    } else if open_first {
                        app.set_toast_tone(
                            "Importierte Sitzung enthielt keine Nachrichten.",
                            ToastTone::Warn,
                            cx,
                        );
                    }
                    cx.notify();
                    return;
                }
                let mut added_ids = Vec::new();
                for session in imported_sessions {
                    let dup = session.provider_sessions.iter().any(|(prov, sid)| {
                        app.store.data.sessions.iter().any(|existing| {
                            existing
                                .provider_sessions
                                .get(prov)
                                .is_some_and(|esid| esid == sid)
                        })
                    });
                    if dup {
                        continue;
                    }
                    let id = session.id.clone();
                    if !session.cwd.is_empty() {
                        app.store.add_project(&session.cwd);
                    }
                    app.store
                        .data
                        .sessions
                        .insert(0, SharedSession::new(session));
                    app.store.mark_session_dirty(&id);
                    added_ids.push(id);
                }
                if added_ids.is_empty() {
                    cx.notify();
                    return;
                }
                if open_first {
                    app.store.import_modal_open = false;
                    if let Some(first_id) = added_ids.first().cloned() {
                        app.select_chat(&first_id, true, cx);
                    }
                    let msg = if added_ids.len() == 1 {
                        "Sitzung importiert.".to_owned()
                    } else {
                        format!("{} Sitzungen importiert.", added_ids.len())
                    };
                    app.set_toast_tone(msg, ToastTone::Ok, cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn run_auto_import(&mut self, cx: &mut Context<Self>) {
        if !self.store.data.settings.auto_import
            || self.import_loading
            || self.profile_loading
            || self.store.profile_read_only
            || self.backend.service_error().is_some()
        {
            return;
        }
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let Ok(val) = backend.call_async("import:scan", &[]).await else {
                return;
            };
            let Ok(entries) = serde_json::from_value::<Vec<ImportEntry>>(val) else {
                return;
            };
            let _ = this.update(cx, |app, cx| {
                let dismissed = &app.store.data.dismissed;
                let fresh: Vec<ImportEntry> = entries
                    .into_iter()
                    .filter(|e| {
                        let key = format!("{}:{}", e.provider, e.session_id);
                        !dismissed.iter().any(|d| d == &key) && !app.is_entry_imported(e)
                    })
                    .collect();
                if !fresh.is_empty() {
                    app.import_entries_batch(fresh, false, cx);
                }
            });
        })
        .detach();
    }

    pub fn drain_inbox_async(&mut self, cx: &mut Context<Self>) {
        if self.profile_loading
            || self.store.profile_read_only
            || self.backend.service_error().is_some()
        {
            return;
        }
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let Ok(val) = backend.call_async("inbox:drain", &[]).await else {
                return;
            };
            let Some(entries) = val.as_array() else {
                return;
            };
            if entries.is_empty() {
                return;
            }
            let owned = entries.clone();
            let _ = this.update(cx, |app, cx| {
                let mut changed = false;
                for entry in &owned {
                    if app.store.apply_inbox_entry(entry) {
                        changed = true;
                    }
                }
                if changed {
                    cx.notify();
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

    pub fn open_process_modal(&mut self, cx: &mut Context<Self>) {
        self.process_modal_open = true;
        self.refresh_process_status(cx);
        cx.notify();
    }

    pub fn refresh_process_status(&mut self, cx: &mut Context<Self>) {
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let Ok(val) = backend.call_async("chat:process-status", &[]).await else {
                return;
            };
            let list = val
                .as_array()
                .cloned()
                .or_else(|| val["processes"].as_array().cloned())
                .unwrap_or_default();
            let _ = this.update(cx, |app, cx| {
                app.process_status_list = list;
                cx.notify();
            });
        })
        .detach();
    }

    pub fn stop_all_chat_processes(&mut self, cx: &mut Context<Self>) {
        let active_runs: Vec<String> = self.store.runs.keys().cloned().collect();
        for rid in active_runs {
            let _ = self.store.finish_cancelled_run(&rid);
        }
        self.store.queued.clear();
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = backend.call_async("chat:stop-all", &[]).await;
            let _ = this.update(cx, |app, cx| {
                match res {
                    Ok(_) => {
                        app.set_toast_tone("Alle Chat-Prozesse gestoppt.", ToastTone::Warn, cx);
                    }
                    Err(err) => {
                        app.set_toast_tone(format!("Stopp-Fehler: {err}"), ToastTone::Bad, cx);
                    }
                }
                app.refresh_process_status(cx);
            });
        })
        .detach();
        cx.notify();
    }

    pub fn pick_move_project(&mut self, from: String, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Neuen Projektordner wählen".into()),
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
                app.store.move_project(&from, &dir);
                app.set_toast_tone("Projektordner verschoben.", ToastTone::Ok, cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn pick_move_session(&mut self, session_id: String, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Chat in Projektordner verschieben".into()),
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
                app.ensure_session_hydrated_sync(&session_id);
                if app.store.move_session(&session_id, &dir) {
                    app.set_toast_tone("Chat verschoben.", ToastTone::Ok, cx);
                }
                cx.notify();
            });
        })
        .detach();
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

fn build_imported_sessions(
    raw: &Value,
    fallbacks: &[ImportEntry],
    provider_defaults: &std::collections::HashMap<String, crate::state::models::ProviderOptions>,
) -> Vec<ChatSession> {
    if let Ok(mut direct) = serde_json::from_value::<ChatSession>(raw.clone())
        && !direct.id.is_empty()
    {
        direct.messages_deferred = false;
        direct.deferred_message_count = direct.messages.len();
        return vec![direct];
    }
    let Some(items) = raw.as_array() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (idx, item) in items.iter().enumerate() {
        let Some(messages) = serde_json::from_value::<Vec<Message>>(item["messages"].clone()).ok()
        else {
            continue;
        };
        if messages.is_empty() {
            continue;
        }
        let fallback = fallbacks.get(idx).or_else(|| fallbacks.first());
        let entry: ImportEntry = serde_json::from_value(item["entry"].clone())
            .ok()
            .or_else(|| fallback.cloned())
            .unwrap_or_default();
        let created_at = messages
            .first()
            .map(|m| m.created_at)
            .filter(|&ts| ts > 0)
            .unwrap_or(entry.updated_at);
        let updated_at = entry
            .updated_at
            .max(messages.last().map_or(0, |m| m.created_at));
        let mut provider_sessions = std::collections::HashMap::new();
        if !entry.session_id.is_empty() {
            provider_sessions.insert(entry.provider.clone(), entry.session_id.clone());
        }
        let mut options = provider_defaults
            .get(&entry.provider)
            .cloned()
            .unwrap_or_else(|| default_options_for_provider(&entry.provider));
        options.chat_mode = Some("coding".to_owned());
        if let Some(model) = messages
            .iter()
            .rev()
            .filter(|m| m.role == "assistant")
            .find_map(|m| m.model.as_deref())
            .map(str::trim)
            .filter(|m| !m.is_empty())
        {
            options.model = Some(canonical_model(&entry.provider, model));
        }
        let message_count = messages.len();
        out.push(ChatSession {
            id: Uuid::new_v4().to_string(),
            title: if entry.title.trim().is_empty() {
                "Importierter Chat".to_owned()
            } else {
                entry.title
            },
            cwd: entry.cwd,
            provider: entry.provider,
            options,
            pinned: Some(false),
            goal: None,
            fallbacks: None,
            limit: None,
            mode_settings: std::collections::HashMap::new(),
            model_project_id: None,
            provider_sessions,
            messages,
            created_at,
            updated_at,
            extra: std::collections::HashMap::new(),
            messages_deferred: false,
            deferred_message_count: message_count,
        });
    }
    out
}

#[cfg(test)]
fn build_imported_session(raw: &Value, fallback: &ImportEntry) -> Option<ChatSession> {
    build_imported_sessions(
        raw,
        std::slice::from_ref(fallback),
        &std::collections::HashMap::new(),
    )
    .into_iter()
    .next()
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
        assert!(Uuid::parse_str(&session.id).is_ok());
        assert!(!session.id.contains(':'));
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

    #[test]
    fn builds_antigravity_imported_session_with_model_and_resume_id() {
        let entry = ImportEntry {
            provider: "antigravity".to_owned(),
            session_id: "e92aaf66-6591-4a9b-a836-d396f3653f3e".to_owned(),
            cwd: "/tmp/quorum".to_owned(),
            title: "Antigravity Session".to_owned(),
            updated_at: 1_750_000_000_000,
            file: "/tmp/transcript_full.jsonl".to_owned(),
        };
        let payload = json!([{
            "entry": entry,
            "messages": [
                {
                    "id": "m1",
                    "role": "user",
                    "blocks": [{ "kind": "text", "text": "Fix bug" }],
                    "createdAt": 1_750_000_000_000_u64
                },
                {
                    "id": "m2",
                    "role": "assistant",
                    "provider": "antigravity",
                    "model": "gemini-4-neon",
                    "blocks": [{ "kind": "text", "text": "Erledigt." }],
                    "createdAt": 1_750_000_001_000_u64
                }
            ]
        }]);
        let session = build_imported_session(&payload, &entry);
        assert!(session.is_some());
        let session = session.unwrap_or_default();
        assert_eq!(session.provider, "antigravity");
        assert_eq!(
            session
                .provider_sessions
                .get("antigravity")
                .map(String::as_str),
            Some("e92aaf66-6591-4a9b-a836-d396f3653f3e")
        );
        assert_eq!(session.options.model.as_deref(), Some("gemini-4-neon"));
        assert_eq!(session.messages.len(), 2);
    }
}
