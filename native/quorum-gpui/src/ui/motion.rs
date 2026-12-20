use crate::theme::{BASE_REM_PX, em, with_alpha};
use crate::ui::icons::icon_svg;
use gpui::{
    Animation, AnimationExt, App, ElementId, Hsla, InteractiveElement, IntoElement, LineCap,
    LineJoin, PathBuilder, PathStyle, Rems, ScrollEvent, ScrollHandle, SharedString,
    SpringAnimation, SpringConfig, SpringPlayback, StatefulInteractiveElement, StrokeOptions,
    Styled, Transformation, Window, canvas, div, ease_in_out, ease_out_quint, percentage, point,
    prelude::*, pulsating_between, px,
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::f32::consts::PI;
use std::time::{Duration, Instant};

const COMPOSER_BEAM_RADIUS_PX: f32 = 20.0;
const SMOOTH_SCROLL_RATE: f32 = 18.0;
const SMOOTH_SCROLL_SNAP_PX: f32 = 0.35;
const SMOOTH_SCROLL_WHEEL_BOOST: f32 = 1.15;
const MAX_SMOOTH_SCROLL_HANDLES: usize = 128;

struct SmoothScrollEntry {
    handle: ScrollHandle,
    target_y: f32,
    active: bool,
    last_tick: Instant,
}

thread_local! {
    static SMOOTH_SCROLL_REGISTRY: RefCell<HashMap<String, SmoothScrollEntry>> =
        RefCell::new(HashMap::new());
}

pub fn step_smooth_scroll(current: f32, target: f32, dt_secs: f32) -> (f32, bool) {
    if !current.is_finite() || !target.is_finite() {
        return (0.0, false);
    }
    let diff = target - current;
    if diff.abs() < SMOOTH_SCROLL_SNAP_PX {
        return (target, false);
    }
    let dt = dt_secs.clamp(0.001, 0.05);
    let alpha = 1.0 - (-dt * SMOOTH_SCROLL_RATE).exp();
    let next = current + diff * alpha;
    if (target - next).abs() < SMOOTH_SCROLL_SNAP_PX {
        (target, false)
    } else {
        (next, true)
    }
}

pub fn smooth_scroll_handle(key: &str) -> ScrollHandle {
    SMOOTH_SCROLL_REGISTRY.with(|cell| {
        let mut map = cell.borrow_mut();
        if let Some(entry) = map.get(key) {
            return entry.handle.clone();
        }
        if map.len() >= MAX_SMOOTH_SCROLL_HANDLES {
            map.retain(|_, v| v.active);
            if map.len() >= MAX_SMOOTH_SCROLL_HANDLES {
                map.clear();
            }
        }
        let handle = ScrollHandle::new();
        map.insert(
            key.to_owned(),
            SmoothScrollEntry {
                handle: handle.clone(),
                target_y: 0.0,
                active: false,
                last_tick: Instant::now(),
            },
        );
        handle
    })
}

pub fn cancel_smooth_scroll(key: &str) {
    SMOOTH_SCROLL_REGISTRY.with(|cell| {
        if let Some(entry) = cell.borrow_mut().get_mut(key) {
            entry.active = false;
        }
    });
}

fn schedule_smooth_scroll_frame(key: String, handle: ScrollHandle, window: &Window) {
    window.on_next_frame(move |window, _cx| {
        let step_result = SMOOTH_SCROLL_REGISTRY.with(|cell| {
            let mut map = cell.borrow_mut();
            let entry = map.get_mut(&key)?;
            if !entry.active {
                return None;
            }
            let max_y = f32::from(handle.max_offset().y).max(0.0);
            let cur_offset = handle.offset();
            let cur_y = f32::from(cur_offset.y);
            entry.target_y = entry.target_y.clamp(-max_y, 0.0);
            let dt = entry.last_tick.elapsed().as_secs_f32();
            entry.last_tick = Instant::now();
            let (next_y, keep_going) = step_smooth_scroll(cur_y, entry.target_y, dt);
            handle.set_offset(point(cur_offset.x, px(next_y)));
            entry.active = keep_going;
            Some(keep_going)
        });

        if let Some(keep_going) = step_result {
            window.refresh();
            if keep_going {
                schedule_smooth_scroll_frame(key, handle, window);
            }
        }
    });
}

/// Applies VSync-locked smooth scrolling for discrete mouse wheel ticks while keeping
/// precision trackpad gestures 1:1 responsive, and stops scroll propagation to surfaces behind.
pub fn handle_smooth_scroll_event(
    key: &str,
    handle: &ScrollHandle,
    ev: &ScrollEvent,
    window: &mut Window,
    cx: &mut App,
) -> f32 {
    cx.stop_propagation();
    let dy: f32 = ev.delta.pixel_delta(window.line_height()).y.into();
    if ev.delta.precise() || !dy.is_finite() || dy.abs() < 0.01 {
        cancel_smooth_scroll(key);
        return dy;
    }

    let max_y = f32::from(handle.max_offset().y).max(0.0);
    let cur_offset = handle.offset();
    if max_y <= 0.5 {
        handle.set_offset(point(cur_offset.x, px(0.0)));
        cancel_smooth_scroll(key);
        return 0.0;
    }

    let raw_after_y = f32::from(cur_offset.y);
    let prev_y = (raw_after_y - dy).clamp(-max_y, 0.0);
    handle.set_offset(point(cur_offset.x, px(prev_y)));

    let should_schedule = SMOOTH_SCROLL_REGISTRY.with(|cell| {
        let mut map = cell.borrow_mut();
        let entry = map
            .entry(key.to_owned())
            .or_insert_with(|| SmoothScrollEntry {
                handle: handle.clone(),
                target_y: prev_y,
                active: false,
                last_tick: Instant::now(),
            });
        entry.handle = handle.clone();
        let base = if entry.active { entry.target_y } else { prev_y };
        let next_target = (base + dy * SMOOTH_SCROLL_WHEEL_BOOST).clamp(-max_y, 0.0);
        entry.target_y = next_target;
        entry.last_tick = Instant::now();
        if (next_target - prev_y).abs() < SMOOTH_SCROLL_SNAP_PX {
            entry.active = false;
            return false;
        }
        let was_active = entry.active;
        entry.active = true;
        !was_active
    });

    if should_schedule {
        schedule_smooth_scroll_frame(key.to_owned(), handle.clone(), window);
    }
    dy
}

pub fn attach_smooth_scroll_y<E: StatefulInteractiveElement + Styled>(
    el: E,
    key: impl Into<String>,
    handle: &ScrollHandle,
) -> E {
    let key = key.into();
    let handle_clone = handle.clone();
    el.track_scroll(handle)
        .overflow_y_scroll()
        .occlude()
        .on_scroll(move |ev, win, cx| {
            handle_smooth_scroll_event(&key, &handle_clone, ev, win, cx);
        })
}

pub fn smooth_scroll_y(id: impl Into<SharedString>) -> gpui::Stateful<gpui::Div> {
    let id_shared: SharedString = id.into();
    let key = id_shared.to_string();
    let handle = smooth_scroll_handle(&key);
    attach_smooth_scroll_y(div().id(id_shared), key, &handle)
}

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

pub fn backdrop_in<E: Styled + InteractiveElement + IntoElement + 'static>(
    id: impl Into<ElementId>,
    element: E,
) -> impl IntoElement {
    element
        .occlude()
        .on_scroll(|_ev, _win, cx| cx.stop_propagation())
        .with_animation(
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

fn sample_rounded_top_beam(w: f32, r: f32, t: f32, beam_frac: f32) -> Vec<(f32, f32)> {
    if !w.is_finite() || !r.is_finite() || w <= 4.0 || r <= 0.5 {
        return Vec::new();
    }
    let inset = 0.75_f32;
    let rad = (r - inset).max(1.0).min((w * 0.5) - inset);
    let left_cx = r;
    let right_cx = (w - r).max(r);
    let cy = r;
    let straight_len = (right_cx - left_cx).max(0.0);

    // Follow the upper-left corner curve (~194°..270°), top straight edge, and upper-right curve (270°..346°).
    let arc_sweep = 0.42 * PI;
    let arc_len = rad * arc_sweep;
    let total_len = arc_len * 2.0 + straight_len;
    if total_len <= 1.0 {
        return Vec::new();
    }

    let beam_len = total_len * beam_frac.clamp(0.1, 0.8);
    let start_s = (-beam_len + t.clamp(0.0, 1.0) * (total_len + beam_len)).max(0.0);
    let end_s = (start_s + beam_len).min(total_len);
    if end_s - start_s < 1.5 {
        return Vec::new();
    }

    let point_at = |s: f32| -> (f32, f32) {
        if s <= arc_len {
            let frac = if arc_len > 0.0 { s / arc_len } else { 1.0 };
            let angle = (1.5 * PI - arc_sweep) + frac * arc_sweep;
            (left_cx + rad * angle.cos(), cy + rad * angle.sin())
        } else if s <= arc_len + straight_len {
            let x = left_cx + (s - arc_len);
            (x, cy - rad)
        } else {
            let rem = (s - arc_len - straight_len).min(arc_len);
            let frac = if arc_len > 0.0 { rem / arc_len } else { 0.0 };
            let angle = 1.5 * PI + frac * arc_sweep;
            (right_cx + rad * angle.cos(), cy + rad * angle.sin())
        }
    };

    const SEGMENTS: usize = 28;
    let mut pts = Vec::with_capacity(SEGMENTS + 1);
    for i in 0..=SEGMENTS {
        let s = start_s + (end_s - start_s) * (i as f32 / SEGMENTS as f32);
        pts.push(point_at(s));
    }
    pts
}

// Soft glowing top accent bar hugging the rounded composer border while an agent run is active.
pub fn run_beam(id: impl Into<ElementId>, accent: Hsla) -> impl IntoElement {
    div()
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .h(em(COMPOSER_BEAM_RADIUS_PX + 2.0))
        .with_animation(
            id,
            Animation::new(Duration::from_millis(2100))
                .repeat_synced()
                .with_easing(ease_in_out)
                .with_max_fps(30.0),
            move |el, t| {
                el.child(
                    canvas(
                        |_, _, _| {},
                        move |bounds, _, window, _cx| {
                            let w = f32::from(bounds.size.width);
                            let h = f32::from(bounds.size.height);
                            let scale = f32::from(window.rem_size()) / BASE_REM_PX;
                            let r = (COMPOSER_BEAM_RADIUS_PX * scale)
                                .min(w * 0.45)
                                .min((h - 1.0).max(2.0));
                            let pts = sample_rounded_top_beam(w, r, t, 0.36);
                            if pts.len() < 2 {
                                return;
                            }
                            let ox = f32::from(bounds.origin.x);
                            let oy = f32::from(bounds.origin.y);
                            let paint_stroke = |width: f32, color: Hsla, window: &mut Window| {
                                let mut builder = PathBuilder::stroke(px(width)).with_style(
                                    PathStyle::Stroke(StrokeOptions {
                                        line_width: width,
                                        line_cap: LineCap::Round,
                                        line_join: LineJoin::Round,
                                        miter_limit: 4.0,
                                    }),
                                );
                                builder.move_to(point(px(ox + pts[0].0), px(oy + pts[0].1)));
                                for &(x, y) in pts.iter().skip(1) {
                                    builder.line_to(point(px(ox + x), px(oy + y)));
                                }
                                if let Ok(path) = builder.build() {
                                    window.paint_path(path, color);
                                }
                            };
                            paint_stroke(4.2, with_alpha(accent, 0.22), window);
                            paint_stroke(2.0, with_alpha(accent, 0.92), window);
                        },
                    )
                    .size_full(),
                )
            },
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

    #[test]
    fn smooth_scroll_converges_monotonically_and_snaps() {
        let mut cur = 0.0_f32;
        let target = -180.0_f32;
        let mut steps = 0usize;
        loop {
            let (next, active) = step_smooth_scroll(cur, target, 1.0 / 60.0);
            assert!(next <= cur && next >= target);
            cur = next;
            steps += 1;
            if !active {
                break;
            }
            assert!(steps < 60, "smooth scroll did not settle within 1 second");
        }
        assert_eq!(cur, target);
    }

    #[test]
    fn rounded_top_beam_stays_inside_rounded_corner_bounds() {
        let w = 640.0_f32;
        let r = 20.0_f32;
        for step in 1..10 {
            let t = step as f32 / 10.0;
            let pts = sample_rounded_top_beam(w, r, t, 0.36);
            assert!(pts.len() >= 2);
            for (x, y) in pts {
                assert!(x >= 0.0 && x <= w, "x out of bounds: {x}");
                assert!(y >= 0.0 && y <= r + 1.0, "y out of bounds: {y}");
                // Points near the left/right corners must curve downward below y = 0.75.
                if x < r - 4.0 || x > w - r + 4.0 {
                    assert!(y > 0.75, "corner point did not curve: ({x}, {y})");
                }
            }
        }
    }
}
