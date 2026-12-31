import type { ProviderId, ProviderOptions, Settings } from './types';

/**
 * 4 Zugriffsmodi für KI-Agenten:
 * 1. `container-only`: Arbeitet ausschließlich isoliert in einem Docker-Container (kein Host-Zugriff).
 * 2. `container-host-info`: Arbeitet im Docker-Container, darf aber schreibgeschützt Host-PC-Infos abrufen.
 * 3. `user-restricted`: Normaler User-Zugriff mit Docker-Socket-Sperre (auch wenn dockerized) & Distro-Schutz.
 * 4. `unlimited`: Voller User-Zugriff; ausschließlich Root-Exploits / Privilege-Escalation sind verboten.
 */
export type AgentAccessMode = 'container-only' | 'container-host-info' | 'user-restricted' | 'unlimited';

export type CodeArtRuntime = 'auto' | 'node' | 'python' | 'sh';

export const AGENT_ACCESS_MODE_IDS = [
  'container-only',
  'container-host-info',
  'user-restricted',
  'unlimited',
] as const satisfies readonly AgentAccessMode[];

export interface AgentAccessModeMeta {
  id: AgentAccessMode;
  label: string;
  labelEn: string;
  shortLabel: string;
  shortLabelEn: string;
  description: string;
  descriptionEn: string;
  requiresDocker: boolean;
  blocksDockerSocket: boolean;
  protectsDistro: boolean;
  blocksRootExploits: boolean;
  exposesHostInfo: boolean;
}

export const AGENT_ACCESS_MODES: readonly AgentAccessModeMeta[] = [
  {
    id: 'container-only',
    label: 'Nur Docker-Container',
    labelEn: 'Docker Container Only',
    shortLabel: 'Container',
    shortLabelEn: 'Container',
    description:
      'Strikte Isolation im Docker-Container: nur Projektordner und isoliertes Agenten-Home, kein Host-Zugriff, kein Docker-Socket.',
    descriptionEn:
      'Strict Docker container isolation: only workspace and isolated agent home, zero host access, no Docker socket.',
    requiresDocker: true,
    blocksDockerSocket: true,
    protectsDistro: true,
    blocksRootExploits: true,
    exposesHostInfo: false,
  },
  {
    id: 'container-host-info',
    label: 'Container + PC-Infos',
    labelEn: 'Container + Host Info',
    shortLabel: 'Container + Info',
    shortLabelEn: 'Container + Info',
    description:
      'Läuft isoliert im Docker-Container, darf aber schreibgeschützte PC-/Hardware-Infos (CPU, RAM, GPU, OS, Laufwerke) vom Host lesen.',
    descriptionEn:
      'Runs isolated inside a Docker container while allowing read-only host PC/hardware telemetry (CPU, RAM, GPU, OS, disks).',
    requiresDocker: true,
    blocksDockerSocket: true,
    protectsDistro: true,
    blocksRootExploits: true,
    exposesHostInfo: true,
  },
  {
    id: 'user-restricted',
    label: 'User-Zugriff (Geschützt)',
    labelEn: 'User Access (Protected)',
    shortLabel: 'User (Geschützt)',
    shortLabelEn: 'User (Protected)',
    description:
      'Normaler Benutzerzugriff (nativ oder dockerized) mit Docker-Socket-Sperre, Distro-/Systemschutz und Root-Exploit-Schutz.',
    descriptionEn:
      'Normal user access (native or dockerized) with Docker socket lock, distro/system protection, and root exploit prevention.',
    requiresDocker: false,
    blocksDockerSocket: true,
    protectsDistro: true,
    blocksRootExploits: true,
    exposesHostInfo: true,
  },
  {
    id: 'unlimited',
    label: 'Unlimited (Root-Exploit-Schutz)',
    labelEn: 'Unlimited (Root Exploit Guard)',
    shortLabel: 'Unlimited',
    shortLabelEn: 'Unlimited',
    description:
      'Uneingeschränkter Benutzerzugriff (nativ oder dockerized) – verboten und blockiert sind ausschließlich Root-Exploits & Privilege-Escalation.',
    descriptionEn:
      'Unrestricted user access (native or dockerized) — only root exploits and privilege escalation are forbidden and blocked.',
    requiresDocker: false,
    blocksDockerSocket: false,
    protectsDistro: false,
    blocksRootExploits: true,
    exposesHostInfo: true,
  },
] as const;

export const DOCKERIZABLE_PROVIDERS = [
  'claude',
  'codex',
  'antigravity',
  'kimi',
  'opencode',
  'acp',
] as const satisfies readonly ProviderId[];

export type DockerizableProvider = (typeof DOCKERIZABLE_PROVIDERS)[number];

export interface DockerAgentSettings {
  /** Globaler Standard: CLI-Agenten in Docker ausführen. */
  enabled?: boolean;
  /** Container-Image (Standard: quorum-agent:latest). */
  image?: string;
  /** Speicherlimit, z. B. "4g". */
  memoryLimit?: string;
  /** CPU-Limit, z. B. "2". */
  cpuLimit?: string;
  /** Max. Prozesse im Container (Schutz vor Fork-Bomben, Standard: 256). */
  pidsLimit?: number;
  /** Netzwerkmodus ('bridge' für API-Zugriff oder 'none' offline). */
  network?: 'bridge' | 'none';
  /** Individuelle Aktivierung je Anbieter (überschreibt `enabled`). */
  providers?: Partial<Record<ProviderId, boolean>>;
}

export interface AgentSecuritySettings {
  defaultAccessMode?: AgentAccessMode;
  docker?: DockerAgentSettings;
}

export interface ExperimentalSettings {
  /** Experimental: Statt fester Tools / MCP schreibt und startet die KI eigene Tools in Code (CodeArt). */
  codeArt?: boolean;
  /** Bevorzugte Runtime für selbst-gecodete Tools. */
  codeArtRuntime?: CodeArtRuntime;
  /** Max. Tool-Ausführungsrunden pro Anfrage (Standard: 12; 0 = unbegrenzt). */
  codeArtMaxSteps?: number;
  /** Benannte selbst-gecodete Tools dauerhaft in `.quorum/codeart-tools/` ablegen. */
  codeArtPersistTools?: boolean;
  /** Timeout pro selbst-gecodetem Tool in Millisekunden (Standard: 60000). */
  codeArtTimeoutMs?: number;
}

export interface DockerStatus {
  supported: boolean;
  daemonRunning: boolean;
  version?: string;
  image: string;
  imageReady: boolean;
  reason?: string;
}

export interface DockerProviderAuthStatus {
  provider: ProviderId;
  authenticated: boolean;
  homeDir: string;
  method: 'file' | 'env' | 'unknown';
  detail?: string;
}

export interface DockerProgress {
  target: string;
  text: string;
}

export interface CodeArtToolRecord {
  name: string;
  language: string;
  file: string;
  path: string;
  size: number;
  updatedAt: number;
}

export interface EffectiveExecutionPolicy {
  accessMode: AgentAccessMode;
  dockerized: boolean;
  dockerForcedByMode: boolean;
  dockerImage: string;
  dockerMemoryLimit?: string;
  dockerCpuLimit?: string;
  dockerPidsLimit: number;
  dockerNetwork: 'bridge' | 'none';
  codeArt: boolean;
  codeArtRuntime: CodeArtRuntime;
  codeArtMaxSteps: number;
  codeArtPersistTools: boolean;
  codeArtTimeoutMs: number;
}

export const DEFAULT_DOCKER_IMAGE = 'quorum-agent:latest';
export const DEFAULT_ACCESS_MODE: AgentAccessMode = 'user-restricted';
export const DEFAULT_CODEART_MAX_STEPS = 12;
export const CODEART_MAX_STEPS_INFINITE = 0;
export const DEFAULT_CODEART_TIMEOUT_MS = 60_000;

export function isInfiniteCodeArtMaxSteps(steps: number): boolean {
  return steps === CODEART_MAX_STEPS_INFINITE || steps === Number.POSITIVE_INFINITY;
}

export function normalizeCodeArtMaxSteps(raw: unknown): number {
  if (raw === CODEART_MAX_STEPS_INFINITE || raw === Number.POSITIVE_INFINITY) {
    return CODEART_MAX_STEPS_INFINITE;
  }
  if (typeof raw !== 'number' || !Number.isFinite(raw) || raw < 0) {
    return DEFAULT_CODEART_MAX_STEPS;
  }
  return Math.max(1, Math.min(30, Math.floor(raw)));
}

export function isAgentAccessMode(value: unknown): value is AgentAccessMode {
  return typeof value === 'string' && (AGENT_ACCESS_MODE_IDS as readonly string[]).includes(value);
}

export function accessModeMeta(mode: AgentAccessMode): AgentAccessModeMeta {
  return AGENT_ACCESS_MODES.find((entry) => entry.id === mode) ?? AGENT_ACCESS_MODES[2];
}

export function isDockerizableProvider(id: ProviderId): id is DockerizableProvider {
  return (DOCKERIZABLE_PROVIDERS as readonly ProviderId[]).includes(id);
}

export function resolveEffectiveExecutionPolicy(
  provider: ProviderId,
  settings?: Pick<Settings, 'agentSecurity' | 'experimental'>,
  options?: Pick<ProviderOptions, 'accessMode' | 'dockerized' | 'codeArt'>,
): EffectiveExecutionPolicy {
  const sec = settings?.agentSecurity;
  const docker = sec?.docker;
  const exp = settings?.experimental;

  const accessMode: AgentAccessMode = isAgentAccessMode(options?.accessMode)
    ? options.accessMode
    : isAgentAccessMode(sec?.defaultAccessMode)
      ? sec.defaultAccessMode
      : DEFAULT_ACCESS_MODE;

  const dockerForcedByMode = accessMode === 'container-only' || accessMode === 'container-host-info';
  const providerDocker = docker?.providers?.[provider];
  const requestedDocker =
    typeof options?.dockerized === 'boolean'
      ? options.dockerized
      : typeof providerDocker === 'boolean'
        ? providerDocker
        : Boolean(docker?.enabled);

  const dockerized = dockerForcedByMode || requestedDocker;
  const codeArt = typeof options?.codeArt === 'boolean' ? options.codeArt : Boolean(exp?.codeArt);

  return {
    accessMode,
    dockerized,
    dockerForcedByMode,
    dockerImage: docker?.image?.trim() || DEFAULT_DOCKER_IMAGE,
    dockerMemoryLimit: docker?.memoryLimit?.trim() || undefined,
    dockerCpuLimit: docker?.cpuLimit?.trim() || undefined,
    dockerPidsLimit:
      typeof docker?.pidsLimit === 'number' && Number.isFinite(docker.pidsLimit) && docker.pidsLimit >= 32
        ? Math.floor(docker.pidsLimit)
        : 256,
    dockerNetwork: docker?.network === 'none' ? 'none' : 'bridge',
    codeArt,
    codeArtRuntime: exp?.codeArtRuntime ?? 'auto',
    codeArtMaxSteps: normalizeCodeArtMaxSteps(exp?.codeArtMaxSteps),
    codeArtPersistTools: exp?.codeArtPersistTools !== false,
    codeArtTimeoutMs:
      typeof exp?.codeArtTimeoutMs === 'number' && Number.isFinite(exp.codeArtTimeoutMs)
        ? Math.max(5_000, Math.min(300_000, Math.floor(exp.codeArtTimeoutMs)))
        : DEFAULT_CODEART_TIMEOUT_MS,
  };
}

export interface PolicyValidationResult {
  allowed: boolean;
  violations: string[];
}

interface SecurityRule {
  id: string;
  reason: string;
  pattern: RegExp;
}

/** Root-Exploit- und Privilege-Escalation-Muster: in ALLEN 4 Modi verboten (auch in `unlimited`). */
const ROOT_EXPLOIT_RULES: readonly SecurityRule[] = [
  {
    id: 'priv-escalation-cli',
    reason: 'Privilege-Escalation-Befehl (sudo/su/pkexec/doas/run0) ist verboten.',
    pattern: /(?:^|[;&|(`{\s])(?:sudo|pkexec|doas|dzdo|run0)\b|(?:^|[;&|(`{\s])su(?:\s+-|\s+root|\s*$)/im,
  },
  {
    id: 'suid-sgid-bit',
    reason: 'Setzen von SUID/SGID-Bits (chmod +s / 4xxx / 2xxx) ist als Root-Exploit verboten.',
    pattern: /\bchmod\s+(?:[^\n;]*[uga]*\+s|[^\n;]*\b[2467][0-7]{3}\b)/i,
  },
  {
    id: 'setuid-syscall',
    reason: 'Direkter UID-0-/Privilege-Escalation-Aufruf (setuid/setresuid/setreuid) ist verboten.',
    pattern: /\b(?:setuid|seteuid|setreuid|setresuid|setgid|setresgid)\s*\(\s*0\b/i,
  },
  {
    id: 'namespace-escape',
    reason: 'Namespace-/Container-Escape (nsenter/unshare root/chroot/pivot_root) ist verboten.',
    pattern: /\b(?:nsenter|pivot_root|chroot)\b|\bunshare\b[^\n;]*(?:--map-root-user|-r\b|--user\b[^\n;]*-r\b)/i,
  },
  {
    id: 'kernel-module-mount',
    reason: 'Kernel-Modul-/Mount-Manipulation (insmod/modprobe/mount/kexec/sysctl -w) ist verboten.',
    pattern:
      /(?:^|[;&|(`{\s])(?:insmod|modprobe|rmmod|kexec|mount|umount)\b|\bsysctl\s+-w\b|\/proc\/sys\/kernel\/(?:core_pattern|modprobe)/i,
  },
  {
    id: 'cgroup-or-proc-exploit',
    reason: 'Cgroup-Release-Agent / /dev/mem / /dev/kmem / Ptrace-Exploit ist verboten.',
    pattern:
      /release_agent|notify_on_release|\/dev\/(?:k?mem|port)\b|\bptrace\s*\(|PTRACE_(?:ATTACH|POKETEXT|SETREGS)|dirtycow|dirtypipe/i,
  },
  {
    id: 'privileged-container-escape',
    reason: 'Privilegierter Container-Start / Host-Root-Mount (--privileged, -v /:/, --pid=host) ist verboten.',
    pattern:
      /\b(?:docker|podman|nerdctl|ctr)\b[^\n;]*(?:--privileged|--pid\s*=\s*host|-v\s+\/:\/|--volume[=\s]+\/:\/|--cap-add\s*=?\s*(?:ALL|SYS_ADMIN|SYS_PTRACE|DAC_OVERRIDE))/i,
  },
  {
    id: 'raw-block-device',
    reason: 'Direkter Schreibzugriff auf Blockgeräte (/dev/sd*, /dev/nvme*, /dev/vd*) ist verboten.',
    pattern: /(?:of=|>\s*)\/dev\/(?:sd[a-z]|nvme\d|vd[a-z]|hd[a-z]|mmcblk\d)/i,
  },
];

/** Docker-Socket-Sperre: aktiv in `container-only`, `container-host-info`, `user-restricted`. */
const DOCKER_SOCKET_RULES: readonly SecurityRule[] = [
  {
    id: 'docker-socket-access',
    reason: 'Zugriff auf Docker-/Podman-/Containerd-Sockets ist in diesem Zugriffsmodus gesperrt.',
    pattern:
      /\/(?:var\/)?run\/(?:user\/\d+\/)?(?:docker|podman\/podman|containerd\/containerd)\.sock\b|\bDOCKER_HOST\b|\bCONTAINER_HOST\b|unix:\/\/[^\s'"]*docker\.sock/i,
  },
];

/** Distro- & Systemschutz: aktiv in `container-only`, `container-host-info`, `user-restricted`. */
const DISTRO_PROTECTION_RULES: readonly SecurityRule[] = [
  {
    id: 'distro-package-manager',
    reason: 'Distro-Paketmanager (pacman/apt/dpkg/dnf/yum/rpm/zypper/apk/emerge) sind durch den Distro-Schutz gesperrt.',
    pattern:
      /(?:^|[;&|(`{\s])(?:pacman|yay|paru|apt-get|apt|dpkg|dnf|yum|rpm|zypper|apk|emerge|xbps-install|nixos-rebuild)\b[^\n;]*(?:-[SRU]|install|remove|purge|upgrade|dist-upgrade|autoremove|add|del|switch)/i,
  },
  {
    id: 'systemd-and-boot',
    reason: 'Systemd-Dienständerungen, Bootloader- und Partitionierungstools sind durch den Distro-Schutz gesperrt.',
    pattern:
      /(?:^|[;&|(`{\s])(?:systemctl\s+(?:enable|disable|start|stop|restart|mask|unmask|daemon-reload)|mkfs(?:\.\w+)?|fdisk|gdisk|parted|grub-install|update-grub|bootctl|efibootmgr)\b/i,
  },
  {
    id: 'distro-system-path-write',
    reason: 'Schreibzugriff auf geschützte Distro-/Systempfade (/etc, /usr, /boot, /var/lib/pacman|dpkg|apt|rpm) ist gesperrt.',
    pattern:
      /(?:>|tee\s+(?:-a\s+)?|cp\s+[^\n;]+|mv\s+[^\n;]+|rm\s+[^\n;]+|writeFile(?:Sync)?\s*\(\s*['"`]|open\s*\(\s*['"`])\/(?:etc|usr|boot|sbin|bin|lib64?|var\/lib\/(?:pacman|dpkg|apt|rpm))\//i,
  },
  {
    id: 'destructive-root-rm',
    reason: 'Destruktives Löschen von Wurzel-/Systemverzeichnissen (rm -rf /) ist gesperrt.',
    pattern: /\brm\s+[^\n;]*-[^\n;]*r[^\n;]*\s+\/(?:\s|$|[;&|*]|\b(?:etc|usr|boot|var|lib|bin|sbin|home)\b)/i,
  },
];

/** Container-Only-Schutz: verhindert Host-Telemetrie-Zugriffsversuche im striktesten Modus. */
const CONTAINER_ONLY_RULES: readonly SecurityRule[] = [
  {
    id: 'host-info-disallowed',
    reason: 'Im Modus „Nur Docker-Container“ ist das Abrufen von Host-PC-Infos nicht erlaubt.',
    pattern: /\/host-info\/|quorum-host-info\.json/i,
  },
];

/** Prüft Code oder Shell-Befehle gegen die Regeln des aktiven Zugriffsmodus (Defense-in-Depth zusätzlich zu Kernel/Docker). */
export function validateCommandOrCode(code: string, accessMode: AgentAccessMode): PolicyValidationResult {
  const violations: string[] = [];
  const check = (rules: readonly SecurityRule[]) => {
    for (const rule of rules) {
      if (rule.pattern.test(code)) {
        violations.push(`[${rule.id}] ${rule.reason}`);
      }
    }
  };

  // Root-Exploits sind in ALLEN 4 Modi verboten (einschließlich `unlimited`).
  check(ROOT_EXPLOIT_RULES);

  if (accessMode !== 'unlimited') {
    check(DOCKER_SOCKET_RULES);
    check(DISTRO_PROTECTION_RULES);
  }

  if (accessMode === 'container-only') {
    check(CONTAINER_ONLY_RULES);
  }

  return { allowed: violations.length === 0, violations };
}

/** Kurze System-Prompt-Information über den aktiven Sicherheits- und Container-Modus. */
export function securityPolicyPrompt(accessMode: AgentAccessMode, dockerized: boolean): string {
  switch (accessMode) {
    case 'container-only':
      return [
        '[Quorum Security Policy: container-only (Docker)]',
        'You are running strictly isolated inside a Docker container.',
        'Only the active project workspace and your isolated container home are accessible.',
        'Host filesystem, host PC telemetry, Docker socket, and root privileges are strictly disabled.',
      ].join(' ');
    case 'container-host-info':
      return [
        '[Quorum Security Policy: container-host-info (Docker + Read-Only Host Info)]',
        'You are running isolated inside a Docker container with no write access to the host system.',
        'Read-only host PC telemetry is available at `/run/quorum-host-info.json` (env `QUORUM_HOST_INFO`) and `/host-info/` (os-release, cpuinfo, meminfo, loadavg, uptime, version, thermal).',
        'Docker socket, host modifications, and privilege escalation are strictly forbidden.',
      ].join(' ');
    case 'user-restricted':
      return [
        `[Quorum Security Policy: user-restricted (${dockerized ? 'Dockerized' : 'Host Sandbox'})]`,
        'You have normal user-level workspace access with Distro Protection (OS/system directories and package managers are protected), Docker Socket Lock (docker/podman sockets are blocked), and Root Exploit Prevention.',
        'Do not attempt privilege escalation, distro modifications, or Docker socket access.',
      ].join(' ');
    case 'unlimited':
      return [
        `[Quorum Security Policy: unlimited (${dockerized ? 'Dockerized' : 'Host User Access'})]`,
        'You have unrestricted normal user-level access.',
        'The ONLY strictly forbidden actions are root exploits and privilege escalation (no sudo/su/pkexec, SUID/SGID abuse, kernel/namespace/container breakouts; enforced via NO_NEW_PRIVS).',
      ].join(' ');
  }
}
