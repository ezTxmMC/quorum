use super::QuorumApp;
use crate::state::{
    catalog::apply_mode_patch,
    models::Block,
    store::{DockPanel, SettingsTab, ToastTone},
};
use gpui::{ClipboardItem, Context, Image, ImageFormat, KeyDownEvent, Window};
use serde_json::Value;
use std::sync::Arc;
use uuid::Uuid;

#[derive(Clone, Debug)]
pub struct SlashSuggestion {
    pub cmd: String,
    pub desc: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AtMentionKind {
    SwarmWorker,
    Subagent,
    File,
}

#[derive(Clone, Debug)]
pub struct AtMentionItem {
    pub value: String,
    pub label: String,
    pub kind: AtMentionKind,
    pub hint: Option<String>,
}

pub fn builtin_slash_commands() -> [(&'static str, &'static str); 15] {
    [
        (
            "/goal",
            "Zielmodus: arbeitet bis das genaue Ziel erreicht ist",
        ),
        ("/agents", "Agenten- & Swarm-Dock umschalten (Ctrl+Shift+A)"),
        ("/swarm", "Swarm- & Agenten-Übersicht öffnen"),
        ("/new", "Neuen Chat starten"),
        ("/fork", "Aktiven Chat in neuem Tab duplizieren"),
        ("/copy", "Letzte KI-Antwort in die Zwischenablage kopieren"),
        ("/export", "Gesamten Chat als Markdown kopieren"),
        ("/zip", "Workspace als Sandbox-ZIP exportieren"),
        ("/plan", "Plan-/Review-Modus aktivieren"),
        ("/effort", "Effort setzen (low | medium | high | max)"),
        ("/model", "Modellauswahl öffnen"),
        ("/diff", "Git-Änderungen im Dock anzeigen"),
        ("/compact", "Chat-Verlauf kompaktieren"),
        (
            "/settings",
            "Einstellungen öffnen (optional: chat | providers | usage)",
        ),
        ("/clear", "Eingabe und Anhänge leeren"),
    ]
}

impl QuorumApp {
    pub fn slash_suggestions(&self, cx: &Context<Self>) -> Vec<SlashSuggestion> {
        let text = self.composer.read(cx).text();
        let trimmed = text.trim_start();
        if !trimmed.starts_with('/') || trimmed.contains('\n') || trimmed.contains(' ') {
            return Vec::new();
        }
        let needle = trimmed.to_lowercase();
        let mut out = Vec::new();
        for (cmd, desc) in builtin_slash_commands() {
            if cmd.starts_with(&needle) {
                out.push(SlashSuggestion {
                    cmd: cmd.to_owned(),
                    desc: desc.to_owned(),
                });
            }
        }
        for custom in &self.workspace_slash_cmds {
            let full = if custom.starts_with('/') {
                custom.clone()
            } else {
                format!("/{custom}")
            };
            if full.to_lowercase().starts_with(&needle) && !out.iter().any(|item| item.cmd == full)
            {
                out.push(SlashSuggestion {
                    cmd: full,
                    desc: "Projekt-Befehl".to_owned(),
                });
            }
        }
        out.truncate(10);
        out
    }

    pub fn on_composer_text_changed(&mut self, text: &str, cx: &mut Context<Self>) {
        let has_text = !text.trim().is_empty();
        let char_count = text.chars().count();
        // Only repaint the root app when the Send button state or visible ~tok badge changes;
        // TextInput repaints itself on every keystroke without re-laying out the whole chat history.
        let prev_tok_bucket = if self.composer_char_count >= 120 {
            self.composer_char_count / 16
        } else {
            0
        };
        let next_tok_bucket = if char_count >= 120 {
            char_count / 16
        } else {
            0
        };
        let mut dirty = self.composer_has_text != has_text || prev_tok_bucket != next_tok_bucket;
        self.composer_has_text = has_text;
        self.composer_char_count = char_count;

        let trimmed = text.trim_start();
        let next_slash =
            trimmed.starts_with('/') && !trimmed.contains(' ') && !trimmed.contains('\n');
        if self.composer_slash_open != next_slash {
            self.composer_slash_open = next_slash;
            self.composer_slash_idx = 0;
            dirty = true;
        } else if next_slash {
            dirty = true;
        }

        if let Some(at_query) = active_at_mention_query(text) {
            let changed_query = !self.composer_at_open || self.composer_at_query != at_query;
            self.composer_at_open = true;
            self.composer_at_query = at_query.clone();
            if changed_query {
                self.composer_at_idx = 0;
                self.query_at_mention_files(at_query, cx);
                dirty = true;
            }
        } else if self.composer_at_open {
            self.composer_at_open = false;
            self.composer_at_query.clear();
            self.composer_at_files.clear();
            dirty = true;
        }

        if dirty {
            cx.notify();
        }
    }

    fn query_at_mention_files(&mut self, query: String, cx: &mut Context<Self>) {
        let Some(cwd) = self.store.active_session().map(|s| s.cwd.clone()) else {
            return;
        };
        if cwd.is_empty() {
            return;
        }
        let backend = Arc::clone(&self.backend);
        let expected_query = query.clone();
        cx.spawn(async move |this, cx| {
            let Ok(val) = backend
                .call_async("fs:files", &[Value::String(cwd), Value::String(query)])
                .await
            else {
                return;
            };
            let files: Vec<String> = val
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| {
                            v.as_str()
                                .or_else(|| v["path"].as_str())
                                .map(ToOwned::to_owned)
                        })
                        .take(10)
                        .collect()
                })
                .unwrap_or_default();
            let _ = this.update(cx, |app, cx| {
                if app.composer_at_open && app.composer_at_query == expected_query {
                    app.composer_at_files = files;
                    app.composer_at_idx = 0;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn at_mention_items(&self) -> Vec<AtMentionItem> {
        if !self.composer_at_open {
            return Vec::new();
        }
        let needle = self.composer_at_query.trim().to_ascii_lowercase();
        let mut out: Vec<AtMentionItem> = Vec::new();
        let summary = self.store.active_session_agents();

        if let Some(ref swarm) = summary.swarm {
            for worker in &swarm.workers {
                let Some(ref roster) = worker.roster_name else {
                    continue;
                };
                if !needle.is_empty() && !roster.to_ascii_lowercase().contains(&needle) {
                    continue;
                }
                if out
                    .iter()
                    .any(|item| item.value.eq_ignore_ascii_case(roster))
                {
                    continue;
                }
                let hint = match &worker.model {
                    Some(m) => format!("{} · {m}", worker.status.label_de()),
                    None => worker.status.label_de().to_owned(),
                };
                out.push(AtMentionItem {
                    value: roster.clone(),
                    label: format!("@{roster}"),
                    kind: AtMentionKind::SwarmWorker,
                    hint: Some(hint),
                });
            }
        }

        for agent in &summary.agents {
            let Some(ref handle) = agent.roster_name else {
                continue;
            };
            if handle.contains(' ') {
                continue;
            }
            if !needle.is_empty() && !handle.to_ascii_lowercase().contains(&needle) {
                continue;
            }
            if out
                .iter()
                .any(|item| item.value.eq_ignore_ascii_case(handle))
            {
                continue;
            }
            out.push(AtMentionItem {
                value: handle.clone(),
                label: format!("@{handle}"),
                kind: AtMentionKind::Subagent,
                hint: Some(agent.status.label_de().to_owned()),
            });
        }

        for file in &self.composer_at_files {
            if out.len() >= 12 {
                break;
            }
            out.push(AtMentionItem {
                value: file.clone(),
                label: file.clone(),
                kind: AtMentionKind::File,
                hint: None,
            });
        }
        out
    }

    pub fn intercept_composer_key(
        &mut self,
        event: &KeyDownEvent,
        value: &str,
        cursor: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let mods = event.keystroke.modifiers;
        if mods.control || mods.platform || mods.alt {
            return false;
        }
        let key = event.keystroke.key.to_ascii_lowercase();

        if self.composer_slash_open {
            let suggestions = self.slash_suggestions(cx);
            if !suggestions.is_empty() {
                match key.as_str() {
                    "up" => {
                        self.composer_slash_idx = (self.composer_slash_idx as isize - 1)
                            .rem_euclid(suggestions.len() as isize)
                            as usize;
                        cx.notify();
                        return true;
                    }
                    "down" => {
                        self.composer_slash_idx = (self.composer_slash_idx + 1) % suggestions.len();
                        cx.notify();
                        return true;
                    }
                    "tab" | "enter" if !mods.shift => {
                        if let Some(chosen) = suggestions.get(self.composer_slash_idx) {
                            let cmd = chosen.cmd.clone();
                            self.apply_slash_suggestion_deferred(cmd, window, cx);
                            return true;
                        }
                    }
                    _ => {}
                }
            }
        }

        let at_items = self.at_mention_items();
        if !at_items.is_empty() {
            let count = at_items.len();
            match key.as_str() {
                "up" => {
                    self.composer_at_idx =
                        (self.composer_at_idx as isize - 1).rem_euclid(count as isize) as usize;
                    cx.notify();
                    return true;
                }
                "down" => {
                    self.composer_at_idx = (self.composer_at_idx + 1) % count;
                    cx.notify();
                    return true;
                }
                "tab" | "enter" if !mods.shift => {
                    let safe_idx = self.composer_at_idx.min(count.saturating_sub(1));
                    if let Some(item) = at_items.get(safe_idx) {
                        self.apply_at_suggestion_deferred(item.value.clone(), window, cx);
                        return true;
                    }
                }
                _ => {}
            }
        }

        // Up/Down prompt history when on the first/last line and empty or already browsing history.
        if !mods.shift && !self.prompt_history.is_empty() {
            let on_first_line = !value[..cursor.min(value.len())].contains('\n');
            let on_last_line = !value[cursor.min(value.len())..].contains('\n');
            if key == "up"
                && on_first_line
                && (value.is_empty() || self.prompt_history_idx.is_some())
            {
                let next_idx = match self.prompt_history_idx {
                    None => {
                        self.prompt_history_draft = value.to_owned();
                        self.prompt_history.len() - 1
                    }
                    Some(i) => i.saturating_sub(1),
                };
                self.prompt_history_idx = Some(next_idx);
                if let Some(entry) = self.prompt_history.get(next_idx).cloned() {
                    let composer = self.composer.clone();
                    window.defer(cx, move |_w, cx| {
                        composer.update(cx, |i, cx| i.set_text(entry, cx));
                    });
                    self.composer_has_text = true;
                    cx.notify();
                    return true;
                }
            }
            if key == "down"
                && on_last_line
                && let Some(cur_idx) = self.prompt_history_idx
            {
                let replacement = if cur_idx + 1 < self.prompt_history.len() {
                    self.prompt_history_idx = Some(cur_idx + 1);
                    self.prompt_history[cur_idx + 1].clone()
                } else {
                    self.prompt_history_idx = None;
                    std::mem::take(&mut self.prompt_history_draft)
                };
                self.composer_has_text = !replacement.trim().is_empty();
                let composer = self.composer.clone();
                window.defer(cx, move |_w, cx| {
                    composer.update(cx, |i, cx| i.set_text(replacement, cx));
                });
                cx.notify();
                return true;
            }
        }

        false
    }

    pub fn apply_slash_suggestion(&mut self, cmd: String, cx: &mut Context<Self>) {
        self.composer_slash_open = false;
        self.composer_slash_idx = 0;
        let next = if cmd == "/effort" || cmd == "/goal" {
            format!("{cmd} ")
        } else {
            cmd
        };
        self.composer_has_text = !next.trim().is_empty();
        self.composer_char_count = next.chars().count();
        self.composer.update(cx, |i, cx| i.set_text(next, cx));
        cx.notify();
    }

    fn apply_slash_suggestion_deferred(
        &mut self,
        cmd: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let weak = cx.entity().downgrade();
        window.defer(cx, move |_win, cx| {
            let _ = weak.update(cx, |app, cx| app.apply_slash_suggestion(cmd, cx));
        });
    }

    pub fn apply_at_suggestion(&mut self, file: String, cx: &mut Context<Self>) {
        self.composer_at_open = false;
        self.composer_at_idx = 0;
        self.composer_at_query.clear();
        self.composer_at_files.clear();
        let current = self.composer.read(cx).text().to_owned();
        let replaced = if let Some(pos) = current.rfind('@') {
            format!("{}@{file} ", &current[..pos])
        } else {
            format!("{current}@{file} ")
        };
        self.composer_has_text = !replaced.trim().is_empty();
        self.composer_char_count = replaced.chars().count();
        self.composer.update(cx, |i, cx| i.set_text(replaced, cx));
        cx.notify();
    }

    fn apply_at_suggestion_deferred(
        &mut self,
        file: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let weak = cx.entity().downgrade();
        window.defer(cx, move |_win, cx| {
            let _ = weak.update(cx, |app, cx| app.apply_at_suggestion(file, cx));
        });
    }

    pub fn attach_pasted_image(&mut self, image: &Image, cx: &mut Context<Self>) {
        let ext = match image.format() {
            ImageFormat::Png => "png",
            ImageFormat::Jpeg => "jpg",
            ImageFormat::Webp => "webp",
            ImageFormat::Gif => "gif",
            _ => "png",
        };
        let dir = std::env::temp_dir().join("quorum-clipboard");
        if std::fs::create_dir_all(&dir).is_err() {
            return;
        }
        let path = dir.join(format!("paste-{}.{ext}", Uuid::new_v4()));
        if let Err(err) = std::fs::write(&path, image.bytes()) {
            self.set_toast_tone(
                format!("Zwischenablage-Bild fehlgeschlagen: {err}"),
                ToastTone::Bad,
                cx,
            );
            return;
        }
        if let Some(path_str) = path.to_str() {
            self.attachments.push(path_str.to_owned());
            self.set_toast_tone("Bild aus Zwischenablage angehängt.", ToastTone::Ok, cx);
        }
    }

    pub fn attach_external_paths(&mut self, paths: &[std::path::PathBuf], cx: &mut Context<Self>) {
        let mut added = 0usize;
        for p in paths {
            if p.is_file()
                && let Some(s) = p.to_str()
                && !self.attachments.iter().any(|existing| existing == s)
            {
                self.attachments.push(s.to_owned());
                added += 1;
            }
        }
        if added > 0 {
            let msg = if added == 1 {
                "1 Datei angehängt.".to_owned()
            } else {
                format!("{added} Dateien angehängt.")
            };
            self.set_toast_tone(msg, ToastTone::Ok, cx);
        }
    }

    pub(super) fn try_slash_command(&mut self, raw: &str, cx: &mut Context<Self>) -> Option<bool> {
        if !raw.starts_with('/') {
            return None;
        }
        let mut parts = raw.split_whitespace();
        let cmd = parts.next()?;
        let arg = parts.next().unwrap_or_default();
        let rest_raw = raw[cmd.len()..].trim();
        match cmd {
            "/goal" => {
                let sid = self
                    .store
                    .active_session_id
                    .clone()
                    .unwrap_or_else(|| self.store.create_session(None, None));
                match quorum_core::goal::parse_goal_slash_args(rest_raw) {
                    quorum_core::goal::GoalCommand::Start {
                        objective,
                        max_iterations,
                        verify_cmd,
                    } => {
                        let attached = std::mem::take(&mut self.attachments);
                        self.start_goal_in_session(
                            &sid,
                            objective,
                            max_iterations,
                            verify_cmd,
                            attached,
                            cx,
                        );
                    }
                    quorum_core::goal::GoalCommand::Stop => self.stop_goal_in_session(&sid, cx),
                    quorum_core::goal::GoalCommand::Resume => self.resume_goal_in_session(&sid, cx),
                    quorum_core::goal::GoalCommand::Clear => {
                        self.clear_goal_in_session(&sid, cx);
                        self.set_toast_tone("Zielstatus zurückgesetzt.", ToastTone::Info, cx);
                    }
                    quorum_core::goal::GoalCommand::Status => {
                        let msg = self
                            .store
                            .active_session()
                            .and_then(|s| s.goal.as_ref())
                            .map(|g| {
                                format!(
                                    "Ziel ({}, {}): {}",
                                    g.status.label_de(),
                                    g.format_progress(),
                                    g.objective
                                )
                            })
                            .unwrap_or_else(|| "Kein Ziel in diesem Chat aktiv.".to_owned());
                        self.set_toast_tone(msg, ToastTone::Info, cx);
                    }
                    quorum_core::goal::GoalCommand::Usage => {
                        self.set_toast_tone(
                            "Nutzung: /goal [--max N] [--verify \"befehl\"] <Ziel> | stop | resume | status",
                            ToastTone::Info,
                            cx,
                        );
                    }
                }
                Some(true)
            }
            "/new" => {
                self.new_chat(None, None, cx);
                Some(true)
            }
            "/agents" | "/swarm" => {
                self.toggle_dock(DockPanel::Agents, cx);
                Some(true)
            }
            "/fork" => {
                self.duplicate_active_chat(cx);
                Some(true)
            }
            "/copy" => {
                self.copy_last_assistant_reply(cx);
                Some(true)
            }
            "/export" => {
                self.export_active_chat_markdown(cx);
                Some(true)
            }
            "/zip" => {
                self.export_workspace_zip(cx);
                Some(true)
            }
            "/model" => {
                self.open_model_picker_state(cx);
                Some(true)
            }
            "/settings" => {
                let tab = match arg.to_ascii_lowercase().as_str() {
                    "chat" | "prompt" => SettingsTab::Chat,
                    "providers" | "anbieter" => SettingsTab::Providers,
                    "terminal" => SettingsTab::Terminal,
                    "remote" => SettingsTab::Remote,
                    "usage" | "nutzung" => SettingsTab::Usage,
                    "updates" => SettingsTab::Updates,
                    _ => SettingsTab::General,
                };
                self.open_settings(tab, cx);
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
                    self.set_toast_tone("Plan-Modus aktiviert.", ToastTone::Ok, cx);
                }
                Some(true)
            }
            "/effort" => {
                if arg.is_empty() {
                    self.set_toast_tone(
                        "Nutzung: /effort low | medium | high | max",
                        ToastTone::Info,
                        cx,
                    );
                    return Some(true);
                }
                let next = arg.to_owned();
                self.store.update_active_options(|opts| {
                    opts.effort = Some(next);
                });
                self.set_toast_tone(format!("Effort gesetzt: {arg}"), ToastTone::Ok, cx);
                Some(true)
            }
            "/diff" => {
                self.toggle_dock(DockPanel::Changes, cx);
                Some(true)
            }
            "/compact" => {
                self.compact_active_chat(cx);
                Some(true)
            }
            "/clear" => {
                self.attachments.clear();
                self.composer.update(cx, |i, cx| i.clear(cx));
                self.composer_has_text = false;
                self.composer_char_count = 0;
                self.set_toast_tone("Eingabe geleert.", ToastTone::Info, cx);
                Some(true)
            }
            _ => None,
        }
    }

    pub fn copy_message_text(&mut self, session_id: &str, msg_id: &str, cx: &mut Context<Self>) {
        self.ensure_session_hydrated_sync(session_id);
        let Some(session) = self.store.data.sessions.iter().find(|s| s.id == session_id) else {
            return;
        };
        let Some(msg) = session.messages.iter().find(|m| m.id == msg_id) else {
            return;
        };
        let text = extract_message_plain_text(msg);
        if text.is_empty() {
            return;
        }
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.set_toast_tone("Nachricht kopiert.", ToastTone::Ok, cx);
    }

    pub fn regenerate_message(&mut self, session_id: &str, msg_id: &str, cx: &mut Context<Self>) {
        if self.store.is_session_running(session_id) {
            self.set_toast_tone("Aktiver Lauf läuft noch.", ToastTone::Warn, cx);
            return;
        }
        self.ensure_session_hydrated_sync(session_id);
        let prompt = {
            let Some(session) = self
                .store
                .data
                .sessions
                .iter_mut()
                .find(|s| s.id == session_id)
            else {
                return;
            };
            let Some(pos) = session.messages.iter().position(|m| m.id == msg_id) else {
                return;
            };
            let user_pos = (0..pos)
                .rev()
                .find(|&idx| session.messages[idx].role == "user");
            let Some(u_idx) = user_pos else {
                return;
            };
            let prompt_text = extract_message_plain_text(&session.messages[u_idx]);
            if prompt_text.is_empty() {
                return;
            }
            // Drop from the user message onward so prepare_send re-creates the turn cleanly.
            session.messages.truncate(u_idx);
            session.provider_sessions.clear();
            prompt_text
        };
        self.store.mark_session_dirty(session_id);
        self.send_to_session(session_id, prompt, Vec::new(), cx);
    }

    pub fn edit_user_message(
        &mut self,
        session_id: &str,
        msg_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.ensure_session_hydrated_sync(session_id);
        let prompt = {
            let Some(session) = self.store.data.sessions.iter().find(|s| s.id == session_id) else {
                return;
            };
            let Some(msg) = session.messages.iter().find(|m| m.id == msg_id) else {
                return;
            };
            extract_message_plain_text(msg)
        };
        if prompt.is_empty() {
            return;
        }
        self.composer_has_text = true;
        self.composer_char_count = prompt.chars().count();
        self.composer.update(cx, |i, cx| i.set_text(prompt, cx));
        self.focus_composer(window, cx);
        self.set_toast_tone("Nachricht in Eingabe geladen.", ToastTone::Info, cx);
    }

    pub fn delete_chat_message(&mut self, session_id: &str, msg_id: &str, cx: &mut Context<Self>) {
        self.ensure_session_hydrated_sync(session_id);
        if self.store.delete_message(session_id, msg_id) {
            self.set_toast_tone("Nachricht entfernt.", ToastTone::Info, cx);
        }
    }

    pub fn export_active_chat_markdown(&mut self, cx: &mut Context<Self>) {
        if let Some(active_id) = self.store.active_session_id.clone() {
            self.ensure_session_hydrated_sync(&active_id);
        }
        let Some(session) = self.store.active_session() else {
            return;
        };
        let mut out = format!("# {}\n\n", session.title);
        for msg in &session.messages {
            let role = if msg.role == "user" {
                "## User"
            } else {
                "## Assistant"
            };
            out.push_str(role);
            out.push_str("\n\n");
            let body = extract_message_plain_text(msg);
            out.push_str(&body);
            out.push_str("\n\n");
        }
        cx.write_to_clipboard(ClipboardItem::new_string(out));
        self.set_toast_tone("Chat als Markdown kopiert.", ToastTone::Ok, cx);
    }
}

pub fn extract_message_plain_text(msg: &crate::state::models::Message) -> String {
    let mut parts = Vec::new();
    for block in &msg.blocks {
        match block {
            Block::Text { text } | Block::Inject { text } if !text.trim().is_empty() => {
                parts.push(text.as_str());
            }
            _ => {}
        }
    }
    if parts.is_empty()
        && let Some(err) = &msg.error
    {
        return err.clone();
    }
    parts.join("\n\n")
}

fn active_at_mention_query(text: &str) -> Option<String> {
    let last_token = text.split_whitespace().last()?;
    let query = last_token.strip_prefix('@')?;
    if text.ends_with(char::is_whitespace) || query.contains('\n') {
        return None;
    }
    Some(query.to_owned())
}
