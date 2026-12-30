use crate::theme::{BASE_REM_PX, Theme, ThemeMode, with_alpha};
use crate::ui::motion::{cancel_smooth_scroll, record_pre_scroll_offset, reduce_motion_enabled};
use gpui::{
    App, Bounds, Corners, CursorStyle, DispatchPhase, Div, Element, ElementId, GlobalElementId,
    Hitbox, HitboxBehavior, Hsla, InspectorElementId, InteractiveElement, Interactivity, LayoutId,
    MouseButton, MouseDownEvent, MouseExitEvent, MouseMoveEvent, MouseUpEvent, ParentElement,
    Pixels, ScrollEvent, ScrollHandle, Stateful, StatefulInteractiveElement, StyleRefinement,
    Styled, Window, fill, point, px, size,
};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

const SCROLLBAR_EDGE_INSET_PX: f32 = 3.0;
const SCROLLBAR_TRACK_END_INSET_PX: f32 = 4.0;
const SCROLLBAR_CORNER_GAP_PX: f32 = 14.0;
const SCROLLBAR_HIT_THICKNESS_PX: f32 = 11.0;
const SCROLLBAR_THUMB_SLIM_PX: f32 = 4.5;
const SCROLLBAR_THUMB_WIDE_PX: f32 = 7.0;
const SCROLLBAR_TRACK_THICKNESS_PX: f32 = 8.5;
const SCROLLBAR_MIN_THUMB_PX: f32 = 28.0;
const SCROLLBAR_MIN_OVERFLOW_PX: f32 = 0.5;
const SCROLLBAR_MIN_VIEWPORT_PX: f32 = 24.0;
const SCROLLBAR_HOLD_SECS: f32 = 0.85;
const SCROLLBAR_FADE_IN_RATE: f32 = 16.0;
const SCROLLBAR_FADE_OUT_RATE: f32 = 9.0;
const SCROLLBAR_EMPHASIS_RATE: f32 = 18.0;
const SCROLLBAR_SNAP_EPS: f32 = 0.005;
const MAX_SCROLLBAR_STATES: usize = 160;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrollbarAxis {
    Vertical,
    Horizontal,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThumbMetrics {
    pub track_start: f32,
    pub track_len: f32,
    pub thumb_start: f32,
    pub thumb_len: f32,
    pub travel: f32,
    pub max_offset: f32,
}

#[derive(Clone, Copy, Debug)]
struct ScrollbarPalette {
    thumb_idle: Hsla,
    thumb_scroll: Hsla,
    thumb_hover: Hsla,
    thumb_drag: Hsla,
    track_hover: Hsla,
}

impl Default for ScrollbarPalette {
    fn default() -> Self {
        let base = Hsla {
            h: 0.61,
            s: 0.12,
            l: 0.68,
            a: 1.0,
        };
        let accent = Hsla {
            h: 0.64,
            s: 0.82,
            l: 0.72,
            a: 1.0,
        };
        Self {
            thumb_idle: with_alpha(base, 0.42),
            thumb_scroll: with_alpha(base, 0.62),
            thumb_hover: with_alpha(base, 0.76),
            thumb_drag: with_alpha(accent, 0.85),
            track_hover: with_alpha(base, 0.10),
        }
    }
}

struct ScrollbarState {
    section_hovered: bool,
    bar_hovered_v: bool,
    bar_hovered_h: bool,
    dragging_axis: Option<ScrollbarAxis>,
    drag_grab_offset: f32,
    last_scroll_at: Option<Instant>,
    visibility: f32,
    scroll_boost: f32,
    emphasis_v: f32,
    emphasis_h: f32,
    last_anim_tick: Instant,
    anim_scheduled: bool,
    hold_gen: u64,
    last_seen_at: Instant,
}

impl ScrollbarState {
    fn new(now: Instant) -> Self {
        Self {
            section_hovered: false,
            bar_hovered_v: false,
            bar_hovered_h: false,
            dragging_axis: None,
            drag_grab_offset: 0.0,
            last_scroll_at: None,
            visibility: 0.0,
            scroll_boost: 0.0,
            emphasis_v: 0.0,
            emphasis_h: 0.0,
            last_anim_tick: now,
            anim_scheduled: false,
            hold_gen: 0,
            last_seen_at: now,
        }
    }
}

thread_local! {
    static SCROLLBAR_PALETTE: Cell<ScrollbarPalette> = Cell::new(ScrollbarPalette::default());
    static SCROLLBAR_REGISTRY: RefCell<HashMap<String, ScrollbarState>> =
        RefCell::new(HashMap::new());
}

pub fn sync_theme(theme: &Theme) {
    let dark = theme.mode == ThemeMode::Dark;
    let palette = ScrollbarPalette {
        thumb_idle: with_alpha(theme.muted, if dark { 0.44 } else { 0.40 }),
        thumb_scroll: with_alpha(theme.muted, if dark { 0.68 } else { 0.60 }),
        thumb_hover: with_alpha(theme.text, if dark { 0.56 } else { 0.50 }),
        thumb_drag: with_alpha(theme.accent, 0.86),
        track_hover: with_alpha(theme.text, if dark { 0.07 } else { 0.06 }),
    };
    SCROLLBAR_PALETTE.with(|cell| cell.set(palette));
}

pub fn compute_thumb_metrics(
    origin: f32,
    viewport_len: f32,
    max_offset: f32,
    scroll_offset: f32,
    inset_start: f32,
    inset_end: f32,
) -> Option<ThumbMetrics> {
    if !origin.is_finite()
        || !viewport_len.is_finite()
        || !max_offset.is_finite()
        || !scroll_offset.is_finite()
        || max_offset <= SCROLLBAR_MIN_OVERFLOW_PX
        || viewport_len <= SCROLLBAR_MIN_VIEWPORT_PX
    {
        return None;
    }

    let track_len = (viewport_len - inset_start - inset_end).max(0.0);
    if track_len <= 12.0 {
        return None;
    }

    let content_len = viewport_len + max_offset;
    let visible_ratio = (viewport_len / content_len).clamp(0.0, 1.0);
    let min_thumb = SCROLLBAR_MIN_THUMB_PX.min(track_len * 0.5).max(12.0);
    let thumb_len = (track_len * visible_ratio).clamp(min_thumb, track_len);
    let travel = (track_len - thumb_len).max(0.0);
    let progress = (-scroll_offset / max_offset).clamp(0.0, 1.0);
    let track_start = origin + inset_start;

    Some(ThumbMetrics {
        track_start,
        track_len,
        thumb_start: track_start + progress * travel,
        thumb_len,
        travel,
        max_offset,
    })
}

pub fn scroll_offset_for_thumb_start(thumb_start: f32, metrics: ThumbMetrics) -> f32 {
    if !thumb_start.is_finite() || metrics.travel <= 0.01 || metrics.max_offset <= 0.0 {
        return 0.0;
    }
    let progress = ((thumb_start - metrics.track_start) / metrics.travel).clamp(0.0, 1.0);
    -(progress * metrics.max_offset)
}

pub fn step_scalar_exp(
    current: f32,
    target: f32,
    rate: f32,
    dt_secs: f32,
    instant: bool,
) -> (f32, bool) {
    if !current.is_finite() || !target.is_finite() {
        return (0.0, false);
    }
    if instant || (target - current).abs() <= SCROLLBAR_SNAP_EPS {
        return (target, false);
    }
    let dt = dt_secs.clamp(0.001, 0.033);
    let alpha = 1.0 - (-dt * rate).exp();
    let next = current + (target - current) * alpha;
    if (target - next).abs() <= SCROLLBAR_SNAP_EPS {
        return (target, false);
    }
    (next, true)
}

fn trim_stale_states(map: &mut HashMap<String, ScrollbarState>, now: Instant) {
    if map.len() < MAX_SCROLLBAR_STATES {
        return;
    }
    map.retain(|_, st| {
        st.dragging_axis.is_some()
            || st.section_hovered
            || st.visibility > SCROLLBAR_SNAP_EPS
            || now.duration_since(st.last_seen_at) < Duration::from_secs(30)
    });
    if map.len() >= MAX_SCROLLBAR_STATES {
        map.retain(|_, st| st.dragging_axis.is_some() || st.section_hovered);
    }
}

fn schedule_hold_wakeup(key: String, hold_gen: u64, delay: Duration, window: &Window, cx: &App) {
    window
        .spawn(cx, async move |cx| {
            cx.background_executor().timer(delay).await;
            let still_valid = SCROLLBAR_REGISTRY.with(|cell| {
                cell.borrow()
                    .get(&key)
                    .is_some_and(|st| st.hold_gen == hold_gen)
            });
            if !still_valid {
                return;
            }
            let _ = cx.update(|window, _cx| {
                window.refresh();
            });
        })
        .detach();
}

fn schedule_anim_frame(key: String, window: &Window) {
    let should_schedule = SCROLLBAR_REGISTRY.with(|cell| {
        let mut map = cell.borrow_mut();
        let Some(entry) = map.get_mut(&key) else {
            return false;
        };
        if entry.anim_scheduled {
            return false;
        }
        entry.anim_scheduled = true;
        true
    });
    if !should_schedule {
        return;
    }
    window.on_next_frame(move |window, _cx| {
        SCROLLBAR_REGISTRY.with(|cell| {
            if let Some(entry) = cell.borrow_mut().get_mut(&key) {
                entry.anim_scheduled = false;
            }
        });
        window.refresh();
    });
}

/// Marks a scrollable section as freshly scrolled so its overlay scrollbar appears
/// immediately and fades out once the post-scroll hold elapses (unless hovered/dragged).
pub fn notify_scrolled(key: &str, window: &mut Window, cx: &App) {
    let now = Instant::now();
    let (hold_gen, need_refresh) = SCROLLBAR_REGISTRY.with(|cell| {
        let mut map = cell.borrow_mut();
        trim_stale_states(&mut map, now);
        let entry = map
            .entry(key.to_owned())
            .or_insert_with(|| ScrollbarState::new(now));
        entry.last_scroll_at = Some(now);
        entry.last_seen_at = now;
        entry.last_anim_tick = now;
        entry.hold_gen = entry.hold_gen.wrapping_add(1);
        let need_refresh = entry.visibility < 1.0 - SCROLLBAR_SNAP_EPS
            || entry.scroll_boost < 1.0 - SCROLLBAR_SNAP_EPS;
        (entry.hold_gen, need_refresh)
    });

    schedule_hold_wakeup(
        key.to_owned(),
        hold_gen,
        Duration::from_secs_f32(SCROLLBAR_HOLD_SECS + 0.03),
        window,
        cx,
    );
    if need_refresh {
        window.refresh();
    }
}

fn live_axis_metrics(
    bounds: Bounds<Pixels>,
    handle: &ScrollHandle,
    axis: ScrollbarAxis,
    scale: f32,
) -> Option<ThumbMetrics> {
    let max_offset = handle.max_offset();
    let offset = handle.offset();
    let has_v = f32::from(max_offset.y) > SCROLLBAR_MIN_OVERFLOW_PX;
    let has_h = f32::from(max_offset.x) > SCROLLBAR_MIN_OVERFLOW_PX;
    let end_inset = SCROLLBAR_TRACK_END_INSET_PX * scale;
    let corner_gap = SCROLLBAR_CORNER_GAP_PX * scale;

    match axis {
        ScrollbarAxis::Vertical => compute_thumb_metrics(
            f32::from(bounds.origin.y),
            f32::from(bounds.size.height),
            f32::from(max_offset.y),
            f32::from(offset.y),
            end_inset,
            if has_h { corner_gap } else { end_inset },
        ),
        ScrollbarAxis::Horizontal => compute_thumb_metrics(
            f32::from(bounds.origin.x),
            f32::from(bounds.size.width),
            f32::from(max_offset.x),
            f32::from(offset.x),
            end_inset,
            if has_v { corner_gap } else { end_inset },
        ),
    }
}

fn apply_axis_offset(handle: &ScrollHandle, axis: ScrollbarAxis, next_coord: f32) {
    let cur = handle.offset();
    match axis {
        ScrollbarAxis::Vertical => handle.set_offset(point(cur.x, px(next_coord))),
        ScrollbarAxis::Horizontal => handle.set_offset(point(px(next_coord), cur.y)),
    }
}

fn pick_thumb_color(
    palette: ScrollbarPalette,
    visibility: f32,
    scroll_boost: f32,
    emphasis: f32,
    dragging: bool,
) -> Hsla {
    if dragging {
        return with_alpha(palette.thumb_drag, palette.thumb_drag.a * visibility);
    }
    if emphasis > 0.5 {
        let base_a = palette.thumb_scroll.a.max(palette.thumb_hover.a);
        return with_alpha(palette.thumb_hover, base_a * visibility);
    }
    let alpha = palette.thumb_idle.a
        + (palette.thumb_scroll.a - palette.thumb_idle.a) * scroll_boost
        + (palette.thumb_hover.a - palette.thumb_idle.a).max(0.0) * emphasis * 0.45;
    with_alpha(palette.thumb_idle, alpha.clamp(0.0, 1.0) * visibility)
}

#[derive(Clone, Copy)]
struct ScrollbarPaintStyle {
    scale: f32,
    visibility: f32,
    scroll_boost: f32,
    emphasis: f32,
    dragging: bool,
    palette: ScrollbarPalette,
}

fn paint_axis_scrollbar(
    bounds: Bounds<Pixels>,
    metrics: ThumbMetrics,
    axis: ScrollbarAxis,
    style: ScrollbarPaintStyle,
    window: &mut Window,
) {
    let edge_inset = SCROLLBAR_EDGE_INSET_PX * style.scale;
    let slim = SCROLLBAR_THUMB_SLIM_PX * style.scale;
    let wide = SCROLLBAR_THUMB_WIDE_PX * style.scale;
    let thumb_thick = slim + (wide - slim) * style.emphasis;
    let track_thick = SCROLLBAR_TRACK_THICKNESS_PX * style.scale;

    if style.emphasis > 0.01 {
        let track_bounds = match axis {
            ScrollbarAxis::Vertical => Bounds::new(
                point(
                    bounds.right() - px(edge_inset + track_thick),
                    px(metrics.track_start),
                ),
                size(px(track_thick), px(metrics.track_len)),
            ),
            ScrollbarAxis::Horizontal => Bounds::new(
                point(
                    px(metrics.track_start),
                    bounds.bottom() - px(edge_inset + track_thick),
                ),
                size(px(metrics.track_len), px(track_thick)),
            ),
        };
        let mut track_quad = fill(
            track_bounds,
            with_alpha(
                style.palette.track_hover,
                style.palette.track_hover.a * style.visibility * style.emphasis,
            ),
        );
        track_quad.corner_radii = Corners::all(px(track_thick * 0.5));
        window.paint_quad(track_quad);
    }

    // Center the thumb inside the expanded track gutter so widening never shifts its edge.
    let center_offset = (track_thick - thumb_thick) * 0.5;
    let thumb_bounds = match axis {
        ScrollbarAxis::Vertical => Bounds::new(
            point(
                bounds.right() - px(edge_inset + center_offset + thumb_thick),
                px(metrics.thumb_start),
            ),
            size(px(thumb_thick), px(metrics.thumb_len)),
        ),
        ScrollbarAxis::Horizontal => Bounds::new(
            point(
                px(metrics.thumb_start),
                bounds.bottom() - px(edge_inset + center_offset + thumb_thick),
            ),
            size(px(metrics.thumb_len), px(thumb_thick)),
        ),
    };
    let color = pick_thumb_color(
        style.palette,
        style.visibility,
        style.scroll_boost,
        style.emphasis,
        style.dragging,
    );
    let mut thumb_quad = fill(thumb_bounds, color);
    thumb_quad.corner_radii = Corners::all(px(thumb_thick * 0.5));
    window.paint_quad(thumb_quad);
}

pub type ScrollbarChangeCallback = Rc<dyn Fn(&ScrollHandle, &mut Window, &mut App)>;

pub struct ScrollViewPrepaint {
    inner: <Stateful<Div> as Element>::PrepaintState,
    v_hitbox: Option<Hitbox>,
    h_hitbox: Option<Hitbox>,
    v_metrics: Option<ThumbMetrics>,
    h_metrics: Option<ThumbMetrics>,
    scale: f32,
}

/// Wraps a scrollable `Stateful<Div>` with an auto-hiding overlay scrollbar that appears
/// during scrolling and whenever the pointer is inside this section, with direct thumb drag
/// and track jump support in the section's exact Z-order.
pub struct SmoothScrollView {
    inner: Stateful<Div>,
    key: String,
    handle: ScrollHandle,
    on_change: Option<ScrollbarChangeCallback>,
}

impl SmoothScrollView {
    pub fn new(inner: Stateful<Div>, key: impl Into<String>, handle: ScrollHandle) -> Self {
        Self {
            inner,
            key: key.into(),
            handle,
            on_change: None,
        }
    }

    pub fn on_scrollbar_change(
        mut self,
        callback: impl Fn(&ScrollHandle, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_change = Some(Rc::new(callback));
        self
    }

    fn register_mouse_handlers(
        &self,
        bounds: Bounds<Pixels>,
        prepaint: &ScrollViewPrepaint,
        window: &mut Window,
    ) {
        let key_move = self.key.clone();
        let handle_move = self.handle.clone();
        let on_change_move = self.on_change.clone();
        let sec_hb_move = prepaint.inner.clone();
        let v_hb_move = prepaint.v_hitbox.clone();
        let h_hb_move = prepaint.h_hitbox.clone();
        let scale = prepaint.scale;

        window.on_mouse_event(move |ev: &MouseMoveEvent, phase, window, cx| {
            if phase != DispatchPhase::Capture {
                return;
            }
            let drag = SCROLLBAR_REGISTRY.with(|cell| {
                cell.borrow()
                    .get(&key_move)
                    .and_then(|st| st.dragging_axis.map(|axis| (axis, st.drag_grab_offset)))
            });

            if let Some((axis, grab_offset)) = drag {
                if ev.pressed_button != Some(MouseButton::Left) {
                    let now = Instant::now();
                    let hold_gen = SCROLLBAR_REGISTRY.with(|cell| {
                        let mut map = cell.borrow_mut();
                        let entry = map.get_mut(&key_move)?;
                        entry.dragging_axis = None;
                        entry.last_scroll_at = Some(now);
                        entry.last_anim_tick = now;
                        entry.hold_gen = entry.hold_gen.wrapping_add(1);
                        Some(entry.hold_gen)
                    });
                    if let Some(next_gen) = hold_gen {
                        schedule_hold_wakeup(
                            key_move.clone(),
                            next_gen,
                            Duration::from_secs_f32(SCROLLBAR_HOLD_SECS + 0.03),
                            window,
                            cx,
                        );
                    }
                    window.refresh();
                    return;
                }

                if let Some(metrics) = live_axis_metrics(bounds, &handle_move, axis, scale) {
                    let cursor = match axis {
                        ScrollbarAxis::Vertical => f32::from(ev.position.y),
                        ScrollbarAxis::Horizontal => f32::from(ev.position.x),
                    };
                    let next = scroll_offset_for_thumb_start(cursor - grab_offset, metrics);
                    apply_axis_offset(&handle_move, axis, next);
                    if let Some(cb) = on_change_move.as_ref() {
                        cb(&handle_move, window, cx);
                    }
                    window.refresh();
                }
                cx.stop_propagation();
                window.prevent_default();
                return;
            }

            let win_hovered = window.is_window_hovered();
            let v_hov = win_hovered && v_hb_move.as_ref().is_some_and(|h| h.is_hovered(window));
            let h_hov = win_hovered && h_hb_move.as_ref().is_some_and(|h| h.is_hovered(window));
            let sec_hov = (win_hovered
                && sec_hb_move.as_ref().is_some_and(|h| h.is_hovered(window)))
                || v_hov
                || h_hov;

            let changed = SCROLLBAR_REGISTRY.with(|cell| {
                let now = Instant::now();
                let mut map = cell.borrow_mut();
                trim_stale_states(&mut map, now);
                let entry = map
                    .entry(key_move.clone())
                    .or_insert_with(|| ScrollbarState::new(now));
                entry.last_seen_at = now;
                if entry.section_hovered == sec_hov
                    && entry.bar_hovered_v == v_hov
                    && entry.bar_hovered_h == h_hov
                {
                    return false;
                }
                entry.section_hovered = sec_hov;
                entry.bar_hovered_v = v_hov;
                entry.bar_hovered_h = h_hov;
                entry.last_anim_tick = now;
                true
            });
            if changed {
                window.refresh();
            }
        });

        let key_exit = self.key.clone();
        window.on_mouse_event(move |_ev: &MouseExitEvent, phase, window, _cx| {
            if phase != DispatchPhase::Capture {
                return;
            }
            let changed = SCROLLBAR_REGISTRY.with(|cell| {
                let mut map = cell.borrow_mut();
                let Some(entry) = map.get_mut(&key_exit) else {
                    return false;
                };
                if !entry.section_hovered && !entry.bar_hovered_v && !entry.bar_hovered_h {
                    return false;
                }
                entry.section_hovered = false;
                entry.bar_hovered_v = false;
                entry.bar_hovered_h = false;
                entry.last_anim_tick = Instant::now();
                true
            });
            if changed {
                window.refresh();
            }
        });

        let key_down = self.key.clone();
        let handle_down = self.handle.clone();
        let on_change_down = self.on_change.clone();
        let v_hb_down = prepaint.v_hitbox.clone();
        let h_hb_down = prepaint.h_hitbox.clone();
        window.on_mouse_event(move |ev: &MouseDownEvent, phase, window, cx| {
            if phase != DispatchPhase::Capture || ev.button != MouseButton::Left {
                return;
            }
            let axis = if v_hb_down.as_ref().is_some_and(|h| h.is_hovered(window)) {
                ScrollbarAxis::Vertical
            } else if h_hb_down.as_ref().is_some_and(|h| h.is_hovered(window)) {
                ScrollbarAxis::Horizontal
            } else {
                return;
            };
            let Some(metrics) = live_axis_metrics(bounds, &handle_down, axis, scale) else {
                return;
            };

            cancel_smooth_scroll(&key_down);
            let cursor = match axis {
                ScrollbarAxis::Vertical => f32::from(ev.position.y),
                ScrollbarAxis::Horizontal => f32::from(ev.position.x),
            };
            let on_thumb =
                cursor >= metrics.thumb_start && cursor <= metrics.thumb_start + metrics.thumb_len;
            let grab_offset = if on_thumb {
                cursor - metrics.thumb_start
            } else {
                let target_start = cursor - metrics.thumb_len * 0.5;
                let next = scroll_offset_for_thumb_start(target_start, metrics);
                apply_axis_offset(&handle_down, axis, next);
                if let Some(cb) = on_change_down.as_ref() {
                    cb(&handle_down, window, cx);
                }
                metrics.thumb_len * 0.5
            };

            SCROLLBAR_REGISTRY.with(|cell| {
                let now = Instant::now();
                let mut map = cell.borrow_mut();
                let entry = map
                    .entry(key_down.clone())
                    .or_insert_with(|| ScrollbarState::new(now));
                entry.dragging_axis = Some(axis);
                entry.drag_grab_offset = grab_offset;
                entry.section_hovered = true;
                entry.visibility = 1.0;
                entry.last_anim_tick = now;
                entry.last_seen_at = now;
            });

            window.refresh();
            cx.stop_propagation();
            window.prevent_default();
        });

        let key_up = self.key.clone();
        window.on_mouse_event(move |ev: &MouseUpEvent, phase, window, cx| {
            if phase != DispatchPhase::Capture || ev.button != MouseButton::Left {
                return;
            }
            let now = Instant::now();
            let hold_gen = SCROLLBAR_REGISTRY.with(|cell| {
                let mut map = cell.borrow_mut();
                let entry = map.get_mut(&key_up)?;
                entry.dragging_axis?;
                entry.dragging_axis = None;
                entry.last_scroll_at = Some(now);
                entry.last_anim_tick = now;
                entry.hold_gen = entry.hold_gen.wrapping_add(1);
                Some(entry.hold_gen)
            });
            let Some(next_gen) = hold_gen else {
                return;
            };
            schedule_hold_wakeup(
                key_up.clone(),
                next_gen,
                Duration::from_secs_f32(SCROLLBAR_HOLD_SECS + 0.03),
                window,
                cx,
            );
            window.refresh();
            cx.stop_propagation();
        });
    }
}

impl Styled for SmoothScrollView {
    fn style(&mut self) -> &mut StyleRefinement {
        self.inner.style()
    }
}

impl ParentElement for SmoothScrollView {
    fn extend(&mut self, elements: impl IntoIterator<Item = gpui::AnyElement>) {
        self.inner.extend(elements);
    }
}

impl InteractiveElement for SmoothScrollView {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.inner.interactivity()
    }
}

impl StatefulInteractiveElement for SmoothScrollView {}

impl Element for SmoothScrollView {
    type RequestLayoutState = <Stateful<Div> as Element>::RequestLayoutState;
    type PrepaintState = ScrollViewPrepaint;

    fn id(&self) -> Option<ElementId> {
        Element::id(&self.inner)
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        self.inner.source_location()
    }

    fn request_layout(
        &mut self,
        global_id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        self.inner
            .request_layout(global_id, inspector_id, window, cx)
    }

    fn prepaint(
        &mut self,
        global_id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let inner =
            self.inner
                .prepaint(global_id, inspector_id, bounds, request_layout, window, cx);
        let scale = (f32::from(window.rem_size()) / BASE_REM_PX).clamp(0.75, 3.0);
        let v_metrics = live_axis_metrics(bounds, &self.handle, ScrollbarAxis::Vertical, scale);
        let h_metrics = live_axis_metrics(bounds, &self.handle, ScrollbarAxis::Horizontal, scale);
        let hit_thick = SCROLLBAR_HIT_THICKNESS_PX * scale;

        let v_hitbox = v_metrics.map(|m| {
            let strip = Bounds::new(
                point(bounds.right() - px(hit_thick), px(m.track_start)),
                size(px(hit_thick), px(m.track_len)),
            );
            window.insert_hitbox(strip, HitboxBehavior::Normal)
        });

        let h_hitbox = h_metrics.map(|m| {
            let strip = Bounds::new(
                point(px(m.track_start), bounds.bottom() - px(hit_thick)),
                size(px(m.track_len), px(hit_thick)),
            );
            window.insert_hitbox(strip, HitboxBehavior::Normal)
        });

        ScrollViewPrepaint {
            inner,
            v_hitbox,
            h_hitbox,
            v_metrics,
            h_metrics,
            scale,
        }
    }

    fn paint(
        &mut self,
        global_id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        // Snapshot the clamped scroll offset during Capture before GPUI's built-in scroll listener runs.
        let pre_key = self.key.clone();
        let pre_handle = self.handle.clone();
        window.on_mouse_event(move |_ev: &ScrollEvent, phase, _window, _cx| {
            if phase == DispatchPhase::Capture {
                record_pre_scroll_offset(&pre_key, &pre_handle);
            }
        });

        self.inner.paint(
            global_id,
            inspector_id,
            bounds,
            request_layout,
            &mut prepaint.inner,
            window,
            cx,
        );

        if prepaint.v_metrics.is_none() && prepaint.h_metrics.is_none() {
            SCROLLBAR_REGISTRY.with(|cell| {
                if let Some(entry) = cell.borrow_mut().get_mut(&self.key) {
                    entry.dragging_axis = None;
                    entry.section_hovered = false;
                    entry.bar_hovered_v = false;
                    entry.bar_hovered_h = false;
                    entry.visibility = 0.0;
                    entry.emphasis_v = 0.0;
                    entry.emphasis_h = 0.0;
                }
            });
            return;
        }

        let now = Instant::now();
        let instant = reduce_motion_enabled();
        let win_hovered = window.is_window_hovered();
        let v_hovered = win_hovered
            && prepaint
                .v_hitbox
                .as_ref()
                .is_some_and(|h| h.is_hovered(window));
        let h_hovered = win_hovered
            && prepaint
                .h_hitbox
                .as_ref()
                .is_some_and(|h| h.is_hovered(window));
        let sec_hovered = (win_hovered
            && prepaint
                .inner
                .as_ref()
                .is_some_and(|h| h.is_hovered(window)))
            || v_hovered
            || h_hovered;

        let (visibility, scroll_boost, emphasis_v, emphasis_h, dragging, need_frame) =
            SCROLLBAR_REGISTRY.with(|cell| {
                let mut map = cell.borrow_mut();
                trim_stale_states(&mut map, now);
                let entry = map
                    .entry(self.key.clone())
                    .or_insert_with(|| ScrollbarState::new(now));
                entry.last_seen_at = now;
                entry.section_hovered = sec_hovered;
                entry.bar_hovered_v = v_hovered;
                entry.bar_hovered_h = h_hovered;

                let recently_scrolled = entry
                    .last_scroll_at
                    .is_some_and(|t| now.duration_since(t).as_secs_f32() < SCROLLBAR_HOLD_SECS);
                let dragging = entry.dragging_axis;
                let target_vis = if sec_hovered || recently_scrolled || dragging.is_some() {
                    1.0
                } else {
                    0.0
                };
                let target_boost = if recently_scrolled { 1.0 } else { 0.0 };
                let target_emph_v = if v_hovered || dragging == Some(ScrollbarAxis::Vertical) {
                    1.0
                } else {
                    0.0
                };
                let target_emph_h = if h_hovered || dragging == Some(ScrollbarAxis::Horizontal) {
                    1.0
                } else {
                    0.0
                };

                let dt = now.duration_since(entry.last_anim_tick).as_secs_f32();
                entry.last_anim_tick = now;
                let vis_rate = if target_vis > entry.visibility {
                    SCROLLBAR_FADE_IN_RATE
                } else {
                    SCROLLBAR_FADE_OUT_RATE
                };
                let (next_vis, anim_vis) =
                    step_scalar_exp(entry.visibility, target_vis, vis_rate, dt, instant);
                let (next_boost, anim_boost) = step_scalar_exp(
                    entry.scroll_boost,
                    target_boost,
                    SCROLLBAR_FADE_OUT_RATE,
                    dt,
                    instant,
                );
                let (next_ev, anim_ev) = step_scalar_exp(
                    entry.emphasis_v,
                    target_emph_v,
                    SCROLLBAR_EMPHASIS_RATE,
                    dt,
                    instant,
                );
                let (next_eh, anim_eh) = step_scalar_exp(
                    entry.emphasis_h,
                    target_emph_h,
                    SCROLLBAR_EMPHASIS_RATE,
                    dt,
                    instant,
                );

                entry.visibility = next_vis;
                entry.scroll_boost = next_boost;
                entry.emphasis_v = next_ev;
                entry.emphasis_h = next_eh;
                (
                    next_vis,
                    next_boost,
                    next_ev,
                    next_eh,
                    dragging,
                    anim_vis || anim_boost || anim_ev || anim_eh,
                )
            });

        if need_frame {
            schedule_anim_frame(self.key.clone(), window);
        }

        if dragging.is_some() {
            window.set_window_cursor_style(CursorStyle::ClosedHand);
        } else {
            if let Some(hb) = prepaint.v_hitbox.as_ref()
                && (visibility > 0.02 || v_hovered)
            {
                window.set_cursor_style(CursorStyle::PointingHand, hb);
            }
            if let Some(hb) = prepaint.h_hitbox.as_ref()
                && (visibility > 0.02 || h_hovered)
            {
                window.set_cursor_style(CursorStyle::PointingHand, hb);
            }
        }

        if visibility > SCROLLBAR_SNAP_EPS {
            let palette = SCROLLBAR_PALETTE.with(Cell::get);
            if let Some(metrics) = prepaint.v_metrics {
                paint_axis_scrollbar(
                    bounds,
                    metrics,
                    ScrollbarAxis::Vertical,
                    ScrollbarPaintStyle {
                        scale: prepaint.scale,
                        visibility,
                        scroll_boost,
                        emphasis: emphasis_v,
                        dragging: dragging == Some(ScrollbarAxis::Vertical),
                        palette,
                    },
                    window,
                );
            }
            if let Some(metrics) = prepaint.h_metrics {
                paint_axis_scrollbar(
                    bounds,
                    metrics,
                    ScrollbarAxis::Horizontal,
                    ScrollbarPaintStyle {
                        scale: prepaint.scale,
                        visibility,
                        scroll_boost,
                        emphasis: emphasis_h,
                        dragging: dragging == Some(ScrollbarAxis::Horizontal),
                        palette,
                    },
                    window,
                );
            }
        }

        self.register_mouse_handlers(bounds, prepaint, window);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thumb_metrics_skip_non_scrollable_or_tiny_viewports() {
        assert!(compute_thumb_metrics(0.0, 400.0, 0.0, 0.0, 4.0, 4.0).is_none());
        assert!(compute_thumb_metrics(0.0, 400.0, 0.4, 0.0, 4.0, 4.0).is_none());
        assert!(compute_thumb_metrics(0.0, 20.0, 200.0, 0.0, 4.0, 4.0).is_none());
        assert!(compute_thumb_metrics(f32::NAN, 400.0, 200.0, 0.0, 4.0, 4.0).is_none());
    }

    #[test]
    fn thumb_metrics_and_drag_offset_roundtrip_top_mid_bottom() {
        let top = compute_thumb_metrics(100.0, 400.0, 600.0, 0.0, 4.0, 4.0).unwrap();
        assert!((top.track_start - 104.0).abs() < 0.01);
        assert!((top.track_len - 392.0).abs() < 0.01);
        assert!((top.thumb_len - 156.8).abs() < 0.1);
        assert!((top.thumb_start - top.track_start).abs() < 0.01);
        assert!((scroll_offset_for_thumb_start(top.thumb_start, top) - 0.0).abs() < 0.01);

        let mid = compute_thumb_metrics(100.0, 400.0, 600.0, -300.0, 4.0, 4.0).unwrap();
        assert!((mid.thumb_start - (mid.track_start + mid.travel * 0.5)).abs() < 0.05);
        assert!((scroll_offset_for_thumb_start(mid.thumb_start, mid) - (-300.0)).abs() < 0.1);

        let bottom = compute_thumb_metrics(100.0, 400.0, 600.0, -600.0, 4.0, 4.0).unwrap();
        assert!(
            (bottom.thumb_start + bottom.thumb_len - (bottom.track_start + bottom.track_len)).abs()
                < 0.05
        );
        assert!((scroll_offset_for_thumb_start(bottom.thumb_start, bottom) - (-600.0)).abs() < 0.1);
    }

    #[test]
    fn thumb_enforces_minimum_size_for_huge_content() {
        let m = compute_thumb_metrics(0.0, 400.0, 40_000.0, -20_000.0, 4.0, 4.0).unwrap();
        assert!((m.thumb_len - SCROLLBAR_MIN_THUMB_PX).abs() < 0.01);
        assert!((scroll_offset_for_thumb_start(m.thumb_start, m) - (-20_000.0)).abs() < 1.0);
    }

    #[test]
    fn exponential_scalar_step_converges_and_respects_instant_mode() {
        let (snapped, active) = step_scalar_exp(0.0, 1.0, SCROLLBAR_FADE_IN_RATE, 0.016, true);
        assert_eq!(snapped, 1.0);
        assert!(!active);

        let mut val = 0.0_f32;
        let mut steps = 0;
        loop {
            let (next, keep_going) =
                step_scalar_exp(val, 1.0, SCROLLBAR_FADE_IN_RATE, 1.0 / 60.0, false);
            assert!(next >= val);
            val = next;
            steps += 1;
            if !keep_going {
                break;
            }
            assert!(steps < 120);
        }
        assert_eq!(val, 1.0);
    }
}
