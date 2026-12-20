use crate::state::catalog::provider_meta;
use crate::theme::{em, rgb_u32, with_alpha};
use gpui::{
    AnyElement, App, Bounds, Hsla, PathBuilder, Pixels, Point, Window, canvas, div, point,
    prelude::*, px,
};

struct BrandShard {
    points: &'static [(f32, f32)],
    color: u32,
}

// Exact Quorum triangle-ring mark from shared/brand.ts (100x100 grid).
const MARK_SHARDS: [BrandShard; 4] = [
    BrandShard {
        points: &[(48.88, 9.05), (48.88, 36.3), (30.47, 69.78), (7.96, 83.45)],
        color: 0x4f7bff,
    },
    BrandShard {
        points: &[(51.12, 9.05), (92.04, 83.45), (69.53, 69.78), (51.12, 36.3)],
        color: 0x8a6bff,
    },
    BrandShard {
        points: &[
            (90.92, 85.48),
            (9.08, 85.48),
            (31.59, 71.81),
            (68.41, 71.81),
        ],
        color: 0xc9d3ff,
    },
    BrandShard {
        points: &[(50.0, 47.5), (58.4, 63.5), (41.6, 63.5)],
        color: 0xffffff,
    },
];

const TRAY_ICON_PADDING: f32 = 0.04;
const TRAY_ICON_SUPERSAMPLE: u32 = 3;

/// Rasterizes the Quorum triangle-ring mark onto a transparent RGBA buffer (`size` x `size`).
pub fn rasterize_quorum_icon_rgba(size: u32) -> Vec<u8> {
    if size == 0 {
        return Vec::new();
    }
    let side = size as usize;
    let size_f = size as f32;
    let scale = (size_f * (1.0 - TRAY_ICON_PADDING * 2.0)) / 100.0;
    let offset = size_f * TRAY_ICON_PADDING;
    let ss_f = TRAY_ICON_SUPERSAMPLE as f32;
    let total_samples = (TRAY_ICON_SUPERSAMPLE * TRAY_ICON_SUPERSAMPLE) as f32;
    let mut rgba = vec![0_u8; side * side * 4];

    for y in 0..side {
        for x in 0..side {
            let mut sum_r = 0.0_f32;
            let mut sum_g = 0.0_f32;
            let mut sum_b = 0.0_f32;
            let mut hits = 0.0_f32;

            for sy in 0..TRAY_ICON_SUPERSAMPLE {
                let py = y as f32 + (sy as f32 + 0.5) / ss_f;
                let my = (py - offset) / scale;
                for sx in 0..TRAY_ICON_SUPERSAMPLE {
                    let px_coord = x as f32 + (sx as f32 + 0.5) / ss_f;
                    let mx = (px_coord - offset) / scale;
                    if let Some(color) = sample_mark_color(mx, my) {
                        sum_r += ((color >> 16) & 0xff) as f32;
                        sum_g += ((color >> 8) & 0xff) as f32;
                        sum_b += (color & 0xff) as f32;
                        hits += 1.0;
                    }
                }
            }

            if hits <= 0.0 {
                continue;
            }
            let idx = (y * side + x) * 4;
            rgba[idx] = (sum_r / hits).round().clamp(0.0, 255.0) as u8;
            rgba[idx + 1] = (sum_g / hits).round().clamp(0.0, 255.0) as u8;
            rgba[idx + 2] = (sum_b / hits).round().clamp(0.0, 255.0) as u8;
            rgba[idx + 3] = ((hits / total_samples) * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
    rgba
}

fn sample_mark_color(x: f32, y: f32) -> Option<u32> {
    for shard in MARK_SHARDS.iter().rev() {
        if point_in_polygon(x, y, shard.points) {
            return Some(shard.color);
        }
    }
    None
}

fn point_in_polygon(x: f32, y: f32, poly: &[(f32, f32)]) -> bool {
    let mut inside = false;
    let Some(&(mut xj, mut yj)) = poly.last() else {
        return false;
    };
    for &(xi, yi) in poly {
        let crosses_y = (yi > y) != (yj > y);
        if crosses_y && x < ((xj - xi) * (y - yi)) / (yj - yi) + xi {
            inside = !inside;
        }
        xj = xi;
        yj = yi;
    }
    inside
}

pub fn quorum_logo(size: f32) -> AnyElement {
    let dimension = em(size);
    canvas(
        move |_bounds, _window, _cx| (),
        move |bounds: Bounds<Pixels>, (), window: &mut Window, _cx: &mut App| {
            paint_quorum_mark(bounds, window);
        },
    )
    .w(dimension)
    .h(dimension)
    .flex_shrink_0()
    .into_any_element()
}

fn paint_quorum_mark(bounds: Bounds<Pixels>, window: &mut Window) {
    let origin_x: f32 = bounds.origin.x.into();
    let origin_y: f32 = bounds.origin.y.into();
    let width: f32 = bounds.size.width.into();
    let height: f32 = bounds.size.height.into();
    let side = width.min(height);
    if side <= 0.0 {
        return;
    }
    let scale = side / 100.0;
    let offset_x = origin_x + (width - side) * 0.5;
    let offset_y = origin_y + (height - side) * 0.5;

    for shard in MARK_SHARDS {
        let pts: Vec<Point<Pixels>> = shard
            .points
            .iter()
            .map(|(x, y)| point(px(offset_x + x * scale), px(offset_y + y * scale)))
            .collect();
        let mut builder = PathBuilder::fill();
        builder.add_polygon(&pts, true);
        if let Ok(path) = builder.build() {
            window.paint_path(path, rgb_u32(shard.color));
        }
    }
}

pub fn provider_color(provider_id: &str) -> Hsla {
    rgb_u32(provider_meta(provider_id).color).into()
}

pub fn provider_icon_name(provider_id: &str) -> &'static str {
    match provider_id {
        "claude" => "sparkles",
        "codex" => "terminal-square",
        "antigravity" => "orbit",
        "kimi" => "moon-star",
        "opencode" => "code-xml",
        "acp" => "plug-zap",
        "ollama" => "server",
        "local" => "cpu",
        "api" => "cloud",
        _ => "sparkles",
    }
}

// Matches ProviderMark in src/components/ui.tsx (size + 8 rounded-md box with 18% provider tint).
pub fn provider_mark(provider_id: &str, size: f32) -> AnyElement {
    let color = provider_color(provider_id);
    let bg = with_alpha(color, 0.18);
    let box_size = em(size + 8.0);
    div()
        .w(box_size)
        .h(box_size)
        .rounded(em(6.0))
        .bg(bg)
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .child(crate::ui::icons::icon(
            provider_icon_name(provider_id),
            (size - 2.0).max(8.0),
            color,
        ))
        .into_any_element()
}

// Matches Dot in src/components/ModelPicker.tsx.
pub fn provider_dot(provider_id: &str, diameter: f32) -> AnyElement {
    provider_dot_dimmed(provider_id, diameter, false)
}

pub fn provider_dot_dimmed(provider_id: &str, diameter: f32, dimmed: bool) -> AnyElement {
    let color = provider_color(provider_id);
    let halo = with_alpha(color, 0.22);
    div()
        .w(em(diameter + 3.0))
        .h(em(diameter + 3.0))
        .rounded_full()
        .bg(halo)
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .when(dimmed, |d| d.opacity(0.4))
        .child(
            div()
                .w(em(diameter))
                .h(em(diameter))
                .rounded_full()
                .bg(color),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rasterizes_transparent_tray_icon_with_center_mark() {
        let rgba = rasterize_quorum_icon_rgba(64);
        assert_eq!(rgba.len(), 64 * 64 * 4);
        // Top-left corner stays transparent.
        assert_eq!(rgba[3], 0);
        // Center triangle at (50, 56) in 100x100 space should be opaque white.
        let cx = (64.0 * (TRAY_ICON_PADDING + (1.0 - TRAY_ICON_PADDING * 2.0) * 0.50)) as usize;
        let cy = (64.0 * (TRAY_ICON_PADDING + (1.0 - TRAY_ICON_PADDING * 2.0) * 0.56)) as usize;
        let idx = (cy * 64 + cx) * 4;
        assert_eq!(&rgba[idx..idx + 4], &[255, 255, 255, 255]);
    }
}
