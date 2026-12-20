use crate::theme::{Theme, with_alpha};
use gpui::{
    AnyElement, BoxShadow, Corners, CursorStyle, Decorations, Hsla, MouseButton, Pixels,
    ResizeEdge, Tiling, Window, div, point, prelude::*, px,
};

#[cfg(target_os = "linux")]
pub const CLIENT_INSET: Pixels = px(12.0);
#[cfg(not(target_os = "linux"))]
pub const CLIENT_INSET: Pixels = px(0.0);

fn window_corner_radius(theme: &Theme) -> Pixels {
    #[cfg(target_os = "linux")]
    {
        px(theme.corners.window_radius_px())
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = theme;
        px(0.0)
    }
}

pub fn wrap_window_frame(theme: &Theme, window: &mut Window, content: AnyElement) -> AnyElement {
    let decorations = window.window_decorations();
    let Decorations::Client { tiling } = decorations else {
        // Keep the same outer ID across decoration modes so keyed element state stays intact.
        return div()
            .id("quorum-window-frame")
            .relative()
            .size_full()
            .bg(theme.base)
            .child(content)
            .into_any_element();
    };

    // Keep the platform inset stable across maximize/restore so Wayland does not jump size.
    window.set_client_inset(CLIENT_INSET);

    let fully_tiled = window.is_maximized()
        || window.is_fullscreen()
        || (tiling.top && tiling.bottom && tiling.left && tiling.right);
    let visual_inset = if fully_tiled { px(0.0) } else { CLIENT_INSET };
    let radii = frame_corner_radii(window_corner_radius(theme), tiling, fully_tiled);
    window.set_client_corner_radii(radii);

    let show_shadow = !tiling.is_tiled() && !fully_tiled && visual_inset > px(0.0);
    let active = window.is_window_active();
    let border_color = with_alpha(theme.border_strong, 0.85);
    let handles = render_resize_handles(window, tiling, visual_inset, fully_tiled);

    div()
        .id("quorum-window-frame")
        .relative()
        .size_full()
        .bg(gpui::transparent_black())
        .child(
            div()
                .size_full()
                .flex()
                .flex_col()
                .when(!tiling.top && visual_inset > px(0.0), |d| {
                    d.pt(visual_inset)
                })
                .when(!tiling.bottom && visual_inset > px(0.0), |d| {
                    d.pb(visual_inset)
                })
                .when(!tiling.left && visual_inset > px(0.0), |d| {
                    d.pl(visual_inset)
                })
                .when(!tiling.right && visual_inset > px(0.0), |d| {
                    d.pr(visual_inset)
                })
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .min_w_0()
                        .overflow_hidden()
                        .bg(theme.base)
                        .rounded_tl(radii.top_left)
                        .rounded_tr(radii.top_right)
                        .rounded_bl(radii.bottom_left)
                        .rounded_br(radii.bottom_right)
                        .border_color(border_color)
                        .when(!tiling.top && !fully_tiled, |d| d.border_t_1())
                        .when(!tiling.bottom && !fully_tiled, |d| d.border_b_1())
                        .when(!tiling.left && !fully_tiled, |d| d.border_l_1())
                        .when(!tiling.right && !fully_tiled, |d| d.border_r_1())
                        .when(show_shadow, |d| d.shadow(window_shadows(active)))
                        .child(content),
                ),
        )
        .children(handles)
        .into_any_element()
}

fn frame_corner_radii(radius: Pixels, tiling: Tiling, fully_tiled: bool) -> Corners<Pixels> {
    if fully_tiled || radius <= px(0.0) {
        return Corners::default();
    }
    let corner = |rounded: bool| if rounded { radius } else { px(0.0) };
    Corners {
        top_left: corner(!tiling.top && !tiling.left),
        top_right: corner(!tiling.top && !tiling.right),
        bottom_left: corner(!tiling.bottom && !tiling.left),
        bottom_right: corner(!tiling.bottom && !tiling.right),
    }
}

fn window_shadows(active: bool) -> Vec<BoxShadow> {
    let opacity = if active { 1.0 } else { 0.65 };
    vec![
        // Keep reach within CLIENT_INSET (12px) so GPUI does not clip the blur at surface bounds.
        BoxShadow {
            color: Hsla {
                h: 0.0,
                s: 0.0,
                l: 0.0,
                a: 0.32 * opacity,
            },
            offset: point(px(0.0), px(2.0)),
            blur_radius: px(8.0),
            spread_radius: px(-1.0),
            inset: false,
        },
        BoxShadow {
            color: Hsla {
                h: 0.0,
                s: 0.0,
                l: 0.0,
                a: 0.24 * opacity,
            },
            offset: point(px(0.0), px(1.0)),
            blur_radius: px(3.0),
            spread_radius: px(0.0),
            inset: false,
        },
    ]
}

fn render_resize_handles(
    window: &Window,
    tiling: Tiling,
    visual_inset: Pixels,
    fully_tiled: bool,
) -> Vec<AnyElement> {
    if !window.is_resizable() || fully_tiled {
        return Vec::new();
    }
    let vp = window.viewport_size();
    let specs = compute_resize_zones(
        f32::from(vp.width),
        f32::from(vp.height),
        f32::from(visual_inset),
        tiling,
    );
    specs
        .into_iter()
        .map(|spec| {
            resize_zone(spec.id, spec.edge)
                .left(px(spec.x))
                .top(px(spec.y))
                .w(px(spec.w))
                .h(px(spec.h))
                .into_any_element()
        })
        .collect()
}

struct ResizeZoneSpec {
    id: &'static str,
    edge: ResizeEdge,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

fn compute_resize_zones(
    width: f32,
    height: f32,
    inset: f32,
    tiling: Tiling,
) -> Vec<ResizeZoneSpec> {
    if width <= 0.0 || height <= 0.0 {
        return Vec::new();
    }
    if tiling.top && tiling.bottom && tiling.left && tiling.right {
        return Vec::new();
    }

    let has_outer = inset > 0.0;
    let inner_side = if has_outer { 4.0_f32 } else { 6.0_f32 };
    let inner_top = if has_outer { 3.0_f32 } else { 4.0_f32 };
    let corner_inner = if has_outer { 7.0_f32 } else { 12.0_f32 };

    let outer_left = if tiling.left { 0.0 } else { inset };
    let outer_right = if tiling.right { 0.0 } else { inset };
    let outer_top = if tiling.top { 0.0 } else { inset };
    let outer_bottom = if tiling.bottom { 0.0 } else { inset };

    let band_left = (outer_left + inner_side).min(width * 0.25);
    let band_right = (outer_right + inner_side).min(width * 0.25);
    let band_top = (outer_top + inner_top).min(height * 0.25);
    let band_bottom = (outer_bottom + inner_side).min(height * 0.25);

    let corner_l = (outer_left + corner_inner).min(width * 0.25);
    let corner_r = (outer_right + corner_inner).min(width * 0.25);
    let corner_t = (outer_top + corner_inner).min(height * 0.25);
    let corner_b = (outer_bottom + corner_inner).min(height * 0.25);

    let h_start = if tiling.left { 0.0 } else { corner_l };
    let h_end = if tiling.right {
        width
    } else {
        width - corner_r
    };
    let h_span = (h_end - h_start).max(0.0);

    let v_start = if tiling.top { 0.0 } else { corner_t };
    let v_end = if tiling.bottom {
        height
    } else {
        height - corner_b
    };
    let v_span = (v_end - v_start).max(0.0);

    let mut zones = Vec::with_capacity(8);

    if !tiling.top && h_span > 0.0 {
        zones.push(ResizeZoneSpec {
            id: "win-resize-top",
            edge: ResizeEdge::Top,
            x: h_start,
            y: 0.0,
            w: h_span,
            h: band_top,
        });
    }
    if !tiling.bottom && h_span > 0.0 {
        zones.push(ResizeZoneSpec {
            id: "win-resize-bottom",
            edge: ResizeEdge::Bottom,
            x: h_start,
            y: (height - band_bottom).max(0.0),
            w: h_span,
            h: band_bottom,
        });
    }
    if !tiling.left && v_span > 0.0 {
        zones.push(ResizeZoneSpec {
            id: "win-resize-left",
            edge: ResizeEdge::Left,
            x: 0.0,
            y: v_start,
            w: band_left,
            h: v_span,
        });
    }
    if !tiling.right && v_span > 0.0 {
        zones.push(ResizeZoneSpec {
            id: "win-resize-right",
            edge: ResizeEdge::Right,
            x: (width - band_right).max(0.0),
            y: v_start,
            w: band_right,
            h: v_span,
        });
    }
    if !tiling.top && !tiling.left {
        zones.push(ResizeZoneSpec {
            id: "win-resize-tl",
            edge: ResizeEdge::TopLeft,
            x: 0.0,
            y: 0.0,
            w: corner_l,
            h: corner_t,
        });
    }
    if !tiling.top && !tiling.right {
        zones.push(ResizeZoneSpec {
            id: "win-resize-tr",
            edge: ResizeEdge::TopRight,
            x: (width - corner_r).max(0.0),
            y: 0.0,
            w: corner_r,
            h: corner_t,
        });
    }
    if !tiling.bottom && !tiling.left {
        zones.push(ResizeZoneSpec {
            id: "win-resize-bl",
            edge: ResizeEdge::BottomLeft,
            x: 0.0,
            y: (height - corner_b).max(0.0),
            w: corner_l,
            h: corner_b,
        });
    }
    if !tiling.bottom && !tiling.right {
        zones.push(ResizeZoneSpec {
            id: "win-resize-br",
            edge: ResizeEdge::BottomRight,
            x: (width - corner_r).max(0.0),
            y: (height - corner_b).max(0.0),
            w: corner_r,
            h: corner_b,
        });
    }
    zones
}

fn resize_zone(id: &'static str, edge: ResizeEdge) -> gpui::Stateful<gpui::Div> {
    let cursor = match edge {
        ResizeEdge::Top | ResizeEdge::Bottom => CursorStyle::ResizeUpDown,
        ResizeEdge::Left | ResizeEdge::Right => CursorStyle::ResizeLeftRight,
        ResizeEdge::TopLeft | ResizeEdge::BottomRight => CursorStyle::ResizeUpLeftDownRight,
        ResizeEdge::TopRight | ResizeEdge::BottomLeft => CursorStyle::ResizeUpRightDownLeft,
    };
    div()
        .id(id)
        .absolute()
        .occlude()
        .cursor(cursor)
        .on_mouse_down(MouseButton::Left, move |_ev, window, cx| {
            cx.stop_active_drag(window);
            cx.stop_propagation();
            window.start_window_resize(edge);
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_all_eight_resize_zones_straddling_client_inset() {
        let zones = compute_resize_zones(1384.0, 884.0, 12.0, Tiling::default());
        assert_eq!(zones.len(), 8);
        assert!(zones.iter().all(|z| z.w > 0.0 && z.h > 0.0));

        let top = zones.iter().find(|z| z.edge == ResizeEdge::Top);
        assert!(top.is_some_and(|z| (z.h - 15.0).abs() < 0.01));

        let br = zones.iter().find(|z| z.edge == ResizeEdge::BottomRight);
        assert!(
            br.is_some_and(
                |z| (z.x + z.w - 1384.0).abs() < 0.01 && (z.y + z.h - 884.0).abs() < 0.01
            )
        );
    }

    #[test]
    fn half_tiled_window_extends_untiled_edge_to_full_height() {
        let tiling = Tiling {
            top: true,
            bottom: true,
            left: true,
            right: false,
        };
        let zones = compute_resize_zones(960.0, 1080.0, 12.0, tiling);
        assert_eq!(zones.len(), 1);
        assert_eq!(zones[0].edge, ResizeEdge::Right);
        assert!((zones[0].y - 0.0).abs() < 0.01);
        assert!((zones[0].h - 1080.0).abs() < 0.01);
        assert!((zones[0].x + zones[0].w - 960.0).abs() < 0.01);
    }

    #[test]
    fn fully_tiled_window_omits_resize_zones_and_radii() {
        let tiling = Tiling::tiled();
        assert!(compute_resize_zones(1920.0, 1080.0, 12.0, tiling).is_empty());
        assert_eq!(
            frame_corner_radii(px(10.0), tiling, true),
            Corners::default()
        );
    }
}
