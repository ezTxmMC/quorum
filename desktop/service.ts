// Backend RPC service bridging Quorum GPUI with Node provider runners, terminal PTYs, local runtimes and Remote Host.
import { createInterface } from 'node:readline';
import { existsSync, promises as fsp } from 'node:fs';
import { mkdir, readFile } from 'node:fs/promises';
import { randomUUID } from 'node:crypto';
import { basename, join, relative, resolve, sep } from 'node:path';
import { homedir } from 'node:os';
import { ChatHostManager } from '../electron/chat-host/manager';
import { dataDir, defaults, load, syncHardwareAcceleration } from '../electron/store';
import { execCli, providerStatus, resolveAntigravityOptions, resolveBinary } from '../electron/providers/detect';
import { adoptUserPath } from '../electron/user-path';
import { deleteCodeArtTool, listCodeArtTools } from '../electron/providers/codeart';
import {
  buildDockerImage,
  dockerCommand,
  dockerLoginCommand,
  dockerProviderAuthStatus,
  dockerStatus,
  hasAntigravityFileToken,
  installDockerProvider,
  syncAntigravityDockerToken,
} from '../electron/providers/docker';
import { terminalCommand } from '../electron/providers/sandbox';
import { installSandbox, removeSandbox, sandboxStatus } from '../electron/providers/sandbox-install';
import { hostInstallPlan, installOnHost } from '../electron/providers/host-install';
import { DOCKERIZABLE_PROVIDERS, resolveEffectiveExecutionPolicy } from '../shared/agent-security';
import { effectiveBinaries, SANDBOX_PROVIDERS, type SandboxProvider } from '../shared/sandbox';
import { configureApi, inspectApi } from '../electron/providers/api';
import { discoverLocalServers } from '../electron/providers/discover';
import { configureAcp } from '../electron/providers/acp';
import { setOllamaSettings } from '../electron/providers/ollama';
import {
  cancelOllamaPull,
  ollamaManagement,
  ollamaModelAction,
  ollamaPullList,
  pullOllama,
  shutdownOllama,
  startOllama,
  stopOllama,
} from '../electron/providers/ollama-management';
import { cancelAll } from '../electron/providers/runner';
import { cancelAllChatModeling } from '../electron/3d/chat-model';
import { createSandboxZip, listSandboxExports, type SandboxZipOptions } from '../core/ide/sandbox-zip';
import { WorkspaceSearch } from '../core/ide/search';
import { gitDiff, gitStatus } from '../electron/git';
import { listImportable, loadImportable } from '../electron/importer';
import { scanUsage } from '../electron/usage';
import { drainInbox, watchInbox } from '../electron/inbox';
import { chatMode } from '../shared/chat-modes';
import {
  compactionSummary,
  estimateTokens,
  planCompaction,
  transcript,
  type ContextLang,
} from '../shared/chat-context';
import { createDesktopUpdater } from './updater';
import { apiKey, setApiKey } from './api-keys';
import { PROVIDERS } from '../shared/catalog';
import type {
  Attachment,
  ChatSession,
  FsEntry,
  Message,
  Persisted,
  ProviderId,
  RunRequest,
  UpdateChannel,
  UsageReport,
} from '../shared/types';
import type { ChatMessage, ModelRecord } from '../shared/models';
import type { ImageParams } from '../electron/runtimes/adapter';
import { registerRuntime } from '../electron/runtimes/adapter';
import { llamaCppAdapter, setLlamaBinary, setRuntimePidFile } from '../electron/runtimes/llamacpp';
import { diffusersAdapter, setPyDataRoot, setPythonRoot, transformersAdapter } from '../electron/runtimes/pyworker';
import { snapshot as runtimeResourcesSnapshot } from '../electron/runtimes/resources';
import { scheduler } from '../electron/runtimes/scheduler';
import { cancelLocalChat, runLocalChat, runLocalImage } from '../electron/models/chat';
import {
  cancelDownload,
  deleteFiles,
  downloads as listDownloads,
  importLocal,
  modelId,
  pauseDownload,
  primaryOf,
  repoInfo,
  search as searchHfModels,
  startDownload,
} from '../electron/models/manager';
import { getModel, listModels, patchModel, putModel, removeModel } from '../electron/models/registry';
import { pyStatus, setupPyEnv } from '../electron/runtimes/pyenv';
import {
  createTerminal,
  killAllTerminals,
  killTerminal,
  listShells,
  resizeTerminal,
  writeTerminal,
} from '../electron/terminal';
import { slashCommands } from '../core/ide/composer-files';
import { openThreeDRoutes } from '../electron/3d/routes';
import { openWorkflowRoutes } from '../electron/workflows/routes';
import { RemoteHost } from '../electron/remote/server';
import type { RemoteSnapshot } from '../shared/remote';
import { imagesDir } from '../electron/images';

const assets = process.argv[2];
if (!assets) throw new Error('Quorum resource directory required');
const root = dataDir();
let data = defaults();
adoptUserPath();

const host = new ChatHostManager(
  root,
  join(assets, 'native/bin', 'quorum-chat-host' + (process.platform === 'win32' ? '.exe' : '')),
  join(assets, 'dist-electron/chat-worker.js'),
);

configureApi(() => data.settings.apiConnections ?? [], apiKey);
configureAcp(() => data.settings.acpAgents ?? []);
setOllamaSettings(() => data.settings.ollama ?? {});

// Register all local inference runtimes so Models view, Workflows and local chat work seamlessly.
registerRuntime(llamaCppAdapter);
registerRuntime(transformersAdapter);
registerRuntime(diffusersAdapter);
setRuntimePidFile(join(root, 'runtimes.json'));
setPythonRoot(join(assets, 'python'));
setPyDataRoot(() => root);
setLlamaBinary(() => data.settings.llamaBinary);
scheduler.configure(data.settings.localRuntime);

let shuttingDown = false;
const send = (value: unknown) => {
  if (shuttingDown || process.stdout.destroyed || !process.stdout.writable) {
    return;
  }
  try {
    process.stdout.write(JSON.stringify(value) + '\n');
  } catch {
    // Parent pipe closed during shutdown.
  }
};
process.stdout.on('error', (error: NodeJS.ErrnoException) => {
  if (error?.code === 'EPIPE') {
    shuttingDown = true;
  }
});
process.on('uncaughtException', (error) => {
  event('service:error', { message: error instanceof Error ? error.message : String(error) });
});
process.on('unhandledRejection', (reason) => {
  event('service:error', { message: reason instanceof Error ? reason.message : String(reason) });
});
const event = (channel: string, payload?: unknown) => {
  send({ channel, payload: payload ?? null });
};

scheduler.setListener((e) => event('models:event', e));

const terminal = { isDestroyed: () => false, send: event };
const search = new WorkspaceSearch();

function containsPromptSection(haystack: string, needle: string): boolean {
  if (haystack === needle) return true;
  if (haystack.startsWith(needle) && haystack.slice(needle.length).startsWith('\n\n')) return true;
  if (haystack.endsWith(needle) && haystack.slice(0, haystack.length - needle.length).endsWith('\n\n')) return true;
  return haystack.includes(`\n\n${needle}\n\n`);
}

function composeSystemPrompt(globalPrompt?: string, providerPrompt?: string, chatPrompt?: string): string | undefined {
  const chat = chatPrompt?.trim() || undefined;
  const parts: string[] = [];
  for (const raw of [globalPrompt, providerPrompt]) {
    const text = raw?.trim();
    if (!text) continue;
    if (parts.includes(text)) continue;
    if (chat && containsPromptSection(chat, text)) continue;
    parts.push(text);
  }
  if (chat && !parts.includes(chat)) {
    parts.push(chat);
  }
  return parts.length > 0 ? parts.join('\n\n') : undefined;
}

async function launch(request: RunRequest) {
  if (!request.cwd || !existsSync(request.cwd) || chatMode(request.options) === 'text') {
    const cwd = join(root, 'scratch');
    await mkdir(cwd, { recursive: true });
    request = { ...request, cwd };
  }
  const effectiveSystemPrompt = composeSystemPrompt(
    data.settings.systemPrompt,
    data.settings.providerDefaults?.[request.provider]?.systemPrompt,
    request.options.systemPrompt,
  );
  if (effectiveSystemPrompt !== request.options.systemPrompt) {
    request = { ...request, options: { ...request.options, systemPrompt: effectiveSystemPrompt } };
  }
  const apiKeys: Record<string, string> = {};
  if (request.provider === 'api') {
    for (const connection of data.settings.apiConnections ?? []) {
      if (!connection.enabled || !request.options.model?.startsWith(`${connection.id}::`)) {
        continue;
      }
      const key = await apiKey(connection.id);
      if (key) {
        apiKeys[connection.id] = key;
      }
    }
  }
  if (request.provider === 'antigravity') {
    request = { ...request, options: resolveAntigravityOptions(request.options) };
  }
  await host.launch(request, {
    dataRoot: root,
    pythonRoot: join(assets, 'python'),
    settings: data.settings,
    apiKeys,
  });
  event('chat:changed');
}

const workflows = openWorkflowRoutes(event, () => effectiveBinaries(data.settings));
const threed = openThreeDRoutes(event, () => effectiveBinaries(data.settings));
const remoteHost = new RemoteHost({
  onStatus: (status) => event('remote:status', status),
  onCommand: (command) => event('remote:command', command),
  onTrustedDevicesChange: (trustedDevices) => {
    data = { ...data, settings: { ...data.settings, remote: { ...data.settings.remote, trustedDevices } } };
    event('remote:settings-patch', { trustedDevices });
  },
  onRelayCodeGenerated: (relayCode) => {
    data = { ...data, settings: { ...data.settings, remote: { ...data.settings.remote, relayCode } } };
    event('remote:settings-patch', { relayCode });
  },
  onPasswordHashChange: (passwordHash) => {
    data = { ...data, settings: { ...data.settings, remote: { ...data.settings.remote, passwordHash } } };
    event('remote:settings-patch', { passwordHash });
  },
});

let currentUpdateChannel: UpdateChannel = 'release';
const updater = createDesktopUpdater({
  root,
  assets,
  getChannel: () => (data.settings.updateChannel ?? currentUpdateChannel) as UpdateChannel,
  emit: event,
});

// Watch CLI/TUI inbox directory and notify GPUI when new turns arrive.
const stopInboxWatcher = watchInbox(() => {
  event('inbox:changed');
});

// Cached usage scan (30s TTL unless forced), also emits usage:report for subscribers.
let cachedUsage: UsageReport | null = null;
let cachedUsageAt = 0;
let usageInFlight: Promise<UsageReport> | null = null;

async function runUsageScan(force?: boolean): Promise<UsageReport> {
  if (cachedUsage && !force) {
    if (Date.now() - cachedUsageAt > 30_000 && !usageInFlight) {
      void runUsageScan(true).catch(() => {});
    }
    return cachedUsage;
  }
  if (usageInFlight) {
    return usageInFlight;
  }
  usageInFlight = scanUsage()
    .then((report) => {
      cachedUsage = report;
      cachedUsageAt = Date.now();
      event('usage:report', report);
      return report;
    })
    .finally(() => {
      usageInFlight = null;
    });
  return usageInFlight;
}

function compactSession(session: ChatSession, rawLang?: string): Record<string, unknown> {
  const lang: ContextLang = rawLang === 'en' ? 'en' : 'de';
  const plan = planCompaction(session.messages ?? [], 12_000);
  if (plan.head.length < 2) {
    return {
      note: lang === 'en' ? 'Not enough older messages to compact.' : 'Zu wenige ältere Nachrichten zum Kompaktieren.',
    };
  }
  const tokensBefore = estimateTokens(plan.head);
  const digest = transcript(plan.head, lang, 12_000);
  const summaryText = compactionSummary(digest.text, plan.head, lang);
  const summaryMessage: Message = {
    id: randomUUID(),
    role: 'system',
    provider: session.provider,
    blocks: [{ kind: 'text', text: summaryText }],
    createdAt: Date.now(),
    usage: { turns: plan.head.length },
    compaction: {
      messages: plan.head.length,
      tokensBefore,
      tokensAfter: estimateTokens([
        { id: 's', role: 'system', blocks: [{ kind: 'text', text: summaryText }], createdAt: 0 },
      ]),
    },
  };
  return { messages: [summaryMessage, ...plan.tail] };
}

function adoptSettings(nextSettings: Persisted['settings']) {
  data = { ...data, settings: nextSettings };
  syncHardwareAcceleration(nextSettings.hardwareAcceleration);
  remoteHost.configure(nextSettings.remote);
  scheduler.configure(nextSettings.localRuntime);
}

const requirementsFile = () => join(assets, 'python/requirements.txt');

async function startModelDownload(repoOrOpts: string | { repoId?: string; files?: string[] }, maybeFiles?: string[]) {
  const repoId = (typeof repoOrOpts === 'string' ? repoOrOpts : repoOrOpts?.repoId)?.trim();
  if (!repoId) throw new Error('Repo-ID fehlt');
  const info = await repoInfo(repoId);
  let files = Array.isArray(maybeFiles)
    ? maybeFiles
    : typeof repoOrOpts === 'object' && Array.isArray(repoOrOpts.files)
      ? repoOrOpts.files
      : [];
  if (!files.length) {
    const gguf = info.files.filter((f) => f.path.toLowerCase().endsWith('.gguf'));
    files = gguf.length
      ? [(gguf.find((f) => /q4_k_m/i.test(f.path)) ?? gguf[0]).path]
      : info.files.slice(0, 8).map((f) => f.path);
  }
  const id = modelId(info.repo, primaryOf(files));
  if (listDownloads().some((d) => d.id === id && d.status === 'running')) {
    throw new Error('Download läuft bereits');
  }
  // Fire asynchronously so multi-GB downloads never hit the 120s RPC timeout.
  const emitProgress = (state: unknown) => {
    event('models:download', state);
    event('models:progress', state);
  };
  void startDownload(info, files, emitProgress)
    .then((record) => {
      if (record) {
        putModel(record);
        event('models:registry', null);
      }
    })
    .catch((err: Error) => {
      emitProgress(
        listDownloads().find((d) => d.id === id) ?? {
          id,
          repo: info.repo,
          files: [],
          received: 0,
          total: 0,
          status: 'error',
          error: err.message,
        },
      );
    });
  return id;
}

const ownImagePath = (p: string) =>
  typeof p === 'string' && resolve(p).startsWith(resolve(imagesDir()) + sep) && existsSync(p);

const routes = {
  ...workflows,
  ...threed,
  'app:home': homedir,
  'app:isPrimary': () => true,
  'launch:take': () => null,
  'quick:take': () => null,
  'inbox:drain': () => drainInbox(),
  'store:seed': load,
  'store:adopt': (next: Partial<Persisted>) => {
    if (next?.settings) {
      adoptSettings(next.settings);
    }
  },
  'store:ack': async (
    next:
      | string[]
      | (Partial<Persisted> & { completed?: { chatId: string; messageId: string; runId: string }[] }),
  ) => {
    if (Array.isArray(next)) {
      const jobs = await host.list();
      const ids = new Set(next.filter((x): x is string => typeof x === 'string'));
      const matched = jobs.filter(
        (job): job is typeof job & { chatId: string; messageId: string } =>
          ids.has(job.runId) && typeof job.chatId === 'string' && typeof job.messageId === 'string',
      );
      if (matched.length > 0) {
        const synthetic: Persisted = {
          ...data,
          sessions: matched.map((entry) => ({
            id: entry.chatId,
            title: '',
            cwd: '',
            provider: 'claude',
            options: {},
            providerSessions: {},
            createdAt: 0,
            updatedAt: 0,
            messages: [
              {
                id: entry.messageId,
                role: 'assistant',
                blocks: [],
                createdAt: 0,
                workerDone: true,
                workerRunId: entry.runId,
              },
            ],
          })),
        };
        await host.acknowledge(synthetic);
      }
      return;
    }
    if (next?.settings) {
      adoptSettings(next.settings);
    }
    if (Array.isArray(next?.completed)) {
      const synthetic: Persisted = {
        ...data,
        sessions: next.completed.map((entry) => ({
          id: entry.chatId,
          title: '',
          cwd: '',
          provider: 'claude',
          options: {},
          providerSessions: {},
          createdAt: 0,
          updatedAt: 0,
          messages: [
            {
              id: entry.messageId,
              role: 'assistant',
              blocks: [],
              createdAt: 0,
              workerDone: true,
              workerRunId: entry.runId,
            },
          ],
        })),
      };
      await host.acknowledge(synthetic);
      return;
    }
    if (Array.isArray(next?.sessions)) {
      await host.acknowledge(next as Persisted);
    }
  },
  'provider:status': (id: ProviderId, force?: boolean) =>
    providerStatus(id, effectiveBinaries(data.settings), force, {
      extraClaudeConfigDirs: [join(dataDir(), 'docker-homes', 'claude', '.claude')],
    }),
  'api:has-key': async (id: string) => !!(await apiKey(id)),
  'api:key': (id: string, key: string) => setApiKey(id, key),
  'api:inspect': inspectApi,
  'api:discover': discoverLocalServers,
  'ollama:manage': ollamaManagement,
  'ollama:action': (action: 'load' | 'unload' | 'delete', model: string) => {
    if (!['load', 'unload', 'delete'].includes(action)) {
      throw new Error('Unbekannte Ollama-Aktion');
    }
    return ollamaModelAction(action, model);
  },
  'ollama:pull': (model: string) => pullOllama(model, (state) => event('ollama:progress', state)),
  'ollama:pulls': ollamaPullList,
  'ollama:cancel-pull': cancelOllamaPull,
  'ollama:start': startOllama,
  'ollama:stop': stopOllama,
  'chat:jobs': () => host.discover(),
  'chat:process-status': async () =>
    (await host.list()).filter((job) => !job.forgotten).map(({ snapshot: _snapshot, ...job }) => job),
  'chat:attach': (cursors: Record<string, number>) =>
    host.attach(1, cursors, (batch) => {
      for (const entry of batch) {
        if (entry.event.type === 'model_progress') {
          event('3d:event', { projectId: entry.event.projectId, event: entry.event.event });
        }
      }
      event('hub:batch', batch);
    }),
  'chat:forget': (id: string) => host.forgetChat(id),
  'chat:stop-all': () => host.stopAll(),
  'chat:prepare': async () => {
    host.pauseStarts();
    return (await host.active()).length;
  },
  'chat:resume-starts': () => host.resumeStarts(),
  'hub:run': launch,
  'hub:cancel': (id: string) => host.cancel(id),
  'hub:inject': (id: string, text: string, attachments?: Attachment[]) => host.inject(id, text, attachments),
  'import:list': listImportable,
  'import:load': loadImportable,
  'git:status': gitStatus,
  'git:diff': gitDiff,
  'usage:scan': (force?: boolean) => runUsageScan(force),
  'term:shells': listShells,
  'term:write': writeTerminal,
  'term:kill': killTerminal,
  'term:resize': resizeTerminal,
  'term:create': (id: string, cwd: string, cols: number, rows: number, provider?: ProviderId, shell?: string) => {
    const policy = provider ? resolveEffectiveExecutionPolicy(provider, data.settings) : undefined;
    const bin = provider && (resolveBinary(provider, effectiveBinaries(data.settings)) ?? (policy?.dockerized ? provider : undefined));
    if (provider && !bin) {
      return { mode: 'missing' };
    }
    const security = policy && provider
      ? {
          accessMode: policy.accessMode,
          dockerized: policy.dockerized,
          dockerSettings: data.settings.agentSecurity?.docker,
          dataDir: root,
          provider,
        }
      : undefined;
    let command: { bin: string; args: string[]; env?: NodeJS.ProcessEnv; onExit?: (code: number | null) => void } | undefined =
      bin ? terminalCommand(bin, cwd, security) : undefined;
    if (command && provider === 'antigravity') {
      if (policy?.dockerized) {
        syncAntigravityDockerToken(policy.accessMode, root, 'before');
        command = {
          ...command,
          onExit: () => syncAntigravityDockerToken(policy.accessMode, root, 'after'),
        };
      } else if (id.startsWith('usage-probe-') && hasAntigravityFileToken()) {
        // PTY-Usage-Fallback auf dem Host darf das dateibasierte Docker-Token nicht durch Keyring-Refresh löschen.
        command = {
          ...command,
          env: { ...command.env, AGY_CLI_FORCE_FILE_TOKEN_STORAGE: '1' },
        };
      }
    }
    return createTerminal(terminal, id, cwd, cols, rows, root, command, shell);
  },
  'cli:install-plan': (provider: ProviderId) => hostInstallPlan(provider, data.settings.binaries),
  'cli:install': (provider: ProviderId) =>
    installOnHost(provider, data.settings.binaries, (text) => event('cli:install-progress', { provider, text })),
  'sandbox:status': async (provider?: SandboxProvider) => {
    if (provider) {
      return sandboxStatus(root, provider);
    }
    const entries = await Promise.all(
      SANDBOX_PROVIDERS.map(async (pid) => [pid, await sandboxStatus(root, pid)] as const),
    );
    return Object.fromEntries(entries);
  },
  'sandbox:install': (provider: SandboxProvider) =>
    installSandbox(root, provider, data.settings.binaries, (text) => event('sandbox:progress', { provider, text })),
  'sandbox:remove': (provider: SandboxProvider) => removeSandbox(root, provider),
  'sandbox:terminal': async (idOrProvider: string, provider?: SandboxProvider, cols = 100, rows = 30) => {
    const isSingleArg = !provider && (SANDBOX_PROVIDERS as readonly string[]).includes(idOrProvider);
    const targetProvider = (isSingleArg ? idOrProvider : provider) as SandboxProvider;
    const termId = isSingleArg ? `sandbox-${targetProvider}-${Date.now()}` : idOrProvider;
    const status = await sandboxStatus(root, targetProvider);
    if (!status.bin) return { mode: 'missing' };
    return createTerminal(terminal, termId, status.home, cols, rows, root, terminalCommand(status.bin, status.home));
  },
  'docker:status': (image?: string) => dockerStatus(image ?? data.settings.agentSecurity?.docker?.image),
  'docker:auth-status': async (provider?: ProviderId) => {
    const providers: readonly ProviderId[] = provider ? [provider] : DOCKERIZABLE_PROVIDERS;
    const entries = await Promise.all(
      providers.map(async (pid) => {
        const policy = resolveEffectiveExecutionPolicy(pid, data.settings);
        const status = await dockerProviderAuthStatus(pid, {
          accessMode: policy.accessMode,
          dataDir: root,
          hostBin: resolveBinary(pid, data.settings.binaries),
        });
        return [pid, status] as const;
      }),
    );
    return Object.fromEntries(entries);
  },
  'docker:build-image': (image?: string) =>
    buildDockerImage(root, image ?? data.settings.agentSecurity?.docker?.image, (text) =>
      event('docker:progress', { target: 'image', text }),
    ),
  'docker:install': (provider: SandboxProvider, image?: string) =>
    installDockerProvider(
      root,
      provider,
      image ?? data.settings.agentSecurity?.docker?.image,
      resolveBinary(provider, data.settings.binaries),
      (text) => event('docker:progress', { target: provider, text }),
    ),
  'docker:terminal': (
    idOrProvider: string,
    provider?: ProviderId,
    cols = 100,
    rows = 30,
    cwd?: string,
  ) => {
    const isSingleArg = !provider;
    const targetProvider = (isSingleArg ? idOrProvider : provider) as ProviderId;
    const termId = isSingleArg ? `docker-${targetProvider}-${Date.now()}` : idOrProvider;
    const policy = resolveEffectiveExecutionPolicy(targetProvider, data.settings);
    const workdir = cwd && existsSync(cwd) ? cwd : data.settings.defaultCwd || root;
    if (targetProvider === 'antigravity') {
      syncAntigravityDockerToken(policy.accessMode, root, 'before');
    }
    const launch = dockerCommand(['/bin/bash'], {
      cwd: workdir,
      tty: true,
      accessMode: policy.accessMode,
      dockerSettings: data.settings.agentSecurity?.docker,
      dataDir: root,
      provider: targetProvider,
    });
    const onExit =
      targetProvider === 'antigravity'
        ? () => syncAntigravityDockerToken(policy.accessMode, root, 'after')
        : undefined;
    return createTerminal(terminal, termId, workdir, cols, rows, root, { bin: launch.cmd, args: launch.args, onExit });
  },
  'docker:login': (
    idOrProvider: string,
    provider?: ProviderId,
    cols = 100,
    rows = 30,
    cwd?: string,
  ) => {
    const isSingleArg = !provider;
    const targetProvider = (isSingleArg ? idOrProvider : provider) as ProviderId;
    const termId = isSingleArg ? `docker-login-${targetProvider}-${Date.now()}` : idOrProvider;
    const policy = resolveEffectiveExecutionPolicy(targetProvider, data.settings);
    const workdir = cwd && existsSync(cwd) ? cwd : data.settings.defaultCwd || root;
    const baseCommand = dockerLoginCommand(targetProvider, {
      accessMode: policy.accessMode,
      dataDir: root,
      cwd: workdir,
      dockerSettings: data.settings.agentSecurity?.docker,
      hostBin: resolveBinary(targetProvider, data.settings.binaries),
    });
    const command =
      targetProvider === 'antigravity'
        ? {
            ...baseCommand,
            onExit: () => syncAntigravityDockerToken(policy.accessMode, root, 'after'),
          }
        : baseCommand;
    return createTerminal(terminal, termId, workdir, cols, rows, root, command);
  },
  'codeart:tools': (cwd: string) => listCodeArtTools(cwd),
  'codeart:delete-tool': (cwd: string, name: string) => deleteCodeArtTool(cwd, name),
  'cli:exec': (id: ProviderId, args: string[], cwd?: string) => {
    const bin = resolveBinary(id, effectiveBinaries(data.settings));
    if (!bin) {
      return { ok: false, code: null, stdout: '', stderr: `${PROVIDERS[id]?.bin ?? id} nicht gefunden` };
    }
    const extraEnv =
      id === 'antigravity' && args[0] !== 'login' && args[0] !== 'logout' && hasAntigravityFileToken()
        ? { AGY_CLI_FORCE_FILE_TOKEN_STORAGE: '1' }
        : undefined;
    return execCli(bin, args, cwd && existsSync(cwd) ? cwd : undefined, 120_000, extraEnv);
  },
  'fs:files': async (cwd: string, query: string) => {
    const files = (await search.files(cwd, query)).files;
    return files.map((abs) => relative(cwd, abs).replace(/\\/g, '/'));
  },
  'fs:slash': slashCommands,
  'fs:basename': (p: string) => basename(p),
  'fs:list': async (dir: string): Promise<FsEntry[]> => {
    try {
      const entries = await fsp.readdir(dir, { withFileTypes: true });
      return entries
        .filter((d) => d.name !== '.git')
        .map((d) => ({ name: d.name, isDir: d.isDirectory() }))
        .sort((a, b) => Number(b.isDir) - Number(a.isDir) || a.name.localeCompare(b.name));
    } catch {
      return [];
    }
  },
  'fs:read': async (file: string) => {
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
    } catch {
      return { text: '', binary: false, truncated: false };
    }
  },
  'workspace:zip': (cwd: string, options?: SandboxZipOptions) => createSandboxZip(cwd, options ?? {}),
  'workspace:zip:list': (cwd: string) => listSandboxExports(cwd),
  'remote:status': () => remoteHost.status(),
  'remote:approve': (requestId: string) => remoteHost.approvePair(requestId),
  'remote:deny': (requestId: string) => remoteHost.denyPair(requestId),
  'remote:revoke': (deviceId: string) => remoteHost.revokeDevice(deviceId),
  'remote:regenerate-code': () => remoteHost.regenerateCode(),
  'remote:set-password': (password: string | null) => remoteHost.setPassword(password),
  'remote:push-state': (snapshot: RemoteSnapshot) => {
    remoteHost.pushState(snapshot);
  },
  'chat:compact': (session: ChatSession, lang?: string) => compactSession(session, lang),
  'py:status': () => pyStatus(root, requirementsFile()),
  'py:setup': async () => {
    try {
      const status = await setupPyEnv(root, requirementsFile(), (line) => event('py:log', { line }));
      return { ok: true, status };
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err);
      event('py:log', { line: message });
      return { ok: false, error: message };
    }
  },
  'models:list': () => listModels(),
  'models:search': (query: string, filter?: string) => searchHfModels(query, filter),
  'models:info': (repo: string) => repoInfo(repo),
  'models:downloads': () => listDownloads(),
  'models:runtime': () => llamaCppAdapter.detect(),
  'models:loaded': () => scheduler.list(),
  'models:resources': () => runtimeResourcesSnapshot(),
  'models:download': startModelDownload,
  'models:pause': (id: string) => pauseDownload(id),
  'models:cancel': (id: string) => cancelDownload(id),
  'models:import': async (path: string) => {
    const record = await importLocal(path);
    putModel(record);
    event('models:registry', null);
    return record;
  },
  'models:remove': async (id: string) => {
    if (scheduler.isBusy(id)) {
      throw new Error('Modell wird gerade verwendet. Zuerst den Chat stoppen.');
    }
    await scheduler.unload(id);
    const rec = removeModel(id);
    if (rec) {
      deleteFiles(rec);
      event('models:registry', null);
    }
    return Boolean(rec);
  },
  'models:delete': async (id: string) => {
    if (scheduler.isBusy(id)) {
      throw new Error('Modell wird gerade verwendet. Zuerst den Chat stoppen.');
    }
    await scheduler.unload(id);
    const rec = removeModel(id);
    if (rec) {
      deleteFiles(rec);
      event('models:registry', null);
    }
    return { deleted: Boolean(rec) };
  },
  'models:forget': async (id: string) => {
    if (scheduler.isBusy(id)) {
      throw new Error('Modell wird gerade verwendet. Zuerst den Chat stoppen.');
    }
    await scheduler.unload(id);
    removeModel(id);
    event('models:registry', null);
  },
  'models:config': (id: string, loadCfg: ModelRecord['load']) => patchModel(id, { load: loadCfg }),
  'models:load': async (id: string, priority = 0) => {
    const record = getModel(id);
    if (!record) throw new Error(`Modell nicht gefunden: ${id}`);
    const lease = await scheduler.acquire(record, priority);
    lease.release();
    return true;
  },
  'models:unload': (id: string) => scheduler.unload(id),
  'models:image': (runId: string, id: string, params: ImageParams) => runLocalImage({ runId, modelId: id, params }),
  'models:chat': (runId: string, id: string, messages: ChatMessage[]) => {
    const out = (ev: unknown) => event('models:chat-event', { runId, event: ev });
    void runLocalChat({ runId, modelId: id, messages, onDelta: (delta) => out({ type: 'text', delta }) }).then((r) =>
      out({ type: 'done', ok: r.ok, code: r.ok ? 0 : undefined, error: r.error }),
    );
  },
  'models:chat-cancel': (runId: string) => cancelLocalChat(runId),
  'update:setChannel': (channel: UpdateChannel) => {
    currentUpdateChannel = channel;
    data = { ...data, settings: { ...data.settings, updateChannel: channel } };
    updater.resetChannel();
    return { channel };
  },
  'update:check': (channel?: UpdateChannel) => {
    if (channel && channel !== data.settings.updateChannel) {
      currentUpdateChannel = channel;
      data = { ...data, settings: { ...data.settings, updateChannel: channel } };
      updater.resetChannel();
    }
    return updater.check();
  },
  'update:download': () => updater.download(),
  'update:install': (lang?: string) => updater.install(lang ?? data.settings.language),
  'updater:check': (channel?: UpdateChannel) => {
    if (channel && channel !== data.settings.updateChannel) {
      currentUpdateChannel = channel;
      data = { ...data, settings: { ...data.settings, updateChannel: channel } };
      updater.resetChannel();
    }
    return updater.check();
  },
  'updater:download': () => updater.download(),
  'updater:install': (lang?: string) => updater.install(lang ?? data.settings.language),
  'image:preview': async (path: string) => {
    const ext = basename(path).split('.').pop()?.toLowerCase();
    if (!ext || !['png', 'gif', 'jpeg', 'jpg', 'webp', 'bmp', 'ico'].includes(ext)) {
      throw new Error('Bildformat wird nicht unterstützt');
    }
    const stat = await fsp.stat(path);
    if (!stat.isFile() || stat.size > 20_000_000) {
      throw new Error('Bild ist zu groß (max. 20 MB)');
    }
    const bytes = await readFile(path);
    const mime = ext === 'jpg' ? 'jpeg' : ext === 'ico' ? 'x-icon' : ext;
    return `data:image/${mime};base64,${bytes.toString('base64')}`;
  },
  'image:saveAs': async (src: string, dest: string) => {
    if (!ownImagePath(src) && !existsSync(src)) return false;
    await fsp.copyFile(src, dest);
    return true;
  },
};

const lines = createInterface({ input: process.stdin, crlfDelay: Infinity });
lines.on('line', (line) => {
  let frame: { id: number; channel: string; args: unknown[] };
  try {
    frame = JSON.parse(line);
  } catch {
    return;
  }
  const { id, channel, args } = frame;
  void (async () => {
    if (!Object.hasOwn(routes, channel) || !Array.isArray(args)) {
      throw new Error('Im Quorum-Service noch nicht verfügbar: ' + channel);
    }
    const handler = routes[channel as keyof typeof routes] as (...args: unknown[]) => unknown;
    const result = await handler(...args);
    send({ id, result: result ?? null });
  })().catch((error) => send({ id, error: String(error) }));
});
lines.on('close', () => {
  shuttingDown = true;
  stopInboxWatcher();
  cancelAllChatModeling();
  cancelAll();
  host.dispose();
  killAllTerminals();
  const forceExit = setTimeout(() => process.exit(0), 1500);
  forceExit.unref();
  void Promise.allSettled([shutdownOllama(), scheduler.shutdown(), remoteHost.dispose()]).finally(() =>
    process.exit(0),
  );
});
