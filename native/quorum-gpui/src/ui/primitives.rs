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

pub fn composer_shell(theme: &Theme) -> Div {
    div()
        .rounded(px(20.0))
        .bg(theme.composer_bg)
        .border_1()
        .border_color(theme.border_strong)
        .shadow(vec![
            BoxShadow {
                color: theme.sheen,
                offset: point(px(0.0), px(1.0)),
                blur_radius: px(0.0),
                spread_radius: px(0.0),
                inset: true,
            },
            BoxShadow {
                color: with_alpha(theme.shadow_color, 0.72),
                offset: point(px(0.0), px(10.0)),
                blur_radius: px(30.0),
                spread_radius: px(-12.0),
                inset: false,
            },
        ])
}

pub fn icon_btn(theme: &Theme, size: f32) -> Div {
    icon_btn_base(theme, size).hover(|s| s.bg(theme.hover).text_color(theme.text))
}

pub fn icon_btn_danger(theme: &Theme, size: f32) -> Div {
    icon_btn_base(theme, size).hover(|s| s.bg(theme.bad_soft).text_color(theme.bad))
}

fn icon_btn_base(theme: &Theme, size: f32) -> Div {
    div()
        .w(px(size))
        .h(px(size))
        .rounded(theme.radius_sm)
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .text_color(theme.muted)
        .cursor_pointer()
}

pub fn btn(theme: &Theme) -> Div {
    div()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .px(px(11.0))
        .py(px(5.5))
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
        .py(px(5.5))
        .rounded(theme.radius_sm)
        .border_1()
        .border_color(with_alpha(theme.accent, 0.9))
        .bg(theme.accent)
        .text_color(theme.accent_fg)
        .text_size(px(12.5))
        .font_weight(gpui::FontWeight::MEDIUM)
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
        .gap(px(12.0))
        .p(px(16.0))
        .rounded(theme.radius_lg)
        .border_1()
        .border_color(theme.border)
        .bg(with_alpha(theme.surface, 0.55))
}

// Exact 32x18 toggle pill with 14px white knob from src/components/ui.tsx.
pub fn toggle_pill(theme: &Theme, active: bool) -> Div {
    toggle_switch(theme, active, false)
}

pub fn toggle_switch(theme: &Theme, active: bool, danger: bool) -> Div {
    let track_bg = if active {
        if danger { theme.bad } else { theme.accent }
    } else {
        theme.active
    };
    div()
        .w(px(32.0))
        .h(px(18.0))
        .p(px(2.0))
        .rounded_full()
        .bg(track_bg)
        .flex()
        .items_center()
        .flex_shrink_0()
        .when(active, |d| d.justify_end())
        .when(!active, |d| d.justify_start())
        .cursor_pointer()
        .child(
            div()
                .w(px(14.0))
                .h(px(14.0))
                .rounded_full()
                .bg(crate::theme::rgb_u32(0xffffff)),
        )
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
