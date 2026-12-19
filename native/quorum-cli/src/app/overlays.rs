use crate::app::{ActiveView, OverlayState, QuorumTuiApp, ToastTone};
use crate::backend::{
    catalog::{
        apply_mode_patch, efforts_for, models_for_provider, modes_for, ordered_providers,
        provider_meta,
    },
    models::ModelInfo,
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

#[derive(Clone, Debug)]
pub struct PaletteItem {
    pub id: String,
    pub group: &'static str,
    pub label: String,
    pub shortcut: &'static str,
}

impl QuorumTuiApp {
    pub fn open_command_palette(&mut self) {
        self.overlay = Some(OverlayState::CommandPalette {
            query: String::new(),
            selected: 0,
        });
    }

    pub fn open_model_picker(&mut self, section: usize) {
        self.overlay = Some(OverlayState::ModelPicker {
            query: String::new(),
            selected: 0,
            section: section.min(2),
        });
    }

    pub fn open_rename_modal(&mut self, session_id: String, current_title: String) {
        self.overlay = Some(OverlayState::RenameChat {
            session_id,
            buffer: current_title,
        });
    }

    pub fn open_connect_modal(&mut self, relay_mode: bool) {
        self.overlay = Some(OverlayState::ConnectModal {
            host_input: String::new(),
            secret_input: String::new(),
            field: 0,
            relay_mode,
        });
    }

    pub fn palette_items(&self, query: &str) -> Vec<PaletteItem> {
        let mut items = vec![
            PaletteItem {
                id: "cmd:new".to_owned(),
                group: "Aktion",
                label: "Neuer Chat".to_owned(),
                shortcut: "Ctrl+N",
            },
            PaletteItem {
                id: "cmd:tab".to_owned(),
                group: "Aktion",
                label: "Neuer Chat-Tab".to_owned(),
                shortcut: "Ctrl+T",
            },
            PaletteItem {
                id: "cmd:model".to_owned(),
                group: "Aktion",
                label: "Modell, Modus & Denktiefe wählen".to_owned(),
                shortcut: "Ctrl+M",
            },
            PaletteItem {
                id: "cmd:sidebar".to_owned(),
                group: "Ansicht",
                label: "Seitenleiste ein-/ausblenden".to_owned(),
                shortcut: "Ctrl+B",
            },
            PaletteItem {
                id: "cmd:dock".to_owned(),
                group: "Ansicht",
                label: "Kontext-Dock (Dateien / Git / Tools)".to_owned(),
                shortcut: "Ctrl+G",
            },
            PaletteItem {
                id: "cmd:compact".to_owned(),
                group: "Chat",
                label: "Chatverlauf kompaktieren".to_owned(),
                shortcut: "/compact",
            },
            PaletteItem {
                id: "cmd:zip".to_owned(),
                group: "Workspace",
                label: "Workspace als ZIP exportieren (.quorum Sandbox)".to_owned(),
                shortcut: "/zip",
            },
            PaletteItem {
                id: "cmd:goal-stop".to_owned(),
                group: "Zielmodus",
                label: "Aktives Ziel stoppen".to_owned(),
                shortcut: "/goal stop",
            },
            PaletteItem {
                id: "cmd:goal-resume".to_owned(),
                group: "Zielmodus",
                label: "Pausiertes Ziel fortsetzen".to_owned(),
                shortcut: "/goal resume",
            },
            PaletteItem {
                id: "cmd:thinking".to_owned(),
                group: "Ansicht",
                label: "Gedankengänge ein-/ausklappen".to_owned(),
                shortcut: "t",
            },
            PaletteItem {
                id: "view:chat".to_owned(),
                group: "Modus",
                label: "Chat-Arbeitsbereich".to_owned(),
                shortcut: "Chat",
            },
            PaletteItem {
                id: "view:remote".to_owned(),
                group: "Modus",
                label: "Quorum Remote (Host & Client)".to_owned(),
                shortcut: "F4",
            },
            PaletteItem {
                id: "view:workflows".to_owned(),
                group: "Modus",
                label: "Workflows".to_owned(),
                shortcut: "F5",
            },
            PaletteItem {
                id: "view:usage".to_owned(),
                group: "Modus",
                label: "Nutzung & Live-Kontingente".to_owned(),
                shortcut: "F6",
            },
            PaletteItem {
                id: "view:tools".to_owned(),
                group: "Modus",
                label: "CLI-Werkzeuge & Diagnose".to_owned(),
                shortcut: "F7",
            },
            PaletteItem {
                id: "view:plans".to_owned(),
                group: "Modus",
                label: "Workspace-Pläne".to_owned(),
                shortcut: "F8",
            },
            PaletteItem {
                id: "view:settings".to_owned(),
                group: "Modus",
                label: "Einstellungen & Themes".to_owned(),
                shortcut: "F9",
            },
            PaletteItem {
                id: "cmd:theme".to_owned(),
                group: "Design",
                label: "Dark / Light Theme umschalten".to_owned(),
                shortcut: "",
            },
            PaletteItem {
                id: "cmd:help".to_owned(),
                group: "Hilfe",
                label: "Tastenkürzel anzeigen".to_owned(),
                shortcut: "F1",
            },
        ];

        for sess in self.data.sessions.iter().take(25) {
            let title = if sess.title.trim().is_empty() {
                "Neuer Chat"
            } else {
                sess.title.as_str()
            };
            items.push(PaletteItem {
                id: format!("chat:{}", sess.id),
                group: "Chat",
                label: format!("{} ({})", title, provider_meta(&sess.provider).name),
                shortcut: "",
            });
        }

        let tokens: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        if tokens.is_empty() {
            return items;
        }
        items
            .into_iter()
            .filter(|item| {
                let hay = format!("{} {} {}", item.group, item.label, item.shortcut).to_lowercase();
                tokens.iter().all(|tok| hay.contains(tok))
            })
            .collect()
    }

    pub fn picker_model_choices(&self, query: &str) -> Vec<(String, ModelInfo)> {
        let tokens: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        let mut out = Vec::new();
        for pid in ordered_providers(&self.data.settings.provider_order) {
            if self
                .data
                .settings
                .disabled_providers
                .iter()
                .any(|d| d == pid)
            {
                continue;
            }
            let pm = provider_meta(pid);
            let custom = self.data.settings.custom_models.get(pid).map(Vec::as_slice);
            for model in models_for_provider(pid, &self.statuses, custom) {
                let hay =
                    format!("{} {} {} {}", pid, pm.name, model.id, model.label).to_lowercase();
                if tokens.iter().all(|t| hay.contains(t)) {
                    out.push((pid.to_owned(), model));
                }
            }
        }
        out
    }

    pub fn handle_overlay_key(&mut self, key: KeyEvent) {
        if key.code == KeyCode::Esc {
            self.overlay = None;
            return;
        }

        let Some(mut overlay) = self.overlay.take() else {
            return;
        };

        match &mut overlay {
            OverlayState::CommandPalette { query, selected } => {
                let items = self.palette_items(query);
                match key.code {
                    KeyCode::Up => {
                        if !items.is_empty() {
                            *selected = (*selected + items.len() - 1) % items.len();
                        }
                    }
                    KeyCode::Down => {
                        if !items.is_empty() {
                            *selected = (*selected + 1) % items.len();
                        }
                    }
                    KeyCode::Backspace => {
                        query.pop();
                        *selected = 0;
                    }
                    KeyCode::Enter => {
                        if let Some(chosen) = items.get(*selected) {
                            self.execute_palette_action(&chosen.id);
                            return;
                        }
                    }
                    KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                        query.push(c);
                        *selected = 0;
                    }
                    _ => {}
                }
                self.overlay = Some(overlay);
            }
            OverlayState::ModelPicker {
                query,
                selected,
                section,
            } => {
                let active_prov = self
                    .active_session()
                    .map(|s| s.provider.clone())
                    .unwrap_or_else(|| self.data.settings.default_provider.clone());
                match key.code {
                    KeyCode::Tab => {
                        *section = (*section + 1) % 3;
                        *selected = 0;
                    }
                    KeyCode::BackTab => {
                        *section = (*section + 2) % 3;
                        *selected = 0;
                    }
                    KeyCode::Up => {
                        let len = self.picker_len(*section, query, &active_prov);
                        if len > 0 {
                            *selected = (*selected + len - 1) % len;
                        }
                    }
                    KeyCode::Down => {
                        let len = self.picker_len(*section, query, &active_prov);
                        if len > 0 {
                            *selected = (*selected + 1) % len;
                        }
                    }
                    KeyCode::Backspace if *section == 0 => {
                        query.pop();
                        *selected = 0;
                    }
                    KeyCode::Char(c)
                        if *section == 0 && !key.modifiers.contains(KeyModifiers::CONTROL) =>
                    {
                        query.push(c);
                        *selected = 0;
                    }
                    KeyCode::Enter => {
                        self.apply_model_picker_choice(*section, query, *selected, &active_prov);
                        return;
                    }
                    _ => {}
                }
                self.overlay = Some(overlay);
            }
            OverlayState::RenameChat { session_id, buffer } => match key.code {
                KeyCode::Enter => {
                    let clean = buffer.trim().to_owned();
                    if let Some(sess) = self.data.sessions.iter_mut().find(|s| &s.id == session_id)
                    {
                        sess.title = clean;
                        self.mark_dirty(false);
                        self.set_toast("Chat umbenannt.", ToastTone::Ok);
                    }
                }
                KeyCode::Backspace => {
                    buffer.pop();
                    self.overlay = Some(overlay);
                }
                KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                    buffer.push(c);
                    self.overlay = Some(overlay);
                }
                _ => self.overlay = Some(overlay),
            },
            OverlayState::ConnectModal {
                host_input,
                secret_input,
                field,
                relay_mode,
            } => match key.code {
                KeyCode::Tab | KeyCode::Down | KeyCode::Up => {
                    *field = if *field == 0 { 1 } else { 0 };
                    self.overlay = Some(overlay);
                }
                KeyCode::Char('r') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    *relay_mode = !*relay_mode;
                    self.overlay = Some(overlay);
                }
                KeyCode::Enter => {
                    let h = host_input.trim().to_owned();
                    let s = secret_input.trim().to_owned();
                    let relay = *relay_mode;
                    self.connect_remote_manual(&h, &s, relay);
                }
                KeyCode::Backspace => {
                    if *field == 0 {
                        host_input.pop();
                    } else {
                        secret_input.pop();
                    }
                    self.overlay = Some(overlay);
                }
                KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                    if *field == 0 {
                        host_input.push(c);
                    } else {
                        secret_input.push(c);
                    }
                    self.overlay = Some(overlay);
                }
                _ => self.overlay = Some(overlay),
            },
            OverlayState::Help => {}
        }
    }

    fn picker_len(&self, section: usize, query: &str, provider: &str) -> usize {
        match section {
            1 => modes_for(provider).len(),
            2 => efforts_for(provider).len(),
            _ => self.picker_model_choices(query).len(),
        }
    }

    fn apply_model_picker_choice(
        &mut self,
        section: usize,
        query: &str,
        selected: usize,
        provider: &str,
    ) {
        if self.active_session_id.is_none() {
            self.create_session(None, None, true);
        }
        match section {
            1 => {
                if let Some(mode) = modes_for(provider).get(selected)
                    && let Some(sess) = self.active_session_mut()
                {
                    let p = sess.provider.clone();
                    apply_mode_patch(&p, mode.id, &mut sess.options);
                    self.mark_dirty(false);
                    self.set_toast(format!("Modus: {}", mode.label), ToastTone::Ok);
                }
            }
            2 => {
                if let Some(&eff) = efforts_for(provider).get(selected)
                    && let Some(sess) = self.active_session_mut()
                {
                    sess.options.effort = Some(eff.to_owned());
                    self.mark_dirty(false);
                    self.set_toast(format!("Denktiefe: {eff}"), ToastTone::Ok);
                }
            }
            _ => {
                let choices = self.picker_model_choices(query);
                if let Some((pid, model)) = choices.get(selected)
                    && let Some(sess) = self.active_session_mut()
                {
                    sess.provider = pid.clone();
                    sess.options.model = Some(model.id.clone());
                    self.mark_dirty(false);
                    self.set_toast(
                        format!("{} · {}", provider_meta(pid).name, model.label),
                        ToastTone::Ok,
                    );
                }
            }
        }
    }

    fn execute_palette_action(&mut self, id: &str) {
        if let Some(chat_id) = id.strip_prefix("chat:") {
            self.select_session(chat_id);
            return;
        }
        match id {
            "cmd:new" => {
                self.create_session(None, None, false);
            }
            "cmd:tab" => {
                self.create_session(None, None, true);
            }
            "cmd:model" => self.open_model_picker(0),
            "cmd:sidebar" => self.toggle_sidebar(),
            "cmd:dock" => self.toggle_dock(),
            "cmd:compact" => self.compact_active_session(),
            "cmd:zip" => self.create_workspace_sandbox_zip(None),
            "cmd:goal-stop" => {
                if let Some(sid) = self.active_session_id.clone() {
                    self.stop_goal_in_session(&sid);
                }
            }
            "cmd:goal-resume" => {
                if let Some(sid) = self.active_session_id.clone() {
                    self.resume_goal_in_session(&sid);
                }
            }
            "cmd:thinking" => {
                self.show_thinking = !self.show_thinking;
            }
            "cmd:theme" => self.toggle_theme_mode(),
            "cmd:help" => self.overlay = Some(OverlayState::Help),
            "view:chat" => self.switch_view(ActiveView::Chat),
            "view:remote" => self.switch_view(ActiveView::Remote),
            "view:workflows" => self.switch_view(ActiveView::Workflows),
            "view:usage" => self.switch_view(ActiveView::Usage),
            "view:tools" => self.switch_view(ActiveView::Tools),
            "view:plans" => self.switch_view(ActiveView::Plans),
            "view:settings" => self.switch_view(ActiveView::Settings),
            _ => {}
        }
    }
}
