// Isolierter `.quorum`-Sandbox-ZIP-Archivierer für Node-CLI & Backend-Service (spiegelt `quorum-core::workspace::sandbox_zip`).
import { createHash } from 'node:crypto';
import {
  chmodSync,
  copyFileSync,
  existsSync,
  lstatSync,
  mkdirSync,
  readdirSync,
  readFileSync,
  realpathSync,
  renameSync,
  rmSync,
  type Stats,
  statSync,
  writeFileSync,
} from 'node:fs';
import { basename, dirname, isAbsolute, join, relative, resolve, sep } from 'node:path';
import { crc32, deflateRawSync } from 'node:zlib';

export const SANDBOX_ROOT_DIR = '.quorum';
export const SANDBOX_STAGE_SUBDIR = 'sandbox';
export const SANDBOX_EXPORTS_SUBDIR = 'exports';

const MAX_ZIP_FILES = 50_000;
const MAX_ZIP_TOTAL_BYTES = 512 * 1024 * 1024;
const MAX_ZIP_SINGLE_FILE_BYTES = 128 * 1024 * 1024;
const ZIP_VERSION_NEEDED = 20;
const ZIP_VERSION_MADE_BY_UNIX = (3 << 8) | 20;
const ZIP_FLAG_UTF8 = 0x0800;
const ZIP_METHOD_STORE = 0;
const ZIP_METHOD_DEFLATE = 8;

const DEFAULT_IGNORED_DIRS = new Set([
  '.git',
  '.quorum',
  '.ai-hub',
  'node_modules',
  'target',
  'dist',
  'dist-cli',
  'dist-electron',
  'dist-service',
  'build',
  '.next',
  '.nuxt',
  '.venv',
  'venv',
  '__pycache__',
  '.cache',
  'coverage',
  '.aws',
  '.ssh',
  '.gnupg',
  '.azure',
]);

export interface SandboxZipOptions {
  outputPath?: string;
  archiveName?: string;
  subpaths?: string[];
  excludeHidden?: boolean;
  includeSecrets?: boolean;
  includeIgnored?: boolean;
  excludes?: string[];
}

export interface SandboxZipReport {
  outputPath: string;
  sandboxDir: string;
  workspaceRoot: string;
  fileCount: number;
  rawBytes: number;
  compressedBytes: number;
  skippedSymlinks: number;
  skippedSensitive: number;
  skippedIgnored: number;
  sha256: string;
  durationMs: number;
}

export interface SandboxExportEntry {
  name: string;
  path: string;
  bytes: number;
  modifiedSecs: number;
}

interface CollectedFile {
  canonical: string;
  archivePath: string;
  size: number;
  executable: boolean;
  dosTime: number;
  dosDate: number;
}

interface CollectStats {
  skippedSymlinks: number;
  skippedSensitive: number;
  skippedIgnored: number;
  totalRawBytes: number;
}

function insideRoot(child: string, root: string): boolean {
  const rel = relative(root, child);
  return rel === '' || (!rel.startsWith('..') && !isAbsolute(rel));
}

function sanitizeArchiveStem(raw: string): string {
  const trimmed = raw.trim().replace(/\.zip$/i, '');
  const cleaned = trimmed.replace(/\s+/g, '-').replace(/[^a-zA-Z0-9._-]/g, '');
  return cleaned.replace(/^\.+|\.+$/g, '');
}

function defaultArchiveStem(root: string): string {
  const folder = sanitizeArchiveStem(basename(root)) || 'workspace';
  return `${folder}-${Math.floor(Date.now() / 1000)}`;
}

function ensureZipExtension(target: string): string {
  if (/\.zip$/i.test(target)) {
    return target;
  }
  return `${target}.zip`;
}

function normalizeExcludeRule(rule: string): string {
  return rule.trim().replace(/\\/g, '/').replace(/^\.\//, '').replace(/\/+$/, '');
}

function loadExcludes(root: string, explicit: string[]): string[] {
  const rules = explicit.map(normalizeExcludeRule).filter(Boolean);
  const ignoreFile = join(root, '.quorumignore');
  if (!existsSync(ignoreFile)) {
    return rules;
  }
  try {
    const content = readFileSync(ignoreFile, 'utf8');
    for (const line of content.split(/\r?\n/)) {
      const trimmed = line.trim();
      if (!trimmed || trimmed.startsWith('#')) {
        continue;
      }
      const normalized = normalizeExcludeRule(trimmed);
      if (normalized) {
        rules.push(normalized);
      }
    }
  } catch {
    // Unlesbare .quorumignore blockiert das Archivieren nicht.
  }
  return rules;
}

function matchesCustomExclude(rel: string, name: string, rules: string[]): boolean {
  for (const rule of rules) {
    if (rule.startsWith('*.')) {
      const suffix = rule.slice(1);
      if (name.endsWith(suffix)) {
        return true;
      }
      continue;
    }
    if (rule === name || rule === rel || rel.startsWith(`${rule}/`)) {
      return true;
    }
  }
  return false;
}

function isSensitiveFile(name: string): boolean {
  const lower = name.toLowerCase();
  if (lower === '.env') {
    return true;
  }
  if (lower.startsWith('.env.')) {
    const suffix = lower.slice(5);
    return suffix !== 'example' && suffix !== 'sample' && suffix !== 'template';
  }
  if (
    lower.startsWith('id_rsa')
    || lower.startsWith('id_ed25519')
    || lower.startsWith('id_dsa')
    || lower.startsWith('id_ecdsa')
    || lower === 'credentials'
    || lower.startsWith('credentials.')
  ) {
    return true;
  }
  return lower.endsWith('.pem') || lower.endsWith('.p12') || lower.endsWith('.pfx') || lower.endsWith('.key');
}

function toDosDateTime(mtime: Date): { dosTime: number; dosDate: number } {
  const year = mtime.getUTCFullYear();
  const dosYear = year < 1980 ? 0 : Math.min(year - 1980, 127);
  const dosMonth = mtime.getUTCMonth() + 1;
  const dosDay = mtime.getUTCDate();
  const dosHour = mtime.getUTCHours();
  const dosMinute = mtime.getUTCMinutes();
  const dosSecond = Math.floor(mtime.getUTCSeconds() / 2);
  return {
    dosTime: (dosHour << 11) | (dosMinute << 5) | dosSecond,
    dosDate: (dosYear << 9) | (dosMonth << 5) | dosDay,
  };
}

function resolveContainedSubpath(root: string, sub: string): string {
  if (isAbsolute(sub)) {
    throw new Error('Unterpfad muss relativ innerhalb des Workspaces liegen');
  }
  const normalizedParts = sub.replace(/\\/g, '/').split('/');
  if (normalizedParts.some((part) => part === '..')) {
    throw new Error('Unterpfad darf den Workspace nicht verlassen');
  }
  const joined = join(root, sub);
  const stat = lstatSync(joined);
  if (stat.isSymbolicLink()) {
    return joined;
  }
  const canonical = realpathSync(joined);
  if (!insideRoot(canonical, root)) {
    throw new Error('Pfad verlässt die Workspace-Sandbox über einen Symlink');
  }
  return canonical;
}

function resolveOutputPath(root: string, stageDir: string, options: SandboxZipOptions): string {
  let rawTarget: string;
  if (options.outputPath) {
    if (isAbsolute(options.outputPath)) {
      rawTarget = resolve(options.outputPath);
    } else {
      const parts = options.outputPath.replace(/\\/g, '/').split('/');
      if (parts.some((part) => part === '..')) {
        throw new Error('Relativer Ausgabepfad darf den Workspace nicht verlassen');
      }
      rawTarget = resolve(root, options.outputPath);
    }
  } else {
    const stem = options.archiveName ? sanitizeArchiveStem(options.archiveName) : '';
    const finalStem = stem || defaultArchiveStem(root);
    rawTarget = join(root, SANDBOX_ROOT_DIR, SANDBOX_EXPORTS_SUBDIR, `${finalStem}.zip`);
  }

  const target = ensureZipExtension(rawTarget);
  if (insideRoot(target, stageDir)) {
    throw new Error('Ausgabepfad darf nicht im temporären Sandbox-Staging liegen');
  }
  if (existsSync(target) && statSync(target).isDirectory()) {
    throw new Error('Ausgabepfad ist ein Verzeichnis');
  }
  return target;
}

function collectSingleFile(
  root: string,
  filePath: string,
  stat: Stats,
  outputPath: string,
  options: SandboxZipOptions,
  excludes: string[],
  files: CollectedFile[],
  stats: CollectStats,
): void {
  if (resolve(filePath) === outputPath) {
    return;
  }
  const canonical = realpathSync(filePath);
  if (!insideRoot(canonical, root)) {
    stats.skippedSymlinks += 1;
    return;
  }
  const rel = relative(root, canonical).split(sep).join('/');
  const name = basename(canonical);
  if (rel.startsWith(`${SANDBOX_ROOT_DIR}/`)) {
    stats.skippedIgnored += 1;
    return;
  }
  if (matchesCustomExclude(rel, name, excludes)) {
    stats.skippedIgnored += 1;
    return;
  }
  if (!options.includeSecrets && isSensitiveFile(name)) {
    stats.skippedSensitive += 1;
    return;
  }
  if (stat.size > MAX_ZIP_SINGLE_FILE_BYTES) {
    throw new Error(`Datei „${rel}“ überschreitet das 128-MiB-Sandbox-Limit`);
  }
  if (files.length >= MAX_ZIP_FILES) {
    throw new Error(`Workspace überschreitet das Sandbox-Limit von ${MAX_ZIP_FILES} Dateien`);
  }
  stats.totalRawBytes += stat.size;
  if (stats.totalRawBytes > MAX_ZIP_TOTAL_BYTES) {
    throw new Error('Workspace überschreitet das Sandbox-Limit von 512 MiB Gesamtgröße');
  }
  const { dosTime, dosDate } = toDosDateTime(stat.mtime);
  files.push({
    canonical,
    archivePath: rel,
    size: stat.size,
    executable: process.platform !== 'win32' && (stat.mode & 0o111) !== 0,
    dosTime,
    dosDate,
  });
}

function collectDirectory(
  root: string,
  dir: string,
  outputPath: string,
  options: SandboxZipOptions,
  excludes: string[],
  visitedDirs: Set<string>,
  files: CollectedFile[],
  stats: CollectStats,
): void {
  const canonicalDir = realpathSync(dir);
  if (!insideRoot(canonicalDir, root)) {
    stats.skippedSymlinks += 1;
    return;
  }
  if (visitedDirs.has(canonicalDir)) {
    return;
  }
  visitedDirs.add(canonicalDir);

  const names = readdirSync(canonicalDir).sort();
  for (const name of names) {
    const entryPath = join(canonicalDir, name);
    if (resolve(entryPath) === outputPath) {
      continue;
    }
    let stat;
    try {
      stat = lstatSync(entryPath);
    } catch {
      continue;
    }
    if (stat.isSymbolicLink()) {
      stats.skippedSymlinks += 1;
      continue;
    }
    const rel = relative(root, entryPath).split(sep).join('/');
    if (matchesCustomExclude(rel, name, excludes)) {
      stats.skippedIgnored += 1;
      continue;
    }
    if (options.excludeHidden && name.startsWith('.')) {
      stats.skippedIgnored += 1;
      continue;
    }
    if (stat.isDirectory()) {
      const alwaysSkipSandbox = name === SANDBOX_ROOT_DIR;
      const defaultIgnored = !options.includeIgnored && DEFAULT_IGNORED_DIRS.has(name);
      if (alwaysSkipSandbox || defaultIgnored) {
        stats.skippedIgnored += 1;
        continue;
      }
      collectDirectory(root, entryPath, outputPath, options, excludes, visitedDirs, files, stats);
      continue;
    }
    if (stat.isFile()) {
      collectSingleFile(root, entryPath, stat, outputPath, options, excludes, files, stats);
    }
  }
}

function buildZipBuffer(files: CollectedFile[]): Buffer {
  const chunks: Buffer[] = [];
  const central: Buffer[] = [];
  let offset = 0;

  for (const entry of files) {
    const raw = readFileSync(entry.canonical);
    const checksum = crc32(raw) >>> 0;
    let method = ZIP_METHOD_STORE;
    let payload: Buffer = raw;
    if (raw.length >= 32) {
      const deflated = deflateRawSync(raw);
      if (deflated.length < raw.length) {
        method = ZIP_METHOD_DEFLATE;
        payload = deflated;
      }
    }

    const nameBytes = Buffer.from(entry.archivePath, 'utf8');
    const localHeader = Buffer.alloc(30);
    localHeader.writeUInt32LE(0x04034b50, 0);
    localHeader.writeUInt16LE(ZIP_VERSION_NEEDED, 4);
    localHeader.writeUInt16LE(ZIP_FLAG_UTF8, 6);
    localHeader.writeUInt16LE(method, 8);
    localHeader.writeUInt16LE(entry.dosTime, 10);
    localHeader.writeUInt16LE(entry.dosDate, 12);
    localHeader.writeUInt32LE(checksum, 14);
    localHeader.writeUInt32LE(payload.length, 18);
    localHeader.writeUInt32LE(raw.length, 22);
    localHeader.writeUInt16LE(nameBytes.length, 26);
    localHeader.writeUInt16LE(0, 28);

    const centralHeader = Buffer.alloc(46);
    const unixMode = entry.executable ? 0o100755 : 0o100644;
    centralHeader.writeUInt32LE(0x02014b50, 0);
    centralHeader.writeUInt16LE(ZIP_VERSION_MADE_BY_UNIX, 4);
    centralHeader.writeUInt16LE(ZIP_VERSION_NEEDED, 6);
    centralHeader.writeUInt16LE(ZIP_FLAG_UTF8, 8);
    centralHeader.writeUInt16LE(method, 10);
    centralHeader.writeUInt16LE(entry.dosTime, 12);
    centralHeader.writeUInt16LE(entry.dosDate, 14);
    centralHeader.writeUInt32LE(checksum, 16);
    centralHeader.writeUInt32LE(payload.length, 20);
    centralHeader.writeUInt32LE(raw.length, 24);
    centralHeader.writeUInt16LE(nameBytes.length, 28);
    centralHeader.writeUInt16LE(0, 30);
    centralHeader.writeUInt16LE(0, 32);
    centralHeader.writeUInt16LE(0, 34);
    centralHeader.writeUInt16LE(0, 36);
    centralHeader.writeUInt32LE((unixMode << 16) >>> 0, 38);
    centralHeader.writeUInt32LE(offset, 42);

    chunks.push(localHeader, nameBytes, payload);
    central.push(centralHeader, nameBytes);
    offset += localHeader.length + nameBytes.length + payload.length;
  }

  const centralBuffer = Buffer.concat(central);
  const eocd = Buffer.alloc(22);
  eocd.writeUInt32LE(0x06054b50, 0);
  eocd.writeUInt16LE(0, 4);
  eocd.writeUInt16LE(0, 6);
  eocd.writeUInt16LE(files.length, 8);
  eocd.writeUInt16LE(files.length, 10);
  eocd.writeUInt32LE(centralBuffer.length, 12);
  eocd.writeUInt32LE(offset, 16);
  eocd.writeUInt16LE(0, 20);

  return Buffer.concat([...chunks, centralBuffer, eocd]);
}

function moveStagedFile(src: string, dst: string): void {
  try {
    renameSync(src, dst);
  } catch {
    copyFileSync(src, dst);
    rmSync(src, { force: true });
  }
}

/** Erstellt ein komprimiertes `.zip`-Archiv im isolierten `<workspace>/.quorum/sandbox/`-Bereich. */
export function createSandboxZip(workspaceRoot: string, options: SandboxZipOptions = {}): SandboxZipReport {
  const started = Date.now();
  const root = realpathSync(workspaceRoot);
  if (!statSync(root).isDirectory()) {
    throw new Error('Workspace ist kein Verzeichnis');
  }

  const stageBase = join(root, SANDBOX_ROOT_DIR, SANDBOX_STAGE_SUBDIR);
  mkdirSync(stageBase, { recursive: true });
  const stageDir = join(stageBase, `zip-${process.pid}-${Date.now()}-${Math.floor(Math.random() * 1e6)}`);
  mkdirSync(stageDir, { recursive: true });
  if (process.platform !== 'win32') {
    try {
      chmodSync(stageDir, 0o700);
    } catch {
      // Rechte-Anpassung ist best-effort.
    }
  }

  try {
    const outputPath = resolveOutputPath(root, stageDir, options);
    const excludes = loadExcludes(root, options.excludes ?? []);
    const files: CollectedFile[] = [];
    const stats: CollectStats = {
      skippedSymlinks: 0,
      skippedSensitive: 0,
      skippedIgnored: 0,
      totalRawBytes: 0,
    };
    const visitedDirs = new Set<string>();

    const subpaths = options.subpaths ?? [];
    if (subpaths.length === 0) {
      collectDirectory(root, root, outputPath, options, excludes, visitedDirs, files, stats);
    } else {
      for (const sub of subpaths) {
        const target = resolveContainedSubpath(root, sub);
        const stat = lstatSync(target);
        if (stat.isSymbolicLink()) {
          stats.skippedSymlinks += 1;
          continue;
        }
        if (stat.isDirectory()) {
          collectDirectory(root, target, outputPath, options, excludes, visitedDirs, files, stats);
        } else if (stat.isFile()) {
          collectSingleFile(root, target, stat, outputPath, options, excludes, files, stats);
        }
      }
    }

    files.sort((a, b) => a.archivePath.localeCompare(b.archivePath));
    const zipBuffer = buildZipBuffer(files);
    const sha256 = createHash('sha256').update(zipBuffer).digest('hex');

    const partPath = join(stageDir, 'archive.zip.part');
    writeFileSync(partPath, zipBuffer);
    mkdirSync(dirname(outputPath), { recursive: true });
    moveStagedFile(partPath, outputPath);

    return {
      outputPath,
      sandboxDir: stageDir,
      workspaceRoot: root,
      fileCount: files.length,
      rawBytes: stats.totalRawBytes,
      compressedBytes: zipBuffer.length,
      skippedSymlinks: stats.skippedSymlinks,
      skippedSensitive: stats.skippedSensitive,
      skippedIgnored: stats.skippedIgnored,
      sha256,
      durationMs: Date.now() - started,
    };
  } finally {
    rmSync(stageDir, { recursive: true, force: true });
  }
}

/** Listet vorhandene `.zip`-Exporte unter `<workspace>/.quorum/exports/`, neueste zuerst. */
export function listSandboxExports(workspaceRoot: string): SandboxExportEntry[] {
  const root = realpathSync(workspaceRoot);
  const exportsDir = join(root, SANDBOX_ROOT_DIR, SANDBOX_EXPORTS_SUBDIR);
  if (!existsSync(exportsDir)) {
    return [];
  }
  const entries: SandboxExportEntry[] = [];
  for (const name of readdirSync(exportsDir)) {
    if (!name.endsWith('.zip')) {
      continue;
    }
    const full = join(exportsDir, name);
    try {
      const stat = lstatSync(full);
      if (!stat.isFile()) {
        continue;
      }
      entries.push({
        name,
        path: full,
        bytes: stat.size,
        modifiedSecs: Math.floor(stat.mtimeMs / 1000),
      });
    } catch {
      // Datei wurde zwischenzeitlich entfernt.
    }
  }
  entries.sort((a, b) => b.modifiedSecs - a.modifiedSecs || a.name.localeCompare(b.name));
  return entries;
}
