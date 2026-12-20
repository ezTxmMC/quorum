import assert from 'node:assert/strict';
import { API_PRESETS } from '../shared/api-presets.ts';
import { KIMI_MODELS, PROVIDERS, canonicalModel, currentMode, modeLabel, modePatch, modelChoices, modelLabel, modesFor } from '../shared/catalog.ts';
import { parseKimiModels } from '../shared/kimi-models.ts';
import { apiCost, priceFor } from '../shared/pricing.ts';
import { KimiParser, buildKimi, kimiAcpMode, kimiAllowsPermissionPrompts, kimiShouldUseAcp } from '../electron/providers/kimi.ts';

const kimiPreset = API_PRESETS.find((preset) => preset.name === 'Kimi AI');
assert.ok(kimiPreset, 'Kimi AI API preset exists');
assert.equal(kimiPreset.baseUrl, 'https://api.moonshot.ai/v1');
assert.deepEqual(kimiPreset.models, ['kimi-k3.1-pro', 'kimi-k3.1-pro-highspeed', 'kimi-k3', 'kimi-k3-256k']);

assert.equal(PROVIDERS.kimi.bin, 'kimi');
assert.ok(KIMI_MODELS.some((model) => model.id === 'kimi-code/k3.1-pro'));
assert.ok(KIMI_MODELS.some((model) => model.id === 'kimi-code/k3'));
assert.equal(canonicalModel('kimi', 'kimi-k3.1-pro'), 'kimi-code/k3.1-pro', 'chats saved with the old CLI ids keep working');
assert.equal(canonicalModel('kimi', 'kimi-code/k3'), 'kimi-code/k3');
assert.equal(canonicalModel('api', 'kimi-k3.1-pro'), 'kimi-k3.1-pro', 'the Moonshot API keeps its own ids');

const listed = parseKimiModels(JSON.stringify({ providers: { 'managed:kimi-code': { apiKey: 'secret' } }, models: {
  'kimi-code/k3': { provider: 'managed:kimi-code', model: 'k3', displayName: 'K3 (Retiring Dec 18)' },
  'kimi-code/kimi-for-coding': { provider: 'managed:kimi-code', model: 'kimi-for-coding', displayName: 'K2.8 Preview' },
  'kimi-code/k3.1-pro': { provider: 'managed:kimi-code', model: 'k3.1-pro', displayName: 'K3.1 Pro', supportEfforts: ['low', 'high'] },
  'custom/x': { provider: 'managed:kimi-code', model: 'x' },
} }));
assert.deepEqual(listed, [
  { id: 'kimi-code/k3.1-pro', label: 'Kimi K3.1 Pro', efforts: ['low', 'high'], group: undefined },
  { id: 'kimi-code/kimi-for-coding', label: 'Kimi K2.8 Preview', efforts: [], group: undefined },
  { id: 'custom/x', label: 'custom/x', efforts: [], group: undefined },
  { id: 'kimi-code/k3', label: 'Kimi K3', efforts: [], group: undefined, legacy: true },
]);
assert.ok(!JSON.stringify(listed).includes('secret'), 'credentials never leave the parser');
assert.deepEqual(parseKimiModels('not json'), []);
assert.equal(parseKimiModels(JSON.stringify({ models: { a: { provider: 'managed:one' }, b: { provider: 'two' } } }))[0].group, 'one', 'several providers are grouped');
const dynamic = { kimi: { installed: true, models: listed } };
assert.deepEqual(modelChoices('kimi', dynamic).map((model) => model.id), ['kimi-code/k3.1-pro', 'kimi-code/kimi-for-coding', 'custom/x', 'kimi-code/k3'], 'the CLI list replaces the built-in fallback');
assert.ok(modelChoices('kimi', {}).some((model) => model.id === 'kimi-code/k3'), 'fallback list without the CLI');
assert.deepEqual(modesFor('kimi'), ['ask', 'plan', 'yolo', 'auto'], 'kimi supports ask, plan, yolo, and auto modes');
for (const mode of modesFor('kimi')) {
  const patched = modePatch('kimi', mode);
  assert.equal(currentMode('kimi', patched), mode, `kimi mode ${mode} roundtrips`);
}
assert.equal(currentMode('kimi', { permission: 'coder', fullAccess: true }), 'auto', 'legacy coder/fullAccess maps to auto');
assert.equal(modeLabel('kimi', 'yolo'), 'YOLO');
assert.equal(modeLabel('kimi', 'auto'), 'Auto');
assert.equal(kimiAcpMode({ permission: 'manual' }), 'default');
assert.equal(kimiAcpMode({ permission: 'plan' }), 'plan');
assert.equal(kimiAcpMode({ permission: 'yolo' }), 'yolo');
assert.equal(kimiAcpMode({ permission: 'auto' }), 'auto');
assert.equal(kimiAcpMode({ permission: 'coder', fullAccess: true }), 'auto');
assert.equal(kimiAcpMode({ chatMode: 'text', permission: 'auto' }), 'default');
assert.equal(kimiAllowsPermissionPrompts('auto'), true);
assert.equal(kimiAllowsPermissionPrompts('yolo'), false);
assert.equal(kimiAllowsPermissionPrompts('plan'), false);
assert.equal(kimiAllowsPermissionPrompts('default'), false);
assert.equal(kimiShouldUseAcp({ permission: 'yolo' }), true);
assert.equal(kimiShouldUseAcp({ permission: 'yolo', extraArgs: '--max-steps 5' }), false);

assert.equal(modelLabel({ id: 'kimi-k3.1-pro', label: 'kimi-k3.1-pro' }), 'Kimi K3.1 Pro');
assert.equal(modelLabel({ id: 'kimi-k3.1-pro-highspeed', label: 'kimi-k3.1-pro-highspeed' }), 'Kimi K3.1 Pro Highspeed');
assert.equal(modelLabel({ id: 'kimi-k3-256k', label: 'kimi-k3-256k' }), 'Kimi K3 256K');

assert.deepEqual(priceFor('kimi-k3.1-pro', 'api'), { in: 2, out: 10, cache: 0.2 });
assert.deepEqual(priceFor('kimi-k3', 'api'), { in: 3, out: 15, cache: 0.3 });
assert.deepEqual(priceFor(undefined, 'kimi'), { in: 2, out: 10, cache: 0.2 });
const cost = apiCost({ inputTokens: 1_000_000, outputTokens: 500_000, cachedTokens: 500_000 }, 'kimi-k3.1-pro', 'api');
assert.ok(cost && Math.abs(cost.usd - 6.1) < 1e-6);

const built = buildKimi({
  runId: 'r1',
  provider: 'kimi',
  cwd: '/tmp',
  prompt: 'Explain this module',
  options: {
    model: 'kimi-k3.1-pro',
    effort: 'high',
    permission: 'yolo',
    systemPrompt: 'Be concise',
  },
  resume: { sessionId: 'sess-42' },
  images: ['/tmp/shot.png'],
});
assert.deepEqual(built.args.slice(0, 6), [
  '--output-format',
  'stream-json',
  '--model',
  'kimi-code/k3.1-pro',
  '--session',
  'sess-42',
]);
assert.equal(built.args[6], '-p');
assert.deepEqual(built.env, { KIMI_MODEL_THINKING_EFFORT: 'high' });
assert.match(built.args[7], /Be concise/);
assert.match(built.args[7], /@\/tmp\/shot\.png/);
assert.match(built.args[7], /Explain this module/);
for (const removed of ['--print', '--thinking', '--no-thinking', '--yolo', '--auto']) {
  assert.ok(!built.args.includes(removed), `${removed} is rejected by the Kimi Code CLI in prompt mode`);
}

const builtAuto = buildKimi({
  runId: 'r2',
  provider: 'kimi',
  cwd: '/tmp',
  prompt: 'Fix tests',
  options: { effort: 'low', fullAccess: true, addDirs: ['/tmp/extra'] },
  resume: { continueLast: true },
});
assert.ok(!builtAuto.args.includes('--no-thinking'));
assert.deepEqual(builtAuto.env, { KIMI_MODEL_THINKING_EFFORT: 'low' });
assert.deepEqual(builtAuto.args.slice(builtAuto.args.indexOf('--add-dir'), builtAuto.args.indexOf('--add-dir') + 2), ['--add-dir', '/tmp/extra']);
assert.ok(!builtAuto.args.includes('--auto'));
assert.ok(!builtAuto.args.includes('--agent'), '--agent must not be combined with --continue');
assert.ok(builtAuto.args.includes('--continue'));

const builtPlanNew = buildKimi({
  runId: 'r3',
  provider: 'kimi',
  cwd: '/tmp',
  prompt: 'Plan refactor',
  options: { permission: 'plan', model: 'kimi-code/k3.1-pro' },
});
assert.deepEqual(
  builtPlanNew.args.slice(builtPlanNew.args.indexOf('--agent'), builtPlanNew.args.indexOf('--agent') + 2),
  ['--agent', 'plan'],
  'new plan session uses --agent plan',
);
assert.ok(!builtPlanNew.args.includes('--plan'), '--plan is rejected with --prompt');
assert.equal(builtPlanNew.env, undefined, 'no effort override env when effort is unset');

const builtPlanResume = buildKimi({
  runId: 'r4',
  provider: 'kimi',
  cwd: '/tmp',
  prompt: 'Refine plan',
  options: { permission: 'plan' },
  resume: { sessionId: 'sess-99' },
});
assert.ok(!builtPlanResume.args.includes('--agent'), '--agent must not be combined with --session');
assert.match(builtPlanResume.args[builtPlanResume.args.length - 1], /Plan-Modus aktiv/);

const builtCoderNew = buildKimi({
  runId: 'r5',
  provider: 'kimi',
  cwd: '/tmp',
  prompt: 'Implement feature',
  options: { permission: 'coder', fullAccess: true },
});
assert.deepEqual(
  builtCoderNew.args.slice(builtCoderNew.args.indexOf('--agent'), builtCoderNew.args.indexOf('--agent') + 2),
  ['--agent', 'coder'],
  'new full/coder session uses --agent coder',
);

const parser = new KimiParser();
const events = [
  ...parser.push(JSON.stringify({ type: 'assistant', session_id: 'kimi-s1', message: { content: [{ type: 'thinking', thinking: 'Checking files' }, { type: 'tool_use', id: 'call-1', name: 'read_file', input: { path: 'a.ts' } }] } })),
  ...parser.push(JSON.stringify({ type: 'tool_result', tool_use_id: 'call-1', content: 'ok', is_error: false })),
  ...parser.push(JSON.stringify({ type: 'content_block_delta', delta: { text: 'Done!' } })),
  ...parser.push(JSON.stringify({ type: 'result', usage: { input_tokens: 120, output_tokens: 45, cache_read_input_tokens: 20 } })),
  ...parser.end(),
];
assert.ok(events.some((event) => event.type === 'session' && event.sessionId === 'kimi-s1'));
assert.ok(events.some((event) => event.type === 'thinking' && event.delta === 'Checking files'));
assert.ok(events.some((event) => event.type === 'tool_start' && event.id === 'call-1' && event.name === 'read_file'));
assert.ok(events.some((event) => event.type === 'tool_end' && event.id === 'call-1' && event.output === 'ok' && !event.isError));
assert.ok(events.some((event) => event.type === 'text' && event.delta === 'Done!'));
assert.ok(events.some((event) => event.type === 'usage' && event.inputTokens === 120 && event.outputTokens === 45 && event.cachedTokens === 20));

// Real Kimi Code 2.7.3 stream-json wire format: meta frames, OpenAI-style tool_calls with JSON string arguments, role="tool" and resume_hint.
const parser27 = new KimiParser();
const events27 = [
  ...parser27.push(JSON.stringify({ role: 'meta', type: 'system.version', version: '2.7.3' })),
  ...parser27.push(JSON.stringify({ role: 'assistant', tool_calls: [{ type: 'function', id: 'tool_abc', function: { name: 'Read', arguments: '{"path":"/tmp/demo.txt"}' } }] })),
  ...parser27.push(JSON.stringify({ role: 'tool', tool_call_id: 'tool_abc', content: '1\thello kimi' })),
  ...parser27.push(JSON.stringify({ role: 'assistant', content: 'HELLO KIMI' })),
  ...parser27.push(JSON.stringify({ role: 'meta', type: 'session.resume_hint', session_id: 'session_real_1', content: 'To resume this session: kimi -r session_real_1' })),
  ...parser27.end(),
];
assert.ok(events27.some((event) => event.type === 'tool_start' && event.id === 'tool_abc' && event.name === 'Read' && event.input?.path === '/tmp/demo.txt'));
assert.ok(events27.some((event) => event.type === 'tool_end' && event.id === 'tool_abc' && event.output === '1\thello kimi' && !event.isError));
assert.ok(events27.some((event) => event.type === 'text' && event.delta === 'HELLO KIMI'));
assert.ok(events27.some((event) => event.type === 'session' && event.sessionId === 'session_real_1'));
assert.ok(!events27.some((event) => event.type === 'text' && event.delta.includes('To resume this session')), 'meta resume_hint must never render as assistant text');

console.log('Kimi AI & Kimi Code checks passed.');
