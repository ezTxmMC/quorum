import { ProcessStatus } from '@/components/workbench/ProcessStatus';
import { lazy, Suspense } from 'react';
import { setLang, t } from '@/lib/i18n';
import { useCallback, useEffect, useRef, useState } from 'react';
import { Navigate, Outlet, RouterProvider, createHashRouter, useLocation, useParams, useSearchParams } from 'react-router-dom';
import { Dock, PanelBody } from '@/components/Dock';
import { IdeSidebar, ThreeDSidebar } from '@/components/ModeSidebars';
import { Sidebar } from '@/components/Sidebar';
import { TopBar } from '@/components/TopBar';
import { ChatTabs } from '@/components/ChatTabs';
import { ErrorBoundary } from '@/components/ErrorBoundary';
import { cx } from '@/components/ui';
import type { PanelId } from '@shared/types';
import { hub } from '@/lib/api';
import { wireRemoteBridge } from '@/lib/remoteBridge';
import { useHub, wireEvents, wirePersistence } from '@/lib/store';
import { ChatPage } from '@/routes/Chat';
import { RemotePairBanner } from '@/components/RemoteSettings';
import { SettingsModal } from '@/components/SettingsModal';

const PlanWorkspace = lazy(() => import('@/routes/plan/PlanWorkspace').then((module) => ({ default: module.PlanWorkspace })));
const MultiBuilder = lazy(() => import('@/routes/MultiBuilder').then((module) => ({ default: module.MultiBuilder })));
const MultiRunPage = lazy(() => import('@/routes/MultiRun').then((module) => ({ default: module.MultiRunPage })));
const ToolsPage = lazy(() => import('@/routes/Tools').then((module) => ({ default: module.ToolsPage })));
const ModelsPage = lazy(() => import('@/routes/Models').then((module) => ({ default: module.ModelsPage })));
const WorkflowsPage = lazy(() => import('@/routes/Workflows').then((module) => ({ default: module.WorkflowsPage })));
const ThreeDPage = lazy(() => import('@/routes/ThreeD').then((module) => ({ default: module.ThreeDPage })));
const RemotePage = lazy(() => import('@/routes/Remote').then((module) => ({ default: module.RemotePage })));
const QuickPage = lazy(() => import('@/routes/Quick').then((module) => ({ default: module.QuickPage })));

function RouteFallback() {
  return <div className="p-4 text-[12.5px] text-muted">{t('Ansicht wird geladen …')}</div>;
}


/** Startseite: öffnet immer einen neuen Chat (ein vorhandener leerer Chat wird wiederverwendet, es entstehen keine Duplikate). */
function Home() {
  const [id, setId] = useState<string | null>(null);
  useEffect(() => { setId(useHub.getState().newSession()); }, []);
  return id ? <Navigate to={`/chat/${id}`} replace /> : null;
}

const isQuick = location.hash.startsWith('#/quick');

const SIDEBAR_WIDTH = 272;
const SIDEBAR_MIN_WIDTH = 220;
const SIDEBAR_MAX_WIDTH = 520;

/** Hält die Seitenleiste bedienbar und lässt dem Hauptbereich mindestens die halbe Fensterbreite. */
function clampSidebarWidth(width: number): number {
  const max = Math.max(SIDEBAR_MIN_WIDTH, Math.min(SIDEBAR_MAX_WIDTH, window.innerWidth * 0.5));
  return Math.round(Math.max(SIDEBAR_MIN_WIDTH, Math.min(max, width)));
}
/** Abstand zwischen den Inseln der Arbeitsfläche (entspricht Tailwind `gap-2`). */
const ISLAND_GAP = 8;

export default function App() {
  const init = useHub((s) => s.init);
  const ready = useHub((s) => s.ready);
  const theme = useHub((s) => s.data.settings.theme);
  const accent = useHub((s) => s.data.settings.accent);
  const language = useHub((s) => s.data.settings.language);
  setLang(language);

  useEffect(() => {
    void init().catch((error) => {
      const target = document.getElementById('root');
      if (target) target.textContent = 'Quorum konnte das Profil nicht öffnen. ' + String(error);
    });
    const a = wireEvents();
    const b = isQuick ? () => {} : wirePersistence();
    const d = isQuick ? () => {} : wireRemoteBridge();
    // Änderungen aus anderen Fenstern übernehmen
    const c = hub.onSync((data) => useHub.getState().applyRemote(data));
    return () => { a(); b(); c(); d(); };
  }, [init]);

  // Neue CLI-Sessions automatisch importieren – nur im Hauptfenster (sonst Duplikate).
  useEffect(() => {
    if (!ready || isQuick) return;
    const run = () => void hub.isPrimary().then((p) => { if (p) void useHub.getState().autoImport(); });
    const first = setTimeout(run, 1500);
    const iv = setInterval(run, 60000);
    window.addEventListener('focus', run);
    return () => { clearTimeout(first); clearInterval(iv); window.removeEventListener('focus', run); };
  }, [ready]);

  // Limits (/usage) von Claude Code und Antigravity automatisch und unsichtbar im Hintergrund aktualisieren – nur im Hauptfenster.
  useEffect(() => {
    if (!ready || isQuick) return;
    let alive = true;
    const run = () => void hub.isPrimary().then((p) => { if (p && alive) void useHub.getState().refreshCliUsage(); });
    const first = setTimeout(run, 6000);
    const iv = setInterval(run, 10 * 60 * 1000);
    return () => { alive = false; clearTimeout(first); clearInterval(iv); };
  }, [ready]);

  // Schnell-Prompt aus dem Tray-Fenster: neuen Chat anlegen, senden und öffnen.
  useEffect(() => {
    if (!ready || isQuick) return;
    const take = async () => {
      const q = await hub.quickTake();
      if (!q) return;
      const st = useHub.getState();
      const id = st.newSession({ provider: q.provider, cwd: q.cwd, options: q.options }, true);
      st.send(id, q.prompt);
      location.hash = `#/chat/${id}`;
    };
    void take();
    const a = hub.onQuickWake(() => void take());
    const b = hub.onOpenChat((id) => { location.hash = `#/chat/${id}`; });
    // quorum <Ordner>: neuer (bzw. leerer) Chat im Ordner.
    const openFolder = (folder: string) => {
      const st = useHub.getState();
      st.addProject(folder); st.touchProject(folder);
      const id = st.newSession({ cwd: folder });
      location.hash = `#/chat/${id}`;
    };
    void hub.launchTake().then((f) => { if (f) openFolder(f); });
    const d = hub.onOpenFolder(openFolder);
    return () => { a(); b(); d(); };
  }, [ready]);

  // Tastenkürzel: Strg+N neues Fenster, Strg+B Seitenleiste, Strg+` Terminal
  useEffect(() => {
    if (isQuick) return;
    const k = (e: KeyboardEvent) => {
      if (!(e.ctrlKey || e.metaKey) || e.altKey) return;
      const st = useHub.getState();
      const key = e.key.toLowerCase();
      if (key === 'n' && !e.shiftKey) { e.preventDefault(); void hub.newWindow(); }
      else if (key === 'b' && !e.shiftKey) { e.preventDefault(); st.setSettings({ sidebarPinned: !st.data.settings.sidebarPinned }); }
      else if (e.key === '`' || e.code === 'Backquote') {
        const match = /^#\/chat\/([^/?#]+)/.exec(location.hash);
        if (match?.[1]) {
          e.preventDefault();
          st.toggleChatTerminal(match[1]);
        }
      }
    };
    window.addEventListener('keydown', k);
    return () => window.removeEventListener('keydown', k);
  }, []);

  useEffect(() => {
    document.documentElement.dataset.theme = theme;
    document.documentElement.style.setProperty('--c-accent', accent);
    const cs = getComputedStyle(document.documentElement);
    void hub.setWindowTheme(cs.getPropertyValue('--c-bg').trim());
  }, [theme, accent]);

  if (!ready) {
    return (
      <div className="flex h-full items-center justify-center bg-bg text-[13px] text-muted">
        {t('Lade Quorum …')}
      </div>
    );
  }
  return (
    <ErrorBoundary resetKey={language}>
      <RouterProvider key={language} router={router} />
    </ErrorBoundary>
  );
}

function Shell() {
  const pinned = useHub((s) => s.data.settings.sidebarPinned);
  const [winState, setWinState] = useState({ maximized: false, fullscreen: false });
  const [hoverOpen, setHoverOpen] = useState(false);
  const storedWidth = useHub((s) => s.data.settings.sidebarWidth);
  // Während des Ziehens gilt die lokale Breite; gespeichert wird erst beim Loslassen, damit nicht jede Bewegung das Profil schreibt.
  const [dragWidth, setDragWidth] = useState<number | null>(null);
  const sidebarWidth = clampSidebarWidth(dragWidth ?? storedWidth ?? SIDEBAR_WIDTH);
  const openTimer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const closeTimer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const insideWindow = useRef(true);
  const setSettings = useHub.getState().setSettings;
  const location = useLocation();
  const isThreeD = location.pathname.startsWith('/3d');
  const isIde = location.pathname.startsWith('/plan');
  const roundedFrame = Boolean(window.__TAURI__) && !winState.maximized && !winState.fullscreen;

  const clearTimers = useCallback(() => {
    clearTimeout(openTimer.current);
    clearTimeout(closeTimer.current);
  }, []);

  const cancelAndClose = useCallback(() => {
    clearTimers();
    setHoverOpen(false);
  }, [clearTimers]);

  const scheduleOpen = useCallback((delay = 240) => {
    if (pinned || !insideWindow.current || !document.hasFocus()) {
      return;
    }
    clearTimeout(closeTimer.current);
    if (hoverOpen) {
      return;
    }
    clearTimeout(openTimer.current);
    openTimer.current = setTimeout(() => {
      if (insideWindow.current && document.hasFocus()) {
        setHoverOpen(true);
      }
    }, delay);
  }, [pinned, hoverOpen]);

  const keepOpen = useCallback(() => {
    clearTimeout(closeTimer.current);
  }, []);

  const scheduleClose = useCallback((delay = 180) => {
    clearTimeout(openTimer.current);
    clearTimeout(closeTimer.current);
    closeTimer.current = setTimeout(() => setHoverOpen(false), delay);
  }, []);

  useEffect(() => {
    void hub.winState().then(setWinState);
    return hub.onWinState(setWinState);
  }, []);

  useEffect(() => {
    const onWindowEnter = () => { insideWindow.current = true; };
    const onWindowLeave = () => {
      insideWindow.current = false;
      cancelAndClose();
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape' && hoverOpen) {
        cancelAndClose();
      }
    };
    document.addEventListener('mouseenter', onWindowEnter);
    document.addEventListener('mouseleave', onWindowLeave);
    window.addEventListener('blur', onWindowLeave);
    window.addEventListener('keydown', onKeyDown);
    return () => {
      document.removeEventListener('mouseenter', onWindowEnter);
      document.removeEventListener('mouseleave', onWindowLeave);
      window.removeEventListener('blur', onWindowLeave);
      window.removeEventListener('keydown', onKeyDown);
    };
  }, [cancelAndClose, hoverOpen]);

  useEffect(() => { cancelAndClose(); }, [location.pathname, pinned, cancelAndClose]);
  useEffect(() => () => clearTimers(), [clearTimers]);

  const startSidebarResize = (event: React.PointerEvent) => {
    event.preventDefault();
    const startX = event.clientX;
    const startWidth = sidebarWidth;
    let latest = startWidth;
    const onMove = (moveEvent: PointerEvent) => {
      latest = clampSidebarWidth(startWidth + moveEvent.clientX - startX);
      setDragWidth(latest);
    };
    const onUp = () => {
      window.removeEventListener('pointermove', onMove);
      window.removeEventListener('pointerup', onUp);
      document.body.style.cursor = '';
      document.body.style.userSelect = '';
      setDragWidth(null);
      if (latest !== startWidth) {
        setSettings({ sidebarWidth: latest });
      }
    };
    document.body.style.cursor = 'col-resize';
    document.body.style.userSelect = 'none';
    window.addEventListener('pointermove', onMove);
    window.addEventListener('pointerup', onUp);
  };

  const toggleSidebar = () => {
    cancelAndClose();
    setSettings({ sidebarPinned: !pinned });
  };

  const renderSidebar = (props?: { pinned?: boolean; onClose?: () => void }) => {
    if (isThreeD) {
      return <ThreeDSidebar {...props} />;
    }
    if (isIde) {
      return <IdeSidebar {...props} />;
    }
    return <Sidebar {...props} />;
  };

  return (
    <div className={cx('flex h-full flex-col overflow-hidden bg-base', roundedFrame && 'rounded-[14px] border border-edge-strong/80 shadow-2xl')}>
      <TopBar
        hover={{
          open: hoverOpen,
          enter: () => scheduleOpen(180),
          leave: () => scheduleClose(180),
        }}
        sidebarVisible={pinned}
        onToggleSidebar={toggleSidebar}
      />
      <div className="relative flex min-h-0 flex-1 overflow-hidden px-2 pb-1.5">
        {/* Angeheftete Seitenleiste */}
        <div
          className="relative shrink-0 overflow-hidden"
          inert={!pinned}
          style={{
            width: pinned ? sidebarWidth + ISLAND_GAP : 0,
            transition: dragWidth === null ? 'width 220ms cubic-bezier(0.16, 1, 0.3, 1)' : 'none',
          }}
        >
          <div
            className="h-full pr-2"
            style={{
              width: sidebarWidth + ISLAND_GAP,
              transform: pinned ? 'none' : 'translateX(-100%)',
              opacity: pinned ? 1 : 0,
              transition: 'transform 220ms cubic-bezier(0.16, 1, 0.3, 1), opacity 180ms ease',
            }}
          >
            <div className="island h-full">{renderSidebar({ pinned })}</div>
          </div>
          {/* Ziehgriff im Spalt zwischen Seitenleiste und Hauptbereich; Doppelklick stellt die Standardbreite wieder her. */}
          <div
            role="separator"
            aria-orientation="vertical"
            title={t('Breite ziehen – Doppelklick setzt zurück')}
            className="group absolute bottom-3 right-0 top-3 z-10 flex w-2 cursor-col-resize justify-center"
            onPointerDown={startSidebarResize}
            onDoubleClick={() => setSettings({ sidebarWidth: undefined })}
          >
            <span className={cx('h-full w-0.5 rounded-full bg-accent transition-opacity duration-150', dragWidth === null ? 'opacity-0 group-hover:opacity-60' : 'opacity-90')} />
          </div>
        </div>

        {/* Präzise linke Hover-Zone: bricht sofort ab, wenn der Cursor nach links aus dem Fenster wandert */}
        {!pinned && !hoverOpen && (
          <div
            className="absolute bottom-0 left-0 top-0 z-20 w-2"
            onPointerEnter={(event) => {
              insideWindow.current = true;
              if (event.clientX <= 2 && event.movementX < -1) {
                return;
              }
              scheduleOpen(260);
            }}
            onPointerMove={(event) => {
              if (event.clientX <= 2 && event.movementX < -1) {
                clearTimeout(openTimer.current);
              }
            }}
            onPointerLeave={() => clearTimeout(openTimer.current)}
          />
        )}

        {/* Sanfter Backdrop beim schwebenden Drawer: Blur erst anwenden, wenn der Drawer wirklich offen ist. */}
        {!pinned && (
          <div
            className={cx(
              'absolute inset-0 z-30 bg-black/30 transition-opacity duration-200',
              hoverOpen ? 'pointer-events-auto opacity-100 backdrop-blur-[1.5px]' : 'pointer-events-none opacity-0',
            )}
            onMouseDown={cancelAndClose}
          />
        )}

        {/* Schwebende Seitenleiste (Hover-Drawer) */}
        {!pinned && (
          <div
            className={cx(
              'island absolute bottom-2 left-2 top-0 z-40 flex transition-all duration-200 ease-[cubic-bezier(0.16,1,0.3,1)]',
              hoverOpen ? 'pointer-events-auto translate-x-0 opacity-100' : 'pointer-events-none -translate-x-full opacity-0',
            )}
            style={{
              width: sidebarWidth,
              boxShadow: hoverOpen
                ? '0 18px 44px -10px rgba(0, 0, 0, 0.6)'
                : 'none',
            }}
            inert={!hoverOpen}
            onPointerEnter={keepOpen}
            onPointerLeave={(event) => {
              if (event.clientX <= 0) {
                cancelAndClose();
                return;
              }
              scheduleClose(180);
            }}
          >
            {renderSidebar({
              pinned: false,
              onClose: cancelAndClose,
            })}
          </div>
        )}

        <SettingsModal />
        <Dock><main className="page-root island absolute inset-0 flex min-w-0 flex-col"><ChatTabs /><div className="flex min-h-0 flex-1 flex-col"><ErrorBoundary resetKey={location.pathname}><Outlet /></ErrorBoundary></div></main></Dock>
      </div>
      <ProcessStatus />
      <RemotePairBanner />
    </div>
  );
}

function PopoutPage() {
  const { panel = 'terminal' } = useParams();
  const [sp] = useSearchParams();
  return (
    <div className="flex h-full flex-col">
      <TopBar minimal />
      <div className="min-h-0 flex-1 bg-surface"><PanelBody id={panel as PanelId} cwd={sp.get('cwd') ?? ''} popout /></div>
    </div>
  );
}

const router = createHashRouter([
  {
    element: <Shell />,
    children: [
      { path: '/', element: <Home /> },
      { path: '/chat/:id', element: <ChatPage /> },
      { path: '/multi', element: <Suspense fallback={<RouteFallback />}><MultiBuilder /></Suspense> },
      { path: '/multi/:id', element: <Suspense fallback={<RouteFallback />}><MultiRunPage /></Suspense> },
      { path: '/plan', element: <Suspense fallback={<div className="p-4 text-muted">{t('Editor wird geladen …')}</div>}><PlanWorkspace /></Suspense> },
      { path: '/tools', element: <Suspense fallback={<RouteFallback />}><ToolsPage /></Suspense> },
      { path: '/models', element: <Suspense fallback={<RouteFallback />}><ModelsPage /></Suspense> },
      { path: '/workflows', element: <Suspense fallback={<RouteFallback />}><WorkflowsPage /></Suspense> },
      { path: '/workflows/:id', element: <Suspense fallback={<RouteFallback />}><WorkflowsPage /></Suspense> },
      { path: '/3d', element: <Suspense fallback={<RouteFallback />}><ThreeDPage /></Suspense> },
      { path: '/remote', element: <Suspense fallback={<RouteFallback />}><RemotePage /></Suspense> },
      { path: '*', element: <Navigate to="/" replace /> },
    ],
  },
  { path: '/popout/:panel', element: <PopoutPage /> },
  { path: '/quick', element: <Suspense fallback={<RouteFallback />}><QuickPage /></Suspense> },
]);
