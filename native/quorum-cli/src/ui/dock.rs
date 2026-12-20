use crate::app::{DockTab, FocusArea, QuorumTuiApp};
use crate::backend::models::Block;
use crate::theme::{TuiTheme, spinner_glyph};
use crate::ui::markdown::truncate_display;
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block as RBlock, BorderType, Borders, List, ListItem, Paragraph, Wrap},
};

pub fn render_dock(frame: &mut Frame, area: Rect, app: &QuorumTuiApp, theme: &TuiTheme) {
    if area.width < 16 {
        return;
    }

    let focused = app.focus == FocusArea::Dock;
    let border_color = if focused { theme.accent } else { theme.border };
    let block = RBlock::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(border_color))
        .style(Style::default().bg(theme.island))
        .title(Span::styled(
            " Kontext-Dock ",
            Style::default()
                .fg(if focused { theme.accent } else { theme.text })
                .add_modifier(Modifier::BOLD),
        ));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    if inner.height < 5 {
        return;
    }

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Min(2)])
        .split(inner);

    let tabs = [
        (DockTab::Files, "1:Dateien"),
        (DockTab::Git, "2:Git"),
        (DockTab::Agents, "3:Tools"),
    ];
    let tab_spans: Vec<Span> = tabs
        .into_iter()
        .flat_map(|(tab, label)| {
            let active = app.dock_tab == tab;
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
                Span::styled(" ", Style::default().bg(theme.island)),
            ]
        })
        .collect();
    frame.render_widget(Paragraph::new(Line::from(tab_spans)), chunks[0]);

    match app.dock_tab {
        DockTab::Files => render_files_tab(frame, chunks[1], app, theme),
        DockTab::Git => render_git_tab(frame, chunks[1], app, theme),
        DockTab::Agents => render_agents_tab(frame, chunks[1], app, theme),
    }
}

fn render_files_tab(frame: &mut Frame, area: Rect, app: &QuorumTuiApp, theme: &TuiTheme) {
    let split = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Percentage(45), Constraint::Percentage(55)])
        .split(area);

    let max_w = split[0].width.saturating_sub(4) as usize;
    let items: Vec<ListItem> = if app.dock_files.is_empty() {
        vec![ListItem::new(Span::styled(
            " (leer)",
            Style::default().fg(theme.subtle),
        ))]
    } else {
        app.dock_files
            .iter()
            .enumerate()
            .map(|(i, entry)| {
                let selected = i == app.dock_selected;
                let glyph = if entry.is_dir { "▸ " } else { "  " };
                let color = if entry.is_dir {
                    theme.accent
                } else {
                    theme.text
                };
                let bg = if selected {
                    theme.elevated
                } else {
                    theme.island
                };
                ListItem::new(Line::from(vec![
                    Span::styled(glyph, Style::default().fg(theme.accent)),
                    Span::styled(
                        truncate_display(&entry.name, max_w),
                        Style::default().fg(color),
                    ),
                ]))
                .style(Style::default().bg(bg))
            })
            .collect()
    };
    let h = split[0].height as usize;
    let off = app.dock_selected.saturating_sub(h.saturating_sub(2));
    frame.render_widget(
        List::new(items.into_iter().skip(off).take(h).collect::<Vec<_>>()),
        split[0],
    );

    let preview_title = app
        .dock_preview_title
        .as_deref()
        .unwrap_or("Vorschau (Enter · z=Sandbox-ZIP)");
    let preview_block = RBlock::default()
        .borders(Borders::TOP)
        .border_style(Style::default().fg(theme.border))
        .title(Span::styled(
            format!(" {preview_title} "),
            Style::default().fg(theme.muted),
        ));
    let preview_text = if app.dock_preview.is_empty() {
        "Datei auswählen und Enter drücken.".to_owned()
    } else {
        app.dock_preview.clone()
    };
    frame.render_widget(
        Paragraph::new(preview_text)
            .block(preview_block)
            .style(Style::default().fg(theme.muted).bg(theme.code_bg))
            .wrap(Wrap { trim: false }),
        split[1],
    );
}

fn render_git_tab(frame: &mut Frame, area: Rect, app: &QuorumTuiApp, theme: &TuiTheme) {
    let split = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Percentage(40), Constraint::Percentage(60)])
        .split(area);

    let max_w = split[0].width.saturating_sub(6) as usize;
    let items: Vec<ListItem> = if app.git_files.is_empty() {
        vec![ListItem::new(Span::styled(
            " ✓ Sauberes Arbeitsverzeichnis",
            Style::default().fg(theme.ok),
        ))]
    } else {
        app.git_files
            .iter()
            .enumerate()
            .map(|(i, f)| {
                let selected = i == app.dock_selected;
                let bg = if selected {
                    theme.elevated
                } else {
                    theme.island
                };
                let color = if f.status.contains('?') {
                    theme.accent
                } else if f.status.contains('D') {
                    theme.bad
                } else if f.status.contains('A') {
                    theme.ok
                } else {
                    theme.warn
                };
                ListItem::new(Line::from(vec![
                    Span::styled(
                        format!(" {:<2} ", f.status.trim()),
                        Style::default().fg(color).add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        truncate_display(&f.path, max_w),
                        Style::default().fg(theme.text),
                    ),
                ]))
                .style(Style::default().bg(bg))
            })
            .collect()
    };
    let h = split[0].height as usize;
    let off = app.dock_selected.saturating_sub(h.saturating_sub(2));
    frame.render_widget(
        List::new(items.into_iter().skip(off).take(h).collect::<Vec<_>>()),
        split[0],
    );

    let diff_block = RBlock::default()
        .borders(Borders::TOP)
        .border_style(Style::default().fg(theme.border))
        .title(Span::styled(
            " Git Diff (r: Reload) ",
            Style::default().fg(theme.muted),
        ));
    let diff_lines: Vec<Line<'static>> = if app.git_diff.trim().is_empty() {
        vec![Line::from(Span::styled(
            "Keine Änderungen im Diff.",
            Style::default().fg(theme.subtle),
        ))]
    } else {
        app.git_diff
            .lines()
            .take(120)
            .map(|line| {
                let color = if line.starts_with('+') && !line.starts_with("+++") {
                    theme.ok
                } else if line.starts_with('-') && !line.starts_with("---") {
                    theme.bad
                } else if line.starts_with("@@") {
                    theme.accent
                } else {
                    theme.muted
                };
                Line::from(Span::styled(line.to_owned(), Style::default().fg(color)))
            })
            .collect()
    };
    frame.render_widget(
        Paragraph::new(diff_lines)
            .block(diff_block)
            .style(Style::default().bg(theme.code_bg)),
        split[1],
    );
}

fn render_agents_tab(frame: &mut Frame, area: Rect, app: &QuorumTuiApp, theme: &TuiTheme) {
    let mut lines: Vec<Line<'static>> = Vec::new();
    let max_w = area.width.saturating_sub(4) as usize;

    if let Some(sess) = app.active_session() {
        let is_live = app.running_sessions.contains_key(&sess.id);
        let mut live_ids: std::collections::HashSet<&str> = std::collections::HashSet::new();
        if is_live && let Some(last) = sess.messages.last() {
            live_ids.insert(last.id.as_str());
        }
        let msg_refs: Vec<quorum_core::agents::AgentMessageRef<'_>> = sess
            .messages
            .iter()
            .map(|m| {
                let items = m
                    .blocks
                    .iter()
                    .filter_map(|b| match b {
                        Block::Tool {
                            id,
                            name,
                            input,
                            output,
                            running,
                            is_error,
                            parent_id,
                            status,
                            ..
                        } => {
                            let is_running = running.unwrap_or_else(|| {
                                output.is_none() && status.as_deref() != Some("done")
                            });
                            Some(quorum_core::agents::MessageItem::Tool(
                                quorum_core::agents::ToolInputBlock {
                                    id: id.as_str(),
                                    name: name.as_str(),
                                    input,
                                    output: output.as_deref(),
                                    running: is_running,
                                    is_error: is_error.unwrap_or(false),
                                    parent_id: parent_id.as_deref(),
                                },
                            ))
                        }
                        Block::Text { text } => {
                            Some(quorum_core::agents::MessageItem::Text(text.as_str()))
                        }
                        _ => None,
                    })
                    .collect();
                quorum_core::agents::AgentMessageRef {
                    id: m.id.as_str(),
                    items,
                }
            })
            .collect();
        let summary = quorum_core::agents::detect_agents(&msg_refs, &live_ids);

        if let Some(swarm) = &summary.swarm {
            let title = swarm.title.as_deref().unwrap_or("Antigravity Swarm");
            lines.push(Line::from(vec![
                Span::styled(
                    " ◈ SWARM: ",
                    Style::default()
                        .fg(theme.accent)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    truncate_display(title, max_w.saturating_sub(11)),
                    Style::default().fg(theme.text).add_modifier(Modifier::BOLD),
                ),
            ]));
            lines.push(Line::from(Span::styled(
                format!(
                    "   {} aktiv · {} wartend · {} Worker",
                    swarm.active_count,
                    swarm.waiting_count,
                    swarm.workers.len()
                ),
                Style::default().fg(theme.subtle),
            )));
            for worker in &swarm.workers {
                let (sym, col) = match worker.status {
                    quorum_core::agents::AgentStatus::Running
                    | quorum_core::agents::AgentStatus::Background => {
                        (spinner_glyph(app.tick), theme.accent)
                    }
                    quorum_core::agents::AgentStatus::Waiting => ("◐", theme.warn),
                    quorum_core::agents::AgentStatus::Done => ("✓", theme.ok),
                    quorum_core::agents::AgentStatus::Failed => ("✗", theme.bad),
                    _ => ("·", theme.subtle),
                };
                let roster = worker.roster_name.as_deref().unwrap_or(&worker.title);
                lines.push(Line::from(vec![
                    Span::styled(format!("  {sym} "), Style::default().fg(col)),
                    Span::styled(
                        format!("@{roster}"),
                        Style::default().fg(theme.text).add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        format!(" [{}]", worker.status.label_de()),
                        Style::default().fg(col),
                    ),
                ]));
                if let Some(ref model) = worker.model {
                    lines.push(Line::from(Span::styled(
                        format!("     {}", truncate_display(model, max_w.saturating_sub(5))),
                        Style::default().fg(theme.subtle),
                    )));
                }
                if let Some(ref act) = worker.activity {
                    lines.push(Line::from(Span::styled(
                        format!("     {}", truncate_display(act, max_w.saturating_sub(5))),
                        Style::default().fg(theme.muted),
                    )));
                }
            }
            lines.push(Line::from(""));
        }

        if !summary.agents.is_empty() {
            lines.push(Line::from(Span::styled(
                format!(" ◆ AGENTEN & WORKFLOWS ({})", summary.agents.len()),
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD),
            )));
            for agent in &summary.agents {
                let (sym, col) = match agent.status {
                    quorum_core::agents::AgentStatus::Running
                    | quorum_core::agents::AgentStatus::Background => {
                        (spinner_glyph(app.tick), theme.accent)
                    }
                    quorum_core::agents::AgentStatus::Waiting => ("◐", theme.warn),
                    quorum_core::agents::AgentStatus::Done => ("✓", theme.ok),
                    quorum_core::agents::AgentStatus::Failed => ("✗", theme.bad),
                    _ => ("·", theme.subtle),
                };
                let indent = "  ".repeat(agent.depth.min(3));
                lines.push(Line::from(vec![
                    Span::styled(format!(" {indent}{sym} "), Style::default().fg(col)),
                    Span::styled(
                        truncate_display(&agent.title, max_w.saturating_sub(14 + indent.len())),
                        Style::default().fg(theme.text).add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        format!(" [{}]", agent.status.label_de()),
                        Style::default().fg(col),
                    ),
                ]));
                if let Some(ref act) = agent.activity {
                    lines.push(Line::from(Span::styled(
                        format!(
                            "   {indent}{}",
                            truncate_display(act, max_w.saturating_sub(4 + indent.len()))
                        ),
                        Style::default().fg(theme.muted),
                    )));
                }
            }
            lines.push(Line::from(""));
        }

        if summary.total_tools > 0 {
            lines.push(Line::from(Span::styled(
                format!(" ⚙ WERKZEUGE ({})", summary.total_tools),
                Style::default().fg(theme.subtle),
            )));
        }

        for msg in &sess.messages {
            for block in &msg.blocks {
                if let Block::Tool {
                    name,
                    input,
                    output,
                    is_error,
                    status,
                    ..
                } = block
                {
                    let done = output.is_some() || status.as_deref() == Some("done");
                    let err = is_error.unwrap_or(false);
                    let (sym, col) = if !done {
                        (spinner_glyph(app.tick), theme.accent)
                    } else if err {
                        ("✗", theme.bad)
                    } else {
                        ("✓", theme.ok)
                    };
                    lines.push(Line::from(vec![
                        Span::styled(format!(" {sym} "), Style::default().fg(col)),
                        Span::styled(
                            name.clone(),
                            Style::default().fg(theme.text).add_modifier(Modifier::BOLD),
                        ),
                    ]));
                    let inp_str = input.to_string();
                    if inp_str != "null" && inp_str != "{}" {
                        lines.push(Line::from(Span::styled(
                            format!(
                                "   in: {}",
                                truncate_display(&inp_str, max_w.saturating_sub(7))
                            ),
                            Style::default().fg(theme.subtle),
                        )));
                    }
                    if let Some(out_text) = output.as_deref()
                        && !out_text.trim().is_empty()
                    {
                        let first = out_text.lines().next().unwrap_or("");
                        lines.push(Line::from(Span::styled(
                            format!(
                                "  out: {}",
                                truncate_display(first, max_w.saturating_sub(7))
                            ),
                            Style::default().fg(if err { theme.bad } else { theme.muted }),
                        )));
                    }
                }
            }
        }
    }

    if lines.is_empty() {
        lines.push(Line::from(Span::styled(
            " Keine Swarm-, Agenten- oder Tool-Aufrufe in diesem Chat.",
            Style::default().fg(theme.subtle),
        )));
    }
    frame.render_widget(
        Paragraph::new(lines).style(Style::default().bg(theme.island)),
        area,
    );
}
