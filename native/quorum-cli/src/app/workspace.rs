use crate::app::{ActiveView, AsyncResult, DockTab, QuorumTuiApp, ToastTone};
use crate::backend::{
    catalog::{PROVIDER_ORDER, cli_diagnostics, ordered_providers},
    models::{ProviderStatus, UsageReport, WorkflowDef, WorkflowNode, now_ms},
    profile::{
        git_diff_native, git_status_native, list_directory_native, list_plans_native,
        read_file_preview_native,
    },
};
use crate::theme::{ACCENT_PRESETS, ThemeMode, TuiTheme};
use crossterm::event::{KeyCode, KeyEvent};
use serde_json::{Value, json};
use std::{sync::Arc, thread};
use uuid::Uuid;

impl QuorumTuiApp {
    pub fn switch_view(&mut self, view: ActiveView) {
        self.view = view;
        self.view_cursor = 0;
        self.view_anim_ticks = 0;
        match view {
            ActiveView::Remote => self.refresh_remote_host(),
            ActiveView::Workflows => self.refresh_workflows(),
            ActiveView::Usage => self.refresh_usage(),
            ActiveView::Plans => self.refresh_plans(),
            ActiveView::Tools => self.detect_providers(),
            ActiveView::Chat | ActiveView::Settings => {}
        }
    }

    pub fn toggle_sidebar(&mut self) {
        self.sidebar_open = !self.sidebar_open;
        self.sidebar_target_w = if self.sidebar_open { 28.0 } else { 0.0 };
    }

    pub fn toggle_dock(&mut self) {
        self.dock_open = !self.dock_open;
        self.dock_target_w = if self.dock_open { 38.0 } else { 0.0 };
        if self.dock_open {
            self.refresh_dock_data();
        }
    }

    pub fn refresh_dock_data(&mut self) {
        let dir = self.active_workspace_dir();
        self.dock_files = list_directory_native(&dir);
        self.workspace_file_names = self
            .dock_files
            .iter()
            .filter(|e| !e.is_dir)
            .map(|e| e.name.clone())
            .collect();
        self.git_files = git_status_native(&dir);
        let first_git = self.git_files.first().map(|f| f.path.clone());
        self.git_diff = git_diff_native(&dir, first_git.as_deref());
    }

    pub fn active_workspace_dir(&self) -> std::path::PathBuf {
        self.active_session()
            .filter(|s| !s.cwd.trim().is_empty())
            .map(|s| std::path::PathBuf::from(&s.cwd))
            .filter(|p| p.is_dir())
            .unwrap_or_else(|| self.cwd.clone())
    }

    pub fn create_workspace_sandbox_zip(&mut self, archive_name: Option<String>) {
        let dir = self.active_workspace_dir();
        if !dir.is_dir() {
            self.set_toast("Kein gültiger Projektordner aktiv.", ToastTone::Warn);
            return;
        }
        self.set_toast("Erstelle ZIP in .quorum-Sandbox …", ToastTone::Info);
        let tx = self.action_tx.clone();
        thread::spawn(move || {
            let options = quorum_core::workspace::sandbox_zip::SandboxZipOptions {
                archive_name,
                ..Default::default()
            };
            let res = quorum_core::workspace::sandbox_zip::create_sandbox_zip(&dir, &options)
                .map_err(|e| e.to_string());
            let _ = tx.send(AsyncResult::SandboxZipDone(res));
        });
    }

    pub fn handle_dock_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Char('1') => {
                self.dock_tab = DockTab::Files;
                self.dock_selected = 0;
            }
            KeyCode::Char('2') => {
                self.dock_tab = DockTab::Git;
                self.dock_selected = 0;
                self.refresh_dock_data();
            }
            KeyCode::Char('3') => {
                self.dock_tab = DockTab::Agents;
                self.dock_selected = 0;
            }
            KeyCode::Char('r') => self.refresh_dock_data(),
            KeyCode::Char('z') if self.dock_tab == DockTab::Files => {
                self.create_workspace_sandbox_zip(None);
            }
            KeyCode::Up | KeyCode::Char('k') => {
                self.dock_selected = self.dock_selected.saturating_sub(1);
                if self.dock_tab == DockTab::Git {
                    self.load_selected_git_diff();
                }
            }
            KeyCode::Down | KeyCode::Char('j') => {
                let len = match self.dock_tab {
                    DockTab::Files => self.dock_files.len(),
                    DockTab::Git => self.git_files.len(),
                    DockTab::Agents => 0,
                };
                if len > 0 {
                    self.dock_selected = (self.dock_selected + 1).min(len - 1);
                }
                if self.dock_tab == DockTab::Git {
                    self.load_selected_git_diff();
                }
            }
            KeyCode::Enter => {
                if self.dock_tab == DockTab::Files {
                    self.open_selected_dock_file();
                } else if self.dock_tab == DockTab::Git {
                    self.load_selected_git_diff();
                }
            }
            _ => {}
        }
    }

    fn open_selected_dock_file(&mut self) {
        let Some(entry) = self.dock_files.get(self.dock_selected).cloned() else {
            return;
        };
        if entry.is_dir {
            self.set_toast(format!("Ordner: {}", entry.name), ToastTone::Info);
            return;
        }
        let dir = self.active_workspace_dir();
        match read_file_preview_native(&dir, &entry.name) {
            Ok(content) => {
                self.dock_preview_title = Some(entry.name);
                self.dock_preview = content;
            }
            Err(err) => self.set_toast(format!("Vorschau: {err}"), ToastTone::Warn),
        }
    }

    fn load_selected_git_diff(&mut self) {
        let dir = self.active_workspace_dir();
        let selected = self
            .git_files
            .get(self.dock_selected)
            .map(|f| f.path.clone());
        self.git_diff = git_diff_native(&dir, selected.as_deref());
    }

    pub fn detect_providers(&mut self) {
        if !self.backend.has_service() {
            return;
        }
        for &pid in &PROVIDER_ORDER {
            let backend = Arc::clone(&self.backend);
            let tx = self.action_tx.clone();
            let id = pid.to_owned();
            thread::spawn(move || {
                if let Ok(val) = backend.call("providers:status", &[Value::String(id.clone())])
                    && let Ok(st) = serde_json::from_value::<ProviderStatus>(val)
                {
                    let _ = tx.send(AsyncResult::ProviderStatus(st));
                }
            });
        }
    }

    pub fn refresh_workflows(&mut self) {
        if !self.backend.has_service() {
            return;
        }
        let backend = Arc::clone(&self.backend);
        let tx = self.action_tx.clone();
        thread::spawn(move || {
            if let Ok(val) = backend.call("wf:list", &[])
                && let Ok(list) = serde_json::from_value::<Vec<WorkflowDef>>(val)
            {
                let _ = tx.send(AsyncResult::WorkflowsLoaded(list));
            }
        });
    }

    pub fn refresh_usage(&mut self) {
        if !self.backend.has_service() {
            return;
        }
        let backend = Arc::clone(&self.backend);
        let tx = self.action_tx.clone();
        thread::spawn(move || {
            if let Ok(val) = backend.call("usage:scan", &[])
                && let Ok(report) = serde_json::from_value::<UsageReport>(val)
            {
                let _ = tx.send(AsyncResult::UsageLoaded(report));
            }
        });
    }

    pub fn refresh_plans(&mut self) {
        let cwd = self.active_workspace_dir().display().to_string();
        let all = list_plans_native(None);
        let mut filtered: Vec<_> = all
            .iter()
            .filter(|p| p.workspace_root == cwd)
            .cloned()
            .collect();
        if filtered.is_empty() {
            filtered = all;
        }
        self.plans = filtered;
    }

    pub fn handle_workflows_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Up => self.view_cursor = self.view_cursor.saturating_sub(1),
            KeyCode::Down => {
                if !self.workflows.is_empty() {
                    self.view_cursor = (self.view_cursor + 1).min(self.workflows.len() - 1);
                }
            }
            KeyCode::Char('n') => self.create_default_workflow(),
            KeyCode::Char('r') => self.refresh_workflows(),
            KeyCode::Char('d') => {
                if let Some(wf) = self.workflows.get(self.view_cursor).cloned() {
                    self.workflows.remove(self.view_cursor);
                    let backend = Arc::clone(&self.backend);
                    thread::spawn(move || {
                        let _ = backend.call("wf:delete", &[Value::String(wf.id)]);
                    });
                    self.set_toast("Workflow gelöscht.", ToastTone::Info);
                }
            }
            KeyCode::Char('s') => {
                if let Some(rid) = self.wf_running_id.take() {
                    let backend = Arc::clone(&self.backend);
                    thread::spawn(move || {
                        let _ = backend.call("wf:cancel", &[Value::String(rid)]);
                    });
                    self.set_toast("Workflow gestoppt.", ToastTone::Warn);
                }
            }
            KeyCode::Enter => self.run_selected_workflow(),
            KeyCode::Backspace => {
                self.wf_input.pop();
            }
            KeyCode::Char(c) => self.wf_input.push(c),
            _ => {}
        }
    }

    fn create_default_workflow(&mut self) {
        let id = Uuid::new_v4().to_string();
        let in_id = Uuid::new_v4().to_string();
        let llm_id = Uuid::new_v4().to_string();
        let out_id = Uuid::new_v4().to_string();
        let prov = match self.data.settings.default_provider.as_str() {
            "codex" => "codex",
            "antigravity" => "antigravity",
            "kimi" => "kimi",
            "opencode" => "opencode",
            _ => "claude",
        };
        let wf = WorkflowDef {
            id: id.clone(),
            name: format!("CLI Workflow {}", self.workflows.len() + 1),
            version: 1,
            updated_at: now_ms(),
            nodes: vec![
                WorkflowNode {
                    id: in_id.clone(),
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
                        "engine": { "type": "cli", "provider": prov },
                        "system": "",
                    }),
                    inputs: vec![json!({ "from": in_id })],
                },
                WorkflowNode {
                    id: out_id,
                    kind: "output".to_owned(),
                    label: "Ausgabe".to_owned(),
                    config: json!({}),
                    inputs: vec![json!({ "from": llm_id })],
                },
            ],
        };
        self.workflows.insert(0, wf.clone());
        self.view_cursor = 0;
        if let Ok(val) = serde_json::to_value(&wf) {
            let backend = Arc::clone(&self.backend);
            thread::spawn(move || {
                let _ = backend.call("wf:save", &[val]);
            });
        }
        self.set_toast("Neuer Workflow angelegt.", ToastTone::Ok);
    }

    fn run_selected_workflow(&mut self) {
        let Some(wf) = self.workflows.get(self.view_cursor).cloned() else {
            return;
        };
        let mut inputs = serde_json::Map::new();
        for node in &wf.nodes {
            if node.kind == "input" {
                inputs.insert(node.id.clone(), Value::String(self.wf_input.clone()));
            }
        }
        self.wf_events.clear();
        self.wf_events
            .push(format!("Starte Workflow „{}“ …", wf.name));
        let backend = Arc::clone(&self.backend);
        let tx = self.action_tx.clone();
        thread::spawn(move || {
            let res = backend.call("wf:run", &[Value::String(wf.id), Value::Object(inputs)]);
            let _ = tx.send(AsyncResult::WorkflowStarted(res));
        });
    }

    pub fn handle_tools_key(&mut self, key: KeyEvent) {
        let providers = ordered_providers(&self.data.settings.provider_order);
        let cur = providers
            .iter()
            .position(|&p| p == self.tools_provider)
            .unwrap_or(0);
        match key.code {
            KeyCode::Left => {
                let prev = (cur + providers.len() - 1) % providers.len();
                self.tools_provider = providers[prev].to_owned();
            }
            KeyCode::Right => {
                let next = (cur + 1) % providers.len();
                self.tools_provider = providers[next].to_owned();
            }
            KeyCode::Char('r') => self.detect_providers(),
            KeyCode::Char(c) if ('1'..='4').contains(&c) => {
                let idx = (c as usize) - ('1' as usize);
                let diags = cli_diagnostics(&self.tools_provider);
                if let Some(cmd) = diags.get(idx) {
                    let args: Vec<String> = cmd.args.iter().map(|s| (*s).to_owned()).collect();
                    self.run_tool_command(args);
                }
            }
            _ => {}
        }
    }

    fn run_tool_command(&mut self, args: Vec<String>) {
        if !self.backend.has_service() {
            self.set_toast("Node-Service für CLI-Tools nicht aktiv.", ToastTone::Warn);
            return;
        }
        let prov = self.tools_provider.clone();
        let cwd = self.active_workspace_dir().display().to_string();
        self.tools_running = true;
        self.tools_output = format!("Führe {prov} {} aus …", args.join(" "));
        let backend = Arc::clone(&self.backend);
        let tx = self.action_tx.clone();
        thread::spawn(move || {
            let res = backend.call(
                "cli:exec",
                &[Value::String(prov), json!(args), Value::String(cwd)],
            );
            let _ = tx.send(AsyncResult::ToolOutput(res));
        });
    }

    pub fn handle_settings_key(&mut self, key: KeyEvent) {
        let providers = ordered_providers(&self.data.settings.provider_order);
        let max_row = 7 + providers.len().saturating_sub(1);
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => {
                self.view_cursor = self.view_cursor.saturating_sub(1)
            }
            KeyCode::Down | KeyCode::Char('j') => {
                self.view_cursor = (self.view_cursor + 1).min(max_row);
            }
            KeyCode::Enter | KeyCode::Char(' ') => match self.view_cursor {
                0 => self.toggle_theme_mode(),
                1 => self.cycle_accent_preset(),
                2 => {
                    self.data.settings.language = if self.data.settings.language == "de" {
                        "en".to_owned()
                    } else {
                        "de".to_owned()
                    };
                    self.mark_dirty(true);
                }
                3 => {
                    let cur = providers
                        .iter()
                        .position(|&p| p == self.data.settings.default_provider)
                        .unwrap_or(0);
                    let next = providers[(cur + 1) % providers.len()];
                    self.data.settings.default_provider = next.to_owned();
                    self.mark_dirty(true);
                }
                4 => self.toggle_remote_host_enabled(),
                5 => {
                    let next = !self.data.settings.remote.relay_enabled.unwrap_or(false);
                    self.data.settings.remote.relay_enabled = Some(next);
                    self.mark_dirty(true);
                    self.apply_remote_host_config();
                }
                6 => self.show_thinking = !self.show_thinking,
                row if row >= 7 => {
                    if let Some(&pid) = providers.get(row - 7) {
                        if let Some(pos) = self
                            .data
                            .settings
                            .disabled_providers
                            .iter()
                            .position(|d| d == pid)
                        {
                            self.data.settings.disabled_providers.remove(pos);
                        } else {
                            self.data.settings.disabled_providers.push(pid.to_owned());
                        }
                        self.mark_dirty(true);
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }

    pub fn toggle_theme_mode(&mut self) {
        let next = if self.theme.mode == ThemeMode::Dark {
            ThemeMode::Light
        } else {
            ThemeMode::Dark
        };
        self.data.settings.theme = if next == ThemeMode::Dark {
            "dark".to_owned()
        } else {
            "light".to_owned()
        };
        self.theme = TuiTheme::build(next, &self.data.settings.accent);
        self.mark_dirty(true);
    }

    fn cycle_accent_preset(&mut self) {
        let idx = ACCENT_PRESETS
            .iter()
            .position(|(_, hex)| hex.eq_ignore_ascii_case(&self.data.settings.accent))
            .map(|i| (i + 1) % ACCENT_PRESETS.len())
            .unwrap_or(0);
        let (name, hex) = ACCENT_PRESETS[idx];
        self.data.settings.accent = hex.to_owned();
        self.theme = TuiTheme::build(self.theme.mode, hex);
        self.mark_dirty(true);
        self.set_toast(format!("Akzentfarbe: {name}"), ToastTone::Ok);
    }
}
