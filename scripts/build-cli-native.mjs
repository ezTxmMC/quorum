import { execFileSync } from 'node:child_process';
import { copyFile, mkdir } from 'node:fs/promises';
import { join, resolve } from 'node:path';

const root = resolve(import.meta.dirname, '..');
const crate = join(root, 'native', 'quorum-cli');
execFileSync('cargo', ['build', '--release', '--locked', '--manifest-path', join(crate, 'Cargo.toml')], {
  stdio: 'inherit',
});
const output = join(root, 'native', 'bin');
await mkdir(output, { recursive: true });
const exe = process.platform === 'win32' ? 'quorum-cli.exe' : 'quorum-cli';
const targetBase = process.env.CARGO_TARGET_DIR || join(crate, 'target');
await copyFile(join(targetBase, 'release', exe), join(output, exe));
