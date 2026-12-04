import { useEffect, useMemo, useRef, useState, type KeyboardEvent, type ReactNode } from 'react';
import {
  MODES,
  PROVIDERS,
  canonicalModel,
  currentMode,
  defaultVisibleModel,
  effortLabel,
  imageEngineLabel,
  isChatModel,
  isModelHidden,
  isProviderEnabled,
  modeLabel,
  modePatch,
  modelChoices,
  modelEfforts,
  modelLabel,
  modesFor,
  orderedProviders,
  toggleHiddenModel,
} from '@shared/catalog';
import type { ModelInfo, ProviderId, ProviderOptions } from '@shared/types';
import { t } from '@/lib/i18n';
import { Icon } from '@/lib/icons';
import { useHub } from '@/lib/store';
import { Popover, cx } from './ui';

export function Dot({ id, size = 8, dimmed = false }: { id: ProviderId; size?: number; dimmed?: boolean }) {
  const color = PROVIDERS[id].color;
  return (
    <span
      className={cx('inline-block shrink-0 rounded-full transition-opacity', dimmed && 'opacity-40')}
      style={{
        width: size,
        height: size,
        background: color,
        boxShadow: `0 0 0 3px color-mix(in srgb, ${color} 22%, transparent)`,
      }}
    />
  );
}

/** Anzeigename des aktuellen Modells (ohne Anbieter-Namen). */
export function useModelLabel(provider: ProviderId, model?: string): string {
  const status = useHub((state) => state.statuses[provider]);
  const settings = useHub((state) => state.data.settings);
  let resolved = canonicalModel(provider, model);
  if (!resolved) {
    resolved = defaultVisibleModel(provider, status, {
      customModels: settings.customModels?.[provider],
      hiddenModels: settings.hiddenModels,
      showOlderModels: settings.showOlderModels,
    });
  }
  if (!resolved) {
    return '…';
  }
  const info = modelChoices(provider, { [provider]: status }, settings.customModels?.[provider]).find(
    (entry) => entry.id === resolved,
  );
  return modelLabel(info ?? { id: resolved, label: resolved });
}

export function defaultModel(provider: ProviderId, status?: { models: { id: string }[] }): string | undefined {
  if (provider === 'claude') {
    return 'claude-sonnet-5-5';
  }
  if (provider === 'kimi') {
    return status?.models[0]?.id ?? 'kimi-code/k3.1-pro';
  }
  return status?.models[0]?.id;
}

interface ModelGroup {
  provider: ProviderId;
  disabled: boolean;
  models: ModelInfo[];
  legacyCount: number;
  hiddenCount: number;
}

interface FlatModelItem {
  provider: ProviderId;
  model: ModelInfo;
}

function subgroupTitle(key: string): string {
  if (key === 'opencode') {
    return 'OpenCode Zen';
  }
  if (key === 'Custom') {
    return t('Eigene Modelle');
  }
  if (key === '__images__') {
    return t('Bildgenerierung');
  }
  return key;
}

function groupSubsections(models: ModelInfo[], separateImages: boolean): [string, ModelInfo[]][] {
  const map = new Map<string, ModelInfo[]>();
  for (const model of models) {
    const key = separateImages && model.image ? '__images__' : (model.group ?? '');
    const list = map.get(key);
    if (list) {
      list.push(model);
      continue;
    }
    map.set(key, [model]);
  }
  return [...map.entries()];
}

interface ModelRowProps {
  provider: ProviderId;
  model: ModelInfo;
  active: boolean;
  highlighted: boolean;
  hidden: boolean;
  onSelect: () => void;
  onHighlight: () => void;
  onToggleHide: () => void;
}

function ModelRow({
  model,
  active,
  highlighted,
  hidden,
  onSelect,
  onHighlight,
  onToggleHide,
}: ModelRowProps) {
  const rowRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (highlighted) {
      rowRef.current?.scrollIntoView({ block: 'nearest' });
    }
  }, [highlighted]);

  const label = modelLabel(model);

  return (
    <div
      ref={rowRef}
      onMouseEnter={onHighlight}
      className={cx(
        'group flex items-center rounded-lumen-sm transition-colors',
        active ? 'bg-active' : highlighted ? 'bg-hover' : 'hover:bg-hover',
        hidden && 'opacity-55',
      )}
    >
      <button
        type="button"
        title={model.id}
        onClick={onSelect}
        className="flex min-w-0 flex-1 items-center gap-2 px-2.5 py-1.5 text-left"
      >
        {model.image && <Icon name="lucide:image" size={13} className="shrink-0 text-subtle" />}
        <span className="min-w-0 flex-1 truncate text-[12.5px] text-fg">{label}</span>
        {model.legacy && (
          <span className="shrink-0 rounded bg-surface px-1.5 py-0.5 text-[9.5px] font-medium text-subtle">
            {t('Älter')}
          </span>
        )}
        {hidden && (
          <span className="shrink-0 rounded bg-surface px-1.5 py-0.5 text-[9.5px] font-medium text-subtle">
            {t('Ausgeblendet')}
          </span>
        )}
        {active && <Icon name="lucide:check" size={14} className="shrink-0 text-accent" />}
      </button>
      <button
        type="button"
        title={hidden ? t('Modell einblenden') : t('Modell ausblenden')}
        aria-label={hidden ? t('Modell einblenden') : t('Modell ausblenden')}
        onClick={onToggleHide}
        className={cx(
          'icon-btn mr-1 !size-6 shrink-0 text-subtle transition-opacity hover:text-fg',
          hidden ? 'opacity-75 hover:opacity-100' : 'opacity-0 group-hover:opacity-100 focus-visible:opacity-100',
        )}
      >
        <Icon name={hidden ? 'lucide:eye' : 'lucide:eye-off'} size={12} />
      </button>
    </div>
  );
}

interface ModelListProps {
  provider?: ProviderId;
  model?: string;
  imageGen?: string;
  onPick: (provider: ProviderId, model: string, imageGen?: string) => void;
  onClose?: () => void;
  includeImages?: boolean;
  onlyProvider?: ProviderId;
  kind?: 'image' | 'text';
}

export function ModelList({
  provider,
  model,
  imageGen,
  onPick,
  onClose,
  includeImages,
  onlyProvider,
  kind,
}: ModelListProps) {
  const statuses = useHub((state) => state.statuses);
  const settings = useHub((state) => state.data.settings);
  const inSettings = useHub((state) => state.settingsTab !== null);
  const { setSettings, openSettings } = useHub.getState();

  const [query, setQuery] = useState('');
  const [activeProvider, setActiveProvider] = useState<ProviderId | undefined>(onlyProvider ?? provider);
  const [showOlder, setShowOlder] = useState(Boolean(settings.showOlderModels));
  const [showHidden, setShowHidden] = useState(false);
  const [highlight, setHighlight] = useState(0);

  const needle = query.trim().toLowerCase();
  const selectedId = imageGen ? `image:${imageGen}` : canonicalModel(provider ?? 'claude', model);

  const groups = useMemo<ModelGroup[]>(() => {
    const candidates = onlyProvider
      ? [onlyProvider]
      : orderedProviders(settings.providerOrder).filter((id) => {
          const enabled = isProviderEnabled(id, settings.disabledProviders);
          return (enabled && Boolean(statuses[id]?.installed)) || id === provider;
        });

    const built: ModelGroup[] = [];
    for (const id of candidates) {
      const disabled = !isProviderEnabled(id, settings.disabledProviders);
      const base = modelChoices(id, statuses, settings.customModels?.[id], includeImages).filter(
        (entry) => (!kind || (kind === 'image' ? Boolean(entry.image) : !entry.image)) && isChatModel(entry.id),
      );
      if (kind === 'image' && base.length === 0) {
        continue;
      }
      const legacyCount = base.filter((entry) => Boolean(entry.legacy)).length;
      const hiddenCount = base.filter((entry) => isModelHidden(id, entry.id, settings.hiddenModels)).length;
      const visible = base.filter((entry) => {
        const isSelected = id === provider && entry.id === selectedId;
        const hidden = isModelHidden(id, entry.id, settings.hiddenModels);
        if (!showHidden && hidden && !isSelected) {
          return false;
        }
        if (!showOlder && entry.legacy && !isSelected) {
          return false;
        }
        if (!needle) {
          return true;
        }
        const haystack = `${PROVIDERS[id].name} ${PROVIDERS[id].vendor} ${entry.id} ${modelLabel(entry)} ${entry.group ?? ''}`.toLowerCase();
        return haystack.includes(needle);
      });
      if (needle && visible.length === 0) {
        continue;
      }
      built.push({ provider: id, disabled, models: visible, legacyCount, hiddenCount });
    }
    return built;
  }, [
    onlyProvider,
    settings.providerOrder,
    settings.disabledProviders,
    settings.customModels,
    settings.hiddenModels,
    statuses,
    provider,
    includeImages,
    kind,
    selectedId,
    showHidden,
    showOlder,
    needle,
  ]);

  const resolvedProvider = useMemo<ProviderId | undefined>(() => {
    if (onlyProvider) {
      return onlyProvider;
    }
    if (activeProvider && groups.some((group) => group.provider === activeProvider)) {
      return activeProvider;
    }
    return groups[0]?.provider;
  }, [onlyProvider, activeProvider, groups]);

  const twoPane = !onlyProvider && !needle && groups.length > 1;
  const visibleGroups = useMemo(
    () => (twoPane ? groups.filter((group) => group.provider === resolvedProvider) : groups),
    [twoPane, groups, resolvedProvider],
  );

  const flatItems = useMemo<FlatModelItem[]>(() => {
    const items: FlatModelItem[] = [];
    for (const group of visibleGroups) {
      const separateImages = Boolean(includeImages && !kind && group.models.some((entry) => !entry.image) && group.models.some((entry) => entry.image));
      for (const [, list] of groupSubsections(group.models, separateImages)) {
        for (const entry of list) {
          items.push({ provider: group.provider, model: entry });
        }
      }
    }
    return items;
  }, [visibleGroups, includeImages, kind]);

  useEffect(() => {
    setHighlight(0);
  }, [needle, resolvedProvider, showOlder, showHidden]);

  const clampedHighlight = flatItems.length > 0 ? Math.min(highlight, flatItems.length - 1) : -1;

  const scopeGroups = twoPane ? visibleGroups : groups;
  const legacyTotal = scopeGroups.reduce((sum, group) => sum + group.legacyCount, 0);
  const hiddenTotal = scopeGroups.reduce((sum, group) => sum + group.hiddenCount, 0);

  function handleToggleHide(targetProvider: ProviderId, modelId: string) {
    setSettings({ hiddenModels: toggleHiddenModel(settings.hiddenModels, targetProvider, modelId) });
  }

  function handleManageProviders() {
    onClose?.();
    openSettings('providers');
  }

  function handleKeyDown(event: KeyboardEvent<HTMLInputElement>) {
    if (event.key === 'ArrowDown' && flatItems.length > 0) {
      event.preventDefault();
      setHighlight((current) => (current + 1) % flatItems.length);
      return;
    }
    if (event.key === 'ArrowUp' && flatItems.length > 0) {
      event.preventDefault();
      setHighlight((current) => (current - 1 + flatItems.length) % flatItems.length);
      return;
    }
    if (event.key === 'Enter' && clampedHighlight >= 0) {
      event.preventDefault();
      const chosen = flatItems[clampedHighlight];
      onPick(chosen.provider, chosen.model.id, chosen.model.imageEngine);
      return;
    }
    if (twoPane && !query && (event.key === 'ArrowLeft' || event.key === 'ArrowRight')) {
      event.preventDefault();
      const index = groups.findIndex((group) => group.provider === resolvedProvider);
      if (index < 0) {
        return;
      }
      const delta = event.key === 'ArrowRight' ? 1 : -1;
      const next = groups[(index + delta + groups.length) % groups.length];
      setActiveProvider(next.provider);
    }
  }

  const chipClass = (active: boolean) => cx(
    'inline-flex items-center gap-1 rounded-full border px-2 py-0.5 text-[11px] transition-colors',
    active ? 'border-accent/60 bg-accent/15 text-fg' : 'border-edge text-muted hover:border-edge-strong hover:text-fg',
  );

  let flatCursor = 0;

  return (
    <div className={cx('flex flex-col', onlyProvider ? 'w-80 max-w-[calc(100vw-2rem)]' : 'w-[28rem] max-w-[calc(100vw-2rem)]')}>
      <div className="flex items-center gap-2 border-b border-edge px-3 py-2">
        <Icon name="lucide:search" size={14} className="shrink-0 text-subtle" />
        <input
          autoFocus
          type="text"
          aria-label={t('Modelle suchen')}
          placeholder={t('Modelle suchen …')}
          value={query}
          onChange={(event) => setQuery(event.target.value)}
          onKeyDown={handleKeyDown}
          className="min-w-0 flex-1 bg-transparent py-0.5 text-[12.5px] outline-none placeholder:text-subtle"
        />
        {query && (
          <button
            type="button"
            className="icon-btn !size-5"
            aria-label={t('Suche leeren')}
            onClick={() => setQuery('')}
          >
            <Icon name="lucide:x" size={12} />
          </button>
        )}
      </div>

      {groups.length === 0 ? (
        <div className="flex flex-col items-center gap-2.5 px-4 py-8 text-center">
          <p className="text-[12.5px] text-muted">
            {needle ? t('Keine Modelle gefunden') : t('Keine aktiven Anbieter verfügbar.')}
          </p>
          {!needle && !inSettings && (
            <button type="button" className="btn text-[12px]" onClick={handleManageProviders}>
              <Icon name="lucide:sliders-horizontal" size={13} />
              {t('Anbieter einrichten')}
            </button>
          )}
        </div>
      ) : (
        <div className={cx(twoPane ? 'flex h-[min(21rem,50vh)]' : 'max-h-[min(21rem,50vh)] overflow-y-auto')}>
          {twoPane && (
            <div className="w-40 shrink-0 space-y-0.5 overflow-y-auto border-r border-edge bg-surface/40 p-1.5">
              {groups.map((group) => {
                const selectedTab = group.provider === resolvedProvider;
                const ownsCurrent = group.provider === provider;
                return (
                  <button
                    key={group.provider}
                    type="button"
                    onClick={() => setActiveProvider(group.provider)}
                    className={cx(
                      'flex w-full items-center gap-2 rounded-lumen-sm px-2.5 py-2 text-left transition-colors',
                      selectedTab ? 'bg-active font-medium text-fg' : 'text-muted hover:bg-hover hover:text-fg',
                      group.disabled && 'opacity-60',
                    )}
                  >
                    <Dot id={group.provider} size={7} dimmed={group.disabled} />
                    <span className="min-w-0 flex-1 truncate text-[12px]">{PROVIDERS[group.provider].name}</span>
                    {ownsCurrent && <span className="size-1.5 shrink-0 rounded-full bg-accent" title={t('Aktiver Anbieter')} />}
                    <span className="shrink-0 text-[10.5px] tabular-nums text-subtle">{group.models.length}</span>
                  </button>
                );
              })}
            </div>
          )}

          <div className={cx('min-w-0 flex-1 p-1.5', twoPane && 'overflow-y-auto')}>
            {visibleGroups.map((group) => {
              const separateImages = Boolean(
                includeImages && !kind && group.models.some((entry) => !entry.image) && group.models.some((entry) => entry.image),
              );
              const subsections = groupSubsections(group.models, separateImages);
              const providerDefault = defaultVisibleModel(group.provider, statuses[group.provider], {
                customModels: settings.customModels?.[group.provider],
                hiddenModels: settings.hiddenModels,
                showOlderModels: settings.showOlderModels,
              });

              return (
                <div key={group.provider} className={cx(!twoPane && visibleGroups.length > 1 && 'mb-2 last:mb-0')}>
                  {twoPane ? (
                    <div className="mb-1 flex items-center justify-between gap-2 px-2 py-1">
                      <div className="min-w-0">
                        <div className="truncate text-[11.5px] font-medium text-fg">{PROVIDERS[group.provider].name}</div>
                        <div className="truncate text-[10.5px] text-subtle">{PROVIDERS[group.provider].vendor}</div>
                      </div>
                      {group.disabled && (
                        <span className="shrink-0 rounded-full bg-warn/15 px-2 py-0.5 text-[10px] font-medium text-warn">
                          {t('Deaktiviert')}
                        </span>
                      )}
                    </div>
                  ) : (
                    (!onlyProvider || group.disabled) && (
                      <div className="flex items-center gap-2 px-2.5 pb-1 pt-1.5 text-[10.5px] font-medium uppercase tracking-wide text-subtle">
                        <Dot id={group.provider} size={6} dimmed={group.disabled} />
                        <span className="truncate">{PROVIDERS[group.provider].name}</span>
                        {group.disabled && <span className="text-warn">· {t('Deaktiviert')}</span>}
                      </div>
                    )
                  )}

                  {group.models.length === 0 ? (
                    <div className="flex flex-col items-center gap-2 px-3 py-6 text-center text-[12px] text-subtle">
                      <span>
                        {group.hiddenCount > 0 && !showHidden
                          ? t('Alle Modelle dieses Anbieters sind ausgeblendet.')
                          : t('Keine Modelle verfügbar')}
                      </span>
                      {group.hiddenCount > 0 && !showHidden && (
                        <button type="button" className="btn !py-1 text-[11.5px]" onClick={() => setShowHidden(true)}>
                          <Icon name="lucide:eye" size={12} />
                          {t('Ausgeblendete zeigen')}
                        </button>
                      )}
                      {group.hiddenCount === 0 && group.legacyCount > 0 && !showOlder && (
                        <button type="button" className="btn !py-1 text-[11.5px]" onClick={() => setShowOlder(true)}>
                          <Icon name="lucide:history" size={12} />
                          {t('Ältere Modelle anzeigen')}
                        </button>
                      )}
                    </div>
                  ) : (
                    subsections.map(([subsection, list]) => (
                      <div key={subsection}>
                        {subsection && (
                          <div className="px-2.5 pb-0.5 pt-2 text-[10px] font-medium uppercase tracking-wider text-subtle">
                            {subgroupTitle(subsection)}
                          </div>
                        )}
                        {list.map((entry) => {
                          const rowIndex = flatCursor;
                          flatCursor += 1;
                          const isActive = group.provider === provider && (selectedId ?? providerDefault) === entry.id;
                          const hidden = isModelHidden(group.provider, entry.id, settings.hiddenModels);
                          return (
                            <ModelRow
                              key={entry.id}
                              provider={group.provider}
                              model={entry}
                              active={isActive}
                              highlighted={rowIndex === clampedHighlight}
                              hidden={hidden}
                              onSelect={() => onPick(group.provider, entry.id, entry.imageEngine)}
                              onHighlight={() => setHighlight(rowIndex)}
                              onToggleHide={() => handleToggleHide(group.provider, entry.id)}
                            />
                          );
                        })}
                      </div>
                    ))
                  )}
                </div>
              );
            })}
          </div>
        </div>
      )}

      {(legacyTotal > 0 || hiddenTotal > 0 || !inSettings) && (
        <div className="flex flex-wrap items-center gap-1.5 border-t border-edge bg-surface/35 px-2.5 py-1.5">
          {legacyTotal > 0 && (
            <button type="button" aria-pressed={showOlder} className={chipClass(showOlder)} onClick={() => setShowOlder(!showOlder)}>
              <Icon name="lucide:history" size={11} />
              {t('Ältere')}
            </button>
          )}
          {hiddenTotal > 0 && (
            <button type="button" aria-pressed={showHidden} className={chipClass(showHidden)} onClick={() => setShowHidden(!showHidden)}>
              <Icon name={showHidden ? 'lucide:eye' : 'lucide:eye-off'} size={11} />
              {t('Ausgeblendete')} ({hiddenTotal})
            </button>
          )}
          <div className="flex-1" />
          {!inSettings && (
            <button
              type="button"
              onClick={handleManageProviders}
              className="inline-flex items-center gap-1 rounded-lumen-sm px-2 py-0.5 text-[11px] text-subtle transition-colors hover:bg-hover hover:text-fg"
            >
              <Icon name="lucide:sliders-horizontal" size={11} />
              {t('Verwalten')}
            </button>
          )}
        </div>
      )}
    </div>
  );
}

interface ModelButtonProps {
  provider: ProviderId;
  model?: string;
  imageGen?: string;
  includeImages?: boolean;
  onlyProvider?: ProviderId;
  kind?: 'image' | 'text';
  field?: boolean;
  down?: boolean;
  compact?: boolean;
  onPick: (provider: ProviderId, model: string, imageGen?: string) => void;
}

export function ModelButton({
  provider,
  model,
  imageGen,
  onPick,
  down,
  compact,
  includeImages,
  onlyProvider,
  field,
  kind,
}: ModelButtonProps) {
  const textLabel = useModelLabel(provider, model);
  const label = imageGen ? imageEngineLabel(imageGen) : kind === 'image' ? t('Bildmodell wählen') : textLabel;
  return (
    <Popover
      down={down}
      flush
      trigger={(open, toggle) => (
        <button
          type="button"
          title={`${PROVIDERS[provider].name} · ${label}`}
          className={cx(
            field
              ? 'field flex w-full items-center gap-2 text-left'
              : 'btn btn-ghost !gap-2 !px-2 text-fg/90 hover:text-fg',
            open && '!bg-hover',
            !field && compact && '!py-1',
          )}
          onClick={toggle}
          aria-expanded={open}
          aria-label={`${t('Modell')}: ${label}`}
        >
          <Dot id={provider} size={7} />
          <span className={cx('min-w-0 truncate text-[12.5px]', field ? 'flex-1' : 'max-w-48')}>{label}</span>
          {imageGen && <Icon name="lucide:image" size={13} className="shrink-0 text-subtle" />}
          <Icon name="lucide:chevron-down" size={12} className={cx('shrink-0 text-subtle transition-transform', open && 'rotate-180')} />
        </button>
      )}
    >
      {(close) => (
        <ModelList
          kind={kind}
          provider={provider}
          model={model}
          imageGen={imageGen}
          includeImages={includeImages}
          onlyProvider={onlyProvider}
          onClose={close}
          onPick={(nextProvider, id, engine) => {
            onPick(nextProvider, id, engine);
            close();
          }}
        />
      )}
    </Popover>
  );
}

export function EffortButton({ provider, model, value, onChange, down }: { provider: ProviderId; model?: string; value?: string; onChange: (v: string | undefined) => void; down?: boolean }) {
  const status = useHub((s) => s.statuses[provider]);
  const info = modelChoices(provider, { [provider]: status }).find((m) => m.id === (canonicalModel(provider, model) ?? defaultModel(provider, status)));
  const efforts = modelEfforts(provider, info);
  return (
    <Popover down={down} trigger={(open, tg) => (
      <button className={cx('btn btn-ghost !gap-1.5 !px-2 text-muted', open && '!bg-hover')} onClick={tg} title={t('Denktiefe / Reasoning-Effort')}>
        <Icon name="lucide:brain" size={14} /> <span className="text-[12px]">{value ? t(effortLabel(provider, value)) : t('Auto')}</span>
        <Icon name="lucide:chevron-down" size={12} className={cx('text-subtle transition-transform', open && 'rotate-180')} />
      </button>
    )}>
      {(close) => (
        <div className="w-44">
          <div className="px-2.5 pb-1 pt-1.5 text-[10.5px] font-medium uppercase tracking-wide text-subtle">{t('Denktiefe')}</div>
          {[undefined, ...efforts].map((e) => (
            <button key={e ?? 'auto'} className={cx('flex w-full items-center rounded-lumen-sm px-2.5 py-1.5 text-left text-[12.5px] hover:bg-hover', value === e && 'bg-active')} onClick={() => { onChange(e); close(); }}>
              <span className="flex-1">{e ? t(effortLabel(provider, e)) : t('Auto')}</span>
              {value === e && <Icon name="lucide:check" size={14} className="text-accent" />}
            </button>
          ))}
        </div>
      )}
    </Popover>
  );
}

export function SpeedButton({ provider, model, value, onChange, down }: { provider: ProviderId; model?: string; value?: string; onChange: (v: string | undefined) => void; down?: boolean }) {
  const status = useHub((s) => s.statuses[provider]);
  const info = modelChoices(provider, { [provider]: status }).find((m) => m.id === (canonicalModel(provider, model) ?? defaultModel(provider, status)));
  const tiers = info?.speedTiers;
  if (!tiers?.length) {
    return null;
  }
  const cur = tiers.find((x) => x.id === value);
  return (
    <Popover down={down} trigger={(open, tg) => (
      <button className={cx('btn btn-ghost !gap-1.5 !px-2', cur ? 'text-warn' : 'text-muted', open && '!bg-hover')} onClick={tg} title={t('Geschwindigkeit')}>
        <Icon name="lucide:gauge" size={14} /> <span className="text-[12px]">{cur ? cur.name : t('Standard')}</span>
        <Icon name="lucide:chevron-down" size={12} className={cx('text-subtle transition-transform', open && 'rotate-180')} />
      </button>
    )}>
      {(close) => (
        <div className="w-64">
          <div className="px-2.5 pb-1 pt-1.5 text-[10.5px] font-medium uppercase tracking-wide text-subtle">{t('Geschwindigkeit')}</div>
          {[{ id: undefined, name: t('Standard'), description: t('Normale Geschwindigkeit') }, ...tiers.map((x) => ({ ...x, description: t('Schnellere Antworten, höherer Verbrauch') }))].map((x) => (
            <button key={x.id ?? 'std'} className={cx('flex w-full items-center gap-2 rounded-lumen-sm px-2.5 py-1.5 text-left hover:bg-hover', value === x.id && 'bg-active')} onClick={() => { onChange(x.id); close(); }}>
              <span className="min-w-0 flex-1"><span className="block text-[12.5px]">{x.name}</span><span className="block truncate text-[11px] text-subtle">{x.description}</span></span>
              {value === x.id && <Icon name="lucide:check" size={14} className="text-accent" />}
            </button>
          ))}
        </div>
      )}
    </Popover>
  );
}

/** Berechtigungsmodus des Chats (Fragen, Bearbeiten, Plan, Auto, Nicht fragen, Vollzugriff) – gilt pro Chat. */
export function ModeButton({ provider, options, onChange, onMore }: { provider: ProviderId; options: ProviderOptions; onChange: (patch: ProviderOptions) => void; onMore?: () => void }) {
  const ids = modesFor(provider);
  if (!ids.length) {
    return null;
  }
  const cur = currentMode(provider, options);
  const meta = MODES.find((m) => m.id === cur)!;
  return (
    <Popover trigger={(open, tg) => (
      <button className={cx('btn btn-ghost !gap-1.5 !px-2', cur === 'full' ? 'text-bad' : 'text-muted', open && '!bg-hover')} onClick={tg} title={t(meta.hint)}>
        <Icon name={meta.icon} size={14} /> <span className="text-[12px]">{t(modeLabel(provider, cur))}</span>
        <Icon name="lucide:chevron-down" size={12} className={cx('text-subtle transition-transform', open && 'rotate-180')} />
      </button>
    )}>
      {(close) => (
        <div className="w-72">
          <div className="px-2.5 pb-1 pt-1.5 text-[10.5px] font-medium uppercase tracking-wide text-subtle">{t('Berechtigungen für diesen Chat')}</div>
          {MODES.filter((m) => ids.includes(m.id)).map((m) => (
            <button key={m.id} className={cx('flex w-full items-start gap-2.5 rounded-lumen-sm px-2.5 py-1.5 text-left transition-colors hover:bg-hover', cur === m.id && 'bg-active')} onClick={() => { onChange(modePatch(provider, m.id)); close(); }}>
              <Icon name={m.icon} size={15} className={cx('mt-0.5 shrink-0', m.id === 'full' ? 'text-bad' : 'text-muted')} />
              <span className="min-w-0 flex-1"><span className="block text-[12.5px]">{t(modeLabel(provider, m.id))}</span><span className="block text-[11px] text-subtle">{t(m.hint)}</span></span>
              {cur === m.id && <Icon name="lucide:check" size={14} className="mt-0.5 shrink-0 text-accent" />}
            </button>
          ))}
          {onMore && (<><div className="my-1 border-t border-edge" /><button className="flex w-full items-center gap-2 rounded-lumen-sm px-2.5 py-1.5 text-left text-[12.5px] text-muted hover:bg-hover hover:text-fg" onClick={() => { onMore(); close(); }}><Icon name="lucide:sliders-horizontal" size={14} /> {t('Weitere CLI-Optionen …')}</button></>)}
        </div>
      )}
    </Popover>
  );
}

export function UltracodeButton({ value, onChange }: { value?: boolean; onChange: (v: boolean) => void }) {
  return (
    <button className={cx('btn btn-ghost !gap-1.5 !px-2 transition-colors', value ? '!bg-accent/15 text-accent' : 'text-muted')} onClick={() => onChange(!value)} title={t('Ultracode: Claude Code orchestriert selbst mehrere Agenten')}>
      <Icon name="lucide:rocket" size={14} /> <span className="text-[12px]">Ultracode</span>
    </button>
  );
}

/** Denktiefe, Geschwindigkeit und Ultracode in einem Regler – nur die Abschnitte, die Anbieter/Modell unterstützen. */
export function TuneButton({ provider, options, onChange }: { provider: ProviderId; options: ProviderOptions; onChange: (patch: ProviderOptions) => void }) {
  const status = useHub((s) => s.statuses[provider]);
  const info = modelChoices(provider, { [provider]: status }).find((m) => m.id === (canonicalModel(provider, options.model) ?? defaultModel(provider, status)));
  const efforts = modelEfforts(provider, info);
  const tiers = info?.speedTiers ?? [];
  const ultra = provider === 'claude';
  if (!efforts.length && !tiers.length && !ultra) {
    return null;
  }
  const tier = tiers.find((x) => x.id === options.speed);
  const parts = [efforts.length ? (options.effort ? t(effortLabel(provider, options.effort)) : t('Auto')) : null, tier?.name, ultra && options.ultracode ? 'Ultracode' : null].filter(Boolean);
  const hot = Boolean(tier) || (ultra && Boolean(options.ultracode));
  const Head = ({ children }: { children: string }) => <div className="px-2.5 pb-1 pt-2 text-[10.5px] font-medium uppercase tracking-wide text-subtle">{children}</div>;
  const Row = ({ active, onClick, children }: { active: boolean; onClick: () => void; children: ReactNode }) => (
    <button className={cx('flex w-full items-center gap-2 rounded-lumen-sm px-2.5 py-1.5 text-left text-[12.5px] transition-colors hover:bg-hover', active && 'bg-active')} onClick={onClick}>
      <span className="min-w-0 flex-1">{children}</span>{active && <Icon name="lucide:check" size={14} className="text-accent" />}
    </button>
  );
  return (
    <Popover trigger={(open, tg) => (
      <button className={cx('btn btn-ghost !gap-1.5 !px-2', hot ? 'text-accent' : 'text-muted', open && '!bg-hover')} onClick={tg} title={t('Denktiefe, Geschwindigkeit & Ultracode')}>
        <Icon name={ultra && options.ultracode ? 'lucide:rocket' : 'lucide:brain'} size={14} /> <span className="max-w-44 truncate text-[12px]">{parts.join(' · ') || t('Auto')}</span>
        <Icon name="lucide:chevron-down" size={12} className={cx('text-subtle transition-transform', open && 'rotate-180')} />
      </button>
    )}>
      {() => (
        <div className="w-64">
          {efforts.length > 0 && (<>
            <Head>{t('Denktiefe')}</Head>
            {[undefined, ...efforts].map((e) => <Row key={e ?? 'auto'} active={options.effort === e} onClick={() => onChange({ effort: e })}>{e ? t(effortLabel(provider, e)) : t('Auto')}</Row>)}
          </>)}
          {tiers.length > 0 && (<>
            {efforts.length > 0 && <div className="my-1 border-t border-edge" />}
            <Head>{t('Geschwindigkeit')}</Head>
            {[{ id: undefined as string | undefined, name: t('Standard') }, ...tiers].map((x) => <Row key={x.id ?? 'std'} active={options.speed === x.id} onClick={() => onChange({ speed: x.id })}>{x.name}</Row>)}
          </>)}
          {ultra && (<>
            <div className="my-1 border-t border-edge" />
            <button className="flex w-full items-center gap-2.5 rounded-lumen-sm px-2.5 py-2 text-left transition-colors hover:bg-hover" onClick={() => onChange({ ultracode: !options.ultracode })}>
              <Icon name="lucide:rocket" size={15} className={options.ultracode ? 'text-accent' : 'text-muted'} />
              <span className="min-w-0 flex-1"><span className="block text-[12.5px]">Ultracode</span><span className="block text-[11px] text-subtle">{t('Ultracode: Claude Code orchestriert selbst mehrere Agenten')}</span></span>
              <span className={cx('relative h-[18px] w-8 shrink-0 rounded-full transition-colors', options.ultracode ? 'bg-accent' : 'bg-edge')}>
                <span className={cx('absolute top-[2px] h-[14px] w-[14px] rounded-full bg-white transition-[left] duration-200', options.ultracode ? 'left-[16px]' : 'left-[2px]')} />
              </span>
            </button>
          </>)}
        </div>
      )}
    </Popover>
  );
}

export type PickPatch = { provider: ProviderId; options: ProviderOptions };
