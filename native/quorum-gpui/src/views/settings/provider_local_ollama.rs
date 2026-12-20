use super::{field_caption, inline_toggle};
use crate::app::QuorumApp;
use crate::i18n::tr;
use crate::state::models::LocalRuntimeSettings;
use crate::state::store::Route;
use crate::theme::{em, with_alpha};
use crate::ui::icons::icon;
use crate::ui::primitives::{
    animated_progress_bar, badge, btn, btn_danger, btn_ghost, btn_primary, h_divider,
};
use gpui::{AnyElement, Context, FontWeight, SharedString, div, prelude::*};

pub(super) fn render_ollama_manage_section(
    app: &QuorumApp,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;
    let mode = app
        .store
        .data
        .settings
        .ollama
        .mode
        .as_deref()
        .unwrap_or("local");
    let running = app.provider_ui.ollama_running.unwrap_or(false);
    let models = app.provider_ui.ollama_models.clone();
    let pulls: Vec<(String, serde_json::Value)> = app
        .ollama_pulls
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let confirm_del = app.provider_ui.ollama_confirm_delete.clone();

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(em(12.0))
        .child(h_divider(theme))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(em(8.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(em(6.0))
                        .child(field_caption(theme, tr(lang, "Ollama-Verwaltung")))
                        .child(badge(
                            theme,
                            if running { "Läuft" } else { "Gestoppt" },
                            if running { theme.ok } else { theme.subtle },
                            if running {
                                theme.ok_soft
                            } else {
                                theme.overlay
                            },
                        )),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(em(5.0))
                        .children([("local", "Lokal"), ("api", "Remote-API")].into_iter().map(
                            |(mval, lbl)| {
                                let active = mode == mval;
                                btn(theme)
                                    .id(SharedString::from(format!("ollama-mode-{mval}")))
                                    .px(em(8.0))
                                    .py(em(3.0))
                                    .text_size(em(11.0))
                                    .bg(if active {
                                        theme.accent_soft
                                    } else {
                                        theme.surface
                                    })
                                    .border_color(if active { theme.accent } else { theme.border })
                                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                                        this.store.data.settings.ollama.mode =
                                            Some(mval.to_owned());
                                        this.store.mark_settings_dirty();
                                        this.adopt_settings_and_redetect_provider("ollama", cx);
                                        cx.notify();
                                    }))
                                    .child(lbl)
                            },
                        ))
                        .child(
                            btn(theme)
                                .id("ollama-svc-toggle")
                                .px(em(8.0))
                                .py(em(3.5))
                                .text_size(em(11.0))
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    this.ollama_service_control(!running, cx);
                                }))
                                .child(icon(
                                    if running { "square" } else { "play" },
                                    11.0,
                                    if running { theme.bad } else { theme.ok },
                                ))
                                .child(if running { "Stoppen" } else { "Starten" }),
                        )
                        .child(
                            btn_ghost(theme)
                                .id("ollama-manage-refresh")
                                .px(em(7.0))
                                .py(em(3.5))
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.refresh_ollama_manage(cx);
                                }))
                                .child(icon("refresh-cw", 11.5, theme.muted)),
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .gap(em(8.0))
                .child(
                    div()
                        .flex_1()
                        .child(app.provider_ui.ollama_pull_input.clone()),
                )
                .child(
                    btn_primary(theme)
                        .id("ollama-pull-btn")
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            this.ollama_pull_from_input(cx);
                        }))
                        .child(icon("download", 12.5, theme.accent_fg))
                        .child("Pull"),
                ),
        )
        .children(pulls.into_iter().map(|(m, prog)| {
            let status = prog["status"].as_str().unwrap_or("Lädt …").to_owned();
            let pct = prog["percent"].as_f64().unwrap_or(0.0) as f32;
            let m_cancel = m.clone();
            div()
                .w_full()
                .p(em(9.0))
                .rounded(theme.radius_sm)
                .bg(theme.accent_soft)
                .border_1()
                .border_color(with_alpha(theme.accent, 0.35))
                .flex()
                .flex_col()
                .gap(em(6.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(em(12.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.text)
                                .child(SharedString::from(format!("{m} · {status}"))),
                        )
                        .child(
                            btn_ghost(theme)
                                .id(SharedString::from(format!("ollama-cancel-{m}")))
                                .px(em(6.0))
                                .py(em(2.0))
                                .text_size(em(11.0))
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    this.ollama_cancel_pull(&m_cancel, cx);
                                }))
                                .child("Abbrechen"),
                        ),
                )
                .child(animated_progress_bar(
                    SharedString::from(format!("ollama-prog-{m}")),
                    theme,
                    pct.clamp(0.0, 100.0),
                    5.0,
                    theme.accent,
                ))
        }))
        .when(!models.is_empty(), |col| {
            col.child(div().flex().flex_col().gap(em(5.0)).children(
                models.into_iter().enumerate().map(|(i, m)| {
                    let name = m["name"]
                        .as_str()
                        .or_else(|| m["model"].as_str())
                        .unwrap_or("model")
                        .to_owned();
                    let loaded = m["loaded"].as_bool().unwrap_or(false);
                    let size_mb = m["size"].as_u64().map(|b| b / (1024 * 1024)).unwrap_or(0);
                    let size_lbl = if size_mb >= 1024 {
                        format!("{:.1} GB", size_mb as f64 / 1024.0)
                    } else if size_mb > 0 {
                        format!("{size_mb} MB")
                    } else {
                        String::new()
                    };
                    let confirming = confirm_del.as_deref() == Some(name.as_str());
                    let n_act = name.clone();
                    let n_del = name.clone();
                    div()
                        .px(em(10.0))
                        .py(em(6.5))
                        .rounded(theme.radius_sm)
                        .bg(theme.surface)
                        .border_1()
                        .border_color(theme.border)
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(em(8.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(em(6.0))
                                .min_w_0()
                                .child(
                                    div()
                                        .font_family("JetBrains Mono")
                                        .text_size(em(11.5))
                                        .text_color(theme.text)
                                        .truncate()
                                        .child(SharedString::from(name.clone())),
                                )
                                .when(!size_lbl.is_empty(), |r| {
                                    r.child(
                                        div()
                                            .text_size(em(10.5))
                                            .text_color(theme.subtle)
                                            .child(SharedString::from(size_lbl)),
                                    )
                                })
                                .when(loaded, |r| {
                                    r.child(badge(theme, "Geladen", theme.ok, theme.ok_soft))
                                }),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(em(4.0))
                                .child(
                                    btn(theme)
                                        .id(SharedString::from(format!("ollama-ld-{i}")))
                                        .px(em(7.0))
                                        .py(em(3.0))
                                        .text_size(em(11.0))
                                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                                            this.ollama_model_action(
                                                if loaded { "unload" } else { "load" },
                                                &n_act,
                                                cx,
                                            );
                                        }))
                                        .child(if loaded { "Entladen" } else { "Laden" }),
                                )
                                .child(if confirming {
                                    btn_danger(theme)
                                        .id(SharedString::from(format!("ollama-del-ok-{i}")))
                                        .px(em(7.0))
                                        .py(em(3.0))
                                        .text_size(em(11.0))
                                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                                            this.ollama_model_action("delete", &n_del, cx);
                                        }))
                                        .child("Wirklich löschen?")
                                        .into_any_element()
                                } else {
                                    btn_ghost(theme)
                                        .id(SharedString::from(format!("ollama-del-{i}")))
                                        .px(em(6.0))
                                        .py(em(3.0))
                                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                                            this.provider_ui.ollama_confirm_delete =
                                                Some(n_del.clone());
                                            cx.notify();
                                        }))
                                        .child(icon("trash-2", 11.5, theme.bad))
                                        .into_any_element()
                                }),
                        )
                }),
            ))
        })
        .into_any_element()
}

pub(super) fn render_local_runtime_section(
    app: &QuorumApp,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;
    let lr = app
        .store
        .data
        .settings
        .local_runtime
        .clone()
        .unwrap_or_default();
    let idle_min = lr.idle_minutes.unwrap_or(15);
    let vram_res = lr.vram_reserve_mb.unwrap_or(1024);
    let cpu_fallback = lr.cpu_fallback.unwrap_or(true);
    let res = app.provider_ui.local_resources.as_ref();

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(em(12.0))
        .child(h_divider(theme))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(field_caption(
                    theme,
                    tr(lang, "Lokale Modelle & llama.cpp Runtime"),
                ))
                .child(
                    div()
                        .flex()
                        .gap(em(6.0))
                        .child(
                            btn_ghost(theme)
                                .id("local-rt-refresh")
                                .px(em(7.0))
                                .py(em(3.5))
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.refresh_local_runtime_info(cx);
                                }))
                                .child(icon("refresh-cw", 11.5, theme.muted)),
                        )
                        .child(
                            btn(theme)
                                .id("local-open-models-view")
                                .px(em(8.0))
                                .py(em(3.5))
                                .text_size(em(11.0))
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.store.settings_tab = None;
                                    this.navigate(Route::Models, cx);
                                }))
                                .child(icon("box", 11.5, theme.accent))
                                .child("Modelle-Ansicht öffnen"),
                        ),
                ),
        )
        .when_some(res, |col, r| {
            let ram_tot = r["ramTotalMb"].as_f64().unwrap_or(0.0);
            let ram_used = r["ramUsedMb"].as_f64().unwrap_or(0.0);
            let vram_tot = r["vramTotalMb"].as_f64().unwrap_or(0.0);
            let vram_used = r["vramUsedMb"].as_f64().unwrap_or(0.0);
            let ram_pct = if ram_tot > 0.0 {
                ((ram_used / ram_tot) * 100.0).clamp(0.0, 100.0) as f32
            } else {
                0.0
            };
            let vram_pct = if vram_tot > 0.0 {
                ((vram_used / vram_tot) * 100.0).clamp(0.0, 100.0) as f32
            } else {
                0.0
            };
            col.child(
                div()
                    .p(em(10.0))
                    .rounded(theme.radius_sm)
                    .bg(theme.surface)
                    .border_1()
                    .border_color(theme.border)
                    .flex()
                    .flex_col()
                    .gap(em(8.0))
                    .when(ram_tot > 0.0, |c| {
                        c.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(em(3.0))
                                .child(
                                    div()
                                        .flex()
                                        .justify_between()
                                        .text_size(em(11.0))
                                        .text_color(theme.muted)
                                        .child("RAM")
                                        .child(SharedString::from(format!(
                                            "{:.1} / {:.1} GB",
                                            ram_used / 1024.0,
                                            ram_tot / 1024.0
                                        ))),
                                )
                                .child(animated_progress_bar(
                                    "local-ram-bar",
                                    theme,
                                    ram_pct,
                                    5.0,
                                    theme.accent,
                                )),
                        )
                    })
                    .when(vram_tot > 0.0, |c| {
                        c.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(em(3.0))
                                .child(
                                    div()
                                        .flex()
                                        .justify_between()
                                        .text_size(em(11.0))
                                        .text_color(theme.muted)
                                        .child("VRAM")
                                        .child(SharedString::from(format!(
                                            "{:.1} / {:.1} GB",
                                            vram_used / 1024.0,
                                            vram_tot / 1024.0
                                        ))),
                                )
                                .child(animated_progress_bar(
                                    "local-vram-bar",
                                    theme,
                                    vram_pct,
                                    5.0,
                                    theme.ok,
                                )),
                        )
                    }),
            )
        })
        .child(
            div()
                .flex()
                .items_center()
                .gap(em(8.0))
                .child(div().flex_1().child(app.provider_binary_input.clone()))
                .child(
                    btn(theme)
                        .id("local-pick-llama-bin")
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            this.pick_provider_binary("local", cx);
                        }))
                        .child(icon("folder", 12.5, theme.muted))
                        .child("llama-server …"),
                ),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(em(10.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(em(5.0))
                        .child(
                            div()
                                .text_size(em(11.5))
                                .text_color(theme.muted)
                                .child("Auto-Unload:"),
                        )
                        .children([5_u64, 15, 30, 60, 0].into_iter().map(|mins| {
                            let active = idle_min == mins;
                            let lbl = if mins == 0 {
                                "Nie".to_owned()
                            } else {
                                format!("{mins}m")
                            };
                            btn(theme)
                                .id(SharedString::from(format!("lr-idle-{mins}")))
                                .px(em(7.0))
                                .py(em(3.0))
                                .text_size(em(11.0))
                                .bg(if active {
                                    theme.accent_soft
                                } else {
                                    theme.surface
                                })
                                .border_color(if active { theme.accent } else { theme.border })
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    let entry = this
                                        .store
                                        .data
                                        .settings
                                        .local_runtime
                                        .get_or_insert_with(LocalRuntimeSettings::default);
                                    entry.idle_minutes = Some(mins);
                                    this.store.mark_settings_dirty();
                                    cx.notify();
                                }))
                                .child(SharedString::from(lbl))
                        })),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(em(5.0))
                        .child(
                            div()
                                .text_size(em(11.5))
                                .text_color(theme.muted)
                                .child("VRAM-Reserve:"),
                        )
                        .children([512_u64, 1024, 2048, 4096].into_iter().map(|mb| {
                            let active = vram_res == mb;
                            btn(theme)
                                .id(SharedString::from(format!("lr-vram-{mb}")))
                                .px(em(7.0))
                                .py(em(3.0))
                                .text_size(em(11.0))
                                .bg(if active {
                                    theme.accent_soft
                                } else {
                                    theme.surface
                                })
                                .border_color(if active { theme.accent } else { theme.border })
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    let entry = this
                                        .store
                                        .data
                                        .settings
                                        .local_runtime
                                        .get_or_insert_with(LocalRuntimeSettings::default);
                                    entry.vram_reserve_mb = Some(mb);
                                    this.store.mark_settings_dirty();
                                    cx.notify();
                                }))
                                .child(SharedString::from(format!("{mb} MB")))
                        })),
                ),
        )
        .child(inline_toggle(
            theme,
            "lr-cpu-fallback",
            "CPU-Fallback bei vollem VRAM",
            "Lagert Modellschichten automatisch in den RAM aus, falls VRAM nicht ausreicht.",
            cpu_fallback,
            false,
            cx.listener(move |this, _ev, _win, cx| {
                let entry = this
                    .store
                    .data
                    .settings
                    .local_runtime
                    .get_or_insert_with(LocalRuntimeSettings::default);
                entry.cpu_fallback = Some(!cpu_fallback);
                this.store.mark_settings_dirty();
                cx.notify();
            }),
        ))
        .into_any_element()
}
