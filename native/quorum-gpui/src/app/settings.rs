use super::QuorumApp;
use crate::i18n::Lang;
use crate::state::{
    catalog::{
        PROVIDER_ORDER, canonical_model, default_options_for_provider, ordered_providers,
        provider_meta,
    },
    models::{
        AcpAgent, ApiConnection, AppearanceSettings, ProviderOptions, ProviderStatus, UsageReport,
    },
    queue::event_channel,
    store::{SettingsTab, ToastTone, now_ms},
    usage::{merge_known_meters, run_cli_usage_probe_blocking},
};
use crate::theme::{DEFAULT_ACCENT_HEX, Theme, normalize_hex_color, resolve_theme_mode};
use crate::ui::ansi::AnsiTerminalBuffer;
use crate::ui::text_input::TextInput;
use gpui::{Context, Entity, PathPromptOptions, WindowAppearance};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use uuid::Uuid;

pub struct ProviderManageUi {
    pub quick_hotkey_input: Entity<TextInput>,
    pub model_search: Entity<TextInput>,
    pub custom_model_input: Entity<TextInput>,
    pub api_name_input: Entity<TextInput>,
    pub api_url_input: Entity<TextInput>,
    pub api_key_input: Entity<TextInput>,
    pub api_models_input: Entity<TextInput>,
    pub api_key_status: HashMap<String, bool>,
    pub api_discovered: Vec<Value>,
    pub api_busy: bool,
    pub acp_name_input: Entity<TextInput>,
    pub acp_cmd_input: Entity<TextInput>,
    pub acp_args_input: Entity<TextInput>,
    pub ollama_pull_input: Entity<TextInput>,
    pub ollama_models: Vec<Value>,
    pub ollama_running: Option<bool>,
    pub ollama_confirm_delete: Option<String>,
    pub local_resources: Option<Value>,
    pub local_runtime_info: Option<Value>,
    pub sandbox_statuses: HashMap<String, Value>,
    pub docker_status: Option<Value>,
    pub docker_auth_statuses: HashMap<String, Value>,
    pub docker_image_input: Entity<TextInput>,
    pub docker_memory_input: Entity<TextInput>,
    pub docker_cpu_input: Entity<TextInput>,
    pub host_install_plans: HashMap<String, Value>,
    pub hw_accel_restart_needed: bool,
    pub host_password_visible: bool,
    pub remote_password_visible: bool,
}

impl QuorumApp {
    pub fn detect_providers(&mut self, cx: &mut Context<Self>) {
        self.detect_providers_with_force(false, cx);
    }

    pub fn detect_providers_force(&mut self, cx: &mut Context<Self>) {
        let settings = self.store.data.settings.clone();
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            if let Ok(val) = serde_json::to_value(&settings) {
                let _ = backend
                    .call_async("store:adopt", &[json!({ "settings": val })])
                    .await;
            }
            let _ = this.update(cx, |app, cx| {
                app.detect_providers_with_force(true, cx);
            });
        })
        .detach();
    }

    pub fn detect_single_provider(&mut self, pid: &str, force: bool, cx: &mut Context<Self>) {
        let id = pid.to_owned();
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let args = if force {
                vec![Value::String(id.clone()), json!({ "force": true })]
            } else {
                vec![Value::String(id.clone())]
            };
            let res = match backend.call_async("provider:status", &args).await {
                Ok(val) => serde_json::from_value::<ProviderStatus>(val)
                    .map(|st| (id, st))
                    .map_err(|e| e.to_string()),
                Err(err) => Err(err),
            };
            let _ = this.update(cx, |app, cx| {
                if let Ok((id, st)) = res {
                    app.store.statuses.insert(id, st);
                    app.store.remote_rev = app.store.remote_rev.wrapping_add(1);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn detect_providers_with_force(&mut self, force: bool, cx: &mut Context<Self>) {
        self.providers_detecting = PROVIDER_ORDER.len();
        cx.notify();
        for pid in PROVIDER_ORDER {
            let backend = Arc::clone(&self.backend);
            let id = pid.to_owned();
            cx.spawn(async move |this, cx| {
                let args = if force {
                    vec![Value::String(id.clone()), json!({ "force": true })]
                } else {
                    vec![Value::String(id.clone())]
                };
                let res = match backend.call_async("provider:status", &args).await {
                    Ok(val) => serde_json::from_value::<ProviderStatus>(val)
                        .map(|st| (id, st))
                        .map_err(|e| e.to_string()),
                    Err(err) => Err(err),
                };
                let _ = this.update(cx, |app, cx| {
                    app.providers_detecting = app.providers_detecting.saturating_sub(1);
                    if let Ok((id, st)) = res {
                        let installed = st.installed;
                        app.store.statuses.insert(id.clone(), st);
                        // Backfill missing default model on sessions for this provider once models are known.
                        let custom = app
                            .store
                            .data
                            .settings
                            .custom_models
                            .get(&id)
                            .map(Vec::as_slice);
                        if let Some(default_model) = crate::state::catalog::default_visible_model(
                            &id,
                            &app.store.statuses,
                            custom,
                            &app.store.data.settings.hidden_models,
                            app.store.data.settings.show_older_models.unwrap_or(false),
                        ) {
                            for sess in &mut app.store.data.sessions {
                                if sess.provider == id
                                    && sess.options.model.is_none()
                                    && crate::state::context::effective_chat_mode(&sess.options)
                                        != "image"
                                {
                                    sess.options.model = Some(default_model.clone());
                                }
                            }
                        }
                        app.store.remote_rev = app.store.remote_rev.wrapping_add(1);
                        // Auto-switch an empty active chat if its provider is not installed and another enabled provider is.
                        if app.providers_detecting == 0
                            && let Some(active) = app.store.active_session()
                            && active.messages.is_empty()
                            && !active.messages_deferred
                            && app
                                .store
                                .statuses
                                .get(&active.provider)
                                .is_some_and(|s| !s.installed)
                            && let Some(first_ok) = crate::state::catalog::enabled_providers(
                                &app.store.data.settings.provider_order,
                                &app.store.data.settings.disabled_providers,
                            )
                            .into_iter()
                            .find(|p| app.store.statuses.get(*p).is_some_and(|s| s.installed))
                        {
                            let fallback_pid = first_ok.to_owned();
                            let custom_fb = app
                                .store
                                .data
                                .settings
                                .custom_models
                                .get(&fallback_pid)
                                .map(Vec::as_slice);
                            let fallback_model = crate::state::catalog::default_visible_model(
                                &fallback_pid,
                                &app.store.statuses,
                                custom_fb,
                                &app.store.data.settings.hidden_models,
                                app.store.data.settings.show_older_models.unwrap_or(false),
                            )
                            .unwrap_or_default();
                            app.pick_model(fallback_pid, fallback_model, cx);
                        }
                        if installed && app.store.settings_tab == Some(SettingsTab::Usage) {
                            app.refresh_limits_if_stale(&id, cx);
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
        }
    }

    pub fn open_settings(&mut self, tab: SettingsTab, cx: &mut Context<Self>) {
        self.clear_composer_popover_flags();
        self.store.settings_tab = Some(tab);
        if tab == SettingsTab::Usage {
            if self.store.usage_report.is_none() {
                self.refresh_usage(cx);
            }
            if self.store.has_deferred_sessions() {
                self.hydrate_all_deferred_sessions_async(cx);
            }
            self.refresh_limits_if_stale("claude", cx);
            self.refresh_limits_if_stale("antigravity", cx);
            self.refresh_limits_if_stale("kimi", cx);
        }
        if tab == SettingsTab::Providers {
            self.refresh_api_key_statuses(cx);
            self.refresh_sandbox_and_install_status(cx);
            self.refresh_docker_status(cx);
            self.refresh_docker_auth_status(cx);
        }
        if tab == SettingsTab::Security {
            self.refresh_docker_status(cx);
            self.refresh_docker_auth_status(cx);
        }
        if tab == SettingsTab::Terminal && self.store.terminal_shells.is_empty() {
            self.refresh_terminal_shells(cx);
        }
        if tab == SettingsTab::Remote {
            self.refresh_remote_host(cx);
        }
        cx.notify();
    }

    pub fn rebuild_theme(&mut self, cx: &mut Context<Self>) {
        let theme_choice = self
            .cli_theme_override
            .as_deref()
            .unwrap_or(&self.store.data.settings.theme);
        let mode = resolve_theme_mode(theme_choice, self.system_appearance);
        self.theme = Theme::from_appearance(
            mode,
            &self.store.data.settings.accent,
            &self.store.data.settings.appearance,
        );
        crate::ui::motion::set_reduce_motion(
            self.store
                .data
                .settings
                .appearance
                .reduce_motion
                .unwrap_or(false),
        );
        crate::ui::motion::set_smooth_scroll_enabled(
            self.store
                .data
                .settings
                .appearance
                .smooth_scroll
                .unwrap_or(true),
        );
        crate::ui::scrollbar::sync_theme(&self.theme);
        self.propagate_theme_to_inputs(cx);
        self.broadcast_popout_terminal_style();
        cx.notify();
    }

    pub fn on_system_appearance_changed(
        &mut self,
        appearance: WindowAppearance,
        cx: &mut Context<Self>,
    ) {
        if self.system_appearance == appearance {
            return;
        }
        self.system_appearance = appearance;
        let theme_choice = self
            .cli_theme_override
            .as_deref()
            .unwrap_or(&self.store.data.settings.theme);
        if theme_choice.eq_ignore_ascii_case("system") {
            self.rebuild_theme(cx);
        }
    }

    pub fn set_theme_mode(&mut self, mode: &str, cx: &mut Context<Self>) {
        let normalized = match mode.trim().to_ascii_lowercase().as_str() {
            "light" => "light",
            "system" => "system",
            _ => "dark",
        };
        self.store.data.settings.theme = normalized.to_owned();
        self.store.mark_settings_dirty();
        self.rebuild_theme(cx);
    }

    pub fn set_accent(&mut self, hex: &str, cx: &mut Context<Self>) {
        let normalized = normalize_hex_color(hex).unwrap_or_else(|| DEFAULT_ACCENT_HEX.to_owned());
        self.store.data.settings.accent = normalized.clone();
        self.appearance_accent_input
            .update(cx, |input, cx| input.set_text(normalized, cx));
        self.store.mark_settings_dirty();
        self.rebuild_theme(cx);
    }

    pub fn set_ui_zoom(&mut self, zoom: f32, show_toast: bool, cx: &mut Context<Self>) {
        let clamped = ((zoom * 100.0).round() / 100.0).clamp(0.75, 1.8);
        self.ui_zoom = clamped;
        self.store.data.settings.ui_zoom = Some(clamped);
        self.store.mark_settings_dirty();
        if show_toast {
            self.set_toast(format!("Zoom: {}%", (clamped * 100.0).round() as u32), cx);
            return;
        }
        cx.notify();
    }

    pub fn update_appearance(
        &mut self,
        patch: impl FnOnce(&mut AppearanceSettings),
        cx: &mut Context<Self>,
    ) {
        patch(&mut self.store.data.settings.appearance);
        self.store.mark_settings_dirty();
        self.rebuild_theme(cx);
    }

    pub fn reset_appearance_defaults(&mut self, cx: &mut Context<Self>) {
        self.store.data.settings.theme = "dark".to_owned();
        self.store.data.settings.accent = DEFAULT_ACCENT_HEX.to_owned();
        self.store.data.settings.ui_zoom = Some(1.0);
        self.ui_zoom = 1.0;
        self.store.data.settings.appearance = AppearanceSettings::default();
        self.appearance_accent_input
            .update(cx, |input, cx| input.set_text(DEFAULT_ACCENT_HEX, cx));
        self.store.mark_settings_dirty();
        self.rebuild_theme(cx);
        self.set_toast(crate::i18n::tr(self.lang, "Aussehen zurückgesetzt."), cx);
    }

    pub fn set_language(&mut self, lang: Lang, cx: &mut Context<Self>) {
        self.lang = lang;
        self.store.data.settings.language = lang.code().to_owned();
        self.store.mark_settings_dirty();
        self.localize_input_placeholders(cx);
        self.sync_tray_from_self(cx);
        cx.notify();
    }

    pub fn set_tray_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.store.data.settings.tray_enabled = Some(enabled);
        if !enabled {
            crate::shell::tray::clear_forced_tray_session(cx);
        }
        self.store.mark_settings_dirty();
        self.sync_tray_from_self(cx);
        cx.notify();
    }

    pub fn set_close_to_tray(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.store.data.settings.close_to_tray = Some(enabled);
        self.store.mark_settings_dirty();
        self.sync_tray_from_self(cx);
        cx.notify();
    }

    pub(super) fn localize_input_placeholders(&mut self, cx: &mut Context<Self>) {
        let lang = self.lang;
        let pairs: [(
            &gpui::Entity<crate::ui::text_input::TextInput>,
            &'static str,
        ); 9] = [
            (&self.sidebar_search, "Suchen …"),
            (&self.palette_search, "Befehl oder Chat suchen …"),
            (&self.chat_search_input, "Im Chat suchen …"),
            (&self.settings_search, "Suchen …"),
            (&self.import_search, "Sitzungen suchen …"),
            (&self.threed_prompt, "3D-Modell beschreiben oder anpassen …"),
            (&self.remote_chat_input, "Remote-Nachricht schreiben …"),
            (&self.remote_ui.sidebar_search, "Remote-Chats suchen …"),
            (&self.wf_input, "Eingabetext für Workflow-Start …"),
        ];
        for (input, key) in pairs {
            let ph = crate::i18n::tr(lang, key).to_owned();
            input.update(cx, |inp, cx| {
                inp.set_placeholder(ph);
                cx.notify();
            });
        }
        self.sync_option_inputs_from_active(cx);
    }

    pub fn move_provider(&mut self, pid: &str, delta: isize, cx: &mut Context<Self>) {
        let mut order: Vec<String> = ordered_providers(&self.store.data.settings.provider_order)
            .into_iter()
            .map(ToOwned::to_owned)
            .collect();
        let Some(pos) = order.iter().position(|p| p == pid) else {
            return;
        };
        let target = pos
            .saturating_add_signed(delta)
            .min(order.len().saturating_sub(1));
        order.swap(pos, target);
        self.store.data.settings.provider_order = order;
        self.store.mark_settings_dirty();
        cx.notify();
    }

    pub fn toggle_provider_enabled(&mut self, pid: &str, cx: &mut Context<Self>) {
        let list = &mut self.store.data.settings.disabled_providers;
        let enabling = if let Some(pos) = list.iter().position(|p| p == pid) {
            list.remove(pos);
            true
        } else {
            list.push(pid.to_owned());
            if self.store.data.settings.default_provider == pid {
                let next_default = ordered_providers(&self.store.data.settings.provider_order)
                    .into_iter()
                    .find(|candidate| !list.iter().any(|d| d == candidate));
                if let Some(fallback) = next_default {
                    self.store.data.settings.default_provider = fallback.to_owned();
                }
            }
            false
        };
        self.store.mark_settings_dirty();
        if enabling {
            self.detect_single_provider(pid, true, cx);
        }
        cx.notify();
    }

    pub fn reset_provider_order(&mut self, cx: &mut Context<Self>) {
        self.store.data.settings.provider_order.clear();
        self.store.mark_settings_dirty();
        self.set_toast_tone("Anbieter-Reihenfolge zurückgesetzt.", ToastTone::Info, cx);
    }

    pub fn clear_global_system_prompt(&mut self, cx: &mut Context<Self>) {
        self.store.data.settings.system_prompt = None;
        self.global_system_prompt_input
            .update(cx, |i, cx| i.clear(cx));
        self.store.mark_settings_dirty();
        cx.notify();
    }

    pub fn toggle_provider_settings_panel(&mut self, pid: &str, cx: &mut Context<Self>) {
        if self.expanded_settings_provider.as_deref() == Some(pid) {
            self.expanded_settings_provider = None;
            cx.notify();
            return;
        }
        self.expanded_settings_provider = Some(pid.to_owned());
        self.provider_ui
            .model_search
            .update(cx, |i, cx| i.clear(cx));
        self.provider_ui
            .custom_model_input
            .update(cx, |i, cx| i.clear(cx));
        self.sync_expanded_provider_inputs(cx);
        match pid {
            "ollama" => self.refresh_ollama_manage(cx),
            "local" => {
                self.refresh_local_runtime_info(cx);
                self.refresh_local_models(cx);
            }
            "api" => self.refresh_api_key_statuses(cx),
            _ => {}
        }
        cx.notify();
    }

    pub fn open_provider_settings(&mut self, pid: &str, cx: &mut Context<Self>) {
        self.open_settings(SettingsTab::Providers, cx);
        self.expanded_settings_provider = Some(pid.to_owned());
        self.provider_ui
            .model_search
            .update(cx, |i, cx| i.clear(cx));
        self.provider_ui
            .custom_model_input
            .update(cx, |i, cx| i.clear(cx));
        self.sync_expanded_provider_inputs(cx);
        match pid {
            "ollama" => self.refresh_ollama_manage(cx),
            "local" => {
                self.refresh_local_runtime_info(cx);
                self.refresh_local_models(cx);
            }
            "api" => self.refresh_api_key_statuses(cx),
            _ => {}
        }
        cx.notify();
    }

    pub fn sync_expanded_provider_inputs(&mut self, cx: &mut Context<Self>) {
        let Some(pid) = self.expanded_settings_provider.clone() else {
            return;
        };
        let meta = provider_meta(&pid);
        let opts = self
            .store
            .data
            .settings
            .provider_defaults
            .get(&pid)
            .cloned()
            .unwrap_or_else(|| default_options_for_provider(&pid));
        let sp = opts.system_prompt.unwrap_or_default();
        let ea = opts.extra_args.unwrap_or_default();
        let bin = match pid.as_str() {
            "ollama" => self
                .store
                .data
                .settings
                .ollama
                .binary
                .clone()
                .unwrap_or_default(),
            "local" => self
                .store
                .data
                .settings
                .llama_binary
                .clone()
                .unwrap_or_default(),
            _ => self
                .store
                .data
                .settings
                .binaries
                .get(&pid)
                .cloned()
                .unwrap_or_default(),
        };
        let detected_path = self
            .store
            .statuses
            .get(&pid)
            .and_then(|s| s.path.clone())
            .filter(|p| !p.trim().is_empty())
            .unwrap_or_else(|| "Automatisch erkennen (PATH)".to_owned());
        let ollama_host = self
            .store
            .data
            .settings
            .ollama
            .host
            .clone()
            .unwrap_or_default();

        self.provider_system_prompt_input.update(cx, |i, cx| {
            i.set_placeholder(format!(
                "Zusätzliche System-Anweisungen nur für {} …",
                meta.name
            ));
            i.set_text(sp, cx);
        });
        self.provider_extra_args_input
            .update(cx, |i, cx| i.set_text(ea, cx));
        self.provider_binary_input.update(cx, |i, cx| {
            i.set_placeholder(detected_path);
            i.set_text(bin, cx);
        });
        self.provider_ollama_host_input
            .update(cx, |i, cx| i.set_text(ollama_host, cx));
    }

    pub fn update_provider_default(
        &mut self,
        pid: &str,
        patch: impl FnOnce(&mut ProviderOptions),
        cx: &mut Context<Self>,
    ) {
        let entry = self
            .store
            .data
            .settings
            .provider_defaults
            .entry(pid.to_owned())
            .or_insert_with(|| default_options_for_provider(pid));
        patch(entry);
        self.store.mark_settings_dirty();
        cx.notify();
    }

    pub fn set_provider_default_system_prompt(
        &mut self,
        pid: &str,
        next: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let current = self
            .store
            .data
            .settings
            .provider_defaults
            .get(pid)
            .and_then(|o| o.system_prompt.clone());
        if current == next {
            return;
        }
        self.update_provider_default(pid, |o| o.system_prompt = next, cx);
    }

    pub fn set_provider_default_extra_args(
        &mut self,
        pid: &str,
        next: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let current = self
            .store
            .data
            .settings
            .provider_defaults
            .get(pid)
            .and_then(|o| o.extra_args.clone());
        if current == next {
            return;
        }
        self.update_provider_default(pid, |o| o.extra_args = next, cx);
    }

    pub fn set_provider_binary_path(&mut self, pid: &str, path: &str, cx: &mut Context<Self>) {
        let trimmed = path.trim();
        let next = (!trimmed.is_empty()).then(|| trimmed.to_owned());
        match pid {
            "ollama" => {
                if self.store.data.settings.ollama.binary == next {
                    return;
                }
                self.store.data.settings.ollama.binary = next;
            }
            "local" => {
                if self.store.data.settings.llama_binary == next {
                    return;
                }
                self.store.data.settings.llama_binary = next;
            }
            "acp" => return,
            _ => {
                let current = self
                    .store
                    .data
                    .settings
                    .binaries
                    .get(pid)
                    .map_or("", String::as_str);
                if current == trimmed {
                    return;
                }
                if let Some(p) = next {
                    self.store.data.settings.binaries.insert(pid.to_owned(), p);
                } else {
                    self.store.data.settings.binaries.remove(pid);
                }
            }
        }
        self.store.mark_settings_dirty();
        cx.notify();
    }

    pub fn pick_provider_binary(&mut self, pid: &str, cx: &mut Context<Self>) {
        let pid_owned = pid.to_owned();
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Binary-Datei wählen".into()),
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
                app.set_provider_binary_path(&pid_owned, &file, cx);
                app.sync_expanded_provider_inputs(cx);
                app.detect_single_provider(&pid_owned, true, cx);
            });
        })
        .detach();
    }

    pub fn pick_terminal_shell(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Shell-Programm wählen".into()),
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
                app.store.data.settings.terminal.shell = Some(file.clone());
                app.settings_shell_input
                    .update(cx, |i, cx| i.set_text(file, cx));
                app.store.mark_settings_dirty();
                cx.notify();
            });
        })
        .detach();
    }

    pub fn toggle_hide_model_setting(&mut self, pid: &str, model_id: &str, cx: &mut Context<Self>) {
        let canon = canonical_model(pid, model_id);
        let list = self
            .store
            .data
            .settings
            .hidden_models
            .entry(pid.to_owned())
            .or_default();
        if let Some(pos) = list.iter().position(|m| canonical_model(pid, m) == canon) {
            list.remove(pos);
        } else {
            list.push(canon);
        }
        if list.is_empty() {
            self.store.data.settings.hidden_models.remove(pid);
        }
        self.store.mark_settings_dirty();
        cx.notify();
    }

    pub fn unhide_all_models_for_provider(&mut self, pid: &str, cx: &mut Context<Self>) {
        if self.store.data.settings.hidden_models.remove(pid).is_some() {
            self.store.mark_settings_dirty();
            cx.notify();
        }
    }

    pub fn add_custom_model_for_provider(&mut self, pid: &str, cx: &mut Context<Self>) {
        let raw = self
            .provider_ui
            .custom_model_input
            .read(cx)
            .text()
            .trim()
            .to_owned();
        if raw.is_empty() {
            return;
        }
        let list = self
            .store
            .data
            .settings
            .custom_models
            .entry(pid.to_owned())
            .or_default();
        if !list.iter().any(|m| m == &raw) {
            list.push(raw);
            self.store.mark_settings_dirty();
        }
        self.provider_ui
            .custom_model_input
            .update(cx, |i, cx| i.clear(cx));
        cx.notify();
    }

    pub fn remove_custom_model_for_provider(
        &mut self,
        pid: &str,
        model_id: &str,
        cx: &mut Context<Self>,
    ) {
        if let Some(list) = self.store.data.settings.custom_models.get_mut(pid) {
            list.retain(|m| m != model_id);
            if list.is_empty() {
                self.store.data.settings.custom_models.remove(pid);
            }
            self.store.mark_settings_dirty();
            cx.notify();
        }
    }

    pub fn add_api_connection_from_form(&mut self, cx: &mut Context<Self>) {
        let name = self
            .provider_ui
            .api_name_input
            .read(cx)
            .text()
            .trim()
            .to_owned();
        let base_url = self
            .provider_ui
            .api_url_input
            .read(cx)
            .text()
            .trim()
            .to_owned();
        let api_key = self
            .provider_ui
            .api_key_input
            .read(cx)
            .text()
            .trim()
            .to_owned();
        let models_raw = self
            .provider_ui
            .api_models_input
            .read(cx)
            .text()
            .trim()
            .to_owned();
        if name.is_empty() || base_url.is_empty() {
            self.set_toast_tone("Bitte Name und Basis-URL angeben.", ToastTone::Warn, cx);
            return;
        }
        let id = format!(
            "{}-{}",
            name.to_ascii_lowercase()
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
                .collect::<String>(),
            &Uuid::new_v4().to_string()[..6]
        );
        let models: Vec<String> = models_raw
            .split([',', '\n'])
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .collect();
        let conn = ApiConnection {
            id: id.clone(),
            name,
            base_url,
            models,
            enabled: true,
        };
        self.store.data.settings.api_connections.push(conn);
        self.store.mark_settings_dirty();
        self.provider_ui
            .api_name_input
            .update(cx, |i, cx| i.clear(cx));
        self.provider_ui
            .api_url_input
            .update(cx, |i, cx| i.clear(cx));
        self.provider_ui
            .api_key_input
            .update(cx, |i, cx| i.clear(cx));
        self.provider_ui
            .api_models_input
            .update(cx, |i, cx| i.clear(cx));

        if !api_key.is_empty() {
            self.save_api_key(&id, Some(api_key), cx);
        } else {
            self.adopt_settings_and_redetect_provider("api", cx);
        }
        self.set_toast_tone("API-Verbindung hinzugefügt.", ToastTone::Ok, cx);
    }

    pub fn remove_api_connection(&mut self, id: &str, cx: &mut Context<Self>) {
        self.store
            .data
            .settings
            .api_connections
            .retain(|c| c.id != id);
        self.provider_ui.api_key_status.remove(id);
        self.store.mark_settings_dirty();
        self.save_api_key(id, None, cx);
        self.adopt_settings_and_redetect_provider("api", cx);
        cx.notify();
    }

    pub fn save_api_key(&mut self, conn_id: &str, key: Option<String>, cx: &mut Context<Self>) {
        let id = conn_id.to_owned();
        let val = key.map_or(Value::Null, Value::String);
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = backend
                .call_async("api:key", &[Value::String(id.clone()), val])
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(_) => {
                    app.refresh_api_key_statuses(cx);
                    app.adopt_settings_and_redetect_provider("api", cx);
                }
                Err(err) => app.set_toast_tone(format!("API-Key: {err}"), ToastTone::Bad, cx),
            });
        })
        .detach();
    }

    pub fn refresh_api_key_statuses(&mut self, cx: &mut Context<Self>) {
        let ids: Vec<String> = self
            .store
            .data
            .settings
            .api_connections
            .iter()
            .map(|c| c.id.clone())
            .collect();
        for id in ids {
            let backend = Arc::clone(&self.backend);
            cx.spawn(async move |this, cx| {
                if let Ok(val) = backend
                    .call_async("api:has-key", &[Value::String(id.clone())])
                    .await
                {
                    let has = val.as_bool().unwrap_or(false);
                    let _ = this.update(cx, |app, cx| {
                        app.provider_ui.api_key_status.insert(id, has);
                        cx.notify();
                    });
                }
            })
            .detach();
        }
    }

    pub fn discover_api_servers(&mut self, cx: &mut Context<Self>) {
        self.provider_ui.api_busy = true;
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = backend.call_async("api:discover", &[]).await;
            let _ = this.update(cx, |app, cx| {
                app.provider_ui.api_busy = false;
                if let Ok(Value::Array(arr)) = res {
                    let count = arr.len();
                    app.provider_ui.api_discovered = arr;
                    app.set_toast_tone(
                        format!("{count} lokale API-Server gefunden."),
                        ToastTone::Info,
                        cx,
                    );
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn inspect_api_connection(&mut self, conn_id: &str, cx: &mut Context<Self>) {
        let Some(conn) = self
            .store
            .data
            .settings
            .api_connections
            .iter()
            .find(|c| c.id == conn_id)
            .cloned()
        else {
            return;
        };
        let Ok(payload) = serde_json::to_value(&conn) else {
            return;
        };
        let cid = conn_id.to_owned();
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = backend.call_async("api:inspect", &[payload]).await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(val) if val["ok"].as_bool().unwrap_or(false) => {
                    let models: Vec<String> = val["models"].as_array().map_or_default(|arr| {
                        arr.iter()
                            .filter_map(|m| {
                                m.as_str()
                                    .or_else(|| m["id"].as_str())
                                    .map(ToOwned::to_owned)
                            })
                            .collect()
                    });
                    let count = models.len();
                    if let Some(c) = app
                        .store
                        .data
                        .settings
                        .api_connections
                        .iter_mut()
                        .find(|c| c.id == cid)
                        && !models.is_empty()
                    {
                        c.models = models;
                        app.store.mark_settings_dirty();
                    }
                    app.adopt_settings_and_redetect_provider("api", cx);
                    app.set_toast_tone(
                        format!("Verbindung OK — {count} Modelle geladen."),
                        ToastTone::Ok,
                        cx,
                    );
                }
                Ok(val) => {
                    let err = val["error"].as_str().unwrap_or("Verbindung fehlgeschlagen");
                    app.set_toast_tone(err.to_owned(), ToastTone::Bad, cx);
                }
                Err(err) => app.set_toast_tone(format!("API-Test: {err}"), ToastTone::Bad, cx),
            });
        })
        .detach();
    }

    pub fn add_acp_agent_from_form(&mut self, cx: &mut Context<Self>) {
        let name = self
            .provider_ui
            .acp_name_input
            .read(cx)
            .text()
            .trim()
            .to_owned();
        let command = self
            .provider_ui
            .acp_cmd_input
            .read(cx)
            .text()
            .trim()
            .to_owned();
        let args_raw = self
            .provider_ui
            .acp_args_input
            .read(cx)
            .text()
            .trim()
            .to_owned();
        if name.is_empty() || command.is_empty() {
            self.set_toast_tone("Bitte Name und Befehl angeben.", ToastTone::Warn, cx);
            return;
        }
        let args: Vec<String> = args_raw.split_whitespace().map(ToOwned::to_owned).collect();
        self.add_acp_agent(name, command, args, cx);
        self.provider_ui
            .acp_name_input
            .update(cx, |i, cx| i.clear(cx));
        self.provider_ui
            .acp_cmd_input
            .update(cx, |i, cx| i.clear(cx));
        self.provider_ui
            .acp_args_input
            .update(cx, |i, cx| i.clear(cx));
    }

    pub fn add_acp_agent(
        &mut self,
        name: String,
        command: String,
        args: Vec<String>,
        cx: &mut Context<Self>,
    ) {
        let id = format!(
            "{}-{}",
            name.to_ascii_lowercase()
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
                .collect::<String>(),
            &Uuid::new_v4().to_string()[..6]
        );
        self.store.data.settings.acp_agents.push(AcpAgent {
            id,
            name,
            command,
            args,
        });
        self.store.mark_settings_dirty();
        self.adopt_settings_and_redetect_provider("acp", cx);
        self.set_toast_tone("ACP-Agent hinzugefügt.", ToastTone::Ok, cx);
    }

    pub fn remove_acp_agent(&mut self, id: &str, cx: &mut Context<Self>) {
        self.store.data.settings.acp_agents.retain(|a| a.id != id);
        self.store.mark_settings_dirty();
        self.adopt_settings_and_redetect_provider("acp", cx);
        cx.notify();
    }

    pub fn refresh_ollama_manage(&mut self, cx: &mut Context<Self>) {
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = backend.call_async("ollama:manage", &[]).await;
            let _ = this.update(cx, |app, cx| {
                if let Ok(val) = res {
                    app.provider_ui.ollama_running = val["running"].as_bool();
                    if let Some(arr) = val["models"].as_array() {
                        app.provider_ui.ollama_models = arr.clone();
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn ollama_service_control(&mut self, start: bool, cx: &mut Context<Self>) {
        let channel = if start { "ollama:start" } else { "ollama:stop" };
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = backend.call_async(channel, &[]).await;
            let _ = this.update(cx, |app, cx| {
                match res {
                    Ok(_) => {
                        app.set_toast_tone(
                            if start {
                                "Ollama gestartet."
                            } else {
                                "Ollama gestoppt."
                            },
                            ToastTone::Ok,
                            cx,
                        );
                    }
                    Err(err) => app.set_toast_tone(format!("Ollama: {err}"), ToastTone::Bad, cx),
                }
                app.refresh_ollama_manage(cx);
                app.detect_single_provider("ollama", true, cx);
            });
        })
        .detach();
    }

    pub fn ollama_pull_from_input(&mut self, cx: &mut Context<Self>) {
        let model = self
            .provider_ui
            .ollama_pull_input
            .read(cx)
            .text()
            .trim()
            .to_owned();
        if model.is_empty() {
            return;
        }
        self.provider_ui
            .ollama_pull_input
            .update(cx, |i, cx| i.clear(cx));
        let backend = Arc::clone(&self.backend);
        let m_owned = model.clone();
        self.ollama_pulls.insert(
            model.clone(),
            json!({ "model": model, "status": "Starte Pull …" }),
        );
        cx.spawn(async move |this, cx| {
            let res = backend
                .call_async("ollama:pull", &[Value::String(m_owned.clone())])
                .await;
            let _ = this.update(cx, |app, cx| {
                app.ollama_pulls.remove(&m_owned);
                match res {
                    Ok(_) => {
                        app.set_toast_tone(
                            format!("Ollama-Modell „{m_owned}“ geladen."),
                            ToastTone::Ok,
                            cx,
                        );
                        app.refresh_ollama_manage(cx);
                        app.detect_single_provider("ollama", true, cx);
                    }
                    Err(err) => {
                        app.set_toast_tone(format!("Pull-Fehler: {err}"), ToastTone::Bad, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn ollama_cancel_pull(&mut self, model: &str, cx: &mut Context<Self>) {
        let m = model.to_owned();
        self.ollama_pulls.remove(&m);
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |_this, _cx| {
            let _ = backend
                .call_async("ollama:cancel-pull", &[Value::String(m)])
                .await;
        })
        .detach();
        cx.notify();
    }

    pub fn ollama_model_action(&mut self, action: &str, model: &str, cx: &mut Context<Self>) {
        let act = action.to_owned();
        let m = model.to_owned();
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = backend
                .call_async(
                    "ollama:action",
                    &[Value::String(act.clone()), Value::String(m.clone())],
                )
                .await;
            let _ = this.update(cx, |app, cx| {
                app.provider_ui.ollama_confirm_delete = None;
                match res {
                    Ok(_) => {
                        app.set_toast_tone(format!("Ollama: {act} ({m}) OK."), ToastTone::Ok, cx);
                        app.refresh_ollama_manage(cx);
                        app.detect_single_provider("ollama", true, cx);
                    }
                    Err(err) => app.set_toast_tone(format!("Ollama: {err}"), ToastTone::Bad, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn refresh_local_runtime_info(&mut self, cx: &mut Context<Self>) {
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let rt = backend.call_async("models:runtime", &[]).await.ok();
            let res = backend.call_async("models:resources", &[]).await.ok();
            let _ = this.update(cx, |app, cx| {
                if let Some(v) = rt {
                    app.provider_ui.local_runtime_info = Some(v);
                }
                if let Some(v) = res {
                    app.provider_ui.local_resources = Some(v);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn refresh_sandbox_and_install_status(&mut self, cx: &mut Context<Self>) {
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            if let Ok(val) = backend.call_async("sandbox:status", &[]).await
                && let Some(obj) = val.as_object()
            {
                let map: HashMap<String, Value> =
                    obj.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
                let _ = this.update(cx, |app, cx| {
                    app.provider_ui.sandbox_statuses = map;
                    cx.notify();
                });
            }
            for &pid in crate::state::catalog::HOST_INSTALL_PROVIDERS {
                if let Ok(plan) = backend
                    .call_async("cli:install-plan", &[Value::String(pid.to_owned())])
                    .await
                {
                    let _ = this.update(cx, |app, cx| {
                        app.provider_ui
                            .host_install_plans
                            .insert(pid.to_owned(), plan);
                        cx.notify();
                    });
                }
            }
        })
        .detach();
    }

    pub fn run_host_cli_install(&mut self, pid: &str, cx: &mut Context<Self>) {
        let id = pid.to_owned();
        self.cli_install_progress.insert(
            id.clone(),
            json!({ "provider": id, "status": "Installiere …" }),
        );
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = backend
                .call_async("cli:install", &[Value::String(id.clone())])
                .await;
            let _ = this.update(cx, |app, cx| {
                app.cli_install_progress.remove(&id);
                match res {
                    Ok(v) if v["ok"].as_bool().unwrap_or(true) => {
                        app.set_toast_tone(
                            format!("{} installiert.", provider_meta(&id).name),
                            ToastTone::Ok,
                            cx,
                        );
                        app.detect_single_provider(&id, true, cx);
                    }
                    Ok(v) => {
                        let err = v["error"].as_str().unwrap_or("Installation fehlgeschlagen");
                        app.set_toast_tone(err.to_owned(), ToastTone::Bad, cx);
                    }
                    Err(err) => {
                        app.set_toast_tone(format!("Installation: {err}"), ToastTone::Bad, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn install_sandbox_provider(&mut self, pid: &str, cx: &mut Context<Self>) {
        let id = pid.to_owned();
        self.sandbox_progress.insert(
            id.clone(),
            json!({ "provider": id, "status": "Installiere Sandbox …" }),
        );
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = backend
                .call_async("sandbox:install", &[Value::String(id.clone())])
                .await;
            let _ = this.update(cx, |app, cx| {
                app.sandbox_progress.remove(&id);
                match res {
                    Ok(_) => {
                        app.set_toast_tone(
                            format!("Sandbox für {} bereit.", provider_meta(&id).name),
                            ToastTone::Ok,
                            cx,
                        );
                        app.refresh_sandbox_and_install_status(cx);
                        app.detect_single_provider(&id, true, cx);
                    }
                    Err(err) => app.set_toast_tone(format!("Sandbox: {err}"), ToastTone::Bad, cx),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn remove_sandbox_provider(&mut self, pid: &str, cx: &mut Context<Self>) {
        let id = pid.to_owned();
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = backend
                .call_async("sandbox:remove", &[Value::String(id.clone())])
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(_) => {
                    app.store.data.settings.sandboxed.remove(&id);
                    app.store.mark_settings_dirty();
                    app.set_toast_tone("Sandbox entfernt.", ToastTone::Info, cx);
                    app.refresh_sandbox_and_install_status(cx);
                    app.detect_single_provider(&id, true, cx);
                }
                Err(err) => app.set_toast_tone(format!("Sandbox: {err}"), ToastTone::Bad, cx),
            });
        })
        .detach();
    }

    pub fn open_sandbox_terminal(&mut self, pid: &str, cx: &mut Context<Self>) {
        let title = format!("Sandbox · {}", provider_meta(pid).name);
        self.open_provider_terminal_tab("sandbox", title, "sandbox:terminal", pid, false, cx);
    }

    pub fn sync_settings_to_backend(&mut self, cx: &mut Context<Self>) {
        let settings = self.store.data.settings.clone();
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |_this, _cx| {
            if let Ok(val) = serde_json::to_value(&settings) {
                let _ = backend
                    .call_async("store:adopt", &[json!({ "settings": val })])
                    .await;
            }
        })
        .detach();
    }

    pub fn refresh_docker_status(&mut self, cx: &mut Context<Self>) {
        let image = self
            .store
            .data
            .settings
            .agent_security
            .docker
            .image
            .clone()
            .filter(|v| !v.trim().is_empty());
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let args = match image {
                Some(img) => vec![Value::String(img)],
                None => Vec::new(),
            };
            if let Ok(val) = backend.call_async("docker:status", &args).await {
                let _ = this.update(cx, |app, cx| {
                    app.provider_ui.docker_status = Some(val);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn refresh_docker_auth_status(&mut self, cx: &mut Context<Self>) {
        let settings = self.store.data.settings.clone();
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            if let Ok(val) = serde_json::to_value(&settings) {
                let _ = backend
                    .call_async("store:adopt", &[json!({ "settings": val })])
                    .await;
            }
            if let Ok(val) = backend.call_async("docker:auth-status", &[]).await
                && let Some(map) = val.as_object()
            {
                let next: HashMap<String, Value> =
                    map.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
                let _ = this.update(cx, |app, cx| {
                    app.provider_ui.docker_auth_statuses = next;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn build_docker_agent_image(&mut self, cx: &mut Context<Self>) {
        let image = self
            .store
            .data
            .settings
            .agent_security
            .docker
            .image
            .clone()
            .filter(|v| !v.trim().is_empty());
        self.docker_progress.insert(
            "image".to_owned(),
            json!({ "target": "image", "text": "Baue Docker-Image …" }),
        );
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let args = match image {
                Some(img) => vec![Value::String(img)],
                None => Vec::new(),
            };
            let res = backend.call_async("docker:build-image", &args).await;
            let _ = this.update(cx, |app, cx| {
                app.docker_progress.remove("image");
                match res {
                    Ok(v) if v["ok"].as_bool().unwrap_or(false) => {
                        app.set_toast_tone(
                            "Quorum Agent Docker-Image erfolgreich gebaut.",
                            ToastTone::Ok,
                            cx,
                        );
                        app.refresh_docker_status(cx);
                    }
                    Ok(v) => {
                        let err = v["error"]
                            .as_str()
                            .unwrap_or("Docker-Image konnte nicht gebaut werden");
                        app.set_toast_tone(err.to_owned(), ToastTone::Bad, cx);
                    }
                    Err(err) => {
                        app.set_toast_tone(format!("Docker-Build: {err}"), ToastTone::Bad, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn install_docker_provider(&mut self, pid: &str, cx: &mut Context<Self>) {
        let id = pid.to_owned();
        let image = self
            .store
            .data
            .settings
            .agent_security
            .docker
            .image
            .clone()
            .filter(|v| !v.trim().is_empty());
        self.docker_progress.insert(
            id.clone(),
            json!({ "target": id, "text": "Installiere CLI im Docker-Home …" }),
        );
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let mut args = vec![Value::String(id.clone())];
            if let Some(img) = image {
                args.push(Value::String(img));
            }
            let res = backend.call_async("docker:install", &args).await;
            let _ = this.update(cx, |app, cx| {
                app.docker_progress.remove(&id);
                match res {
                    Ok(v) if v["ok"].as_bool().unwrap_or(false) => {
                        app.set_toast_tone(
                            format!("{} im Docker-Home bereit.", provider_meta(&id).name),
                            ToastTone::Ok,
                            cx,
                        );
                    }
                    Ok(v) => {
                        let err = v["error"].as_str().unwrap_or("Installation fehlgeschlagen");
                        app.set_toast_tone(err.to_owned(), ToastTone::Bad, cx);
                    }
                    Err(err) => {
                        app.set_toast_tone(format!("Docker-Install: {err}"), ToastTone::Bad, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn open_docker_terminal(&mut self, pid: &str, cx: &mut Context<Self>) {
        let title = format!("Docker · {}", provider_meta(pid).name);
        self.open_provider_terminal_tab("docker", title, "docker:terminal", pid, true, cx);
    }

    pub fn open_docker_login(&mut self, pid: &str, cx: &mut Context<Self>) {
        let title = format!("Docker Login · {}", provider_meta(pid).name);
        self.open_provider_terminal_tab("docker-login", title, "docker:login", pid, true, cx);
    }

    pub fn adopt_settings_and_redetect_provider(&mut self, pid: &str, cx: &mut Context<Self>) {
        let settings = self.store.data.settings.clone();
        let id = pid.to_owned();
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            if let Ok(val) = serde_json::to_value(&settings) {
                let _ = backend
                    .call_async("store:adopt", &[json!({ "settings": val })])
                    .await;
            }
            let _ = this.update(cx, |app, cx| {
                app.detect_single_provider(&id, true, cx);
            });
        })
        .detach();
    }

    pub fn reset_provider_defaults(&mut self, pid: &str, cx: &mut Context<Self>) {
        self.store.data.settings.provider_defaults.remove(pid);
        self.store.data.settings.binaries.remove(pid);
        if pid == "ollama" {
            self.store.data.settings.ollama.host = None;
        }
        self.store.mark_settings_dirty();
        self.sync_expanded_provider_inputs(cx);
        let name = provider_meta(pid).name;
        self.set_toast_tone(
            format!("Standardwerte für {name} zurückgesetzt."),
            ToastTone::Info,
            cx,
        );
    }

    pub fn refresh_usage(&mut self, cx: &mut Context<Self>) {
        if self.usage_loading {
            return;
        }
        self.usage_loading = true;
        self.usage_error = None;
        self.limits_last_tried
            .insert("codex".to_owned(), Instant::now());
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = backend.call_async("usage:scan", &[]).await;
            let _ = this.update(cx, |app, cx| {
                app.usage_loading = false;
                match res {
                    Ok(val) => match serde_json::from_value::<UsageReport>(val) {
                        Ok(report) => {
                            if report.codex_limits.is_some() {
                                app.store.codex_limits_at = now_ms();
                            }
                            app.store.usage_report = Some(report);
                            app.store.usage_report_rev = app.store.usage_report_rev.wrapping_add(1);
                            app.usage_error = None;
                            if app
                                .store
                                .active_session()
                                .is_some_and(|s| s.provider == "codex" && s.limit.is_some())
                            {
                                app.check_active_chat_limit(cx);
                            }
                        }
                        Err(err) => {
                            app.usage_error = Some(err.to_string());
                        }
                    },
                    Err(err) => {
                        app.usage_error = Some(err);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn refresh_cli_usage(&mut self, provider: &str, cx: &mut Context<Self>) {
        if !matches!(provider, "claude" | "antigravity" | "kimi") {
            return;
        }
        if !self.store.is_provider_enabled(provider) {
            return;
        }
        if self.store.cli_usage_busy.contains(provider) {
            return;
        }
        if let Some(status) = self.store.statuses.get(provider)
            && !status.installed
        {
            self.limits_last_tried
                .insert(provider.to_owned(), Instant::now());
            return;
        }
        self.store.cli_usage_busy.insert(provider.to_owned());
        self.limits_last_tried
            .insert(provider.to_owned(), Instant::now());

        let probe_id = format!("usage-probe-{}", Uuid::new_v4());
        let buf = Arc::new(Mutex::new(AnsiTerminalBuffer::new(120, 45, 0)));
        if let Ok(mut probes) = self.usage_probes.lock() {
            probes.insert(probe_id.clone(), Arc::clone(&buf));
        }

        let cwd = self.store.data.settings.default_cwd.clone();
        let cli_bin = self
            .store
            .data
            .settings
            .binaries
            .get(provider)
            .filter(|s| !s.trim().is_empty())
            .cloned()
            .or_else(|| {
                self.store
                    .statuses
                    .get(provider)
                    .and_then(|s| s.path.clone())
                    .filter(|s| !s.trim().is_empty())
            });
        let prov = provider.to_owned();
        let backend = Arc::clone(&self.backend);
        let probes_ref = Arc::clone(&self.usage_probes);
        let probe_id_cleanup = probe_id.clone();

        // Run blocking CLI/PTY probe on a dedicated OS thread instead of pinning a GPUI executor worker.
        let (done_tx, done_rx) = event_channel();
        let _ = std::thread::Builder::new()
            .name(format!("quorum-probe-{prov}"))
            .spawn(move || {
                let res = run_cli_usage_probe_blocking(
                    &backend,
                    probe_id,
                    prov,
                    cwd,
                    cli_bin.as_deref(),
                    &buf,
                );
                done_tx.send(res);
            });

        cx.spawn(async move |this, cx| {
            let Some(mut results) = done_rx.recv_batch().await else {
                return;
            };
            if let Ok(mut probes) = probes_ref.lock() {
                probes.remove(&probe_id_cleanup);
            }
            let Some(result) = results.pop() else {
                return;
            };
            let _ = this.update(cx, |app, cx| {
                let prov_key = result.provider.clone();
                app.store.cli_usage_busy.remove(&prov_key);
                app.limits_last_tried
                    .insert(prov_key.clone(), Instant::now());
                let merged = merge_known_meters(result, app.store.cli_usage.get(&prov_key));
                let had_ok = app.store.cli_usage.get(&prov_key).is_some_and(|c| c.ok);
                if merged.ok || !had_ok {
                    let updated_ok = merged.ok;
                    app.store.cli_usage.insert(prov_key.clone(), merged);
                    app.store.remote_rev = app.store.remote_rev.wrapping_add(1);
                    if updated_ok
                        && app
                            .store
                            .active_session()
                            .is_some_and(|s| s.provider == prov_key && s.limit.is_some())
                    {
                        app.check_active_chat_limit(cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn refresh_limits_if_stale(&mut self, provider: &str, cx: &mut Context<Self>) {
        if !self.store.is_provider_enabled(provider) {
            return;
        }
        let interval = match provider {
            "codex" => Duration::from_secs(30),
            "claude" | "antigravity" | "kimi" => Duration::from_secs(90),
            _ => return,
        };
        let stale = self
            .limits_last_tried
            .get(provider)
            .is_none_or(|t| t.elapsed() >= interval);
        if !stale {
            return;
        }
        self.refresh_limits_force(provider, cx);
    }

    pub fn refresh_limits_force(&mut self, provider: &str, cx: &mut Context<Self>) {
        match provider {
            "codex" => self.refresh_usage(cx),
            "claude" | "antigravity" | "kimi" => self.refresh_cli_usage(provider, cx),
            _ => {}
        }
    }

    pub fn set_update_channel(&mut self, channel: &str, cx: &mut Context<Self>) {
        if self.store.data.settings.update_channel == channel {
            return;
        }
        self.store.data.settings.update_channel = channel.to_owned();
        self.store.updater.channel = channel.to_owned();
        self.store.updater.status = "idle".to_owned();
        self.store.updater.error = None;
        self.store.updater.progress = None;
        self.store.mark_settings_dirty();
        let ch = channel.to_owned();
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = backend
                .call_async("update:setChannel", &[Value::String(ch)])
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(_) => app.check_updates(cx),
                Err(err) => {
                    app.store.updater.error = Some(err);
                    app.store.updater.status = "error".to_owned();
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    pub fn check_updates(&mut self, cx: &mut Context<Self>) {
        self.store.updater.status = "checking".to_owned();
        self.store.updater.error = None;
        let channel = self.store.data.settings.update_channel.clone();
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = backend
                .call_async("update:check", &[Value::String(channel)])
                .await;
            let _ = this.update(cx, |app, cx| {
                match res {
                    Ok(val) => {
                        app.store.updater.last_checked_at = Some(now_ms());
                        if let Some(status) = val["status"].as_str() {
                            app.store.updater.status = status.to_owned();
                        } else if app.store.updater.status == "checking" {
                            app.store.updater.status = "up-to-date".to_owned();
                        }
                        if let Some(ver) = val["latestVersion"].as_str() {
                            app.store.updater.latest_version = Some(ver.to_owned());
                        }
                        if let Some(notes) = val["notes"].as_str() {
                            app.store.updater.notes = Some(notes.to_owned());
                        }
                    }
                    Err(err) => {
                        app.store.updater.error = Some(err);
                        app.store.updater.status = "error".to_owned();
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn download_update(&mut self, cx: &mut Context<Self>) {
        self.store.updater.status = "downloading".to_owned();
        self.store.updater.error = None;
        self.store.updater.progress = Some(0.0);
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = backend.call_async("update:download", &[]).await;
            let _ = this.update(cx, |app, cx| {
                match res {
                    Ok(val) => {
                        if let Some(st) = val["status"].as_str() {
                            app.store.updater.status = st.to_owned();
                        }
                        if val["status"].as_str() == Some("ready") {
                            app.store.updater.progress = Some(100.0);
                            app.set_toast_tone(
                                "Update bereit zur Installation.",
                                ToastTone::Ok,
                                cx,
                            );
                        }
                    }
                    Err(err) => {
                        app.store.updater.error = Some(err.clone());
                        app.store.updater.status = "error".to_owned();
                        app.set_toast_tone(err, ToastTone::Bad, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn install_update(&mut self, cx: &mut Context<Self>) {
        self.store.updater.status = "installing".to_owned();
        cx.notify();
        let backend = Arc::clone(&self.backend);
        let lang = self.store.data.settings.language.clone();
        cx.spawn(async move |this, cx| {
            let res = backend
                .call_async("update:install", &[Value::String(lang)])
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(val) => {
                    if let Some(msg) = val["message"].as_str() {
                        app.set_toast_tone(msg.to_owned(), ToastTone::Info, cx);
                    }
                    if val["quitRequired"].as_bool() == Some(true) {
                        crate::shell::tray::quit_application(cx);
                        return;
                    }
                    if val["openedUrl"].as_str().is_some() {
                        app.store.updater.status = "available".to_owned();
                    }
                }
                Err(err) => {
                    app.store.updater.error = Some(err.clone());
                    app.store.updater.status = "error".to_owned();
                    app.set_toast_tone(err, ToastTone::Bad, cx);
                }
            });
        })
        .detach();
    }
}
