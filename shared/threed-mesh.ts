import type { BbCube, BbFace, BbGroup, BbModel } from './bbmodel';

export interface CompiledMeshBatch {
  textureIndex: number | null;
  roughness: number;
  metalness: number;
  positions: number[];
  normals: number[];
  uvs: number[];
  colors: number[];
  indices: number[];
}

export interface CompiledBounds {
  min: [number, number, number];
  max: [number, number, number];
  size: [number, number, number];
  center: [number, number, number];
}

export interface CompiledMesh {
  engine: 'rust' | 'js';
  cubeCount: number;
  triangleCount: number;
  bounds: CompiledBounds;
  batches: CompiledMeshBatch[];
}

const FACE_ORDER: BbFace[] = ['east', 'west', 'up', 'down', 'south', 'north'];
const DEG_TO_RAD = Math.PI / 180;

type Mat4 = Float32Array;

function matIdentity(): Mat4 {
  const m = new Float32Array(16);
  m[0] = 1; m[5] = 1; m[10] = 1; m[15] = 1;
  return m;
}

function matMul(a: Mat4, b: Mat4): Mat4 {
  const out = new Float32Array(16);
  for (let row = 0; row < 4; row++) {
    for (let col = 0; col < 4; col++) {
      out[row * 4 + col] = a[row * 4] * b[col]
        + a[row * 4 + 1] * b[4 + col]
        + a[row * 4 + 2] * b[8 + col]
        + a[row * 4 + 3] * b[12 + col];
    }
  }
  return out;
}

function matTranslate(x: number, y: number, z: number): Mat4 {
  const m = matIdentity();
  m[3] = x; m[7] = y; m[11] = z;
  return m;
}

function matPivotRotation(pivot: [number, number, number], rot: [number, number, number]): Mat4 {
  if (Math.abs(rot[0]) < 1e-6 && Math.abs(rot[1]) < 1e-6 && Math.abs(rot[2]) < 1e-6) {
    return matIdentity();
  }
  const rx = matIdentity();
  const sx = Math.sin(rot[0] * DEG_TO_RAD), cx = Math.cos(rot[0] * DEG_TO_RAD);
  rx[5] = cx; rx[6] = -sx; rx[9] = sx; rx[10] = cx;

  const ry = matIdentity();
  const sy = Math.sin(rot[1] * DEG_TO_RAD), cy = Math.cos(rot[1] * DEG_TO_RAD);
  ry[0] = cy; ry[2] = sy; ry[8] = -sy; ry[10] = cy;

  const rz = matIdentity();
  const sz = Math.sin(rot[2] * DEG_TO_RAD), cz = Math.cos(rot[2] * DEG_TO_RAD);
  rz[0] = cz; rz[1] = -sz; rz[4] = sz; rz[5] = cz;

  return matMul(
    matMul(matTranslate(pivot[0], pivot[1], pivot[2]), matMul(matMul(rz, ry), rx)),
    matTranslate(-pivot[0], -pivot[1], -pivot[2]),
  );
}

function transformPoint(m: Mat4, p: [number, number, number]): [number, number, number] {
  return [
    m[0] * p[0] + m[1] * p[1] + m[2] * p[2] + m[3],
    m[4] * p[0] + m[5] * p[1] + m[6] * p[2] + m[7],
    m[8] * p[0] + m[9] * p[1] + m[10] * p[2] + m[11],
  ];
}

function transformNormal(m: Mat4, n: [number, number, number]): [number, number, number] {
  const x = m[0] * n[0] + m[1] * n[1] + m[2] * n[2];
  const y = m[4] * n[0] + m[5] * n[1] + m[6] * n[2];
  const z = m[8] * n[0] + m[9] * n[1] + m[10] * n[2];
  const len = Math.hypot(x, y, z);
  return len > 1e-6 ? [x / len, y / len, z / len] : [0, 1, 0];
}

function srgbToLinear(c: number): number {
  return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
}

function parseHexColor(hex: string): [number, number, number] {
  const clean = hex.trim().replace(/^#/, '');
  if (clean.length === 6) {
    const r = Number.parseInt(clean.slice(0, 2), 16);
    const g = Number.parseInt(clean.slice(2, 4), 16);
    const b = Number.parseInt(clean.slice(4, 6), 16);
    if (!Number.isNaN(r) && !Number.isNaN(g) && !Number.isNaN(b)) {
      return [srgbToLinear(r / 255), srgbToLinear(g / 255), srgbToLinear(b / 255)];
    }
  }
  return [0.706, 0.706, 0.706];
}

function faceQuad(face: BbFace, min: [number, number, number], max: [number, number, number]): { corners: [number, number, number][]; normal: [number, number, number] } {
  const [x0, y0, z0] = min;
  const [x1, y1, z1] = max;
  switch (face) {
    case 'east': return { corners: [[x1, y1, z1], [x1, y1, z0], [x1, y0, z1], [x1, y0, z0]], normal: [1, 0, 0] };
    case 'west': return { corners: [[x0, y1, z0], [x0, y1, z1], [x0, y0, z0], [x0, y0, z1]], normal: [-1, 0, 0] };
    case 'up': return { corners: [[x0, y1, z0], [x1, y1, z0], [x0, y1, z1], [x1, y1, z1]], normal: [0, 1, 0] };
    case 'down': return { corners: [[x0, y0, z1], [x1, y0, z1], [x0, y0, z0], [x1, y0, z0]], normal: [0, -1, 0] };
    case 'south': return { corners: [[x0, y1, z1], [x1, y1, z1], [x0, y0, z1], [x1, y0, z1]], normal: [0, 0, 1] };
    case 'north': return { corners: [[x1, y1, z0], [x0, y1, z0], [x1, y0, z0], [x0, y0, z0]], normal: [0, 0, -1] };
  }
}

function rotatedUvs(uv: [number, number, number, number], tw: number, th: number, rotation = 0): [number, number][] {
  const u0 = uv[0] / Math.max(1, tw);
  const v0 = 1 - uv[1] / Math.max(1, th);
  const u1 = uv[2] / Math.max(1, tw);
  const v1 = 1 - uv[3] / Math.max(1, th);
  const tl: [number, number] = [u0, v0];
  const tr: [number, number] = [u1, v0];
  const bl: [number, number] = [u0, v1];
  const br: [number, number] = [u1, v1];
  const steps = (((Math.round(rotation) % 360) + 360) % 360 / 90) | 0;
  if (steps === 1) return [bl, tl, br, tr];
  if (steps === 2) return [br, bl, tr, tl];
  if (steps === 3) return [tr, br, tl, bl];
  return [tl, tr, bl, br];
}

/** Fallback-Compiler mit identischer Blockbench-Ausrichtung & Batching, falls das Rust-Binary noch nicht vorliegt. */
export function compileModelFallback(model: BbModel): CompiledMesh {
  const transforms = new Map<string, { mat: Mat4; visible: boolean }>();
  const walk = (nodes: (BbGroup | string)[], parentMat: Mat4, parentVis: boolean) => {
    for (const node of nodes) {
      if (typeof node === 'string') {
        transforms.set(node, { mat: parentMat, visible: parentVis });
        continue;
      }
      const vis = parentVis && node.visibility !== false;
      const mat = matMul(parentMat, matPivotRotation(node.origin ?? [0, 0, 0], node.rotation ?? [0, 0, 0]));
      walk(node.children ?? [], mat, vis);
    }
  };
  walk(model.outliner ?? [], matIdentity(), true);

  const resW = model.resolution?.width || 16;
  const resH = model.resolution?.height || 16;
  const validTex = (model.textures ?? []).map((tex) => Boolean(tex?.source?.startsWith('data:image/')));
  const batches = new Map<string, CompiledMeshBatch>();
  const minB: [number, number, number] = [Infinity, Infinity, Infinity];
  const maxB: [number, number, number] = [-Infinity, -Infinity, -Infinity];
  let cubeCount = 0;

  for (const cube of (model.elements ?? []) as BbCube[]) {
    if (!cube || (cube.type && cube.type !== 'cube') || cube.visibility === false) {
      continue;
    }
    const entry = transforms.get(cube.uuid) ?? { mat: matIdentity(), visible: true };
    if (!entry.visible) {
      continue;
    }
    const inf = cube.inflate ?? 0;
    const min: [number, number, number] = [
      Math.min(cube.from[0], cube.to[0]) - inf,
      Math.min(cube.from[1], cube.to[1]) - inf,
      Math.min(cube.from[2], cube.to[2]) - inf,
    ];
    const max: [number, number, number] = [
      Math.max(cube.from[0], cube.to[0]) + inf,
      Math.max(cube.from[1], cube.to[1]) + inf,
      Math.max(cube.from[2], cube.to[2]) + inf,
    ];
    for (let a = 0; a < 3; a++) {
      if (max[a] - min[a] < 0.005) max[a] = min[a] + 0.005;
    }
    const pivot: [number, number, number] = cube.origin ?? [(min[0] + max[0]) * 0.5, (min[1] + max[1]) * 0.5, (min[2] + max[2]) * 0.5];
    const worldMat = matMul(entry.mat, matPivotRotation(pivot, cube.rotation ?? [0, 0, 0]));
    const roughness = Math.min(1, Math.max(0.05, cube.material?.roughness ?? 0.78));
    const metalness = Math.min(1, Math.max(0, cube.material?.metalness ?? 0));
    cubeCount += 1;

    for (const faceName of FACE_ORDER) {
      const faceData = cube.faces?.[faceName];
      const rawIdx = faceData?.texture !== undefined && faceData.texture !== null ? Number(faceData.texture) : -1;
      const effectiveTex = faceData?.uv && rawIdx >= 0 && validTex[rawIdx] ? rawIdx : null;
      const key = `${effectiveTex ?? 'c'}:${Math.round(roughness * 100)}:${Math.round(metalness * 100)}`;
      let batch = batches.get(key);
      if (!batch) {
        batch = { textureIndex: effectiveTex, roughness, metalness, positions: [], normals: [], uvs: [], colors: [], indices: [] };
        batches.set(key, batch);
      }

      const { corners, normal: localNormal } = faceQuad(faceName, min, max);
      const normal = transformNormal(worldMat, localNormal);
      const uvs = effectiveTex !== null && faceData?.uv
        ? rotatedUvs(faceData.uv, model.textures[effectiveTex]?.width || resW, model.textures[effectiveTex]?.height || resH, faceData.rotation ?? 0)
        : [[0, 1], [1, 1], [0, 0], [1, 0]];
      const color: [number, number, number] = effectiveTex !== null
        ? [1, 1, 1]
        : parseHexColor(cube.facePaint?.[faceName] ?? cube.paint ?? '#b4b4b4');

      const base = batch.positions.length / 3;
      for (let i = 0; i < 4; i++) {
        const p = transformPoint(worldMat, corners[i]);
        for (let a = 0; a < 3; a++) {
          if (p[a] < minB[a]) minB[a] = p[a];
          if (p[a] > maxB[a]) maxB[a] = p[a];
        }
        batch.positions.push(p[0], p[1], p[2]);
        batch.normals.push(normal[0], normal[1], normal[2]);
        batch.uvs.push(uvs[i][0], uvs[i][1]);
        batch.colors.push(color[0], color[1], color[2]);
      }
      batch.indices.push(base, base + 2, base + 1, base + 1, base + 2, base + 3);
    }
  }

  if (cubeCount === 0 || !Number.isFinite(minB[0])) {
    return {
      engine: 'js',
      cubeCount: 0,
      triangleCount: 0,
      bounds: { min: [0, 0, 0], max: [0, 0, 0], size: [16, 16, 16], center: [0, 8, 0] },
      batches: [],
    };
  }

  const offset: [number, number, number] = [(minB[0] + maxB[0]) * 0.5, minB[1], (minB[2] + maxB[2]) * 0.5];
  let triangleCount = 0;
  const outBatches: CompiledMeshBatch[] = [];
  for (const batch of batches.values()) {
    for (let i = 0; i < batch.positions.length; i += 3) {
      batch.positions[i] -= offset[0];
      batch.positions[i + 1] -= offset[1];
      batch.positions[i + 2] -= offset[2];
    }
    triangleCount += batch.indices.length / 3;
    outBatches.push(batch);
  }
  const size: [number, number, number] = [
    Math.max(0.01, maxB[0] - minB[0]),
    Math.max(0.01, maxB[1] - minB[1]),
    Math.max(0.01, maxB[2] - minB[2]),
  ];
  return {
    engine: 'js',
    cubeCount,
    triangleCount,
    bounds: {
      min: [-size[0] * 0.5, 0, -size[2] * 0.5],
      max: [size[0] * 0.5, size[1], size[2] * 0.5],
      size,
      center: [0, size[1] * 0.5, 0],
    },
    batches: outBatches,
  };
}
