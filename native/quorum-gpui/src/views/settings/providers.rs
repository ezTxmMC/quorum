use super::provider_api_acp::{render_acp_agents_section, render_api_connections_section};
use super::provider_local_ollama::{render_local_runtime_section, render_ollama_manage_section};
use super::provider_sandbox::render_host_install_and_sandbox_section;
use super::{field_caption, inline_toggle, tab_header};
use crate::app::QuorumApp;
use crate::i18n::tr;
use crate::state::catalog::{
    all_models_for_provider, all_models_for_provider_with_images, apply_mode_patch,
    canonical_model, current_mode_id, default_options_for_provider, effort_label, is_model_hidden,
    model_display_label, model_efforts, modes_for_provider, ordered_providers, provider_meta,
};
use crate::state::models::ProviderOptions;
use crate::theme::{Theme, em, with_alpha};
use crate::ui::brand::provider_mark;
use crate::ui::icons::icon;
use crate::ui::motion::{chevron_indicator, spinning_icon};
use crate::ui::primitives::{
    badge, btn, btn_ghost, h_divider, icon_btn, simple_tooltip, toggle_switch_animated,
};
use gpui::{AnyElement, Context, FontWeight, SharedString, div, prelude::*};

pub(super) fn render_providers_tab(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;
    let order = ordered_providers(&app.store.data.settings.provider_order);
    let disabled = &app.store.data.settings.disabled_providers;
    let enabled_cnt = order
        .iter()
        .filter(|&&p| !disabled.iter().any(|d| d == p))
        .count();
    let ready_cnt = order
        .iter()
        .filter(|&&p| {
            !disabled.iter().any(|d| d == p)
                && app.store.statuses.get(p).is_some_and(|s| s.installed)
        })
        .count();
    let has_custom_order = !app.store.data.settings.provider_order.is_empty();

    div()
        .flex()
        .flex_col()
        .gap(em(12.0))
        .child(
            div()
                .flex()
                .items_start()
                .justify_between()
                .gap(em(12.0))
                .child(tab_header(
                    theme,
                    tr(lang, "Anbieter"),
                    tr(
                        lang,
                        "Reihenfolge festlegen, Anbieter aktivieren und individuelle Standards konfigurieren.",
                    ),
                ))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(em(6.0))
                        .child(badge(
                            theme,
                            format!("{ready_cnt}/{enabled_cnt} aktiv"),
                            theme.accent,
                            theme.accent_soft,
                        ))
                        .when(has_custom_order, |row| {
                            row.child(
                                btn_ghost(theme)
                                    .id("set-prov-reset-order")
                                    .px(em(8.0))
                                    .py(em(4.0))
                                    .text_size(em(11.5))
                                    .on_click(cx.listener(|this, _ev, _win, cx| {
                                        this.reset_provider_order(cx);
                                    }))
                                    .child(icon("rotate-ccw", 12.0, theme.muted))
                                    .child("Reihenfolge zurücksetzen"),
                            )
                        })
                        .child(
                            btn(theme)
                                .id("set-prov-redetect")
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.detect_providers_force(cx);
                                }))
                                .child(if app.providers_detecting > 0 {
                                    spinning_icon(
                                        "prov-refresh-spin",
                                        "refresh-cw",
                                        13.0,
                                        theme.muted,
                                    )
                                    .into_any_element()
                                } else {
                                    icon("refresh-cw", 13.0, theme.muted)
                                })
                                .child(if app.providers_detecting > 0 {
                                    tr(lang, "Prüft …")
                                } else {
                                    "Anbieter prüfen"
                                }),
                        ),
                ),
        )
        .children(order.iter().enumerate().map(|(idx, &pid)| {
            render_provider_card(app, pid, idx, order.len(), disabled, cx)
        }))
        .into_any_element()
}

fn render_provider_card(
    app: &QuorumApp,
    pid: &'static str,
    idx: usize,
    total: usize,
    disabled: &[String],
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;
    let meta = provider_meta(pid);
    let is_disabled = disabled.iter().any(|d| d == pid);
    let status = app.store.statuses.get(pid);
    let installed = status.is_some_and(|s| s.installed);
    let version_text = status
        .and_then(|s| s.version.as_deref())
        .filter(|v| !v.is_empty())
        .map(|v| {
            if v.starts_with(|c: char| c.is_ascii_digit()) {
                format!("v{v}")
            } else {
                v.to_owned()
            }
        })
        .unwrap_or_else(|| "–".to_owned());

    let expanded = app.expanded_settings_provider.as_deref() == Some(pid);
    let customized = is_provider_customized(app, pid);
    let is_default = app.store.data.settings.default_provider == pid;
    let configured_model = app
        .store
        .data
        .settings
        .provider_defaults
        .get(pid)
        .and_then(|o| o.model.as_deref())
        .filter(|m| !m.trim().is_empty())
        .map(|m| {
            let canon = canonical_model(pid, m);
            all_models_for_provider(
                pid,
                &app.store.statuses,
                app.store
                    .data
                    .settings
                    .custom_models
                    .get(pid)
                    .map(Vec::as_slice),
            )
            .into_iter()
            .find(|info| info.id == m || canonical_model(pid, &info.id) == canon)
            .map(|info| model_display_label(&info))
            .unwrap_or_else(|| m.to_owned())
        });

    let subtitle = match configured_model {
        Some(label) => format!("{} · {} · {}", meta.vendor, version_text, label),
        None => format!("{} · {}", meta.vendor, version_text),
    };

    let pid_toggle = pid.to_owned();
    let pid_up = pid.to_owned();
    let pid_down = pid.to_owned();
    let pid_def = pid.to_owned();
    let pid_expand = pid.to_owned();
    let pid_expand_row = pid.to_owned();

    div()
        .w_full()
        .rounded(theme.radius_lg)
        .bg(with_alpha(theme.surface, 0.55))
        .border_1()
        .border_color(if expanded {
            with_alpha(theme.accent, 0.45)
        } else {
            theme.border
        })
        .when(is_disabled, |d| d.opacity(0.6))
        .flex()
        .flex_col()
        .child(
            div()
                .w_full()
                .px(em(14.0))
                .py(em(10.0))
                .flex()
                .items_center()
                .justify_between()
                .gap(em(10.0))
                .child(
                    div()
                        .id(SharedString::from(format!("prov-head-{pid}")))
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(em(10.0))
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                            this.toggle_provider_settings_panel(&pid_expand_row, cx);
                        }))
                        .child(provider_mark(pid, 16.0))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .min_w_0()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(em(6.0))
                                        .child(
                                            div()
                                                .text_size(em(13.0))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(theme.text)
                                                .child(meta.name),
                                        )
                                        .child(badge(
                                            theme,
                                            if installed {
                                                tr(lang, "Bereit")
                                            } else {
                                                tr(lang, "Fehlt")
                                            },
                                            if installed { theme.ok } else { theme.subtle },
                                            if installed {
                                                theme.ok_soft
                                            } else {
                                                theme.overlay
                                            },
                                        ))
                                        .when(customized, |row| {
                                            row.child(badge(
                                                theme,
                                                tr(lang, "Angepasst"),
                                                theme.accent,
                                                theme.accent_soft,
                                            ))
                                        }),
                                )
                                .child(
                                    div()
                                        .text_size(em(11.0))
                                        .text_color(theme.subtle)
                                        .truncate()
                                        .child(SharedString::from(subtitle)),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(em(4.0))
                        .flex_shrink_0()
                        .child(
                            btn_ghost(theme)
                                .id(SharedString::from(format!("prov-def-{pid}")))
                                .bg(if is_default {
                                    theme.accent_soft
                                } else {
                                    gpui::transparent_black()
                                })
                                .text_color(if is_default {
                                    theme.accent
                                } else {
                                    theme.subtle
                                })
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    this.store
                                        .data
                                        .settings
                                        .disabled_providers
                                        .retain(|d| d != &pid_def);
                                    this.store.data.settings.default_provider = pid_def.clone();
                                    this.store.mark_settings_dirty();
                                    this.detect_single_provider(&pid_def, true, cx);
                                    cx.notify();
                                }))
                                .child("Standard"),
                        )
                        .child(
                            btn_ghost(theme)
                                .id(SharedString::from(format!("prov-cfg-{pid}")))
                                .px(em(7.0))
                                .gap(em(4.0))
                                .tooltip(simple_tooltip(
                                    *theme,
                                    tr(lang, "Anbieter-Einstellungen"),
                                    None,
                                ))
                                .bg(if expanded {
                                    theme.active
                                } else {
                                    gpui::transparent_black()
                                })
                                .text_color(if expanded { theme.text } else { theme.muted })
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    this.toggle_provider_settings_panel(&pid_expand, cx);
                                }))
                                .child(icon(
                                    "sliders-horizontal",
                                    12.5,
                                    if expanded { theme.accent } else { theme.muted },
                                ))
                                .child(chevron_indicator(expanded, theme.subtle)),
                        )
                        .when(idx > 0, |d| {
                            d.child(
                                icon_btn(theme, 26.0)
                                    .id(SharedString::from(format!("prov-up-{pid}")))
                                    .tooltip(simple_tooltip(*theme, tr(lang, "Nach oben"), None))
                                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                                        this.move_provider(&pid_up, -1, cx);
                                    }))
                                    .child(icon("arrow-up", 13.0, theme.muted)),
                            )
                        })
                        .when(idx + 1 < total, |d| {
                            d.child(
                                icon_btn(theme, 26.0)
                                    .id(SharedString::from(format!("prov-dn-{pid}")))
                                    .tooltip(simple_tooltip(*theme, tr(lang, "Nach unten"), None))
                                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                                        this.move_provider(&pid_down, 1, cx);
                                    }))
                                    .child(icon("arrow-down", 13.0, theme.muted)),
                            )
                        })
                        .child(
                            div()
                                .id(SharedString::from(format!("prov-en-{pid}")))
                                .ml(em(4.0))
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    this.toggle_provider_enabled(&pid_toggle, cx);
                                }))
                                .child(toggle_switch_animated(
                                    SharedString::from(format!("prov-switch-{pid}")),
                                    theme,
                                    !is_disabled,
                                    false,
                                )),
                        ),
                ),
        )
        .when(expanded, |card| {
            card.child(h_divider(theme))
                .child(render_provider_config_body(app, pid, customized, cx))
        })
        .into_any_element()
}

fn render_provider_config_body(
    app: &QuorumApp,
    pid: &'static str,
    customized: bool,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;
    let meta = provider_meta(pid);
    let settings = &app.store.data.settings;
    let opts = effective_provider_defaults(settings, pid);
    let show_older = settings.show_older_models.unwrap_or(false);
    let hidden = settings.hidden_models.get(pid);

    let selected_model_canon = opts
        .model
        .as_deref()
        .filter(|m| !m.trim().is_empty())
        .map(|m| canonical_model(pid, m));
    let models: Vec<_> = all_models_for_provider(
        pid,
        &app.store.statuses,
        settings.custom_models.get(pid).map(Vec::as_slice),
    )
    .into_iter()
    .filter(|m| m.image_engine.is_none())
    .filter(|m| {
        let canon = canonical_model(pid, &m.id);
        let is_selected = selected_model_canon.as_deref() == Some(canon.as_str());
        if is_selected {
            return true;
        }
        (show_older || !m.legacy.unwrap_or(false))
            && !hidden.is_some_and(|list| list.iter().any(|h| h == &m.id || h == &canon))
    })
    .collect();
    let active_model_info = selected_model_canon
        .as_deref()
        .and_then(|cid| {
            models
                .iter()
                .find(|m| canonical_model(pid, &m.id) == cid || m.id == cid)
        })
        .or_else(|| models.first());

    let efforts = model_efforts(pid, active_model_info);
    let speed_tiers = active_model_info
        .map(|m| m.speed_tiers.clone())
        .unwrap_or_default();
    let modes = modes_for_provider(pid);
    let active_mode = current_mode_id(pid, &opts);
    let text_only = matches!(pid, "ollama" | "local" | "api");
    let is_cli_provider = matches!(
        pid,
        "claude" | "codex" | "antigravity" | "kimi" | "opencode"
    );
    let status_err = app
        .store
        .statuses
        .get(pid)
        .and_then(|s| s.error.clone())
        .filter(|e| !e.trim().is_empty());
    let active_chat_mode = opts.chat_mode.as_deref().unwrap_or("coding");
    let ultracode_on = opts.ultracode.unwrap_or(false);

    let pid_auto_model = pid.to_owned();
    let pid_auto_eff = pid.to_owned();
    let pid_std_speed = pid.to_owned();
    let pid_ultra = pid.to_owned();
    let pid_reset = pid.to_owned();

    div()
        .w_full()
        .p(em(14.0))
        .bg(with_alpha(theme.base, 0.28))
        .rounded_b(theme.radius_lg)
        .flex()
        .flex_col()
        .gap(em(14.0))
        .when_some(status_err, |col, err| {
            col.child(
                div()
                    .px(em(10.0))
                    .py(em(7.0))
                    .rounded(theme.radius_sm)
                    .bg(theme.bad_soft)
                    .border_1()
                    .border_color(with_alpha(theme.bad, 0.35))
                    .text_size(em(11.5))
                    .text_color(theme.bad)
                    .child(SharedString::from(err)),
            )
        })
        .when(!models.is_empty(), |col| {
            col.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(em(6.0))
                    .child(field_caption(theme, tr(lang, "Standard-Modell")))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(em(6.0))
                            .child(
                                option_chip(
                                    theme,
                                    format!("pcfg-model-auto-{pid}"),
                                    tr(lang, "Automatisch"),
                                    selected_model_canon.is_none(),
                                    false,
                                )
                                .on_click(cx.listener(
                                    move |this, _ev, _win, cx| {
                                        this.update_provider_default(
                                            &pid_auto_model,
                                            |o| {
                                                o.model = None;
                                                o.speed = None;
                                            },
                                            cx,
                                        );
                                    },
                                )),
                            )
                            .children(models.iter().map(|m| {
                                let canon = canonical_model(pid, &m.id);
                                let selected = selected_model_canon.as_deref()
                                    == Some(canon.as_str());
                                let pid_m = pid.to_owned();
                                let mid_set = canon.clone();
                                let allowed_eff = model_efforts(pid, Some(m));
                                let allowed_spd: Vec<String> =
                                    m.speed_tiers.iter().map(|t| t.id.clone()).collect();
                                option_chip(
                                    theme,
                                    format!("pcfg-model-{pid}-{}", m.id),
                                    model_display_label(m),
                                    selected,
                                    false,
                                )
                                .on_click(cx.listener(
                                    move |this, _ev, _win, cx| {
                                        let next_model = mid_set.clone();
                                        let effs = allowed_eff.clone();
                                        let spds = allowed_spd.clone();
                                        this.update_provider_default(
                                            &pid_m,
                                            move |o| {
                                                o.model = Some(next_model);
                                                if let Some(ref e) = o.effort
                                                    && !effs.iter().any(|x| x == e)
                                                {
                                                    o.effort = None;
                                                }
                                                if let Some(ref s) = o.speed
                                                    && !spds.iter().any(|x| x == s)
                                                {
                                                    o.speed = None;
                                                }
                                            },
                                            cx,
                                        );
                                    },
                                ))
                            })),
                    ),
            )
        })
        .when(!text_only, |col| {
            col.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(em(6.0))
                    .child(field_caption(theme, tr(lang, "Standard-Chat-Modus")))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(em(6.0))
                            .children([("coding", "Coding"), ("text", "Text")].into_iter().map(
                                |(mode_val, label)| {
                                    let pid_cm = pid.to_owned();
                                    let selected = active_chat_mode == mode_val;
                                    option_chip(
                                        theme,
                                        format!("pcfg-cm-{pid}-{mode_val}"),
                                        label,
                                        selected,
                                        false,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _ev, _win, cx| {
                                            this.update_provider_default(
                                                &pid_cm,
                                                |o| o.chat_mode = Some(mode_val.to_owned()),
                                                cx,
                                            );
                                        },
                                    ))
                                },
                            )),
                    ),
            )
        })
        .when(!modes.is_empty(), |col| {
            col.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(em(6.0))
                    .child(field_caption(theme, tr(lang, "Standard-Berechtigungsmodus")))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(em(6.0))
                            .children(modes.iter().map(|choice| {
                                let pid_pm = pid.to_owned();
                                let mode_id = choice.id;
                                let selected = active_mode == mode_id;
                                let danger = mode_id == "full";
                                option_chip(
                                    theme,
                                    format!("pcfg-perm-{pid}-{mode_id}"),
                                    choice.label,
                                    selected,
                                    danger,
                                )
                                .tooltip(simple_tooltip(*theme, choice.hint, None))
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    this.update_provider_default(
                                        &pid_pm,
                                        |o| apply_mode_patch(&pid_pm, mode_id, o),
                                        cx,
                                    );
                                }))
                            })),
                    ),
            )
        })
        .when(!efforts.is_empty(), |col| {
            col.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(em(6.0))
                    .child(field_caption(theme, tr(lang, "Standard-Denktiefe")))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(em(6.0))
                            .child(
                                option_chip(
                                    theme,
                                    format!("pcfg-eff-auto-{pid}"),
                                    "Auto",
                                    opts.effort.is_none(),
                                    false,
                                )
                                .on_click(cx.listener(
                                    move |this, _ev, _win, cx| {
                                        this.update_provider_default(
                                            &pid_auto_eff,
                                            |o| o.effort = None,
                                            cx,
                                        );
                                    },
                                )),
                            )
                            .children(efforts.into_iter().map(|eff| {
                                let pid_e = pid.to_owned();
                                let selected = opts.effort.as_deref() == Some(eff.as_str());
                                let label = effort_label(pid, &eff);
                                let eff_set = eff.clone();
                                option_chip(
                                    theme,
                                    format!("pcfg-eff-{pid}-{eff}"),
                                    label,
                                    selected,
                                    false,
                                )
                                .on_click(cx.listener(
                                    move |this, _ev, _win, cx| {
                                        let next = eff_set.clone();
                                        this.update_provider_default(
                                            &pid_e,
                                            move |o| o.effort = Some(next),
                                            cx,
                                        );
                                    },
                                ))
                            })),
                    ),
            )
        })
        .when(!speed_tiers.is_empty(), |col| {
            col.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(em(6.0))
                    .child(field_caption(theme, tr(lang, "Geschwindigkeit")))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(em(6.0))
                            .child(
                                option_chip(
                                    theme,
                                    format!("pcfg-spd-std-{pid}"),
                                    "Standard",
                                    opts.speed.is_none(),
                                    false,
                                )
                                .on_click(cx.listener(
                                    move |this, _ev, _win, cx| {
                                        this.update_provider_default(
                                            &pid_std_speed,
                                            |o| o.speed = None,
                                            cx,
                                        );
                                    },
                                )),
                            )
                            .children(speed_tiers.into_iter().map(|tier| {
                                let pid_s = pid.to_owned();
                                let selected = opts.speed.as_deref() == Some(tier.id.as_str());
                                let tid = tier.id.clone();
                                option_chip(
                                    theme,
                                    format!("pcfg-spd-{pid}-{}", tier.id),
                                    tier.name,
                                    selected,
                                    false,
                                )
                                .on_click(cx.listener(
                                    move |this, _ev, _win, cx| {
                                        let next = tid.clone();
                                        this.update_provider_default(
                                            &pid_s,
                                            move |o| o.speed = Some(next),
                                            cx,
                                        );
                                    },
                                ))
                            })),
                    ),
            )
        })
        .when(meta.supports_ultracode, |col| {
            col.child(inline_toggle(
                theme,
                "pcfg-ultracode",
                "Ultracode standardmäßig aktiv",
                "Aktiviert Multi-Agent-Orchestrierung automatisch für neue Claude-Chats.",
                ultracode_on,
                false,
                cx.listener(move |this, _ev, _win, cx| {
                    this.update_provider_default(
                        &pid_ultra,
                        |o| {
                            let next = !o.ultracode.unwrap_or(false);
                            o.ultracode = Some(next);
                        },
                        cx,
                    );
                }),
            ))
        })
        .child(
            div()
                .flex()
                .flex_col()
                .gap(em(4.0))
                .child(field_caption(theme, tr(lang, "Anbieter-System-Prompt")))
                .child(
                    div()
                        .mb(em(2.0))
                        .text_size(em(11.0))
                        .text_color(theme.subtle)
                        .child(tr(
                            lang,
                            "Wird nach dem globalen System-Prompt für alle Chats dieses Anbieters angewendet.",
                        )),
                )
                .child(app.provider_system_prompt_input.clone()),
        )
        .when(is_cli_provider, |col| {
            let pid_pick = pid.to_owned();
            col.child(
                div()
                    .w_full()
                    .flex()
                    .gap(em(12.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(field_caption(theme, tr(lang, "Zusätzliche CLI-Argumente")))
                            .child(app.provider_extra_args_input.clone()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(field_caption(
                                theme,
                                tr(lang, "Benutzerdefinierter Binary-Pfad"),
                            ))
                            .child(
                                div()
                                    .flex()
                                    .gap(em(6.0))
                                    .child(div().flex_1().child(app.provider_binary_input.clone()))
                                    .child(
                                        btn(theme)
                                            .id(SharedString::from(format!("pcfg-pick-bin-{pid}")))
                                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                                this.pick_provider_binary(&pid_pick, cx);
                                            }))
                                            .child(icon("folder", 12.5, theme.muted)),
                                    ),
                            ),
                    ),
            )
        })
        .when(pid == "ollama", |col| {
            col.child(
                div()
                    .w_full()
                    .flex()
                    .gap(em(12.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(field_caption(theme, tr(lang, "Ollama Host-URL")))
                            .child(app.provider_ollama_host_input.clone()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(field_caption(
                                theme,
                                tr(lang, "Benutzerdefinierter Binary-Pfad"),
                            ))
                            .child(
                                div()
                                    .flex()
                                    .gap(em(6.0))
                                    .child(div().flex_1().child(app.provider_binary_input.clone()))
                                    .child(
                                        btn(theme)
                                            .id("pcfg-pick-bin-ollama")
                                            .on_click(cx.listener(|this, _ev, _win, cx| {
                                                this.pick_provider_binary("ollama", cx);
                                            }))
                                            .child(icon("folder", 12.5, theme.muted)),
                                    ),
                            ),
                    ),
            )
            .child(render_ollama_manage_section(app, cx))
        })
        .when(pid == "local", |col| {
            col.child(render_local_runtime_section(app, cx))
        })
        .when(pid == "api", |col| {
            col.child(render_api_connections_section(app, cx))
        })
        .when(pid == "acp", |col| {
            col.child(render_acp_agents_section(app, cx))
        })
        .when_some(render_host_install_and_sandbox_section(app, pid, cx), |col, sec| {
            col.child(sec)
        })
        .child(render_provider_model_catalog(app, pid, cx))
        .child(
            div()
                .pt(em(2.0))
                .flex()
                .items_center()
                .justify_between()
                .gap(em(10.0))
                .child(
                    div()
                        .text_size(em(11.0))
                        .text_color(theme.subtle)
                        .child("Änderungen werden automatisch gespeichert."),
                )
                .when(customized, |row| {
                    row.child(
                        btn_ghost(theme)
                            .id(SharedString::from(format!("pcfg-reset-{pid}")))
                            .px(em(8.0))
                            .py(em(4.0))
                            .text_size(em(11.5))
                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                this.reset_provider_defaults(&pid_reset, cx);
                            }))
                            .child(icon("rotate-ccw", 12.0, theme.muted))
                            .child(tr(lang, "Zurücksetzen")),
                    )
                }),
        )
        .into_any_element()
}

fn option_chip(
    theme: &Theme,
    id: String,
    label: impl Into<SharedString>,
    selected: bool,
    danger: bool,
) -> gpui::Stateful<gpui::Div> {
    let (bg, border, fg) = if selected && danger {
        (theme.bad_soft, with_alpha(theme.bad, 0.50), theme.bad)
    } else if selected {
        (
            theme.accent_soft,
            with_alpha(theme.accent, 0.45),
            theme.accent,
        )
    } else {
        (theme.surface, theme.border, theme.muted)
    };
    let hover_bg = if selected { bg } else { theme.hover };
    div()
        .id(SharedString::from(id))
        .px(em(9.0))
        .py(em(4.5))
        .rounded(theme.radius_sm)
        .bg(bg)
        .border_1()
        .border_color(border)
        .text_size(em(11.5))
        .font_weight(if selected {
            FontWeight::MEDIUM
        } else {
            FontWeight::NORMAL
        })
        .text_color(fg)
        .cursor_pointer()
        .hover(move |s| s.bg(hover_bg))
        .child(label.into())
}

fn effective_provider_defaults(
    settings: &crate::state::models::Settings,
    pid: &str,
) -> ProviderOptions {
    settings
        .provider_defaults
        .get(pid)
        .cloned()
        .unwrap_or_else(|| default_options_for_provider(pid))
}

fn is_provider_customized(app: &QuorumApp, pid: &str) -> bool {
    let settings = &app.store.data.settings;
    if settings
        .binaries
        .get(pid)
        .is_some_and(|b| !b.trim().is_empty())
    {
        return true;
    }
    if pid == "ollama"
        && (settings
            .ollama
            .host
            .as_deref()
            .is_some_and(|h| !h.trim().is_empty())
            || settings
                .ollama
                .binary
                .as_deref()
                .is_some_and(|b| !b.trim().is_empty()))
    {
        return true;
    }
    if pid == "local"
        && settings
            .llama_binary
            .as_deref()
            .is_some_and(|b| !b.trim().is_empty())
    {
        return true;
    }
    let Some(saved) = settings.provider_defaults.get(pid) else {
        return false;
    };
    let factory = default_options_for_provider(pid);
    saved.model != factory.model
        || saved.effort != factory.effort
        || saved.speed != factory.speed
        || saved.permission != factory.permission
        || saved.sandbox != factory.sandbox
        || saved.approval_policy != factory.approval_policy
        || saved.full_access != factory.full_access
        || saved.ultracode != factory.ultracode
        || saved.chat_mode != factory.chat_mode
        || saved
            .system_prompt
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
        || saved
            .extra_args
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
}

fn render_provider_model_catalog(
    app: &QuorumApp,
    pid: &'static str,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;
    let settings = &app.store.data.settings;
    let custom_list = settings.custom_models.get(pid).cloned().unwrap_or_default();
    let hidden_count = settings.hidden_models.get(pid).map_or(0, Vec::len);
    let query = app
        .provider_ui
        .model_search
        .read(cx)
        .text()
        .trim()
        .to_lowercase();
    let all = all_models_for_provider_with_images(
        pid,
        &app.store.statuses,
        Some(custom_list.as_slice()),
        true,
    );
    let filtered: Vec<_> = all
        .into_iter()
        .filter(|m| {
            if query.is_empty() {
                return true;
            }
            let lbl = model_display_label(m);
            m.id.to_lowercase().contains(&query) || lbl.to_lowercase().contains(&query)
        })
        .collect();
    let pid_unhide = pid.to_owned();
    let pid_add_custom = pid.to_owned();

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(em(8.0))
        .child(h_divider(theme))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(em(8.0))
                .child(field_caption(
                    theme,
                    tr(lang, "Modellkatalog & eigene Modelle"),
                ))
                .when(hidden_count > 0, |row| {
                    row.child(
                        btn_ghost(theme)
                            .id(SharedString::from(format!("pcfg-unhide-all-{pid}")))
                            .px(em(7.0))
                            .py(em(2.5))
                            .text_size(em(11.0))
                            .text_color(theme.accent)
                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                this.unhide_all_models_for_provider(&pid_unhide, cx);
                            }))
                            .child(icon("eye", 11.5, theme.accent))
                            .child(SharedString::from(format!(
                                "Alle einblenden ({hidden_count})"
                            ))),
                    )
                }),
        )
        .child(
            div()
                .flex()
                .gap(em(8.0))
                .child(div().flex_1().child(app.provider_ui.model_search.clone()))
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .gap(em(6.0))
                        .child(
                            div()
                                .flex_1()
                                .child(app.provider_ui.custom_model_input.clone()),
                        )
                        .child(
                            btn(theme)
                                .id(SharedString::from(format!("pcfg-add-custom-{pid}")))
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    this.add_custom_model_for_provider(&pid_add_custom, cx);
                                }))
                                .child(icon("plus", 12.0, theme.accent))
                                .child("Hinzufügen"),
                        ),
                ),
        )
        .when(!filtered.is_empty(), |col| {
            col.child(
                div()
                    .id(SharedString::from(format!("pcfg-catalog-scroll-{pid}")))
                    .max_h(em(192.0))
                    .overflow_y_scroll()
                    .rounded(theme.radius_sm)
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.surface)
                    .p(em(4.0))
                    .flex()
                    .flex_col()
                    .gap(em(2.0))
                    .children(filtered.into_iter().enumerate().map(|(i, m)| {
                        let hidden = is_model_hidden(pid, &m.id, &settings.hidden_models);
                        let is_custom = custom_list.iter().any(|c| c == &m.id);
                        let is_image = m.image.unwrap_or(false) || m.image_engine.is_some();
                        let is_legacy = m.legacy.unwrap_or(false);
                        let lbl = model_display_label(&m);
                        let mid_hide = m.id.clone();
                        let mid_rm = m.id.clone();
                        let pid_h = pid.to_owned();
                        let pid_r = pid.to_owned();
                        div()
                            .px(em(8.0))
                            .py(em(4.5))
                            .rounded(theme.radius_sm)
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(em(8.0))
                            .when(hidden, |d| d.opacity(0.55))
                            .hover(|s| s.bg(theme.hover))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .items_center()
                                    .gap(em(6.0))
                                    .child(
                                        div()
                                            .text_size(em(11.5))
                                            .text_color(theme.text)
                                            .truncate()
                                            .child(SharedString::from(lbl)),
                                    )
                                    .child(
                                        div()
                                            .font_family("JetBrains Mono")
                                            .text_size(em(10.0))
                                            .text_color(theme.subtle)
                                            .truncate()
                                            .child(SharedString::from(m.id.clone())),
                                    )
                                    .when(is_image, |r| {
                                        r.child(badge(
                                            theme,
                                            "Bild",
                                            theme.accent,
                                            theme.accent_soft,
                                        ))
                                    })
                                    .when(is_legacy, |r| {
                                        r.child(badge(theme, "Älter", theme.subtle, theme.overlay))
                                    })
                                    .when(is_custom, |r| {
                                        r.child(badge(theme, "Eigen", theme.ok, theme.ok_soft))
                                    }),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(em(4.0))
                                    .child(
                                        icon_btn(theme, 22.0)
                                            .id(SharedString::from(format!("cat-hide-{pid}-{i}")))
                                            .tooltip(simple_tooltip(
                                                *theme,
                                                if hidden {
                                                    tr(lang, "Einblenden")
                                                } else {
                                                    tr(lang, "Ausblenden")
                                                },
                                                None,
                                            ))
                                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                                this.toggle_hide_model_setting(
                                                    &pid_h, &mid_hide, cx,
                                                );
                                            }))
                                            .child(icon(
                                                if hidden { "eye" } else { "eye-off" },
                                                11.5,
                                                theme.muted,
                                            )),
                                    )
                                    .when(is_custom, |r| {
                                        r.child(
                                            icon_btn(theme, 22.0)
                                                .id(SharedString::from(format!("cat-rm-{pid}-{i}")))
                                                .on_click(cx.listener(
                                                    move |this, _ev, _win, cx| {
                                                        this.remove_custom_model_for_provider(
                                                            &pid_r, &mid_rm, cx,
                                                        );
                                                    },
                                                ))
                                                .child(icon("trash-2", 11.5, theme.bad)),
                                        )
                                    }),
                            )
                    })),
            )
        })
        .into_any_element()
}
