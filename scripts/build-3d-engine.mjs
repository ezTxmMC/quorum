import { chmodSync, copyFileSync, existsSync, mkdirSync } from 'node:fs';
import { join } from 'node:path';

const exe = process.platform === 'win32' ? '.exe' : '';
const fileName = `quorum-3d-engine${exe}`;
const targetBases = [
  process.env.CARGO_TARGET_DIR,
  join('native', 'target'),
  join('native', 'quorum-core', 'target'),
].filter(Boolean);
const source =
  targetBases.map((base) => join(base, 'release', fileName)).find((candidate) => existsSync(candidate)) ??
  join(targetBases[0], 'release', fileName);
const targetDir = join('native', 'bin');
const target = join(targetDir, fileName);

mkdirSync(targetDir, { recursive: true });
copyFileSync(source, target);
if (process.platform !== 'win32') {
  chmodSync(target, 0o755);
}
console.log(`Built ${target}`);
