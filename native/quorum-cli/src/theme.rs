use ratatui::style::Color;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeMode {
    Dark,
    Light,
}

#[derive(Clone, Copy, Debug)]
pub struct TuiTheme {
    pub mode: ThemeMode,
    pub base: Color,
    pub island: Color,
    pub surface: Color,
    pub elevated: Color,
    pub border: Color,
    pub text: Color,
    pub muted: Color,
    pub subtle: Color,
    pub accent: Color,
    pub accent_fg: Color,
    pub ok: Color,
    pub warn: Color,
    pub bad: Color,
    pub code_bg: Color,
    pub code_kw: Color,
    pub code_str: Color,
    pub code_num: Color,
    pub code_comment: Color,
    pub code_type: Color,
}

pub const ACCENT_PRESETS: [(&str, &str); 7] = [
    ("Indigo", "#7c8cff"),
    ("Sky", "#4f7bff"),
    ("Violet", "#8a6bff"),
    ("Emerald", "#34d399"),
    ("Amber", "#f59e0b"),
    ("Rose", "#f43f5e"),
    ("Cyan", "#38bdf8"),
];

impl TuiTheme {
    pub fn build(mode: ThemeMode, accent_hex: &str) -> Self {
        let (ar, ag, ab) = parse_hex(accent_hex).unwrap_or((0x7c, 0x8c, 0xff));
        let accent = Color::Rgb(ar, ag, ab);
        let accent_fg = contrast_fg(ar, ag, ab);

        if mode == ThemeMode::Light {
            return Self {
                mode,
                base: Color::Rgb(0xf4, 0xf6, 0xfa),
                island: Color::Rgb(0xff, 0xff, 0xff),
                surface: Color::Rgb(0xea, 0xee, 0xf5),
                elevated: Color::Rgb(0xe1, 0xe7, 0xf2),
                border: Color::Rgb(0xcf, 0xd6, 0xe3),
                text: Color::Rgb(0x16, 0x1a, 0x24),
                muted: Color::Rgb(0x4b, 0x55, 0x65),
                subtle: Color::Rgb(0x64, 0x6b, 0x78),
                accent,
                accent_fg,
                ok: Color::Rgb(0x15, 0x80, 0x3d),
                warn: Color::Rgb(0xb4, 0x53, 0x09),
                bad: Color::Rgb(0xc8, 0x1e, 0x1e),
                code_bg: Color::Rgb(0xee, 0xf2, 0xf8),
                code_kw: Color::Rgb(0x6d, 0x28, 0xd9),
                code_str: Color::Rgb(0x15, 0x80, 0x3d),
                code_num: Color::Rgb(0xc2, 0x41, 0x0c),
                code_comment: Color::Rgb(0x6b, 0x72, 0x80),
                code_type: Color::Rgb(0x03, 0x69, 0xa1),
            };
        }

        Self {
            mode,
            base: Color::Rgb(0x11, 0x13, 0x19),
            island: Color::Rgb(0x17, 0x1a, 0x21),
            surface: Color::Rgb(0x1e, 0x22, 0x2b),
            elevated: Color::Rgb(0x25, 0x2a, 0x36),
            border: Color::Rgb(0x2d, 0x34, 0x45),
            text: Color::Rgb(0xec, 0xf0, 0xf8),
            muted: Color::Rgb(0x9e, 0xa8, 0xbd),
            subtle: Color::Rgb(0x6c, 0x76, 0x8c),
            accent,
            accent_fg,
            ok: Color::Rgb(0x34, 0xd3, 0x99),
            warn: Color::Rgb(0xfb, 0xbf, 0x24),
            bad: Color::Rgb(0xf8, 0x71, 0x71),
            code_bg: Color::Rgb(0x13, 0x16, 0x1d),
            code_kw: Color::Rgb(0xc0, 0x84, 0xfc),
            code_str: Color::Rgb(0x4a, 0xde, 0x80),
            code_num: Color::Rgb(0xfb, 0x92, 0x3c),
            code_comment: Color::Rgb(0x6c, 0x76, 0x8c),
            code_type: Color::Rgb(0x38, 0xbd, 0xf8),
        }
    }
}

pub fn parse_hex(hex: &str) -> Option<(u8, u8, u8)> {
    let clean = hex.trim().trim_start_matches('#');
    if clean.len() == 6 {
        let r = u8::from_str_radix(&clean[0..2], 16).ok()?;
        let g = u8::from_str_radix(&clean[2..4], 16).ok()?;
        let b = u8::from_str_radix(&clean[4..6], 16).ok()?;
        return Some((r, g, b));
    }
    None
}

pub fn rgb_u32(color: u32) -> Color {
    let r = ((color >> 16) & 0xff) as u8;
    let g = ((color >> 8) & 0xff) as u8;
    let b = (color & 0xff) as u8;
    Color::Rgb(r, g, b)
}

pub fn contrast_fg(r: u8, g: u8, b: u8) -> Color {
    let lum = 0.2126 * f32::from(r) + 0.7152 * f32::from(g) + 0.0722 * f32::from(b);
    if lum > 152.0 {
        return Color::Rgb(0x11, 0x13, 0x19);
    }
    Color::Rgb(0xff, 0xff, 0xff)
}

pub fn lerp_color(a: Color, b: Color, t: f32) -> Color {
    let k = t.clamp(0.0, 1.0);
    let (Color::Rgb(r1, g1, b1), Color::Rgb(r2, g2, b2)) = (a, b) else {
        return a;
    };
    let r = (f32::from(r1) + (f32::from(r2) - f32::from(r1)) * k).round() as u8;
    let g = (f32::from(g1) + (f32::from(g2) - f32::from(g1)) * k).round() as u8;
    let b = (f32::from(b1) + (f32::from(b2) - f32::from(b1)) * k).round() as u8;
    Color::Rgb(r, g, b)
}

/// Quorum prism gradient color along normalized phase `t` in `[0, 1]`.
pub fn brand_gradient(phase: f32) -> Color {
    let wave = (phase * std::f32::consts::TAU).sin() * 0.5 + 0.5;
    let left = Color::Rgb(0x4f, 0x7b, 0xff);
    let mid = Color::Rgb(0x8a, 0x6b, 0xff);
    let right = Color::Rgb(0xc9, 0xd3, 0xff);
    if wave < 0.5 {
        return lerp_color(left, mid, wave * 2.0);
    }
    lerp_color(mid, right, (wave - 0.5) * 2.0)
}

pub fn spinner_glyph(tick: u64) -> &'static str {
    const FRAMES: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
    FRAMES[(tick as usize) % FRAMES.len()]
}

pub fn pulse_glyph(tick: u64) -> &'static str {
    const FRAMES: [&str; 4] = ["●", "◉", "○", "◉"];
    FRAMES[((tick / 4) as usize) % FRAMES.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_high_contrast_foreground_for_bright_and_deep_accents() {
        let dark = TuiTheme::build(ThemeMode::Dark, "#38bdf8");
        assert_eq!(dark.accent_fg, Color::Rgb(0x11, 0x13, 0x19));
        let deep = TuiTheme::build(ThemeMode::Dark, "#4f7bff");
        assert_eq!(deep.accent_fg, Color::Rgb(0xff, 0xff, 0xff));
    }

    #[test]
    fn brand_gradient_returns_rgb() {
        assert!(matches!(brand_gradient(0.25), Color::Rgb(_, _, _)));
        assert!(matches!(brand_gradient(0.75), Color::Rgb(_, _, _)));
    }
}
