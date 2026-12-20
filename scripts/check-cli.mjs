// Kommandozeile: Argument-Parser und (wenn gebaut) Einmal-Antwort mit einem Fake-Provider – ohne echte Modellaufrufe.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { openSync, closeSync, readFileSync, chmodSync, existsSync, mkdirSync, mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { parseArgs } from '../cli/args.ts';
import { DARK_PALETTE, stripAnsi } from '../cli/tui/ansi.ts';
import { parseInputChunk } from '../cli/tui/input.ts';
import { renderMarkdownAnsi } from '../cli/tui/markdown.ts';
import { applyInbox } from '../shared/inbox.ts';

const tmp = mkdtempSync(join(tmpdir(), 'quorum-cli-'));
const dir = join(tmp, 'mein projekt');
mkdirSync(dir);
writeFileSync(join(dir, 'a.txt'), 'x');

let a = parseArgs([dir], '/');
assert.equal(a.folder, dir, 'folder positional (with space)');
a = parseArgs([join(dir, 'a.txt')], '/');
assert.equal(a.folder, dir, 'file opens its folder');
a = parseArgs(['--tray', '--no-sandbox', '--user-data-dir=/x'], '/');
assert.ok(a.tray && !a.unknown.length && !a.errors.length, 'tray + chromium switches are not errors');
a = parseArgs(['--tui', '-P', 'codex', '-m', 'm1', '--permission=plan', '-C', dir], '/');
assert.deepEqual([a.tui, a.provider, a.model, a.permission, a.folder], [true, 'codex', 'm1', 'plan', dir]);
a = parseArgs(['-p', '-', 'Review', 'this'], '/');
assert.deepEqual([a.print, a.rest], ['-', ['Review', 'this']], 'extra words belong to the prompt');
assert.ok(parseArgs(['/definitely/not/here'], '/').errors.length, 'missing path is an error');
assert.ok(parseArgs(['-m'], '/').errors.length, 'missing value is an error');
assert.deepEqual(parseArgs(['--bogus'], '/').unknown, ['--bogus']);

// Teilen mit der App: Posteingang legt Chats an, ergänzt idempotent und verliert nichts.
const empty = { version: 1, settings: {}, recentProjects: [], projects: [], hidden: ['/x'], dismissed: [], sessions: [], multiRuns: [], presets: [] };
const msg = (id, role, text) => ({ id, role, blocks: [{ kind: 'text', text }], createdAt: 5 });
const entry = { v: 1, chat: { id: 'c1', title: 'T', cwd: '/x', provider: 'claude', options: {}, providerSessions: { claude: 's1' }, createdAt: 1 }, messages: [msg('m1', 'user', 'hi'), msg('m2', 'assistant', 'yo')] };
let d = applyInbox(empty, entry);
assert.equal(d.sessions.length, 1);
assert.deepEqual([d.projects, d.hidden, d.recentProjects], [['/x'], [], ['/x']], 'folder is registered and unhidden');
assert.equal(applyInbox(d, entry), d, 'applying the same entry twice changes nothing');
d = applyInbox(d, { ...entry, messages: [msg('m3', 'user', 'more')] });
assert.deepEqual(d.sessions[0].messages.map((m) => m.id), ['m1', 'm2', 'm3']);

const bundle = new URL('../dist-cli/quorum.mjs', import.meta.url).pathname;
if (existsSync(bundle)) {
  const bin = join(tmp, 'fake');
  mkdirSync(bin);
  writeFileSync(join(bin, 'claude'), `#!/bin/sh
cat >/dev/null
echo '{"type":"system","subtype":"init","session_id":"s1"}'
echo '{"type":"assistant","message":{"content":[{"type":"text","text":"Hallo vom Fake"}]}}'
echo '{"type":"result","subtype":"success","is_error":false,"result":"Hallo vom Fake","session_id":"s1"}'
`);
  chmodSync(join(bin, 'claude'), 0o755);
  const env = { ...process.env, QUORUM_DATA_DIR: tmp, PATH: `${bin}:${process.env.PATH}` };
  const invoke = (...args) => {
    const stdout = join(tmp, 'stdout'), stderr = join(tmp, 'stderr');
    const out = openSync(stdout, 'w'), err = openSync(stderr, 'w');
    try {
      const result = spawnSync(process.execPath, [bundle, ...args], { env, stdio: ['ignore', out, err], timeout: 30_000 });
      if (result.error) throw result.error;
      return { status: result.status, stdout: readFileSync(stdout, 'utf8'), stderr: readFileSync(stderr, 'utf8') };
    } finally { closeSync(out); closeSync(err); }
  };
  const r = invoke('-p', 'hi', '-P', 'claude');
  assert.equal(r.status, 0, r.stderr);
  assert.match(r.stdout, /Hallo vom Fake/);
  assert.equal((invoke('-p', '')).status, 2, 'empty prompt exits 2');
  console.log('Print-mode check passed (fake provider).');

  // ACP: ein Fake-Agent spricht JSON-RPC über stdio (initialize, session/new, session/set_mode, Updates, Berechtigungsfrage, prompt-Ergebnis).
  const agentPath = join(bin, 'kimi');
  writeFileSync(agentPath, `#!/usr/bin/env node
import { createInterface } from 'node:readline';
import { createReadStream, writeSync } from 'node:fs';
if (process.argv.includes('--output-format')) {
  writeSync(1, JSON.stringify({ type: 'assistant', session_id: 'kimi-cli-1', message: { content: [{ type: 'text', text: 'Hallo von Kimi Code' }] } }) + '\\n');
  writeSync(1, JSON.stringify({ type: 'result', usage: { input_tokens: 10, output_tokens: 5 } }) + '\\n');
  process.exit(0);
}
if (process.argv[2] !== 'acp') process.exit(7);
const out = (o) => writeSync(1, JSON.stringify({ jsonrpc: '2.0', ...o }) + '\\n');
let promptId = null, permId = 900, activeMode = 'default', activeModel = '';
createInterface({ input: createReadStream(null, { fd: 0 }) }).on('line', (l) => {
  const m = JSON.parse(l);
  if (m.method === 'initialize') out({ id: m.id, result: { protocolVersion: 1, agentCapabilities: { sessionCapabilities: { close: {} } } } });
  else if (m.method === 'session/new') out({ id: m.id, result: { sessionId: 'acp-1', modes: { currentModeId: 'default', availableModes: [{ id: 'default' }, { id: 'plan' }, { id: 'auto' }, { id: 'yolo' }] } } });
  else if (m.method === 'session/set_model') { activeModel = m.params.modelId; out({ id: m.id, result: {} }); }
  else if (m.method === 'session/set_mode') { activeMode = m.params.modeId; out({ id: m.id, result: {} }); }
  else if (m.method === 'session/set_config_option') out({ id: m.id, result: { configOptions: [] } });
  else if (m.method === 'session/close') out({ id: m.id, result: {} });
  else if (m.method === 'session/prompt') {
    promptId = m.id;
    out({ method: 'session/update', params: { sessionId: 'acp-1', update: { sessionUpdate: 'agent_message_chunk', content: { type: 'text', text: 'Hallo ACP:' + activeMode + (activeModel ? ':' + activeModel : '') } } } });
    out({ method: 'session/update', params: { sessionId: 'acp-1', update: { sessionUpdate: 'tool_call', toolCallId: 't1', title: 'Datei lesen', kind: 'read', status: 'pending' } } });
    out({ id: permId, method: 'session/request_permission', params: { sessionId: 'acp-1', toolCall: { toolCallId: 't1', title: 'Datei schreiben' }, options: [{ optionId: 'yes', name: 'Ja', kind: 'allow_once' }, { optionId: 'no', name: 'Nein', kind: 'reject_once' }] } });
  } else if (m.id === permId) {
    out({ method: 'session/update', params: { sessionId: 'acp-1', update: { sessionUpdate: 'tool_call_update', toolCallId: 't1', status: 'completed', content: [{ type: 'content', content: { type: 'text', text: 'ok:' + m.result.outcome.optionId } }] } } });
    out({ id: promptId, result: { stopReason: 'end_turn' } });
  }
});
`);
  chmodSync(agentPath, 0o755);
  const acp = invoke('-p', 'hi', '-P', 'acp', '-m', 'kimi', '--json');
  assert.equal(acp.status, 0, acp.stderr);
  const ev = acp.stdout.trim().split('\n').map((x) => JSON.parse(x));
  assert.ok(ev.some((e) => e.type === 'text' && e.delta === 'Hallo ACP:plan'), 'agent text arrives in plan mode');
  assert.ok(ev.some((e) => e.type === 'tool_start' && e.id === 't1'), 'tool call arrives');
  assert.ok(ev.some((e) => e.type === 'tool_end' && e.output === 'ok:no'), 'permission request is rejected in read-only mode');
  assert.ok(ev.some((e) => e.type === 'session' && e.sessionId === 'acp-1'));
  console.log('Kimi Code ACP preset passed (fixture).');

  const kimiAuto = invoke('-p', 'hi', '-P', 'kimi', '-m', 'kimi-k3.1-pro', '--permission', 'auto', '--json');
  assert.equal(kimiAuto.status, 0, kimiAuto.stderr);
  const kimiAutoEv = kimiAuto.stdout.trim().split('\n').map((x) => JSON.parse(x));
  assert.ok(kimiAutoEv.some((e) => e.type === 'text' && e.delta === 'Hallo ACP:auto:kimi-code/k3.1-pro'), 'kimi auto sets ACP mode=auto and canonical model');
  assert.ok(kimiAutoEv.some((e) => e.type === 'tool_end' && e.output === 'ok:yes'), 'kimi auto approves permission requests');
  assert.ok(kimiAutoEv.some((e) => e.type === 'session' && e.sessionId === 'acp-1'));

  const kimiYolo = invoke('-p', 'hi', '-P', 'kimi', '-m', 'kimi-k3.1-pro', '--permission', 'yolo', '--json');
  assert.equal(kimiYolo.status, 0, kimiYolo.stderr);
  const kimiYoloEv = kimiYolo.stdout.trim().split('\n').map((x) => JSON.parse(x));
  assert.ok(kimiYoloEv.some((e) => e.type === 'text' && e.delta === 'Hallo ACP:yolo:kimi-code/k3.1-pro'), 'kimi yolo sets ACP mode=yolo');
  assert.ok(kimiYoloEv.some((e) => e.type === 'tool_end' && e.output === 'ok:no'), 'kimi yolo rejects risky permission requests');
  console.log('Kimi Code CLI provider (ACP auto & yolo) passed (fixture).');
}
// Fullscreen Node TUI: raw input parser (keys, bracketed paste, SGR mouse) & TrueColor markdown renderer.
const parsedKeys = parseInputChunk('\x0b\x1b[A\x1b[<64;12;5M\x1b[200~hello paste\x1b[201~');
assert.equal(parsedKeys.length, 4, 'parses Ctrl+K, Up, mouse wheel up, and bracketed paste');
assert.deepEqual(parsedKeys[0], { kind: 'key', name: 'k', ctrl: true, alt: false, shift: false });
assert.deepEqual(parsedKeys[1], { kind: 'key', name: 'up', ctrl: false, alt: false, shift: false });
assert.deepEqual(parsedKeys[2], { kind: 'mouse', action: 'wheel_up', x: 11, y: 4 });
assert.deepEqual(parsedKeys[3], { kind: 'paste', text: 'hello paste' });

const mdLines = renderMarkdownAnsi('# Quorum\n\n| A | B |\n|---|---|\n| 1 | 2 |\n\n```ts\nconst ok = true;\n```', 60, DARK_PALETTE);
const mdPlain = mdLines.map(stripAnsi).join('\n');
assert.match(mdPlain, /Quorum/);
assert.match(mdPlain, /┌─+┬─+┐/);
assert.match(mdPlain, /const ok = true;/);

console.log('CLI checks passed: argument parsing, folder/file resolution, TUI input/markdown, prompt words.');
