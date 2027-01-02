// Statischer Katalog: Welche Funktionen bietet welche CLI – die UI generiert daraus Formulare & Matrix.
import { normalizeGemini4Label } from './antigravity-models.ts';
import { mergeClaudeModels } from './claude-models.ts';
import { kimiAlias } from './kimi-models.ts';
import type { DockState, ModelInfo, TerminalStyle, ProviderId, ProviderOptions } from './types';

export interface Choice { value: string; label: string; hint?: string }

/** Anbieter, die Nachrichten mitten im Lauf annehmen (Steuern). Alle anderen: nur einreihen (Queue). */
export const DIRECT_MESSAGES: Record<ProviderId, boolean> = { claude: true, codex: false, antigravity: false, kimi: false, opencode: false, ollama: false, local: false, api: false, acp: false };

/** Reine Text-Chats über eine HTTP-API: kein Projektordner, keine Tools, der Verlauf kommt aus dem Hub. */
export const TEXT_ONLY: ProviderId[] = ['ollama', 'local', 'api'];
export const isTextOnly = (p: ProviderId) => TEXT_ONLY.includes(p);

export interface ProviderMeta {
  id: ProviderId;
  name: string;
  vendor: string;
  bin: string;
  color: string;
  icon: string;
  permissionLabel: string;
  permissions: Choice[];
  efforts: Choice[];
  /** Admin-Unterbefehle, die im Tools-Bereich angeboten werden. */
  commands: { id: string; label: string; icon: string; args: string[]; hint: string }[];
  /** Slash-Befehle im Composer (werden als Aktion oder Prompt-Vorlage behandelt). */
  features: string[];
}

export const PROVIDERS: Record<ProviderId, ProviderMeta> = {
  acp: {
    id: 'acp', name: 'ACP-Agenten', vendor: 'Agent Client Protocol · Gemini, Kimi, Copilot, Cursor, Qwen, Goose …', bin: '', color: '#34d399', icon: 'lucide:plug-zap',
    permissionLabel: 'Modus',
    permissions: [{ value: 'readonly', label: 'Nur lesen', hint: 'Rückfragen des Agenten werden abgelehnt' }, { value: 'allow', label: 'Aktionen erlauben', hint: 'Rückfragen werden automatisch bestätigt' }],
    efforts: [], commands: [],
    features: ['Ein Client für viele Agenten (ACP)', 'Streaming', 'Tool-Aufrufe', 'Sitzung fortsetzen (wenn der Agent es kann)', 'Nur selbst installierte Programme'],
  },
  api: {
    id: 'api', name: 'API', vendor: 'Externe API', bin: '', color: '#a78bfa', icon: 'lucide:cloud',
    permissionLabel: 'Modus', permissions: [], efforts: [], commands: [],
    features: ['OpenAI-kompatible Chat-API', 'Streaming', 'Eigene Endpunkte & Modelle', 'System-Prompt', 'Ohne lokale Runtime'],
  },
  opencode: {
    id: 'opencode',
    name: 'OpenCode',
    vendor: 'OpenCode · alle Anbieter',
    bin: 'opencode',
    color: '#e6c34a',
    icon: 'lucide:code-xml',
    permissionLabel: 'Modus',
    permissions: [],
    efforts: [],
    commands: [
      { id: 'models', label: 'Modelle', icon: 'lucide:cpu', args: ['models'], hint: 'opencode models' },
      { id: 'auth', label: 'Anmeldung', icon: 'lucide:key-round', args: ['auth', 'list'], hint: 'opencode auth list' },
      { id: 'mcp', label: 'MCP-Server', icon: 'lucide:plug', args: ['mcp', 'list'], hint: 'opencode mcp list' },
      { id: 'agents', label: 'Agenten', icon: 'lucide:bot', args: ['agent', 'list'], hint: 'opencode agent list' },
      { id: 'stats', label: 'Nutzung', icon: 'lucide:chart-no-axes-column', args: ['stats'], hint: 'opencode stats' },
      { id: 'version', label: 'Version', icon: 'lucide:info', args: ['--version'], hint: 'opencode --version' },
    ],
    features: ['Streaming (JSON-Events)', 'Tool-Aufrufe', 'Modelle aller Anbieter (anbieter/modell)', 'Eigene Agenten (--agent)', 'Session fortsetzen', 'Dateien anhängen (--file)', 'MCP-Server', 'Token & Kosten'],
  },
  ollama: {
    id: 'ollama',
    name: 'Ollama',
    vendor: 'Lokal · Ollama',
    bin: '',
    color: '#d6d3cd',
    icon: 'lucide:server',
    permissionLabel: 'Modus',
    permissions: [],
    efforts: [],
    commands: [],
    features: ['Lokale Modelle (kein Konto, kein Limit)', 'Streaming', 'Thinking-Modelle', 'Modelle live von der Ollama-API', 'Token-Nutzung', 'Verlauf wird im Hub gehalten'],
  },
  local: {
    id: 'local',
    name: 'llama.cpp / Lokal',
    vendor: 'Lokal · GGUF / Transformers',
    bin: '',
    color: '#8fb7a8',
    icon: 'lucide:cpu',
    permissionLabel: 'Modus',
    permissions: [],
    efforts: [],
    commands: [],
    features: ['Lokale Modelle aus der Modell-Verwaltung (GGUF, Transformers)', 'Streaming', 'Ohne Werkzeuge: nur Text, keine Dateiänderungen', 'Verlauf wird im Hub gehalten'],
  },
  claude: {
    id: 'claude',
    name: 'Claude Code',
    vendor: 'Anthropic',
    bin: 'claude',
    color: '#d97757',
    icon: 'lucide:sparkles',
    permissionLabel: 'Berechtigungsmodus',
    permissions: [
      { value: 'manual', label: 'Manuell', hint: 'Nicht erlaubte Tools werden im Headless-Betrieb abgelehnt' },
      { value: 'acceptEdits', label: 'Edits akzeptieren', hint: 'Dateiänderungen ohne Rückfrage' },
      { value: 'plan', label: 'Plan (nur lesen)', hint: 'Analysiert und plant, ändert nichts' },
      { value: 'auto', label: 'Auto', hint: 'Klassifikator entscheidet' },
      { value: 'dontAsk', label: 'Nicht fragen', hint: 'Nur vorab erlaubte Tools' },
      { value: 'bypassPermissions', label: 'Alles erlauben', hint: 'Keine Prüfungen – gefährlich' },
    ],
    efforts: ['low', 'medium', 'high', 'xhigh', 'max'].map((v) => ({ value: v, label: v })),
    commands: [
      { id: 'mcp', label: 'MCP-Server', icon: 'lucide:plug', args: ['mcp', 'list'], hint: 'claude mcp list' },
      { id: 'plugins', label: 'Plugins', icon: 'lucide:puzzle', args: ['plugin', 'list'], hint: 'claude plugin list' },
      { id: 'agents', label: 'Hintergrund-Agenten', icon: 'lucide:bot', args: ['agents'], hint: 'claude agents' },
      { id: 'auth', label: 'Anmeldung', icon: 'lucide:key-round', args: ['auth', 'status'], hint: 'claude auth status' },
      { id: 'doctor', label: 'Diagnose', icon: 'lucide:stethoscope', args: ['doctor'], hint: 'claude doctor' },
      { id: 'version', label: 'Version', icon: 'lucide:info', args: ['--version'], hint: 'claude --version' },
    ],
    features: ['Streaming & Thinking', 'Tool-Aufrufe', 'Sub-Agenten (--agents)', 'MCP (--mcp-config)', 'Plugins & Skills', 'Berechtigungsmodi', 'Plan-Modus', 'Session fortsetzen / forken', 'Git-Worktree (-w)', 'Budget-Limit', 'JSON-Schema-Ausgabe', 'System-Prompt anhängen', 'Tool Allow/Deny', 'Claude in Chrome', 'Zusätzliche Verzeichnisse', 'Bilder (@Pfad)', 'Kosten & Token', 'Ultracode'],
  },
  codex: {
    id: 'codex',
    name: 'GPT Codex',
    vendor: 'OpenAI',
    bin: 'codex',
    color: '#10a37f',
    icon: 'lucide:terminal-square',
    permissionLabel: 'Sandbox',
    permissions: [
      { value: 'read-only', label: 'Nur lesen', hint: 'Keine Änderungen' },
      { value: 'workspace-write', label: 'Workspace schreiben', hint: 'Änderungen im Projektordner' },
      { value: 'danger-full-access', label: 'Voller Zugriff', hint: 'Keine Sandbox – gefährlich' },
    ],
    efforts: ['low', 'medium', 'high', 'xhigh', 'max'].map((v) => ({ value: v, label: v })),
    commands: [
      { id: 'mcp', label: 'MCP-Server', icon: 'lucide:plug', args: ['mcp', 'list'], hint: 'codex mcp list' },
      { id: 'plugins', label: 'Plugins', icon: 'lucide:puzzle', args: ['plugin', 'list'], hint: 'codex plugin list' },
      { id: 'features', label: 'Feature-Flags', icon: 'lucide:flag', args: ['features', 'list'], hint: 'codex features list' },
      { id: 'cloud', label: 'Cloud-Tasks', icon: 'lucide:cloud', args: ['cloud', 'list'], hint: 'codex cloud list' },
      { id: 'login', label: 'Anmeldung', icon: 'lucide:key-round', args: ['login', 'status'], hint: 'codex login status' },
      { id: 'doctor', label: 'Diagnose', icon: 'lucide:stethoscope', args: ['doctor'], hint: 'codex doctor' },
      { id: 'version', label: 'Version', icon: 'lucide:info', args: ['--version'], hint: 'codex --version' },
    ],
    features: ['Streaming (JSONL)', 'Befehlsausführung', 'Dateiänderungen', 'Sandbox-Modi', 'Reasoning-Effort', 'Session fortsetzen (resume)', 'Code-Review (review)', 'MCP-Server', 'Plugins', 'Cloud-Tasks', 'Profile & -c Overrides', 'Bilder (-i)', 'Output-Schema', 'OSS-/lokale Modelle (Ollama, LM Studio)', 'Ephemere Sessions', 'Git-Worktree', 'Zusätzliche Verzeichnisse', 'Token-Nutzung', 'Geschwindigkeitsstufen (Fast)'],
  },
  antigravity: {
    id: 'antigravity',
    name: 'Antigravity',
    vendor: 'Google · Gemini',
    bin: 'agy',
    color: '#4c8bf5',
    icon: 'lucide:orbit',
    permissionLabel: 'Modus',
    permissions: [
      { value: 'default', label: 'Standard', hint: 'Tools mit Rückfrage werden im Headless-Betrieb abgelehnt' },
      { value: 'accept-edits', label: 'Edits akzeptieren', hint: 'Nur Dateiänderungen – Shell-Befehle werden abgelehnt' },
      { value: 'allow-commands', label: 'Befehle & Edits erlauben', hint: 'Alle Tool-Aufrufe automatisch genehmigt (Shell, Edits)' },
      { value: 'plan', label: 'Plan (nur lesen)' },
      { value: 'auto', label: 'Auto', hint: 'Nicht für jeden Account verfügbar' },
    ],
    efforts: ['low', 'medium', 'high'].map((v) => ({ value: v, label: v })),
    commands: [
      { id: 'models', label: 'Modelle', icon: 'lucide:cpu', args: ['models'], hint: 'agy models' },
      { id: 'agents', label: 'Agenten', icon: 'lucide:bot', args: ['agents'], hint: 'agy agents' },
      { id: 'mcp', label: 'MCP-Server', icon: 'lucide:plug', args: ['mcp', 'list'], hint: 'agy mcp list' },
      { id: 'plugins', label: 'Plugins', icon: 'lucide:puzzle', args: ['plugin', 'list'], hint: 'agy plugin list' },
      { id: 'remote', label: 'Remote-Control', icon: 'lucide:radio', args: ['remote-control', 'status'], hint: 'agy remote-control status' },
      { id: 'changelog', label: 'Changelog', icon: 'lucide:scroll-text', args: ['changelog'], hint: 'agy changelog' },
      { id: 'version', label: 'Version', icon: 'lucide:info', args: ['--version'], hint: 'agy --version' },
    ],
    features: ['Streaming (stream-json)', 'Tools: Dateien, Shell, Suche', 'Browser-Steuerung & Screenshots', 'Sub-Agenten', 'Bildgenerierung', 'Modi (accept-edits, plan, auto)', 'Effort-Stufen', 'Projekte', 'Konversation fortsetzen', 'MCP & Plugins', 'Terminal-Sandbox', 'JSON-Schema-Ausgabe', 'Remote-Control', 'Zusätzliche Verzeichnisse', 'Token-Nutzung'],
  },
  kimi: {
    id: 'kimi',
    name: 'Kimi Code',
    vendor: 'Moonshot AI · Kimi K3 / K3.1',
    bin: 'kimi',
    color: '#38bdf8',
    icon: 'lucide:moon-star',
    permissionLabel: 'Modus',
    permissions: [
      { value: 'manual', label: 'Manuell / Ask', hint: 'Nur Lesen automatisch – Änderungen und Befehle erfordern Freigabe' },
      { value: 'plan', label: 'Plan-Modus', hint: 'Nur lesen und planen, nichts ändern (ACP Plan-Modus)' },
      { value: 'yolo', label: 'YOLO (Ask When Needed)', hint: 'Routine-Edits & Befehle automatisch; riskante Aktionen und Fragen bleiben geschützt' },
      { value: 'auto', label: 'Auto (Never Ask)', hint: 'Alles läuft und entscheidet sich vollautomatisch ohne Rückfragen' },
    ],
    efforts: ['low', 'high', 'max'].map((v) => ({ value: v, label: v })),
    commands: [
      { id: 'models', label: 'Anbieter & Modelle', icon: 'lucide:cpu', args: ['provider', 'list'], hint: 'kimi provider list' },
      { id: 'sessions', label: 'Sitzungen', icon: 'lucide:history', args: ['session', 'list'], hint: 'kimi session list' },
      { id: 'doctor', label: 'Konfiguration prüfen', icon: 'lucide:stethoscope', args: ['doctor'], hint: 'kimi doctor' },
      { id: 'upgrade', label: 'CLI aktualisieren', icon: 'lucide:arrow-up-circle', args: ['upgrade'], hint: 'kimi upgrade' },
      { id: 'version', label: 'Version', icon: 'lucide:tag', args: ['--version'], hint: 'kimi --version' },
    ],
    features: ['ACP-Streaming (kimi acp) inkl. Thinking', 'Kimi K3 / K3.1 Pro (1M Kontext)', 'Modellliste aus der CLI (kimi provider list)', 'Modi: Manuell, Plan, YOLO & Auto', 'Dateien & Shell-Tools', 'Session fortsetzen & forken', 'MCP-Server'],
  },
};

export const PROVIDER_ORDER: ProviderId[] = ['claude', 'codex', 'antigravity', 'kimi', 'opencode', 'acp', 'ollama', 'local', 'api'];

const KNOWN_PROVIDERS = new Set<string>(PROVIDER_ORDER);

/** Normalisiert eine gespeicherte Anbieter-Reihenfolge: unbekannte Einträge fallen weg, fehlende werden hinten angehängt. */
export function orderedProviders(order?: readonly ProviderId[]): ProviderId[] {
  const result: ProviderId[] = [];
  const seen = new Set<ProviderId>();
  for (const id of order ?? []) {
    if (!KNOWN_PROVIDERS.has(id) || seen.has(id)) {
      continue;
    }
    seen.add(id);
    result.push(id);
  }
  for (const id of PROVIDER_ORDER) {
    if (seen.has(id)) {
      continue;
    }
    seen.add(id);
    result.push(id);
  }
  return result;
}

export function isProviderEnabled(provider: ProviderId, disabled?: readonly ProviderId[]): boolean {
  return !disabled?.includes(provider);
}

export function enabledProviders(order?: readonly ProviderId[], disabled?: readonly ProviderId[]): ProviderId[] {
  return orderedProviders(order).filter((id) => isProviderEnabled(id, disabled));
}

/** Verschiebt einen Anbieter an eine Zielposition in der vollständigen Reihenfolge. */
export function reorderProvider(order: readonly ProviderId[] | undefined, provider: ProviderId, targetIndex: number): ProviderId[] {
  const list = orderedProviders(order);
  const fromIndex = list.indexOf(provider);
  if (fromIndex < 0) {
    return list;
  }
  const clamped = Math.max(0, Math.min(list.length - 1, targetIndex));
  if (clamped === fromIndex) {
    return list;
  }
  const next = [...list];
  next.splice(fromIndex, 1);
  next.splice(clamped, 0, provider);
  return next;
}

/** Verschiebt einen Anbieter auf den Platz eines anderen Anbieters (Drag & Drop). */
export function moveProvider(order: readonly ProviderId[] | undefined, fromProvider: ProviderId, toProvider: ProviderId): ProviderId[] {
  if (fromProvider === toProvider) {
    return orderedProviders(order);
  }
  const list = orderedProviders(order);
  const targetIndex = list.indexOf(toProvider);
  if (targetIndex < 0) {
    return list;
  }
  return reorderProvider(list, fromProvider, targetIndex);
}

/** Schaltet einen Anbieter in der Deaktiviert-Liste um. */
export function toggleProviderDisabled(disabled: readonly ProviderId[] | undefined, provider: ProviderId): ProviderId[] {
  const current = (disabled ?? []).filter((id) => KNOWN_PROVIDERS.has(id));
  if (current.includes(provider)) {
    return current.filter((id) => id !== provider);
  }
  return [...current, provider];
}

export function isModelHidden(
  provider: ProviderId,
  modelId: string,
  hidden?: Partial<Record<ProviderId, readonly string[]>>,
): boolean {
  const list = hidden?.[provider];
  if (!list?.length) {
    return false;
  }
  const canonical = canonicalModel(provider, modelId) ?? modelId;
  return list.includes(canonical) || list.includes(modelId);
}

/** Blendet ein Modell für einen Anbieter ein oder aus (normalisiert auf die kanonische ID). */
export function toggleHiddenModel(
  hidden: Partial<Record<ProviderId, string[]>> | undefined,
  provider: ProviderId,
  modelId: string,
): Partial<Record<ProviderId, string[]>> {
  const canonical = canonicalModel(provider, modelId) ?? modelId;
  const current = hidden?.[provider] ?? [];
  const exists = current.includes(canonical) || current.includes(modelId);
  const nextList = exists
    ? current.filter((id) => id !== canonical && id !== modelId)
    : [...current, canonical];
  const next: Partial<Record<ProviderId, string[]>> = { ...hidden };
  if (nextList.length > 0) {
    next[provider] = nextList;
    return next;
  }
  delete next[provider];
  return next;
}

function preferredClaudeModel(models: readonly ModelInfo[] | undefined): string {
  const active = (models ?? []).filter((model) => !model.image && !model.legacy);
  const sonnet = active.find((model) => /(?:^|-)sonnet(?:[-.]|$)/i.test(model.id));
  if (sonnet) {
    return canonicalModel('claude', sonnet.id) ?? sonnet.id;
  }
  const first = active[0];
  if (first) {
    return canonicalModel('claude', first.id) ?? first.id;
  }
  return 'claude-sonnet-5-6';
}

/** Standardmodell eines Anbieters, das nicht ausgeblendet ist (Rückfall auf das erste sichtbare Modell). */
export function defaultVisibleModel(
  provider: ProviderId,
  status?: { installed?: boolean; models: ModelInfo[] },
  options?: { customModels?: string[]; hiddenModels?: Partial<Record<ProviderId, string[]>>; showOlderModels?: boolean },
): string | undefined {
  const preferred = provider === 'claude'
    ? preferredClaudeModel(status?.models)
    : provider === 'kimi'
      ? (status?.models[0]?.id ?? 'kimi-code/k3.1-pro')
      : status?.models[0]?.id;
  if (preferred && !isModelHidden(provider, preferred, options?.hiddenModels)) {
    return preferred;
  }
  const choices = modelChoices(
    provider,
    status ? { [provider]: { installed: status.installed ?? true, models: status.models } } : {},
    options?.customModels,
    false,
  );
  const visible = choices.filter((model) => !isModelHidden(provider, model.id, options?.hiddenModels));
  const current = visible.find((model) => options?.showOlderModels || !model.legacy);
  return current?.id ?? visible[0]?.id ?? preferred;
}

/** Rückfall, solange die CLI nicht installiert ist oder ihre Modellliste nicht liefert; sonst kommt die Liste aus `kimi provider list`. */
export const KIMI_MODELS: ModelInfo[] = [
  { id: 'kimi-code/k3.1-pro', label: 'Kimi K3.1 Pro', efforts: ['low', 'high', 'max'] },
  { id: 'kimi-code/k3.1-pro-highspeed', label: 'Kimi K3.1 Pro Highspeed', efforts: ['low', 'high', 'max'] },
  { id: 'kimi-code/kimi-for-coding', label: 'Kimi K2.8 Preview', efforts: ['low', 'high', 'max'] },
  { id: 'kimi-code/kimi-for-coding-highspeed', label: 'Kimi K2.7 Code Highspeed', efforts: [] },
  { id: 'kimi-code/k3', label: 'Kimi K3', efforts: ['low', 'high', 'max'], legacy: true },
  { id: 'kimi-code/k3-256k', label: 'Kimi K3 256K', efforts: ['low', 'high', 'max'], legacy: true },
];

// Versioned IDs keep an explicit selection stable when CLI aliases move to a newer release.
// Fallback list used alongside dynamic discovery from Claude Code's local model-catalog cache.
export const CLAUDE_MODELS: ModelInfo[] = [
  { id: 'claude-opus-5-6', label: 'Claude Opus 5.6' },
  { id: 'claude-fable-5-2', label: 'Claude Fable 5.2' },
  { id: 'claude-sonnet-5-6', label: 'Claude Sonnet 5.6' },
  { id: 'claude-haiku-5-5', label: 'Claude Haiku 5.5' },
  { id: 'claude-opus-5-5', label: 'Claude Opus 5.5', legacy: true },
  { id: 'claude-sonnet-5-5', label: 'Claude Sonnet 5.5', legacy: true },
  { id: 'claude-fable-5-1', label: 'Claude Fable 5.1', legacy: true },
  { id: 'claude-fable-5', label: 'Claude Fable 5', legacy: true },
  { id: 'claude-opus-5', label: 'Claude Opus 5', legacy: true },
  { id: 'claude-sonnet-5', label: 'Claude Sonnet 5', legacy: true },
  { id: 'claude-opus-4-8', label: 'Claude Opus 4.8', legacy: true },
  { id: 'claude-opus-4-7', label: 'Claude Opus 4.7', legacy: true },
  { id: 'claude-opus-4-6', label: 'Claude Opus 4.6', legacy: true, efforts: ['low', 'medium', 'high', 'max'] },
  { id: 'claude-sonnet-4-6', label: 'Claude Sonnet 4.6', legacy: true, efforts: ['low', 'medium', 'high', 'max'] },
  { id: 'claude-opus-4-5', label: 'Claude Opus 4.5', legacy: true },
  { id: 'claude-sonnet-4-5', label: 'Claude Sonnet 4.5', legacy: true },
  { id: 'claude-haiku-4-5-20251001', label: 'Claude Haiku 4.5', legacy: true, efforts: [] },
];

const CLAUDE_ALIASES: Record<string, string> = {
  fable: 'claude-fable-5-2', opus: 'claude-opus-5-6', sonnet: 'claude-sonnet-5-6', haiku: 'claude-haiku-5-5',
  'claude-haiku-4-5': 'claude-haiku-4-5-20251001',
};

export function canonicalModel(provider: ProviderId, id?: string): string | undefined {
  if (provider === 'kimi' && id) {
    return kimiAlias(id);
  }
  return provider === 'claude' && id ? CLAUDE_ALIASES[id] ?? id : id;
}

export const EFFORT_LABELS: Record<string, string> = {
  low: 'Niedrig', medium: 'Mittel', high: 'Hoch', xhigh: 'Sehr hoch', max: 'Maximal', ultra: 'Ultra',
};

export const DEFAULT_OPTIONS: Record<ProviderId, ProviderOptions> = {
  acp: { permission: 'readonly' },
  claude: { permission: 'acceptEdits', model: 'claude-sonnet-5-6' },
  codex: { sandbox: 'workspace-write' },
  antigravity: { permission: 'allow-commands' },
  kimi: { permission: 'auto', model: 'kimi-code/k3.1-pro' },
  opencode: {},
  ollama: {},
  local: {},
  api: {},
};

// ---- Berechtigungsmodi (pro Chat wählbar) ---------------------------------------------------------------------------------
export type ModeId = 'ask' | 'edit' | 'plan' | 'yolo' | 'auto' | 'noask' | 'full' | 'review';

export const MODES: { id: ModeId; icon: string; label: string; hint: string }[] = [
  { id: 'review', icon: 'lucide:clipboard-check', label: 'Request review', hint: 'Plant zuerst; keine Änderungen bis zur Freigabe durch Moduswechsel' },
  { id: 'ask', icon: 'lucide:message-circle-question', label: 'Fragen', hint: 'Fragt vor Änderungen – nicht erlaubte Tools werden headless abgelehnt' },
  { id: 'edit', icon: 'lucide:file-pen-line', label: 'Bearbeiten', hint: 'Dateiänderungen ohne Rückfrage' },
  { id: 'plan', icon: 'lucide:map', label: 'Plan', hint: 'Nur lesen und planen, nichts ändern' },
  { id: 'yolo', icon: 'lucide:zap', label: 'YOLO', hint: 'Ask When Needed: Routine-Edits & Befehle automatisch, riskante Aktionen fragen nach' },
  { id: 'auto', icon: 'lucide:sparkles', label: 'Auto', hint: 'Automatische Freigabe nach Einschätzung der CLI' },
  { id: 'noask', icon: 'lucide:bell-off', label: 'Nicht fragen', hint: 'Keine Rückfragen – nur vorab erlaubte bzw. alle Tools' },
  { id: 'full', icon: 'lucide:shield-alert', label: 'Vollzugriff', hint: 'Keine Prüfungen und keine Sandbox – gefährlich' },
];

/** Welche Modi ein Anbieter kennt und wie sie auf dessen Optionen abgebildet werden. */
const MODE_MAP: Partial<Record<ProviderId, Partial<Record<ModeId, ProviderOptions>>>> = {
  claude: {
    ask: { permission: 'manual' }, edit: { permission: 'acceptEdits' }, plan: { permission: 'plan' },
    auto: { permission: 'auto' }, full: { fullAccess: true },
  },
  codex: {
    auto: { sandbox: 'workspace-write', approvalPolicy: 'on-request' }, full: { fullAccess: true },
  },
  antigravity: {
    review: { permission: 'plan' }, ask: { permission: 'default' },
    auto: { permission: 'auto' }, full: { fullAccess: true },
  },
  kimi: {
    ask: { permission: 'manual' },
    plan: { permission: 'plan' },
    yolo: { permission: 'yolo' },
    auto: { permission: 'auto' },
  },
};

export const modesFor = (p: ProviderId): ModeId[] => Object.keys(MODE_MAP[p] ?? {}) as ModeId[];

/** Optionen-Patch für einen Modus (setzt die jeweils anderen Rechte-Felder zurück). */
export function modePatch(p: ProviderId, mode: ModeId): ProviderOptions {
  const m = MODE_MAP[p]?.[mode];
  if (!m) return {};
  return { permission: undefined, sandbox: undefined, approvalPolicy: undefined, fullAccess: false, ...m };
}

/** Aktueller Modus aus den Optionen eines Chats. */
export function currentMode(p: ProviderId, o: ProviderOptions): ModeId {
  if (p === 'kimi') {
    const perm = o.permission;
    if (perm === 'plan') return 'plan';
    if (perm === 'manual' || perm === 'default' || perm === 'ask') return 'ask';
    if (perm === 'yolo') return 'yolo';
    return 'auto';
  }
  if (o.fullAccess || o.permission === 'bypassPermissions' || o.sandbox === 'danger-full-access' || (p === 'antigravity' && o.permission === 'allow-commands')) return 'full';
  if (p === 'claude' && o.permission === 'dontAsk') return 'noask';
  if (p === 'antigravity' && o.permission === 'accept-edits') return 'edit';
  if (p === 'codex' && o.sandbox === 'read-only') return 'plan';
  if (p === 'codex' && o.sandbox === 'workspace-write' && !o.approvalPolicy) return 'auto';
  const map = MODE_MAP[p];
  if (!map) return 'edit';
  for (const [id, patch] of Object.entries(map) as [ModeId, ProviderOptions][]) {
    if (id === 'full') continue;
    if (patch.permission !== undefined && patch.permission === o.permission) return id;
    if (patch.sandbox !== undefined && patch.sandbox === o.sandbox && (!patch.approvalPolicy || patch.approvalPolicy === o.approvalPolicy)) return id;
  }
  // Unbekannt/Standard: bei Claude und Antigravity ist der Standard „Fragen“, bei Codex „Auto“
  return p === 'codex' ? 'auto' : 'ask';
}


export function modeLabel(p: ProviderId, id: ModeId): string {
  if (id === 'ask') return p === 'antigravity' ? 'Default / Ask' : 'Manuell / Ask';
  if (id === 'full') return p === 'antigravity' ? 'Turbo / Full access' : 'Full access';
  if (id === 'edit') return 'Accept edits';
  return MODES.find((m) => m.id === id)?.label ?? id;
}

export const isChatModel = (id: string): boolean => !/(?:^|\/)(?:gpt-reserve|codex-auto-review)$/i.test(id);

/** Keep transport IDs intact; normalize names only for presentation. */
export function modelLabel(model: ModelInfo): string {
  // Ollama tags (including quantization names) are part of the exact model name.
  if (model.id.includes(':') && !model.id.startsWith('opencode/')) return model.label;
  const raw = model.label.replace(/^opencode\//i, '');
  if (model.label !== model.id && !model.label.includes('/')) {
    return normalizeGemini4Label(model.id, model.label);
  }
  const formatted = raw.replace(/^opencode\//i, '').replace(/-free$/i, ' · Free')
    .replace(/\b(gpt|glm|vl)\b/gi, (v) => v.toUpperCase())
    .replace(/\bkimi\b/gi, 'Kimi').replace(/\bk3(\.1)?\b/gi, (v) => v.toUpperCase())
    .replace(/\b256k\b/gi, '256K')
    .replace(/deepseek/gi, 'DeepSeek').replace(/nemotron/gi, 'Nemotron')
    .replace(/longcat/gi, 'LongCat').replace(/mimo/gi, 'MiMo')
    .replace(/[-_]/g, ' ').replace(/\b(gemini|neon|carbon|helium|hydrogen|beam|big|pickle|flash|preview|ultra|lightning|super|space|bunny|pro|highspeed)\b/gi, (v) => v[0].toUpperCase() + v.slice(1));
  return normalizeGemini4Label(model.id, formatted);
}

export function effortLabel(p: ProviderId, value: string): string {
  if (value === 'xhigh' && p === 'claude') return 'Extra';
  return EFFORT_LABELS[value] ?? value;
}

export function modelEfforts(p: ProviderId, info?: ModelInfo): string[] {
  return info?.efforts ?? PROVIDERS[p].efforts.map((e) => e.value);
}

const TERMINAL_GENERIC_FONTS = new Set(['ui-monospace', 'monospace']);
const TERMINAL_SYMBOL_FALLBACKS = [
  "'Symbols Nerd Font Mono'",
  "'Symbols Nerd Font'",
  "'JetBrainsMono Nerd Font Mono'",
  "'JetBrainsMono Nerd Font'",
  "'FiraCode Nerd Font Mono'",
  "'FiraCode Nerd Font'",
  "'CaskaydiaMono Nerd Font Mono'",
  "'CaskaydiaCove Nerd Font Mono'",
  "'MesloLGS Nerd Font Mono'",
  "'MesloLGS NF'",
  "'Hack Nerd Font Mono'",
  "'Noto Sans Symbols 2'",
  "'Noto Sans Symbols'",
  "'Noto Color Emoji'",
  "'Apple Color Emoji'",
  "'Segoe UI Emoji'",
];

function normalizeFontToken(font: string): string {
  return font.trim().replace(/^['"]|['"]$/g, '').toLowerCase();
}

/** Ensures Nerd Font, Powerline, symbol, and emoji fallbacks are placed before generic monospace families. */
export function withTerminalFontFallbacks(fontFamily: string): string {
  const tokens = fontFamily.split(',').map((entry) => entry.trim()).filter(Boolean);
  const concrete: string[] = [];
  const generics: string[] = [];
  const seen = new Set<string>();

  for (const token of tokens) {
    const key = normalizeFontToken(token);
    if (!key || seen.has(key)) {
      continue;
    }
    seen.add(key);
    if (TERMINAL_GENERIC_FONTS.has(key)) {
      generics.push(token);
    } else {
      concrete.push(token);
    }
  }

  for (const fallback of TERMINAL_SYMBOL_FALLBACKS) {
    const key = normalizeFontToken(fallback);
    if (seen.has(key)) {
      continue;
    }
    seen.add(key);
    concrete.push(fallback);
  }

  for (const generic of ['ui-monospace', 'monospace']) {
    if (!seen.has(generic)) {
      generics.push(generic);
    }
  }

  return [...concrete, ...generics].join(', ');
}

export function defaultTerminal(): TerminalStyle {
  return {
    theme: 'app',
    fontFamily: "'JetBrainsMono Nerd Font Mono', 'JetBrains Mono', 'FiraCode Nerd Font Mono', 'Fira Code', ui-monospace, monospace",
    fontSize: 12.5,
    lineHeight: 1.2,
    cursorStyle: 'block',
    cursorBlink: true,
    scrollback: 5000,
  };
}

type TermColors = { background: string; foreground: string; cursor: string; selectionBackground: string; black: string; red: string; green: string; yellow: string; blue: string; magenta: string; cyan: string; white: string; brightBlack: string; brightRed: string; brightGreen: string; brightYellow: string; brightBlue: string; brightMagenta: string; brightCyan: string; brightWhite: string };
/** Farbschemata fürs Terminal (zusätzlich zu „App“). */
export const TERMINAL_THEMES: Record<string, { label: string; colors: TermColors }> = {
  dracula: { label: 'Dracula', colors: { background: '#282a36', foreground: '#f8f8f2', cursor: '#f8f8f2', selectionBackground: '#44475a', black: '#21222c', red: '#ff5555', green: '#50fa7b', yellow: '#f1fa8c', blue: '#bd93f9', magenta: '#ff79c6', cyan: '#8be9fd', white: '#f8f8f2', brightBlack: '#6272a4', brightRed: '#ff6e6e', brightGreen: '#69ff94', brightYellow: '#ffffa5', brightBlue: '#d6acff', brightMagenta: '#ff92df', brightCyan: '#a4ffff', brightWhite: '#ffffff' } },
  nord: { label: 'Nord', colors: { background: '#2e3440', foreground: '#d8dee9', cursor: '#d8dee9', selectionBackground: '#434c5e', black: '#3b4252', red: '#bf616a', green: '#a3be8c', yellow: '#ebcb8b', blue: '#81a1c1', magenta: '#b48ead', cyan: '#88c0d0', white: '#e5e9f0', brightBlack: '#4c566a', brightRed: '#bf616a', brightGreen: '#a3be8c', brightYellow: '#ebcb8b', brightBlue: '#81a1c1', brightMagenta: '#b48ead', brightCyan: '#8fbcbb', brightWhite: '#eceff4' } },
  'one-dark': { label: 'One Dark', colors: { background: '#282c34', foreground: '#abb2bf', cursor: '#528bff', selectionBackground: '#3e4451', black: '#282c34', red: '#e06c75', green: '#98c379', yellow: '#e5c07b', blue: '#61afef', magenta: '#c678dd', cyan: '#56b6c2', white: '#abb2bf', brightBlack: '#5c6370', brightRed: '#e06c75', brightGreen: '#98c379', brightYellow: '#e5c07b', brightBlue: '#61afef', brightMagenta: '#c678dd', brightCyan: '#56b6c2', brightWhite: '#ffffff' } },
  'tokyo-night': { label: 'Tokyo Night', colors: { background: '#1a1b26', foreground: '#c0caf5', cursor: '#c0caf5', selectionBackground: '#33467c', black: '#15161e', red: '#f7768e', green: '#9ece6a', yellow: '#e0af68', blue: '#7aa2f7', magenta: '#bb9af7', cyan: '#7dcfff', white: '#a9b1d6', brightBlack: '#414868', brightRed: '#f7768e', brightGreen: '#9ece6a', brightYellow: '#e0af68', brightBlue: '#7aa2f7', brightMagenta: '#bb9af7', brightCyan: '#7dcfff', brightWhite: '#c0caf5' } },
  'solarized-dark': { label: 'Solarized Dark', colors: { background: '#002b36', foreground: '#839496', cursor: '#93a1a1', selectionBackground: '#073642', black: '#073642', red: '#dc322f', green: '#859900', yellow: '#b58900', blue: '#268bd2', magenta: '#d33682', cyan: '#2aa198', white: '#eee8d5', brightBlack: '#586e75', brightRed: '#cb4b16', brightGreen: '#586e75', brightYellow: '#657b83', brightBlue: '#839496', brightMagenta: '#6c71c4', brightCyan: '#93a1a1', brightWhite: '#fdf6e3' } },
  'solarized-light': { label: 'Solarized Light', colors: { background: '#fdf6e3', foreground: '#657b83', cursor: '#586e75', selectionBackground: '#eee8d5', black: '#073642', red: '#dc322f', green: '#859900', yellow: '#b58900', blue: '#268bd2', magenta: '#d33682', cyan: '#2aa198', white: '#eee8d5', brightBlack: '#002b36', brightRed: '#cb4b16', brightGreen: '#586e75', brightYellow: '#657b83', brightBlue: '#839496', brightMagenta: '#6c71c4', brightCyan: '#93a1a1', brightWhite: '#fdf6e3' } },
  'github-light': { label: 'GitHub Light', colors: { background: '#ffffff', foreground: '#24292f', cursor: '#0969da', selectionBackground: '#ddf4ff', black: '#24292f', red: '#cf222e', green: '#116329', yellow: '#4d2d00', blue: '#0969da', magenta: '#8250df', cyan: '#1b7c83', white: '#6e7781', brightBlack: '#57606a', brightRed: '#a40e26', brightGreen: '#1a7f37', brightYellow: '#633c01', brightBlue: '#218bff', brightMagenta: '#a475f9', brightCyan: '#3192aa', brightWhite: '#8c959f' } },
};

export function defaultDock(): DockState {
  return {
    panels: {
      terminal: { visible: false, pos: 'bottom' as const },
      files: { visible: false, pos: 'left' as const },
      agents: { visible: false, pos: 'right' as const },
      changes: { visible: false, pos: 'right' as const },
    },
    sizes: { left: 280, right: 340, top: 260, bottom: 280 },
  };
}


// ---- Bildgenerierung -----------------------------------------------------------------------------------------------

export interface ImageEngine { id: string; label: string; via: string; provider: ProviderId; hint: string; model?: string }

/** Bild-Engines, die über vorhandene Anmeldungen laufen (kein API-Key): GPT Image über Codex (ChatGPT-Plan), Nano Banana über Antigravity. */
export const IMAGE_ENGINES: ImageEngine[] = [
  { id: 'gpt-image', label: 'GPT Image', via: 'Codex · ChatGPT-Plan', provider: 'codex', hint: 'Fotos, Illustrationen, Text im Bild, Bearbeiten mit Referenzbildern' },
  { id: 'gpt-image-2.5-sunburst', label: 'GPT Image 2.5 · Sunburst', model: 'gpt-image-2.5-sunburst', via: 'Codex', provider: 'codex', hint: 'Version wird angefordert; Modellzugriff über die CLI erforderlich' },
  { id: 'gpt-image-2.5-flare', label: 'GPT Image 2.5 · Flare', model: 'gpt-image-2.5-flare', via: 'Codex', provider: 'codex', hint: 'Version wird angefordert; Modellzugriff über die CLI erforderlich' },
  { id: 'nano-banana-2', label: 'Nano Banana 2', model: 'gemini-3.1-flash-image', via: 'Antigravity', provider: 'antigravity', hint: 'Version wird angefordert; Modellzugriff über die CLI erforderlich' },
  { id: 'nano-banana', model: 'gemini-2.5-flash-image', label: 'Nano Banana', via: 'Antigravity · Gemini', provider: 'antigravity', hint: 'Schnelle Bilder und Bearbeitungen mit Gemini' },
];

/** Verfügbare Engines inkl. lokaler Ollama-Bildmodelle. */
export function imageEngines(statuses: Partial<Record<ProviderId, { installed: boolean; models: ModelInfo[] }>>): ImageEngine[] {
  const fixed = IMAGE_ENGINES.filter((e) => statuses[e.provider]?.installed);
  const local = (statuses.ollama?.installed ? statuses.ollama.models : []).filter((m) => m.image)
    .map((m) => ({ id: `ollama:${m.id}`, label: m.id, via: 'Ollama · lokal', provider: 'ollama' as const, hint: 'Lokales Bildmodell' }));
  return [...fixed, ...local];
}

export function imageEngineLabel(id?: string): string {
  if (!id) return '';
  return IMAGE_ENGINES.find((e) => e.id === id)?.label ?? id.replace(/^ollama:/, '');
}

/** The same entries and row presentation serve chat, quick prompts and provider options. */
export function modelChoices(
  provider: ProviderId,
  statuses: Partial<Record<ProviderId, { installed: boolean; models: ModelInfo[] }>>,
  customIds: string[] = [],
  includeImages = false,
): ModelInfo[] {
  // Kimi: die feste Liste gilt nur, solange die CLI keine eigene liefert – sonst erschienen Modelle, die das Konto gar nicht hat.
  const detected = statuses[provider]?.models ?? [];
  const regular = provider === 'claude'
    ? mergeClaudeModels(detected, CLAUDE_MODELS, (id) => canonicalModel('claude', id) ?? id)
    : (() => {
        const known = provider === 'kimi' && !detected.length ? KIMI_MODELS : [];
        return [...known, ...detected]
          .filter((m) => !m.image)
          .map((m) => {
            const id = canonicalModel(provider, m.id)!;
            return { ...m, ...known.find((entry) => entry.id === id), id };
          });
      })();
  const custom = customIds.map((raw) => {
    const id = canonicalModel(provider, raw)!;
    return { id, label: id, group: 'Custom' };
  });
  const images = includeImages ? imageEngines(statuses).filter((e) => e.provider === provider)
    .map((e) => ({ id: `image:${e.id}`, label: e.label, image: true, imageEngine: e.id, efforts: [] })) : [];
  return [...new Map([...regular, ...custom.filter((m) => !regular.some((r) => r.id === m.id)), ...images]
    .filter((m) => isChatModel(m.id)).map((m) => [m.id, m])).values()];
}

/** Clear the image route on text selection, and never leak an image engine ID into a text CLI call. */
export function selectModelOptions(base: ProviderOptions, id: string, info?: ModelInfo, imageEngine?: string): ProviderOptions {
  if (imageEngine) return { ...base, chatMode: 'image', model: undefined, imageGen: imageEngine, effort: undefined, speed: undefined };
  return { ...base, chatMode: base.chatMode === 'image' ? 'coding' : base.chatMode, model: id, imageGen: undefined,
    effort: base.effort && info?.efforts && !info.efforts.includes(base.effort) ? undefined : base.effort,
    speed: info?.speedTiers?.some((tier) => tier.id === base.speed) ? base.speed : undefined,
  };
}
