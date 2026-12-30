import { randomUUID } from 'node:crypto';
import { createReadStream, promises as fsp } from 'node:fs';
import { homedir } from 'node:os';
import { join } from 'node:path';
import { createInterface } from 'node:readline';
import { fileURLToPath } from 'node:url';
import type { Block, ImportEntry, ImportedSession, Message, ProviderId } from '../shared/types';

const HEAD_BYTES = 256 * 1024;
const AGY_DATA_DIRS = ['antigravity-cli', 'antigravity'] as const;
const AGY_DB_LIMIT = 400;
const AGY_HEAD_FALLBACK_LINES = 20;
const AGY_MAX_TOOL_OUTPUT_CHARS = 8_000;
const AGY_MAX_TOOL_ARG_CHARS = 4_000;
const AGY_MAX_TOOL_ARG_ITEMS = 50;
const AGY_MAX_TOOL_ARG_DEPTH = 4;
const AGY_YIELD_EVERY_LINES = 500;
const IMPORT_LIST_LIMIT = 800;
/** Gibt dem Event-Loop des Hauptprozesses Luft zwischen zwei Dateien, damit Fenster und Streaming nicht ruckeln. */
const tick = () => new Promise<void>((r) => setImmediate(r));

async function readHead(file: string): Promise<string[]> {
  try {
    const fh = await fsp.open(file, 'r');
    try {
      const st = await fh.stat();
      const len = Math.min(HEAD_BYTES, st.size);
      const buf = Buffer.alloc(len);
      await fh.read(buf, 0, len, 0);
      return buf.toString('utf8').split('\n').slice(0, -1);
    } finally {
      await fh.close();
    }
  } catch {
    return [];
  }
}

const safe = (l: string): Record<string, any> | null => { try { return JSON.parse(l); } catch { return null; } };
/** Prompts, die der Multi-Agent-Orchestrator oder Diskussionsmodus selbst an die CLIs schickt – keine echten Chats. */
const isHubPrompt = (t: string) =>
  /^(Frage\/Aufgabe:|Du bist Schiedsrichter|Gesamtziel:|Ziel:\s|Aufgabe:\s|Frage:\s|Du arbeitest als|Du nimmst an einer Multi-Modell-KI-Diskussionsrunde|You are participating in a multi-model AI roundtable)/.test(
    t.trim(),
  );
const clip = (s: string, n = 70) => { const t = s.replace(/\s+/g, ' ').trim(); return t.length > n ? t.slice(0, n) + '…' : t; };

async function walk(dir: string, match: (n: string) => boolean, out: string[] = [], depth = 0): Promise<string[]> {
  if (depth > 5) return out;
  let entries: import('node:fs').Dirent[] = [];
  try {
    entries = await fsp.readdir(dir, { withFileTypes: true });
  } catch {
    return out;
  }
  for (const n of entries) {
    const p = join(dir, n.name);
    if (n.isDirectory()) await walk(p, match, out, depth + 1);
    else if (match(n.name)) out.push(p);
  }
  return out;
}

// ---- Claude Code ---------------------------------------------------------------------------------

const claudeRoot = () => join(homedir(), '.claude', 'projects');

function claudeUserText(m: Record<string, any>): string | null {
  if (m.isMeta || m.isSidechain) return null;
  const c = m.message?.content;
  let text = '';
  if (typeof c === 'string') text = c;
  else if (Array.isArray(c)) {
    if (c.some((b: any) => b.type === 'tool_result')) return null;
    text = c.filter((b: any) => b.type === 'text').map((b: any) => b.text).join('\n');
  }
  text = text.trim();
  if (!text || /^<(command-|local-command|system-reminder|bash-)/.test(text) || text.startsWith('Caveat:')) return null;
  return text;
}

async function listClaude(): Promise<ImportEntry[]> {
  const out: ImportEntry[] = [];
  const files = await walk(claudeRoot(), (n) => n.endsWith('.jsonl'), [], 3);
  for (const file of files) {
    await tick();
    if (file.includes('/subagents/')) continue;
    let title = ''; let cwd = ''; let custom = '';
    const lines = await readHead(file);
    for (const l of lines) {
      const m = safe(l);
      if (!m) continue;
      if (!cwd && typeof m.cwd === 'string') cwd = m.cwd;
      if (m.type === 'custom-title' && typeof m.customTitle === 'string') custom = m.customTitle;
      if (!title && m.type === 'user') { const t = claudeUserText(m); if (t) title = clip(t); }
    }
    if ((!title && !custom) || isHubPrompt(title)) continue;
    let updatedAt = Date.now();
    try { const st = await fsp.stat(file); updatedAt = st.mtimeMs; } catch { /* ignore */ }
    out.push({ provider: 'claude', sessionId: file.split('/').pop()!.replace('.jsonl', ''), cwd: cwd || homedir(), title: custom || title, updatedAt, file });
  }
  return out;
}

async function loadClaude(file: string): Promise<Message[]> {
  const msgs: Message[] = [];
  let cur: Message | null = null;
  const toolIdx = new Map<string, Block & { kind: 'tool' }>();
  let content = '';
  try { content = await fsp.readFile(file, 'utf8'); } catch { return []; }
  for (const l of content.split('\n')) {
    const m = safe(l);
    if (!m || m.isSidechain) continue;
    const ts = m.timestamp ? Date.parse(m.timestamp) : Date.now();
    if (m.type === 'user') {
      const c = m.message?.content;
      if (Array.isArray(c)) {
        for (const b of c) {
          if (b.type === 'tool_result' && toolIdx.has(b.tool_use_id)) {
            const t = toolIdx.get(b.tool_use_id)!;
            t.running = false; t.isError = !!b.is_error;
            t.output = typeof b.content === 'string' ? b.content : Array.isArray(b.content) ? b.content.map((x: any) => x.text ?? '').join('\n') : '';
          }
        }
      }
      const text = claudeUserText(m);
      if (text) { cur = null; msgs.push({ id: randomUUID(), role: 'user', blocks: [{ kind: 'text', text }], createdAt: ts }); }
    } else if (m.type === 'assistant') {
      const c = m.message?.content;
      if (!Array.isArray(c)) continue;
      if (!cur) { cur = { id: randomUUID(), role: 'assistant', provider: 'claude', blocks: [], createdAt: ts }; msgs.push(cur); }
      for (const b of c) {
        if (b.type === 'text' && b.text?.trim()) cur.blocks.push({ kind: 'text', text: b.text });
        else if (b.type === 'thinking' && b.thinking) cur.blocks.push({ kind: 'thinking', text: b.thinking });
        else if (b.type === 'tool_use') {
          const blk: Block & { kind: 'tool' } = { kind: 'tool', id: b.id, name: b.name, input: b.input, running: false };
          cur.blocks.push(blk); toolIdx.set(b.id, blk);
        }
      }
    }
  }
  return msgs.filter((x) => x.blocks.length);
}

// ---- Codex ---------------------------------------------------------------------------------------

const codexRoot = () => join(homedir(), '.codex', 'sessions');

function codexUserText(it: Record<string, any>): string {
  const t = (it.content ?? []).filter((b: any) => b.type === 'text').map((b: any) => b.text).join('\n');
  const req = /## My request:\s*([\s\S]*)$/.exec(t);
  return (req ? req[1] : t).trim();
}

async function listCodex(): Promise<ImportEntry[]> {
  const out: ImportEntry[] = [];
  const files = await walk(codexRoot(), (n) => n.startsWith('rollout-') && n.endsWith('.jsonl'));
  for (const file of files) {
    await tick();
    let id = ''; let cwd = ''; let title = '';
    const lines = await readHead(file);
    for (const l of lines) {
      const m = safe(l);
      if (!m) continue;
      if (m.type === 'session_meta') { id = m.payload?.id ?? ''; cwd = m.payload?.cwd ?? ''; }
      if (!title && m.type === 'event_msg' && m.payload?.type === 'item_completed' && m.payload.item?.type === 'UserMessage') title = clip(codexUserText(m.payload.item));
      if (id && title) break;
    }
    if (!id || !title || isHubPrompt(title)) continue; // Multi-Agent-Läufe des Hubs selbst überspringen
    let updatedAt = Date.now();
    try { const st = await fsp.stat(file); updatedAt = st.mtimeMs; } catch { /* ignore */ }
    out.push({ provider: 'codex', sessionId: id, cwd: cwd || homedir(), title, updatedAt, file });
  }
  return out;
}

async function loadCodex(file: string): Promise<Message[]> {
  const msgs: Message[] = [];
  let cur: Message | null = null;
  const ensure = (ts: number) => cur ?? (cur = (msgs[msgs.push({ id: randomUUID(), role: 'assistant', provider: 'codex', blocks: [], createdAt: ts }) - 1]));
  let content = '';
  try { content = await fsp.readFile(file, 'utf8'); } catch { return []; }
  for (const l of content.split('\n')) {
    const m = safe(l);
    if (!m || m.type !== 'event_msg' || m.payload?.type !== 'item_completed') continue;
    const it = m.payload.item as Record<string, any>;
    const ts = m.timestamp ? Date.parse(m.timestamp) : Date.now();
    const id = String(it.id ?? randomUUID());
    switch (it.type) {
      case 'UserMessage': {
        const text = codexUserText(it);
        if (text) { cur = null; msgs.push({ id: randomUUID(), role: 'user', blocks: [{ kind: 'text', text }], createdAt: ts }); }
        break;
      }
      case 'AgentMessage': {
        const text = (it.content ?? []).map((b: any) => b.text ?? '').join('').trim();
        if (text) ensure(ts).blocks.push({ kind: 'text', text });
        break;
      }
      case 'Reasoning': {
        const text = (it.summary_text ?? []).map((x: any) => (typeof x === 'string' ? x : x.text ?? '')).join('\n').trim();
        if (text) ensure(ts).blocks.push({ kind: 'thinking', text });
        break;
      }
      case 'CommandExecution': {
        const cmd = Array.isArray(it.command) ? it.command[it.command.length - 1] : String(it.command ?? '');
        ensure(ts).blocks.push({ kind: 'tool', id, name: 'Shell', input: { command: cmd }, output: String(it.aggregated_output ?? ''), isError: it.exit_code != null && it.exit_code !== 0, running: false });
        break;
      }
      case 'FileChange': {
        const files = Object.entries((it.changes ?? {}) as Record<string, { type: string }>).map(([p, c]) => `${c.type} ${p}`);
        ensure(ts).blocks.push({ kind: 'tool', id, name: 'Dateiänderung', input: { files }, output: files.join('\n'), running: false });
        break;
      }
      case 'McpToolCall':
        ensure(ts).blocks.push({ kind: 'tool', id, name: `${it.server ?? 'mcp'}:${it.tool ?? ''}`, input: it.arguments, output: typeof it.result === 'string' ? it.result : JSON.stringify(it.result?.content?.[0]?.text ?? '').slice(0, 4000), isError: it.status === 'failed', running: false });
        break;
      case 'Extension':
        if (it.kind === 'web.search') ensure(ts).blocks.push({ kind: 'tool', id, name: 'Websuche', input: { query: it.query }, output: '', running: false });
        break;
    }
  }
  return msgs.filter((x) => x.blocks.length);
}

// ---- Kimi Code -----------------------------------------------------------------------------------

const kimiIndex = () => join(homedir(), '.kimi-code', 'session_index.jsonl');

function kimiTextParts(content: unknown): string {
  if (typeof content === 'string') return content.trim();
  if (!Array.isArray(content)) return '';
  return content
    .filter((b: any) => b?.type === 'text' && typeof b.text === 'string')
    .map((b: any) => b.text)
    .join('\n')
    .trim();
}

async function listKimi(): Promise<ImportEntry[]> {
  const out: ImportEntry[] = [];
  let raw = '';
  try { raw = await fsp.readFile(kimiIndex(), 'utf8'); } catch { return out; }
  const seen = new Set<string>();
  const entries = raw.split('\n').map(safe).filter((e): e is Record<string, any> => Boolean(e?.sessionId && e?.sessionDir));
  for (const idx of entries) {
    await tick();
    const sessionId = String(idx.sessionId);
    if (seen.has(sessionId)) continue;
    seen.add(sessionId);
    const wireFile = join(String(idx.sessionDir), 'agents', 'main', 'wire.jsonl');
    let title = '';
    const lines = await readHead(wireFile);
    for (const l of lines) {
      const ev = safe(l);
      if (ev?.type !== 'context.append_message') continue;
      const msg = ev.message;
      if (msg?.role !== 'user' || msg?.origin?.kind !== 'user') continue;
      const text = kimiTextParts(msg.content);
      if (text && !text.startsWith('<system-reminder>')) {
        title = clip(text);
        break;
      }
    }
    if (!title || isHubPrompt(title)) continue;
    let updatedAt = Date.now();
    try { const st = await fsp.stat(wireFile); updatedAt = st.mtimeMs; } catch { continue; }
    out.push({ provider: 'kimi', sessionId, cwd: String(idx.workDir || homedir()), title, updatedAt, file: wireFile });
  }
  return out;
}

async function loadKimi(file: string): Promise<Message[]> {
  const msgs: Message[] = [];
  let cur: Message | null = null;
  let activeModel: string | undefined;
  const toolIdx = new Map<string, Block & { kind: 'tool' }>();
  let content = '';
  try { content = await fsp.readFile(file, 'utf8'); } catch { return []; }

  const ensureAssistant = (ts: number): Message => {
    if (!cur) {
      cur = { id: randomUUID(), role: 'assistant', provider: 'kimi', model: activeModel, blocks: [], createdAt: ts };
      msgs.push(cur);
    }
    return cur;
  };

  for (const l of content.split('\n')) {
    const ev = safe(l);
    if (!ev) continue;
    const ts = typeof ev.time === 'number' ? ev.time : Date.now();

    if (ev.type === 'profile.bind' && typeof ev.modelAlias === 'string') {
      activeModel = ev.modelAlias;
      continue;
    }

    if (ev.type === 'context.append_loop_event' && ev.event && typeof ev.event === 'object') {
      const loopEv = ev.event as Record<string, any>;
      if (loopEv.type === 'content.part' && loopEv.part && typeof loopEv.part === 'object') {
        const part = loopEv.part as Record<string, any>;
        if (part.type === 'think' || part.type === 'thinking' || part.type === 'reasoning') {
          const text = String(part.think ?? part.thinking ?? part.text ?? '');
          if (text.trim()) {
            ensureAssistant(ts).blocks.push({ kind: 'thinking', text });
          }
        } else if (part.type === 'text' && typeof part.text === 'string' && part.text.trim()) {
          ensureAssistant(ts).blocks.push({ kind: 'text', text: part.text });
        }
        continue;
      }
      if (loopEv.type === 'tool.call') {
        const id = String(loopEv.toolCallId ?? loopEv.id ?? randomUUID());
        const name = String(loopEv.name ?? 'tool');
        let input: unknown = loopEv.args ?? loopEv.input;
        if (typeof input === 'string') {
          try { input = JSON.parse(input); } catch { /* keep string */ }
        }
        const tb: Block & { kind: 'tool' } = { kind: 'tool', id, name, input, running: false };
        ensureAssistant(ts).blocks.push(tb);
        toolIdx.set(id, tb);
        continue;
      }
      if (loopEv.type === 'tool.result') {
        const toolId = String(loopEv.toolCallId ?? loopEv.id ?? '');
        const existing = toolId ? toolIdx.get(toolId) : undefined;
        if (existing) {
          const res = loopEv.result && typeof loopEv.result === 'object' ? loopEv.result as Record<string, any> : {};
          existing.running = false;
          existing.isError = Boolean(res.isError ?? res.is_error ?? res.error);
          const rawOut = res.output ?? res.content ?? res.error ?? '';
          existing.output = typeof rawOut === 'string' ? rawOut : JSON.stringify(rawOut);
        }
        continue;
      }
      if (loopEv.type === 'step.end' && loopEv.usage && typeof loopEv.usage === 'object') {
        const target = cur as Message | null;
        if (target) {
          const u = loopEv.usage as Record<string, any>;
          const prev = target.usage ?? {};
          const inputOther = typeof u.inputOther === 'number' ? u.inputOther : 0;
          const inputCacheCreation = typeof u.inputCacheCreation === 'number' ? u.inputCacheCreation : 0;
          const inputCacheRead = typeof u.inputCacheRead === 'number' ? u.inputCacheRead : 0;
          const output = typeof u.output === 'number' ? u.output : 0;
          target.usage = {
            ...prev,
            inputTokens: (prev.inputTokens ?? 0) + inputOther + inputCacheCreation,
            outputTokens: (prev.outputTokens ?? 0) + output,
            cachedTokens: (prev.cachedTokens ?? 0) + inputCacheRead,
          };
        }
      }
      continue;
    }

    if (ev.type !== 'context.append_message') continue;
    const msg = ev.message;
    if (!msg || typeof msg !== 'object') continue;
    if (msg.role === 'user') {
      if (msg.origin?.kind !== 'user') continue;
      const text = kimiTextParts(msg.content);
      if (!text || text.startsWith('<system-reminder>')) continue;
      cur = null;
      msgs.push({ id: randomUUID(), role: 'user', blocks: [{ kind: 'text', text }], createdAt: ts });
      continue;
    }
    if (msg.role === 'tool') {
      const toolId = String(msg.toolCallId ?? msg.tool_call_id ?? '');
      const existing = toolId ? toolIdx.get(toolId) : undefined;
      if (existing) {
        existing.running = false;
        existing.isError = Boolean(msg.isError ?? msg.is_error);
        existing.output = kimiTextParts(msg.content);
      }
      continue;
    }
    if (msg.role === 'assistant') {
      const target = ensureAssistant(ts);
      if (typeof msg.reasoning_content === 'string' && msg.reasoning_content.trim()) {
        target.blocks.push({ kind: 'thinking', text: msg.reasoning_content });
      }
      if (Array.isArray(msg.content)) {
        for (const b of msg.content) {
          if ((b?.type === 'think' || b?.type === 'thinking') && typeof (b.think ?? b.thinking ?? b.text) === 'string') {
            target.blocks.push({ kind: 'thinking', text: String(b.think ?? b.thinking ?? b.text) });
          } else if (b?.type === 'text' && typeof b.text === 'string' && b.text.trim()) {
            target.blocks.push({ kind: 'text', text: b.text });
          }
        }
      } else if (typeof msg.content === 'string' && msg.content.trim()) {
        target.blocks.push({ kind: 'text', text: msg.content });
      }
      const calls = Array.isArray(msg.toolCalls) ? msg.toolCalls : Array.isArray(msg.tool_calls) ? msg.tool_calls : [];
      for (const call of calls) {
        const id = String(call?.id ?? randomUUID());
        const name = String(call?.function?.name ?? call?.name ?? 'tool');
        const rawArgs = call?.function?.arguments ?? call?.arguments ?? call?.input;
        let input: unknown = rawArgs;
        if (typeof rawArgs === 'string') {
          try { input = JSON.parse(rawArgs); } catch { input = rawArgs; }
        }
        const tb: Block & { kind: 'tool' } = { kind: 'tool', id, name, input, running: false };
        target.blocks.push(tb);
        toolIdx.set(id, tb);
      }
    }
  }
  return msgs.filter((x) => x.blocks.length);
}

// ---- Antigravity (agy) ---------------------------------------------------------------------------

interface AgyHistoryMeta {
  title: string;
  cwd: string;
  timestamp: number;
}

interface AgySummaryRow {
  conversation_id?: unknown;
  title?: unknown;
  preview?: unknown;
  workspace_uris?: unknown;
  last_modified_time?: unknown;
  app_data_dir?: unknown;
}

export function extractAgyUserText(raw: string): string {
  if (typeof raw !== 'string') return '';
  const withoutSummary = raw.replace(/<CONTEXT_SUMMARY>[\s\S]*?<\/CONTEXT_SUMMARY>/g, '');
  const reqMatch = /<USER_REQUEST>([\s\S]*?)<\/USER_REQUEST>/.exec(withoutSummary);
  if (reqMatch) return reqMatch[1].trim();
  return withoutSummary
    .replace(/<ADDITIONAL_METADATA>[\s\S]*?<\/ADDITIONAL_METADATA>/g, '')
    .replace(/<USER_SETTINGS_CHANGE>[\s\S]*?<\/USER_SETTINGS_CHANGE>/g, '')
    .replace(/<SYSTEM_MESSAGE>[\s\S]*?<\/SYSTEM_MESSAGE>/g, '')
    .replace(/<MEMORY>[\s\S]*?<\/MEMORY>/g, '')
    .trim();
}

export function parseAgyWorkspaceUri(uri: string): string | null {
  const trimmed = uri.trim();
  if (!trimmed) return null;
  let path = '';
  if (trimmed.startsWith('file://')) {
    try {
      path = fileURLToPath(trimmed);
    } catch {
      return null;
    }
  } else if (trimmed.startsWith('/') || /^[A-Za-z]:[\\/]/.test(trimmed)) {
    path = trimmed;
  } else {
    return null;
  }
  if (path.length > 1 && /[\\/]$/.test(path) && !/^[A-Za-z]:[\\/]$/.test(path)) {
    return path.slice(0, -1);
  }
  return path;
}

function parseAgyWorkspaceUris(raw: unknown): string | null {
  let list: unknown[] = [];
  if (Array.isArray(raw)) {
    list = raw;
  } else if (typeof raw === 'string' && raw.trim()) {
    try {
      const parsed = JSON.parse(raw);
      if (Array.isArray(parsed)) list = parsed;
    } catch {
      return parseAgyWorkspaceUri(raw);
    }
  }
  for (const item of list) {
    if (typeof item !== 'string') continue;
    const resolved = parseAgyWorkspaceUri(item);
    if (resolved) return resolved;
  }
  return null;
}

export function normalizeAgyModel(model: unknown): string | undefined {
  if (typeof model !== 'string') return undefined;
  const trimmed = model.trim();
  if (!trimmed) return undefined;
  return trimmed.replace(/(?:-tiered)?-(?:low|medium|high|xhigh|max)$/i, '');
}

function parseAgyTimestamp(raw: unknown): number {
  if (typeof raw === 'number' && Number.isFinite(raw)) return raw;
  if (typeof raw !== 'string') return 0;
  const trimmed = raw.trim();
  if (!trimmed) return 0;
  const normalized = trimmed
    .replace(/^(\d{4}-\d{2}-\d{2}) (\d{2}:\d{2}:\d{2})/, '$1T$2')
    .replace(/(\.\d{3})\d+/, '$1');
  const ms = Date.parse(normalized);
  return Number.isFinite(ms) ? ms : 0;
}

function sanitizeAgyToolArgs(args: unknown, depth = 0): unknown {
  if (args === null || args === undefined) return args;
  if (typeof args === 'string') {
    if (args.length <= AGY_MAX_TOOL_ARG_CHARS) return args;
    return `${args.slice(0, AGY_MAX_TOOL_ARG_CHARS)}… (gekürzt)`;
  }
  if (typeof args !== 'object') return args;
  if (depth >= AGY_MAX_TOOL_ARG_DEPTH) return '[…]';
  if (Array.isArray(args)) {
    const head = args.slice(0, AGY_MAX_TOOL_ARG_ITEMS).map((item) => sanitizeAgyToolArgs(item, depth + 1));
    if (args.length > AGY_MAX_TOOL_ARG_ITEMS) {
      head.push(`… (${args.length - AGY_MAX_TOOL_ARG_ITEMS} weitere)`);
    }
    return head;
  }
  const out: Record<string, unknown> = {};
  for (const [key, value] of Object.entries(args as Record<string, unknown>)) {
    out[key] = sanitizeAgyToolArgs(value, depth + 1);
  }
  return out;
}

function cleanAgyToolOutput(step: Record<string, any>): string {
  const raw = typeof step.content === 'string' ? step.content : '';
  let text = raw.replace(/^(?:Created At:[^\r\n]*\r?\n)?(?:Completed At:[^\r\n]*\r?\n)?/, '').trim();
  if (!text && step.error !== undefined && step.error !== null) {
    text = typeof step.error === 'string' ? step.error.trim() : JSON.stringify(step.error);
  }
  if (text.length > AGY_MAX_TOOL_OUTPUT_CHARS) {
    return `${text.slice(0, AGY_MAX_TOOL_OUTPUT_CHARS)}\n… (gekürzt)`;
  }
  return text;
}

async function resolveAgyTranscriptFile(
  geminiRoot: string,
  preferredAppDir: string,
  conversationId: string,
): Promise<string | null> {
  if (!conversationId || /[\\/]/.test(conversationId) || conversationId.includes('..')) {
    return null;
  }
  const dirs: string[] = [];
  if ((AGY_DATA_DIRS as readonly string[]).includes(preferredAppDir)) {
    dirs.push(preferredAppDir);
  }
  for (const dir of AGY_DATA_DIRS) {
    if (!dirs.includes(dir)) dirs.push(dir);
  }
  for (const dir of dirs) {
    const logsDir = join(geminiRoot, dir, 'brain', conversationId, '.system_generated', 'logs');
    for (const fileName of ['transcript_full.jsonl', 'transcript.jsonl']) {
      const candidate = join(logsDir, fileName);
      try {
        await fsp.access(candidate);
        return candidate;
      } catch {
        // Fallback-Datei prüfen
      }
    }
  }
  return null;
}

async function readAgyHistoryMeta(dataDir: string): Promise<Map<string, AgyHistoryMeta>> {
  const meta = new Map<string, AgyHistoryMeta>();
  let raw = '';
  try {
    raw = await fsp.readFile(join(dataDir, 'history.jsonl'), 'utf8');
  } catch {
    return meta;
  }
  for (const line of raw.split('\n')) {
    const entry = safe(line);
    if (!entry || entry.type === 'slash_command') continue;
    const cid = typeof entry.conversationId === 'string' ? entry.conversationId.trim() : '';
    if (!cid) continue;
    const display = typeof entry.display === 'string' ? extractAgyUserText(entry.display) : '';
    const workspace = typeof entry.workspace === 'string' ? parseAgyWorkspaceUri(entry.workspace) ?? '' : '';
    const ts = typeof entry.timestamp === 'number' && Number.isFinite(entry.timestamp) ? entry.timestamp : 0;
    const prev = meta.get(cid);
    if (!prev) {
      meta.set(cid, { title: display, cwd: workspace, timestamp: ts });
      continue;
    }
    if (!prev.title && display) prev.title = display;
    if (workspace) prev.cwd = workspace;
    if (ts > prev.timestamp) prev.timestamp = ts;
  }
  return meta;
}

async function readAgyFirstUserPrompt(file: string): Promise<string> {
  const headLines = await readHead(file);
  for (const line of headLines) {
    const step = safe(line);
    if (step?.type !== 'USER_INPUT') continue;
    const text = extractAgyUserText(String(step.content ?? ''));
    if (text) return clip(text);
  }
  // Erste Zeile kann bei langen Kontext-Zusammenfassungen > 256 KB sein – dann kurz anstreamen.
  try {
    const stream = createReadStream(file, { encoding: 'utf8' });
    const rl = createInterface({ input: stream, crlfDelay: Infinity });
    let seen = 0;
    try {
      for await (const line of rl) {
        seen += 1;
        const step = safe(line);
        if (step?.type === 'USER_INPUT') {
          const text = extractAgyUserText(String(step.content ?? ''));
          if (text) return clip(text);
        }
        if (seen >= AGY_HEAD_FALLBACK_LINES) break;
      }
    } finally {
      rl.close();
      stream.destroy();
    }
  } catch {
    return '';
  }
  return '';
}

async function readAgyDbSummaries(dbPath: string): Promise<AgySummaryRow[] | null> {
  try {
    await fsp.access(dbPath);
  } catch {
    return null;
  }
  try {
    const { DatabaseSync } = await import('node:sqlite');
    const db = new DatabaseSync(dbPath, { readOnly: true });
    try {
      const colRows = db.prepare('PRAGMA table_info(conversation_summaries)').all() as Array<{ name?: string }>;
      const cols = new Set(colRows.map((c) => String(c.name ?? '')));
      if (!cols.has('conversation_id')) return null;

      const selectCol = (name: string) => (cols.has(name) ? name : `'' AS ${name}`);
      const filters: string[] = [];
      if (cols.has('non_top_level')) filters.push('non_top_level = 0');
      if (cols.has('parent_conversation_id')) {
        filters.push("(parent_conversation_id IS NULL OR parent_conversation_id = '')");
      }
      if (cols.has('spawner_conversation_id')) {
        filters.push("(spawner_conversation_id IS NULL OR spawner_conversation_id = '')");
      }
      if (cols.has('nesting_depth')) filters.push('nesting_depth = 0');
      if (cols.has('step_count')) filters.push('step_count > 0');

      const whereClause = filters.length > 0 ? `WHERE ${filters.join(' AND ')}` : '';
      const orderClause = cols.has('last_modified_time') ? 'ORDER BY last_modified_time DESC' : '';
      const sql = `
        SELECT
          ${selectCol('conversation_id')},
          ${selectCol('title')},
          ${selectCol('preview')},
          ${selectCol('workspace_uris')},
          ${selectCol('last_modified_time')},
          ${selectCol('app_data_dir')}
        FROM conversation_summaries
        ${whereClause}
        ${orderClause}
        LIMIT ?
      `;
      return db.prepare(sql).all(AGY_DB_LIMIT) as AgySummaryRow[];
    } finally {
      db.close();
    }
  } catch {
    return null;
  }
}

export async function listAntigravity(geminiRoot = join(homedir(), '.gemini')): Promise<ImportEntry[]> {
  const byId = new Map<string, ImportEntry>();
  const upsert = (entry: ImportEntry) => {
    const existing = byId.get(entry.sessionId);
    if (!existing || entry.updatedAt > existing.updatedAt) {
      byId.set(entry.sessionId, entry);
    }
  };

  const dirStates: Array<{
    dirName: (typeof AGY_DATA_DIRS)[number];
    dataDir: string;
    historyMeta: Map<string, AgyHistoryMeta>;
    hasDb: boolean;
  }> = [];

  // Alle SQLite-Indizes zuerst auswerten, damit Fallback-Scans keine vollständigen DB-Metadaten überschreiben.
  for (const dirName of AGY_DATA_DIRS) {
    const dataDir = join(geminiRoot, dirName);
    const historyMeta = await readAgyHistoryMeta(dataDir);
    const rows = await readAgyDbSummaries(join(dataDir, 'conversation_summaries.db'));
    dirStates.push({ dirName, dataDir, historyMeta, hasDb: rows !== null });
    if (rows === null) continue;

    for (const row of rows) {
      await tick();
      const conversationId = String(row.conversation_id ?? '').trim();
      if (!conversationId) continue;
      const appDir = String(row.app_data_dir ?? '').trim() || dirName;
      const file = await resolveAgyTranscriptFile(geminiRoot, appDir, conversationId);
      if (!file) continue;
      const hist = historyMeta.get(conversationId);
      const cwd = parseAgyWorkspaceUris(row.workspace_uris) || hist?.cwd || homedir();
      const rawTitle =
        String(row.title ?? '').trim() ||
        extractAgyUserText(String(row.preview ?? '')) ||
        hist?.title ||
        '';
      const title = rawTitle ? clip(rawTitle) : await readAgyFirstUserPrompt(file);
      if (!title || isHubPrompt(title)) continue;
      let updatedAt = parseAgyTimestamp(row.last_modified_time) || hist?.timestamp || 0;
      if (!updatedAt) {
        try {
          updatedAt = (await fsp.stat(file)).mtimeMs;
        } catch {
          updatedAt = Date.now();
        }
      }
      upsert({ provider: 'antigravity', sessionId: conversationId, cwd, title, updatedAt, file });
    }
  }

  for (const { dirName, dataDir, historyMeta, hasDb } of dirStates) {
    // Aktive Sitzungen können bereits in history.jsonl stehen, bevor die SQLite-Summary aktualisiert wurde.
    for (const [conversationId, hist] of historyMeta) {
      if (byId.has(conversationId)) continue;
      await tick();
      const file = await resolveAgyTranscriptFile(geminiRoot, dirName, conversationId);
      if (!file) continue;
      const title = hist.title ? clip(hist.title) : await readAgyFirstUserPrompt(file);
      if (!title || isHubPrompt(title)) continue;
      let updatedAt = hist.timestamp || 0;
      if (!updatedAt) {
        try {
          updatedAt = (await fsp.stat(file)).mtimeMs;
        } catch {
          updatedAt = Date.now();
        }
      }
      upsert({
        provider: 'antigravity',
        sessionId: conversationId,
        cwd: hist.cwd || homedir(),
        title,
        updatedAt,
        file,
      });
    }

    if (hasDb) continue;

    // Fallback ohne SQLite-Index: direkt im brain-Verzeichnis nach fehlenden Transkripten suchen.
    let brainEntries: import('node:fs').Dirent[] = [];
    try {
      brainEntries = await fsp.readdir(join(dataDir, 'brain'), { withFileTypes: true });
    } catch {
      continue;
    }
    for (const dirent of brainEntries) {
      if (!dirent.isDirectory()) continue;
      const conversationId = dirent.name;
      if (byId.has(conversationId)) continue;
      await tick();
      const file = await resolveAgyTranscriptFile(geminiRoot, dirName, conversationId);
      if (!file) continue;
      const hist = historyMeta.get(conversationId);
      const title = hist?.title ? clip(hist.title) : await readAgyFirstUserPrompt(file);
      if (!title || isHubPrompt(title)) continue;
      let updatedAt = hist?.timestamp || 0;
      if (!updatedAt) {
        try {
          updatedAt = (await fsp.stat(file)).mtimeMs;
        } catch {
          updatedAt = Date.now();
        }
      }
      upsert({
        provider: 'antigravity',
        sessionId: conversationId,
        cwd: hist?.cwd || homedir(),
        title,
        updatedAt,
        file,
      });
    }
  }

  return [...byId.values()];
}

export async function loadAntigravity(file: string): Promise<Message[]> {
  const msgs: Message[] = [];
  let cur: Message | null = null;
  const pendingTools: Array<Block & { kind: 'tool' }> = [];
  let activeModel: string | undefined;

  const ensureAssistant = (ts: number): Message => {
    if (!cur) {
      cur = {
        id: randomUUID(),
        role: 'assistant',
        provider: 'antigravity',
        model: activeModel,
        blocks: [],
        createdAt: ts,
      };
      msgs.push(cur);
    }
    if (activeModel) cur.model = activeModel;
    return cur;
  };

  try {
    const stream = createReadStream(file, { encoding: 'utf8' });
    const rl = createInterface({ input: stream, crlfDelay: Infinity });
    let lineCount = 0;
    try {
      for await (const line of rl) {
        if (++lineCount % AGY_YIELD_EVERY_LINES === 0) await tick();
        const step = safe(line);
        if (!step || typeof step.type !== 'string') continue;
        const ts = parseAgyTimestamp(step.created_at) || Date.now();

        if (step.type === 'USER_INPUT') {
          const text = extractAgyUserText(String(step.content ?? ''));
          if (!text) continue;
          cur = null;
          pendingTools.length = 0;
          msgs.push({ id: randomUUID(), role: 'user', blocks: [{ kind: 'text', text }], createdAt: ts });
          continue;
        }

        if (step.type === 'PLANNER_RESPONSE') {
          activeModel = normalizeAgyModel(step.model) ?? activeModel;
          const thinking = typeof step.thinking === 'string' ? step.thinking.trim() : '';
          const content = typeof step.content === 'string' ? step.content : '';
          const toolCalls = Array.isArray(step.tool_calls) ? step.tool_calls : [];
          const inputTokens = typeof step.input_tokens === 'number' ? step.input_tokens : 0;
          const outputTokens = typeof step.output_tokens === 'number' ? step.output_tokens : 0;
          const cachedTokens = typeof step.cache_read_tokens === 'number' ? step.cache_read_tokens : 0;

          if (!thinking && !content.trim() && toolCalls.length === 0) {
            continue;
          }

          const target = ensureAssistant(ts);
          if (thinking) {
            target.blocks.push({ kind: 'thinking', text: thinking });
          }
          for (let idx = 0; idx < toolCalls.length; idx += 1) {
            const call = toolCalls[idx];
            if (!call || typeof call !== 'object') continue;
            const name = String((call as Record<string, unknown>).name ?? 'tool');
            let rawArgs = (call as Record<string, unknown>).args;
            if (typeof rawArgs === 'string' && /^[\[{]/.test(rawArgs.trim())) {
              try {
                rawArgs = JSON.parse(rawArgs);
              } catch {
                // Rohtext beibehalten
              }
            }
            const id = `agy:${step.step_index ?? msgs.length}:${idx}`;
            const block: Block & { kind: 'tool' } = {
              kind: 'tool',
              id,
              name,
              input: sanitizeAgyToolArgs(rawArgs),
              running: false,
            };
            target.blocks.push(block);
            pendingTools.push(block);
          }
          if (content.trim()) {
            target.blocks.push({ kind: 'text', text: content });
          }
          if (inputTokens > 0 || outputTokens > 0 || cachedTokens > 0) {
            const prev = target.usage ?? {};
            target.usage = {
              ...prev,
              inputTokens: (prev.inputTokens ?? 0) + inputTokens,
              outputTokens: (prev.outputTokens ?? 0) + outputTokens,
              cachedTokens: (prev.cachedTokens ?? 0) + cachedTokens,
            };
          }
          continue;
        }

        if (step.type === 'GENERIC') {
          const tool = pendingTools.shift();
          if (!tool) continue;
          tool.running = false;
          tool.isError =
            Boolean(step.error) ||
            (typeof step.exit_code === 'number' && step.exit_code !== 0) ||
            step.status === 'ERROR' ||
            step.status === 'FAILED';
          tool.output = cleanAgyToolOutput(step);
          continue;
        }

        if (step.type === 'ERROR_MESSAGE' && typeof step.error === 'string' && step.error.trim()) {
          const target = cur as Message | null;
          if (target) {
            const errText = step.error.trim();
            target.error = target.error ? `${target.error}\n${errText}` : errText;
          }
        }
      }
    } finally {
      rl.close();
      stream.destroy();
    }
  } catch {
    return [];
  }

  return msgs.filter((m) => m.blocks.length > 0);
}

// ---- API -----------------------------------------------------------------------------------------

export async function listImportable(): Promise<ImportEntry[]> {
  let all: ImportEntry[] = [];
  try { all = all.concat(await listClaude()); } catch { /* ignorieren */ }
  try { all = all.concat(await listCodex()); } catch { /* ignorieren */ }
  try { all = all.concat(await listAntigravity()); } catch { /* ignorieren */ }
  try { all = all.concat(await listKimi()); } catch { /* ignorieren */ }
  return all.sort((a, b) => b.updatedAt - a.updatedAt).slice(0, IMPORT_LIST_LIMIT);
}

export async function loadImportable(entries: ImportEntry[]): Promise<ImportedSession[]> {
  const out: ImportedSession[] = [];
  for (const e of entries) {
    await tick();
    try {
      const provider = e.provider as ProviderId;
      const messages = provider === 'claude'
        ? await loadClaude(e.file)
        : provider === 'kimi'
          ? await loadKimi(e.file)
          : provider === 'antigravity'
            ? await loadAntigravity(e.file)
            : await loadCodex(e.file);
      if (messages.length) out.push({ entry: e, messages });
    } catch { /* defekte Datei überspringen */ }
  }
  return out;
}
