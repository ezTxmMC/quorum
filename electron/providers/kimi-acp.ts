import { spawn, type ChildProcess } from 'node:child_process';
import { promises as fsp } from 'node:fs';
import { extname } from 'node:path';
import { kimiAlias } from '../../shared/kimi-models.ts';
import type { HubEvent, RunRequest } from '../../shared/types';
import { permissionOutcome } from './acp.ts';
import { stopDockerContainer } from './docker.ts';
import { kimiAcpMode, kimiAllowsPermissionPrompts, type KimiAcpMode } from './kimi.ts';
import { sandboxLaunch, type LaunchOptions } from './sandbox.ts';

type Json = Record<string, any>; // eslint-disable-line @typescript-eslint/no-explicit-any

const INITIALIZE_TIMEOUT_MS = 30_000;
const CLOSE_TIMEOUT_MS = 1_500;
const GRACEFUL_EXIT_MS = 3_000;
const FORCE_KILL_MS = 6_000;
const MAX_INLINE_IMAGE_BYTES = 20 * 1024 * 1024;
const MAX_STDERR_BYTES = 8_000;

const IMAGE_MIME_BY_EXT: Record<string, string> = {
  '.png': 'image/png',
  '.jpg': 'image/jpeg',
  '.jpeg': 'image/jpeg',
  '.webp': 'image/webp',
  '.gif': 'image/gif',
};

interface LiveKimi {
  child: ChildProcess;
  cancel: () => void;
}

interface ToolTrack {
  done: boolean;
  inputSent: boolean;
}

const liveKimi = new Map<string, LiveKimi>();

export function cancelKimi(runId: string): boolean {
  const entry = liveKimi.get(runId);
  if (!entry) {
    return false;
  }
  entry.cancel();
  return true;
}

export function cancelAllKimi(): void {
  for (const id of [...liveKimi.keys()]) {
    cancelKimi(id);
  }
}

function killTree(child: ChildProcess, signal: NodeJS.Signals): void {
  try {
    if (process.platform !== 'win32' && child.pid) {
      process.kill(-child.pid, signal);
    } else {
      child.kill(signal);
    }
  } catch {
    try {
      child.kill(signal);
    } catch {
      /* process already exited */
    }
  }
}

function textOfAcpContent(content: unknown): string {
  const items = Array.isArray(content) ? content : content ? [content] : [];
  return items
    .map((item: Json) => {
      if (item?.type === 'content') {
        return item.content?.text ?? '';
      }
      if (item?.type === 'text') {
        return item.text ?? '';
      }
      if (item?.type === 'diff') {
        return String(item.path ?? '');
      }
      return '';
    })
    .filter(Boolean)
    .join('\n');
}

function stringifyRawOutput(rawOutput: unknown): string {
  if (rawOutput === undefined || rawOutput === null) {
    return '';
  }
  if (typeof rawOutput === 'string') {
    return rawOutput.slice(0, 4000);
  }
  try {
    return JSON.stringify(rawOutput).slice(0, 4000);
  } catch {
    return String(rawOutput).slice(0, 4000);
  }
}

function modeNoticeLabel(mode: KimiAcpMode): string {
  switch (mode) {
    case 'yolo':
      return 'YOLO – erfordert Bestätigung';
    case 'plan':
      return 'Plan';
    case 'default':
      return 'Manuell / Ask';
    case 'auto':
      return 'Auto';
  }
}

function extractStderrError(stderr: string): string | undefined {
  const lines = stderr.trim().split('\n').filter(Boolean);
  for (let i = lines.length - 1; i >= 0; i -= 1) {
    const line = lines[i].trim();
    if (!line.startsWith('{')) {
      continue;
    }
    try {
      const parsed = JSON.parse(line) as Json;
      if (parsed.level === 'error' && typeof parsed.msg === 'string') {
        const detail = typeof parsed.error === 'string'
          ? parsed.error
          : typeof parsed.error?.message === 'string'
            ? parsed.error.message
            : '';
        return detail ? `${parsed.msg}: ${detail}` : parsed.msg;
      }
    } catch {
      /* ignore non-JSON log lines */
    }
  }
  return undefined;
}

async function buildPromptBlocks(req: RunRequest): Promise<Json[]> {
  const blocks: Json[] = [];
  for (const att of req.attachments ?? []) {
    if (att.mime.startsWith('image/') && att.data) {
      blocks.push({ type: 'image', mimeType: att.mime, data: att.data });
    }
  }

  const fallbackRefs: string[] = [];
  for (const filePath of req.images ?? []) {
    const mimeType = IMAGE_MIME_BY_EXT[extname(filePath).toLowerCase()];
    if (!mimeType) {
      fallbackRefs.push(`@${filePath}`);
      continue;
    }
    try {
      const stat = await fsp.stat(filePath);
      if (stat.size > MAX_INLINE_IMAGE_BYTES) {
        fallbackRefs.push(`@${filePath}`);
        continue;
      }
      const data = (await fsp.readFile(filePath)).toString('base64');
      blocks.push({ type: 'image', mimeType, data });
    } catch {
      fallbackRefs.push(`@${filePath}`);
    }
  }

  const sys = req.options.systemPrompt?.trim();
  const body = fallbackRefs.length > 0 ? `${fallbackRefs.join(' ')}\n\n${req.prompt}` : req.prompt;
  let text = sys ? `${sys}\n\n---\n\n${body}` : body;
  // Kimi ACP parses prompts starting with "/" as slash commands; guard systemPrompt prefixes.
  if (sys && text.startsWith('/')) {
    text = `[System]\n${text}`;
  }
  blocks.push({ type: 'text', text });
  return blocks;
}

function withTimeout<T>(promise: Promise<T>, ms: number, message: string): Promise<T> {
  return new Promise<T>((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error(message)), ms);
    timer.unref();
    promise.then(
      (value) => {
        clearTimeout(timer);
        resolve(value);
      },
      (error) => {
        clearTimeout(timer);
        reject(error);
      },
    );
  });
}

export interface KimiAcpRunResult {
  ok: boolean;
  sessionId?: string;
  text: string;
  /** True when the CLI exited before ACP initialize succeeded (e.g. legacy kimi without `acp`). */
  unsupported?: boolean;
}

/** Runs Kimi Code via its native ACP stdio server (`kimi acp`), supporting all modes (`default`, `plan`, `yolo`, `auto`), live streaming and thinking deltas. */
export async function runKimiAcp(
  req: RunRequest,
  emit: (event: HubEvent) => void,
  bin: string,
  security?: Pick<LaunchOptions, 'accessMode' | 'dockerized' | 'dockerSettings' | 'dataDir' | 'provider' | 'runId'>,
): Promise<KimiAcpRunResult> {
  const mode = kimiAcpMode(req.options);
  const allowPromptApprovals = kimiAllowsPermissionPrompts(mode);
  const effort = req.options.effort?.trim().toLowerCase();
  const baseEnv: NodeJS.ProcessEnv = {
    ...process.env,
    FORCE_COLOR: '0',
    NO_COLOR: '1',
    TERM: 'dumb',
    ...(effort ? { KIMI_MODEL_THINKING_EFFORT: effort } : {}),
  };

  const cleanupCallbacks: (() => void)[] = [];
  const runCleanups = () => {
    for (const fn of cleanupCallbacks.splice(0)) {
      try { fn(); } catch { /* ignore */ }
    }
  };
  let containerRunId: string | undefined;
  let child: ChildProcess;
  try {
    const launch = sandboxLaunch(bin, ['acp'], {
      cwd: req.cwd,
      env: baseEnv,
      share: req.options.addDirs,
      expose: req.images,
      ...(security ?? {}),
      cleanupCallbacks,
    });
    if (launch.containerName) {
      containerRunId = security?.runId ?? req.runId;
    }
    child = spawn(launch.cmd, launch.args, {
      cwd: launch.cwd,
      env: launch.env,
      windowsHide: true,
      windowsVerbatimArguments: launch.verbatim,
      stdio: ['pipe', 'pipe', 'pipe'],
      detached: process.platform !== 'win32' && process.env.QUORUM_CHAT_WORKER !== '1',
    });
  } catch (error) {
    runCleanups();
    const message = (error as Error).message;
    emit({ type: 'done', ok: false, error: `Kimi Code: ${message}` });
    return { ok: false, text: '' };
  }

  return new Promise<KimiAcpRunResult>((resolve) => {
    let nextId = 1;
    const pending = new Map<number, { res: (v: Json) => void; rej: (e: Error & { code?: number }) => void }>();
    const tools = new Map<string, ToolTrack>();
    let sessionId: string | undefined;
    let text = '';
    let initialized = false;
    let cancelled = false;
    let replaying = false;
    let finished = false;
    let stderr = '';

    const send = (payload: Json) => {
      if (child.stdin?.writable) {
        child.stdin.write(`${JSON.stringify({ jsonrpc: '2.0', ...payload })}\n`);
      }
    };

    const request = (method: string, params: Json): Promise<Json> =>
      new Promise<Json>((res, rej) => {
        const id = nextId++;
        pending.set(id, { res, rej });
        send({ id, method, params });
      });

    const shutdownChild = () => {
      // Closing stdin lets `kimi acp` flush its session log and exit cleanly before SIGTERM.
      try {
        if (child.stdin && !child.stdin.destroyed) {
          child.stdin.end();
        }
      } catch {
        /* stdin already closed */
      }
      setTimeout(() => {
        if (child.exitCode === null && child.signalCode === null) {
          killTree(child, 'SIGTERM');
        }
      }, GRACEFUL_EXIT_MS).unref();
      setTimeout(() => {
        if (child.exitCode === null && child.signalCode === null) {
          killTree(child, 'SIGKILL');
        }
      }, FORCE_KILL_MS).unref();
    };

    const finish = (ok: boolean, error?: string, unsupported = false) => {
      if (finished) {
        return;
      }
      finished = true;
      liveKimi.delete(req.runId);
      runCleanups();
      if (containerRunId && (!ok || cancelled)) {
        stopDockerContainer(containerRunId);
      }
      for (const entry of pending.values()) {
        entry.rej(new Error('beendet'));
      }
      pending.clear();
      if (!unsupported) {
        emit({ type: 'done', ok, code: ok ? 0 : 1, error });
      }
      resolve({ ok, sessionId, text, ...(unsupported ? { unsupported: true } : {}) });
      shutdownChild();
    };

    liveKimi.set(req.runId, {
      child,
      cancel: () => {
        cancelled = true;
        if (!initialized) {
          finish(false, 'Abgebrochen');
          return;
        }
        if (sessionId) {
          send({ method: 'session/cancel', params: { sessionId } });
        }
        setTimeout(() => {
          if (!finished) {
            finish(false, 'Abgebrochen');
          }
        }, 3_000).unref();
      },
    });

    child.stdin?.on('error', () => {
      /* agent exited before reading stdin */
    });
    child.stderr?.setEncoding('utf8');
    child.stderr?.on('data', (chunk: string) => {
      stderr = (stderr + chunk).slice(-MAX_STDERR_BYTES);
    });
    child.on('error', (error) => finish(false, error.message));
    child.on('close', (code) => {
      if (!initialized && !cancelled) {
        finish(false, undefined, true);
        return;
      }
      const tail = stderr.trim().split('\n').slice(-3).join(' | ');
      finish(false, cancelled ? 'Abgebrochen' : `Kimi Code beendet (Code ${code})${tail ? `: ${tail}` : ''}`);
    });

    const handleUpdate = (update: Json) => {
      if (replaying) {
        return;
      }
      switch (update.sessionUpdate) {
        case 'agent_message_chunk': {
          if (update.content?.type === 'text' && update.content.text) {
            text += update.content.text;
            emit({ type: 'text', delta: update.content.text });
          }
          break;
        }
        case 'agent_thought_chunk': {
          if (update.content?.type === 'text' && update.content.text) {
            emit({ type: 'thinking', delta: update.content.text });
          }
          break;
        }
        case 'tool_call':
        case 'tool_call_update': {
          const id = String(update.toolCallId ?? '');
          if (!id) {
            break;
          }
          const track = tools.get(id);
          const hasRawInput = update.rawInput !== undefined;
          if (!track) {
            tools.set(id, { done: false, inputSent: hasRawInput });
            emit({
              type: 'tool_start',
              id,
              name: String(update.title ?? update.kind ?? 'Tool'),
              input: update.rawInput ?? { kind: update.kind },
            });
          } else if (!track.inputSent && hasRawInput) {
            track.inputSent = true;
            emit({
              type: 'tool_start',
              id,
              name: String(update.title ?? update.kind ?? 'Tool'),
              input: update.rawInput,
            });
          }
          const current = tools.get(id)!;
          if ((update.status === 'completed' || update.status === 'failed') && !current.done) {
            current.done = true;
            emit({
              type: 'tool_end',
              id,
              output: textOfAcpContent(update.content) || stringifyRawOutput(update.rawOutput),
              isError: update.status === 'failed',
            });
          }
          break;
        }
        case 'usage_update': {
          if (typeof update.used === 'number' && Number.isFinite(update.used) && update.used > 0) {
            emit({ type: 'usage', inputTokens: update.used });
          }
          break;
        }
        default:
          break;
      }
    };

    const handlePermissionRequest = (id: number, params: Json) => {
      const options = (params?.options ?? []) as { optionId: string; kind?: string }[];
      const outcome = permissionOutcome(options, allowPromptApprovals);
      if (!allowPromptApprovals) {
        const title = String(params?.toolCall?.title ?? '').trim();
        const label = modeNoticeLabel(mode);
        emit({
          type: 'notice',
          level: 'info',
          text: `Aktion abgelehnt (Modus „${label}“)${title ? `: ${title}` : ''}`,
        });
      }
      send({ id, result: { outcome } });
    };

    let buffer = '';
    child.stdout?.setEncoding('utf8');
    child.stdout?.on('data', (chunk: string) => {
      buffer += chunk;
      let newlineIdx: number;
      while ((newlineIdx = buffer.indexOf('\n')) >= 0) {
        const line = buffer.slice(0, newlineIdx).trim();
        buffer = buffer.slice(newlineIdx + 1);
        if (!line.startsWith('{')) {
          continue;
        }
        let message: Json;
        try {
          message = JSON.parse(line) as Json;
        } catch {
          continue;
        }
        if (message.method && message.id !== undefined) {
          if (message.method === 'session/request_permission') {
            handlePermissionRequest(message.id, message.params ?? {});
          } else {
            send({ id: message.id, error: { code: -32601, message: `Methode nicht unterstützt: ${message.method}` } });
          }
          continue;
        }
        if (message.method) {
          if (message.method === 'session/update' && message.params?.update) {
            handleUpdate(message.params.update as Json);
          }
          continue;
        }
        if (message.id !== undefined && pending.has(message.id)) {
          const entry = pending.get(message.id)!;
          pending.delete(message.id);
          if (message.error) {
            const suffix = message.error.code === -32000 ? ' – bitte zuerst „kimi login“ im Terminal anmelden' : '';
            const err = new Error(`${message.error.message ?? 'Fehler'}${suffix}`) as Error & { code?: number };
            err.code = message.error.code;
            entry.rej(err);
          } else {
            entry.res((message.result ?? {}) as Json);
          }
        }
      }
    });

    void (async () => {
      try {
        const init = await withTimeout(
          request('initialize', {
            protocolVersion: 1,
            clientCapabilities: { fs: { readTextFile: false, writeTextFile: false }, terminal: false },
            clientInfo: { name: 'quorum', title: 'Quorum', version: '1' },
          }),
          INITIALIZE_TIMEOUT_MS,
          'Kimi Code antwortet nicht (initialize)',
        );
        initialized = true;

        const sessionCaps = init.agentCapabilities?.sessionCapabilities ?? {};
        const additionalDirectories = req.options.addDirs?.length ? req.options.addDirs : undefined;

        if (req.resume?.sessionId) {
          if (req.resume.fork && sessionCaps.fork !== undefined) {
            try {
              const forked = await request('session/fork', {
                sessionId: req.resume.sessionId,
                cwd: req.cwd,
                mcpServers: [],
              });
              sessionId = String(forked.sessionId);
            } catch {
              sessionId = undefined;
            }
          } else if (sessionCaps.resume !== undefined) {
            try {
              await request('session/resume', {
                sessionId: req.resume.sessionId,
                cwd: req.cwd,
                mcpServers: [],
              });
              sessionId = req.resume.sessionId;
            } catch {
              sessionId = undefined;
            }
          } else if (init.agentCapabilities?.loadSession) {
            replaying = true;
            try {
              await request('session/load', {
                sessionId: req.resume.sessionId,
                cwd: req.cwd,
                mcpServers: [],
              });
              sessionId = req.resume.sessionId;
            } catch {
              sessionId = undefined;
            }
            replaying = false;
          }
        } else if (req.resume?.continueLast && sessionCaps.list !== undefined && sessionCaps.resume !== undefined) {
          try {
            const listed = await request('session/list', { cwd: req.cwd });
            const items = Array.isArray(listed.sessions) ? (listed.sessions as Json[]) : [];
            const latest = items
              .filter((item) => typeof item?.sessionId === 'string' && item.sessionId.length > 0)
              .sort((a, b) => String(b.updatedAt ?? '').localeCompare(String(a.updatedAt ?? '')))[0];
            if (latest) {
              await request('session/resume', {
                sessionId: latest.sessionId,
                cwd: req.cwd,
                mcpServers: [],
              });
              sessionId = String(latest.sessionId);
            }
          } catch {
            sessionId = undefined;
          }
        }

        if (!sessionId) {
          const created = await request('session/new', {
            cwd: req.cwd,
            ...(additionalDirectories ? { additionalDirectories } : {}),
            mcpServers: [],
          });
          sessionId = String(created.sessionId);
        }
        emit({ type: 'session', sessionId });

        if (req.options.model) {
          await request('session/set_model', {
            sessionId,
            modelId: kimiAlias(req.options.model),
          });
        }

        if (effort) {
          // Some Kimi models (e.g. highspeed variants) do not accept thinking levels; ignore invalidParams.
          await request('session/set_config_option', {
            sessionId,
            configId: 'thinking',
            value: effort,
          }).catch(() => {});
        }

        await request('session/set_mode', { sessionId, modeId: mode });

        const promptBlocks = await buildPromptBlocks(req);
        const result = await request('session/prompt', { sessionId, prompt: promptBlocks });

        if (sessionCaps.close !== undefined) {
          await withTimeout(request('session/close', { sessionId }), CLOSE_TIMEOUT_MS, 'close timeout').catch(() => {});
        }

        if (result.stopReason === 'cancelled') {
          finish(false, 'Abgebrochen');
          return;
        }
        if (result.stopReason === 'refusal') {
          finish(false, 'Kimi Code hat die Anfrage abgelehnt.');
          return;
        }
        if (!text && tools.size === 0) {
          const stderrErr = extractStderrError(stderr);
          if (stderrErr) {
            finish(false, stderrErr);
            return;
          }
        }
        finish(true);
      } catch (error) {
        if (!initialized && !cancelled) {
          finish(false, undefined, true);
          return;
        }
        finish(false, cancelled ? 'Abgebrochen' : (error as Error).message);
      }
    })();
  });
}
