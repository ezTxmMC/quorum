import { spawn, type ChildProcess } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { chmodSync, existsSync, lstatSync, mkdirSync, readdirSync, realpathSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, extname, join, resolve } from 'node:path';
import {
  accessModeMeta,
  isInfiniteCodeArtMaxSteps,
  securityPolicyPrompt,
  validateCommandOrCode,
  type CodeArtRuntime,
  type CodeArtToolRecord,
  type EffectiveExecutionPolicy,
} from '../../shared/agent-security.ts';
import type { HubEvent, RunRequest } from '../../shared/types';
import { stopDockerContainer } from './docker.ts';
import { sandboxLaunch } from './sandbox.ts';

export type CodeArtLanguage = 'node' | 'ts' | 'python' | 'sh';

export interface CodeArtBlock {
  index: number;
  language: CodeArtLanguage;
  rawLanguage: string;
  name: string;
  save: boolean;
  timeoutMs?: number;
  code: string;
}

export interface CodeArtExecResult {
  ok: boolean;
  exitCode: number | null;
  stdout: string;
  stderr: string;
  durationMs: number;
  savedPath?: string;
  blockedByPolicy?: boolean;
}

export type CodeArtTurnRunner = (
  turnReq: RunRequest,
  emit: (event: HubEvent) => void,
) => Promise<{ ok: boolean; sessionId?: string; text: string; error?: string }>;

const CODEART_DIR_REL = join('.quorum', 'codeart-tools');
const MAX_OUTPUT_BYTES = 32_000;
const MAX_STDERR_BYTES = 16_000;

const LANG_MAP: Record<string, CodeArtLanguage> = {
  node: 'node',
  js: 'node',
  javascript: 'node',
  mjs: 'node',
  ts: 'ts',
  typescript: 'ts',
  python: 'python',
  py: 'python',
  python3: 'python',
  sh: 'sh',
  bash: 'sh',
  shell: 'sh',
};

const EXT_MAP: Record<CodeArtLanguage, string> = {
  node: '.mjs',
  ts: '.ts',
  python: '.py',
  sh: '.sh',
};

const EXT_TO_LANG: Record<string, CodeArtLanguage> = {
  '.mjs': 'node',
  '.js': 'node',
  '.ts': 'ts',
  '.py': 'python',
  '.sh': 'sh',
};

interface ActiveCodeArtRun {
  cancelled: boolean;
  cancelTurn?: () => void;
  activeChild?: ChildProcess;
  activeContainerRunId?: string;
}

const activeRuns = new Map<string, ActiveCodeArtRun>();

export function cancelCodeArt(runId: string): boolean {
  const state = activeRuns.get(runId);
  if (!state) return false;
  state.cancelled = true;
  state.cancelTurn?.();
  if (state.activeChild) {
    try {
      if (process.platform !== 'win32' && state.activeChild.pid) {
        process.kill(-state.activeChild.pid, 'SIGTERM');
      } else {
        state.activeChild.kill('SIGTERM');
      }
    } catch {
      try {
        state.activeChild.kill('SIGKILL');
      } catch {
        /* already exited */
      }
    }
  }
  if (state.activeContainerRunId) {
    stopDockerContainer(state.activeContainerRunId);
  }
  return true;
}

export function cancelAllCodeArt(): void {
  for (const id of [...activeRuns.keys()]) {
    cancelCodeArt(id);
  }
}

export function sanitizeToolName(raw: string | undefined, fallbackIndex: number): string {
  const cleaned = (raw ?? '')
    .trim()
    .replace(/[^a-zA-Z0-9_-]+/g, '_')
    .replace(/^_+|_+$/g, '')
    .slice(0, 48);
  return cleaned || `tool_${fallbackIndex + 1}`;
}

function realCwd(cwd: string): string {
  if (!cwd) {
    return cwd;
  }
  try {
    return realpathSync(cwd);
  } catch {
    return resolve(cwd);
  }
}

export function codeArtToolsDir(cwd: string): string {
  return join(realCwd(cwd), CODEART_DIR_REL);
}

/** Listet alle von der KI selbst programmierten und gespeicherten CodeArt-Tools im Workspace auf. */
export function listCodeArtTools(cwd: string): CodeArtToolRecord[] {
  if (!cwd || !existsSync(cwd)) return [];
  const dir = codeArtToolsDir(cwd);
  if (!existsSync(dir)) return [];
  try {
    return readdirSync(dir)
      .filter((name) => !name.startsWith('.'))
      .map((file): CodeArtToolRecord | null => {
        const full = join(dir, file);
        const st = statSync(full);
        if (!st.isFile()) return null;
        const ext = extname(file).toLowerCase();
        return {
          name: basename(file, ext),
          language: EXT_TO_LANG[ext] ?? 'node',
          file,
          path: full,
          size: st.size,
          updatedAt: Math.floor(st.mtimeMs),
        };
      })
      .filter((item): item is CodeArtToolRecord => item !== null)
      .sort((a, b) => b.updatedAt - a.updatedAt);
  } catch {
    return [];
  }
}

/** Löscht ein gespeichertes CodeArt-Tool sicher innerhalb von `<cwd>/.quorum/codeart-tools/`. */
export function deleteCodeArtTool(cwd: string, name: string): boolean {
  if (!cwd || !name) return false;
  const dir = codeArtToolsDir(cwd);
  if (!existsSync(dir)) return false;
  const safeName = sanitizeToolName(name, 0);
  let removed = false;
  for (const ext of Object.values(EXT_MAP)) {
    const candidate = join(dir, `${safeName}${ext}`);
    if (existsSync(candidate) && !lstatSync(candidate).isSymbolicLink()) {
      rmSync(candidate, { force: true });
      removed = true;
    }
  }
  return removed;
}

/** Extrahiert alle ```codeart:<lang> [name=...] [save=true] Blöcke aus einer Modellantwort. */
export function parseCodeArtBlocks(text: string): CodeArtBlock[] {
  const blocks: CodeArtBlock[] = [];
  const fencePattern = /^```codeart:([a-zA-Z0-9_-]+)([^\n]*)\r?\n([\s\S]*?)^```[ \t]*$/gm;
  let match: RegExpExecArray | null;
  let index = 0;

  while ((match = fencePattern.exec(text)) !== null) {
    const rawLang = match[1].toLowerCase();
    const language = LANG_MAP[rawLang];
    if (!language) continue;
    const header = match[2] ?? '';
    const code = match[3].replace(/\s+$/, '');
    if (!code.trim()) continue;

    const nameMatch = /\bname=([a-zA-Z0-9_.-]+)/i.exec(header);
    const saveMatch = /\bsave=(true|1|yes)/i.exec(header);
    const timeoutMatch = /\btimeout=(\d+)/i.exec(header);

    blocks.push({
      index,
      language,
      rawLanguage: rawLang,
      name: sanitizeToolName(nameMatch?.[1], index),
      save: Boolean(saveMatch),
      timeoutMs: timeoutMatch ? Math.max(2_000, Math.min(300_000, Number(timeoutMatch[1]))) : undefined,
      code,
    });
    index += 1;
  }

  return blocks;
}

function runtimeHint(runtime: CodeArtRuntime): string {
  switch (runtime) {
    case 'node':
      return 'Prefer `codeart:node` (or `codeart:ts`) for your self-coded tools.';
    case 'python':
      return 'Prefer `codeart:python` for your self-coded tools.';
    case 'sh':
      return 'Prefer `codeart:sh` for your self-coded tools.';
    default:
      return 'Choose the best language for each self-coded tool: `codeart:node`, `codeart:ts`, `codeart:python`, or `codeart:sh`.';
  }
}

export function buildCodeArtSystemPrompt(
  cwd: string,
  policy: EffectiveExecutionPolicy,
  existingTools: CodeArtToolRecord[],
): string {
  const modeMeta = accessModeMeta(policy.accessMode);
  const toolsSummary =
    existingTools.length > 0
      ? `Previously coded reusable tools in \`.quorum/codeart-tools/\`:\n${existingTools
          .slice(0, 20)
          .map((t) => `- ${t.name} (${t.language}): .quorum/codeart-tools/${t.file}`)
          .join('\n')}`
      : 'No saved CodeArt tools exist yet in `.quorum/codeart-tools/`.';

  const maxRoundsRule = isInfiniteCodeArtMaxSteps(policy.codeArtMaxSteps)
    ? '4. Maximum automatic CodeArt rounds per request: unlimited (until you reply without any `codeart:*` block or the user cancels).'
    : `4. Maximum automatic CodeArt rounds per request: ${policy.codeArtMaxSteps}.`;

  return [
    '[EXPERIMENTAL MODE: Quorum CodeArt — Self-Coded Tools]',
    'Built-in static tools and MCP servers are DISABLED in this session.',
    'Instead of calling predefined tools or MCP servers, you code and execute your own tools dynamically using fenced CodeArt blocks:',
    '',
    '```codeart:node name=inspect_repo save=true',
    '// Write self-contained code that prints concise results (text or JSON) to stdout.',
    '```',
    '',
    `Supported block tags: \`codeart:node\`, \`codeart:ts\`, \`codeart:python\`, \`codeart:sh\`.`,
    runtimeHint(policy.codeArtRuntime),
    policy.codeArtPersistTools
      ? 'Add `save=true` with a clear `name=<tool_name>` when a tool is reusable so Quorum stores it in `.quorum/codeart-tools/` for later turns.'
      : 'CodeArt tools run ephemerally for this turn.',
    `Workspace directory: ${cwd}`,
    toolsSummary,
    '',
    'Execution loop rules:',
    '1. Whenever you emit one or more `codeart:*` blocks, Quorum executes them automatically in order and feeds their stdout, stderr, and exit code back to you in the next turn.',
    '2. Do NOT use external MCP tools or claim you cannot access files—code a small tool instead.',
    '3. When the task is complete and no more tool runs are needed, reply directly to the user WITHOUT any `codeart:*` fenced block.',
    maxRoundsRule,
    `5. Active security mode: ${modeMeta.label} (${policy.accessMode}, ${policy.dockerized ? 'Dockerized' : 'Host'}).`,
    securityPolicyPrompt(policy.accessMode, policy.dockerized),
  ].join('\n');
}

function interpreterFor(language: CodeArtLanguage, filePath: string): { bin: string; args: string[] } {
  switch (language) {
    case 'node':
      return { bin: process.execPath || 'node', args: [filePath] };
    case 'ts':
      return { bin: process.execPath || 'node', args: ['--experimental-strip-types', filePath] };
    case 'python':
      return { bin: 'python3', args: [filePath] };
    case 'sh':
      return { bin: 'bash', args: [filePath] };
  }
}

function truncateTail(value: string, limit: number): string {
  if (value.length <= limit) return value;
  return `${value.slice(0, limit)}\n… [Ausgabe auf ${limit} Zeichen gekürzt]`;
}

/** Führt einen einzelnen CodeArt-Block innerhalb des aktiven Docker-/Zugriffsmodus aus. */
export async function executeCodeArtBlock(
  block: CodeArtBlock,
  options: {
    cwd: string;
    policy: EffectiveExecutionPolicy;
    dataDir?: string;
    expose?: string[];
    runId: string;
    step: number;
    state?: ActiveCodeArtRun;
  },
): Promise<CodeArtExecResult> {
  const startedAt = Date.now();
  const validation = validateCommandOrCode(block.code, options.policy.accessMode);
  if (!validation.allowed) {
    return {
      ok: false,
      exitCode: 126,
      stdout: '',
      stderr: `BLOCKIERT durch Quorum Zugriffsmodus „${options.policy.accessMode}“:\n${validation.violations.join('\n')}`,
      durationMs: Date.now() - startedAt,
      blockedByPolicy: true,
    };
  }

  let scriptPath: string;
  let savedPath: string | undefined;
  let ephemeralDir: string | undefined;
  const cleanupCallbacks: (() => void)[] = [];

  const ext = EXT_MAP[block.language];
  const resolvedCwd = options.cwd && existsSync(options.cwd) ? realCwd(options.cwd) : '';
  const shouldSave = block.save && options.policy.codeArtPersistTools && Boolean(resolvedCwd);

  if (shouldSave) {
    const toolsDir = codeArtToolsDir(resolvedCwd);
    mkdirSync(toolsDir, { recursive: true });
    scriptPath = join(toolsDir, `${block.name}${ext}`);
    writeFileSync(scriptPath, `${block.code}\n`, 'utf8');
    if (block.language === 'sh') {
      chmodSync(scriptPath, 0o700);
    }
    savedPath = scriptPath;
  } else {
    const baseTmp = resolvedCwd ? join(resolvedCwd, '.quorum', '.tmp-codeart') : tmpdir();
    mkdirSync(baseTmp, { recursive: true });
    ephemeralDir = join(baseTmp, `run-${randomUUID()}`);
    mkdirSync(ephemeralDir, { recursive: true });
    scriptPath = join(ephemeralDir, `${block.name}${ext}`);
    writeFileSync(scriptPath, `${block.code}\n`, 'utf8');
    if (block.language === 'sh') {
      chmodSync(scriptPath, 0o700);
    }
    cleanupCallbacks.push(() => {
      if (ephemeralDir) {
        try {
          rmSync(ephemeralDir, { recursive: true, force: true });
        } catch {
          /* ignore */
        }
      }
    });
  }

  const cleanup = () => {
    for (const fn of cleanupCallbacks.splice(0)) {
      try {
        fn();
      } catch {
        /* ignore */
      }
    }
  };

  const containerRunId = `${options.runId}-ca-${options.step}-${block.index}`;
  const { bin, args } = interpreterFor(block.language, scriptPath);
  const effectiveBin = options.policy.dockerized && (block.language === 'node' || block.language === 'ts') ? 'node' : bin;

  let launch: ReturnType<typeof sandboxLaunch>;
  try {
    launch = sandboxLaunch(effectiveBin, args, {
      cwd: options.cwd,
      expose: options.expose,
      env: {
        ...process.env,
        NO_COLOR: '1',
        FORCE_COLOR: '0',
        QUORUM_CODEART: '1',
        QUORUM_CODEART_TOOL: block.name,
      },
      accessMode: options.policy.accessMode,
      dockerized: options.policy.dockerized,
      dockerSettings: {
        enabled: options.policy.dockerized,
        image: options.policy.dockerImage,
        memoryLimit: options.policy.dockerMemoryLimit,
        cpuLimit: options.policy.dockerCpuLimit,
        pidsLimit: options.policy.dockerPidsLimit,
        network: options.policy.dockerNetwork,
      },
      dataDir: options.dataDir,
      runId: containerRunId,
      cleanupCallbacks,
    });
  } catch (error) {
    cleanup();
    return {
      ok: false,
      exitCode: 1,
      stdout: '',
      stderr: (error as Error).message,
      durationMs: Date.now() - startedAt,
      savedPath,
    };
  }

  const timeoutMs = block.timeoutMs ?? options.policy.codeArtTimeoutMs;

  return new Promise<CodeArtExecResult>((done) => {
    let stdout = '';
    let stderr = '';
    let timedOut = false;
    let settled = false;

    const finish = (exitCode: number | null, extraError?: string) => {
      if (settled) return;
      settled = true;
      if (options.state) {
        options.state.activeChild = undefined;
        options.state.activeContainerRunId = undefined;
      }
      cleanup();
      const errOut = [stderr.trim(), extraError].filter(Boolean).join('\n');
      done({
        ok: !timedOut && exitCode === 0,
        exitCode,
        stdout: truncateTail(stdout.trimEnd(), MAX_OUTPUT_BYTES),
        stderr: truncateTail(errOut, MAX_STDERR_BYTES),
        durationMs: Date.now() - startedAt,
        savedPath,
      });
    };

    let child: ChildProcess;
    try {
      child = spawn(launch.cmd, launch.args, {
        cwd: launch.cwd,
        env: launch.env,
        windowsHide: true,
        windowsVerbatimArguments: launch.verbatim,
        stdio: ['ignore', 'pipe', 'pipe'],
        detached: process.platform !== 'win32' && process.env.QUORUM_CHAT_WORKER !== '1',
      });
    } catch (error) {
      finish(1, (error as Error).message);
      return;
    }

    if (options.state) {
      options.state.activeChild = child;
      options.state.activeContainerRunId = launch.containerName ? containerRunId : undefined;
    }

    const timer = setTimeout(() => {
      timedOut = true;
      try {
        if (process.platform !== 'win32' && child.pid) {
          process.kill(-child.pid, 'SIGKILL');
        } else {
          child.kill('SIGKILL');
        }
      } catch {
        child.kill('SIGKILL');
      }
      if (launch.containerName) {
        stopDockerContainer(containerRunId);
      }
    }, timeoutMs);
    timer.unref();

    child.stdout?.setEncoding('utf8');
    child.stderr?.setEncoding('utf8');
    child.stdout?.on('data', (chunk: string) => {
      if (stdout.length < MAX_OUTPUT_BYTES + 4096) stdout += chunk;
    });
    child.stderr?.on('data', (chunk: string) => {
      if (stderr.length < MAX_STDERR_BYTES + 4096) stderr += chunk;
    });
    child.on('error', (error) => {
      clearTimeout(timer);
      finish(1, error.message);
    });
    child.on('close', (code) => {
      clearTimeout(timer);
      finish(code, timedOut ? `Timeout nach ${Math.round(timeoutMs / 1000)}s überschritten.` : undefined);
    });
  });
}

function formatToolResultForModel(block: CodeArtBlock, result: CodeArtExecResult): string {
  const header = `### CodeArt Tool \`${block.name}\` (${block.language}) — ${
    result.ok ? 'OK' : `FAILED (exit ${result.exitCode ?? '?'})`
  } in ${result.durationMs}ms${result.savedPath ? ` [saved: ${result.savedPath}]` : ''}`;
  const parts = [header];
  if (result.stdout) parts.push(`stdout:\n\`\`\`\n${result.stdout}\n\`\`\``);
  if (result.stderr) parts.push(`stderr:\n\`\`\`\n${result.stderr}\n\`\`\``);
  if (!result.stdout && !result.stderr) parts.push('(no output)');
  return parts.join('\n');
}

/**
 * Führt den experimentellen CodeArt-Agenten-Loop aus:
 * Statt fester Tools / MCP schreibt die KI eigene Tools in `codeart:*`-Blöcken,
 * die Quorum im aktiven Docker-/Zugriffsmodus ausführt und deren Ausgaben zurückspielt.
 */
export async function runCodeArt(
  req: RunRequest,
  emit: (event: HubEvent) => void,
  policy: EffectiveExecutionPolicy,
  runModelTurn: CodeArtTurnRunner,
  options: { dataDir?: string; cancelUnderlying?: (turnRunId: string) => void } = {},
): Promise<{ ok: boolean; sessionId?: string; text: string }> {
  const state: ActiveCodeArtRun = { cancelled: false };
  activeRuns.set(req.runId, state);

  const modeMeta = accessModeMeta(policy.accessMode);
  emit({
    type: 'notice',
    level: 'info',
    text: `Experimental CodeArt aktiv (${modeMeta.shortLabel} · ${
      policy.dockerized ? 'Docker' : 'Host'
    }) – Built-in Tools & MCP deaktiviert; KI codet eigene Tools.`,
  });

  const existingTools = listCodeArtTools(req.cwd);
  const codeArtSysPrompt = [req.options.systemPrompt, buildCodeArtSystemPrompt(req.cwd, policy, existingTools)]
    .filter(Boolean)
    .join('\n\n');

  const history: { role: 'user' | 'assistant'; content: string }[] = [...(req.history ?? [])];
  let currentPrompt = req.prompt;
  let sessionId = req.resume?.sessionId;
  let combinedText = '';

  const unlimitedSteps = isInfiniteCodeArtMaxSteps(policy.codeArtMaxSteps);

  try {
    for (let step = 0; unlimitedSteps || step < policy.codeArtMaxSteps; step += 1) {
      if (state.cancelled) {
        emit({ type: 'done', ok: false, error: 'Abgebrochen' });
        return { ok: false, sessionId, text: combinedText };
      }

      const turnRunId = `${req.runId}-turn-${step}`;
      state.cancelTurn = () => options.cancelUnderlying?.(turnRunId);

      // Für den reinen Modell-Turn werden feste Tools & MCP abgeschaltet (text-like Turn ohne built-in Tool-Calls).
      const turnReq: RunRequest = {
        ...req,
        runId: turnRunId,
        prompt: currentPrompt,
        live: false,
        history: [...history],
        resume: sessionId ? { sessionId } : step === 0 ? req.resume : undefined,
        options: {
          ...req.options,
          chatMode: 'text',
          mcpConfig: undefined,
          allowedTools: undefined,
          disallowedTools: undefined,
          fullAccess: false,
          codeArt: false,
          systemPrompt: codeArtSysPrompt,
        },
      };

      let turnText = '';
      const turnResult = await runModelTurn(turnReq, (event) => {
        if (event.type === 'done') return;
        if (event.type === 'session') {
          sessionId = event.sessionId;
          emit(event);
          return;
        }
        if (event.type === 'text') turnText += event.delta;
        if (event.type === 'text_full') turnText = event.text;
        emit(event);
      });

      state.cancelTurn = undefined;

      if (turnResult.sessionId) {
        sessionId = turnResult.sessionId;
      }
      const effectiveTurnText = turnText || turnResult.text;
      if (effectiveTurnText) {
        combinedText = combinedText ? `${combinedText}\n\n${effectiveTurnText}` : effectiveTurnText;
      }

      if (state.cancelled) {
        emit({ type: 'done', ok: false, error: 'Abgebrochen' });
        return { ok: false, sessionId, text: combinedText };
      }

      if (!turnResult.ok) {
        emit({ type: 'done', ok: false, error: turnResult.error ?? 'CodeArt Modell-Turn fehlgeschlagen.' });
        return { ok: false, sessionId, text: combinedText };
      }

      const blocks = parseCodeArtBlocks(effectiveTurnText);
      if (blocks.length === 0) {
        emit({ type: 'done', ok: true, code: 0 });
        return { ok: true, sessionId, text: combinedText };
      }

      const resultsText: string[] = [];
      for (const block of blocks) {
        if (state.cancelled) {
          emit({ type: 'done', ok: false, error: 'Abgebrochen' });
          return { ok: false, sessionId, text: combinedText };
        }
        const toolId = `codeart-${step}-${block.index}-${randomUUID().slice(0, 8)}`;
        emit({
          type: 'tool_start',
          id: toolId,
          name: `CodeArt: ${block.name} (${block.language})`,
          input: {
            name: block.name,
            language: block.language,
            save: block.save && policy.codeArtPersistTools,
            accessMode: policy.accessMode,
            dockerized: policy.dockerized,
            code: block.code,
          },
        });

        const execResult = await executeCodeArtBlock(block, {
          cwd: req.cwd,
          policy,
          dataDir: options.dataDir,
          expose: req.images,
          runId: req.runId,
          step,
          state,
        });

        const toolOutput = [
          execResult.savedPath ? `[Gespeichert: ${execResult.savedPath}]` : '',
          execResult.stdout,
          execResult.stderr ? `[stderr]\n${execResult.stderr}` : '',
        ]
          .filter(Boolean)
          .join('\n') || `(exit ${execResult.exitCode ?? 0}, ${execResult.durationMs}ms)`;

        emit({
          type: 'tool_end',
          id: toolId,
          output: toolOutput,
          isError: !execResult.ok,
        });

        resultsText.push(formatToolResultForModel(block, execResult));
      }

      history.push({ role: 'user', content: currentPrompt });
      history.push({ role: 'assistant', content: effectiveTurnText });
      currentPrompt = [
        'Execution results of your CodeArt tool(s):',
        '',
        ...resultsText,
        '',
        'Continue solving the user request. Emit more `codeart:*` blocks if needed, or provide the final answer directly without any `codeart:*` block.',
      ].join('\n');

      emit({ type: 'text', delta: '\n\n' });
    }

    emit({
      type: 'notice',
      level: 'warn',
      text: `CodeArt hat das Limit von ${policy.codeArtMaxSteps} automatischen Tool-Runden erreicht.`,
    });
    emit({ type: 'done', ok: true, code: 0 });
    return { ok: true, sessionId, text: combinedText };
  } finally {
    activeRuns.delete(req.runId);
  }
}
