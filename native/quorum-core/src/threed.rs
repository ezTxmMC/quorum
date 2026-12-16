use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::f32::consts::PI;

const FACE_ORDER: [&str; 6] = ["east", "west", "up", "down", "south", "north"];
const DEFAULT_COLOR: [f32; 3] = [0.706, 0.706, 0.706];

#[derive(Debug, Deserialize)]
pub struct BbModelInput {
    #[serde(default)]
    pub resolution: Option<BbResolution>,
    #[serde(default)]
    pub elements: Vec<BbElement>,
    #[serde(default)]
    pub outliner: Vec<serde_json::Value>,
    #[serde(default)]
    pub textures: Vec<BbTextureInfo>,
}

#[derive(Debug, Deserialize)]
pub struct BbResolution {
    #[serde(default = "default_res")]
    pub width: f32,
    #[serde(default = "default_res")]
    pub height: f32,
}

fn default_res() -> f32 {
    16.0
}

#[derive(Debug, Deserialize)]
pub struct BbTextureInfo {
    #[serde(default)]
    pub width: Option<f32>,
    #[serde(default)]
    pub height: Option<f32>,
    #[serde(default)]
    pub source: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct BbElement {
    #[serde(default)]
    pub uuid: String,
    #[serde(rename = "type", default)]
    pub kind: Option<String>,
    #[serde(default = "default_true")]
    pub visibility: bool,
    #[serde(default)]
    pub from: [f32; 3],
    #[serde(default = "default_to")]
    pub to: [f32; 3],
    #[serde(default)]
    pub inflate: f32,
    #[serde(default)]
    pub origin: Option<[f32; 3]>,
    #[serde(default)]
    pub rotation: Option<[f32; 3]>,
    #[serde(default)]
    pub faces: BTreeMap<String, BbFaceInput>,
    #[serde(default)]
    pub paint: Option<String>,
    #[serde(rename = "facePaint", default)]
    pub face_paint: BTreeMap<String, String>,
    #[serde(default)]
    pub material: Option<BbMaterialInput>,
}

fn default_true() -> bool {
    true
}

fn default_to() -> [f32; 3] {
    [1.0, 1.0, 1.0]
}

#[derive(Debug, Deserialize)]
pub struct BbFaceInput {
    #[serde(default)]
    pub uv: Option<[f32; 4]>,
    #[serde(default)]
    pub texture: Option<serde_json::Value>,
    #[serde(default)]
    pub rotation: Option<f32>,
}

#[derive(Debug, Deserialize)]
pub struct BbMaterialInput {
    #[serde(default)]
    pub roughness: Option<f32>,
    #[serde(default)]
    pub metalness: Option<f32>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompiledMeshBatch {
    pub texture_index: Option<usize>,
    pub roughness: f32,
    pub metalness: f32,
    pub positions: Vec<f32>,
    pub normals: Vec<f32>,
    pub uvs: Vec<f32>,
    pub colors: Vec<f32>,
    pub indices: Vec<u32>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompiledBounds {
    pub min: [f32; 3],
    pub max: [f32; 3],
    pub size: [f32; 3],
    pub center: [f32; 3],
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompiledMesh {
    pub engine: String,
    pub cube_count: usize,
    pub triangle_count: usize,
    pub bounds: CompiledBounds,
    pub batches: Vec<CompiledMeshBatch>,
}

#[derive(Clone, Copy)]
struct Mat4([f32; 16]);

impl Mat4 {
    fn identity() -> Self {
        Self([
            1.0, 0.0, 0.0, 0.0, //
            0.0, 1.0, 0.0, 0.0, //
            0.0, 0.0, 1.0, 0.0, //
            0.0, 0.0, 0.0, 1.0, //
        ])
    }

    fn translation(x: f32, y: f32, z: f32) -> Self {
        Self([
            1.0, 0.0, 0.0, x, //
            0.0, 1.0, 0.0, y, //
            0.0, 0.0, 1.0, z, //
            0.0, 0.0, 0.0, 1.0, //
        ])
    }

    fn rotation_x(deg: f32) -> Self {
        let r = deg * PI / 180.0;
        let (s, c) = r.sin_cos();
        Self([
            1.0, 0.0, 0.0, 0.0, //
            0.0, c, -s, 0.0, //
            0.0, s, c, 0.0, //
            0.0, 0.0, 0.0, 1.0, //
        ])
    }

    fn rotation_y(deg: f32) -> Self {
        let r = deg * PI / 180.0;
        let (s, c) = r.sin_cos();
        Self([
            c, 0.0, s, 0.0, //
            0.0, 1.0, 0.0, 0.0, //
            -s, 0.0, c, 0.0, //
            0.0, 0.0, 0.0, 1.0, //
        ])
    }

    fn rotation_z(deg: f32) -> Self {
        let r = deg * PI / 180.0;
        let (s, c) = r.sin_cos();
        Self([
            c, -s, 0.0, 0.0, //
            s, c, 0.0, 0.0, //
            0.0, 0.0, 1.0, 0.0, //
            0.0, 0.0, 0.0, 1.0, //
        ])
    }

    /// Blockbench Euler order is XYZ: R = Rz * Ry * Rx applied to local vectors.
    fn euler_xyz(rot: [f32; 3]) -> Self {
        let rx = Self::rotation_x(rot[0]);
        let ry = Self::rotation_y(rot[1]);
        let rz = Self::rotation_z(rot[2]);
        rz.mul(ry).mul(rx)
    }

    fn pivot_rotation(pivot: [f32; 3], rot: [f32; 3]) -> Self {
        if rot[0].abs() < 1e-6 && rot[1].abs() < 1e-6 && rot[2].abs() < 1e-6 {
            return Self::identity();
        }
        Self::translation(pivot[0], pivot[1], pivot[2])
            .mul(Self::euler_xyz(rot))
            .mul(Self::translation(-pivot[0], -pivot[1], -pivot[2]))
    }

    fn mul(self, rhs: Self) -> Self {
        let a = self.0;
        let b = rhs.0;
        let mut out = [0.0f32; 16];
        for row in 0..4 {
            for col in 0..4 {
                out[row * 4 + col] = a[row * 4] * b[col]
                    + a[row * 4 + 1] * b[4 + col]
                    + a[row * 4 + 2] * b[8 + col]
                    + a[row * 4 + 3] * b[12 + col];
            }
        }
        Self(out)
    }

    fn transform_point(self, p: [f32; 3]) -> [f32; 3] {
        let m = self.0;
        [
            m[0] * p[0] + m[1] * p[1] + m[2] * p[2] + m[3],
            m[4] * p[0] + m[5] * p[1] + m[6] * p[2] + m[7],
            m[8] * p[0] + m[9] * p[1] + m[10] * p[2] + m[11],
        ]
    }

    fn transform_normal(self, n: [f32; 3]) -> [f32; 3] {
        let m = self.0;
        let x = m[0] * n[0] + m[1] * n[1] + m[2] * n[2];
        let y = m[4] * n[0] + m[5] * n[1] + m[6] * n[2];
        let z = m[8] * n[0] + m[9] * n[1] + m[10] * n[2];
        let len = (x * x + y * y + z * z).sqrt();
        if len > 1e-6 {
            [x / len, y / len, z / len]
        } else {
            [0.0, 1.0, 0.0]
        }
    }
}

fn parse_vec3(value: Option<&serde_json::Value>) -> [f32; 3] {
    let Some(arr) = value.and_then(|v| v.as_array()) else {
        return [0.0, 0.0, 0.0];
    };
    [
        arr.first().and_then(|v| v.as_f64()).unwrap_or(0.0) as f32,
        arr.get(1).and_then(|v| v.as_f64()).unwrap_or(0.0) as f32,
        arr.get(2).and_then(|v| v.as_f64()).unwrap_or(0.0) as f32,
    ]
}

fn collect_outliner_transforms(
    nodes: &[serde_json::Value],
    parent_mat: Mat4,
    parent_visible: bool,
    cube_transforms: &mut BTreeMap<String, (Mat4, bool)>,
) {
    for node in nodes {
        if let Some(uuid) = node.as_str() {
            cube_transforms.insert(uuid.to_owned(), (parent_mat, parent_visible));
            continue;
        }
        let Some(obj) = node.as_object() else {
            continue;
        };
        let visible = parent_visible
            && obj
                .get("visibility")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
        let origin = parse_vec3(obj.get("origin"));
        let rotation = parse_vec3(obj.get("rotation"));
        let mat = parent_mat.mul(Mat4::pivot_rotation(origin, rotation));
        if let Some(children) = obj.get("children").and_then(|v| v.as_array()) {
            collect_outliner_transforms(children, mat, visible, cube_transforms);
        }
    }
}

fn parse_hex_color(hex: &str) -> [f32; 3] {
    let clean = hex.trim().trim_start_matches('#');
    if clean.len() == 6
        && let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&clean[0..2], 16),
            u8::from_str_radix(&clean[2..4], 16),
            u8::from_str_radix(&clean[4..6], 16),
        )
    {
        return [
            srgb_to_linear(f32::from(r) / 255.0),
            srgb_to_linear(f32::from(g) / 255.0),
            srgb_to_linear(f32::from(b) / 255.0),
        ];
    }
    if clean.len() == 3
        && let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&clean[0..1], 16),
            u8::from_str_radix(&clean[1..2], 16),
            u8::from_str_radix(&clean[2..3], 16),
        )
    {
        return [
            srgb_to_linear(f32::from(r * 17) / 255.0),
            srgb_to_linear(f32::from(g * 17) / 255.0),
            srgb_to_linear(f32::from(b * 17) / 255.0),
        ];
    }
    DEFAULT_COLOR
}

fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn parse_texture_index(value: Option<&serde_json::Value>) -> Option<usize> {
    let val = value?;
    if val.is_null() {
        return None;
    }
    if let Some(n) = val.as_u64() {
        return Some(n as usize);
    }
    if let Some(s) = val.as_str() {
        return s.parse::<usize>().ok();
    }
    None
}

fn face_quad(face: &str, min: [f32; 3], max: [f32; 3]) -> ([[f32; 3]; 4], [f32; 3]) {
    // Vertices ordered (top-left, top-right, bottom-left, bottom-right) with CCW outward winding.
    let [x0, y0, z0] = min;
    let [x1, y1, z1] = max;
    match face {
        "east" => (
            [[x1, y1, z1], [x1, y1, z0], [x1, y0, z1], [x1, y0, z0]],
            [1.0, 0.0, 0.0],
        ),
        "west" => (
            [[x0, y1, z0], [x0, y1, z1], [x0, y0, z0], [x0, y0, z1]],
            [-1.0, 0.0, 0.0],
        ),
        "up" => (
            [[x0, y1, z0], [x1, y1, z0], [x0, y1, z1], [x1, y1, z1]],
            [0.0, 1.0, 0.0],
        ),
        "down" => (
            [[x0, y0, z1], [x1, y0, z1], [x0, y0, z0], [x1, y0, z0]],
            [0.0, -1.0, 0.0],
        ),
        "south" => (
            [[x0, y1, z1], [x1, y1, z1], [x0, y0, z1], [x1, y0, z1]],
            [0.0, 0.0, 1.0],
        ),
        _ => (
            // north (-Z)
            [[x1, y1, z0], [x0, y1, z0], [x1, y0, z0], [x0, y0, z0]],
            [0.0, 0.0, -1.0],
        ),
    }
}

fn rotated_uvs(uv: [f32; 4], tw: f32, th: f32, rotation_deg: f32) -> [[f32; 2]; 4] {
    let u0 = uv[0] / tw.max(1.0);
    let v0 = 1.0 - (uv[1] / th.max(1.0));
    let u1 = uv[2] / tw.max(1.0);
    let v1 = 1.0 - (uv[3] / th.max(1.0));

    // Order: TL, TR, BL, BR
    let tl = [u0, v0];
    let tr = [u1, v0];
    let bl = [u0, v1];
    let br = [u1, v1];

    let steps = ((rotation_deg.round() as i32).rem_euclid(360) / 90) % 4;
    match steps {
        1 => [bl, tl, br, tr],
        2 => [br, bl, tr, tl],
        3 => [tr, br, tl, bl],
        _ => [tl, tr, bl, br],
    }
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct BatchKey {
    texture_index: Option<usize>,
    roughness_q: i32,
    metalness_q: i32,
}

/// Compiles a Blockbench `.bbmodel` into grounded, centered, material-batched WebGL buffers.
pub fn compile_bbmodel(model: &BbModelInput) -> CompiledMesh {
    let mut cube_transforms = BTreeMap::new();
    collect_outliner_transforms(
        &model.outliner,
        Mat4::identity(),
        true,
        &mut cube_transforms,
    );

    let res_w = model.resolution.as_ref().map(|r| r.width).unwrap_or(16.0);
    let res_h = model.resolution.as_ref().map(|r| r.height).unwrap_or(16.0);

    let valid_textures: Vec<bool> = model
        .textures
        .iter()
        .map(|t| {
            t.source
                .as_deref()
                .map(|s| s.starts_with("data:image/"))
                .unwrap_or(false)
        })
        .collect();

    let mut batches: BTreeMap<BatchKey, CompiledMeshBatch> = BTreeMap::new();
    let mut min_bound = [f32::INFINITY; 3];
    let mut max_bound = [f32::NEG_INFINITY; 3];
    let mut cube_count = 0usize;

    for cube in &model.elements {
        if let Some(kind) = cube.kind.as_deref()
            && kind != "cube"
        {
            continue;
        }
        if !cube.visibility {
            continue;
        }
        let (group_mat, group_visible) = cube_transforms
            .get(&cube.uuid)
            .copied()
            .unwrap_or((Mat4::identity(), true));
        if !group_visible {
            continue;
        }

        let inf = cube.inflate;
        let min = [
            cube.from[0].min(cube.to[0]) - inf,
            cube.from[1].min(cube.to[1]) - inf,
            cube.from[2].min(cube.to[2]) - inf,
        ];
        let mut max = [
            cube.from[0].max(cube.to[0]) + inf,
            cube.from[1].max(cube.to[1]) + inf,
            cube.from[2].max(cube.to[2]) + inf,
        ];
        for axis in 0..3 {
            if (max[axis] - min[axis]).abs() < 0.005 {
                max[axis] = min[axis] + 0.005;
            }
        }

        let center = [
            (min[0] + max[0]) * 0.5,
            (min[1] + max[1]) * 0.5,
            (min[2] + max[2]) * 0.5,
        ];
        let pivot = cube.origin.unwrap_or(center);
        let rot = cube.rotation.unwrap_or([0.0, 0.0, 0.0]);
        let world_mat = group_mat.mul(Mat4::pivot_rotation(pivot, rot));

        let roughness = cube
            .material
            .as_ref()
            .and_then(|m| m.roughness)
            .unwrap_or(0.78)
            .clamp(0.05, 1.0);
        let metalness = cube
            .material
            .as_ref()
            .and_then(|m| m.metalness)
            .unwrap_or(0.0)
            .clamp(0.0, 1.0);

        cube_count += 1;

        for face_name in FACE_ORDER {
            let face_data = cube.faces.get(face_name);
            let tex_idx = face_data
                .and_then(|f| parse_texture_index(f.texture.as_ref()))
                .filter(|idx| valid_textures.get(*idx).copied().unwrap_or(false));
            let has_uv = face_data.and_then(|f| f.uv).is_some();
            let effective_tex = if has_uv { tex_idx } else { None };

            let key = BatchKey {
                texture_index: effective_tex,
                roughness_q: (roughness * 100.0).round() as i32,
                metalness_q: (metalness * 100.0).round() as i32,
            };

            let batch = batches.entry(key).or_insert_with(|| CompiledMeshBatch {
                texture_index: effective_tex,
                roughness,
                metalness,
                positions: Vec::new(),
                normals: Vec::new(),
                uvs: Vec::new(),
                colors: Vec::new(),
                indices: Vec::new(),
            });

            let (corners, local_normal) = face_quad(face_name, min, max);
            let normal = world_mat.transform_normal(local_normal);

            let uvs = if let (Some(idx), Some(uv)) = (effective_tex, face_data.and_then(|f| f.uv)) {
                let tex = model.textures.get(idx);
                let tw = tex.and_then(|t| t.width).unwrap_or(res_w);
                let th = tex.and_then(|t| t.height).unwrap_or(res_h);
                let face_rot = face_data.and_then(|f| f.rotation).unwrap_or(0.0);
                rotated_uvs(uv, tw, th, face_rot)
            } else {
                [[0.0, 1.0], [1.0, 1.0], [0.0, 0.0], [1.0, 0.0]]
            };

            let color = if effective_tex.is_some() {
                [1.0, 1.0, 1.0]
            } else {
                let hex = cube
                    .face_paint
                    .get(face_name)
                    .or(cube.paint.as_ref())
                    .map(String::as_str)
                    .unwrap_or("#b4b4b4");
                parse_hex_color(hex)
            };

            let base_idx = (batch.positions.len() / 3) as u32;
            for i in 0..4 {
                let p = world_mat.transform_point(corners[i]);
                for axis in 0..3 {
                    min_bound[axis] = min_bound[axis].min(p[axis]);
                    max_bound[axis] = max_bound[axis].max(p[axis]);
                }
                batch.positions.extend_from_slice(&p);
                batch.normals.extend_from_slice(&normal);
                batch.uvs.extend_from_slice(&uvs[i]);
                batch.colors.extend_from_slice(&color);
            }

            // Two CCW triangles: (TL, BL, TR) and (TR, BL, BR).
            batch.indices.extend_from_slice(&[
                base_idx,
                base_idx + 2,
                base_idx + 1,
                base_idx + 1,
                base_idx + 2,
                base_idx + 3,
            ]);
        }
    }

    if cube_count == 0 || !min_bound[0].is_finite() {
        return CompiledMesh {
            engine: "rust".to_owned(),
            cube_count: 0,
            triangle_count: 0,
            bounds: CompiledBounds {
                min: [0.0, 0.0, 0.0],
                max: [0.0, 0.0, 0.0],
                size: [16.0, 16.0, 16.0],
                center: [0.0, 8.0, 0.0],
            },
            batches: Vec::new(),
        };
    }

    // Center horizontally (X/Z = 0) and rest cleanly on the ground plane (min.y = 0).
    let offset = [
        (min_bound[0] + max_bound[0]) * 0.5,
        min_bound[1],
        (min_bound[2] + max_bound[2]) * 0.5,
    ];

    let mut triangle_count = 0usize;
    let mut out_batches = Vec::with_capacity(batches.len());
    for (_, mut batch) in batches {
        for chunk in batch.positions.as_chunks_mut::<3>().0 {
            chunk[0] -= offset[0];
            chunk[1] -= offset[1];
            chunk[2] -= offset[2];
        }
        triangle_count += batch.indices.len() / 3;
        out_batches.push(batch);
    }

    let size = [
        (max_bound[0] - min_bound[0]).max(0.01),
        (max_bound[1] - min_bound[1]).max(0.01),
        (max_bound[2] - min_bound[2]).max(0.01),
    ];
    let norm_min = [-size[0] * 0.5, 0.0, -size[2] * 0.5];
    let norm_max = [size[0] * 0.5, size[1], size[2] * 0.5];

    CompiledMesh {
        engine: "rust".to_owned(),
        cube_count,
        triangle_count,
        bounds: CompiledBounds {
            min: norm_min,
            max: norm_max,
            size,
            center: [0.0, size[1] * 0.5, 0.0],
        },
        batches: out_batches,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn centers_horizontally_and_grounds_model_on_y_zero() {
        let model: BbModelInput = serde_json::from_value(json!({
            "resolution": { "width": 16, "height": 16 },
            "elements": [
                {
                    "uuid": "c1",
                    "from": [10, 4, 20],
                    "to": [14, 12, 24],
                    "paint": "#4f7bff"
                },
                {
                    "uuid": "c2",
                    "from": [14, 4, 20],
                    "to": [18, 8, 24],
                    "paint": "#8a6bff"
                }
            ],
            "outliner": ["c1", "c2"],
            "textures": []
        }))
        .expect("parse bbmodel");

        let compiled = compile_bbmodel(&model);
        assert_eq!(compiled.engine, "rust");
        assert_eq!(compiled.cube_count, 2);
        assert_eq!(compiled.triangle_count, 24);
        assert_eq!(
            compiled.batches.len(),
            1,
            "untextured cubes share one batch"
        );
        assert!((compiled.bounds.min[1]).abs() < 1e-4, "grounded at y=0");
        assert!((compiled.bounds.center[0]).abs() < 1e-4, "centered on X");
        assert!((compiled.bounds.center[2]).abs() < 1e-4, "centered on Z");
        assert!((compiled.bounds.size[0] - 8.0).abs() < 1e-4);
        assert!((compiled.bounds.size[1] - 8.0).abs() < 1e-4);
    }

    #[test]
    fn applies_group_rotation_and_skips_hidden_cubes() {
        let model: BbModelInput = serde_json::from_value(json!({
            "elements": [
                { "uuid": "vis", "from": [0, 0, 0], "to": [2, 6, 2] },
                { "uuid": "hid", "visibility": false, "from": [0, 0, 0], "to": [50, 50, 50] }
            ],
            "outliner": [
                {
                    "uuid": "g1",
                    "origin": [1, 0, 1],
                    "rotation": [0, 0, 90],
                    "children": ["vis"]
                },
                "hid"
            ],
            "textures": []
        }))
        .expect("parse bbmodel");

        let compiled = compile_bbmodel(&model);
        assert_eq!(compiled.cube_count, 1);
        // Rotated 90 deg around Z: original height 6 becomes X width 6, original width 2 becomes height 2.
        assert!((compiled.bounds.size[0] - 6.0).abs() < 1e-3);
        assert!((compiled.bounds.size[1] - 2.0).abs() < 1e-3);
    }
}
