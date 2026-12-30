import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { homedir, tmpdir } from 'node:os';
import { join } from 'node:path';
import {
  AGENT_ACCESS_MODES,
  resolveEffectiveExecutionPolicy,
  securityPolicyPrompt,
  validateCommandOrCode,
} from '../shared/agent-security.ts';
import { collectHostInfoSnapshot, dockerCommand, sanitizeDockerImage } from '../electron/providers/docker.ts';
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
    env: { DOCKER_HOST: 'unix:///var/run/docker.sock', MY_VAR: 'ok' },
  });
  assert(c3.args.includes('--read-only'));
  assert(c3.args.includes('--cap-drop=ALL'));
  assert(c3.args.includes('--security-opt=no-new-privileges:true'));
  assert(c3.args.includes('QUORUM_ACCESS_MODE=user-restricted'));
  assert(c3.args.includes('QUORUM_DOCKER_SOCKET_BLOCKED=1'));
  assert(c3.args.includes('QUORUM_DISTRO_PROTECTED=1'));
  assert(c3.args.includes('DOCKER_HOST='));
  assert(!c3.args.includes('DOCKER_HOST=unix:///var/run/docker.sock'));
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

  // 9. CLI argument parsing for --docker, --access-mode, --codeart.
  const cli = parseArgs(['--docker', '--access-mode', 'container-host-info', '--codeart', '-p', 'Hello', projectDir], projectDir);
  assert.equal(cli.docker, true);
  assert.equal(cli.accessMode, 'container-host-info');
  assert.equal(cli.codeArt, true);
  assert.equal(cli.print, 'Hello');
  assert.equal(cli.errors.length, 0);
} finally {
  rmSync(tempBase, { recursive: true, force: true });
}

console.log('Agent security & Docker checks passed: 4 access modes, Docker hardening, host-info snapshot, socket/distro/root-exploit guards and CLI flags.');
