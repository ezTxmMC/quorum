// Native desktop updater for Quorum GPUI (.AppImage, .deb, .dmg, .exe, .zip) with SHA-256 verification.
import { spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { createReadStream, createWriteStream } from 'node:fs';
import { access, chmod, copyFile, mkdir, readFile, rename, rm, stat, symlink, utimes, writeFile } from 'node:fs/promises';
import { homedir } from 'node:os';
import { basename, dirname, join } from 'node:path';
import { Readable } from 'node:stream';
import { pipeline } from 'node:stream/promises';
import type { UpdateChannel } from '../shared/types';
import {
  normalizeSha256,
  parseReleaseTag,
  parseSha256Sums,
  shouldOfferUpdate,
} from '../shared/updater-version';

const RELEASES_API = 'https://api.github.com/repos/ezTxmMC/quorum/releases?per_page=30';
const STALE_ENV_VARS = new Set([
  'APPDIR',
  'APPIMAGE',
  'ARGV0',
  'OWD',
  'TARGET_APPIMAGE',
  'REDIRECT_APPIMAGE',
  'QUORUM_RESOURCES',
  'QUORUM_NODE',
  'QUORUM_APP_PID',
  'GIO_LAUNCHED_DESKTOP_FILE',
  'GIO_LAUNCHED_DESKTOP_FILE_PID',
]);

export interface GithubReleaseAsset {
  name: string;
  browser_download_url: string;
  size: number;
  digest?: string | null;
}

interface GithubRelease {
  tag_name: string;
  html_url: string;
  body?: string;
  draft?: boolean;
  prerelease?: boolean;
  published_at?: string;
  assets?: GithubReleaseAsset[];
}

interface InstalledUpdateMeta {
  version: string;
  sha256: string;
}

interface PendingRelease {
  tag: string;
  version: string;
  notes: string;
  htmlUrl: string;
  publishedAt?: string;
  asset?: GithubReleaseAsset;
  remoteSha256?: string;
  downloadedPath?: string;
  downloadedSha256?: string;
}

export interface UpdaterDeps {
  root: string;
  assets: string;
  getChannel: () => UpdateChannel;
  emit: (channel: string, payload: unknown) => void;
}

export interface DesktopUpdater {
  resetChannel: () => void;
  check: () => Promise<Record<string, unknown>>;
  download: () => Promise<Record<string, unknown>>;
  install: (language?: string) => Promise<Record<string, unknown>>;
}

function isSystemDebInstall(assetsDir: string): boolean {
  return process.platform === 'linux'
    && !process.env.APPIMAGE
    && (assetsDir.startsWith('/opt/') || assetsDir.startsWith('/usr/'));
}

export function pickReleaseAsset(
  list: GithubReleaseAsset[] | undefined,
  assetsDir = '',
): GithubReleaseAsset | undefined {
  if (!list?.length) {
    return undefined;
  }
  const plat = process.platform;
  if (plat === 'linux') {
    const order = isSystemDebInstall(assetsDir) ? ['.deb', '.AppImage'] : ['.AppImage', '.deb'];
    return list.find((a) => a.name.endsWith(order[0]))
      ?? list.find((a) => a.name.endsWith(order[1]));
  }
  if (plat === 'win32') {
    const own = list.filter((a) => /-win-/i.test(a.name) && !/^quorum-cli-/i.test(a.name));
    return own.find((a) => a.name.toLowerCase().endsWith('.exe'))
      ?? own.find((a) => a.name.toLowerCase().endsWith('.zip'))
      ?? list.find((a) => a.name.toLowerCase().endsWith('.exe'));
  }
  if (plat === 'darwin') {
    const own = list.filter((a) => /-mac-/i.test(a.name) && !/^quorum-cli-/i.test(a.name));
    return own.find((a) => a.name.toLowerCase().endsWith('.dmg'))
      ?? own.find((a) => a.name.toLowerCase().endsWith('.zip'));
  }
  return undefined;
}

function sha256File(filePath: string): Promise<string> {
  return new Promise((resolve, reject) => {
    const hash = createHash('sha256');
    const stream = createReadStream(filePath);
    stream.on('data', (chunk) => hash.update(chunk));
    stream.once('error', reject);
    stream.once('end', () => resolve(hash.digest('hex')));
  });
}

function detachedEnvironment(): NodeJS.ProcessEnv {
  const mount = process.env.APPDIR;
  const isStale = (entry: string) => entry.startsWith('/tmp/.mount_') || (Boolean(mount) && entry.startsWith(mount ?? ''));
  const clean: NodeJS.ProcessEnv = {};
  for (const [name, value] of Object.entries(process.env)) {
    if (value === undefined || STALE_ENV_VARS.has(name)) {
      continue;
    }
    const kept = value.split(':').filter((entry) => !isStale(entry));
    if (kept.length > 0 || value === '') {
      clean[name] = kept.join(':');
    }
  }
  return clean;
}

function openExternalTarget(target: string): void {
  const cmd = process.platform === 'darwin' ? 'open' : process.platform === 'win32' ? 'cmd' : 'xdg-open';
  const args = process.platform === 'win32' ? ['/C', 'start', '', target] : [target];
  spawn(cmd, args, { detached: true, stdio: 'ignore', env: detachedEnvironment() }).unref();
}

export function createDesktopUpdater(deps: UpdaterDeps): DesktopUpdater {
  const { root, assets, getChannel, emit } = deps;
  const metaPath = join(root, 'update-meta.json');
  let lastEtag: string | undefined;
  let cachedReleases: GithubRelease[] | undefined;
  let cachedAppImageHash: { path: string; mtimeMs: number; sha256: string } | undefined;
  let latest: PendingRelease | null = null;

  async function readCurrentVersion(): Promise<string> {
    try {
      const pkg = JSON.parse(await readFile(join(assets, 'package.json'), 'utf8')) as { version?: string };
      return pkg.version ?? '1.0.0';
    } catch {
      return '1.0.0';
    }
  }

  async function readInstalledMeta(): Promise<InstalledUpdateMeta | undefined> {
    try {
      const parsed = JSON.parse(await readFile(metaPath, 'utf8')) as Partial<InstalledUpdateMeta>;
      const sha256 = normalizeSha256(parsed.sha256);
      if (typeof parsed.version === 'string' && sha256) {
        return { version: parsed.version, sha256 };
      }
    } catch {
      /* metadata not present yet */
    }
    return undefined;
  }

  async function saveInstalledMeta(version: string | undefined, sha256: string | undefined): Promise<void> {
    const cleanHash = normalizeSha256(sha256);
    if (!version || !cleanHash) {
      return;
    }
    try {
      await mkdir(root, { recursive: true });
      await writeFile(
        metaPath,
        JSON.stringify({ version: version.replace(/^v/i, ''), sha256: cleanHash }),
        'utf8',
      );
    } catch {
      /* non-critical metadata */
    }
  }

  async function resolveLocalSha256(currentVersion: string): Promise<string | undefined> {
    const appImagePath = process.env.APPIMAGE;
    if (appImagePath) {
      try {
        const st = await stat(appImagePath);
        if (cachedAppImageHash && cachedAppImageHash.path === appImagePath && cachedAppImageHash.mtimeMs === st.mtimeMs) {
          return cachedAppImageHash.sha256;
        }
        const sha256 = await sha256File(appImagePath);
        cachedAppImageHash = { path: appImagePath, mtimeMs: st.mtimeMs, sha256 };
        return sha256;
      } catch {
        /* fall through to metadata */
      }
    }
    const meta = await readInstalledMeta();
    if (meta && meta.version === currentVersion.replace(/^v/i, '')) {
      return meta.sha256;
    }
    return undefined;
  }

  async function resolveRemoteSha256(release: GithubRelease, asset: GithubReleaseAsset): Promise<string | undefined> {
    const fromDigest = normalizeSha256(asset.digest);
    if (fromDigest) {
      return fromDigest;
    }
    const sums = (release.assets ?? []).find((entry) => entry.name.toUpperCase() === 'SHA256SUMS.TXT');
    if (!sums?.browser_download_url) {
      return undefined;
    }
    try {
      const res = await fetch(sums.browser_download_url, {
        headers: { 'User-Agent': 'Quorum-Desktop' },
      });
      if (!res.ok) {
        return undefined;
      }
      return parseSha256Sums(await res.text(), asset.name);
    } catch {
      return undefined;
    }
  }

  async function handOverToNativeUpdater(
    filePath: string,
    target: string,
    binLink: string,
    language: string,
  ): Promise<boolean> {
    const source = join(assets, 'native/bin/quorum-updater');
    const copy = join(root, 'updates', 'quorum-updater');
    try {
      await mkdir(dirname(copy), { recursive: true });
      const [srcStat, dstStat] = await Promise.all([stat(source), stat(copy).catch(() => undefined)]);
      if (!dstStat || dstStat.size !== srcStat.size || Math.floor(dstStat.mtimeMs) !== Math.floor(srcStat.mtimeMs)) {
        await copyFile(source, copy);
        await chmod(copy, 0o755);
        await utimes(copy, srcStat.atime, srcStat.mtime).catch(() => undefined);
      }
    } catch {
      return false;
    }
    const appPid = process.env.QUORUM_APP_PID || String(process.ppid || process.pid);
    const args = [
      '--source', filePath,
      '--target', target,
      '--pid', appPid,
      '--link', binLink,
      '--lang', language === 'de' ? 'de' : 'en',
    ];
    return new Promise((resolve) => {
      const child = spawn(copy, args, {
        detached: true,
        stdio: 'ignore',
        env: detachedEnvironment(),
      });
      child.once('error', () => resolve(false));
      child.once('spawn', () => {
        child.unref();
        resolve(true);
      });
    });
  }

  async function installAppImage(filePath: string, language: string): Promise<Record<string, unknown>> {
    const target = process.env.APPIMAGE || join(homedir(), '.local', 'share', 'quorum', 'Quorum.AppImage');
    const binLink = join(homedir(), '.local', 'bin', 'quorum');
    if (await handOverToNativeUpdater(filePath, target, binLink, language)) {
      return {
        quitRequired: true,
        message: language === 'de'
          ? 'Update wird installiert – Quorum startet gleich neu.'
          : 'Installing update – Quorum will restart shortly.',
      };
    }

    // Fallback when native quorum-updater binary is unavailable: swap atomically and relaunch after exit.
    await mkdir(dirname(target), { recursive: true });
    await chmod(filePath, 0o755);
    try {
      await rename(filePath, target);
    } catch (renameErr) {
      if ((renameErr as NodeJS.ErrnoException)?.code !== 'EXDEV') {
        throw renameErr;
      }
      await copyFile(filePath, `${target}.new`);
      await chmod(`${target}.new`, 0o755);
      await rename(`${target}.new`, target);
      await rm(filePath, { force: true });
    }
    await mkdir(dirname(binLink), { recursive: true });
    await rm(binLink, { force: true });
    await symlink(target, binLink).catch(() => undefined);

    const appPid = process.env.QUORUM_APP_PID || String(process.ppid || process.pid);
    const relaunchScript = join(root, 'updates', 'apply-update.sh');
    const scriptContent = `#!/usr/bin/env bash
app="$1"; pid="$2"
for _ in $(seq 1 1800); do kill -0 "$pid" 2>/dev/null || break; sleep 0.05; done
if kill -0 "$pid" 2>/dev/null; then exit 0; fi
setsid "$app" >/dev/null 2>&1 &
`;
    await writeFile(relaunchScript, scriptContent, { mode: 0o755 });
    const child = spawn('/bin/bash', [relaunchScript, target, appPid], {
      detached: true,
      stdio: 'ignore',
      env: detachedEnvironment(),
    });
    child.unref();
    return {
      quitRequired: true,
      message: language === 'de'
        ? 'Update installiert – Quorum startet neu.'
        : 'Update installed – restarting Quorum.',
    };
  }

  return {
    resetChannel() {
      latest = null;
    },

    async check(): Promise<Record<string, unknown>> {
      const current = await readCurrentVersion();
      const channel = getChannel();
      const headers: Record<string, string> = {
        Accept: 'application/vnd.github+json',
        'User-Agent': 'Quorum-Desktop',
      };
      if (lastEtag && cachedReleases) {
        headers['If-None-Match'] = lastEtag;
      }
      const res = await fetch(RELEASES_API, { headers });
      let releases: GithubRelease[];
      if (res.status === 304 && cachedReleases) {
        releases = cachedReleases;
      } else if (!res.ok) {
        if (res.status === 404) {
          latest = null;
          const payload = { status: 'up-to-date', latestVersion: current };
          emit('update:status', payload);
          return payload;
        }
        throw new Error(`GitHub-API Fehler (${res.status})`);
      } else {
        releases = (await res.json()) as GithubRelease[];
        const etag = res.headers.get('etag');
        if (etag) {
          lastEtag = etag;
          cachedReleases = releases;
        }
      }

      const matching = releases
        .filter((r) => !r.draft && Boolean(r.tag_name))
        .filter((r) => {
          const parsed = parseReleaseTag(r.tag_name);
          if (!parsed) {
            return false;
          }
          if (channel === 'dev') {
            return true;
          }
          if (channel === 'beta') {
            return parsed.channel === 'beta' || parsed.channel === 'release';
          }
          return parsed.channel === 'release' && !r.prerelease;
        })
        .map((release) => ({ release, asset: pickReleaseAsset(release.assets, assets) }))
        .filter((entry): entry is { release: GithubRelease; asset: GithubReleaseAsset } => Boolean(entry.asset));

      const chosen = matching[0];
      if (!chosen) {
        latest = null;
        const payload = { status: 'up-to-date', latestVersion: current };
        emit('update:status', payload);
        return payload;
      }

      const remoteSha256 = await resolveRemoteSha256(chosen.release, chosen.asset);
      const localSha256 = await resolveLocalSha256(current);
      const hasUpdate = shouldOfferUpdate({
        remoteTag: chosen.release.tag_name,
        currentVersion: current,
        targetChannel: channel,
        remoteSha256,
        localSha256,
      });

      if (!hasUpdate) {
        latest = null;
        const payload = { status: 'up-to-date', latestVersion: current };
        emit('update:status', payload);
        return payload;
      }

      const version = chosen.release.tag_name.replace(/^v/i, '');
      const notes = (chosen.release.body ?? '').slice(0, 4000);
      latest = {
        tag: chosen.release.tag_name,
        version,
        notes,
        htmlUrl: chosen.release.html_url,
        publishedAt: chosen.release.published_at,
        asset: chosen.asset,
        remoteSha256,
      };
      const payload = {
        status: 'available',
        latestVersion: version,
        tag: chosen.release.tag_name,
        assetSize: chosen.asset?.size ?? 0,
        publishedAt: chosen.release.published_at ?? null,
        notes,
      };
      emit('update:status', payload);
      return payload;
    },

    async download(): Promise<Record<string, unknown>> {
      if (!latest) {
        await this.check();
      }
      if (!latest) {
        return { status: 'up-to-date' };
      }
      if (!latest.asset) {
        const payload = { status: 'ready', latestVersion: latest.version, progress: { percent: 100 } };
        emit('update:status', payload);
        return payload;
      }
      const updatesDir = join(root, 'updates');
      await mkdir(updatesDir, { recursive: true });
      const dest = join(updatesDir, basename(latest.asset.name));
      const tempDest = `${dest}.part`;
      const res = await fetch(latest.asset.browser_download_url, {
        headers: { 'User-Agent': 'Quorum-Desktop' },
      });
      if (!res.ok || !res.body) {
        throw new Error(`Download fehlgeschlagen (${res.status})`);
      }

      const total = Number(res.headers.get('content-length')) || latest.asset.size || 0;
      const hash = createHash('sha256');
      let received = 0;
      let lastPercent = -1;
      let lastEmitAt = 0;
      const startedAt = Date.now();
      const reader = res.body.getReader();
      const out = createWriteStream(tempDest, { highWaterMark: 1024 * 1024 });
      const stream = new Readable({
        async read() {
          const { done, value } = await reader.read();
          if (done) {
            this.push(null);
            return;
          }
          const buf = Buffer.from(value);
          hash.update(buf);
          received += buf.byteLength;
          if (total > 0) {
            const pct = Math.min(100, Math.round((received / total) * 100));
            const now = Date.now();
            if (pct !== lastPercent || now - lastEmitAt >= 250) {
              lastPercent = pct;
              lastEmitAt = now;
              const elapsedSecs = Math.max(0.1, (now - startedAt) / 1000);
              const bytesPerSecond = Math.round(received / elapsedSecs);
              emit('updater:progress', {
                percent: pct,
                transferred: received,
                total,
                bytesPerSecond,
              });
            }
          }
          this.push(buf);
        },
      });
      try {
        await pipeline(stream, out);
      } catch (err) {
        await rm(tempDest, { force: true }).catch(() => undefined);
        throw err;
      }

      const actualSha256 = hash.digest('hex');
      const expectedSha256 = normalizeSha256(latest.remoteSha256);
      if (expectedSha256 && actualSha256 !== expectedSha256) {
        await rm(tempDest, { force: true }).catch(() => undefined);
        throw new Error('Die Prüfsumme des Downloads stimmt nicht – Update verworfen.');
      }

      await rename(tempDest, dest);
      if (process.platform === 'linux') {
        await chmod(dest, 0o755).catch(() => undefined);
      }
      latest.downloadedPath = dest;
      latest.downloadedSha256 = actualSha256;
      const payload = { status: 'ready', latestVersion: latest.version, progress: { percent: 100 } };
      emit('update:status', payload);
      return payload;
    },

    async install(language = 'de'): Promise<Record<string, unknown>> {
      if (!latest?.downloadedPath) {
        const target = latest?.htmlUrl ?? 'https://github.com/ezTxmMC/quorum/releases';
        openExternalTarget(target);
        return { openedUrl: target, message: 'GitHub-Release im Browser geöffnet.' };
      }
      const filePath = latest.downloadedPath;
      await access(filePath);
      await saveInstalledMeta(latest.version, latest.downloadedSha256 ?? latest.remoteSha256);

      if (process.platform === 'linux' && filePath.endsWith('.AppImage')) {
        return installAppImage(filePath, language);
      }
      if (process.platform === 'win32' && filePath.toLowerCase().endsWith('.exe')) {
        const started = await new Promise<boolean>((resolve) => {
          const installer = spawn(filePath, [], { detached: true, stdio: 'ignore' });
          installer.once('error', () => resolve(false));
          installer.once('spawn', () => {
            installer.unref();
            resolve(true);
          });
        });
        if (started) {
          return {
            quitRequired: true,
            message: language === 'de'
              ? 'Installer gestartet – Quorum wird für das Update beendet.'
              : 'Installer launched – closing Quorum to apply the update.',
          };
        }
      }
      openExternalTarget(filePath);
      return {
        openedUrl: filePath,
        message: `Update-Paket geöffnet: ${basename(filePath)}`,
      };
    },
  };
}
