use super::{card_title, field_caption, inline_toggle, tab_header};
use crate::app::QuorumApp;
use crate::i18n::tr;
use crate::state::catalog::provider_meta;
use crate::theme::{em, with_alpha};
use crate::ui::icons::icon;
use crate::ui::motion::spinning_icon;
use crate::ui::primitives::{badge, btn, btn_primary, h_divider, section_card, simple_tooltip};
use gpui::{AnyElement, Context, FontWeight, SharedString, div, prelude::*};

struct AccessModeDef {
    id: &'static str,
    icon_name: &'static str,
    title: &'static str,
    description: &'static str,
    tags: &'static [(&'static str, bool)],
}

const ACCESS_MODES: &[AccessModeDef] = &[
    AccessModeDef {
        id: "container-only",
        icon_name: "box",
        title: "1. Nur Docker-Container",
        description: "Strikte Isolation im Docker-Container: nur der aktive Projektordner und ein isoliertes Agenten-Home sind sichtbar. Kein Host-Zugriff, keine PC-Infos, kein Docker-Socket.",
        tags: &[
            ("Docker Pflicht", true),
            ("Read-Only Rootfs", true),
            ("Kein Host-Zugriff", true),
        ],
    },
    AccessModeDef {
        id: "container-host-info",
        icon_name: "cpu",
        title: "2. Container + PC-Infos",
        description: "Arbeitet isoliert im Docker-Container ohne Schreibzugriff auf den Host, kann aber schreibgeschützt Host-PC-Infos (CPU, RAM, GPU, OS, Laufwerke) abrufen.",
        tags: &[
            ("Docker Pflicht", true),
            ("PC-Infos (RO)", true),
            ("Docker-Socket gesperrt", true),
        ],
    },
    AccessModeDef {
        id: "user-restricted",
        icon_name: "shield-check",
        title: "3. User-Zugriff (Geschützt)",
        description: "Normaler Benutzerzugriff (nativ oder dockerized) mit aktiver Docker-Socket-Sperre, Distro-/Systemschutz (/etc, /usr, Paketmanager geschützt) und Root-Exploit-Schutz.",
        tags: &[
            ("Docker-Socket-Sperre", true),
            ("Distro-Schutz", true),
            ("Root-Exploit-Schutz", true),
        ],
    },
    AccessModeDef {
        id: "unlimited",
        icon_name: "shield-alert",
        title: "4. Unlimited (Root-Exploit-Schutz)",
        description: "Uneingeschränkter Benutzerzugriff (nativ oder dockerized). Das Einzige, was verboten und per Kernel (NO_NEW_PRIVS) blockiert wird, sind Root-Exploits & Privilege Escalation.",
        tags: &[
            ("Voller User-Zugriff", false),
            ("Root-Exploits verboten", true),
        ],
    },
];

const DOCKER_PROVIDERS: &[&str] = &["claude", "codex", "antigravity", "kimi", "opencode", "acp"];
const CODEART_MAX_STEPS_DEFAULT: u64 = 12;
const CODEART_MAX_STEPS_INFINITE: u64 = 0;
const CODEART_MAX_STEPS_CHOICES: &[(u64, &str)] = &[
    (4, "4"),
    (8, "8"),
    (12, "12"),
    (20, "20"),
    (CODEART_MAX_STEPS_INFINITE, "∞"),
];

pub(super) fn render_security_tab(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;
    let sec = &app.store.data.settings.agent_security;
    let docker = &sec.docker;
    let exp = &app.store.data.settings.experimental;

    let active_mode = sec
        .default_access_mode
        .as_deref()
        .unwrap_or("user-restricted");
    let docker_global = docker.enabled.unwrap_or(false);
    let docker_network = docker.network.as_deref().unwrap_or("bridge");

    let docker_status = app.provider_ui.docker_status.as_ref();
    let docker_supported = docker_status
        .and_then(|v| v["supported"].as_bool())
        .unwrap_or(false);
    let daemon_running = docker_status
        .and_then(|v| v["daemonRunning"].as_bool())
        .unwrap_or(false);
    let image_ready = docker_status
        .and_then(|v| v["imageReady"].as_bool())
        .unwrap_or(false);
    let docker_version = docker_status
        .and_then(|v| v["version"].as_str())
        .map(ToOwned::to_owned);
    let docker_reason = docker_status
        .and_then(|v| v["reason"].as_str())
        .map(ToOwned::to_owned);

    let build_prog = app.docker_progress.get("image");
    let build_busy = build_prog.is_some();
    let build_txt = build_prog
        .and_then(|p| p["text"].as_str())
        .map(ToOwned::to_owned);

    let codeart_on = exp.code_art.unwrap_or(false);
    let codeart_runtime = exp.code_art_runtime.as_deref().unwrap_or("auto");
    let codeart_max_steps = exp.code_art_max_steps.unwrap_or(CODEART_MAX_STEPS_DEFAULT);
    let codeart_persist = exp.code_art_persist_tools.unwrap_or(true);

    let status_badge_label = if daemon_running && image_ready {
        match docker_version.as_deref() {
            Some(v) => format!("Docker v{v} · Image bereit"),
            None => "Docker & Image bereit".to_owned(),
        }
    } else if daemon_running {
        "Docker bereit · Image fehlt".to_owned()
    } else if docker_supported {
        "Daemon nicht aktiv".to_owned()
    } else if docker_status.is_some() {
        "Nicht installiert".to_owned()
    } else {
        "Status unbekannt".to_owned()
    };

    let (status_fg, status_bg) = if daemon_running && image_ready {
        (theme.ok, theme.ok_soft)
    } else if daemon_running {
        (theme.warn, theme.warn_soft)
    } else {
        (theme.subtle, theme.overlay)
    };

    div()
        .flex()
        .flex_col()
        .gap(em(16.0))
        .child(tab_header(
            theme,
            tr(lang, "Sicherheit, Docker & Experimental"),
            tr(
                lang,
                "KI-Agenten dockerizen, Zugriffsrechte in 4 Modi einschränken und experimentelle CodeArt-Tools aktivieren.",
            ),
        ))
        // Card 1: 4 Zugriffsmodi
        .child(
            section_card(theme)
                .child(card_title(
                    theme,
                    tr(lang, "Zugriffsrechte-Modus (4 Modi)"),
                    Some(tr(
                        lang,
                        "Standard-Sicherheitsstufe für alle KI-Agenten (kann pro Chat in den Chat-Optionen überschrieben werden).",
                    )),
                ))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(em(8.0))
                        .children(ACCESS_MODES.iter().map(|mode| {
                            let selected = active_mode == mode.id;
                            let mode_id = mode.id;
                            div()
                                .id(SharedString::from(format!("sec-mode-{mode_id}")))
                                .w_full()
                                .p(em(11.0))
                                .rounded(theme.radius)
                                .bg(if selected {
                                    with_alpha(theme.accent_soft, 0.55)
                                } else {
                                    theme.surface
                                })
                                .border_1()
                                .border_color(if selected {
                                    theme.accent
                                } else {
                                    theme.border
                                })
                                .cursor_pointer()
                                .hover(|s| {
                                    s.bg(if selected {
                                        with_alpha(theme.accent_soft, 0.72)
                                    } else {
                                        theme.hover
                                    })
                                })
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    this.store
                                        .data
                                        .settings
                                        .agent_security
                                        .default_access_mode = Some(mode_id.to_owned());
                                    this.store.mark_settings_dirty();
                                    this.sync_settings_to_backend(cx);
                                    this.refresh_docker_auth_status(cx);
                                    cx.notify();
                                }))
                                .flex()
                                .flex_col()
                                .gap(em(5.0))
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
                                                .gap(em(7.0))
                                                .child(icon(
                                                    mode.icon_name,
                                                    14.0,
                                                    if selected {
                                                        theme.accent
                                                    } else {
                                                        theme.muted
                                                    },
                                                ))
                                                .child(
                                                    div()
                                                        .text_size(em(12.5))
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(theme.text)
                                                        .child(mode.title),
                                                ),
                                        )
                                        .when(selected, |r| {
                                            r.child(badge(
                                                theme,
                                                tr(lang, "Aktiv"),
                                                theme.accent,
                                                theme.accent_soft,
                                            ))
                                        }),
                                )
                                .child(
                                    div()
                                        .text_size(em(11.5))
                                        .text_color(theme.muted)
                                        .child(mode.description),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_wrap()
                                        .gap(em(5.0))
                                        .pt(em(2.0))
                                        .children(mode.tags.iter().map(|(label, highlight)| {
                                            badge(
                                                theme,
                                                *label,
                                                if *highlight {
                                                    theme.ok
                                                } else {
                                                    theme.warn
                                                },
                                                if *highlight {
                                                    theme.ok_soft
                                                } else {
                                                    theme.warn_soft
                                                },
                                            )
                                        })),
                                )
                        })),
                ),
        )
        // Card 2: Dockerisierung
        .child(
            section_card(theme)
                .child(
                    div()
                        .flex()
                        .items_start()
                        .justify_between()
                        .gap(em(10.0))
                        .child(card_title(
                            theme,
                            tr(lang, "KI-Agenten Dockerizen"),
                            Some(tr(
                                lang,
                                "Führt CLI-Agenten und CodeArt-Tools isoliert in Docker-Containern aus (mit no-new-privileges, --cap-drop=ALL und Non-Root-User).",
                            )),
                        ))
                        .child(badge(theme, status_badge_label, status_fg, status_bg)),
                )
                .when_some(docker_reason, |card, reason| {
                    card.child(
                        div()
                            .w_full()
                            .px(em(10.0))
                            .py(em(7.0))
                            .rounded(theme.radius_sm)
                            .bg(theme.warn_soft)
                            .border_1()
                            .border_color(with_alpha(theme.warn, 0.35))
                            .text_size(em(11.5))
                            .text_color(theme.warn)
                            .child(SharedString::from(reason)),
                    )
                })
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(em(8.0))
                        .child(
                            btn_primary(theme)
                                .id("sec-docker-build")
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    if !build_busy {
                                        this.build_docker_agent_image(cx);
                                    }
                                }))
                                .child(if build_busy {
                                    spinning_icon(
                                        "sec-docker-build-spin",
                                        "loader-circle",
                                        12.5,
                                        theme.accent_fg,
                                    )
                                    .into_any_element()
                                } else {
                                    icon("box", 12.5, theme.accent_fg)
                                })
                                .child(if build_busy {
                                    "Image wird gebaut …"
                                } else {
                                    "Quorum Agent-Image bauen"
                                }),
                        )
                        .child(
                            btn(theme)
                                .id("sec-docker-refresh")
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.refresh_docker_status(cx);
                                    this.refresh_docker_auth_status(cx);
                                }))
                                .child(icon("refresh-cw", 12.5, theme.muted))
                                .child("Docker prüfen"),
                        ),
                )
                .when_some(build_txt, |card, txt| {
                    card.child(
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
                .child(inline_toggle(
                    theme,
                    "sec-docker-global",
                    tr(lang, "Alle CLI-Agenten standardmäßig dockerizen"),
                    tr(
                        lang,
                        "In den Modi „Nur Docker-Container“ und „Container + PC-Infos“ ist Docker automatisch aktiv.",
                    ),
                    docker_global,
                    false,
                    cx.listener(move |this, _ev, _win, cx| {
                        this.store.data.settings.agent_security.docker.enabled =
                            Some(!docker_global);
                        this.store.mark_settings_dirty();
                        this.sync_settings_to_backend(cx);
                        cx.notify();
                    }),
                ))
                .child(
                    div()
                        .flex()
                        .gap(em(10.0))
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .child(field_caption(theme, "Docker-Image"))
                                .child(app.provider_ui.docker_image_input.clone()),
                        )
                        .child(
                            div()
                                .w(em(110.0))
                                .flex()
                                .flex_col()
                                .child(field_caption(theme, "RAM-Limit"))
                                .child(app.provider_ui.docker_memory_input.clone()),
                        )
                        .child(
                            div()
                                .w(em(90.0))
                                .flex()
                                .flex_col()
                                .child(field_caption(theme, "CPU-Limit"))
                                .child(app.provider_ui.docker_cpu_input.clone()),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(em(8.0))
                        .child(
                            div()
                                .text_size(em(12.0))
                                .text_color(theme.muted)
                                .child("Container-Netzwerk"),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(em(6.0))
                                .children(
                                    [("bridge", "Bridge (API-Zugriff)"), ("none", "Offline (none)")]
                                        .into_iter()
                                        .map(|(net, lbl)| {
                                            let active = docker_network == net;
                                            btn(theme)
                                                .id(SharedString::from(format!("sec-net-{net}")))
                                                .px(em(9.0))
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
                                                    this.store
                                                        .data
                                                        .settings
                                                        .agent_security
                                                        .docker
                                                        .network = Some(net.to_owned());
                                                    this.store.mark_settings_dirty();
                                                    this.sync_settings_to_backend(cx);
                                                    cx.notify();
                                                }))
                                                .child(lbl)
                                        }),
                                ),
                        ),
                )
                .child(h_divider(theme))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(em(6.0))
                        .child(field_caption(theme, "Dockerisierung pro KI-Agent"))
                        .children(DOCKER_PROVIDERS.iter().map(|&pid| {
                            let meta = provider_meta(pid);
                            let strict_mode = matches!(
                                active_mode,
                                "container-only" | "container-host-info"
                            );
                            let provider_enabled = docker
                                .providers
                                .get(pid)
                                .copied()
                                .unwrap_or(docker_global);
                            let enabled = strict_mode || provider_enabled;
                            let prog = app.docker_progress.get(pid);
                            let busy = prog.is_some();
                            let auth_status = app.provider_ui.docker_auth_statuses.get(pid);
                            let auth_known = pid != "acp" && auth_status.is_some();
                            let auth_ok = auth_status
                                .and_then(|v| v["authenticated"].as_bool())
                                .unwrap_or(false);
                            let pid_toggle = pid.to_owned();
                            let pid_inst = pid.to_owned();
                            let pid_login = pid.to_owned();
                            let pid_term = pid.to_owned();
                            let can_install = pid != "acp";

                            div()
                                .px(em(10.0))
                                .py(em(7.0))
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
                                        .gap(em(8.0))
                                        .child(
                                            div()
                                                .text_size(em(12.0))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(theme.text)
                                                .child(meta.name),
                                        )
                                        .child(badge(
                                            theme,
                                            if enabled { "Docker" } else { "Host" },
                                            if enabled { theme.accent } else { theme.subtle },
                                            if enabled {
                                                theme.accent_soft
                                            } else {
                                                theme.overlay
                                            },
                                        ))
                                        .when(enabled && auth_known, |row| {
                                            row.child(badge(
                                                theme,
                                                if auth_ok {
                                                    "Docker-Auth OK"
                                                } else {
                                                    "Auth fehlt"
                                                },
                                                if auth_ok { theme.ok } else { theme.warn },
                                                if auth_ok {
                                                    theme.ok_soft
                                                } else {
                                                    theme.warn_soft
                                                },
                                            ))
                                        }),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(em(5.0))
                                        .when(can_install, |r| {
                                            r.child(
                                                btn(theme)
                                                    .id(SharedString::from(format!(
                                                        "sec-d-inst-{pid}"
                                                    )))
                                                    .px(em(7.0))
                                                    .py(em(3.5))
                                                    .text_size(em(11.0))
                                                    .on_click(cx.listener(
                                                        move |this, _ev, _win, cx| {
                                                            if !busy {
                                                                this.install_docker_provider(
                                                                    &pid_inst, cx,
                                                                );
                                                            }
                                                        },
                                                    ))
                                                    .child(if busy {
                                                        "Installiert …"
                                                    } else {
                                                        "CLI im Image"
                                                    }),
                                            )
                                            .child(
                                                btn(theme)
                                                    .id(SharedString::from(format!(
                                                        "sec-d-login-{pid}"
                                                    )))
                                                    .px(em(7.0))
                                                    .py(em(3.5))
                                                    .text_size(em(11.0))
                                                    .bg(if enabled && auth_known && !auth_ok {
                                                        theme.warn_soft
                                                    } else {
                                                        theme.surface
                                                    })
                                                    .border_color(
                                                        if enabled && auth_known && !auth_ok {
                                                            theme.warn
                                                        } else {
                                                            theme.border
                                                        },
                                                    )
                                                    .on_click(cx.listener(
                                                        move |this, _ev, _win, cx| {
                                                            this.open_docker_login(&pid_login, cx);
                                                        },
                                                    ))
                                                    .child(icon(
                                                        "log-in",
                                                        11.5,
                                                        if enabled && auth_known && !auth_ok {
                                                            theme.warn
                                                        } else {
                                                            theme.muted
                                                        },
                                                    ))
                                                    .child("Login"),
                                            )
                                        })
                                        .child(
                                            btn(theme)
                                                .id(SharedString::from(format!(
                                                    "sec-d-term-{pid}"
                                                )))
                                                .px(em(7.0))
                                                .py(em(3.5))
                                                .text_size(em(11.0))
                                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                                    this.open_docker_terminal(&pid_term, cx);
                                                }))
                                                .child(icon("terminal", 11.5, theme.muted))
                                                .child("Shell"),
                                        )
                                        .child(
                                            btn(theme)
                                                .id(SharedString::from(format!(
                                                    "sec-d-tog-{pid}"
                                                )))
                                                .px(em(8.0))
                                                .py(em(3.5))
                                                .text_size(em(11.0))
                                                .bg(if enabled {
                                                    theme.accent_soft
                                                } else {
                                                    theme.surface
                                                })
                                                .border_color(if enabled {
                                                    theme.accent
                                                } else {
                                                    theme.border
                                                })
                                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                                    if strict_mode {
                                                        return;
                                                    }
                                                    this.store
                                                        .data
                                                        .settings
                                                        .agent_security
                                                        .docker
                                                        .providers
                                                        .insert(
                                                            pid_toggle.clone(),
                                                            !provider_enabled,
                                                        );
                                                    this.store.mark_settings_dirty();
                                                    this.sync_settings_to_backend(cx);
                                                    cx.notify();
                                                }))
                                                .child(if strict_mode {
                                                    "Pflicht"
                                                } else if provider_enabled {
                                                    "Aktiv"
                                                } else {
                                                    "Aktivieren"
                                                }),
                                        ),
                                )
                        })),
                ),
        )
        // Card 3: Experimental CodeArt
        .child(
            section_card(theme)
                .child(
                    div()
                        .flex()
                        .items_start()
                        .justify_between()
                        .gap(em(10.0))
                        .child(card_title(
                            theme,
                            tr(lang, "Experimental: CodeArt (Selbst-gecodete Tools)"),
                            Some(tr(
                                lang,
                                "Ersetzt vordefinierte Tools und MCP-Server: die KI programmiert ihre Werkzeuge in Code (Node.js, TypeScript, Python, Shell) selbst und führt sie im gewählten Sicherheits-/Docker-Modus aus.",
                            )),
                        ))
                        .child(badge(theme, "EXPERIMENTAL", theme.warn, theme.warn_soft)),
                )
                .child(inline_toggle(
                    theme,
                    "sec-exp-codeart",
                    tr(lang, "CodeArt statt Tools & MCP verwenden"),
                    tr(
                        lang,
                        "Funktioniert mit allen Anbietern (auch API, Ollama und lokalen Modellen). Wiederverwendbare Tools landen in .quorum/codeart-tools/.",
                    ),
                    codeart_on,
                    false,
                    cx.listener(move |this, _ev, _win, cx| {
                        this.store.data.settings.experimental.code_art = Some(!codeart_on);
                        this.store.mark_settings_dirty();
                        this.sync_settings_to_backend(cx);
                        cx.notify();
                    }),
                ))
                .when(codeart_on, |card| {
                    card.child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(em(8.0))
                            .child(
                                div()
                                    .text_size(em(12.0))
                                    .text_color(theme.muted)
                                    .child("Bevorzugte CodeArt-Runtime"),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap(em(5.0))
                                    .children(
                                        [
                                            ("auto", "Auto"),
                                            ("node", "Node.js / TS"),
                                            ("python", "Python"),
                                            ("sh", "Shell"),
                                        ]
                                        .into_iter()
                                        .map(|(rt, lbl)| {
                                            let active = codeart_runtime == rt;
                                            btn(theme)
                                                .id(SharedString::from(format!("sec-ca-rt-{rt}")))
                                                .px(em(8.0))
                                                .py(em(3.5))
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
                                                .on_click(cx.listener(
                                                    move |this, _ev, _win, cx| {
                                                        this.store
                                                            .data
                                                            .settings
                                                            .experimental
                                                            .code_art_runtime =
                                                            Some(rt.to_owned());
                                                        this.store.mark_settings_dirty();
                                                        this.sync_settings_to_backend(cx);
                                                        cx.notify();
                                                    },
                                                ))
                                                .child(lbl)
                                        }),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(em(8.0))
                            .child(
                                div()
                                    .text_size(em(12.0))
                                    .text_color(theme.muted)
                                    .child(tr(lang, "Max. automatische CodeArt-Runden")),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap(em(5.0))
                                    .children(CODEART_MAX_STEPS_CHOICES.iter().map(
                                        |&(steps, label)| {
                                            let active = codeart_max_steps == steps;
                                            let is_infinite = steps == CODEART_MAX_STEPS_INFINITE;
                                            btn(theme)
                                                .id(SharedString::from(format!(
                                                    "sec-ca-steps-{steps}"
                                                )))
                                                .px(em(8.0))
                                                .py(em(3.5))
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
                                                .when(is_infinite, |button| {
                                                    button.tooltip(simple_tooltip(
                                                        *theme,
                                                        tr(
                                                            lang,
                                                            "Unbegrenzt (läuft bis zur finalen Antwort oder Abbruch)",
                                                        ),
                                                        None,
                                                    ))
                                                })
                                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                                    this.store
                                                        .data
                                                        .settings
                                                        .experimental
                                                        .code_art_max_steps = Some(steps);
                                                    this.store.mark_settings_dirty();
                                                    this.sync_settings_to_backend(cx);
                                                    cx.notify();
                                                }))
                                                .child(label)
                                        },
                                    )),
                            ),
                    )
                    .child(inline_toggle(
                        theme,
                        "sec-ca-persist",
                        "Selbst-gecodete Tools dauerhaft speichern",
                        "Speichert mit save=true markierte Tools unter .quorum/codeart-tools/ zur Wiederverwendung.",
                        codeart_persist,
                        false,
                        cx.listener(move |this, _ev, _win, cx| {
                            this.store
                                .data
                                .settings
                                .experimental
                                .code_art_persist_tools = Some(!codeart_persist);
                            this.store.mark_settings_dirty();
                            this.sync_settings_to_backend(cx);
                            cx.notify();
                        }),
                    ))
                }),
        )
        .into_any_element()
}
