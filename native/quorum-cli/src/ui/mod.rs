pub mod chat;
pub mod dock;
pub mod markdown;
pub mod overlays;
pub mod settings;
pub mod sidebar;
pub mod views;

use crate::app::{ActiveView, QuorumTuiApp, ToastTone};
use crate::backend::remote_client::RemoteClientStatus;
use crate::theme::{TuiTheme, brand_gradient, spinner_glyph};
use crate::ui::markdown::truncate_display;
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Clear, Paragraph},
};

pub fn render_app(frame: &mut Frame, app: &mut QuorumTuiApp) {
    let theme = app.theme;
    let root = frame.area();
    frame.render_widget(
        Block::default().style(Style::default().bg(theme.base)),
        root,
    );

    if root.width < 32 || root.height < 10 {
        frame.render_widget(
            Paragraph::new("Terminal zu klein (min. 32×10)").style(Style::default().fg(theme.warn)),
            root,
        );
        return;
    }

    let vertical = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Min(6),
            Constraint::Length(1),
        ])
        .split(root);

    render_topbar(frame, vertical[0], app, &theme);

    if app.view == ActiveView::Chat {
        let side_w = app.sidebar_anim_width.round() as u16;
        let dock_w = app.dock_anim_width.round() as u16;
        let mut h_constraints = Vec::new();
        if side_w >= 12 {
            h_constraints.push(Constraint::Length(side_w.min(root.width / 3)));
        }
        h_constraints.push(Constraint::Min(24));
        if dock_w >= 16 {
            h_constraints.push(Constraint::Length(dock_w.min(root.width / 3)));
        }
        let cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints(h_constraints)
            .split(vertical[1]);

        let mut col_idx = 0;
        if side_w >= 12 {
            app.layout_sidebar = cols[col_idx];
            sidebar::render_sidebar(frame, cols[col_idx], app, &theme);
            col_idx += 1;
        } else {
            app.layout_sidebar = Rect::default();
        }

        app.layout_chat = cols[col_idx];
        chat::render_chat_pane(frame, cols[col_idx], app, &theme);
        col_idx += 1;

        if dock_w >= 16 {
            app.layout_dock = cols[col_idx];
            dock::render_dock(frame, cols[col_idx], app, &theme);
        } else {
            app.layout_dock = Rect::default();
        }
    } else {
        app.layout_sidebar = Rect::default();
        app.layout_chat = vertical[1];
        app.layout_dock = Rect::default();
        views::render_secondary_view(frame, vertical[1], app, &theme);
    }

    render_statusbar(frame, vertical[2], app, &theme);
    render_toast(frame, root, app, &theme);
    overlays::render_overlay(frame, root, app, &theme);
}

fn render_topbar(frame: &mut Frame, area: Rect, app: &QuorumTuiApp, theme: &TuiTheme) {
    let phase = (app.tick as f32) * 0.03;
    let mut spans = vec![
        Span::styled(
            " ◆ ",
            Style::default()
                .fg(brand_gradient(phase))
                .bg(theme.island)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            "QUORUM ",
            Style::default()
                .fg(brand_gradient(phase + 0.12))
                .bg(theme.island)
                .add_modifier(Modifier::BOLD),
        ),
    ];

    let nav = [
        (ActiveView::Chat, "Chat", "F1?"),
        (ActiveView::Remote, "Remote", "F4"),
        (ActiveView::Workflows, "Workflows", "F5"),
        (ActiveView::Usage, "Nutzung", "F6"),
        (ActiveView::Tools, "Tools", "F7"),
        (ActiveView::Plans, "Pläne", "F8"),
        (ActiveView::Settings, "Settings", "F9"),
    ];
    for (view, label, key) in nav {
        let active = app.view == view;
        let bg = if active { theme.accent } else { theme.island };
        let fg = if active { theme.accent_fg } else { theme.muted };
        spans.push(Span::styled(
            format!(" {label}"),
            Style::default().fg(fg).bg(bg).add_modifier(if active {
                Modifier::BOLD
            } else {
                Modifier::empty()
            }),
        ));
        if view != ActiveView::Chat {
            spans.push(Span::styled(
                format!("({key}) "),
                Style::default()
                    .fg(if active {
                        theme.accent_fg
                    } else {
                        theme.subtle
                    })
                    .bg(bg),
            ));
        } else {
            spans.push(Span::styled(" ", Style::default().bg(bg)));
        }
    }

    if !app.running_sessions.is_empty() {
        spans.push(Span::styled(
            format!(
                "  {} {} aktiv ",
                spinner_glyph(app.tick),
                app.running_sessions.len()
            ),
            Style::default()
                .fg(theme.accent)
                .bg(theme.island)
                .add_modifier(Modifier::BOLD),
        ));
    }

    if matches!(app.remote_status, RemoteClientStatus::Connected { .. }) {
        spans.push(Span::styled(
            " ● REMOTE ",
            Style::default()
                .fg(theme.ok)
                .bg(theme.island)
                .add_modifier(Modifier::BOLD),
        ));
    } else if app.remote_host.listening {
        spans.push(Span::styled(
            format!(" ● HOST:{} ", app.remote_host.port),
            Style::default().fg(theme.ok).bg(theme.island),
        ));
    }

    frame.render_widget(
        Paragraph::new(Line::from(spans)).style(Style::default().bg(theme.island)),
        area,
    );
}

fn render_statusbar(frame: &mut Frame, area: Rect, app: &QuorumTuiApp, theme: &TuiTheme) {
    let cwd_str = truncate_display(&app.cwd.display().to_string(), 32);
    let spans = vec![
        Span::styled(
            format!(" 📁 {cwd_str} "),
            Style::default().fg(theme.muted).bg(theme.surface),
        ),
        Span::styled(" │ ", Style::default().fg(theme.border).bg(theme.surface)),
        Span::styled(
            "Ctrl+K",
            Style::default().fg(theme.accent).bg(theme.surface),
        ),
        Span::styled(
            " Palette  ",
            Style::default().fg(theme.subtle).bg(theme.surface),
        ),
        Span::styled(
            "Ctrl+B",
            Style::default().fg(theme.accent).bg(theme.surface),
        ),
        Span::styled(
            " Sidebar  ",
            Style::default().fg(theme.subtle).bg(theme.surface),
        ),
        Span::styled(
            "Ctrl+G",
            Style::default().fg(theme.accent).bg(theme.surface),
        ),
        Span::styled(
            " Dock  ",
            Style::default().fg(theme.subtle).bg(theme.surface),
        ),
        Span::styled(
            "Ctrl+M",
            Style::default().fg(theme.accent).bg(theme.surface),
        ),
        Span::styled(
            " Modell  ",
            Style::default().fg(theme.subtle).bg(theme.surface),
        ),
        Span::styled("F1", Style::default().fg(theme.accent).bg(theme.surface)),
        Span::styled(
            " Hilfe  ",
            Style::default().fg(theme.subtle).bg(theme.surface),
        ),
        Span::styled(
            "Ctrl+Q",
            Style::default().fg(theme.accent).bg(theme.surface),
        ),
        Span::styled(
            " Ende ",
            Style::default().fg(theme.subtle).bg(theme.surface),
        ),
    ];
    frame.render_widget(
        Paragraph::new(Line::from(spans)).style(Style::default().bg(theme.surface)),
        area,
    );
}

fn render_toast(frame: &mut Frame, root: Rect, app: &QuorumTuiApp, theme: &TuiTheme) {
    let Some(toast) = &app.toast else {
        return;
    };
    let color = match toast.tone {
        ToastTone::Ok => theme.ok,
        ToastTone::Warn => theme.warn,
        ToastTone::Bad => theme.bad,
        ToastTone::Info => theme.accent,
    };
    let msg = if toast.undo_session.is_some() {
        format!(" {}  [Ctrl+Z Rückgängig] ", toast.message)
    } else {
        format!(" {} ", toast.message)
    };
    let w = (unicode_width::UnicodeWidthStr::width(msg.as_str()) as u16 + 4)
        .min(root.width.saturating_sub(4))
        .max(20);
    let area = Rect::new(root.x + root.width.saturating_sub(w + 1), root.y + 2, w, 3);
    frame.render_widget(Clear, area);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(color))
        .style(Style::default().bg(theme.elevated));
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(msg, Style::default().fg(color)))).block(block),
        area,
    );
}
