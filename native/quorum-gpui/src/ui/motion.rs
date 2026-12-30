use crate::theme::{BASE_REM_PX, em, with_alpha};
use crate::ui::icons::icon_svg;
use gpui::{
    Animation, AnimationExt, AnyElement, App, ElementId, Hsla, InteractiveElement, IntoElement,
    LineCap, LineJoin, PathBuilder, PathStyle, Rems, ScrollEvent, ScrollHandle, SharedString,
    SpringAnimation, SpringConfig, SpringPlayback, StatefulInteractiveElement, StrokeOptions,
    Styled, Transformation, Window, canvas, div, ease_in_out, ease_out_quint, percentage, point,
    prelude::*, pulsating_between, px,
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::f32::consts::PI;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const SMOOTH_SCROLL_RATE: f32 = 15.5;
const SMOOTH_SCROLL_SNAP_PX: f32 = 0.25;
const SMOOTH_SCROLL_WHEEL_BOOST: f32 = 1.25;
const SMOOTH_SCROLL_FIRST_STEP_DT: f32 = 1.0 / 60.0;
const SMOOTH_SCROLL_LINE_PX: f32 = 20.0;
const SMOOTH_SCROLL_EDGE_EPS: f32 = 0.5;
const SMOOTH_SCROLL_EXTERNAL_JUMP_EPS: f32 = 2.0;
const MAX_SMOOTH_SCROLL_HANDLES: usize = 512;
const EVICT_SMOOTH_SCROLL_BATCH: usize = 128;

static REDUCE_MOTION: AtomicBool = AtomicBool::new(false);
static SMOOTH_SCROLL_ENABLED: AtomicBool = AtomicBool::new(true);

pub fn set_reduce_motion(enabled: bool) {
    REDUCE_MOTION.store(enabled, Ordering::Relaxed);
}

pub fn reduce_motion_enabled() -> bool {
    REDUCE_MOTION.load(Ordering::Relaxed)
}

pub fn set_smooth_scroll_enabled(enabled: bool) {
    SMOOTH_SCROLL_ENABLED.store(enabled, Ordering::Relaxed);
}

pub fn smooth_scroll_enabled() -> bool {
    SMOOTH_SCROLL_ENABLED.load(Ordering::Relaxed)
}

#[derive(Clone, Copy, Debug)]
pub struct ScrollOutcome {
    pub dy: f32,
    pub target_y: f32,
    pub max_y: f32,
}

struct SmoothScrollEntry {
    handle: ScrollHandle,
    target_y: f32,
    last_applied_y: f32,
    active: bool,
    frame_scheduled: bool,
    last_tick: Instant,
    last_used_seq: u64,
    pre_scroll_offset: Option<(f32, f32)>,
}

thread_local! {
    static SMOOTH_SCROLL_SEQ: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    static SMOOTH_SCROLL_REGISTRY: RefCell<HashMap<String, SmoothScrollEntry>> =
        RefCell::new(HashMap::new());
}

fn next_scroll_seq() -> u64 {
    SMOOTH_SCROLL_SEQ.with(|c| {
        let next = c.get().wrapping_add(1);
        c.set(next);
        next
    })
}

fn evict_oldest_scroll_handles(map: &mut HashMap<String, SmoothScrollEntry>) {
    if map.len() < MAX_SMOOTH_SCROLL_HANDLES {
        return;
    }
    let mut inactive: Vec<(String, u64)> = map
        .iter()
        .filter(|(_, v)| !v.active && !v.frame_scheduled)
        .map(|(k, v)| (k.clone(), v.last_used_seq))
        .collect();
    inactive.sort_by_key(|(_, seq)| *seq);
    for (key, _) in inactive.into_iter().take(EVICT_SMOOTH_SCROLL_BATCH) {
        map.remove(&key);
    }
}

pub fn step_smooth_scroll(current: f32, target: f32, dt_secs: f32) -> (f32, bool) {
    if !current.is_finite() || !target.is_finite() {
        return (0.0, false);
    }
    let diff = target - current;
    if diff.abs() < SMOOTH_SCROLL_SNAP_PX {
        return (target, false);
    }
    let dt = dt_secs.clamp(0.001, 0.033);
    let alpha = 1.0 - (-dt * SMOOTH_SCROLL_RATE).exp();
    let next = current + diff * alpha;
    if (target - next).abs() < SMOOTH_SCROLL_SNAP_PX {
        (target, false)
    } else {
        (next, true)
    }
}

pub fn next_smooth_scroll_target(
    cur_y: f32,
    prev_target_y: f32,
    was_active: bool,
    dy: f32,
    max_y: f32,
) -> f32 {
    let clamped_max = max_y.max(0.0);
    // Reset momentum base immediately when reversing direction so the wheel never fights itself.
    let opposing = was_active && (prev_target_y - cur_y) * dy < 0.0;
    let base = if was_active && !opposing {
        prev_target_y
    } else {
        cur_y
    };
    (base + dy * SMOOTH_SCROLL_WHEEL_BOOST).clamp(-clamped_max, 0.0)
}

pub fn can_axis_scroll_in_direction(
    cur_offset: f32,
    active_target: Option<f32>,
    delta: f32,
    max_offset: f32,
) -> bool {
    if !delta.is_finite()
        || delta.abs() < 0.01
        || !max_offset.is_finite()
        || max_offset <= SMOOTH_SCROLL_EDGE_EPS
    {
        return false;
    }
    if delta > 0.0 {
        let cur_has_room = cur_offset < -SMOOTH_SCROLL_EDGE_EPS;
        let target_has_room = active_target.is_some_and(|t| t < -SMOOTH_SCROLL_EDGE_EPS);
        return cur_has_room || target_has_room;
    }
    let limit = -(max_offset - SMOOTH_SCROLL_EDGE_EPS);
    let cur_has_room = cur_offset > limit;
    let target_has_room = active_target.is_some_and(|t| t > limit);
    cur_has_room || target_has_room
}

pub fn smooth_scroll_handle(key: &str) -> ScrollHandle {
    let seq = next_scroll_seq();
    SMOOTH_SCROLL_REGISTRY.with(|cell| {
        let mut map = cell.borrow_mut();
        if let Some(entry) = map.get_mut(key) {
            entry.last_used_seq = seq;
            return entry.handle.clone();
        }
        evict_oldest_scroll_handles(&mut map);
        let handle = ScrollHandle::new();
        map.insert(
            key.to_owned(),
            SmoothScrollEntry {
                handle: handle.clone(),
                target_y: 0.0,
                last_applied_y: 0.0,
                active: false,
                frame_scheduled: false,
                last_tick: Instant::now(),
                last_used_seq: seq,
                pre_scroll_offset: None,
            },
        );
        handle
    })
}

/// Captures the exact clamped scroll offset during `DispatchPhase::Capture` before GPUI's
/// built-in bubble-phase scroll listener mutates it unclamped or with mismatched line height.
pub fn record_pre_scroll_offset(key: &str, handle: &ScrollHandle) {
    let max_off = handle.max_offset();
    let max_x = f32::from(max_off.x).max(0.0);
    let max_y = f32::from(max_off.y).max(0.0);
    let cur = handle.offset();
    let clamped_x = f32::from(cur.x).clamp(-max_x, 0.0);
    let clamped_y = f32::from(cur.y).clamp(-max_y, 0.0);
    let seq = next_scroll_seq();

    SMOOTH_SCROLL_REGISTRY.with(|cell| {
        let mut map = cell.borrow_mut();
        let entry = map
            .entry(key.to_owned())
            .or_insert_with(|| SmoothScrollEntry {
                handle: handle.clone(),
                target_y: clamped_y,
                last_applied_y: clamped_y,
                active: false,
                frame_scheduled: false,
                last_tick: Instant::now(),
                last_used_seq: seq,
                pre_scroll_offset: None,
            });
        entry.handle = handle.clone();
        entry.last_used_seq = seq;
        entry.pre_scroll_offset = Some((clamped_x, clamped_y));
    });
}

fn take_pre_scroll_offset(key: &str, handle: &ScrollHandle) -> (f32, f32) {
    let recorded = SMOOTH_SCROLL_REGISTRY.with(|cell| {
        cell.borrow_mut()
            .get_mut(key)
            .and_then(|entry| entry.pre_scroll_offset.take())
    });
    if let Some(pos) = recorded {
        return pos;
    }
    let max_off = handle.max_offset();
    let max_x = f32::from(max_off.x).max(0.0);
    let max_y = f32::from(max_off.y).max(0.0);
    let cur = handle.offset();
    (
        f32::from(cur.x).clamp(-max_x, 0.0),
        f32::from(cur.y).clamp(-max_y, 0.0),
    )
}

pub fn cancel_smooth_scroll(key: &str) {
    SMOOTH_SCROLL_REGISTRY.with(|cell| {
        if let Some(entry) = cell.borrow_mut().get_mut(key) {
            entry.active = false;
        }
    });
}

pub fn cancel_all_smooth_scrolls() {
    SMOOTH_SCROLL_REGISTRY.with(|cell| {
        for entry in cell.borrow_mut().values_mut() {
            entry.active = false;
        }
    });
}

/// Smoothly glides a vertical scroll container to `target_y` (e.g. jump-to-bottom),
/// or snaps directly when smooth scrolling or motion is disabled.
pub fn smooth_scroll_to_y(key: &str, handle: &ScrollHandle, target_y: f32, window: &mut Window) {
    let max_y = f32::from(handle.max_offset().y).max(0.0);
    let cur = handle.offset();
    let cur_y = f32::from(cur.y).clamp(-max_y, 0.0);
    let clamped_target = target_y.clamp(-max_y, 0.0);

    if !smooth_scroll_enabled()
        || reduce_motion_enabled()
        || (clamped_target - cur_y).abs() < SMOOTH_SCROLL_SNAP_PX
    {
        cancel_smooth_scroll(key);
        handle.set_offset(point(cur.x, px(clamped_target)));
        window.refresh();
        return;
    }

    let seq = next_scroll_seq();
    let (first_y, should_schedule) = SMOOTH_SCROLL_REGISTRY.with(|cell| {
        let mut map = cell.borrow_mut();
        evict_oldest_scroll_handles(&mut map);
        let entry = map
            .entry(key.to_owned())
            .or_insert_with(|| SmoothScrollEntry {
                handle: handle.clone(),
                target_y: cur_y,
                last_applied_y: cur_y,
                active: false,
                frame_scheduled: false,
                last_tick: Instant::now(),
                last_used_seq: seq,
                pre_scroll_offset: None,
            });
        entry.handle = handle.clone();
        entry.last_used_seq = seq;
        let (first_y, keep_going) =
            step_smooth_scroll(cur_y, clamped_target, SMOOTH_SCROLL_FIRST_STEP_DT);
        entry.target_y = clamped_target;
        entry.last_applied_y = first_y;
        entry.last_tick = Instant::now();
        entry.active = keep_going;
        let should_schedule = keep_going && !entry.frame_scheduled;
        if should_schedule {
            entry.frame_scheduled = true;
        }
        (first_y, should_schedule)
    });

    handle.set_offset(point(cur.x, px(first_y)));
    window.refresh();
    if should_schedule {
        schedule_smooth_scroll_frame(key.to_owned(), handle.clone(), window);
    }
}

fn schedule_smooth_scroll_frame(key: String, handle: ScrollHandle, window: &Window) {
    window.on_next_frame(move |window, _cx| {
        let step_result = SMOOTH_SCROLL_REGISTRY.with(|cell| {
            let mut map = cell.borrow_mut();
            let entry = map.get_mut(&key)?;
            entry.frame_scheduled = false;
            if !entry.active {
                return None;
            }
            let max_y = f32::from(handle.max_offset().y).max(0.0);
            let cur_offset = handle.offset();
            let cur_y = f32::from(cur_offset.y).clamp(-max_y, 0.0);
            // Yield immediately if an external scroll (e.g. scroll_to_bottom or thumb drag) moved the handle.
            if (cur_y - entry.last_applied_y).abs() > SMOOTH_SCROLL_EXTERNAL_JUMP_EPS {
                entry.active = false;
                return None;
            }
            entry.target_y = entry.target_y.clamp(-max_y, 0.0);
            let dt = entry.last_tick.elapsed().as_secs_f32();
            entry.last_tick = Instant::now();
            let (next_y, keep_going) = step_smooth_scroll(cur_y, entry.target_y, dt);
            handle.set_offset(point(cur_offset.x, px(next_y)));
            entry.last_applied_y = next_y;
            entry.active = keep_going;
            if keep_going {
                entry.frame_scheduled = true;
            }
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

fn scroll_line_pixels(window: &Window) -> gpui::Pixels {
    let scale = (f32::from(window.rem_size()) / BASE_REM_PX).clamp(0.75, 3.0);
    px(SMOOTH_SCROLL_LINE_PX * scale)
}

/// Applies VSync-locked smooth scrolling for discrete mouse wheel ticks while keeping
/// precision trackpad gestures 1:1 responsive and strictly clamped.
/// When `chain_scroll` is true (nested boxes), unconsumable edge/non-overflow scroll events
/// restore the container's offset and bubble cleanly to the enclosing scroll section.
pub fn handle_smooth_scroll_event_ex(
    key: &str,
    handle: &ScrollHandle,
    ev: &ScrollEvent,
    chain_scroll: bool,
    window: &mut Window,
    cx: &mut App,
) -> ScrollOutcome {
    let delta = ev.delta.pixel_delta(scroll_line_pixels(window));
    let raw_dy = f32::from(delta.y);
    let dy = if raw_dy.is_finite() { raw_dy } else { 0.0 };
    let raw_dx = f32::from(delta.x);
    let dx = if raw_dx.is_finite() { raw_dx } else { 0.0 };

    let max_off = handle.max_offset();
    let max_y = f32::from(max_off.y).max(0.0);
    let max_x = f32::from(max_off.x).max(0.0);
    let (pre_x, pre_y) = take_pre_scroll_offset(key, handle);

    let active_target = SMOOTH_SCROLL_REGISTRY.with(|cell| {
        cell.borrow()
            .get(key)
            .filter(|e| e.active)
            .map(|e| e.target_y)
    });

    let can_y = can_axis_scroll_in_direction(pre_y, active_target, dy, max_y);
    let can_x = can_axis_scroll_in_direction(pre_x, None, dx, max_x);

    if chain_scroll && !can_y && !can_x {
        handle.set_offset(point(px(pre_x), px(pre_y)));
        cancel_smooth_scroll(key);
        return ScrollOutcome {
            dy,
            target_y: pre_y,
            max_y,
        };
    }

    cx.stop_propagation();

    let next_x = if max_x > SMOOTH_SCROLL_EDGE_EPS && dx.abs() >= 0.01 {
        (pre_x + dx).clamp(-max_x, 0.0)
    } else {
        pre_x.clamp(-max_x, 0.0)
    };

    if max_y <= SMOOTH_SCROLL_EDGE_EPS || dy.abs() < 0.01 {
        let clamped_y = pre_y.clamp(-max_y, 0.0);
        handle.set_offset(point(px(next_x), px(clamped_y)));
        cancel_smooth_scroll(key);
        if (next_x - pre_x).abs() > 0.01 {
            crate::ui::scrollbar::notify_scrolled(key, window, cx);
            window.refresh();
        }
        return ScrollOutcome {
            dy,
            target_y: clamped_y,
            max_y,
        };
    }

    if !smooth_scroll_enabled() || ev.delta.precise() {
        let next_y = (pre_y + dy).clamp(-max_y, 0.0);
        handle.set_offset(point(px(next_x), px(next_y)));
        cancel_smooth_scroll(key);
        if (next_y - pre_y).abs() > 0.01 || (next_x - pre_x).abs() > 0.01 {
            crate::ui::scrollbar::notify_scrolled(key, window, cx);
            window.refresh();
        }
        return ScrollOutcome {
            dy,
            target_y: next_y,
            max_y,
        };
    }

    let seq = next_scroll_seq();
    let (first_y, next_target, should_schedule) = SMOOTH_SCROLL_REGISTRY.with(|cell| {
        let mut map = cell.borrow_mut();
        evict_oldest_scroll_handles(&mut map);
        let entry = map
            .entry(key.to_owned())
            .or_insert_with(|| SmoothScrollEntry {
                handle: handle.clone(),
                target_y: pre_y,
                last_applied_y: pre_y,
                active: false,
                frame_scheduled: false,
                last_tick: Instant::now(),
                last_used_seq: seq,
                pre_scroll_offset: None,
            });
        entry.handle = handle.clone();
        entry.last_used_seq = seq;

        let next_target = next_smooth_scroll_target(pre_y, entry.target_y, entry.active, dy, max_y);
        let (first_y, keep_going) =
            step_smooth_scroll(pre_y, next_target, SMOOTH_SCROLL_FIRST_STEP_DT);
        entry.target_y = next_target;
        entry.last_applied_y = first_y;
        entry.last_tick = Instant::now();
        entry.active = keep_going;
        let should_schedule = keep_going && !entry.frame_scheduled;
        if should_schedule {
            entry.frame_scheduled = true;
        }
        (first_y, next_target, should_schedule)
    });

    handle.set_offset(point(px(next_x), px(first_y)));
    if (next_target - pre_y).abs() > 0.01 || (next_x - pre_x).abs() > 0.01 {
        crate::ui::scrollbar::notify_scrolled(key, window, cx);
    }
    window.refresh();
    if should_schedule {
        schedule_smooth_scroll_frame(key.to_owned(), handle.clone(), window);
    }

    ScrollOutcome {
        dy,
        target_y: next_target,
        max_y,
    }
}

pub fn handle_smooth_scroll_event(
    key: &str,
    handle: &ScrollHandle,
    ev: &ScrollEvent,
    window: &mut Window,
    cx: &mut App,
) -> ScrollOutcome {
    handle_smooth_scroll_event_ex(key, handle, ev, false, window, cx)
}

pub fn smooth_scroll_container(
    el: gpui::Stateful<gpui::Div>,
    key: impl Into<String>,
    handle: &ScrollHandle,
) -> crate::ui::scrollbar::SmoothScrollView {
    let key = key.into();
    let wrapped = el
        .track_scroll(handle)
        .overflow_y_scroll()
        .restrict_scroll_to_axis()
        .occlude();
    crate::ui::scrollbar::SmoothScrollView::new(wrapped, key, handle.clone())
}

pub fn attach_smooth_scroll_y(
    el: gpui::Stateful<gpui::Div>,
    key: impl Into<String>,
    handle: &ScrollHandle,
) -> crate::ui::scrollbar::SmoothScrollView {
    let key = key.into();
    let handle_clone = handle.clone();
    let key_for_scroll = key.clone();
    smooth_scroll_container(el, key, handle).on_scroll(move |ev, win, cx| {
        handle_smooth_scroll_event(&key_for_scroll, &handle_clone, ev, win, cx);
    })
}

/// Nested vertical scroll container (thinking/tool outputs, inner lists, multiline inputs)
/// that chains scrolling to its enclosing pane once it has no overflow or hits top/bottom.
pub fn attach_smooth_scroll_y_nested(
    el: gpui::Stateful<gpui::Div>,
    key: impl Into<String>,
    handle: &ScrollHandle,
) -> crate::ui::scrollbar::SmoothScrollView {
    let key = key.into();
    let handle_clone = handle.clone();
    let key_for_scroll = key.clone();
    let wrapped = el
        .track_scroll(handle)
        .overflow_y_scroll()
        .restrict_scroll_to_axis();
    crate::ui::scrollbar::SmoothScrollView::new(wrapped, key, handle.clone()).on_scroll(
        move |ev, win, cx| {
            handle_smooth_scroll_event_ex(&key_for_scroll, &handle_clone, ev, true, win, cx);
        },
    )
}

pub fn smooth_scroll_y(id: impl Into<SharedString>) -> crate::ui::scrollbar::SmoothScrollView {
    let id_shared: SharedString = id.into();
    let key = id_shared.to_string();
    let handle = smooth_scroll_handle(&key);
    attach_smooth_scroll_y(div().id(id_shared), key, &handle)
}

pub fn smooth_scroll_y_nested(
    id: impl Into<SharedString>,
) -> crate::ui::scrollbar::SmoothScrollView {
    let id_shared: SharedString = id.into();
    let key = id_shared.to_string();
    let handle = smooth_scroll_handle(&key);
    attach_smooth_scroll_y_nested(div().id(id_shared), key, &handle)
}

/// Horizontal-only scrollable surface (code blocks, wide tables) with auto-hide overlay
/// scrollbar that leaves vertical scroll bubbling cleanly to its parent container.
pub fn smooth_scroll_x(id: impl Into<SharedString>) -> crate::ui::scrollbar::SmoothScrollView {
    let id_shared: SharedString = id.into();
    let key = id_shared.to_string();
    let handle = smooth_scroll_handle(&key);
    let handle_for_scroll = handle.clone();
    let key_for_scroll = key.clone();
    let inner = div()
        .id(id_shared)
        .track_scroll(&handle)
        .overflow_x_scroll()
        .restrict_scroll_to_axis()
        .on_scroll(move |ev, win, cx| {
            let delta = ev.delta.pixel_delta(scroll_line_pixels(win));
            let raw_dx = f32::from(delta.x);
            let dx = if raw_dx.is_finite() { raw_dx } else { 0.0 };
            let max_x = f32::from(handle_for_scroll.max_offset().x).max(0.0);
            let (pre_x, _) = take_pre_scroll_offset(&key_for_scroll, &handle_for_scroll);
            if !can_axis_scroll_in_direction(pre_x, None, dx, max_x) {
                handle_for_scroll.set_offset(point(px(pre_x), px(0.0)));
                return;
            }
            let next_x = (pre_x + dx).clamp(-max_x, 0.0);
            handle_for_scroll.set_offset(point(px(next_x), px(0.0)));
            crate::ui::scrollbar::notify_scrolled(&key_for_scroll, win, cx);
            win.refresh();
            cx.stop_propagation();
        });
    crate::ui::scrollbar::SmoothScrollView::new(inner, key, handle)
}

// Calibrated to match Quorum's Lumen motion curves (--ease-out & --ease-spring).
pub const SPRING_SNAPPY: SpringConfig = SpringConfig::new(440.0, 34.0, 1.0);
pub const SPRING_SMOOTH: SpringConfig = SpringConfig::new(340.0, 36.0, 1.0);
pub const SPRING_BOUNCY: SpringConfig = SpringConfig::new(460.0, 27.0, 1.0);

pub fn spring_phase(config: SpringConfig, active: bool) -> SpringAnimation<bool> {
    let anim = SpringAnimation::new(config).to(active).with_epsilon(0.002);
    if reduce_motion_enabled() {
        return anim.playback(SpringPlayback::Completed);
    }
    anim
}

pub fn spring_scalar(config: SpringConfig, target: f32) -> SpringAnimation<f32> {
    let anim = SpringAnimation::new(config).to(target).with_epsilon(0.002);
    if reduce_motion_enabled() {
        return anim.playback(SpringPlayback::Completed);
    }
    anim
}

pub fn spring_scalar_snapped(
    config: SpringConfig,
    target: f32,
    snap: bool,
) -> SpringAnimation<f32> {
    let anim = spring_scalar(config, target);
    if snap || reduce_motion_enabled() {
        return anim.playback(SpringPlayback::Completed);
    }
    anim
}

pub fn pop_in<E: Styled + IntoElement + 'static>(
    id: impl Into<ElementId>,
    element: E,
) -> AnyElement {
    if reduce_motion_enabled() {
        return element.into_any_element();
    }
    element
        .with_animation(
            id,
            Animation::new(Duration::from_millis(190)).with_easing(ease_out_quint()),
            |el, t| {
                let clamped = t.clamp(0.0, 1.0);
                el.opacity(clamped).mt(em(7.0 * (1.0 - clamped)))
            },
        )
        .into_any_element()
}

// Opacity-only entrance for gpui::anchored() popovers, whose children must have no outer margin.
pub fn pop_anchored<E: Styled + IntoElement + 'static>(
    id: impl Into<ElementId>,
    element: E,
) -> AnyElement {
    if reduce_motion_enabled() {
        return element.into_any_element();
    }
    element
        .with_animation(
            id,
            Animation::new(Duration::from_millis(150)).with_easing(ease_out_quint()),
            |el, t| el.opacity(t.clamp(0.0, 1.0)),
        )
        .into_any_element()
}

/// Spring-rotated downward chevron (0° closed ↔ 180° open) for expandable headers and pickers.
pub fn chevron_spring(
    id: impl Into<ElementId>,
    open: bool,
    size: f32,
    color: Hsla,
) -> gpui::AnyElement {
    let icon = icon_svg("chevron-down", size, color);
    if reduce_motion_enabled() {
        if open {
            return icon
                .with_transformation(Transformation::rotate(percentage(0.5)))
                .into_any_element();
        }
        return icon.into_any_element();
    }
    icon.with_spring(id, spring_phase(SPRING_SNAPPY, open), |svg, phase| {
        let turns = 0.5 * phase.0.clamp(-0.08, 1.08);
        svg.with_transformation(Transformation::rotate(percentage(turns)))
    })
    .into_any_element()
}

/// Spring-rotated disclosure chevron (0° right ↔ 90° down) for tree groups, details, and cards.
pub fn disclosure_chevron(
    id: impl Into<ElementId>,
    open: bool,
    size: f32,
    color: Hsla,
) -> gpui::AnyElement {
    let icon = icon_svg("chevron-right", size, color);
    if reduce_motion_enabled() {
        if open {
            return icon
                .with_transformation(Transformation::rotate(percentage(0.25)))
                .into_any_element();
        }
        return icon.into_any_element();
    }
    icon.with_spring(id, spring_phase(SPRING_SNAPPY, open), |svg, phase| {
        let turns = 0.25 * phase.0.clamp(-0.08, 1.08);
        svg.with_transformation(Transformation::rotate(percentage(turns)))
    })
    .into_any_element()
}

/// Smooth unfolding transition for collapsible bodies (thinking, tools, details, sidebar groups).
pub fn disclosure_enter<E: Styled + IntoElement + 'static>(
    id: impl Into<ElementId>,
    element: E,
) -> AnyElement {
    if reduce_motion_enabled() {
        return element.into_any_element();
    }
    div()
        .w_full()
        .overflow_hidden()
        .child(element)
        .with_animation(
            id,
            Animation::new(Duration::from_millis(190)).with_easing(ease_out_quint()),
            |el, t| {
                let clamped = t.clamp(0.0, 1.0);
                el.opacity(clamped).mt(em(-5.0 * (1.0 - clamped)))
            },
        )
        .into_any_element()
}

/// Soft slide-and-fade entrance for banners, toolbars, tab strips, and attachment rows.
pub fn banner_enter<E: Styled + IntoElement + 'static>(
    id: impl Into<ElementId>,
    element: E,
) -> AnyElement {
    if reduce_motion_enabled() {
        return element.into_any_element();
    }
    element
        .with_animation(
            id,
            Animation::new(Duration::from_millis(200)).with_easing(ease_out_quint()),
            |el, t| {
                let clamped = t.clamp(0.0, 1.0);
                el.opacity(clamped).mt(em(6.0 * (1.0 - clamped)))
            },
        )
        .into_any_element()
}

/// Velvety cross-fade + gentle lift when switching active chats or empty welcome states.
pub fn chat_switch_enter<E: Styled + IntoElement + 'static>(
    id: impl Into<ElementId>,
    element: E,
) -> AnyElement {
    if reduce_motion_enabled() {
        return element.into_any_element();
    }
    element
        .with_animation(
            id,
            Animation::new(Duration::from_millis(175)).with_easing(ease_out_quint()),
            |el, t| {
                let clamped = t.clamp(0.0, 1.0);
                el.opacity(0.15 + 0.85 * clamped)
                    .pt(em(6.0 * (1.0 - clamped)))
            },
        )
        .into_any_element()
}

pub fn backdrop_in<E: Styled + InteractiveElement + IntoElement + 'static>(
    id: impl Into<ElementId>,
    element: E,
) -> AnyElement {
    let occluded = element
        .occlude()
        .on_scroll(|_ev, _win, cx| cx.stop_propagation());
    if reduce_motion_enabled() {
        return occluded.into_any_element();
    }
    occluded
        .with_animation(
            id,
            Animation::new(Duration::from_millis(175)).with_easing(ease_out_quint()),
            |el, t| el.opacity(t.clamp(0.0, 1.0)),
        )
        .into_any_element()
}

pub fn route_enter<E: Styled + IntoElement + 'static>(
    id: impl Into<ElementId>,
    direction: i8,
    element: E,
) -> AnyElement {
    if reduce_motion_enabled() {
        return element.into_any_element();
    }
    element
        .with_animation(
            id,
            Animation::new(Duration::from_millis(220)).with_easing(ease_out_quint()),
            move |el, t| {
                let clamped = t.clamp(0.0, 1.0);
                let rem = 1.0 - clamped;
                let el = el.opacity(clamped);
                if direction > 0 {
                    return el.pl(em(12.0 * rem));
                }
                if direction < 0 {
                    return el.pr(em(12.0 * rem));
                }
                el.pt(em(7.0 * rem))
            },
        )
        .into_any_element()
}

pub fn msg_send_in<E: Styled + IntoElement + 'static>(
    id: impl Into<ElementId>,
    element: E,
) -> AnyElement {
    if reduce_motion_enabled() {
        return element.into_any_element();
    }
    element
        .with_animation(
            id,
            Animation::new(Duration::from_millis(260)).with_easing(ease_out_quint()),
            |el, t| {
                let clamped = t.clamp(0.0, 1.0);
                el.opacity(clamped).mt(em(14.0 * (1.0 - clamped)))
            },
        )
        .into_any_element()
}

pub fn panel_slide_in<E: Styled + IntoElement + 'static>(
    id: impl Into<ElementId>,
    element: E,
) -> AnyElement {
    if reduce_motion_enabled() {
        return element.into_any_element();
    }
    element
        .with_animation(
            id,
            Animation::new(Duration::from_millis(200)).with_easing(ease_out_quint()),
            |el, t| {
                let clamped = t.clamp(0.0, 1.0);
                el.opacity(clamped).ml(em(14.0 * (1.0 - clamped)))
            },
        )
        .into_any_element()
}

pub fn tab_enter<E: Styled + IntoElement + 'static>(
    id: impl Into<ElementId>,
    element: E,
) -> AnyElement {
    if reduce_motion_enabled() {
        return element.into_any_element();
    }
    element
        .with_animation(
            id,
            Animation::new(Duration::from_millis(180)).with_easing(ease_out_quint()),
            |el, t| {
                let clamped = t.clamp(0.0, 1.0);
                el.opacity(clamped).pt(em(8.0 * (1.0 - clamped)))
            },
        )
        .into_any_element()
}

pub fn bar_grow<E: Styled + IntoElement + 'static>(
    id: impl Into<ElementId>,
    target_height: f32,
    element: E,
) -> AnyElement {
    if reduce_motion_enabled() {
        return element.h(em(target_height.max(2.0))).into_any_element();
    }
    element
        .with_animation(
            id,
            Animation::new(Duration::from_millis(360)).with_easing(ease_out_quint()),
            move |el, t| {
                let clamped = t.clamp(0.0, 1.0);
                el.h(em((target_height * clamped).max(2.0)))
                    .opacity(0.35 + 0.65 * clamped)
            },
        )
        .into_any_element()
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

const BEAM_STROKE_INSET_PX: f32 = 0.85;
const BEAM_ARC_SWEEP_RAD: f32 = 0.48 * PI;

fn beam_glide_ease(t: f32) -> f32 {
    let clamped = t.clamp(0.0, 1.0);
    0.35 * ease_in_out(clamped) + 0.65 * clamped
}

fn push_beam_point(pts: &mut Vec<(f32, f32)>, pt: (f32, f32)) {
    if let Some(&(px_prev, py_prev)) = pts.last()
        && (px_prev - pt.0).abs() < 0.01
        && (py_prev - pt.1).abs() < 0.01
    {
        return;
    }
    pts.push(pt);
}

fn sample_rounded_top_segment(w: f32, r: f32, start_s: f32, end_s: f32) -> Vec<(f32, f32)> {
    if !w.is_finite() || !r.is_finite() || w <= 4.0 || r <= 1.0 || end_s - start_s < 1.0 {
        return Vec::new();
    }
    let rad = (r - BEAM_STROKE_INSET_PX)
        .max(1.0)
        .min((w * 0.5) - BEAM_STROKE_INSET_PX);
    let left_cx = r;
    let right_cx = (w - r).max(r);
    let cy = r;
    let straight_len = (right_cx - left_cx).max(0.0);
    let arc_len = rad * BEAM_ARC_SWEEP_RAD;
    let total_len = arc_len * 2.0 + straight_len;
    if total_len <= 1.0 {
        return Vec::new();
    }

    let s0 = start_s.clamp(0.0, total_len);
    let s1 = end_s.clamp(0.0, total_len);
    if s1 - s0 < 1.0 {
        return Vec::new();
    }

    let mut pts = Vec::with_capacity(48);

    // 1. Upper-left rounded corner arc (~184°..270°).
    if s0 < arc_len && arc_len > 0.01 {
        let a0 = s0;
        let a1 = s1.min(arc_len);
        let steps = ((a1 - a0) / 1.5).ceil().clamp(4.0, 24.0) as usize;
        for i in 0..=steps {
            let s = a0 + (a1 - a0) * (i as f32 / steps as f32);
            let frac = s / arc_len;
            let angle = (1.5 * PI - BEAM_ARC_SWEEP_RAD) + frac * BEAM_ARC_SWEEP_RAD;
            push_beam_point(
                &mut pts,
                (left_cx + rad * angle.cos(), cy + rad * angle.sin()),
            );
        }
    }

    // 2. Top straight border segment.
    let straight_end = arc_len + straight_len;
    if s1 > arc_len && s0 < straight_end && straight_len > 0.01 {
        let t0 = s0.max(arc_len);
        let t1 = s1.min(straight_end);
        let y_top = cy - rad;
        push_beam_point(&mut pts, (left_cx + (t0 - arc_len), y_top));
        push_beam_point(&mut pts, (left_cx + (t1 - arc_len), y_top));
    }

    // 3. Upper-right rounded corner arc (270°..356°).
    if s1 > straight_end && arc_len > 0.01 {
        let b0 = s0.max(straight_end);
        let b1 = s1;
        let steps = ((b1 - b0) / 1.5).ceil().clamp(4.0, 24.0) as usize;
        for i in 0..=steps {
            let s = b0 + (b1 - b0) * (i as f32 / steps as f32);
            let frac = (s - straight_end) / arc_len;
            let angle = 1.5 * PI + frac * BEAM_ARC_SWEEP_RAD;
            push_beam_point(
                &mut pts,
                (right_cx + rad * angle.cos(), cy + rad * angle.sin()),
            );
        }
    }

    pts
}

fn rounded_top_path_len(w: f32, r: f32) -> f32 {
    if !w.is_finite() || !r.is_finite() || w <= 4.0 || r <= 1.0 {
        return 0.0;
    }
    let rad = (r - BEAM_STROKE_INSET_PX)
        .max(1.0)
        .min((w * 0.5) - BEAM_STROKE_INSET_PX);
    let straight_len = ((w - r).max(r) - r).max(0.0);
    rad * BEAM_ARC_SWEEP_RAD * 2.0 + straight_len
}

fn sample_rounded_top_beam(w: f32, r: f32, t: f32, beam_frac: f32) -> (Vec<(f32, f32)>, f32) {
    let total_len = rounded_top_path_len(w, r);
    if total_len <= 1.0 {
        return (Vec::new(), 0.0);
    }

    let beam_len = total_len * beam_frac.clamp(0.1, 0.8);
    let raw_start = -beam_len + t.clamp(0.0, 1.0) * (total_len + beam_len);
    let raw_end = raw_start + beam_len;
    let start_s = raw_start.max(0.0);
    let end_s = raw_end.min(total_len);
    let visible_len = end_s - start_s;
    if visible_len < 1.5 {
        return (Vec::new(), 0.0);
    }

    let fade_len = (beam_len * 0.35).max(16.0);
    let edge_alpha = (visible_len / fade_len).clamp(0.0, 1.0);
    let pts = sample_rounded_top_segment(w, r, start_s, end_s);
    (pts, edge_alpha)
}

fn paint_beam_strokes(
    ox: f32,
    oy: f32,
    pts: &[(f32, f32)],
    accent: Hsla,
    alpha_scale: f32,
    window: &mut Window,
) {
    if pts.len() < 2 || alpha_scale <= 0.005 {
        return;
    }
    let paint_stroke = |width: f32, color: Hsla, window: &mut Window| {
        let mut builder =
            PathBuilder::stroke(px(width)).with_style(PathStyle::Stroke(StrokeOptions {
                line_width: width,
                line_cap: LineCap::Round,
                line_join: LineJoin::Round,
                miter_limit: 4.0,
            }));
        builder.move_to(point(px(ox + pts[0].0), px(oy + pts[0].1)));
        for &(x, y) in pts.iter().skip(1) {
            builder.line_to(point(px(ox + x), px(oy + y)));
        }
        if let Ok(path) = builder.build() {
            window.paint_path(path, color);
        }
    };
    paint_stroke(3.8, with_alpha(accent, 0.24 * alpha_scale), window);
    paint_stroke(1.8, with_alpha(accent, 0.94 * alpha_scale), window);
}

// Soft glowing top accent bar hugging the rounded composer border while an agent run is active.
pub fn run_beam(id: impl Into<ElementId>, accent: Hsla, corner_radius_px: f32) -> AnyElement {
    let radius_1x = corner_radius_px.clamp(4.0, 28.0);
    // Offset by -1px on top/left/right to cancel `composer_shell`'s `border_1()` padding-box inset
    // so the painted curve aligns 1:1 with the outer rounded border.
    let container = div()
        .absolute()
        .top(px(-1.0))
        .left(px(-1.0))
        .right(px(-1.0))
        .h(em(radius_1x + 4.0));

    if reduce_motion_enabled() {
        return container
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, _cx| {
                        let w = f32::from(bounds.size.width);
                        let h = f32::from(bounds.size.height);
                        let scale = f32::from(window.rem_size()) / BASE_REM_PX;
                        let r = (radius_1x * scale).min(w * 0.5).min((h - 2.0).max(2.0));
                        let total_len = rounded_top_path_len(w, r);
                        let pts = sample_rounded_top_segment(w, r, 0.0, total_len);
                        paint_beam_strokes(
                            f32::from(bounds.origin.x),
                            f32::from(bounds.origin.y),
                            &pts,
                            accent,
                            0.65,
                            window,
                        );
                    },
                )
                .size_full(),
            )
            .into_any_element();
    }

    container
        .child(
            div().size_full().with_animation(
                id,
                Animation::new(Duration::from_millis(1800))
                    .repeat_synced()
                    .with_easing(beam_glide_ease)
                    .with_max_fps(30.0),
                move |el, t| {
                    el.child(
                        canvas(
                            |_, _, _| {},
                            move |bounds, _, window, _cx| {
                                let w = f32::from(bounds.size.width);
                                let h = f32::from(bounds.size.height);
                                let scale = f32::from(window.rem_size()) / BASE_REM_PX;
                                let r = (radius_1x * scale).min(w * 0.5).min((h - 2.0).max(2.0));
                                let (pts, edge_alpha) = sample_rounded_top_beam(w, r, t, 0.34);
                                paint_beam_strokes(
                                    f32::from(bounds.origin.x),
                                    f32::from(bounds.origin.y),
                                    &pts,
                                    accent,
                                    edge_alpha,
                                    window,
                                );
                            },
                        )
                        .size_full(),
                    )
                },
            ),
        )
        .into_any_element()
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
    fn smooth_scroll_target_accumulates_same_direction_and_reverses_immediately() {
        // Same direction accumulates cleanly up to the clamped bottom.
        let down1 = next_smooth_scroll_target(-100.0, -200.0, true, -60.0, 500.0);
        assert!((down1 - (-275.0)).abs() < 0.01);

        // Reversing direction while gliding downward must reset momentum to cur_y instead of fighting.
        let rev_up = next_smooth_scroll_target(-150.0, -450.0, true, 60.0, 500.0);
        assert!(
            rev_up > -150.0,
            "expected upward target above cur_y, got {rev_up}"
        );
        assert!((rev_up - (-75.0)).abs() < 0.01);

        // Clamping prevents phantom overscroll past top or bottom.
        assert_eq!(
            next_smooth_scroll_target(-10.0, -10.0, false, 80.0, 500.0),
            0.0
        );
        assert_eq!(
            next_smooth_scroll_target(-480.0, -480.0, false, -80.0, 500.0),
            -500.0
        );
    }

    #[test]
    fn nested_scroll_chaining_yields_at_boundaries_and_without_overflow() {
        // Non-scrollable box never traps scroll events.
        assert!(!can_axis_scroll_in_direction(0.0, None, -60.0, 0.0));
        assert!(!can_axis_scroll_in_direction(0.0, None, 60.0, 0.2));

        // At top edge: scrolling up chains to parent, scrolling down consumes locally.
        assert!(!can_axis_scroll_in_direction(0.0, None, 60.0, 300.0));
        assert!(can_axis_scroll_in_direction(0.0, None, -60.0, 300.0));

        // At bottom edge: scrolling down chains to parent, scrolling up consumes locally.
        assert!(!can_axis_scroll_in_direction(-300.0, None, -60.0, 300.0));
        assert!(can_axis_scroll_in_direction(-300.0, None, 60.0, 300.0));

        // In the middle: both directions consume locally.
        assert!(can_axis_scroll_in_direction(-120.0, None, 60.0, 300.0));
        assert!(can_axis_scroll_in_direction(-120.0, None, -60.0, 300.0));
    }

    #[test]
    fn lru_scroll_handle_eviction_preserves_recent_and_active_handles() {
        let mut map = HashMap::new();
        for idx in 0..MAX_SMOOTH_SCROLL_HANDLES {
            map.insert(
                format!("old-{idx}"),
                SmoothScrollEntry {
                    handle: ScrollHandle::new(),
                    target_y: 0.0,
                    last_applied_y: 0.0,
                    active: idx == 0,
                    frame_scheduled: false,
                    last_tick: Instant::now(),
                    last_used_seq: idx as u64,
                    pre_scroll_offset: None,
                },
            );
        }
        evict_oldest_scroll_handles(&mut map);
        assert!(
            map.contains_key("old-0"),
            "active handle must survive eviction"
        );
        assert!(
            map.contains_key(&format!("old-{}", MAX_SMOOTH_SCROLL_HANDLES - 1)),
            "most recently used handle must survive eviction"
        );
        assert!(
            !map.contains_key("old-1"),
            "oldest inactive handle should be evicted"
        );
        assert_eq!(
            map.len(),
            MAX_SMOOTH_SCROLL_HANDLES - EVICT_SMOOTH_SCROLL_BATCH
        );
    }

    #[test]
    fn rounded_top_beam_sweeps_continuously_and_hugs_corner_arcs() {
        let w = 640.0_f32;
        for r in [9.0_f32, 20.0, 24.0] {
            let (empty_start, alpha_start) = sample_rounded_top_beam(w, r, 0.0, 0.34);
            assert!(empty_start.is_empty());
            assert_eq!(alpha_start, 0.0);

            let (empty_end, alpha_end) = sample_rounded_top_beam(w, r, 1.0, 0.34);
            assert!(empty_end.is_empty());
            assert_eq!(alpha_end, 0.0);

            // Early entry must advance monotonically rather than freezing at full beam length.
            let mut prev_max_x = -1.0_f32;
            for step in [2, 5, 10, 15, 22, 35, 50, 70, 88, 95] {
                let t = step as f32 / 100.0;
                let (pts, alpha) = sample_rounded_top_beam(w, r, t, 0.34);
                assert!(pts.len() >= 2, "expected points at t={t}, r={r}");
                assert!(alpha > 0.0 && alpha <= 1.0);
                let max_x = pts.iter().map(|(x, _)| *x).fold(0.0_f32, f32::max);
                assert!(
                    max_x >= prev_max_x - 0.01,
                    "beam head did not advance at t={t}: {max_x} < {prev_max_x}"
                );
                prev_max_x = max_x;

                let rad = r - BEAM_STROKE_INSET_PX;
                for &(x, y) in &pts {
                    assert!(x >= 0.0 && x <= w, "x out of bounds: {x}");
                    assert!(y >= 0.0 && y <= r + 0.5, "y out of bounds: {y}");
                    if x < r - 0.1 {
                        let dist = ((x - r).powi(2) + (y - r).powi(2)).sqrt();
                        assert!(
                            (dist - rad).abs() < 0.05,
                            "left arc radius drift: got {dist}, expected {rad}"
                        );
                    } else if x > w - r + 0.1 {
                        let dist = ((x - (w - r)).powi(2) + (y - r).powi(2)).sqrt();
                        assert!(
                            (dist - rad).abs() < 0.05,
                            "right arc radius drift: got {dist}, expected {rad}"
                        );
                    } else {
                        assert!(
                            (y - BEAM_STROKE_INSET_PX).abs() < 0.05,
                            "top straight y drift: got {y}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn motion_and_smooth_scroll_flags_roundtrip() {
        let prev_motion = reduce_motion_enabled();
        let prev_scroll = smooth_scroll_enabled();

        set_reduce_motion(true);
        assert!(reduce_motion_enabled());
        set_reduce_motion(false);
        assert!(!reduce_motion_enabled());

        set_smooth_scroll_enabled(false);
        assert!(!smooth_scroll_enabled());
        set_smooth_scroll_enabled(true);
        assert!(smooth_scroll_enabled());

        set_reduce_motion(prev_motion);
        set_smooth_scroll_enabled(prev_scroll);
    }
}
