import { spawn } from 'node:child_process';
import { chmod, copyFile, mkdir } from 'node:fs/promises';
import { join, resolve } from 'node:path';

const root = resolve(import.meta.dirname, '..');
const nodeBin = process.execPath;
const tscEntry = join(root, 'node_modules', 'typescript', 'bin', 'tsc');
const viteEntry = join(root, 'node_modules', 'vite', 'bin', 'vite.js');
const iconsEntry = join(root, 'scripts', 'make-icons.ts');
const workspaceManifest = join(root, 'native', 'Cargo.toml');
const updaterManifest = join(root, 'native', 'updater', 'Cargo.toml');
const binOutputDir = join(root, 'native', 'bin');
const isWin = process.platform === 'win32';
const hasNativeUpdater = process.platform === 'linux' || process.platform === 'darwin';
const exe = isWin ? '.exe' : '';

const workspaceTargetDir = process.env.CARGO_TARGET_DIR
  ? resolve(root, process.env.CARGO_TARGET_DIR)
  : join(root, 'native', 'target');
const updaterTargetDir = process.env.QUORUM_UPDATER_TARGET_DIR
  ? resolve(root, process.env.QUORUM_UPDATER_TARGET_DIR)
  : join(root, 'native', 'updater', 'target');

function formatSeconds(ms) {
  return `${(ms / 1000).toFixed(2)}s`;
}

function runTask(label, command, args, options = {}) {
  const startedAt = performance.now();
  return new Promise((resolveTask, rejectTask) => {
    const child = spawn(command, args, {
      cwd: options.cwd ?? root,
      env: options.env ?? process.env,
      stdio: 'inherit',
    });

    child.on('error', (error) => {
      rejectTask(new Error(`[${label}] failed to start: ${error.message}`));
    });

    child.on('close', (code, signal) => {
      const elapsed = formatSeconds(performance.now() - startedAt);
      if (code === 0) {
        console.log(`[build] ${label} finished in ${elapsed}`);
        resolveTask();
        return;
      }
      const reason = signal ? `signal ${signal}` : `exit code ${code ?? 1}`;
      rejectTask(new Error(`[${label}] failed (${reason}) after ${elapsed}`));
    });
  });
}

function runCommandInteractive(command, args, env = process.env) {
  return new Promise((resolveExit, rejectExit) => {
    const child = spawn(command, args, {
      cwd: root,
      env,
      stdio: 'inherit',
    });
    child.on('error', rejectExit);
    child.on('close', (code, signal) => {
      if (signal) {
        process.kill(process.pid, signal);
        return;
      }
      resolveExit(code ?? 1);
    });
  });
}

async function stageBinaries(entries) {
  await mkdir(binOutputDir, { recursive: true });
  await Promise.all(
    entries.map(async ({ targetDir, profile, name }) => {
      const fileName = `${name}${exe}`;
      const source = join(targetDir, profile, fileName);
      const destination = join(binOutputDir, fileName);
      await copyFile(source, destination);
      if (!isWin) {
        await chmod(destination, 0o755);
      }
    }),
  );
}

function workspaceCargoBuild(profile, bins) {
  const args = ['build', '--manifest-path', workspaceManifest];
  if (profile === 'release') {
    args.push('--release', '--locked');
  }
  for (const bin of bins) {
    args.push('--bin', bin);
  }
  return runTask(`cargo:${bins.join('+')}`, 'cargo', args);
}

function updaterCargoBuild() {
  const env = { ...process.env, CARGO_TARGET_DIR: updaterTargetDir };
  return runTask(
    'cargo:quorum-updater',
    'cargo',
    ['build', '--release', '--locked', '--manifest-path', updaterManifest],
    { env },
  );
}

function viteBuild(label, configFile) {
  return runTask(`vite:${label}`, nodeBin, [viteEntry, 'build', '-c', join(root, configFile)]);
}

function typecheckTask() {
  return runTask('tsc:typecheck', nodeBin, [tscEntry, '-p', join(root, 'tsconfig.node.json')]);
}

function iconsTask() {
  return runTask('icons', nodeBin, [iconsEntry]);
}

function splitModeArgs(argv) {
  const separator = argv.indexOf('--');
  const ownArgs = separator === -1 ? argv : argv.slice(0, separator);
  const forwarded = separator === -1 ? [] : argv.slice(separator + 1);
  const flags = new Set(ownArgs.filter((arg) => arg.startsWith('--')));
  const positional = ownArgs.filter((arg) => !arg.startsWith('--'));
  return { flags, positional, forwarded };
}

async function runMode(mode, rawArgs) {
  const totalStart = performance.now();
  const { flags, positional, forwarded } = splitModeArgs(rawArgs);

  switch (mode) {
    case 'release': {
      const skipTypecheck = flags.has('--skip-typecheck') || process.env.QUORUM_SKIP_TYPECHECK === '1';
      const skipCliJs = flags.has('--skip-cli-js');
      const includeIcons = flags.has('--icons');

      const tasks = [
        viteBuild('service', 'vite.service.config.ts'),
        viteBuild('worker', 'vite.worker.config.ts'),
        workspaceCargoBuild('release', ['quorum-gpui', 'quorum-cli', 'quorum-chat-host', 'quorum-3d-engine']),
      ];
      if (!skipTypecheck) {
        tasks.push(typecheckTask());
      }
      if (!skipCliJs) {
        tasks.push(viteBuild('cli', 'vite.cli.config.ts'));
      }
      if (includeIcons) {
        tasks.push(iconsTask());
      }
      if (hasNativeUpdater) {
        tasks.push(updaterCargoBuild());
      }

      await Promise.all(tasks);

      const staged = [
        { targetDir: workspaceTargetDir, profile: 'release', name: 'quorum-cli' },
        { targetDir: workspaceTargetDir, profile: 'release', name: 'quorum-chat-host' },
        { targetDir: workspaceTargetDir, profile: 'release', name: 'quorum-3d-engine' },
      ];
      if (hasNativeUpdater) {
        staged.push({ targetDir: updaterTargetDir, profile: 'release', name: 'quorum-updater' });
      }
      await stageBinaries(staged);
      console.log(`[build] release completed in ${formatSeconds(performance.now() - totalStart)}`);
      return 0;
    }

    case 'backend-assets': {
      await Promise.all([
        viteBuild('service', 'vite.service.config.ts'),
        viteBuild('worker', 'vite.worker.config.ts'),
        workspaceCargoBuild('release', ['quorum-chat-host', 'quorum-3d-engine']),
      ]);
      await stageBinaries([
        { targetDir: workspaceTargetDir, profile: 'release', name: 'quorum-chat-host' },
        { targetDir: workspaceTargetDir, profile: 'release', name: 'quorum-3d-engine' },
      ]);
      console.log(`[build] backend-assets completed in ${formatSeconds(performance.now() - totalStart)}`);
      return 0;
    }

    case 'gpui-release': {
      await Promise.all([
        viteBuild('service', 'vite.service.config.ts'),
        viteBuild('worker', 'vite.worker.config.ts'),
        workspaceCargoBuild('release', ['quorum-gpui', 'quorum-chat-host', 'quorum-3d-engine']),
      ]);
      await stageBinaries([
        { targetDir: workspaceTargetDir, profile: 'release', name: 'quorum-chat-host' },
        { targetDir: workspaceTargetDir, profile: 'release', name: 'quorum-3d-engine' },
      ]);
      console.log(`[build] gpui-release completed in ${formatSeconds(performance.now() - totalStart)}`);
      return 0;
    }

    case 'gpui-build': {
      await Promise.all([
        viteBuild('service', 'vite.service.config.ts'),
        viteBuild('worker', 'vite.worker.config.ts'),
        workspaceCargoBuild('debug', ['quorum-gpui']),
      ]);
      console.log(`[build] gpui-build completed in ${formatSeconds(performance.now() - totalStart)}`);
      return 0;
    }

    case 'gpui-dev': {
      await Promise.all([
        viteBuild('service', 'vite.service.config.ts'),
        viteBuild('worker', 'vite.worker.config.ts'),
        workspaceCargoBuild('debug', ['quorum-gpui']),
      ]);
      console.log(`[build] gpui-dev ready in ${formatSeconds(performance.now() - totalStart)}`);
      const binary = join(workspaceTargetDir, 'debug', `quorum-gpui${exe}`);
      return runCommandInteractive(binary, [...positional, ...forwarded], {
        ...process.env,
        QUORUM_RESOURCES: process.env.QUORUM_RESOURCES ?? root,
      });
    }

    case 'cli-dev': {
      await Promise.all([
        viteBuild('service', 'vite.service.config.ts'),
        viteBuild('worker', 'vite.worker.config.ts'),
        workspaceCargoBuild('debug', ['quorum-cli']),
      ]);
      console.log(`[build] cli-dev ready in ${formatSeconds(performance.now() - totalStart)}`);
      const binary = join(workspaceTargetDir, 'debug', `quorum-cli${exe}`);
      return runCommandInteractive(binary, [...positional, ...forwarded], {
        ...process.env,
        QUORUM_RESOURCES: process.env.QUORUM_RESOURCES ?? root,
      });
    }

    case 'integration-assets': {
      await Promise.all([
        viteBuild('worker', 'vite.worker.config.ts'),
        viteBuild('cli', 'vite.cli.config.ts'),
        workspaceCargoBuild('release', ['quorum-chat-host', 'quorum-provider-worker']),
      ]);
      await stageBinaries([{ targetDir: workspaceTargetDir, profile: 'release', name: 'quorum-chat-host' }]);
      console.log(`[build] integration-assets completed in ${formatSeconds(performance.now() - totalStart)}`);
      return 0;
    }

    case 'js': {
      await Promise.all([
        viteBuild('service', 'vite.service.config.ts'),
        viteBuild('worker', 'vite.worker.config.ts'),
        viteBuild('cli', 'vite.cli.config.ts'),
      ]);
      console.log(`[build] js bundles completed in ${formatSeconds(performance.now() - totalStart)}`);
      return 0;
    }

    case 'verify-js': {
      const biomeCmd = isWin ? 'biome.exe' : 'biome';
      await Promise.all([
        runTask('biome:lint', biomeCmd, ['lint', '.']),
        typecheckTask(),
      ]);
      console.log(`[build] verify-js completed in ${formatSeconds(performance.now() - totalStart)}`);
      return 0;
    }

    default:
      throw new Error(
        `Unknown build mode "${mode}". Expected one of: release, backend-assets, gpui-release, gpui-build, gpui-dev, cli-dev, integration-assets, js, verify-js.`,
      );
  }
}

const [mode = 'release', ...rest] = process.argv.slice(2);
runMode(mode, rest)
  .then((code) => {
    process.exit(code);
  })
  .catch((error) => {
    console.error(error instanceof Error ? error.message : String(error));
    process.exit(1);
  });
