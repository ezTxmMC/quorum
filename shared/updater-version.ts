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
    if (remote.channel === 'release') {
      return baseDiff >= 0;
    }
    return current.channel === 'dev' ? baseDiff >= 0 : baseDiff > 0;
  }

  return baseDiff >= 0;
}
