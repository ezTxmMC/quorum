import assert from 'node:assert/strict';
import { mkdir, mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { DatabaseSync } from 'node:sqlite';
import {
  extractAgyUserText,
  listAntigravity,
  loadAntigravity,
  loadImportable,
  normalizeAgyModel,
  parseAgyWorkspaceUri,
} from '../electron/importer.ts';

// 1. Pure helpers
assert.equal(
  extractAgyUserText(
    '<CONTEXT_SUMMARY>prior summary</CONTEXT_SUMMARY>\n<USER_REQUEST>\nFix layout bug\n</USER_REQUEST>\n<ADDITIONAL_METADATA>meta</ADDITIONAL_METADATA>',
  ),
  'Fix layout bug',
);
assert.equal(
  extractAgyUserText(
    'Direct prompt\n<USER_SETTINGS_CHANGE>model=x</USER_SETTINGS_CHANGE>\n<SYSTEM_MESSAGE>sys</SYSTEM_MESSAGE>',
  ),
  'Direct prompt',
);
assert.equal(parseAgyWorkspaceUri('file:///mnt/Stuff/Development/Rust/quorum'), '/mnt/Stuff/Development/Rust/quorum');
assert.equal(parseAgyWorkspaceUri('file:///mnt/Games/WINDERWONDAL%C3%84ND/'), '/mnt/Games/WINDERWONDALÄND');
assert.equal(parseAgyWorkspaceUri('/tmp/plain-dir/'), '/tmp/plain-dir');
assert.equal(parseAgyWorkspaceUri('https://example.com'), null);
assert.equal(parseAgyWorkspaceUri(''), null);

assert.equal(normalizeAgyModel('gemini-4-neon-xhigh'), 'gemini-4-neon');
assert.equal(normalizeAgyModel('gemini-4-hydrogen-tiered-high'), 'gemini-4-hydrogen');
assert.equal(normalizeAgyModel('claude-sonnet-5-5-medium'), 'claude-sonnet-5-5');
assert.equal(normalizeAgyModel('gemini-pro-orchestrator-neon'), 'gemini-pro-orchestrator-neon');
assert.equal(normalizeAgyModel('   '), undefined);
assert.equal(normalizeAgyModel(null), undefined);

async function writeTranscript(rootDir, appDir, conversationId, fileName, steps) {
  const logsDir = join(rootDir, appDir, 'brain', conversationId, '.system_generated', 'logs');
  await mkdir(logsDir, { recursive: true });
  const filePath = join(logsDir, fileName);
  const body = steps.map((s) => JSON.stringify(s)).join('\n') + '\n';
  await writeFile(filePath, body, 'utf8');
  return filePath;
}

const tmpRoot = await mkdtemp(join(tmpdir(), 'quorum-agy-import-'));
try {
  // 2. SQLite + history.jsonl + cross-app discovery
  const geminiRoot = join(tmpRoot, 'with-db');
  const cliDir = join(geminiRoot, 'antigravity-cli');
  await mkdir(cliDir, { recursive: true });

  const hugeArg = 'x'.repeat(5_000);
  const hugeOutput = 'y'.repeat(10_000);
  const top1File = await writeTranscript(geminiRoot, 'antigravity-cli', 'conv-top-1', 'transcript_full.jsonl', [
    {
      step_index: 0,
      source: 'USER_EXPLICIT',
      type: 'USER_INPUT',
      status: 'DONE',
      created_at: '2026-12-30T18:00:00Z',
      content: '<CONTEXT_SUMMARY>old</CONTEXT_SUMMARY>\n<USER_REQUEST>\nImplement Antigravity import\n</USER_REQUEST>\n<ADDITIONAL_METADATA>cwd=/tmp</ADDITIONAL_METADATA>',
    },
    {
      step_index: 1,
      source: 'MODEL',
      type: 'PLANNER_RESPONSE',
      status: 'DONE',
      created_at: '2026-12-30T18:00:02Z',
      model: 'gemini-4-hydrogen-tiered-high',
      input_tokens: 1200,
      cache_read_tokens: 400,
      output_tokens: 150,
      thinking: 'Check importer module first.',
      tool_calls: [
        { name: 'read_file', args: { Path: '/tmp/importer.ts', Note: hugeArg } },
        { name: 'run_command', args: { CommandLine: 'npm test' } },
      ],
    },
    {
      step_index: 2,
      source: 'MODEL',
      type: 'GENERIC',
      status: 'DONE',
      exit_code: 0,
      created_at: '2026-12-30T18:00:03Z',
      content: `Created At: 2026-12-30T18:00:02Z\nCompleted At: 2026-12-30T18:00:03Z\n${hugeOutput}`,
    },
    {
      step_index: 3,
      source: 'MODEL',
      type: 'GENERIC',
      status: 'DONE',
      exit_code: 1,
      error: 'command failed',
      created_at: '2026-12-30T18:00:04Z',
      content: 'Created At: 2026-12-30T18:00:03Z\nCompleted At: 2026-12-30T18:00:04Z\nFAIL check.mjs',
    },
    {
      step_index: 4,
      source: 'SYSTEM',
      type: 'SYSTEM_MESSAGE',
      status: 'DONE',
      created_at: '2026-12-30T18:00:05Z',
      content: 'Internal notification',
    },
    {
      step_index: 5,
      source: 'MODEL',
      type: 'PLANNER_RESPONSE',
      status: 'DONE',
      created_at: '2026-12-30T18:00:06Z',
      model: 'gemini-4-neon-xhigh',
      input_tokens: 800,
      cache_read_tokens: 200,
      output_tokens: 90,
      content: 'Importer is wired and verified.',
    },
    {
      step_index: 6,
      source: 'SYSTEM',
      type: 'ERROR_MESSAGE',
      status: 'DONE',
      created_at: '2026-12-30T18:00:07Z',
      error: 'minor warning',
    },
    {
      step_index: 7,
      source: 'USER_EXPLICIT',
      type: 'USER_INPUT',
      status: 'DONE',
      created_at: '2026-12-30T18:01:00Z',
      content: '<USER_REQUEST>\nAdd tests too\n</USER_REQUEST>',
    },
    {
      step_index: 8,
      source: 'MODEL',
      type: 'PLANNER_RESPONSE',
      status: 'DONE',
      created_at: '2026-12-30T18:01:05Z',
      model: 'gemini-4-neon-xhigh',
      content: 'Tests added.',
    },
  ]);

  await writeTranscript(geminiRoot, 'antigravity-cli', 'conv-untitled-2', 'transcript_full.jsonl', [
    { step_index: 0, type: 'USER_INPUT', content: '<USER_REQUEST>Ignored fallback</USER_REQUEST>' },
  ]);
  await writeTranscript(geminiRoot, 'antigravity-cli', 'conv-head-3', 'transcript.jsonl', [
    { step_index: 0, type: 'USER_INPUT', content: '<USER_REQUEST>\nRecovered from transcript head\n</USER_REQUEST>' },
  ]);
  await writeTranscript(geminiRoot, 'antigravity-cli', 'conv-sub-4', 'transcript_full.jsonl', [
    { step_index: 0, type: 'USER_INPUT', content: '<USER_REQUEST>Subagent task</USER_REQUEST>' },
  ]);
  await writeTranscript(geminiRoot, 'antigravity-cli', 'conv-swarm-5', 'transcript_full.jsonl', [
    { step_index: 0, type: 'USER_INPUT', content: '<USER_REQUEST>Swarm worker task</USER_REQUEST>' },
  ]);
  await writeTranscript(geminiRoot, 'antigravity-cli', 'conv-hub-7', 'transcript_full.jsonl', [
    { step_index: 0, type: 'USER_INPUT', content: '<USER_REQUEST>Du bist Schiedsrichter im Hub</USER_REQUEST>' },
  ]);
  await writeTranscript(geminiRoot, 'antigravity', 'conv-app-8', 'transcript_full.jsonl', [
    { step_index: 0, type: 'USER_INPUT', content: '<USER_REQUEST>Desktop IDE chat</USER_REQUEST>' },
  ]);
  await writeTranscript(geminiRoot, 'antigravity-cli', 'conv-live-9', 'transcript_full.jsonl', [
    { step_index: 0, type: 'USER_INPUT', content: '<USER_REQUEST>Fresh live chat</USER_REQUEST>' },
  ]);

  const historyLines = [
    { display: '/usage', timestamp: 1_798_600_000_000, workspace: '/tmp/ignored', type: 'slash_command' },
    { display: 'History title for untitled', timestamp: 1_798_600_100_000, workspace: '/tmp/hist-ws', conversationId: 'conv-untitled-2' },
    { display: 'Live history chat', timestamp: 1_798_600_200_000, workspace: '/tmp/live-ws', conversationId: 'conv-live-9' },
  ];
  await writeFile(
    join(cliDir, 'history.jsonl'),
    historyLines.map((l) => JSON.stringify(l)).join('\n') + '\n',
    'utf8',
  );

  const db = new DatabaseSync(join(cliDir, 'conversation_summaries.db'));
  db.exec(`
    CREATE TABLE conversation_summaries (
      conversation_id TEXT PRIMARY KEY,
      title TEXT NOT NULL DEFAULT '',
      preview TEXT NOT NULL DEFAULT '',
      step_count INTEGER NOT NULL DEFAULT 0,
      last_modified_time DATETIME NOT NULL,
      workspace_uris TEXT NOT NULL DEFAULT '[]',
      parent_conversation_id TEXT NOT NULL DEFAULT '',
      nesting_depth INTEGER NOT NULL DEFAULT 0,
      app_data_dir TEXT NOT NULL DEFAULT '',
      non_top_level NUMERIC NOT NULL DEFAULT 0,
      spawner_conversation_id TEXT NOT NULL DEFAULT ''
    );
  `);
  const insert = db.prepare(`
    INSERT INTO conversation_summaries (
      conversation_id, title, preview, step_count, last_modified_time, workspace_uris,
      parent_conversation_id, nesting_depth, app_data_dir, non_top_level, spawner_conversation_id
    ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
  `);
  insert.run('conv-top-1', 'Quorum AGY Import', 'raw preview', 9, '2026-12-30 18:01:05.123456789+00:00', '["file:///mnt/Stuff/Projects/Quorum%20App/"]', '', 0, 'antigravity-cli', 0, '');
  insert.run('conv-untitled-2', '', '', 4, '2026-12-30 17:00:00+00:00', '[]', '', 0, 'antigravity-cli', 0, '');
  insert.run('conv-head-3', '', '', 2, '2026-12-30 16:00:00+00:00', '["file:///tmp/head-ws"]', '', 0, 'antigravity-cli', 0, '');
  insert.run('conv-sub-4', 'Subagent', 'Subagent', 5, '2026-12-30 18:00:00+00:00', '[]', 'conv-top-1', 1, 'antigravity-cli', 1, '');
  insert.run('conv-swarm-5', 'Swarm', 'Swarm', 5, '2026-12-30 18:00:00+00:00', '[]', '', 0, 'antigravity-cli', 0, 'conv-top-1');
  insert.run('conv-missing-6', 'No transcript', 'Missing', 5, '2026-12-30 18:00:00+00:00', '[]', '', 0, 'antigravity-cli', 0, '');
  insert.run('conv-hub-7', '', 'Du bist Schiedsrichter im Hub', 5, '2026-12-30 18:00:00+00:00', '[]', '', 0, 'antigravity-cli', 0, '');
  insert.run('conv-app-8', 'App Session', '', 6, '2026-12-30 15:00:00+00:00', '["file:///tmp/app-ws"]', '', 0, 'antigravity', 0, '');
  db.close();

  const entries = await listAntigravity(geminiRoot);
  const byId = new Map(entries.map((e) => [e.sessionId, e]));

  assert.deepEqual(
    [...byId.keys()].sort(),
    ['conv-app-8', 'conv-head-3', 'conv-live-9', 'conv-top-1', 'conv-untitled-2'],
    'only top-level non-hub sessions with transcripts should be listed',
  );

  const top1 = byId.get('conv-top-1');
  assert.ok(top1);
  assert.equal(top1.provider, 'antigravity');
  assert.equal(top1.title, 'Quorum AGY Import');
  assert.equal(top1.cwd, '/mnt/Stuff/Projects/Quorum App');
  assert.equal(top1.file, top1File);
  assert.equal(top1.updatedAt, Date.parse('2026-12-30T18:01:05.123+00:00'));

  const untitled2 = byId.get('conv-untitled-2');
  assert.ok(untitled2);
  assert.equal(untitled2.title, 'History title for untitled');
  assert.equal(untitled2.cwd, '/tmp/hist-ws');

  const head3 = byId.get('conv-head-3');
  assert.ok(head3);
  assert.equal(head3.title, 'Recovered from transcript head');
  assert.equal(head3.cwd, '/tmp/head-ws');

  const app8 = byId.get('conv-app-8');
  assert.ok(app8);
  assert.equal(app8.title, 'App Session');
  assert.equal(app8.cwd, '/tmp/app-ws');

  const live9 = byId.get('conv-live-9');
  assert.ok(live9);
  assert.equal(live9.title, 'Live history chat');
  assert.equal(live9.cwd, '/tmp/live-ws');

  // 3. Transcript streaming + tool pairing + truncation + loadImportable dispatch
  const loaded = await loadImportable([top1]);
  assert.equal(loaded.length, 1);
  const messages = loaded[0].messages;
  assert.equal(messages.length, 4);

  assert.equal(messages[0].role, 'user');
  assert.deepEqual(messages[0].blocks, [{ kind: 'text', text: 'Implement Antigravity import' }]);

  const assistant1 = messages[1];
  assert.equal(assistant1.role, 'assistant');
  assert.equal(assistant1.provider, 'antigravity');
  assert.equal(assistant1.model, 'gemini-4-neon');
  assert.equal(assistant1.error, 'minor warning');
  assert.deepEqual(assistant1.usage, { inputTokens: 2000, outputTokens: 240, cachedTokens: 600 });
  assert.equal(assistant1.blocks.length, 4);
  assert.deepEqual(assistant1.blocks[0], { kind: 'thinking', text: 'Check importer module first.' });

  const tool1 = assistant1.blocks[1];
  assert.equal(tool1.kind, 'tool');
  assert.equal(tool1.name, 'read_file');
  assert.equal(tool1.isError, false);
  assert.equal(tool1.running, false);
  assert.ok(tool1.input.Note.length < 4_100 && tool1.input.Note.endsWith('(gekürzt)'));
  assert.ok(!tool1.output.startsWith('Created At:'));
  assert.ok(tool1.output.length < 8_100 && tool1.output.endsWith('(gekürzt)'));

  const tool2 = assistant1.blocks[2];
  assert.equal(tool2.kind, 'tool');
  assert.equal(tool2.name, 'run_command');
  assert.equal(tool2.isError, true);
  assert.equal(tool2.output, 'FAIL check.mjs');

  assert.deepEqual(assistant1.blocks[3], { kind: 'text', text: 'Importer is wired and verified.' });

  assert.equal(messages[2].role, 'user');
  assert.deepEqual(messages[2].blocks, [{ kind: 'text', text: 'Add tests too' }]);
  assert.equal(messages[3].role, 'assistant');
  assert.deepEqual(messages[3].blocks, [{ kind: 'text', text: 'Tests added.' }]);

  // 4. Fallback without SQLite database
  const noDbRoot = join(tmpRoot, 'without-db');
  await writeTranscript(noDbRoot, 'antigravity-cli', 'conv-fs-1', 'transcript.jsonl', [
    { step_index: 0, type: 'USER_INPUT', content: '<USER_REQUEST>No-DB session prompt</USER_REQUEST>' },
    { step_index: 1, type: 'PLANNER_RESPONSE', model: 'gemini-helium-high', content: 'Works without DB.' },
  ]);
  const fallbackEntries = await listAntigravity(noDbRoot);
  assert.equal(fallbackEntries.length, 1);
  assert.equal(fallbackEntries[0].sessionId, 'conv-fs-1');
  assert.equal(fallbackEntries[0].title, 'No-DB session prompt');
  const fallbackMsgs = await loadAntigravity(fallbackEntries[0].file);
  assert.equal(fallbackMsgs.length, 2);
  assert.equal(fallbackMsgs[1].model, 'gemini-helium');

  console.log('check-agy-import.mjs OK');
} finally {
  await rm(tmpRoot, { recursive: true, force: true });
}
