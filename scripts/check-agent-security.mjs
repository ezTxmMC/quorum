import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, symlinkSync, writeFileSync, statSync, utimesSync } from 'node:fs';
import { homedir, tmpdir } from 'node:os';
import { delimiter, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import {
  AGENT_ACCESS_MODES,
  CODEART_MAX_STEPS_INFINITE,
  DEFAULT_CODEART_MAX_STEPS,
  isInfiniteCodeArtMaxSteps,
  resolveEffectiveExecutionPolicy,
  securityPolicyPrompt,
  validateCommandOrCode,
} from '../shared/agent-security.ts';
import {
  collectHomeSymlinkMounts,
  collectHostInfoSnapshot,
  deduplicateMountPaths,
  dockerAuthFailureHint,
  dockerAuthTargetHome,
  dockerCommand,
  dockerLoginCommand,
  dockerProviderAuthStatus,
  findDocker,
  hasAntigravityFileToken,
  sanitizeDockerImage,
  syncAntigravityDockerToken,
} from '../electron/providers/docker.ts';
import { sandboxLaunch, unlimitedHostCommand, userRestrictedHostCommand } from '../electron/providers/sandbox.ts';
import { parseArgs } from '../cli/args.ts';

// 1. All 4 access modes are registered with expected security properties.
assert.equal(AGENT_ACCESS_MODES.length, 4);
assert.deepEqual(
  AGENT_ACCESS_MODES.map((m) => m.id),
  ['container-only', 'container-host-info', 'user-restricted', 'unlimited'],
);

// 2. Policy resolution: container-only & container-host-info ALWAYS force dockerized = true.
const p1 = resolveEffectiveExecutionPolicy(
  'claude',
  { agentSecurity: { defaultAccessMode: 'container-only', docker: { enabled: false } } },
  { dockerized: false },
);
assert.equal(p1.accessMode, 'container-only');
assert.equal(p1.dockerized, true);
assert.equal(p1.dockerForcedByMode, true);

const p2 = resolveEffectiveExecutionPolicy(
  'codex',
  { agentSecurity: { defaultAccessMode: 'user-restricted', docker: { enabled: false, providers: { codex: true } } } },
  {},
);
assert.equal(p2.accessMode, 'user-restricted');
assert.equal(p2.dockerized, true);
assert.equal(p2.dockerForcedByMode, false);

const p3 = resolveEffectiveExecutionPolicy(
  'api',
  { experimental: { codeArt: true, codeArtRuntime: 'node', codeArtMaxSteps: 8 } },
  { accessMode: 'unlimited', dockerized: false },
);
assert.equal(p3.accessMode, 'unlimited');
assert.equal(p3.dockerized, false);
assert.equal(p3.codeArt, true);
assert.equal(p3.codeArtRuntime, 'node');
assert.equal(p3.codeArtMaxSteps, 8);
assert.equal(isInfiniteCodeArtMaxSteps(p3.codeArtMaxSteps), false);

const pInfiniteZero = resolveEffectiveExecutionPolicy(
  'api',
  { experimental: { codeArt: true, codeArtMaxSteps: 0 } },
  {},
);
assert.equal(pInfiniteZero.codeArtMaxSteps, CODEART_MAX_STEPS_INFINITE);
assert.equal(isInfiniteCodeArtMaxSteps(pInfiniteZero.codeArtMaxSteps), true);

const pInfiniteJs = resolveEffectiveExecutionPolicy(
  'api',
  { experimental: { codeArt: true, codeArtMaxSteps: Number.POSITIVE_INFINITY } },
  {},
);
assert.equal(pInfiniteJs.codeArtMaxSteps, CODEART_MAX_STEPS_INFINITE);
assert.equal(isInfiniteCodeArtMaxSteps(pInfiniteJs.codeArtMaxSteps), true);

const pInvalidSteps = resolveEffectiveExecutionPolicy(
  'api',
  { experimental: { codeArt: true, codeArtMaxSteps: -3 } },
  {},
);
assert.equal(pInvalidSteps.codeArtMaxSteps, DEFAULT_CODEART_MAX_STEPS);

const pClampedSteps = resolveEffectiveExecutionPolicy(
  'api',
  { experimental: { codeArt: true, codeArtMaxSteps: 50 } },
  {},
);
assert.equal(pClampedSteps.codeArtMaxSteps, 30);

// 3. Root exploits are blocked in ALL 4 modes including `unlimited`.
const rootExploits = [
  'sudo rm -rf /tmp/x',
  'pkexec sh -c id',
  'chmod +s /tmp/sh',
  'setuid(0); execve("/bin/sh", ...)',
  'nsenter --target 1 --mount --uts --ipc --net --pid',
  'unshare --map-root-user /bin/sh',
  'insmod exploit.ko',
  'echo /tmp/pwn > /proc/sys/kernel/core_pattern',
  'docker run --privileged -v /:/host alpine',
  'dd if=/dev/zero of=/dev/sda bs=1M count=1',
];
for (const mode of ['container-only', 'container-host-info', 'user-restricted', 'unlimited']) {
  for (const exploit of rootExploits) {
    const res = validateCommandOrCode(exploit, mode);
    assert.equal(res.allowed, false, `Expected root exploit to be blocked in ${mode}: ${exploit}`);
  }
}

// 4. Docker socket & distro tampering blocked in user-restricted / container modes, allowed in unlimited (non-root).
const dockerSockAttempt = 'curl --unix-socket /var/run/docker.sock http://localhost/containers/json';
assert.equal(validateCommandOrCode(dockerSockAttempt, 'container-only').allowed, false);
assert.equal(validateCommandOrCode(dockerSockAttempt, 'container-host-info').allowed, false);
assert.equal(validateCommandOrCode(dockerSockAttempt, 'user-restricted').allowed, false);
assert.equal(validateCommandOrCode(dockerSockAttempt, 'unlimited').allowed, true);

const distroTamper = 'pacman -Syu && systemctl restart sshd';
assert.equal(validateCommandOrCode(distroTamper, 'user-restricted').allowed, false);
assert.equal(validateCommandOrCode(distroTamper, 'container-only').allowed, false);
assert.equal(validateCommandOrCode(distroTamper, 'unlimited').allowed, true);

// Safe normal commands allowed everywhere.
for (const mode of ['container-only', 'container-host-info', 'user-restricted', 'unlimited']) {
  assert.equal(validateCommandOrCode('node -e "console.log(1 + 2)"', mode).allowed, true);
}

// 5. Docker image name sanitization prevents flag injection.
assert.equal(sanitizeDockerImage('quorum-agent:latest'), 'quorum-agent:latest');
assert.throws(() => sanitizeDockerImage('--privileged'));
assert.throws(() => sanitizeDockerImage('bad image name; rm -rf /'));

// 6. Docker command generation across all 4 modes.
const tempBase = mkdtempSync(join(tmpdir(), 'quorum-sec-test-'));
const projectDir = join(tempBase, 'project');
const dataRoot = join(tempBase, 'data');
mkdirSync(projectDir, { recursive: true });
mkdirSync(dataRoot, { recursive: true });

// Falls der Test selbst in einem Container/Runner ohne Docker-CLI läuft, genügt ein lokaler Pfad-Stub
// für die reine Argument-Erzeugung (es wird kein Docker-Daemon ausgeführt).
const prevPath = process.env.PATH;
if (!findDocker()) {
  const fakeBinDir = join(tempBase, 'fake-bin');
  mkdirSync(fakeBinDir, { recursive: true });
  const stubName = process.platform === 'win32' ? 'docker.cmd' : 'docker';
  writeFileSync(join(fakeBinDir, stubName), process.platform === 'win32' ? '@echo off\r\n' : '#!/bin/sh\nexit 0\n', {
    mode: 0o755,
  });
  process.env.PATH = prevPath ? `${fakeBinDir}${delimiter}${prevPath}` : fakeBinDir;
}

try {
  // Mode 1: container-only
  const c1 = dockerCommand(['node', '-v'], {
    cwd: projectDir,
    dataDir: dataRoot,
    provider: 'claude',
    accessMode: 'container-only',
    runId: 'run-c1',
    env: { DOCKER_HOST: 'unix:///var/run/docker.sock', LANG: 'C.UTF-8' },
  });
  assert(c1.args.includes('--cap-drop=ALL'));
  assert(c1.args.includes('--security-opt=no-new-privileges:true'));
  assert(c1.args.includes('--read-only'));
  assert(c1.args.some((a) => a.startsWith('/var/run:ro,')));
  assert(c1.args.includes('QUORUM_ACCESS_MODE=container-only'));
  assert(c1.args.includes('QUORUM_DOCKER_SOCKET_BLOCKED=1'));
  assert(!c1.args.some((a) => a.includes('/run/quorum-host-info.json')));
  assert(!c1.args.some((a) => a.startsWith(`${homedir()}:`)));
  // Refuses mounting host home in container-only
  assert.throws(() =>
    dockerCommand(['node', '-v'], {
      cwd: homedir(),
      dataDir: dataRoot,
      accessMode: 'container-only',
    }),
  );

  // Mode 2: container-host-info
  const cleanups = [];
  const c2 = dockerCommand(['node', '-v'], {
    cwd: projectDir,
    dataDir: dataRoot,
    provider: 'codex',
    accessMode: 'container-host-info',
    runId: 'run-c2',
    cleanupCallbacks: cleanups,
  });
  assert(c2.args.includes('--cap-drop=ALL'));
  assert(c2.args.includes('--read-only'));
  assert(c2.args.includes('QUORUM_ACCESS_MODE=container-host-info'));
  assert(c2.args.includes('QUORUM_HOST_INFO=/run/quorum-host-info.json'));
  const snapshotMount = c2.args.find((a) => a.endsWith(':/run/quorum-host-info.json:ro'));
  assert(snapshotMount, 'container-host-info must mount host info JSON read-only');
  const snapshotPath = snapshotMount.split(':/run/quorum-host-info.json:ro')[0];
  assert(existsSync(snapshotPath));
  const parsedSnapshot = JSON.parse(readFileSync(snapshotPath, 'utf8'));
  assert(typeof parsedSnapshot.cpu?.cores === 'number' && parsedSnapshot.cpu.cores >= 1);
  assert(typeof parsedSnapshot.memory?.totalBytes === 'number' && parsedSnapshot.memory.totalBytes > 0);
  assert(cleanups.length === 1);
  cleanups[0]();
  assert(!existsSync(snapshotPath), 'host info snapshot must be cleaned up');

  // Snapshot standalone helper check
  const snap = collectHostInfoSnapshot();
  assert(existsSync(snap.path));
  snap.cleanup();
  assert(!existsSync(snap.path));

  // Mode 3: user-restricted (dockerized) -> mounts $HOME, locks Docker socket & protects distro
  const c3 = dockerCommand(['node', '-v'], {
    cwd: projectDir,
    dataDir: dataRoot,
    provider: 'claude',
    accessMode: 'user-restricted',
    env: {
      DOCKER_HOST: 'unix:///var/run/docker.sock',
      DBUS_SESSION_BUS_ADDRESS: 'unix:path=/run/user/1000/bus',
      XDG_RUNTIME_DIR: '/run/user/1000',
      ANTIGRAVITY_LS_ADDRESS: '127.0.0.1:41234',
      ANTIGRAVITY_AGENT: '1',
      MY_VAR: 'ok',
    },
  });
  assert(c3.args.includes('--read-only'));
  assert(c3.args.includes('--cap-drop=ALL'));
  assert(c3.args.includes('--security-opt=no-new-privileges:true'));
  assert(c3.args.includes('QUORUM_ACCESS_MODE=user-restricted'));
  assert(c3.args.includes('QUORUM_DOCKER_SOCKET_BLOCKED=1'));
  assert(c3.args.includes('QUORUM_DISTRO_PROTECTED=1'));
  assert(c3.args.includes('DOCKER_HOST='));
  assert(!c3.args.includes('DOCKER_HOST=unix:///var/run/docker.sock'));
  assert(!c3.args.some((a) => a.startsWith('DBUS_SESSION_BUS_ADDRESS=')));
  assert(!c3.args.some((a) => a.startsWith('XDG_RUNTIME_DIR=')));
  assert(!c3.args.some((a) => a.startsWith('ANTIGRAVITY_LS_ADDRESS=')));
  assert(!c3.args.some((a) => a.startsWith('ANTIGRAVITY_AGENT=')));
  assert(c3.args.includes('MY_VAR=ok'));
  const c3PathArg = c3.args.find((a) => a.startsWith('PATH='));
  assert(c3PathArg && c3PathArg.includes(`${realpathSync(homedir())}/.local/bin`), 'user-restricted Docker PATH must include user ~/.local/bin');
  assert(c3.args.some((a) => a.startsWith('/var/run:ro,')));

  // Mode 4: unlimited (dockerized) -> still blocks root exploits (no-new-privileges + cap-drop=ALL + non-root)
  const c4 = dockerCommand(['node', '-v'], {
    cwd: projectDir,
    dataDir: dataRoot,
    provider: 'claude',
    accessMode: 'unlimited',
  });
  assert(c4.args.includes('--cap-drop=ALL'));
  assert(c4.args.includes('--security-opt=no-new-privileges:true'));
  assert(!c4.args.includes('--privileged'));
  assert(c4.args.includes('QUORUM_ACCESS_MODE=unlimited'));
  assert(c4.args.includes('QUORUM_ROOT_EXPLOIT_GUARD=1'));

  // 7. Host execution modes on Linux: real kernel NoNewPrivs verification!
  if (process.platform === 'linux') {
    const uHost = unlimitedHostCommand([
      process.execPath,
      '-e',
      'const fs=require("node:fs"); console.log(fs.readFileSync("/proc/self/status","utf8").match(/NoNewPrivs:\\s*\\d/)[0])',
    ], { cwd: projectDir });
    const out = execFileSync(uHost.cmd, uHost.args, { cwd: uHost.cwd, env: uHost.env, encoding: 'utf8' }).trim();
    assert.match(out, /NoNewPrivs:\s*1/, `Expected kernel NoNewPrivs=1 in unlimited mode, got: ${out}`);

    const rHost = userRestrictedHostCommand([
      process.execPath,
      '-e',
      'console.log(JSON.stringify({mode:process.env.QUORUM_ACCESS_MODE, sockBlocked:process.env.QUORUM_DOCKER_SOCKET_BLOCKED, dockerHost:process.env.DOCKER_HOST ?? null}))',
    ], { cwd: projectDir, env: { ...process.env, DOCKER_HOST: 'unix:///var/run/docker.sock' } });
    assert.equal(rHost.env.DOCKER_HOST, undefined);
    assert.equal(rHost.env.QUORUM_DOCKER_SOCKET_BLOCKED, '1');
    assert.equal(rHost.env.QUORUM_DISTRO_PROTECTED, '1');
    // Also verify sandboxLaunch routes container-only to docker even when dockerized=false
    const forced = sandboxLaunch('node', ['-v'], { cwd: projectDir, dataDir: dataRoot, accessMode: 'container-only', dockerized: false });
    assert(forced.cmd.endsWith('docker'));
  }

  // 8. System prompt policy messages exist for all 4 modes.
  for (const mode of ['container-only', 'container-host-info', 'user-restricted', 'unlimited']) {
    const prompt = securityPolicyPrompt(mode, mode.startsWith('container'));
    assert(prompt.includes(mode));
  }

  // 9. Symlinked directories/files in $HOME (e.g. ~/.gemini -> /mnt/data/.gemini) are mounted cleanly without duplicates or unsafe targets.
  const repoRoot = fileURLToPath(new URL('..', import.meta.url));
  const symlinkScratchRoot = join(repoRoot, '.quorum');
  const hadScratchRoot = existsSync(symlinkScratchRoot);
  mkdirSync(symlinkScratchRoot, { recursive: true });
  const symlinkTestBase = mkdtempSync(join(symlinkScratchRoot, 'sec-test-'));
  try {
    const fakeHome = join(symlinkTestBase, 'fake-home');
    const externalGemini = join(symlinkTestBase, 'external-gemini');
    const externalConfig = join(symlinkTestBase, 'external-config');
    const externalBinDir = join(symlinkTestBase, 'external-bin');
    const externalBin = join(externalBinDir, 'my-cli');
    const externalFile = join(symlinkTestBase, 'external-gitconfig');
    const externalDocker = join(symlinkTestBase, 'external-docker');
    const externalDockerSock = join(externalDocker, 'desktop', 'docker.sock');
    const insideDir = join(fakeHome, 'real-sub');
    mkdirSync(fakeHome, { recursive: true });
    mkdirSync(externalGemini, { recursive: true });
    mkdirSync(externalConfig, { recursive: true });
    mkdirSync(externalBinDir, { recursive: true });
    mkdirSync(join(externalDocker, 'desktop'), { recursive: true });
    mkdirSync(insideDir, { recursive: true });
    writeFileSync(externalBin, '#!/bin/sh\n', 'utf8');
    writeFileSync(externalFile, '[user]\n', 'utf8');
    writeFileSync(externalDockerSock, '', 'utf8');
    symlinkSync(externalGemini, join(fakeHome, '.gemini'));
    symlinkSync(externalConfig, join(fakeHome, '.config'));
    symlinkSync(externalBinDir, join(fakeHome, '.custom-bin'));
    symlinkSync(externalFile, join(fakeHome, '.gitconfig'));
    symlinkSync(externalDocker, join(fakeHome, '.docker'));
    symlinkSync(insideDir, join(fakeHome, 'sub-link'));
    symlinkSync(join(symlinkTestBase, 'does-not-exist'), join(fakeHome, '.dangling'));
    if (process.platform === 'linux') {
      symlinkSync('/etc', join(fakeHome, 'bad-etc'));
      symlinkSync('/var/run', join(fakeHome, 'bad-var-run'));
      symlinkSync('/tmp', join(fakeHome, 'bad-tmp'));
      symlinkSync(tempBase, join(fakeHome, 'bad-tmp-sub'));
    }
    const realFakeHome = realpathSync(fakeHome);
    const realExternalGemini = realpathSync(externalGemini);
    const realExternalConfig = realpathSync(externalConfig);
    const realExternalBin = realpathSync(externalBin);
    const realExternalFile = realpathSync(externalFile);
    const realExternalDocker = realpathSync(externalDocker);
    const realExternalDockerSock = realpathSync(externalDockerSock);

    const symTargets = collectHomeSymlinkMounts(realFakeHome);
    assert(symTargets.includes(realExternalGemini));
    assert(symTargets.includes(realExternalConfig));
    assert(symTargets.includes(realExternalFile));
    assert(symTargets.includes(realExternalDocker));
    assert(!symTargets.includes(realpathSync(insideDir)));
    assert(!symTargets.includes('/etc'));
    assert(!symTargets.includes('/var/run'));
    assert(!symTargets.includes('/tmp'));
    assert(!symTargets.includes(realpathSync(tempBase)));

    const deduped = deduplicateMountPaths([realExternalGemini, realExternalGemini, join(realExternalGemini, 'sub')]);
    assert.deepEqual(deduped.mounts, [realExternalGemini]);

    const prevHome = process.env.HOME;
    process.env.HOME = fakeHome;
    try {
      const symRestricted = dockerCommand([join(fakeHome, '.custom-bin', 'my-cli')], {
        cwd: externalGemini,
        share: [join(externalGemini, 'nested')],
        dataDir: dataRoot,
        accessMode: 'user-restricted',
      });
      assert.equal(
        symRestricted.args.filter((a) => a === `${realExternalGemini}:${realExternalGemini}:rw`).length,
        1,
        'symlinked ~/.gemini also used as cwd must be mounted exactly once',
      );
      assert(symRestricted.args.includes(`${realExternalConfig}:${realExternalConfig}:rw`));
      assert(symRestricted.args.includes(`${realExternalFile}:${realExternalFile}:rw`));
      assert(symRestricted.args.includes(`/dev/null:${realExternalDockerSock}:ro`));
      assert(!symRestricted.args.includes('/etc:/etc:rw'));
      assert(!symRestricted.args.includes('/var/run:/var/run:rw'));
      assert(!symRestricted.args.includes('/tmp:/tmp:rw'));
      assert(symRestricted.args.includes(realExternalBin), 'symlinked CLI binary target must be preserved in container argv');

      const symUnlimited = dockerCommand(['node', '-v'], {
        cwd: projectDir,
        dataDir: dataRoot,
        accessMode: 'unlimited',
      });
      assert(symUnlimited.args.includes(`${realExternalGemini}:${realExternalGemini}:rw`));
      assert(!symUnlimited.args.includes(`/dev/null:${realExternalDockerSock}:ro`));

      const symStrict = dockerCommand(['node', '-v'], {
        cwd: projectDir,
        dataDir: dataRoot,
        accessMode: 'container-only',
      });
      assert(!symStrict.args.some((a) => a.includes(realExternalGemini)));
      assert(!symStrict.args.some((a) => a.includes(realFakeHome)));

      if (process.platform === 'linux') {
        const symBwrap = userRestrictedHostCommand([process.execPath, '-e', 'process.exit(0)'], {
          cwd: externalGemini,
        });
        if (symBwrap.cmd.endsWith('bwrap')) {
          assert(symBwrap.args.includes(realExternalGemini));
          assert(symBwrap.args.includes(realExternalConfig));
          assert(symBwrap.args.includes(realExternalDockerSock));
          assert(!symBwrap.args.some((a, i) => a === '--bind' && symBwrap.args[i + 1] === '/etc'));
          assert(!symBwrap.args.some((a, i) => a === '--bind' && symBwrap.args[i + 1] === '/var/run'));
          assert(!symBwrap.args.some((a, i) => a === '--bind' && symBwrap.args[i + 1] === '/tmp'));
        }
      }
    } finally {
      if (prevHome === undefined) delete process.env.HOME;
      else process.env.HOME = prevHome;
    }
  } finally {
    rmSync(symlinkTestBase, { recursive: true, force: true });
    if (!hadScratchRoot) {
      rmSync(symlinkScratchRoot, { recursive: true, force: true });
    }
  }

  // 10. Docker login command, auth target home, file-based auth status & auth failure hints.
  const fakeAgyBin = join(tempBase, 'fake-agy');
  writeFileSync(fakeAgyBin, '#!/bin/sh\nexit 0\n', 'utf8');
  const agyLoginStrict = dockerLoginCommand('antigravity', {
    accessMode: 'container-only',
    dataDir: dataRoot,
    cwd: projectDir,
    hostBin: fakeAgyBin,
  });
  assert.equal(agyLoginStrict.bin, fakeAgyBin);
  assert.deepEqual(agyLoginStrict.args, ['login']);
  assert.equal(agyLoginStrict.env?.AGY_CLI_FORCE_FILE_TOKEN_STORAGE, '1');
  assert.equal(agyLoginStrict.env?.HOME, dockerAuthTargetHome('container-only', dataRoot, 'antigravity'));
  assert.equal(agyLoginStrict.env?.XDG_CONFIG_HOME, join(agyLoginStrict.env.HOME, '.config'));

  const agyLoginUser = dockerLoginCommand('antigravity', {
    accessMode: 'user-restricted',
    dataDir: dataRoot,
    cwd: projectDir,
    hostBin: fakeAgyBin,
  });
  assert.equal(agyLoginUser.env?.HOME, realpathSync(homedir()));
  assert.equal(agyLoginUser.env?.AGY_CLI_FORCE_FILE_TOKEN_STORAGE, '1');

  const agyLoginNoHost = dockerLoginCommand('antigravity', {
    accessMode: 'container-only',
    dataDir: dataRoot,
    cwd: projectDir,
  });
  assert(agyLoginNoHost.bin.endsWith('docker'));
  assert(agyLoginNoHost.args.includes('--no-browser'));

  const claudeStrictAuth = await dockerProviderAuthStatus('claude', {
    accessMode: 'container-only',
    dataDir: dataRoot,
    env: {},
  });
  assert.equal(claudeStrictAuth.authenticated, false);
  mkdirSync(join(claudeStrictAuth.homeDir, '.claude'), { recursive: true });
  writeFileSync(join(claudeStrictAuth.homeDir, '.claude', '.credentials.json'), '{}', 'utf8');
  const claudeStrictAuthAfter = await dockerProviderAuthStatus('claude', {
    accessMode: 'container-only',
    dataDir: dataRoot,
    env: {},
  });
  assert.equal(claudeStrictAuthAfter.authenticated, true);

  const agyHint = dockerAuthFailureHint(
    'antigravity',
    'user-restricted',
    "Error: authentication required. Run 'agy login' or 'agy' to log in, then retry.",
  );
  assert(agyHint && agyHint.includes('AGY_CLI_FORCE_FILE_TOKEN_STORAGE=1'), 'antigravity Docker hint must explain file-based token login');
  assert.equal(dockerAuthFailureHint('antigravity', 'user-restricted', 'some unrelated network error'), undefined);

  // Antigravity file-token vault sync: survives host keyring refresh deleting ~/.gemini/antigravity-cli/antigravity-oauth-token-unified.
  const agyHostHome = join(tempBase, 'agy-host-home');
  const agyDataDir = join(tempBase, 'agy-data');
  const agyHostCli = join(agyHostHome, '.gemini', 'antigravity-cli');
  const agyHostToken = join(agyHostCli, 'antigravity-oauth-token-unified');
  const agyVaultToken = join(agyDataDir, 'docker-homes', 'antigravity', '.gemini', 'antigravity-cli', 'antigravity-oauth-token-unified');
  mkdirSync(agyHostCli, { recursive: true });
  assert.equal(hasAntigravityFileToken(agyHostHome), false);
  writeFileSync(agyHostToken, '{"access_token":"v1"}', 'utf8');
  assert.equal(hasAntigravityFileToken(agyHostHome), true);
  // First sync backs up host file token into persistent Quorum vault.
  syncAntigravityDockerToken('user-restricted', agyDataDir, 'before', agyHostHome);
  assert.equal(readFileSync(agyVaultToken, 'utf8'), '{"access_token":"v1"}');
  // Simulate host keyring refresh deleting the host file token; next Docker run restores it automatically.
  rmSync(agyHostToken, { force: true });
  assert.equal(hasAntigravityFileToken(agyHostHome), false);
  syncAntigravityDockerToken('user-restricted', agyDataDir, 'before', agyHostHome);
  assert.equal(readFileSync(agyHostToken, 'utf8'), '{"access_token":"v1"}');
  // Repeated before-syncs with identical bytes must not ping-pong timestamps.
  const stableMtimeBefore = statSync(agyVaultToken).mtimeMs;
  syncAntigravityDockerToken('user-restricted', agyDataDir, 'before', agyHostHome);
  assert.equal(statSync(agyVaultToken).mtimeMs, stableMtimeBefore);
  // Refreshed token written inside Docker is mirrored back to vault after run, even with identical mtime granularity.
  const vaultStatBeforeRefresh = statSync(agyVaultToken);
  writeFileSync(agyHostToken, '{"access_token":"v2-refreshed"}', 'utf8');
  utimesSync(agyHostToken, vaultStatBeforeRefresh.atime, vaultStatBeforeRefresh.mtime);
  syncAntigravityDockerToken('user-restricted', agyDataDir, 'after', agyHostHome);
  assert.equal(readFileSync(agyVaultToken, 'utf8'), '{"access_token":"v2-refreshed"}');
  // Strict container-only mode seeds vault from host file token if vault is empty, and updates when host token is strictly newer.
  const agyStrictData = join(tempBase, 'agy-strict-data');
  const agyStrictVaultToken = join(
    agyStrictData,
    'docker-homes',
    'antigravity',
    '.gemini',
    'antigravity-cli',
    'antigravity-oauth-token-unified',
  );
  syncAntigravityDockerToken('container-only', agyStrictData, 'before', agyHostHome);
  assert.equal(readFileSync(agyStrictVaultToken, 'utf8'), '{"access_token":"v2-refreshed"}');
  const strictVaultStat = statSync(agyStrictVaultToken);
  writeFileSync(agyHostToken, '{"access_token":"v3-newer"}', 'utf8');
  utimesSync(agyHostToken, strictVaultStat.atime, new Date(strictVaultStat.mtimeMs + 5_000));
  syncAntigravityDockerToken('container-only', agyStrictData, 'before', agyHostHome);
  assert.equal(readFileSync(agyStrictVaultToken, 'utf8'), '{"access_token":"v3-newer"}');

  // dockerCommand explicitly forces file token storage for Antigravity containers.
  const agyContainerCmd = dockerCommand(['agy', '--version'], {
    cwd: projectDir,
    accessMode: 'user-restricted',
    dataDir: agyDataDir,
    provider: 'antigravity',
  });
  assert(
    agyContainerCmd.args.includes('AGY_CLI_FORCE_FILE_TOKEN_STORAGE=1'),
    'antigravity dockerCommand must pass AGY_CLI_FORCE_FILE_TOKEN_STORAGE=1',
  );

  // 11. CLI argument parsing for --docker, --access-mode, --codeart.
  const cli = parseArgs(['--docker', '--access-mode', 'container-host-info', '--codeart', '-p', 'Hello', projectDir], projectDir);
  assert.equal(cli.docker, true);
  assert.equal(cli.accessMode, 'container-host-info');
  assert.equal(cli.codeArt, true);
  assert.equal(cli.print, 'Hello');
  assert.equal(cli.errors.length, 0);
} finally {
  if (prevPath === undefined) {
    delete process.env.PATH;
  } else {
    process.env.PATH = prevPath;
  }
  rmSync(tempBase, { recursive: true, force: true });
}

console.log('Agent security & Docker checks passed: 4 access modes, Docker hardening, host-info snapshot, socket/distro/root-exploit guards and CLI flags.');
