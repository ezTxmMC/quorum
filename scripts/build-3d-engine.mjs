import { chmodSync, copyFileSync, mkdirSync } from 'node:fs';
import { join } from 'node:path';

const exe = process.platform === 'win32' ? '.exe' : '';
const targetBase = process.env.CARGO_TARGET_DIR || join('native', 'quorum-core', 'target');
const source = join(targetBase, 'release', `quorum-3d-engine${exe}`);
const targetDir = join('native', 'bin');
const target = join(targetDir, `quorum-3d-engine${exe}`);

mkdirSync(targetDir, { recursive: true });
copyFileSync(source, target);
if (process.platform !== 'win32') {
  chmodSync(target, 0o755);
}
console.log(`Built ${target}`);
