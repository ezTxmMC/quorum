const isDevTag = (tag) => /^v?\d+\.\d+\.\d+-dev\.[0-9A-Za-z.-]+$/.test(tag);
const isValidReplacementTag = (tag) => /^v?\d+\.\d+\.\d+(?:-(?:dev|beta|release)\.[0-9A-Za-z.-]+)?$/.test(tag);

/**
 * Removes older dev-only releases and their Git tags once the replacement release is live with required assets.
 * Beta and stable releases/tags are never deleted.
 */
export async function pruneDevReleases(github, repo, keepTag) {
  if (!isValidReplacementTag(keepTag)) {
    throw new Error('Cleanup requires a valid release tag.');
  }
  const { data: keep } = await github.rest.repos.getReleaseByTag({ ...repo, tag: keepTag });
  const assets = await github.paginate(github.rest.repos.listReleaseAssets, { ...repo, release_id: keep.id, per_page: 100 });
  const uploaded = assets.filter((asset) => asset.state === 'uploaded');
  const hasNativeLinuxBundle = uploaded.some((a) => /^Quorum-(?!CLI-).*linux-x64\.tar\.gz$/i.test(a.name))
    && uploaded.some((a) => /^Quorum-CLI-.*linux-x64\.tar\.gz$/i.test(a.name));
  const hasLegacyLinuxBundle = uploaded.some((a) => a.name.endsWith('.AppImage'))
    && uploaded.some((a) => a.name.endsWith('.deb'));
  const hasChecksums = uploaded.some((a) => a.name === 'SHA256SUMS.txt');
  if (keep.draft || !keep.published_at || (!hasNativeLinuxBundle && !hasLegacyLinuxBundle) || !hasChecksums) {
    throw new Error('Replacement release is not published with all required assets; retaining previous dev releases.');
  }

  const tagsToDelete = new Set();
  const releases = await github.paginate(github.rest.repos.listReleases, { ...repo, per_page: 100 });
  for (const release of releases) {
    if (release.id === keep.id || !isDevTag(release.tag_name)) continue;
    await github.rest.repos.deleteRelease({ ...repo, release_id: release.id });
    tagsToDelete.add(release.tag_name);
    console.log(`Removed dev release ${release.tag_name}`);
  }

  // Also remove orphaned dev-only Git tags so old dev tags do not accumulate.
  if (github.rest.repos.listTags) {
    const tags = await github.paginate(github.rest.repos.listTags, { ...repo, per_page: 100 });
    for (const entry of tags) {
      if (entry.name !== keepTag && isDevTag(entry.name)) {
        tagsToDelete.add(entry.name);
      }
    }
  }

  if (github.rest.git?.deleteRef) {
    for (const tag of tagsToDelete) {
      try {
        await github.rest.git.deleteRef({ ...repo, ref: `tags/${tag}` });
        console.log(`Removed dev tag ${tag}`);
      } catch (error) {
        const status = error && typeof error === 'object' ? error.status : undefined;
        if (status !== 404 && status !== 422) {
          throw error;
        }
      }
    }
  }
}
