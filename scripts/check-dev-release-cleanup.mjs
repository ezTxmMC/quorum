import assert from 'node:assert/strict';
import { pruneDevReleases } from './prune-dev-releases.mjs';

const repo = { owner: 'example', repo: 'quorum' };
const tag = '1.0.0-dev.1234abcd';
const keep = { id: 7, tag_name: tag, draft: false, published_at: '2026-10-19T12:00:00Z' };
const assets = [
  'Quorum-1.0.0-dev.1234abcd-linux-x64.tar.gz',
  'Quorum-CLI-1.0.0-dev.1234abcd-linux-x64.tar.gz',
  'SHA256SUMS.txt',
].map((name) => ({ name, state: 'uploaded' }));
const legacyAssets = ['Quorum.AppImage', 'Quorum.deb', 'SHA256SUMS.txt'].map((name) => ({ name, state: 'uploaded' }));
function fixture(replacement = keep, files = assets, expectedTag = replacement.tag_name) {
  const deleted = [];
  const deletedRefs = [];
  const listReleases = () => {};
  const listReleaseAssets = () => {};
  const listTags = () => {};
  const github = {
    rest: {
      repos: {
        getReleaseByTag: async (args) => { assert.deepEqual(args, { ...repo, tag: expectedTag }); return { data: replacement }; },
        listReleases, listReleaseAssets, listTags,
        deleteRelease: async (args) => { assert.equal(args.owner, repo.owner); assert.equal(args.repo, repo.repo); deleted.push(args.release_id); },
      },
      git: {
        deleteRef: async (args) => { assert.equal(args.owner, repo.owner); assert.equal(args.repo, repo.repo); deletedRefs.push(args.ref); },
      },
    },
    paginate: async (method, args) => {
      assert.equal(args.per_page, 100);
      if (method === listReleaseAssets) { assert.equal(args.release_id, replacement.id); return files; }
      if (method === listTags) {
        return [
          { name: expectedTag },
          { name: '1.0.0-dev.8765abcd' },
          { name: '1.0.0-dev.deadbeef' },
          { name: '1.0.0-beta.1' },
          { name: '1.0.0-release.1' },
          { name: 'v1.0.0' },
        ];
      }
      assert.equal(method, listReleases);
      return [replacement,
        { id: 1, tag_name: '1.0.0-dev.8765abcd' },
        { id: 2, tag_name: 'v1.0.0-dev.abcdef12', draft: true },
        { id: 3, tag_name: '1.0.0-beta.1' },
        { id: 4, tag_name: '1.0.0-release.1' },
        { id: 5, tag_name: 'unrelated-dev.preview' },
      ];
    },
  };
  return { github, deleted, deletedRefs };
}

const valid = fixture();
await pruneDevReleases(valid.github, repo, tag);
assert.deepEqual(valid.deleted, [1, 2]);
assert.deepEqual(valid.deletedRefs.sort(), [
  'tags/1.0.0-dev.8765abcd',
  'tags/1.0.0-dev.deadbeef',
  'tags/v1.0.0-dev.abcdef12',
]);

// A ready beta release also prunes older dev releases and dev tags while keeping beta/release untouched.
const betaKeep = { id: 9, tag_name: '1.0.0-beta.1', draft: false, published_at: '2026-10-20T12:00:00Z' };
const betaRun = fixture(betaKeep, legacyAssets, '1.0.0-beta.1');
await pruneDevReleases(betaRun.github, repo, '1.0.0-beta.1');
assert.deepEqual(betaRun.deleted, [1, 2]);
assert.equal(betaRun.deletedRefs.includes('tags/1.0.0-beta.1'), false);
assert.equal(betaRun.deletedRefs.includes('tags/1.0.0-release.1'), false);

for (const [replacement, files] of [
  [{ ...keep, draft: true }, assets],
  [{ ...keep, published_at: null }, assets],
  [keep, assets.slice(0, 2)],
  [keep, assets.map((a) => ({ ...a, state: 'new' }))],
]) {
  const unsafe = fixture(replacement, files, tag);
  await assert.rejects(pruneDevReleases(unsafe.github, repo, tag), /Replacement release/);
  assert.deepEqual(unsafe.deleted, []);
  assert.deepEqual(unsafe.deletedRefs, []);
}

const invalid = fixture();
await assert.rejects(pruneDevReleases(invalid.github, repo, 'not-a-version'), /valid release tag/);
assert.deepEqual(invalid.deleted, []);
console.log('Dev cleanup checks passed: replace before deleting, remove dev tags, preserve beta/release, include all pages and old drafts.');
