use crate::theme::{Theme, em, with_alpha};
use crate::ui::motion::{SPRING_BOUNCY, pop_anchored, spring_phase};
use gpui::{
    Anchor, AnimationExt, AnyElement, BoxShadow, Div, ElementId, Hsla, Rems, anchored, deferred,
    div, point, prelude::*, px,
};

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
        .rounded(em(20.0))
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
        .w(em(size))
        .h(em(size))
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
        .gap(em(6.0))
        .px(em(11.0))
        .py(em(5.5))
        .rounded(theme.radius_sm)
        .border_1()
        .border_color(theme.border)
        .bg(theme.surface)
        .text_color(theme.text)
        .text_size(em(12.5))
        .cursor_pointer()
        .hover(|s| s.bg(theme.hover).border_color(theme.border_strong))
}

pub fn btn_primary(theme: &Theme) -> Div {
    div()
        .flex()
        .items_center()
        .justify_center()
        .gap(em(6.0))
        .px(em(12.0))
        .py(em(5.5))
        .rounded(theme.radius_sm)
        .border_1()
        .border_color(with_alpha(theme.accent, 0.9))
        .bg(theme.accent)
        .text_color(theme.accent_fg)
        .text_size(em(12.5))
        .font_weight(gpui::FontWeight::MEDIUM)
        .cursor_pointer()
        .hover(|s| s.opacity(0.92))
}

pub fn btn_ghost(theme: &Theme) -> Div {
    div()
        .flex()
        .items_center()
        .justify_center()
        .gap(em(5.0))
        .px(em(8.0))
        .py(em(4.0))
        .rounded(theme.radius_sm)
        .text_color(theme.muted)
        .text_size(em(12.0))
        .cursor_pointer()
        .hover(|s| s.bg(theme.hover).text_color(theme.text))
}

pub fn btn_danger(theme: &Theme) -> Div {
    div()
        .flex()
        .items_center()
        .justify_center()
        .gap(em(6.0))
        .px(em(10.0))
        .py(em(5.0))
        .rounded(theme.radius_sm)
        .border_1()
        .border_color(with_alpha(theme.bad, 0.35))
        .bg(theme.bad_soft)
        .text_color(theme.bad)
        .text_size(em(12.0))
        .cursor_pointer()
        .hover(|s| s.bg(with_alpha(theme.bad, 0.24)))
}

pub fn badge(_theme: &Theme, text: impl Into<gpui::SharedString>, tone: Hsla, bg: Hsla) -> Div {
    div()
        .flex()
        .items_center()
        .gap(em(4.0))
        .px(em(7.0))
        .py(em(2.0))
        .rounded_full()
        .bg(bg)
        .border_1()
        .border_color(with_alpha(tone, 0.25))
        .text_color(tone)
        .text_size(em(11.0))
        .font_weight(gpui::FontWeight::MEDIUM)
        .child(text.into())
}

pub fn section_card(theme: &Theme) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(em(12.0))
        .p(em(16.0))
        .rounded(theme.radius_lg)
        .border_1()
        .border_color(theme.border)
        .bg(with_alpha(theme.surface, 0.55))
}

// Exact 32x18 toggle pill with spring-animated 14px white knob matching src/components/ui.tsx.
pub fn toggle_pill_animated(id: impl Into<ElementId>, theme: &Theme, active: bool) -> AnyElement {
    toggle_switch_animated(id, theme, active, false)
}

pub fn toggle_switch_animated(
    id: impl Into<ElementId>,
    theme: &Theme,
    active: bool,
    danger: bool,
) -> AnyElement {
    let off_bg = theme.active;
    let on_bg = if danger { theme.bad } else { theme.accent };
    let knob_color = crate::theme::rgb_u32(0xffffff);
    div()
        .relative()
        .w(em(32.0))
        .h(em(18.0))
        .rounded_full()
        .flex_shrink_0()
        .cursor_pointer()
        .with_spring(
            id,
            spring_phase(SPRING_BOUNCY, active),
            move |track, phase| {
                let track_bg = phase.interpolate_clamped(off_bg, on_bg);
                // Clamp slightly past [0,1] for subtle spring overshoot while staying inside the pill.
                let knob_x = 2.0 + 14.0 * phase.0.clamp(-0.08, 1.08);
                track.bg(track_bg).child(
                    div()
                        .absolute()
                        .top(em(2.0))
                        .left(em(knob_x))
                        .w(em(14.0))
                        .h(em(14.0))
                        .rounded_full()
                        .bg(knob_color),
                )
            },
        )
        .into_any_element()
}

pub fn status_dot(color: Hsla, size: Rems) -> Div {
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

// Mounts a floating popover directly above a relative trigger button without shifting layout.
pub fn anchored_above_popover(id: impl Into<ElementId>, card: AnyElement) -> AnyElement {
    div()
        .absolute()
        .top_0()
        .left_0()
        .child(
            deferred(
                anchored()
                    .anchor(Anchor::BottomLeft)
                    .snap_to_window_with_margin(px(16.0))
                    .offset(point(px(0.0), px(-8.0)))
                    .child(pop_anchored(id, div().occlude().child(card))),
            )
            .with_priority(2),
        )
        .into_any_element()
}
