use super::QuorumApp;
use crate::i18n::Lang;
use crate::state::{
    catalog::{PROVIDER_ORDER, default_options_for_provider, ordered_providers, provider_meta},
    models::{ProviderOptions, ProviderStatus, UsageReport},
    queue::event_channel,
    store::{SettingsTab, ToastTone, now_ms},
    usage::{merge_known_meters, run_cli_usage_probe_blocking},
};
use crate::theme::{Theme, ThemeMode};
use crate::ui::ansi::AnsiTerminalBuffer;
use gpui::Context;
use serde_json::Value;
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use uuid::Uuid;

impl QuorumApp {
    pub fn detect_providers(&mut self, cx: &mut Context<Self>) {
        self.providers_detecting = PROVIDER_ORDER.len();
        cx.notify();
        for pid in PROVIDER_ORDER {
            let backend = Arc::clone(&self.backend);
            let id = pid.to_owned();
            cx.spawn(async move |this, cx| {
                let res = cx
                    .background_executor()
                    .spawn(async move {
                        let val = backend.call("provider:status", &[Value::String(id.clone())])?;
                        let st = serde_json::from_value::<ProviderStatus>(val)
                            .map_err(|e| e.to_string())?;
                        Ok::<(String, ProviderStatus), String>((id, st))
                    })
                    .await;
                let _ = this.update(cx, |app, cx| {
                    app.providers_detecting = app.providers_detecting.saturating_sub(1);
                    if let Ok((id, st)) = res {
                        let installed = st.installed;
                        app.store.statuses.insert(id.clone(), st);
                        app.store.remote_rev = app.store.remote_rev.wrapping_add(1);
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
        if tab == SettingsTab::Terminal && self.store.terminal_shells.is_empty() {
            self.refresh_terminal_shells(cx);
        }
        if tab == SettingsTab::Remote {
            self.refresh_remote_host(cx);
        }
        cx.notify();
    }

    pub fn set_theme_mode(&mut self, mode: &str, cx: &mut Context<Self>) {
        self.store.data.settings.theme = mode.to_owned();
        self.store.mark_settings_dirty();
        let tm = if mode == "light" {
            ThemeMode::Light
        } else {
            ThemeMode::Dark
        };
        self.theme = Theme::build(tm, &self.store.data.settings.accent);
        self.propagate_theme_to_inputs(cx);
        cx.notify();
    }

    pub fn set_accent(&mut self, hex: &str, cx: &mut Context<Self>) {
        self.store.data.settings.accent = hex.to_owned();
        self.store.mark_settings_dirty();
        self.theme = Theme::build(self.theme.mode, hex);
        self.propagate_theme_to_inputs(cx);
        cx.notify();
    }

    pub fn set_language(&mut self, lang: Lang, cx: &mut Context<Self>) {
        self.lang = lang;
        self.store.data.settings.language = lang.code().to_owned();
        self.store.mark_settings_dirty();
        cx.notify();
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
        if let Some(pos) = list.iter().position(|p| p == pid) {
            list.remove(pos);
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
        }
        self.store.mark_settings_dirty();
        cx.notify();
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
        self.sync_expanded_provider_inputs(cx);
        cx.notify();
    }

    pub fn open_provider_settings(&mut self, pid: &str, cx: &mut Context<Self>) {
        self.open_settings(SettingsTab::Providers, cx);
        self.expanded_settings_provider = Some(pid.to_owned());
        self.sync_expanded_provider_inputs(cx);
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
        let bin = self
            .store
            .data
            .settings
            .binaries
            .get(&pid)
            .cloned()
            .unwrap_or_default();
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

    pub fn set_provider_binary_path(&mut self, pid: &str, path: String, cx: &mut Context<Self>) {
        let trimmed = path.trim();
        let current = self
            .store
            .data
            .settings
            .binaries
            .get(pid)
            .map(String::as_str)
            .unwrap_or("");
        if current == trimmed {
            return;
        }
        if trimmed.is_empty() {
            self.store.data.settings.binaries.remove(pid);
        } else {
            self.store
                .data
                .settings
                .binaries
                .insert(pid.to_owned(), trimmed.to_owned());
        }
        self.store.mark_settings_dirty();
        cx.notify();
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
            let res = cx
                .background_executor()
                .spawn(async move { backend.call("usage:scan", &[]) })
                .await;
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
        let prov = provider.to_owned();
        let backend = Arc::clone(&self.backend);
        let probes_ref = Arc::clone(&self.usage_probes);
        let probe_id_cleanup = probe_id.clone();

        // Run blocking PTY probe on a dedicated OS thread instead of pinning a GPUI executor worker.
        let (done_tx, done_rx) = event_channel();
        let _ = std::thread::Builder::new()
            .name(format!("quorum-probe-{prov}"))
            .spawn(move || {
                let res = run_cli_usage_probe_blocking(backend, probe_id, prov, cwd, buf);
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
                    app.store.cli_usage.insert(prov_key, merged);
                    app.store.remote_rev = app.store.remote_rev.wrapping_add(1);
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
            let res = cx
                .background_executor()
                .spawn(async move { backend.call("update:setChannel", &[Value::String(ch)]) })
                .await;
            if let Err(err) = res {
                let _ = this.update(cx, |app, cx| {
                    app.store.updater.error = Some(err);
                    app.store.updater.status = "error".to_owned();
                    cx.notify();
                });
            }
        })
        .detach();
        cx.notify();
    }

    pub fn check_updates(&mut self, cx: &mut Context<Self>) {
        self.store.updater.status = "checking".to_owned();
        self.store.updater.error = None;
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { backend.call("update:check", &[]) })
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
            let res = cx
                .background_executor()
                .spawn(async move { backend.call("update:download", &[]) })
                .await;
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
        let backend = Arc::clone(&self.backend);
        let lang = self.store.data.settings.language.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { backend.call("update:install", &[Value::String(lang)]) })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(val) => {
                    if let Some(msg) = val["message"].as_str() {
                        app.set_toast_tone(msg.to_owned(), ToastTone::Info, cx);
                    }
                    if val["quitRequired"].as_bool() == Some(true) {
                        app.flush_profile_on_close();
                        cx.quit();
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
