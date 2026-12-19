// Autonome Zielfunktion (spiegelt `quorum-core::goal` 1:1 für Node-CLI & Node-TUI).
import { spawnSync } from 'node:child_process';

export const DEFAULT_GOAL_MAX_ITERATIONS = 12;
export const MAX_CONSECUTIVE_ERRORS = 3;
export const DEFAULT_VERIFY_TIMEOUT_MS = 120_000;
const MAX_PROMPT_VERIFY_CHARS = 4_000;

export const GOAL_ACHIEVED_TAG = '<quorum:goal-achieved>';
export const GOAL_BLOCKED_PREFIX = '<quorum:goal-blocked';

export type GoalStatus = 'active' | 'achieved' | 'stopped' | 'blocked' | 'max-reached' | 'failed';

export interface GoalState {
  objective: string;
  verifyCmd?: string;
  status: GoalStatus;
  iteration: number;
  maxIterations: number;
  consecutiveErrors: number;
  lastNote?: string;
  startedAt: number;
  updatedAt: number;
}

export type GoalVerdict =
  | { kind: 'achieved'; summary?: string }
  | { kind: 'blocked'; reason: string }
  | { kind: 'continue' };

export interface VerifyOutput {
  command: string;
  ok: boolean;
  exitCode: number | null;
  timedOut: boolean;
  output: string;
  durationMs: number;
}

export type GoalStepDecision =
  | { kind: 'continue'; prompt: string; visibleMessage: string }
  | { kind: 'finished'; status: GoalStatus; summary: string };

export type GoalCommand =
  | { kind: 'start'; objective: string; maxIterations?: number; verifyCmd?: string }
  | { kind: 'stop' }
  | { kind: 'resume' }
  | { kind: 'status' }
  | { kind: 'clear' }
  | { kind: 'usage' };

export function createGoalState(objective: string, verifyCmd?: string, maxIterations = DEFAULT_GOAL_MAX_ITERATIONS): GoalState {
  const now = Date.now();
  const trimmedVerify = verifyCmd?.trim();
  return {
    objective: objective.trim(),
    verifyCmd: trimmedVerify || undefined,
    status: 'active',
    iteration: 1,
    maxIterations,
    consecutiveErrors: 0,
    startedAt: now,
    updatedAt: now,
  };
}

export function formatGoalProgress(state: GoalState): string {
  if (state.maxIterations === 0) {
    return `Runde ${state.iteration}/∞`;
  }
  return `Runde ${state.iteration}/${state.maxIterations}`;
}

function splitShellWords(input: string): string[] {
  const out: string[] = [];
  let current = '';
  let quote: '"' | "'" | null = null;

  for (let i = 0; i < input.length; i += 1) {
    const ch = input[i];
    if (quote) {
      if (ch === '\\' && quote === '"' && i + 1 < input.length) {
        current += input[i + 1];
        i += 1;
        continue;
      }
      if (ch === quote) {
        quote = null;
        continue;
      }
      current += ch;
      continue;
    }
    if (ch === '"' || ch === "'") {
      quote = ch;
      continue;
    }
    if (/\s/.test(ch)) {
      if (current) {
        out.push(current);
        current = '';
      }
      continue;
    }
    current += ch;
  }
  if (current) {
    out.push(current);
  }
  return out;
}

export function parseGoalSlashArgs(raw: string): GoalCommand {
  const tokens = splitShellWords(raw);
  if (tokens.length === 0) {
    return { kind: 'usage' };
  }
  if (tokens.length === 1) {
    const lower = tokens[0].toLowerCase();
    if (lower === 'stop' || lower === 'cancel' || lower === 'pause') {
      return { kind: 'stop' };
    }
    if (lower === 'resume' || lower === 'continue' || lower === 'weiter') {
      return { kind: 'resume' };
    }
    if (lower === 'status') {
      return { kind: 'status' };
    }
    if (lower === 'clear' || lower === 'reset' || lower === 'off') {
      return { kind: 'clear' };
    }
    if (lower === 'help' || lower === '--help' || lower === '-h') {
      return { kind: 'usage' };
    }
  }

  let maxIterations: number | undefined;
  let verifyCmd: string | undefined;
  const objectiveParts: string[] = [];

  for (let i = 0; i < tokens.length; i += 1) {
    const token = tokens[i];
    if ((token === '--max' || token === '--max-iterations') && tokens[i + 1] !== undefined) {
      const parsed = Number.parseInt(tokens[i + 1], 10);
      if (Number.isFinite(parsed) && parsed >= 0) {
        maxIterations = parsed;
        i += 1;
        continue;
      }
    }
    if (token.startsWith('--max=') || token.startsWith('--max-iterations=')) {
      const parsed = Number.parseInt(token.slice(token.indexOf('=') + 1), 10);
      if (Number.isFinite(parsed) && parsed >= 0) {
        maxIterations = parsed;
        continue;
      }
    }
    if (token === '--unlimited' || token === '--infinite') {
      maxIterations = 0;
      continue;
    }
    if ((token === '--verify' || token === '--check') && tokens[i + 1] !== undefined) {
      const trimmed = tokens[i + 1].trim();
      if (trimmed) {
        verifyCmd = trimmed;
      }
      i += 1;
      continue;
    }
    if (token.startsWith('--verify=') || token.startsWith('--check=')) {
      const trimmed = token.slice(token.indexOf('=') + 1).trim();
      if (trimmed) {
        verifyCmd = trimmed;
      }
      continue;
    }
    objectiveParts.push(token);
  }

  const objective = objectiveParts.join(' ').trim();
  if (!objective) {
    return { kind: 'usage' };
  }
  return { kind: 'start', objective, maxIterations, verifyCmd };
}

export function stripFencedCodeBlocks(text: string): string {
  const lines = text.split(/\r?\n/);
  const out: string[] = [];
  let inFence = false;
  for (const line of lines) {
    const trimmed = line.trimStart();
    if (trimmed.startsWith('```') || trimmed.startsWith('~~~')) {
      inFence = !inFence;
      continue;
    }
    if (!inFence) {
      out.push(line);
    }
  }
  return out.join('\n');
}

function extractBlockedReason(tail: string): string {
  const closeBracket = tail.indexOf('>');
  if (closeBracket >= 0) {
    const header = tail.slice(0, closeBracket);
    const attrMatch = /reason\s*=\s*(?:"([^"]*)"|'([^']*)')/i.exec(header);
    const attrReason = (attrMatch?.[1] ?? attrMatch?.[2] ?? '').trim();
    if (attrReason) {
      return attrReason;
    }
    const body = tail.slice(closeBracket + 1);
    const endIdx = body.toLowerCase().indexOf('</quorum:goal-blocked>');
    if (endIdx >= 0) {
      const inner = body.slice(0, endIdx).trim();
      if (inner) {
        return inner;
      }
    }
  }
  return 'KI meldet eine Blockade ohne Begründung.';
}

export function parseGoalVerdict(assistantText: string): GoalVerdict {
  const prose = stripFencedCodeBlocks(assistantText);
  const lower = prose.toLowerCase();

  const blockedIdx = lower.lastIndexOf(GOAL_BLOCKED_PREFIX);
  if (blockedIdx >= 0) {
    return { kind: 'blocked', reason: extractBlockedReason(prose.slice(blockedIdx)) };
  }

  const achievedIdx = lower.lastIndexOf(GOAL_ACHIEVED_TAG);
  if (achievedIdx >= 0) {
    const after = prose.slice(achievedIdx + GOAL_ACHIEVED_TAG.length);
    const endIdx = after.toLowerCase().indexOf('</quorum:goal-achieved>');
    const summary = endIdx >= 0 ? after.slice(0, endIdx).trim() : '';
    return { kind: 'achieved', summary: summary || undefined };
  }

  return { kind: 'continue' };
}

export function visibleInitialGoalMessage(state: GoalState): string {
  const base = `🎯 Ziel (${formatGoalProgress(state)}): ${state.objective}`;
  return state.verifyCmd ? `${base}\nPrüfbefehl: \`${state.verifyCmd}\`` : base;
}

export function visibleFollowupGoalMessage(state: GoalState, verifyResult?: VerifyOutput, priorError?: string): string {
  if (verifyResult && !verifyResult.ok) {
    const status = verifyResult.timedOut ? 'Timeout' : `Exit ${verifyResult.exitCode ?? -1}`;
    return `🎯 Ziel (${formatGoalProgress(state)}) — Prüfbefehl fehlgeschlagen (${status}): \`${verifyResult.command}\` — weiterarbeiten`;
  }
  if (priorError) {
    return `🎯 Ziel (${formatGoalProgress(state)}) — Fehler beheben & fortsetzen: ${priorError}`;
  }
  return `🎯 Ziel (${formatGoalProgress(state)}) — Weiterarbeiten bis das genaue Ziel erreicht ist`;
}

export function buildInitialGoalPrompt(state: GoalState): string {
  const verifyClause = state.verifyCmd
    ? `\n- Zusätzliche Pflichtprüfung: Der Befehl \`${state.verifyCmd}\` muss im Arbeitsverzeichnis mit Exit-Code 0 bestehen. Quorum führt diesen Befehl automatisch als Abnahmeprüfung aus.`
    : '';
  const capLabel = state.maxIterations === 0 ? 'unbegrenzt' : `maximal ${state.maxIterations} Runden`;
  return `[QUORUM ZIELMODUS · Runde 1 (${capLabel})]
Exaktes Ziel:
${state.objective}

Regeln für den Zielmodus:
- Arbeite eigenständig, gründlich und Schritt für Schritt weiter, bis das exakte Ziel vollständig erreicht und verifiziert ist.
- Beende nicht vorschnell mit Teillösungen oder offenen TODOs.${verifyClause}
- Schreibe exakt \`${GOAL_ACHIEVED_TAG}\` auf eine eigene letzte Zeile, sobald das Ziel zu 100% erreicht und geprüft ist.
- Wenn du wegen fehlender Zugangsdaten, externer Rechte oder einer notwendigen Nutzerentscheidung wirklich nicht weiterkommst, schreibe \`<quorum:goal-blocked reason="kurze Begründung">\`.
- Solange noch Arbeit offen ist, schreibe KEINEN Abschluss-Tag – Quorum führt automatisch die nächste Runde aus.`;
}

function truncateTail(text: string, maxChars: number): string {
  if (text.length <= maxChars) {
    return text;
  }
  return `…(gekürzt)…\n${text.slice(-maxChars)}`;
}

export function buildFollowupGoalPrompt(state: GoalState, verifyResult?: VerifyOutput, priorError?: string): string {
  const progress = formatGoalProgress(state);
  if (verifyResult && !verifyResult.ok) {
    const status = verifyResult.timedOut ? 'Timeout' : `Exit-Code ${verifyResult.exitCode ?? -1}`;
    const excerpt = truncateTail(verifyResult.output, MAX_PROMPT_VERIFY_CHARS);
    return `[QUORUM ZIELMODUS · ${progress} · Abnahmeprüfung fehlgeschlagen]
Exaktes Ziel: ${state.objective}

Der Pflicht-Prüfbefehl \`${verifyResult.command}\` ist fehlgeschlagen (${status}):
\`\`\`text
${excerpt}
\`\`\`

Analysiere die Ursache, behebe alle Fehler sauber und prüfe erneut. Schreibe \`${GOAL_ACHIEVED_TAG}\` erst wieder, wenn das Ziel und der Prüfbefehl vollständig bestehen.`;
  }

  if (priorError) {
    return `[QUORUM ZIELMODUS · ${progress} · Wiederaufnahme nach Fehler]
Exaktes Ziel: ${state.objective}

Der vorherige Lauf endete mit einem Fehler: ${priorError}
Setze die Arbeit am exakten Ziel direkt fort, verifiziere das Ergebnis und gib \`${GOAL_ACHIEVED_TAG}\` aus, sobald alles vollständig erreicht ist (oder \`<quorum:goal-blocked reason="…">\`, falls wirklich blockiert).`;
  }

  const verifyHint = state.verifyCmd ? ` Stelle sicher, dass \`${state.verifyCmd}\` erfolgreich durchläuft.` : '';
  return `[QUORUM ZIELMODUS · ${progress} · Fortsetzung]
Exaktes Ziel: ${state.objective}

Das Ziel wurde noch nicht als erreicht markiert. Prüfe genau, was noch fehlt oder verifiziert werden muss, und arbeite direkt weiter.${verifyHint}
Schreibe \`${GOAL_ACHIEVED_TAG}\` auf eine eigene letzte Zeile, sobald das exakte Ziel zu 100% erreicht und geprüft ist (oder \`<quorum:goal-blocked reason="…">\` bei echter Blockade).`;
}

export function evaluateGoalTurn(
  state: GoalState,
  assistantText: string,
  runOk: boolean,
  runError?: string,
  verifyResult?: VerifyOutput,
): GoalStepDecision {
  state.updatedAt = Date.now();
  if (!runOk) {
    state.consecutiveErrors += 1;
    const errMsg = runError || 'Lauf fehlgeschlagen';
    if (state.consecutiveErrors >= MAX_CONSECUTIVE_ERRORS) {
      state.status = 'failed';
      const summary = `Ziel nach ${state.consecutiveErrors} Fehlern in Folge gestoppt: ${errMsg}`;
      state.lastNote = summary;
      return { kind: 'finished', status: 'failed', summary };
    }
    if (state.maxIterations > 0 && state.iteration >= state.maxIterations) {
      state.status = 'max-reached';
      const summary = `Rundenlimit (${state.maxIterations}) nach Fehler erreicht: ${errMsg}`;
      state.lastNote = summary;
      return { kind: 'finished', status: 'max-reached', summary };
    }
    state.iteration += 1;
    state.lastNote = `Wiederholung nach Fehler: ${errMsg}`;
    return {
      kind: 'continue',
      prompt: buildFollowupGoalPrompt(state, undefined, errMsg),
      visibleMessage: visibleFollowupGoalMessage(state, undefined, errMsg),
    };
  }

  state.consecutiveErrors = 0;
  const verdict = parseGoalVerdict(assistantText);
  if (verdict.kind === 'blocked') {
    state.status = 'blocked';
    state.lastNote = verdict.reason;
    return { kind: 'finished', status: 'blocked', summary: `Ziel blockiert: ${verdict.reason}` };
  }

  if (verdict.kind === 'achieved') {
    if (verifyResult && !verifyResult.ok) {
      if (state.maxIterations > 0 && state.iteration >= state.maxIterations) {
        state.status = 'max-reached';
        const summary = `Rundenlimit (${state.maxIterations}) erreicht – Prüfbefehl \`${verifyResult.command}\` schlug fehl.`;
        state.lastNote = summary;
        return { kind: 'finished', status: 'max-reached', summary };
      }
      state.iteration += 1;
      state.lastNote = verifyResult.timedOut
        ? `Prüfbefehl \`${verifyResult.command}\`: Timeout`
        : `Prüfbefehl \`${verifyResult.command}\` fehlgeschlagen (Exit ${verifyResult.exitCode ?? -1})`;
      return {
        kind: 'continue',
        prompt: buildFollowupGoalPrompt(state, verifyResult),
        visibleMessage: visibleFollowupGoalMessage(state, verifyResult),
      };
    }

    state.status = 'achieved';
    const progress = formatGoalProgress(state);
    const verifySuffix = verifyResult?.ok ? ', Verify OK' : '';
    const summary = verdict.summary
      ? `Ziel erreicht (${progress}${verifySuffix}): ${verdict.summary}`
      : `Ziel erreicht (${progress}${verifySuffix}).`;
    state.lastNote = summary;
    return { kind: 'finished', status: 'achieved', summary };
  }

  if (state.maxIterations > 0 && state.iteration >= state.maxIterations) {
    state.status = 'max-reached';
    const summary = `Rundenlimit (${state.maxIterations}) erreicht – Ziel noch nicht abgeschlossen.`;
    state.lastNote = summary;
    return { kind: 'finished', status: 'max-reached', summary };
  }

  state.iteration += 1;
  state.lastNote = `Arbeite an ${formatGoalProgress(state)} …`;
  return {
    kind: 'continue',
    prompt: buildFollowupGoalPrompt(state),
    visibleMessage: visibleFollowupGoalMessage(state),
  };
}

export function runVerifyCommand(command: string, cwd: string, timeoutMs = DEFAULT_VERIFY_TIMEOUT_MS): VerifyOutput {
  const started = Date.now();
  const shell = process.platform === 'win32' ? 'cmd' : 'sh';
  const args = process.platform === 'win32' ? ['/C', command] : ['-c', command];
  const res = spawnSync(shell, args, {
    cwd,
    encoding: 'utf8',
    timeout: timeoutMs,
    maxBuffer: 256 * 1024,
  });
  const timedOut = (res.error as NodeJS.ErrnoException | undefined)?.code === 'ETIMEDOUT';
  const combined = [res.stdout?.trimEnd(), res.stderr?.trimEnd()].filter(Boolean).join('\n');
  return {
    command,
    ok: !timedOut && !res.error && res.status === 0,
    exitCode: res.status,
    timedOut,
    output: combined || (res.error ? res.error.message : ''),
    durationMs: Date.now() - started,
  };
}
