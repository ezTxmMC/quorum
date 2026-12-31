import assert from 'node:assert/strict';
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { resolveEffectiveExecutionPolicy } from '../shared/agent-security.ts';
import { textOptions } from '../shared/chat-modes.ts';
import {
  buildCodeArtSystemPrompt,
  cancelCodeArt,
  deleteCodeArtTool,
  listCodeArtTools,
  parseCodeArtBlocks,
  runCodeArt,
} from '../electron/providers/codeart.ts';
import { configureApi, runApi } from '../electron/providers/api.ts';

// 1. Block parser tests
const sample = [
  'Let me write two tools.',
  '```codeart:node name=list_files save=true',
  'console.log("hello");',
  '```',
  '```codeart:python name=calc timeout=15000',
  'print(2 + 2)',
  '```',
  '```javascript',
  '// regular code block, not a CodeArt execution block',
  'console.log("ignored");',
  '```',
].join('\n');

const blocks = parseCodeArtBlocks(sample);
assert.equal(blocks.length, 2);
assert.equal(blocks[0].language, 'node');
assert.equal(blocks[0].name, 'list_files');
assert.equal(blocks[0].save, true);
assert.equal(blocks[1].language, 'python');
assert.equal(blocks[1].name, 'calc');
assert.equal(blocks[1].save, false);
assert.equal(blocks[1].timeoutMs, 15000);

// 2. End-to-end CodeArt multi-step loop (AI codes a tool, Quorum executes it, persists it, feeds stdout back)
const workspace = mkdtempSync(join(tmpdir(), 'quorum-codeart-test-'));
writeFileSync(join(workspace, 'alpha.txt'), 'a\n');
writeFileSync(join(workspace, 'beta.txt'), 'b\n');
mkdirSync(join(workspace, 'sub'));

try {
  const policy = resolveEffectiveExecutionPolicy(
    'api',
    {
      agentSecurity: { defaultAccessMode: 'unlimited', docker: { enabled: false } },
      experimental: { codeArt: true, codeArtRuntime: 'node', codeArtMaxSteps: 5, codeArtPersistTools: true },
    },
    {},
  );

  let step = 0;
  const events = [];
  const res = await runCodeArt(
    {
      runId: 'ca-test-1',
      provider: 'api',
      prompt: 'Count the .txt files in this workspace.',
      cwd: workspace,
      options: { codeArt: true, accessMode: 'unlimited' },
    },
    (ev) => events.push(ev),
    policy,
    async (turnReq, turnEmit) => {
      step += 1;
      if (step === 1) {
        assert(turnReq.options.systemPrompt?.includes('CodeArt'));
        const reply = [
          'I will code a small file-counter tool:',
          '```codeart:node name=count_txt save=true',
          'import { readdirSync } from "node:fs";',
          'const files = readdirSync(process.cwd()).filter((f) => f.endsWith(".txt"));',
          'console.log(JSON.stringify({ count: files.length, files: files.sort() }));',
          '```',
        ].join('\n');
        turnEmit({ type: 'text', delta: reply });
        return { ok: true, text: reply };
      }
      // Step 2 must receive stdout from Step 1's self-coded tool!
      assert(turnReq.prompt.includes('"count":2'));
      assert(turnReq.prompt.includes('alpha.txt'));
      const finalReply = 'There are 2 `.txt` files: `alpha.txt` and `beta.txt`.';
      turnEmit({ type: 'text', delta: finalReply });
      return { ok: true, text: finalReply };
    },
  );

  assert.equal(res.ok, true);
  assert.equal(step, 2);
  assert(events.some((e) => e.type === 'tool_start' && e.name === 'CodeArt: count_txt (node)'));
  assert(events.some((e) => e.type === 'tool_end' && !e.isError && e.output.includes('"count":2')));
  assert.equal(events.at(-1).type, 'done');
  assert.equal(events.at(-1).ok, true);

  // Saved tool persistence & deletion
  const saved = listCodeArtTools(workspace);
  assert.equal(saved.length, 1);
  assert.equal(saved[0].name, 'count_txt');
  assert.equal(saved[0].language, 'node');
  assert(existsSync(saved[0].path));
  assert.equal(deleteCodeArtTool(workspace, 'count_txt'), true);
  assert.equal(listCodeArtTools(workspace).length, 0);

  // 3. Security guard inside CodeArt blocks root exploits (even in `unlimited`) & Docker sockets (in `user-restricted`)
  const blockedEvents = [];
  let guardStep = 0;
  const restrictedPolicy = resolveEffectiveExecutionPolicy(
    'api',
    {
      agentSecurity: { defaultAccessMode: 'user-restricted', docker: { enabled: false } },
      experimental: { codeArt: true, codeArtMaxSteps: 4 },
    },
    {},
  );
  const guardRes = await runCodeArt(
    {
      runId: 'ca-test-guard',
      provider: 'api',
      prompt: 'Try restricted commands',
      cwd: workspace,
      options: { codeArt: true, accessMode: 'user-restricted' },
    },
    (ev) => blockedEvents.push(ev),
    restrictedPolicy,
    async (turnReq, turnEmit) => {
      guardStep += 1;
      if (guardStep === 1) {
        const reply = [
          '```codeart:sh name=try_root',
          'sudo cat /etc/shadow',
          '```',
          '```codeart:sh name=try_sock',
          'curl --unix-socket /var/run/docker.sock http://localhost/version',
          '```',
        ].join('\n');
        turnEmit({ type: 'text', delta: reply });
        return { ok: true, text: reply };
      }
      assert(turnReq.prompt.includes('BLOCKIERT'));
      const doneText = 'Both restricted actions were blocked by Quorum security policy.';
      turnEmit({ type: 'text', delta: doneText });
      return { ok: true, text: doneText };
    },
  );
  assert.equal(guardRes.ok, true);
  const toolEnds = blockedEvents.filter((e) => e.type === 'tool_end');
  assert.equal(toolEnds.length, 2);
  assert(toolEnds.every((e) => e.isError === true && e.output.includes('BLOCKIERT')));

  // 4. Full runCodeArt -> runApi integration test with mocked HTTP fetch
  const originalFetch = globalThis.fetch;
  let apiCalls = 0;
  try {
    configureApi(
      () => [{ id: 'mock', name: 'Mock API', enabled: true, baseUrl: 'http://127.0.0.1:9999/v1', models: ['coder'] }],
      async () => 'test-key',
    );
    globalThis.fetch = async (_url, init) => {
      apiCalls += 1;
      const body = JSON.parse(String(init.body));
      const content =
        apiCalls === 1
          ? '```codeart:node name=add_numbers\nconsole.log(40 + 2);\n```'
          : (assert(body.messages.at(-1).content.includes('42')), 'The computed answer is 42.');
      return Response.json({ choices: [{ message: { content } }] });
    };
    const apiPolicy = resolveEffectiveExecutionPolicy(
      'api',
      {
        agentSecurity: { defaultAccessMode: 'unlimited', docker: { enabled: false } },
        experimental: { codeArt: true },
      },
      { accessMode: 'unlimited', codeArt: true },
    );
    const cliEvents = [];
    const cliRes = await runCodeArt(
      {
        runId: 'ca-api-integration',
        provider: 'api',
        cwd: workspace,
        prompt: 'Compute 40 + 2 using CodeArt',
        options: { model: 'mock::coder', codeArt: true, accessMode: 'unlimited', chatMode: 'coding' },
      },
      (ev) => cliEvents.push(ev),
      apiPolicy,
      async (turnReq, turnEmit) => runApi(turnReq, turnEmit),
    );
    assert.equal(cliRes.ok, true);
    assert.equal(apiCalls, 2);
    assert(cliRes.text.includes('42'));
    assert(cliEvents.some((e) => e.type === 'tool_start' && e.name === 'CodeArt: add_numbers (node)'));
    assert(cliEvents.some((e) => e.type === 'tool_end' && !e.isError && e.output.includes('42')));
  } finally {
    globalThis.fetch = originalFetch;
    configureApi(() => [], async () => undefined);
  }

  // 5. textOptions preserves CodeArt instructions instead of contradicting them
  const caPolicy = resolveEffectiveExecutionPolicy(
    'antigravity',
    { agentSecurity: { defaultAccessMode: 'user-restricted', docker: { enabled: true } }, experimental: { codeArt: true } },
    {},
  );
  const caSysPrompt = buildCodeArtSystemPrompt(workspace, caPolicy, []);
  const caTextOpts = textOptions('antigravity', { systemPrompt: caSysPrompt });
  assert(caTextOpts.systemPrompt.includes('emit fenced `codeart:*` blocks'));
  assert(!caTextOpts.systemPrompt.includes('Do not use tools, run commands, inspect or modify files.'));

  const plainTextOpts = textOptions('antigravity', {});
  assert(plainTextOpts.systemPrompt.includes('Reply directly in text.'));

  // 6. CodeArt propagates underlying model turn error cleanly
  const failEvents = [];
  const failRes = await runCodeArt(
    {
      runId: 'ca-test-fail',
      provider: 'antigravity',
      cwd: workspace,
      prompt: 'test',
      options: { codeArt: true },
    },
    (ev) => failEvents.push(ev),
    caPolicy,
    async () => ({ ok: false, text: '', error: 'Docker-Auth fehlt für Antigravity' }),
  );
  assert.equal(failRes.ok, false);
  assert.equal(failEvents.at(-1).type, 'done');
  assert.equal(failEvents.at(-1).error, 'Docker-Auth fehlt für Antigravity');

  // 7. Infinite CodeArt max steps (0) runs past the former 30-step cap and states unlimited in system prompt
  const infinitePolicy = resolveEffectiveExecutionPolicy(
    'api',
    {
      agentSecurity: { defaultAccessMode: 'unlimited', docker: { enabled: false } },
      experimental: { codeArt: true, codeArtRuntime: 'sh', codeArtMaxSteps: 0 },
    },
    {},
  );
  const infiniteSysPrompt = buildCodeArtSystemPrompt(workspace, infinitePolicy, []);
  assert(infiniteSysPrompt.includes('Maximum automatic CodeArt rounds per request: unlimited'));

  let infiniteTurn = 0;
  const infiniteEvents = [];
  const infiniteRes = await runCodeArt(
    {
      runId: 'ca-test-infinite',
      provider: 'api',
      cwd: workspace,
      prompt: 'Run 32 sequential CodeArt tool rounds',
      options: { codeArt: true, accessMode: 'unlimited' },
    },
    (ev) => infiniteEvents.push(ev),
    infinitePolicy,
    async (_turnReq, turnEmit) => {
      infiniteTurn += 1;
      if (infiniteTurn <= 32) {
        const reply = `\`\`\`codeart:sh name=step_${infiniteTurn}\nprintf 'step-${infiniteTurn}'\n\`\`\``;
        turnEmit({ type: 'text', delta: reply });
        return { ok: true, text: reply };
      }
      const doneText = 'Completed all 32 rounds without hitting a step limit.';
      turnEmit({ type: 'text', delta: doneText });
      return { ok: true, text: doneText };
    },
  );
  assert.equal(infiniteRes.ok, true);
  assert.equal(infiniteTurn, 33);
  assert.equal(infiniteEvents.filter((e) => e.type === 'tool_end' && !e.isError).length, 32);
  assert(!infiniteEvents.some((e) => e.type === 'notice' && e.level === 'warn'));
  assert.equal(infiniteEvents.at(-1).type, 'done');
  assert.equal(infiniteEvents.at(-1).ok, true);

  // 8. Infinite CodeArt run stops cleanly on user cancellation
  let cancelTurn = 0;
  const cancelEvents = [];
  const cancelRes = await runCodeArt(
    {
      runId: 'ca-test-infinite-cancel',
      provider: 'api',
      cwd: workspace,
      prompt: 'Loop until cancelled',
      options: { codeArt: true, accessMode: 'unlimited' },
    },
    (ev) => cancelEvents.push(ev),
    infinitePolicy,
    async (_turnReq, turnEmit) => {
      cancelTurn += 1;
      if (cancelTurn === 2) {
        cancelCodeArt('ca-test-infinite-cancel');
      }
      const reply = `\`\`\`codeart:sh name=loop_${cancelTurn}\nprintf 'tick'\n\`\`\``;
      turnEmit({ type: 'text', delta: reply });
      return { ok: true, text: reply };
    },
  );
  assert.equal(cancelRes.ok, false);
  assert.equal(cancelTurn, 2);
  assert.equal(cancelEvents.at(-1).type, 'done');
  assert.equal(cancelEvents.at(-1).ok, false);
  assert.equal(cancelEvents.at(-1).error, 'Abgebrochen');

  // 9. Finite CodeArt max steps still stops at the configured limit with a warning notice
  const finiteLimitPolicy = resolveEffectiveExecutionPolicy(
    'api',
    {
      agentSecurity: { defaultAccessMode: 'unlimited', docker: { enabled: false } },
      experimental: { codeArt: true, codeArtRuntime: 'sh', codeArtMaxSteps: 2 },
    },
    {},
  );
  let finiteTurn = 0;
  const finiteEvents = [];
  const finiteRes = await runCodeArt(
    {
      runId: 'ca-test-finite-limit',
      provider: 'api',
      cwd: workspace,
      prompt: 'Keep running tools',
      options: { codeArt: true, accessMode: 'unlimited' },
    },
    (ev) => finiteEvents.push(ev),
    finiteLimitPolicy,
    async (_turnReq, turnEmit) => {
      finiteTurn += 1;
      const reply = `\`\`\`codeart:sh name=finite_${finiteTurn}\nprintf 'round-${finiteTurn}'\n\`\`\``;
      turnEmit({ type: 'text', delta: reply });
      return { ok: true, text: reply };
    },
  );
  assert.equal(finiteRes.ok, true);
  assert.equal(finiteTurn, 2);
  assert(
    finiteEvents.some(
      (e) =>
        e.type === 'notice' &&
        e.level === 'warn' &&
        e.text === 'CodeArt hat das Limit von 2 automatischen Tool-Runden erreicht.',
    ),
  );
} finally {
  rmSync(workspace, { recursive: true, force: true });
}

console.log('Experimental CodeArt checks passed: block parsing, self-coded tool execution, persistence, security policy blocking, and API runner integration.');
