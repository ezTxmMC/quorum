import { memo, useCallback, useEffect, useRef, useState } from 'react';
import * as THREE from 'three';
import { OrbitControls } from 'three/examples/jsm/controls/OrbitControls.js';
import type { BbModel } from '@shared/bbmodel';
import { compileModelFallback, type CompiledMesh } from '@shared/threed-mesh';
import { hub } from '@/lib/api';
import { t } from '@/lib/i18n';
import { Icon } from '@/lib/icons';
import { useHub } from '@/lib/store';
import { cx } from './ui';

type CameraPreset = 'iso' | 'front' | 'back' | 'left' | 'right' | 'top';

export interface ModelViewer3DProps {
  model: BbModel;
  renderUrl?: string | null;
  className?: string;
  /** Nimmt die Höhe des Elternelements ein statt der festen Vorschauhöhe. */
  fill?: boolean;
  onOpenBlockbench?: () => void;
}

const CAMERA_PRESETS: { id: CameraPreset; label: string }[] = [
  { id: 'iso', label: 'Iso' },
  { id: 'front', label: 'Vorne' },
  { id: 'right', label: 'Seite' },
  { id: 'top', label: 'Oben' },
];

/** Beweglicher & zoombarer Render-Viewport für Blender/PNG-Renderings. */
function MovableRenderViewport({ renderUrl, alt }: { renderUrl: string; alt: string }) {
  const [zoom, setZoom] = useState(1);
  const [offset, setOffset] = useState({ x: 0, y: 0 });
  const [dragging, setDragging] = useState(false);
  const dragStart = useRef<{ x: number; y: number; ox: number; oy: number } | null>(null);

  useEffect(() => {
    setZoom(1);
    setOffset({ x: 0, y: 0 });
  }, [renderUrl]);

  const reset = () => {
    setZoom(1);
    setOffset({ x: 0, y: 0 });
  };

  const clampZoom = (next: number) => Math.min(6, Math.max(0.4, Number(next.toFixed(2))));

  const onWheel = (event: React.WheelEvent<HTMLDivElement>) => {
    event.preventDefault();
    const factor = event.deltaY < 0 ? 1.12 : 0.89;
    setZoom((prev) => clampZoom(prev * factor));
  };

  const onPointerDown = (event: React.PointerEvent<HTMLDivElement>) => {
    if (event.button !== 0 && event.button !== 1) {
      return;
    }
    event.currentTarget.setPointerCapture(event.pointerId);
    setDragging(true);
    dragStart.current = { x: event.clientX, y: event.clientY, ox: offset.x, oy: offset.y };
  };

  const onPointerMove = (event: React.PointerEvent<HTMLDivElement>) => {
    const start = dragStart.current;
    if (!start) {
      return;
    }
    setOffset({
      x: start.ox + (event.clientX - start.x),
      y: start.oy + (event.clientY - start.y),
    });
  };

  const onPointerUp = (event: React.PointerEvent<HTMLDivElement>) => {
    if (dragStart.current) {
      dragStart.current = null;
      setDragging(false);
      if (event.currentTarget.hasPointerCapture(event.pointerId)) {
        event.currentTarget.releasePointerCapture(event.pointerId);
      }
    }
  };

  return (
    <div
      className={cx(
        'relative flex h-full w-full items-center justify-center overflow-hidden select-none',
        dragging ? 'cursor-grabbing' : 'cursor-grab',
      )}
      onWheel={onWheel}
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={onPointerUp}
      onPointerCancel={onPointerUp}
      onDoubleClick={reset}
    >
      <img
        src={renderUrl}
        alt={alt}
        draggable={false}
        className="max-h-full max-w-full rounded-sm object-contain will-change-transform"
        style={{
          transform: `translate3d(${offset.x}px, ${offset.y}px, 0) scale(${zoom})`,
          transition: dragging ? 'none' : 'transform 120ms ease-out',
        }}
      />
      <div
        className="absolute right-2 bottom-2 flex items-center gap-1 rounded-lumen-sm border border-edge bg-base/80 px-1.5 py-1 text-[11px] backdrop-blur-xs"
        onPointerDown={(event) => event.stopPropagation()}
      >
        <button type="button" className="icon-btn !size-6" title={t('Verkleinern')} onClick={() => setZoom((z) => clampZoom(z / 1.25))}>
          <Icon name="lucide:minus" size={12} />
        </button>
        <span className="min-w-10 text-center font-mono text-[10.5px] text-muted">{Math.round(zoom * 100)}%</span>
        <button type="button" className="icon-btn !size-6" title={t('Vergrößern')} onClick={() => setZoom((z) => clampZoom(z * 1.25))}>
          <Icon name="lucide:plus" size={12} />
        </button>
        <button type="button" className="icon-btn !size-6" title={t('Ansicht zentrieren')} onClick={reset}>
          <Icon name="lucide:focus" size={12} />
        </button>
      </div>
      <div className="pointer-events-none absolute bottom-2 left-2 rounded-xs bg-base/70 px-1.5 py-0.5 font-mono text-[9.5px] text-subtle">
        {t('Ziehen: Verschieben · Rad: Zoom · Doppelklick: Reset')}
      </div>
    </div>
  );
}

export const ModelViewer3D = memo(function ModelViewer3D({ model, renderUrl, className, fill, onOpenBlockbench }: ModelViewer3DProps) {
  const containerRef = useRef<HTMLDivElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const controlsRef = useRef<OrbitControls | null>(null);
  const cameraRef = useRef<THREE.PerspectiveCamera | null>(null);
  const meshRootRef = useRef<THREE.Group | null>(null);
  const gridRef = useRef<THREE.GridHelper | null>(null);
  const axesRef = useRef<THREE.AxesHelper | null>(null);
  const materialsRef = useRef<THREE.MeshStandardMaterial[]>([]);
  const meshDisposablesRef = useRef<{ dispose: () => void }[]>([]);
  const boundsRef = useRef<CompiledMesh['bounds']>({
    min: [0, 0, 0],
    max: [0, 0, 0],
    size: [16, 16, 16],
    center: [0, 8, 0],
  });
  const scheduleRenderRef = useRef<(() => void) | null>(null);
  const autoRotateRef = useRef(false);
  const showGridRef = useRef(true);
  const wireframeRef = useRef(false);
  const hardwareAcceleration = useHub((s) => s.data.settings.hardwareAcceleration !== false);

  const [compiled, setCompiled] = useState<CompiledMesh>(() => compileModelFallback(model));
  const [mouseMode, setMouseMode] = useState<'orbit' | 'pan'>('orbit');
  const [viewMode, setViewMode] = useState<'3d' | 'image'>('3d');
  const [autoRotate, setAutoRotate] = useState(false);
  const [showGrid, setShowGrid] = useState(true);
  const [wireframe, setWireframe] = useState(false);

  autoRotateRef.current = autoRotate;
  showGridRef.current = showGrid;
  wireframeRef.current = wireframe;

  // Kompiliere das Modell in der nativen Rust-3D-Engine (mit sofortigem lokalem Fallback für ersten Frame).
  useEffect(() => {
    let active = true;
    setCompiled(compileModelFallback(model));
    void hub.threedCompile(model)
      .then((next) => {
        if (active && next) {
          setCompiled(next);
        }
      })
      .catch(() => undefined);
    return () => { active = false; };
  }, [model]);

  const applyCameraPreset = useCallback((preset: CameraPreset) => {
    const camera = cameraRef.current;
    const controls = controlsRef.current;
    if (!camera || !controls) {
      return;
    }
    const { center, size } = boundsRef.current;
    const maxDim = Math.max(size[0], size[1], size[2], 6);
    const dist = maxDim * 1.65;
    const cx = center[0];
    const cy = center[1];
    const cz = center[2];

    // Blockbench Front ist +Z (Süden); Modell steht zentriert auf Y = 0.
    if (preset === 'front') {
      camera.position.set(cx, cy + maxDim * 0.08, cz + dist);
    } else if (preset === 'back') {
      camera.position.set(cx, cy + maxDim * 0.08, cz - dist);
    } else if (preset === 'left') {
      camera.position.set(cx - dist, cy + maxDim * 0.08, cz);
    } else if (preset === 'right') {
      camera.position.set(cx + dist, cy + maxDim * 0.08, cz);
    } else if (preset === 'top') {
      camera.position.set(cx, cy + dist * 1.15, cz + 0.01);
    } else {
      camera.position.set(cx + dist * 0.78, cy + dist * 0.56, cz + dist * 0.92);
    }
    controls.target.set(cx, cy, cz);
    camera.lookAt(cx, cy, cz);
    controls.update();
    scheduleRenderRef.current?.();
  }, []);

  // Sync mouseMode to controls
  useEffect(() => {
    const controls = controlsRef.current;
    if (!controls) {
      return;
    }
    controls.mouseButtons = mouseMode === 'orbit'
      ? { LEFT: THREE.MOUSE.ROTATE, MIDDLE: THREE.MOUSE.DOLLY, RIGHT: THREE.MOUSE.PAN }
      : { LEFT: THREE.MOUSE.PAN, MIDDLE: THREE.MOUSE.DOLLY, RIGHT: THREE.MOUSE.ROTATE };
  }, [mouseMode]);

  useEffect(() => {
    if (!controlsRef.current) {
      return;
    }
    controlsRef.current.autoRotate = autoRotate;
    controlsRef.current.autoRotateSpeed = 1.8;
    if (autoRotate) {
      scheduleRenderRef.current?.();
    }
  }, [autoRotate]);

  useEffect(() => {
    if (gridRef.current) {
      gridRef.current.visible = showGrid;
    }
    if (axesRef.current) {
      axesRef.current.visible = showGrid;
    }
    scheduleRenderRef.current?.();
  }, [showGrid]);

  useEffect(() => {
    for (const material of materialsRef.current) {
      material.wireframe = wireframe;
    }
    scheduleRenderRef.current?.();
  }, [wireframe]);

  // Persistenter WebGL-Kontext (wird bei Modell-Updates NICHT neu aufgebaut!)
  useEffect(() => {
    if (viewMode !== '3d') {
      return;
    }
    const container = containerRef.current;
    const canvas = canvasRef.current;
    if (!container || !canvas) {
      return;
    }

    const width = container.clientWidth || 380;
    const height = container.clientHeight || 300;

    const renderer = new THREE.WebGLRenderer({
      canvas,
      antialias: hardwareAcceleration,
      alpha: true,
      powerPreference: hardwareAcceleration ? 'high-performance' : 'low-power',
    });
    renderer.setPixelRatio(Math.min(window.devicePixelRatio, 2));
    renderer.setSize(width, height, false);
    renderer.toneMapping = THREE.ACESFilmicToneMapping;
    renderer.toneMappingExposure = 1.08;

    const scene = new THREE.Scene();
    const camera = new THREE.PerspectiveCamera(42, width / Math.max(1, height), 0.1, 2000);
    cameraRef.current = camera;

    const controls = new OrbitControls(camera, canvas);
    controls.enableDamping = true;
    controls.dampingFactor = 0.08;
    controls.enableZoom = true;
    controls.enablePan = true;
    controls.screenSpacePanning = true;
    controls.autoRotate = autoRotateRef.current;
    controls.autoRotateSpeed = 1.8;
    controls.mouseButtons = mouseMode === 'orbit'
      ? { LEFT: THREE.MOUSE.ROTATE, MIDDLE: THREE.MOUSE.DOLLY, RIGHT: THREE.MOUSE.PAN }
      : { LEFT: THREE.MOUSE.PAN, MIDDLE: THREE.MOUSE.DOLLY, RIGHT: THREE.MOUSE.ROTATE };
    controlsRef.current = controls;

    // Studio-Beleuchtung: weiches Himmelslicht + Key-Light von vorne rechts + kühles Rim-Light.
    const hemiLight = new THREE.HemisphereLight(0xf8fafc, 0x334155, 0.95);
    scene.add(hemiLight);

    const keyLight = new THREE.DirectionalLight(0xffffff, 1.15);
    keyLight.position.set(24, 38, 28);
    scene.add(keyLight);

    const rimLight = new THREE.DirectionalLight(0x93c5fd, 0.45);
    rimLight.position.set(-22, 16, -24);
    scene.add(rimLight);

    const meshRoot = new THREE.Group();
    meshRoot.name = 'CompiledModelRoot';
    scene.add(meshRoot);
    meshRootRef.current = meshRoot;

    const grid = new THREE.GridHelper(32, 16, 0x64748b, 0x2a3344);
    grid.position.set(0, -0.002, 0);
    grid.visible = showGridRef.current;
    scene.add(grid);
    gridRef.current = grid;

    const axes = new THREE.AxesHelper(6);
    axes.position.set(0, 0.01, 0);
    axes.visible = showGridRef.current;
    scene.add(axes);
    axesRef.current = axes;

    let animId = 0;
    let disposed = false;
    let interacting = false;
    let dampingFrames = 0;

    const renderFrame = () => {
      animId = 0;
      if (disposed || document.visibilityState === 'hidden') {
        return;
      }
      const changed = controls.update();
      renderer.render(scene, camera);
      if (autoRotateRef.current || interacting || changed || dampingFrames > 0) {
        if (dampingFrames > 0) {
          dampingFrames -= 1;
        }
        animId = requestAnimationFrame(renderFrame);
      }
    };

    const scheduleRender = () => {
      if (disposed || animId || document.visibilityState === 'hidden') {
        return;
      }
      animId = requestAnimationFrame(renderFrame);
    };
    scheduleRenderRef.current = scheduleRender;

    const onControlStart = () => { interacting = true; scheduleRender(); };
    const onControlEnd = () => { interacting = false; dampingFrames = 45; scheduleRender(); };
    const onControlChange = () => { scheduleRender(); };
    controls.addEventListener('start', onControlStart);
    controls.addEventListener('end', onControlEnd);
    controls.addEventListener('change', onControlChange);

    const onVisibility = () => {
      if (document.visibilityState === 'visible') {
        scheduleRender();
      }
    };
    document.addEventListener('visibilitychange', onVisibility);

    const onContextLost = (event: Event) => {
      event.preventDefault();
      if (animId) {
        cancelAnimationFrame(animId);
        animId = 0;
      }
    };
    const onContextRestored = () => { scheduleRender(); };
    canvas.addEventListener('webglcontextlost', onContextLost);
    canvas.addEventListener('webglcontextrestored', onContextRestored);

    const resizeObserver = new ResizeObserver((entries) => {
      for (const entry of entries) {
        const w = entry.contentRect.width;
        const h = entry.contentRect.height;
        if (w > 0 && h > 0) {
          camera.aspect = w / h;
          camera.updateProjectionMatrix();
          renderer.setSize(w, h, false);
          scheduleRender();
        }
      }
    });
    resizeObserver.observe(container);

    scheduleRender();

    return () => {
      disposed = true;
      if (animId) {
        cancelAnimationFrame(animId);
      }
      scheduleRenderRef.current = null;
      cameraRef.current = null;
      controlsRef.current = null;
      meshRootRef.current = null;
      gridRef.current = null;
      axesRef.current = null;
      materialsRef.current = [];
      for (const item of meshDisposablesRef.current) {
        item.dispose();
      }
      meshDisposablesRef.current = [];
      controls.removeEventListener('start', onControlStart);
      controls.removeEventListener('end', onControlEnd);
      controls.removeEventListener('change', onControlChange);
      document.removeEventListener('visibilitychange', onVisibility);
      canvas.removeEventListener('webglcontextlost', onContextLost);
      canvas.removeEventListener('webglcontextrestored', onContextRestored);
      resizeObserver.disconnect();
      grid.geometry.dispose();
      (grid.material as THREE.Material).dispose();
      axes.geometry.dispose();
      (axes.material as THREE.Material).dispose();
      controls.dispose();
      renderer.dispose();
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [viewMode, hardwareAcceleration]);

  // Aktualisiere nur die gebatchten BufferGeometries (1–2 Draw Calls!) im laufenden WebGL-Kontext.
  useEffect(() => {
    if (viewMode !== '3d') {
      return;
    }
    const meshRoot = meshRootRef.current;
    if (!meshRoot) {
      return;
    }

    // Alte Meshes sauber freigeben.
    meshRoot.clear();
    for (const item of meshDisposablesRef.current) {
      item.dispose();
    }
    meshDisposablesRef.current = [];
    const nextMaterials: THREE.MeshStandardMaterial[] = [];
    const nextDisposables: { dispose: () => void }[] = [];

    const textures = new Map<number, THREE.Texture>();
    (model.textures ?? []).forEach((info, idx) => {
      if (!info?.source?.startsWith('data:image/')) {
        return;
      }
      const img = new Image();
      img.src = info.source;
      const tex = new THREE.Texture(img);
      img.onload = () => {
        tex.needsUpdate = true;
        scheduleRenderRef.current?.();
      };
      tex.colorSpace = THREE.SRGBColorSpace;
      tex.magFilter = THREE.NearestFilter;
      tex.minFilter = THREE.NearestFilter;
      tex.generateMipmaps = false;
      textures.set(idx, tex);
      nextDisposables.push(tex);
    });

    for (const batch of compiled.batches) {
      if (batch.indices.length === 0) {
        continue;
      }
      const geometry = new THREE.BufferGeometry();
      geometry.setAttribute('position', new THREE.Float32BufferAttribute(batch.positions, 3));
      geometry.setAttribute('normal', new THREE.Float32BufferAttribute(batch.normals, 3));
      geometry.setAttribute('uv', new THREE.Float32BufferAttribute(batch.uvs, 2));
      geometry.setAttribute('color', new THREE.Float32BufferAttribute(batch.colors, 3));
      geometry.setIndex(batch.indices);
      nextDisposables.push(geometry);

      const tex = batch.textureIndex !== null ? (textures.get(batch.textureIndex) ?? null) : null;
      const material = new THREE.MeshStandardMaterial({
        map: tex,
        vertexColors: tex === null,
        roughness: batch.roughness,
        metalness: batch.metalness,
        wireframe: wireframeRef.current,
        alphaTest: tex ? 0.1 : 0,
        transparent: Boolean(tex),
      });
      nextMaterials.push(material);
      nextDisposables.push(material);

      const mesh = new THREE.Mesh(geometry, material);
      meshRoot.add(mesh);
    }

    materialsRef.current = nextMaterials;
    meshDisposablesRef.current = nextDisposables;
    boundsRef.current = compiled.bounds;

    // Gittergröße an das ausgerichtete Modell anpassen (Boden bleibt exakt Y = 0).
    const maxDim = Math.max(compiled.bounds.size[0], compiled.bounds.size[1], compiled.bounds.size[2], 6);
    if (gridRef.current) {
      const scale = Math.max(1, Math.ceil((maxDim * 1.8) / 32));
      gridRef.current.scale.set(scale, 1, scale);
    }
    if (axesRef.current) {
      const axisScale = Math.max(0.5, maxDim * 0.25) / 6;
      axesRef.current.scale.set(axisScale, axisScale, axisScale);
    }

    applyCameraPreset('iso');
  }, [compiled, model.textures, viewMode, applyCameraPreset]);

  return (
    <div className={cx('group/threed relative flex flex-col overflow-hidden rounded-lumen border border-edge bg-surface shadow-xs', fill && 'h-full min-h-[260px]', className)}>
      {/* Top Toolbar */}
      <div className="flex flex-wrap items-center justify-between gap-1.5 border-b border-edge/60 bg-surface/80 px-2.5 py-1.5 backdrop-blur-xs">
        <div className="flex items-center gap-1.5">
          {renderUrl && (
            <div className="flex rounded-lumen-sm border border-edge bg-base/50 p-0.5 text-[11px]">
              <button
                type="button"
                className={cx('rounded-sm px-2 py-0.5 font-medium transition-colors', viewMode === '3d' ? 'bg-active text-text shadow-xs' : 'text-subtle hover:text-text')}
                onClick={() => setViewMode('3d')}
              >
                3D
              </button>
              <button
                type="button"
                className={cx('rounded-sm px-2 py-0.5 font-medium transition-colors', viewMode === 'image' ? 'bg-active text-text shadow-xs' : 'text-subtle hover:text-text')}
                onClick={() => setViewMode('image')}
              >
                {t('Render')}
              </button>
            </div>
          )}

          {viewMode === '3d' && (
            <>
              <div className="flex rounded-lumen-sm border border-edge bg-base/50 p-0.5 text-[11px]">
                <button
                  type="button"
                  className={cx('flex items-center gap-1 rounded-sm px-1.5 py-0.5 font-medium transition-colors', mouseMode === 'orbit' ? 'bg-active text-text shadow-xs' : 'text-subtle hover:text-text')}
                  onClick={() => setMouseMode('orbit')}
                  title={t('Linke Maustaste: Drehen (Rechtsklick: Verschieben)')}
                >
                  <Icon name="lucide:rotate-3d" size={12} />
                  <span>{t('Drehen')}</span>
                </button>
                <button
                  type="button"
                  className={cx('flex items-center gap-1 rounded-sm px-1.5 py-0.5 font-medium transition-colors', mouseMode === 'pan' ? 'bg-active text-text shadow-xs' : 'text-subtle hover:text-text')}
                  onClick={() => setMouseMode('pan')}
                  title={t('Linke Maustaste: Ansicht verschieben')}
                >
                  <Icon name="lucide:move" size={12} />
                  <span>{t('Verschieben')}</span>
                </button>
              </div>

              <div className="hidden rounded-lumen-sm border border-edge bg-base/50 p-0.5 text-[10.5px] sm:flex">
                {CAMERA_PRESETS.map((preset) => (
                  <button
                    key={preset.id}
                    type="button"
                    className="rounded-sm px-1.5 py-0.5 text-subtle transition-colors hover:bg-hover hover:text-fg"
                    onClick={() => applyCameraPreset(preset.id)}
                  >
                    {t(preset.label)}
                  </button>
                ))}
              </div>
            </>
          )}
        </div>

        <div className="flex items-center gap-1">
          {viewMode === '3d' && (
            <>
              <button
                type="button"
                className={cx('icon-btn-sm rounded-sm p-1 text-subtle hover:text-text', autoRotate && 'bg-active text-text')}
                onClick={() => setAutoRotate((v) => !v)}
                title={t('Automatisches Drehen')}
              >
                <Icon name="lucide:rotate-cw" size={13} />
              </button>
              <button
                type="button"
                className={cx('icon-btn-sm rounded-sm p-1 text-subtle hover:text-text', showGrid && 'bg-active text-text')}
                onClick={() => setShowGrid((v) => !v)}
                title={t('Gitter & Achsen umschalten')}
              >
                <Icon name="lucide:grid-3x3" size={13} />
              </button>
              <button
                type="button"
                className={cx('icon-btn-sm rounded-sm p-1 text-subtle hover:text-text', wireframe && 'bg-active text-text')}
                onClick={() => setWireframe((v) => !v)}
                title={t('Drahtgitter')}
              >
                <Icon name="lucide:box" size={13} />
              </button>
              <button
                type="button"
                className="icon-btn-sm rounded-sm p-1 text-subtle hover:text-text"
                onClick={() => applyCameraPreset('iso')}
                title={t('Ansicht zentrieren')}
              >
                <Icon name="lucide:focus" size={13} />
              </button>
            </>
          )}
          {onOpenBlockbench && (
            <button
              type="button"
              className="icon-btn-sm rounded-sm p-1 text-subtle hover:text-text"
              onClick={onOpenBlockbench}
              title={t('In Blockbench öffnen')}
            >
              <Icon name="lucide:external-link" size={13} />
            </button>
          )}
        </div>
      </div>

      {/* Viewport Area */}
      <div ref={containerRef} className={cx('relative w-full min-w-0 select-none bg-radial from-slate-900/60 to-zinc-950/90', fill ? 'min-h-0 flex-1' : 'h-[320px] sm:h-[360px]')}>
        {viewMode === '3d' ? (
          <>
            <canvas
              ref={canvasRef}
              className="h-full w-full cursor-grab outline-hidden active:cursor-grabbing"
            />
            {compiled.cubeCount === 0 && (
              <div className="pointer-events-none absolute inset-0 flex items-center justify-center p-4 text-center text-[12px] text-subtle">
                {t('Modell hat keine Würfel')}
              </div>
            )}
            <div className="pointer-events-none absolute bottom-1.5 left-2 flex items-center gap-1.5 text-[10.5px] text-subtle/80 opacity-70 transition-opacity group-hover/threed:opacity-100">
              <span className="rounded-xs bg-base/60 px-1 py-0.5 font-mono text-[9.5px]">
                {mouseMode === 'orbit' ? t('Links: Drehen · Rechts/Shift: Verschieben') : t('Links: Verschieben · Rechts: Drehen')}
              </span>
              <span>·</span>
              <span className="rounded-xs bg-base/60 px-1 py-0.5 font-mono text-[9.5px]">{t('Rad: Zoom')}</span>
            </div>
            <div className="pointer-events-none absolute right-2 bottom-1.5 flex items-center gap-1.5 rounded-full bg-base/75 px-2 py-0.5 text-[10.5px] font-medium text-subtle backdrop-blur-xs">
              <span className={cx('size-1.5 rounded-full', compiled.engine === 'rust' ? 'bg-ok' : 'bg-accent')} />
              <span>{compiled.engine === 'rust' ? 'Rust' : 'JS'}</span>
              <span>·</span>
              <span>{compiled.cubeCount} {t('Würfel')}</span>
              <span>·</span>
              <span>{compiled.batches.length} {compiled.batches.length === 1 ? 'Batch' : 'Batches'}</span>
            </div>
          </>
        ) : (
          renderUrl ? (
            <MovableRenderViewport renderUrl={renderUrl} alt={model.name} />
          ) : (
            <div className="flex h-full w-full items-center justify-center text-[12px] text-subtle">
              {t('Noch kein Render-Bild vorhanden.')}
            </div>
          )
        )}
      </div>
    </div>
  );
});
