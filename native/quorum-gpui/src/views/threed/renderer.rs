use crate::theme::with_alpha;
use gpui::{Bounds, Hsla, PathBuilder, Pixels, Point, Window, point, px, rgba};
use quorum_core::threed::{BbModelInput, CompiledMesh, compile_bbmodel};
use serde_json::json;

#[derive(Clone, Copy)]
pub(super) struct CameraParams {
    pub(super) yaw: f32,
    pub(super) pitch: f32,
    pub(super) dist: f32,
    pub(super) pan_x: f32,
    pub(super) pan_y: f32,
    pub(super) show_grid: bool,
    pub(super) wireframe: bool,
    pub(super) bg_top: Hsla,
    pub(super) grid_color: Hsla,
    pub(super) wire_color: Hsla,
}

struct ProjectedFace {
    depth: f32,
    pts: [Point<Pixels>; 4],
    len: usize,
    fill: Hsla,
}

pub(super) fn paint_3d_scene(
    bounds: Bounds<Pixels>,
    mesh: &CompiledMesh,
    cam: CameraParams,
    window: &mut Window,
) {
    let ox: f32 = bounds.origin.x.into();
    let oy: f32 = bounds.origin.y.into();
    let width: f32 = bounds.size.width.into();
    let height: f32 = bounds.size.height.into();
    if width <= 4.0 || height <= 4.0 {
        return;
    }

    let _ = cam.bg_top;
    let max_dim = mesh.bounds.size[0]
        .max(mesh.bounds.size[1])
        .max(mesh.bounds.size[2])
        .max(0.5);
    let norm_scale = 1.6 / max_dim;
    let target = [
        mesh.bounds.center[0] * norm_scale + cam.pan_x,
        (mesh.bounds.size[1] * 0.45) * norm_scale + cam.pan_y,
        mesh.bounds.center[2] * norm_scale,
    ];

    let cy = cam.yaw.cos();
    let sy = cam.yaw.sin();
    let cp = cam.pitch.cos();
    let sp = cam.pitch.sin();
    let eye = [
        target[0] + cam.dist * cp * sy,
        target[1] + cam.dist * sp,
        target[2] + cam.dist * cp * cy,
    ];

    let fwd = normalize3([target[0] - eye[0], target[1] - eye[1], target[2] - eye[2]]);
    let right = normalize3(cross3(fwd, [0.0, 1.0, 0.0]));
    let up = cross3(right, fwd);
    let focal = width.min(height) * 1.12;
    let cx_px = ox + width * 0.5;
    let cy_px = oy + height * 0.5;

    let project = |p: [f32; 3]| -> Option<(Point<Pixels>, f32)> {
        let rel = [p[0] - eye[0], p[1] - eye[1], p[2] - eye[2]];
        let z = dot3(rel, fwd);
        if z <= 0.08 {
            return None;
        }
        let x = dot3(rel, right);
        let y = dot3(rel, up);
        let sx = cx_px + (x / z) * focal;
        let sy = cy_px - (y / z) * focal;
        Some((point(px(sx), px(sy)), z))
    };

    if cam.show_grid {
        let half = 2.0_f32;
        let steps = 8_i32;
        let step = (half * 2.0) / steps as f32;
        for i in 0..=steps {
            let v = -half + i as f32 * step;
            paint_segment(
                &project,
                [-half, 0.0, v],
                [half, 0.0, v],
                with_alpha(cam.grid_color, 0.5),
                1.0,
                window,
            );
            paint_segment(
                &project,
                [v, 0.0, -half],
                [v, 0.0, half],
                with_alpha(cam.grid_color, 0.5),
                1.0,
                window,
            );
        }
        paint_segment(
            &project,
            [0.0, 0.002, 0.0],
            [0.7, 0.002, 0.0],
            rgba(0xf87171cc).into(),
            1.6,
            window,
        );
        paint_segment(
            &project,
            [0.0, 0.002, 0.0],
            [0.0, 0.7, 0.0],
            rgba(0x4ade80cc).into(),
            1.6,
            window,
        );
        paint_segment(
            &project,
            [0.0, 0.002, 0.0],
            [0.0, 0.002, 0.7],
            rgba(0x60a5facc).into(),
            1.6,
            window,
        );
    }

    let light_dir = normalize3([0.55, 0.85, 0.45]);
    let mut faces = Vec::with_capacity(mesh.triangle_count / 2 + 1);

    let vertex_at = |positions: &[f32], idx: usize| -> [f32; 3] {
        [
            positions[idx * 3] * norm_scale,
            (positions[idx * 3 + 1] - mesh.bounds.min[1]) * norm_scale,
            positions[idx * 3 + 2] * norm_scale,
        ]
    };

    for batch in &mesh.batches {
        // Merge paired cube triangles into quads to eliminate diagonal AA seams.
        let tris = batch.indices.as_chunks::<3>().0;
        let mut t = 0;
        while t < tris.len() {
            let tri = tris[t];
            let i0 = tri[0] as usize;
            let i1 = tri[1] as usize;
            let i2 = tri[2] as usize;
            let quad_d = if t + 1 < tris.len() {
                let next = tris[t + 1];
                if next[0] == tri[2] && next[1] == tri[1] {
                    Some(next[2] as usize)
                } else {
                    None
                }
            } else {
                None
            };
            t += if quad_d.is_some() { 2 } else { 1 };

            let max_i = i0.max(i1).max(i2).max(quad_d.unwrap_or(0));
            if max_i * 3 + 2 >= batch.positions.len() {
                continue;
            }
            let v0 = vertex_at(&batch.positions, i0);
            let v1 = vertex_at(&batch.positions, i1);
            let v2 = vertex_at(&batch.positions, i2);

            let e1 = [v1[0] - v0[0], v1[1] - v0[1], v1[2] - v0[2]];
            let e2 = [v2[0] - v0[0], v2[1] - v0[1], v2[2] - v0[2]];
            let normal = normalize3(cross3(e1, e2));
            let view_vec = [eye[0] - v0[0], eye[1] - v0[1], eye[2] - v0[2]];
            if !cam.wireframe && dot3(normal, view_vec) < -0.05 {
                continue;
            }

            let Some((p0, z0)) = project(v0) else {
                continue;
            };
            let Some((p1, z1)) = project(v1) else {
                continue;
            };
            let Some((p2, z2)) = project(v2) else {
                continue;
            };

            let (pts, len, depth) = if let Some(i3) = quad_d {
                let v3 = vertex_at(&batch.positions, i3);
                let Some((p3, z3)) = project(v3) else {
                    continue;
                };
                ([p0, p1, p3, p2], 4, (z0 + z1 + z2 + z3) * 0.25)
            } else {
                ([p0, p1, p2, p2], 3, (z0 + z1 + z2) / 3.0)
            };

            let ndotl = dot3(normal, light_dir).max(0.0);
            let hemi = (normal[1] * 0.5 + 0.5) * 0.24 + 0.28;
            let shade = (hemi + ndotl * 0.65).clamp(0.22, 1.0);

            let (r, g, b) = if i0 * 3 + 2 < batch.colors.len() {
                (
                    linear_to_srgb(batch.colors[i0 * 3] * shade),
                    linear_to_srgb(batch.colors[i0 * 3 + 1] * shade),
                    linear_to_srgb(batch.colors[i0 * 3 + 2] * shade),
                )
            } else {
                (0.58 * shade, 0.65 * shade, 0.92 * shade)
            };
            let fill: Hsla = gpui::Rgba { r, g, b, a: 1.0 }.into();
            faces.push(ProjectedFace {
                depth,
                pts,
                len,
                fill,
            });
        }
    }

    faces.sort_by(|a, b| b.depth.total_cmp(&a.depth));

    for face in faces {
        let poly = &face.pts[..face.len];
        if !cam.wireframe {
            let mut builder = PathBuilder::fill();
            builder.add_polygon(poly, true);
            if let Ok(path) = builder.build() {
                window.paint_path(path, face.fill);
            }
        }
        if cam.wireframe {
            let mut stroke = PathBuilder::stroke(px(1.1));
            stroke.add_polygon(poly, true);
            if let Ok(path) = stroke.build() {
                window.paint_path(path, cam.wire_color);
            }
        }
    }
}

fn linear_to_srgb(v: f32) -> f32 {
    let c = v.clamp(0.0, 1.0);
    if c <= 0.003_130_8 {
        return c * 12.92;
    }
    1.055 * c.powf(1.0 / 2.4) - 0.055
}

fn paint_segment(
    project: &impl Fn([f32; 3]) -> Option<(Point<Pixels>, f32)>,
    a: [f32; 3],
    b: [f32; 3],
    color: Hsla,
    width: f32,
    window: &mut Window,
) {
    let Some((pa, _)) = project(a) else { return };
    let Some((pb, _)) = project(b) else { return };
    let mut builder = PathBuilder::stroke(px(width));
    builder.move_to(pa);
    builder.line_to(pb);
    if let Ok(path) = builder.build() {
        window.paint_path(path, color);
    }
}

fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn normalize3(v: [f32; 3]) -> [f32; 3] {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len <= 1e-6 {
        return [0.0, 1.0, 0.0];
    }
    [v[0] / len, v[1] / len, v[2] / len]
}

pub(super) fn build_demo_mesh() -> CompiledMesh {
    let sample = json!({
        "resolution": { "width": 16, "height": 16 },
        "elements": [
            { "uuid": "base", "from": [-6, 0, -6], "to": [6, 2, 6], "paint": "#2a3142" },
            { "uuid": "left", "from": [-5, 2, -2], "to": [-1, 12, 2], "paint": "#4f7bff" },
            { "uuid": "right", "from": [1, 2, -2], "to": [5, 12, 2], "paint": "#8a6bff" },
            { "uuid": "core", "from": [-2, 5, -2.5], "to": [2, 9, 2.5], "paint": "#e6edff" },
            { "uuid": "crown", "from": [-3.5, 12, -2], "to": [3.5, 14.5, 2], "paint": "#c9d3ff" }
        ]
    });
    serde_json::from_value::<BbModelInput>(sample).map_or(
        CompiledMesh {
            engine: "rust".to_owned(),
            cube_count: 0,
            triangle_count: 0,
            bounds: quorum_core::threed::CompiledBounds {
                min: [0.0; 3],
                max: [1.0; 3],
                size: [1.0; 3],
                center: [0.5; 3],
            },
            batches: Vec::new(),
        },
        |parsed| compile_bbmodel(&parsed),
    )
}
