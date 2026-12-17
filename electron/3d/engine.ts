import { spawn } from 'node:child_process';
import { existsSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import type { BbModel } from '../../shared/bbmodel';
import { compileModelFallback, type CompiledMesh } from '../../shared/threed-mesh';

const here = dirname(fileURLToPath(import.meta.url));
const exe = process.platform === 'win32' ? '.exe' : '';

function resolveEngineBinary(): string | null {
  const resources = process.env.QUORUM_RESOURCES || process.argv[2];
  const candidates = [
    resources ? join(resources, 'native', 'bin', `quorum-3d-engine${exe}`) : '',
    join(here, '..', '..', 'native', 'bin', `quorum-3d-engine${exe}`),
    join(here, '..', 'native', 'bin', `quorum-3d-engine${exe}`),
    join(process.cwd(), 'native', 'bin', `quorum-3d-engine${exe}`),
    join(process.cwd(), 'native', 'quorum-core', 'target', 'release', `quorum-3d-engine${exe}`),
  ].filter(Boolean);

  for (const candidate of candidates) {
    if (existsSync(candidate)) {
      return candidate;
    }
  }
  return null;
}

/** Kompiliert ein Blockbench-Modell bevorzugt über die native Rust-3D-Engine (Fallback auf JS bei fehlendem Binary). */
export async function compileThreeDModel(model: BbModel): Promise<CompiledMesh> {
  const bin = resolveEngineBinary();
  if (!bin) {
    return compileModelFallback(model);
  }

  return new Promise<CompiledMesh>((resolve) => {
    const child = spawn(bin, [], { stdio: ['pipe', 'pipe', 'pipe'] });
    const chunks: Buffer[] = [];
    let settled = false;

    const fallback = () => {
      if (settled) {
        return;
      }
      settled = true;
      resolve(compileModelFallback(model));
    };

    const timer = setTimeout(() => {
      try {
        child.kill();
      } catch {
        /* already exited */
      }
      fallback();
    }, 4_000);

    child.stdout.on('data', (chunk: Buffer) => chunks.push(chunk));
    child.once('error', () => {
      clearTimeout(timer);
      fallback();
    });
    child.once('close', (code) => {
      clearTimeout(timer);
      if (settled) {
        return;
      }
      if (code !== 0) {
        fallback();
        return;
      }
      try {
        const parsed = JSON.parse(Buffer.concat(chunks).toString('utf8')) as CompiledMesh;
        settled = true;
        resolve(parsed);
      } catch {
        fallback();
      }
    });

    child.stdin.on('error', () => undefined);
    child.stdin.end(JSON.stringify(model));
  });
}
