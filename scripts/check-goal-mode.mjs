// Prüft die autonome Zielfunktion (State-Machine, Verify-Gate und echter Mehr-Runden-E2E-Lauf in Node & Native CLI).
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import {
  createGoalState,
  evaluateGoalTurn,
  parseGoalSlashArgs,
  parseGoalVerdict,
  runVerifyCommand,
} from '../shared/goal.ts';

// 1. Protokoll- und Parser-Unit-Checks
assert.deepEqual(
  parseGoalVerdict('Beispiel im Codeblock:\n```md\n<quorum:goal-achieved>\n```\nNoch nicht fertig.'),
  { kind: 'continue' },
);
assert.deepEqual(parseGoalVerdict('Alles geprüft.\n<quorum:goal-achieved>'), {
  kind: 'achieved',
  summary: undefined,
});
assert.deepEqual(parseGoalVerdict('Stopp.\n<quorum:goal-blocked reason="Kein Token">'), {
  kind: 'blocked',
  reason: 'Kein Token',
});
assert.deepEqual(parseGoalSlashArgs('--max 15 --verify "npm test" Alles reparieren'), {
  kind: 'start',
  objective: 'Alles reparieren',
  maxIterations: 15,
  verifyCmd: 'npm test',
});
assert.deepEqual(parseGoalSlashArgs('stop'), { kind: 'stop' });

const state = createGoalState('Tests grün machen', 'npm test', 4);
const step1 = evaluateGoalTurn(state, 'Erster Schritt erledigt.', true);
assert.equal(step1.kind, 'continue');
assert.equal(state.iteration, 2);

const failedVerify = {
  command: 'npm test',
  ok: false,
  exitCode: 1,
  timedOut: false,
  output: 'FAIL auth.test.ts',
  durationMs: 12,
};
const step2 = evaluateGoalTurn(state, 'Fertig!\n<quorum:goal-achieved>', true, undefined, failedVerify);
assert.equal(step2.kind, 'continue');
assert.match(step2.prompt, /FAIL auth\.test\.ts/);
assert.equal(state.iteration, 3);

const passedVerify = {
  command: 'npm test',
  ok: true,
  exitCode: 0,
  timedOut: false,
  output: 'PASS',
  durationMs: 10,
};
const step3 = evaluateGoalTurn(state, 'Jetzt passt alles.\n<quorum:goal-achieved>', true, undefined, passedVerify);
assert.equal(step3.kind, 'finished');
assert.equal(step3.status, 'achieved');

const verifyCheck = runVerifyCommand('echo verify-ok', tmpdir(), 10_000);
assert.equal(verifyCheck.ok, true);
assert.match(verifyCheck.output, /verify-ok/);

// 2. Echter Mehr-Runden-E2E-Test mit zustandsbehaftetem Fake-Provider:
//    Runde 1: Kein Abschluss-Tag -> automatische Runde 2
//    Runde 2: KI behauptet <quorum:goal-achieved>, aber target.done fehlt -> Verify schlägt fehl -> automatische Runde 3
//    Runde 3: KI erstellt target.done & sendet <quorum:goal-achieved> -> Verify besteht -> Exit 0!
const tmp = mkdtempSync(join(tmpdir(), 'quorum-goal-e2e-'));
try {
  const bin = join(tmp, 'fake-bin');
  const ws = join(tmp, 'workspace');
  const dataDir = join(tmp, 'data');
  mkdirSync(bin, { recursive: true });
  mkdirSync(ws, { recursive: true });
  mkdirSync(dataDir, { recursive: true });

  const counterFile = join(tmp, 'turn-count.txt');
  const fakeClaude = join(bin, 'claude');
  writeFileSync(
    fakeClaude,
    `#!/usr/bin/env node
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
const counterPath = ${JSON.stringify(counterFile)};
const count = (existsSync(counterPath) ? Number(readFileSync(counterPath, 'utf8')) : 0) + 1;
writeFileSync(counterPath, String(count));
let text;
if (count === 1) {
  text = 'Runde 1: Analysiere das Ziel und beginne mit der Umsetzung.';
} else if (count === 2) {
  text = 'Runde 2: Behaupte vorschnell fertig zu sein.\\n<quorum:goal-achieved>';
} else {
  writeFileSync(join(process.cwd(), 'target.done'), 'verified-ok\\n');
  text = 'Runde 3: Datei target.done erstellt und geprüft.\\n<quorum:goal-achieved>';
}
process.stdout.write(JSON.stringify({ type: 'system', subtype: 'init', session_id: 'goal-sess-1' }) + '\\n');
process.stdout.write(JSON.stringify({ type: 'assistant', message: { content: [{ type: 'text', text }] } }) + '\\n');
process.stdout.write(JSON.stringify({ type: 'result', subtype: 'success', is_error: false, result: text, session_id: 'goal-sess-1' }) + '\\n');
`,
  );
  chmodSync(fakeClaude, 0o755);

  const env = { ...process.env, QUORUM_DATA_DIR: dataDir, PATH: `${bin}:${process.env.PATH}` };
  const cliBundle = new URL('../dist-cli/quorum.mjs', import.meta.url).pathname;
  if (existsSync(cliBundle)) {
    const run = spawnSync(
      process.execPath,
      [cliBundle, 'goal', '--max', '5', '--verify', 'test -f target.done', '-P', 'claude', '--json', 'Erstelle target.done', ws],
      { env, encoding: 'utf8', timeout: 30_000 },
    );
    assert.equal(run.status, 0, run.stderr);
    const events = run.stdout.trim().split('\n').map((line) => JSON.parse(line));
    const rounds = events.filter((e) => e.type === 'goal_round');
    const verifies = events.filter((e) => e.type === 'goal_verify');
    const done = events.find((e) => e.type === 'goal_done');
    assert.equal(rounds.length, 3, 'should run exactly 3 rounds until verified');
    assert.equal(verifies.length, 2, 'verify runs on round 2 (fail) and round 3 (pass)');
    assert.equal(verifies[0].result.ok, false);
    assert.equal(verifies[1].result.ok, true);
    assert.equal(done?.status, 'achieved');
    assert.equal(readFileSync(join(ws, 'target.done'), 'utf8').trim(), 'verified-ok');
  }

  const nativeCli = new URL('../native/bin/quorum-cli', import.meta.url).pathname;
  if (existsSync(nativeCli)) {
    const wsNative = join(tmp, 'ws-native');
    mkdirSync(wsNative, { recursive: true });
    writeFileSync(counterFile, '0');
    const nativeRun = spawnSync(
      nativeCli,
      ['goal', '--max', '5', '--verify', 'test -f target.done', '-P', 'claude', '--json', 'Erstelle target.done', wsNative],
      { env, encoding: 'utf8', timeout: 45_000 },
    );
    assert.equal(nativeRun.status, 0, nativeRun.stderr);
    const nativeEvents = nativeRun.stdout.trim().split('\n').map((line) => JSON.parse(line));
    const nativeRounds = nativeEvents.filter((e) => e.type === 'goal_round');
    const nativeVerifies = nativeEvents.filter((e) => e.type === 'goal_verify');
    const nativeDone = nativeEvents.find((e) => e.type === 'goal_done');
    assert.equal(nativeRounds.length, 3, 'native quorum-cli should run exactly 3 rounds until verified');
    assert.equal(nativeVerifies.length, 2, 'native verify runs on round 2 (fail) and round 3 (pass)');
    assert.equal(nativeVerifies[0].result.ok, false);
    assert.equal(nativeVerifies[1].result.ok, true);
    assert.equal(nativeDone?.status, 'achieved');
    assert.equal(readFileSync(join(wsNative, 'target.done'), 'utf8').trim(), 'verified-ok');
  }

  console.log('Goal mode protocol & multi-round verification E2E checks passed.');
} finally {
  rmSync(tmp, { recursive: true, force: true });
}
