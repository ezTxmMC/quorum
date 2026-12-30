use super::{field_caption, inline_toggle};
use crate::app::QuorumApp;
use crate::i18n::tr;
use crate::state::catalog::{HOST_INSTALL_PROVIDERS, SANDBOX_PROVIDERS, provider_meta};
use crate::theme::{em, with_alpha};
use crate::ui::icons::icon;
use crate::ui::motion::spinning_icon;
use crate::ui::primitives::{badge, btn, btn_danger, btn_primary, h_divider};
use gpui::{AnyElement, Context, SharedString, div, prelude::*};

pub(super) fn render_host_install_and_sandbox_section(
    app: &QuorumApp,
    pid: &'static str,
    cx: &mut Context<QuorumApp>,
) -> Option<AnyElement> {
    let supports_host_install = HOST_INSTALL_PROVIDERS.contains(&pid);
    let supports_sandbox = SANDBOX_PROVIDERS.contains(&pid);
    if !supports_host_install && !supports_sandbox {
        return None;
    }
    let theme = &app.theme;
    let lang = app.lang;
    let installed = app.store.statuses.get(pid).is_some_and(|s| s.installed);
    let plan = app.provider_ui.host_install_plans.get(pid);
    let install_prog = app.cli_install_progress.get(pid);
    let sandbox_st = app.provider_ui.sandbox_statuses.get(pid);
    let sandbox_installed = sandbox_st
        .and_then(|s| s["installed"].as_bool())
        .unwrap_or(false);
    let sandbox_prog = app.sandbox_progress.get(pid);
    let sandbox_enabled = app
        .store
        .data
        .settings
        .sandboxed
        .get(pid)
        .is_some_and(|v| !v.is_empty());

    let pid_inst = pid.to_owned();
    let pid_sb_inst = pid.to_owned();
    let pid_sb_rm = pid.to_owned();
    let pid_sb_term = pid.to_owned();
    let pid_sb_toggle = pid.to_owned();
    let docker_enabled = app
        .store
        .data
        .settings
        .agent_security
        .docker
        .providers
        .get(pid)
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
    let pid_docker_toggle = pid.to_owned();
    let pid_docker_login = pid.to_owned();
    let pid_docker_term = pid.to_owned();
    let docker_auth_status = app.provider_ui.docker_auth_statuses.get(pid);
    let docker_auth_known = docker_auth_status.is_some();
    let docker_auth_ok = docker_auth_status
        .and_then(|v| v["authenticated"].as_bool())
        .unwrap_or(false);

    Some(
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(em(10.0))
            .child(h_divider(theme))
            .when(supports_host_install && !installed, |col| {
                let cmd_hint = plan
                    .and_then(|p| p["command"].as_str().or_else(|| p["summary"].as_str()))
                    .map(ToOwned::to_owned);
                let busy = install_prog.is_some();
                let prog_txt = install_prog
                    .and_then(|p| p["status"].as_str().or_else(|| p["line"].as_str()))
                    .map(ToOwned::to_owned);
                col.child(
                    div()
                        .p(em(10.0))
                        .rounded(theme.radius_sm)
                        .bg(theme.surface)
                        .border_1()
                        .border_color(theme.border)
                        .flex()
                        .flex_col()
                        .gap(em(6.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(em(8.0))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .child(
                                            div().text_size(em(12.0)).text_color(theme.text).child(
                                                SharedString::from(format!(
                                                    "{} direkt auf diesem System installieren",
                                                    provider_meta(pid).name
                                                )),
                                            ),
                                        )
                                        .when_some(cmd_hint, |c, hint| {
                                            c.child(
                                                div()
                                                    .font_family("JetBrains Mono")
                                                    .text_size(em(10.5))
                                                    .text_color(theme.subtle)
                                                    .child(SharedString::from(hint)),
                                            )
                                        }),
                                )
                                .child(
                                    btn_primary(theme)
                                        .id(SharedString::from(format!("host-inst-{pid}")))
                                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                                            if !busy {
                                                this.run_host_cli_install(&pid_inst, cx);
                                            }
                                        }))
                                        .child(if busy {
                                            spinning_icon(
                                                SharedString::from(format!("hinst-spin-{pid}")),
                                                "loader-circle",
                                                12.0,
                                                theme.accent_fg,
                                            )
                                            .into_any_element()
                                        } else {
                                            icon("download", 12.0, theme.accent_fg)
                                        })
                                        .child(if busy {
                                            "Installiert …"
                                        } else {
                                            "Installieren"
                                        }),
                                ),
                        )
                        .when_some(prog_txt, |c, txt| {
                            c.child(
                                div()
                                    .font_family("JetBrains Mono")
                                    .text_size(em(10.5))
                                    .text_color(theme.accent)
                                    .child(SharedString::from(txt)),
                            )
                        }),
                )
            })
            .when(supports_sandbox, |col| {
                let busy = sandbox_prog.is_some();
                let prog_txt = sandbox_prog
                    .and_then(|p| p["status"].as_str().or_else(|| p["line"].as_str()))
                    .map(ToOwned::to_owned);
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
                                .child(field_caption(theme, tr(lang, "Isolierte Sandbox")))
                                .child(badge(
                                    theme,
                                    if sandbox_installed {
                                        "Installiert"
                                    } else {
                                        "Nicht installiert"
                                    },
                                    if sandbox_installed {
                                        theme.ok
                                    } else {
                                        theme.subtle
                                    },
                                    if sandbox_installed {
                                        theme.ok_soft
                                    } else {
                                        theme.overlay
                                    },
                                )),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap(em(6.0))
                                .when(!sandbox_installed, |r| {
                                    r.child(
                                        btn(theme)
                                            .id(SharedString::from(format!("sb-inst-{pid}")))
                                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                                if !busy {
                                                    this.install_sandbox_provider(&pid_sb_inst, cx);
                                                }
                                            }))
                                            .child(if busy {
                                                spinning_icon(
                                                    SharedString::from(format!("sb-spin-{pid}")),
                                                    "loader-circle",
                                                    12.0,
                                                    theme.accent,
                                                )
                                                .into_any_element()
                                            } else {
                                                icon("shield-plus", 12.0, theme.accent)
                                            })
                                            .child(if busy {
                                                "Sandbox wird eingerichtet …"
                                            } else {
                                                "Sandbox installieren"
                                            }),
                                    )
                                })
                                .when(sandbox_installed, |r| {
                                    r.child(
                                        btn(theme)
                                            .id(SharedString::from(format!("sb-term-{pid}")))
                                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                                this.open_sandbox_terminal(&pid_sb_term, cx);
                                            }))
                                            .child(icon("terminal", 12.0, theme.muted))
                                            .child("Sandbox-Terminal"),
                                    )
                                    .child(
                                        btn_danger(theme)
                                            .id(SharedString::from(format!("sb-rm-{pid}")))
                                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                                this.remove_sandbox_provider(&pid_sb_rm, cx);
                                            }))
                                            .child(icon("trash-2", 12.0, theme.bad))
                                            .child("Entfernen"),
                                    )
                                }),
                        )
                        .when_some(prog_txt, |c, txt| {
                            c.child(
                                div()
                                    .px(em(8.0))
                                    .py(em(5.0))
                                    .rounded(theme.radius_sm)
                                    .bg(with_alpha(theme.accent_soft, 0.55))
                                    .font_family("JetBrains Mono")
                                    .text_size(em(10.5))
                                    .text_color(theme.accent)
                                    .child(SharedString::from(txt)),
                            )
                        })
                        .when(sandbox_installed, |c| {
                            c.child(inline_toggle(
                                theme,
                                "sb-use-toggle",
                                "Isolierte Sandbox statt Host-CLI verwenden",
                                "Führt diesen Anbieter in einer getrennten Quorum-Umgebung aus.",
                                sandbox_enabled,
                                false,
                                cx.listener(move |this, _ev, _win, cx| {
                                    if sandbox_enabled {
                                        this.store.data.settings.sandboxed.remove(&pid_sb_toggle);
                                    } else {
                                        this.store
                                            .data
                                            .settings
                                            .sandboxed
                                            .insert(pid_sb_toggle.clone(), "isolated".to_owned());
                                    }
                                    this.store.mark_settings_dirty();
                                    this.adopt_settings_and_redetect_provider(&pid_sb_toggle, cx);
                                    cx.notify();
                                }),
                            ))
                        })
                        .child(inline_toggle(
                            theme,
                            "sb-docker-toggle",
                            "In Docker-Container ausführen (Dockerize)",
                            "Startet diesen KI-Agenten isoliert im Quorum-Docker-Container entsprechend dem gewählten Zugriffsmodus.",
                            docker_enabled,
                            false,
                            cx.listener(move |this, _ev, _win, cx| {
                                this.store
                                    .data
                                    .settings
                                    .agent_security
                                    .docker
                                    .providers
                                    .insert(pid_docker_toggle.clone(), !docker_enabled);
                                this.store.mark_settings_dirty();
                                this.sync_settings_to_backend(cx);
                                cx.notify();
                            }),
                        ))
                        .when(docker_enabled, |c| {
                            c.child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(em(6.0))
                                    .when(docker_auth_known, |row| {
                                        row.child(badge(
                                            theme,
                                            if docker_auth_ok {
                                                "Docker-Auth OK"
                                            } else {
                                                "Docker-Auth fehlt"
                                            },
                                            if docker_auth_ok {
                                                theme.ok
                                            } else {
                                                theme.warn
                                            },
                                            if docker_auth_ok {
                                                theme.ok_soft
                                            } else {
                                                theme.warn_soft
                                            },
                                        ))
                                    })
                                    .child(
                                        btn(theme)
                                            .id(SharedString::from(format!(
                                                "sb-docker-login-{pid}"
                                            )))
                                            .bg(if docker_auth_known && !docker_auth_ok {
                                                theme.warn_soft
                                            } else {
                                                theme.surface
                                            })
                                            .border_color(if docker_auth_known && !docker_auth_ok {
                                                theme.warn
                                            } else {
                                                theme.border
                                            })
                                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                                this.open_docker_login(&pid_docker_login, cx);
                                            }))
                                            .child(icon(
                                                "log-in",
                                                12.0,
                                                if docker_auth_known && !docker_auth_ok {
                                                    theme.warn
                                                } else {
                                                    theme.accent
                                                },
                                            ))
                                            .child("Docker-Login"),
                                    )
                                    .child(
                                        btn(theme)
                                            .id(SharedString::from(format!("sb-docker-term-{pid}")))
                                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                                this.open_docker_terminal(&pid_docker_term, cx);
                                            }))
                                            .child(icon("terminal", 12.0, theme.accent))
                                            .child("Docker-Terminal öffnen (Shell)"),
                                    ),
                            )
                        }),
                )
            })
            .into_any_element(),
    )
}
