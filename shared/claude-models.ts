import type { ModelInfo } from './types';

interface ClaudeCatalogEffortOption {
  id?: unknown;
}

interface ClaudeCatalogModelEntry {
  id?: unknown;
  name?: unknown;
  section?: unknown;
  deprecated?: unknown;
  disabled?: unknown;
  quick_select?: unknown;
  thinking?: {
    type?: unknown;
    effort_options?: unknown;
  };
  runtime?: {
    effort_levels?: unknown;
  };
}

interface ClaudeCatalogAliasTarget {
  default?: unknown;
}

interface ClaudeCatalogDocument {
  fetchedAt?: unknown;
  catalog?: {
    config?: {
      models?: unknown;
      provider_alias_targets?: unknown;
    };
  };
  config?: {
    models?: unknown;
    provider_alias_targets?: unknown;
  };
  models?: unknown;
}

export interface ParsedClaudeCatalog {
  fetchedAt: number;
  models: ModelInfo[];
  aliases: Record<string, string>;
}

const VALID_CLAUDE_EFFORT = /^[a-z0-9_-]+$/i;

function formatClaudeIdLabel(id: string): string {
  const cleaned = id.replace(/-\d{8}$/, '');
  const match = /^claude-([a-z]+)-(\d+)(?:-(\d+))?$/i.exec(cleaned);
  if (!match) {
    return id;
  }
  const family = match[1][0].toUpperCase() + match[1].slice(1).toLowerCase();
  const version = match[3] ? `${match[2]}.${match[3]}` : match[2];
  return `Claude ${family} ${version}`;
}

export function normalizeClaudeLabel(id: string, rawName?: unknown): string {
  if (typeof rawName !== 'string') {
    return formatClaudeIdLabel(id);
  }
  const trimmed = rawName.trim();
  if (!trimmed) {
    return formatClaudeIdLabel(id);
  }
  if (/^claude\b/i.test(trimmed)) {
    return trimmed;
  }
  return `Claude ${trimmed}`;
}

function parseEffortList(raw: unknown): string[] | undefined {
  if (!Array.isArray(raw)) {
    return undefined;
  }
  const levels: string[] = [];
  for (const item of raw) {
    const value = typeof item === 'string'
      ? item.trim()
      : typeof (item as ClaudeCatalogEffortOption)?.id === 'string'
        ? ((item as ClaudeCatalogEffortOption).id as string).trim()
        : '';
    if (!value || !VALID_CLAUDE_EFFORT.test(value) || levels.includes(value)) {
      continue;
    }
    levels.push(value);
  }
  return levels.length > 0 ? levels : undefined;
}

function extractEfforts(entry: ClaudeCatalogModelEntry): string[] | undefined {
  if (entry.thinking?.type === 'none') {
    return [];
  }
  return parseEffortList(entry.runtime?.effort_levels) ?? parseEffortList(entry.thinking?.effort_options);
}

function isLegacyEntry(entry: ClaudeCatalogModelEntry): boolean {
  if (entry.deprecated === true || entry.disabled === true) {
    return true;
  }
  if (typeof entry.section === 'string') {
    const section = entry.section.trim().toLowerCase();
    if (section === 'main') {
      return false;
    }
    if (section.length > 0) {
      return true;
    }
  }
  return entry.quick_select === false;
}

function parseAliasTargets(raw: unknown): Record<string, string> {
  if (!raw || typeof raw !== 'object') {
    return {};
  }
  const aliases: Record<string, string> = {};
  for (const [alias, target] of Object.entries(raw as Record<string, ClaudeCatalogAliasTarget>)) {
    const key = alias.trim();
    const resolved = typeof target?.default === 'string' ? target.default.trim() : '';
    if (!key || !resolved) {
      continue;
    }
    aliases[key] = resolved;
  }
  return aliases;
}

/**
 * Parst Claude Codes lokalen Katalog-Cache (`~/.claude/cache/model-catalog/*-cc.json`).
 * Ungültiges oder leeres JSON liefert eine leere Modellliste, damit der Aufrufer auf Fallbacks zurückfallen kann.
 */
export function parseClaudeModelCatalog(json: string): ParsedClaudeCatalog {
  let doc: ClaudeCatalogDocument;
  try {
    doc = JSON.parse(json) as ClaudeCatalogDocument;
  } catch {
    return { fetchedAt: 0, models: [], aliases: {} };
  }
  if (!doc || typeof doc !== 'object') {
    return { fetchedAt: 0, models: [], aliases: {} };
  }
  const config = doc.catalog?.config ?? doc.config;
  const rawModels = Array.isArray(config?.models)
    ? config.models
    : Array.isArray(doc.models)
      ? doc.models
      : [];
  const fetchedAt = typeof doc.fetchedAt === 'number' && Number.isFinite(doc.fetchedAt) ? doc.fetchedAt : 0;
  const aliases = parseAliasTargets(config?.provider_alias_targets);

  const seen = new Set<string>();
  const models: ModelInfo[] = [];
  for (const candidate of rawModels as ClaudeCatalogModelEntry[]) {
    const id = typeof candidate?.id === 'string' ? candidate.id.trim() : '';
    if (!id || seen.has(id)) {
      continue;
    }
    seen.add(id);
    const efforts = extractEfforts(candidate);
    const legacy = isLegacyEntry(candidate);
    const entry: ModelInfo = {
      id,
      label: normalizeClaudeLabel(id, candidate.name),
      ...(efforts !== undefined ? { efforts } : {}),
      ...(legacy ? { legacy: true } : {}),
    };
    models.push(entry);
  }
  return { fetchedAt, models, aliases };
}

/**
 * Kombiniert dynamisch erkannte Claude-Modelle mit statischen Fallbacks:
 * - Dynamische Modelle mit kanonischer ID führen die Liste an und bestimmen Label, Legacy-Status und Efforts.
 * - Rohe Alias-Einträge (`id !== canonical`) überschreiben kein kanonisches Fallback-Label.
 * - Fehlende Fallback-Modelle bleiben erhalten (aktuelle zuerst, danach ältere/legacy Modelle).
 */
export function mergeClaudeModels(
  detected: readonly ModelInfo[],
  fallback: readonly ModelInfo[],
  canonicalize: (id: string) => string = (id) => id,
): ModelInfo[] {
  const fallbackById = new Map<string, ModelInfo>();
  for (const item of fallback) {
    const id = canonicalize(item.id);
    if (!fallbackById.has(id)) {
      fallbackById.set(id, { ...item, id });
    }
  }

  const detectedOrder: string[] = [];
  const byId = new Map<string, ModelInfo>();
  for (const raw of detected) {
    if (raw.image) {
      continue;
    }
    const id = canonicalize(raw.id);
    if (!id || byId.has(id)) {
      continue;
    }
    const known = fallbackById.get(id);
    // Rohe Aliase (z. B. "sonnet") sollen das kanonische Fallback-Modell nicht mit einem Alias-Label überschreiben.
    if (raw.id !== id && known) {
      byId.set(id, known);
      detectedOrder.push(id);
      continue;
    }
    const { legacy: _knownLegacy, ...knownBase } = known ?? {};
    const merged: ModelInfo = {
      ...knownBase,
      ...raw,
      id,
      label: raw.label?.trim() ? raw.label : (known?.label ?? formatClaudeIdLabel(id)),
      efforts: raw.efforts !== undefined ? raw.efforts : known?.efforts,
    };
    byId.set(id, merged);
    detectedOrder.push(id);
  }

  const current: ModelInfo[] = [];
  const legacy: ModelInfo[] = [];
  const seen = new Set<string>();
  const pushOrdered = (model: ModelInfo) => {
    if (seen.has(model.id)) {
      return;
    }
    seen.add(model.id);
    if (model.legacy) {
      legacy.push(model);
      return;
    }
    current.push(model);
  };

  for (const id of detectedOrder) {
    const model = byId.get(id);
    if (model) {
      pushOrdered(model);
    }
  }
  for (const item of fallbackById.values()) {
    pushOrdered(item);
  }
  return [...current, ...legacy];
}
