import { build } from 'vite';
import { mkdtemp, rm } from 'node:fs/promises';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';
import { tmpdir } from 'node:os';

const output = await mkdtemp(join(tmpdir(), 'quorum-remote-test-'));
try {
  await build({
    configFile: false,
    logLevel: 'error',
    ssr: { noExternal: ['@noble/hashes'] },
    build: {
      ssr: 'scripts/fixtures/remote-host-test.ts',
      outDir: output,
      emptyOutDir: true,
      minify: false,
      rollupOptions: { output: { entryFileNames: 'check.mjs' } },
    },
  });
  await import(pathToFileURL(join(output, 'check.mjs')).href);
} finally {
  await rm(output, { recursive: true, force: true });
}
