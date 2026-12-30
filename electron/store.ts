import {
  closeSync,
  copyFileSync,
  existsSync,
  lstatSync,
  mkdirSync,
  openSync,
  readdirSync,
  readFileSync,
  readlinkSync,
  renameSync,
  rmSync,
  symlinkSync,
  writeFileSync,
  promises as fsp,
} from 'node:fs';
import { homedir } from 'node:os';
import { dirname, join } from 'node:path';
import { DEFAULT_OPTIONS, defaultDock, defaultTerminal } from '../shared/catalog.ts';
import type { Persisted } from '../shared/types';

export const DATA_DIR_NAME = '.quorum';
export const MIGRATION_MARKER = '.migrated-from-ai-hub';

const LEGACY_SKIP_NAMES = new Set([
  'Cache',
  'Code Cache',
  'Crashpad',
  'DawnGraphiteCache',
  'DawnWebGPUCache',
  'Dictionaries',
  'DIPS',
  'DIPS-wal',
  'DIPS-shm',
  'GPUCache',
  'GPUPersistentCache',
  'Local State',
  'Local Storage',
  'Network Persistent State',
  'Preferences',
  'Session Storage',
  'Shared Dictionary',
  'SingletonCookie',
  'SingletonLock',
  'SingletonSocket',
  'Trust Tokens',
  'Trust Tokens-journal',
  'blob_storage',
  'declarative_performance_observer.db',
  'declarative_performance_observer.db-journal',
  'native-profile.lock',
  'pty-helper.py',
  '.migration.lock',
  MIGRATION_MARKER,
]);

const LEGACY_STATE_MARKERS = ['quorum.sqlite', 'hub.json', 'plans.sqlite', 'workflows.json', 'models.json', '3d', 'tools', 'sandboxes', 'images'];

export function legacyDataDirs(home = homedir()): string[] {
  const candidates: string[] = [];
  if (process.platform === 'darwin') {
    candidates.push(join(home, 'Library', 'Application Support', 'ai-hub'));
  } else if (process.platform === 'win32') {
    candidates.push(join(process.env.APPDATA ?? join(home, 'AppData', 'Roaming'), 'ai-hub'));
  } else {
    if (process.env.XDG_CONFIG_HOME) {
      candidates.push(join(process.env.XDG_CONFIG_HOME, 'ai-hub'));
    }
    candidates.push(join(home, '.config', 'ai-hub'));
  }
  candidates.push(join(home, '.ai-hub'));
  return [...new Set(candidates)];
}

function hasExistingQuorumData(dir: string): boolean {
  return existsSync(join(dir, 'quorum.sqlite'))
    || existsSync(join(dir, 'hub.json'))
    || existsSync(join(dir, 'plans.sqlite'));
}

function hasLegacyQuorumData(dir: string): boolean {
  if (!existsSync(dir)) {
    return false;
  }
  return LEGACY_STATE_MARKERS.some((marker) => existsSync(join(dir, marker)));
}

function shouldSkipLegacyTopEntry(name: string): boolean {
  if (LEGACY_SKIP_NAMES.has(name)) {
    return true;
  }
  return name.endsWith('.tmp') || name.startsWith('Singleton');
}

function copyTreeNonDestructive(src: string, dst: string): number {
  let stat;
  try {
    stat = lstatSync(src);
  } catch {
    return 0;
  }
  if (stat.isSymbolicLink()) {
    try {
      lstatSync(dst);
      return 0;
    } catch {
      mkdirSync(dirname(dst), { recursive: true });
      symlinkSync(readlinkSync(src), dst);
      return 1;
    }
  }
  if (stat.isDirectory()) {
    mkdirSync(dst, { recursive: true });
    let count = 0;
    let entries: string[];
    try {
      entries = readdirSync(src);
    } catch {
      return 0;
    }
    for (const name of entries) {
      count += copyTreeNonDestructive(join(src, name), join(dst, name));
    }
    return count;
  }
  if (!stat.isFile() || existsSync(dst)) {
    return 0;
  }
  mkdirSync(dirname(dst), { recursive: true });
  try {
    copyFileSync(src, dst);
    return 1;
  } catch {
    return 0;
  }
}

function replacePathPrefix(value: unknown, legacyPrefix: string, targetPrefix: string): string | undefined {
  if (typeof value !== 'string' || !value.startsWith(legacyPrefix)) {
    return undefined;
  }
  const rest = value.slice(legacyPrefix.length);
  if (rest && !rest.startsWith('/') && !rest.startsWith('\\')) {
    return undefined;
  }
  return `${targetPrefix}${rest}`;
}

function rewriteMigratedHubJson(legacy: string, target: string): number {
  const hubPath = join(target, 'hub.json');
  if (!existsSync(hubPath)) {
    return 0;
  }
  try {
    const raw = readFileSync(hubPath, 'utf8');
    if (!raw.includes(legacy)) {
      return 0;
    }
    const doc = JSON.parse(raw) as { settings?: Record<string, unknown> };
    const settings = doc.settings;
    if (!settings || typeof settings !== 'object') {
      return 0;
    }
    let changes = 0;
    for (const mapKey of ['binaries', 'sandboxed']) {
      const map = settings[mapKey];
      if (!map || typeof map !== 'object') {
        continue;
      }
      for (const [k, v] of Object.entries(map as Record<string, unknown>)) {
        const updated = replacePathPrefix(v, legacy, target);
        if (updated) {
          (map as Record<string, unknown>)[k] = updated;
          changes += 1;
        }
      }
    }
    const updatedCwd = replacePathPrefix(settings.defaultCwd, legacy, target);
    if (updatedCwd) {
      settings.defaultCwd = updatedCwd;
      changes += 1;
    }
    const updatedLlama = replacePathPrefix(settings.llamaBinary, legacy, target);
    if (updatedLlama) {
      settings.llamaBinary = updatedLlama;
      changes += 1;
    }
    if (settings.ollama && typeof settings.ollama === 'object') {
      const ollama = settings.ollama as Record<string, unknown>;
      const updatedOllamaBin = replacePathPrefix(ollama.binary, legacy, target);
      if (updatedOllamaBin) {
        ollama.binary = updatedOllamaBin;
        changes += 1;
      }
    }
    if (changes === 0) {
      return 0;
    }
    const tmp = `${hubPath}.migrate.tmp`;
    writeFileSync(tmp, JSON.stringify(doc));
    renameSync(tmp, hubPath);
    return changes;
  } catch {
    return 0;
  }
}

function rewriteMigratedModelsJson(legacy: string, target: string): number {
  const modelsPath = join(target, 'models.json');
  if (!existsSync(modelsPath)) {
    return 0;
  }
  try {
    const raw = readFileSync(modelsPath, 'utf8');
    if (!raw.includes(legacy)) {
      return 0;
    }
    const parsed = JSON.parse(raw) as unknown;
    const records = Array.isArray(parsed)
      ? parsed
      : (parsed && typeof parsed === 'object' && Array.isArray((parsed as { models?: unknown }).models)
          ? (parsed as { models: unknown[] }).models
          : []);
    let changes = 0;
    for (const item of records) {
      if (!item || typeof item !== 'object') continue;
      const rec = item as Record<string, unknown>;
      const updated = replacePathPrefix(rec.path, legacy, target);
      if (updated) {
        rec.path = updated;
        changes += 1;
      }
    }
    if (changes === 0) {
      return 0;
    }
    const tmp = `${modelsPath}.migrate.tmp`;
    writeFileSync(tmp, JSON.stringify(parsed, null, 2));
    renameSync(tmp, modelsPath);
    return changes;
  } catch {
    return 0;
  }
}

/** Migriert bestehende `ai-hub`-Daten einmalig und verlustfrei nach `~/.quorum` (ohne alten Electron-Cache). */
export function migrateLegacyDataDir(legacy: string, target: string): { migrated: boolean; copiedFiles: number; rewrittenPaths: number } {
  if (legacy === target || !hasLegacyQuorumData(legacy)) {
    return { migrated: false, copiedFiles: 0, rewrittenPaths: 0 };
  }
  mkdirSync(target, { recursive: true });
  if (existsSync(join(target, MIGRATION_MARKER)) || hasExistingQuorumData(target)) {
    return { migrated: false, copiedFiles: 0, rewrittenPaths: 0 };
  }
  const lockPath = join(target, '.migration.lock');
  let lockFd: number | undefined;
  try {
    lockFd = openSync(lockPath, 'wx');
  } catch {
    return { migrated: false, copiedFiles: 0, rewrittenPaths: 0 };
  }
  try {
    if (existsSync(join(target, MIGRATION_MARKER)) || hasExistingQuorumData(target)) {
      return { migrated: false, copiedFiles: 0, rewrittenPaths: 0 };
    }
    let copiedFiles = 0;
    for (const name of readdirSync(legacy)) {
      if (shouldSkipLegacyTopEntry(name)) {
        continue;
      }
      copiedFiles += copyTreeNonDestructive(join(legacy, name), join(target, name));
    }
    const rewrittenPaths = rewriteMigratedHubJson(legacy, target) + rewriteMigratedModelsJson(legacy, target);
    const markerPath = join(target, MIGRATION_MARKER);
    const markerTmp = `${markerPath}.tmp`;
    writeFileSync(markerTmp, JSON.stringify({ from: legacy, copiedFiles, rewrittenPaths, migratedAt: Math.floor(Date.now() / 1000) }, null, 2));
    renameSync(markerTmp, markerPath);
    return { migrated: true, copiedFiles, rewrittenPaths };
  } finally {
    if (lockFd !== undefined) {
      closeSync(lockFd);
    }
    rmSync(lockPath, { force: true });
  }
}

/** Datenordner: QUORUM_DATA_DIR, sonst `~/.quorum` (mit automatischer Migration aus früherem `ai-hub`). */
function defaultDataDir(): string {
  if (process.env.QUORUM_DATA_DIR) {
    return process.env.QUORUM_DATA_DIR;
  }
  const home = homedir();
  const target = join(home, DATA_DIR_NAME);
  if (!existsSync(join(target, MIGRATION_MARKER)) && !hasExistingQuorumData(target)) {
    const legacy = legacyDataDirs(home).find((candidate) => candidate !== target && hasLegacyQuorumData(candidate));
    if (legacy) {
      try {
        migrateLegacyDataDir(legacy, target);
      } catch {
        // Migration darf den Start nicht blockieren.
      }
    }
  }
  return target;
}
let resolver: () => string = defaultDataDir;
/** Der Hauptprozess setzt hier app.getPath('userData') (berücksichtigt --user-data-dir). */
export const setDataDirResolver = (fn: () => string) => { resolver = fn; };
export const dataDir = () => {
  const d = resolver();
  mkdirSync(d, { recursive: true });
  return d;
};
const file = () => join(dataDir(), 'hub.json');
const gpuPrefFile = (dir?: string) => join(dir ?? dataDir(), 'gpu.json');

let lastGpuPreference: boolean | undefined;

/** Liest die GPU-Einstellung aus der kleinen Sidecar-Datei, ohne vor dem App-Start die große hub.json zu parsen. */
export function readHardwareAcceleration(dir?: string): boolean {
  try {
    const target = gpuPrefFile(dir);
    if (!existsSync(target)) {
      return true;
    }
    const parsed = JSON.parse(readFileSync(target, 'utf8')) as { hardwareAcceleration?: unknown };
    return parsed.hardwareAcceleration !== false;
  } catch {
    return true;
  }
}

/** Schreibt die GPU-Einstellung nur bei Änderung in die kleine Sidecar-Datei für den nächsten App-Start. */
export function syncHardwareAcceleration(enabled: boolean | undefined, dir?: string): void {
  const normalized = enabled !== false;
  if (lastGpuPreference === normalized && !dir) {
    return;
  }
  try {
    const target = gpuPrefFile(dir);
    if (!dir) {
      lastGpuPreference = normalized;
    }
    writeFileSync(target, JSON.stringify({ hardwareAcceleration: normalized }));
  } catch {
    // Keine Schreibrechte: der Lauf bleibt unbeeinträchtigt.
  }
}

export function defaults(): Persisted {
  return {
    version: 1,
    settings: {
      theme: 'dark',
      language: /^de/i.test(process.env.LC_ALL || process.env.LC_MESSAGES || process.env.LANG || Intl.DateTimeFormat().resolvedOptions().locale) ? 'de' : 'en',
      hardwareAcceleration: true,
      sidebarPinned: true,
      quickHotkey: 'CommandOrControl+Shift+Space',
      dock: defaultDock(),
      terminal: defaultTerminal(),
      autoImport: true,
      accent: '#7c8cff',
      defaultProvider: 'claude',
      defaultCwd: homedir(),
      binaries: {},
      agentSecurity: {
        defaultAccessMode: 'user-restricted',
        docker: {
          enabled: false,
          image: 'quorum-agent:latest',
          pidsLimit: 256,
          network: 'bridge',
          providers: {},
        },
      },
      experimental: {
        codeArt: false,
        codeArtRuntime: 'auto',
        codeArtMaxSteps: 12,
        codeArtPersistTools: true,
        codeArtTimeoutMs: 60_000,
      },
      providerDefaults: { claude: { ...DEFAULT_OPTIONS.claude }, codex: { ...DEFAULT_OPTIONS.codex }, antigravity: { ...DEFAULT_OPTIONS.antigravity }, kimi: { ...DEFAULT_OPTIONS.kimi }, opencode: {}, ollama: {}, local: {}, api: {}, acp: { ...DEFAULT_OPTIONS.acp } },
      updateChannel: 'release',
      autoCheckUpdate: true,
      chatList: { groupBy: 'project', sortBy: 'updated', sortOrder: 'desc' },
    },
    recentProjects: [],
    projects: [],
    hidden: [],
    dismissed: [],
    sessions: [],
    multiRuns: [],
    presets: [],
  };
}

export function load(): Persisted {
  const base = defaults();
  try {
    if (!existsSync(file())) {
      lastPersistedData = base;
      return base;
    }
    const raw = JSON.parse(readFileSync(file(), 'utf8')) as Partial<Persisted>;
    const merged = { ...base, ...raw, settings: { ...base.settings, ...raw.settings, providerDefaults: { ...base.settings.providerDefaults, ...raw.settings?.providerDefaults } } };
    lastPersistedData = merged;
    return merged;
  } catch {
    // Unlesbare hub.json: Kopie sichern, bevor der nächste Speichervorgang sie durch Standardwerte ersetzt.
    try { copyFileSync(file(), join(dataDir(), `hub.corrupt-${Date.now()}.json`)); } catch { /* nichts zu sichern */ }
    lastPersistedData = base;
    return base;
  }
}

export async function loadAsync(): Promise<Persisted> {
  const base = defaults();
  try {
    const target = file();
    const content = await fsp.readFile(target, 'utf8');
    const raw = JSON.parse(content) as Partial<Persisted>;
    const merged = { ...base, ...raw, settings: { ...base.settings, ...raw.settings, providerDefaults: { ...base.settings.providerDefaults, ...raw.settings?.providerDefaults } } };
    lastPersistedData = merged;
    return merged;
  } catch (error) {
    if ((error as NodeJS.ErrnoException)?.code === 'ENOENT') {
      lastPersistedData = base;
      return base;
    }
    try { await fsp.copyFile(file(), join(dataDir(), `hub.corrupt-${Date.now()}.json`)); } catch { /* nichts zu sichern */ }
    lastPersistedData = base;
    return base;
  }
}

// Speichern läuft asynchron und fasst schnelle Folgeaufrufe zusammen – der Hauptprozess wird dadurch nicht blockiert.
let pending: Persisted | null = null;
let writing = false;
let writeSeq = 0;
/** Zählt synchrone Schreibvorgänge, damit ein noch laufendes asynchrones Speichern seinen älteren Stand verwirft. */
let syncGeneration = 0;
let lastSync: Persisted | null = null;
let lastPersistedData: Persisted | null = null;
let lastSaveError: unknown;
const saveWaiters: { resolve: () => void; reject: (error: unknown) => void }[] = [];

async function flushSave(): Promise<void> {
  writing = true;
  while (pending) {
    const d = pending;
    pending = null;
    const generation = syncGeneration;
    let tmp = '';
    try {
      const target = file();
      tmp = `${target}.${process.pid}.${++writeSeq}.tmp`;
      await fsp.writeFile(tmp, JSON.stringify(d));
      // Hat inzwischen ein synchrones Speichern (Beenden) einen neueren Stand geschrieben, darf dieser ältere ihn nicht ersetzen.
      if (generation !== syncGeneration) {
        await fsp.rm(tmp, { force: true });
        continue;
      }
      await fsp.rename(tmp, target);
      if (generation !== syncGeneration && lastSync) {
        flushSaveSync(lastSync);
        continue;
      }
      lastPersistedData = d;
      lastSaveError = undefined;
      notifySaved(d);
    } catch (error) {
      lastSaveError = error;
      if (tmp) {
        await fsp.rm(tmp, { force: true }).catch(() => {});
      }
    }
  }
  writing = false;
  for (const waiter of saveWaiters.splice(0)) {
    if (lastSaveError) {
      waiter.reject(lastSaveError);
      continue;
    }
    waiter.resolve();
  }
}

const savedListeners = new Set<(data: Persisted) => void>();
export function onSaved(listener: (data: Persisted) => void): () => void {
  savedListeners.add(listener);
  return () => savedListeners.delete(listener);
}
function notifySaved(data: Persisted): void {
  for (const listener of savedListeners) { listener(data); }
}

export function waitForSave(): Promise<void> {
  if (!writing && !pending) { return lastSaveError ? Promise.reject(lastSaveError) : Promise.resolve(); }
  return new Promise((resolve, reject) => saveWaiters.push({ resolve, reject }));
}

export function save(data: Persisted): void {
  if (!writing && !pending && data === lastPersistedData) {
    return;
  }
  pending = data;
  if (!writing) void flushSave();
}

/** Beim Beenden: den neuesten Stand synchron schreiben, damit nichts aus der Warteschlange verloren geht. */
export function flushSaveSync(latest?: Persisted): boolean {
  const d = latest ?? pending;
  const hadQueued = pending !== null || writing;
  pending = null;
  if (!d) {
    return true;
  }
  // Ist exakt dieser Stand bereits auf der Platte und kein asynchroner Write offen, entfällt ein doppeltes 144-MB-Schreiben.
  if (!hadQueued && d === lastPersistedData && !lastSaveError) {
    return true;
  }
  syncGeneration += 1;
  lastSync = d;
  try {
    const tmp = file() + '.sync.tmp';
    writeFileSync(tmp, JSON.stringify(d));
    renameSync(tmp, file());
    lastPersistedData = d;
    lastSaveError = undefined;
    notifySaved(d);
    return true;
  } catch { return false; }
}
