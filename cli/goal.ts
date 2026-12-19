// `quorum goal "<ziel>"` — autonomer Ziel-Loop für Node-CLI (arbeitet bis das genaue Ziel erreicht ist).
import { randomUUID } from 'node:crypto';
import { existsSync, statSync } from 'node:fs';
import { PROVIDERS, modePatch, modesFor, type ModeId } from '../shared/catalog';
import {
  buildInitialGoalPrompt,
  createGoalState,
  DEFAULT_GOAL_MAX_ITERATIONS,
  evaluateGoalTurn,
  formatGoalProgress,
  parseGoalVerdict,
  runVerifyCommand,
} from '../shared/goal';
import { effectiveBinaries } from '../shared/sandbox';
import type { HubEvent, ProviderId, ProviderOptions, RunRequest } from '../shared/types';
import { configureAcp } from '../electron/providers/acp';
import { configureApi } from '../electron/providers/api';
import { setOllamaSettings } from '../electron/providers/ollama';
import { cancelAll, runCli } from '../electron/providers/runner';
import { load } from '../electron/store';
import { resolvePath } from './args';

const IDS = Object.keys(PROVIDERS) as ProviderId[];
const isProvider = (v: string | undefined): v is ProviderId => Boolean(v) && (IDS as string[]).includes(v!);

const GOAL_HELP = `Usage:
  quorum goal "<objective>" [folder] [options]

Options:
  -C, --cwd <dir>            Project folder
  -P, --provider <id>        claude | codex | antigravity | kimi | opencode | acp | ollama | local | api
  -m, --model <id>           Model ID
      --permission <mode>    Provider permission mode
      --max <N>              Max iterations (default: ${DEFAULT_GOAL_MAX_ITERATIONS}, 0 = unlimited)
      --unlimited            Run without iteration limit
      --verify <command>     Shell command that must exit 0 before goal is accepted
      --json                 Stream JSONL events
  -h, --help                 Show this help
`;

export async function goalCommand(args: string[]): Promise<number> {
  const baseCwd = process.cwd();
  let folder = baseCwd;
  let folderExplicit: string | undefined;
  let providerArg: string | undefined;
  let modelArg: string | undefined;
  let permissionArg: string | undefined;
  let maxIterations = DEFAULT_GOAL_MAX_ITERATIONS;
  let verifyCmd: string | undefined;
  let json = false;
  const parts: string[] = [];

  for (let i = 0; i < args.length; i += 1) {
    const raw = args[i];
    if (raw === '-h' || raw === '--help') {
      process.stdout.write(GOAL_HELP);
      return 0;
    }
    if (raw === '--json') {
      json = true;
      continue;
    }
    if (raw === '--unlimited' || raw === '--infinite') {
      maxIterations = 0;
      continue;
    }
    const eq = raw.startsWith('--') ? raw.indexOf('=') : -1;
    const flag = eq > 0 ? raw.slice(0, eq) : raw;
    const inline = eq > 0 ? raw.slice(eq + 1) : undefined;
    const takeValue = (): string | undefined => {
      if (inline !== undefined) {
        return inline;
      }
      const next = args[i + 1];
      if (next === undefined) {
        process.stderr.write(`quorum goal: ${flag} needs a value\n`);
        return undefined;
      }
      i += 1;
      return next;
    };

    if (flag === '-C' || flag === '--cwd' || flag === '--folder') {
      const value = takeValue();
      if (value === undefined) {
        return 2;
      }
      folderExplicit = value;
      continue;
    }
    if (flag === '-P' || flag === '--provider') {
      const value = takeValue();
      if (value === undefined) {
        return 2;
      }
      providerArg = value;
      continue;
    }
    if (flag === '-m' || flag === '--model') {
      const value = takeValue();
      if (value === undefined) {
        return 2;
      }
      modelArg = value;
      continue;
    }
    if (flag === '--permission') {
      const value = takeValue();
      if (value === undefined) {
        return 2;
      }
      permissionArg = value;
      continue;
    }
    if (flag === '--max' || flag === '--max-iterations') {
      const value = takeValue();
      if (value === undefined) {
        return 2;
      }
      const parsed = Number.parseInt(value, 10);
      if (!Number.isFinite(parsed) || parsed < 0) {
        process.stderr.write(`quorum goal: invalid max iterations: ${value}\n`);
        return 2;
      }
      maxIterations = parsed;
      continue;
    }
    if (flag === '--verify' || flag === '--check') {
      const value = takeValue();
      if (value === undefined) {
        return 2;
      }
      verifyCmd = value.trim() || undefined;
      continue;
    }
    if (raw.startsWith('-')) {
      process.stderr.write(`quorum goal: unknown option ${raw}\n`);
      return 2;
    }
    parts.push(raw);
  }

  if (folderExplicit) {
    folder = resolvePath(folderExplicit, baseCwd);
  } else if (parts.length >= 2) {
    const lastCandidate = resolvePath(parts[parts.length - 1], baseCwd);
    if (existsSync(lastCandidate) && statSync(lastCandidate).isDirectory()) {
      folder = lastCandidate;
      parts.pop();
    }
  }

  if (!existsSync(folder) || !statSync(folder).isDirectory()) {
    process.stderr.write(`quorum goal: folder not found: ${folder}\n`);
    return 2;
  }

  const objective = parts.join(' ').trim();
  if (!objective) {
    process.stderr.write('quorum goal: objective required (e.g. quorum goal "Alle Tests grün machen")\n');
    return 2;
  }

  const data = load();
  configureApi(
    () => data.settings.apiConnections ?? [],
    async (id) => process.env[`QUORUM_API_KEY_${id.toUpperCase().replace(/[^A-Z0-9]/g, '_')}`],
  );
  setOllamaSettings(() => data.settings.ollama ?? {});
  configureAcp(() => data.settings.acpAgents ?? []);

  const provider: ProviderId = isProvider(providerArg) ? providerArg : data.settings.defaultProvider;
  let opts: ProviderOptions = {
    ...(data.settings.providerDefaults[provider] ?? {}),
    chatMode: provider === 'ollama' || provider === 'local' || provider === 'api' ? 'text' : 'coding',
  };
  if (modelArg) {
    opts.model = modelArg;
  }
  if (permissionArg && (modesFor(provider) as string[]).includes(permissionArg)) {
    opts = { ...opts, ...modePatch(provider, permissionArg as ModeId) };
  } else if (permissionArg) {
    opts.permission = permissionArg;
  }

  const stop = () => {
    cancelAll();
    process.exit(130);
  };
  process.on('SIGINT', stop);
  process.on('SIGTERM', stop);

  const state = createGoalState(objective, verifyCmd, maxIterations);
  let nextPrompt = buildInitialGoalPrompt(state);
  let sessionId: string | undefined;
  const binaries = effectiveBinaries(data.settings);

  while (true) {
    if (json) {
      process.stdout.write(`${JSON.stringify({ type: 'goal_round', iteration: state.iteration, maxIterations: state.maxIterations, objective: state.objective })}\n`);
    } else {
      process.stderr.write(`\n=== 🎯 Quorum Zielmodus · ${formatGoalProgress(state)} ===\n`);
    }

    let text = '';
    let ok = false;
    let runError: string | undefined;

    const req: RunRequest = {
      runId: randomUUID(),
      provider,
      prompt: nextPrompt,
      cwd: folder,
      options: opts,
      resume: sessionId ? { sessionId } : undefined,
    };

    await runCli(
      req,
      (ev: HubEvent) => {
        if (ev.type === 'session') {
          sessionId = ev.sessionId;
        }
        if (ev.type === 'text') {
          text += ev.delta;
        }
        if (ev.type === 'text_full') {
          text = ev.text;
        }
        if (ev.type === 'done') {
          ok = ev.ok;
          runError = ev.error;
        }
        if (json) {
          process.stdout.write(`${JSON.stringify(ev)}\n`);
          return;
        }
        if (ev.type === 'text') {
          process.stdout.write(ev.delta);
        } else if (ev.type === 'notice' && ev.level !== 'info') {
          process.stderr.write(`${ev.text}\n`);
        }
      },
      binaries,
    );

    if (!json && !text.endsWith('\n')) {
      process.stdout.write('\n');
    }

    let verifyOutput;
    if (ok && parseGoalVerdict(text).kind === 'achieved' && state.verifyCmd) {
      if (!json) {
        process.stderr.write(`==> Prüfe Abnahmebefehl: ${state.verifyCmd}\n`);
      }
      verifyOutput = runVerifyCommand(state.verifyCmd, folder);
      if (json) {
        process.stdout.write(`${JSON.stringify({ type: 'goal_verify', result: verifyOutput })}\n`);
      } else {
        process.stderr.write(`==> Verify ${verifyOutput.ok ? 'OK' : 'FEHLGESCHLAGEN'}: ${verifyOutput.command} (${verifyOutput.durationMs} ms)\n`);
      }
    }

    const decision = evaluateGoalTurn(state, text, ok, runError, verifyOutput);
    if (decision.kind === 'continue') {
      nextPrompt = decision.prompt;
      continue;
    }

    if (json) {
      process.stdout.write(`${JSON.stringify({ type: 'goal_done', status: decision.status, summary: decision.summary, iterations: state.iteration })}\n`);
    } else {
      process.stderr.write(`\n=== 🎯 ${decision.summary} ===\n`);
    }
    return decision.status === 'achieved' ? 0 : 1;
  }
}
