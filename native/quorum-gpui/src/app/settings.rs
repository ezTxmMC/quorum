use super::QuorumApp;
use crate::i18n::Lang;
use crate::state::{
    catalog::{PROVIDER_ORDER, ordered_providers},
    models::{ProviderStatus, UsageReport},
    store::{SettingsTab, now_ms},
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
                if let Ok((id, st)) = res {
                    let _ = this.update(cx, |app, cx| {
                        let installed = st.installed;
                        app.store.statuses.insert(id.clone(), st);
                        if installed && app.store.settings_tab == Some(SettingsTab::Usage) {
                            app.refresh_limits_if_stale(&id, cx);
                        }
                        cx.notify();
                    });
                }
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
        self.store.dirty_profile = true;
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
        self.store.dirty_profile = true;
        self.theme = Theme::build(self.theme.mode, hex);
        self.propagate_theme_to_inputs(cx);
        cx.notify();
    }

    pub fn set_language(&mut self, lang: Lang, cx: &mut Context<Self>) {
        self.lang = lang;
        self.store.data.settings.language = lang.code().to_owned();
        self.store.dirty_profile = true;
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
        self.store.dirty_profile = true;
        cx.notify();
    }

    pub fn toggle_provider_enabled(&mut self, pid: &str, cx: &mut Context<Self>) {
        let list = &mut self.store.data.settings.disabled_providers;
        if let Some(pos) = list.iter().position(|p| p == pid) {
            list.remove(pos);
        } else {
            list.push(pid.to_owned());
        }
        self.store.dirty_profile = true;
        cx.notify();
    }

    pub fn refresh_usage(&mut self, cx: &mut Context<Self>) {
        if self.usage_loading {
            return;
        }
        self.usage_loading = true;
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
                if let Ok(val) = res
                    && let Ok(report) = serde_json::from_value::<UsageReport>(val)
                {
                    if report.codex_limits.is_some() {
                        app.store.codex_limits_at = now_ms();
                    }
                    app.store.usage_report = Some(report);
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
        if self.store.cli_usage_busy.contains(provider) {
            return;
        }
        let Some(status) = self.store.statuses.get(provider) else {
            return;
        };
        if !status.installed {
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

        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    run_cli_usage_probe_blocking(backend, probe_id, prov.clone(), cwd, buf)
                })
                .await;
            if let Ok(mut probes) = probes_ref.lock() {
                probes.remove(&probe_id_cleanup);
            }
            let _ = this.update(cx, |app, cx| {
                let prov_key = result.provider.clone();
                app.store.cli_usage_busy.remove(&prov_key);
                app.limits_last_tried
                    .insert(prov_key.clone(), Instant::now());
                let merged = merge_known_meters(result, app.store.cli_usage.get(&prov_key));
                let had_ok = app.store.cli_usage.get(&prov_key).is_some_and(|c| c.ok);
                if merged.ok || !had_ok {
                    app.store.cli_usage.insert(prov_key, merged);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn refresh_limits_if_stale(&mut self, provider: &str, cx: &mut Context<Self>) {
        let interval = match provider {
            "codex" => Duration::from_secs(10),
            "claude" | "antigravity" | "kimi" => Duration::from_secs(60),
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
        self.store.mark_dirty();
        let ch = channel.to_owned();
        let backend = Arc::clone(&self.backend);
        std::thread::spawn(move || {
            let _ = backend.call("update:setChannel", &[Value::String(ch)]);
        });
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
        let backend = Arc::clone(&self.backend);
        std::thread::spawn(move || {
            let _ = backend.call("update:download", &[]);
        });
        self.store.updater.status = "downloading".to_owned();
        cx.notify();
    }

    pub fn install_update(&mut self, _cx: &mut Context<Self>) {
        let backend = Arc::clone(&self.backend);
        std::thread::spawn(move || {
            let _ = backend.call("update:install", &[]);
        });
    }
}
