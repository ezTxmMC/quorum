use crate::theme::{Theme, rgb_u32};
use gpui::{Font, FontFallbacks, Hsla, SharedString};
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

static NEXT_TERM_BUFFER_ID: AtomicU64 = AtomicU64::new(1);

type TermLinesCacheKey = (u64, u64, usize);

thread_local! {
    static TERM_LINES_CACHE: RefCell<HashMap<TermLinesCacheKey, Arc<Vec<StyledLine>>>> =
        RefCell::new(HashMap::with_capacity(16));
}

#[derive(Clone, Copy, Debug)]
pub struct TerminalPalette {
    pub id: &'static str,
    pub label: &'static str,
    pub background: u32,
    pub foreground: u32,
    pub cursor: u32,
    pub ansi: [u32; 16],
}

pub const TERMINAL_THEMES: &[TerminalPalette] = &[
    TerminalPalette {
        id: "dracula",
        label: "Dracula",
        background: 0x282a36,
        foreground: 0xf8f8f2,
        cursor: 0xf8f8f2,
        ansi: [
            0x21222c, 0xff5555, 0x50fa7b, 0xf1fa8c, 0xbd93f9, 0xff79c6, 0x8be9fd, 0xf8f8f2,
            0x6272a4, 0xff6e6e, 0x69ff94, 0xffffa5, 0xd6acff, 0xff92df, 0xa4ffff, 0xffffff,
        ],
    },
    TerminalPalette {
        id: "nord",
        label: "Nord",
        background: 0x2e3440,
        foreground: 0xd8dee9,
        cursor: 0xd8dee9,
        ansi: [
            0x3b4252, 0xbf616a, 0xa3be8c, 0xebcb8b, 0x81a1c1, 0xb48ead, 0x88c0d0, 0xe5e9f0,
            0x4c566a, 0xbf616a, 0xa3be8c, 0xebcb8b, 0x81a1c1, 0xb48ead, 0x8fbcbb, 0xeceff4,
        ],
    },
    TerminalPalette {
        id: "one-dark",
        label: "One Dark",
        background: 0x282c34,
        foreground: 0xabb2bf,
        cursor: 0x528bff,
        ansi: [
            0x282c34, 0xe06c75, 0x98c379, 0xe5c07b, 0x61afef, 0xc678dd, 0x56b6c2, 0xabb2bf,
            0x5c6370, 0xe06c75, 0x98c379, 0xe5c07b, 0x61afef, 0xc678dd, 0x56b6c2, 0xffffff,
        ],
    },
    TerminalPalette {
        id: "tokyo-night",
        label: "Tokyo Night",
        background: 0x1a1b26,
        foreground: 0xc0caf5,
        cursor: 0xc0caf5,
        ansi: [
            0x15161e, 0xf7768e, 0x9ece6a, 0xe0af68, 0x7aa2f7, 0xbb9af7, 0x7dcfff, 0xa9b1d6,
            0x414868, 0xf7768e, 0x9ece6a, 0xe0af68, 0x7aa2f7, 0xbb9af7, 0x7dcfff, 0xc0caf5,
        ],
    },
    TerminalPalette {
        id: "solarized-dark",
        label: "Solarized Dark",
        background: 0x002b36,
        foreground: 0x839496,
        cursor: 0x93a1a1,
        ansi: [
            0x073642, 0xdc322f, 0x859900, 0xb58900, 0x268bd2, 0xd33682, 0x2aa198, 0xeee8d5,
            0x586e75, 0xcb4b16, 0x586e75, 0x657b83, 0x839496, 0x6c71c4, 0x93a1a1, 0xfdf6e3,
        ],
    },
    TerminalPalette {
        id: "solarized-light",
        label: "Solarized Light",
        background: 0xfdf6e3,
        foreground: 0x657b83,
        cursor: 0x586e75,
        ansi: [
            0x073642, 0xdc322f, 0x859900, 0xb58900, 0x268bd2, 0xd33682, 0x2aa198, 0xeee8d5,
            0x002b36, 0xcb4b16, 0x586e75, 0x657b83, 0x839496, 0x6c71c4, 0x93a1a1, 0xfdf6e3,
        ],
    },
    TerminalPalette {
        id: "github-light",
        label: "GitHub Light",
        background: 0xffffff,
        foreground: 0x24292f,
        cursor: 0x0969da,
        ansi: [
            0x24292f, 0xcf222e, 0x116329, 0x4d2d00, 0x0969da, 0x8250df, 0x1b7c83, 0x6e7781,
            0x57606a, 0xa40e26, 0x1a7f37, 0x633c01, 0x218bff, 0xa475f9, 0x3192aa, 0x8c959f,
        ],
    },
];

pub struct ResolvedTermTheme {
    pub bg: Hsla,
    pub fg: Hsla,
    pub cursor: Hsla,
    pub ansi: [Hsla; 16],
}

pub fn resolve_terminal_theme(theme_id: Option<&str>, app_theme: &Theme) -> ResolvedTermTheme {
    if let Some(id) = theme_id
        && let Some(pal) = TERMINAL_THEMES.iter().find(|p| p.id == id)
    {
        let mut ansi = [app_theme.text; 16];
        for (idx, hex) in pal.ansi.iter().enumerate() {
            ansi[idx] = rgb_u32(*hex).into();
        }
        return ResolvedTermTheme {
            bg: rgb_u32(pal.background).into(),
            fg: rgb_u32(pal.foreground).into(),
            cursor: rgb_u32(pal.cursor).into(),
            ansi,
        };
    }

    let default_ansi = [
        0x1b1e26, 0xf87171, 0x4ade80, 0xfbbf24, 0x60a5fa, 0xc084fc, 0x22d3ee, 0xe5e7eb, 0x6b7280,
        0xfca5a5, 0x86efac, 0xfde68a, 0x93c5fd, 0xd8b4fe, 0x67e8f9, 0xffffff,
    ];
    let mut ansi = [app_theme.text; 16];
    for (idx, hex) in default_ansi.iter().enumerate() {
        ansi[idx] = rgb_u32(*hex).into();
    }
    ResolvedTermTheme {
        bg: app_theme.surface,
        fg: app_theme.text,
        cursor: app_theme.accent,
        ansi,
    }
}

pub fn terminal_font(raw: Option<&str>) -> Font {
    static FALLBACKS: std::sync::OnceLock<FontFallbacks> = std::sync::OnceLock::new();
    let fallbacks = FALLBACKS
        .get_or_init(|| {
            FontFallbacks::from_fonts(vec![
                "Symbols Nerd Font Mono".to_owned(),
                "Symbols Nerd Font".to_owned(),
                "JetBrainsMono Nerd Font Mono".to_owned(),
                "JetBrainsMono Nerd Font".to_owned(),
                "FiraCode Nerd Font Mono".to_owned(),
                "FiraCode Nerd Font".to_owned(),
                "CaskaydiaMono Nerd Font Mono".to_owned(),
                "CaskaydiaCove Nerd Font Mono".to_owned(),
                "MesloLGS Nerd Font Mono".to_owned(),
                "Hack Nerd Font Mono".to_owned(),
                "Menlo".to_owned(),
                "Noto Sans Symbols 2".to_owned(),
                "Noto Sans Symbols".to_owned(),
                "Apple Color Emoji".to_owned(),
                "Noto Color Emoji".to_owned(),
            ])
        })
        .clone();
    Font {
        family: SharedString::from(primary_terminal_font(raw)),
        fallbacks: Some(fallbacks),
        ..Default::default()
    }
}

pub fn primary_terminal_font(raw: Option<&str>) -> String {
    let Some(stack) = raw else {
        return crate::theme::default_code_font().to_owned();
    };
    let trimmed = stack.trim();
    if trimmed.eq_ignore_ascii_case("monospace") || trimmed.eq_ignore_ascii_case("ui-monospace") {
        return if cfg!(target_os = "macos") {
            "Menlo".to_owned()
        } else {
            "monospace".to_owned()
        };
    }
    for part in stack.split(',') {
        let name = part.trim().trim_matches(['\'', '"']).trim();
        if !name.is_empty()
            && !matches!(
                name.to_ascii_lowercase().as_str(),
                "ui-monospace" | "monospace" | "sans-serif" | "serif"
            )
        {
            return name.to_owned();
        }
    }
    crate::theme::default_code_font().to_owned()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AnsiColor {
    #[default]
    Default,
    Indexed(u8),
    Rgb(u8, u8, u8),
}

impl AnsiColor {
    pub fn resolve(self, term_theme: &ResolvedTermTheme, fallback: Hsla) -> Hsla {
        match self {
            Self::Default => fallback,
            Self::Indexed(idx) if idx < 16 => term_theme.ansi[idx as usize],
            Self::Indexed(idx) if idx < 232 => {
                let offset = idx - 16;
                let r = (offset / 36) * 51;
                let g = ((offset % 36) / 6) * 51;
                let b = (offset % 6) * 51;
                rgb_u32(((r as u32) << 16) | ((g as u32) << 8) | (b as u32)).into()
            }
            Self::Indexed(idx) => {
                let gray = 8 + (idx - 232) * 10;
                rgb_u32(((gray as u32) << 16) | ((gray as u32) << 8) | (gray as u32)).into()
            }
            Self::Rgb(r, g, b) => {
                rgb_u32(((r as u32) << 16) | ((g as u32) << 8) | (b as u32)).into()
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CellStyle {
    pub fg: AnsiColor,
    pub bg: AnsiColor,
    pub bold: bool,
    pub dim: bool,
    pub italic: bool,
    pub underline: bool,
    pub inverse: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    pub ch: char,
    pub style: CellStyle,
}

impl Default for Cell {
    fn default() -> Self {
        Self {
            ch: ' ',
            style: CellStyle::default(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StyledSpan {
    pub text: String,
    pub style: CellStyle,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StyledLine {
    pub before_cursor: Vec<StyledSpan>,
    pub cursor_cell: Option<Cell>,
    pub after_cursor: Vec<StyledSpan>,
}

impl StyledLine {
    pub fn is_empty(&self) -> bool {
        self.before_cursor.is_empty() && self.cursor_cell.is_none() && self.after_cursor.is_empty()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ParseState {
    Normal,
    Esc,
    Csi,
    Osc,
    OscEsc,
    Charset,
}

#[derive(Clone, Debug)]
pub struct AnsiTerminalBuffer {
    buffer_id: u64,
    revision: u64,
    cols: usize,
    rows: usize,
    scrollback_limit: usize,
    scrollback: VecDeque<Vec<Cell>>,
    screen: Vec<Vec<Cell>>,
    alt_screen: Option<Vec<Vec<Cell>>>,
    alt_saved_cursor: (usize, usize),
    saved_cursor: (usize, usize),
    cursor_row: usize,
    cursor_col: usize,
    scroll_top: usize,
    scroll_bottom: usize,
    pending_wrap: bool,
    style: CellStyle,
    state: ParseState,
    csi_buf: String,
    osc_buf: String,
    pending_replies: Vec<String>,
    pub cursor_visible: bool,
    pub app_cursor_keys: bool,
    pub bracketed_paste: bool,
    pub title: Option<String>,
}

impl AnsiTerminalBuffer {
    pub fn new(cols: usize, rows: usize, scrollback_limit: usize) -> Self {
        let cols = cols.max(20);
        let rows = rows.max(4);
        Self {
            buffer_id: NEXT_TERM_BUFFER_ID.fetch_add(1, Ordering::Relaxed),
            revision: 1,
            cols,
            rows,
            scrollback_limit,
            scrollback: VecDeque::new(),
            screen: vec![vec![Cell::default(); cols]; rows],
            alt_screen: None,
            alt_saved_cursor: (0, 0),
            saved_cursor: (0, 0),
            cursor_row: 0,
            cursor_col: 0,
            scroll_top: 0,
            scroll_bottom: rows - 1,
            pending_wrap: false,
            style: CellStyle::default(),
            state: ParseState::Normal,
            csi_buf: String::new(),
            osc_buf: String::new(),
            pending_replies: Vec::new(),
            cursor_visible: true,
            app_cursor_keys: false,
            bracketed_paste: false,
            title: None,
        }
    }

    pub fn take_replies(&mut self) -> Vec<String> {
        std::mem::take(&mut self.pending_replies)
    }

    pub fn clear(&mut self) {
        self.scrollback.clear();
        for row in &mut self.screen {
            row.fill(Cell::default());
        }
        self.cursor_row = 0;
        self.cursor_col = 0;
        self.scroll_top = 0;
        self.scroll_bottom = self.rows.saturating_sub(1);
        self.pending_wrap = false;
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn dimensions(&self) -> (usize, usize) {
        (self.cols, self.rows)
    }

    pub fn resize(&mut self, cols: usize, rows: usize) {
        let cols = cols.max(20);
        let rows = rows.max(4);
        if cols == self.cols && rows == self.rows {
            return;
        }
        for line in &mut self.screen {
            line.resize(cols, Cell::default());
        }
        while self.screen.len() > rows {
            if self.cursor_row > 0 {
                let top = self.screen.remove(0);
                if self.alt_screen.is_none() {
                    self.push_scrollback(top);
                }
                self.cursor_row -= 1;
            } else {
                self.screen.pop();
            }
        }
        while self.screen.len() < rows {
            self.screen.push(vec![Cell::default(); cols]);
        }
        if let Some(alt) = &mut self.alt_screen {
            for line in alt.iter_mut() {
                line.resize(cols, Cell::default());
            }
            alt.resize_with(rows, || vec![Cell::default(); cols]);
        }
        self.cols = cols;
        self.rows = rows;
        self.scroll_top = 0;
        self.scroll_bottom = rows - 1;
        self.cursor_row = self.cursor_row.min(rows - 1);
        self.cursor_col = self.cursor_col.min(cols - 1);
        self.pending_wrap = false;
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn push_str(&mut self, input: &str) {
        if input.is_empty() {
            return;
        }
        for ch in input.chars() {
            self.feed_char(ch);
        }
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn screen_text(&self) -> String {
        self.screen
            .iter()
            .map(|row| row_to_trimmed_string(row))
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn plain_text(&self) -> String {
        let mut lines: Vec<String> = self
            .scrollback
            .iter()
            .map(|row| row_to_trimmed_string(row))
            .collect();
        let active_end = self.last_non_empty_screen_row();
        for row in self.screen.iter().take(active_end + 1) {
            lines.push(row_to_trimmed_string(row));
        }
        lines.join("\n")
    }

    pub fn clear_scrollback_and_screen(&mut self) {
        self.scrollback.clear();
        for row in &mut self.screen {
            row.fill(Cell::default());
        }
        self.cursor_row = 0;
        self.cursor_col = 0;
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn visible_lines_cached(&self, max_lines: usize) -> Arc<Vec<StyledLine>> {
        let key = (self.buffer_id, self.revision, max_lines);
        if let Some(hit) = TERM_LINES_CACHE.with(|cell| cell.borrow().get(&key).cloned()) {
            return hit;
        }
        let built = Arc::new(self.visible_lines(max_lines));
        TERM_LINES_CACHE.with(|cell| {
            let mut map = cell.borrow_mut();
            if map.len() >= 32 {
                map.clear();
            }
            map.insert(key, Arc::clone(&built));
        });
        built
    }

    pub fn visible_lines(&self, max_lines: usize) -> Vec<StyledLine> {
        if self.alt_screen.is_some() {
            return self
                .screen
                .iter()
                .enumerate()
                .map(|(row_idx, row)| self.build_styled_line(row, row_idx == self.cursor_row))
                .collect();
        }

        let active_end = self.last_non_empty_screen_row().max(self.cursor_row);
        let total = self.scrollback.len() + active_end + 1;
        let skip = total.saturating_sub(max_lines);
        let mut out = Vec::with_capacity(total.saturating_sub(skip));

        for (idx, row) in self.scrollback.iter().enumerate() {
            if idx < skip {
                continue;
            }
            out.push(self.build_styled_line(row, false));
        }

        let sb_len = self.scrollback.len();
        for row_idx in 0..=active_end {
            if sb_len + row_idx < skip {
                continue;
            }
            let Some(row) = self.screen.get(row_idx) else {
                break;
            };
            out.push(self.build_styled_line(row, row_idx == self.cursor_row));
        }
        out
    }

    fn build_styled_line(&self, row: &[Cell], is_cursor_row: bool) -> StyledLine {
        if !is_cursor_row || !self.cursor_visible || row.is_empty() {
            return StyledLine {
                before_cursor: build_spans(row),
                cursor_cell: None,
                after_cursor: Vec::new(),
            };
        }
        let col = self.cursor_col.min(row.len() - 1);
        let before_cursor = build_spans_slice(&row[..col]);
        let cursor_cell = Some(row[col]);
        let after_cursor = if col + 1 < row.len() {
            build_spans(&row[col + 1..])
        } else {
            Vec::new()
        };
        StyledLine {
            before_cursor,
            cursor_cell,
            after_cursor,
        }
    }

    fn last_non_empty_screen_row(&self) -> usize {
        for idx in (0..self.screen.len()).rev() {
            if self.screen[idx].iter().any(|c| c.ch != ' ') {
                return idx;
            }
        }
        0
    }

    fn feed_char(&mut self, ch: char) {
        match self.state {
            ParseState::Normal => self.feed_normal(ch),
            ParseState::Esc => self.feed_esc(ch),
            ParseState::Charset => {
                self.state = ParseState::Normal;
            }
            ParseState::Csi => self.feed_csi(ch),
            ParseState::Osc => self.feed_osc(ch),
            ParseState::OscEsc => {
                if ch == '\\' {
                    self.finish_osc();
                }
                self.state = ParseState::Normal;
            }
        }
    }

    fn feed_normal(&mut self, ch: char) {
        match ch {
            '\x1b' => self.state = ParseState::Esc,
            '\r' => {
                self.cursor_col = 0;
                self.pending_wrap = false;
            }
            '\n' | '\x0b' | '\x0c' => {
                self.pending_wrap = false;
                self.line_feed();
            }
            '\x08' => {
                if self.pending_wrap {
                    self.pending_wrap = false;
                } else {
                    self.cursor_col = self.cursor_col.saturating_sub(1);
                }
            }
            '\t' => {
                self.pending_wrap = false;
                let next = ((self.cursor_col / 8) + 1) * 8;
                self.cursor_col = next.min(self.cols - 1);
            }
            '\x07' | '\x00' => {}
            c if c.is_control() => {}
            c => self.put_char(c),
        }
    }

    fn feed_esc(&mut self, ch: char) {
        match ch {
            '[' => {
                self.csi_buf.clear();
                self.state = ParseState::Csi;
            }
            ']' => {
                self.osc_buf.clear();
                self.state = ParseState::Osc;
            }
            '(' | ')' | '*' | '+' => self.state = ParseState::Charset,
            '7' => {
                self.saved_cursor = (self.cursor_row, self.cursor_col);
                self.state = ParseState::Normal;
            }
            '8' => {
                self.cursor_row = self.saved_cursor.0.min(self.rows - 1);
                self.cursor_col = self.saved_cursor.1.min(self.cols - 1);
                self.pending_wrap = false;
                self.state = ParseState::Normal;
            }
            'M' => {
                self.pending_wrap = false;
                if self.cursor_row == self.scroll_top {
                    self.scroll_region_down(1);
                } else if self.cursor_row > 0 {
                    self.cursor_row -= 1;
                }
                self.state = ParseState::Normal;
            }
            'c' => {
                self.clear();
                self.style = CellStyle::default();
                self.cursor_visible = true;
                self.app_cursor_keys = false;
                self.bracketed_paste = false;
                self.state = ParseState::Normal;
            }
            _ => self.state = ParseState::Normal,
        }
    }

    fn feed_osc(&mut self, ch: char) {
        if ch == '\x07' {
            self.finish_osc();
            self.state = ParseState::Normal;
            return;
        }
        if ch == '\x1b' {
            self.state = ParseState::OscEsc;
            return;
        }
        if self.osc_buf.len() < 256 {
            self.osc_buf.push(ch);
        }
    }

    fn finish_osc(&mut self) {
        if let Some((code, body)) = self.osc_buf.split_once(';')
            && matches!(code, "0" | "2")
        {
            let trimmed = body.trim();
            if !trimmed.is_empty() {
                self.title = Some(trimmed.to_owned());
            }
        }
        self.osc_buf.clear();
    }

    fn feed_csi(&mut self, ch: char) {
        if ('@'..='~').contains(&ch) {
            let params = std::mem::take(&mut self.csi_buf);
            self.state = ParseState::Normal;
            self.apply_csi(&params, ch);
            return;
        }
        if self.csi_buf.len() < 128 {
            self.csi_buf.push(ch);
        }
    }

    fn apply_csi(&mut self, raw: &str, cmd: char) {
        if let Some(private) = raw.strip_prefix('?') {
            self.apply_private_mode(private, cmd);
            return;
        }
        if cmd == 'm' {
            let cleaned = raw.trim_start_matches(['>', '!', '=']);
            self.apply_sgr_raw(cleaned);
            return;
        }
        let cleaned = raw.trim_start_matches(['>', '!', '=']);
        let nums: Vec<usize> = if cleaned.is_empty() {
            Vec::new()
        } else {
            cleaned
                .split(';')
                .map(|part| part.parse::<usize>().unwrap_or(0))
                .collect()
        };
        let p0 = nums.first().copied().unwrap_or(0);
        let p0_one = p0.max(1);

        match cmd {
            'A' => {
                self.pending_wrap = false;
                self.cursor_row = self.cursor_row.saturating_sub(p0_one);
            }
            'B' => {
                self.pending_wrap = false;
                self.cursor_row = (self.cursor_row + p0_one).min(self.rows - 1);
            }
            'C' => {
                self.pending_wrap = false;
                self.cursor_col = (self.cursor_col + p0_one).min(self.cols - 1);
            }
            'D' => {
                self.pending_wrap = false;
                self.cursor_col = self.cursor_col.saturating_sub(p0_one);
            }
            'E' => {
                self.pending_wrap = false;
                self.cursor_row = (self.cursor_row + p0_one).min(self.rows - 1);
                self.cursor_col = 0;
            }
            'F' => {
                self.pending_wrap = false;
                self.cursor_row = self.cursor_row.saturating_sub(p0_one);
                self.cursor_col = 0;
            }
            'G' | '`' => {
                self.pending_wrap = false;
                self.cursor_col = p0_one.saturating_sub(1).min(self.cols - 1);
            }
            'd' => {
                self.pending_wrap = false;
                self.cursor_row = p0_one.saturating_sub(1).min(self.rows - 1);
            }
            'H' | 'f' => {
                self.pending_wrap = false;
                let row = nums.first().copied().unwrap_or(1).max(1) - 1;
                let col = nums.get(1).copied().unwrap_or(1).max(1) - 1;
                self.cursor_row = row.min(self.rows - 1);
                self.cursor_col = col.min(self.cols - 1);
            }
            'J' => {
                self.pending_wrap = false;
                self.erase_display(p0);
            }
            'K' => {
                self.pending_wrap = false;
                self.erase_line(p0);
            }
            'L' => {
                self.pending_wrap = false;
                self.insert_lines(p0_one);
            }
            'M' => {
                self.pending_wrap = false;
                self.delete_lines(p0_one);
            }
            'P' => {
                self.pending_wrap = false;
                self.delete_chars(p0_one);
            }
            '@' => {
                self.pending_wrap = false;
                self.insert_chars(p0_one);
            }
            'X' => {
                self.pending_wrap = false;
                self.erase_chars(p0_one);
            }
            'S' => {
                self.pending_wrap = false;
                self.scroll_region_up(p0_one);
            }
            'T' => {
                self.pending_wrap = false;
                self.scroll_region_down(p0_one);
            }
            'r' => {
                self.pending_wrap = false;
                let top = nums.first().copied().unwrap_or(1).max(1) - 1;
                let bottom = nums
                    .get(1)
                    .copied()
                    .filter(|&b| b > 0)
                    .unwrap_or(self.rows)
                    .min(self.rows)
                    - 1;
                if top < bottom {
                    self.scroll_top = top;
                    self.scroll_bottom = bottom;
                } else {
                    self.scroll_top = 0;
                    self.scroll_bottom = self.rows.saturating_sub(1);
                }
                self.cursor_row = 0;
                self.cursor_col = 0;
            }
            'n' => match p0 {
                6 => self.pending_replies.push(format!(
                    "\x1b[{};{}R",
                    self.cursor_row + 1,
                    self.cursor_col + 1
                )),
                5 => self.pending_replies.push("\x1b[0n".to_owned()),
                _ => {}
            },
            'c' if !raw.starts_with('>') && p0 == 0 => {
                self.pending_replies.push("\x1b[?62;c".to_owned());
            }
            's' => self.saved_cursor = (self.cursor_row, self.cursor_col),
            'u' => {
                self.pending_wrap = false;
                self.cursor_row = self.saved_cursor.0.min(self.rows - 1);
                self.cursor_col = self.saved_cursor.1.min(self.cols - 1);
            }
            _ => {}
        }
    }

    fn apply_private_mode(&mut self, modes: &str, cmd: char) {
        if cmd != 'h' && cmd != 'l' {
            return;
        }
        let enable = cmd == 'h';
        for mode in modes.split(';') {
            match mode {
                "1" => self.app_cursor_keys = enable,
                "25" => self.cursor_visible = enable,
                "2004" => self.bracketed_paste = enable,
                "1049" | "1047" | "47" => {
                    if enable && self.alt_screen.is_none() {
                        self.alt_saved_cursor = (self.cursor_row, self.cursor_col);
                        let blank = vec![vec![Cell::default(); self.cols]; self.rows];
                        let prev = std::mem::replace(&mut self.screen, blank);
                        self.alt_screen = Some(prev);
                        self.cursor_row = 0;
                        self.cursor_col = 0;
                        self.scroll_top = 0;
                        self.scroll_bottom = self.rows.saturating_sub(1);
                        self.pending_wrap = false;
                    } else if !enable && let Some(prev) = self.alt_screen.take() {
                        self.screen = prev;
                        self.cursor_row = self.alt_saved_cursor.0.min(self.rows - 1);
                        self.cursor_col = self.alt_saved_cursor.1.min(self.cols - 1);
                        self.scroll_top = 0;
                        self.scroll_bottom = self.rows.saturating_sub(1);
                        self.pending_wrap = false;
                    }
                }
                _ => {}
            }
        }
    }

    fn apply_sgr_raw(&mut self, cleaned: &str) {
        if cleaned.is_empty() {
            self.style = CellStyle::default();
            return;
        }
        if !cleaned.contains(':') {
            let nums: Vec<usize> = cleaned
                .split(';')
                .map(|part| part.parse::<usize>().unwrap_or(0))
                .collect();
            self.apply_sgr(&nums);
            return;
        }
        let mut flat: Vec<usize> = Vec::new();
        for token in cleaned.split(';') {
            if !token.contains(':') {
                flat.push(token.parse::<usize>().unwrap_or(0));
                continue;
            }
            let subs: Vec<&str> = token.split(':').collect();
            let head = subs
                .first()
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(0);
            if matches!(head, 38 | 48) {
                let kind = subs
                    .get(1)
                    .and_then(|s| s.parse::<usize>().ok())
                    .unwrap_or(0);
                if kind == 5
                    && let Some(idx) = subs.get(2).and_then(|s| s.parse::<usize>().ok())
                {
                    flat.extend_from_slice(&[head, 5, idx]);
                } else if kind == 2 {
                    // Handles both `38:2:r:g:b` and `38:2:cs:r:g:b`.
                    let offset = if subs.len() >= 6 { 3 } else { 2 };
                    if let (Some(r), Some(g), Some(b)) = (
                        subs.get(offset).and_then(|s| s.parse::<usize>().ok()),
                        subs.get(offset + 1).and_then(|s| s.parse::<usize>().ok()),
                        subs.get(offset + 2).and_then(|s| s.parse::<usize>().ok()),
                    ) {
                        flat.extend_from_slice(&[head, 2, r, g, b]);
                    }
                }
            } else {
                flat.push(head);
            }
        }
        self.apply_sgr(&flat);
    }

    fn apply_sgr(&mut self, nums: &[usize]) {
        if nums.is_empty() {
            self.style = CellStyle::default();
            return;
        }
        let mut idx = 0;
        while idx < nums.len() {
            match nums[idx] {
                0 => self.style = CellStyle::default(),
                1 => self.style.bold = true,
                2 => self.style.dim = true,
                3 => self.style.italic = true,
                4 => self.style.underline = true,
                7 => self.style.inverse = true,
                22 => {
                    self.style.bold = false;
                    self.style.dim = false;
                }
                23 => self.style.italic = false,
                24 => self.style.underline = false,
                27 => self.style.inverse = false,
                30..=37 => self.style.fg = AnsiColor::Indexed((nums[idx] - 30) as u8),
                39 => self.style.fg = AnsiColor::Default,
                40..=47 => self.style.bg = AnsiColor::Indexed((nums[idx] - 40) as u8),
                49 => self.style.bg = AnsiColor::Default,
                90..=97 => self.style.fg = AnsiColor::Indexed((nums[idx] - 90 + 8) as u8),
                100..=107 => self.style.bg = AnsiColor::Indexed((nums[idx] - 100 + 8) as u8),
                38 | 48 => {
                    let is_fg = nums[idx] == 38;
                    if let Some((color, consumed)) = parse_extended_color(&nums[idx + 1..]) {
                        if is_fg {
                            self.style.fg = color;
                        } else {
                            self.style.bg = color;
                        }
                        idx += consumed;
                    }
                }
                _ => {}
            }
            idx += 1;
        }
    }

    fn put_char(&mut self, ch: char) {
        if is_zero_width_char(ch) {
            return;
        }
        if self.pending_wrap {
            self.pending_wrap = false;
            self.cursor_col = 0;
            self.line_feed();
        }
        if let Some(row) = self.screen.get_mut(self.cursor_row)
            && let Some(cell) = row.get_mut(self.cursor_col)
        {
            *cell = Cell {
                ch,
                style: self.style,
            };
        }
        if self.cursor_col + 1 >= self.cols {
            self.pending_wrap = true;
        } else {
            self.cursor_col += 1;
        }
    }

    fn line_feed(&mut self) {
        if self.cursor_row == self.scroll_bottom {
            self.scroll_region_up(1);
            return;
        }
        if self.cursor_row + 1 < self.rows {
            self.cursor_row += 1;
        }
    }

    fn scroll_region_up(&mut self, count: usize) {
        if self.screen.is_empty() || self.scroll_top > self.scroll_bottom {
            return;
        }
        let top = self.scroll_top.min(self.screen.len() - 1);
        let bottom = self.scroll_bottom.min(self.screen.len() - 1);
        let n = count.min(bottom - top + 1);
        for _ in 0..n {
            let removed = self.screen.remove(top);
            if top == 0 && self.alt_screen.is_none() {
                self.push_scrollback(removed);
            }
            self.screen.insert(bottom, vec![Cell::default(); self.cols]);
        }
    }

    fn scroll_region_down(&mut self, count: usize) {
        if self.screen.is_empty() || self.scroll_top > self.scroll_bottom {
            return;
        }
        let top = self.scroll_top.min(self.screen.len() - 1);
        let bottom = self.scroll_bottom.min(self.screen.len() - 1);
        let n = count.min(bottom - top + 1);
        for _ in 0..n {
            self.screen.remove(bottom);
            self.screen.insert(top, vec![Cell::default(); self.cols]);
        }
    }

    fn insert_lines(&mut self, count: usize) {
        if self.cursor_row < self.scroll_top || self.cursor_row > self.scroll_bottom {
            return;
        }
        let bottom = self.scroll_bottom.min(self.screen.len().saturating_sub(1));
        let n = count.min(bottom - self.cursor_row + 1);
        for _ in 0..n {
            self.screen.remove(bottom);
            self.screen
                .insert(self.cursor_row, vec![Cell::default(); self.cols]);
        }
    }

    fn delete_lines(&mut self, count: usize) {
        if self.cursor_row < self.scroll_top || self.cursor_row > self.scroll_bottom {
            return;
        }
        let bottom = self.scroll_bottom.min(self.screen.len().saturating_sub(1));
        let n = count.min(bottom - self.cursor_row + 1);
        for _ in 0..n {
            self.screen.remove(self.cursor_row);
            self.screen.insert(bottom, vec![Cell::default(); self.cols]);
        }
    }

    fn push_scrollback(&mut self, row: Vec<Cell>) {
        if self.scrollback_limit == 0 {
            return;
        }
        self.scrollback.push_back(row);
        while self.scrollback.len() > self.scrollback_limit {
            self.scrollback.pop_front();
        }
    }

    fn erase_display(&mut self, mode: usize) {
        match mode {
            0 => {
                self.erase_line(0);
                for row in self.screen.iter_mut().skip(self.cursor_row + 1) {
                    row.fill(Cell::default());
                }
            }
            1 => {
                for row in self.screen.iter_mut().take(self.cursor_row) {
                    row.fill(Cell::default());
                }
                self.erase_line(1);
            }
            2 | 3 => {
                if mode == 3 {
                    self.scrollback.clear();
                }
                for row in &mut self.screen {
                    row.fill(Cell::default());
                }
            }
            _ => {}
        }
    }

    fn erase_line(&mut self, mode: usize) {
        let Some(row) = self.screen.get_mut(self.cursor_row) else {
            return;
        };
        let col = self.cursor_col.min(row.len());
        match mode {
            0 => row[col..].fill(Cell::default()),
            1 => {
                let end = (col + 1).min(row.len());
                row[..end].fill(Cell::default());
            }
            2 => row.fill(Cell::default()),
            _ => {}
        }
    }

    fn delete_chars(&mut self, count: usize) {
        let Some(row) = self.screen.get_mut(self.cursor_row) else {
            return;
        };
        if self.cursor_col >= row.len() {
            return;
        }
        let n = count.min(row.len() - self.cursor_col);
        row.drain(self.cursor_col..self.cursor_col + n);
        row.resize(self.cols, Cell::default());
    }

    fn insert_chars(&mut self, count: usize) {
        let Some(row) = self.screen.get_mut(self.cursor_row) else {
            return;
        };
        if self.cursor_col >= row.len() {
            return;
        }
        let n = count.min(row.len() - self.cursor_col);
        for _ in 0..n {
            row.insert(self.cursor_col, Cell::default());
        }
        row.truncate(self.cols);
    }

    fn erase_chars(&mut self, count: usize) {
        let Some(row) = self.screen.get_mut(self.cursor_row) else {
            return;
        };
        let end = (self.cursor_col + count).min(row.len());
        if self.cursor_col < end {
            row[self.cursor_col..end].fill(Cell::default());
        }
    }
}

fn parse_extended_color(rest: &[usize]) -> Option<(AnsiColor, usize)> {
    match rest.first().copied()? {
        5 => {
            let idx = *rest.get(1)?;
            Some((AnsiColor::Indexed(idx.min(255) as u8), 2))
        }
        2 => {
            let r = (*rest.get(1)?).min(255) as u8;
            let g = (*rest.get(2)?).min(255) as u8;
            let b = (*rest.get(3)?).min(255) as u8;
            Some((AnsiColor::Rgb(r, g, b), 4))
        }
        _ => None,
    }
}

fn row_to_trimmed_string(row: &[Cell]) -> String {
    let end = row.iter().rposition(|c| c.ch != ' ').map_or(0, |i| i + 1);
    row[..end].iter().map(|c| c.ch).collect()
}

fn is_zero_width_char(ch: char) -> bool {
    matches!(
        ch,
        '\u{0300}'..='\u{036f}'
            | '\u{200b}'..='\u{200f}'
            | '\u{fe00}'..='\u{fe0f}'
            | '\u{feff}'
    )
}

fn build_spans_slice(cells: &[Cell]) -> Vec<StyledSpan> {
    if cells.is_empty() {
        return Vec::new();
    }
    let mut spans: Vec<StyledSpan> = Vec::new();
    for cell in cells {
        if let Some(last) = spans.last_mut()
            && last.style == cell.style
        {
            last.text.push(cell.ch);
            continue;
        }
        spans.push(StyledSpan {
            text: cell.ch.to_string(),
            style: cell.style,
        });
    }
    spans
}

fn build_spans(row: &[Cell]) -> Vec<StyledSpan> {
    let end = row
        .iter()
        .rposition(|c| c.ch != ' ' || c.style.bg != AnsiColor::Default || c.style.inverse)
        .map_or(0, |i| i + 1);
    build_spans_slice(&row[..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_sgr_colors_cursor_moves_and_osc_title() {
        let mut buf = AnsiTerminalBuffer::new(80, 12, 100);
        buf.push_str("\x1b]0;quorum-shell\x07");
        buf.push_str("\x1b[1;32mhello\x1b[0m world\r\n");
        buf.push_str("\x1b[38;2;255;128;0morange\x1b[0m");
        assert_eq!(buf.title.as_deref(), Some("quorum-shell"));

        let lines = buf.visible_lines(10);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].before_cursor[0].text, "hello");
        assert!(lines[0].before_cursor[0].style.bold);
        assert_eq!(lines[0].before_cursor[0].style.fg, AnsiColor::Indexed(2));
        assert_eq!(lines[0].before_cursor[1].text, " world");
        assert_eq!(lines[1].before_cursor[0].text, "orange");
        assert_eq!(
            lines[1].before_cursor[0].style.fg,
            AnsiColor::Rgb(255, 128, 0)
        );
        assert_eq!(lines[1].cursor_cell.map(|c| c.ch), Some(' '));
    }

    #[test]
    fn handles_chunked_csi_and_cursor_positioning_for_tui_screens() {
        let mut buf = AnsiTerminalBuffer::new(60, 8, 0);
        buf.push_str("\x1b[2;1HCurrent session");
        buf.push_str("\x1b[2;");
        buf.push_str("30H42% used");
        let text = buf.screen_text();
        let second_line = text.lines().nth(1).unwrap_or("");
        assert!(second_line.contains("Current session"));
        assert!(second_line.contains("42% used"));
    }

    #[test]
    fn splits_cursor_before_right_prompt_and_answers_dsr_queries() {
        let mut buf = AnsiTerminalBuffer::new(30, 6, 50);
        buf.push_str("\x1b[?2004h\x1b[?1h");
        assert!(buf.bracketed_paste);
        assert!(buf.app_cursor_keys);

        buf.push_str("> hi\x1b[26G08:12\x1b[5G\x1b[6n");
        assert_eq!(buf.take_replies(), vec!["\x1b[1;5R".to_owned()]);

        let lines = buf.visible_lines(10);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].before_cursor[0].text, "> hi");
        assert_eq!(lines[0].cursor_cell.map(|c| c.ch), Some(' '));
        assert!(
            lines[0]
                .after_cursor
                .iter()
                .map(|s| s.text.as_str())
                .collect::<String>()
                .ends_with("08:12")
        );
    }
}
