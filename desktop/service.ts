// Backend RPC service bridging Quorum GPUI with Node provider runners, terminal PTYs and Remote Host.
import { createInterface } from 'node:readline';
import { createWriteStream } from 'node:fs';
import { mkdir, readFile } from 'node:fs/promises';
import { spawn } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { basename, dirname, join } from 'node:path';
import { homedir } from 'node:os';
import { Readable } from 'node:stream';
import { pipeline } from 'node:stream/promises';
import { ChatHostManager } from '../electron/chat-host/manager';
import { dataDir, defaults, load, syncHardwareAcceleration } from '../electron/store';
import { execCli, providerStatus, resolveAntigravityOptions, resolveBinary } from '../electron/providers/detect';
import { adoptUserPath } from '../electron/user-path';
import { terminalCommand } from '../electron/providers/sandbox';
import { installSandbox, removeSandbox, sandboxStatus } from '../electron/providers/sandbox-install';
import { hostInstallPlan, installOnHost } from '../electron/providers/host-install';
import { effectiveBinaries, type SandboxProvider } from '../shared/sandbox';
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
import { DocumentService } from '../core/ide/documents';
import { createSandboxZip, listSandboxExports, type SandboxZipOptions } from '../core/ide/sandbox-zip';
import { WorkspaceSearch } from '../core/ide/search';
import { gitDiff, gitStatus } from '../electron/git';
import { listImportable, loadImportable } from '../electron/importer';
import { scanUsage } from '../electron/usage';
import { chatMode } from '../shared/chat-modes';
import {
  compactionSummary,
  estimateTokens,
  planCompaction,
  transcript,
  type ContextLang,
} from '../shared/chat-context';
import { isNewerVersion } from '../shared/updater-version';
import type { Attachment, ChatSession, Message, Persisted, ProviderId, RunRequest, UpdateChannel } from '../shared/types';
import { createTerminal, killAllTerminals, killTerminal, listShells, resizeTerminal, writeTerminal } from '../electron/terminal';
import { slashCommands } from '../core/ide/composer-files';
import { openThreeDRoutes } from '../electron/3d/routes';
import { openWorkflowRoutes } from '../electron/workflows/routes';
import { RemoteHost } from '../electron/remote/server';
import type { RemoteSnapshot } from '../shared/remote';
import { pyStatus, setupPyEnv } from '../electron/runtimes/pyenv';
import { deleteFiles, repoInfo, search as searchHfModels, startDownload } from '../electron/models/manager';
import { listModels, putModel, removeModel } from '../electron/models/registry';

const assets = process.argv[2];
if (!assets) throw new Error('Quorum resource directory required');
const root = dataDir();
let data = defaults();
adoptUserPath();
const host = new ChatHostManager(root, join(assets, 'native/bin', 'quorum-chat-host' + (process.platform === 'win32' ? '.exe' : '')), join(assets, 'dist-electron/chat-worker.js'));
const keys = new Map<string, string>();
const keyFor = async (id: string) => keys.get(id) ?? process.env['QUORUM_API_KEY_' + id.toUpperCase().replace(/[^A-Z0-9]/g, '_')];
configureApi(() => data.settings.apiConnections ?? [], keyFor);
configureAcp(() => data.settings.acpAgents ?? []);
setOllamaSettings(() => data.settings.ollama ?? {});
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
const event = (channel: string, payload?: unknown) => { send({ channel, payload: payload ?? null }); };
const terminal = { isDestroyed: () => false, send: event };
const documents = new DocumentService();
const search = new WorkspaceSearch();
const keyUpdate = (id: string, key: string) => {
  if (!/^[\w-]{1,100}$/.test(id)) throw new Error('Ungültige Verbindungs-ID');
  if (key) keys.set(id, key); else keys.delete(id);
  return { persistent: false };
};
function containsPromptSection(haystack: string, needle: string): boolean {
  if (haystack === needle) return true;
  if (haystack.startsWith(needle) && haystack.slice(needle.length).startsWith('\n\n')) return true;
  if (haystack.endsWith(needle) && haystack.slice(0, haystack.length - needle.length).endsWith('\n\n')) return true;
  return haystack.includes(`\n\n${needle}\n\n`);
}

function composeSystemPrompt(
  globalPrompt?: string,
  providerPrompt?: string,
  chatPrompt?: string,
): string | undefined {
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
  if (!request.cwd || chatMode(request.options) === 'text') {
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
    const connection = data.settings.apiConnections?.find((c) => c.enabled && request.options.model?.startsWith(c.id + '::'));
    const key = connection && await keyFor(connection.id);
    if (connection && key) apiKeys[connection.id] = key;
  }
  if (request.provider === 'antigravity') {
    request = { ...request, options: resolveAntigravityOptions(request.options) };
  }
  await host.launch(request, { dataRoot: root, pythonRoot: join(assets, 'python'), settings: data.settings, apiKeys });
  event('chat:changed');
}
const workflows = openWorkflowRoutes(event, () => effectiveBinaries(data.settings));
const threed = openThreeDRoutes(event, () => effectiveBinaries(data.settings));
const remoteHost = new RemoteHost({
  onStatus: (status) => event('remote:status', status),
  onCommand: (command) => event('remote:command', command),
  onTrustedDevicesChange: (trustedDevices) => {
    data = { ...data, settings: { ...data.settings, remote: { ...data.settings.remote, trustedDevices } } };
  },
  onRelayCodeGenerated: (relayCode) => {
    data = { ...data, settings: { ...data.settings, remote: { ...data.settings.remote, relayCode } } };
  },
  onPasswordHashChange: (passwordHash) => {
    data = { ...data, settings: { ...data.settings, remote: { ...data.settings.remote, passwordHash } } };
  },
});
interface GithubReleaseAsset {
  name: string;
  browser_download_url: string;
  size: number;
}
interface GithubRelease {
  tag_name: string;
  html_url: string;
  body?: string;
  draft?: boolean;
  assets?: GithubReleaseAsset[];
}

const RELEASES_API = 'https://api.github.com/repos/ezTxmMC/quorum/releases?per_page=25';
let currentUpdateChannel: UpdateChannel = 'release';
let latestReleaseInfo: {
  version: string;
  notes: string;
  htmlUrl: string;
  asset?: GithubReleaseAsset;
  downloadedPath?: string;
} | null = null;

async function readCurrentVersion(): Promise<string> {
  try {
    const pkg = JSON.parse(await readFile(join(assets, 'package.json'), 'utf8')) as { version?: string };
    return pkg.version ?? '1.0.0';
  } catch {
    return '1.0.0';
  }
}

function pickReleaseAsset(list: GithubReleaseAsset[] | undefined): GithubReleaseAsset | undefined {
  if (!list?.length) return undefined;
  const plat = process.platform;
  if (plat === 'linux') {
    return list.find((a) => !/^quorum-cli-/i.test(a.name) && /^quorum-.*linux.*\.tar\.gz$/i.test(a.name))
      ?? list.find((a) => /\.AppImage$/i.test(a.name))
      ?? list.find((a) => /\.deb$/i.test(a.name));
  }
  if (plat === 'win32') {
    return list.find((a) => !/^quorum-cli-/i.test(a.name) && /^quorum-.*windows.*\.zip$/i.test(a.name))
      ?? list.find((a) => /\.exe$/i.test(a.name));
  }
  if (plat === 'darwin') {
    return list.find((a) => !/^quorum-cli-/i.test(a.name) && /^quorum-.*macos.*\.(dmg|tar\.gz|zip)$/i.test(a.name));
  }
  return undefined;
}

async function checkUpdates(): Promise<Record<string, unknown>> {
  const current = await readCurrentVersion();
  const channel = (data.settings.updateChannel ?? currentUpdateChannel) as UpdateChannel;
  const res = await fetch(RELEASES_API, {
    headers: { Accept: 'application/vnd.github+json', 'User-Agent': 'Quorum-Desktop' },
  });
  if (!res.ok) {
    throw new Error(`GitHub-API Fehler (${res.status})`);
  }
  const releases = (await res.json()) as GithubRelease[];
  const candidate = releases.find((r) => !r.draft && isNewerVersion(r.tag_name, current, channel));
  if (!candidate) {
    latestReleaseInfo = null;
    const payload = { status: 'up-to-date', latestVersion: current };
    event('update:status', payload);
    return payload;
  }
  const asset = pickReleaseAsset(candidate.assets);
  const notes = (candidate.body ?? '').slice(0, 4000);
  latestReleaseInfo = { version: candidate.tag_name, notes, htmlUrl: candidate.html_url, asset };
  const payload = { status: 'available', latestVersion: candidate.tag_name, notes };
  event('update:status', payload);
  return payload;
}

async function downloadLatestUpdate(): Promise<Record<string, unknown>> {
  if (!latestReleaseInfo) {
    await checkUpdates();
  }
  if (!latestReleaseInfo) {
    return { status: 'up-to-date' };
  }
  if (!latestReleaseInfo.asset) {
    event('update:status', { status: 'ready', latestVersion: latestReleaseInfo.version, progress: { percent: 100 } });
    return { status: 'ready', latestVersion: latestReleaseInfo.version };
  }
  const updatesDir = join(root, 'updates');
  await mkdir(updatesDir, { recursive: true });
  const dest = join(updatesDir, basename(latestReleaseInfo.asset.name));
  const res = await fetch(latestReleaseInfo.asset.browser_download_url, {
    headers: { 'User-Agent': 'Quorum-Desktop' },
  });
  if (!res.ok || !res.body) {
    throw new Error(`Download fehlgeschlagen (${res.status})`);
  }
  const total = Number(res.headers.get('content-length')) || latestReleaseInfo.asset.size || 0;
  let received = 0;
  let lastPercent = -1;
  const reader = res.body.getReader();
  const out = createWriteStream(dest);
  const stream = new Readable({
    async read() {
      const { done, value } = await reader.read();
      if (done) {
        this.push(null);
        return;
      }
      received += value.byteLength;
      if (total > 0) {
        const pct = Math.min(100, Math.round((received / total) * 100));
        if (pct !== lastPercent) {
          lastPercent = pct;
          event('updater:progress', { percent: pct });
        }
      }
      this.push(Buffer.from(value));
    },
  });
  await pipeline(stream, out);
  latestReleaseInfo.downloadedPath = dest;
  const payload = { status: 'ready', latestVersion: latestReleaseInfo.version, progress: { percent: 100 } };
  event('update:status', payload);
  return payload;
}

function openExternalTarget(target: string): void {
  const cmd = process.platform === 'darwin' ? 'open' : process.platform === 'win32' ? 'cmd' : 'xdg-open';
  const args = process.platform === 'win32' ? ['/C', 'start', '', target] : [target];
  spawn(cmd, args, { detached: true, stdio: 'ignore' }).unref();
}

function compactSession(session: ChatSession, rawLang?: string): Record<string, unknown> {
  const lang: ContextLang = rawLang === 'en' ? 'en' : 'de';
  const plan = planCompaction(session.messages ?? [], 12_000);
  if (plan.head.length < 2) {
    return { note: lang === 'en' ? 'Not enough older messages to compact.' : 'Zu wenige ältere Nachrichten zum Kompaktieren.' };
  }
  const tokensBefore = estimateTokens(plan.head);
  const digest = transcript(plan.head, lang, 12_000);
  const summaryText = compactionSummary(digest.text, plan.head, lang);
  const summaryMessage: Message = {
    id: randomUUID(),
    role: 'assistant',
    provider: session.provider,
    blocks: [{ kind: 'text', text: summaryText }],
    createdAt: Date.now(),
    compaction: {
      messages: plan.head.length,
      tokensBefore,
      tokensAfter: estimateTokens([{ id: 's', role: 'assistant', blocks: [{ kind: 'text', text: summaryText }], createdAt: 0 }]),
    },
  };
  return { messages: [summaryMessage, ...plan.tail] };
}

const routes = {
  ...workflows,
  ...threed,
  'app:home': homedir, 'app:isPrimary': () => true, 'launch:take': () => null, 'quick:take': () => null,
  'store:seed': load,
  'store:adopt': (next: Partial<Persisted>) => {
    if (next?.settings) {
      data = { ...data, settings: next.settings };
      syncHardwareAcceleration(next.settings.hardwareAcceleration);
      remoteHost.configure(next.settings.remote);
    }
  },
  'store:ack': async (next: Partial<Persisted> & { completed?: { chatId: string; messageId: string; runId: string }[] }) => {
    if (next?.settings) {
      data = { ...data, settings: next.settings };
      syncHardwareAcceleration(next.settings.hardwareAcceleration);
      remoteHost.configure(next.settings.remote);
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
          messages: [{ id: entry.messageId, role: 'assistant', blocks: [], createdAt: 0, workerDone: true, workerRunId: entry.runId }],
        })),
      };
      await host.acknowledge(synthetic);
      return;
    }
    if (Array.isArray(next?.sessions)) {
      await host.acknowledge(next as Persisted);
    }
  },
  'provider:status': (id: ProviderId, force?: boolean) => providerStatus(id, effectiveBinaries(data.settings), force),
  'api:has-key': async (id: string) => !!await keyFor(id), 'api:key': keyUpdate, 'api:inspect': inspectApi, 'api:discover': discoverLocalServers,
  'ollama:manage': ollamaManagement,
  'ollama:action': ollamaModelAction,
  'ollama:pull': (model: string) => pullOllama(model, (state) => event('ollama:progress', state)),
  'ollama:pulls': ollamaPullList,
  'ollama:cancel-pull': cancelOllamaPull,
  'ollama:start': startOllama,
  'ollama:stop': stopOllama,
  'chat:jobs': () => host.discover(),
  'chat:process-status': async () => (await host.list()).filter((job) => !job.forgotten).map(({ snapshot: _snapshot, ...job }) => job),
  'chat:attach': (cursors: Record<string, number>) => host.attach(1, cursors, (batch) => event('hub:batch', batch)),
  'chat:forget': (id: string) => host.forgetChat(id), 'chat:stop-all': () => host.stopAll(),
  'chat:prepare': async () => { host.pauseStarts(); return (await host.active()).length; },
  'chat:resume-starts': () => host.resumeStarts(),
  'hub:run': launch, 'hub:cancel': (id: string) => host.cancel(id),
  'hub:inject': (id: string, text: string, attachments?: Attachment[]) => host.inject(id, text, attachments),
  'import:list': listImportable, 'import:load': loadImportable,
  'git:status': gitStatus, 'git:diff': gitDiff, 'usage:scan': scanUsage,
  'term:shells': listShells, 'term:write': writeTerminal, 'term:kill': killTerminal, 'term:resize': resizeTerminal,
  'term:create': (id: string, cwd: string, cols: number, rows: number, provider?: ProviderId, shell?: string) => {
    const bin = provider && resolveBinary(provider, effectiveBinaries(data.settings));
    if (provider && !bin) return { mode: 'missing' };
    return createTerminal(terminal, id, cwd, cols, rows, root, bin ? terminalCommand(bin, cwd) : undefined, shell);
  },
  'cli:install-plan': (provider: ProviderId) => hostInstallPlan(provider, data.settings.binaries),
  'cli:install': (provider: ProviderId) => installOnHost(provider, data.settings.binaries, (text) => event('cli:install-progress', { provider, text })),
  'sandbox:status': (provider: SandboxProvider) => sandboxStatus(root, provider),
  'sandbox:install': (provider: SandboxProvider) => installSandbox(root, provider, data.settings.binaries, (text) => event('sandbox:progress', { provider, text })),
  'sandbox:remove': (provider: SandboxProvider) => removeSandbox(root, provider),
  'sandbox:terminal': async (id: string, provider: SandboxProvider, cols: number, rows: number) => {
    const status = await sandboxStatus(root, provider);
    if (!status.bin) return { mode: 'missing' };
    return createTerminal(terminal, id, status.home, cols, rows, root, terminalCommand(status.bin, status.home));
  },
  'cli:exec': (id: ProviderId, args: string[], cwd?: string) => {
    const bin = resolveBinary(id, effectiveBinaries(data.settings));
    if (!bin) throw new Error('CLI fehlt');
    return execCli(bin, args, cwd);
  },
  'fs:files': async (cwd: string, query: string) => (await search.files(cwd, query)).files, 'fs:slash': slashCommands,
  'fs:list': async (dir: string) => (await documents.list(dir)).map((e) => ({ name: e.name, isDir: e.isDirectory })),
  'fs:read': async (path: string) => ({ text: (await documents.read(dirname(path), path)).text, binary: false, truncated: false }),
  'workspace:zip': (cwd: string, options?: SandboxZipOptions) => createSandboxZip(cwd, options ?? {}),
  'workspace:zip:list': (cwd: string) => listSandboxExports(cwd),
  'remote:status': () => remoteHost.status(),
  'remote:approve': (requestId: string) => remoteHost.approvePair(requestId),
  'remote:deny': (requestId: string) => remoteHost.denyPair(requestId),
  'remote:revoke': (deviceId: string) => remoteHost.revokeDevice(deviceId),
  'remote:regenerate-code': () => remoteHost.regenerateCode(),
  'remote:set-password': (password: string | null) => remoteHost.setPassword(password),
  'remote:push-state': (snapshot: RemoteSnapshot) => { remoteHost.pushState(snapshot); },
  'chat:compact': (session: ChatSession, lang?: string) => compactSession(session, lang),
  'py:status': () => pyStatus(root, join(assets, 'python/requirements.txt')),
  'py:setup': () => setupPyEnv(root, join(assets, 'python/requirements.txt'), (line) => event('py:log', { line })),
  'models:list': () => listModels(),
  'models:search': (query: string) => searchHfModels(query),
  'models:download': async (opts: { repoId?: string }) => {
    const repoId = opts?.repoId?.trim();
    if (!repoId) throw new Error('Repo-ID fehlt');
    const info = await repoInfo(repoId);
    const gguf = info.files.filter((f) => f.path.toLowerCase().endsWith('.gguf'));
    const chosen = gguf.length
      ? [(gguf.find((f) => /q4_k_m/i.test(f.path)) ?? gguf[0]).path]
      : info.files.slice(0, 8).map((f) => f.path);
    const rec = await startDownload(info, chosen, (st) => event('models:progress', st));
    if (rec) putModel(rec);
    return rec ?? null;
  },
  'models:delete': (id: string) => {
    const rec = removeModel(id);
    if (rec) deleteFiles(rec);
    return { deleted: Boolean(rec) };
  },
  'update:setChannel': (channel: UpdateChannel) => {
    currentUpdateChannel = channel;
    data = { ...data, settings: { ...data.settings, updateChannel: channel } };
    latestReleaseInfo = null;
    return { channel };
  },
  'update:check': () => checkUpdates(),
  'update:download': () => downloadLatestUpdate(),
  'update:install': () => {
    const target = latestReleaseInfo?.downloadedPath ?? latestReleaseInfo?.htmlUrl ?? 'https://github.com/ezTxmMC/quorum/releases';
    openExternalTarget(target);
    return {
      openedUrl: target,
      message: latestReleaseInfo?.downloadedPath
        ? `Update-Paket geöffnet: ${basename(latestReleaseInfo.downloadedPath)}`
        : 'GitHub-Release im Browser geöffnet.',
    };
  },
  'image:preview': async (path: string) => {
    const ext = basename(path).split('.').pop()?.toLowerCase();
    if (!ext || !['png', 'gif', 'jpeg', 'jpg', 'webp'].includes(ext)) throw new Error('Bildformat wird nicht unterstützt');
    const bytes = await readFile(path);
    return 'data:image/' + (ext === 'jpg' ? 'jpeg' : ext) + ';base64,' + bytes.toString('base64');
  },
};

const lines = createInterface({ input: process.stdin, crlfDelay: Infinity });
lines.on('line', (line) => {
  let frame: { id: number; channel: string; args: unknown[] };
  try { frame = JSON.parse(line); } catch { return; }
  const { id, channel, args } = frame;
  void (async () => {
    if (!Object.hasOwn(routes, channel) || !Array.isArray(args)) throw new Error('Im Quorum-Service noch nicht verfügbar: ' + channel);
    const handler = routes[channel as keyof typeof routes] as (...args: unknown[]) => unknown;
    const result = await handler(...args);
    send({ id, result: result ?? null });
  })().catch((error) => send({ id, error: String(error) }));
});
lines.on('close', () => {
  shuttingDown = true;
  host.dispose();
  killAllTerminals();
  const forceExit = setTimeout(() => process.exit(0), 1500);
  forceExit.unref();
  void Promise.allSettled([shutdownOllama(), remoteHost.dispose()]).finally(() => process.exit(0));
});
