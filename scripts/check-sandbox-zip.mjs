// Prüft `.ai-hub` -> `.quorum`-Migration sowie das isolierte `.quorum`-Sandbox-ZIP (Node + Native-CLI).
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { createSandboxZip, listSandboxExports } from '../core/ide/sandbox-zip.ts';
import { MIGRATION_MARKER, migrateLegacyDataDir } from '../electron/store.ts';

const base = mkdtempSync(join(tmpdir(), 'quorum-sandbox-check-'));

try {
  // 1. Verlustfreie Migration von legacy `ai-hub` nach `.quorum`
  const legacy = join(base, '.config', 'ai-hub');
  const target = join(base, '.quorum');
  mkdirSync(join(legacy, 'sandboxes', 'claude', 'home', '.local', 'bin'), { recursive: true });
  mkdirSync(join(legacy, 'Cache'), { recursive: true });
  mkdirSync(join(legacy, '3d'), { recursive: true });

  const oldBin = join(legacy, 'sandboxes', 'claude', 'home', '.local', 'bin', 'claude');
  writeFileSync(oldBin, '#!/bin/sh\n');
  writeFileSync(join(legacy, 'Cache', 'blob.bin'), 'ignored');
  writeFileSync(join(legacy, 'hub.json.42.1.tmp'), 'stale');
  writeFileSync(join(legacy, '3d', 'scene.txt'), 'ok');
  writeFileSync(
    join(legacy, 'hub.json'),
    JSON.stringify({
      version: 1,
      settings: {
        binaries: { claude: oldBin },
        sandboxed: { claude: oldBin },
        defaultCwd: join(legacy, 'scratch'),
      },
      sessions: [],
    }),
  );

  const first = migrateLegacyDataDir(legacy, target);
  assert.equal(first.migrated, true);
  assert.ok(first.copiedFiles >= 3);
  assert.equal(first.rewrittenPaths, 3);
  assert.ok(existsSync(join(target, MIGRATION_MARKER)));
  assert.ok(existsSync(join(target, '3d', 'scene.txt')));
  assert.equal(existsSync(join(target, 'Cache')), false);
  assert.equal(existsSync(join(target, 'hub.json.42.1.tmp')), false);

  const migratedHub = JSON.parse(readFileSync(join(target, 'hub.json'), 'utf8'));
  const expectedBin = join(target, 'sandboxes', 'claude', 'home', '.local', 'bin', 'claude');
  assert.equal(migratedHub.settings.sandboxed.claude, expectedBin);
  assert.equal(migratedHub.settings.binaries.claude, expectedBin);
  assert.equal(migratedHub.settings.defaultCwd, join(target, 'scratch'));

  // Quelle bleibt unverändert und zweiter Lauf ist ein schneller No-Op.
  const originalHub = JSON.parse(readFileSync(join(legacy, 'hub.json'), 'utf8'));
  assert.equal(originalHub.settings.sandboxed.claude, oldBin);
  const second = migrateLegacyDataDir(legacy, target);
  assert.equal(second.migrated, false);

  // 2. `.quorum`-Sandbox-ZIP (Node-Implementierung)
  const ws = join(base, 'workspace');
  const outside = join(base, 'outside-secret.txt');
  mkdirSync(join(ws, 'src'), { recursive: true });
  mkdirSync(join(ws, '.git'), { recursive: true });
  mkdirSync(join(ws, 'node_modules', 'demo'), { recursive: true });
  writeFileSync(outside, 'NEVER_LEAK_OUTSIDE');
  writeFileSync(join(ws, 'src', 'app.ts'), 'export const quorum = true;\n'.repeat(30));
  writeFileSync(join(ws, 'Übersicht.txt'), 'Hallo .quorum Sandbox');
  writeFileSync(join(ws, '.gitignore'), '.quorum\n');
  writeFileSync(join(ws, '.env.example'), 'PORT=4889\n');
  writeFileSync(join(ws, '.env'), 'SECRET=123\n');
  writeFileSync(join(ws, 'tls.key'), 'KEYDATA\n');
  writeFileSync(join(ws, '.git', 'HEAD'), 'ref: refs/heads/master\n');
  writeFileSync(join(ws, 'node_modules', 'demo', 'index.js'), 'x');
  writeFileSync(join(ws, '.quorumignore'), '*.log\n');
  writeFileSync(join(ws, 'run.log'), 'ignored');
  if (process.platform !== 'win32') {
    symlinkSync(outside, join(ws, 'leak-link.txt'));
  }

  const report = createSandboxZip(ws, { archiveName: 'node-snap' });
  assert.ok(existsSync(report.outputPath));
  assert.ok(report.outputPath.endsWith(join('.quorum', 'exports', 'node-snap.zip')));
  assert.equal(existsSync(report.sandboxDir), false, 'temporary sandbox staging must be cleaned up');
  assert.equal(report.sha256.length, 64);
  assert.ok(report.skippedSensitive >= 2);
  assert.ok(report.skippedIgnored >= 3);
  if (process.platform !== 'win32') {
    assert.equal(report.skippedSymlinks, 1);
  }

  assert.throws(() => createSandboxZip(ws, { outputPath: '../escape.zip' }), /verlassen/);

  const exportsList = listSandboxExports(ws);
  assert.equal(exportsList.length, 1);
  assert.equal(exportsList[0].name, 'node-snap.zip');

  // Integritätsprüfung mit Python zipfile (verifiziert CRC32, DEFLATE, UTF-8 und Dateiliste)
  const pyCheck = spawnSync(
    'python3',
    [
      '-c',
      `import json, sys, zipfile
zf = zipfile.ZipFile(sys.argv[1])
assert zf.testzip() is None
names = set(zf.namelist())
assert "src/app.ts" in names
assert "Übersicht.txt" in names
assert ".gitignore" in names
assert ".env.example" in names
for forbidden in [".env", "tls.key", ".git/HEAD", "node_modules/demo/index.js", "run.log", "leak-link.txt"]:
    assert forbidden not in names, f"leaked {forbidden}"
print(json.dumps(sorted(names)))`,
      report.outputPath,
    ],
    { encoding: 'utf8' },
  );
  assert.equal(pyCheck.status, 0, pyCheck.stderr);

  // 3. Wenn native `quorum-cli` vorhanden ist, echten End-to-End-Lauf gegen dasselbe Workspace prüfen
  const nativeCli = new URL('../native/bin/quorum-cli', import.meta.url).pathname;
  if (existsSync(nativeCli)) {
    const cliRun = spawnSync(nativeCli, ['zip', ws, '--name', 'rust-snap', '--json'], {
      encoding: 'utf8',
      timeout: 30_000,
    });
    assert.equal(cliRun.status, 0, cliRun.stderr);
    const cliReport = JSON.parse(cliRun.stdout);
    assert.ok(existsSync(cliReport.outputPath));
    assert.equal(existsSync(cliReport.sandboxDir), false);
    const pyCheckRust = spawnSync(
      'python3',
      ['-c', 'import sys, zipfile; zf = zipfile.ZipFile(sys.argv[1]); assert zf.testzip() is None; assert "src/app.ts" in zf.namelist(); assert ".env" not in zf.namelist()', cliReport.outputPath],
      { encoding: 'utf8' },
    );
    assert.equal(pyCheckRust.status, 0, pyCheckRust.stderr);
  }

  console.log('Sandbox ZIP and .ai-hub -> .quorum migration checks passed.');
} finally {
  rmSync(base, { recursive: true, force: true });
}
