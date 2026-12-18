use crate::app::{FocusArea, QuorumTuiApp};
use crate::backend::catalog::provider_meta;
use crate::theme::{TuiTheme, pulse_glyph, rgb_u32};
use crate::ui::markdown::truncate_display;
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, List, ListItem, Paragraph},
};

pub fn render_sidebar(frame: &mut Frame, area: Rect, app: &QuorumTuiApp, theme: &TuiTheme) {
    if area.width < 12 {
        return;
    }

    let focused = app.focus == FocusArea::Sidebar;
    let border_color = if focused { theme.accent } else { theme.border };
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(border_color))
        .style(Style::default().bg(theme.island))
        .title(Span::styled(
            " Chats ",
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
        .constraints([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Min(1),
            Constraint::Length(2),
        ])
        .split(inner);

    let search_line = if app.sidebar_searching {
        Line::from(vec![
            Span::styled("⌕ ", Style::default().fg(theme.accent)),
            Span::styled(
                format!("{}▏", app.sidebar_query),
                Style::default().fg(theme.text),
            ),
        ])
    } else if !app.sidebar_query.is_empty() {
        Line::from(vec![
            Span::styled("⌕ ", Style::default().fg(theme.accent)),
            Span::styled(app.sidebar_query.clone(), Style::default().fg(theme.text)),
        ])
    } else {
        Line::from(vec![
            Span::styled("⌕ ", Style::default().fg(theme.subtle)),
            Span::styled(
                "Suchen (/) · Neu (Ctrl+N)",
                Style::default().fg(theme.subtle),
            ),
        ])
    };
    frame.render_widget(
        Paragraph::new(search_line).style(Style::default().bg(theme.surface)),
        chunks[0],
    );

    let filtered = app.filtered_sessions();
    let count_line = Line::from(vec![
        Span::styled(
            format!(" {} Chats", filtered.len()),
            Style::default().fg(theme.subtle),
        ),
        Span::styled(
            if app.read_only { " · RO" } else { "" },
            Style::default().fg(theme.warn),
        ),
    ]);
    frame.render_widget(Paragraph::new(count_line), chunks[1]);

    let max_title = chunks[2].width.saturating_sub(6) as usize;
    let items: Vec<ListItem> = if filtered.is_empty() {
        vec![ListItem::new(Line::from(Span::styled(
            "  Keine Chats gefunden",
            Style::default().fg(theme.subtle),
        )))]
    } else {
        filtered
            .iter()
            .enumerate()
            .map(|(idx, sess)| {
                let is_active = app.active_session_id.as_deref() == Some(sess.id.as_str());
                let is_cursor = focused && idx == app.sidebar_idx;
                let running = app.running_sessions.contains_key(&sess.id);
                let prov_color = rgb_u32(provider_meta(&sess.provider).color);
                let dot = if running {
                    Span::styled(
                        format!("{} ", pulse_glyph(app.tick)),
                        Style::default().fg(theme.accent),
                    )
                } else {
                    Span::styled("● ", Style::default().fg(prov_color))
                };
                let pin_mark = if sess.pinned { "★ " } else { "" };
                let raw_title = if sess.title.trim().is_empty() {
                    "Neuer Chat"
                } else {
                    sess.title.as_str()
                };
                let title = truncate_display(&format!("{pin_mark}{raw_title}"), max_title);
                let bg = if is_cursor {
                    theme.elevated
                } else if is_active {
                    theme.surface
                } else {
                    theme.island
                };
                let fg = if is_active || is_cursor {
                    theme.text
                } else {
                    theme.muted
                };
                let prefix = if is_active { "▌" } else { " " };
                ListItem::new(Line::from(vec![
                    Span::styled(prefix, Style::default().fg(theme.accent)),
                    dot,
                    Span::styled(
                        title,
                        Style::default().fg(fg).add_modifier(if is_active {
                            Modifier::BOLD
                        } else {
                            Modifier::empty()
                        }),
                    ),
                ]))
                .style(Style::default().bg(bg))
            })
            .collect()
    };

    let visible_h = chunks[2].height as usize;
    let scroll_offset = app.sidebar_idx.saturating_sub(visible_h.saturating_sub(3));
    let sliced: Vec<ListItem> = items
        .into_iter()
        .skip(scroll_offset)
        .take(visible_h)
        .collect();
    frame.render_widget(List::new(sliced), chunks[2]);

    let footer = vec![
        Line::from(Span::styled(
            "─".repeat(chunks[3].width as usize),
            Style::default().fg(theme.border),
        )),
        Line::from(vec![
            Span::styled(" p", Style::default().fg(theme.accent)),
            Span::styled(":Pin ", Style::default().fg(theme.subtle)),
            Span::styled("r", Style::default().fg(theme.accent)),
            Span::styled(":Name ", Style::default().fg(theme.subtle)),
            Span::styled("d", Style::default().fg(theme.bad)),
            Span::styled(":Del", Style::default().fg(theme.subtle)),
        ]),
    ];
    frame.render_widget(Paragraph::new(footer), chunks[3]);
}
