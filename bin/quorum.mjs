#!/usr/bin/env node
// Launcher für Quorum: Terminal-Modi laufen direkt in Node (oder quorum-cli), sonst startet die native GPUI-App.
import { spawn } from 'node:child_process';
import { existsSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const args = process.argv.slice(2);
const terminal =
  args[0] === 'plan' ||
  args[0] === 'zip' ||
  args[0] === 'goal' ||
  args.some(
    (a) =>
      a === '--tui' ||
      a === '-t' ||
      a === '-p' ||
      a === '--print' ||
      a.startsWith('--print=') ||
      a === '-h' ||
      a === '--help' ||
      a === '-v' ||
      a === '--version',
  );
const bundle = join(root, 'dist-cli', 'quorum.mjs');

if (terminal) {
  if (!existsSync(bundle)) {
    console.error('quorum: dist-cli/quorum.mjs fehlt – bitte "npm run build:cli" ausführen.');
    process.exit(1);
  }
  await import(pathToFileURL(bundle).href);
} else {
  const exe = process.platform === 'win32' ? 'quorum-gpui.exe' : 'quorum-gpui';
  const targetDir = process.env.CARGO_TARGET_DIR;
  const candidates = [
    ...(targetDir ? [join(targetDir, 'release', exe), join(targetDir, 'debug', exe)] : []),
    join(root, 'native', 'target', 'release', exe),
    join(root, 'native', 'target', 'debug', exe),
    join(root, 'native', 'quorum-gpui', 'target', 'release', exe),
    join(root, 'native', 'quorum-gpui', 'target', 'debug', exe),
  ];
  const binary = candidates.find((p) => existsSync(p));
  if (!binary) {
    console.error('quorum: native GPUI-Binary fehlt – bitte "npm run gpui:build" oder "quorum-cli" ausführen.');
    process.exit(1);
  }
  spawn(binary, args, {
    detached: true,
    stdio: 'ignore',
    cwd: process.cwd(),
    env: { ...process.env, QUORUM_RESOURCES: root },
  }).unref();
}
