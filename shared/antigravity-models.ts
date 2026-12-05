import type { ModelInfo } from './types';

const AGY_EFFORT_ORDER: Record<string, number> = { low: 0, medium: 1, high: 2, xhigh: 3, max: 4 };

/** Gruppiert `agy models`-Zeilen (inkl. `-xhigh` / `(XHigh)`) in Basismodelle mit sortierten Effort-Stufen. */
export function parseAgyModels(stdout: string): ModelInfo[] {
  const groups = new Map<string, ModelInfo>();
  for (const rawLine of stdout.split(/\r?\n/)) {
    // Spinner-Ausgaben vor einem Carriage Return abschneiden, falls eine CLI im PTY läuft.
    const line = rawLine.includes('\r') ? rawLine.slice(rawLine.lastIndexOf('\r') + 1) : rawLine;
    if (!line.includes('\t')) {
      continue;
    }
    const [rawId, rawLabel] = line.trim().split('\t');
    const id = rawId.trim();
    const label = (rawLabel ?? '').trim();
    if (!id || !label) {
      continue;
    }
    const idMatch = /^(.*)-(low|medium|high|xhigh|max)$/i.exec(id);
    const labelMatch = /^(.*) \((Low|Medium|High|XHigh|Max)\)$/i.exec(label);
    if (!idMatch || !labelMatch) {
      groups.set(id, { id, label });
      continue;
    }
    const baseId = idMatch[1];
    const effort = idMatch[2].toLowerCase();
    const existing = groups.get(baseId) ?? { id: baseId, label: labelMatch[1], efforts: [], effortModels: {} };
    const efforts = [...new Set([...(existing.efforts ?? []), effort])].sort(
      (a, b) => (AGY_EFFORT_ORDER[a] ?? 99) - (AGY_EFFORT_ORDER[b] ?? 99),
    );
    groups.set(baseId, {
      ...existing,
      efforts,
      effortModels: { ...existing.effortModels, [effort]: id },
    });
  }
  return [...groups.values()];
}
