import { markProfileReady } from './tauri';
import { enabledProviders, isProviderEnabled, orderedProviders } from '@shared/catalog';
import { recoverChats } from '@shared/chat-host/recovery';
import { compactionPrompt, compactionSummary, estimateTokens, handoff, planCompaction } from '@shared/chat-context';
import { chatMode, modeOptions } from '@shared/chat-modes';
import { useRef } from 'react';
import { create } from 'zustand';
import { DEFAULT_OPTIONS, DIRECT_MESSAGES, PROVIDERS, canonicalModel, defaultDock, defaultTerminal, isTextOnly, modelChoices, selectModelOptions } from '@shared/catalog';
import type {
  Attachment, ChatListSettings, CliUsage, DockPos, ImportedSession, ChatSession, HubEvent, PanelId, Message, MultiConfig, MultiEvent, MultiRunRecord, Persisted, ProviderId, ProviderOptions, ProviderStatus, RunRequest, UpdateChannel, UpdateState, UsageReport,
} from '@shared/types';
import { hub, uid } from './api';
import { queryCliUsage } from './cliUsage';
import { currentMeters, limitUsage } from './usageMeters';
import { applyEvent, messageText } from './reduce';

export interface ChatBanner {
  kind: 'info' | 'error';
  text: string;
  /** Zusätzlicher Knopf im Banner. */
  action?: 'undo-compact';
}

interface RunRoute { sessionId: string; messageId: string; provider: ProviderId }

interface State {
  ready: boolean;
  /** Projektordner des aktuell angezeigten Chats/Teams – Terminal, Dateien und Änderungen beziehen sich darauf. */
  activeCwd: string;
  settingsTab: string | null;
  openSettings: (tab?: string) => void;
  closeSettings: () => void;
  setActiveCwd: (cwd: string) => void;
  applyRemote: (d: Persisted) => void;
  togglePanel: (id: PanelId) => void;
  /** Panel, das gerade als schwebende Insel im Vollbild angezeigt wird (nicht persistent). */
  maximizedPanel: PanelId | null;
  setMaximizedPanel: (id: PanelId | null) => void;
  movePanel: (id: PanelId, pos: DockPos) => void;
  resizeDock: (pos: DockPos, size: number) => void;
  data: Persisted;
  statuses: Partial<Record<ProviderId, ProviderStatus>>;
  runs: Record<string, RunRoute>; // runId -> Ziel
  init: () => Promise<void>;
  refreshStatus: (id: ProviderId, force?: boolean) => Promise<void>;

  setSettings: (patch: Partial<Persisted['settings']>) => void;
  setProviderDefaults: (id: ProviderId, patch: ProviderOptions) => void;
  touchProject: (cwd: string) => void;
  addProject: (cwd: string) => void;
  removeProject: (cwd: string) => void;
  moveProject: (from: string, to: string) => void;
  moveSession: (id: string, to: string) => void;
  restoreProject: (cwd: string) => void;

  newSession: (init?: Partial<ChatSession>, fresh?: boolean) => string;
  patchSession: (id: string, patch: Partial<ChatSession>) => void;
  deleteSession: (id: string) => void;
  importSessions: (items: ImportedSession[]) => void;
  autoImport: () => Promise<void>;
  /** Zuletzt gelesene Limits aus /usage (Claude Code, Antigravity) – wird im Hintergrund aktualisiert. */
  cliUsage: Partial<Record<'claude' | 'antigravity', CliUsage>>;
  cliUsageBusy: Partial<Record<'claude' | 'antigravity', boolean>>;
  refreshCliUsage: (p?: 'claude' | 'antigravity') => Promise<void>;
  send: (sessionId: string, text: string, opts?: { images?: string[]; attachments?: Attachment[]; files?: import('@shared/types').MessageFile[]; review?: RunRequest['review']; continueLast?: boolean; fork?: boolean }) => void;
  cancel: (sessionId: string) => void;
  isRunning: (sessionId: string) => boolean;
  /** Nachrichten, die auf das Ende des laufenden Laufs warten (je Chat). */
  queued: Record<string, { id: string; text: string; images?: string[]; attachments?: Attachment[]; files?: import('@shared/types').MessageFile[] }[]>;
  /** Sendet auch während eines Laufs: direkt zustellen (wenn der Anbieter es kann) oder einreihen. */
  submit: (sessionId: string, text: string, opts?: { images?: string[]; attachments?: Attachment[]; files?: import('@shared/types').MessageFile[]; mode?: 'direct' | 'queue' }) => Promise<boolean>;
  unqueue: (sessionId: string, id: string) => void;
  sendQueuedNow: (sessionId: string, id: string) => Promise<void>;
  /** Chat-Optionen (Seitenpanel) – wird in der Titelleiste umgeschaltet. */
  chatOptionsOpen: boolean;
  toggleChatOptions: (v?: boolean) => void;
  /** Terminal-Sichtbarkeit pro Chat (nicht global für die gesamte App). */
  chatTerminals: Record<string, boolean>;
  toggleChatTerminal: (sessionId: string, open?: boolean) => void;
  /** Aktives 3D-Projekt für Sidebar ↔ 3D-Studio Synchronisierung. */
  threeDProjectId: string;
  threeDRevision: number;
  setThreeDProjectId: (id: string) => void;
  bumpThreeDRevision: () => void;
  /** IDE-Sidebar ↔ WorkspaceEditor / PlanWorkspace Synchronisierung. */
  ideRootPath: string;
  setIdeRootPath: (root: string) => void;
  /** Der IDE-Bereich hat ungespeicherte Änderungen (Editor oder Plan). */
  ideDirty: boolean;
  ideWorkspaceRequest: number;
  requestIdeWorkspace: () => void;
  ideOpenFile: { path: string; seq: number } | null;
  openIdeFile: (path: string) => void;
  ideQuickAction: { kind: 'files' | 'content'; seq: number } | null;
  triggerIdeQuickAction: (kind: 'files' | 'content') => void;
  idePlanAction: { kind: 'select' | 'new' | 'import'; id?: string; seq: number } | null;
  triggerIdePlanAction: (kind: 'select' | 'new' | 'import', id?: string) => void;

  createMulti: (config: MultiConfig, title?: string) => string;
  startMulti: (id: string) => void;
  stopMulti: (id: string) => void;
  patchMulti: (id: string, patch: Partial<MultiRunRecord>) => void;
  deleteMulti: (id: string) => void;
  savePreset: (name: string, config: MultiConfig) => void;
  deletePreset: (id: string) => void;

  updaterState: UpdateState;
  checkUpdate: (channel?: UpdateChannel) => Promise<UpdateState>;
  downloadUpdate: () => Promise<boolean>;
  installUpdate: () => Promise<boolean>;
  setChatListSettings: (patch: Partial<ChatListSettings>) => void;
  /** Verlauf des Chats vom aktuellen Modell zusammenfassen lassen und durch die Zusammenfassung ersetzen. */
  compact: (sessionId: string, request?: { focus?: string; auto?: boolean }) => Promise<boolean>;
  compactUndo: Record<string, { messages: Message[]; providerSessions: ChatSession['providerSessions']; summaryId: string; kept: number }>;
  undoCompact: (sessionId: string) => boolean;
  compacting: Record<string, boolean>;
  /** Kurze Hinweise über dem Eingabefeld (z. B. Wechsel auf ein Ausweich-Modell, Fehler beim Kompaktieren). */
  banners: Record<string, ChatBanner>;
  setBanner: (sessionId: string, banner: ChatBanner | null) => void;
  /** Bei erreichtem Limit: zum nächsten Ausweich-Modell wechseln und die letzte Anfrage wiederholen. */
  switchToFallback: (sessionId: string, retry?: boolean) => boolean;
  /** Prüft das Prozent-Limit des Chats vor einem neuen Lauf. true = senden, false = gestoppt (Hinweis wurde gezeigt). */
  checkLimit: (sessionId: string) => Promise<boolean>;
  refreshLimits: (provider: ProviderId) => Promise<void>;
  codexLimits: UsageReport['codexLimits'] | null;
  codexLimitsAt: number;
}

const emptyData = (): Persisted => ({
  version: 1,
  settings: {
    theme: 'dark', language: navigator.language.startsWith('de') ? 'de' : 'en', hardwareAcceleration: true, autoImport: true, sidebarPinned: true, quickHotkey: 'CommandOrControl+Shift+Space', dock: defaultDock(), terminal: defaultTerminal(), accent: '#7c8cff', defaultProvider: 'claude', defaultCwd: '', binaries: {},
    providerDefaults: { claude: { ...DEFAULT_OPTIONS.claude }, codex: { ...DEFAULT_OPTIONS.codex }, antigravity: { ...DEFAULT_OPTIONS.antigravity }, kimi: { ...DEFAULT_OPTIONS.kimi }, opencode: {}, ollama: {}, local: {}, api: {}, acp: { permission: 'readonly' } },
    updateChannel: 'release', autoCheckUpdate: true,
    threed: { preferredTool: 'blockbench', defaultExportFormat: 'glb', autoExport: true },
    chatList: { groupBy: 'project', sortBy: 'updated', sortOrder: 'desc' },
  },
  recentProjects: [], projects: [], hidden: [], dismissed: [], sessions: [], multiRuns: [], presets: [],
});

const titleOf = (t: string) => (t.replace(/\s+/g, ' ').trim().slice(0, 56) || 'Neuer Chat');


/** Zeichenbudget des Kontexts, der einem Anbieter bei der Übergabe mitgegeben wird. */
const HANDOFF_BUDGET = 24_000;
/** Zeichenbudget des Verlaufs, den das Modell beim Kompaktieren zu lesen bekommt. */
const COMPACT_BUDGET = 120_000;
/** So viel Text der jüngsten Nachrichten bleibt beim Kompaktieren wörtlich erhalten. */
const COMPACT_KEEP_CHARS = 8_000;
const AUTO_COMPACT_TOKENS = 60_000;

/** Nachrichten, die seit der letzten Antwort des aktuellen Anbieters von einem anderen Anbieter geschrieben wurden (sonst leer). */
function missedMessages(s: ChatSession): Message[] {
  let idx = -1;
  for (let i = s.messages.length - 1; i >= 0; i--) {
    const m = s.messages[i];
    if (m.role === 'assistant' && (m.provider === undefined || m.provider === s.provider)) { idx = i; break; }
  }
  const rest = s.messages.slice(idx + 1);
  return rest.some((m) => m.role === 'assistant' && m.provider !== undefined && m.provider !== s.provider) ? rest : [];
}

/** Läufe ohne Chat-Ziel (z. B. Zusammenfassung beim Kompaktieren): Events gehen direkt an den Sammler. */
const collectors = new Map<string, (e: HubEvent, sequence?: number) => void>();
/** Fehlertexte, die auf ein erreichtes Nutzungs-/Ratenlimit hindeuten. */
const LIMIT_RE = /usage limit|rate.?limit|limit (has been )?(reached|exceeded)|hit your (usage )?limit|out of (extra )?usage|quota|too many requests|\b429\b|resource.?exhausted|insufficient[_ ]credits?|credit balance|overloaded|billing/i;

/** Anbieter und Optionen eines neuen Chats: die zuletzt genutzte Auswahl gilt vor den Anbieter-Standards. */
function startChoice(settings: Persisted['settings'], init?: Partial<ChatSession>): Pick<ChatSession, 'provider' | 'options'> {
  const last = settings.rememberLastChat === false ? undefined : settings.lastChat;
  const enabled = enabledProviders(settings.providerOrder, settings.disabledProviders);
  const pickEnabled = (candidate?: ProviderId): ProviderId | undefined => (
    candidate && isProviderEnabled(candidate, settings.disabledProviders) ? candidate : undefined
  );
  const provider = init?.provider
    ?? pickEnabled(last?.provider)
    ?? pickEnabled(settings.defaultProvider)
    ?? enabled[0]
    ?? orderedProviders(settings.providerOrder)[0];
  const lastMode = last ? chatMode(last.options) : 'text';
  // Die Bild-Engine gehört zum Anbieter; bei einem anderen Anbieter startet der Chat deshalb als Text.
  const carried: ProviderOptions = { ...settings.providerDefaults[provider], chatMode: lastMode === 'image' ? 'text' : lastMode };
  const base = last?.provider === provider ? last.options : carried;
  const options = { ...base, ...init?.options };
  return { provider, options: init?.options?.chatMode ? modeOptions(options, init.options.chatMode) : options };
}

const fallbackList = (s: ChatSession, settings: Persisted['settings']) => (
  (s.fallbacks ?? settings.fallbacks ?? []).filter((entry) => isProviderEnabled(entry.provider, settings.disabledProviders))
);

let autoImporting = false;
let lastRemote: Persisted | null = null;
let lastSavedData: Persisted | null = null;
const localMultiIds = new Set<string>();
/** Zeitpunkt des letzten Leseversuchs der Limit-Werte je Anbieter (auch fehlgeschlagene) – verhindert Endlos-Nachlesen. */
const limitsTriedAt = new Map<string, number>();

/** Liefert die CLI nur einen Teil der Limits, bleiben die zuletzt gelesenen übrigen Werte stehen statt zu verschwinden. */
function withKnownMeters(next: CliUsage, previous: CliUsage | undefined): CliUsage {
  if (!next.ok || !next.partial || !previous?.ok) {
    return next;
  }
  const key = (meter: CliUsage['meters'][number]) => `${meter.group ?? ''}|${meter.label}`;
  const fresh = new Set(next.meters.map(key));
  return { ...next, meters: [...next.meters, ...previous.meters.filter((meter) => !fresh.has(key(meter)))] };
}

export const useHub = create<State>((set, get) => {
  const mutData = (fn: (d: Persisted) => Persisted) => set((s) => ({ data: fn(s.data) }));
  const mutSession = (id: string, fn: (s: ChatSession) => ChatSession) =>
    mutData((d) => ({ ...d, sessions: d.sessions.map((s) => (s.id === id ? fn(s) : s)) }));
  /** Merkt sich Anbieter, Modus, Modell, Berechtigungen und Effort des Chats als Vorlage für den nächsten neuen Chat. */
  const rememberChoice = (id: string) => {
    const s = get().data.sessions.find((x) => x.id === id);
    const last = get().data.settings.lastChat;
    if (!s || chatMode(s.options) === 'model' || (last?.provider === s.provider && last.options === s.options)) {
      return;
    }
    mutData((d) => ({ ...d, settings: { ...d.settings, lastChat: { provider: s.provider, options: s.options } } }));
  };
  const mutMulti = (id: string, fn: (r: MultiRunRecord) => MultiRunRecord) =>
    mutData((d) => ({ ...d, multiRuns: d.multiRuns.map((r) => (r.id === id ? { ...fn(r), updatedAt: Date.now() } : r)) }));

  return {
    ready: false,
    activeCwd: '',
    settingsTab: null,
    chatTerminals: {},
    toggleChatTerminal: (sessionId, open) => set((state) => {
      const next = open ?? !state.chatTerminals[sessionId];
      return { chatTerminals: { ...state.chatTerminals, [sessionId]: next } };
    }),
    threeDProjectId: '',
    threeDRevision: 0,
    setThreeDProjectId: (id) => set({ threeDProjectId: id }),
    bumpThreeDRevision: () => set((state) => ({ threeDRevision: state.threeDRevision + 1 })),
    ideRootPath: '',
    setIdeRootPath: (ideRootPath) => set({ ideRootPath }),
    ideDirty: false,
    ideWorkspaceRequest: 0,
    requestIdeWorkspace: () => set((state) => ({ ideWorkspaceRequest: state.ideWorkspaceRequest + 1 })),
    ideOpenFile: null,
    openIdeFile: (path) => set((state) => ({ ideOpenFile: { path, seq: (state.ideOpenFile?.seq ?? 0) + 1 } })),
    ideQuickAction: null,
    triggerIdeQuickAction: (kind) => set((state) => ({ ideQuickAction: { kind, seq: (state.ideQuickAction?.seq ?? 0) + 1 } })),
    idePlanAction: null,
    triggerIdePlanAction: (kind, id) => set((state) => ({ idePlanAction: { kind, id, seq: (state.idePlanAction?.seq ?? 0) + 1 } })),
    openSettings: (tab = 'general') => set({ settingsTab: tab }),
    closeSettings: () => set({ settingsTab: null }),
    setActiveCwd: (cwd) => { if (get().activeCwd !== cwd) set({ activeCwd: cwd }); },
    data: emptyData(),
    statuses: {},
    runs: {},

    async init() {
      const data = await hub.load();
      data.projects ??= [];
      data.hidden ??= [];
      // Migration: der ChatGPT-Anbieter wurde entfernt – alte ChatGPT-Chats bleiben lesbar und laufen mit dem Standard-Anbieter weiter.
      const gone = (p: string) => p === 'chatgpt';
      const fallback: ProviderId = gone(data.settings.defaultProvider) ? 'claude' : data.settings.defaultProvider;
      if (gone(data.settings.defaultProvider)) data.settings.defaultProvider = 'claude';
      delete (data.settings.providerDefaults as Record<string, unknown>).chatgpt;
      delete (data.settings.binaries as Record<string, unknown>).chatgpt;
      data.sessions = data.sessions.map((s) => (gone(s.provider)
        ? { ...s, provider: fallback, options: { ...data.settings.providerDefaults[fallback] }, messages: s.messages.map((m) => (m.provider && gone(m.provider) ? { ...m, provider: undefined } : m)) }
        : s));
      data.settings.providerDefaults.acp ??= { ...DEFAULT_OPTIONS.acp };
      data.settings.providerDefaults.kimi ??= { ...DEFAULT_OPTIONS.kimi };
      data.settings.providerDefaults.opencode ??= {};
      data.settings.providerDefaults.ollama ??= {};
      data.settings.sidebarPinned ??= true;
      data.settings.quickHotkey ??= 'CommandOrControl+Shift+Space';
      data.settings.dock = { panels: { ...defaultDock().panels, ...data.settings.dock?.panels }, sizes: { ...defaultDock().sizes, ...data.settings.dock?.sizes } };
      data.dismissed ??= [];
      data.settings.terminal = { ...defaultTerminal(), ...data.settings.terminal };
      data.settings.autoImport ??= true;
      // Migration: Antigravity-Modus "accept-edits" lehnt Shell-Befehle headless ab -> neuer Standard.
      // Außerdem werden alte "-xhigh"-Modell-IDs auf Basismodell + Effort "xhigh" umgestellt.
      const mig = (o: { permission?: string; model?: string; effort?: string }) => {
        if (o.permission === 'accept-edits') {
          o.permission = 'allow-commands';
        }
        if (o.model && /-xhigh$/i.test(o.model) && !o.effort) {
          o.model = o.model.replace(/-xhigh$/i, '');
          o.effort = 'xhigh';
        }
      };
      mig(data.settings.providerDefaults.antigravity);
      if (data.settings.lastChat?.provider === 'antigravity') {
        mig(data.settings.lastChat.options);
      }
      data.sessions.forEach((s) => { if (s.provider === 'antigravity') mig(s.options); });
      // Beim Start hängende "laufende" Zustände bereinigen.
      data.sessions = data.sessions.filter((x) => x.messages.length > 0);
      data.multiRuns = data.multiRuns.map((r) => (r.status === 'running' ? { ...r, status: 'stopped', turns: r.turns.map((t) => ({ ...t, running: false })) } : r));
      set({ data, ready: true });
      lastSavedData = data;
      markProfileReady();
      // Primären Anbieter sofort abfragen, die übrigen kurz nach dem ersten Paint entkoppelt laden.
      const enabled = enabledProviders(data.settings.providerOrder, data.settings.disabledProviders);
      const primaryProvider = data.settings.lastChat?.provider ?? data.settings.defaultProvider;
      const ordered = primaryProvider && enabled.includes(primaryProvider)
        ? [primaryProvider, ...enabled.filter((id) => id !== primaryProvider)]
        : enabled;
      if (ordered[0]) {
        void get().refreshStatus(ordered[0]);
      }
      if (ordered.length > 1) {
        setTimeout(() => {
          for (const id of ordered.slice(1)) {
            void get().refreshStatus(id);
          }
        }, 150);
      }
    },

    async refreshStatus(id, force) {
      const st = await hub.providerStatus(id, force);
      set((s) => ({ statuses: { ...s.statuses, [id]: st } }));
    },

    applyRemote(remote) {
      // Änderungen aus einem anderen Fenster übernehmen – laufende lokale Läufe dabei nicht überschreiben.
      set((st) => {
        const running = new Set(Object.values(st.runs).map((r) => r.sessionId));
        const local = new Map(st.data.sessions.filter((s) => running.has(s.id)).map((s) => [s.id, s]));
        const sessions = remote.sessions.map((s) => local.get(s.id) ?? s);
        for (const [id, s] of local) if (!sessions.some((x) => x.id === id)) sessions.unshift(s);
        const localMulti = new Map(st.data.multiRuns.filter((r) => localMultiIds.has(r.id) && r.status === 'running').map((r) => [r.id, r]));
        const multiRuns = remote.multiRuns.map((r) => localMulti.get(r.id) ?? r);
        const next = { ...remote, sessions, multiRuns };
        lastRemote = next; // vor den Subscribern setzen, damit das Ergebnis nicht zurückgespeichert/-gesendet wird
        lastSavedData = next;
        return { data: next };
      });
    },
    maximizedPanel: null,
    setMaximizedPanel: (id) => set({ maximizedPanel: id }),
    togglePanel(id) {
      if (get().maximizedPanel === id) set({ maximizedPanel: null });
      mutData((d) => ({ ...d, settings: { ...d.settings, dock: { ...d.settings.dock, panels: { ...d.settings.dock.panels, [id]: { ...d.settings.dock.panels[id], visible: !d.settings.dock.panels[id].visible } } } } }));
    },
    movePanel(id, pos) {
      mutData((d) => ({ ...d, settings: { ...d.settings, dock: { ...d.settings.dock, panels: { ...d.settings.dock.panels, [id]: { ...d.settings.dock.panels[id], pos, visible: true } } } } }));
    },
    resizeDock(pos, size) {
      mutData((d) => ({ ...d, settings: { ...d.settings, dock: { ...d.settings.dock, sizes: { ...d.settings.dock.sizes, [pos]: Math.round(size) } } } }));
    },
    setSettings(patch) { mutData((d) => ({ ...d, settings: { ...d.settings, ...patch } })); },
    setProviderDefaults(id, patch) {
      mutData((d) => ({ ...d, settings: { ...d.settings, providerDefaults: { ...d.settings.providerDefaults, [id]: { ...d.settings.providerDefaults[id], ...patch } } } }));
    },
    touchProject(cwd) {
      if (!cwd) return;
      mutData((d) => ({ ...d, recentProjects: [cwd, ...d.recentProjects.filter((p) => p !== cwd)].slice(0, 12) }));
    },

    newSession(init, fresh) {
      const choice = startChoice(get().data.settings, init);
      // Ein leerer Chat (noch kein Prompt) wird wiederverwendet statt einen weiteren anzulegen.
      const empty = fresh ? undefined : get().data.sessions.find((x) => x.messages.length === 0);
      if (empty) {
        if (init?.cwd) {
          get().addProject(init.cwd);
        }
        mutSession(empty.id, (x) => ({ ...x, ...init, ...choice, modeSettings: undefined }));
        return empty.id;
      }
      const s: ChatSession = {
        id: uid(), title: 'Neuer Chat', cwd: '', providerSessions: {}, messages: [], createdAt: Date.now(), updatedAt: Date.now(),
        ...init, ...choice,
      };
      mutData((d) => ({ ...d, sessions: [s, ...d.sessions] }));
      return s.id;
    },
    addProject(cwd) {
      if (cwd) mutData((d) => ({ ...d, hidden: d.hidden.filter((h) => h !== cwd), projects: d.projects.includes(cwd) ? d.projects : [...d.projects, cwd] }));
    },
    /** Ordner eines Projekts ändern: alle Chats des Projekts ziehen um. Die CLI-Sessions hängen am alten Ordner, deshalb starten sie neu (Verlauf bleibt im Hub). */
    moveProject(from, to) {
      if (!to || from === to) return;
      mutData((d) => ({
        ...d,
        projects: [...new Set(d.projects.map((p) => (p === from ? to : p)).concat(to))],
        hidden: d.hidden.filter((h) => h !== to),
        sessions: d.sessions.map((s) => (s.cwd === from ? { ...s, cwd: to, providerSessions: {} } : s)),
      }));
    },
    /** Ordner eines einzelnen Chats ändern (landet damit im anderen Projekt). */
    moveSession(id, to) {
      if (!to) return;
      get().addProject(to);
      mutSession(id, (s) => (s.cwd === to ? s : { ...s, cwd: to, providerSessions: {} }));
    },
    removeProject(cwd) { mutData((d) => ({ ...d, projects: d.projects.filter((p) => p !== cwd), hidden: d.hidden.includes(cwd) ? d.hidden : [...d.hidden, cwd] })); },
    restoreProject(cwd) { get().addProject(cwd); },
    patchSession(id, patch) {
      mutSession(id, (s) => ({ ...s, ...patch }));
      if (patch.provider || patch.options) {
        rememberChoice(id);
      }
    },
    deleteSession(id) {
      get().cancel(id);
      void hub.chatForget(id);
      // Gelöschte Chats nicht wieder automatisch importieren.
      mutData((d) => {
        const s = d.sessions.find((x) => x.id === id);
        const keys = s ? Object.entries(s.providerSessions).map(([p, sid]) => `${p}:${sid}`) : [];
        return { ...d, dismissed: [...new Set([...d.dismissed, ...keys])], sessions: d.sessions.filter((x) => x.id !== id) };
      });
    },

    importSessions(items) {
      mutData((d) => {
        const have = new Set(d.sessions.flatMap((s) => Object.entries(s.providerSessions).map(([p, id]) => `${p}:${id}`)));
        const added: ChatSession[] = items.filter((i) => !have.has(`${i.entry.provider}:${i.entry.sessionId}`)).map((i) => ({
          id: uid(), title: i.entry.title, cwd: i.entry.cwd, provider: i.entry.provider, options: { ...d.settings.providerDefaults[i.entry.provider] },
          providerSessions: { [i.entry.provider]: i.entry.sessionId }, messages: i.messages,
          createdAt: i.messages[0]?.createdAt ?? i.entry.updatedAt, updatedAt: i.entry.updatedAt,
        }));
        return { ...d, sessions: [...d.sessions, ...added].sort((a, b) => b.updatedAt - a.updatedAt) };
      });
    },

    cliUsage: {},
    cliUsageBusy: {},
    async refreshCliUsage(only) {
      const targets = only ? [only] : (['claude', 'antigravity'] as const);
      for (const p of targets) {
        const st = get().statuses[p];
        if (!st?.installed) { limitsTriedAt.set(p, Date.now()); continue; }
        if (get().cliUsageBusy[p]) continue;
        set((s) => ({ cliUsageBusy: { ...s.cliUsageBusy, [p]: true } }));
        try {
          const res = withKnownMeters(await queryCliUsage(p, ''), get().cliUsage[p]);
          // Ein fehlgeschlagener Versuch überschreibt keine bereits gelesenen Werte.
          if (res.ok || !get().cliUsage[p]?.ok) set((s) => ({ cliUsage: { ...s.cliUsage, [p]: res } }));
        } finally { limitsTriedAt.set(p, Date.now()); set((s) => ({ cliUsageBusy: { ...s.cliUsageBusy, [p]: false } })); }
      }
    },
    async autoImport() {
      // Nicht während eigener Läufe importieren, damit Hub-Chats nicht doppelt auftauchen.
      if (autoImporting || !get().data.settings.autoImport || Object.keys(get().runs).length || get().data.multiRuns.some((r) => r.status === 'running')) return;
      autoImporting = true;
      try {
        const list = await hub.importList();
        const d = get().data;
        const known = new Set([...d.dismissed, ...d.sessions.flatMap((s) => Object.entries(s.providerSessions).map(([p, id]) => `${p}:${id}`))]);
        const fresh = list.filter((e) => !known.has(`${e.provider}:${e.sessionId}`));
        for (let i = 0; i < fresh.length; i += 10) get().importSessions(await hub.importLoad(fresh.slice(i, i + 10)));
      } catch { /* nächster Versuch beim nächsten Intervall */ } finally { autoImporting = false; }
    },

    isRunning: (sessionId) => Object.values(get().runs).some((r) => r.sessionId === sessionId),

    send(sessionId, text, opts = {}) {
      const s = get().data.sessions.find((x) => x.id === sessionId);
      if (!s || get().isRunning(sessionId)) return;
      const runId = uid();
      const userMsg: Message = { id: uid(), role: 'user', blocks: [{ kind: 'text', text }], images: opts.images, attachments: opts.attachments, files: opts.files, createdAt: Date.now() };
      const asst: Message = { id: uid(), role: 'assistant', provider: s.provider, model: s.options.imageGen ? undefined : s.options.model, blocks: [], createdAt: Date.now() };
      const mode = chatMode(s.options);
      rememberChoice(sessionId);
      if (mode === 'model') {
        mutSession(sessionId, (x) => ({ ...x, title: x.messages.length === 0 ? titleOf(text) : x.title, messages: [...x.messages, userMsg, asst], updatedAt: Date.now() }));
        set((st) => ({ runs: { ...st.runs, [runId]: { sessionId, messageId: asst.id, provider: s.provider } } }));
        launchChatRun(sessionId, asst.id, { runId, provider: s.provider, prompt: text, cwd: s.cwd, options: s.options, modelProjectId: s.modelProjectId, images: opts.images, attachments: opts.attachments });
        return;
      }
      if (mode === 'image' && !s.options.imageGen) return;
      // Bildmodus: Anfrage geht an die Bild-Engine; das zuletzt erzeugte Bild des Chats dient als Referenz für Änderungswünsche.
      if (s.options.imageGen) {
        const lastImage = [...s.messages].reverse().flatMap((m) => [...m.blocks].reverse()).find((b) => b.kind === 'image') as { path: string } | undefined;
        mutSession(sessionId, (x) => ({ ...x, title: x.messages.length === 0 ? titleOf(text) : x.title, messages: [...x.messages, userMsg, asst], updatedAt: Date.now() }));
        set((st) => ({ runs: { ...st.runs, [runId]: { sessionId, messageId: asst.id, provider: s.provider } } }));
        launchChatRun(sessionId, asst.id, { runId, provider: s.provider, prompt: text, cwd: s.cwd, options: s.options, imageGen: s.options.imageGen, images: [...(lastImage ? [lastImage.path] : []), ...(opts.images ?? [])], attachments: opts.attachments });
        return;
      }
      const providerSession = s.providerSessions[s.provider];
      const isApi = isTextOnly(s.provider);
      // Wurde zwischenzeitlich von einem anderen Anbieter geantwortet, bekommt die fortgesetzte Session die verpassten Nachrichten als Kontext.
      const missed = providerSession && !opts.continueLast ? missedMessages(s) : [];
      const needsContext = !isApi && !opts.continueLast && s.messages.length > 0 && (!providerSession || missed.length > 0);
      const given = needsContext ? handoff(missed.length ? missed : s.messages, s.provider, get().data.settings.language, HANDOFF_BUDGET, s.cwd) : undefined;
      const prompt = given ? given.text + text : text;
      // Nur ein echter Anbieterwechsel wird im Chat als Übergabe markiert – nicht das Fortsetzen nach dem Kompaktieren.
      if (given && given.from !== s.provider) asst.handoff = { from: given.from, messages: given.messages, tokens: given.tokens };
      // Ollama-Chat (API) hat keine eigene Session: der Verlauf kommt aus dem Hub.
      const history = isApi ? s.messages.slice(-40).map((m) => ({ role: m.role === 'assistant' ? 'assistant' as const : 'user' as const, content: m.role === 'system' ? `[Zusammenfassung des früheren Verlaufs]\n${messageText(m)}` : messageText(m) })).filter((m) => m.content) : undefined;
      mutSession(sessionId, (x) => ({
        ...x, title: x.messages.length === 0 ? titleOf(text) : x.title, messages: [...x.messages, userMsg, asst], updatedAt: Date.now(),
      }));
      set((st) => ({ runs: { ...st.runs, [runId]: { sessionId, messageId: asst.id, provider: s.provider } } }));
      get().touchProject(s.cwd);
      launchChatRun(sessionId, asst.id, {
        runId, provider: s.provider, prompt, cwd: s.cwd, options: s.options, images: opts.images, attachments: opts.attachments, review: opts.review, history, live: DIRECT_MESSAGES[s.provider] && s.options.liveInput !== false,
        resume: providerSession || opts.continueLast ? { sessionId: opts.continueLast ? undefined : providerSession, continueLast: opts.continueLast, fork: opts.fork } : undefined,
      });
    },

    cancel(sessionId) {
      // Stopp bricht auch die wartenden Nachrichten ab – sonst würde direkt die nächste starten.
      set((st) => ({ queued: { ...st.queued, [sessionId]: [] } }));
      for (const [runId, r] of Object.entries(get().runs)) if (r.sessionId === sessionId) void hub.cancel(runId);
    },

    queued: {},
    chatOptionsOpen: false,
    toggleChatOptions: (v) => set((st) => ({ chatOptionsOpen: v ?? !st.chatOptionsOpen })),
    unqueue(sessionId, id) { set((st) => ({ queued: { ...st.queued, [sessionId]: (st.queued[sessionId] ?? []).filter((q) => q.id !== id) } })); },
    /** Zieht eine wartende Nachricht vor: direkt in den laufenden Lauf zustellen, wenn der Anbieter das kann – sonst den Lauf abbrechen, sodass sie als Nächstes gesendet wird. */
    async sendQueuedNow(sessionId, id) {
      const s = get().data.sessions.find((x) => x.id === sessionId);
      const item = get().queued[sessionId]?.find((q) => q.id === id);
      if (!s || !item) return;
      const rest = () => (get().queued[sessionId] ?? []).filter((q) => q.id !== id);
      if (!get().isRunning(sessionId)) {
        set((st) => ({ queued: { ...st.queued, [sessionId]: rest() } }));
        get().send(sessionId, item.text, { images: item.images, attachments: item.attachments, files: item.files });
        return;
      }
      const runIds = Object.entries(get().runs).filter(([, r]) => r.sessionId === sessionId).map(([runId]) => runId);
      const mode = chatMode(s.options);
      const direct = (mode === 'text' || mode === 'coding') && !item.images?.length && !item.attachments?.length && !item.files?.length && DIRECT_MESSAGES[s.provider] && s.options.liveInput !== false;
      if (direct && runIds[0]) {
        if (await hub.inject(runIds[0], item.text).catch(() => false)) {
          set((st) => ({ queued: { ...st.queued, [sessionId]: rest() } }));
          return;
        }
        // Während des Zustellversuchs kann der Lauf geendet und die Warteschlange den Eintrag schon selbst gesendet haben.
        if (!get().queued[sessionId]?.some((q) => q.id === id)) { return; }
        if (!get().isRunning(sessionId)) {
          set((st) => ({ queued: { ...st.queued, [sessionId]: rest() } }));
          get().send(sessionId, item.text, { images: item.images, attachments: item.attachments, files: item.files });
          return;
        }
      }
      // Nach vorn stellen und nur den Lauf beenden: beim Ende eines Laufs wird automatisch der erste wartende Eintrag gesendet.
      set((st) => ({ queued: { ...st.queued, [sessionId]: [item, ...rest()] } }));
      for (const [runId, r] of Object.entries(get().runs)) if (r.sessionId === sessionId) { interruptedRuns.add(runId); void hub.cancel(runId); }
    },
    async submit(sessionId, text, opts = {}) {
      const s = get().data.sessions.find((x) => x.id === sessionId);
      if (!s) return false;
      // Läuft gerade ein Kompaktieren, wird eingereiht: sonst ginge die Nachricht mit dem unverdichteten Verlauf vor der wartenden raus.
      if (!get().isRunning(sessionId) && !get().compacting[sessionId]) {
        if (!(await get().checkLimit(sessionId))) return false;
        // Anbieter ohne eigene Sitzung bekommen den Verlauf bei jeder Anfrage komplett mit: rechtzeitig verdichten statt abschneiden.
        const compaction = get().data.settings.compaction;
        if (compaction?.auto !== false && isTextOnly(s.provider) && estimateTokens(s.messages) > (compaction?.thresholdTokens ?? AUTO_COMPACT_TOKENS)) {
          await get().compact(sessionId, { auto: true });
        }
        // Währenddessen kann ein anderer Lauf gestartet sein – dann einreihen statt stillschweigend zu verwerfen.
        if (!get().isRunning(sessionId) && !get().compacting[sessionId]) {
          get().send(sessionId, text, { images: opts.images, attachments: opts.attachments, files: opts.files });
          return true;
        }
        set((st) => ({ queued: { ...st.queued, [sessionId]: [...(st.queued[sessionId] ?? []), { id: uid(), text, images: opts.images, attachments: opts.attachments, files: opts.files }] } }));
        return true;
      }
      const route = Object.entries(get().runs).find(([, r]) => r.sessionId === sessionId);
      if ((chatMode(s.options) === 'text' || chatMode(s.options) === 'coding') && opts.mode === 'direct' && !opts.images?.length && !opts.attachments?.length && !opts.files?.length && route && DIRECT_MESSAGES[s.provider] && s.options.liveInput !== false) {
        const full = opts.images?.length ? `${opts.images.map((p) => `@${p}`).join(' ')}\n\n${text}` : text;
        try {
          if (await hub.inject(route[0], full, opts.attachments)) { return true; }
        } catch (error) {
          get().setBanner(sessionId, { kind: 'error', text: String(error) });
          return false;
        }
        // Der Lauf endete während des Zustellversuchs: direkt senden, sonst bliebe die Nachricht ohne Lauf in der Warteschlange liegen.
        if (!get().isRunning(sessionId) && !get().compacting[sessionId]) {
          get().send(sessionId, text, { images: opts.images, attachments: opts.attachments, files: opts.files });
          return true;
        }
      }
      set((st) => ({ queued: { ...st.queued, [sessionId]: [...(st.queued[sessionId] ?? []), { id: uid(), text, images: opts.images, attachments: opts.attachments, files: opts.files }] } }));
      return true;
    },

    createMulti(config, title) {
      const r: MultiRunRecord = {
        id: uid(), title: title ?? titleOf(config.goal), config, status: 'idle', stages: [], turns: [], plan: [], log: [], createdAt: Date.now(), updatedAt: Date.now(),
      };
      mutData((d) => ({ ...d, multiRuns: [r, ...d.multiRuns] }));
      return r.id;
    },
    startMulti(id) {
      const r = get().data.multiRuns.find((x) => x.id === id);
      if (!r) return;
      localMultiIds.add(id);
      mutMulti(id, (x) => ({ ...x, status: 'running', stages: [], turns: [], plan: [], log: [], summary: undefined }));
      get().touchProject(r.config.cwd);
      void hub.multiStart({ multiId: id, config: r.config });
    },
    stopMulti(id) { void hub.multiStop(id); },
    patchMulti(id, patch) { mutMulti(id, (r) => ({ ...r, ...patch })); },
    deleteMulti(id) {
      if (get().data.multiRuns.find((r) => r.id === id)?.status === 'running') void hub.multiStop(id);
      mutData((d) => ({ ...d, multiRuns: d.multiRuns.filter((r) => r.id !== id) }));
    },
    savePreset(name, config) {
      const { goal: _g, cwd: _c, ...rest } = config;
      mutData((d) => ({ ...d, presets: [...d.presets, { id: uid(), name, config: rest }] }));
    },
    deletePreset(id) { mutData((d) => ({ ...d, presets: d.presets.filter((p) => p.id !== id) })); },

    updaterState: { status: 'idle', currentVersion: '1.0.0', channel: 'release' },
    async checkUpdate(channel) {
      const ch = channel ?? get().data.settings.updateChannel ?? 'release';
      return hub.updaterCheck(ch);
    },
    async downloadUpdate() {
      return hub.updaterDownload();
    },
    async installUpdate() {
      return hub.updaterInstall();
    },
    compacting: {},
    banners: {},
    codexLimits: null,
    codexLimitsAt: 0,
    setBanner(sessionId, banner) {
      set((st) => {
        const { [sessionId]: _old, ...rest } = st.banners;
        return { banners: banner ? { ...rest, [sessionId]: banner } : rest };
      });
    },
    async compact(sessionId, request = {}) {
      const s = get().data.sessions.find((x) => x.id === sessionId);
      if (!s || get().isRunning(sessionId) || get().compacting[sessionId]) return false;
      const mode = chatMode(s.options);
      if (mode === 'image' || mode === 'model') return false;
      const lang = get().data.settings.language;
      const en = lang === 'en';
      const plan = planCompaction(s.messages, COMPACT_KEEP_CHARS);
      if (plan.head.filter((m) => messageText(m)).length < 2) {
        if (!request.auto) get().setBanner(sessionId, { kind: 'info', text: en ? 'The conversation is still too short to compact.' : 'Der Verlauf ist noch zu kurz zum Kompaktieren.' });
        return false;
      }
      get().setBanner(sessionId, null);
      set((st) => ({ compacting: { ...st.compacting, [sessionId]: true } }));
      const prompt = compactionPrompt(plan.head, lang, COMPACT_BUDGET, request.focus);
      const runId = uid();
      const result = await new Promise<{ ok: boolean; text: string; error?: string }>((resolve) => {
        let text = '';
        let lastSequence = 0;
        collectors.set(runId, (e, sequence) => {
          // Beim erneuten Verbinden spielt der Chat-Host bereits gelesene Ereignisse noch einmal ab.
          if (sequence !== undefined) {
            if (sequence <= lastSequence) { return; }
            lastSequence = sequence;
          }
          if (e.type === 'text') text += e.delta;
          else if (e.type === 'text_full') text = e.text;
          else if (e.type === 'done') { collectors.delete(runId); resolve({ ok: e.ok && !!text.trim(), text: text.trim(), error: e.error }); }
        });
        void hub.run({ runId, provider: s.provider, prompt, cwd: '', options: { ...s.options, chatMode: 'text', imageGen: undefined }, history: isTextOnly(s.provider) ? [] : undefined }).catch((err) => {
          if (collectors.delete(runId)) resolve({ ok: false, text: '', error: String(err?.message ?? err) });
        });
      });
      set((st) => ({ compacting: { ...st.compacting, [sessionId]: false } }));
      // Während des manuellen Kompaktierens eingereihte Nachrichten danach senden; beim automatischen sendet submit() selbst weiter.
      if (!request.auto) { setTimeout(() => drainQueue(sessionId), 0); }
      if (!result.ok) { get().setBanner(sessionId, { kind: 'error', text: `${en ? 'Compacting failed' : 'Kompaktieren fehlgeschlagen'}${result.error ? `: ${result.error}` : ''}` }); return false; }
      const cur = get().data.sessions.find((x) => x.id === sessionId);
      if (!cur) return false;
      // Während der Zusammenfassung können neue Nachrichten dazugekommen sein; sie bleiben hinter dem erhaltenen Teil stehen.
      const added = cur.messages.slice(s.messages.length);
      const tail = [...plan.tail, ...added];
      const text = compactionSummary(result.text, plan.head, lang);
      const summary: Message = {
        id: uid(), role: 'system', provider: s.provider, blocks: [{ kind: 'text', text }], createdAt: Date.now(), usage: { turns: plan.head.length },
        compaction: { messages: plan.head.length, tokensBefore: estimateTokens(plan.head), tokensAfter: Math.round(text.length / 4), auto: request.auto },
      };
      set((st) => ({ compactUndo: { ...st.compactUndo, [sessionId]: { messages: cur.messages, providerSessions: cur.providerSessions, summaryId: summary.id, kept: tail.length } } }));
      mutSession(sessionId, (x) => ({ ...x, messages: [summary, ...tail], providerSessions: {}, updatedAt: Date.now() }));
      const saved = Math.max(0, summary.compaction!.tokensBefore - summary.compaction!.tokensAfter);
      const count = plan.head.length;
      get().setBanner(sessionId, {
        kind: 'info', action: 'undo-compact',
        text: en ? `Conversation compacted: ${count} messages summarized, about ${saved.toLocaleString()} tokens freed.` : `Verlauf kompaktiert: ${count} Nachrichten zusammengefasst, etwa ${saved.toLocaleString()} Token frei.`,
      });
      return true;
    },
    compactUndo: {},
    /** Stellt den Verlauf vor dem letzten Kompaktieren wieder her (nur in dieser Sitzung der App); später gesendete Nachrichten bleiben erhalten. */
    undoCompact(sessionId) {
      const backup = get().compactUndo[sessionId];
      const cur = get().data.sessions.find((x) => x.id === sessionId);
      if (!backup || !cur || cur.messages[0]?.id !== backup.summaryId || get().isRunning(sessionId)) return false;
      // Was nach dem Kompaktieren gesendet wurde, bleibt erhalten; dann gilt auch die seither genutzte Anbieter-Sitzung weiter.
      const later = cur.messages.slice(1 + backup.kept);
      mutSession(sessionId, (x) => ({ ...x, messages: [...backup.messages, ...later], providerSessions: later.length ? x.providerSessions : backup.providerSessions, updatedAt: Date.now() }));
      set((st) => {
        const { [sessionId]: _used, ...rest } = st.compactUndo;
        return { compactUndo: rest };
      });
      get().setBanner(sessionId, null);
      return true;
    },
    /** Wechselt auf das nächste Ausweich-Modell. retry: die fehlgeschlagene Anfrage wird neu gesendet; sonst gilt der Wechsel für die nächste Nachricht. */
    switchToFallback(sessionId, retry = true) {
      const s = get().data.sessions.find((x) => x.id === sessionId);
      const list = s ? fallbackList(s, get().data.settings) : [];
      const next = list[0];
      if (!s || !next || get().isRunning(sessionId)) return false;
      let text = '';
      let images: string[] | undefined;
      let attachments: Attachment[] | undefined;
      let files: Message['files'];
      if (retry) {
        const last = s.messages.at(-1);
        const prev = s.messages.at(-2);
        if (last?.role !== 'assistant' || prev?.role !== 'user') return false;
        text = messageText(prev);
        images = prev.images?.filter((p) => /[\\/]/.test(p));
        attachments = prev.attachments;
        files = prev.files;
      }
      const model = canonicalModel(next.provider, next.model) ?? next.model;
      const info = modelChoices(next.provider, get().statuses).find((m) => m.id === model);
      const base = next.provider === s.provider ? s.options : { ...get().data.settings.providerDefaults[next.provider], chatMode: chatMode(s.options) };
      const en = get().data.settings.language === 'en';
      const label = `${PROVIDERS[next.provider].name} · ${info?.label ?? model}`;
      // Verbrauchter Eintrag fällt aus der Liste; ab jetzt hat der Chat seine eigene Restliste. Bei einem Retry verschwindet die fehlgeschlagene Anfrage, send() legt sie neu an.
      mutSession(sessionId, (x) => ({
        ...x, provider: next.provider, options: selectModelOptions(base, model, info), fallbacks: list.slice(1), messages: retry ? x.messages.slice(0, -2) : x.messages,
      }));
      get().setBanner(sessionId, { kind: 'info', text: en ? `${retry ? 'Usage limit reached' : 'Chat limit reached'} – continuing with ${label}.` : `${retry ? 'Nutzungslimit erreicht' : 'Chat-Limit erreicht'} – weiter mit ${label}.` });
      if (retry) get().send(sessionId, text, { images, attachments, files });
      return true;
    },
    /** Liest die Limit-Werte des Anbieters im Hintergrund neu ein (Claude/Antigravity: /usage im PTY – dauert Sekunden, Codex: Rate-Limits). */
    async refreshLimits(provider) {
      if (provider === 'codex') {
        const r = await hub.usage().catch(() => null);
        limitsTriedAt.set('codex', Date.now());
        if (r) set({ codexLimits: r.codexLimits, codexLimitsAt: Date.now() });
      } else if (provider === 'claude' || provider === 'antigravity') {
        // Läuft bereits eine Abfrage, auf deren Ende warten statt eine zweite zu starten.
        if (get().cliUsageBusy[provider]) { for (let i = 0; i < 120 && get().cliUsageBusy[provider]; i++) await new Promise((r) => setTimeout(r, 250)); return; }
        await get().refreshCliUsage(provider);
      }
    },
    /** Entscheidet sofort anhand der zwischengespeicherten Werte – nie blockierend. Fehlen Werte ganz, wird einmal kurz gewartet. */
    async checkLimit(sessionId) {
      if (!get().data.sessions.find((x) => x.id === sessionId)?.limit) return true;
      const en = get().data.settings.language === 'en';
      const stale = (p: ProviderId) => Date.now() - Math.max(p === 'codex' ? get().codexLimitsAt : get().cliUsage[p as 'claude' | 'antigravity']?.at ?? 0, limitsTriedAt.get(p) ?? 0) > 60_000;
      const read = (cur: ChatSession) => {
        const meters = currentMeters(cur.provider, get().cliUsage[cur.provider as 'claude' | 'antigravity'], get().codexLimits);
        return limitUsage(cur.limit!, meters);
      };
      // Mehrere Wechsel hintereinander sind möglich: das nächste Modell kann beim anderen Anbieter ebenfalls über dem Limit liegen.
      for (let i = 0; i < 4; i++) {
        const cur = get().data.sessions.find((x) => x.id === sessionId);
        if (!cur?.limit || !['claude', 'codex', 'antigravity'].includes(cur.provider)) return true;
        let used = read(cur);
        if (used === undefined) {
          // Noch keine Werte für diesen Anbieter: einmal einlesen (höchstens 30 s), damit das Limit von Anfang an greift.
          get().setBanner(sessionId, { kind: 'info', text: en ? 'Reading usage limits …' : 'Limits werden eingelesen …' });
          await Promise.race([get().refreshLimits(cur.provider), new Promise((r) => setTimeout(r, 30_000))]);
          get().setBanner(sessionId, null);
          used = read(cur);
          if (used === undefined) return true;
        } else if (stale(cur.provider)) void get().refreshLimits(cur.provider).then(() => { if (!get().isRunning(sessionId)) void get().checkLimit(sessionId); });
        if (used < cur.limit.percent) return true;
        const what = `${Math.round(used)}% ≥ ${cur.limit.percent}%`;
        if (cur.limit.action === 'fallback' && get().switchToFallback(sessionId, false)) continue;
        get().setBanner(sessionId, { kind: 'error', text: cur.limit.action === 'fallback'
          ? (en ? `Limit reached (${what}) and no fallback model left – chat stopped.` : `Limit erreicht (${what}) und kein Ausweich-Modell mehr – Chat gestoppt.`)
          : (en ? `Limit reached (${what}) – chat stopped. Change or remove the limit to continue.` : `Limit erreicht (${what}) – Chat gestoppt. Limit ändern oder entfernen, um fortzufahren.`) });
        return false;
      }
      return true;
    },
    setChatListSettings(patch) {
      mutData((d) => ({
        ...d,
        settings: {
          ...d.settings,
          chatList: { ...d.settings.chatList, ...patch },
        },
      }));
    },
  };
});

// ---- Event-Verarbeitung (gebündelt pro Frame) --------------------------------------------------

type QItem = { kind: 'run'; runId: string; event: HubEvent; sequence?: number } | { kind: 'multi'; multiId: string; event: MultiEvent };
let queue: QItem[] = [];
/** Läufe, die „Jetzt senden“ beendet hat: ihr Ende gilt als regulär, damit die vorgezogene Nachricht direkt startet. */
const interruptedRuns = new Set<string>();
let scheduled = false;

/** Sendet den ersten wartenden Eintrag eines Chats, sobald nichts mehr läuft. */
function drainQueue(sid: string) {
  const st = useHub.getState();
  const next = st.queued[sid]?.[0];
  if (!next || st.isRunning(sid) || st.compacting[sid]) return;
  useHub.setState({ queued: { ...st.queued, [sid]: st.queued[sid].slice(1) } });
  void st.checkLimit(sid).then((ok) => {
    // Bei erreichtem Limit oder neuem Lauf bleibt der Eintrag sichtbar in der Warteschlange statt verloren zu gehen.
    if (!ok || useHub.getState().isRunning(sid)) useHub.setState((x) => ({ queued: { ...x.queued, [sid]: [next, ...(x.queued[sid] ?? [])] } }));
    else useHub.getState().send(sid, next.text, { images: next.images, attachments: next.attachments, files: next.files });
  });
}

function flush() {
  scheduled = false;
  const items = queue;
  queue = [];
  if (!items.length) return;
  const finished: string[] = []; // Chats, deren Lauf erfolgreich endete -> wartende Nachrichten starten
  const failed: string[] = []; // Chats, deren Lauf fehlschlug -> ggf. Ausweich-Modell
  useHub.setState((st) => {
    let data = st.data;
    let runs = st.runs;
    // Events je Lauf bündeln: jede Nachricht und die Sitzungsliste werden pro Flush nur einmal neu aufgebaut.
    const perRun = new Map<string, { event: HubEvent; sequence?: number }[]>();
    for (const it of items) {
      if (it.kind === 'run') { const list = perRun.get(it.runId); if (list) list.push({ event: it.event, sequence: it.sequence }); else perRun.set(it.runId, [{ event: it.event, sequence: it.sequence }]); }
      else data = applyMulti(data, it.multiId, it.event);
    }
    for (const [runId, events] of perRun) {
      const route = runs[runId];
      if (!route) continue;
      data = {
        ...data,
        sessions: data.sessions.map((s) => {
          if (s.id !== route.sessionId) return s;
          let next: ChatSession = s;
          let msg = s.messages.find((m) => m.id === route.messageId);
          if (!msg) return s;
          let providerSessions = s.providerSessions;
          let modelProjectId = s.modelProjectId;
          for (const entry of events) {
            if (entry.sequence !== undefined && msg.workerRunId === runId && (msg.workerSequence ?? 0) >= entry.sequence) { continue; }
            const ev = entry.event;
            msg = applyEvent(msg, ev);
            // Für „Jetzt senden“ bewusst beendet: der Abbruch ist kein Fehler.
            if (ev.type === 'done' && interruptedRuns.has(runId)) { msg = { ...msg, error: undefined }; }
            if (entry.sequence !== undefined) { msg = { ...msg, workerRunId: runId, workerSequence: entry.sequence, workerDone: ev.type === 'done' ? true : msg.workerDone }; }
            if (ev.type === 'model_project') modelProjectId = ev.projectId;
            if (ev.type === 'session') providerSessions = { ...providerSessions, [route.provider]: ev.sessionId };
          }
          const done = events.find((entry) => entry.event.type === 'done');
          const m2 = msg;
          // updatedAt nur am Ende ändern: sonst re-rendert die Sidebar bei jedem Token.
          next = { ...s, messages: s.messages.map((m) => (m.id === route.messageId ? m2 : m)), providerSessions, modelProjectId, updatedAt: done ? Date.now() : s.updatedAt };
          return next;
        }),
      };
      const done = events.map((entry) => entry.event).find((e): e is Extract<HubEvent, { type: 'done' }> => e.type === 'done');
      if (done) {
        const { [runId]: _gone, ...rest } = runs; runs = rest;
        if (interruptedRuns.delete(runId) || done.ok) finished.push(route.sessionId);
        else {
          const sess = data.sessions.find((x) => x.id === route.sessionId);
          const err = sess?.messages.find((m) => m.id === route.messageId)?.error ?? done.error ?? '';
          if (sess && fallbackList(sess, data.settings).length && LIMIT_RE.test(err)) failed.push(route.sessionId);
        }
      }
    }
    return { data, runs };
  });
  for (const sid of finished) {
    setTimeout(() => drainQueue(sid), 0);
  }
  // Nach jedem Lauf die Limits sofort im Hintergrund neu einlesen und prüfen – so ist die Entscheidung vor der nächsten Nachricht schon getroffen.
  for (const sid of new Set([...finished, ...failed])) {
    const st = useHub.getState();
    const sess = st.data.sessions.find((x) => x.id === sid);
    if (sess?.limit) void st.refreshLimits(sess.provider).then(() => { if (!useHub.getState().isRunning(sid)) void useHub.getState().checkLimit(sid); });
  }
  for (const sid of failed) setTimeout(() => { useHub.getState().switchToFallback(sid); }, 0);
}

function applyMulti(data: Persisted, multiId: string, e: MultiEvent): Persisted {
  const upd = (fn: (r: MultiRunRecord) => MultiRunRecord): Persisted => ({
    ...data, multiRuns: data.multiRuns.map((r) => (r.id === multiId ? { ...fn(r), updatedAt: Date.now() } : r)),
  });
  switch (e.type) {
    case 'stage_start': return upd((r) => ({ ...r, stages: [...r.stages, { stageId: e.stageId, label: e.label, agentIds: e.agentIds, done: false }] }));
    case 'stage_end': return upd((r) => ({ ...r, stages: r.stages.map((s) => (s.stageId === e.stageId ? { ...s, done: true } : s)) }));
    case 'plan': return upd((r) => ({ ...r, plan: e.tasks }));
    case 'agent_start':
      return upd((r) => {
        const agent = r.config.agents.find((a) => a.id === e.agentId);
        return {
          ...r,
          turns: [...r.turns, {
            turnId: e.turnId, stageId: e.stageId, agentId: e.agentId, prompt: e.prompt, cwd: e.cwd, running: true,
            message: { id: e.turnId, role: 'assistant', provider: agent?.provider, model: agent?.options.model, agentId: e.agentId, blocks: [], createdAt: Date.now() },
          }],
        };
      });
    case 'agent_event':
      if (e.event.type === 'session') {
        const prov = data.multiRuns.find((r) => r.id === multiId)?.config.agents.find((a) => a.id === e.agentId)?.provider;
        if (prov) data = { ...data, dismissed: [...data.dismissed, `${prov}:${e.event.sessionId}`] }; // vom Hub erzeugt – nicht als Chat importieren
      }
      return upd((r) => ({ ...r, turns: r.turns.map((t) => (t.turnId === e.turnId ? { ...t, message: applyEvent(t.message, e.event) } : t)) }));
    case 'agent_end': return upd((r) => ({ ...r, turns: r.turns.map((t) => (t.turnId === e.turnId ? { ...t, running: false, ok: e.ok } : t)) }));
    case 'log': return upd((r) => ({ ...r, log: [...r.log, { level: e.level, text: e.text, at: Date.now() }] }));
    case 'finished': return upd((r) => ({ ...r, status: r.status === 'stopped' ? 'stopped' : e.ok ? 'done' : 'failed', summary: e.summary, turns: r.turns.map((t) => ({ ...t, running: false })) }));
  }
}

function schedule() {
  if (scheduled) return;
  scheduled = true;
  // ~20 Updates pro Sekunde reichen für flüssiges Streaming und halten Render-Last und Eingabe-Latenz niedrig.
  setTimeout(flush, 50);
}

function launchChatRun(sessionId: string, messageId: string, request: RunRequest): void {
  const snapshot = useHub.getState().data.sessions.find((session) => session.id === sessionId);
  void hub.run({ ...request, chatId: sessionId, messageId, chatSnapshot: snapshot }).catch((error) => {
    queue.push({ kind: 'run', runId: request.runId, event: { type: 'done', ok: false, error: String(error) } });
    schedule();
  });
}

let reconnecting = false;
let reconnectAgain = false;
async function reconnectChats(): Promise<void> {
  if (!useHub.getState().ready || location.hash.startsWith('#/quick') || location.hash.startsWith('#/popout')) { return; }
  if (reconnecting) { reconnectAgain = true; return; }
  reconnecting = true;
  try {
    const jobs = await hub.chatJobs();
    const cursors: Record<string, number> = {};
    useHub.setState((state) => {
      const recovered = recoverChats(state.data.sessions, state.runs, jobs);
      Object.assign(cursors, recovered.cursors);
      return { data: { ...state.data, sessions: recovered.sessions }, runs: recovered.runs };
    });
    // Collectors do not have a visible chat route but still receive their isolated worker's response.
    for (const runId of collectors.keys()) { cursors[runId] = 0; }
    await hub.chatAttach(cursors);
  } finally {
    reconnecting = false;
    if (reconnectAgain) { reconnectAgain = false; void reconnectChats().catch(() => undefined); }
  }
}

async function persistSnapshot(snapshot: Persisted): Promise<void> {
  if (snapshot === lastSavedData) {
    return;
  }
  await hub.save(snapshot);
  lastSavedData = snapshot;
}

export function wireEvents(): () => void {
  const a = hub.onRun((p) => {
    const collect = collectors.get(p.runId);
    if (collect) { collect(p.event); return; }
    queue.push({ kind: 'run', runId: p.runId, event: p.event }); schedule();
  });
  const prepareClose = hub.onPrepareClose((token) => {
    flush();
    if (saveTimer) {
      clearTimeout(saveTimer);
      saveTimer = undefined;
    }
    const snapshot = useHub.getState().data;
    if (snapshot === lastSavedData) {
      void hub.readyClose(token);
      return;
    }
    void persistSnapshot(snapshot).then(() => hub.readyClose(token), (error: unknown) => hub.readyClose(token, String(error)));
  });
  const batch = hub.onRunBatch((events) => {
    for (const entry of events) {
      const collect = collectors.get(entry.runId);
      if (collect) { collect(entry.event, entry.sequence); continue; }
      queue.push({ kind: 'run', runId: entry.runId, event: entry.event, sequence: entry.sequence });
    }
    schedule();
  });
  const changed = hub.onChatChanged(() => { void reconnectChats().catch(() => undefined); });
  const unsubscribeReady = useHub.subscribe((state, previous) => {
    if (state.ready && !previous.ready) { void reconnectChats().catch(() => undefined); }
  });
  if (useHub.getState().ready) { void reconnectChats().catch(() => undefined); }
  const b = hub.onMulti((p) => { queue.push({ kind: 'multi', multiId: p.multiId, event: p.event }); schedule(); });
  const c = hub.onUpdaterStatus((s) => useHub.setState({ updaterState: s }));
  const d = hub.onUpdaterProgress((p) => {
    useHub.setState((s) => ({ updaterState: { ...s.updaterState, status: 'downloading', progress: p } }));
  });
  void hub.updaterState().then((s) => { if (s) useHub.setState({ updaterState: s }); }).catch(() => {});
  return () => { a(); b(); c(); d(); batch(); changed(); unsubscribeReady(); prepareClose(); };
}

let saveTimer: ReturnType<typeof setTimeout> | undefined;
let saveSlow = false;
export function wirePersistence(): () => void {
  let dirty = false;
  const arm = (ms: number) => {
    saveSlow = ms > 1000;
    dirty = true;
    saveTimer = setTimeout(() => {
      saveTimer = undefined;
      dirty = false;
      const run = () => void persistSnapshot(useHub.getState().data);
      if ('requestIdleCallback' in window) (window as unknown as { requestIdleCallback: (cb: () => void, o?: { timeout: number }) => void }).requestIdleCallback(run, { timeout: 2000 });
      else run();
    }, ms);
  };
  // Beim Schließen/Verstecken des Fensters den gedrosselten Speicher nicht verlieren: ausstehende Events anwenden und sofort speichern.
  const flushNow = () => {
    if (!dirty || !useHub.getState().ready) return;
    flush();
    if (saveTimer) { clearTimeout(saveTimer); saveTimer = undefined; }
    dirty = false;
    void persistSnapshot(useHub.getState().data);
  };
  const onVis = () => { if (document.visibilityState === 'hidden') flushNow(); };
  window.addEventListener('beforeunload', flushNow);
  window.addEventListener('pagehide', flushNow);
  document.addEventListener('visibilitychange', onVis);
  const unsub = useHub.subscribe((s, prev) => {
    if (!s.ready) return;
    // Nur lokal gestartete Läufe drosseln; ein Fenster, das einen fremden Multi-Lauf nur spiegelt, speichert normal.
    const busy = Object.keys(s.runs).length > 0 || s.data.multiRuns.some((r) => r.status === 'running' && localMultiIds.has(r.id));
    // Lauf beendet, aber ein langsamer Speichertimer aus der Streaming-Phase steht noch: jetzt zeitnah speichern.
    if (saveTimer && saveSlow && !busy) { clearTimeout(saveTimer); arm(800); return; }
    if (s.data === prev.data || s.data === lastRemote) return;
    // Drosselung statt Entprellung: Beim Streaming wird nur selten gespeichert (der Klon großer Daten über IPC blockiert die Oberfläche),
    // im Leerlauf nach kurzer Bündelung. Das eigentliche Speichern läuft, wenn der Browser Luft hat.
    if (saveTimer) return;
    arm(busy ? 15000 : 1000);
  });
  return () => {
    unsub();
    if (saveTimer) {
      clearTimeout(saveTimer);
      saveTimer = undefined;
    }
    window.removeEventListener('beforeunload', flushNow);
    window.removeEventListener('pagehide', flushNow);
    document.removeEventListener('visibilitychange', onVis);
  };
}

export const providerName = (id: ProviderId) => PROVIDERS[id].name;

/** Selektor mit eigener Gleichheitsprüfung: liefert die alte Referenz zurück, solange nichts Relevantes geändert ist (vermeidet Re-Renders beim Streaming). */
export function useHubEq<T>(select: (s: State) => T, equal: (a: T, b: T) => boolean): T {
  const ref = useRef<T | undefined>(undefined);
  return useHub((s) => {
    const v = select(s);
    if (ref.current !== undefined && equal(ref.current, v)) return ref.current;
    ref.current = v;
    return v;
  });
}
