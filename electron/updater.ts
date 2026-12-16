import { app, shell } from 'electron';
import { createReadStream, createWriteStream, promises as fsp } from 'node:fs';
import { createHash } from 'node:crypto';
import { homedir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { spawn } from 'node:child_process';
import type { UpdateAsset, UpdateChannel, UpdateInfo, UpdateProgress, UpdateState } from '../shared/types';
import { normalizeSha256, parseReleaseTag, parseSha256Sums, shouldOfferUpdate } from '../shared/updater-version';
import { dataDir } from './store';

const GITHUB_REPO = 'ezTxmMC/quorum';
const API_URL = `https://api.github.com/repos/${GITHUB_REPO}/releases?per_page=30`;
let lastEtag: string | undefined;
let cachedReleases: RawRelease[] | undefined;
let cachedAppImageHash: { path: string; mtimeMs: number; sha256: string } | undefined;

interface InstalledUpdateMeta {
  version: string;
  sha256: string;
}

function updateMetaPath(): string {
  return join(dataDir(), 'update-meta.json');
}

async function readInstalledMeta(): Promise<InstalledUpdateMeta | undefined> {
  try {
    const raw = await fsp.readFile(updateMetaPath(), 'utf8');
    const parsed = JSON.parse(raw) as Partial<InstalledUpdateMeta>;
    const sha256 = normalizeSha256(parsed.sha256);
    if (typeof parsed.version === 'string' && sha256) {
      return { version: parsed.version, sha256 };
    }
  } catch {
    /* not present yet */
  }
  return undefined;
}

async function saveInstalledMeta(version: string | undefined, sha256: string | undefined): Promise<void> {
  const cleanHash = normalizeSha256(sha256);
  if (!version || !cleanHash) {
    return;
  }
  try {
    await fsp.mkdir(dataDir(), { recursive: true });
    await fsp.writeFile(
      updateMetaPath(),
      JSON.stringify({ version: version.replace(/^v/i, ''), sha256: cleanHash }),
      'utf8',
    );
  } catch {
    /* non-critical metadata */
  }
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

async function resolveLocalSha256(currentVersion: string): Promise<string | undefined> {
  const appImagePath = process.env.APPIMAGE;
  if (appImagePath) {
    try {
      const stat = await fsp.stat(appImagePath);
      if (cachedAppImageHash && cachedAppImageHash.path === appImagePath && cachedAppImageHash.mtimeMs === stat.mtimeMs) {
        return cachedAppImageHash.sha256;
      }
      const sha256 = await sha256File(appImagePath);
      cachedAppImageHash = { path: appImagePath, mtimeMs: stat.mtimeMs, sha256 };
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

async function resolveRemoteSha256(release: RawRelease, asset: UpdateAsset): Promise<string | undefined> {
  const fromDigest = normalizeSha256(asset.digest);
  if (fromDigest) {
    return fromDigest;
  }
  const sumsAsset = (release.assets ?? []).find((entry) => entry.name.toUpperCase() === 'SHA256SUMS.TXT');
  if (!sumsAsset?.browser_download_url) {
    return undefined;
  }
  try {
    const res = await fetch(sumsAsset.browser_download_url, {
      headers: { 'User-Agent': 'Quorum-Desktop-App' },
    });
    if (!res.ok) {
      return undefined;
    }
    const text = await res.text();
    return parseSha256Sums(text, asset.name);
  } catch {
    return undefined;
  }
}

let state: UpdateState = {
  status: 'idle',
  currentVersion: app.getVersion() || '1.0.0',
  channel: 'release',
};

let eventEmitter: ((channel: string, payload: unknown) => void) | null = null;

export function setUpdaterEmitter(emitter: (channel: string, payload: unknown) => void) {
  eventEmitter = emitter;
}

function emitStatus() {
  if (eventEmitter) {
    eventEmitter('updater:status', { ...state });
  }
}

function emitProgress(p: UpdateProgress) {
  if (eventEmitter) {
    eventEmitter('updater:progress', p);
  }
}

export const parseTag = parseReleaseTag;

interface RawAsset {
  name: string;
  browser_download_url: string;
  size: number;
  content_type: string;
  digest?: string | null;
}

interface RawRelease {
  tag_name: string;
  name?: string;
  body?: string;
  prerelease: boolean;
  draft: boolean;
  published_at?: string;
  assets?: RawAsset[];
}

function pickAsset(assets: RawAsset[]): UpdateAsset | undefined {
  if (!assets || !assets.length) return undefined;
  const platform = process.platform;
  let match: RawAsset | undefined;

  if (platform === 'linux') {
    // Eine per Paket installierte App aktualisiert sich über das .deb; das AppImage ersetzte dort nur eine Kopie im Home-Ordner.
    const order = !process.env.APPIMAGE && app.isPackaged ? ['.deb', '.AppImage'] : ['.AppImage', '.deb'];
    match = assets.find((a) => a.name.endsWith(order[0])) || assets.find((a) => a.name.endsWith(order[1]));
  } else if (platform === 'win32') {
    // Der Betriebssystem-Teil im Dateinamen trennt die Windows- von den macOS-Archiven.
    const own = assets.filter((a) => /-win-/i.test(a.name));
    match = own.find((a) => a.name.endsWith('.exe')) || own.find((a) => a.name.endsWith('.zip'));
  } else if (platform === 'darwin') {
    const own = assets.filter((a) => /-mac-/i.test(a.name));
    match = own.find((a) => a.name.endsWith('.dmg')) || own.find((a) => a.name.endsWith('.zip'));
  }

  if (match) {
    return {
      name: match.name,
      downloadUrl: match.browser_download_url,
      size: match.size,
      contentType: match.content_type,
      digest: match.digest ?? undefined,
    };
  }
  return undefined;
}

export async function checkUpdate(channel: UpdateChannel = 'release'): Promise<UpdateState> {
  state = {
    ...state,
    status: 'checking',
    channel,
    error: undefined,
  };
  emitStatus();

  try {
    const headers: Record<string, string> = {
      'Accept': 'application/vnd.github.v3+json',
      'User-Agent': 'Quorum-Desktop-App',
    };
    if (lastEtag && cachedReleases) {
      headers['If-None-Match'] = lastEtag;
    }
    const res = await fetch(API_URL, { headers });

    let releases: RawRelease[];
    if (res.status === 304 && cachedReleases) {
      releases = cachedReleases;
    } else if (!res.ok) {
      if (res.status === 404) {
        state = {
          ...state,
          status: 'up-to-date',
          lastChecked: Date.now(),
        };
        emitStatus();
        return state;
      }
      throw new Error(`GitHub API Fehler (${res.status}): ${res.statusText}`);
    } else {
      releases = (await res.json()) as RawRelease[];
      const etag = res.headers.get('etag');
      if (etag) {
        lastEtag = etag;
        cachedReleases = releases;
      }
    }
    const validReleases = releases.filter((r) => !r.draft && r.tag_name);

    // Filtere nach gewähltem Kanal
    const matching = validReleases.filter((r) => {
      const p = parseTag(r.tag_name);
      if (!p) return false;
      if (channel === 'dev') return true; // Alles zulassen
      if (channel === 'beta') return p.channel === 'beta' || p.channel === 'release';
      if (channel === 'release') return p.channel === 'release' && !r.prerelease;
      return false;
    });

    // Nur Releases anbieten, für die ein passendes Paket für dieses Betriebssystem bereitsteht.
    const installable = matching.map((release) => ({ release, asset: pickAsset(release.assets ?? []) }))
      .filter((entry): entry is { release: RawRelease; asset: UpdateAsset } => Boolean(entry.asset));
    const chosen = installable[0];

    if (!chosen) {
      state = {
        ...state,
        status: 'up-to-date',
        lastChecked: Date.now(),
      };
      emitStatus();
      return state;
    }

    const latest = chosen.release;
    const asset = { ...chosen.asset };
    const p = parseTag(latest.tag_name);
    const releaseChannel = p?.channel ?? 'release';

    const remoteSha256 = await resolveRemoteSha256(latest, asset);
    if (remoteSha256) {
      asset.digest = `sha256:${remoteSha256}`;
    }
    const localSha256 = await resolveLocalSha256(state.currentVersion);

    const info: UpdateInfo = {
      version: latest.tag_name.replace(/^v/, ''),
      tag: latest.tag_name,
      channel: releaseChannel,
      name: latest.name || latest.tag_name,
      notes: latest.body || '',
      publishedAt: latest.published_at || new Date().toISOString(),
      asset,
    };

    const hasNewer = shouldOfferUpdate({
      remoteTag: latest.tag_name,
      currentVersion: state.currentVersion,
      targetChannel: channel,
      remoteSha256,
      localSha256,
    });

    if (hasNewer) {
      state = {
        ...state,
        status: 'available',
        updateInfo: info,
        lastChecked: Date.now(),
      };
    } else {
      state = {
        ...state,
        status: 'up-to-date',
        updateInfo: info,
        lastChecked: Date.now(),
      };
    }

    emitStatus();
    return state;
  } catch (err: unknown) {
    const errorMsg = err instanceof Error ? err.message : String(err);
    state = {
      ...state,
      status: 'error',
      error: errorMsg,
      lastChecked: Date.now(),
    };
    emitStatus();
    return state;
  }
}

/** Release und Prüfsumme, zu denen die heruntergeladene Datei gehört. */
let downloadedTag: string | undefined;
let downloadedSha256: string | undefined;

export async function downloadUpdate(): Promise<boolean> {
  const asset = state.updateInfo?.asset;
  if (!asset?.downloadUrl) {
    state = { ...state, status: 'error', error: 'Kein passendes Installationspaket gefunden.' };
    emitStatus();
    return false;
  }

  state = { ...state, status: 'downloading', error: undefined };
  emitStatus();

  try {
    const updatesDir = join(dataDir(), 'updates');
    await fsp.mkdir(updatesDir, { recursive: true });
    const targetFile = join(updatesDir, asset.name);

    const res = await fetch(asset.downloadUrl, {
      headers: {
        'User-Agent': 'Quorum-Desktop-App',
      },
    });

    if (!res.ok) {
      throw new Error(`Download fehlgeschlagen (${res.status}): ${res.statusText}`);
    }

    const totalBytes = Number(res.headers.get('content-length') || asset.size || 0);
    const reader = res.body?.getReader();
    if (!reader) throw new Error('Konnte Download-Strom nicht initialisieren.');

    const tempFile = targetFile + '.part';
    const writer = createWriteStream(tempFile, { highWaterMark: 1024 * 1024 });
    const hash = createHash('sha256');

    let transferred = 0;
    let lastTime = Date.now();
    let bytesSinceLast = 0;
    let bytesPerSecond = 0;

    try {
      while (true) {
        const { done, value } = await reader.read();
        if (done) break;
        if (value) {
          hash?.update(value);
          if (!writer.write(value)) {
            await new Promise<void>((resolve, reject) => {
              const onDrain = () => { writer.off('error', onError); resolve(); };
              const onError = (err: Error) => { writer.off('drain', onDrain); reject(err); };
              writer.once('drain', onDrain);
              writer.once('error', onError);
            });
          }
          transferred += value.length;
          bytesSinceLast += value.length;

          const now = Date.now();
          const elapsed = now - lastTime;
          if (elapsed >= 200) {
            bytesPerSecond = Math.round((bytesSinceLast / elapsed) * 1000);
            bytesSinceLast = 0;
            lastTime = now;
            const percent = totalBytes > 0 ? Math.round((transferred / totalBytes) * 100) : 0;
            emitProgress({ percent, transferred, total: totalBytes, bytesPerSecond });
          }
        }
      }
      await new Promise<void>((resolve, reject) => {
        writer.once('error', reject);
        writer.end(() => resolve());
      });
    } catch (error) {
      writer.destroy();
      await fsp.rm(tempFile, { force: true }).catch(() => undefined);
      throw error;
    }

    // Prüfsumme wurde on-the-fly berechnet – spart das erneute Lesen von ~160 MB nach dem Download.
    const actualSha256 = hash.digest('hex');
    const expectedSha256 = normalizeSha256(asset.digest);
    if (expectedSha256 && actualSha256 !== expectedSha256) {
      await fsp.rm(tempFile, { force: true });
      throw new Error('Die Prüfsumme des Downloads stimmt nicht – Update verworfen.');
    }
    await fsp.rename(tempFile, targetFile);
    downloadedTag = state.updateInfo?.tag;
    downloadedSha256 = actualSha256;

    // Auf Linux ausführbar machen
    if (process.platform === 'linux') {
      try {
        await fsp.chmod(targetFile, 0o755);
      } catch {
        /* ignore */
      }
    }

    state = {
      ...state,
      status: 'downloaded',
      downloadPath: targetFile,
      progress: {
        percent: 100,
        transferred: totalBytes || transferred,
        total: totalBytes || transferred,
        bytesPerSecond: 0,
      },
    };
    emitStatus();
    return true;
  } catch (err: unknown) {
    const errorMsg = err instanceof Error ? err.message : String(err);
    state = { ...state, status: 'error', error: errorMsg };
    emitStatus();
    return false;
  }
}

/** Bereits ausgetauschtes AppImage: bricht der Nutzer das Beenden ab, startet der nächste Klick nur noch neu. */
let installedAppImage: string | undefined;

/** Ohne laufenden Dienst schreibt niemand den Starter neu; dann wäre das Warten vergeblich. */
function integrationDaemonRuns(): Promise<boolean> {
  return new Promise((resolve) => {
    const probe = spawn('pgrep', ['-f', 'appimagelauncherd'], { stdio: 'ignore' });
    probe.once('error', () => resolve(false));
    probe.once('close', (code) => resolve(code === 0));
  });
}

/**
 * Wartet, bis eine Desktop-Integration (AppImageLauncher) das ausgetauschte AppImage neu eingebunden hat.
 * Sie schreibt den Starter erst einige Sekunden nach dem Austausch neu; ein Neustart davor läuft in diese Umstellung hinein.
 */
async function desktopIntegrationSettled(appImage: string, since: number): Promise<void> {
  const directory = join(homedir(), '.local', 'share', 'applications');
  const starters: string[] = [];
  for (const name of await fsp.readdir(directory).catch(() => [] as string[])) {
    if (!name.startsWith('appimagekit_') || !name.endsWith('.desktop')) {
      continue;
    }
    const content = await fsp.readFile(join(directory, name), 'utf8').catch(() => '');
    if (content.includes(appImage)) {
      starters.push(join(directory, name));
    }
  }
  if (!starters.length || !(await integrationDaemonRuns())) {
    return;
  }
  const deadline = Date.now() + 1_000;
  while (Date.now() < deadline) {
    const stats = await Promise.all(starters.map((file) => fsp.stat(file).catch(() => undefined)));
    if (stats.some((stat) => stat && stat.mtimeMs >= since)) {
      return;
    }
    await new Promise((resolve) => setTimeout(resolve, 50));
  }
}

const STALE_VARIABLES = ['APPDIR', 'APPIMAGE', 'ARGV0', 'OWD', 'TARGET_APPIMAGE', 'REDIRECT_APPIMAGE', 'CHROME_DESKTOP', 'GIO_LAUNCHED_DESKTOP_FILE', 'GIO_LAUNCHED_DESKTOP_FILE_PID'];

/**
 * Umgebung für Prozesse, die diese Instanz überleben. Das AppImage setzt Pfade in seinen eigenen Mount (Bibliotheken,
 * PATH); mit dem Ende der App verschwindet der Mount, und ein damit gestartetes AppImage scheitert schon beim Start.
 */
function detachedEnvironment(): NodeJS.ProcessEnv {
  const mount = process.env.APPDIR;
  const stale = (entry: string) => entry.startsWith('/tmp/.mount_') || (!!mount && entry.startsWith(mount));
  const environment: NodeJS.ProcessEnv = {};
  for (const [name, value] of Object.entries(process.env)) {
    if (value === undefined || STALE_VARIABLES.includes(name)) {
      continue;
    }
    const kept = value.split(':').filter((entry) => !stale(entry));
    if (kept.length > 0 || value === '') {
      environment[name] = kept.join(':');
    }
  }
  return environment;
}

/** Mitgeliefertes Update-Fenster (native/updater); fehlt in Entwicklungsständen ohne gebautes Rust-Programm. */
function bundledUpdater(): string {
  return app.isPackaged
    ? join(process.resourcesPath, 'updater', 'quorum-updater')
    : join(dirname(fileURLToPath(import.meta.url)), '..', 'native', 'bin', 'quorum-updater');
}

/**
 * Übergibt das Update an das eigenständige Update-Fenster: es wartet auf das Ende dieser App, tauscht das AppImage aus,
 * zeigt solange den Fortschritt und startet danach die neue Version. Liefert false, wenn das Programm nicht verfügbar ist.
 */
async function handOverToUpdater(filePath: string, target: string, binLink: string, language: string, switches: string[]): Promise<boolean> {
  // Aus dem AppImage heraus würde das Programm mit dem Ende der App seine eigene Datei verlieren, deshalb läuft eine Kopie.
  const source = bundledUpdater();
  const copy = join(dataDir(), 'updates', 'quorum-updater');
  try {
    await fsp.mkdir(dirname(copy), { recursive: true });
    const [srcStat, dstStat] = await Promise.all([fsp.stat(source), fsp.stat(copy).catch(() => undefined)]);
    if (!dstStat || dstStat.size !== srcStat.size || Math.floor(dstStat.mtimeMs) !== Math.floor(srcStat.mtimeMs)) {
      await fsp.copyFile(source, copy);
      await fsp.chmod(copy, 0o755);
      await fsp.utimes(copy, srcStat.atime, srcStat.mtime).catch(() => undefined);
    }
  } catch {
    return false;
  }
  const args = ['--source', filePath, '--target', target, '--pid', String(process.pid), '--link', binLink, '--lang', language, '--', ...switches];
  return new Promise((resolve) => {
    const child = spawn(copy, args, { detached: true, stdio: 'ignore', env: detachedEnvironment() });
    child.once('error', () => resolve(false));
    child.once('spawn', () => {
      child.unref();
      resolve(true);
    });
  });
}

/** Installiert das AppImage und startet erst neu, wenn die neue Version eingerichtet ist. */
async function installAppImage(filePath: string, language: string): Promise<boolean> {
  const target = process.env.APPIMAGE || join(homedir(), '.local', 'share', 'ai-hub', 'Quorum.AppImage');
  const binLink = join(homedir(), '.local', 'bin', 'quorum');
  // Ohne den Schalter startet Electron aus einem AppImage auf Systemen ohne freie User-Namespaces nicht.
  const switches = process.argv.includes('--no-sandbox') ? ['--no-sandbox'] : [];
  if (installedAppImage !== target && (await handOverToUpdater(filePath, target, binLink, language, switches))) {
    app.quit();
    return true;
  }
  // Ohne Update-Fenster: im laufenden Betrieb austauschen und danach neu starten.
  try {
    if (installedAppImage !== target) {
      state = { ...state, status: 'installing', error: undefined };
      emitStatus();
      const started = Date.now();
      await fsp.mkdir(join(target, '..'), { recursive: true });
      // Auf demselben Dateisystem ersetzt rename sofort ohne 160-MB-Kopie; nur bei EXDEV über .new kopieren.
      await fsp.chmod(filePath, 0o755);
      try {
        await fsp.rename(filePath, target);
      } catch (renameErr) {
        if ((renameErr as NodeJS.ErrnoException)?.code !== 'EXDEV') {
          throw renameErr;
        }
        await fsp.copyFile(filePath, `${target}.new`);
        await fsp.chmod(`${target}.new`, 0o755);
        await fsp.rename(`${target}.new`, target);
        await fsp.rm(filePath, { force: true });
      }
      installedAppImage = target;
      await fsp.mkdir(join(binLink, '..'), { recursive: true });
      await fsp.rm(binLink, { force: true });
      await fsp.symlink(target, binLink).catch(() => undefined);
      await desktopIntegrationSettled(target, started);
    }

    // Die neue App kann erst starten, wenn diese beendet ist (nur eine Instanz). Bricht der Nutzer das Beenden ab,
    // gibt das Skript nach 90 s auf; die neue Version ist dann trotzdem installiert und gilt ab dem nächsten Start.
    const relaunchScript = join(dataDir(), 'updates', 'apply-update.sh');
    const scriptContent = `#!/usr/bin/env bash
app="$1"; pid="$2"; shift 2
for _ in $(seq 1 1800); do kill -0 "$pid" 2>/dev/null || break; sleep 0.05; done
if kill -0 "$pid" 2>/dev/null; then exit 0; fi
setsid "$app" "$@" >/dev/null 2>&1 &
`;
    await fsp.mkdir(join(relaunchScript, '..'), { recursive: true });
    await fsp.writeFile(relaunchScript, scriptContent, { mode: 0o755 });
    const child = spawn('/bin/bash', [relaunchScript, target, String(process.pid), ...switches], { detached: true, stdio: 'ignore', env: detachedEnvironment() });
    child.unref();
    state = { ...state, status: 'downloaded', error: undefined };
    emitStatus();
    app.quit();
    return true;
  } catch (err: unknown) {
    await fsp.rm(`${target}.new`, { force: true }).catch(() => undefined);
    state = { ...state, status: 'error', error: `Update konnte nicht installiert werden: ${err instanceof Error ? err.message : String(err)}` };
    emitStatus();
    return false;
  }
}

export async function installUpdate(language: 'de' | 'en' = 'en'): Promise<boolean> {
  const filePath = state.downloadPath;
  if (!filePath) {
    state = { ...state, status: 'error', error: 'Keine heruntergeladene Datei vorhanden.' };
    emitStatus();
    return false;
  }

  // Seit dem Download kann eine neuere Version oder ein neuer Build derselben Version erschienen sein.
  const latestDigest = normalizeSha256(state.updateInfo?.asset?.digest);
  if (
    (downloadedTag && state.updateInfo?.tag && downloadedTag !== state.updateInfo.tag)
    || (downloadedSha256 && latestDigest && downloadedSha256 !== latestDigest)
  ) {
    state = { ...state, status: 'available', downloadPath: undefined, error: undefined };
    emitStatus();
    return false;
  }

  await saveInstalledMeta(state.updateInfo?.version, downloadedSha256 ?? latestDigest);

  if (process.platform === 'linux' && installedAppImage) {
    return installAppImage(filePath, language);
  }

  try {
    await fsp.access(filePath);
  } catch {
    state = { ...state, status: 'error', error: 'Update-Datei wurde nicht gefunden.' };
    emitStatus();
    return false;
  }

  if (process.platform === 'linux' && !filePath.endsWith('.AppImage')) {
    // Ein .deb braucht Administratorrechte: mit der Paketverwaltung des Systems öffnen, notfalls im Ordner zeigen.
    if (await shell.openPath(filePath)) {
      shell.showItemInFolder(filePath);
    }
    return true;
  }
  if (process.platform === 'linux') {
    return installAppImage(filePath, language);
  }
  if (process.platform === 'win32' && filePath.toLowerCase().endsWith('.exe')) {
    // Windows: Installer starten und die App beenden, damit er die Dateien ersetzen kann.
    // Erst beenden, wenn der Installer wirklich läuft; ein fehlgeschlagener Start darf den Hauptprozess nicht mitreißen.
    const installer = spawn(filePath, [], { detached: true, stdio: 'ignore' });
    installer.once('error', () => { shell.showItemInFolder(filePath); });
    installer.once('spawn', () => { installer.unref(); app.quit(); });
    return true;
  }
  if (process.platform === 'darwin' && filePath.toLowerCase().endsWith('.dmg')) {
    // macOS: Image einhängen – die App wird wie gewohnt nach „Programme“ gezogen.
    const failure = await shell.openPath(filePath);
    return !failure;
  }
  shell.showItemInFolder(filePath);
  return true;
}

export function getUpdateState(): UpdateState {
  return { ...state };
}
