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
