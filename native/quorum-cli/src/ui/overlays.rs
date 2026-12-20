use crate::app::{OverlayState, QuorumTuiApp};
use crate::backend::catalog::{efforts_for, modes_for, provider_meta};
use crate::theme::{TuiTheme, rgb_u32};
use crate::ui::markdown::truncate_display;
use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Clear, Paragraph},
};

pub fn render_overlay(frame: &mut Frame, root: Rect, app: &QuorumTuiApp, theme: &TuiTheme) {
    let Some(overlay) = &app.overlay else {
        return;
    };
    match overlay {
        OverlayState::CommandPalette { query, selected } => {
            render_palette(frame, root, app, query, *selected, theme);
        }
        OverlayState::ModelPicker {
            query,
            selected,
            section,
        } => {
            render_model_picker(frame, root, app, query, *selected, *section, theme);
        }
        OverlayState::RenameChat { buffer, .. } => {
            render_rename_modal(frame, root, buffer, theme);
        }
        OverlayState::ConnectModal {
            host_input,
            secret_input,
            field,
            relay_mode,
        } => {
            render_connect_modal(
                frame,
                root,
                host_input,
                secret_input,
                *field,
                *relay_mode,
                theme,
            );
        }
        OverlayState::Help => {
            render_help_modal(frame, root, theme);
        }
    }
}

fn centered_rect(root: Rect, w_pct: u16, max_w: u16, max_h: u16) -> Rect {
    let w = ((u32::from(root.width) * u32::from(w_pct)) / 100)
        .min(u32::from(max_w))
        .min(u32::from(root.width.saturating_sub(2))) as u16;
    let h = max_h.min(root.height.saturating_sub(2)).max(6);
    let x = root.x + root.width.saturating_sub(w) / 2;
    let y = root.y + root.height.saturating_sub(h) / 2;
    Rect::new(x, y, w.max(24), h)
}

fn render_palette(
    frame: &mut Frame,
    root: Rect,
    app: &QuorumTuiApp,
    query: &str,
    selected: usize,
    theme: &TuiTheme,
) {
    let items = app.palette_items(query);
    let area = centered_rect(root, 72, 74, 18);
    frame.render_widget(Clear, area);

    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(theme.accent))
        .style(Style::default().bg(theme.elevated))
        .title(Span::styled(
            " ⌘ Befehlspalette & Schnellwechsel ",
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ))
        .title_bottom(
            Line::from(Span::styled(
                " ↑/↓ Wählen · Enter Ausführen · Esc Schließen ",
                Style::default().fg(theme.subtle),
            ))
            .alignment(Alignment::Right),
        );
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(2), Constraint::Min(1)])
        .split(inner);

    let search = vec![
        Line::from(vec![
            Span::styled(" ⌕ ", Style::default().fg(theme.accent)),
            Span::styled(
                if query.is_empty() {
                    "Tippe Befehl oder Chat-Namen …".to_owned()
                } else {
                    format!("{query}▏")
                },
                Style::default().fg(if query.is_empty() {
                    theme.subtle
                } else {
                    theme.text
                }),
            ),
        ]),
        Line::from(Span::styled(
            "─".repeat(chunks[0].width as usize),
            Style::default().fg(theme.border),
        )),
    ];
    frame.render_widget(Paragraph::new(search), chunks[0]);

    let vis = chunks[1].height as usize;
    let offset = selected.saturating_sub(vis.saturating_sub(2));
    let rows: Vec<Line<'static>> = if items.is_empty() {
        vec![Line::from(Span::styled(
            "  Keine Treffer.",
            Style::default().fg(theme.subtle),
        ))]
    } else {
        items
            .iter()
            .enumerate()
            .skip(offset)
            .take(vis)
            .map(|(i, item)| {
                let active = i == selected;
                let bg = if active { theme.accent } else { theme.elevated };
                let fg = if active { theme.accent_fg } else { theme.text };
                let sub = if active { theme.accent_fg } else { theme.muted };
                let max_l = chunks[1].width.saturating_sub(22) as usize;
                Line::from(vec![
                    Span::styled(
                        format!(" {:<10} ", item.group),
                        Style::default().fg(sub).bg(bg),
                    ),
                    Span::styled(
                        truncate_display(&item.label, max_l),
                        Style::default().fg(fg).bg(bg).add_modifier(if active {
                            Modifier::BOLD
                        } else {
                            Modifier::empty()
                        }),
                    ),
                    Span::styled(
                        format!("  {} ", item.shortcut),
                        Style::default().fg(sub).bg(bg),
                    ),
                ])
            })
            .collect()
    };
    frame.render_widget(Paragraph::new(rows), chunks[1]);
}

fn render_model_picker(
    frame: &mut Frame,
    root: Rect,
    app: &QuorumTuiApp,
    query: &str,
    selected: usize,
    section: usize,
    theme: &TuiTheme,
) {
    let area = centered_rect(root, 78, 82, 22);
    frame.render_widget(Clear, area);

    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(theme.accent))
        .style(Style::default().bg(theme.elevated))
        .title(Span::styled(
            " Modell, Modus & Denktiefe (Tab wechselt Bereich) ",
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ))
        .title_bottom(
            Line::from(Span::styled(
                " Tab: Bereich · ↑/↓: Wählen · Enter: Übernehmen · Esc: Schließen ",
                Style::default().fg(theme.subtle),
            ))
            .alignment(Alignment::Right),
        );
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Length(2),
            Constraint::Min(1),
        ])
        .split(inner);

    let tabs = ["1: Modelle", "2: Berechtigung", "3: Denktiefe (Effort)"];
    let tab_spans: Vec<Span> = tabs
        .into_iter()
        .enumerate()
        .flat_map(|(i, label)| {
            let active = i == section;
            let bg = if active { theme.accent } else { theme.surface };
            let fg = if active { theme.accent_fg } else { theme.muted };
            [
                Span::styled(
                    format!(" {label} "),
                    Style::default().fg(fg).bg(bg).add_modifier(if active {
                        Modifier::BOLD
                    } else {
                        Modifier::empty()
                    }),
                ),
                Span::raw(" "),
            ]
        })
        .collect();
    frame.render_widget(Paragraph::new(Line::from(tab_spans)), chunks[0]);

    let search_line = Line::from(vec![
        Span::styled(" ⌕ ", Style::default().fg(theme.accent)),
        Span::styled(
            if section != 0 {
                "Wähle mit ↑/↓ und Enter".to_owned()
            } else if query.is_empty() {
                "Anbieter oder Modell suchen …".to_owned()
            } else {
                format!("{query}▏")
            },
            Style::default().fg(if query.is_empty() || section != 0 {
                theme.subtle
            } else {
                theme.text
            }),
        ),
    ]);
    frame.render_widget(Paragraph::new(search_line), chunks[1]);

    let vis = chunks[2].height as usize;
    let offset = selected.saturating_sub(vis.saturating_sub(2));
    let active_prov = app
        .active_session()
        .map_or(app.data.settings.default_provider.as_str(), |s| {
            s.provider.as_str()
        });

    let rows: Vec<Line<'static>> = match section {
        1 => modes_for(active_prov)
            .iter()
            .enumerate()
            .map(|(i, m)| {
                let active = i == selected;
                let bg = if active { theme.accent } else { theme.elevated };
                let fg = if active { theme.accent_fg } else { theme.text };
                let sub = if active { theme.accent_fg } else { theme.muted };
                Line::from(vec![
                    Span::styled(
                        format!(" {:<14}", m.label),
                        Style::default().fg(fg).bg(bg).add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(format!(" ({:<5}) ", m.id), Style::default().fg(sub).bg(bg)),
                    Span::styled(m.hint, Style::default().fg(sub).bg(bg)),
                ])
            })
            .collect(),
        2 => {
            let effs = efforts_for(active_prov);
            if effs.is_empty() {
                vec![Line::from(Span::styled(
                    "  Dieser Anbieter unterstützt keine Effort-Stufen.",
                    Style::default().fg(theme.subtle),
                ))]
            } else {
                effs.iter()
                    .enumerate()
                    .map(|(i, e)| {
                        let active = i == selected;
                        let bg = if active { theme.accent } else { theme.elevated };
                        let fg = if active { theme.accent_fg } else { theme.text };
                        Line::from(Span::styled(
                            format!("  Effort: {e}"),
                            Style::default().fg(fg).bg(bg).add_modifier(if active {
                                Modifier::BOLD
                            } else {
                                Modifier::empty()
                            }),
                        ))
                    })
                    .collect()
            }
        }
        _ => {
            let choices = app.picker_model_choices(query);
            choices
                .iter()
                .enumerate()
                .skip(offset)
                .take(vis)
                .map(|(i, (pid, model))| {
                    let active = i == selected;
                    let pm = provider_meta(pid);
                    let installed = app.statuses.get(pid).is_some_and(|s| s.installed);
                    let bg = if active { theme.accent } else { theme.elevated };
                    let fg = if active { theme.accent_fg } else { theme.text };
                    let sub = if active { theme.accent_fg } else { theme.muted };
                    let badge = if installed { "✓" } else { "·" };
                    Line::from(vec![
                        Span::styled(
                            format!(" {badge} "),
                            Style::default()
                                .fg(if active {
                                    theme.accent_fg
                                } else {
                                    rgb_u32(pm.color)
                                })
                                .bg(bg),
                        ),
                        Span::styled(
                            format!("{:<12} ", truncate_display(pm.name, 12)),
                            Style::default().fg(sub).bg(bg),
                        ),
                        Span::styled(
                            truncate_display(&model.label, 28),
                            Style::default().fg(fg).bg(bg).add_modifier(Modifier::BOLD),
                        ),
                        Span::styled(
                            format!("  {}", truncate_display(&model.id, 24)),
                            Style::default().fg(sub).bg(bg),
                        ),
                    ])
                })
                .collect()
        }
    };
    frame.render_widget(Paragraph::new(rows), chunks[2]);
}

fn render_rename_modal(frame: &mut Frame, root: Rect, buffer: &str, theme: &TuiTheme) {
    let area = centered_rect(root, 55, 56, 6);
    frame.render_widget(Clear, area);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(theme.accent))
        .style(Style::default().bg(theme.elevated))
        .title(Span::styled(
            " Chat umbenennen (Enter speichern · Esc abbrechen) ",
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    frame.render_widget(
        Paragraph::new(format!(" {buffer}▏"))
            .style(Style::default().fg(theme.text).bg(theme.surface)),
        inner,
    );
}

fn render_connect_modal(
    frame: &mut Frame,
    root: Rect,
    host_input: &str,
    secret_input: &str,
    field: usize,
    relay_mode: bool,
    theme: &TuiTheme,
) {
    let area = centered_rect(root, 62, 64, 11);
    frame.render_widget(Clear, area);
    let mode_label = if relay_mode {
        "Relay-Verbindung (Tab: Feld · Ctrl+R: LAN)"
    } else {
        "Direkt-LAN-Verbindung (Tab: Feld · Ctrl+R: Relay)"
    };
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(theme.accent))
        .style(Style::default().bg(theme.elevated))
        .title(Span::styled(
            format!(" {mode_label} "),
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ))
        .title_bottom(
            Line::from(Span::styled(
                " Enter: Verbinden · Esc: Abbrechen ",
                Style::default().fg(theme.subtle),
            ))
            .alignment(Alignment::Right),
        );
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let l1 = if relay_mode {
        "Relay-URL (z. B. wss://relay.example.com):"
    } else {
        "Host:Port (z. B. 192.168.1.50:4889):"
    };
    let l2 = if relay_mode {
        "Relay-Code:"
    } else {
        "Passwort oder 6-stelliger Code (optional):"
    };
    let lines = vec![
        Line::from(Span::styled(l1, Style::default().fg(theme.muted))),
        Line::from(Span::styled(
            format!(" {}{}", host_input, if field == 0 { "▏" } else { "" }),
            Style::default().fg(theme.text).bg(if field == 0 {
                theme.surface
            } else {
                theme.elevated
            }),
        )),
        Line::default(),
        Line::from(Span::styled(l2, Style::default().fg(theme.muted))),
        Line::from(Span::styled(
            format!(" {}{}", secret_input, if field == 1 { "▏" } else { "" }),
            Style::default().fg(theme.text).bg(if field == 1 {
                theme.surface
            } else {
                theme.elevated
            }),
        )),
    ];
    frame.render_widget(Paragraph::new(lines), inner);
}

fn render_help_modal(frame: &mut Frame, root: Rect, theme: &TuiTheme) {
    let area = centered_rect(root, 72, 74, 21);
    frame.render_widget(Clear, area);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(theme.accent))
        .style(Style::default().bg(theme.elevated))
        .title(Span::styled(
            " Quorum CLI — Tastenkürzel (Esc zum Schließen) ",
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let rows = [
        ("Ctrl+K", "Befehlspalette & Chat-Schnellwechsel"),
        ("Ctrl+M / F2", "Modell, Anbieter, Modus & Effort wählen"),
        ("Ctrl+B", "Chats-Seitenleiste ein-/ausblenden"),
        ("Ctrl+G / F3", "Kontext-Dock (Dateien, Git Diff, Tools)"),
        ("Ctrl+N / Ctrl+T", "Neuer Chat / Neuer Chat-Tab"),
        (
            "Ctrl+W / Alt+1..9",
            "Tab schließen / Zwischen Tabs wechseln",
        ),
        (
            "Tab / Shift+Tab",
            "Fokus wechseln (Sidebar ↔ Chat ↔ Composer ↔ Dock)",
        ),
        ("F4 / F5 / F6", "Remote · Workflows · Nutzung & Limits"),
        (
            "F7 / F8 / F9",
            "CLI-Tools · Workspace-Pläne · Einstellungen",
        ),
        (
            "PgUp / PgDn / Maus",
            "Im Chat scrollen (End springt nach unten)",
        ),
        ("t (im Chat)", "Gedankengänge (Thinking) ein-/ausklappen"),
        ("Ctrl+Z (Toast)", "Gelöschten Chat wiederherstellen (Undo)"),
        ("Esc", "Menü schließen / Laufenden Agenten stoppen"),
        ("Ctrl+Q", "Quorum CLI sauber beenden"),
    ];
    let lines: Vec<Line<'static>> = rows
        .into_iter()
        .map(|(k, desc)| {
            Line::from(vec![
                Span::styled(
                    format!(" {:<18} ", k),
                    Style::default()
                        .fg(theme.accent)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(desc, Style::default().fg(theme.text)),
            ])
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), inner);
}
