import assert from 'node:assert/strict';
import {
  isSameReleaseVersion,
  normalizeSha256,
  parseSha256Sums,
  pickReleaseAssetForPlatform,
  resolveMacAppTarget,
  shouldOfferUpdate,
} from '../shared/updater-version.ts';

const hashA = 'a'.repeat(64);
const hashB = 'b'.repeat(64);

assert.equal(isSameReleaseVersion('1.0.0-beta.2', '1.0.0-beta.2'), true);
assert.equal(isSameReleaseVersion('v1.0.0-beta.2', '1.0.0-beta.2'), true);
assert.equal(isSameReleaseVersion('1.0.0-beta.3', '1.0.0-beta.2'), false);
assert.equal(isSameReleaseVersion('1.0.0', '1.0.0-beta.2'), false);

const sums = [
  `${hashA}  Quorum-1.0.0-beta.2-linux-x86_64.AppImage`,
  `${hashB} *release/Quorum-1.0.0-beta.2-win-x64.exe`,
].join('\n');

assert.equal(parseSha256Sums(sums, 'Quorum-1.0.0-beta.2-linux-x86_64.AppImage'), hashA);
assert.equal(parseSha256Sums(sums, 'Quorum-1.0.0-beta.2-win-x64.exe'), hashB);
assert.equal(parseSha256Sums(sums, 'missing.dmg'), undefined);
assert.equal(normalizeSha256(`sha256:${hashA.toUpperCase()}`), hashA);

// Rebuilt beta.2 with different SHA-256 must be offered as an update.
assert.equal(shouldOfferUpdate({
  remoteTag: '1.0.0-beta.2',
  currentVersion: '1.0.0-beta.2',
  targetChannel: 'beta',
  remoteSha256: `sha256:${hashB}`,
  localSha256: hashA,
}), true);

// Identical SHA-256 on same version must report up-to-date.
assert.equal(shouldOfferUpdate({
  remoteTag: '1.0.0-beta.2',
  currentVersion: '1.0.0-beta.2',
  targetChannel: 'beta',
  remoteSha256: `sha256:${hashA}`,
  localSha256: hashA,
}), false);

// Without a known local hash, same version must not loop infinitely.
assert.equal(shouldOfferUpdate({
  remoteTag: '1.0.0-beta.2',
  currentVersion: '1.0.0-beta.2',
  targetChannel: 'beta',
  remoteSha256: hashB,
}), false);

// Newer beta version still triggers even without hashes.
assert.equal(shouldOfferUpdate({
  remoteTag: '1.0.0-beta.3',
  currentVersion: '1.0.0-beta.2',
  targetChannel: 'beta',
}), true);

// macOS updater prefers .zip over .dmg for silent in-place extraction, falling back to .dmg when needed.
const macAssets = [
  { name: 'quorum-cli-1.0.0-mac-arm64.zip', browser_download_url: 'https://example/cli.zip', size: 10 },
  { name: 'Quorum-1.0.0-mac-arm64.dmg', browser_download_url: 'https://example/app.dmg', size: 100 },
  { name: 'Quorum-1.0.0-mac-arm64.zip', browser_download_url: 'https://example/app.zip', size: 95 },
];
assert.equal(
  pickReleaseAssetForPlatform(macAssets, { platform: 'darwin', arch: 'arm64' })?.name,
  'Quorum-1.0.0-mac-arm64.zip',
);
assert.equal(
  pickReleaseAssetForPlatform(macAssets.slice(0, 2), { platform: 'darwin', arch: 'arm64' })?.name,
  'Quorum-1.0.0-mac-arm64.dmg',
);

// macOS target bundle resolution stays inside the running writable .app and avoids DMG/translocation mounts.
assert.equal(
  resolveMacAppTarget('/Applications/Quorum.app/Contents/Resources'),
  '/Applications/Quorum.app',
);
assert.equal(
  resolveMacAppTarget('/Users/alice/Applications/Quorum.app/Contents/Resources'),
  '/Users/alice/Applications/Quorum.app',
);
assert.equal(
  resolveMacAppTarget('/Volumes/Quorum/Quorum.app/Contents/Resources'),
  '/Applications/Quorum.app',
);
assert.equal(
  resolveMacAppTarget('/private/var/folders/xx/AppTranslocation/ABC/d/Quorum.app/Contents/Resources'),
  '/Applications/Quorum.app',
);
assert.equal(
  resolveMacAppTarget('/Users/alice/dev/quorum'),
  '/Applications/Quorum.app',
);
