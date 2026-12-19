use crate::app::{ActiveView, QuorumTuiApp};
use crate::backend::catalog::{cli_diagnostics, ordered_providers, provider_meta};
use crate::backend::remote_client::RemoteClientStatus;
use crate::theme::{TuiTheme, rgb_u32, spinner_glyph};
use crate::ui::markdown::{render_markdown_lines, truncate_display};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, List, ListItem, Paragraph, Wrap},
};

pub fn render_secondary_view(frame: &mut Frame, area: Rect, app: &QuorumTuiApp, theme: &TuiTheme) {
    match app.view {
        ActiveView::Remote => render_remote_view(frame, area, app, theme),
        ActiveView::Workflows => render_workflows_view(frame, area, app, theme),
        ActiveView::Usage => render_usage_view(frame, area, app, theme),
        ActiveView::Tools => render_tools_view(frame, area, app, theme),
        ActiveView::Plans => render_plans_view(frame, area, app, theme),
        ActiveView::Settings => crate::ui::settings::render_settings_view(frame, area, app, theme),
        ActiveView::Chat => {}
    }
}

fn render_remote_view(frame: &mut Frame, area: Rect, app: &QuorumTuiApp, theme: &TuiTheme) {
    let chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(46), Constraint::Percentage(54)])
        .split(area);

    // Left: This Server / Host Control
    let host = &app.remote_host;
    let host_block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(theme.border))
        .style(Style::default().bg(theme.island))
        .title(Span::styled(
            " Dieser Server (Remote Host) ",
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ));
    let host_inner = host_block.inner(chunks[0]);
    frame.render_widget(host_block, chunks[0]);

    let status_dot = if host.listening {
        Span::styled(
            "● Aktiv",
            Style::default().fg(theme.ok).add_modifier(Modifier::BOLD),
        )
    } else {
        Span::styled("○ Gestoppt", Style::default().fg(theme.subtle))
    };
    let mut host_lines = vec![
        Line::from(vec![
            Span::styled(" Status: ", Style::default().fg(theme.muted)),
            status_dot,
            Span::styled(
                format!("   Port: {}", if host.port > 0 { host.port } else { 4889 }),
                Style::default().fg(theme.muted),
            ),
        ]),
        Line::from(vec![
            Span::styled(" Kopplungscode: ", Style::default().fg(theme.muted)),
            Span::styled(
                if host.pairing_code.is_empty() {
                    "------".to_owned()
                } else {
                    host.pairing_code.clone()
                },
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                if host.has_password {
                    "   [Argon2-Passwort aktiv]"
                } else {
                    "   [Kein Passwort]"
                },
                Style::default().fg(if host.has_password {
                    theme.ok
                } else {
                    theme.subtle
                }),
            ),
        ]),
    ];

    if !host.addresses.is_empty() {
        let addrs: Vec<String> = host
            .addresses
            .iter()
            .map(|ip| format!("{ip}:{}", host.port))
            .collect();
        host_lines.push(Line::from(vec![
            Span::styled(" LAN: ", Style::default().fg(theme.muted)),
            Span::styled(addrs.join(" · "), Style::default().fg(theme.text)),
        ]));
    }
    if host.relay_enabled {
        host_lines.push(Line::from(vec![
            Span::styled(" Relay: ", Style::default().fg(theme.muted)),
            Span::styled(
                if host.relay_connected {
                    format!("Verbunden ({})", host.relay_code)
                } else {
                    "Verbinde …".to_owned()
                },
                Style::default().fg(if host.relay_connected {
                    theme.ok
                } else {
                    theme.warn
                }),
            ),
        ]));
    }
    if let Some(err) = &host.error {
        host_lines.push(Line::from(Span::styled(
            format!(" Fehler: {err}"),
            Style::default().fg(theme.bad),
        )));
    }

    host_lines.push(Line::default());
    host_lines.push(Line::from(Span::styled(
        " Aktionen: [h] Host ein/aus · [g] Neuer Code · [r] Aktualisieren",
        Style::default().fg(theme.accent),
    )));
    host_lines.push(Line::default());

    if !host.pending_pairs.is_empty() {
        host_lines.push(Line::from(Span::styled(
            " Offene Kopplungsanfragen ([y] Zulassen · [n] Ablehnen):",
            Style::default().fg(theme.warn).add_modifier(Modifier::BOLD),
        )));
        for req in &host.pending_pairs {
            host_lines.push(Line::from(vec![
                Span::styled(
                    format!("  ▸ {} ", req.device_name),
                    Style::default().fg(theme.text),
                ),
                Span::styled(
                    format!("[{}] via {}", req.confirm_code, req.via),
                    Style::default().fg(theme.warn),
                ),
            ]));
        }
        host_lines.push(Line::default());
    }

    host_lines.push(Line::from(Span::styled(
        format!(" Verbundene Clients ({}):", host.clients.len()),
        Style::default()
            .fg(theme.muted)
            .add_modifier(Modifier::BOLD),
    )));
    if host.clients.is_empty() {
        host_lines.push(Line::from(Span::styled(
            "  Keine aktiven Verbindungen.",
            Style::default().fg(theme.subtle),
        )));
    } else {
        for client in &host.clients {
            host_lines.push(Line::from(vec![
                Span::styled("  ● ", Style::default().fg(theme.ok)),
                Span::styled(client.device_name.clone(), Style::default().fg(theme.text)),
                Span::styled(
                    format!(" ({})", client.via),
                    Style::default().fg(theme.subtle),
                ),
            ]));
        }
    }
    frame.render_widget(
        Paragraph::new(host_lines).wrap(Wrap { trim: false }),
        host_inner,
    );

    // Right: Remote Client (Connect to another Desktop or Server)
    let client_block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(theme.accent))
        .style(Style::default().bg(theme.island))
        .title(Span::styled(
            " Remote-Client ([c] Verbinden · [x] Trennen) ",
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ));
    let client_inner = client_block.inner(chunks[1]);
    frame.render_widget(client_block, chunks[1]);

    match &app.remote_status {
        RemoteClientStatus::Connected { host_name, via } => {
            render_connected_remote_pane(frame, client_inner, app, host_name, via, theme);
        }
        other => {
            let mut lines = Vec::new();
            match other {
                RemoteClientStatus::Disconnected => {
                    lines.push(Line::from(Span::styled(
                        " Nicht verbunden. Drücke [c] um einen LAN-Host oder Relay zu verbinden.",
                        Style::default().fg(theme.muted),
                    )));
                }
                RemoteClientStatus::Connecting { label } => {
                    lines.push(Line::from(Span::styled(
                        format!(" {} Verbinde mit {label} …", spinner_glyph(app.tick)),
                        Style::default().fg(theme.accent),
                    )));
                }
                RemoteClientStatus::PendingConfirm {
                    confirm_code,
                    host_name,
                } => {
                    lines.push(Line::from(Span::styled(
                        format!(" Bestätigung auf „{host_name}“ ausstehend — Code: {confirm_code}"),
                        Style::default().fg(theme.warn).add_modifier(Modifier::BOLD),
                    )));
                }
                RemoteClientStatus::Error { message } => {
                    lines.push(Line::from(Span::styled(
                        format!(" ✗ {message}"),
                        Style::default().fg(theme.bad),
                    )));
                }
                RemoteClientStatus::Connected { .. } => {}
            }
            lines.push(Line::default());
            lines.push(Line::from(Span::styled(
                format!(
                    " Gespeicherte Hosts ({}) — ↑/↓ & Enter verbinden · [d] Löschen:",
                    app.remote_client.saved_hosts.len()
                ),
                Style::default()
                    .fg(theme.muted)
                    .add_modifier(Modifier::BOLD),
            )));
            for (i, saved) in app.remote_client.saved_hosts.iter().enumerate() {
                let sel = i == app.view_cursor;
                let bg = if sel { theme.elevated } else { theme.island };
                lines.push(Line::from(vec![
                    Span::styled(
                        if sel { " ▸ " } else { "   " },
                        Style::default().fg(theme.accent).bg(bg),
                    ),
                    Span::styled(saved.label.clone(), Style::default().fg(theme.text).bg(bg)),
                ]));
            }
            frame.render_widget(
                Paragraph::new(lines).wrap(Wrap { trim: false }),
                client_inner,
            );
        }
    }
}

fn render_connected_remote_pane(
    frame: &mut Frame,
    area: Rect,
    app: &QuorumTuiApp,
    host_name: &str,
    via: &str,
    theme: &TuiTheme,
) {
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Min(3),
            Constraint::Length(2),
        ])
        .split(area);

    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(
                " ● Verbunden: ",
                Style::default().fg(theme.ok).add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!("{host_name} ({via})"),
                Style::default().fg(theme.text),
            ),
            Span::styled(
                " · ↑/↓ Chat · Enter senden · [s] Stopp · [x] Trennen",
                Style::default().fg(theme.subtle),
            ),
        ])),
        rows[0],
    );

    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(34), Constraint::Percentage(66)])
        .split(rows[1]);

    let sessions = app
        .remote_state
        .as_ref()
        .and_then(|s| s["sessions"].as_array())
        .cloned()
        .unwrap_or_default();
    let max_t = cols[0].width.saturating_sub(4) as usize;
    let items: Vec<ListItem> = sessions
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let id = s["id"].as_str().unwrap_or_default();
            let title = s["title"].as_str().unwrap_or("Chat");
            let selected = app.remote_session_id.as_deref() == Some(id) || i == app.view_cursor;
            let bg = if selected {
                theme.elevated
            } else {
                theme.island
            };
            ListItem::new(Line::from(Span::styled(
                format!(" {}", truncate_display(title, max_t)),
                Style::default().fg(if selected { theme.accent } else { theme.text }),
            )))
            .style(Style::default().bg(bg))
        })
        .collect();
    frame.render_widget(
        List::new(items).block(
            Block::default()
                .borders(Borders::RIGHT)
                .border_style(Style::default().fg(theme.border)),
        ),
        cols[0],
    );

    let mut msg_lines: Vec<Line<'static>> = Vec::new();
    if let Some(sid) = app.remote_session_id.as_deref()
        && let Some(msgs) = app
            .remote_state
            .as_ref()
            .and_then(|s| s.get("details")?.get(sid)?.get("messages")?.as_array())
    {
        for msg in msgs {
            let role = msg["role"].as_str().unwrap_or("assistant");
            let text = msg["blocks"]
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter_map(|b| b["text"].as_str())
                        .collect::<Vec<_>>()
                        .join("\n")
                })
                .unwrap_or_default();
            msg_lines.push(Line::from(Span::styled(
                if role == "user" {
                    "▸ Du"
                } else {
                    "● Remote"
                },
                Style::default()
                    .fg(if role == "user" {
                        theme.accent
                    } else {
                        theme.ok
                    })
                    .add_modifier(Modifier::BOLD),
            )));
            msg_lines.extend(render_markdown_lines(
                &text,
                cols[1].width.saturating_sub(2) as usize,
                theme,
            ));
            msg_lines.push(Line::default());
        }
    }
    if msg_lines.is_empty() {
        msg_lines.push(Line::from(Span::styled(
            " Wähle links einen Remote-Chat aus.",
            Style::default().fg(theme.subtle),
        )));
    }
    let skip = msg_lines.len().saturating_sub(cols[1].height as usize);
    frame.render_widget(
        Paragraph::new(msg_lines.into_iter().skip(skip).collect::<Vec<_>>()),
        cols[1],
    );

    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(
                " Remote › ",
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!("{}▏", app.remote_prompt),
                Style::default().fg(theme.text),
            ),
        ]))
        .style(Style::default().bg(theme.surface)),
        rows[2],
    );
}

fn render_workflows_view(frame: &mut Frame, area: Rect, app: &QuorumTuiApp, theme: &TuiTheme) {
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(34), Constraint::Percentage(66)])
        .split(area);

    let list_block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(theme.border))
        .style(Style::default().bg(theme.island))
        .title(Span::styled(
            " Workflows ([n] Neu · [d] Löschen) ",
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ));
    let items: Vec<ListItem> = if app.workflows.is_empty() {
        vec![ListItem::new(Span::styled(
            " Keine Workflows. Drücke [n] zum Anlegen.",
            Style::default().fg(theme.subtle),
        ))]
    } else {
        app.workflows
            .iter()
            .enumerate()
            .map(|(i, wf)| {
                let sel = i == app.view_cursor;
                let bg = if sel { theme.elevated } else { theme.island };
                ListItem::new(Line::from(vec![
                    Span::styled(
                        if sel { " ▸ " } else { "   " },
                        Style::default().fg(theme.accent),
                    ),
                    Span::styled(wf.name.clone(), Style::default().fg(theme.text)),
                    Span::styled(
                        format!(" ({})", wf.nodes.len()),
                        Style::default().fg(theme.subtle),
                    ),
                ]))
                .style(Style::default().bg(bg))
            })
            .collect()
    };
    frame.render_widget(List::new(items).block(list_block), cols[0]);

    let detail_block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(theme.border))
        .style(Style::default().bg(theme.island))
        .title(Span::styled(
            " Pipeline & Ausführung ([Enter] Starten · [s] Stoppen · [r] Reload) ",
            Style::default().fg(theme.text).add_modifier(Modifier::BOLD),
        ));
    let inner = detail_block.inner(cols[1]);
    frame.render_widget(detail_block, cols[1]);

    let mut lines = Vec::new();
    if let Some(wf) = app.workflows.get(app.view_cursor) {
        lines.push(Line::from(vec![
            Span::styled(" Workflow: ", Style::default().fg(theme.muted)),
            Span::styled(
                wf.name.clone(),
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                if app.wf_running_id.is_some() {
                    format!("   {} Läuft …", spinner_glyph(app.tick))
                } else {
                    String::new()
                },
                Style::default().fg(theme.accent),
            ),
        ]));
        lines.push(Line::default());
        for (ni, node) in wf.nodes.iter().enumerate() {
            let prov = node.config["engine"]["provider"]
                .as_str()
                .map(|p| format!(" · {}", provider_meta(p).name))
                .unwrap_or_default();
            lines.push(Line::from(vec![
                Span::styled(
                    format!("  #{:<2} [{:<9}] ", ni + 1, node.kind),
                    Style::default().fg(theme.accent),
                ),
                Span::styled(node.label.clone(), Style::default().fg(theme.text)),
                Span::styled(prov, Style::default().fg(theme.muted)),
            ]));
        }
        lines.push(Line::default());
        lines.push(Line::from(vec![
            Span::styled(" Eingabe: ", Style::default().fg(theme.muted)),
            Span::styled(
                format!("{}▏", app.wf_input),
                Style::default().fg(theme.text),
            ),
        ]));
        if !app.wf_events.is_empty() {
            lines.push(Line::default());
            lines.push(Line::from(Span::styled(
                " Ausgabelog:",
                Style::default()
                    .fg(theme.muted)
                    .add_modifier(Modifier::BOLD),
            )));
            for ev in app.wf_events.iter().rev().take(12).rev() {
                lines.push(Line::from(Span::styled(
                    format!("  {ev}"),
                    Style::default().fg(theme.text),
                )));
            }
        }
    } else {
        lines.push(Line::from(Span::styled(
            " Erstelle links mit [n] einen neuen Workflow (Input → LLM → Output).",
            Style::default().fg(theme.subtle),
        )));
    }
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), inner);
}

fn render_usage_view(frame: &mut Frame, area: Rect, app: &QuorumTuiApp, theme: &TuiTheme) {
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(theme.border))
        .style(Style::default().bg(theme.island))
        .title(Span::styled(
            " Nutzung, Token & Kontingente ([r] Aktualisieren) ",
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let mut lines = Vec::new();
    let mut totals: std::collections::HashMap<&'static str, (u64, u64, u64, f64)> =
        std::collections::HashMap::new();
    for sess in &app.data.sessions {
        let pm = provider_meta(&sess.provider);
        let entry = totals.entry(pm.id).or_default();
        for msg in &sess.messages {
            if let Some(u) = &msg.usage {
                entry.0 += 1;
                entry.1 += u.input_tokens;
                entry.2 += u.output_tokens;
                entry.3 += u.cost_usd.unwrap_or(0.0);
            }
        }
    }

    if let Some(report) = &app.usage_report {
        for day in &report.days {
            let add = |map: &mut std::collections::HashMap<&'static str, (u64, u64, u64, f64)>,
                       pid: &'static str,
                       t: &crate::backend::models::UsageTokens| {
                let e = map.entry(pid).or_default();
                e.0 += t.sessions;
                e.1 += t.input;
                e.2 += t.output;
            };
            add(&mut totals, "claude", &day.claude);
            add(&mut totals, "codex", &day.codex);
            add(&mut totals, "kimi", &day.kimi);
        }
    }

    let max_tok = totals.values().map(|v| v.1 + v.2).max().unwrap_or(1).max(1);
    let anim = ((app.view_anim_ticks as f32) / 14.0).clamp(0.0, 1.0);
    let ease = 1.0 - (1.0 - anim).powi(3);
    let bar_w = inner.width.saturating_sub(48).clamp(8, 36) as usize;

    lines.push(Line::from(Span::styled(
        " Anbieter-Übersicht (lokale Sessions + gescannte CLI-Verläufe):",
        Style::default()
            .fg(theme.muted)
            .add_modifier(Modifier::BOLD),
    )));
    lines.push(Line::default());

    for pid in ordered_providers(&app.data.settings.provider_order) {
        let pm = provider_meta(pid);
        let (msgs, inp, outp, cost) = totals.get(pid).copied().unwrap_or_default();
        let sum = inp + outp;
        if sum == 0 && msgs == 0 {
            continue;
        }
        let filled =
            (((sum as f64 / max_tok as f64) * bar_w as f64) * f64::from(ease)).round() as usize;
        let bar = format!(
            "{}{}",
            "█".repeat(filled.min(bar_w)),
            "░".repeat(bar_w.saturating_sub(filled))
        );
        lines.push(Line::from(vec![
            Span::styled(" ● ", Style::default().fg(rgb_u32(pm.color))),
            Span::styled(
                format!("{:<13} ", pm.name),
                Style::default().fg(theme.text).add_modifier(Modifier::BOLD),
            ),
            Span::styled(bar, Style::default().fg(rgb_u32(pm.color))),
            Span::styled(
                format!("  {:>8} tok  ${cost:.2}", fmt_compact(sum)),
                Style::default().fg(theme.muted),
            ),
        ]));
    }

    let codex_enabled = !app
        .data
        .settings
        .disabled_providers
        .iter()
        .any(|d| d == "codex");
    if codex_enabled
        && let Some(report) = &app.usage_report
        && let Some(limits) = &report.codex_limits
    {
        lines.push(Line::default());
        lines.push(Line::from(Span::styled(
            " GPT Codex Live-Limits:",
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        )));
        for (label, key) in [("5h-Fenster", "primary"), ("Wochenfenster", "secondary")] {
            if let Some(pct) = limits[key]["usedPercent"].as_f64() {
                let fill = ((pct / 100.0) * 24.0 * f64::from(ease)).round() as usize;
                let col = if pct >= 85.0 {
                    theme.bad
                } else if pct >= 60.0 {
                    theme.warn
                } else {
                    theme.ok
                };
                lines.push(Line::from(vec![
                    Span::styled(format!("  {label:<14} "), Style::default().fg(theme.muted)),
                    Span::styled(
                        format!(
                            "{}{}",
                            "▓".repeat(fill.min(24)),
                            "░".repeat(24_usize.saturating_sub(fill))
                        ),
                        Style::default().fg(col),
                    ),
                    Span::styled(format!("  {pct:.0}%"), Style::default().fg(col)),
                ]));
            }
        }
    }

    if lines.len() <= 2 {
        lines.push(Line::from(Span::styled(
            " Noch keine Nutzungsdaten vorhanden. Drücke [r] zum Scannen.",
            Style::default().fg(theme.subtle),
        )));
    }
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), inner);
}

fn render_tools_view(frame: &mut Frame, area: Rect, app: &QuorumTuiApp, theme: &TuiTheme) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(5), Constraint::Min(4)])
        .split(area);

    let active_p = app.tools_provider.as_str();
    let pm = provider_meta(active_p);
    let installed = app.statuses.get(active_p).is_some_and(|s| s.installed);
    let version = app
        .statuses
        .get(active_p)
        .and_then(|s| s.version.as_deref())
        .unwrap_or("–");
    let diags = cli_diagnostics(active_p);
    let diag_labels: Vec<String> = diags
        .iter()
        .enumerate()
        .map(|(i, d)| format!("[{}] {}", i + 1, d.label))
        .collect();

    let header_block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(theme.border))
        .style(Style::default().bg(theme.island))
        .title(Span::styled(
            " CLI-Werkzeuge & Diagnose ([←/→] Anbieter · [1..4] Ausführen · [r] Neu prüfen) ",
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ));
    let header_lines = vec![
        Line::from(vec![
            Span::styled(" ● ", Style::default().fg(rgb_u32(pm.color))),
            Span::styled(
                pm.name,
                Style::default().fg(theme.text).add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                if installed {
                    format!("  ✓ Installiert ({version})")
                } else {
                    "  ✗ Nicht installiert".to_owned()
                },
                Style::default().fg(if installed { theme.ok } else { theme.bad }),
            ),
        ]),
        Line::from(vec![
            Span::styled(" Schnellbefehle: ", Style::default().fg(theme.muted)),
            Span::styled(diag_labels.join("  "), Style::default().fg(theme.accent)),
        ]),
    ];
    frame.render_widget(Paragraph::new(header_lines).block(header_block), chunks[0]);

    let out_block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(theme.border))
        .style(Style::default().bg(theme.code_bg))
        .title(Span::styled(
            if app.tools_running {
                format!(" {} Ausgabe läuft … ", spinner_glyph(app.tick))
            } else {
                " Ausgabe ".to_owned()
            },
            Style::default().fg(theme.muted),
        ));
    let text = if app.tools_output.is_empty() {
        "Drücke 1..4 für einen Diagnose-Befehl des gewählten Anbieters.".to_owned()
    } else {
        app.tools_output.clone()
    };
    frame.render_widget(
        Paragraph::new(text)
            .block(out_block)
            .style(Style::default().fg(theme.text))
            .wrap(Wrap { trim: false }),
        chunks[1],
    );
}

fn render_plans_view(frame: &mut Frame, area: Rect, app: &QuorumTuiApp, theme: &TuiTheme) {
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(38), Constraint::Percentage(62)])
        .split(area);

    let list_block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(theme.border))
        .style(Style::default().bg(theme.island))
        .title(Span::styled(
            " Workspace-Pläne ([r] Neu laden) ",
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ));
    let items: Vec<ListItem> = if app.plans.is_empty() {
        vec![ListItem::new(Span::styled(
            " Keine gespeicherten Pläne.",
            Style::default().fg(theme.subtle),
        ))]
    } else {
        app.plans
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let sel = i == app.view_cursor;
                let bg = if sel { theme.elevated } else { theme.island };
                ListItem::new(Line::from(vec![
                    Span::styled(
                        if sel { " ▸ " } else { "   " },
                        Style::default().fg(theme.accent),
                    ),
                    Span::styled(p.title.clone(), Style::default().fg(theme.text)),
                    Span::styled(format!(" [{}]", p.status), Style::default().fg(theme.muted)),
                ]))
                .style(Style::default().bg(bg))
            })
            .collect()
    };
    frame.render_widget(List::new(items).block(list_block), cols[0]);

    let detail_block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(theme.border))
        .style(Style::default().bg(theme.island))
        .title(Span::styled(
            " Plan-Details ",
            Style::default().fg(theme.text),
        ));
    let mut lines = Vec::new();
    if let Some(plan) = app.plans.get(app.view_cursor) {
        lines.push(Line::from(Span::styled(
            format!(" {} ({})", plan.title, plan.status),
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        )));
        lines.push(Line::from(Span::styled(
            format!(" Workspace: {}", plan.workspace_root),
            Style::default().fg(theme.subtle),
        )));
        if !plan.summary.is_empty() {
            lines.push(Line::default());
            lines.push(Line::from(Span::styled(
                format!(" Ziel: {}", plan.summary),
                Style::default().fg(theme.text),
            )));
        }
        if !plan.steps.is_empty() {
            lines.push(Line::default());
            lines.push(Line::from(Span::styled(
                " Schritte:",
                Style::default()
                    .fg(theme.muted)
                    .add_modifier(Modifier::BOLD),
            )));
            for step in &plan.steps {
                lines.push(Line::from(Span::styled(
                    format!("  • {step}"),
                    Style::default().fg(theme.text),
                )));
            }
        }
    } else {
        lines.push(Line::from(Span::styled(
            " Wähle links einen Plan aus oder lege Pläne über `quorum-cli plan create` an.",
            Style::default().fg(theme.subtle),
        )));
    }
    frame.render_widget(
        Paragraph::new(lines)
            .block(detail_block)
            .wrap(Wrap { trim: false }),
        cols[1],
    );
}

fn fmt_compact(n: u64) -> String {
    if n >= 1_000_000 {
        return format!("{:.1}M", n as f64 / 1_000_000.0);
    }
    if n >= 1_000 {
        return format!("{:.1}k", n as f64 / 1_000.0);
    }
    n.to_string()
}
