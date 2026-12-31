import { chatMode, textOptions } from '../../shared/chat-modes.ts';
import {
  resolveEffectiveExecutionPolicy,
  securityPolicyPrompt,
  type EffectiveExecutionPolicy,
} from '../../shared/agent-security.ts';
import { isSandboxProvider } from '../../shared/sandbox.ts';
import { cancelAllApi, cancelApi, runApi } from './api.ts';
import { cancelAcp, cancelAllAcp, runAcp } from './acp.ts';
import { spawn, type ChildProcess } from 'node:child_process';
import { promises as fsp, realpathSync } from 'node:fs';
import { homedir, tmpdir } from 'node:os';
import { isAbsolute, join, relative, resolve } from 'node:path';
import type { Attachment, HubEvent, ProviderId, RunRequest, Settings } from '../../shared/types';
import { buildClaude, ClaudeParser } from './claude.ts';
import { buildCodex, CodexParser } from './codex.ts';
import { buildAntigravity, AntigravityParser } from './antigravity.ts';
import { cancelAllCodeArt, cancelCodeArt, runCodeArt } from './codeart.ts';
import { dockerAuthFailureHint, dockerProviderBin, stopDockerContainer, syncAntigravityDockerToken } from './docker.ts';
import { buildKimi, KimiParser, kimiShouldUseAcp } from './kimi.ts';
import { cancelAllKimi, cancelKimi, runKimiAcp } from './kimi-acp.ts';
import { resolveAntigravityOptions, resolveBinary } from './detect.ts';
import { sandboxLaunch, type LaunchOptions } from './sandbox.ts';
import { cancelAllOllama, cancelOllama, runOllama, runOllamaImage } from './ollama.ts';
import { buildOpenCode, OpenCodeParser } from './opencode.ts';
import { IMAGE_ENGINES } from '../../shared/catalog.ts';
import { ImageCollector, collectsImages, imagePrompt } from '../images.ts';
import { cancelLocalChat, runLocalChat } from '../models/chat.ts';

export interface RunSecurityContext {
  settings?: Pick<Settings, 'agentSecurity' | 'experimental'>;
  dataRoot?: string;
}

export interface LineParser {
  push(line: string): HubEvent[];
  end(): HubEvent[];
  /** Anzahl abgeschlossener Turns (nur Claude im Live-Modus). */
  results?: number;
}

export interface Built {
  args: string[];
  env?: Record<string, string>;
  stdin?: string;
  parser: LineParser;
  /** stdin bleibt offen, damit weitere Nachrichten zugestellt werden können. */
  live?: boolean;
}

/** Laufende Live-Prozesse: erlauben das Zustellen weiterer Nachrichten mitten im Lauf. */
const lives = new Map<string, ChildProcess>();

/** Stellt eine weitere Nachricht in einen laufenden Live-Lauf zu (Claude). false = nicht möglich. */
export function injectMessage(runId: string, text: string, attachments: Attachment[] = []): boolean {
  const c = lives.get(runId);
  if (!c || !c.stdin || c.stdin.destroyed || !c.stdin.writable) return false;
  const content = attachments.length
    ? [...attachments.map((a) => ({ type: 'image', source: { type: 'base64', media_type: a.mime, data: a.data } })), { type: 'text', text }]
    : text;
  c.stdin.write(JSON.stringify({ type: 'user', message: { role: 'user', content } }) + '\n');
  return true;
}

function build(req: RunRequest): Built {
  switch (req.provider) {
    case 'api':
    case 'acp':
    case 'ollama': throw new Error(`${req.provider} läuft ohne CLI`);
    case 'local': throw new Error('Lokale Modelle laufen ohne CLI');
    case 'opencode': return { ...buildOpenCode(req), parser: new OpenCodeParser() };
    case 'claude': return { ...buildClaude(req), parser: new ClaudeParser() };
    case 'codex': return { ...buildCodex(req), parser: new CodexParser() };
    case 'antigravity': return { ...buildAntigravity(req), parser: new AntigravityParser() };
    case 'kimi': return { ...buildKimi(req), parser: new KimiParser() };
  }
}

const procs = new Map<string, ChildProcess>();
const dockerRuns = new Map<string, string>();

function isInsideHome(filePath: string): boolean {
  const home = homedir();
  const relRaw = relative(resolve(home), resolve(filePath));
  if (!relRaw.startsWith('..') && !isAbsolute(relRaw)) {
    return true;
  }
  try {
    const relReal = relative(realpathSync(home), realpathSync(filePath));
    return !relReal.startsWith('..') && !isAbsolute(relReal);
  } catch {
    return false;
  }
}

function launchSecurityFromPolicy(
  policy: EffectiveExecutionPolicy,
  req: RunRequest,
  dataRoot?: string,
  cleanupCallbacks?: (() => void)[],
): Pick<LaunchOptions, 'accessMode' | 'dockerized' | 'dockerSettings' | 'dataDir' | 'provider' | 'runId' | 'cleanupCallbacks'> {
  return {
    accessMode: policy.accessMode,
    dockerized: policy.dockerized,
    dockerSettings: {
      enabled: policy.dockerized,
      image: policy.dockerImage,
      memoryLimit: policy.dockerMemoryLimit,
      cpuLimit: policy.dockerCpuLimit,
      pidsLimit: policy.dockerPidsLimit,
      network: policy.dockerNetwork,
    },
    dataDir: dataRoot,
    provider: req.provider,
    runId: req.runId,
    cleanupCallbacks,
  };
}

function withSecuritySystemPrompt(req: RunRequest, policy: EffectiveExecutionPolicy): RunRequest {
  const note = securityPolicyPrompt(policy.accessMode, policy.dockerized);
  const existing = req.options.systemPrompt?.trim() ?? '';
  if (existing.includes('[Quorum Security Policy:')) {
    return req;
  }
  return {
    ...req,
    options: {
      ...req.options,
      systemPrompt: existing ? `${existing}\n\n${note}` : note,
    },
  };
}

/** Startet eine CLI und streamt normalisierte Events. Resolved, wenn der Prozess endet. */
export async function runCli(
  req: RunRequest,
  emit: (e: HubEvent) => void,
  binaries: Partial<Record<ProviderId, string>>,
  security?: RunSecurityContext,
): Promise<{ ok: boolean; sessionId?: string; text: string }> {
  const policy = resolveEffectiveExecutionPolicy(req.provider, security?.settings, req.options);

  // Experimental CodeArt: ersetzt feste Tools/MCP durch selbst-gecodete Tools der KI (funktioniert mit ALLEN Anbietern).
  if (policy.codeArt && !req.imageGen && chatMode(req.options) !== 'text') {
    const modelTurnRunner = async (turnReq: RunRequest, turnEmit: (ev: HubEvent) => void) => {
      let lastError: string | undefined;
      const wrappedTurnEmit = (ev: HubEvent) => {
        if (ev.type === 'done' && !ev.ok && ev.error) {
          lastError = ev.error;
        }
        turnEmit(ev);
      };
      const res = await runCli(
        { ...turnReq, options: { ...turnReq.options, codeArt: false, chatMode: 'text' } },
        wrappedTurnEmit,
        binaries,
        { ...security, settings: { ...security?.settings, experimental: { ...security?.settings?.experimental, codeArt: false } } },
      );
      return { ...res, error: lastError };
    };
    return runCodeArt(req, emit, policy, modelTurnRunner, {
      dataDir: security?.dataRoot,
      cancelUnderlying: cancelRun,
    });
  }

  const isTextOnly = chatMode(req.options) === 'text';
  if (isTextOnly) req = { ...req, options: textOptions(req.provider, req.options), review: undefined };
  if (req.imageGen) return runImage(req, emit, binaries, security);
  if (req.provider === 'api') return runApi(req, emit);
  if (req.provider === 'acp') {
    const acpSecurity = security ? launchSecurityFromPolicy(policy, req, security.dataRoot) : undefined;
    return runAcp(isTextOnly ? req : withSecuritySystemPrompt(req, policy), emit, acpSecurity);
  }
  if (req.provider === 'ollama') return runOllama(req, emit);
  if (req.provider === 'local') return runLocalText(req, emit);
  if (req.provider === 'antigravity' && req.options.model) {
    req = { ...req, options: resolveAntigravityOptions(req.options) };
  }
  const hasExplicitSecurity =
    Boolean(security?.settings?.agentSecurity) ||
    typeof req.options.accessMode === 'string' ||
    typeof req.options.dockerized === 'boolean';
  if (!isTextOnly && hasExplicitSecurity) {
    req = withSecuritySystemPrompt(req, policy);
  }
  const dockerBin =
    policy.dockerized && security?.dataRoot && isSandboxProvider(req.provider)
      ? dockerProviderBin(security.dataRoot, req.provider)
      : undefined;
  const hostBin = resolveBinary(req.provider, binaries);
  const strictDocker = policy.accessMode === 'container-only' || policy.accessMode === 'container-host-info';
  const bin = strictDocker
    ? (dockerBin ?? hostBin ?? req.provider)
    : policy.dockerized
      ? (hostBin && isInsideHome(hostBin) ? hostBin : (dockerBin ?? hostBin ?? req.provider))
      : hostBin;
  if (!bin) {
    emit({ type: 'done', ok: false, error: `CLI für ${req.provider} nicht gefunden.` });
    return { ok: false, text: '' };
  }
  if (req.provider === 'kimi' && kimiShouldUseAcp(req.options)) {
    const kimiSecurity = hasExplicitSecurity ? launchSecurityFromPolicy(policy, req, security?.dataRoot) : undefined;
    const acpResult = await runKimiAcp(req, emit, bin, kimiSecurity);
    if (!acpResult.unsupported) {
      return { ok: acpResult.ok, sessionId: acpResult.sessionId, text: acpResult.text };
    }
  }
  // Anhänge aus dem Speicher: Claude (Live-Modus) bekommt Bilder direkt als Base64 im Nachrichtenstrom – ohne Datei.
  // Alle anderen CLIs können nur Dateien lesen: dafür kurzlebige Temp-Dateien, die nach dem Lauf sofort wieder gelöscht werden.
  let tmpDir: string | undefined;
  const securityCleanups: (() => void)[] = [];
  if (policy.dockerized && req.provider === 'antigravity' && security?.dataRoot) {
    const dataRoot = security.dataRoot;
    syncAntigravityDockerToken(policy.accessMode, dataRoot, 'before');
    securityCleanups.push(() => {
      syncAntigravityDockerToken(policy.accessMode, dataRoot, 'after');
    });
  }
  const cleanup = () => {
    if (tmpDir) { void fsp.rm(tmpDir, { recursive: true, force: true }).catch(() => {}); tmpDir = undefined; }
    for (const fn of securityCleanups.splice(0)) {
      try { fn(); } catch { /* ignore */ }
    }
  };
  const atts = req.attachments ?? [];
  const inline = req.provider === 'claude' && !!req.live && req.options.liveInput !== false;
  if (atts.length && !inline) {
    try {
      tmpDir = await fsp.mkdtemp(join(tmpdir(), 'quorum-att-'));
      const paths: string[] = [];
      for (let i = 0; i < atts.length; i++) {
        const a = atts[i];
        const p = join(tmpDir, `${i + 1}-${a.name.replace(/[^\w.\- ]/g, '_')}`);
        await fsp.writeFile(p, Buffer.from(a.data, 'base64'));
        paths.push(p);
      }
      req = { ...req, images: [...(req.images ?? []), ...paths] };
    } catch (e) {
      cleanup();
      emit({ type: 'done', ok: false, error: (e as Error).message });
      return { ok: false, text: '' };
    }
  }
  return new Promise((resolve) => {
    let built: ReturnType<typeof build>;
    try { built = build(req); } catch (e) {
      cleanup();
      emit({ type: 'done', ok: false, error: (e as Error).message });
      resolve({ ok: false, text: '' });
      return;
    }
    let sessionId: string | undefined;
    let text = '';
    let finished = false;
    let lastNoticeError = '';
    // Codex/Antigravity: erzeugte Bilder aus ihren Ordnern einsammeln (auch in normalen Chats).
    const images = collectsImages(req.provider) ? new ImageCollector(req.provider, emit) : null;
    const finishRun = (
      doneEvent: Extract<HubEvent, { type: 'done' }>,
      result: { ok: boolean; sessionId?: string; text: string },
    ) => {
      if (finished) return;
      finished = true;
      cleanup();
      if (images) {
        // Erst die letzten Bilder melden, dann „fertig“ und erst danach das Promise auflösen (wichtig für CodeArt-Fehlerweitergabe).
        void images
          .finish()
          .catch(() => {})
          .finally(() => {
            emit(doneEvent);
            resolve(result);
          });
        return;
      }
      emit(doneEvent);
      resolve(result);
    };
    const wrapped = (e: HubEvent) => {
      if (e.type === 'session') { sessionId = e.sessionId; images?.setSession(e.sessionId); }
      if (e.type === 'text') text += e.delta;
      if (e.type === 'text_full') text = e.text;
      if (e.type === 'notice' && e.level === 'error') {
        lastNoticeError = lastNoticeError ? `${lastNoticeError}\n${e.text}` : e.text;
      }
      if (e.type === 'done') {
        finishRun(e, { ok: e.ok, sessionId, text });
        return;
      }
      emit(e);
    };

    let child: import('node:child_process').ChildProcessWithoutNullStreams;
    try {
      const securityOpts = hasExplicitSecurity
        ? launchSecurityFromPolicy(policy, req, security?.dataRoot, securityCleanups)
        : {};
      const launch = sandboxLaunch(bin, built.args, {
        cwd: req.cwd,
        env: { ...process.env, FORCE_COLOR: '0', NO_COLOR: '1', TERM: 'dumb', ...(built.env ?? {}) },
        share: req.options.addDirs,
        expose: [...(req.images ?? []), ...(req.options.mcpConfig ? [req.options.mcpConfig] : [])],
        ...securityOpts,
      });
      if (launch.containerName) {
        dockerRuns.set(req.runId, launch.containerName);
      }
      child = spawn(launch.cmd, launch.args, {
        cwd: launch.cwd,
        env: launch.env,
        windowsHide: true,
        windowsVerbatimArguments: launch.verbatim,
        stdio: ['pipe', 'pipe', 'pipe'],
        detached: process.platform !== 'win32' && process.env.QUORUM_CHAT_WORKER !== '1',
      });
    } catch (e) {
      // Synchroner Spawn-Fehler (z. B. E2BIG): trotzdem „done“ melden, damit der Chat nicht hängt.
      dockerRuns.delete(req.runId);
      finishRun({ type: 'done', ok: false, error: (e as Error).message }, { ok: false, text: '' });
      return;
    }
    // EPIPE, wenn die CLI endet/abgebrochen wird, bevor sie stdin gelesen hat; „close“ meldet das Ende.
    child.stdin.on('error', () => {});
    procs.set(req.runId, child);
    if (built.live) lives.set(req.runId, child);

    let buf = '';
    let stderr = '';
    let lastEventAt = 0;
    let seenResults = 0;
    child.stdout.setEncoding('utf8');
    child.stderr.setEncoding('utf8');
    child.stdout.on('data', (chunk: string) => {
      buf += chunk;
      let i: number;
      while ((i = buf.indexOf('\n')) >= 0) {
        const line = buf.slice(0, i).trim();
        buf = buf.slice(i + 1);
        if (line) { lastEventAt = Date.now(); try { for (const e of built.parser.push(line)) wrapped(e); } catch { /* defekte Zeile überspringen */ } }
      }
      // Live-Modus: Nach einem abgeschlossenen Turn kurz warten; kommt nichts Neues (z. B. eine zugestellte Nachricht), stdin schließen -> Prozess endet.
      if (built.live && (built.parser.results ?? 0) > seenResults) {
        seenResults = built.parser.results ?? 0;
        const at = Date.now();
        setTimeout(() => { if (lastEventAt <= at && child.stdin && !child.stdin.destroyed) { lives.delete(req.runId); child.stdin.end(); } }, 2500);
      }
    });
    child.stderr.on('data', (c: string) => { stderr += c; if (stderr.length > 20000) stderr = stderr.slice(-20000); });
    child.on('error', (err) => {
      procs.delete(req.runId);
      dockerRuns.delete(req.runId);
      finishRun({ type: 'done', ok: false, error: err.message }, { ok: false, sessionId, text });
    });
    child.on('close', (code, signal) => {
      procs.delete(req.runId);
      lives.delete(req.runId);
      dockerRuns.delete(req.runId);
      try { if (buf.trim()) for (const e of built.parser.push(buf.trim())) wrapped(e); } catch { /* ignorieren */ }
      try { for (const e of built.parser.end()) wrapped(e); } catch { /* ignorieren */ }
      const ok = code === 0;
      if (!ok && stderr.trim() && !signal) wrapped({ type: 'notice', level: 'error', text: tail(stderr) });
      const authHint =
        !ok && !signal && policy.dockerized
          ? dockerAuthFailureHint(req.provider, policy.accessMode, `${stderr}\n${lastNoticeError}`)
          : undefined;
      if (authHint) {
        wrapped({ type: 'notice', level: 'error', text: authHint });
      }
      const errorMessage = ok
        ? undefined
        : signal
          ? `Abgebrochen (${signal})`
          : (authHint ?? `Beendet mit Code ${code}`);
      finishRun({ type: 'done', ok, code, error: errorMessage }, { ok, sessionId, text });
    });

    try {
      if (built.stdin !== undefined) child.stdin.write(built.live ? built.stdin + '\n' : built.stdin);
      if (!built.live) child.stdin.end();
    } catch { /* close-Handler meldet das Ergebnis */ }
  });
}

/** Bildmodus: Anfrage an die gewählte Bild-Engine – unabhängig vom Anbieter des Chats. */
async function runImage(
  req: RunRequest,
  emit: (e: HubEvent) => void,
  binaries: Partial<Record<ProviderId, string>>,
  security?: RunSecurityContext,
): Promise<{ ok: boolean; sessionId?: string; text: string }> {
  const engine = req.imageGen!;
  if (engine.startsWith('ollama:')) return runOllamaImage({ ...req, options: { ...req.options, model: engine.slice('ollama:'.length) } }, emit);
  const eng = IMAGE_ENGINES.find((x) => x.id === engine);
  if (!eng) { emit({ type: 'done', ok: false, error: `Unbekannte Bild-Engine: ${engine}` }); return { ok: false, text: '' }; }
  // Eigener leerer Arbeitsordner: die Engine soll nur ein Bild erzeugen und keine Projektdateien anfassen.
  const cwd = await fsp.mkdtemp(join(tmpdir(), 'quorum-img-'));
  const refs = (req.images ?? []).length + (req.attachments ?? []).length;
  // Die Session der Engine gehört nicht zum Chat (sonst würde z. B. ein Claude-Chat mit einer Codex-ID fortgesetzt).
  const filtered = (e: HubEvent) => { if (e.type !== 'session') emit(e.type === 'image' ? { ...e, engine } : e); };
  try {
    return await runCli({
      runId: req.runId, provider: eng.provider, cwd, prompt: imagePrompt(engine, req.prompt, refs),
      options: eng.provider === 'codex' ? { ephemeral: true, sandbox: 'read-only' } : {},
      images: req.images, attachments: req.attachments,
    }, filtered, binaries, security);
  } finally {
    try { await fsp.rm(cwd, { recursive: true, force: true }); } catch { /* egal */ }
  }
}

function tail(s: string): string {
  const t = s.trim();
  return t.length > 2000 ? '…' + t.slice(-2000) : t;
}

export function cancelRun(runId: string): void {
  if (cancelCodeArt(runId) || cancelApi(runId) || cancelAcp(runId) || cancelKimi(runId) || cancelOllama(runId) || cancelLocalChat(runId)) return;
  if (dockerRuns.delete(runId)) {
    stopDockerContainer(runId);
  }
  const p = procs.get(runId);
  if (!p || p.pid === undefined) return;
  try {
    // Windows kennt keine Prozessgruppen: taskkill beendet die CLI samt aller Kindprozesse.
    if (process.platform === 'win32') spawn('taskkill', ['/pid', String(p.pid), '/T', '/F'], { stdio: 'ignore', windowsHide: true }).on('error', () => p.kill());
    else process.kill(-p.pid, 'SIGTERM');
  } catch { p.kill('SIGTERM'); }
  const pid = p.pid;
  const timer = setTimeout(() => {
    try {
      if (process.platform === 'win32') { if (p.exitCode === null && p.signalCode === null) p.kill('SIGKILL'); }
      else process.kill(-pid, 'SIGKILL');
    } catch {
      if (p.exitCode === null && p.signalCode === null) { try { p.kill('SIGKILL'); } catch { /* already exited */ } }
    }
  }, 4000);
  timer.unref();
}

export function cancelAll(): void {
  cancelAllCodeArt();
  cancelAllApi();
  cancelAllAcp();
  cancelAllKimi();
  cancelAllOllama();
  for (const id of [...dockerRuns.keys()]) {
    dockerRuns.delete(id);
    stopDockerContainer(id);
  }
  for (const id of [...procs.keys()]) cancelRun(id);
}

/** Chat mit einem lokalen Modell aus der Registry: nur Text, Verlauf kommt aus dem Hub. */
async function runLocalText(req: RunRequest, emit: (e: HubEvent) => void): Promise<{ ok: boolean; text: string }> {
  const modelId = req.options.model;
  if (!modelId) {
    emit({ type: 'done', ok: false, error: 'Kein lokales Modell gewählt' });
    return { ok: false, text: '' };
  }
  const messages: { role: 'system' | 'user' | 'assistant'; content: string }[] = [];
  if (req.options.systemPrompt) messages.push({ role: 'system', content: req.options.systemPrompt });
  for (const m of req.history ?? []) messages.push(m);
  messages.push({ role: 'user', content: req.prompt });
  const r = await runLocalChat({ runId: req.runId, modelId, messages, priority: 1, onDelta: (delta) => emit({ type: 'text', delta }) });
  if (!r.ok) {
    emit({ type: 'done', ok: false, error: r.error });
    return { ok: false, text: r.text };
  }
  emit({ type: 'done', ok: true, code: 0 });
  return { ok: true, text: r.text };
}
