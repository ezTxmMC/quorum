import type { ModelInfo } from './types';

interface KimiModelEntry {
  displayName?: unknown;
  provider?: unknown;
  supportEfforts?: unknown;
}

/** Ältere Quorum-Chats speichern noch die IDs der früheren Kimi-CLI („kimi-k3.1-pro“); die neue CLI erwartet Aliase wie „kimi-code/k3.1-pro“. */
export function kimiAlias(id: string): string {
  const legacy = /^kimi-(k3.*)$/.exec(id);
  return legacy ? `kimi-code/${legacy[1]}` : id;
}

function modelRank(alias: string, legacy: boolean): number {
  if (legacy) return 90;
  if (alias === 'kimi-code/k3.1-pro') return 1;
  if (alias === 'kimi-code/k3.1-pro-highspeed') return 2;
  if (alias === 'kimi-code/kimi-for-coding') return 3;
  if (alias === 'kimi-code/kimi-for-coding-highspeed') return 4;
  return 20;
}

/**
 * Liest die Modell-Aliase samt unterstützter Effort-Stufen aus `kimi provider list --json`.
 * Die Ausgabe enthält auch Zugangsdaten der Anbieter – deshalb wird ausschließlich der Abschnitt `models` ausgewertet.
 */
export function parseKimiModels(json: string): ModelInfo[] {
  let models: Record<string, KimiModelEntry>;
  try {
    models = (JSON.parse(json) as { models?: Record<string, KimiModelEntry> }).models ?? {};
  } catch {
    return [];
  }
  const providers = new Set(Object.values(models).map((entry) => String(entry.provider ?? '')));
  return Object.entries(models)
    .map(([alias, entry]) => {
      const name = typeof entry.displayName === 'string' && entry.displayName ? entry.displayName : alias;
      const legacy = /\(retiring\b/i.test(name);
      const cleanName = name.replace(/\s*\(retiring[^)]*\)/i, '').trim();
      const label = /^k\d/i.test(cleanName) ? `Kimi ${cleanName}` : cleanName;
      // Nur bei mehreren eingerichteten Anbietern nach Anbieter gruppieren – sonst wäre die Überschrift bloß Rauschen.
      const group = providers.size > 1 ? String(entry.provider ?? '').replace(/^managed:/, '') : undefined;
      const efforts = Array.isArray(entry.supportEfforts)
        ? entry.supportEfforts.filter((value): value is string => typeof value === 'string' && value.trim().length > 0)
        : [];
      return legacy
        ? { id: alias, label, efforts, group, legacy: true }
        : { id: alias, label, efforts, group };
    })
    .sort((a, b) => modelRank(a.id, Boolean(a.legacy)) - modelRank(b.id, Boolean(b.legacy)));
}
