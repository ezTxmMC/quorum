import { execFileSync } from 'node:child_process';
import { chmod, copyFile, mkdir } from 'node:fs/promises';
import { join, resolve } from 'node:path';

// Das Update-Fenster wird nur für den AppImage-Austausch gebraucht; Windows und macOS aktualisieren über ihren Installer.
if (process.platform !== 'linux') {
  process.exit(0);
}

const root = resolve(import.meta.dirname, '..');
const crate = join(root, 'native', 'updater');
const targetBase = process.env.QUORUM_UPDATER_TARGET_DIR
  ? resolve(root, process.env.QUORUM_UPDATER_TARGET_DIR)
  : join(crate, 'target');
execFileSync('cargo', ['build', '--release', '--locked', '--manifest-path', join(crate, 'Cargo.toml')], {
  stdio: 'inherit',
  env: { ...process.env, CARGO_TARGET_DIR: targetBase },
});
const output = join(root, 'native', 'bin');
await mkdir(output, { recursive: true });
const destination = join(output, 'quorum-updater');
await copyFile(join(targetBase, 'release', 'quorum-updater'), destination);
await chmod(destination, 0o755);
