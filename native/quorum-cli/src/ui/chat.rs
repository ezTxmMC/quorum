use crate::app::{FocusArea, QuorumTuiApp};
use crate::backend::catalog::{active_mode_id, provider_meta};
use crate::backend::models::{Block, ChatSession, Message};
use crate::theme::{TuiTheme, brand_gradient, lerp_color, pulse_glyph, rgb_u32, spinner_glyph};
use crate::ui::markdown::{render_markdown_lines, truncate_display};
use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block as RBlock, BorderType, Borders, Clear, Paragraph, Wrap},
};

pub fn render_chat_pane(frame: &mut Frame, area: Rect, app: &mut QuorumTuiApp, theme: &TuiTheme) {
    if area.width < 20 || area.height < 8 {
        return;
    }

    let has_tabs = app.open_tabs.len() > 1;
    let active_goal = app.active_session().and_then(|s| s.goal.clone());
    let has_goal_bar = active_goal.is_some();
    let composer_lines = (app.composer.text().lines().count().max(1)).clamp(1, 5) as u16;
    let composer_h = composer_lines + 3;

    let mut constraints = Vec::new();
    if has_tabs {
        constraints.push(Constraint::Length(1));
    }
    constraints.push(Constraint::Min(4));
    if has_goal_bar {
        constraints.push(Constraint::Length(1));
    }
    constraints.push(Constraint::Length(composer_h));

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints(constraints)
        .split(area);

    let mut idx = 0usize;
    if has_tabs {
        render_tabs_strip(frame, chunks[idx], app, theme);
        idx += 1;
    }
    let msg_area = chunks[idx];
    idx += 1;
    if let Some(ref goal) = active_goal {
        render_goal_bar(frame, chunks[idx], app, goal, theme);
        idx += 1;
    }
    let comp_area = chunks[idx];

    render_messages_area(frame, msg_area, app, theme);
    render_composer_box(frame, comp_area, app, theme);

    if !app.composer.completions.is_empty() {
        render_autocomplete_popup(frame, comp_area, app, theme);
    }
}

fn render_goal_bar(
    frame: &mut Frame,
    area: Rect,
    app: &QuorumTuiApp,
    goal: &quorum_core::goal::GoalState,
    theme: &TuiTheme,
) {
    let sid = app.active_session_id.as_deref();
    let verifying = sid.is_some() && app.goal_verifying_session.as_deref() == sid;
    let (glyph, color) = if verifying {
        (spinner_glyph(app.tick), theme.accent)
    } else {
        match goal.status {
            quorum_core::goal::GoalStatus::Active => (spinner_glyph(app.tick), theme.accent),
            quorum_core::goal::GoalStatus::Achieved => ("✓", theme.ok),
            quorum_core::goal::GoalStatus::Failed => ("✗", theme.bad),
            _ => ("⚑", theme.warn),
        }
    };
    let status_txt = if verifying {
        format!("Ziel · Prüfe Verify ({}) ", goal.format_progress())
    } else if goal.status.is_active() {
        format!("Ziel · {} ", goal.format_progress())
    } else {
        format!(
            "Ziel · {} ({}) ",
            goal.status.label_de(),
            goal.format_progress()
        )
    };
    let hint = if goal.status.is_active() {
        " Ctrl+C Stop "
    } else if goal.status == quorum_core::goal::GoalStatus::Achieved {
        " /goal clear "
    } else {
        " /goal resume "
    };
    let budget =
        (area.width as usize).saturating_sub(status_txt.chars().count() + hint.chars().count() + 6);
    let obj_short = truncate_display(&goal.objective, budget.max(8));

    let line = Line::from(vec![
        Span::styled(
            format!(" {glyph} {status_txt}"),
            Style::default()
                .fg(color)
                .bg(theme.surface)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(obj_short, Style::default().fg(theme.text).bg(theme.surface)),
        Span::styled("  ", Style::default().bg(theme.surface)),
        Span::styled(hint, Style::default().fg(theme.subtle).bg(theme.elevated)),
    ]);
    frame.render_widget(
        Paragraph::new(line).style(Style::default().bg(theme.surface)),
        area,
    );
}

fn render_tabs_strip(frame: &mut Frame, area: Rect, app: &QuorumTuiApp, theme: &TuiTheme) {
    let mut spans = Vec::new();
    for (idx, tab_id) in app.open_tabs.iter().enumerate() {
        let Some(sess) = app.data.sessions.iter().find(|s| &s.id == tab_id) else {
            continue;
        };
        let active = app.active_session_id.as_deref() == Some(tab_id.as_str());
        let running = app.running_sessions.contains_key(tab_id);
        let title = if sess.title.trim().is_empty() {
            "Neuer Chat"
        } else {
            sess.title.as_str()
        };
        let short = truncate_display(title, 18);
        let bg = if active { theme.elevated } else { theme.island };
        let fg = if active { theme.text } else { theme.muted };
        let dot = if running {
            Span::styled(
                format!("{} ", pulse_glyph(app.tick)),
                Style::default().fg(theme.accent).bg(bg),
            )
        } else {
            Span::styled(
                "● ",
                Style::default()
                    .fg(rgb_u32(provider_meta(&sess.provider).color))
                    .bg(bg),
            )
        };
        spans.push(Span::styled(
            format!(" {}:", idx + 1),
            Style::default().fg(theme.subtle).bg(bg),
        ));
        spans.push(dot);
        spans.push(Span::styled(
            format!("{short} "),
            Style::default().fg(fg).bg(bg).add_modifier(if active {
                Modifier::BOLD
            } else {
                Modifier::empty()
            }),
        ));
        spans.push(Span::styled(" ", Style::default().bg(theme.base)));
    }
    spans.push(Span::styled(
        " + Ctrl+T ",
        Style::default().fg(theme.subtle).bg(theme.base),
    ));
    frame.render_widget(
        Paragraph::new(Line::from(spans)).style(Style::default().bg(theme.base)),
        area,
    );
}

fn render_messages_area(frame: &mut Frame, area: Rect, app: &mut QuorumTuiApp, theme: &TuiTheme) {
    let session = app.active_session().cloned();
    let is_running = session
        .as_ref()
        .is_some_and(|s| app.running_sessions.contains_key(&s.id));

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Min(2)])
        .split(area);

    let title_spans = match &session {
        Some(sess) => {
            let meta = provider_meta(&sess.provider);
            let title = if sess.title.trim().is_empty() {
                "Neuer Chat"
            } else {
                sess.title.as_str()
            };
            let mut list = vec![
                Span::styled(" ", Style::default()),
                Span::styled("● ", Style::default().fg(rgb_u32(meta.color))),
                Span::styled(
                    truncate_display(title, area.width.saturating_sub(24) as usize),
                    Style::default().fg(theme.text).add_modifier(Modifier::BOLD),
                ),
            ];
            if is_running {
                list.push(Span::styled(
                    format!("  {}", spinner_glyph(app.tick)),
                    Style::default().fg(theme.accent),
                ));
            }
            list
        }
        None => vec![Span::styled(" Quorum", Style::default().fg(theme.subtle))],
    };
    frame.render_widget(
        Paragraph::new(Line::from(title_spans)).style(Style::default().bg(theme.base)),
        chunks[0],
    );

    let inner = chunks[1];

    let Some(sess) = session else {
        render_hero_welcome(frame, inner, app, theme);
        return;
    };
    if sess.messages.is_empty() {
        render_hero_welcome(frame, inner, app, theme);
        return;
    }

    let content_width = inner.width.saturating_sub(2) as usize;
    let lines = build_chat_lines(&sess, content_width, app, theme);
    let total_lines = lines.len();
    let view_h = inner.height as usize;
    let max_scroll = total_lines.saturating_sub(view_h);
    app.chat_max_scroll = max_scroll;
    if app.chat_follow_bottom {
        app.chat_scroll = max_scroll;
    } else {
        app.chat_scroll = app.chat_scroll.min(max_scroll);
    }

    let visible: Vec<Line<'static>> = lines
        .into_iter()
        .skip(app.chat_scroll)
        .take(view_h)
        .collect();
    frame.render_widget(
        Paragraph::new(visible).style(Style::default().bg(theme.base)),
        inner,
    );

    if !app.chat_follow_bottom && max_scroll > 0 && inner.width > 20 && inner.height > 3 {
        let pill_w = 12_u16;
        let pill_area = Rect::new(
            inner.x + inner.width.saturating_sub(pill_w + 1),
            inner.y + inner.height.saturating_sub(1),
            pill_w,
            1,
        );
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                " ↓ Ende ",
                Style::default()
                    .fg(theme.accent_fg)
                    .bg(theme.accent)
                    .add_modifier(Modifier::BOLD),
            )))
            .alignment(Alignment::Center),
            pill_area,
        );
    }
}

fn render_hero_welcome(frame: &mut Frame, area: Rect, app: &QuorumTuiApp, theme: &TuiTheme) {
    let phase = (app.tick as f32) * 0.025;
    let mut lines: Vec<Line<'static>> = Vec::new();
    let top_pad = area.height.saturating_sub(5) / 2;
    for _ in 0..top_pad {
        lines.push(Line::default());
    }

    lines.push(Line::from(vec![
        Span::styled(
            "◆ ",
            Style::default()
                .fg(brand_gradient(phase))
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            "quorum",
            Style::default().fg(theme.text).add_modifier(Modifier::BOLD),
        ),
    ]));

    let provider_name = app
        .active_session()
        .map(|s| provider_meta(&s.provider).name)
        .unwrap_or("Claude Code");
    let cwd_name = app
        .cwd
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| !n.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| app.cwd.display().to_string());
    let mode_status = if app.backend.has_service() {
        format!("{provider_name} · {cwd_name}")
    } else {
        format!("Remote · {cwd_name}")
    };
    lines.push(Line::from(Span::styled(
        truncate_display(&mode_status, area.width.saturating_sub(4) as usize),
        Style::default().fg(theme.muted),
    )));
    lines.push(Line::default());

    lines.push(Line::from(vec![
        Span::styled("Ctrl+K", Style::default().fg(theme.accent)),
        Span::styled(" Befehle  ·  ", Style::default().fg(theme.subtle)),
        Span::styled("Ctrl+M", Style::default().fg(theme.accent)),
        Span::styled(" Modell  ·  ", Style::default().fg(theme.subtle)),
        Span::styled("/", Style::default().fg(theme.accent)),
        Span::styled(" Hilfe", Style::default().fg(theme.subtle)),
    ]));

    frame.render_widget(
        Paragraph::new(lines)
            .alignment(Alignment::Center)
            .style(Style::default().bg(theme.base)),
        area,
    );
}

fn build_chat_lines(
    sess: &ChatSession,
    width: usize,
    app: &QuorumTuiApp,
    theme: &TuiTheme,
) -> Vec<Line<'static>> {
    let mut out = Vec::new();
    let is_running = app.running_sessions.contains_key(&sess.id);

    for (msg_idx, msg) in sess.messages.iter().enumerate() {
        if msg_idx > 0 {
            out.push(Line::default());
        }
        let is_last = msg_idx + 1 == sess.messages.len();
        render_message_blocks(msg, width, is_last && is_running, app, theme, &mut out);
    }
    out
}

fn render_message_blocks(
    msg: &Message,
    width: usize,
    live: bool,
    app: &QuorumTuiApp,
    theme: &TuiTheme,
    out: &mut Vec<Line<'static>>,
) {
    if msg.role == "user" {
        out.push(Line::from(vec![
            Span::styled(
                "  ▸ ",
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                "Du",
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD),
            ),
        ]));
        for block in &msg.blocks {
            if let Block::Text { text } = block {
                for line in render_markdown_lines(text, width.saturating_sub(4), theme) {
                    let mut spans = vec![Span::styled("  │ ", Style::default().fg(theme.accent))];
                    spans.extend(line.spans);
                    out.push(Line::from(spans));
                }
            }
        }
        return;
    }

    let prov_id = msg.provider.as_deref().unwrap_or("claude");
    let meta = provider_meta(prov_id);
    let mut header_spans = vec![
        Span::styled("  ● ", Style::default().fg(rgb_u32(meta.color))),
        Span::styled(
            meta.name.to_owned(),
            Style::default().fg(theme.text).add_modifier(Modifier::BOLD),
        ),
    ];
    if let Some(model) = msg.model.as_deref()
        && !model.is_empty()
    {
        header_spans.push(Span::styled(
            format!(" · {model}"),
            Style::default().fg(theme.subtle),
        ));
    }
    if live {
        header_spans.push(Span::styled(
            format!("  {} ", spinner_glyph(app.tick)),
            Style::default().fg(theme.accent),
        ));
    }
    out.push(Line::from(header_spans));

    let mut tool_total = 0usize;
    let mut tool_errors = 0usize;
    let mut active_tool: Option<(&str, &serde_json::Value)> = None;
    for block in &msg.blocks {
        if let Block::Tool {
            name,
            input,
            output,
            running,
            is_error,
            status,
            ..
        } = block
        {
            tool_total += 1;
            if is_error.unwrap_or(false) {
                tool_errors += 1;
            }
            let done = !running.unwrap_or(false)
                && (output.is_some() || status.as_deref() == Some("done"));
            if live && !done {
                active_tool = Some((name.as_str(), input));
            }
        }
    }

    if !live && tool_total > 0 {
        let (glyph, color) = if tool_errors > 0 {
            ("✗", theme.bad)
        } else {
            ("✓", theme.ok)
        };
        let label = if tool_total == 1 {
            "1 Aufgabe".to_owned()
        } else {
            format!("{tool_total} Aufgaben")
        };
        let err_suffix = if tool_errors > 0 {
            format!(" · {tool_errors} Fehler")
        } else {
            String::new()
        };
        out.push(Line::from(vec![
            Span::styled(format!("  {glyph} "), Style::default().fg(color)),
            Span::styled(
                format!("{label}{err_suffix}"),
                Style::default().fg(theme.subtle),
            ),
            Span::styled(" · Ctrl+G", Style::default().fg(theme.border)),
        ]));
    }

    for block in &msg.blocks {
        match block {
            Block::Thinking { text } => {
                if app.show_thinking {
                    for line in render_markdown_lines(text, width.saturating_sub(6), theme) {
                        let mut spans =
                            vec![Span::styled("  │ ", Style::default().fg(theme.subtle))];
                        for s in line.spans {
                            spans.push(Span::styled(
                                s.content,
                                Style::default()
                                    .fg(theme.muted)
                                    .add_modifier(Modifier::ITALIC),
                            ));
                        }
                        out.push(Line::from(spans));
                    }
                } else if !live {
                    out.push(Line::from(vec![
                        Span::styled("  ◈ ", Style::default().fg(theme.subtle)),
                        Span::styled(
                            "Gedankengang · t",
                            Style::default()
                                .fg(theme.subtle)
                                .add_modifier(Modifier::ITALIC),
                        ),
                    ]));
                }
            }
            Block::Tool { .. } => {}
            Block::Text { text } => {
                for line in render_markdown_lines(text, width.saturating_sub(4), theme) {
                    let mut spans = vec![Span::raw("  ")];
                    spans.extend(line.spans);
                    out.push(Line::from(spans));
                }
            }
            Block::Notice { level, text } => {
                let color = match level.as_str() {
                    "error" => theme.bad,
                    "warn" => theme.warn,
                    _ => theme.accent,
                };
                out.push(Line::from(vec![
                    Span::styled("  ℹ ", Style::default().fg(color)),
                    Span::styled(text.clone(), Style::default().fg(color)),
                ]));
            }
            Block::Inject { text } => {
                out.push(Line::from(vec![
                    Span::styled("  → ", Style::default().fg(theme.accent)),
                    Span::styled(text.clone(), Style::default().fg(theme.text)),
                ]));
            }
            Block::Image { path, name, .. } => {
                let label = name.as_deref().unwrap_or(path.as_str());
                out.push(Line::from(vec![
                    Span::styled("  ▣ ", Style::default().fg(theme.accent)),
                    Span::styled(label.to_owned(), Style::default().fg(theme.muted)),
                ]));
            }
            Block::Model { project_id } => {
                out.push(Line::from(vec![
                    Span::styled("  ◆ 3D: ", Style::default().fg(theme.accent)),
                    Span::styled(project_id.clone(), Style::default().fg(theme.muted)),
                ]));
            }
            Block::Unknown(_) => {}
        }
    }

    if live {
        if let Some((name, input)) = active_tool {
            let hint = tool_input_hint(input);
            out.push(Line::from(vec![
                Span::styled(
                    format!("  {} ", spinner_glyph(app.tick)),
                    Style::default().fg(theme.accent),
                ),
                Span::styled(name.to_owned(), Style::default().fg(theme.accent)),
                Span::styled(
                    truncate_display(&hint, width.saturating_sub(name.len() + 10)),
                    Style::default().fg(theme.muted),
                ),
            ]));
        } else if tool_total > 0 {
            out.push(Line::from(vec![
                Span::styled(
                    format!("  {} ", spinner_glyph(app.tick)),
                    Style::default().fg(theme.accent),
                ),
                Span::styled(
                    format!("Arbeitet … ({tool_total})"),
                    Style::default().fg(theme.subtle),
                ),
            ]));
        }
    }

    if let Some(err) = msg.error.as_deref()
        && !err.is_empty()
    {
        out.push(Line::from(vec![
            Span::styled(
                "  ✗ ",
                Style::default().fg(theme.bad).add_modifier(Modifier::BOLD),
            ),
            Span::styled(err.to_owned(), Style::default().fg(theme.bad)),
        ]));
    }

    if let Some(usage) = &msg.usage {
        let total = usage.input_tokens + usage.output_tokens;
        let cost = usage
            .cost_usd
            .map(|c| format!(" · ${c:.4}"))
            .unwrap_or_default();
        if total > 0 || !cost.is_empty() {
            out.push(Line::from(Span::styled(
                format!(
                    "  {} in / {} out{cost}",
                    usage.input_tokens, usage.output_tokens
                ),
                Style::default().fg(theme.subtle),
            )));
        }
    }
}

fn render_composer_box(frame: &mut Frame, area: Rect, app: &QuorumTuiApp, theme: &TuiTheme) {
    let focused = app.focus == FocusArea::Composer;
    let running = app
        .active_session_id
        .as_deref()
        .is_some_and(|id| app.running_sessions.contains_key(id));
    let border_color = if running {
        brand_gradient((app.tick as f32) * 0.04)
    } else if focused {
        theme.accent
    } else {
        theme.border
    };

    let (provider, model_label, mode_label, effort_label) = match app.active_session() {
        Some(sess) => {
            let pm = provider_meta(&sess.provider);
            let m = sess
                .options
                .model
                .clone()
                .unwrap_or_else(|| "Standard".to_owned());
            let mode = active_mode_id(&sess.provider, &sess.options);
            let eff = sess
                .options
                .effort
                .clone()
                .unwrap_or_else(|| "auto".to_owned());
            (pm, m, mode, eff)
        }
        None => (
            provider_meta(&app.data.settings.default_provider),
            "Standard".to_owned(),
            "ask",
            "auto".to_owned(),
        ),
    };

    let title_line = if running {
        build_run_beam_title(area.width.saturating_sub(4) as usize, app.tick, theme)
    } else {
        Line::from(vec![
            Span::styled(" ", Style::default()),
            Span::styled("● ", Style::default().fg(rgb_u32(provider.color))),
            Span::styled(
                provider.name.to_owned(),
                Style::default().fg(theme.text).add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!(" · {model_label}"),
                Style::default().fg(theme.muted),
            ),
            Span::styled(
                format!(" · {mode_label}"),
                Style::default().fg(theme.accent),
            ),
            Span::styled(
                format!(" · {effort_label} "),
                Style::default().fg(theme.subtle),
            ),
        ])
    };

    let tok = app.composer.estimated_tokens();
    let tok_hint = if tok > 0 {
        format!(" ~{tok} tok · Enter ")
    } else if running {
        " Enter · Esc Stopp ".to_owned()
    } else {
        " / · @ · Enter ".to_owned()
    };

    let block = RBlock::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(border_color))
        .style(Style::default().bg(theme.surface))
        .title(title_line)
        .title_bottom(
            Line::from(Span::styled(tok_hint, Style::default().fg(theme.subtle)))
                .alignment(Alignment::Right),
        );
    let inner = block.inner(area);
    frame.render_widget(block, area);

    if app.composer.text().is_empty() && !focused {
        frame.render_widget(
            Paragraph::new("Nachricht schreiben …")
                .style(Style::default().fg(theme.subtle).bg(theme.surface)),
            inner,
        );
        return;
    }

    let placeholder = if app.composer.text().is_empty() {
        Paragraph::new("Nachricht schreiben …")
            .style(Style::default().fg(theme.subtle).bg(theme.surface))
    } else {
        Paragraph::new(app.composer.text())
            .style(Style::default().fg(theme.text).bg(theme.surface))
            .wrap(Wrap { trim: false })
    };
    frame.render_widget(placeholder, inner);

    if focused && app.overlay.is_none() {
        let (line, col) = app.composer.cursor_line_col();
        let cx = inner.x + (col as u16).min(inner.width.saturating_sub(1));
        let cy = inner.y + (line as u16).min(inner.height.saturating_sub(1));
        frame.set_cursor_position((cx, cy));
    }
}

fn build_run_beam_title(width: usize, tick: u64, theme: &TuiTheme) -> Line<'static> {
    let beam_len = width.clamp(10, 42);
    let head = ((tick as usize) * 2) % beam_len.max(1);
    let mut spans = vec![Span::styled(
        format!(" {} Läuft ", spinner_glyph(tick)),
        Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD),
    )];
    let track = beam_len.saturating_sub(12).max(6);
    for pos in 0..track {
        let dist = ((pos as isize) - ((head % track) as isize)).unsigned_abs();
        let color = if dist == 0 {
            brand_gradient((tick as f32) * 0.05)
        } else if dist <= 2 {
            lerp_color(theme.accent, theme.border, (dist as f32) * 0.35)
        } else {
            theme.border
        };
        spans.push(Span::styled("━", Style::default().fg(color)));
    }
    spans.push(Span::raw(" "));
    Line::from(spans)
}

fn render_autocomplete_popup(
    frame: &mut Frame,
    comp_area: Rect,
    app: &QuorumTuiApp,
    theme: &TuiTheme,
) {
    let count = app.composer.completions.len().min(8) as u16;
    if count == 0 || comp_area.y < count + 2 {
        return;
    }
    let popup_w = comp_area.width.min(54);
    let popup_h = count + 2;
    let popup_area = Rect::new(comp_area.x + 1, comp_area.y - popup_h, popup_w, popup_h);
    frame.render_widget(Clear, popup_area);

    let block = RBlock::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(theme.accent))
        .style(Style::default().bg(theme.elevated))
        .title(Span::styled(
            " Vorschläge (Tab / Enter) ",
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ));
    let inner = block.inner(popup_area);
    frame.render_widget(block, popup_area);

    let lines: Vec<Line<'static>> = app
        .composer
        .completions
        .iter()
        .take(count as usize)
        .enumerate()
        .map(|(i, item)| {
            let selected = i == app.composer.completion_idx;
            let bg = if selected {
                theme.accent
            } else {
                theme.elevated
            };
            let fg = if selected {
                theme.accent_fg
            } else {
                theme.text
            };
            let hint_fg = if selected {
                theme.accent_fg
            } else {
                theme.muted
            };
            Line::from(vec![
                Span::styled(
                    format!(" {:<14} ", truncate_display(&item.label, 14)),
                    Style::default().fg(fg).bg(bg).add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    truncate_display(&item.hint, inner.width.saturating_sub(17) as usize),
                    Style::default().fg(hint_fg).bg(bg),
                ),
            ])
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), inner);
}

fn tool_input_hint(input: &serde_json::Value) -> String {
    for key in [
        "toolSummary",
        "Role",
        "Description",
        "description",
        "Path",
        "file_path",
        "path",
        "CommandLine",
        "command",
        "pattern",
        "url",
        "query",
    ] {
        if let Some(v) = input[key].as_str()
            && !v.trim().is_empty()
        {
            return format!("  {}", v.trim());
        }
    }
    String::new()
}
