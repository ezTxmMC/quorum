use gpui::{Hsla, Pixels, Rems, Rgba, px, rems, rgba};

pub const BASE_REM_PX: f32 = 16.0;

// Maps a 1x design pixel value into Rems so text, icons, and layout controls
// automatically honor OS font scaling (`cx.text_scale_factor()` -> `window.rem_size()`).
pub const fn em(px_at_1x: f32) -> Rems {
    rems(px_at_1x / BASE_REM_PX)
}

pub fn rem_size_for_scale(text_scale: f32) -> Pixels {
    let clamped = if text_scale.is_finite() {
        text_scale.clamp(0.75, 3.0)
    } else {
        1.0
    };
    px(BASE_REM_PX * clamped)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeMode {
    Dark,
    Light,
}

#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub mode: ThemeMode,
    pub base: Hsla,
    pub island: Hsla,
    pub island_edge: Hsla,
    pub surface: Hsla,
    pub overlay: Hsla,
    pub composer_bg: Hsla,
    pub input: Hsla,
    pub hover: Hsla,
    pub active: Hsla,
    pub border: Hsla,
    pub border_strong: Hsla,
    pub text: Hsla,
    pub muted: Hsla,
    pub subtle: Hsla,
    pub accent: Hsla,
    pub accent_soft: Hsla,
    pub accent_fg: Hsla,
    pub ok: Hsla,
    pub ok_soft: Hsla,
    pub warn: Hsla,
    pub warn_soft: Hsla,
    pub bad: Hsla,
    pub bad_soft: Hsla,
    pub sheen: Hsla,
    pub shadow_color: Hsla,
    pub radius_island: Rems,
    pub radius_lg: Rems,
    pub radius: Rems,
    pub radius_sm: Rems,
}

#[derive(Clone, Copy, Debug)]
pub struct CodePalette {
    pub keyword: Hsla,
    pub string: Hsla,
    pub comment: Hsla,
    pub number: Hsla,
    pub type_name: Hsla,
}

impl CodePalette {
    pub fn for_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Dark => Self {
                keyword: rgb_u32(0xc792ea).into(),
                string: rgb_u32(0xa3e635).into(),
                comment: rgb_u32(0x6b778d).into(),
                number: rgb_u32(0xf78c6c).into(),
                type_name: rgb_u32(0x82aaff).into(),
            },
            ThemeMode::Light => Self {
                keyword: rgb_u32(0x7c3aed).into(),
                string: rgb_u32(0x15803d).into(),
                comment: rgb_u32(0x64748b).into(),
                number: rgb_u32(0xc2410c).into(),
                type_name: rgb_u32(0x1d4ed8).into(),
            },
        }
    }
}

pub fn contrast_fg(rgb: u32) -> Hsla {
    let r = ((rgb >> 16) & 0xff) as f32 / 255.0;
    let g = ((rgb >> 8) & 0xff) as f32 / 255.0;
    let b = (rgb & 0xff) as f32 / 255.0;
    let luminance = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    if luminance > 0.56 {
        return rgb_u32(0x0c0e14).into();
    }
    rgb_u32(0xffffff).into()
}

impl Theme {
    pub fn build(mode: ThemeMode, accent_hex: &str) -> Self {
        let accent_rgb = parse_hex_rgb(accent_hex).unwrap_or(0x7c8cff);
        let accent: Hsla = rgb_u32(accent_rgb).into();
        let accent_soft = with_alpha(accent, 0.16);
        let accent_fg = contrast_fg(accent_rgb);

        match mode {
            ThemeMode::Dark => {
                let ok: Hsla = rgb_u32(0x4ade80).into();
                let warn: Hsla = rgb_u32(0xfbbf24).into();
                let bad: Hsla = rgb_u32(0xf87171).into();
                Self {
                    mode,
                    base: rgb_u32(0x111319).into(),
                    island: rgb_u32(0x171a21).into(),
                    island_edge: rgba(0xffffff12).into(),
                    surface: rgb_u32(0x1e222b).into(),
                    overlay: rgb_u32(0x252a36).into(),
                    composer_bg: rgb_u32(0x1f232c).into(),
                    input: rgb_u32(0x202530).into(),
                    hover: rgb_u32(0x292f3d).into(),
                    active: rgb_u32(0x32394a).into(),
                    border: rgba(0xffffff16).into(),
                    border_strong: rgba(0xffffff29).into(),
                    text: rgb_u32(0xeceff4).into(),
                    muted: rgb_u32(0xa3adbf).into(),
                    subtle: rgb_u32(0x758096).into(),
                    accent,
                    accent_soft,
                    accent_fg,
                    ok,
                    ok_soft: with_alpha(ok, 0.15),
                    warn,
                    warn_soft: with_alpha(warn, 0.15),
                    bad,
                    bad_soft: with_alpha(bad, 0.15),
                    sheen: rgba(0xffffff0f).into(),
                    shadow_color: rgba(0x00000088).into(),
                    radius_island: em(16.0),
                    radius_lg: em(14.0),
                    radius: em(10.0),
                    radius_sm: em(7.0),
                }
            }
            ThemeMode::Light => {
                let ok: Hsla = rgb_u32(0x16a34a).into();
                let warn: Hsla = rgb_u32(0xb45309).into();
                let bad: Hsla = rgb_u32(0xdc2626).into();
                Self {
                    mode,
                    base: rgb_u32(0xecebe6).into(),
                    island: rgb_u32(0xf7f7f5).into(),
                    island_edge: rgba(0x0f172a14).into(),
                    surface: rgb_u32(0xffffff).into(),
                    overlay: rgb_u32(0xffffff).into(),
                    composer_bg: rgb_u32(0xffffff).into(),
                    input: rgb_u32(0xffffff).into(),
                    hover: rgb_u32(0xefeee9).into(),
                    active: rgb_u32(0xe5e3dc).into(),
                    border: rgba(0x0f172a17).into(),
                    border_strong: rgba(0x0f172a2b).into(),
                    text: rgb_u32(0x16181d).into(),
                    muted: rgb_u32(0x4b515e).into(),
                    subtle: rgb_u32(0x646b78).into(),
                    accent,
                    accent_soft,
                    accent_fg,
                    ok,
                    ok_soft: with_alpha(ok, 0.14),
                    warn,
                    warn_soft: with_alpha(warn, 0.14),
                    bad,
                    bad_soft: with_alpha(bad, 0.14),
                    sheen: rgba(0xffffffb3).into(),
                    shadow_color: rgba(0x0f172a22).into(),
                    radius_island: em(16.0),
                    radius_lg: em(14.0),
                    radius: em(10.0),
                    radius_sm: em(7.0),
                }
            }
        }
    }

    pub fn code_palette(&self) -> CodePalette {
        CodePalette::for_mode(self.mode)
    }
}

// Exact 7 accent swatches from SettingsModal.tsx.
pub const ACCENT_PRESETS: [(&str, &str); 7] = [
    ("Indigo", "#7c8cff"),
    ("Terracotta", "#d97757"),
    ("Emerald", "#10a37f"),
    ("Blue", "#4c8bf5"),
    ("Fuchsia", "#e879f9"),
    ("Amber", "#f59e0b"),
    ("Cyan", "#22d3ee"),
];

pub fn rgb_u32(hex: u32) -> Rgba {
    gpui::rgb(hex)
}

// Scales existing alpha (matching CSS/Tailwind `/opacity` modifiers on semi-transparent borders).
pub fn with_alpha(mut color: Hsla, alpha: f32) -> Hsla {
    color.a = (color.a * alpha).clamp(0.0, 1.0);
    color
}

pub fn parse_hex_rgb(hex: &str) -> Option<u32> {
    let trimmed = hex.trim().trim_start_matches('#');
    if trimmed.len() == 6 {
        return u32::from_str_radix(trimmed, 16).ok();
    }
    if trimmed.len() == 3 {
        let r = u32::from_str_radix(&trimmed[0..1], 16).ok()?;
        let g = u32::from_str_radix(&trimmed[1..2], 16).ok()?;
        let b = u32::from_str_radix(&trimmed[2..3], 16).ok()?;
        return Some(((r * 17) << 16) | ((g * 17) << 8) | (b * 17));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_six_and_three_digit_hex_colors() {
        assert_eq!(parse_hex_rgb("#7c8cff"), Some(0x7c8cff));
        assert_eq!(parse_hex_rgb("4f7bff"), Some(0x4f7bff));
        assert_eq!(parse_hex_rgb("#abc"), Some(0xaabbcc));
        assert_eq!(parse_hex_rgb("invalid"), None);
    }

    #[test]
    fn with_alpha_scales_existing_translucency() {
        let semi: Hsla = rgba(0xffffff29).into();
        let scaled = with_alpha(semi, 0.5);
        assert!(scaled.a < semi.a);
        assert!((scaled.a - semi.a * 0.5).abs() < 0.002);
    }

    #[test]
    fn rem_size_follows_os_text_scale_and_clamps_invalid_values() {
        assert_eq!(rem_size_for_scale(1.0), px(16.0));
        assert_eq!(rem_size_for_scale(1.25), px(20.0));
        assert_eq!(rem_size_for_scale(f32::NAN), px(16.0));
        assert_eq!(rem_size_for_scale(0.1), px(12.0));
        assert_eq!(rem_size_for_scale(9.0), px(48.0));
    }

    #[test]
    fn contrast_fg_picks_dark_text_on_bright_accents_and_light_on_deep_accents() {
        let dark_fg: Hsla = rgb_u32(0x0c0e14).into();
        let light_fg: Hsla = rgb_u32(0xffffff).into();
        assert_eq!(contrast_fg(0x22d3ee), dark_fg);
        assert_eq!(contrast_fg(0xf59e0b), dark_fg);
        assert_eq!(contrast_fg(0x4c8bf5), light_fg);
        assert_eq!(contrast_fg(0x10a37f), light_fg);
    }
}
