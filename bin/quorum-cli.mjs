#!/usr/bin/env node
// Launcher für `quorum-cli`: startet die native Rust-Vollbild-TUI (mit Server/Remote-Support), Fallback auf Node-TUI.
import { spawnSync } from 'node:child_process';
import { existsSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const args = process.argv.slice(2);
const exe = process.platform === 'win32' ? 'quorum-cli.exe' : 'quorum-cli';

const targetDir = process.env.CARGO_TARGET_DIR;
const nativeCandidates = [
  join(root, 'native', 'bin', exe),
  ...(targetDir ? [join(targetDir, 'release', exe), join(targetDir, 'debug', exe)] : []),
  join(root, 'native', 'target', 'release', exe),
  join(root, 'native', 'target', 'debug', exe),
  join(root, 'native', 'quorum-cli', 'target', 'release', exe),
  join(root, 'native', 'quorum-cli', 'target', 'debug', exe),
];
const nativeBin = nativeCandidates.find((p) => existsSync(p));

if (nativeBin) {
  const res = spawnSync(nativeBin, args, {
    stdio: 'inherit',
    cwd: process.cwd(),
    env: { ...process.env, QUORUM_RESOURCES: process.env.QUORUM_RESOURCES ?? root },
  });
  process.exit(res.status ?? 1);
}

const bundle = join(root, 'dist-cli', 'quorum.mjs');
if (!existsSync(bundle)) {
  console.error('quorum-cli: Weder native quorum-cli noch dist-cli/quorum.mjs gebaut ("npm run build:cli-native" oder "npm run build:cli").');
  process.exit(1);
}

const hasModeFlag =
  args[0] === 'plan' ||
  args.some((a) => a === '-p' || a === '--print' || a.startsWith('--print=') || a === '-h' || a === '--help' || a === '-v' || a === '--version' || a === '--tui' || a === '-t');
if (!hasModeFlag) {
  process.argv.splice(2, 0, '--tui');
}
await import(pathToFileURL(bundle).href);
