import { execFile, execFileSync, spawn } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { chmodSync, copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, realpathSync, rmSync, statSync, utimesSync, writeFileSync } from 'node:fs';
import { arch, cpus, freemem, homedir, hostname, loadavg, platform, release, tmpdir, totalmem, uptime } from 'node:os';
import { basename, delimiter, dirname, isAbsolute, join, relative, resolve } from 'node:path';
import {
  DEFAULT_DOCKER_IMAGE,
  type AgentAccessMode,
  type DockerAgentSettings,
  type DockerProviderAuthStatus,
  type DockerStatus,
} from '../../shared/agent-security.ts';
import { PROVIDERS } from '../../shared/catalog.ts';
import { CLI_PACKAGES, npmInstallArgs } from '../../shared/cli-packages.ts';
import type { SandboxProvider, SandboxResult } from '../../shared/sandbox.ts';
import type { ProviderId } from '../../shared/types';

const DOCKER_HOMES_DIR = 'docker-homes';
const ANTIGRAVITY_CLI_SUBDIR = join('.gemini', 'antigravity-cli');
const ANTIGRAVITY_PRIMARY_TOKEN = 'antigravity-oauth-token-unified';
const ANTIGRAVITY_SESSION_MARKER = 'antigravity-oauth-token-unified-session';
const DOCKER_BUILD_DIR = 'docker';
const INSTALL_TIMEOUT_MS = 15 * 60_000;
const BUILD_TIMEOUT_MS = 15 * 60_000;

const SAFE_IMAGE_PATTERN = /^[a-zA-Z0-9][a-zA-Z0-9._:/-]{0,127}$/;
const SAFE_LIMIT_PATTERN = /^[0-9]+(?:\.[0-9]+)?[bkmgBKMG]?$/;
const PASSED_CONTAINER_ENV =
  /^(LANG|LANGUAGE|LC_[A-Z_]+|TERM|COLORTERM|TZ|NO_COLOR|FORCE_COLOR|PYTHONIOENCODING|PYTHONUTF8|KIMI_MODEL_THINKING_EFFORT|(HTTPS?|ALL|NO)_PROXY|(https?|all|no)_proxy|ANTHROPIC_API_KEY|OPENAI_API_KEY|GEMINI_API_KEY|MOONSHOT_API_KEY|OPENCODE_.*)$/;

/** Host-spezifische Socket- und Eltern-Session-Variablen, die im Container ins Leere zeigen würden. */
const HOST_ONLY_CONTAINER_ENV =
  /^(PATH|HOME|DBUS_SESSION_BUS_ADDRESS|DBUS_SYSTEM_BUS_ADDRESS|XDG_RUNTIME_DIR|DISPLAY|WAYLAND_DISPLAY|XAUTHORITY|SSH_AUTH_SOCK|GNOME_KEYRING_CONTROL|GNOME_KEYRING_PID|ANTIGRAVITY_LS_ADDRESS|ANTIGRAVITY_CSRF_TOKEN|ANTIGRAVITY_LS_VERSION|ANTIGRAVITY_CONVERSATION_ID|ANTIGRAVITY_ROOT_CONVERSATION_ID|ANTIGRAVITY_TRAJECTORY_ID|ANTIGRAVITY_AGENTAPI_EXE|ANTIGRAVITY_AGENT|ANTIGRAVITY_PROJECT_ID|ANTIGRAVITY_SOURCE_METADATA)$/;

/** Host-Telemetrie-Dateien, die im Modus `container-host-info` schreibgeschützt eingeblendet werden dürfen. */
const SAFE_HOST_INFO_MOUNTS: readonly { host: string; container: string }[] = [
  { host: '/etc/os-release', container: '/host-info/os-release' },
  { host: '/proc/cpuinfo', container: '/host-info/cpuinfo' },
  { host: '/proc/meminfo', container: '/host-info/meminfo' },
  { host: '/proc/loadavg', container: '/host-info/loadavg' },
  { host: '/proc/uptime', container: '/host-info/uptime' },
  { host: '/proc/version', container: '/host-info/version' },
  { host: '/sys/class/dmi/id/product_name', container: '/host-info/product_name' },
  { host: '/sys/class/thermal', container: '/host-info/thermal' },
];

/** Bekannte Rootless-/Desktop-Docker- & Podman-Sockets im User-Home (werden bei `user-restricted` maskiert). */
export const USER_CONTAINER_SOCKETS = [
  '.docker/desktop/docker.sock',
  '.docker/run/docker.sock',
  '.colima/default/docker.sock',
  '.orbstack/run/docker.sock',
  '.rd/docker.sock',
  '.local/share/containers/podman/machine/podman.sock',
];

/** System-/Laufzeitpfade, die beim Einblenden von Home-Symlinks niemals gemountet werden dürfen. */
const FORBIDDEN_HOME_SYMLINK_ROOTS = [
  '/etc',
  '/var',
  '/run',
  '/proc',
  '/sys',
  '/dev',
  '/boot',
  '/root',
  '/usr',
  '/bin',
  '/sbin',
  '/lib',
  '/lib32',
  '/lib64',
  '/opt',
  '/nix',
  '/tmp',
];

const CONTAINER_BUILTIN_BINS = new Set(['node', 'npm', 'npx', 'python3', 'python', 'bash', 'sh', 'git', 'rg', 'jq', 'curl']);

export const AGENT_DOCKERFILE = `# Quorum Agent Runtime Image
FROM node:22-bookworm-slim

ENV DEBIAN_FRONTEND=noninteractive \\
    HOME=/home/quorum \\
    NPM_CONFIG_PREFIX=/home/quorum/.npm-global \\
    NPM_CONFIG_UPDATE_NOTIFIER=false \\
    PATH=/home/quorum/.npm-global/bin:/home/quorum/.local/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin

RUN apt-get update && apt-get install -y --no-install-recommends \\
    bash \\
    ca-certificates \\
    curl \\
    git \\
    jq \\
    procps \\
    python3 \\
    python3-venv \\
    ripgrep \\
  && rm -rf /var/lib/apt/lists/* \\
  && mkdir -p /home/quorum/.npm-global /home/quorum/.local/bin /workspace /host-info \\
  && chmod 1777 /home/quorum /home/quorum/.npm-global /home/quorum/.local /home/quorum/.local/bin /workspace

WORKDIR /workspace
`;

export interface DockerCommandOptions {
  cwd?: string;
  env?: NodeJS.ProcessEnv;
  share?: string[];
  expose?: string[];
  tty?: boolean;
  accessMode: AgentAccessMode;
  dockerSettings?: DockerAgentSettings;
  dataDir?: string;
  provider?: ProviderId;
  runId?: string;
  /** Aufrufer registriert Cleanup-Callbacks (z. B. temporäre Host-Info-JSON). */
  cleanupCallbacks?: (() => void)[];
}

export interface DockerLaunch {
  cmd: string;
  args: string[];
  env: NodeJS.ProcessEnv;
  cwd?: string;
  containerName?: string;
}

export function findDocker(): string | undefined {
  const names = process.platform === 'win32' ? ['docker.exe', 'docker.cmd'] : ['docker'];
  const dirs = [
    ...(process.env.PATH ?? '').split(delimiter),
    '/usr/bin',
    '/usr/local/bin',
    '/opt/homebrew/bin',
    '/bin',
  ];
  for (const dir of dirs) {
    if (!dir) continue;
    for (const name of names) {
      const candidate = join(dir, name);
      if (existsSync(candidate)) {
        return candidate;
      }
    }
  }
  return undefined;
}

export function sanitizeDockerImage(image?: string): string {
  const trimmed = (image ?? '').trim() || DEFAULT_DOCKER_IMAGE;
  if (!SAFE_IMAGE_PATTERN.test(trimmed) || trimmed.startsWith('-')) {
    throw new Error(`Ungültiger Docker-Image-Name: „${trimmed}“`);
  }
  return trimmed;
}

export function containerNameForRun(runId?: string): string | undefined {
  if (!runId) return undefined;
  const clean = runId.replace(/[^a-zA-Z0-9_.-]/g, '').slice(0, 48);
  return clean ? `quorum-agent-${clean}` : undefined;
}

export function dockerHomeDir(dataDir: string, provider: string): string {
  const safe = provider.replace(/[^a-z0-9_-]/gi, '') || 'default';
  const dir = join(dataDir, DOCKER_HOMES_DIR, safe);
  mkdirSync(join(dir, '.npm-global', 'bin'), { recursive: true });
  mkdirSync(join(dir, '.local', 'bin'), { recursive: true });
  return dir;
}

export function dockerProviderBin(dataDir: string, provider: SandboxProvider): string | undefined {
  const home = join(dataDir, DOCKER_HOMES_DIR, provider);
  const name = PROVIDERS[provider].bin;
  return [join(home, '.npm-global', 'bin', name), join(home, '.local', 'bin', name)].find((candidate) =>
    existsSync(candidate),
  );
}

function execDocker(args: string[], timeout = 10_000): Promise<{ ok: boolean; stdout: string; stderr: string }> {
  const bin = findDocker();
  if (!bin) {
    return Promise.resolve({ ok: false, stdout: '', stderr: 'Docker CLI nicht gefunden.' });
  }
  return new Promise((done) => {
    execFile(bin, args, { timeout, windowsHide: true, maxBuffer: 4 * 1024 * 1024 }, (err, stdout, stderr) => {
      done({ ok: !err, stdout: String(stdout), stderr: String(stderr) });
    });
  });
}

/** Prüft Docker-CLI, laufenden Daemon und ob das gewünschte Agenten-Image bereit ist. */
export async function dockerStatus(image?: string): Promise<DockerStatus> {
  let targetImage = DEFAULT_DOCKER_IMAGE;
  try {
    targetImage = sanitizeDockerImage(image);
  } catch (err) {
    return {
      supported: false,
      daemonRunning: false,
      image: image || DEFAULT_DOCKER_IMAGE,
      imageReady: false,
      reason: (err as Error).message,
    };
  }
  const bin = findDocker();
  if (!bin) {
    return {
      supported: false,
      daemonRunning: false,
      image: targetImage,
      imageReady: false,
      reason: 'Docker ist nicht installiert (docker nicht im PATH gefunden).',
    };
  }
  const info = await execDocker(['info', '--format', '{{.ServerVersion}}'], 8_000);
  if (!info.ok) {
    const detail = info.stderr.trim().split('\n')[0] || 'Docker-Daemon nicht erreichbar.';
    return {
      supported: true,
      daemonRunning: false,
      image: targetImage,
      imageReady: false,
      reason: `Docker-Daemon nicht erreichbar: ${detail}`,
    };
  }
  const inspect = await execDocker(['image', 'inspect', '--format', '{{.Id}}', targetImage], 8_000);
  return {
    supported: true,
    daemonRunning: true,
    version: info.stdout.trim() || undefined,
    image: targetImage,
    imageReady: inspect.ok,
    reason: inspect.ok ? undefined : `Image „${targetImage}“ ist noch nicht gebaut oder geladen.`,
  };
}

/** Baut das eingebettete Quorum-Agent-Docker-Image aus dem Dockerfile unter `<dataDir>/docker/`. */
export function buildDockerImage(
  dataDir: string,
  image: string | undefined,
  onLine: (text: string) => void,
): Promise<SandboxResult> {
  const bin = findDocker();
  if (!bin) {
    return Promise.resolve({ ok: false, error: 'Docker ist nicht installiert.' });
  }
  let targetImage: string;
  try {
    targetImage = sanitizeDockerImage(image);
  } catch (err) {
    return Promise.resolve({ ok: false, error: (err as Error).message });
  }
  const buildDir = join(dataDir, DOCKER_BUILD_DIR);
  mkdirSync(buildDir, { recursive: true });
  writeFileSync(join(buildDir, 'Dockerfile'), AGENT_DOCKERFILE, 'utf8');

  return new Promise((done) => {
    const child = spawn(bin, ['build', '-t', targetImage, buildDir], {
      cwd: buildDir,
      stdio: ['ignore', 'pipe', 'pipe'],
      windowsHide: true,
    });
    const timer = setTimeout(() => child.kill('SIGKILL'), BUILD_TIMEOUT_MS);
    const forward = (chunk: Buffer) => {
      for (const line of chunk.toString('utf8').split(/\r?\n/)) {
        if (line.trim()) {
          onLine(line);
        }
      }
    };
    child.stdout.on('data', forward);
    child.stderr.on('data', forward);
    child.on('error', (error) => {
      clearTimeout(timer);
      done({ ok: false, error: error.message });
    });
    child.on('close', (code) => {
      clearTimeout(timer);
      done(code === 0 ? { ok: true } : { ok: false, error: `docker build beendet mit Code ${code}` });
    });
  });
}

/** Installiert eine Anbieter-CLI im isolierten Docker-Home (`<dataDir>/docker-homes/<provider>`). */
export function installDockerProvider(
  dataDir: string,
  provider: SandboxProvider,
  image: string | undefined,
  hostBinPath: string | undefined,
  onLine: (text: string) => void,
): Promise<SandboxResult> {
  const bin = findDocker();
  if (!bin) {
    return Promise.resolve({ ok: false, error: 'Docker ist nicht installiert.' });
  }
  let targetImage: string;
  try {
    targetImage = sanitizeDockerImage(image);
  } catch (err) {
    return Promise.resolve({ ok: false, error: (err as Error).message });
  }
  const home = dockerHomeDir(dataDir, provider);
  const pkg = CLI_PACKAGES[provider];
  if (!pkg) {
    if (!hostBinPath || !existsSync(hostBinPath)) {
      return Promise.resolve({
        ok: false,
        error: `${PROVIDERS[provider].name} hat kein npm-Paket und wurde auf dem Host nicht gefunden.`,
      });
    }
    const target = join(home, '.local', 'bin', PROVIDERS[provider].bin);
    copyFileSync(realpathSync(hostBinPath), target);
    chmodSync(target, 0o755);
    return Promise.resolve({ ok: true });
  }

  const uid = typeof process.getuid === 'function' ? process.getuid() : 1000;
  const gid = typeof process.getgid === 'function' ? process.getgid() : 1000;
  const script = ['npm', ...npmInstallArgs(pkg.name)].join(' ');
  const args = [
    'run',
    '--rm',
    '--init',
    '--cap-drop=ALL',
    '--security-opt=no-new-privileges:true',
    '--pids-limit=256',
    ...(process.platform !== 'win32' ? ['--user', `${uid}:${gid}`] : []),
    '-v',
    `${home}:/home/quorum:rw`,
    '-e',
    'HOME=/home/quorum',
    '-e',
    'npm_config_prefix=/home/quorum/.npm-global',
    '-e',
    'npm_config_update_notifier=false',
    targetImage,
    '/bin/sh',
    '-c',
    script,
  ];
  return new Promise((done) => {
    const child = spawn(bin, args, { stdio: ['ignore', 'pipe', 'pipe'], windowsHide: true });
    const timer = setTimeout(() => child.kill('SIGKILL'), INSTALL_TIMEOUT_MS);
    const forward = (chunk: Buffer) => {
      for (const line of chunk.toString('utf8').split(/\r?\n/)) {
        if (line.trim()) onLine(line);
      }
    };
    child.stdout.on('data', forward);
    child.stderr.on('data', forward);
    child.on('error', (error) => {
      clearTimeout(timer);
      done({ ok: false, error: error.message });
    });
    child.on('close', (code) => {
      clearTimeout(timer);
      done(code === 0 ? { ok: true } : { ok: false, error: `Installation im Container beendet mit Code ${code}` });
    });
  });
}

function readOsPrettyName(): string {
  try {
    const raw = readFileSync('/etc/os-release', 'utf8');
    const match = /^PRETTY_NAME=(?:"([^"]+)"|(.+))$/m.exec(raw);
    return (match?.[1] ?? match?.[2] ?? `${platform()} ${release()}`).trim();
  } catch {
    return `${platform()} ${release()}`;
  }
}

function collectGpuSummary(): string[] {
  if (process.platform !== 'linux') return [];
  try {
    const out = execFileSync('lspci', [], { timeout: 2_000, encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] });
    return out
      .split('\n')
      .filter((line) => /\b(VGA|3D|Display)\b/i.test(line))
      .map((line) => line.replace(/^[0-9a-f:.]+\s+/i, '').trim())
      .slice(0, 8);
  } catch {
    return [];
  }
}

function collectDiskSummary(): { filesystem: string; type: string; size: string; used: string; avail: string; mount: string }[] {
  if (process.platform === 'win32') return [];
  try {
    const out = execFileSync('df', ['-h', '-T'], { timeout: 2_000, encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] });
    return out
      .split('\n')
      .slice(1)
      .map((line) => line.trim().split(/\s+/))
      .filter((cols) => cols.length >= 7 && !/^(tmpfs|devtmpfs|squashfs|overlay|efivarfs)$/i.test(cols[1]))
      .slice(0, 12)
      .map((cols) => ({
        filesystem: cols[0],
        type: cols[1],
        size: cols[2],
        used: cols[3],
        avail: cols[4],
        mount: cols.slice(6).join(' '),
      }));
  } catch {
    return [];
  }
}

/** Erzeugt eine schreibgeschützte Host-PC-Info-Momentaufnahme (ohne Secrets) für `container-host-info`. */
export function collectHostInfoSnapshot(): { path: string; data: Record<string, unknown>; cleanup: () => void } {
  const cpuList = cpus();
  const total = totalmem();
  const free = freemem();
  const data: Record<string, unknown> = {
    collectedAt: new Date().toISOString(),
    hostname: hostname(),
    platform: platform(),
    arch: arch(),
    kernelRelease: release(),
    os: readOsPrettyName(),
    uptimeSeconds: Math.floor(uptime()),
    cpu: {
      model: cpuList[0]?.model ?? 'unknown',
      cores: cpuList.length,
      speedMhz: cpuList[0]?.speed ?? 0,
      loadAvg: loadavg().map((v) => Number(v.toFixed(2))),
    },
    memory: {
      totalBytes: total,
      freeBytes: free,
      totalGb: Number((total / 1024 ** 3).toFixed(2)),
      freeGb: Number((free / 1024 ** 3).toFixed(2)),
    },
    gpus: collectGpuSummary(),
    disks: collectDiskSummary(),
    runtime: {
      nodeVersion: process.version,
    },
  };
  const filePath = join(tmpdir(), `quorum-host-info-${randomUUID()}.json`);
  writeFileSync(filePath, JSON.stringify(data, null, 2), { mode: 0o444 });
  return {
    path: filePath,
    data,
    cleanup: () => {
      try {
        rmSync(filePath, { force: true });
      } catch {
        /* already removed */
      }
    },
  };
}

function real(path: string): string {
  try {
    return realpathSync(path);
  } catch {
    return resolve(path);
  }
}

function inside(child: string, parent: string): boolean {
  const rel = relative(parent, child);
  return !rel.startsWith('..') && !isAbsolute(rel);
}

/** Verhindert, dass in strikten Container-Modi sensitive Host-Pfade (/, $HOME, /etc, /var/run) gemountet werden. */
export function isSafeContainerShare(dir: string): boolean {
  if (!dir || !existsSync(dir)) return false;
  const target = real(dir);
  const home = real(homedir());
  if (target === '/' || target === home || inside(home, target)) return false;
  for (const forbidden of ['/etc', '/var/run', '/run', '/proc', '/sys', '/dev', '/boot', '/root']) {
    if (target === forbidden || inside(target, forbidden) || inside(forbidden, target)) {
      return false;
    }
  }
  return true;
}

function isSafeHomeSymlinkTarget(target: string, userHome: string, forbiddenRoots: string[]): boolean {
  if (target === '/' || target === userHome || inside(target, userHome) || inside(userHome, target)) {
    return false;
  }
  for (const forbidden of forbiddenRoots) {
    if (target === forbidden || inside(target, forbidden) || inside(forbidden, target)) {
      return false;
    }
  }
  return true;
}

/**
 * Findet sichere Ziele von direkten Symlinks im Benutzerverzeichnis (z. B. `~/.gemini -> /mnt/data/.gemini`),
 * damit ausgelagerte Config-/Cache-/Agenten-Ordner in Docker- und bwrap-Mounts nicht als tote Symlinks enden.
 */
export function collectHomeSymlinkMounts(userHome: string): string[] {
  let entries;
  try {
    entries = readdirSync(userHome, { withFileTypes: true });
  } catch {
    return [];
  }
  const forbiddenRoots = FORBIDDEN_HOME_SYMLINK_ROOTS.flatMap((root) => {
    const resolved = real(root);
    return resolved === root ? [root] : [root, resolved];
  });
  const targets: string[] = [];
  for (const entry of entries) {
    if (!entry.isSymbolicLink()) continue;
    let target: string;
    let st;
    try {
      target = realpathSync(join(userHome, entry.name));
      st = statSync(target);
    } catch {
      continue;
    }
    if (!st.isDirectory() && !st.isFile()) continue;
    if (!isSafeHomeSymlinkTarget(target, userHome, forbiddenRoots)) continue;
    targets.push(target);
  }
  return targets;
}

/** Dedupliziert Mount-Pfade und lässt bereits von einem gemounteten Elternverzeichnis abgedeckte Pfade weg. */
export function deduplicateMountPaths(paths: string[]): { mounts: string[]; dirs: string[] } {
  const unique = [...new Set(paths)].sort((a, b) => a.length - b.length || a.localeCompare(b));
  const mounts: string[] = [];
  const dirs: string[] = [];
  const seen = new Set<string>();
  for (const path of unique) {
    if (seen.has(path) || dirs.some((dir) => inside(path, dir))) continue;
    seen.add(path);
    mounts.push(path);
    try {
      if (statSync(path).isDirectory()) {
        dirs.push(path);
      }
    } catch {
      /* ignore */
    }
  }
  return { mounts, dirs };
}

function resolveContainerCommand(
  argv: string[],
  containerHomeHost: string | undefined,
  mountUserHome: boolean,
  mountedRwPaths: string[],
  mountedRwDirs: string[],
): { containerArgv: string[]; extraMounts: string[] } {
  const [rawBin, ...rest] = argv;
  if (!rawBin) {
    throw new Error('Docker-Start: Kein Befehl angegeben.');
  }
  const extraMounts: string[] = [];

  if (!rawBin.includes('/') && !rawBin.includes('\\')) {
    return { containerArgv: [rawBin, ...rest], extraMounts };
  }

  const base = basename(rawBin);
  if (CONTAINER_BUILTIN_BINS.has(base)) {
    return { containerArgv: [base, ...rest], extraMounts };
  }

  const resolvedBin = real(rawBin);
  if (containerHomeHost && inside(resolvedBin, real(containerHomeHost))) {
    const rel = relative(real(containerHomeHost), resolvedBin).replace(/\\/g, '/');
    return { containerArgv: [`/home/quorum/${rel}`, ...rest], extraMounts };
  }

  if (mountUserHome && (mountedRwPaths.includes(resolvedBin) || mountedRwDirs.some((dir) => inside(resolvedBin, dir)))) {
    return { containerArgv: [resolvedBin, ...rest], extraMounts };
  }

  // Fallback: Binary über Container-PATH aufrufen (z. B. wenn CLI im Image oder Docker-Home liegt).
  return { containerArgv: [base, ...rest], extraMounts };
}

/**
 * Baut den `docker run`-Aufruf entsprechend den 4 Zugriffsmodi:
 * - `container-only`: Strikt isoliert, read-only rootfs, nur Workspace + isoliertes Agent-Home.
 * - `container-host-info`: Wie `container-only` + schreibgeschützte Host-PC-Infos (`/run/quorum-host-info.json` & `/host-info/*`).
 * - `user-restricted`: User-Zugriff (Workspace + `$HOME`), aber read-only Distro-Rootfs + Docker-Socket-Sperre + `no-new-privileges`.
 * - `unlimited`: User-Zugriff, einziger Schutz sind Root-Exploits (`--cap-drop=ALL`, `no-new-privileges`, non-root `--user`).
 */
export function dockerCommand(argv: string[], options: DockerCommandOptions): DockerLaunch {
  const dockerBin = findDocker();
  if (!dockerBin) {
    throw new Error('Docker ist nicht installiert. Bitte Docker installieren oder den Zugriffsmodus anpassen.');
  }

  const mode = options.accessMode;
  const image = sanitizeDockerImage(options.dockerSettings?.image);
  const pidsLimit =
    typeof options.dockerSettings?.pidsLimit === 'number' && options.dockerSettings.pidsLimit >= 32
      ? Math.floor(options.dockerSettings.pidsLimit)
      : 256;
  const network = options.dockerSettings?.network === 'none' ? 'none' : 'bridge';
  const containerName = containerNameForRun(options.runId);

  const args: string[] = ['run', '--rm', '--init', '-i'];
  if (options.tty) {
    args.push('-t');
  }
  if (containerName) {
    args.push('--name', containerName);
  }
  args.push(
    '--label',
    'quorum.managed=true',
    '--label',
    `quorum.access-mode=${mode}`,
    '--cap-drop=ALL',
    '--security-opt=no-new-privileges:true',
    `--pids-limit=${pidsLimit}`,
    `--network=${network}`,
  );

  const mem = options.dockerSettings?.memoryLimit?.trim();
  if (mem && SAFE_LIMIT_PATTERN.test(mem)) {
    args.push(`--memory=${mem}`);
  }
  const cpu = options.dockerSettings?.cpuLimit?.trim();
  if (cpu && SAFE_LIMIT_PATTERN.test(cpu)) {
    args.push(`--cpus=${cpu}`);
  }

  if (process.platform !== 'win32' && typeof process.getuid === 'function' && typeof process.getgid === 'function') {
    const uid = process.getuid();
    const gid = process.getgid();
    // Niemals als UID 0 (root) im Container laufen.
    args.push('--user', `${uid === 0 ? 1000 : uid}:${gid === 0 ? 1000 : gid}`);
  }

  const strictContainer = mode === 'container-only' || mode === 'container-host-info';
  const mountUserHome = mode === 'user-restricted' || mode === 'unlimited';
  const userHome = real(homedir());
  const resolvedCwd = options.cwd && existsSync(options.cwd) ? real(options.cwd) : undefined;

  // Distro-Schutz & Rootfs-Härtung für Container-Modi und `user-restricted`
  if (strictContainer || mode === 'user-restricted') {
    args.push('--read-only');
    args.push('--tmpfs', '/tmp:rw,nosuid,nodev,size=512m');
    args.push('--tmpfs', '/run:rw,nosuid,nodev,noexec,size=64m');
    // Docker-Socket-Sperre: /var/run als leeres, nicht-ausführbares tmpfs überlagern (kein docker.sock erreichbar).
    args.push('--tmpfs', '/var/run:ro,nosuid,nodev,noexec,size=1m');
  } else {
    // `unlimited`: normaler User-Container-Betrieb mit Root-Exploit-Schutz (`--cap-drop=ALL` + `no-new-privileges` + non-root).
    args.push('--tmpfs', '/tmp:rw,nosuid,nodev,size=1g');
  }

  let containerHomeHost: string | undefined;
  let effectiveHomeEnv = '/home/quorum';
  const mountedRwPaths: string[] = [];
  const mountedRwDirs: string[] = [];

  if (strictContainer) {
    if (resolvedCwd && !isSafeContainerShare(resolvedCwd)) {
      throw new Error(
        `Docker (${mode}): Der Ordner „${resolvedCwd}“ umfasst das Benutzer- oder Systemverzeichnis und kann im isolierten Container-Modus nicht freigegeben werden. Bitte einen Projektordner wählen.`,
      );
    }
    const baseDataDir = options.dataDir ?? join(homedir(), '.quorum');
    containerHomeHost = dockerHomeDir(baseDataDir, options.provider ?? 'agent');
    args.push('-v', `${containerHomeHost}:/home/quorum:rw`);
    effectiveHomeEnv = '/home/quorum';
  } else if (mountUserHome) {
    effectiveHomeEnv = userHome;
    const candidateRw: string[] = [userHome];
    if (resolvedCwd) {
      candidateRw.push(resolvedCwd);
    }
    for (const dir of options.share ?? []) {
      if (dir && existsSync(dir)) {
        candidateRw.push(real(dir));
      }
    }
    // Sichere Symlink-Ziele aus $HOME (z. B. ~/.gemini -> /mnt/data/.gemini) mitmounten,
    // sonst enden sie im Container als tote Symlinks und CLI-Starts scheitern mit `mkdir ...: file exists`.
    candidateRw.push(...collectHomeSymlinkMounts(userHome));
    const deduped = deduplicateMountPaths(candidateRw);
    mountedRwPaths.push(...deduped.mounts);
    mountedRwDirs.push(...deduped.dirs);
    for (const target of deduped.mounts) {
      args.push('-v', `${target}:${target}:rw`);
    }

    // Docker-Socket-Sperre im Modus `user-restricted` auch für Rootless-/Desktop-Sockets im User-Home!
    if (mode === 'user-restricted') {
      for (const relSock of USER_CONTAINER_SOCKETS) {
        const sockPath = join(userHome, relSock);
        if (!existsSync(sockPath)) continue;
        const sockTarget = real(sockPath);
        if (deduped.dirs.some((dir) => inside(sockTarget, dir))) {
          args.push('-v', `/dev/null:${sockTarget}:ro`);
        }
      }
      // Falls XDG_RUNTIME_DIR gesetzt ist, nicht ins Container-FS mounten.
    }
  }

  // Arbeitsverzeichnis & zusätzliche freigegebene Ordner im strikten Container-Modus mounten
  const workdir = resolvedCwd ?? (strictContainer ? '/workspace' : userHome);
  if (strictContainer) {
    if (resolvedCwd) {
      args.push('-v', `${resolvedCwd}:${resolvedCwd}:rw`);
    }
    for (const dir of options.share ?? []) {
      if (!dir || !existsSync(dir)) continue;
      const target = real(dir);
      if (!isSafeContainerShare(target)) {
        throw new Error(`Docker (${mode}): Zusätzlicher Ordner „${dir}“ ist im isolierten Container-Modus nicht erlaubt.`);
      }
      if (resolvedCwd && inside(target, resolvedCwd)) continue;
      args.push('-v', `${target}:${target}:rw`);
    }
  }

  // Schreibgeschützte Anhänge / Dateien
  for (const path of options.expose ?? []) {
    if (!path || !existsSync(path)) continue;
    const target = real(path);
    args.push('-v', `${target}:${target}:ro`);
  }

  // Modus 2: Host-PC-Infos schreibgeschützt einblenden
  let hostInfoSnapshotPath: string | undefined;
  if (mode === 'container-host-info') {
    const snapshot = collectHostInfoSnapshot();
    hostInfoSnapshotPath = snapshot.path;
    options.cleanupCallbacks?.push(snapshot.cleanup);
    args.push('-v', `${snapshot.path}:/run/quorum-host-info.json:ro`);
    for (const mount of SAFE_HOST_INFO_MOUNTS) {
      if (existsSync(mount.host)) {
        args.push('-v', `${mount.host}:${mount.container}:ro`);
      }
    }
  }

  // Umgebungsvariablen sauber durchreichen (Docker-Socket-Variablen bei Sperre immer blockieren)
  const sourceEnv = options.env ?? process.env;
  for (const [key, value] of Object.entries(sourceEnv)) {
    if (value === undefined) continue;
    if (mode !== 'unlimited' && /^(DOCKER_HOST|DOCKER_CONTEXT|CONTAINER_HOST|PODMAN_HOST)$/i.test(key)) {
      continue;
    }
    if (strictContainer) {
      if (PASSED_CONTAINER_ENV.test(key)) {
        args.push('-e', `${key}=${value}`);
      }
    } else if (/^[A-Za-z_][A-Za-z0-9_]*$/.test(key) && !HOST_ONLY_CONTAINER_ENV.test(key)) {
      args.push('-e', `${key}=${value}`);
    }
  }

  if (mountUserHome) {
    const containerPath = [
      `${effectiveHomeEnv}/.npm-global/bin`,
      `${effectiveHomeEnv}/.local/bin`,
      `${effectiveHomeEnv}/.cargo/bin`,
      `${effectiveHomeEnv}/.bun/bin`,
      '/home/quorum/.npm-global/bin',
      '/home/quorum/.local/bin',
      '/usr/local/sbin',
      '/usr/local/bin',
      '/usr/sbin',
      '/usr/bin',
      '/sbin',
      '/bin',
    ].join(':');
    args.push('-e', `PATH=${containerPath}`);
  }

  args.push(
    '-e',
    `HOME=${effectiveHomeEnv}`,
    '-e',
    `QUORUM_ACCESS_MODE=${mode}`,
    '-e',
    'QUORUM_DOCKERIZED=1',
    '-e',
    'QUORUM_ROOT_EXPLOIT_GUARD=1',
  );
  if (mode !== 'unlimited') {
    args.push(
      '-e',
      'DOCKER_HOST=',
      '-e',
      'CONTAINER_HOST=',
      '-e',
      'QUORUM_DOCKER_SOCKET_BLOCKED=1',
      '-e',
      'QUORUM_DISTRO_PROTECTED=1',
    );
  }
  if (hostInfoSnapshotPath) {
    args.push('-e', 'QUORUM_HOST_INFO=/run/quorum-host-info.json', '-e', 'QUORUM_HOST_INFO_DIR=/host-info');
  }
  if (options.provider === 'antigravity') {
    // Container haben keinen Host-Keyring: dateibasierte Token-Speicherung immer explizit erzwingen.
    args.push('-e', 'AGY_CLI_FORCE_FILE_TOKEN_STORAGE=1');
  }
  if (options.tty) {
    args.push('-e', 'TERM=xterm-256color', '-e', 'COLORTERM=truecolor');
  }

  const { containerArgv, extraMounts } = resolveContainerCommand(
    argv,
    containerHomeHost,
    mountUserHome,
    mountedRwPaths,
    mountedRwDirs,
  );
  args.push(...extraMounts);
  args.push('-w', workdir, image, ...containerArgv);

  return {
    cmd: dockerBin,
    args,
    env: { PATH: process.env.PATH },
    cwd: resolvedCwd ?? homedir(),
    containerName,
  };
}

/** Stoppt einen laufenden Quorum-Agent-Container sofort (z. B. bei Chat-Abbruch). */
export function stopDockerContainer(runId: string): void {
  const name = containerNameForRun(runId);
  const dockerBin = findDocker();
  if (!name || !dockerBin) return;
  try {
    const child = spawn(dockerBin, ['rm', '-f', name], { stdio: 'ignore', windowsHide: true });
    child.unref();
  } catch {
    /* ignore */
  }
}

function isStrictDockerMode(accessMode: AgentAccessMode): boolean {
  return accessMode === 'container-only' || accessMode === 'container-host-info';
}

function dockerHomePathReadonly(dataDir: string, provider: string): string {
  const safe = provider.replace(/[^a-z0-9_-]/gi, '') || 'default';
  return join(dataDir, DOCKER_HOMES_DIR, safe);
}

/** Gibt das Host-Verzeichnis zurück, das dem `$HOME` des jeweiligen Anbieters im Docker-Container entspricht. */
export function dockerAuthTargetHome(accessMode: AgentAccessMode, dataDir: string, provider: string): string {
  if (isStrictDockerMode(accessMode)) {
    return dockerHomeDir(dataDir, provider);
  }
  return real(homedir());
}

function hasFilesInDir(dir: string): boolean {
  if (!existsSync(dir)) {
    return false;
  }
  try {
    return readdirSync(dir).some((entry) => !entry.startsWith('.'));
  } catch {
    return false;
  }
}

function cleanNestedAntigravityEnv(source: NodeJS.ProcessEnv): NodeJS.ProcessEnv {
  const env: NodeJS.ProcessEnv = { ...source };
  for (const key of [
    'ANTIGRAVITY_LS_ADDRESS',
    'ANTIGRAVITY_CSRF_TOKEN',
    'ANTIGRAVITY_LS_VERSION',
    'ANTIGRAVITY_CONVERSATION_ID',
    'ANTIGRAVITY_ROOT_CONVERSATION_ID',
    'ANTIGRAVITY_TRAJECTORY_ID',
    'ANTIGRAVITY_AGENTAPI_EXE',
    'ANTIGRAVITY_AGENT',
    'ANTIGRAVITY_PROJECT_ID',
    'ANTIGRAVITY_SOURCE_METADATA',
  ]) {
    delete env[key];
  }
  return env;
}

function hasNonEmptyFile(filePath: string): boolean {
  try {
    const st = statSync(filePath);
    return st.isFile() && st.size > 0;
  } catch {
    return false;
  }
}

function fileMtimeMs(filePath: string): number | undefined {
  try {
    const st = statSync(filePath);
    return st.isFile() ? st.mtimeMs : undefined;
  } catch {
    return undefined;
  }
}

function copyTokenFile(
  src: string,
  dst: string,
  options: { allowEmpty?: boolean; force?: boolean } = {},
): boolean {
  if (!existsSync(src)) {
    return false;
  }
  try {
    const srcStat = statSync(src);
    if (!srcStat.isFile() || (!options.allowEmpty && srcStat.size === 0)) {
      return false;
    }
    const srcBytes = readFileSync(src);
    if (existsSync(dst)) {
      const dstStat = statSync(dst);
      if (dstStat.isFile() && (options.allowEmpty || dstStat.size > 0)) {
        // Identischen Inhalt nicht erneut schreiben, damit mtime nicht zwischen Host und Vault ping-pongt.
        if (readFileSync(dst).equals(srcBytes)) {
          return false;
        }
        if (!options.force && dstStat.mtimeMs >= srcStat.mtimeMs) {
          return false;
        }
      }
    }
    const parent = dirname(dst);
    if (!existsSync(parent)) {
      mkdirSync(parent, { recursive: true });
    }
    copyFileSync(src, dst);
    chmodSync(dst, 0o600);
    utimesSync(dst, srcStat.atimeMs / 1000, srcStat.mtimeMs / 1000);
    return true;
  } catch {
    return false;
  }
}

function mirrorAntigravityTokenPair(srcDir: string, dstDir: string, force = false): void {
  copyTokenFile(join(srcDir, ANTIGRAVITY_PRIMARY_TOKEN), join(dstDir, ANTIGRAVITY_PRIMARY_TOKEN), { force });
  copyTokenFile(join(srcDir, ANTIGRAVITY_SESSION_MARKER), join(dstDir, ANTIGRAVITY_SESSION_MARKER), {
    allowEmpty: true,
    force,
  });
}

/** Prüft, ob im Host-Home ein dateibasiertes Antigravity-OAuth-Token vorliegt. */
export function hasAntigravityFileToken(userHome = real(homedir())): boolean {
  return hasNonEmptyFile(join(userHome, ANTIGRAVITY_CLI_SUBDIR, ANTIGRAVITY_PRIMARY_TOKEN));
}

/**
 * Hält das dateibasierte Antigravity-Token zwischen Host-Home und Quorums isoliertem Docker-Vault synchron.
 * Hintergrund: Host-Aufrufe von `agy` mit aktivem OS-Keyring löschen bei einem Keyring-Token-Refresh
 * die Fallback-Datei `~/.gemini/antigravity-cli/antigravity-oauth-token-unified`. Der Vault unter
 * `<dataDir>/docker-homes/antigravity/.gemini/antigravity-cli/` schützt die Docker-Auth dauerhaft
 * und macht einen einzigen Docker-Login in allen 4 Zugriffsmodi nutzbar.
 */
export function syncAntigravityDockerToken(
  accessMode: AgentAccessMode,
  dataDir: string,
  direction: 'before' | 'after',
  userHome = real(homedir()),
): void {
  const vaultDir = join(dockerHomePathReadonly(dataDir, 'antigravity'), ANTIGRAVITY_CLI_SUBDIR);
  const hostDir = join(userHome, ANTIGRAVITY_CLI_SUBDIR);
  const vaultPrimary = join(vaultDir, ANTIGRAVITY_PRIMARY_TOKEN);
  const hostPrimary = join(hostDir, ANTIGRAVITY_PRIMARY_TOKEN);

  const hasHost = hasNonEmptyFile(hostPrimary);
  const hasVault = hasNonEmptyFile(vaultPrimary);

  if (isStrictDockerMode(accessMode)) {
    if (direction !== 'before' || !hasHost) {
      return;
    }
    const hostMtime = fileMtimeMs(hostPrimary);
    const vaultMtime = hasVault ? fileMtimeMs(vaultPrimary) : undefined;
    if (!hasVault || (hostMtime !== undefined && vaultMtime !== undefined && hostMtime > vaultMtime)) {
      mirrorAntigravityTokenPair(hostDir, vaultDir);
    }
    return;
  }

  if (direction === 'after') {
    if (hasHost) {
      // Nach einem Docker-Lauf ist die Host-Datei die aktive Instanz; bei Byte-Änderung auch bei gleicher mtime spiegeln.
      mirrorAntigravityTokenPair(hostDir, vaultDir, true);
    }
    return;
  }

  if (!hasHost && hasVault) {
    mirrorAntigravityTokenPair(vaultDir, hostDir);
    return;
  }
  if (hasHost && !hasVault) {
    mirrorAntigravityTokenPair(hostDir, vaultDir);
    return;
  }
  if (!hasHost || !hasVault) {
    return;
  }

  const hostMtime = fileMtimeMs(hostPrimary);
  const vaultMtime = fileMtimeMs(vaultPrimary);
  if (hostMtime === undefined && vaultMtime !== undefined) {
    mirrorAntigravityTokenPair(vaultDir, hostDir);
    return;
  }
  if (hostMtime !== undefined && (vaultMtime === undefined || hostMtime >= vaultMtime)) {
    mirrorAntigravityTokenPair(hostDir, vaultDir);
    return;
  }
  mirrorAntigravityTokenPair(vaultDir, hostDir);
}

/**
 * Prüft ohne Container-Start, ob für einen Anbieter dateibasierte (oder Env-)Credentials vorliegen,
 * die im aktiven Docker-Zugriffsmodus tatsächlich gelesen werden können.
 */
export async function dockerProviderAuthStatus(
  provider: ProviderId,
  options: {
    accessMode: AgentAccessMode;
    dataDir: string;
    hostBin?: string;
    env?: NodeJS.ProcessEnv;
  },
): Promise<DockerProviderAuthStatus> {
  const env = options.env ?? process.env;
  const homeDir = isStrictDockerMode(options.accessMode)
    ? dockerHomePathReadonly(options.dataDir, provider)
    : real(homedir());

  if (provider === 'antigravity') {
    syncAntigravityDockerToken(options.accessMode, options.dataDir, 'before');
    const hostBin = options.hostBin && existsSync(options.hostBin) ? options.hostBin : undefined;
    if (!hostBin) {
      return {
        provider,
        authenticated: false,
        homeDir,
        method: 'file',
        detail: 'Antigravity CLI (agy) auf dem Host nicht gefunden.',
      };
    }
    const statusEnv: NodeJS.ProcessEnv = {
      ...cleanNestedAntigravityEnv(env),
      HOME: homeDir,
      XDG_CONFIG_HOME: join(homeDir, '.config'),
      AGY_CLI_FORCE_FILE_TOKEN_STORAGE: '1',
    };
    const result = await new Promise<{ ok: boolean; stdout: string; stderr: string }>((done) => {
      execFile(hostBin, ['login', '--status'], { timeout: 5_000, windowsHide: true, env: statusEnv }, (err, stdout, stderr) => {
        done({ ok: !err, stdout: String(stdout), stderr: String(stderr) });
      });
    });
    if (result.ok) {
      syncAntigravityDockerToken(options.accessMode, options.dataDir, 'after');
      return {
        provider,
        authenticated: true,
        homeDir,
        method: 'file',
        detail: result.stdout.trim() || undefined,
      };
    }
    return {
      provider,
      authenticated: false,
      homeDir,
      method: 'file',
      detail: 'Docker nutzt dateibasierte Token-Speicherung statt des Host-Keyrings.',
    };
  }

  if (provider === 'claude') {
    if (env.ANTHROPIC_API_KEY?.trim()) {
      return { provider, authenticated: true, homeDir, method: 'env' };
    }
    const authenticated = existsSync(join(homeDir, '.claude', '.credentials.json'));
    return {
      provider,
      authenticated,
      homeDir,
      method: 'file',
      detail: authenticated ? undefined : 'Keine dateibasierten Claude-Credentials (.claude/.credentials.json) gefunden.',
    };
  }

  if (provider === 'codex') {
    if (env.OPENAI_API_KEY?.trim()) {
      return { provider, authenticated: true, homeDir, method: 'env' };
    }
    const authenticated = existsSync(join(homeDir, '.codex', 'auth.json'));
    return {
      provider,
      authenticated,
      homeDir,
      method: 'file',
      detail: authenticated ? undefined : 'Keine Codex-Auth-Datei (.codex/auth.json) gefunden.',
    };
  }

  if (provider === 'kimi') {
    if (env.MOONSHOT_API_KEY?.trim()) {
      return { provider, authenticated: true, homeDir, method: 'env' };
    }
    const authenticated =
      hasFilesInDir(join(homeDir, '.kimi-code', 'credentials')) ||
      hasFilesInDir(join(homeDir, '.kimi-code', 'oauth'));
    return {
      provider,
      authenticated,
      homeDir,
      method: 'file',
      detail: authenticated ? undefined : 'Keine Kimi-Credentials unter .kimi-code gefunden.',
    };
  }

  if (provider === 'opencode') {
    const authenticated = existsSync(join(homeDir, '.local', 'share', 'opencode', 'auth.json'));
    return {
      provider,
      authenticated,
      homeDir,
      method: 'file',
      detail: authenticated ? undefined : 'Keine OpenCode-Auth-Datei gefunden.',
    };
  }

  return { provider, authenticated: true, homeDir, method: 'unknown' };
}

/**
 * Erzeugt den interaktiven Login-Befehl für einen dockerisierten Anbieter.
 * Für Antigravity/Claude/Codex mit Host-CLI wird der Host-Browser-OAuth direkt in den dateibasierten
 * Container-Speicher geschrieben (da Docker keinen Host-Keyring und keinen Container-Browser hat).
 */
export function dockerLoginCommand(
  provider: ProviderId,
  options: {
    accessMode: AgentAccessMode;
    dataDir: string;
    cwd?: string;
    dockerSettings?: DockerAgentSettings;
    hostBin?: string;
  },
): { bin: string; args: string[]; env?: NodeJS.ProcessEnv } {
  const strictContainer = isStrictDockerMode(options.accessMode);
  const targetHome = dockerAuthTargetHome(options.accessMode, options.dataDir, provider);
  const hostBin = options.hostBin && existsSync(options.hostBin) ? options.hostBin : undefined;
  const configDir = join(targetHome, '.config');

  if (provider === 'antigravity') {
    if (hostBin) {
      if (!existsSync(configDir)) {
        mkdirSync(configDir, { recursive: true });
      }
      return {
        bin: hostBin,
        args: ['login'],
        env: {
          HOME: targetHome,
          XDG_CONFIG_HOME: configDir,
          AGY_CLI_FORCE_FILE_TOKEN_STORAGE: '1',
          ANTIGRAVITY_LS_ADDRESS: undefined,
          ANTIGRAVITY_CSRF_TOKEN: undefined,
          ANTIGRAVITY_LS_VERSION: undefined,
          ANTIGRAVITY_CONVERSATION_ID: undefined,
          ANTIGRAVITY_ROOT_CONVERSATION_ID: undefined,
          ANTIGRAVITY_TRAJECTORY_ID: undefined,
          ANTIGRAVITY_AGENTAPI_EXE: undefined,
          ANTIGRAVITY_AGENT: undefined,
        },
      };
    }
    const launch = dockerCommand(['agy', 'login', '--no-browser'], {
      cwd: options.cwd,
      tty: true,
      accessMode: options.accessMode,
      dockerSettings: options.dockerSettings,
      dataDir: options.dataDir,
      provider,
    });
    return { bin: launch.cmd, args: launch.args };
  }

  if (provider === 'claude') {
    if (hostBin) {
      if (!existsSync(configDir)) {
        mkdirSync(configDir, { recursive: true });
      }
      return {
        bin: hostBin,
        args: ['auth', 'login'],
        env: {
          HOME: targetHome,
          XDG_CONFIG_HOME: configDir,
          DBUS_SESSION_BUS_ADDRESS: undefined,
          GNOME_KEYRING_CONTROL: undefined,
        },
      };
    }
    const launch = dockerCommand(['claude', 'auth', 'login'], {
      cwd: options.cwd,
      tty: true,
      accessMode: options.accessMode,
      dockerSettings: options.dockerSettings,
      dataDir: options.dataDir,
      provider,
    });
    return { bin: launch.cmd, args: launch.args };
  }

  if (provider === 'codex') {
    if (hostBin) {
      return {
        bin: hostBin,
        args: ['login', '-c', 'cli_auth_credentials_store="file"'],
        env: {
          HOME: targetHome,
          CODEX_HOME: join(targetHome, '.codex'),
        },
      };
    }
    const launch = dockerCommand(['codex', 'login', '--device-auth'], {
      cwd: options.cwd,
      tty: true,
      accessMode: options.accessMode,
      dockerSettings: options.dockerSettings,
      dataDir: options.dataDir,
      provider,
    });
    return { bin: launch.cmd, args: launch.args };
  }

  if (provider === 'kimi') {
    const binArg = !strictContainer && hostBin ? hostBin : 'kimi';
    const launch = dockerCommand([binArg], {
      cwd: options.cwd,
      tty: true,
      accessMode: options.accessMode,
      dockerSettings: options.dockerSettings,
      dataDir: options.dataDir,
      provider,
    });
    return { bin: launch.cmd, args: launch.args };
  }

  if (provider === 'opencode') {
    const binArg = !strictContainer && hostBin ? hostBin : 'opencode';
    const launch = dockerCommand([binArg, 'auth', 'login'], {
      cwd: options.cwd,
      tty: true,
      accessMode: options.accessMode,
      dockerSettings: options.dockerSettings,
      dataDir: options.dataDir,
      provider,
    });
    return { bin: launch.cmd, args: launch.args };
  }

  const launch = dockerCommand(['/bin/bash'], {
    cwd: options.cwd,
    tty: true,
    accessMode: options.accessMode,
    dockerSettings: options.dockerSettings,
    dataDir: options.dataDir,
    provider,
  });
  return { bin: launch.cmd, args: launch.args };
}

/** Erkennt fehlende Docker-Authentifizierung aus CLI-Fehlermeldungen und liefert einen konkreten Lösungshinweis. */
export function dockerAuthFailureHint(
  provider: ProviderId,
  accessMode: AgentAccessMode,
  output: string,
): string | undefined {
  if (!output.trim()) {
    return undefined;
  }
  if (provider === 'antigravity') {
    if (!/authentication required|authentication failed|not signed in|run ['"]?agy login['"]?/i.test(output)) {
      return undefined;
    }
    if (isStrictDockerMode(accessMode)) {
      return 'Antigravity ist im isolierten Docker-Container noch nicht angemeldet. Klicke in Einstellungen → Sicherheit → Docker bei Antigravity auf „Login“, um das dateibasierte Container-Token zu erstellen.';
    }
    return 'Antigravity nutzt in Docker dateibasierte Token-Speicherung statt des Host-Keyrings – ein normaler „agy login“ auf dem Host reicht nicht. Klicke in Einstellungen → Sicherheit → Docker bei Antigravity auf „Login“ (oder führe „AGY_CLI_FORCE_FILE_TOKEN_STORAGE=1 agy login“ aus).';
  }

  if (
    (provider === 'claude' || provider === 'codex' || provider === 'kimi' || provider === 'opencode') &&
    /not logged in|not authenticated|authentication required|login required|please run .*login|invalid api key|missing .*api.?key/i.test(
      output,
    )
  ) {
    const name = PROVIDERS[provider]?.name ?? provider;
    return `${name} ist im Docker-Container (${accessMode}) nicht angemeldet. Klicke in Einstellungen → Sicherheit → Docker bei ${name} auf „Login“.`;
  }
  return undefined;
}
