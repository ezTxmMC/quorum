import { existsSync, lstatSync, realpathSync } from 'node:fs';
import { homedir, userInfo } from 'node:os';
import { delimiter, dirname, isAbsolute, join, relative, resolve } from 'node:path';
import type { AgentAccessMode, DockerAgentSettings } from '../../shared/agent-security.ts';
import type { ProviderId } from '../../shared/types';
import {
  USER_CONTAINER_SOCKETS,
  collectHomeSymlinkMounts,
  deduplicateMountPaths,
  dockerCommand,
} from './docker.ts';
import { isWindowsShim, shimLaunch } from './win-shim.ts';

export const SANDBOX_DIR = 'sandboxes';

/** Alles unter `<Daten>/sandboxes/<anbieter>/home` gehört zu einer Sandbox – allein der Pfad entscheidet, damit ein Start nie versehentlich ungeschützt läuft. */
const HOME_PATTERN = /^(.*[\\/]sandboxes[\\/][a-z]+[\\/]home)(?:[\\/]|$)/;
const PASSED_ENV = /^(LANG|LANGUAGE|LC_[A-Z_]+|TERM|COLORTERM|TZ|NO_COLOR|FORCE_COLOR|PYTHONIOENCODING|PYTHONUTF8|KIMI_MODEL_THINKING_EFFORT|(HTTPS?|ALL|NO)_PROXY|(https?|all|no)_proxy)$/;
const SYSTEM_DIRS = ['/bin', '/sbin', '/lib', '/lib32', '/lib64', '/etc', '/nix'];
const DISTRO_RO_DIRS = ['/usr', '/bin', '/sbin', '/lib', '/lib32', '/lib64', '/etc', '/opt', '/boot', '/nix', '/var'];
const SYSTEM_PATH = '/usr/local/sbin:/usr/local/bin:/usr/bin:/bin';
const BLOCKED_SOCKET_ENV = new Set(['DOCKER_HOST', 'DOCKER_CONTEXT', 'CONTAINER_HOST', 'PODMAN_HOST']);

export interface LaunchOptions {
  /** Arbeitsordner; in der Sandbox der einzige beschreibbare Ort neben dem Sandbox-Home. */
  cwd?: string;
  env?: NodeJS.ProcessEnv;
  /** Weitere beschreibbare Ordner (vom Nutzer ausdrücklich freigegeben). */
  share?: string[];
  /** Dateien oder Ordner, die nur lesbar eingeblendet werden (z. B. Anhänge). */
  expose?: string[];
  /** Interaktives Terminal: eigene Sitzung beibehalten und Farben erlauben. */
  tty?: boolean;
  /** Aktiver Zugriffsmodus (container-only | container-host-info | user-restricted | unlimited). */
  accessMode?: AgentAccessMode;
  /** Agent im Docker-Container ausführen. */
  dockerized?: boolean;
  /** Docker-Konfiguration aus den Einstellungen. */
  dockerSettings?: DockerAgentSettings;
  /** Quorum-Datenverzeichnis (für isolierte Docker-Homes). */
  dataDir?: string;
  /** Provider-ID (für isolierte Docker-Homes). */
  provider?: ProviderId;
  /** Run-ID (für Container-Tracking und sauberen Abbruch). */
  runId?: string;
  /** Optionale Cleanup-Liste (z. B. für temporäre Host-Info-Snapshots). */
  cleanupCallbacks?: (() => void)[];
}

export interface Launch {
  cmd: string;
  args: string[];
  env: NodeJS.ProcessEnv;
  cwd?: string;
  /** Windows: Argumente unverändert an cmd.exe durchreichen (`windowsVerbatimArguments`). */
  verbatim?: boolean;
  /** Optionaler Docker-Container-Name für gezieltes Stoppen. */
  containerName?: string;
}

export function sandboxHome(bin: string): string | undefined {
  return HOME_PATTERN.exec(bin)?.[1];
}

export function sandboxRoot(dataDir: string): string {
  return join(dataDir, SANDBOX_DIR);
}

export function sandboxPath(home: string): string {
  return [join(home, '.npm-global', 'bin'), join(home, '.local', 'bin'), SYSTEM_PATH].join(':');
}

function findBwrap(): string | undefined {
  const dirs = [...(process.env.PATH ?? '').split(delimiter), '/usr/bin', '/bin', '/usr/local/bin'];
  return dirs.filter(Boolean).map((dir) => join(dir, 'bwrap')).find((candidate) => existsSync(candidate));
}

function findSetpriv(): string | undefined {
  if (process.platform !== 'linux') return undefined;
  const dirs = [...(process.env.PATH ?? '').split(delimiter), '/usr/bin', '/bin', '/usr/local/bin'];
  return dirs.filter(Boolean).map((dir) => join(dir, 'setpriv')).find((candidate) => existsSync(candidate));
}

function stripBlockedSocketEnv(source: NodeJS.ProcessEnv): NodeJS.ProcessEnv {
  const out: NodeJS.ProcessEnv = {};
  for (const [key, value] of Object.entries(source)) {
    if (value !== undefined && !BLOCKED_SOCKET_ENV.has(key.toUpperCase())) {
      out[key] = value;
    }
  }
  return out;
}

/**
 * Modus `user-restricted` direkt auf dem Host (ohne Docker):
 * - Distro-Schutz: Systemverzeichnisse (`/usr`, `/etc`, `/boot`, `/var`, `/lib*`, `/bin`, `/sbin`) schreibgeschützt via bwrap.
 * - Docker-Socket-Sperre: `/run` und `/var/run` werden als leeres tmpfs überlagert (nur DNS-Ziel von `/etc/resolv.conf` ro) und Rootless-Sockets maskiert.
 * - Root-Exploit-Schutz: `--cap-drop ALL` (impliziert `PR_SET_NO_NEW_PRIVS`) bzw. `setpriv --no-new-privs`.
 */
export function userRestrictedHostCommand(argv: string[], options: LaunchOptions = {}): Launch {
  const baseEnv: NodeJS.ProcessEnv = {
    ...stripBlockedSocketEnv(options.env ?? process.env),
    QUORUM_ACCESS_MODE: 'user-restricted',
    QUORUM_DOCKER_SOCKET_BLOCKED: '1',
    QUORUM_DISTRO_PROTECTED: '1',
    QUORUM_ROOT_EXPLOIT_GUARD: '1',
    SUDO_ASKPASS: '/bin/false',
  };
  const bwrap = process.platform === 'linux' ? findBwrap() : undefined;
  if (bwrap) {
    const userHome = real(homedir());
    const cwd = options.cwd && existsSync(options.cwd) ? real(options.cwd) : userHome;
    const args: string[] = ['--die-with-parent', '--cap-drop', 'ALL'];
    if (!options.tty) {
      args.push('--new-session');
    }
    for (const dir of DISTRO_RO_DIRS) {
      args.push('--ro-bind-try', dir, dir);
    }
    args.push('--proc', '/proc', '--dev', '/dev', '--bind-try', '/tmp', '/tmp', '--tmpfs', '/run');
    // /var/run als leeres tmpfs überlagern (sofern kein Symlink auf /run) -> Docker-/Podman-/Containerd-Sockets existieren darin nicht.
    if (existsSync('/var/run') && !lstatSync('/var/run').isSymbolicLink()) {
      args.push('--tmpfs', '/var/run');
    }
    const resolv = real('/etc/resolv.conf');
    if (!inside(resolv, '/etc') && existsSync(resolv)) {
      args.push('--ro-bind', resolv, resolv);
    }
    // User-Runtime-Verzeichnis ($XDG_RUNTIME_DIR, z. B. /run/user/1000) einblenden, damit Keyring/D-Bus/OAuth-Logins
    // (z. B. Antigravity, Claude, Codex, Kimi) funktionieren – Rootless-Docker-/Podman-Sockets darin aber gezielt sperren!
    const uid = typeof process.getuid === 'function' ? process.getuid() : undefined;
    const runtimeDirRaw = baseEnv.XDG_RUNTIME_DIR || (uid !== undefined ? `/run/user/${uid}` : undefined);
    if (runtimeDirRaw && existsSync(runtimeDirRaw)) {
      const runtimeDir = real(runtimeDirRaw);
      args.push('--bind', runtimeDir, runtimeDir);
      for (const relRuntimeSock of [
        'docker.sock',
        'podman/podman.sock',
        'containerd/containerd.sock',
      ]) {
        const sock = join(runtimeDir, relRuntimeSock);
        if (existsSync(sock)) {
          args.push('--ro-bind', '/dev/null', sock);
        }
      }
    }
    if (existsSync('/run/dbus')) {
      args.push('--bind-try', '/run/dbus', '/run/dbus');
    }
    // User-Home & Arbeitsordner (inkl. sicherer Symlink-Ziele im User-Home) beschreibbar einblenden
    const candidateRw: string[] = [];
    if (existsSync(userHome)) {
      candidateRw.push(userHome, ...collectHomeSymlinkMounts(userHome));
    }
    if (existsSync(cwd)) {
      candidateRw.push(cwd);
    }
    for (const dir of options.share ?? []) {
      if (dir && existsSync(dir)) {
        candidateRw.push(real(dir));
      }
    }
    const mountedRw = deduplicateMountPaths(candidateRw);
    for (const target of mountedRw.mounts) {
      args.push('--bind', target, target);
    }
    for (const path of options.expose ?? []) {
      if (path && existsSync(path)) {
        args.push('--ro-bind', real(path), real(path));
      }
    }
    // Rootless-Docker-/Podman-Sockets im User-Home mit /dev/null maskieren
    for (const relSock of USER_CONTAINER_SOCKETS) {
      const sock = join(userHome, relSock);
      if (!existsSync(sock)) continue;
      const sockTarget = real(sock);
      if (mountedRw.dirs.some((dir) => inside(sockTarget, dir))) {
        args.push('--ro-bind', '/dev/null', sockTarget);
      }
    }
    args.push('--chdir', cwd, '--', ...argv);
    return { cmd: bwrap, args, env: baseEnv, cwd };
  }

  // Fallback ohne bwrap (z. B. macOS/Windows oder minimales Linux): mindestens NO_NEW_PRIVS via setpriv
  const setpriv = findSetpriv();
  if (setpriv) {
    return {
      cmd: setpriv,
      args: ['--no-new-privs', '--inh-caps=-all', '--ambient-caps=-all', '--', ...argv],
      env: baseEnv,
      cwd: options.cwd,
    };
  }
  return { cmd: argv[0], args: argv.slice(1), env: baseEnv, cwd: options.cwd };
}

/**
 * Modus `unlimited` direkt auf dem Host:
 * Voller normaler User-Zugriff – das einzige, was verhindert wird, sind Root-Exploits / Privilege Escalation
 * (Kernel-erzwungenes `PR_SET_NO_NEW_PRIVS` + gedroppte Capabilities über `setpriv`).
 */
export function unlimitedHostCommand(argv: string[], options: LaunchOptions = {}): Launch {
  const baseEnv: NodeJS.ProcessEnv = {
    ...(options.env ?? process.env),
    QUORUM_ACCESS_MODE: 'unlimited',
    QUORUM_ROOT_EXPLOIT_GUARD: '1',
    SUDO_ASKPASS: '/bin/false',
  };
  const setpriv = findSetpriv();
  if (setpriv) {
    return {
      cmd: setpriv,
      args: ['--no-new-privs', '--inh-caps=-all', '--ambient-caps=-all', '--', ...argv],
      env: baseEnv,
      cwd: options.cwd,
    };
  }
  return { cmd: argv[0], args: argv.slice(1), env: baseEnv, cwd: options.cwd };
}

/** undefined = Sandbox verfügbar, sonst der Grund, warum nicht. */
export function sandboxUnavailable(): string | undefined {
  if (process.platform !== 'linux') {
    return 'Die Sandbox gibt es derzeit nur unter Linux.';
  }
  if (!findBwrap()) {
    return 'bubblewrap (bwrap) ist nicht installiert.';
  }
  return undefined;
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

/** Ein Ordner darf nur freigegeben werden, wenn er weder das Benutzerverzeichnis noch die App-Daten (und damit andere Sandboxes) enthält. */
export function canShare(home: string, dir: string): boolean {
  if (!dir || !existsSync(dir)) {
    return false;
  }
  const target = real(dir);
  const dataDir = real(dirname(dirname(dirname(home))));
  return !inside(real(homedir()), target) && !inside(dataDir, target) && !inside(target, join(dataDir, SANDBOX_DIR));
}

function sandboxEnv(home: string, source: NodeJS.ProcessEnv, tty: boolean): Record<string, string> {
  const env: Record<string, string> = {};
  for (const [key, value] of Object.entries(source)) {
    if (value !== undefined && PASSED_ENV.test(key)) {
      env[key] = value;
    }
  }
  if (tty) {
    env.TERM = 'xterm-256color';
    env.COLORTERM = 'truecolor';
    delete env.NO_COLOR;
    delete env.FORCE_COLOR;
  }
  const user = userInfo().username;
  return { ...env, HOME: home, USER: user, LOGNAME: user, PATH: sandboxPath(home), npm_config_prefix: join(home, '.npm-global'), npm_config_update_notifier: 'false' };
}

/**
 * Baut den bubblewrap-Aufruf: eigenes Dateisystem aus schreibgeschützten Systemordnern, das Sandbox-Home als $HOME und
 * nur die ausdrücklich freigegebenen Ordner. Das echte Benutzerverzeichnis und alle anderen Laufwerke existieren darin nicht.
 * Das Netzwerk bleibt offen, weil die CLIs ihre Anbieter-API erreichen müssen.
 */
export function bwrapCommand(home: string, argv: string[], options: LaunchOptions = {}): Launch {
  const reason = sandboxUnavailable();
  if (reason) {
    throw new Error(`Sandbox nicht verfügbar: ${reason}`);
  }
  if (!existsSync(home)) {
    throw new Error('Die Sandbox ist nicht installiert.');
  }
  const writable = [options.cwd, ...(options.share ?? [])].filter((dir): dir is string => !!dir && !inside(real(dir), real(home)));
  const blocked = writable.find((dir) => !canShare(home, dir));
  if (blocked) {
    throw new Error(`Sandbox: Der Ordner „${blocked}“ kann nicht freigegeben werden (fehlt oder umfasst das Benutzerverzeichnis bzw. die App-Daten). Wähle einen Projektordner.`);
  }
  const args = ['--unshare-all', '--share-net', '--die-with-parent', '--clearenv'];
  if (!options.tty) {
    args.push('--new-session');
  }
  for (const [key, value] of Object.entries(sandboxEnv(home, options.env ?? process.env, !!options.tty))) {
    args.push('--setenv', key, value);
  }
  args.push('--ro-bind', '/usr', '/usr');
  for (const dir of SYSTEM_DIRS) {
    args.push('--ro-bind-try', dir, dir);
  }
  args.push('--proc', '/proc', '--dev', '/dev', '--tmpfs', '/tmp', '--tmpfs', '/run');
  // /etc/resolv.conf zeigt oft nach /run (systemd-resolved); ohne das Ziel gäbe es in der Sandbox kein DNS.
  const resolv = real('/etc/resolv.conf');
  if (!inside(resolv, '/etc') && existsSync(resolv)) {
    args.push('--ro-bind', resolv, resolv);
  }
  for (const path of (options.expose ?? []).filter((entry) => entry && existsSync(entry))) {
    args.push('--ro-bind', path, path);
  }
  args.push('--bind', home, home);
  for (const dir of writable) {
    args.push('--bind', dir, dir);
  }
  args.push('--chdir', options.cwd ?? home, '--', ...argv);
  return { cmd: findBwrap()!, args, env: { PATH: process.env.PATH }, cwd: home };
}

/**
 * Startbefehl einer CLI unter Berücksichtigung von:
 * 1. Dockerisierung & 4 Zugriffsmodi (`container-only`, `container-host-info`, `user-restricted`, `unlimited`),
 * 2. Isolierter bwrap-Sandbox (falls `bin` im Sandbox-Home liegt),
 * 3. Direktstart (bzw. Windows-Shim).
 */
export function sandboxLaunch(bin: string, args: string[], options: LaunchOptions = {}): Launch {
  const mode = options.accessMode;
  const forceDocker = mode === 'container-only' || mode === 'container-host-info';
  if (forceDocker || options.dockerized) {
    return dockerCommand([bin, ...args], {
      cwd: options.cwd,
      env: options.env,
      share: options.share,
      expose: options.expose,
      tty: options.tty,
      accessMode: mode ?? 'user-restricted',
      dockerSettings: options.dockerSettings,
      dataDir: options.dataDir,
      provider: options.provider,
      runId: options.runId,
      cleanupCallbacks: options.cleanupCallbacks,
    });
  }

  const home = sandboxHome(bin);
  if (home) {
    return bwrapCommand(home, [bin, ...args], options);
  }

  if (mode === 'user-restricted') {
    const argv = isWindowsShim(bin) ? (() => { const s = shimLaunch(bin, args); return [s.cmd, ...s.args]; })() : [bin, ...args];
    return userRestrictedHostCommand(argv, options);
  }

  if (mode === 'unlimited') {
    const argv = isWindowsShim(bin) ? (() => { const s = shimLaunch(bin, args); return [s.cmd, ...s.args]; })() : [bin, ...args];
    return unlimitedHostCommand(argv, options);
  }

  if (isWindowsShim(bin)) {
    return { ...shimLaunch(bin, args), env: options.env ?? process.env, cwd: options.cwd };
  }
  return { cmd: bin, args, env: options.env ?? process.env, cwd: options.cwd };
}

/** Befehl für ein interaktives Terminal; berücksichtigt Dockerisierung, Sandbox und Zugriffsmodus. */
export function terminalCommand(
  bin: string,
  cwd: string,
  security?: Pick<LaunchOptions, 'accessMode' | 'dockerized' | 'dockerSettings' | 'dataDir' | 'provider'>,
): { bin: string; args: string[] } {
  if (security && (security.dockerized || security.accessMode === 'container-only' || security.accessMode === 'container-host-info')) {
    const launch = dockerCommand([bin], {
      cwd,
      tty: true,
      accessMode: security.accessMode ?? 'user-restricted',
      dockerSettings: security.dockerSettings,
      dataDir: security.dataDir,
      provider: security.provider,
    });
    return { bin: launch.cmd, args: launch.args };
  }
  const home = sandboxHome(bin);
  if (!home) {
    return { bin, args: [] };
  }
  const launch = bwrapCommand(home, [bin], { cwd: canShare(home, cwd) ? cwd : undefined, tty: true });
  return { bin: launch.cmd, args: launch.args };
}
