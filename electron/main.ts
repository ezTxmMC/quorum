import { slashCommands } from '../core/ide/composer-files';
import { ChatLifecycle } from './chat-host/lifecycle';
import { ChatHostManager } from './chat-host/manager';
import { registerWorkspaceIpc } from './workspace/ipc';
import { chatMode } from '../shared/chat-modes';
import { configureApi, inspectApi } from './providers/api';
import { discoverLocalServers } from './providers/discover';
import { configureAcp } from './providers/acp';
import { drainInbox, watchInbox } from './inbox';
import { applyInbox, type InboxEntry } from '../shared/inbox';
import { apiKey, setApiKey } from './api-keys';
import { setOllamaSettings } from './providers/ollama';
import { ollamaManagement, ollamaModelAction, ollamaPullList, pullOllama, cancelOllamaPull, startOllama, stopOllama, shutdownOllama } from './providers/ollama-management';
import { setLlamaBinary } from './runtimes/llamacpp';
import { app, BrowserWindow, clipboard, ClipboardItem, dialog, globalShortcut, ipcMain, Menu, nativeImage, screen, shell, Tray, type WebContents } from 'electron';
import { existsSync, promises as fsp } from 'node:fs';
import { homedir } from 'node:os';
import { basename, join, relative, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';
import { PROVIDERS } from '../shared/catalog';
import { rasterize } from '../shared/brand';
import type { UsageReport, Attachment, FsEntry, MultiStart, Persisted, ProviderId, RunRequest } from '../shared/types';
import { gitDiff, gitStatus } from './git';
import { imagesDir } from './images';
import { handleImageScheme, registerImageScheme } from './images-scheme';
import { listImportable, loadImportable } from './importer';
import { startMulti, stopMulti, stopMultiTurn } from './orchestrator';
import { Worker } from 'node:worker_threads';
import { execCli, providerStatus, resolveAntigravityOptions, resolveBinary } from './providers/detect';
import { adoptUserPath } from './user-path';
import { terminalCommand } from './providers/sandbox';
import { installSandbox, removeSandbox, sandboxStatus } from './providers/sandbox-install';
import { hostInstallPlan, installOnHost } from './providers/host-install';
import { effectiveBinaries, type SandboxProvider } from '../shared/sandbox';
import { cancelAll } from './providers/runner';
import { registerModelIpc } from './models/ipc';
import { registerWorkflowIpc } from './workflows/ipc';
import { register3dIpc } from './3d/ipc';
import { cancelAllChatModeling } from './3d/chat-model';
import { scheduler } from './runtimes/scheduler';
import { dataDir, flushSaveSync, loadAsync, onSaved, readHardwareAcceleration, save, setDataDirResolver, syncHardwareAcceleration, waitForSave } from './store';
import { HELP, isTerminalMode, parseArgs, type CliArgs } from '../cli/args';
import { execFile, spawn } from 'node:child_process';
import { createTerminal, killAllTerminals, killTerminal, killTerminalsOf, listShells, resizeTerminal, writeTerminal } from './terminal';
import { checkUpdate, downloadUpdate, getUpdateState, installUpdate, setUpdaterEmitter } from './updater';
import { RemoteHost } from './remote/server';
import type { RemoteSnapshot } from '../shared/remote';
import type { UpdateChannel } from '../shared/types';

adoptUserPath();

const here = fileURLToPath(new URL('.', import.meta.url));
let data: Persisted;
const isMac = process.platform === 'darwin';

const binaries = () => effectiveBinaries(data.settings);
const sendTo = (wc: WebContents, channel: string, payload: unknown) => { if (!wc.isDestroyed()) wc.send(channel, payload); };
let quickWin: BrowserWindow | null = null;
let quickSyncDirty = false;
let tray: Tray | null = null;
let quitting = false;
let pendingQuick: unknown = null;
/** Normale Fenster (ohne das versteckte Schnell-Prompt-Fenster). */
const allWindows = () => BrowserWindow.getAllWindows().filter((w) => w !== quickWin && !w.isDestroyed());
const mainWindow = () => allWindows().find((w) => w.id === primaryId) ?? allWindows()[0];
/** Das älteste noch offene Fenster führt periodische Hintergrundjobs (Auto-Import) aus. */
let primaryId = -1;

/** Marken-Icons zur Laufzeit aus der Geometrie gerastert (Fenster-Icon unter Linux/Windows, Tray). */
const iconCache = new Map<string, Electron.NativeImage>();
function brandImage(size: number, background: boolean) {
  const key = `${size}:${background}`;
  let img = iconCache.get(key);
  if (!img) {
    img = nativeImage.createFromBitmap(Buffer.from(rasterize(size, { background, order: 'bgra' })), { width: size, height: size });
    iconCache.set(key, img);
  }
  return img;
}
// Fenster-/Taskleisten-Icon: wie im Tray nur die Marke auf transparentem Grund (kein dunkles Quadrat).
const appIcon = () => brandImage(256, false);

function createWindow(hash = '') {
  const w = new BrowserWindow({
    width: 1360,
    height: 880,
    minWidth: 760,
    minHeight: 480,
    backgroundColor: data?.settings.theme === 'light' ? '#fafaf9' : '#0e1013',
    title: 'Quorum',
    icon: appIcon(),
    frame: isMac, // eigene Titelleiste mit eigenen Fensterbuttons (macOS: native Ampel in eingelassener Leiste)
    titleBarStyle: isMac ? 'hiddenInset' : undefined,
    trafficLightPosition: isMac ? { x: 14, y: 13 } : undefined,
    webPreferences: { preload: join(here, 'preload.mjs'), contextIsolation: true, nodeIntegration: false, sandbox: false },
  });
  if (primaryId < 0 || !BrowserWindow.fromId(primaryId)) primaryId = w.id;
  w.webContents.setWindowOpenHandler(({ url }) => { if (/^https?:/.test(url)) shell.openExternal(url); return { action: 'deny' }; });
  const state = () => { if (!w.isDestroyed()) sendTo(w.webContents, 'win:state', { maximized: w.isMaximized(), fullscreen: w.isFullScreen() }); };
  w.on('maximize', state); w.on('unmaximize', state); w.on('enter-full-screen', state); w.on('leave-full-screen', state);
  // Nach 'closed' sind window/webContents zerstört – Werte vorher festhalten.
  const wc = w.webContents, wid = w.id;
  wc.on('will-prevent-unload', (event) => {
    const choice = dialog.showMessageBoxSync(w, {
      type: 'question', buttons: ['Abbrechen', 'Änderungen verwerfen'], defaultId: 0, cancelId: 0,
      title: 'Ungespeicherte Änderungen', message: 'Ungespeicherte Änderungen verwerfen und das Fenster verlassen?',
    });
    if (choice === 1) {
      event.preventDefault();
      return;
    }
    chatLifecycle?.cancelled(w.id);
    quitting = false;
  });
  wc.on('render-process-gone', (_event, details) => {
    if (quitting || w.isDestroyed() || details.reason === 'clean-exit') {
      return;
    }
    const answer = dialog.showMessageBoxSync(w, {
      type: 'error',
      buttons: [tr('Neu laden', 'Reload'), tr('Fenster schließen', 'Close window')],
      defaultId: 0,
      cancelId: 1,
      title: tr('Oberfläche unerwartet beendet', 'Renderer exited unexpectedly'),
      message: tr('Der Grafik- oder Anzeigeprozess wurde beendet. Soll das Fenster neu geladen werden?', 'The display process stopped unexpectedly. Reload this window?'),
      detail: `${details.reason} (exit ${details.exitCode})`,
    });
    if (answer === 0 && !w.isDestroyed()) {
      w.reload();
      return;
    }
    if (!w.isDestroyed()) {
      w.destroy();
    }
  });
  chatLifecycle?.guard(w);
  w.on('closed', () => {
    chatHosts?.detach(wc.id);
    for (const window of allWindows()) { sendTo(window.webContents, 'chat:changed', undefined); }
    killTerminalsOf(wc);
    if (wid === primaryId) primaryId = allWindows().find((x) => !x.isDestroyed())?.id ?? -1;
  });
  if (process.env.VITE_DEV_SERVER_URL) w.loadURL(process.env.VITE_DEV_SERVER_URL + (hash ? '#' + hash : ''));
  else w.loadFile(join(here, '../dist/index.html'), hash ? { hash } : undefined);
  return w;
}


// ---- Schnell-Prompt (Spotlight-artig), Tray und globaler Hotkey --------------------------------------

function createQuickWindow() {
  quickWin = new BrowserWindow({
    width: 720, height: 460, show: false, frame: false, transparent: true, resizable: false, skipTaskbar: true, alwaysOnTop: true, hasShadow: false,
    fullscreenable: false, minimizable: false, maximizable: false, title: 'Quorum Quick',
    vibrancy: isMac ? 'under-window' : undefined,
    webPreferences: { preload: join(here, 'preload.mjs'), contextIsolation: true, nodeIntegration: false, sandbox: false },
  });
  quickWin.setAlwaysOnTop(true, 'pop-up-menu');
  quickWin.on('blur', () => { if (quickWin && !quickWin.isDestroyed() && quickWin.isVisible()) quickWin.hide(); });
  quickWin.on('close', (e) => { if (!quitting) { e.preventDefault(); quickWin?.hide(); } });
  if (process.env.VITE_DEV_SERVER_URL) quickWin.loadURL(process.env.VITE_DEV_SERVER_URL + '#/quick');
  else quickWin.loadFile(join(here, '../dist/index.html'), { hash: '/quick' });
}

function toggleQuick() {
  if (!quickWin || quickWin.isDestroyed()) createQuickWindow();
  const w = quickWin!;
  if (w.isVisible()) { w.hide(); return; }
  if (quickSyncDirty && data) {
    quickSyncDirty = false;
    sendTo(w.webContents, 'store:sync', data);
  }
  const disp = screen.getDisplayNearestPoint(screen.getCursorScreenPoint());
  const { x, y, width, height } = disp.workArea;
  w.setPosition(Math.round(x + (width - 720) / 2), Math.round(y + height * 0.18));
  w.show(); w.focus();
  sendTo(w.webContents, 'quick:show', null);
}

/** Tray: nur die Marke (transparent), mit der kleinsten sinnvollen Rastergröße für scharfe Kanten. */
const trayImage = () => brandImage(64, false);

function showMain() {
  let w = mainWindow();
  if (!w) w = createWindow();
  if (w.isMinimized()) w.restore();
  w.show(); w.focus();
  return w;
}

/** Beschriftung in der eingestellten Sprache der App. */
const tr = (de: string, en: string): string => (data.settings.language === 'en' ? en : de);

let trayMenuState = '';
/** Baut das Tray-Menü neu, sobald sich Sprache oder Tastenkürzel ändern. */
function refreshTrayMenu() {
  const state = `${data.settings.language}|${data.settings.quickHotkey}`;
  if (!tray || state === trayMenuState) {
    return;
  }
  trayMenuState = state;
  const menu = Menu.buildFromTemplate([
    { label: tr('Quorum öffnen', 'Open Quorum'), click: () => showMain() },
    { label: tr('Schnell-Prompt', 'Quick prompt'), accelerator: data.settings.quickHotkey, click: () => toggleQuick() },
    { label: tr('Neues Fenster', 'New window'), click: () => createWindow() },
    { type: 'separator' },
    { label: tr('Beenden', 'Quit'), click: () => { quitting = true; app.quit(); } },
  ]);
  tray.setContextMenu(menu);
}

function setupTray() {
  try {
    tray = new Tray(trayImage().resize({ width: 22, height: 22, quality: 'best' }));
    tray.setToolTip('Quorum');
    refreshTrayMenu();
    tray.on('click', () => showMain());
  } catch { /* Tray nicht verfügbar (z. B. GNOME ohne AppIndicator) */ }
}

let registeredHotkey = '';
function registerHotkey() {
  const key = data.settings.quickHotkey;
  if (key === registeredHotkey) return;
  if (registeredHotkey) globalShortcut.unregister(registeredHotkey);
  registeredHotkey = '';
  if (!key) return;
  try { if (globalShortcut.register(key, toggleQuick)) registeredHotkey = key; } catch { /* ungültiger Accelerator */ }
}

const SKIP = new Set(['node_modules', '.git', 'dist', 'dist-electron', 'build', 'target', '.next', '__pycache__', '.venv', 'release']);

async function listFiles(root: string, query: string, limit = 40): Promise<string[]> {
  const out: string[] = [];
  const q = query.toLowerCase();
  const walk = async (dir: string, depth: number): Promise<void> => {
    if (out.length >= limit || depth > 6) return;
    let entries: import('node:fs').Dirent[] = [];
    try { entries = await fsp.readdir(dir, { withFileTypes: true }); } catch { return; }
    for (const ent of entries) {
      if (out.length >= limit) return;
      const name = ent.name;
      if (name.startsWith('.') && name !== '.github') continue;
      if (SKIP.has(name)) continue;
      const full = join(dir, name);
      const rel = relative(root, full);
      if (ent.isDirectory()) {
        await walk(full, depth + 1);
      } else if (!q || rel.toLowerCase().includes(q)) {
        out.push(rel);
      }
    }
  };
  await walk(root, 0);
  return out;
}



// ---- Nutzung: Auswertung im Worker-Thread, Ergebnis wird zwischengespeichert und an alle Fenster gepusht ----------------
let usageWorker: Worker | null = null;
let usageReport: UsageReport | null = null;
let usageAt = 0;
let usageRunning: Promise<UsageReport> | null = null;
function refreshUsage(): Promise<UsageReport> {
  if (usageRunning) return usageRunning;
  usageRunning = new Promise<UsageReport>((resolve, reject) => {
    if (!usageWorker) {
      usageWorker = new Worker(join(here, 'usage-worker.js'));
      usageWorker.unref();
      // Dauerhaft, damit ein Fehler außerhalb einer laufenden Anfrage den Hauptprozess nicht beendet.
      const created = usageWorker;
      created.on('error', () => { if (usageWorker === created) usageWorker = null; });
    }
    const w = usageWorker;
    // Stirbt der Worker mitten in der Auswertung, muss die Anfrage enden – sonst hinge jede spätere an demselben Versprechen.
    const onGone = (reason: unknown) => {
      w.off('message', onMsg);
      if (usageWorker === w) usageWorker = null;
      reject(reason instanceof Error ? reason : new Error('Nutzungs-Auswertung wurde unerwartet beendet'));
    };
    w.once('error', onGone);
    w.once('exit', onGone);
    const onMsg = (m: { report?: UsageReport; error?: string }) => {
      w.off('message', onMsg);
      w.off('error', onGone);
      w.off('exit', onGone);
      if (!m.report) { reject(new Error(m.error ?? 'Nutzung konnte nicht gelesen werden')); return; }
      usageReport = m.report; usageAt = Date.now();
      for (const win of allWindows()) sendTo(win.webContents, 'usage:report', m.report);
      resolve(m.report);
    };
    w.on('message', onMsg);
    w.postMessage(Date.now());
  }).finally(() => { usageRunning = null; });
  return usageRunning;
}

// ---- Kommandozeile: quorum [Ordner] / --tray / --tui / -p ----------------------------------------------------------------
/** Argumente ohne Programm (und ohne App-Pfad bei `electron .`). */
const argvOf = (argv: string[]) => (process.defaultApp ? argv.slice(2) : argv.slice(1));
/** Ordner, den ein neues Fenster beim Start öffnen soll (Fenster holt ihn per launch:take ab). */
const pendingFolder = new Map<number, string>();

function openFolderWindow(folder: string, reuse: boolean) {
  const existing = reuse ? mainWindow() : undefined;
  if (existing) {
    if (existing.isMinimized()) existing.restore();
    existing.show(); existing.focus();
    sendTo(existing.webContents, 'app:open-folder', folder);
    return;
  }
  const w = createWindow();
  pendingFolder.set(w.webContents.id, folder);
}

/** Zweiter Start bei laufender Instanz: Ordner öffnen, sonst (wie bisher) ein neues Fenster; `--tray` ist dann ein Nichtstun. */
function handleSecondLaunch(a: CliArgs) {
  if (a.folder) { openFolderWindow(a.folder, a.reuseWindow && !a.newWindow); return; }
  if (a.tray) return;
  const w = a.reuseWindow ? showMain() : createWindow();
  if (w.isMinimized()) w.restore();
  w.show(); w.focus();
}

/** Linux: Ein Tray-Symbol erscheint nur, wenn ein StatusNotifierWatcher läuft (z. B. nicht in GNOME ohne AppIndicator). */
function trayVisible(): Promise<boolean> {
  if (process.platform !== 'linux') return Promise.resolve(true);
  return new Promise((resolve) => {
    execFile('busctl', ['--user', 'status', 'org.kde.StatusNotifierWatcher'], { timeout: 1500 }, (err) => {
      // Ohne busctl lässt sich das nicht prüfen: dann vom Tray ausgehen.
      resolve(!err || (err as NodeJS.ErrnoException).code === 'ENOENT');
    });
  });
}

let recentInbox: { entry: InboxEntry; at: number }[] = [];
/** Synchronisiert geänderte Profildaten an andere normale Fenster; das versteckte Schnell-Prompt-Fenster wird erst beim Öffnen nachgezogen. */
function broadcastSync(snapshot: Persisted, skipSender?: WebContents) {
  for (const w of allWindows()) {
    if (w.webContents !== skipSender) {
      sendTo(w.webContents, 'store:sync', snapshot);
    }
  }
  if (!quickWin || quickWin.isDestroyed() || quickWin.webContents === skipSender) {
    return;
  }
  if (quickWin.isVisible()) {
    quickSyncDirty = false;
    sendTo(quickWin.webContents, 'store:sync', snapshot);
    return;
  }
  quickSyncDirty = true;
}

/** Posteingang der Kommandozeile in die Chats übernehmen und allen Fenstern melden. */
function ingestInbox() {
  const entries = drainInbox();
  if (!entries.length || !data) return;
  for (const entry of entries) { data = applyInbox(data, entry); recentInbox.push({ entry, at: Date.now() }); }
  save(data);
  broadcastSync(data);
}

let chatHosts: ChatHostManager;
let chatLifecycle: ChatLifecycle | undefined;
let closeWorkspace: (() => Promise<void>) | undefined;
let remoteHost: RemoteHost | undefined;

function registerIpc() {
  chatHosts = new ChatHostManager(dataDir(),
    app.isPackaged ? join(process.resourcesPath, 'chat-host', process.platform === 'win32' ? 'quorum-chat-host.exe' : 'quorum-chat-host')
      : join(here, '../native/bin', process.platform === 'win32' ? 'quorum-chat-host.exe' : 'quorum-chat-host'),
    join(here, 'chat-worker.js'));
  app.once('will-quit', () => chatHosts.dispose());
  chatLifecycle = new ChatLifecycle({
    manager: chatHosts, windows: allWindows, save: () => flushSaveSync(data),
    acknowledge: () => chatHosts.acknowledge(data), setQuitting: (value) => { quitting = value; },
    cleanup: async (keepChats) => {
      cancelAllChatModeling();
      cancelAll();
      killAllTerminals();
      await Promise.allSettled([keepChats ? Promise.resolve() : shutdownOllama(), scheduler.shutdown(), closeWorkspace?.(), remoteHost?.dispose()]);
    },
  });
  ipcMain.handle('chat:jobs', () => chatHosts.discover());
  ipcMain.handle('chat:process-status', async () => (await chatHosts.list()).filter((job) => !job.forgotten).map(({ snapshot: _snapshot, ...job }) => job));
  ipcMain.handle('chat:attach', ({ sender }, cursors: Record<string, number>) => {
    chatHosts.attach(sender.id, cursors, (events) => {
      for (const entry of events) {
        if (entry.event.type === 'model_progress') { sendTo(sender, '3d:event', { projectId: entry.event.projectId, event: entry.event.event }); }
      }
      sendTo(sender, 'hub:batch', events);
    });
  });
  const stopSaved = onSaved((saved) => { void chatHosts.acknowledge(saved).catch(() => undefined); });
  app.once('will-quit', stopSaved);
  ipcMain.handle('chat:forget', (_event, chatId: string) => chatHosts.forgetChat(chatId));
  ipcMain.handle('chat:stop-all', () => chatHosts.stopAll());
  const workspace = registerWorkspaceIpc();
  closeWorkspace = workspace.shutdown;
  app.once('will-quit', workspace.close);
  ipcMain.handle('launch:take', (e) => { const f = pendingFolder.get(e.sender.id); pendingFolder.delete(e.sender.id); return f ?? null; });
  configureApi(() => data.settings.apiConnections ?? [], apiKey);
  configureAcp(() => data.settings.acpAgents ?? []);
  setOllamaSettings(() => data.settings.ollama ?? {});
  ipcMain.handle('api:key', (_e, id: string, key: string) => setApiKey(id, key));
  ipcMain.handle('api:discover', () => discoverLocalServers());
  ipcMain.handle('api:has-key', async (_e, id: string) => !!await apiKey(id));
  ipcMain.handle('api:inspect', (_e, connection: import('../shared/connections').ApiConnection) => inspectApi(connection));
  ipcMain.handle('ollama:manage', () => ollamaManagement());
  ipcMain.handle('ollama:action', (_e, action: 'load' | 'unload' | 'delete', model: string) => {
    if (!['load', 'unload', 'delete'].includes(action)) throw new Error('Unbekannte Ollama-Aktion');
    return ollamaModelAction(action, model);
  });
  ipcMain.handle('ollama:pull', (_e, model: string) => pullOllama(model, (state) => { for (const w of allWindows()) sendTo(w.webContents, 'ollama:progress', state); }));
  ipcMain.handle('ollama:pulls', () => ollamaPullList());
  ipcMain.handle('ollama:cancel-pull', (_e, id: string) => cancelOllamaPull(id));
  ipcMain.handle('ollama:start', () => startOllama());
  ipcMain.handle('ollama:stop', () => stopOllama());
  setLlamaBinary(() => data.settings.llamaBinary);
  scheduler.configure(data.settings.localRuntime);
  ipcMain.handle('store:load', () => data);
  ipcMain.handle('store:save', async (e, d: Persisted) => {
    const prevSettings = data?.settings;
    let changed = false;
    if (recentInbox.length > 0) {
      // Turns aus der Kommandozeile, die gerade übernommen wurden, dürfen durch einen älteren Stand des Fensters nicht verloren gehen.
      const cutoff = Date.now() - 60_000;
      recentInbox = recentInbox.filter((r) => r.at > cutoff);
      let merged = d;
      for (const r of recentInbox) merged = applyInbox(merged, r.entry);
      changed = merged !== d;
      d = merged;
    }
    data = d; save(d);
    if (prevSettings !== data.settings) {
      syncHardwareAcceleration(data.settings.hardwareAcceleration);
      remoteHost?.configure(data.settings.remote);
      scheduler.configure(data.settings.localRuntime);
      registerHotkey();
      refreshTrayMenu();
    }
    // Andere Fenster bekommen den neuen Stand; das versteckte Schnell-Prompt-Fenster bekommt keine großen IPC-Klone im Hintergrund.
    broadcastSync(d, changed ? undefined : e.sender);
    await waitForSave();
  });
  ipcMain.handle('app:isPrimary', (e) => BrowserWindow.fromWebContents(e.sender)?.id === primaryId);

  ipcMain.handle('hub:run', async (_e, req: RunRequest) => {
    // Ohne gewählten Ordner läuft die CLI in einem leeren Arbeitsverzeichnis – kein Zugriff auf echte Projektdateien.
    if (chatMode(req.options) === 'text' || !req.cwd || !existsSync(req.cwd)) {
      req = { ...req, cwd: join(dataDir(), 'scratch') };
      await fsp.mkdir(req.cwd, { recursive: true });
    }
    const apiKeys: Record<string, string> = {};
    if (req.provider === 'api') {
      for (const connection of data.settings.apiConnections ?? []) {
        if (!req.options.model?.startsWith(`${connection.id}::`)) { continue; }
        const key = await apiKey(connection.id);
        if (key) { apiKeys[connection.id] = key; }
      }
    }
    if (req.provider === 'antigravity') {
      req = { ...req, options: resolveAntigravityOptions(req.options) };
    }
    await chatHosts.launch(req, { dataRoot: dataDir(),
      pythonRoot: app.isPackaged ? join(process.resourcesPath, 'python') : join(here, '../python'),
      settings: data.settings, apiKeys });
    // Each window subscribes after its run route exists; no token parsing runs in Electron's main loop.
    for (const window of allWindows()) { sendTo(window.webContents, 'chat:changed', undefined); }
  });
  ipcMain.handle('hub:cancel', (_e, runId: string) => chatHosts.cancel(runId));
  // Lokale Modelle: Fortschritt und Status gehen an alle Fenster.
  registerModelIpc((channel, payload) => { for (const w of allWindows()) sendTo(w.webContents, channel, payload); });
  registerWorkflowIpc((channel, payload) => { for (const w of allWindows()) sendTo(w.webContents, channel, payload); }, binaries);
  register3dIpc((channel, payload) => { for (const w of allWindows()) sendTo(w.webContents, channel, payload); }, binaries);
  ipcMain.handle('hub:inject', (_e, runId: string, text: string, atts?: Attachment[]) => chatHosts.inject(runId, text, atts));

  ipcMain.handle('multi:start', (e, m: MultiStart) => {
    const wc = e.sender;
    void startMulti(m.multiId, m.config, (event) => sendTo(wc, 'multi:event', { multiId: m.multiId, event }), binaries(), dataDir());
  });
  ipcMain.handle('multi:stop', (_e, id: string) => stopMulti(id));
  ipcMain.handle('multi:stop-turn', (_e, id: string, turnId: string) => stopMultiTurn(id, turnId));

  ipcMain.handle('provider:status', (_e, id: ProviderId, refresh?: boolean) => providerStatus(id, binaries(), refresh));
  ipcMain.handle('cli:exec', async (_e, id: ProviderId, args: string[], cwd?: string) => {
    const bin = resolveBinary(id, binaries());
    if (!bin) return { ok: false, code: null, stdout: '', stderr: `${PROVIDERS[id].bin} nicht gefunden` };
    return execCli(bin, args, cwd && existsSync(cwd) ? cwd : undefined, 120000);
  });

  ipcMain.handle('import:list', () => listImportable());
  ipcMain.handle('import:load', (_e, entries: import('../shared/types').ImportEntry[]) => loadImportable(entries));

  ipcMain.handle('git:status', (_e, cwd: string) => gitStatus(cwd));
  ipcMain.handle('git:diff', (_e, cwd: string, file?: string) => gitDiff(cwd, file));

  ipcMain.handle('dialog:folder', async (e) => {
    const r = await dialog.showOpenDialog(BrowserWindow.fromWebContents(e.sender)!, { properties: ['openDirectory', 'createDirectory'] });
    return r.canceled ? null : r.filePaths[0];
  });
  ipcMain.handle('dialog:files', async (e, kind: 'image' | 'json' | 'any') => {
    const filters = kind === 'image' ? [{ name: 'Bilder', extensions: ['png', 'jpg', 'jpeg', 'gif', 'webp'] }] : kind === 'json' ? [{ name: 'JSON', extensions: ['json'] }] : [];
    const r = await dialog.showOpenDialog(BrowserWindow.fromWebContents(e.sender)!, { properties: ['openFile', 'multiSelections'], filters });
    return r.canceled ? [] : r.filePaths;
  });
  ipcMain.handle('fs:files', (_e, root: string, q: string) => listFiles(root, q));
  ipcMain.handle('fs:slash', (_e, cwd: string) => slashCommands(cwd));
  ipcMain.handle('fs:basename', (_e, p: string) => basename(p));
  ipcMain.handle('shell:open', (_e, p: string) => shell.openPath(p));
  ipcMain.handle('shell:reveal', (_e, p: string) => shell.showItemInFolder(p));
  // Erzeugte Bilder: nur Dateien aus dem Bilderordner der App.
  const ownImage = (p: string) => typeof p === 'string' && resolve(p).startsWith(resolve(imagesDir()) + sep) && existsSync(p);
  ipcMain.handle('image:preview', async (_e, p: string) => {
    if (typeof p !== 'string' || !/\.(png|jpe?g|gif|webp|bmp|ico)$/i.test(p)) { throw new Error('Keine unterstützte Bilddatei'); }
    const stat = await fsp.stat(p);
    if (!stat.isFile() || stat.size > 20_000_000) { throw new Error('Bild ist zu groß (max. 20 MB)'); }
    const image = nativeImage.createFromPath(p);
    if (image.isEmpty()) { throw new Error('Bild konnte nicht geladen werden'); }
    return image.toDataURL();
  });
  ipcMain.handle('image:copy', async (_e, p: string) => {
    if (!ownImage(p)) return;
    const png = nativeImage.createFromPath(p).toPNG();
    await clipboard.write([new ClipboardItem({ 'image/png': new Blob([new Uint8Array(png)], { type: 'image/png' }) })]);
  });
  ipcMain.handle('image:saveAs', async (e, p: string) => {
    if (!ownImage(p)) return false;
    const win = BrowserWindow.fromWebContents(e.sender) ?? undefined;
    const r = await (win ? dialog.showSaveDialog(win, { defaultPath: join(app.getPath('pictures'), basename(p)) }) : dialog.showSaveDialog({ defaultPath: basename(p) }));
    if (r.canceled || !r.filePath) return false;
    await fsp.copyFile(p, r.filePath);
    return true;
  });
  ipcMain.handle('shell:external', (_e, url: string) => { if (/^https?:\/\//.test(url)) return shell.openExternal(url); });
  ipcMain.handle('app:home', () => homedir());
  // Sofort mit dem letzten Stand antworten; ist er älter als 30 s, im Hintergrund neu auswerten (Ergebnis kommt per „usage:report“).
  ipcMain.handle('usage:scan', (_e, force?: boolean) => {
    if (usageReport && !force) { if (Date.now() - usageAt > 30_000) void refreshUsage().catch(() => {}); return usageReport; }
    return refreshUsage();
  });
  ipcMain.handle('quick:submit', (_e, q: unknown) => { pendingQuick = q; quickWin?.hide(); const w = showMain(); sendTo(w.webContents, 'quick:wake', null); });
  ipcMain.handle('quick:take', () => { const q = pendingQuick; pendingQuick = null; return q; });
  ipcMain.handle('quick:open', (_e, id: string) => { quickWin?.hide(); const w = showMain(); sendTo(w.webContents, 'app:open-chat', id); });
  ipcMain.handle('quick:hide', () => quickWin?.hide());
  ipcMain.handle('win:theme', (e, bg: string) => { BrowserWindow.fromWebContents(e.sender)?.setBackgroundColor(bg); });
  const winOf = (e: Electron.IpcMainInvokeEvent) => BrowserWindow.fromWebContents(e.sender);
  ipcMain.handle('win:minimize', (e) => winOf(e)?.minimize());
  ipcMain.handle('win:maximize', (e) => { const w = winOf(e); if (w) (w.isMaximized() ? w.unmaximize() : w.maximize()); });
  ipcMain.handle('win:close', (e) => winOf(e)?.close());
  ipcMain.handle('win:state', (e) => ({ maximized: !!winOf(e)?.isMaximized(), fullscreen: !!winOf(e)?.isFullScreen() }));
  ipcMain.handle('win:new', (_e, hash?: string) => { createWindow(hash); });

  // Terminal (PTY über Python-Helfer) und Dateibaum für die Dock-Panels
  // Optional startet das Terminal direkt eine CLI (für die /usage-Abfrage im Hintergrund) statt der Shell.
  ipcMain.handle('term:create', (e, id: string, cwd: string, cols: number, rows: number, provider?: ProviderId, shell?: string) => {
    const bin = provider ? resolveBinary(provider, binaries()) : undefined;
    if (provider && !bin) return { mode: 'missing' as const };
    return createTerminal(e.sender, id, cwd, cols, rows, dataDir(), bin ? terminalCommand(bin, cwd) : undefined, shell);
  });
  // Installation ins Benutzerverzeichnis: immer mit den echten CLI-Pfaden prüfen, nie mit einer aktiven Sandbox-Variante.
  ipcMain.handle('cli:install-plan', (_e, provider: ProviderId) => hostInstallPlan(provider, data.settings.binaries));
  ipcMain.handle('cli:install', (e, provider: ProviderId) => installOnHost(provider, data.settings.binaries, (text) => sendTo(e.sender, 'cli:install-progress', { provider, text })));
  ipcMain.handle('sandbox:status', (_e, provider: SandboxProvider) => sandboxStatus(dataDir(), provider));
  ipcMain.handle('sandbox:install', (e, provider: SandboxProvider) => installSandbox(dataDir(), provider, data.settings.binaries, (text) => sendTo(e.sender, 'sandbox:progress', { provider, text })));
  ipcMain.handle('sandbox:remove', (_e, provider: SandboxProvider) => removeSandbox(dataDir(), provider));
  // Anmeldung in der Sandbox: startet die isolierte CLI unabhängig davon, ob die Variante schon aktiv ist.
  ipcMain.handle('sandbox:terminal', async (e, id: string, provider: SandboxProvider, cols: number, rows: number) => {
    const status = await sandboxStatus(dataDir(), provider);
    if (!status.bin) return { mode: 'missing' as const };
    return createTerminal(e.sender, id, status.home, cols, rows, dataDir(), terminalCommand(status.bin, status.home));
  });
  ipcMain.handle('term:shells', () => listShells());
  ipcMain.handle('term:write', (_e, id: string, d: string) => writeTerminal(id, d));
  ipcMain.handle('term:resize', (_e, id: string, c: number, r: number) => resizeTerminal(id, c, r));
  ipcMain.handle('term:kill', (_e, id: string) => killTerminal(id));
  ipcMain.handle('fs:list', async (_e, dir: string): Promise<FsEntry[]> => {
    try {
      const entries = await fsp.readdir(dir, { withFileTypes: true });
      return entries
        .filter((d) => d.name !== '.git')
        .map((d) => ({ name: d.name, isDir: d.isDirectory() }))
        .sort((a, b) => Number(b.isDir) - Number(a.isDir) || a.name.localeCompare(b.name));
    } catch { return []; }
  });
  ipcMain.handle('fs:read', async (_e, file: string) => {
    try {
      const st = await fsp.stat(file);
      if (!st.isFile()) return { text: '', binary: false, truncated: false };
      const toRead = Math.min(st.size, 200_000);
      const fh = await fsp.open(file, 'r');
      try {
        const buf = Buffer.alloc(toRead);
        await fh.read(buf, 0, toRead, 0);
        const binary = buf.includes(0);
        return { text: binary ? '' : buf.toString('utf8'), binary, truncated: st.size > 200_000 };
      } finally {
        await fh.close();
      }
    } catch { return { text: '', binary: false, truncated: false }; }
  });

  // GitHub Updater IPC
  setUpdaterEmitter((channel, payload) => {
    for (const w of allWindows()) sendTo(w.webContents, channel, payload);
  });
  ipcMain.handle('updater:check', (_e, channel?: UpdateChannel) => checkUpdate(channel ?? data?.settings.updateChannel));
  ipcMain.handle('updater:download', () => downloadUpdate());
  ipcMain.handle('updater:install', () => installUpdate(data.settings.language));
  ipcMain.handle('updater:state', () => getUpdateState());

  // Quorum Remote (LAN-WebSocket-Host + optionaler Relay-Client)
  remoteHost = new RemoteHost({
    onStatus: (status) => {
      for (const w of allWindows()) {
        sendTo(w.webContents, 'remote:status', status);
      }
    },
    onCommand: (command) => {
      const target = mainWindow();
      if (target) {
        sendTo(target.webContents, 'remote:command', command);
      }
    },
    onTrustedDevicesChange: (trustedDevices) => {
      data = { ...data, settings: { ...data.settings, remote: { ...data.settings.remote, trustedDevices } } };
      save(data);
      broadcastSync(data);
    },
    onRelayCodeGenerated: (relayCode) => {
      data = { ...data, settings: { ...data.settings, remote: { ...data.settings.remote, relayCode } } };
      save(data);
      broadcastSync(data);
    },
    onPasswordHashChange: (passwordHash) => {
      data = { ...data, settings: { ...data.settings, remote: { ...data.settings.remote, passwordHash } } };
      save(data);
      broadcastSync(data);
    },
  });
  remoteHost.configure(data.settings.remote);
  app.once('will-quit', () => { void remoteHost?.dispose(); });
  ipcMain.handle('remote:status', () => remoteHost!.status());
  ipcMain.handle('remote:approve', (_e, requestId: string) => remoteHost!.approvePair(requestId));
  ipcMain.handle('remote:deny', (_e, requestId: string) => remoteHost!.denyPair(requestId));
  ipcMain.handle('remote:revoke', (_e, deviceId: string) => remoteHost!.revokeDevice(deviceId));
  ipcMain.handle('remote:regenerate-code', () => remoteHost!.regenerateCode());
  ipcMain.handle('remote:set-password', (_e, password: string | null) => remoteHost!.setPassword(password));
  ipcMain.handle('remote:push-state', (_e, snapshot: RemoteSnapshot) => { remoteHost!.pushState(snapshot); });
}

// AppImage kann das SUID-chrome-sandbox nicht setzen; ohne Schalter startet Electron dort oft nicht.
if (process.platform === 'linux') app.commandLine.appendSwitch('no-sandbox');

// Beim Umbenennen zu "Quorum" bleiben Chats und Einstellungen erhalten: der Datenordner bleibt ~/.config/ai-hub
// (außer er wird per --user-data-dir überschrieben).
if (!app.commandLine.hasSwitch('user-data-dir')) app.setPath('userData', join(app.getPath('appData'), 'ai-hub'));
app.setName('Quorum');
setDataDirResolver(() => app.getPath('userData'));
// Hardwarebeschleunigung vor app.whenReady() konfigurieren (liest nur die winzige gpu.json).
if (!readHardwareAcceleration(app.getPath('userData')) || app.commandLine.hasSwitch('disable-gpu')) {
  app.disableHardwareAcceleration();
} else {
  app.commandLine.appendSwitch('enable-gpu-rasterization');
  app.commandLine.appendSwitch('enable-zero-copy');
  app.commandLine.appendSwitch('ignore-gpu-blocklist');
  app.commandLine.appendSwitch('enable-features', 'CanvasOopRasterization');
  if (process.platform === 'linux' && !app.commandLine.hasSwitch('ozone-platform') && !app.commandLine.hasSwitch('ozone-platform-hint')) {
    app.commandLine.appendSwitch('ozone-platform-hint', 'auto');
  }
}
// Linux: Taskleiste/Dock ordnen das Fenster über den Namen der .desktop-Datei zu (passt zu `desktopName` in package.json).
if (process.platform === 'linux') app.setDesktopName('quorum.desktop');

// Kommandozeile auswerten, bevor irgendetwas startet.
let detaching = false;
const launch = parseArgs(argvOf(process.argv), process.cwd());
if (launch.help) { process.stdout.write(HELP); app.exit(0); }
else if (launch.version) { process.stdout.write(app.getVersion() + '\n'); app.exit(0); }
else if (launch.errors.length) { process.stderr.write(launch.errors.map((e) => `quorum: ${e}`).join('\n') + '\n'); app.exit(2); }
else if (isTerminalMode(launch)) {
  // --tui / -p: das Terminal-Bundle läuft als reines Node (Electron-Binary im ELECTRON_RUN_AS_NODE-Modus) und übernimmt das Terminal.
  const child = spawn(process.execPath, [join(here, '../dist-cli/quorum.mjs'), ...argvOf(process.argv).filter((x) => !/^--(no-sandbox|ozone-|user-data-dir)/.test(x))], { stdio: 'inherit', env: { ...process.env, ELECTRON_RUN_AS_NODE: '1' } });
  child.on('exit', (code, sig) => app.exit(code ?? (sig ? 1 : 0)));
  child.on('error', (err) => { process.stderr.write(`quorum: ${err.message}\n`); app.exit(1); });
}
else if (app.isPackaged && process.stdin.isTTY && !process.env.QUORUM_DETACHED && process.platform !== 'win32') {
  // Aus dem Terminal gestartet (`quorum .`): vom Terminal lösen wie `code .`, damit die Shell frei bleibt. Beim AppImage ist der Mount nach Ende des Elternprozesses weg – dort die .AppImage-Datei neu starten.
  const self = process.env.APPIMAGE || process.execPath;
  spawn(self, argvOf(process.argv), { detached: true, stdio: 'ignore', env: { ...process.env, QUORUM_DETACHED: '1' } }).unref();
  detaching = true;
  app.exit(0);
}

// Nur eine Quorum-Instanz: ein zweiter Start öffnet in der laufenden Instanz ein Fenster bzw. den übergebenen Ordner.
const terminalOnly = detaching || launch.help || launch.version || launch.errors.length > 0 || isTerminalMode(launch);
const gotLock = terminalOnly ? false : app.requestSingleInstanceLock();
if (!gotLock) { if (!terminalOnly) app.quit(); }
else app.on('second-instance', (_e, argv, workingDirectory) => {
  if (!app.isReady()) return;
  handleSecondLaunch(parseArgs(argvOf(argv), workingDirectory || process.cwd()));
});

registerImageScheme();
app.whenReady().then(async () => {
  if (!gotLock) return;
  handleImageScheme();
  data = await loadAsync();
  syncHardwareAcceleration(data.settings.hardwareAcceleration);
  // Neustart: angedockte Panels (Terminal, Ordner, Agenten & Aufgaben, Änderungen) starten geschlossen.
  if (data.settings.dock?.panels) for (const p of Object.values(data.settings.dock.panels)) p.visible = false;
  registerIpc();
  // Hauptfenster so früh wie möglich erzeugen, bevor Tray, Inbox-Watcher oder das optionale Quick-Fenster gestartet werden.
  if (launch.folder) openFolderWindow(launch.folder, false);
  else if (launch.tray) {
    // Nur im Tray starten. Ist das Tray-Symbol nicht sichtbar, würde die App unsichtbar laufen: dann ein minimiertes Fenster zeigen.
    setupTray();
    void trayVisible().then((ok) => { if (!tray || !ok) createWindow().once('ready-to-show', function (this: BrowserWindow) { this.minimize(); }); });
  } else {
    createWindow();
  }
  if (!tray) setupTray();
  registerHotkey();
  ingestInbox();
  watchInbox(ingestInbox);
  // Verstecktes Schnell-Prompt-Fenster erst nach dem Start aufwärmen, damit der Cold-Start keinen zweiten Renderer blockiert.
  setTimeout(() => {
    if (!quitting && (!quickWin || quickWin.isDestroyed())) {
      createQuickWindow();
    }
  }, 3000);
  // Nach dem Start im Hintergrund prüfen (wenn aktiviert)
  setTimeout(() => {
    if (data?.settings.autoCheckUpdate !== false) void checkUpdate(data?.settings.updateChannel).catch(() => {});
  }, 4000);
  app.on('activate', () => { if (allWindows().length === 0) createWindow(); });
});
// Signals use the same cleanup path as a normal quit, including owned local servers.
for (const sig of ['SIGTERM', 'SIGINT', 'SIGHUP'] as const) process.on(sig, () => app.quit());
// Kontextmenü (Kopieren/Einfügen …) – randlose Fenster haben standardmäßig keines.
app.on('web-contents-created', (_e, wc) => {
  wc.on('context-menu', (_ev, p) => {
    const items: Electron.MenuItemConstructorOptions[] = [];
    if (p.isEditable) {
      items.push(
        { role: 'cut', label: tr('Ausschneiden', 'Cut'), enabled: p.editFlags.canCut },
        { role: 'copy', label: tr('Kopieren', 'Copy'), enabled: p.editFlags.canCopy },
        { role: 'paste', label: tr('Einfügen', 'Paste'), enabled: p.editFlags.canPaste },
        { type: 'separator' },
        { role: 'selectAll', label: tr('Alles auswählen', 'Select all') },
      );
    } else if (p.selectionText) items.push({ role: 'copy', label: tr('Kopieren', 'Copy') }, { role: 'selectAll', label: tr('Alles auswählen', 'Select all') });
    else if (p.linkURL) items.push({ label: tr('Link kopieren', 'Copy link'), click: () => clipboard.writeText(p.linkURL) });
    else items.push({ role: 'selectAll', label: tr('Alles auswählen', 'Select all') });
    Menu.buildFromTemplate(items).popup();
  });
});
app.on('will-quit', () => globalShortcut.unregisterAll());
// Der Hub läuft im Tray weiter (Hotkey bleibt aktiv); beendet wird über das Tray-Menü bzw. Strg+Q.
app.on('window-all-closed', () => { if (!tray) app.quit(); });
