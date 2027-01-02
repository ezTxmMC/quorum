import { apiStatus } from './api.ts';
import { acpModels } from './acp.ts';
import { execFile } from 'node:child_process';
import { existsSync } from 'node:fs';
import { homedir } from 'node:os';
import { delimiter, join } from 'node:path';
import { PROVIDERS, CLAUDE_MODELS, KIMI_MODELS, modelLabel, isChatModel } from '../../shared/catalog.ts';
import { ollamaStatus } from './ollama.ts';
import { parseAgyModels } from '../../shared/antigravity-models.ts';
import { parseKimiModels } from '../../shared/kimi-models.ts';
import { discoverClaudeModels } from './claude-catalog.ts';
import { hasAntigravityFileToken } from './docker.ts';
import { sandboxHome, sandboxLaunch } from './sandbox.ts';
import { listModels } from '../models/registry.ts';
import { resolveRuntime } from '../runtimes/scheduler.ts';
import type { CliCommandResult, ModelInfo, ProviderId, ProviderStatus } from '../../shared/types';

const EXTRA_DIRS = [join(homedir(), '.opencode', 'bin'), join(homedir(), '.local', 'bin'), join(homedir(), '.npm-global', 'bin'), '/usr/local/bin', '/opt/homebrew/bin', '/usr/bin', ...(process.env.APPDATA ? [join(process.env.APPDATA, 'npm')] : [])];

export function resolveBinary(id: ProviderId, overrides: Partial<Record<ProviderId, string>> = {}): string | undefined {
  if (id === 'ollama' || id === 'local' || id === 'api' || id === 'acp') return undefined; // laufen über HTTP-APIs, keine CLI
  const custom = overrides[id];
  // Eine gewählte Sandbox-Variante fällt nie auf die ungeschützte System-CLI zurück.
  if (custom && sandboxHome(custom)) {
    return existsSync(custom) ? custom : undefined;
  }
  if (custom && existsSync(custom)) return custom;
  // Windows: native Installer legen eine .exe ab, npm eine .cmd-Hülle – die .exe hat Vorrang.
  const names = process.platform === 'win32' ? ['.exe', '.cmd', '.bat'].map((ext) => PROVIDERS[id].bin + ext) : [PROVIDERS[id].bin];
  const dirs = [...(process.env.PATH ?? '').split(delimiter), ...EXTRA_DIRS];
  for (const d of dirs) {
    if (!d) continue;
    const p = names.map((name) => join(d, name)).find((candidate) => existsSync(candidate));
    if (p) return p;
  }
  return undefined;
}

export function execCli(
  bin: string,
  args: string[],
  cwd?: string,
  timeout = 60000,
  extraEnv?: Record<string, string>,
): Promise<CliCommandResult> {
  return new Promise((resolve) => {
    let launch: ReturnType<typeof sandboxLaunch>;
    try {
      launch = sandboxLaunch(bin, args, { cwd, env: { ...process.env, NO_COLOR: '1', FORCE_COLOR: '0', ...(extraEnv ?? {}) } });
    } catch (error) {
      resolve({ ok: false, code: 1, stdout: '', stderr: (error as Error).message });
      return;
    }
    execFile(launch.cmd, launch.args, { cwd: launch.cwd, timeout, windowsHide: true, windowsVerbatimArguments: launch.verbatim, maxBuffer: 8 * 1024 * 1024, env: launch.env }, (err, stdout, stderr) => {
      const code = err ? (typeof (err as NodeJS.ErrnoException & { code?: unknown }).code === 'number' ? ((err as unknown as { code: number }).code) : 1) : 0;
      resolve({ ok: !err, code, stdout: String(stdout), stderr: String(stderr) });
    });
  });
}

async function codexModels(bin: string): Promise<ModelInfo[]> {
  const r = await execCli(bin, ['debug', 'models'], undefined, 30000);
  try {
    const data = JSON.parse(r.stdout) as { models: { slug: string; display_name?: string; visibility?: string; supported_reasoning_levels?: { effort: string }[]; service_tiers?: { id: string; name: string; description: string }[] }[] };
    const newestMajor = Math.max(0, ...data.models.filter((m) => isChatModel(m.slug)).map((m) => Number(/^gpt-(\d+)/i.exec(m.slug)?.[1] ?? 0)));
    return data.models
      .filter((m) => m.visibility !== 'none' && isChatModel(m.slug))
      .map((m) => ({ id: m.slug, label: m.display_name ?? m.slug,
        legacy: ['hide', 'hidden'].includes(m.visibility ?? '') || Number(/^gpt-(\d+)/i.exec(m.slug)?.[1] ?? newestMajor) < newestMajor,
        efforts: m.supported_reasoning_levels?.map((l) => l.effort), speedTiers: m.service_tiers }));
  } catch { return []; }
}

async function agyModels(bin: string): Promise<ModelInfo[]> {
  // Wenn ein dateibasiertes Docker-Token existiert, verhindert AGY_CLI_FORCE_FILE_TOKEN_STORAGE=1,
  // dass ein Host-Keyring-Refresh diese Datei aus ~/.gemini/antigravity-cli löscht.
  const extraEnv = hasAntigravityFileToken() ? { AGY_CLI_FORCE_FILE_TOKEN_STORAGE: '1' } : undefined;
  const r = await execCli(bin, ['models'], undefined, 40000, extraEnv);
  return parseAgyModels(r.stdout);
}

/** Modell-Aliase, wie sie in der Kimi-Konfiguration des Nutzers stehen; leer, wenn die CLI sie nicht liefert. */
async function kimiModels(bin: string): Promise<ModelInfo[]> {
  const r = await execCli(bin, ['provider', 'list', '--json'], undefined, 30000);
  return r.ok ? parseKimiModels(r.stdout) : [];
}

/** `opencode models` listet "anbieter/modell" je Zeile. */
async function opencodeModels(bin: string): Promise<ModelInfo[]> {
  const r = await execCli(bin, ['models'], undefined, 40000);
  return r.stdout.split('\n').map((l) => l.trim()).filter((l) => /^[\w.-]+\/\S+$/.test(l)).map((id) => ({ id, label: modelLabel({ id, label: id }), group: id.split('/')[0] }));
}

const cache = new Map<ProviderId, ProviderStatus>();

/** UI discovery has already resolved grouped model variants; never delay a run to rediscover them. */
export function detectedModel(provider: ProviderId, id: string): ModelInfo | undefined {
  return cache.get(provider)?.models.find((m) => m.id === id);
}

/**
 * Löst gruppierte Antigravity-Basismodelle + Effort auf die konkrete CLI-Varianten-ID auf (z. B. `gemini-4-neon` + `xhigh` -> `gemini-4-neon-xhigh`).
 * Muss im Haupt-/Service-Prozess vor dem Start eines separaten Chat-Workers laufen, weil der Worker keinen eigenen Discovery-Cache besitzt.
 */
export function resolveAntigravityOptions(options: import('../../shared/types').ProviderOptions): import('../../shared/types').ProviderOptions {
  if (!options.model) {
    return options;
  }
  const model = detectedModel('antigravity', options.model);
  const variants = model?.effortModels;
  if (!variants) {
    return options;
  }
  const effort = options.effort ?? (variants.medium ? 'medium' : model?.efforts?.[0]);
  const variant = effort ? variants[effort] : undefined;
  if (!variant) {
    return options;
  }
  return { ...options, model: variant, effort: undefined };
}

/** Lokale Modelle: alle Registry-Einträge mit Text-Fähigkeit, die eine Runtime laden kann. Ohne Cache (ändert sich laufend). */
function localStatus(): ProviderStatus {
  const models = listModels()
    .filter((m) => m.capabilities.some((c) => ['chat', 'coding', 'reasoning', 'agent', 'vision'].includes(c)))
    .filter((m) => { try { resolveRuntime(m); return true; } catch { return false; } })
    .map((m) => ({ id: m.id, label: m.name }));
  return { id: 'local', installed: models.length > 0, models };
}

export interface ProviderStatusOptions {
  extraClaudeConfigDirs?: string[];
}

export async function providerStatus(
  id: ProviderId,
  overrides: Partial<Record<ProviderId, string>>,
  refresh = false,
  options?: ProviderStatusOptions,
): Promise<ProviderStatus> {
  if (id === 'ollama') {
    const s = await ollamaStatus();
    return { id, installed: s.up, version: s.up ? `Ollama ${s.version ?? ''}`.trim() : undefined, models: s.models };
  }
  if (id === 'local') return localStatus();
  if (id === 'api') return apiStatus();
  if (id === 'acp') { const models = acpModels(); return { id, installed: models.length > 0, models, error: models.length ? undefined : 'Kein ACP-Agent installiert (z. B. gemini, kimi, copilot, qwen, goose).' }; }
  const hit = cache.get(id);
  if (hit && !refresh) return hit;
  const bin = resolveBinary(id, overrides);
  if (!bin) {
    if (id === 'claude') {
      const isolatedOverride = overrides.claude ? sandboxHome(overrides.claude) : undefined;
      const models = isolatedOverride ? CLAUDE_MODELS : discoverClaudeModels('', options?.extraClaudeConfigDirs);
      return { id, installed: false, models };
    }
    return { id, installed: false, models: id === 'kimi' ? KIMI_MODELS : [] };
  }
  const v = await execCli(bin, ['--version'], undefined, 15000);
  const version = (v.stdout || v.stderr).trim().split('\n')[0];
  let models: ModelInfo[] = [];
  if (id === 'claude') models = discoverClaudeModels(bin, options?.extraClaudeConfigDirs);
  else if (id === 'kimi') { const listed = await kimiModels(bin); models = listed.length ? listed : KIMI_MODELS; }
  else if (id === 'codex') models = await codexModels(bin);
  else if (id === 'opencode') models = await opencodeModels(bin);
  else models = await agyModels(bin);
  const status: ProviderStatus = { id, installed: true, path: bin, version, models };
  cache.set(id, status);
  return status;
}
