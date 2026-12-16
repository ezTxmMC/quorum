import { useEffect, useMemo, useRef, useState } from 'react';
import type { ModeId } from '@shared/catalog';
import {
  DEFAULT_REMOTE_PORT,
  type RemoteMessage,
  type RemoteModelOption,
  type RemoteProviderOption,
  type RemoteSessionSummary,
} from '@shared/remote';
import type { ChatMode, Message, ProviderId } from '@shared/types';
import { MessageView } from '@/components/MessageView';
import { Label, ProviderMark, cx } from '@/components/ui';
import { t } from '@/lib/i18n';
import { Icon } from '@/lib/icons';
import { useRemoteClient, type RemoteSavedHost } from '@/lib/remoteClient';

function formatCode(code: string): string {
  if (code.length === 6) {
    return `${code.slice(0, 3)} ${code.slice(3)}`;
  }
  return code;
}

function projectName(cwd: string): string {
  const cleaned = cwd.replace(/[\\/]+$/, '');
  const parts = cleaned.split(/[\\/]/);
  return parts[parts.length - 1] || cwd || t('Allgemein');
}

function timeAgo(ts: number): string {
  const diffSec = Math.max(0, Math.floor((Date.now() - ts) / 1000));
  if (diffSec < 60) {
    return t('gerade');
  }
  const mins = Math.floor(diffSec / 60);
  if (mins < 60) {
    return `${mins}m`;
  }
  const hours = Math.floor(mins / 60);
  if (hours < 24) {
    return `${hours}h`;
  }
  const days = Math.floor(hours / 24);
  return `${days}d`;
}

function toMessage(message: RemoteMessage): Message {
  return {
    id: message.id,
    role: message.role,
    provider: message.provider,
    model: message.model,
    blocks: message.blocks,
    createdAt: message.createdAt,
    error: message.error,
    usage: message.usage,
    compaction: message.compaction,
  };
}

function RemoteConnectView() {
  const status = useRemoteClient((state) => state.status);
  const savedHosts = useRemoteClient((state) => state.savedHosts);
  const { connect, connectSaved, disconnect, removeSavedHost } = useRemoteClient.getState();

  const [mode, setMode] = useState<'direct' | 'relay'>('direct');
  const [directAuth, setDirectAuth] = useState<'password' | 'code'>('password');
  const [host, setHost] = useState('');
  const [port, setPort] = useState(String(DEFAULT_REMOTE_PORT));
  const [code, setCode] = useState('');
  const [password, setPassword] = useState('');
  const [showPassword, setShowPassword] = useState(false);
  const [relayUrl, setRelayUrl] = useState('');
  const [relayCode, setRelayCode] = useState('');
  const [deviceName, setDeviceName] = useState('Quorum Desktop');
  const [formError, setFormError] = useState<string | null>(null);

  const loadIntoForm = (entry: RemoteSavedHost) => {
    setFormError(null);
    setDeviceName(entry.deviceName || 'Quorum Desktop');
    setPassword('');
    setCode('');
    if (entry.mode.kind === 'direct') {
      setMode('direct');
      setHost(entry.mode.host);
      setPort(String(entry.mode.port));
    } else {
      setMode('relay');
      setRelayUrl(entry.mode.url);
      setRelayCode(entry.mode.code);
    }
  };

  const handleSubmit = () => {
    setFormError(null);
    if (mode === 'direct') {
      const trimmedHost = host.trim();
      if (!trimmedHost) {
        setFormError(t('Bitte die IP-Adresse oder den Hostnamen des Ziel-PCs eingeben.'));
        return;
      }
      if (directAuth === 'password' && !password) {
        setFormError(t('Bitte das Remote-Passwort eingeben oder auf Code / Popup wechseln.'));
        return;
      }
      const parsedPort = Number.parseInt(port, 10);
      const validPort = Number.isFinite(parsedPort) && parsedPort >= 1 && parsedPort <= 65535
        ? parsedPort
        : DEFAULT_REMOTE_PORT;
      connect({
        mode: { kind: 'direct', host: trimmedHost, port: validPort },
        deviceName: deviceName.trim() || 'Quorum Desktop',
        code: directAuth === 'code' ? (code.trim() || undefined) : undefined,
        password: directAuth === 'password' ? password : undefined,
      });
      setPassword('');
      return;
    }

    if (!relayUrl.trim() || !relayCode.trim()) {
      setFormError(t('Bitte Relay-URL und Relay-Code eingeben.'));
      return;
    }
    connect({
      mode: { kind: 'relay', url: relayUrl.trim(), code: relayCode.trim() },
      deviceName: deviceName.trim() || 'Quorum Desktop',
      code: relayCode.trim(),
      password: password || undefined,
    });
    setPassword('');
  };

  const busy = status.phase === 'connecting' || status.phase === 'pending_confirm';

  return (
    <div className="h-full overflow-y-auto">
      <div className="mx-auto max-w-3xl space-y-5 px-6 py-6">
        {savedHosts.length > 0 && (
          <section className="space-y-2.5 rounded-lumen-lg border border-edge bg-surface/55 p-4">
            <div className="flex items-center justify-between">
              <h3 className="text-[13px] font-semibold text-fg">{t('Gespeicherte Remote-Hosts')}</h3>
              <span className="text-[11px] text-subtle">{savedHosts.length}</span>
            </div>
            <div className="divide-y divide-edge/70 rounded-lumen border border-edge bg-bg/50">
              {savedHosts.map((entry) => (
                <div key={entry.id} className="flex flex-wrap items-center justify-between gap-3 px-3 py-2.5">
                  <div className="flex min-w-0 items-center gap-2.5">
                    <div className="grid size-8 shrink-0 place-items-center rounded-lumen-sm border border-edge bg-surface text-accent">
                      <Icon name={entry.mode.kind === 'relay' ? 'lucide:globe' : 'lucide:monitor'} size={15} />
                    </div>
                    <div className="min-w-0">
                      <div className="flex items-center gap-2">
                        <span className="truncate text-[13px] font-medium text-fg">{entry.hostName || entry.label}</span>
                        {entry.token && (
                          <span className="rounded-full bg-ok/15 px-2 py-0.5 text-[10px] font-medium text-ok">
                            {t('Gekoppelt')}
                          </span>
                        )}
                      </div>
                      <div className="truncate font-mono text-[11px] text-subtle">
                        {entry.mode.kind === 'direct'
                          ? `${entry.mode.host}:${entry.mode.port}`
                          : `${entry.mode.url} · ${entry.mode.code}`}
                      </div>
                    </div>
                  </div>
                  <div className="flex items-center gap-1.5">
                    <button
                      type="button"
                      className="btn btn-primary !py-1 text-[12px]"
                      onClick={() => connectSaved(entry.id)}
                    >
                      {t('Verbinden')}
                    </button>
                    <button
                      type="button"
                      className="icon-btn !size-7"
                      title={t('In Formular laden')}
                      onClick={() => loadIntoForm(entry)}
                    >
                      <Icon name="lucide:pencil" size={13} />
                    </button>
                    <button
                      type="button"
                      className="icon-btn !size-7 text-bad"
                      title={t('Entfernen')}
                      onClick={() => removeSavedHost(entry.id)}
                    >
                      <Icon name="lucide:trash-2" size={13} />
                    </button>
                  </div>
                </div>
              ))}
            </div>
          </section>
        )}

        <section className="space-y-4 rounded-lumen-lg border border-edge bg-surface/55 p-5">
          <div>
            <h2 className="text-[16px] font-semibold tracking-tight text-fg">
              {t('Mit einem anderen Quorum Desktop verbinden')}
            </h2>
            <p className="mt-0.5 text-[12.5px] text-muted">
              {t('Spiegele und steuere Chats eines anderen PCs direkt in diesem Tab – per LAN-IP oder über einen Relay-Server.')}
            </p>
          </div>

          {status.phase === 'connecting' && (
            <div className="flex items-center justify-between gap-3 rounded-lumen border border-accent/35 bg-accent/10 px-3.5 py-2.5 text-[12.5px] text-fg">
              <span className="flex items-center gap-2">
                <Icon name="lucide:loader-2" size={15} className="animate-spin text-accent" />
                <span>{t('Verbinde mit')} <span className="font-mono">{status.label}</span> …</span>
              </span>
              <button type="button" className="btn !py-1 text-[11.5px]" onClick={disconnect}>
                {t('Abbrechen')}
              </button>
            </div>
          )}

          {status.phase === 'pending_confirm' && (
            <div className="space-y-2 rounded-lumen border border-accent/45 bg-accent/10 p-4 text-center">
              <div className="text-[12px] text-muted">
                {t('Bestätigungscode auf')} <strong className="text-fg">{status.hostName}</strong>
              </div>
              <div className="font-mono text-[26px] font-bold tracking-[0.22em] text-fg">
                {formatCode(status.confirmCode)}
              </div>
              <div className="text-[11.5px] text-subtle">
                {t('Bestätige die Kopplungsanfrage auf dem Ziel-PC mit „Zulassen“.')}
              </div>
              <div className="pt-1">
                <button type="button" className="btn !py-1 text-[11.5px]" onClick={disconnect}>
                  {t('Abbrechen')}
                </button>
              </div>
            </div>
          )}

          {(status.phase === 'error' || formError) && (
            <div className="flex items-center gap-2 rounded-lumen border border-bad/35 bg-bad/10 px-3.5 py-2.5 text-[12.5px] text-bad">
              <Icon name="lucide:triangle-alert" size={15} className="shrink-0" />
              <span>{formError || (status.phase === 'error' ? status.message : '')}</span>
            </div>
          )}

          <div className="inline-flex rounded-lumen border border-edge bg-bg/60 p-0.5">
            <button
              type="button"
              className={cx(
                'flex items-center gap-1.5 rounded-[7px] px-3 py-1.5 text-[12px] font-medium transition-colors',
                mode === 'direct' ? 'bg-active text-fg' : 'text-muted hover:text-fg',
              )}
              onClick={() => setMode('direct')}
            >
              <Icon name="lucide:wifi" size={13} />
              <span>{t('Direkt (LAN)')}</span>
            </button>
            <button
              type="button"
              className={cx(
                'flex items-center gap-1.5 rounded-[7px] px-3 py-1.5 text-[12px] font-medium transition-colors',
                mode === 'relay' ? 'bg-active text-fg' : 'text-muted hover:text-fg',
              )}
              onClick={() => setMode('relay')}
            >
              <Icon name="lucide:globe" size={13} />
              <span>{t('Relay-Server')}</span>
            </button>
          </div>

          {mode === 'direct' ? (
            <div className="space-y-3.5">
              <div className="grid grid-cols-1 gap-3 sm:grid-cols-[1fr_130px]">
                <div>
                  <Label>{t('Interne IP / Hostname')}</Label>
                  <input
                    className="field font-mono text-[12.5px]"
                    placeholder="192.168.1.42"
                    value={host}
                    onChange={(event) => setHost(event.target.value)}
                    onKeyDown={(event) => {
                      if (event.key === 'Enter') {
                        handleSubmit();
                      }
                    }}
                  />
                </div>
                <div>
                  <Label>{t('Port')}</Label>
                  <input
                    type="number"
                    min={1}
                    max={65535}
                    className="field font-mono text-[12.5px]"
                    placeholder={String(DEFAULT_REMOTE_PORT)}
                    value={port}
                    onChange={(event) => setPort(event.target.value)}
                    onKeyDown={(event) => {
                      if (event.key === 'Enter') {
                        handleSubmit();
                      }
                    }}
                  />
                </div>
              </div>

              <div className="space-y-2">
                <Label>{t('Anmeldung')}</Label>
                <div className="inline-flex rounded-lumen border border-edge bg-bg/60 p-0.5">
                  <button
                    type="button"
                    className={cx(
                      'rounded-[7px] px-3 py-1 text-[12px] font-medium transition-colors',
                      directAuth === 'password' ? 'bg-active text-fg' : 'text-muted hover:text-fg',
                    )}
                    onClick={() => setDirectAuth('password')}
                  >
                    {t('Passwort (ohne Code)')}
                  </button>
                  <button
                    type="button"
                    className={cx(
                      'rounded-[7px] px-3 py-1 text-[12px] font-medium transition-colors',
                      directAuth === 'code' ? 'bg-active text-fg' : 'text-muted hover:text-fg',
                    )}
                    onClick={() => setDirectAuth('code')}
                  >
                    {t('Code / Popup')}
                  </button>
                </div>
              </div>

              {directAuth === 'password' ? (
                <div>
                  <Label hint={t('Verbindet direkt ohne 6-stelligen Code oder Bestätigungs-Popup')}>
                    {t('Remote-Passwort')}
                  </Label>
                  <div className="relative">
                    <input
                      type={showPassword ? 'text' : 'password'}
                      autoComplete="current-password"
                      className="field !pr-9 text-[12.5px]"
                      placeholder={t('Passwort vom Ziel-Host eingeben …')}
                      value={password}
                      onChange={(event) => setPassword(event.target.value)}
                      onKeyDown={(event) => {
                        if (event.key === 'Enter') {
                          handleSubmit();
                        }
                      }}
                    />
                    <button
                      type="button"
                      className="icon-btn absolute right-1 top-1/2 !size-7 -translate-y-1/2"
                      title={showPassword ? t('Passwort verbergen') : t('Passwort anzeigen')}
                      onClick={() => setShowPassword((prev) => !prev)}
                    >
                      <Icon name={showPassword ? 'lucide:eye-off' : 'lucide:eye'} size={13} />
                    </button>
                  </div>
                </div>
              ) : (
                <div>
                  <Label hint={t('Leer lassen für interaktive Popup-Bestätigung auf dem Ziel-PC')}>
                    {t('6-stelliger Kopplungscode (optional)')}
                  </Label>
                  <input
                    className="field font-mono text-[12.5px]"
                    placeholder="123456"
                    value={code}
                    onChange={(event) => setCode(event.target.value)}
                    onKeyDown={(event) => {
                      if (event.key === 'Enter') {
                        handleSubmit();
                      }
                    }}
                  />
                </div>
              )}
            </div>
          ) : (
            <div className="space-y-3.5">
              <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                <div>
                  <Label>{t('Relay-Server URL')}</Label>
                  <input
                    className="field font-mono text-[12.5px]"
                    placeholder="wss://relay.example.com/ws"
                    value={relayUrl}
                    onChange={(event) => setRelayUrl(event.target.value)}
                  />
                </div>
                <div>
                  <Label>{t('Relay-Code vom Ziel-Host')}</Label>
                  <input
                    className="field font-mono text-[12.5px] uppercase"
                    placeholder="ABCD-1234"
                    value={relayCode}
                    onChange={(event) => setRelayCode(event.target.value)}
                  />
                </div>
              </div>
              <div>
                <Label hint={t('Optional, falls auf dem Ziel-Host ein Remote-Passwort gesetzt ist')}>
                  {t('Remote-Passwort (optional)')}
                </Label>
                <div className="relative">
                  <input
                    type={showPassword ? 'text' : 'password'}
                    autoComplete="current-password"
                    className="field !pr-9 text-[12.5px]"
                    placeholder={t('Optionales Host-Passwort …')}
                    value={password}
                    onChange={(event) => setPassword(event.target.value)}
                    onKeyDown={(event) => {
                      if (event.key === 'Enter') {
                        handleSubmit();
                      }
                    }}
                  />
                  <button
                    type="button"
                    className="icon-btn absolute right-1 top-1/2 !size-7 -translate-y-1/2"
                    title={showPassword ? t('Passwort verbergen') : t('Passwort anzeigen')}
                    onClick={() => setShowPassword((prev) => !prev)}
                  >
                    <Icon name={showPassword ? 'lucide:eye-off' : 'lucide:eye'} size={13} />
                  </button>
                </div>
              </div>
            </div>
          )}

          <div className="grid grid-cols-1 items-end gap-3 border-t border-edge/70 pt-3.5 sm:grid-cols-[1fr_auto]">
            <div>
              <Label>{t('Gerätename (auf dem Ziel-PC sichtbar)')}</Label>
              <input
                className="field text-[12.5px]"
                placeholder="Quorum Desktop"
                value={deviceName}
                onChange={(event) => setDeviceName(event.target.value)}
                onKeyDown={(event) => {
                  if (event.key === 'Enter') {
                    handleSubmit();
                  }
                }}
              />
            </div>
            <button
              type="button"
              className="btn btn-primary !px-5 !py-2 text-[12.5px]"
              disabled={busy}
              onClick={handleSubmit}
            >
              <Icon name="lucide:plug" size={14} />
              <span>{t('Verbinden')}</span>
            </button>
          </div>
        </section>
      </div>
    </div>
  );
}

function RemoteSessionRow({
  session,
  active,
  onSelect,
  onPin,
  onDelete,
}: {
  session: RemoteSessionSummary;
  active: boolean;
  onSelect: () => void;
  onPin: () => void;
  onDelete: () => void;
}) {
  return (
    <div
      className={cx(
        'group flex items-center gap-2 rounded-lumen-sm px-2.5 py-2 transition-colors',
        active ? 'bg-active text-fg' : 'text-muted hover:bg-hover hover:text-fg',
      )}
    >
      <button type="button" className="flex min-w-0 flex-1 items-center gap-2 text-left" onClick={onSelect}>
        <ProviderMark id={session.provider} size={13} />
        <div className="min-w-0 flex-1">
          <div className="flex items-center gap-1.5">
            <span className="truncate text-[12.5px] font-medium">{session.title || t('Neuer Chat')}</span>
            {session.running && <span className="size-1.5 shrink-0 animate-pulse rounded-full bg-accent" />}
          </div>
          <div className="flex items-center gap-1.5 text-[10.5px] text-subtle">
            <span className="truncate">{session.modelLabel}</span>
            <span>·</span>
            <span className="shrink-0">{timeAgo(session.updatedAt)}</span>
          </div>
        </div>
      </button>
      <div className="hidden shrink-0 items-center gap-0.5 group-hover:flex">
        <button
          type="button"
          className="icon-btn !size-6"
          title={session.pinned ? t('Lösen') : t('Anheften')}
          onClick={onPin}
        >
          <Icon name={session.pinned ? 'lucide:pin-off' : 'lucide:pin'} size={12} />
        </button>
        <button
          type="button"
          className="icon-btn !size-6 text-bad"
          title={t('Chat löschen')}
          onClick={onDelete}
        >
          <Icon name="lucide:trash-2" size={12} />
        </button>
      </div>
    </div>
  );
}

export function RemoteClientWorkspace() {
  const status = useRemoteClient((state) => state.status);
  const remote = useRemoteClient((state) => state.remote);
  const { disconnect, selectSession, sendCommand } = useRemoteClient.getState();

  const [search, setSearch] = useState('');
  const [draft, setDraft] = useState('');
  const [showLimits, setShowLimits] = useState(false);
  const scrollerRef = useRef<HTMLDivElement>(null);
  const stickRef = useRef(true);

  const selectedSession = useMemo(() => {
    if (!remote) {
      return null;
    }
    return remote.sessions.find((s) => s.id === remote.selectedSessionId) ?? remote.sessions[0] ?? null;
  }, [remote]);

  const detail = remote?.selectedDetail?.id === selectedSession?.id ? remote?.selectedDetail : null;
  const messages = detail?.messages ?? [];
  const lastMsg = messages.at(-1);
  const lastBlockCount = lastMsg?.blocks.length ?? 0;
  const lastBlock = lastMsg?.blocks.at(-1);
  const lastBlockSize = !lastBlock
    ? 0
    : lastBlock.kind === 'tool'
      ? (lastBlock.output?.length ?? 0) + (lastBlock.running ? 1 : 0)
      : lastBlock.kind === 'text' || lastBlock.kind === 'thinking' || lastBlock.kind === 'inject'
        ? lastBlock.text.length
        : 1;

  useEffect(() => {
    stickRef.current = true;
  }, [selectedSession?.id]);

  useEffect(() => {
    const el = scrollerRef.current;
    if (!el || !stickRef.current) {
      return;
    }
    const raf = requestAnimationFrame(() => {
      if (el && stickRef.current) {
        el.scrollTop = el.scrollHeight;
      }
    });
    return () => cancelAnimationFrame(raf);
  }, [messages.length, lastBlockCount, lastBlockSize, selectedSession?.id]);

  const filteredSessions = useMemo(() => {
    const list = remote?.sessions ?? [];
    const q = search.trim().toLowerCase();
    if (!q) {
      return list;
    }
    return list.filter((s) => (
      s.title.toLowerCase().includes(q)
      || s.cwd.toLowerCase().includes(q)
      || s.modelLabel.toLowerCase().includes(q)
    ));
  }, [remote?.sessions, search]);

  const pinnedSessions = useMemo(
    () => filteredSessions.filter((s) => s.pinned),
    [filteredSessions],
  );

  const groupedByProject = useMemo(() => {
    const map = new Map<string, RemoteSessionSummary[]>();
    for (const session of filteredSessions) {
      if (session.pinned) {
        continue;
      }
      const key = session.cwd || '';
      const bucket = map.get(key) ?? [];
      bucket.push(session);
      map.set(key, bucket);
    }
    return [...map.entries()];
  }, [filteredSessions]);

  if (status.phase !== 'connected') {
    return <RemoteConnectView />;
  }

  const providers: RemoteProviderOption[] = remote?.providers ?? [];
  const activeProvider = providers.find((p) => p.id === selectedSession?.provider) ?? providers[0];
  const activeModel: RemoteModelOption | undefined = activeProvider?.models.find((m) => m.id === selectedSession?.model)
    ?? activeProvider?.models[0];

  const handleSend = (mode: 'direct' | 'queue' = 'direct') => {
    const text = draft.trim();
    if (!text || !selectedSession) {
      return;
    }
    stickRef.current = true;
    sendCommand({ type: 'send_message', sessionId: selectedSession.id, text, mode });
    setDraft('');
  };

  const handleProviderChange = (providerId: ProviderId) => {
    if (!selectedSession) {
      return;
    }
    const nextProvider = providers.find((p) => p.id === providerId);
    const nextModel = nextProvider?.models[0];
    if (!nextModel) {
      return;
    }
    sendCommand({
      type: 'set_model',
      sessionId: selectedSession.id,
      provider: providerId,
      model: nextModel.id,
      imageGen: nextModel.imageEngine,
    });
  };

  const handleModelChange = (modelId: string) => {
    if (!selectedSession || !activeProvider) {
      return;
    }
    const chosen = activeProvider.models.find((m) => m.id === modelId);
    if (!chosen) {
      return;
    }
    sendCommand({
      type: 'set_model',
      sessionId: selectedSession.id,
      provider: activeProvider.id,
      model: chosen.id,
      imageGen: chosen.imageEngine,
    });
  };

  return (
    <div className="flex h-full min-h-0 gap-2.5 p-2.5">
      {/* Linke Remote-Chat-Sidebar */}
      <aside className="island flex h-full min-h-0 w-72 shrink-0 flex-col overflow-hidden">
        <div className="flex items-center justify-between gap-2 border-b border-edge px-3 py-2.5">
          <div className="flex min-w-0 items-center gap-2">
            <span className="size-2 shrink-0 rounded-full bg-ok" />
            <div className="min-w-0">
              <div className="truncate text-[12.5px] font-semibold text-fg">{status.hostName}</div>
              <div className="text-[10.5px] text-subtle">
                {status.via === 'relay' ? t('Über Relay verbunden') : t('Direkt im LAN')}
              </div>
            </div>
          </div>
          <button
            type="button"
            className="btn btn-ghost !px-2 !py-1 text-[11.5px] text-bad"
            title={t('Verbindung trennen')}
            onClick={disconnect}
          >
            <Icon name="lucide:unplug" size={13} />
            <span>{t('Trennen')}</span>
          </button>
        </div>

        <div className="space-y-2 px-2.5 py-2.5">
          <button
            type="button"
            className="btn btn-primary w-full justify-center gap-2 text-[12.5px]"
            onClick={() => sendCommand({
              type: 'new_session',
              cwd: selectedSession?.cwd || remote?.projects[0],
              provider: selectedSession?.provider,
            })}
          >
            <Icon name="lucide:plus" size={14} />
            <span>{t('Neuer Remote-Chat')}</span>
          </button>
          <div className="relative">
            <Icon name="lucide:search" size={13} className="pointer-events-none absolute left-2.5 top-1/2 -translate-y-1/2 text-subtle" />
            <input
              className="field !py-1.5 !pl-8 text-[12px]"
              placeholder={t('Remote-Chats durchsuchen …')}
              value={search}
              onChange={(event) => setSearch(event.target.value)}
            />
          </div>
        </div>

        <div className="sidebar-scroll min-h-0 flex-1 space-y-3 overflow-y-auto px-2 pb-3">
          {!remote && (
            <div className="flex items-center justify-center gap-2 py-8 text-[12px] text-subtle">
              <Icon name="lucide:loader-2" size={14} className="animate-spin" />
              <span>{t('Lade Chats vom Host …')}</span>
            </div>
          )}

          {remote && filteredSessions.length === 0 && (
            <p className="px-2 py-6 text-center text-[12px] text-subtle">
              {t('Keine Remote-Chats gefunden.')}
            </p>
          )}

          {pinnedSessions.length > 0 && (
            <div className="space-y-0.5">
              <div className="px-2 pb-0.5 text-[10px] font-semibold uppercase tracking-wider text-subtle">
                {t('Angeheftet')}
              </div>
              {pinnedSessions.map((session) => (
                <RemoteSessionRow
                  key={session.id}
                  session={session}
                  active={session.id === selectedSession?.id}
                  onSelect={() => selectSession(session.id)}
                  onPin={() => sendCommand({ type: 'pin_session', sessionId: session.id, pinned: !session.pinned })}
                  onDelete={() => sendCommand({ type: 'delete_session', sessionId: session.id })}
                />
              ))}
            </div>
          )}

          {groupedByProject.map(([cwd, sessions]) => (
            <div key={cwd || '__default'} className="space-y-0.5">
              <div className="flex items-center justify-between gap-1 px-2 pb-0.5">
                <span className="truncate text-[10px] font-semibold uppercase tracking-wider text-subtle" title={cwd}>
                  {projectName(cwd)}
                </span>
                <button
                  type="button"
                  className="icon-btn !size-5 text-subtle hover:text-fg"
                  title={t('Neuer Chat in diesem Projekt')}
                  onClick={() => sendCommand({ type: 'new_session', cwd })}
                >
                  <Icon name="lucide:plus" size={11} />
                </button>
              </div>
              {sessions.map((session) => (
                <RemoteSessionRow
                  key={session.id}
                  session={session}
                  active={session.id === selectedSession?.id}
                  onSelect={() => selectSession(session.id)}
                  onPin={() => sendCommand({ type: 'pin_session', sessionId: session.id, pinned: !session.pinned })}
                  onDelete={() => sendCommand({ type: 'delete_session', sessionId: session.id })}
                />
              ))}
            </div>
          ))}
        </div>
      </aside>

      {/* Rechter Remote-Chat-Bereich */}
      <section className="island flex min-w-0 flex-1 flex-col overflow-hidden">
        {!selectedSession ? (
          <div className="grid flex-1 place-items-center p-6 text-center">
            <div className="space-y-2">
              <p className="text-[14px] font-medium text-fg">{t('Kein Remote-Chat ausgewählt')}</p>
              <p className="text-[12.5px] text-muted">{t('Wähle links einen Chat aus oder starte einen neuen.')}</p>
            </div>
          </div>
        ) : (
          <>
            {/* Chat-Header */}
            <header className="flex flex-wrap items-center justify-between gap-2 border-b border-edge px-4 py-2.5">
              <div className="flex min-w-0 items-center gap-2.5">
                <ProviderMark id={selectedSession.provider} size={16} />
                <div className="min-w-0">
                  <div className="flex items-center gap-2">
                    <h2 className="truncate text-[14px] font-semibold text-fg">
                      {selectedSession.title || t('Neuer Chat')}
                    </h2>
                    {selectedSession.running && (
                      <span className="inline-flex items-center gap-1 rounded-full bg-accent/15 px-2 py-0.5 text-[10.5px] font-medium text-accent">
                        <span className="size-1.5 animate-pulse rounded-full bg-accent" />
                        {selectedSession.activity || t('Läuft …')}
                      </span>
                    )}
                    {selectedSession.compacting && (
                      <span className="rounded-full bg-warn/15 px-2 py-0.5 text-[10.5px] font-medium text-warn">
                        {t('Kompaktiert …')}
                      </span>
                    )}
                  </div>
                  <div className="truncate font-mono text-[11px] text-subtle" title={selectedSession.cwd}>
                    {selectedSession.cwd}
                  </div>
                </div>
              </div>

              <div className="flex items-center gap-1.5">
                {(remote?.limits.length ?? 0) > 0 && (
                  <button
                    type="button"
                    className={cx('btn !py-1 text-[11.5px]', showLimits && 'border-accent/50 bg-accent/15 text-fg')}
                    onClick={() => setShowLimits((prev) => !prev)}
                  >
                    <Icon name="lucide:gauge" size={13} />
                    <span>{t('Limits')}</span>
                  </button>
                )}
                <button
                  type="button"
                  className="icon-btn !size-7"
                  title={t('Verlauf kompaktieren')}
                  disabled={selectedSession.running || selectedSession.compacting}
                  onClick={() => sendCommand({ type: 'compact_session', sessionId: selectedSession.id })}
                >
                  <Icon name="lucide:fold-vertical" size={14} />
                </button>
                <button
                  type="button"
                  className="icon-btn !size-7"
                  title={selectedSession.pinned ? t('Lösen') : t('Anheften')}
                  onClick={() => sendCommand({ type: 'pin_session', sessionId: selectedSession.id, pinned: !selectedSession.pinned })}
                >
                  <Icon name={selectedSession.pinned ? 'lucide:pin-off' : 'lucide:pin'} size={14} />
                </button>
              </div>
            </header>

            {showLimits && remote && remote.limits.length > 0 && (
              <div className="flex flex-wrap gap-2 border-b border-edge bg-surface/50 px-4 py-2">
                {remote.limits.map((item, idx) => (
                  <div key={`${item.provider}-${item.label}-${idx}`} className="flex items-center gap-2 rounded-lumen-sm border border-edge bg-bg/60 px-2.5 py-1 text-[11.5px]">
                    <ProviderMark id={item.provider} size={12} />
                    <span className="text-muted">{item.label}</span>
                    <span className="font-mono font-semibold text-fg">{Math.round(item.percent)}%</span>
                    {item.reset && <span className="text-[10.5px] text-subtle">({item.reset})</span>}
                  </div>
                ))}
              </div>
            )}

            {detail?.banner && (
              <div className={cx(
                'flex items-center justify-between gap-2 border-b px-4 py-2 text-[12px]',
                detail.banner.kind === 'error'
                  ? 'border-bad/30 bg-bad/10 text-bad'
                  : 'border-accent/30 bg-accent/10 text-fg',
              )}>
                <span>{detail.banner.text}</span>
                <button
                  type="button"
                  className="icon-btn !size-6"
                  onClick={() => sendCommand({ type: 'dismiss_banner', sessionId: selectedSession.id })}
                >
                  <Icon name="lucide:x" size={12} />
                </button>
              </div>
            )}

            {/* Nachrichtenverlauf */}
            <div
              ref={scrollerRef}
              className="min-h-0 flex-1 overflow-y-auto px-5 py-5"
              onScroll={(event) => {
                const el = event.currentTarget;
                stickRef.current = el.scrollHeight - el.scrollTop - el.clientHeight < 64;
              }}
            >
              <div className="mx-auto max-w-3xl space-y-5">
                {messages.length === 0 ? (
                  <div className="py-12 text-center text-[13px] text-subtle">
                    {t('Noch keine Nachrichten in diesem Remote-Chat.')}
                  </div>
                ) : (
                  messages.map((msg, idx) => (
                    <MessageView
                      key={msg.id}
                      m={toMessage(msg)}
                      live={selectedSession.running && idx === messages.length - 1 && msg.role === 'assistant'}
                      onStop={() => sendCommand({ type: 'cancel_run', sessionId: selectedSession.id })}
                    />
                  ))
                )}
              </div>
            </div>

            {/* Warteschlange */}
            {detail && detail.queued.length > 0 && (
              <div className="border-t border-edge bg-surface/50 px-4 py-2">
                <div className="mx-auto max-w-3xl space-y-1.5">
                  <div className="text-[11px] font-medium text-subtle">
                    {t('Warteschlange')} ({detail.queued.length})
                  </div>
                  {detail.queued.map((item) => (
                    <div key={item.id} className="flex items-center justify-between gap-2 rounded-lumen-sm border border-edge bg-bg/60 px-2.5 py-1.5 text-[12px]">
                      <span className="min-w-0 flex-1 truncate text-muted">{item.text}</span>
                      <div className="flex shrink-0 items-center gap-1">
                        <button
                          type="button"
                          className="btn !px-2 !py-0.5 text-[11px]"
                          onClick={() => sendCommand({ type: 'send_queued_now', sessionId: selectedSession.id, itemId: item.id })}
                        >
                          {t('Jetzt')}
                        </button>
                        <button
                          type="button"
                          className="icon-btn !size-6 text-bad"
                          onClick={() => sendCommand({ type: 'unqueue', sessionId: selectedSession.id, itemId: item.id })}
                        >
                          <Icon name="lucide:x" size={12} />
                        </button>
                      </div>
                    </div>
                  ))}
                </div>
              </div>
            )}

            {/* Remote-Composer */}
            <div className="border-t border-edge bg-surface/40 px-4 py-3">
              <div className="mx-auto max-w-3xl space-y-2">
                {/* Steuerungsleiste */}
                <div className="flex flex-wrap items-center gap-1.5 text-[11.5px]">
                  {providers.length > 0 && (
                    <select
                      className="field !w-auto !py-1 text-[11.5px]"
                      value={selectedSession.provider}
                      onChange={(event) => handleProviderChange(event.target.value as ProviderId)}
                    >
                      {providers.map((provider) => (
                        <option key={provider.id} value={provider.id} disabled={!provider.installed}>
                          {provider.name}{!provider.installed ? ` (${t('nicht installiert')})` : ''}
                        </option>
                      ))}
                    </select>
                  )}

                  {activeProvider && activeProvider.models.length > 0 && (
                    <select
                      className="field !w-auto max-w-[220px] !py-1 text-[11.5px]"
                      value={selectedSession.model ?? activeModel?.id ?? ''}
                      onChange={(event) => handleModelChange(event.target.value)}
                    >
                      {activeProvider.models.map((model) => (
                        <option key={model.id} value={model.id}>
                          {model.label}
                        </option>
                      ))}
                    </select>
                  )}

                  {activeModel && activeModel.efforts.length > 0 && (
                    <select
                      className="field !w-auto !py-1 text-[11.5px]"
                      title={t('Denktiefe / Effort')}
                      value={selectedSession.effort ?? ''}
                      onChange={(event) => sendCommand({
                        type: 'set_effort',
                        sessionId: selectedSession.id,
                        effort: event.target.value || undefined,
                      })}
                    >
                      <option value="">{t('Effort: Standard')}</option>
                      {activeModel.efforts.map((effort) => (
                        <option key={effort} value={effort}>{effort}</option>
                      ))}
                    </select>
                  )}

                  {activeModel && activeModel.speedTiers.length > 0 && (
                    <select
                      className="field !w-auto !py-1 text-[11.5px]"
                      title={t('Geschwindigkeit')}
                      value={selectedSession.speed ?? ''}
                      onChange={(event) => sendCommand({
                        type: 'set_speed',
                        sessionId: selectedSession.id,
                        speed: event.target.value || undefined,
                      })}
                    >
                      <option value="">{t('Standard')}</option>
                      {activeModel.speedTiers.map((tier) => (
                        <option key={tier.id} value={tier.id}>{tier.name}</option>
                      ))}
                    </select>
                  )}

                  {activeProvider?.supportsUltracode && (
                    <button
                      type="button"
                      className={cx(
                        'btn !px-2 !py-1 text-[11px]',
                        selectedSession.ultracode && 'border-accent/50 bg-accent/15 text-accent',
                      )}
                      onClick={() => sendCommand({
                        type: 'set_ultracode',
                        sessionId: selectedSession.id,
                        ultracode: !selectedSession.ultracode,
                      })}
                    >
                      Ultracode
                    </button>
                  )}

                  <select
                    className="field !w-auto !py-1 text-[11.5px]"
                    title={t('Chat-Modus')}
                    value={selectedSession.chatMode}
                    onChange={(event) => sendCommand({
                      type: 'set_chat_mode',
                      sessionId: selectedSession.id,
                      chatMode: event.target.value as ChatMode,
                    })}
                  >
                    <option value="agent">Agent</option>
                    <option value="plan">Plan</option>
                    <option value="text">Text</option>
                  </select>

                  {activeProvider && activeProvider.modes.length > 0 && (
                    <select
                      className="field !w-auto !py-1 text-[11.5px]"
                      title={t('Berechtigungen')}
                      value={selectedSession.permissionMode}
                      onChange={(event) => sendCommand({
                        type: 'set_permission_mode',
                        sessionId: selectedSession.id,
                        mode: event.target.value as ModeId,
                      })}
                    >
                      {activeProvider.modes.map((m) => (
                        <option key={m.id} value={m.id}>{m.label}</option>
                      ))}
                    </select>
                  )}

                  {remote && remote.projects.length > 1 && (
                    <select
                      className="field !w-auto max-w-[180px] !py-1 font-mono text-[11px]"
                      title={t('Projektordner')}
                      value={selectedSession.cwd}
                      onChange={(event) => sendCommand({
                        type: 'set_cwd',
                        sessionId: selectedSession.id,
                        cwd: event.target.value,
                      })}
                    >
                      {remote.projects.map((cwd) => (
                        <option key={cwd} value={cwd}>{projectName(cwd)}</option>
                      ))}
                    </select>
                  )}
                </div>

                {/* Eingabefeld */}
                <div className="flex items-end gap-2">
                  <textarea
                    rows={2}
                    className="field min-h-[44px] max-h-40 flex-1 resize-y text-[13.5px] leading-relaxed"
                    placeholder={t('Nachricht an Remote-Host senden … (Enter = Senden, Shift+Enter = Umbruch)')}
                    value={draft}
                    onChange={(event) => setDraft(event.target.value)}
                    onKeyDown={(event) => {
                      if (event.key === 'Enter' && !event.shiftKey) {
                        event.preventDefault();
                        handleSend(selectedSession.running ? 'queue' : 'direct');
                      }
                    }}
                  />
                  <div className="flex shrink-0 items-center gap-1.5">
                    {selectedSession.running && (
                      <button
                        type="button"
                        className="btn border-bad/40 bg-bad/15 !px-3 !py-2 text-[12px] text-bad hover:bg-bad/25"
                        title={t('Lauf abbrechen')}
                        onClick={() => sendCommand({ type: 'cancel_run', sessionId: selectedSession.id })}
                      >
                        <Icon name="lucide:square" size={13} />
                      </button>
                    )}
                    <button
                      type="button"
                      className="btn btn-primary !px-3.5 !py-2 text-[12.5px]"
                      disabled={!draft.trim()}
                      onClick={() => handleSend(selectedSession.running ? 'queue' : 'direct')}
                    >
                      <Icon name="lucide:send" size={14} />
                      <span>{selectedSession.running ? t('Einreihen') : t('Senden')}</span>
                    </button>
                  </div>
                </div>
              </div>
            </div>
          </>
        )}
      </section>
    </div>
  );
}
