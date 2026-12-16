import { randomUUID } from 'node:crypto';
import { promises as fsp } from 'node:fs';
import { homedir } from 'node:os';
import { join } from 'node:path';
import type { Block, ImportEntry, ImportedSession, Message, ProviderId } from '../shared/types';

const HEAD_BYTES = 256 * 1024;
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
/** Prompts, die der Multi-Agent-Orchestrator selbst an die CLIs schickt – keine echten Chats. */
const isHubPrompt = (t: string) => /^(Frage\/Aufgabe:|Du bist Schiedsrichter|Gesamtziel:|Ziel:\s|Aufgabe:\s|Frage:\s|Du arbeitest als)/.test(t.trim());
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

// ---- API -----------------------------------------------------------------------------------------

export async function listImportable(): Promise<ImportEntry[]> {
  let all: ImportEntry[] = [];
  try { all = all.concat(await listClaude()); } catch { /* ignorieren */ }
  try { all = all.concat(await listCodex()); } catch { /* ignorieren */ }
  try { all = all.concat(await listKimi()); } catch { /* ignorieren */ }
  return all.sort((a, b) => b.updatedAt - a.updatedAt).slice(0, 600);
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
          : await loadCodex(e.file);
      if (messages.length) out.push({ entry: e, messages });
    } catch { /* defekte Datei überspringen */ }
  }
  return out;
}
