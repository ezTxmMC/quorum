use crate::app::QuorumApp;
use crate::i18n::tr;
use crate::state::catalog::{
    all_models_for_provider, apply_mode_patch, canonical_model, current_mode_id, effort_label,
    model_efforts, modes_for_provider, provider_meta,
};
use crate::state::store::{SettingsTab, short_path};
use crate::theme::{em, with_alpha};
use crate::ui::icons::icon;
use crate::ui::motion::{panel_slide_in, smooth_scroll_y};
use crate::ui::primitives::{
    btn, btn_ghost, icon_btn, icon_btn_danger, icon_for_danger_btn, section_eyebrow,
    toggle_pill_animated,
};
use gpui::{AnyElement, Context, FontWeight, SharedString, div, prelude::*};

pub(super) fn render_options_panel(
    app: &QuorumApp,
    session_id: &str,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;
    let Some(sess) = app
        .store
        .data
        .sessions
        .iter()
        .find(|s| s.id == session_id)
        .cloned()
    else {
        return div().into_any_element();
    };
    let prov = sess.provider.clone();
    let prov_name = provider_meta(&prov).name;
    let modes = modes_for_provider(&prov);
    let cur_mode = current_mode_id(&prov, &sess.options);
    let is_ask_headless = cur_mode == "ask" && matches!(prov.as_str(), "claude" | "codex" | "kimi");
    let custom_models = app
        .store
        .data
        .settings
        .custom_models
        .get(&prov)
        .map(Vec::as_slice);
    let cur_model_info = sess.options.model.as_deref().and_then(|mid| {
        all_models_for_provider(&prov, &app.store.statuses, custom_models)
            .into_iter()
            .find(|m| m.id == canonical_model(&prov, mid))
    });
    let efforts = model_efforts(&prov, cur_model_info.as_ref());
    let add_dirs = sess.options.add_dirs.clone();
    let is_claude = prov == "claude";
    let is_codex = prov == "codex";
    let is_agy = prov == "antigravity";
    let is_cli = !matches!(prov.as_str(), "ollama" | "local" | "api");

    let live_input = sess.options.live_input.unwrap_or(true);
    let chrome = sess.options.chrome.unwrap_or(false);
    let worktree = sess.options.worktree.unwrap_or(false);
    let oss = sess.options.oss.unwrap_or(false);
    let sandbox_term = sess.options.sandbox_terminal.unwrap_or(false);
    let ephemeral = sess.options.ephemeral.unwrap_or(false);
    let global_access = app
        .store
        .data
        .settings
        .agent_security
        .default_access_mode
        .as_deref()
        .unwrap_or("user-restricted");
    let chat_access_override = sess.options.access_mode.clone();
    let effective_access = chat_access_override.as_deref().unwrap_or(global_access);
    let docker_forced = matches!(effective_access, "container-only" | "container-host-info");
    let global_docker = app
        .store
        .data
        .settings
        .agent_security
        .docker
        .providers
        .get(&prov)
        .copied()
        .unwrap_or_else(|| {
            app.store
                .data
                .settings
                .agent_security
                .docker
                .enabled
                .unwrap_or(false)
        });
    let dockerized_on = docker_forced || sess.options.dockerized.unwrap_or(global_docker);
    let codeart_on = sess.options.code_art.unwrap_or_else(|| {
        app.store
            .data
            .settings
            .experimental
            .code_art
            .unwrap_or(false)
    });

    type AppToggleFn = Box<dyn Fn(&mut QuorumApp, &mut Context<QuorumApp>)>;
    let toggle_row = |id: &'static str, label: &'static str, on: bool, on_toggle: AppToggleFn| {
        div()
            .id(id)
            .px(em(9.0))
            .py(em(6.5))
            .rounded(theme.radius_sm)
            .bg(theme.surface)
            .border_1()
            .border_color(theme.border)
            .flex()
            .items_center()
            .justify_between()
            .gap(em(8.0))
            .cursor_pointer()
            .hover(|s| s.bg(theme.hover))
            .on_click(cx.listener(move |this, _ev, _win, cx| {
                on_toggle(this, cx);
                cx.notify();
            }))
            .child(
                div()
                    .text_size(em(12.0))
                    .text_color(theme.text)
                    .child(tr(lang, label)),
            )
            .child(toggle_pill_animated(
                SharedString::from(format!("{id}-pill")),
                theme,
                on,
            ))
    };

    let panel = div()
        .w(em(372.0))
        .h_full()
        .flex_shrink_0()
        .border_l_1()
        .border_color(theme.border)
        .bg(theme.island)
        .flex()
        .flex_col()
        .child(
            div()
                .w_full()
                .px(em(14.0))
                .py(em(10.0))
                .border_b_1()
                .border_color(theme.border)
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(em(7.0))
                        .child(icon("sliders-horizontal", 14.0, theme.accent))
                        .child(
                            div()
                                .text_size(em(13.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text)
                                .child(SharedString::from(format!("{prov_name} · Optionen"))),
                        ),
                )
                .child(
                    icon_btn(theme, 26.0)
                        .id("opt-panel-close")
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            this.store.options_open = false;
                            cx.notify();
                        }))
                        .child(icon("x", 13.5, theme.muted)),
                ),
        )
        .child(
            smooth_scroll_y("opt-panel-scroll")
                .flex_1()
                .min_h_0()
                .p(em(14.0))
                .flex()
                .flex_col()
                .gap(em(14.0))
                .when(!modes.is_empty(), |col| {
                    let p_for_mode = prov.clone();
                    col.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(em(6.0))
                            .child(section_eyebrow(theme, tr(lang, "BERECHTIGUNGEN")))
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap(em(5.0))
                                    .children(modes.iter().map(|m| {
                                        let active = m.id == cur_mode;
                                        let p = p_for_mode.clone();
                                        let mid = m.id;
                                        btn(theme)
                                            .id(SharedString::from(format!("opt-mode-{mid}")))
                                            .px(em(8.0))
                                            .py(em(4.0))
                                            .text_size(em(11.5))
                                            .bg(if active {
                                                theme.accent_soft
                                            } else {
                                                theme.surface
                                            })
                                            .border_color(if active {
                                                theme.accent
                                            } else {
                                                theme.border
                                            })
                                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                                this.store.update_active_options(|opts| {
                                                    apply_mode_patch(&p, mid, opts);
                                                });
                                                cx.notify();
                                            }))
                                            .child(m.label)
                                    })),
                            )
                            .when(is_ask_headless, |c| {
                                c.child(
                                    div()
                                        .px(em(9.0))
                                        .py(em(6.0))
                                        .rounded(theme.radius_sm)
                                        .bg(theme.warn_soft)
                                        .border_1()
                                        .border_color(with_alpha(theme.warn, 0.35))
                                        .text_size(em(11.0))
                                        .text_color(theme.warn)
                                        .child(tr(
                                            lang,
                                            "Hinweis: Im Headless-Modus werden interaktive Nachfragen blockiert.",
                                        )),
                                )
                            }),
                    )
                })
                .when(!efforts.is_empty(), |col| {
                    let cur_eff = sess.options.effort.clone();
                    let p_eff = prov.clone();
                    col.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(em(6.0))
                            .child(section_eyebrow(theme, tr(lang, "DENKTIEFE")))
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap(em(5.0))
                                    .child(
                                        btn(theme)
                                            .id("opt-eff-auto")
                                            .px(em(8.0))
                                            .py(em(4.0))
                                            .text_size(em(11.5))
                                            .bg(if cur_eff.is_none() {
                                                theme.accent_soft
                                            } else {
                                                theme.surface
                                            })
                                            .border_color(if cur_eff.is_none() {
                                                theme.accent
                                            } else {
                                                theme.border
                                            })
                                            .on_click(cx.listener(|this, _ev, _win, cx| {
                                                this.store.update_active_options(|o| o.effort = None);
                                                cx.notify();
                                            }))
                                            .child("Auto"),
                                    )
                                    .children(efforts.into_iter().map(|eff| {
                                        let active = cur_eff.as_deref() == Some(eff.as_str());
                                        let lbl = effort_label(&p_eff, &eff);
                                        let val = eff.clone();
                                        btn(theme)
                                            .id(SharedString::from(format!("opt-eff-{eff}")))
                                            .px(em(8.0))
                                            .py(em(4.0))
                                            .text_size(em(11.5))
                                            .bg(if active {
                                                theme.accent_soft
                                            } else {
                                                theme.surface
                                            })
                                            .border_color(if active {
                                                theme.accent
                                            } else {
                                                theme.border
                                            })
                                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                                let v = val.clone();
                                                this.store
                                                    .update_active_options(|o| o.effort = Some(v));
                                                cx.notify();
                                            }))
                                            .child(lbl)
                                    })),
                            ),
                    )
                })
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(em(5.0))
                        .child(
                            div()
                                .text_size(em(11.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.muted)
                                .child("System-Prompt (dieser Chat, speichert live)"),
                        )
                        .child(app.system_prompt_input.clone())
                        .child({
                            let has_global = app
                                .store
                                .data
                                .settings
                                .system_prompt
                                .as_deref()
                                .is_some_and(|s| !s.trim().is_empty());
                            let has_prov = app
                                .store
                                .data
                                .settings
                                .provider_defaults
                                .get(&prov)
                                .and_then(|o| o.system_prompt.as_deref())
                                .is_some_and(|s| !s.trim().is_empty());
                            let prov_for_click = prov.clone();
                            div()
                                .mt(em(2.0))
                                .p(em(8.0))
                                .rounded(theme.radius_sm)
                                .bg(theme.surface)
                                .border_1()
                                .border_color(theme.border)
                                .flex()
                                .flex_col()
                                .gap(em(5.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap(em(6.0))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(em(5.0))
                                                .text_size(em(11.0))
                                                .text_color(if has_global {
                                                    theme.accent
                                                } else {
                                                    theme.subtle
                                                })
                                                .child(icon(
                                                    "globe",
                                                    11.5,
                                                    if has_global {
                                                        theme.accent
                                                    } else {
                                                        theme.subtle
                                                    },
                                                ))
                                                .child(if has_global {
                                                    "Globaler System-Prompt aktiv"
                                                } else {
                                                    "Kein globaler System-Prompt"
                                                }),
                                        )
                                        .child(
                                            btn_ghost(theme)
                                                .id("opt-edit-global-sp")
                                                .px(em(6.0))
                                                .py(em(2.0))
                                                .text_size(em(11.0))
                                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                                    this.open_settings(SettingsTab::Chat, cx);
                                                }))
                                                .child(tr(app.lang, "Anpassen")),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap(em(6.0))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(em(5.0))
                                                .text_size(em(11.0))
                                                .text_color(if has_prov {
                                                    theme.accent
                                                } else {
                                                    theme.subtle
                                                })
                                                .child(icon(
                                                    "sliders-horizontal",
                                                    11.5,
                                                    if has_prov {
                                                        theme.accent
                                                    } else {
                                                        theme.subtle
                                                    },
                                                ))
                                                .child(SharedString::from(if has_prov {
                                                    format!("{prov_name}-Prompt aktiv")
                                                } else {
                                                    format!("Kein {prov_name}-Prompt")
                                                })),
                                        )
                                        .child(
                                            btn_ghost(theme)
                                                .id("opt-edit-prov-sp")
                                                .px(em(6.0))
                                                .py(em(2.0))
                                                .text_size(em(11.0))
                                                .on_click(cx.listener(
                                                    move |this, _ev, _win, cx| {
                                                        this.open_provider_settings(
                                                            &prov_for_click,
                                                            cx,
                                                        );
                                                    },
                                                ))
                                                .child(tr(app.lang, "Anpassen")),
                                        ),
                                )
                        }),
                )
                .when(is_cli, |col| {
                    col.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(em(6.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(section_eyebrow(theme, tr(lang, "ZUSÄTZLICHE ORDNER")))
                                    .child(
                                        btn_ghost(theme)
                                            .id("opt-add-dir-btn")
                                            .px(em(7.0))
                                            .py(em(2.5))
                                            .text_size(em(11.0))
                                            .on_click(cx.listener(|this, _ev, _win, cx| {
                                                this.add_dir_for_active_chat(cx);
                                            }))
                                            .child(icon("folder-plus", 12.0, theme.accent))
                                            .child(tr(lang, "Hinzufügen")),
                                    ),
                            )
                            .children(add_dirs.into_iter().enumerate().map(|(di, dir)| {
                                div()
                                    .px(em(8.0))
                                    .py(em(4.5))
                                    .rounded(theme.radius_sm)
                                    .bg(theme.surface)
                                    .border_1()
                                    .border_color(theme.border)
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(em(6.0))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .text_size(em(11.5))
                                            .text_color(theme.text)
                                            .truncate()
                                            .child(SharedString::from(short_path(&dir))),
                                    )
                                    .child(
                                        icon_btn_danger(theme, 20.0)
                                            .id(SharedString::from(format!("opt-rm-dir-{di}")))
                                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                                this.remove_add_dir(di, cx);
                                            }))
                                            .child(icon_for_danger_btn("x", 11.0, theme)),
                                    )
                            })),
                    )
                    .child(
                        div()
                            .id("opt-adv-toggle")
                            .px(em(8.0))
                            .py(em(6.0))
                            .rounded(theme.radius_sm)
                            .bg(theme.surface)
                            .border_1()
                            .border_color(theme.border)
                            .flex()
                            .items_center()
                            .justify_between()
                            .cursor_pointer()
                            .hover(|s| s.bg(theme.hover))
                            .on_click(cx.listener(|this, _ev, _win, cx| {
                                this.options_advanced_open = !this.options_advanced_open;
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .text_size(em(12.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(theme.text)
                                    .child(tr(lang, "Erweiterte CLI-Optionen")),
                            )
                            .child(icon(
                                if app.options_advanced_open {
                                    "chevron-down"
                                } else {
                                    "chevron-right"
                                },
                                13.0,
                                theme.subtle,
                            )),
                    )
                    .when(app.options_advanced_open, |adv| {
                        adv.when(is_claude, |c| {
                            c.child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(em(8.0))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(em(4.0))
                                            .child(div().text_size(em(11.0)).text_color(theme.muted).child("Erlaubte Tools (allowedTools)"))
                                            .child(app.opt_inputs.allowed_tools.clone()),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(em(4.0))
                                            .child(div().text_size(em(11.0)).text_color(theme.muted).child("Verbotene Tools (disallowedTools)"))
                                            .child(app.opt_inputs.disallowed_tools.clone()),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(em(4.0))
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .justify_between()
                                                    .child(div().text_size(em(11.0)).text_color(theme.muted).child("MCP-Konfiguration"))
                                                    .child(
                                                        btn_ghost(theme)
                                                            .id("opt-pick-mcp")
                                                            .px(em(6.0))
                                                            .py(em(2.0))
                                                            .text_size(em(10.5))
                                                            .on_click(cx.listener(|this, _ev, _win, cx| {
                                                                this.pick_option_file_for_active_chat("mcpConfig", cx);
                                                            }))
                                                            .child("Datei"),
                                                    ),
                                            )
                                            .child(app.opt_inputs.mcp_config.clone()),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(em(4.0))
                                            .child(div().text_size(em(11.0)).text_color(theme.muted).child("Agenten JSON (agentsJson)"))
                                            .child(app.opt_inputs.agents_json.clone()),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(em(4.0))
                                            .child(div().text_size(em(11.0)).text_color(theme.muted).child("Max. Budget (USD)"))
                                            .child(app.opt_inputs.max_budget.clone()),
                                    )
                                    .child(toggle_row(
                                        "opt-live-input",
                                        "Direkt-Eingabe (Live Input)",
                                        live_input,
                                        Box::new(move |this, _cx| {
                                            this.store.update_active_options(|o| {
                                                o.live_input = Some(!live_input);
                                            });
                                        }),
                                    ))
                                    .child(toggle_row(
                                        "opt-chrome",
                                        "Chrome-Integration",
                                        chrome,
                                        Box::new(move |this, _cx| {
                                            this.store.update_active_options(|o| {
                                                o.chrome = Some(!chrome);
                                            });
                                        }),
                                    ))
                                    .child(toggle_row(
                                        "opt-claude-worktree",
                                        "Git-Worktree isolieren",
                                        worktree,
                                        Box::new(move |this, _cx| {
                                            this.store.update_active_options(|o| {
                                                o.worktree = Some(!worktree);
                                            });
                                        }),
                                    )),
                            )
                        })
                        .when(is_codex, |c| {
                            c.child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(em(8.0))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(em(4.0))
                                            .child(div().text_size(em(11.0)).text_color(theme.muted).child("Profil (profile)"))
                                            .child(app.opt_inputs.profile.clone()),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(em(4.0))
                                            .child(div().text_size(em(11.0)).text_color(theme.muted).child("Lokaler Anbieter (localProvider)"))
                                            .child(app.opt_inputs.local_provider.clone()),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(em(4.0))
                                            .child(div().text_size(em(11.0)).text_color(theme.muted).child("Config Overrides"))
                                            .child(app.opt_inputs.config_overrides.clone()),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(em(4.0))
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .justify_between()
                                                    .child(div().text_size(em(11.0)).text_color(theme.muted).child("JSON Schema"))
                                                    .child(
                                                        btn_ghost(theme)
                                                            .id("opt-pick-schema-codex")
                                                            .px(em(6.0))
                                                            .py(em(2.0))
                                                            .text_size(em(10.5))
                                                            .on_click(cx.listener(|this, _ev, _win, cx| {
                                                                this.pick_option_file_for_active_chat("jsonSchema", cx);
                                                            }))
                                                            .child("Datei"),
                                                    ),
                                            )
                                            .child(app.opt_inputs.json_schema.clone()),
                                    )
                                    .child(toggle_row(
                                        "opt-oss",
                                        "Open-Source-Modus (--oss)",
                                        oss,
                                        Box::new(move |this, _cx| {
                                            this.store.update_active_options(|o| o.oss = Some(!oss));
                                        }),
                                    ))
                                    .child(toggle_row(
                                        "opt-codex-worktree",
                                        "Git-Worktree isolieren",
                                        worktree,
                                        Box::new(move |this, _cx| {
                                            this.store.update_active_options(|o| {
                                                o.worktree = Some(!worktree);
                                            });
                                        }),
                                    )),
                            )
                        })
                        .when(is_agy, |c| {
                            c.child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(em(8.0))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(em(4.0))
                                            .child(div().text_size(em(11.0)).text_color(theme.muted).child("Projekt (project)"))
                                            .child(app.opt_inputs.project.clone()),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(em(4.0))
                                            .child(div().text_size(em(11.0)).text_color(theme.muted).child("Agent (agent)"))
                                            .child(app.opt_inputs.agent.clone()),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(em(4.0))
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .justify_between()
                                                    .child(div().text_size(em(11.0)).text_color(theme.muted).child("JSON Schema"))
                                                    .child(
                                                        btn_ghost(theme)
                                                            .id("opt-pick-schema-agy")
                                                            .px(em(6.0))
                                                            .py(em(2.0))
                                                            .text_size(em(10.5))
                                                            .on_click(cx.listener(|this, _ev, _win, cx| {
                                                                this.pick_option_file_for_active_chat("jsonSchema", cx);
                                                            }))
                                                            .child("Datei"),
                                                    ),
                                            )
                                            .child(app.opt_inputs.json_schema.clone()),
                                    )
                                    .child(toggle_row(
                                        "opt-sandbox-term",
                                        "Sandbox-Terminal",
                                        sandbox_term,
                                        Box::new(move |this, _cx| {
                                            this.store.update_active_options(|o| {
                                                o.sandbox_terminal = Some(!sandbox_term);
                                            });
                                        }),
                                    )),
                            )
                        })
                        .child(toggle_row(
                            "opt-ephemeral",
                            "Sitzung nicht speichern (ephemeral)",
                            ephemeral,
                            Box::new(move |this, _cx| {
                                this.store.update_active_options(|o| {
                                    o.ephemeral = Some(!ephemeral);
                                });
                            }),
                        ))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(em(4.0))
                                .child(
                                    div()
                                        .text_size(em(11.0))
                                        .text_color(theme.muted)
                                        .child("Zusätzliche CLI-Argumente"),
                                )
                                .child(app.extra_args_input.clone()),
                        )
                    })
                })
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(em(7.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(section_eyebrow(theme, "SICHERHEIT, DOCKER & CODEART"))
                                .child(
                                    btn_ghost(theme)
                                        .id("opt-open-sec-settings")
                                        .px(em(6.0))
                                        .py(em(2.0))
                                        .text_size(em(10.5))
                                        .text_color(theme.accent)
                                        .on_click(cx.listener(|this, _ev, _win, cx| {
                                            this.open_settings(SettingsTab::Security, cx);
                                        }))
                                        .child("Einstellungen"),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap(em(4.0))
                                .children(
                                    [
                                        (None, "Standard"),
                                        (Some("container-only"), "Nur Container"),
                                        (Some("container-host-info"), "Container + PC-Info"),
                                        (Some("user-restricted"), "User-Schutz"),
                                        (Some("unlimited"), "Unlimited"),
                                    ]
                                    .into_iter()
                                    .map(|(val, lbl)| {
                                        let active = chat_access_override.as_deref() == val;
                                        let id_slug = val.unwrap_or("default");
                                        let next_val = val.map(ToOwned::to_owned);
                                        btn(theme)
                                            .id(SharedString::from(format!("opt-acc-{id_slug}")))
                                            .px(em(7.5))
                                            .py(em(3.5))
                                            .text_size(em(11.0))
                                            .bg(if active {
                                                theme.accent_soft
                                            } else {
                                                theme.surface
                                            })
                                            .border_color(if active {
                                                theme.accent
                                            } else {
                                                theme.border
                                            })
                                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                                let v = next_val.clone();
                                                this.store.update_active_options(|o| {
                                                    o.access_mode = v;
                                                });
                                                cx.notify();
                                            }))
                                            .child(lbl)
                                    }),
                                ),
                        )
                        .child(toggle_row(
                            "opt-dockerized",
                            if docker_forced {
                                "Im Docker-Container (durch Modus erzwungen)"
                            } else {
                                "Im Docker-Container ausführen (Dockerize)"
                            },
                            dockerized_on,
                            Box::new(move |this, _cx| {
                                if !docker_forced {
                                    this.store.update_active_options(|o| {
                                        o.dockerized = Some(!dockerized_on);
                                    });
                                }
                            }),
                        ))
                        .child(toggle_row(
                            "opt-codeart",
                            "Experimental: CodeArt (eigene Tools statt MCP)",
                            codeart_on,
                            Box::new(move |this, _cx| {
                                this.store.update_active_options(|o| {
                                    o.code_art = Some(!codeart_on);
                                });
                            }),
                        )),
                )
                .child(
                    div().flex().items_center().gap(em(8.0)).child(
                        btn(theme)
                            .id("opt-pick-cwd")
                            .flex_1()
                            .justify_center()
                            .on_click(cx.listener(|this, _ev, _win, cx| {
                                this.pick_cwd_for_active_chat(cx);
                            }))
                            .child(icon("folder", 13.0, theme.muted))
                            .child(tr(lang, "Arbeitsordner wechseln")),
                    ),
                ),
        );
    panel_slide_in("cli-options-slide", panel).into_any_element()
}
