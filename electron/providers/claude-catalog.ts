import { existsSync, readdirSync, readFileSync, statSync } from 'node:fs';
import { homedir } from 'node:os';
import { join } from 'node:path';
import { CLAUDE_MODELS, canonicalModel } from '../../shared/catalog.ts';
import { mergeClaudeModels, parseClaudeModelCatalog, type ParsedClaudeCatalog } from '../../shared/claude-models.ts';
import type { ModelInfo } from '../../shared/types';
import { sandboxHome } from './sandbox.ts';

function isClaudeCatalogFile(name: string): boolean {
  if (!name.endsWith('.json')) {
    return false;
  }
  if (name === 'published-floor.json' || name.endsWith('.badges.json')) {
    return false;
  }
  return true;
}

/**
 * Liest den aktuellsten Claude-Code-Modellkatalog aus `<configDir>/cache/model-catalog/*-cc.json`.
 * Bevorzugt den höchsten `fetchedAt`-Zeitstempel (Rückfall: Datei-mtime).
 */
export function readClaudeCatalogModels(configDirs: readonly string[]): ParsedClaudeCatalog {
  let best: ParsedClaudeCatalog = { fetchedAt: 0, models: [], aliases: {} };
  let bestMtime = 0;

  for (const configDir of configDirs) {
    if (!configDir) {
      continue;
    }
    const catalogDir = join(configDir, 'cache', 'model-catalog');
    if (!existsSync(catalogDir)) {
      continue;
    }
    let names: string[];
    try {
      names = readdirSync(catalogDir);
    } catch {
      continue;
    }
    for (const name of names) {
      if (!isClaudeCatalogFile(name)) {
        continue;
      }
      const filePath = join(catalogDir, name);
      let raw: string;
      let mtimeMs = 0;
      try {
        mtimeMs = statSync(filePath).mtimeMs;
        raw = readFileSync(filePath, 'utf8');
      } catch {
        continue;
      }
      const parsed = parseClaudeModelCatalog(raw);
      if (parsed.models.length === 0) {
        continue;
      }
      const isNewer = parsed.fetchedAt > best.fetchedAt
        || (parsed.fetchedAt === best.fetchedAt && mtimeMs > bestMtime);
      if (best.models.length > 0 && !isNewer) {
        continue;
      }
      best = parsed;
      bestMtime = mtimeMs;
    }
  }
  return best;
}

export function claudeConfigDirs(bin: string, extraConfigDirs: readonly string[] = []): string[] {
  const isolatedHome = sandboxHome(bin);
  // Eine Sandbox-CLI liest ausschließlich aus ihrem eigenen Sandbox-Home.
  if (isolatedHome) {
    return [join(isolatedHome, '.claude')];
  }
  const dirs: string[] = [];
  const envDir = process.env.CLAUDE_CONFIG_DIR?.trim();
  if (envDir) {
    dirs.push(envDir);
  }
  dirs.push(join(homedir(), '.claude'));
  for (const extra of extraConfigDirs) {
    if (extra && !dirs.includes(extra)) {
      dirs.push(extra);
    }
  }
  return dirs;
}

export function discoverClaudeModels(bin: string, extraConfigDirs: readonly string[] = []): ModelInfo[] {
  const catalog = readClaudeCatalogModels(claudeConfigDirs(bin, extraConfigDirs));
  return mergeClaudeModels(
    catalog.models,
    CLAUDE_MODELS,
    (id) => canonicalModel('claude', id) ?? id,
  );
}
