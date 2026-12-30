import type { UpdateChannel } from './types';

export interface ParsedReleaseTag {
  base: string;
  channel: UpdateChannel;
  id: string | number;
}

export function parseReleaseTag(tag: string): ParsedReleaseTag | null {
  const clean = tag.trim().replace(/^v/i, '');
  const devMatch = /^(\d+\.\d+\.\d+)-dev\.([0-9a-fA-F]+)$/.exec(clean);
  if (devMatch) {
    return { base: devMatch[1], channel: 'dev', id: devMatch[2].toLowerCase() };
  }
  const betaMatch = /^(\d+\.\d+\.\d+)-beta\.(\d+)$/.exec(clean);
  if (betaMatch) {
    return { base: betaMatch[1], channel: 'beta', id: Number.parseInt(betaMatch[2], 10) };
  }
  const releaseMatch = /^(\d+\.\d+\.\d+)-release\.(\d+)$/.exec(clean);
  if (releaseMatch) {
    return { base: releaseMatch[1], channel: 'release', id: Number.parseInt(releaseMatch[2], 10) };
  }
  const semverMatch = /^(\d+\.\d+\.\d+)$/.exec(clean);
  if (semverMatch) {
    return { base: semverMatch[1], channel: 'release', id: 0 };
  }
  return null;
}

export function compareSemverBase(a: string, b: string): number {
  const left = a.split('.').map((part) => Number.parseInt(part, 10) || 0);
  const right = b.split('.').map((part) => Number.parseInt(part, 10) || 0);
  const length = Math.max(left.length, right.length);
  for (let i = 0; i < length; i++) {
    const diff = (left[i] ?? 0) - (right[i] ?? 0);
    if (diff !== 0) {
      return diff;
    }
  }
  return 0;
}

export function isNewerVersion(remoteTag: string, currentVersion: string, targetChannel: UpdateChannel): boolean {
  const remote = parseReleaseTag(remoteTag);
  if (!remote) {
    return false;
  }
  if (targetChannel === 'release' && remote.channel !== 'release') {
    return false;
  }
  if (targetChannel === 'beta' && remote.channel === 'dev') {
    return false;
  }
  const current = parseReleaseTag(currentVersion);
  if (!current) {
    return true;
  }

  const baseDiff = compareSemverBase(remote.base, current.base);

  if (remote.channel === current.channel) {
    if (baseDiff !== 0) {
      return baseDiff > 0;
    }
    if (remote.channel === 'dev') {
      return String(remote.id) !== String(current.id);
    }
    return Number(remote.id) > Number(current.id);
  }

  if (targetChannel === 'dev') {
    return baseDiff >= 0;
  }

  if (targetChannel === 'beta') {
    return baseDiff >= 0;
  }

  return baseDiff >= 0;
}

export function isSameReleaseVersion(remoteTag: string, currentVersion: string): boolean {
  const remote = parseReleaseTag(remoteTag);
  const current = parseReleaseTag(currentVersion);
  if (!remote || !current) {
    return false;
  }
  return (
    remote.channel === current.channel &&
    compareSemverBase(remote.base, current.base) === 0 &&
    String(remote.id) === String(current.id)
  );
}

/** Extrahiert den 64-stelligen SHA-256-Hash für ein Release-Asset aus einer SHA256SUMS.txt. */
export function parseSha256Sums(content: string, assetName: string): string | undefined {
  for (const rawLine of content.split(/\r?\n/)) {
    const line = rawLine.trim();
    if (!line || line.startsWith('#')) {
      continue;
    }
    const match = /^([0-9a-fA-F]{64})\s+\*?(.+)$/.exec(line);
    if (!match) {
      continue;
    }
    const file = match[2].trim();
    const base = file.split(/[\\/]/).pop() ?? file;
    if (file === assetName || base === assetName) {
      return match[1].toLowerCase();
    }
  }
  return undefined;
}

export function normalizeSha256(value: string | null | undefined): string | undefined {
  if (!value) {
    return undefined;
  }
  const clean = value
    .trim()
    .replace(/^sha256:/i, '')
    .toLowerCase();
  return /^[0-9a-f]{64}$/.test(clean) ? clean : undefined;
}

export interface UpdateOfferInput {
  remoteTag: string;
  currentVersion: string;
  targetChannel: UpdateChannel;
  remoteSha256?: string;
  localSha256?: string;
}

/**
 * Entscheidet, ob ein Release als Update angeboten wird:
 * - Regulär neuere SemVer-/Kanal-Version, ODER
 * - Gleiche Version (z. B. neu gebautes 1.0.0-beta.2), wenn sich der SHA-256-Hash des Pakets geändert hat.
 */
export interface ReleaseAssetLike {
  name: string;
  browser_download_url: string;
  size: number;
  digest?: string | null;
}

export interface PickReleaseAssetOptions {
  platform: string;
  arch?: string;
  isSystemDeb?: boolean;
}

/** Selects the best release package for the current OS and architecture. */
export function pickReleaseAssetForPlatform<T extends ReleaseAssetLike>(
  list: T[] | undefined,
  options: PickReleaseAssetOptions,
): T | undefined {
  if (!list?.length) {
    return undefined;
  }
  const { platform, arch = '', isSystemDeb = false } = options;
  if (platform === 'linux') {
    const order = isSystemDeb ? ['.deb', '.AppImage'] : ['.AppImage', '.deb'];
    return list.find((a) => a.name.endsWith(order[0])) ?? list.find((a) => a.name.endsWith(order[1]));
  }
  if (platform === 'win32') {
    const own = list.filter((a) => /-win-/i.test(a.name) && !/^quorum-cli-/i.test(a.name));
    return (
      own.find((a) => a.name.toLowerCase().endsWith('.exe')) ??
      own.find((a) => a.name.toLowerCase().endsWith('.zip')) ??
      list.find((a) => a.name.toLowerCase().endsWith('.exe'))
    );
  }
  if (platform === 'darwin') {
    const own = list.filter((a) => /-mac-/i.test(a.name) && !/^quorum-cli-/i.test(a.name));
    const archToken = arch ? `-mac-${arch.toLowerCase()}` : '';
    const archMatched = archToken ? own.filter((a) => a.name.toLowerCase().includes(archToken)) : [];
    const pool = archMatched.length > 0 ? archMatched : own;
    // Prefer .zip so updates extract silently with ditto without mounting a DMG in Finder.
    return (
      pool.find((a) => a.name.toLowerCase().endsWith('.zip')) ?? pool.find((a) => a.name.toLowerCase().endsWith('.dmg'))
    );
  }
  return undefined;
}

/** Resolves the currently running macOS `.app` bundle, avoiding read-only DMG/translocation mounts. */
export function resolveMacAppTarget(assetsDir: string): string {
  const clean = assetsDir.replace(/\/+$/, '');
  const parts = clean.split('/');
  if (parts.length >= 3 && parts[parts.length - 1] === 'Resources' && parts[parts.length - 2] === 'Contents') {
    const bundle = parts.slice(0, -2).join('/');
    const isReadOnlyMount = bundle.includes('/AppTranslocation/') || bundle.startsWith('/Volumes/');
    if (bundle.toLowerCase().endsWith('.app') && !isReadOnlyMount) {
      return bundle;
    }
  }
  return '/Applications/Quorum.app';
}

export function shouldOfferUpdate(input: UpdateOfferInput): boolean {
  if (isNewerVersion(input.remoteTag, input.currentVersion, input.targetChannel)) {
    return true;
  }
  if (!isSameReleaseVersion(input.remoteTag, input.currentVersion)) {
    return false;
  }
  const remoteHash = normalizeSha256(input.remoteSha256);
  const localHash = normalizeSha256(input.localSha256);
  return Boolean(remoteHash && localHash && remoteHash !== localHash);
}
