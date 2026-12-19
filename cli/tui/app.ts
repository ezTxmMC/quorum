// Interactive fullscreen animated TUI controller for `quorum --tui`.
import { randomUUID } from 'node:crypto';
import { readdirSync } from 'node:fs';
import { basename } from 'node:path';
import { createSandboxZip } from '../../core/ide/sandbox-zip';
import pkg from '../../package.json';
import { PROVIDERS, isTextOnly, modePatch, modesFor, type ModeId } from '../../shared/catalog';
import {
  buildFollowupGoalPrompt,
  buildInitialGoalPrompt,
  createGoalState,
  DEFAULT_GOAL_MAX_ITERATIONS,
  evaluateGoalTurn,
  formatGoalProgress,
  type GoalState,
  parseGoalSlashArgs,
  parseGoalVerdict,
  runVerifyCommand,
  visibleFollowupGoalMessage,
  visibleInitialGoalMessage,
} from '../../shared/goal';
import { effectiveBinaries } from '../../shared/sandbox';
import type { ChatSession, HubEvent, Message, ProviderId, ProviderOptions, RunRequest } from '../../shared/types';
import { gitDiff, gitStatus } from '../../electron/git';
import { writeInbox } from '../../electron/inbox';
import { providerStatus } from '../../electron/providers/detect';
import { cancelAll, cancelRun, runCli } from '../../electron/providers/runner';
import { load } from '../../electron/store';
import type { CliArgs } from '../args';
import { DARK_PALETTE, LIGHT_PALETTE, ScreenPresenter, type Palette } from './ansi.ts';
import { parseInputChunk, type TuiEvent } from './input.ts';
import {
  renderNodeTui,
  type LiveToolItem,
  type NodeFocus,
  type NodeOverlay,
} from './render.ts';

const PROVIDER_IDS = Object.keys(PROVIDERS) as ProviderId[];
const isProvider = (v: string | undefined): v is ProviderId => Boolean(v) && (PROVIDER_IDS as string[]).includes(v!);

const SLASH_LIST: ReadonlyArray<{ cmd: string; hint: string }> = [
  { cmd: '/goal', hint: 'Zielmodus: arbeitet bis das genaue Ziel erreicht ist' },
  { cmd: '/new', hint: 'Neuen Chat starten' },
  { cmd: '/model', hint: 'Modell / Anbieter wählen (Ctrl+M)' },
  { cmd: '/mode', hint: 'Berechtigungsmodus wechseln' },
  { cmd: '/provider', hint: 'Anbieter wechseln (/provider <id>)' },
  { cmd: '/chats', hint: 'Chats-Seitenleiste umschalten (Ctrl+B)' },
  { cmd: '/git', hint: 'Git & Dateien Panel öffnen (Ctrl+G)' },
  { cmd: '/zip', hint: 'Workspace als ZIP in .quorum-Sandbox exportieren' },
  { cmd: '/theme', hint: 'Dark / Light Theme umschalten' },
  { cmd: '/thinking', hint: 'Gedankengänge auf-/zuklappen' },
  { cmd: '/help', hint: 'Tastenkürzel anzeigen (F1)' },
  { cmd: '/quit', hint: 'Quorum TUI beenden' },
];

interface ActiveChat {
  id: string;
  title: string;
  createdAt: number;
  providerSessions: Partial<Record<ProviderId, string>>;
  messages: Message[];
}

export async function runFullscreenNodeTui(a: CliArgs, setupData: ReturnType<typeof load>): Promise<number> {
  if (!process.stdin.isTTY || !process.stdout.isTTY) {
    process.stderr.write('quorum --tui needs an interactive terminal (use -p for scripts)\n');
    return 2;
  }

  const cwd = a.folder ?? process.cwd();
  const settings = setupData.settings;
  let palette: Palette = (a.theme ?? settings.theme) === 'light' ? LIGHT_PALETTE : DARK_PALETTE;
  let provider: ProviderId = isProvider(a.provider) ? a.provider : settings.defaultProvider;
  let options = buildOptions(provider, a, settings.providerDefaults[provider] ?? {});
  let mode: ModeId = resolveMode(provider, options);

  const loadFolderSessions = (): ChatSession[] =>
    load()
      .sessions.filter((s) => s.cwd === cwd || load().sessions.length <= 20)
      .sort((x, y) => Number(Boolean(y.pinned)) - Number(Boolean(x.pinned)) || y.updatedAt - x.updatedAt);

  let sessions = loadFolderSessions();
  const newBlankChat = (): ActiveChat => ({
    id: randomUUID(),
    title: '',
    createdAt: Date.now(),
    providerSessions: {},
    messages: [],
  });
  let chat: ActiveChat = newBlankChat();

  const adoptSession = (sess: ChatSession): void => {
    chat = {
      id: sess.id,
      title: sess.title,
      createdAt: sess.createdAt,
      providerSessions: { ...sess.providerSessions },
      messages: [...sess.messages],
    };
    provider = sess.provider;
    options = buildOptions(provider, { model: undefined, permission: undefined }, { ...(settings.providerDefaults[provider] ?? {}), ...sess.options });
    mode = resolveMode(provider, options);
  };

  if (a.continueLast && sessions[0]) {
    adoptSession(sessions[0]);
  }

  let focus: NodeFocus = 'composer';
  let overlay: NodeOverlay = null;
  let sidebarOpen = settings.sidebarPinned !== false;
  let sidebarTarget = sidebarOpen ? 28 : 0;
  let sidebarWidth = sidebarTarget;
  let sidebarIndex = 0;
  let sidebarQuery = '';
  let sidebarSearching = false;

  let drawerOpen = false;
  let drawerTarget = 0;
  let drawerWidth = 0;
  let drawerTab: 'files' | 'git' = 'files';
  let drawerFiles: Array<{ name: string; isDir: boolean }> = [];
  let drawerGit: Array<{ status: string; path: string }> = [];
  let drawerDiff = '';

  let input = '';
  let cursor = 0;
  const history: string[] = [];
  let historyIdx: number | null = null;
  let slashIndex = 0;

  let scroll = 0;
  let maxScroll = 0;
  let followBottom = true;
  let showThinking = false;

  let runId: string | null = null;
  let activeGoal: GoalState | null = null;
  let liveThinking = '';
  let liveText = '';
  let liveTools: LiveToolItem[] = [];
  let discoveredModels: Array<{ id: string; label: string }> = [];

  let toast: { text: string; tone: 'ok' | 'info' | 'warn' | 'bad'; until: number } | null = null;
  const setToast = (text: string, tone: 'ok' | 'info' | 'warn' | 'bad' = 'info'): void => {
    toast = { text, tone, until: Date.now() + 3500 };
  };

  const refreshDrawer = (): void => {
    try {
      drawerFiles = readdirSync(cwd, { withFileTypes: true })
        .filter((d) => !d.name.startsWith('.') || d.name === '.gitignore')
        .map((d) => ({ name: d.name, isDir: d.isDirectory() }))
        .sort((x, y) => Number(y.isDir) - Number(x.isDir) || x.name.localeCompare(y.name));
    } catch {
      drawerFiles = [];
    }
    void gitStatus(cwd)
      .then((st) => {
        drawerGit = st.files.map((g) => ({ status: g.status, path: g.path }));
        if (st.files[0]) {
          return gitDiff(cwd, st.files[0].path).then((d) => {
            drawerDiff = d;
          });
        }
        drawerDiff = '';
      })
      .catch(() => {
        drawerGit = [];
        drawerDiff = '';
      });
  };

  const refreshModels = (): void => {
    void providerStatus(provider, effectiveBinaries(settings))
      .then((st) => {
        discoveredModels = st.models.map((m) => ({ id: m.id, label: m.label || m.id }));
      })
      .catch(() => {
        discoveredModels = [];
      });
  };
  refreshDrawer();
  refreshModels();

  const filteredSessions = (): ChatSession[] => {
    const q = sidebarQuery.trim().toLowerCase();
    if (!q) {
      return sessions;
    }
    return sessions.filter(
      (s) => s.title.toLowerCase().includes(q) || s.provider.toLowerCase().includes(q),
    );
  };

  const slashSuggestions = (): ReadonlyArray<{ cmd: string; hint: string }> => {
    if (!input.startsWith('/') || input.includes(' ') || input.includes('\n')) {
      return [];
    }
    const q = input.toLowerCase();
    return SLASH_LIST.filter((item) => item.cmd.startsWith(q));
  };

  const buildPaletteItems = (query: string) => {
    const base = [
      { id: 'cmd:new', group: 'Aktion', label: 'Neuer Chat', shortcut: 'Ctrl+N' },
      { id: 'cmd:model', group: 'Aktion', label: 'Anbieter, Modell & Modus wählen', shortcut: 'Ctrl+M' },
      { id: 'cmd:sidebar', group: 'Ansicht', label: 'Seitenleiste umschalten', shortcut: 'Ctrl+B' },
      { id: 'cmd:drawer', group: 'Ansicht', label: 'Dateien & Git Panel umschalten', shortcut: 'Ctrl+G' },
      { id: 'cmd:thinking', group: 'Ansicht', label: 'Gedankengänge auf-/zuklappen', shortcut: 't' },
      { id: 'cmd:theme', group: 'Design', label: 'Dark / Light Theme umschalten', shortcut: '/theme' },
      { id: 'cmd:help', group: 'Hilfe', label: 'Tastenkürzel anzeigen', shortcut: 'F1' },
      ...sessions.slice(0, 15).map((s) => ({
        id: `chat:${s.id}`,
        group: 'Chat',
        label: `${s.title || 'Neuer Chat'} (${PROVIDERS[s.provider].name})`,
        shortcut: '',
      })),
    ];
    const toks = query.trim().toLowerCase().split(/\s+/).filter(Boolean);
    if (toks.length === 0) {
      return base;
    }
    return base.filter((it) => {
      const hay = `${it.group} ${it.label} ${it.shortcut}`.toLowerCase();
      return toks.every((t) => hay.includes(t));
    });
  };

  const buildPickerItems = (section: number) => {
    if (section === 0) {
      return PROVIDER_IDS.map((pid) => ({
        label: PROVIDERS[pid].name,
        sub: pid,
        colorHex: PROVIDERS[pid].color,
      }));
    }
    if (section === 1) {
      return discoveredModels.length > 0
        ? discoveredModels.map((m) => ({ label: m.label, sub: m.id }))
        : [{ label: 'Standard-Modell', sub: '(automatisch)' }];
    }
    return modesFor(provider).map((mid) => ({
      label: mid,
      sub: `Modus für ${PROVIDERS[provider].name}`,
    }));
  };

  const presenter = new ScreenPresenter();
  let tick = 0;
  let runningLoop = true;

  const paint = (): void => {
    if (toast && Date.now() >= toast.until) {
      toast = null;
    }
    const width = process.stdout.columns || 100;
    const height = process.stdout.rows || 30;
    const palItems = overlay?.kind === 'palette' ? buildPaletteItems(overlay.query) : [];
    const pickItems = overlay?.kind === 'picker' ? buildPickerItems(overlay.section) : [];

    const rendered = renderNodeTui({
      width,
      height,
      tick,
      palette,
      cwd,
      version: pkg.version,
      provider,
      model: options.model,
      mode,
      focus,
      sidebarWidth,
      sidebarIndex,
      sidebarQuery,
      sidebarSearching,
      sessions: filteredSessions(),
      activeChatId: chat.id,
      activeTitle: chat.title,
      messages: chat.messages,
      liveThinking,
      liveText,
      liveTools,
      running: runId !== null,
      showThinking,
      scroll,
      followBottom,
      input,
      cursor,
      slashSuggestions: slashSuggestions(),
      slashIndex,
      drawerWidth,
      drawerTab,
      drawerFiles,
      drawerGit,
      drawerDiff,
      overlay,
      paletteItems: palItems,
      pickerItems: pickItems,
      toast: toast ? { text: toast.text, tone: toast.tone } : null,
    });
    maxScroll = rendered.maxScroll;
    if (followBottom) {
      scroll = maxScroll;
    }
    presenter.present(rendered.rows, width, height, rendered.cursor);
  };

  const startPrompt = (text: string, visibleText?: string): void => {
    if (runId) {
      setToast('Antwort läuft bereits — Esc zum Abbrechen.', 'warn');
      return;
    }
    const activeRun = randomUUID();
    runId = activeRun;
    liveThinking = '';
    liveText = '';
    liveTools = [];
    followBottom = true;

    const sessionId = chat.providerSessions[provider];
    const prior = chat.messages;
    const prompt = !sessionId && prior.length > 0 && !isTextOnly(provider) ? buildPreamble(prior) + text : text;
    const req: RunRequest = {
      runId: activeRun,
      provider,
      prompt,
      cwd,
      options,
      resume: sessionId ? { sessionId } : undefined,
      history: isTextOnly(provider) ? buildHistory(prior) : undefined,
    };

    const displayBody = visibleText ?? text;
    const userMsg: Message = { id: randomUUID(), role: 'user', blocks: [{ kind: 'text', text: displayBody }], createdAt: Date.now() };
    chat.messages.push(userMsg);
    if (!chat.title) {
      chat.title = displayBody.replace(/\s+/g, ' ').trim().slice(0, 56);
    }

    let nextProviderSession = sessionId;
    let turnOk = true;
    let turnError: string | undefined;
    let finalBody = '';
    void runCli(
      req,
      (ev: HubEvent) => {
        if (ev.type === 'session') {
          nextProviderSession = ev.sessionId;
        } else if (ev.type === 'thinking') {
          liveThinking += ev.delta;
        } else if (ev.type === 'text') {
          liveText += ev.delta;
        } else if (ev.type === 'text_full') {
          liveText = ev.text;
        } else if (ev.type === 'tool_start') {
          liveTools.push({
            id: ev.id,
            name: ev.name,
            hint: toolHint(ev.input),
            done: false,
            isError: false,
          });
        } else if (ev.type === 'tool_end') {
          const hit = [...liveTools].reverse().find((t) => t.id === ev.id) ?? liveTools[liveTools.length - 1];
          if (hit) {
            hit.done = true;
            hit.isError = Boolean(ev.isError);
          }
        } else if (ev.type === 'notice' && ev.level !== 'info') {
          setToast(ev.text, 'warn');
        } else if (ev.type === 'done') {
          turnOk = ev.ok;
          turnError = ev.error;
        }
      },
      effectiveBinaries(settings),
    )
      .then((res) => {
        const finalBlocks: Message['blocks'] = [];
        if (liveThinking.trim()) {
          finalBlocks.push({ kind: 'thinking', text: liveThinking });
        }
        finalBody = liveText || res.text;
        if (finalBody) {
          finalBlocks.push({ kind: 'text', text: finalBody });
        }
        const assistantMsg: Message = {
          id: randomUUID(),
          role: 'assistant',
          provider,
          model: options.model,
          blocks: finalBlocks,
          createdAt: Date.now(),
        };
        chat.messages.push(assistantMsg);
        if (nextProviderSession) {
          chat.providerSessions[provider] = nextProviderSession;
        }
        try {
          writeInbox({
            v: 1,
            chat: {
              id: chat.id,
              title: chat.title,
              cwd,
              provider,
              options,
              providerSessions: chat.providerSessions,
              createdAt: chat.createdAt,
            },
            messages: [userMsg, assistantMsg],
          });
        } catch {
          // Optional sync with Desktop
        }
        sessions = loadFolderSessions();
      })
      .catch((err: unknown) => {
        turnOk = false;
        turnError = (err as Error).message;
        setToast(`Fehler: ${turnError}`, 'bad');
      })
      .finally(() => {
        runId = null;
        liveThinking = '';
        liveText = '';
        liveTools = [];
        refreshDrawer();

        if (activeGoal && activeGoal.status === 'active') {
          let verifyOut;
          if (turnOk && parseGoalVerdict(finalBody).kind === 'achieved' && activeGoal.verifyCmd) {
            setToast(`Prüfe Ziel-Befehl \`${activeGoal.verifyCmd}\` …`, 'info');
            paint();
            verifyOut = runVerifyCommand(activeGoal.verifyCmd, cwd);
          }
          const decision = evaluateGoalTurn(activeGoal, finalBody, turnOk, turnError, verifyOut);
          if (decision.kind === 'continue') {
            setToast(`🎯 Ziel · ${formatGoalProgress(activeGoal)}`, 'info');
            paint();
            startPrompt(decision.prompt, decision.visibleMessage);
            return;
          }
          setToast(decision.summary, decision.status === 'achieved' ? 'ok' : decision.status === 'failed' ? 'bad' : 'warn');
        }
        paint();
      });
  };

  const runSlash = (line: string): void => {
    const [cmd, ...rest] = line.slice(1).trim().split(/\s+/);
    const arg = rest.join(' ');
    switch (cmd) {
      case 'quit':
      case 'exit':
      case 'q':
        runningLoop = false;
        return;
      case 'help':
        overlay = { kind: 'help' };
        return;
      case 'new':
        chat = newBlankChat();
        setToast('Neuer Chat gestartet.', 'ok');
        return;
      case 'chats':
        sidebarOpen = !sidebarOpen;
        sidebarTarget = sidebarOpen ? 28 : 0;
        return;
      case 'git':
        drawerOpen = !drawerOpen;
        drawerTarget = drawerOpen ? 36 : 0;
        drawerTab = 'git';
        refreshDrawer();
        return;
      case 'theme':
        palette = palette.dark ? LIGHT_PALETTE : DARK_PALETTE;
        setToast(palette.dark ? 'Theme: Dunkel' : 'Theme: Hell', 'ok');
        return;
      case 'thinking':
        showThinking = !showThinking;
        return;
      case 'provider':
        if (isProvider(arg)) {
          provider = arg;
          options = buildOptions(provider, { model: undefined, permission: undefined }, settings.providerDefaults[provider] ?? {});
          mode = resolveMode(provider, options);
          refreshModels();
          setToast(`Anbieter: ${PROVIDERS[provider].name}`, 'ok');
          return;
        }
        overlay = { kind: 'picker', section: 0, query: '', selected: 0 };
        return;
      case 'model':
        if (arg) {
          options = { ...options, model: arg };
          setToast(`Modell: ${arg}`, 'ok');
          return;
        }
        refreshModels();
        overlay = { kind: 'picker', section: 1, query: '', selected: 0 };
        return;
      case 'mode':
        if ((modesFor(provider) as string[]).includes(arg)) {
          mode = arg as ModeId;
          options = { ...options, ...modePatch(provider, mode) };
          setToast(`Modus: ${mode}`, 'ok');
          return;
        }
        overlay = { kind: 'picker', section: 2, query: '', selected: 0 };
        return;
      case 'zip':
        try {
          const report = createSandboxZip(cwd, arg ? { archiveName: arg } : {});
          const sizeKb = Math.max(1, Math.round(report.compressedBytes / 1024));
          setToast(`Sandbox-ZIP: ${basename(report.outputPath)} (${report.fileCount} Dateien, ${sizeKb} KB)`, 'ok');
        } catch (error) {
          setToast(`Sandbox-ZIP: ${error instanceof Error ? error.message : String(error)}`, 'bad');
        }
        return;
      case 'goal': {
        const parsed = parseGoalSlashArgs(arg);
        if (parsed.kind === 'start') {
          activeGoal = createGoalState(parsed.objective, parsed.verifyCmd, parsed.maxIterations ?? DEFAULT_GOAL_MAX_ITERATIONS);
          setToast(`🎯 Zielmodus gestartet (${formatGoalProgress(activeGoal)})`, 'ok');
          startPrompt(buildInitialGoalPrompt(activeGoal), visibleInitialGoalMessage(activeGoal));
        } else if (parsed.kind === 'stop') {
          if (activeGoal && activeGoal.status === 'active') {
            activeGoal.status = 'stopped';
            activeGoal.lastNote = 'Vom Nutzer gestoppt.';
          }
          if (runId) {
            cancelRun(runId);
          }
          setToast('Zielmodus gestoppt.', 'warn');
        } else if (parsed.kind === 'resume') {
          if (!activeGoal) {
            setToast('Kein Ziel vorhanden.', 'info');
            return;
          }
          if (activeGoal.status === 'max-reached' && activeGoal.maxIterations > 0) {
            activeGoal.maxIterations += 5;
          }
          activeGoal.status = 'active';
          activeGoal.consecutiveErrors = 0;
          activeGoal.iteration += 1;
          setToast(`🎯 Zielmodus fortgesetzt (${formatGoalProgress(activeGoal)})`, 'ok');
          startPrompt(buildFollowupGoalPrompt(activeGoal), visibleFollowupGoalMessage(activeGoal));
        } else if (parsed.kind === 'clear') {
          activeGoal = null;
          setToast('Zielstatus zurückgesetzt.', 'info');
        } else if (parsed.kind === 'status') {
          setToast(
            activeGoal
              ? `🎯 Ziel (${activeGoal.status}, ${formatGoalProgress(activeGoal)}): ${activeGoal.objective}`
              : 'Kein Ziel aktiv.',
            'info',
          );
        } else {
          setToast('Nutzung: /goal [--max N] [--verify "cmd"] <Ziel> | stop | resume | status', 'info');
        }
        return;
      }
      default:
        setToast(`Unbekannter Befehl /${cmd} (/help)`, 'warn');
    }
  };

  const handleOverlayEvent = (ev: Extract<TuiEvent, { kind: 'key' }>): void => {
    if (!overlay) {
      return;
    }
    if (ev.name === 'escape') {
      overlay = null;
      return;
    }
    if (overlay.kind === 'help') {
      return;
    }
    if (overlay.kind === 'palette') {
      const items = buildPaletteItems(overlay.query);
      if (ev.name === 'up' && items.length > 0) {
        overlay.selected = (overlay.selected + items.length - 1) % items.length;
        return;
      }
      if (ev.name === 'down' && items.length > 0) {
        overlay.selected = (overlay.selected + 1) % items.length;
        return;
      }
      if (ev.name === 'backspace') {
        overlay.query = overlay.query.slice(0, -1);
        overlay.selected = 0;
        return;
      }
      if (ev.name === 'enter') {
        const picked = items[overlay.selected];
        overlay = null;
        if (!picked) {
          return;
        }
        if (picked.id.startsWith('chat:')) {
          const hit = sessions.find((s) => s.id === picked.id.slice(5));
          if (hit) {
            adoptSession(hit);
          }
          return;
        }
        if (picked.id === 'cmd:new') {
          chat = newBlankChat();
        } else if (picked.id === 'cmd:model') {
          refreshModels();
          overlay = { kind: 'picker', section: 0, query: '', selected: 0 };
        } else if (picked.id === 'cmd:sidebar') {
          sidebarOpen = !sidebarOpen;
          sidebarTarget = sidebarOpen ? 28 : 0;
        } else if (picked.id === 'cmd:drawer') {
          drawerOpen = !drawerOpen;
          drawerTarget = drawerOpen ? 36 : 0;
          refreshDrawer();
        } else if (picked.id === 'cmd:thinking') {
          showThinking = !showThinking;
        } else if (picked.id === 'cmd:theme') {
          palette = palette.dark ? LIGHT_PALETTE : DARK_PALETTE;
        } else if (picked.id === 'cmd:help') {
          overlay = { kind: 'help' };
        }
        return;
      }
      if (ev.char && !ev.ctrl && !ev.alt) {
        overlay.query += ev.char;
        overlay.selected = 0;
      }
      return;
    }

    if (overlay.kind === 'picker') {
      const items = buildPickerItems(overlay.section);
      if (ev.name === 'tab') {
        overlay.section = (overlay.section + (ev.shift ? 2 : 1)) % 3;
        overlay.selected = 0;
        return;
      }
      if (ev.name === 'up' && items.length > 0) {
        overlay.selected = (overlay.selected + items.length - 1) % items.length;
        return;
      }
      if (ev.name === 'down' && items.length > 0) {
        overlay.selected = (overlay.selected + 1) % items.length;
        return;
      }
      if (ev.name === 'enter') {
        if (overlay.section === 0) {
          const pid = PROVIDER_IDS[overlay.selected];
          if (pid) {
            provider = pid;
            options = buildOptions(provider, { model: undefined, permission: undefined }, settings.providerDefaults[provider] ?? {});
            mode = resolveMode(provider, options);
            refreshModels();
            setToast(`Anbieter: ${PROVIDERS[pid].name}`, 'ok');
          }
        } else if (overlay.section === 1) {
          const chosen = discoveredModels[overlay.selected];
          options = { ...options, model: chosen?.id };
          setToast(`Modell: ${chosen?.label ?? 'Standard'}`, 'ok');
        } else {
          const modes = modesFor(provider);
          const chosen = modes[overlay.selected];
          if (chosen) {
            mode = chosen;
            options = { ...options, ...modePatch(provider, mode) };
            setToast(`Modus: ${mode}`, 'ok');
          }
        }
        overlay = null;
      }
    }
  };

  const handleEvent = (ev: TuiEvent): void => {
    if (ev.kind === 'paste') {
      if (focus === 'composer' && !overlay) {
        input = input.slice(0, cursor) + ev.text + input.slice(cursor);
        cursor += ev.text.length;
      }
      return;
    }

    if (ev.kind === 'mouse') {
      if (ev.action === 'wheel_up') {
        followBottom = false;
        scroll = Math.max(0, scroll - 3);
      } else if (ev.action === 'wheel_down') {
        scroll = Math.min(maxScroll, scroll + 3);
        if (scroll >= maxScroll) {
          followBottom = true;
        }
      } else if (ev.action === 'down' && !overlay) {
        const sideW = sidebarWidth >= 14 ? Math.round(sidebarWidth) : 0;
        const drawW = drawerWidth >= 18 ? Math.round(drawerWidth) : 0;
        const totalW = process.stdout.columns || 100;
        if (sideW > 0 && ev.x < sideW) {
          focus = 'sidebar';
          const list = filteredSessions();
          const row = ev.y - 4;
          if (row >= 0 && row < list.length) {
            sidebarIndex = row;
            adoptSession(list[row]);
            focus = 'composer';
          }
        } else if (drawW > 0 && ev.x >= totalW - drawW) {
          focus = 'drawer';
        } else {
          focus = ev.y >= (process.stdout.rows || 30) - 6 ? 'composer' : 'chat';
        }
      }
      return;
    }

    if (overlay) {
      handleOverlayEvent(ev);
      return;
    }

    if (ev.ctrl) {
      if (ev.name === 'q' || ev.name === 'd') {
        runningLoop = false;
        return;
      }
      if (ev.name === 'c') {
        if (runId) {
          cancelRun(runId);
          setToast('Antwort abgebrochen.', 'warn');
        } else {
          runningLoop = false;
        }
        return;
      }
      if (ev.name === 'k') {
        overlay = { kind: 'palette', query: '', selected: 0 };
        return;
      }
      if (ev.name === 'm') {
        refreshModels();
        overlay = { kind: 'picker', section: 0, query: '', selected: 0 };
        return;
      }
      if (ev.name === 'b') {
        sidebarOpen = !sidebarOpen;
        sidebarTarget = sidebarOpen ? 28 : 0;
        return;
      }
      if (ev.name === 'g') {
        drawerOpen = !drawerOpen;
        drawerTarget = drawerOpen ? 36 : 0;
        if (drawerOpen) {
          refreshDrawer();
        }
        return;
      }
      if (ev.name === 'n') {
        chat = newBlankChat();
        focus = 'composer';
        setToast('Neuer Chat gestartet.', 'ok');
        return;
      }
    }

    if (ev.name === 'f1') {
      overlay = { kind: 'help' };
      return;
    }
    if (ev.name === 'f2') {
      refreshModels();
      overlay = { kind: 'picker', section: 0, query: '', selected: 0 };
      return;
    }
    if (ev.name === 'escape') {
      if (sidebarSearching) {
        sidebarSearching = false;
        sidebarQuery = '';
        return;
      }
      if (runId) {
        if (activeGoal && activeGoal.status === 'active') {
          activeGoal.status = 'stopped';
          activeGoal.lastNote = 'Vom Nutzer gestoppt.';
        }
        cancelRun(runId);
        setToast('Antwort abgebrochen.', 'warn');
        return;
      }
      focus = 'composer';
      return;
    }

    const suggestions = slashSuggestions();
    if (ev.name === 'tab' && suggestions.length === 0) {
      const ring: NodeFocus[] = [];
      if (sidebarOpen) {
        ring.push('sidebar');
      }
      ring.push('chat', 'composer');
      if (drawerOpen) {
        ring.push('drawer');
      }
      const pos = Math.max(0, ring.indexOf(focus));
      focus = ring[(pos + (ev.shift ? ring.length - 1 : 1)) % ring.length];
      return;
    }

    if (focus === 'sidebar') {
      const list = filteredSessions();
      if (sidebarSearching) {
        if (ev.name === 'enter') {
          sidebarSearching = false;
        } else if (ev.name === 'backspace') {
          sidebarQuery = sidebarQuery.slice(0, -1);
          sidebarIndex = 0;
        } else if (ev.char && !ev.ctrl) {
          sidebarQuery += ev.char;
          sidebarIndex = 0;
        }
        return;
      }
      if (ev.name === '/') {
        sidebarSearching = true;
      } else if (ev.name === 'up' || ev.name === 'k') {
        sidebarIndex = Math.max(0, sidebarIndex - 1);
      } else if (ev.name === 'down' || ev.name === 'j') {
        sidebarIndex = Math.min(Math.max(0, list.length - 1), sidebarIndex + 1);
      } else if (ev.name === 'enter' && list[sidebarIndex]) {
        adoptSession(list[sidebarIndex]);
        focus = 'composer';
        setToast(`Chat geladen: ${chat.title || 'Unbenannt'}`, 'ok');
      }
      return;
    }

    if (focus === 'drawer') {
      if (ev.name === '1') {
        drawerTab = 'files';
      } else if (ev.name === '2') {
        drawerTab = 'git';
        refreshDrawer();
      } else if (ev.name === 'r') {
        refreshDrawer();
      }
      return;
    }

    if (focus === 'chat') {
      if (ev.name === 'up' || ev.name === 'k') {
        followBottom = false;
        scroll = Math.max(0, scroll - 2);
      } else if (ev.name === 'down' || ev.name === 'j') {
        scroll = Math.min(maxScroll, scroll + 2);
        if (scroll >= maxScroll) {
          followBottom = true;
        }
      } else if (ev.name === 'pageup') {
        followBottom = false;
        scroll = Math.max(0, scroll - 12);
      } else if (ev.name === 'pagedown') {
        scroll = Math.min(maxScroll, scroll + 12);
        if (scroll >= maxScroll) {
          followBottom = true;
        }
      } else if (ev.name === 'end') {
        scroll = maxScroll;
        followBottom = true;
      } else if (ev.name === 't') {
        showThinking = !showThinking;
      } else if (ev.name === 'enter' || ev.name === 'i') {
        focus = 'composer';
      }
      return;
    }

    // Composer input handling
    if (suggestions.length > 0) {
      if (ev.name === 'up') {
        slashIndex = (slashIndex + suggestions.length - 1) % suggestions.length;
        return;
      }
      if (ev.name === 'down') {
        slashIndex = (slashIndex + 1) % suggestions.length;
        return;
      }
      if (ev.name === 'tab') {
        const pick = suggestions[slashIndex];
        if (pick) {
          input = `${pick.cmd} `;
          cursor = input.length;
          slashIndex = 0;
        }
        return;
      }
    }

    if (ev.name === 'enter' && (ev.alt || ev.shift)) {
      input = `${input.slice(0, cursor)}\n${input.slice(cursor)}`;
      cursor += 1;
      return;
    }
    if (ev.ctrl && ev.name === 'j') {
      input = `${input.slice(0, cursor)}\n${input.slice(cursor)}`;
      cursor += 1;
      return;
    }
    if (ev.name === 'enter') {
      const trimmed = input.trim();
      if (!trimmed) {
        return;
      }
      history.push(trimmed);
      historyIdx = null;
      input = '';
      cursor = 0;
      slashIndex = 0;
      if (trimmed.startsWith('/')) {
        runSlash(trimmed);
        return;
      }
      startPrompt(trimmed);
      return;
    }
    if (ev.name === 'backspace') {
      if (cursor > 0) {
        input = input.slice(0, cursor - 1) + input.slice(cursor);
        cursor -= 1;
      }
      return;
    }
    if (ev.name === 'delete') {
      if (cursor < input.length) {
        input = input.slice(0, cursor) + input.slice(cursor + 1);
      }
      return;
    }
    if (ev.name === 'left') {
      cursor = Math.max(0, cursor - 1);
      return;
    }
    if (ev.name === 'right') {
      cursor = Math.min(input.length, cursor + 1);
      return;
    }
    if (ev.name === 'home') {
      cursor = 0;
      return;
    }
    if (ev.name === 'end') {
      cursor = input.length;
      return;
    }
    if (ev.name === 'up' && history.length > 0) {
      historyIdx = historyIdx === null ? history.length - 1 : Math.max(0, historyIdx - 1);
      input = history[historyIdx];
      cursor = input.length;
      return;
    }
    if (ev.name === 'down' && historyIdx !== null) {
      if (historyIdx + 1 >= history.length) {
        historyIdx = null;
        input = '';
      } else {
        historyIdx += 1;
        input = history[historyIdx];
      }
      cursor = input.length;
      return;
    }
    if (ev.name === 'pageup') {
      followBottom = false;
      scroll = Math.max(0, scroll - 12);
      return;
    }
    if (ev.name === 'pagedown') {
      scroll = Math.min(maxScroll, scroll + 12);
      if (scroll >= maxScroll) {
        followBottom = true;
      }
      return;
    }
    if (ev.char && !ev.ctrl && !ev.alt) {
      input = input.slice(0, cursor) + ev.char + input.slice(cursor);
      cursor += ev.char.length;
      slashIndex = 0;
    }
  };

  presenter.enter();
  process.stdin.setRawMode(true);
  process.stdin.resume();
  process.stdin.setEncoding('utf8');

  const cleanup = (): void => {
    cancelAll();
    try {
      process.stdin.setRawMode(false);
    } catch {
      // TTY already closed
    }
    process.stdin.pause();
    presenter.leave();
  };

  const onSigTerm = (): void => {
    runningLoop = false;
  };
  const onResize = (): void => paint();
  const onData = (chunk: string): void => {
    for (const ev of parseInputChunk(chunk)) {
      handleEvent(ev);
    }
    if (runningLoop) {
      paint();
    }
  };

  process.on('SIGTERM', onSigTerm);
  process.stdout.on('resize', onResize);
  process.stdin.on('data', onData);

  try {
    paint();
    await new Promise<void>((resolve) => {
      const timer = setInterval(() => {
        if (!runningLoop) {
          clearInterval(timer);
          resolve();
          return;
        }
        tick += 1;
        const step = 0.34;
        const sideDelta = sidebarTarget - sidebarWidth;
        sidebarWidth = Math.abs(sideDelta) < 0.4 ? sidebarTarget : sidebarWidth + sideDelta * step;
        const drawDelta = drawerTarget - drawerWidth;
        drawerWidth = Math.abs(drawDelta) < 0.4 ? drawerTarget : drawerWidth + drawDelta * step;

        const animating =
          Math.abs(sidebarTarget - sidebarWidth) > 0.1 ||
          Math.abs(drawerTarget - drawerWidth) > 0.1 ||
          runId !== null ||
          chat.messages.length === 0 ||
          toast !== null;
        if (animating) {
          paint();
        }
      }, 45);
    });
  } finally {
    process.off('SIGTERM', onSigTerm);
    process.stdout.off('resize', onResize);
    process.stdin.off('data', onData);
    cleanup();
  }

  return 0;
}

function buildOptions(
  provider: ProviderId,
  args: Pick<CliArgs, 'model' | 'permission'>,
  defaults: ProviderOptions,
): ProviderOptions {
  let opts: ProviderOptions = {
    ...defaults,
    chatMode: isTextOnly(provider) ? 'text' : 'coding',
  };
  if (args.model) {
    opts.model = args.model;
  }
  const mode = args.permission;
  if (mode && (modesFor(provider) as string[]).includes(mode)) {
    opts = { ...opts, ...modePatch(provider, mode as ModeId) };
  } else if (mode) {
    opts.permission = mode;
  }
  return opts;
}

function resolveMode(provider: ProviderId, opts: ProviderOptions): ModeId {
  const allowed = modesFor(provider);
  if (opts.permission && (allowed as string[]).includes(opts.permission)) {
    return opts.permission as ModeId;
  }
  return allowed[0] ?? 'ask';
}

function textOf(m: Message): string {
  return m.blocks
    .filter((b) => b.kind === 'text')
    .map((b) => (b as { text: string }).text)
    .join('\n')
    .trim();
}

function buildHistory(msgs: Message[]): Array<{ role: 'user' | 'assistant'; content: string }> {
  return msgs
    .slice(-40)
    .filter((m) => m.role !== 'system' && textOf(m))
    .map((m) => ({ role: m.role === 'assistant' ? 'assistant' : 'user', content: textOf(m) }));
}

function buildPreamble(msgs: Message[]): string {
  const lines = msgs
    .slice(-12)
    .filter((m) => m.role !== 'system' && textOf(m))
    .map((m) => {
      const t = textOf(m);
      return `${m.role === 'user' ? 'Nutzer' : `Assistent (${m.provider ?? '?'})`}: ${t.length > 1800 ? `${t.slice(0, 1800)}…` : t}`;
    });
  if (lines.length === 0) {
    return '';
  }
  return `[Bisheriger Gesprächsverlauf:]\n${lines.join('\n\n')}\n\n[Aktuelle Nachricht:]\n`;
}

function toolHint(input: unknown): string {
  if (!input || typeof input !== 'object') {
    return '';
  }
  const rec = input as Record<string, unknown>;
  const val = rec.command ?? rec.file_path ?? rec.path ?? rec.pattern ?? rec.url;
  if (typeof val !== 'string') {
    return '';
  }
  return `  ${val.length > 70 ? `${val.slice(0, 67)}…` : val}`;
}
