export interface GpuStatus {
  webgl: boolean;
  software: boolean;
  renderer: string;
  vendor: string;
}

const SOFTWARE_RENDERER_RE = /swiftshader|llvmpipe|softpipe|software|microsoft basic render|warp|lavapipe/i;

let cached: GpuStatus | null = null;

/** Liest den aktiven WebGL-Renderer einmalig aus und gibt den Kontext sofort wieder frei. */
export function detectGpuStatus(): GpuStatus {
  if (cached) {
    return cached;
  }
  const fallback: GpuStatus = { webgl: false, software: true, renderer: '', vendor: '' };
  try {
    const canvas = document.createElement('canvas');
    const gl = canvas.getContext('webgl2', { powerPreference: 'high-performance' })
      ?? canvas.getContext('webgl', { powerPreference: 'high-performance' });
    if (!gl) {
      cached = fallback;
      return cached;
    }
    const debugInfo = gl.getExtension('WEBGL_debug_renderer_info');
    const renderer = debugInfo
      ? String(gl.getParameter(debugInfo.UNMASKED_RENDERER_WEBGL) ?? '')
      : String(gl.getParameter(gl.RENDERER) ?? '');
    const vendor = debugInfo
      ? String(gl.getParameter(debugInfo.UNMASKED_VENDOR_WEBGL) ?? '')
      : String(gl.getParameter(gl.VENDOR) ?? '');
    const lose = gl.getExtension('WEBGL_lose_context');
    lose?.loseContext();
    cached = {
      webgl: true,
      software: SOFTWARE_RENDERER_RE.test(renderer),
      renderer: renderer.trim(),
      vendor: vendor.trim(),
    };
    return cached;
  } catch {
    cached = fallback;
    return cached;
  }
}
