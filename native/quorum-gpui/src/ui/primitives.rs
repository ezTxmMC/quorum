use crate::theme::{Theme, em, with_alpha};
use crate::ui::icons::{icon, icon_hover};
use crate::ui::motion::{
    SPRING_BOUNCY, SPRING_SMOOTH, SPRING_SNAPPY, pop_anchored, spring_phase, spring_scalar,
};
use gpui::{
    Anchor, AnimationExt, AnyElement, AnyView, App, BoxShadow, Context, Div, ElementId, FontWeight,
    Hsla, Rems, SharedString, Window, anchored, deferred, div, point, prelude::*, px, relative,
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
        .occlude()
        .on_scroll(|_ev, _win, cx| cx.stop_propagation())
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
        .occlude()
        .on_scroll(|_ev, _win, cx| cx.stop_propagation())
        .rounded(em(theme.radius_composer_px))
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

pub fn icon_for_btn(name: &'static str, size: f32, theme: &Theme) -> AnyElement {
    icon_hover(name, size, theme.muted, theme.text, "ibtn")
}

pub fn icon_for_danger_btn(name: &'static str, size: f32, theme: &Theme) -> AnyElement {
    icon_hover(name, size, theme.subtle, theme.bad, "ibtn")
}

fn icon_btn_base(theme: &Theme, size: f32) -> Div {
    div()
        .group("ibtn")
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

pub fn kbd_chip(theme: &Theme, keys: impl Into<SharedString>) -> Div {
    div()
        .px(em(5.0))
        .py(em(1.5))
        .rounded(em(4.0))
        .bg(with_alpha(theme.base, 0.72))
        .border_1()
        .border_color(theme.border_strong)
        .font_family(theme.code_font)
        .text_size(em(10.0))
        .text_color(theme.muted)
        .child(keys.into())
}

struct QuorumTooltip {
    theme: Theme,
    label: SharedString,
    shortcut: Option<SharedString>,
}

impl Render for QuorumTooltip {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        div()
            .px(em(8.5))
            .py(em(5.0))
            .rounded(theme.radius_sm)
            .bg(theme.overlay)
            .border_1()
            .border_color(theme.border_strong)
            .shadow(vec![BoxShadow {
                color: with_alpha(theme.shadow_color, 0.7),
                offset: point(px(0.0), px(6.0)),
                blur_radius: px(16.0),
                spread_radius: px(-4.0),
                inset: false,
            }])
            .flex()
            .items_center()
            .gap(em(7.0))
            .text_size(em(11.5))
            .text_color(theme.text)
            .child(self.label.clone())
            .when_some(self.shortcut.clone(), |d, key| {
                d.child(kbd_chip(&theme, key))
            })
    }
}

pub fn build_tooltip_view(
    theme: Theme,
    label: impl Into<SharedString>,
    shortcut: Option<SharedString>,
    cx: &mut App,
) -> AnyView {
    let label = label.into();
    cx.new(move |_| QuorumTooltip {
        theme,
        label,
        shortcut,
    })
    .into()
}

pub fn simple_tooltip(
    theme: Theme,
    label: impl Into<SharedString>,
    shortcut: Option<&'static str>,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let label = label.into();
    let shortcut = shortcut.map(SharedString::from);
    move |_window, cx| build_tooltip_view(theme, label.clone(), shortcut.clone(), cx)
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

pub fn section_eyebrow(theme: &Theme, text: impl Into<SharedString>) -> Div {
    div()
        .text_size(em(10.5))
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.subtle)
        .child(text.into())
}

pub fn view_header(
    theme: &Theme,
    icon_name: &'static str,
    title: impl Into<SharedString>,
    subtitle: impl Into<SharedString>,
) -> Div {
    div()
        .w_full()
        .flex()
        .items_center()
        .gap(em(12.0))
        .pb(em(4.0))
        .child(
            div()
                .w(em(36.0))
                .h(em(36.0))
                .rounded(theme.radius)
                .bg(theme.accent_soft)
                .border_1()
                .border_color(with_alpha(theme.accent, 0.30))
                .flex()
                .items_center()
                .justify_center()
                .flex_shrink_0()
                .child(icon(icon_name, 17.0, theme.accent)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(em(2.0))
                .child(
                    div()
                        .text_size(em(16.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text)
                        .truncate()
                        .child(title.into()),
                )
                .child(
                    div()
                        .text_size(em(12.0))
                        .text_color(theme.subtle)
                        .truncate()
                        .child(subtitle.into()),
                ),
        )
}

pub fn empty_state(
    theme: &Theme,
    icon_name: &'static str,
    title: impl Into<SharedString>,
    subtitle: impl Into<SharedString>,
) -> Div {
    div()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(em(8.0))
        .py(em(48.0))
        .px(em(20.0))
        .child(
            div()
                .w(em(44.0))
                .h(em(44.0))
                .rounded(theme.radius_lg)
                .bg(theme.surface)
                .border_1()
                .border_color(theme.border)
                .flex()
                .items_center()
                .justify_center()
                .child(icon(icon_name, 20.0, theme.accent)),
        )
        .child(
            div()
                .text_size(em(14.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text)
                .child(title.into()),
        )
        .child(
            div()
                .max_w(em(360.0))
                .text_size(em(12.0))
                .text_color(theme.subtle)
                .child(subtitle.into()),
        )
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
                    .child(pop_anchored(
                        id,
                        div()
                            .occlude()
                            .on_scroll(|_ev, _win, cx| cx.stop_propagation())
                            .child(card),
                    )),
            )
            .with_priority(2),
        )
        .into_any_element()
}

pub fn anchored_above_right_popover(id: impl Into<ElementId>, card: AnyElement) -> AnyElement {
    div()
        .absolute()
        .top_0()
        .right_0()
        .child(
            deferred(
                anchored()
                    .anchor(Anchor::BottomRight)
                    .snap_to_window_with_margin(px(16.0))
                    .offset(point(px(0.0), px(-8.0)))
                    .child(pop_anchored(
                        id,
                        div()
                            .occlude()
                            .on_scroll(|_ev, _win, cx| cx.stop_propagation())
                            .child(card),
                    )),
            )
            .with_priority(2),
        )
        .into_any_element()
}

pub struct SegmentedOption {
    pub id: &'static str,
    pub label: SharedString,
    pub icon: Option<&'static str>,
    pub dot: Option<Hsla>,
}

// Fluid full-width segmented control with a spring-gliding thumb indicator.
pub fn segmented_slider(
    thumb_id: impl Into<ElementId>,
    theme: &Theme,
    options: Vec<SegmentedOption>,
    active_index: usize,
    on_select: impl Fn(usize, &mut Window, &mut App) + Clone + 'static,
) -> AnyElement {
    let count = options.len().max(1);
    let count_f = count as f32;
    let clamped_idx = active_index.min(count - 1);
    let thumb_bg = theme.overlay;
    let thumb_border = with_alpha(theme.border_strong, 0.75);
    let sheen = theme.sheen;
    let shadow = with_alpha(theme.shadow_color, 0.35);

    div()
        .w_full()
        .p(em(2.5))
        .rounded(theme.radius_sm)
        .bg(with_alpha(theme.base, 0.65))
        .border_1()
        .border_color(theme.border)
        .child(
            div()
                .relative()
                .w_full()
                .flex()
                .items_center()
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .w(relative(1.0 / count_f))
                        .rounded(em(5.5))
                        .bg(thumb_bg)
                        .border_1()
                        .border_color(thumb_border)
                        .shadow(vec![
                            BoxShadow {
                                color: sheen,
                                offset: point(px(0.0), px(1.0)),
                                blur_radius: px(0.0),
                                spread_radius: px(0.0),
                                inset: true,
                            },
                            BoxShadow {
                                color: shadow,
                                offset: point(px(0.0), px(2.0)),
                                blur_radius: px(6.0),
                                spread_radius: px(-2.0),
                                inset: false,
                            },
                        ])
                        .with_spring(
                            thumb_id,
                            spring_scalar(SPRING_SNAPPY, clamped_idx as f32),
                            move |thumb, pos| {
                                let max_slot = (count_f - 1.0).max(0.0);
                                let frac = pos.clamp(-0.06, max_slot + 0.06) / count_f;
                                thumb.left(relative(frac))
                            },
                        ),
                )
                .children(options.into_iter().enumerate().map(|(idx, opt)| {
                    let selected = idx == clamped_idx;
                    let cb = on_select.clone();
                    div()
                        .id(SharedString::from(format!("seg-{}", opt.id)))
                        .relative()
                        .flex_1()
                        .min_w_0()
                        .py(em(6.0))
                        .px(em(8.0))
                        .rounded(em(5.5))
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap(em(6.0))
                        .cursor_pointer()
                        .text_size(em(12.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(if selected { theme.text } else { theme.subtle })
                        .hover(|s| s.text_color(theme.text))
                        .on_click(move |_ev, win, cx| cb(idx, win, cx))
                        .when_some(opt.dot, |d, color| d.child(status_dot(color, em(6.0))))
                        .when_some(opt.icon, |d, ico| {
                            d.child(icon(
                                ico,
                                13.0,
                                if selected { theme.text } else { theme.subtle },
                            ))
                        })
                        .child(div().truncate().child(opt.label))
                })),
        )
        .into_any_element()
}

pub fn animated_progress_bar(
    id: impl Into<ElementId>,
    theme: &Theme,
    percent: f32,
    height_em: f32,
    fill_color: Hsla,
) -> AnyElement {
    let clamped = percent.clamp(0.0, 100.0);
    div()
        .w_full()
        .h(em(height_em))
        .rounded_full()
        .bg(theme.active)
        .overflow_hidden()
        .child(div().h_full().rounded_full().bg(fill_color).with_spring(
            id,
            spring_scalar(SPRING_SMOOTH, clamped),
            |bar, val| bar.w(relative((val / 100.0).clamp(0.0, 1.0))),
        ))
        .into_any_element()
}
