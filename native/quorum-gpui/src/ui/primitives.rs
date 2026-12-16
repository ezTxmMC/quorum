use crate::theme::{Theme, with_alpha};
use gpui::{BoxShadow, Div, Hsla, Pixels, div, point, prelude::*, px};

pub fn island(theme: &Theme) -> Div {
    div()
        .bg(theme.island)
        .border_1()
        .border_color(theme.island_edge)
        .rounded(theme.radius_island)
        .shadow(vec![
            BoxShadow {
                color: theme.sheen,
                offset: point(px(0.0), px(1.0)),
                blur_radius: px(0.0),
                spread_radius: px(0.0),
                inset: true,
            },
            BoxShadow {
                color: theme.shadow_color,
                offset: point(px(0.0), px(10.0)),
                blur_radius: px(24.0),
                spread_radius: px(-12.0),
                inset: false,
            },
        ])
}

pub fn island_float(theme: &Theme) -> Div {
    div()
        .bg(theme.overlay)
        .border_1()
        .border_color(theme.border_strong)
        .rounded(theme.radius_lg)
        .shadow(vec![
            BoxShadow {
                color: theme.sheen,
                offset: point(px(0.0), px(1.0)),
                blur_radius: px(0.0),
                spread_radius: px(0.0),
                inset: true,
            },
            BoxShadow {
                color: with_alpha(theme.shadow_color, 0.85),
                offset: point(px(0.0), px(18.0)),
                blur_radius: px(40.0),
                spread_radius: px(-8.0),
                inset: false,
            },
        ])
}

pub fn btn(theme: &Theme) -> Div {
    div()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .px(px(11.0))
        .py(px(5.0))
        .rounded(theme.radius_sm)
        .border_1()
        .border_color(theme.border)
        .bg(theme.surface)
        .text_color(theme.text)
        .text_size(px(12.5))
        .cursor_pointer()
        .hover(|s| s.bg(theme.hover).border_color(theme.border_strong))
}

pub fn btn_primary(theme: &Theme) -> Div {
    div()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .px(px(12.0))
        .py(px(6.0))
        .rounded(theme.radius_sm)
        .border_1()
        .border_color(with_alpha(theme.accent, 0.9))
        .bg(theme.accent)
        .text_color(theme.accent_fg)
        .text_size(px(12.5))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .cursor_pointer()
        .hover(|s| s.opacity(0.92))
}

pub fn btn_ghost(theme: &Theme) -> Div {
    div()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(5.0))
        .px(px(8.0))
        .py(px(4.0))
        .rounded(theme.radius_sm)
        .text_color(theme.muted)
        .text_size(px(12.0))
        .cursor_pointer()
        .hover(|s| s.bg(theme.hover).text_color(theme.text))
}

pub fn btn_danger(theme: &Theme) -> Div {
    div()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .px(px(10.0))
        .py(px(5.0))
        .rounded(theme.radius_sm)
        .border_1()
        .border_color(with_alpha(theme.bad, 0.35))
        .bg(theme.bad_soft)
        .text_color(theme.bad)
        .text_size(px(12.0))
        .cursor_pointer()
        .hover(|s| s.bg(with_alpha(theme.bad, 0.24)))
}

pub fn badge(_theme: &Theme, text: impl Into<gpui::SharedString>, tone: Hsla, bg: Hsla) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(4.0))
        .px(px(7.0))
        .py(px(2.0))
        .rounded_full()
        .bg(bg)
        .border_1()
        .border_color(with_alpha(tone, 0.25))
        .text_color(tone)
        .text_size(px(11.0))
        .font_weight(gpui::FontWeight::MEDIUM)
        .child(text.into())
}

pub fn section_card(theme: &Theme) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .p(px(14.0))
        .rounded(theme.radius)
        .border_1()
        .border_color(theme.border)
        .bg(theme.surface)
}

pub fn toggle_pill(theme: &Theme, active: bool) -> Div {
    let track_bg = if active { theme.accent } else { theme.active };
    div()
        .w(px(36.0))
        .h(px(20.0))
        .p(px(2.0))
        .rounded_full()
        .bg(track_bg)
        .flex()
        .items_center()
        .when(active, |d| d.justify_end())
        .when(!active, |d| d.justify_start())
        .cursor_pointer()
        .child(div().w(px(16.0)).h(px(16.0)).rounded_full().bg(if active {
            crate::theme::rgb_u32(0xffffff).into()
        } else {
            theme.text
        }))
}

pub fn status_dot(color: Hsla, size: Pixels) -> Div {
    div()
        .w(size)
        .h(size)
        .rounded_full()
        .bg(color)
        .flex_shrink_0()
}

pub fn h_divider(theme: &Theme) -> Div {
    div().w_full().h(px(1.0)).bg(theme.border)
}
