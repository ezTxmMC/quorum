import { existsSync } from 'node:fs';
import { chmod, copyFile, mkdir } from 'node:fs/promises';
import { join, resolve } from 'node:path';

const root = resolve(import.meta.dirname, '..');
const name = process.platform === 'win32' ? 'quorum-chat-host.exe' : 'quorum-chat-host';
const targetBases = [
  process.env.CARGO_TARGET_DIR ? resolve(root, process.env.CARGO_TARGET_DIR) : null,
  join(root, 'native', 'target'),
  join(root, 'native', 'chat-host', 'target'),
].filter(Boolean);
const source =
  targetBases.map((base) => join(base, 'release', name)).find((candidate) => existsSync(candidate)) ??
  join(targetBases[0], 'release', name);
const output = join(root, 'native', 'bin');
const destination = join(output, name);

await mkdir(output, { recursive: true });
await copyFile(source, destination);
if (process.platform !== 'win32') {
  await chmod(destination, 0o755);
}
