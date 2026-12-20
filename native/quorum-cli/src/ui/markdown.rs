use crate::theme::{ThemeMode, TuiTheme};
use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span},
};
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use unicode_width::UnicodeWidthStr;

const MAX_CLI_MD_CACHE: usize = 512;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct CliMdKey {
    width: usize,
    dark: bool,
    accent: u32,
    len: usize,
    hash: u64,
}

struct BoundedCliMdCache {
    map: HashMap<CliMdKey, (String, Vec<Line<'static>>)>,
    order: VecDeque<CliMdKey>,
}

impl BoundedCliMdCache {
    fn new() -> Self {
        Self {
            map: HashMap::with_capacity(64),
            order: VecDeque::with_capacity(64),
        }
    }

    fn get(&self, key: CliMdKey, input: &str) -> Option<Vec<Line<'static>>> {
        let (stored, lines) = self.map.get(&key)?;
        if stored == input {
            return Some(lines.clone());
        }
        None
    }

    fn insert(&mut self, key: CliMdKey, input: String, lines: Vec<Line<'static>>) {
        if let std::collections::hash_map::Entry::Occupied(mut entry) = self.map.entry(key) {
            entry.insert((input, lines));
            return;
        }
        if self.order.len() >= MAX_CLI_MD_CACHE
            && let Some(evicted) = self.order.pop_front()
        {
            self.map.remove(&evicted);
        }
        self.order.push_back(key);
        self.map.insert(key, (input, lines));
    }
}

thread_local! {
    static CLI_MD_CACHE: RefCell<BoundedCliMdCache> = RefCell::new(BoundedCliMdCache::new());
}

fn color_key(color: Color) -> u32 {
    match color {
        Color::Rgb(r, g, b) => (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b),
        _ => 0,
    }
}

fn fnv1a_64_fast(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let (chunks, remainder) = bytes.as_chunks::<8>();
    for &chunk in chunks {
        hash ^= u64::from_ne_bytes(chunk);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    for &b in remainder {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

pub fn render_markdown_lines(text: &str, max_width: usize, theme: &TuiTheme) -> Vec<Line<'static>> {
    let width = max_width.max(16);
    let key = CliMdKey {
        width,
        dark: theme.mode == ThemeMode::Dark,
        accent: color_key(theme.accent),
        len: text.len(),
        hash: fnv1a_64_fast(text.as_bytes()),
    };
    if let Some(hit) = CLI_MD_CACHE.with(|cache| cache.borrow().get(key, text)) {
        return hit;
    }
    let rendered = render_markdown_lines_uncached(text, width, theme);
    CLI_MD_CACHE.with(|cache| {
        cache
            .borrow_mut()
            .insert(key, text.to_owned(), rendered.clone());
    });
    rendered
}

fn render_markdown_lines_uncached(
    text: &str,
    width: usize,
    theme: &TuiTheme,
) -> Vec<Line<'static>> {
    let mut out: Vec<Line<'static>> = Vec::new();
    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0;

    while i < lines.len() {
        let raw = lines[i];
        let trimmed = raw.trim();

        if let Some(fence_lang) = trimmed.strip_prefix("```") {
            let lang = fence_lang.trim();
            i += 1;
            let mut code_lines = Vec::new();
            while i < lines.len() && !lines[i].trim_start().starts_with("```") {
                code_lines.push(lines[i]);
                i += 1;
            }
            if i < lines.len() {
                i += 1;
            }
            push_code_block(&mut out, lang, &code_lines, width, theme);
            continue;
        }

        if trimmed.is_empty() {
            if !out.is_empty() {
                out.push(Line::default());
            }
            i += 1;
            continue;
        }

        if is_rule(trimmed) {
            out.push(Line::from(Span::styled(
                "─".repeat(width.min(64)),
                Style::default().fg(theme.border),
            )));
            i += 1;
            continue;
        }

        if let Some((level, heading)) = parse_heading(trimmed) {
            let color = if level <= 2 { theme.accent } else { theme.text };
            let prefix = match level {
                1 => "▌ ",
                2 => "▍ ",
                _ => "▪ ",
            };
            let mut spans = vec![Span::styled(
                prefix.to_owned(),
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD),
            )];
            spans.extend(parse_inline(
                heading,
                Style::default().fg(color).add_modifier(Modifier::BOLD),
                theme,
            ));
            out.push(Line::from(spans));
            i += 1;
            continue;
        }

        if trimmed.contains('|') && i + 1 < lines.len() && is_table_separator(lines[i + 1].trim()) {
            let headers = split_table_cells(trimmed);
            i += 2;
            let mut rows = Vec::new();
            while i < lines.len() {
                let row_trim = lines[i].trim();
                if row_trim.is_empty() || !row_trim.contains('|') {
                    break;
                }
                rows.push(split_table_cells(row_trim));
                i += 1;
            }
            push_table(&mut out, &headers, &rows, width, theme);
            continue;
        }

        if let Some(quote) = trimmed.strip_prefix('>') {
            let clean = quote.trim_start();
            let wrapped = wrap_text(clean, width.saturating_sub(4));
            for seg in wrapped {
                let mut spans = vec![Span::styled(
                    "┃ ".to_owned(),
                    Style::default().fg(theme.accent),
                )];
                spans.extend(parse_inline(&seg, Style::default().fg(theme.muted), theme));
                out.push(Line::from(spans));
            }
            i += 1;
            continue;
        }

        if let Some((indent, bullet, body)) = parse_list_item(raw) {
            let pad = " ".repeat(indent.min(8));
            let prefix_len = pad.len() + bullet.width() + 1;
            let wrapped = wrap_text(body, width.saturating_sub(prefix_len));
            for (li, seg) in wrapped.into_iter().enumerate() {
                let mut spans = Vec::new();
                if li == 0 {
                    spans.push(Span::raw(pad.clone()));
                    spans.push(Span::styled(
                        format!("{bullet} "),
                        Style::default()
                            .fg(theme.accent)
                            .add_modifier(Modifier::BOLD),
                    ));
                } else {
                    spans.push(Span::raw(" ".repeat(prefix_len)));
                }
                spans.extend(parse_inline(&seg, Style::default().fg(theme.text), theme));
                out.push(Line::from(spans));
            }
            i += 1;
            continue;
        }

        let wrapped = wrap_text(raw, width);
        for seg in wrapped {
            out.push(Line::from(parse_inline(
                &seg,
                Style::default().fg(theme.text),
                theme,
            )));
        }
        i += 1;
    }

    if out.is_empty() {
        out.push(Line::default());
    }
    out
}

fn push_code_block(
    out: &mut Vec<Line<'static>>,
    lang: &str,
    code_lines: &[&str],
    width: usize,
    theme: &TuiTheme,
) {
    let label = if lang.is_empty() { "code" } else { lang };
    let bar_len = width.saturating_sub(label.width() + 6).max(4);
    out.push(Line::from(vec![
        Span::styled("╭─ ", Style::default().fg(theme.border)),
        Span::styled(
            format!(" {label} "),
            Style::default()
                .fg(theme.accent)
                .bg(theme.surface)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!(" {}╮", "─".repeat(bar_len)),
            Style::default().fg(theme.border),
        ),
    ]));

    let inner = width.saturating_sub(4).max(12);
    for raw in code_lines {
        let mut spans = vec![Span::styled(
            "│ ".to_owned(),
            Style::default().fg(theme.border).bg(theme.code_bg),
        )];
        spans.extend(highlight_code_line(raw, inner, theme));
        out.push(Line::from(spans));
    }

    let bottom = width.saturating_sub(2).max(8);
    out.push(Line::from(Span::styled(
        format!("╰{}╯", "─".repeat(bottom)),
        Style::default().fg(theme.border),
    )));
}

fn highlight_code_line(line: &str, max_cols: usize, theme: &TuiTheme) -> Vec<Span<'static>> {
    let trimmed_fit = truncate_display(line, max_cols);
    let bg = theme.code_bg;
    let mut spans = Vec::new();
    let bytes = trimmed_fit.as_bytes();
    let len = bytes.len();
    let mut i = 0;

    while i < len {
        if bytes[i] == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
            spans.push(Span::styled(
                trimmed_fit[i..].to_owned(),
                Style::default()
                    .fg(theme.code_comment)
                    .bg(bg)
                    .add_modifier(Modifier::ITALIC),
            ));
            break;
        }
        if bytes[i] == b'#' && trimmed_fit[..i].trim().is_empty() {
            spans.push(Span::styled(
                trimmed_fit[i..].to_owned(),
                Style::default()
                    .fg(theme.code_comment)
                    .bg(bg)
                    .add_modifier(Modifier::ITALIC),
            ));
            break;
        }
        if bytes[i] == b'"' || bytes[i] == b'\'' || bytes[i] == b'`' {
            let quote = bytes[i];
            let start = i;
            i += 1;
            while i < len {
                if bytes[i] == b'\\' && i + 1 < len {
                    i += 2;
                    continue;
                }
                if bytes[i] == quote {
                    i += 1;
                    break;
                }
                i += 1;
            }
            spans.push(Span::styled(
                trimmed_fit[start..i].to_owned(),
                Style::default().fg(theme.code_str).bg(bg),
            ));
            continue;
        }
        if bytes[i].is_ascii_digit() {
            let start = i;
            while i < len && (bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b'.' | b'_')) {
                i += 1;
            }
            spans.push(Span::styled(
                trimmed_fit[start..i].to_owned(),
                Style::default().fg(theme.code_num).bg(bg),
            ));
            continue;
        }
        if bytes[i].is_ascii_alphabetic() || bytes[i] == b'_' {
            let start = i;
            while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let word = &trimmed_fit[start..i];
            let fg = if is_keyword(word) {
                theme.code_kw
            } else if word.len() >= 2
                && word.as_bytes()[0].is_ascii_uppercase()
                && word.bytes().any(|b| b.is_ascii_lowercase())
            {
                theme.code_type
            } else {
                theme.text
            };
            spans.push(Span::styled(
                word.to_owned(),
                Style::default().fg(fg).bg(bg),
            ));
            continue;
        }
        let start = i;
        i += 1;
        while i < len && !trimmed_fit.is_char_boundary(i) {
            i += 1;
        }
        spans.push(Span::styled(
            trimmed_fit[start..i].to_owned(),
            Style::default().fg(theme.text).bg(bg),
        ));
    }

    if spans.is_empty() {
        spans.push(Span::styled(" ".to_owned(), Style::default().bg(bg)));
    }
    spans
}

fn push_table(
    out: &mut Vec<Line<'static>>,
    headers: &[String],
    rows: &[Vec<String>],
    max_width: usize,
    theme: &TuiTheme,
) {
    let cols = headers
        .len()
        .max(rows.iter().map(Vec::len).max().unwrap_or(0))
        .max(1);
    let max_col = ((max_width.saturating_sub(cols * 3 + 1)) / cols).max(6);
    let mut widths = vec![4_usize; cols];
    for (c, h) in headers.iter().enumerate() {
        widths[c] = widths[c].max(h.width().min(max_col));
    }
    for row in rows {
        for (c, cell) in row.iter().enumerate().take(cols) {
            widths[c] = widths[c].max(cell.width().min(max_col));
        }
    }

    let border_line = |left: &str, mid: &str, right: &str| -> Line<'static> {
        let segs: Vec<String> = widths.iter().map(|w| "─".repeat(w + 2)).collect();
        Line::from(Span::styled(
            format!("{left}{}{right}", segs.join(mid)),
            Style::default().fg(theme.border),
        ))
    };

    out.push(border_line("┌", "┬", "┐"));
    out.push(render_table_row(headers, &widths, true, theme));
    out.push(border_line("├", "┼", "┤"));
    for row in rows {
        out.push(render_table_row(row, &widths, false, theme));
    }
    out.push(border_line("└", "┴", "┘"));
}

fn render_table_row(
    cells: &[String],
    widths: &[usize],
    is_header: bool,
    theme: &TuiTheme,
) -> Line<'static> {
    let mut spans = vec![Span::styled("│", Style::default().fg(theme.border))];
    for (idx, &w) in widths.iter().enumerate() {
        let raw = cells.get(idx).map(String::as_str).unwrap_or("");
        let fitted = pad_display(raw, w);
        let style = if is_header {
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.text)
        };
        spans.push(Span::styled(format!(" {fitted} "), style));
        spans.push(Span::styled("│", Style::default().fg(theme.border)));
    }
    Line::from(spans)
}

fn parse_inline(text: &str, base: Style, theme: &TuiTheme) -> Vec<Span<'static>> {
    let mut spans = Vec::new();
    let mut rest = text;

    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix('`')
            && let Some(end) = after.find('`')
        {
            let code = &after[..end];
            spans.push(Span::styled(
                format!(" {code} "),
                Style::default()
                    .fg(theme.code_type)
                    .bg(theme.surface)
                    .add_modifier(Modifier::BOLD),
            ));
            rest = &after[end + 1..];
            continue;
        }
        if let Some(after) = rest.strip_prefix("**")
            && let Some(end) = after.find("**")
        {
            spans.push(Span::styled(
                after[..end].to_owned(),
                base.add_modifier(Modifier::BOLD),
            ));
            rest = &after[end + 2..];
            continue;
        }
        if let Some(after) = rest.strip_prefix("~~")
            && let Some(end) = after.find("~~")
        {
            spans.push(Span::styled(
                after[..end].to_owned(),
                Style::default()
                    .fg(theme.subtle)
                    .add_modifier(Modifier::CROSSED_OUT),
            ));
            rest = &after[end + 2..];
            continue;
        }
        if let Some(after) = rest.strip_prefix('*')
            && !after.starts_with('*')
            && let Some(end) = after.find('*')
            && end > 0
        {
            spans.push(Span::styled(
                after[..end].to_owned(),
                base.add_modifier(Modifier::ITALIC),
            ));
            rest = &after[end + 1..];
            continue;
        }
        if let Some(after) = rest.strip_prefix('[')
            && let Some(mid) = after.find("](")
            && let Some(close) = after[mid + 2..].find(')')
        {
            let label = &after[..mid];
            let target = after[mid + 2..mid + 2 + close].trim();
            let (shown, is_file) = format_cli_link_label(label, target);
            let style = if is_file {
                Style::default()
                    .fg(theme.accent)
                    .bg(theme.surface)
                    .add_modifier(Modifier::UNDERLINED)
            } else {
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::UNDERLINED)
            };
            spans.push(Span::styled(shown, style));
            rest = &after[mid + 2 + close + 1..];
            continue;
        }

        let next_special = rest[1..]
            .find(['`', '*', '~', '['])
            .map(|p| p + 1)
            .unwrap_or(rest.len());
        spans.push(Span::styled(rest[..next_special].to_owned(), base));
        rest = &rest[next_special..];
    }

    spans
}

fn format_cli_link_label(label: &str, target: &str) -> (String, bool) {
    let is_file = target.starts_with("file://")
        || target.starts_with("FILE://")
        || target.starts_with('/')
        || target.starts_with("./")
        || target.starts_with("../");
    if !is_file {
        return (label.to_owned(), false);
    }

    let cleaned = label
        .trim()
        .strip_prefix('`')
        .and_then(|s| s.strip_suffix('`'))
        .filter(|s| !s.is_empty() && !s.contains('`'))
        .unwrap_or(label.trim());

    let (path_part, frag_part) = target.split_once('#').unwrap_or((target, ""));
    let base = if cleaned.starts_with("file://") || cleaned.starts_with('/') {
        path_part
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .filter(|s| !s.is_empty())
            .unwrap_or(cleaned)
            .to_owned()
    } else {
        cleaned.to_owned()
    };

    let line_suffix = frag_part
        .strip_prefix('L')
        .or_else(|| frag_part.strip_prefix('l'))
        .and_then(|body| {
            let mut parts = body.split('-');
            let start = parts.next()?.parse::<usize>().ok()?;
            let end = parts.next().and_then(|raw| {
                raw.strip_prefix('L')
                    .or_else(|| raw.strip_prefix('l'))
                    .unwrap_or(raw)
                    .parse::<usize>()
                    .ok()
            });
            match end {
                Some(e) if e > start => Some(format!(":{start}-{e}")),
                _ => Some(format!(":{start}")),
            }
        });

    let Some(suffix) = line_suffix else {
        return (base, true);
    };
    if base.contains(&suffix) || base.contains(&format!("#{frag_part}")) {
        (base, true)
    } else {
        (format!("{base}{suffix}"), true)
    }
}

pub fn wrap_text(text: &str, max_width: usize) -> Vec<String> {
    let limit = max_width.max(8);
    if text.width() <= limit {
        return vec![text.to_owned()];
    }
    let mut lines = Vec::new();
    let mut current = String::new();
    let mut current_w = 0;

    for word in text.split_inclusive(char::is_whitespace) {
        let w = word.width();
        if current_w > 0 && current_w + w > limit {
            lines.push(current.trim_end().to_owned());
            current.clear();
            current_w = 0;
        }
        if w > limit && current.is_empty() {
            let mut chunk = String::new();
            let mut chunk_w = 0;
            for ch in word.chars() {
                let cw = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(1);
                if chunk_w + cw > limit && !chunk.is_empty() {
                    lines.push(std::mem::take(&mut chunk));
                    chunk_w = 0;
                }
                chunk.push(ch);
                chunk_w += cw;
            }
            if !chunk.is_empty() {
                current = chunk;
                current_w = chunk_w;
            }
            continue;
        }
        current.push_str(word);
        current_w += w;
    }
    if !current.is_empty() || lines.is_empty() {
        lines.push(current.trim_end().to_owned());
    }
    lines
}

pub fn truncate_display(text: &str, max_width: usize) -> String {
    if text.width() <= max_width {
        return text.to_owned();
    }
    let mut out = String::new();
    let mut w = 0;
    let target = max_width.saturating_sub(1);
    for ch in text.chars() {
        let cw = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(1);
        if w + cw > target {
            break;
        }
        out.push(ch);
        w += cw;
    }
    out.push('…');
    out
}

fn pad_display(text: &str, width: usize) -> String {
    let clipped = truncate_display(text, width);
    let pad = width.saturating_sub(clipped.width());
    format!("{clipped}{}", " ".repeat(pad))
}

fn parse_heading(trimmed: &str) -> Option<(u8, &str)> {
    let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
    if hashes == 0 || hashes > 6 {
        return None;
    }
    let rest = trimmed[hashes..].strip_prefix(' ')?;
    Some((hashes as u8, rest.trim()))
}

fn parse_list_item(raw: &str) -> Option<(usize, String, &str)> {
    let indent = raw.bytes().take_while(|&b| b == b' ').count();
    let trimmed = &raw[indent..];
    for marker in ["- ", "* ", "+ "] {
        if let Some(body) = trimmed.strip_prefix(marker) {
            return Some((indent, "•".to_owned(), body));
        }
    }
    let digits = trimmed.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digits > 0
        && let Some(body) = trimmed[digits..].strip_prefix(". ")
    {
        return Some((indent, format!("{}.", &trimmed[..digits]), body));
    }
    None
}

fn is_rule(trimmed: &str) -> bool {
    trimmed.len() >= 3
        && (trimmed.chars().all(|c| c == '-' || c == ' ')
            || trimmed.chars().all(|c| c == '*' || c == ' ')
            || trimmed.chars().all(|c| c == '_' || c == ' '))
        && trimmed.chars().filter(|c| !c.is_whitespace()).count() >= 3
}

fn is_table_separator(trimmed: &str) -> bool {
    trimmed.contains('-') && trimmed.chars().all(|c| matches!(c, '|' | '-' | ':' | ' '))
}

fn split_table_cells(line: &str) -> Vec<String> {
    line.trim_matches('|')
        .split('|')
        .map(|s| s.trim().to_owned())
        .collect()
}

fn is_keyword(word: &str) -> bool {
    matches!(
        word,
        "fn" | "let"
            | "mut"
            | "pub"
            | "struct"
            | "enum"
            | "impl"
            | "trait"
            | "use"
            | "mod"
            | "match"
            | "if"
            | "else"
            | "for"
            | "while"
            | "return"
            | "async"
            | "await"
            | "const"
            | "type"
            | "true"
            | "false"
            | "function"
            | "export"
            | "import"
            | "from"
            | "interface"
            | "class"
            | "def"
            | "None"
            | "True"
            | "False"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::ThemeMode;

    #[test]
    fn renders_headings_tables_and_code_blocks() {
        let theme = TuiTheme::build(ThemeMode::Dark, "#7c8cff");
        let md = "# Titel\n\n| A | B |\n|---|---|\n| 1 | 2 |\n\n```rust\nlet x = 42;\n```";
        let lines = render_markdown_lines(md, 60, &theme);
        assert!(lines.len() >= 8);
    }

    #[test]
    fn formats_file_link_labels_with_line_numbers() {
        assert_eq!(
            format_cli_link_label("store.rs", "file:///repo/src/store.rs#L10-L25"),
            ("store.rs:10-25".to_owned(), true)
        );
        assert_eq!(
            format_cli_link_label("Docs", "https://example.com"),
            ("Docs".to_owned(), false)
        );
    }
}
