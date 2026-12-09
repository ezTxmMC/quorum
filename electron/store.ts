import { copyFileSync, existsSync, mkdirSync, readFileSync, renameSync, writeFileSync, promises as fsp } from 'node:fs';
import { homedir } from 'node:os';
import { join } from 'node:path';
import { DEFAULT_OPTIONS, defaultDock, defaultTerminal } from '../shared/catalog.ts';
import type { Persisted } from '../shared/types';

/** Datenordner: QUORUM_DATA_DIR, sonst derselbe Ordner wie in der App (~/.config/ai-hub bzw. Application Support / APPDATA). Kein Electron nötig. */
function defaultDataDir(): string {
  if (process.env.QUORUM_DATA_DIR) return process.env.QUORUM_DATA_DIR;
  if (process.platform === 'darwin') return join(homedir(), 'Library', 'Application Support', 'ai-hub');
  if (process.platform === 'win32') return join(process.env.APPDATA ?? join(homedir(), 'AppData', 'Roaming'), 'ai-hub');
  return join(process.env.XDG_CONFIG_HOME || join(homedir(), '.config'), 'ai-hub');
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
