// Quorum im Terminal: `quorum --tui [Ordner]` (Vollbild-TUI mit Animationen) und `quorum -p "…"` (Einmal-Antwort).
import { randomUUID } from 'node:crypto';
import pkg from '../package.json';
import { isAgentAccessMode } from '../shared/agent-security';
import { PROVIDERS, modePatch, modesFor, type ModeId } from '../shared/catalog';
import { effectiveBinaries } from '../shared/sandbox';
import type { HubEvent, ProviderId, ProviderOptions, RunRequest, Settings } from '../shared/types';
import { configureAcp } from '../electron/providers/acp';
import { configureApi } from '../electron/providers/api';
import { setOllamaSettings } from '../electron/providers/ollama';
import { cancelAll, runCli } from '../electron/providers/runner';
import { dataDir, load } from '../electron/store';
import { HELP, parseArgs, type CliArgs } from './args';
import { goalCommand } from './goal';
import { planCommand } from './plans';
import { runFullscreenNodeTui } from './tui/app';
import { zipCommand } from './zip';

const IDS = Object.keys(PROVIDERS) as ProviderId[];
const isProvider = (v: string | undefined): v is ProviderId => Boolean(v) && (IDS as string[]).includes(v!);

function optionsFor(
  provider: ProviderId,
  args: Pick<CliArgs, 'model' | 'permission' | 'accessMode' | 'docker' | 'codeArt'>,
  defaults: ProviderOptions,
  unattended: boolean,
): ProviderOptions {
  let opts: ProviderOptions = {
    ...defaults,
    chatMode: provider === 'ollama' || provider === 'local' || provider === 'api' ? 'text' : 'coding',
  };
  if (args.model) {
    opts.model = args.model;
  }
  if (args.docker) {
    opts.dockerized = true;
  }
  if (args.accessMode && isAgentAccessMode(args.accessMode)) {
    opts.accessMode = args.accessMode;
  }
  if (args.codeArt) {
    opts.codeArt = true;
    opts.chatMode = 'coding';
  }
  const mode = args.permission;
  if (mode && (modesFor(provider) as string[]).includes(mode)) {
    opts = { ...opts, ...modePatch(provider, mode as ModeId) };
  } else if (mode) {
    opts.permission = mode;
  } else if (unattended && (modesFor(provider) as string[]).includes('plan')) {
    // Ohne Rückfragemöglichkeit läuft -p standardmäßig im schreibgeschützten Plan-Modus.
    opts = { ...opts, ...modePatch(provider, 'plan') };
  }
  return opts;
}

interface Turn {
  ok: boolean;
  text: string;
  sessionId?: string;
}

async function runTurn(
  req: RunRequest,
  binaries: Partial<Record<ProviderId, string>>,
  onEvent: (e: HubEvent) => void,
  settings?: Settings,
): Promise<Turn> {
  let sessionId: string | undefined;
  let text = '';
  let ok = false;
  await runCli(
    req,
    (e) => {
      if (e.type === 'session') {
        sessionId = e.sessionId;
      }
      if (e.type === 'text') {
        text += e.delta;
      }
      if (e.type === 'text_full') {
        text = e.text;
      }
      if (e.type === 'done') {
        ok = e.ok;
      }
      onEvent(e);
    },
    binaries,
    settings ? { settings, dataRoot: dataDir() } : undefined,
  );
  return { ok, text, sessionId };
}

function setup() {
  const data = load();
  configureApi(
    () => data.settings.apiConnections ?? [],
    async (id) => process.env[`QUORUM_API_KEY_${id.toUpperCase().replace(/[^A-Z0-9]/g, '_')}`],
  );
  setOllamaSettings(() => data.settings.ollama ?? {});
  configureAcp(() => data.settings.acpAgents ?? []);
  return data;
}

async function readStdin(): Promise<string> {
  if (process.stdin.isTTY) {
    return '';
  }
  const chunks: Buffer[] = [];
  for await (const ch of process.stdin) {
    chunks.push(ch as Buffer);
  }
  return Buffer.concat(chunks).toString('utf8');
}

async function printMode(a: CliArgs): Promise<number> {
  const data = setup();
  const provider = isProvider(a.provider) ? a.provider : data.settings.defaultProvider;
  let prompt = a.print === '-' ? '' : (a.print ?? '');
  if (a.rest.length > 0) {
    prompt = [prompt, a.rest.join(' ')].filter(Boolean).join(' ');
  }
  const input = a.print === '-' || !prompt.trim() ? await readStdin() : '';
  if (input.trim()) {
    prompt = prompt ? `${prompt}\n\n${input}` : input;
  }
  if (!prompt.trim()) {
    process.stderr.write('quorum: empty prompt\n');
    return 2;
  }
  const cwd = a.folder ?? process.cwd();
  const req: RunRequest = {
    runId: randomUUID(),
    provider,
    prompt,
    cwd,
    options: optionsFor(provider, a, data.settings.providerDefaults[provider] ?? {}, true),
  };
  const stop = () => {
    cancelAll();
    process.exit(130);
  };
  process.on('SIGINT', stop);
  process.on('SIGTERM', stop);
  const res = await runTurn(req, effectiveBinaries(data.settings), (e) => {
    if (a.json) {
      process.stdout.write(`${JSON.stringify(e)}\n`);
      return;
    }
    if (e.type === 'text') {
      process.stdout.write(e.delta);
    } else if (e.type === 'notice' && e.level !== 'info') {
      process.stderr.write(`${e.text}\n`);
    } else if (e.type === 'done' && !e.ok && e.error) {
      process.stderr.write(`quorum: ${e.error}\n`);
    }
  }, data.settings);
  if (!a.json && !res.text.endsWith('\n')) {
    process.stdout.write('\n');
  }
  return res.ok ? 0 : 1;
}

export async function main(argv: string[]): Promise<number> {
  if (argv[0] === 'plan') {
    return planCommand(argv.slice(1));
  }
  if (argv[0] === 'zip') {
    return zipCommand(argv.slice(1));
  }
  if (argv[0] === 'goal') {
    return goalCommand(argv.slice(1));
  }
  const a = parseArgs(argv, process.cwd());
  if (a.help) {
    process.stdout.write(HELP);
    return 0;
  }
  if (a.version) {
    process.stdout.write(`${pkg.version}\n`);
    return 0;
  }
  for (const w of a.unknown) {
    process.stderr.write(`quorum: ignoring unknown option ${w}\n`);
  }
  if (a.errors.length > 0) {
    process.stderr.write(`${a.errors.map((e) => `quorum: ${e}`).join('\n')}\n`);
    return 2;
  }
  if (a.print !== undefined) {
    return printMode(a);
  }
  if (a.tui) {
    return runFullscreenNodeTui(a, setup());
  }
  process.stderr.write(
    'quorum: nothing to do in terminal mode (use --tui or -p). Run quorum-cli for the full terminal workspace.\n',
  );
  return 2;
}
