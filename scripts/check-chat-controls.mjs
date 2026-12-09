import assert from 'node:assert/strict';
import { applyEvent } from '../src/lib/reduce.ts';
import { activeToolActivity, currentActivity, toolKind } from '../src/lib/toolActivity.ts';
import { quotaMeters } from '../src/lib/usageMeters.ts';
import {
  CLAUDE_MODELS,
  IMAGE_ENGINES,
  PROVIDER_ORDER,
  canonicalModel,
  currentMode,
  defaultVisibleModel,
  enabledProviders,
  isChatModel,
  isModelHidden,
  isProviderEnabled,
  modePatch,
  modelChoices,
  modelEfforts,
  modelLabel,
  modesFor,
  moveProvider,
  orderedProviders,
  reorderProvider,
  selectModelOptions,
  toggleHiddenModel,
  toggleProviderDisabled,
} from '../shared/catalog.ts';
import { buildClaude, ClaudeParser } from '../electron/providers/claude.ts';
import { buildCodex, CodexParser } from '../electron/providers/codex.ts';
import { buildOpenCode } from '../electron/providers/opencode.ts';
import { runOllama, ollamaStatus } from '../electron/providers/ollama.ts';
import { buildAntigravity } from '../electron/providers/antigravity.ts';
import { parseAgyModels } from '../shared/antigravity-models.ts';
import { compareSemverBase, isNewerVersion, parseReleaseTag } from '../shared/updater-version.ts';

const req = (provider, options) => ({ runId: 'check', provider, cwd: '/tmp', prompt: 'Hello', options });
const quotaFixture = [
  'Current session', 'Current week (all models)', 'Current week (Fable only)',
  'Last 24h · these are independent characteristics of your usage, not a breakdown',
  'Last 24 hours', 'Daily usage', 'Current week (Sonnet only)', 'Unknown statistic',
].map((label, i) => ({ label, percent: i < 3 ? 20 : 99, kind: 'used' }));
assert.deepEqual(quotaMeters('claude', quotaFixture), quotaFixture.slice(0, 3));
assert.equal(Math.max(...quotaMeters('claude', quotaFixture).map((m) => m.percent)), 20);
assert.equal(quotaMeters('antigravity', quotaFixture), quotaFixture);
assert.equal(quotaMeters('codex', quotaFixture), quotaFixture);
assert.equal(quotaMeters('claude', [{ label: 'Fable', group: 'Current week', percent: 10, kind: 'used' }]).length, 1);
const builders = { claude: buildClaude, codex: buildCodex, antigravity: buildAntigravity };
for (const provider of Object.keys(builders)) {
  for (const mode of modesFor(provider)) {
    const options = modePatch(provider, mode);
    assert.equal(currentMode(provider, options), mode, `${provider}: ${mode} roundtrip`);
    const args = builders[provider](req(provider, options)).args;
    const bypass = args.some((a) => a === '--dangerously-skip-permissions' || a === '--dangerously-bypass-approvals-and-sandbox');
    assert.equal(bypass, mode === 'full', `${provider}: bypass only in full access`);
    if (provider === 'codex' && mode !== 'full') {
      assert(args.includes('workspace-write'));
      assert(args.includes(`approval_policy="${options.approvalPolicy}"`));
    }
    // Changing from full access must remove all rights from the previous mode.
    const changed = { ...modePatch(provider, 'full'), ...options };
    assert.equal(currentMode(provider, changed), mode);
  }
}
assert.equal(isChatModel('gpt-reserve'), false);
assert.equal(isChatModel('codex-auto-review'), false);
assert.equal(isChatModel('opencode/gpt-reserve'), false);
assert.equal(isChatModel('gpt-6.1-sol'), true);
assert.equal(currentMode('codex', { sandbox: 'read-only' }), 'plan');
assert.equal(currentMode('antigravity', { permission: 'allow-commands' }), 'full');
assert.equal(currentMode('claude', { permission: 'bypassPermissions' }), 'full');
const raw = { id: 'opencode/deepseek-v4.1-flash-free', label: 'opencode/deepseek-v4.1-flash-free' };
assert.equal(modelLabel(raw), 'DeepSeek v4.1 Flash · Free');
assert.equal(raw.id, 'opencode/deepseek-v4.1-flash-free');
assert.equal(modelLabel({ id: 'gpt-6.1-sol', label: 'GPT-6.1-Sol' }), 'GPT-6.1-Sol');
assert.deepEqual(modelEfforts('codex', { id: 'test', label: 'Test', efforts: ['low', 'ultra'] }), ['low', 'ultra']);
assert.deepEqual(modelEfforts('codex', { id: 'test', label: 'Test', efforts: [] }), []);
assert.deepEqual(modelEfforts('antigravity'), ['low', 'medium', 'high']);
assert(buildClaude(req('claude', { effort: 'xhigh' })).args.includes('xhigh'));
{
  const r = buildCodex({ ...req('codex', { sandbox: 'read-only', profile: 'p', oss: true, localProvider: 'ollama', addDirs: ['/tmp'], approvalPolicy: 'untrusted' }), resume: { sessionId: 'abc' } }).args;
  const ri = r.indexOf('resume');
  for (const f of ['-s', '-p', '--oss', '--local-provider', '--add-dir', '-C']) assert(r.indexOf(f) >= 0 && r.indexOf(f) < ri, f);
  assert(!r.join(' ').includes('untrusted'));
}
assert(buildCodex(req('codex', { effort: 'ultra' })).args.includes('model_reasoning_effort="ultra"'));
const agy = buildAntigravity(req('antigravity', { model: 'a-model', effort: 'low' })).args;
assert(agy.includes('a-model'));
assert(!agy.includes('a-model-low'));
assert(agy.includes('--effort'));
assert(agy.includes('low'));
assert(buildAntigravity(req('antigravity', { model: 'a-model-high' })).args.includes('a-model-high'));
assert.equal(IMAGE_ENGINES.find((e) => e.id === 'nano-banana-2').model, 'gemini-3.1-flash-image');
assert.equal(IMAGE_ENGINES.find((e) => e.id === 'gpt-image-2.5-sunburst').model, 'gpt-image-2.5-sunburst');
const command = { kind: 'tool', id: 'cmd', name: 'exec_command', input: { cmd: 'npm run build' }, running: true };
const search = { kind: 'tool', id: 'search', name: 'Grep', input: { pattern: 'TODO' }, running: true };
assert.equal(activeToolActivity([]), null);
assert.deepEqual(activeToolActivity([command, search]), { count: 2, kind: 'search', summary: 'TODO' });
assert.equal(activeToolActivity([command, { ...search, running: false }]).summary, 'npm run build');
assert.equal(activeToolActivity([{ ...command, running: false }]), null);
assert.equal(activeToolActivity([{ ...command, input: { command: 'echo\nhello' } }]).summary, 'echo hello');
assert.equal(toolKind('apply_patch'), 'edit');
assert.equal(toolKind('read_file'), 'read');
const stopped = applyEvent({ id: 'm', role: 'assistant', createdAt: 0, blocks: [command] }, { type: 'done', ok: false, error: 'Abgebrochen' });
assert.equal(activeToolActivity(stopped.blocks), null);
assert.equal(stopped.error, 'Abgebrochen');
assert.deepEqual(CLAUDE_MODELS.filter((m) => !m.legacy).map((m) => m.label), ['Claude Fable 5.2', 'Claude Fable 5.1', 'Claude Opus 5.5', 'Claude Sonnet 5.5', 'Claude Haiku 5.5']);
for (const id of ['claude-fable-5', 'claude-opus-5', 'claude-sonnet-5', 'claude-haiku-4-5-20251001']) {
  assert(CLAUDE_MODELS.find((m) => m.id === id)?.legacy);
  assert(buildClaude(req('claude', { model: id })).args.includes(id));
}
assert.equal(canonicalModel('claude', 'fable'), 'claude-fable-5-2');
assert.equal(canonicalModel('claude', 'claude-fable-5-1'), 'claude-fable-5-1');
assert(buildClaude(req('claude', { model: 'fable' })).args.includes('claude-fable-5-2'));
assert.equal(canonicalModel('claude', 'sonnet'), 'claude-sonnet-5-5');
assert.equal(canonicalModel('ollama', 'llama:latest'), 'llama:latest');
assert(buildClaude(req('claude', { model: 'sonnet' })).args.includes('claude-sonnet-5-5'));
assert(CLAUDE_MODELS.every((m) => !m.label.includes('Latest')));
const modelStatus = { claude: { installed: true, models: [{ id: 'sonnet', label: 'Old alias label' }] }, codex: { installed: true, models: [{ id: 'gpt-text', label: 'GPT Text' }] }, antigravity: { installed: true, models: [] }, ollama: { installed: true, models: [{ id: 'flux:latest', label: 'Flux', image: true }] } };
const claudeChoices = modelChoices('claude', modelStatus);
assert.equal(claudeChoices.filter((m) => m.id === 'claude-sonnet-5-5').length, 1);
assert.equal(claudeChoices.find((m) => m.id === 'claude-sonnet-5-5').label, 'Claude Sonnet 5.5');
const choices = modelChoices('codex', modelStatus, [], true);
const imageChoice = choices.find((m) => m.imageEngine === 'gpt-image-2.5-sunburst');
assert(imageChoice?.image);
assert(choices.some((m) => m.id === 'gpt-text'));
assert(!modelChoices('codex', modelStatus).some((m) => m.imageEngine));
assert.equal(modelChoices('ollama', modelStatus, [], true).filter((m) => m.image).length, 1);
assert.equal(modelChoices('ollama', modelStatus, [], true)[0].imageEngine, 'ollama:flux:latest');
assert(!modelChoices('ollama', modelStatus).length, 'image-only models cannot be selected as text agents');
const imageOptions = selectModelOptions({ model: 'gpt-text', effort: 'high', speed: 'priority', systemPrompt: 'Keep me' }, imageChoice.id, imageChoice, imageChoice.imageEngine);
assert.equal(imageOptions.model, undefined);
assert.equal(imageOptions.imageGen, 'gpt-image-2.5-sunburst');
assert.equal(imageOptions.effort, undefined);
assert.equal(imageOptions.speed, undefined);
assert.equal(imageOptions.systemPrompt, 'Keep me');
const textOptions = selectModelOptions(imageOptions, 'gpt-text', { id: 'gpt-text', label: 'GPT Text' });
assert.equal(textOptions.model, 'gpt-text');
assert.equal(textOptions.imageGen, undefined);
assert.equal(textOptions.systemPrompt, 'Keep me');
// Live status must survive the gap between a completed tool and the next provider event.
assert.equal(currentActivity([]).kind, 'working');
assert.equal(currentActivity([{ ...command, running: false }]).kind, 'processing');
assert.equal(currentActivity([{ kind: 'thinking', text: 'Evaluating results' }]).kind, 'thinking');
assert.equal(currentActivity([{ kind: 'text', text: 'Reply' }]).kind, 'responding');
const claudeParser = new ClaudeParser();
const pushClaude = (value) => claudeParser.push(JSON.stringify(value));
const stream = (event) => pushClaude({ type: 'stream_event', event });
stream({ type: 'message_start', message: { id: 'streamed' } });
const started = stream({ type: 'content_block_start', index: 0, content_block: { type: 'tool_use', id: 'stream-tool', name: 'Bash', input: {} } });
assert.equal(started[0].type, 'tool_start', 'show tools before the full assistant message');
let streamingMessage = applyEvent({ id: 'live', role: 'assistant', createdAt: 0, blocks: [] }, started[0]);
assert.equal(stream({ type: 'content_block_delta', index: 0, delta: { type: 'input_json_delta', partial_json: '{"command":' } }).length, 0);
const argsReady = stream({ type: 'content_block_delta', index: 0, delta: { type: 'input_json_delta', partial_json: '"npm run build"}' } });
streamingMessage = applyEvent(streamingMessage, argsReady[0]);
assert.equal(streamingMessage.blocks.length, 1);
assert.equal(currentActivity(streamingMessage.blocks).summary, 'npm run build');
const resultEvent = pushClaude({ type: 'user', message: { content: [{ type: 'tool_result', tool_use_id: 'stream-tool', content: 'ok' }] } })[0];
streamingMessage = applyEvent(streamingMessage, resultEvent);
assert.equal(currentActivity(streamingMessage.blocks).kind, 'processing');
const lateSnapshot = pushClaude({ type: 'assistant', message: { id: 'streamed', content: [{ type: 'tool_use', id: 'stream-tool', name: 'Bash', input: { command: 'npm run build' } }] } });
streamingMessage = applyEvent(streamingMessage, lateSnapshot[0]);
assert.equal(streamingMessage.blocks[0].running, false, 'late snapshots must not restart finished tools');
const codexParser = new CodexParser();
const pushCodex = (type, item) => codexParser.push(JSON.stringify({ type, item }));
assert.equal(pushCodex('item.started', { id: 'web', type: 'web_search', query: 'current query' })[0].type, 'tool_start');
assert.equal(pushCodex('item.completed', { id: 'web', type: 'web_search', query: 'current query' }).at(-1).type, 'tool_end');
assert.equal(pushCodex('item.started', { id: 'file', type: 'file_change', changes: [{ path: 'app.ts', kind: 'update' }] })[0].type, 'tool_start');
assert.deepEqual(pushCodex('item.started', { id: 'reason', type: 'reasoning', text: 'First' }), [{ type: 'thinking', delta: 'First' }]);
assert.deepEqual(pushCodex('item.updated', { id: 'reason', type: 'reasoning', text: 'First then second' }), [{ type: 'thinking', delta: ' then second' }]);
assert.deepEqual(pushCodex('item.completed', { id: 'reason', type: 'reasoning', text: 'First then second' }), []);
const systemPrompt = 'Answer in German. "Quoted"\nSecond line \\ path';
const instructions = `developer_instructions=${JSON.stringify(systemPrompt)}`;
assert(buildCodex(req('codex', { systemPrompt })).args.includes(instructions));
assert(buildCodex({ ...req('codex', { systemPrompt }), resume: { sessionId: 'existing' } }).args.includes(instructions));
assert(buildCodex({ ...req('codex', { systemPrompt }), review: { target: 'uncommitted' } }).args.includes(instructions));
assert(buildClaude(req('claude', { systemPrompt })).args.includes(systemPrompt));
assert(buildAntigravity(req('antigravity', { systemPrompt })).args.at(-1).startsWith(`-p=${systemPrompt}\n\n---\n\n`));
assert(buildOpenCode(req('opencode', { systemPrompt })).args.at(-1).startsWith(`${systemPrompt}\n\n`));
for (const build of [buildOpenCode, buildAntigravity]) {
  const long = build({ ...req('opencode', { systemPrompt }), prompt: 'x'.repeat(120000) }).args.at(-1);
  assert(long.includes(systemPrompt), 'instructions survive long-message clipping');
}
assert.equal(modelLabel({ id: 'qwen3:8b-Q4_K_M', label: 'qwen3:8b-Q4_K_M' }), 'qwen3:8b-Q4_K_M');
assert.equal(modelLabel({ id: 'team/model:v1.2-q4_K_M', label: 'team/model:v1.2-q4_K_M · 8B' }), 'team/model:v1.2-q4_K_M · 8B');
const originalFetch = globalThis.fetch;
try {
  const model = 'team/model:8b-q4_K_M';
  const payloads = [];
  globalThis.fetch = async (url, init) => {
    if (String(url).endsWith('/api/tags')) return Response.json({ models: [{ name: model, details: { parameter_size: '8B' } }] });
    if (String(url).endsWith('/api/version')) return Response.json({ version: 'test' });
    if (String(url).endsWith('/api/show')) {
      assert.equal(JSON.parse(init.body).model, model);
      return Response.json({ capabilities: ['completion'] });
    }
    assert(String(url).endsWith('/api/chat'));
    payloads.push(JSON.parse(init.body));
    return new Response(JSON.stringify({ message: { content: 'Hallo' }, done: true }) + '\n');
  };
  const status = await ollamaStatus();
  assert.equal(status.models[0].id, model);
  for (const prompt of [systemPrompt, 'Changed instructions']) {
    const result = await runOllama({ ...req('ollama', { model, systemPrompt: prompt }), history: [{ role: 'user', content: 'Earlier question' }, { role: 'assistant', content: 'Earlier answer' }] }, () => {});
    assert.equal(result.text, 'Hallo');
    const payload = payloads.at(-1);
    assert.equal(payload.model, model);
    assert.deepEqual(payload.messages, [{ role: 'system', content: prompt }, { role: 'user', content: 'Earlier question' }, { role: 'assistant', content: 'Earlier answer' }, { role: 'user', content: 'Hello' }]);
  }
} finally { globalThis.fetch = originalFetch; }
// Review: Ziel-Flag ohne '-'-Prompt; ohne Ziel mit stdin-Prompt.
{
  const t = buildCodex({ ...req('codex', {}), review: { target: 'uncommitted' } });
  assert(!t.args.includes('-') && t.stdin === undefined);
  const n = buildCodex({ ...req('codex', {}), review: { target: 'custom' } });
  assert.equal(n.args.at(-1), '-');
  assert.equal(n.stdin, 'Hello');
  assert.deepEqual(buildClaude(req('claude', { allowedTools: 'Bash(git *) Edit' })).args.slice(buildClaude(req('claude', { allowedTools: 'Bash(git *) Edit' })).args.indexOf('--allowedTools') + 1, -0 || undefined).slice(0, 2), ['Bash(git *)', 'Edit']);
  assert.deepEqual(buildCodex(req('codex', { extraArgs: '--flag="a b" -c k=\'x y\'' })).args.slice(-4, -1), ['--flag=a b', '-c', 'k=x y']);
  const p = new CodexParser();
  assert.deepEqual(p.push(JSON.stringify({ type: 'error', message: 'Reconnecting... 1/5' })), []);
  assert.equal(p.push(JSON.stringify({ type: 'turn.completed', usage: { input_tokens: 1, output_tokens: 5, reasoning_output_tokens: 3 } }))[0].outputTokens, 5);
}
// Anbieter-Reihenfolge, Deaktivieren und ausgeblendete Modelle.
{
  assert.deepEqual(orderedProviders(undefined), PROVIDER_ORDER);
  assert.deepEqual(orderedProviders(['kimi', 'claude', 'kimi', 'unknown']), [
    'kimi',
    'claude',
    ...PROVIDER_ORDER.filter((id) => id !== 'kimi' && id !== 'claude'),
  ]);
  const moved = reorderProvider(PROVIDER_ORDER, 'kimi', 0);
  assert.equal(moved[0], 'kimi');
  assert.equal(moved.length, PROVIDER_ORDER.length);
  const dragged = moveProvider(moved, 'claude', 'codex');
  assert.equal(dragged.indexOf('claude'), moved.indexOf('codex'));
  assert.equal(isProviderEnabled('claude', undefined), true);
  const disabled = toggleProviderDisabled(undefined, 'codex');
  assert.deepEqual(disabled, ['codex']);
  assert.equal(isProviderEnabled('codex', disabled), false);
  assert(!enabledProviders(moved, disabled).includes('codex'));
  assert.equal(enabledProviders(moved, disabled)[0], 'kimi');
  assert.deepEqual(toggleProviderDisabled(disabled, 'codex'), []);

  // Ausgeblendete Modelle werden kanonisch gespeichert (Alias -> kanonische ID).
  const hidden = toggleHiddenModel(undefined, 'claude', 'sonnet');
  assert.deepEqual(hidden, { claude: ['claude-sonnet-5-5'] });
  assert.equal(isModelHidden('claude', 'claude-sonnet-5-5', hidden), true);
  assert.equal(isModelHidden('claude', 'sonnet', hidden), true);
  assert.equal(isModelHidden('claude', 'claude-opus-5-5', hidden), false);
  assert.equal(defaultVisibleModel('claude', { installed: true, models: [] }, { hiddenModels: hidden }), 'claude-fable-5-2');
  const unhidden = toggleHiddenModel(hidden, 'claude', 'claude-sonnet-5-5');
  assert.deepEqual(unhidden, {});
  assert.equal(defaultVisibleModel('claude', { installed: true, models: [] }, { hiddenModels: unhidden }), 'claude-sonnet-5-5');
}
// Antigravity: xhigh-Varianten werden mit den übrigen Effort-Stufen gruppiert und aufsteigend sortiert.
{
  const parsed = parseAgyModels([
    '\r⠋ Fetching...\rgemini-4-neon-high\tGemini 4 Neon (High)',
    'gemini-4-neon-xhigh\tGemini 4 Neon (XHigh)',
    'gemini-4-neon-medium\tGemini 4 Neon (Medium)',
    'gemini-4-neon-low\tGemini 4 Neon (Low)',
    'gemini-4-carbon-high\tGemini 4 Carbon (High)',
    'gemini-4-carbon-low\tGemini 4 Carbon (Low)',
    'gemini-pro-orchestrator-neon\tOrchestrator (Neon)',
  ].join('\n'));
  const neon = parsed.find((m) => m.id === 'gemini-4-neon');
  assert(neon, 'gemini-4-neon must be grouped');
  assert.equal(neon.label, 'Gemini 4 Neon');
  assert.deepEqual(neon.efforts, ['low', 'medium', 'high', 'xhigh']);
  assert.equal(neon.effortModels.xhigh, 'gemini-4-neon-xhigh');
  assert.equal(neon.effortModels.high, 'gemini-4-neon-high');
  const carbon = parsed.find((m) => m.id === 'gemini-4-carbon');
  assert.deepEqual(carbon.efforts, ['low', 'high']);
  assert.equal(parsed.find((m) => m.id === 'gemini-pro-orchestrator-neon')?.label, 'Orchestrator (Neon)');
}
// Updater SemVer- und Kanalvergleich für 1.0.0 und Folgeversionen.
{
  assert.deepEqual(parseReleaseTag('v1.0.0'), { base: '1.0.0', channel: 'release', id: 0 });
  assert.deepEqual(parseReleaseTag('1.0.0-release.2'), { base: '1.0.0', channel: 'release', id: 2 });
  assert.equal(compareSemverBase('1.0.1', '1.0.0') > 0, true);
  assert.equal(compareSemverBase('1.10.0', '1.2.0') > 0, true);
  assert.equal(isNewerVersion('v1.0.0', '1.0.0', 'release'), false);
  assert.equal(isNewerVersion('v1.0.1', '1.0.0', 'release'), true);
  assert.equal(isNewerVersion('1.0.0-release.1', '1.0.0', 'release'), true);
  assert.equal(isNewerVersion('v1.0.0', '1.0.0-dev.1faa5830', 'release'), true);
  assert.equal(isNewerVersion('v1.0.0', '1.0.0-beta.4', 'release'), true);
  assert.equal(isNewerVersion('1.0.0-beta.1', '1.0.0', 'beta'), true);
  assert.equal(isNewerVersion('1.0.0-beta.1', '1.0.0-beta.1', 'beta'), false);
  assert.equal(isNewerVersion('0.9.9-beta.2', '1.0.0', 'beta'), false);
  assert.equal(isNewerVersion('1.0.1-beta.1', '1.0.0', 'beta'), true);
  assert.equal(isNewerVersion('1.0.0-beta.5', '1.0.0-beta.4', 'beta'), true);
  assert.equal(isNewerVersion('1.0.0-dev.aaaaaaaa', '1.0.0-dev.bbbbbbbb', 'dev'), true);
  assert.equal(isNewerVersion('1.0.0-dev.aaaaaaaa', '1.0.0-dev.aaaaaaaa', 'dev'), false);
  assert.equal(isNewerVersion('0.9.9', '1.0.0', 'release'), false);
}
console.log('Chat control checks passed: modes, CLI arguments, effort capabilities, model naming, image targets, activity lifecycle, Ollama tags and system prompts.');
