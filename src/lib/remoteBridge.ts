import {
  DIRECT_MESSAGES,
  MODES,
  PROVIDERS,
  canonicalModel,
  currentMode,
  defaultVisibleModel,
  enabledProviders,
  imageEngineLabel,
  imageEngines,
  isChatModel,
  isModelHidden,
  isTextOnly,
  modeLabel,
  modePatch,
  modelChoices,
  modelEfforts,
  modelLabel,
  modesFor,
  selectModelOptions,
} from '@shared/catalog';
import { chatMode, switchChatMode } from '@shared/chat-modes';
import type {
  RemoteCommand,
  RemoteLimitItem,
  RemoteMessage,
  RemoteProviderOption,
  RemoteSessionDetail,
  RemoteSessionSummary,
  RemoteSnapshot,
} from '@shared/remote';
import type { Block, ChatSession } from '@shared/types';
import { hub } from './api';
import { t } from './i18n';
import { useHub } from './store';
import { currentActivity } from './toolActivity';
import { currentMeters } from './usageMeters';

function activityCaption(session: ChatSession, running: boolean): string | undefined {
  if (!running) {
    return undefined;
  }
  const last = session.messages.at(-1);
  if (!last || last.role !== 'assistant') {
    return t('Arbeitet …');
  }
  const activity = currentActivity(last.blocks);
  if (activity.summary) {
    return activity.summary;
  }
  if (activity.kind === 'thinking') {
    return t('Denkt nach…');
  }
  if (activity.kind === 'responding') {
    return t('Antwortet …');
  }
  return t('Arbeitet …');
}

function projectBlocks(blocks: Block[]): Block[] {
  return blocks.map((block) => {
    if (block.kind !== 'tool') {
      return block;
    }
    // Kompakte Kopie fürs Handy ohne riesige Zwischenobjekte.
    const output = block.output && block.output.length > 2000
      ? `${block.output.slice(0, 2000)}\n…`
      : block.output;
    return { ...block, output };
  });
}

function buildSnapshot(): RemoteSnapshot {
  const state = useHub.getState();
  const { data, statuses, runs, queued, compacting, banners, cliUsage, codexLimits } = state;
  const settings = data.settings;
  const runningSessions = new Set(Object.values(runs).map((route) => route.sessionId));

  const providers: RemoteProviderOption[] = enabledProviders(settings.providerOrder, settings.disabledProviders)
    .filter((id) => statuses[id]?.installed)
    .map((id) => {
      const meta = PROVIDERS[id];
      const models = modelChoices(id, statuses, settings.customModels?.[id], true)
        .filter((entry) => isChatModel(entry.id))
        .filter((entry) => !isModelHidden(id, entry.id, settings.hiddenModels))
        .filter((entry) => Boolean(settings.showOlderModels) || !entry.legacy)
        .map((entry) => ({
          id: entry.id,
          label: modelLabel(entry),
          group: entry.group,
          efforts: modelEfforts(id, entry),
          speedTiers: (entry.speedTiers ?? []).map((tier) => ({ id: tier.id, name: tier.name })),
          image: entry.image,
          imageEngine: entry.imageEngine,
          legacy: entry.legacy,
        }));
      const modes = modesFor(id).map((modeId) => {
        const found = MODES.find((entry) => entry.id === modeId);
        return {
          id: modeId,
          label: t(modeLabel(id, modeId)),
          hint: t(found?.hint ?? ''),
        };
      });
      return {
        id,
        name: meta.name,
        vendor: meta.vendor,
        color: meta.color,
        installed: Boolean(statuses[id]?.installed),
        textOnly: isTextOnly(id),
        supportsDirect: DIRECT_MESSAGES[id],
        supportsUltracode: id === 'claude',
        modes,
        models,
      };
    });

  const visibleSessions = data.sessions
    .filter((session) => !data.hidden.includes(session.cwd))
    .slice()
    .sort((a, b) => Number(Boolean(b.pinned)) - Number(Boolean(a.pinned)) || b.updatedAt - a.updatedAt)
    .slice(0, 80);

  const sessions: RemoteSessionSummary[] = [];
  const details: Record<string, RemoteSessionDetail> = {};

  for (const session of visibleSessions) {
    const running = runningSessions.has(session.id);
    const resolvedModel = canonicalModel(session.provider, session.options.model)
      ?? defaultVisibleModel(session.provider, statuses[session.provider], {
        customModels: settings.customModels?.[session.provider],
        hiddenModels: settings.hiddenModels,
        showOlderModels: settings.showOlderModels,
      });
    const info = resolvedModel
      ? modelChoices(session.provider, statuses, settings.customModels?.[session.provider]).find((m) => m.id === resolvedModel)
      : undefined;
    const displayModel = session.options.imageGen
      ? imageEngineLabel(session.options.imageGen)
      : info
        ? modelLabel(info)
        : (resolvedModel ?? PROVIDERS[session.provider].name);

    sessions.push({
      id: session.id,
      title: session.messages.length === 0 ? t('Neuer Chat') : session.title,
      cwd: session.cwd,
      provider: session.provider,
      model: resolvedModel,
      modelLabel: displayModel,
      imageGen: session.options.imageGen,
      effort: session.options.effort,
      speed: session.options.speed,
      ultracode: session.options.ultracode,
      chatMode: chatMode(session.options),
      permissionMode: currentMode(session.provider, session.options),
      pinned: session.pinned,
      updatedAt: session.updatedAt,
      createdAt: session.createdAt,
      messageCount: session.messages.length,
      running,
      compacting: Boolean(compacting[session.id]),
      queuedCount: queued[session.id]?.length ?? 0,
      activity: activityCaption(session, running),
    });

    const messages: RemoteMessage[] = session.messages.slice(-100).map((message) => ({
      id: message.id,
      role: message.role,
      provider: message.provider,
      model: message.model,
      blocks: projectBlocks(message.blocks),
      createdAt: message.createdAt,
      error: message.error,
      usage: message.usage,
      compaction: message.compaction,
    }));
    details[session.id] = {
      id: session.id,
      messages,
      queued: (queued[session.id] ?? []).map((item) => ({ id: item.id, text: item.text })),
      banner: banners[session.id] ? { kind: banners[session.id].kind, text: banners[session.id].text } : undefined,
    };
  }

  const limits: RemoteLimitItem[] = [];
  for (const provider of ['claude', 'codex', 'antigravity', 'kimi'] as const) {
    const meters = currentMeters(
      provider,
      provider === 'codex' ? undefined : cliUsage[provider],
      codexLimits,
    );
    for (const meter of meters) {
      if (meter.expired) {
        continue;
      }
      limits.push({
        provider,
        label: meter.label,
        percent: Math.round(meter.used),
        kind: 'used',
        reset: meter.reset,
      });
    }
  }

  const projects = [...new Set([...data.projects, ...data.recentProjects])].filter(
    (path) => path && !data.hidden.includes(path),
  );

  return {
    hostName: 'Quorum Desktop',
    updatedAt: Date.now(),
    sessions,
    details,
    providers,
    projects,
    limits,
  };
}

function executeCommand(command: RemoteCommand): void {
  const store = useHub.getState();

  if (command.type === 'new_session') {
    const id = store.newSession(
      {
        cwd: command.cwd ?? store.data.settings.defaultCwd,
        provider: command.provider,
        options: command.chatMode ? { chatMode: command.chatMode } : undefined,
      },
      true,
    );
    location.hash = `#/chat/${id}`;
    return;
  }

  const session = store.data.sessions.find((entry) => entry.id === command.sessionId);
  if (!session) {
    return;
  }

  switch (command.type) {
    case 'send_message': {
      const text = command.text.trim();
      if (!text) {
        return;
      }
      if (text.startsWith('/compact')) {
        void store.compact(session.id, { focus: text.slice('/compact'.length).trim() });
        return;
      }
      void store.submit(session.id, text, { mode: command.mode ?? 'direct' });
      return;
    }
    case 'cancel_run':
      store.cancel(session.id);
      return;
    case 'unqueue':
      store.unqueue(session.id, command.itemId);
      return;
    case 'send_queued_now':
      void store.sendQueuedNow(session.id, command.itemId);
      return;
    case 'set_model': {
      const mode = chatMode(session.options);
      const base = command.provider === session.provider
        ? session.options
        : { ...store.data.settings.providerDefaults[command.provider], chatMode: mode };
      const resolvedId = canonicalModel(command.provider, command.model) ?? command.model;
      const info = modelChoices(command.provider, store.statuses, store.data.settings.customModels?.[command.provider], true)
        .find((entry) => entry.id === resolvedId);
      store.patchSession(session.id, {
        provider: command.provider,
        options: selectModelOptions(base, resolvedId, info, command.imageGen),
      });
      return;
    }
    case 'set_effort':
      store.patchSession(session.id, { options: { ...session.options, effort: command.effort || undefined } });
      return;
    case 'set_speed':
      store.patchSession(session.id, { options: { ...session.options, speed: command.speed || undefined } });
      return;
    case 'set_ultracode':
      store.patchSession(session.id, { options: { ...session.options, ultracode: command.ultracode } });
      return;
    case 'set_permission_mode':
      store.patchSession(session.id, {
        options: { ...session.options, ...modePatch(session.provider, command.mode) },
      });
      return;
    case 'set_chat_mode':
      if (store.isRunning(session.id)) {
        return;
      }
      store.patchSession(session.id, switchChatMode(session, command.chatMode, imageEngines(store.statuses)));
      return;
    case 'set_cwd':
      store.addProject(command.cwd);
      store.patchSession(session.id, { cwd: command.cwd, providerSessions: {} });
      return;
    case 'pin_session':
      store.patchSession(session.id, { pinned: command.pinned });
      return;
    case 'delete_session':
      store.deleteSession(session.id);
      return;
    case 'compact_session':
      void store.compact(session.id, { focus: command.focus });
      return;
    case 'dismiss_banner':
      store.setBanner(session.id, null);
      return;
  }
}

/** Verbindet den Zustand des Hauptfensters mit dem Quorum-Remote-Host (Push von Updates + Ausführen eingehender Befehle). */
export function wireRemoteBridge(): () => void {
  let pushTimer: ReturnType<typeof setTimeout> | undefined;
  let active = true;

  const pushNow = () => {
    pushTimer = undefined;
    if (!active || !useHub.getState().ready || !useHub.getState().data.settings.remote?.enabled) {
      return;
    }
    void hub.isPrimary().then((primary) => {
      if (!primary || !active) {
        return;
      }
      void hub.remotePushState(buildSnapshot()).catch(() => {});
    }).catch(() => {});
  };

  const schedulePush = (delay = 120) => {
    if (pushTimer) {
      return;
    }
    pushTimer = setTimeout(pushNow, delay);
  };

  const unsubStore = useHub.subscribe((state, prev) => {
    if (!state.ready || !state.data.settings.remote?.enabled) {
      return;
    }
    if (
      state.data === prev.data
      && state.runs === prev.runs
      && state.queued === prev.queued
      && state.statuses === prev.statuses
      && state.compacting === prev.compacting
      && state.banners === prev.banners
      && state.cliUsage === prev.cliUsage
      && state.codexLimits === prev.codexLimits
    ) {
      return;
    }
    schedulePush(100);
  });

  const offCommand = hub.onRemoteCommand((command) => {
    void hub.isPrimary().then((primary) => {
      if (!primary || !active) {
        return;
      }
      executeCommand(command);
      schedulePush(30);
    }).catch(() => {});
  });

  const offStatus = hub.onRemoteStatus((status) => {
    if (status.enabled && status.clients.length > 0) {
      schedulePush(50);
    }
  });

  schedulePush(300);

  return () => {
    active = false;
    if (pushTimer) {
      clearTimeout(pushTimer);
    }
    unsubStore();
    offCommand();
    offStatus();
  };
}
