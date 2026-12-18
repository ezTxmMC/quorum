use crate::theme::{em, with_alpha};
use crate::ui::icons::icon_svg;
use gpui::{
    Animation, AnimationExt, ElementId, Hsla, IntoElement, Rems, SpringAnimation, SpringConfig,
    SpringPlayback, Styled, Transformation, div, ease_in_out, ease_out_quint, percentage,
    prelude::*, pulsating_between, px, relative,
};
use std::time::Duration;

// Calibrated to match Quorum's Lumen motion curves (--ease-out & --ease-spring).
pub const SPRING_SNAPPY: SpringConfig = SpringConfig::new(440.0, 34.0, 1.0);
pub const SPRING_SMOOTH: SpringConfig = SpringConfig::new(340.0, 36.0, 1.0);
pub const SPRING_BOUNCY: SpringConfig = SpringConfig::new(460.0, 27.0, 1.0);

pub fn spring_phase(config: SpringConfig, active: bool) -> SpringAnimation<bool> {
    SpringAnimation::new(config).to(active).with_epsilon(0.002)
}

pub fn spring_scalar(config: SpringConfig, target: f32) -> SpringAnimation<f32> {
    SpringAnimation::new(config).to(target).with_epsilon(0.002)
}

pub fn spring_scalar_snapped(
    config: SpringConfig,
    target: f32,
    snap: bool,
) -> SpringAnimation<f32> {
    let anim = spring_scalar(config, target);
    if snap {
        return anim.playback(SpringPlayback::Completed);
    }
    anim
}

pub fn pop_in<E: Styled + IntoElement + 'static>(
    id: impl Into<ElementId>,
    element: E,
) -> impl IntoElement {
    element.with_animation(
        id,
        Animation::new(Duration::from_millis(180)).with_easing(ease_out_quint()),
        |el, t| {
            let clamped = t.clamp(0.0, 1.0);
            el.opacity(clamped).mt(em(6.0 * (1.0 - clamped)))
        },
    )
}

// Opacity-only entrance for gpui::anchored() popovers, whose children must have no outer margin.
pub fn pop_anchored<E: Styled + IntoElement + 'static>(
    id: impl Into<ElementId>,
    element: E,
) -> impl IntoElement {
    element.with_animation(
        id,
        Animation::new(Duration::from_millis(140)).with_easing(ease_out_quint()),
        |el, t| el.opacity(t.clamp(0.0, 1.0)),
    )
}

pub fn chevron_indicator(open: bool, color: Hsla) -> gpui::AnyElement {
    let icon = icon_svg("chevron-down", 12.0, color);
    if open {
        return icon
            .with_transformation(Transformation::rotate(percentage(0.5)))
            .into_any_element();
    }
    icon.into_any_element()
}

pub fn backdrop_in<E: Styled + IntoElement + 'static>(
    id: impl Into<ElementId>,
    element: E,
) -> impl IntoElement {
    element.with_animation(
        id,
        Animation::new(Duration::from_millis(160)).with_easing(ease_out_quint()),
        |el, t| el.opacity(t.clamp(0.0, 1.0)),
    )
}

pub fn route_enter<E: Styled + IntoElement + 'static>(
    id: impl Into<ElementId>,
    direction: i8,
    element: E,
) -> impl IntoElement {
    element.with_animation(
        id,
        Animation::new(Duration::from_millis(200)).with_easing(ease_out_quint()),
        move |el, t| {
            let clamped = t.clamp(0.0, 1.0);
            let rem = 1.0 - clamped;
            let el = el.opacity(clamped);
            if direction > 0 {
                return el.pl(em(16.0 * rem));
            }
            if direction < 0 {
                return el.pr(em(16.0 * rem));
            }
            el.pt(em(8.0 * rem))
        },
    )
}

pub fn msg_send_in<E: Styled + IntoElement + 'static>(
    id: impl Into<ElementId>,
    element: E,
) -> impl IntoElement {
    element.with_animation(
        id,
        Animation::new(Duration::from_millis(260)).with_easing(ease_out_quint()),
        |el, t| {
            let clamped = t.clamp(0.0, 1.0);
            el.opacity(clamped).mt(em(14.0 * (1.0 - clamped)))
        },
    )
}

pub fn panel_slide_in<E: Styled + IntoElement + 'static>(
    id: impl Into<ElementId>,
    element: E,
) -> impl IntoElement {
    element.with_animation(
        id,
        Animation::new(Duration::from_millis(200)).with_easing(ease_out_quint()),
        |el, t| {
            let clamped = t.clamp(0.0, 1.0);
            el.opacity(clamped).ml(em(14.0 * (1.0 - clamped)))
        },
    )
}

pub fn tab_enter<E: Styled + IntoElement + 'static>(
    id: impl Into<ElementId>,
    element: E,
) -> impl IntoElement {
    element.with_animation(
        id,
        Animation::new(Duration::from_millis(180)).with_easing(ease_out_quint()),
        |el, t| {
            let clamped = t.clamp(0.0, 1.0);
            el.opacity(clamped).pt(em(8.0 * (1.0 - clamped)))
        },
    )
}

pub fn bar_grow<E: Styled + IntoElement + 'static>(
    id: impl Into<ElementId>,
    target_height: f32,
    element: E,
) -> impl IntoElement {
    element.with_animation(
        id,
        Animation::new(Duration::from_millis(360)).with_easing(ease_out_quint()),
        move |el, t| {
            let clamped = t.clamp(0.0, 1.0);
            el.h(em((target_height * clamped).max(2.0)))
                .opacity(0.35 + 0.65 * clamped)
        },
    )
}

pub fn pulsing_dot(id: impl Into<ElementId>, color: Hsla, size: Rems) -> impl IntoElement {
    div()
        .w(size)
        .h(size)
        .rounded_full()
        .bg(color)
        .flex_shrink_0()
        .with_animation(
            id,
            Animation::new(Duration::from_millis(1200))
                .repeat_synced()
                .with_easing(pulsating_between(0.32, 1.0))
                .with_max_fps(20.0),
            |el, alpha| el.opacity(alpha.clamp(0.2, 1.0)),
        )
}

pub fn pulsing_text<E: Styled + IntoElement + 'static>(
    id: impl Into<ElementId>,
    element: E,
) -> impl IntoElement {
    element.with_animation(
        id,
        Animation::new(Duration::from_millis(1400))
            .repeat_synced()
            .with_easing(pulsating_between(0.45, 1.0))
            .with_max_fps(20.0),
        |el, alpha| el.opacity(alpha.clamp(0.3, 1.0)),
    )
}

pub fn spinning_icon(
    id: impl Into<ElementId>,
    name: &'static str,
    size: f32,
    color: Hsla,
) -> impl IntoElement {
    icon_svg(name, size, color).with_animation(
        id,
        Animation::new(Duration::from_millis(900))
            .repeat_synced()
            .with_max_fps(30.0),
        |svg, delta| svg.with_transformation(Transformation::rotate(percentage(delta))),
    )
}

// Soft glowing top accent bar sliding across the composer while an agent run is active.
pub fn run_beam(id: impl Into<ElementId>, accent: Hsla) -> impl IntoElement {
    div()
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .h(px(2.0))
        .overflow_hidden()
        .child(
            div()
                .absolute()
                .top_0()
                .h(px(2.0))
                .w(relative(0.36))
                .rounded_full()
                .bg(with_alpha(accent, 0.85))
                .with_animation(
                    id,
                    Animation::new(Duration::from_millis(2100))
                        .repeat_synced()
                        .with_easing(ease_in_out)
                        .with_max_fps(30.0),
                    |bar, t| {
                        // Sweep cleanly from off-left (-0.36) to off-right (+1.0).
                        let x = -0.36 + t * 1.36;
                        bar.left(relative(x))
                    },
                ),
        )
}

// 2-step blink (~1.9 Hz) eliminates idle 20 FPS full-window redraws while keeping a crisp cursor.
pub fn blinking_caret(id: impl Into<ElementId>, color: Hsla) -> impl IntoElement {
    div()
        .w(em(1.5))
        .h(em(16.0))
        .rounded(px(1.0))
        .bg(color)
        .flex_shrink_0()
        .with_animation(
            id,
            Animation::new(Duration::from_millis(1060))
                .repeat()
                .with_steps(2),
            |caret, step| caret.opacity(if step < 0.5 { 1.0 } else { 0.15 }),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::SpringState;

    #[test]
    fn spring_configs_settle_within_half_second() {
        for cfg in [SPRING_SNAPPY, SPRING_SMOOTH, SPRING_BOUNCY] {
            let start = SpringState {
                position: 0.0,
                velocity: 0.0,
            };
            let settled = cfg.settle_time(start, 1.0, 0.002);
            assert!(
                settled <= Duration::from_millis(600),
                "spring took too long to settle: {settled:?}"
            );
            let end = cfg.step(start, 1.0, settled.as_secs_f32());
            assert!((end.position - 1.0).abs() <= 0.01);
        }
    }
}
