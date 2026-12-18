use crate::app::QuorumTuiApp;
use crate::backend::catalog::{ordered_providers, provider_meta};
use crate::theme::{ACCENT_PRESETS, ThemeMode, TuiTheme, rgb_u32};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Paragraph, Wrap},
};

pub fn render_settings_view(frame: &mut Frame, area: Rect, app: &QuorumTuiApp, theme: &TuiTheme) {
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(theme.border))
        .style(Style::default().bg(theme.island))
        .title(Span::styled(
            " Einstellungen (↑/↓ Wählen · Enter / Leertaste Umschalten) ",
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let s = &app.data.settings;
    let theme_label = if theme.mode == ThemeMode::Dark {
        "Dunkel (Dark)"
    } else {
        "Hell (Light)"
    };
    let accent_name = ACCENT_PRESETS
        .iter()
        .find(|(_, hex)| hex.eq_ignore_ascii_case(&s.accent))
        .map(|(n, _)| *n)
        .unwrap_or("Custom");
    let def_prov = provider_meta(&s.default_provider).name;
    let remote_on = s.remote.enabled.unwrap_or(false);
    let relay_on = s.remote.relay_enabled.unwrap_or(false);

    let rows: Vec<(&str, String)> = vec![
        ("Theme", theme_label.to_owned()),
        ("Akzentfarbe", format!("{accent_name} ({})", s.accent)),
        ("Sprache", s.language.to_uppercase()),
        ("Standard-Anbieter", def_prov.to_owned()),
        (
            "Remote-Host beim Start",
            if remote_on { "Aktiv" } else { "Aus" }.to_owned(),
        ),
        (
            "Relay-Bridge",
            if relay_on { "Aktiv" } else { "Aus" }.to_owned(),
        ),
        (
            "Gedankengänge anzeigen",
            if app.show_thinking {
                "Aufgeklappt"
            } else {
                "Kompakt"
            }
            .to_owned(),
        ),
    ];

    let mut lines: Vec<Line<'static>> = Vec::new();
    for (i, (label, value)) in rows.into_iter().enumerate() {
        let sel = i == app.view_cursor;
        let bg = if sel { theme.elevated } else { theme.island };
        let fg = if sel { theme.accent } else { theme.text };
        lines.push(Line::from(vec![
            Span::styled(
                if sel { " ▸ " } else { "   " },
                Style::default().fg(theme.accent).bg(bg),
            ),
            Span::styled(
                format!("{label:<28} "),
                Style::default().fg(fg).bg(bg).add_modifier(if sel {
                    Modifier::BOLD
                } else {
                    Modifier::empty()
                }),
            ),
            Span::styled(
                format!(" {value} "),
                Style::default()
                    .fg(if sel { theme.accent_fg } else { theme.muted })
                    .bg(if sel { theme.accent } else { theme.surface }),
            ),
        ]));
    }

    lines.push(Line::default());
    lines.push(Line::from(Span::styled(
        " Erkannte Anbieter (↑/↓ weiter unten, Enter aktiviert/deaktiviert):",
        Style::default()
            .fg(theme.muted)
            .add_modifier(Modifier::BOLD),
    )));
    for (pi, pid) in ordered_providers(&s.provider_order).into_iter().enumerate() {
        let row_idx = 7 + pi;
        let sel = row_idx == app.view_cursor;
        let pm = provider_meta(pid);
        let disabled = s.disabled_providers.iter().any(|d| d == pid);
        let installed = app.statuses.get(pid).is_some_and(|st| st.installed);
        let bg = if sel { theme.elevated } else { theme.island };
        lines.push(Line::from(vec![
            Span::styled(
                if sel { " ▸ " } else { "   " },
                Style::default().fg(theme.accent).bg(bg),
            ),
            Span::styled("● ", Style::default().fg(rgb_u32(pm.color)).bg(bg)),
            Span::styled(
                format!("{:<16}", pm.name),
                Style::default()
                    .fg(if disabled { theme.subtle } else { theme.text })
                    .bg(bg),
            ),
            Span::styled(
                if installed {
                    " [Bereit] "
                } else {
                    " [Fehlt]  "
                },
                Style::default()
                    .fg(if installed { theme.ok } else { theme.subtle })
                    .bg(bg),
            ),
            Span::styled(
                if disabled { "Deaktiviert" } else { "Aktiv" },
                Style::default()
                    .fg(if disabled { theme.bad } else { theme.accent })
                    .bg(bg),
            ),
        ]));
    }

    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), inner);
}
