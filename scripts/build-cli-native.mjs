import { execFileSync } from 'node:child_process';
import { chmod, copyFile, mkdir } from 'node:fs/promises';
import { join, resolve } from 'node:path';

const root = resolve(import.meta.dirname, '..');
const manifest = join(root, 'native', 'Cargo.toml');
execFileSync('cargo', ['build', '--release', '--locked', '--manifest-path', manifest, '--bin', 'quorum-cli'], {
  stdio: 'inherit',
});
const output = join(root, 'native', 'bin');
await mkdir(output, { recursive: true });
const exe = process.platform === 'win32' ? 'quorum-cli.exe' : 'quorum-cli';
const targetBase = process.env.CARGO_TARGET_DIR
  ? resolve(root, process.env.CARGO_TARGET_DIR)
  : join(root, 'native', 'target');
const destination = join(output, exe);
await copyFile(join(targetBase, 'release', exe), destination);
if (process.platform !== 'win32') {
  await chmod(destination, 0o755);
}
