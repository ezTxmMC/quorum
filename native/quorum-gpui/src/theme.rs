use crate::state::models::AppearanceSettings;
use gpui::{Hsla, Pixels, Rems, Rgba, WindowAppearance, px, rems, rgba};

pub const BASE_REM_PX: f32 = 16.0;
pub const DEFAULT_ACCENT_HEX: &str = "#7c8cff";
pub const DEFAULT_CHAT_FONT_SIZE: f32 = 14.0;
pub const MIN_CHAT_FONT_SIZE: f32 = 12.0;
pub const MAX_CHAT_FONT_SIZE: f32 = 18.0;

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

pub fn resolve_theme_mode(setting: &str, system: WindowAppearance) -> ThemeMode {
    if setting.eq_ignore_ascii_case("light") {
        return ThemeMode::Light;
    }
    if setting.eq_ignore_ascii_case("system") {
        return match system {
            WindowAppearance::Light | WindowAppearance::VibrantLight => ThemeMode::Light,
            WindowAppearance::Dark | WindowAppearance::VibrantDark => ThemeMode::Dark,
        };
    }
    ThemeMode::Dark
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemePaletteId {
    Quorum,
    Midnight,
    Nord,
    Catppuccin,
    Rose,
    Forest,
}

#[derive(Clone, Copy, Debug)]
pub struct PalettePreset {
    pub id: ThemePaletteId,
    pub key: &'static str,
    pub label: &'static str,
    pub dark_swatches: [u32; 4],
    pub light_swatches: [u32; 4],
}

pub const PALETTE_PRESETS: [PalettePreset; 6] = [
    PalettePreset {
        id: ThemePaletteId::Quorum,
        key: "quorum",
        label: "Quorum",
        dark_swatches: [0x111319, 0x171a21, 0x1e222b, 0xeceff4],
        light_swatches: [0xecebe6, 0xf7f7f5, 0xffffff, 0x16181d],
    },
    PalettePreset {
        id: ThemePaletteId::Midnight,
        key: "midnight",
        label: "Mitternacht",
        dark_swatches: [0x090b10, 0x10131b, 0x171b26, 0xf1f5f9],
        light_swatches: [0xf1f3f8, 0xfafbfd, 0xffffff, 0x0f172a],
    },
    PalettePreset {
        id: ThemePaletteId::Nord,
        key: "nord",
        label: "Nord",
        dark_swatches: [0x242933, 0x2e3440, 0x3b4252, 0xeceff4],
        light_swatches: [0xe5e9f0, 0xeceff4, 0xf7f9fc, 0x2e3440],
    },
    PalettePreset {
        id: ThemePaletteId::Catppuccin,
        key: "catppuccin",
        label: "Catppuccin",
        dark_swatches: [0x181825, 0x1e1e2e, 0x292a3c, 0xcdd6f4],
        light_swatches: [0xe6e9ef, 0xeff1f5, 0xffffff, 0x4c4f69],
    },
    PalettePreset {
        id: ThemePaletteId::Rose,
        key: "rose",
        label: "Rosé",
        dark_swatches: [0x191724, 0x1f1d2e, 0x26233a, 0xe0def4],
        light_swatches: [0xf2e9e1, 0xfaf4ed, 0xfffaf3, 0x575279],
    },
    PalettePreset {
        id: ThemePaletteId::Forest,
        key: "forest",
        label: "Salbei",
        dark_swatches: [0x141b18, 0x1a231f, 0x222d28, 0xe4ebe6],
        light_swatches: [0xe8ece5, 0xf3f6f0, 0xfcfdf9, 0x1c2621],
    },
];

impl ThemePaletteId {
    pub fn from_opt(value: Option<&str>) -> Self {
        let Some(raw) = value else {
            return Self::Quorum;
        };
        match raw.trim().to_ascii_lowercase().as_str() {
            "midnight" => Self::Midnight,
            "nord" => Self::Nord,
            "catppuccin" => Self::Catppuccin,
            "rose" => Self::Rose,
            "forest" => Self::Forest,
            _ => Self::Quorum,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CornerStyle {
    Sharp,
    Default,
    Rounded,
}

impl CornerStyle {
    pub fn from_opt(value: Option<&str>) -> Self {
        let Some(raw) = value else {
            return Self::Default;
        };
        match raw.trim().to_ascii_lowercase().as_str() {
            "sharp" => Self::Sharp,
            "rounded" => Self::Rounded,
            _ => Self::Default,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Sharp => "sharp",
            Self::Default => "default",
            Self::Rounded => "rounded",
        }
    }

    pub const fn index(self) -> usize {
        match self {
            Self::Sharp => 0,
            Self::Default => 1,
            Self::Rounded => 2,
        }
    }

    pub const fn from_index(index: usize) -> Self {
        match index {
            0 => Self::Sharp,
            2 => Self::Rounded,
            _ => Self::Default,
        }
    }

    pub const fn window_radius_px(self) -> f32 {
        match self {
            Self::Sharp => 4.0,
            Self::Default => 10.0,
            Self::Rounded => 14.0,
        }
    }

    const fn radii(self) -> (f32, f32, f32, f32, f32) {
        match self {
            Self::Sharp => (7.0, 6.0, 5.0, 4.0, 9.0),
            Self::Default => (16.0, 14.0, 10.0, 7.0, 20.0),
            Self::Rounded => (22.0, 18.0, 13.0, 9.0, 24.0),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiDensity {
    Compact,
    Default,
    Spacious,
}

impl UiDensity {
    pub fn from_opt(value: Option<&str>) -> Self {
        let Some(raw) = value else {
            return Self::Default;
        };
        match raw.trim().to_ascii_lowercase().as_str() {
            "compact" => Self::Compact,
            "spacious" => Self::Spacious,
            _ => Self::Default,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Compact => "compact",
            Self::Default => "default",
            Self::Spacious => "spacious",
        }
    }

    pub const fn index(self) -> usize {
        match self {
            Self::Compact => 0,
            Self::Default => 1,
            Self::Spacious => 2,
        }
    }

    pub const fn from_index(index: usize) -> Self {
        match index {
            0 => Self::Compact,
            2 => Self::Spacious,
            _ => Self::Default,
        }
    }

    pub const fn msg_gap_em(self) -> f32 {
        match self {
            Self::Compact => 14.0,
            Self::Default => 22.0,
            Self::Spacious => 28.0,
        }
    }

    pub const fn md_gap_em(self) -> f32 {
        match self {
            Self::Compact => 6.5,
            Self::Default => 9.0,
            Self::Spacious => 12.0,
        }
    }

    pub const fn bubble_px(self) -> f32 {
        match self {
            Self::Compact => 13.0,
            Self::Default => 16.0,
            Self::Spacious => 18.0,
        }
    }

    pub const fn bubble_py(self) -> f32 {
        match self {
            Self::Compact => 7.5,
            Self::Default => 10.0,
            Self::Spacious => 12.0,
        }
    }

    pub const fn sidebar_row_py(self) -> f32 {
        match self {
            Self::Compact => 4.0,
            Self::Default => 6.0,
            Self::Spacious => 8.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatWidth {
    Narrow,
    Default,
    Wide,
    Full,
}

impl ChatWidth {
    pub fn from_opt(value: Option<&str>) -> Self {
        let Some(raw) = value else {
            return Self::Default;
        };
        match raw.trim().to_ascii_lowercase().as_str() {
            "narrow" => Self::Narrow,
            "wide" => Self::Wide,
            "full" => Self::Full,
            _ => Self::Default,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Narrow => "narrow",
            Self::Default => "default",
            Self::Wide => "wide",
            Self::Full => "full",
        }
    }

    pub const fn index(self) -> usize {
        match self {
            Self::Narrow => 0,
            Self::Default => 1,
            Self::Wide => 2,
            Self::Full => 3,
        }
    }

    pub const fn from_index(index: usize) -> Self {
        match index {
            0 => Self::Narrow,
            2 => Self::Wide,
            3 => Self::Full,
            _ => Self::Default,
        }
    }

    pub const fn max_width_em(self) -> Option<f32> {
        match self {
            Self::Narrow => Some(780.0),
            Self::Default => Some(1024.0),
            Self::Wide => Some(1360.0),
            Self::Full => None,
        }
    }

    pub const fn centered_composer_max_em(self) -> f32 {
        match self {
            Self::Narrow => 700.0,
            Self::Default => 768.0,
            Self::Wide => 880.0,
            Self::Full => 960.0,
        }
    }
}

pub const UI_FONT_PRESETS: [(&str, &str); 9] = [
    ("System", ".SystemUIFont"),
    ("Inter", "Inter"),
    ("IBM Plex Sans", "IBM Plex Sans"),
    ("Noto Sans", "Noto Sans"),
    ("Cantarell", "Cantarell"),
    ("Roboto", "Roboto"),
    ("Ubuntu", "Ubuntu"),
    ("SF Pro Text", "SF Pro Text"),
    ("Segoe UI", "Segoe UI"),
];

pub const CODE_FONT_PRESETS: [(&str, &str); 9] = [
    ("JetBrains Mono", "JetBrains Mono"),
    ("Fira Code", "Fira Code"),
    ("Cascadia Code", "Cascadia Code"),
    ("IBM Plex Mono", "IBM Plex Mono"),
    ("Source Code Pro", "Source Code Pro"),
    ("Hack", "Hack"),
    ("SF Mono", "SF Mono"),
    ("Menlo", "Menlo"),
    ("System Monospace", "monospace"),
];

pub const fn default_code_font() -> &'static str {
    if cfg!(target_os = "macos") {
        "Menlo"
    } else {
        "JetBrains Mono"
    }
}

pub fn resolve_ui_font(value: Option<&str>) -> &'static str {
    let Some(raw) = value.map(str::trim).filter(|s| !s.is_empty()) else {
        return ".SystemUIFont";
    };
    if raw.eq_ignore_ascii_case("system") {
        return ".SystemUIFont";
    }
    UI_FONT_PRESETS
        .iter()
        .find(|(_, family)| family.eq_ignore_ascii_case(raw))
        .map_or(".SystemUIFont", |(_, family)| *family)
}

const LINUX_UI_FONT_FALLBACKS: [&str; 9] = [
    "IBM Plex Sans",
    "Noto Sans",
    "Inter",
    "Roboto",
    "Fira Sans",
    "Ubuntu",
    "DejaVu Sans",
    "Cantarell",
    "Liberation Sans",
];

/// Resolves an installed multi-weight sans-serif font on Linux when `.SystemUIFont` (mapped to
/// `IBM Plex Sans` by `gpui_platform_linux`) or a chosen family is missing, preventing GPUI's
/// fallback stack from stripping `FontWeight::BOLD` / `EXTRA_BOLD` down to `NORMAL`.
pub fn pick_installed_linux_ui_font(
    requested: &'static str,
    installed_fonts: &[String],
) -> &'static str {
    if requested != ".SystemUIFont"
        && installed_fonts
            .iter()
            .any(|name| name.eq_ignore_ascii_case(requested))
    {
        return requested;
    }
    for candidate in LINUX_UI_FONT_FALLBACKS {
        if installed_fonts
            .iter()
            .any(|name| name.eq_ignore_ascii_case(candidate))
        {
            return candidate;
        }
    }
    requested
}

pub fn resolve_code_font(value: Option<&str>) -> &'static str {
    let Some(raw) = value.map(str::trim).filter(|s| !s.is_empty()) else {
        return default_code_font();
    };
    // CoreText on macOS does not resolve the CSS/fontconfig alias "monospace".
    if cfg!(target_os = "macos") && raw.eq_ignore_ascii_case("monospace") {
        return "Menlo";
    }
    CODE_FONT_PRESETS
        .iter()
        .find(|(_, family)| family.eq_ignore_ascii_case(raw))
        .map_or_else(default_code_font, |(_, family)| *family)
}

fn sanitize_chat_font_size(size: Option<f32>) -> f32 {
    let Some(raw) = size.filter(|v| v.is_finite()) else {
        return DEFAULT_CHAT_FONT_SIZE;
    };
    let stepped = (raw * 2.0).round() / 2.0;
    stepped.clamp(MIN_CHAT_FONT_SIZE, MAX_CHAT_FONT_SIZE)
}

#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub mode: ThemeMode,
    pub palette: ThemePaletteId,
    pub corners: CornerStyle,
    pub density: UiDensity,
    pub chat_width: ChatWidth,
    pub ui_font: &'static str,
    pub code_font: &'static str,
    pub chat_font_size: f32,
    pub accent_user_bubbles: bool,
    pub show_timestamps: bool,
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
    pub radius_composer_px: f32,
}

struct SurfaceTokens {
    base: u32,
    island: u32,
    island_edge: u32,
    surface: u32,
    overlay: u32,
    composer_bg: u32,
    input: u32,
    hover: u32,
    active: u32,
    border: u32,
    border_strong: u32,
    text: u32,
    muted: u32,
    subtle: u32,
    ok: u32,
    warn: u32,
    bad: u32,
    sheen: u32,
    shadow: u32,
    soft_alpha: f32,
}

fn surface_tokens(mode: ThemeMode, palette: ThemePaletteId) -> SurfaceTokens {
    match (mode, palette) {
        (ThemeMode::Dark, ThemePaletteId::Quorum) => SurfaceTokens {
            base: 0x111319,
            island: 0x171a21,
            island_edge: 0xffffff12,
            surface: 0x1e222b,
            overlay: 0x252a36,
            composer_bg: 0x1f232c,
            input: 0x202530,
            hover: 0x292f3d,
            active: 0x32394a,
            border: 0xffffff16,
            border_strong: 0xffffff29,
            text: 0xeceff4,
            muted: 0xa3adbf,
            subtle: 0x758096,
            ok: 0x4ade80,
            warn: 0xfbbf24,
            bad: 0xf87171,
            sheen: 0xffffff0f,
            shadow: 0x00000088,
            soft_alpha: 0.15,
        },
        (ThemeMode::Dark, ThemePaletteId::Midnight) => SurfaceTokens {
            base: 0x090b10,
            island: 0x10131b,
            island_edge: 0xffffff14,
            surface: 0x171b26,
            overlay: 0x1e2432,
            composer_bg: 0x161b26,
            input: 0x181d29,
            hover: 0x222938,
            active: 0x2b3346,
            border: 0xffffff17,
            border_strong: 0xffffff2c,
            text: 0xf1f5f9,
            muted: 0x9aa6bc,
            subtle: 0x6b778f,
            ok: 0x4ade80,
            warn: 0xfbbf24,
            bad: 0xf87171,
            sheen: 0xffffff10,
            shadow: 0x000000a8,
            soft_alpha: 0.16,
        },
        (ThemeMode::Dark, ThemePaletteId::Nord) => SurfaceTokens {
            base: 0x242933,
            island: 0x2e3440,
            island_edge: 0xd8dee916,
            surface: 0x3b4252,
            overlay: 0x434c5e,
            composer_bg: 0x373e4d,
            input: 0x3b4252,
            hover: 0x465063,
            active: 0x4c566a,
            border: 0xd8dee91a,
            border_strong: 0xd8dee930,
            text: 0xeceff4,
            muted: 0xc2cbd9,
            subtle: 0x8f9bb0,
            ok: 0xa3be8c,
            warn: 0xebcb8b,
            bad: 0xbf616a,
            sheen: 0xffffff10,
            shadow: 0x00000078,
            soft_alpha: 0.16,
        },
        (ThemeMode::Dark, ThemePaletteId::Catppuccin) => SurfaceTokens {
            base: 0x181825,
            island: 0x1e1e2e,
            island_edge: 0xcdd6f414,
            surface: 0x292a3c,
            overlay: 0x313244,
            composer_bg: 0x262739,
            input: 0x292a3c,
            hover: 0x36384d,
            active: 0x45475a,
            border: 0xcdd6f418,
            border_strong: 0xcdd6f42d,
            text: 0xcdd6f4,
            muted: 0xa6adc8,
            subtle: 0x7f849c,
            ok: 0xa6e3a1,
            warn: 0xf9e2af,
            bad: 0xf38ba8,
            sheen: 0xffffff0f,
            shadow: 0x00000088,
            soft_alpha: 0.16,
        },
        (ThemeMode::Dark, ThemePaletteId::Rose) => SurfaceTokens {
            base: 0x191724,
            island: 0x1f1d2e,
            island_edge: 0xe0def414,
            surface: 0x26233a,
            overlay: 0x312e49,
            composer_bg: 0x252238,
            input: 0x292640,
            hover: 0x35314f,
            active: 0x403d52,
            border: 0xe0def418,
            border_strong: 0xe0def42c,
            text: 0xe0def4,
            muted: 0xa8a4c2,
            subtle: 0x7d7999,
            ok: 0x9ccfd8,
            warn: 0xf6c177,
            bad: 0xeb6f92,
            sheen: 0xffffff0e,
            shadow: 0x0000008c,
            soft_alpha: 0.16,
        },
        (ThemeMode::Dark, ThemePaletteId::Forest) => SurfaceTokens {
            base: 0x141b18,
            island: 0x1a231f,
            island_edge: 0xe4ebe613,
            surface: 0x222d28,
            overlay: 0x2a3731,
            composer_bg: 0x212c27,
            input: 0x24302a,
            hover: 0x2e3c36,
            active: 0x374740,
            border: 0xe4ebe617,
            border_strong: 0xe4ebe62a,
            text: 0xe4ebe6,
            muted: 0xa3b5aa,
            subtle: 0x73857b,
            ok: 0x7dd39d,
            warn: 0xe9c46a,
            bad: 0xe77d7d,
            sheen: 0xffffff0e,
            shadow: 0x00000088,
            soft_alpha: 0.15,
        },
        (ThemeMode::Light, ThemePaletteId::Quorum) => SurfaceTokens {
            base: 0xecebe6,
            island: 0xf7f7f5,
            island_edge: 0x0f172a14,
            surface: 0xffffff,
            overlay: 0xffffff,
            composer_bg: 0xffffff,
            input: 0xffffff,
            hover: 0xefeee9,
            active: 0xe5e3dc,
            border: 0x0f172a17,
            border_strong: 0x0f172a2b,
            text: 0x16181d,
            muted: 0x4b515e,
            subtle: 0x646b78,
            ok: 0x16a34a,
            warn: 0xb45309,
            bad: 0xdc2626,
            sheen: 0xffffffb3,
            shadow: 0x0f172a22,
            soft_alpha: 0.14,
        },
        (ThemeMode::Light, ThemePaletteId::Midnight) => SurfaceTokens {
            base: 0xeef1f7,
            island: 0xf9fafd,
            island_edge: 0x0f172a14,
            surface: 0xffffff,
            overlay: 0xffffff,
            composer_bg: 0xffffff,
            input: 0xffffff,
            hover: 0xebeff6,
            active: 0xdfe6f0,
            border: 0x0f172a17,
            border_strong: 0x0f172a2a,
            text: 0x0f172a,
            muted: 0x475569,
            subtle: 0x64748b,
            ok: 0x16a34a,
            warn: 0xb45309,
            bad: 0xdc2626,
            sheen: 0xffffffc0,
            shadow: 0x0f172a20,
            soft_alpha: 0.14,
        },
        (ThemeMode::Light, ThemePaletteId::Nord) => SurfaceTokens {
            base: 0xe5e9f0,
            island: 0xeceff4,
            island_edge: 0x2e344016,
            surface: 0xf7f9fc,
            overlay: 0xffffff,
            composer_bg: 0xfafbfd,
            input: 0xffffff,
            hover: 0xe0e5ee,
            active: 0xd8dee9,
            border: 0x2e344019,
            border_strong: 0x2e34402e,
            text: 0x2e3440,
            muted: 0x4c566a,
            subtle: 0x677389,
            ok: 0x4f7d47,
            warn: 0xb07d2b,
            bad: 0xb54852,
            sheen: 0xffffffb8,
            shadow: 0x2e344020,
            soft_alpha: 0.14,
        },
        (ThemeMode::Light, ThemePaletteId::Catppuccin) => SurfaceTokens {
            base: 0xe6e9ef,
            island: 0xeff1f5,
            island_edge: 0x4c4f6916,
            surface: 0xfafbfc,
            overlay: 0xffffff,
            composer_bg: 0xffffff,
            input: 0xffffff,
            hover: 0xe2e6ee,
            active: 0xdce0e8,
            border: 0x4c4f6919,
            border_strong: 0x4c4f692e,
            text: 0x4c4f69,
            muted: 0x5c5f77,
            subtle: 0x7c7f93,
            ok: 0x40a02b,
            warn: 0xdf8e1d,
            bad: 0xd20f39,
            sheen: 0xffffffb8,
            shadow: 0x4c4f6920,
            soft_alpha: 0.14,
        },
        (ThemeMode::Light, ThemePaletteId::Rose) => SurfaceTokens {
            base: 0xf2e9e1,
            island: 0xfaf4ed,
            island_edge: 0x57527916,
            surface: 0xfffaf3,
            overlay: 0xfffdf9,
            composer_bg: 0xfffaf3,
            input: 0xfffdf9,
            hover: 0xf0e5db,
            active: 0xe7d9cc,
            border: 0x5752791a,
            border_strong: 0x5752792e,
            text: 0x464263,
            muted: 0x6b6687,
            subtle: 0x8984a3,
            ok: 0x286983,
            warn: 0xc4832b,
            bad: 0xb4637a,
            sheen: 0xffffffba,
            shadow: 0x5752791e,
            soft_alpha: 0.14,
        },
        (ThemeMode::Light, ThemePaletteId::Forest) => SurfaceTokens {
            base: 0xe8ece5,
            island: 0xf3f6f0,
            island_edge: 0x1c262115,
            surface: 0xfcfdf9,
            overlay: 0xffffff,
            composer_bg: 0xfcfdf9,
            input: 0xffffff,
            hover: 0xe3e8df,
            active: 0xd8dfd3,
            border: 0x1c262118,
            border_strong: 0x1c26212c,
            text: 0x1c2621,
            muted: 0x495950,
            subtle: 0x67786e,
            ok: 0x1e874b,
            warn: 0xb37414,
            bad: 0xc93b3b,
            sheen: 0xffffffb6,
            shadow: 0x1c26211e,
            soft_alpha: 0.14,
        },
    }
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
    pub fn from_appearance(
        mode: ThemeMode,
        accent_hex: &str,
        appearance: &AppearanceSettings,
    ) -> Self {
        let palette = ThemePaletteId::from_opt(appearance.palette.as_deref());
        let corners = CornerStyle::from_opt(appearance.corner_radius.as_deref());
        let density = UiDensity::from_opt(appearance.density.as_deref());
        let chat_width = ChatWidth::from_opt(appearance.chat_width.as_deref());
        let ui_font = resolve_ui_font(appearance.font_family.as_deref());
        let code_font = resolve_code_font(appearance.code_font_family.as_deref());
        let chat_font_size = sanitize_chat_font_size(appearance.chat_font_size);
        let accent_user_bubbles = appearance.accent_user_bubbles.unwrap_or(false);
        let show_timestamps = appearance.show_timestamps.unwrap_or(true);

        let accent_rgb = parse_hex_rgb(accent_hex).unwrap_or(0x7c8cff);
        let accent: Hsla = rgb_u32(accent_rgb).into();
        let accent_soft = with_alpha(accent, 0.16);
        let accent_fg = contrast_fg(accent_rgb);

        let tok = surface_tokens(mode, palette);
        let ok: Hsla = rgb_u32(tok.ok).into();
        let warn: Hsla = rgb_u32(tok.warn).into();
        let bad: Hsla = rgb_u32(tok.bad).into();
        let (r_island, r_lg, r_md, r_sm, r_composer) = corners.radii();

        Self {
            mode,
            palette,
            corners,
            density,
            chat_width,
            ui_font,
            code_font,
            chat_font_size,
            accent_user_bubbles,
            show_timestamps,
            base: rgb_u32(tok.base).into(),
            island: rgb_u32(tok.island).into(),
            island_edge: rgba(tok.island_edge).into(),
            surface: rgb_u32(tok.surface).into(),
            overlay: rgb_u32(tok.overlay).into(),
            composer_bg: rgb_u32(tok.composer_bg).into(),
            input: rgb_u32(tok.input).into(),
            hover: rgb_u32(tok.hover).into(),
            active: rgb_u32(tok.active).into(),
            border: rgba(tok.border).into(),
            border_strong: rgba(tok.border_strong).into(),
            text: rgb_u32(tok.text).into(),
            muted: rgb_u32(tok.muted).into(),
            subtle: rgb_u32(tok.subtle).into(),
            accent,
            accent_soft,
            accent_fg,
            ok,
            ok_soft: with_alpha(ok, tok.soft_alpha),
            warn,
            warn_soft: with_alpha(warn, tok.soft_alpha),
            bad,
            bad_soft: with_alpha(bad, tok.soft_alpha),
            sheen: rgba(tok.sheen).into(),
            shadow_color: rgba(tok.shadow).into(),
            radius_island: em(r_island),
            radius_lg: em(r_lg),
            radius: em(r_md),
            radius_sm: em(r_sm),
            radius_composer_px: r_composer,
        }
    }

    pub fn code_palette(&self) -> CodePalette {
        CodePalette::for_mode(self.mode)
    }
}

pub const ACCENT_PRESETS: [(&str, &str); 9] = [
    ("Indigo", "#7c8cff"),
    ("Terracotta", "#d97757"),
    ("Emerald", "#10a37f"),
    ("Blue", "#4c8bf5"),
    ("Fuchsia", "#e879f9"),
    ("Amber", "#f59e0b"),
    ("Cyan", "#22d3ee"),
    ("Rose", "#f43f5e"),
    ("Violet", "#a855f7"),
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

pub fn normalize_hex_color(hex: &str) -> Option<String> {
    let rgb = parse_hex_rgb(hex)?;
    Some(format!("#{rgb:06x}"))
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
        assert_eq!(normalize_hex_color("ABC"), Some("#aabbcc".to_owned()));
        assert_eq!(normalize_hex_color("#7C8CFF"), Some("#7c8cff".to_owned()));
        assert_eq!(normalize_hex_color("xyz"), None);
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

    #[test]
    fn resolves_system_theme_mode_from_window_appearance() {
        assert_eq!(
            resolve_theme_mode("system", WindowAppearance::Light),
            ThemeMode::Light
        );
        assert_eq!(
            resolve_theme_mode("system", WindowAppearance::VibrantLight),
            ThemeMode::Light
        );
        assert_eq!(
            resolve_theme_mode("system", WindowAppearance::Dark),
            ThemeMode::Dark
        );
        assert_eq!(
            resolve_theme_mode("dark", WindowAppearance::Light),
            ThemeMode::Dark
        );
        assert_eq!(
            resolve_theme_mode("light", WindowAppearance::Dark),
            ThemeMode::Light
        );
    }

    #[test]
    fn builds_distinct_palettes_and_appearance_options() {
        let appearance = AppearanceSettings {
            palette: Some("nord".to_owned()),
            corner_radius: Some("sharp".to_owned()),
            density: Some("compact".to_owned()),
            chat_width: Some("wide".to_owned()),
            font_family: Some("Inter".to_owned()),
            code_font_family: Some("Fira Code".to_owned()),
            chat_font_size: Some(16.2),
            accent_user_bubbles: Some(true),
            show_timestamps: Some(false),
            reduce_motion: Some(true),
            smooth_scroll: Some(false),
        };
        let theme = Theme::from_appearance(ThemeMode::Dark, "#22d3ee", &appearance);
        assert_eq!(theme.palette, ThemePaletteId::Nord);
        assert_eq!(theme.corners, CornerStyle::Sharp);
        assert_eq!(theme.density, UiDensity::Compact);
        assert_eq!(theme.chat_width, ChatWidth::Wide);
        assert_eq!(theme.ui_font, "Inter");
        assert_eq!(theme.code_font, "Fira Code");
        assert_eq!(theme.chat_font_size, 16.0);
        assert!(theme.accent_user_bubbles);
        assert!(!theme.show_timestamps);
        assert_eq!(theme.radius_composer_px, 9.0);
        assert_eq!(theme.base, Hsla::from(rgb_u32(0x242933)));
    }

    #[test]
    fn deserializes_legacy_settings_without_appearance_and_roundtrips_new_fields() {
        let legacy_json = r##"{"theme":"dark","accent":"#7c8cff","language":"de"}"##;
        let legacy: crate::state::models::Settings = serde_json::from_str(legacy_json).unwrap();
        assert_eq!(legacy.appearance, AppearanceSettings::default());
        let theme = Theme::from_appearance(ThemeMode::Dark, &legacy.accent, &legacy.appearance);
        assert_eq!(theme.palette, ThemePaletteId::Quorum);
        assert_eq!(theme.corners, CornerStyle::Default);
        assert_eq!(theme.density, UiDensity::Default);
        assert_eq!(theme.chat_width, ChatWidth::Default);
        assert_eq!(theme.chat_font_size, DEFAULT_CHAT_FONT_SIZE);
        assert!(!theme.accent_user_bubbles);
        assert!(theme.show_timestamps);
        assert_eq!(theme.radius_composer_px, 20.0);

        let custom_json = r##"{
            "theme": "system",
            "accent": "#f43f5e",
            "appearance": {
                "palette": "catppuccin",
                "cornerRadius": "rounded",
                "density": "spacious",
                "chatWidth": "full",
                "fontFamily": "Inter",
                "codeFontFamily": "Fira Code",
                "chatFontSize": 15.5,
                "accentUserBubbles": true,
                "showTimestamps": false,
                "reduceMotion": true,
                "smoothScroll": false
            }
        }"##;
        let parsed: crate::state::models::Settings = serde_json::from_str(custom_json).unwrap();
        assert_eq!(parsed.theme, "system");
        assert_eq!(parsed.appearance.palette.as_deref(), Some("catppuccin"));
        assert_eq!(parsed.appearance.corner_radius.as_deref(), Some("rounded"));
        assert_eq!(parsed.appearance.density.as_deref(), Some("spacious"));
        assert_eq!(parsed.appearance.chat_width.as_deref(), Some("full"));
        assert_eq!(parsed.appearance.chat_font_size, Some(15.5));
        assert_eq!(parsed.appearance.accent_user_bubbles, Some(true));
        assert_eq!(parsed.appearance.show_timestamps, Some(false));
        assert_eq!(parsed.appearance.reduce_motion, Some(true));
        assert_eq!(parsed.appearance.smooth_scroll, Some(false));

        let roundtrip: crate::state::models::Settings =
            serde_json::from_str(&serde_json::to_string(&parsed).unwrap()).unwrap();
        assert_eq!(roundtrip.appearance, parsed.appearance);
    }

    #[test]
    fn picks_installed_linux_ui_font_when_system_default_is_absent() {
        let installed = vec!["Adwaita Sans".to_owned(), "Noto Sans".to_owned()];
        assert_eq!(
            pick_installed_linux_ui_font(".SystemUIFont", &installed),
            "Noto Sans"
        );
        assert_eq!(
            pick_installed_linux_ui_font("Inter", &installed),
            "Noto Sans"
        );
        let with_inter = vec!["Inter".to_owned(), "Noto Sans".to_owned()];
        assert_eq!(pick_installed_linux_ui_font("Inter", &with_inter), "Inter");
    }
}
