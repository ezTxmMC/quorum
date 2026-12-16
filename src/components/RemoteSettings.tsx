import { useEffect, useState } from 'react';
import { DEFAULT_REMOTE_PORT, type RemoteHostStatus } from '@shared/remote';
import { hub } from '@/lib/api';
import { t } from '@/lib/i18n';
import { Icon } from '@/lib/icons';
import { useHub } from '@/lib/store';
import { CopyButton, Label, Toggle, cx } from './ui';

function formatCode(code: string): string {
  if (code.length === 6) {
    return `${code.slice(0, 3)} ${code.slice(3)}`;
  }
  return code;
}

export function RemoteSettingsTab({
  variant = 'workspace',
  onOpenWorkspace,
  onOpenSettings,
}: {
  variant?: 'settings' | 'workspace';
  onOpenWorkspace?: () => void;
  onOpenSettings?: () => void;
} = {}) {
  const remote = useHub((state) => state.data.settings.remote) ?? {};
  const setSettings = useHub.getState().setSettings;
  const [status, setStatus] = useState<RemoteHostStatus | null>(null);
  const [portDraft, setPortDraft] = useState(String(remote.port ?? DEFAULT_REMOTE_PORT));
  const [relayUrlDraft, setRelayUrlDraft] = useState(remote.relayUrl ?? '');
  const [relayCodeDraft, setRelayCodeDraft] = useState(remote.relayCode ?? '');
  const [passwordDraft, setPasswordDraft] = useState('');
  const [showPassword, setShowPassword] = useState(false);
  const [passwordBusy, setPasswordBusy] = useState(false);
  const [passwordNotice, setPasswordNotice] = useState<{ kind: 'ok' | 'error'; text: string } | null>(null);

  useEffect(() => {
    let alive = true;
    void hub.remoteStatus().then((next) => {
      if (alive) {
        setStatus(next);
      }
    }).catch(() => {});
    const off = hub.onRemoteStatus((next) => {
      if (alive) {
        setStatus(next);
      }
    });
    return () => {
      alive = false;
      off();
    };
  }, []);

  useEffect(() => {
    setPortDraft(String(remote.port ?? DEFAULT_REMOTE_PORT));
    setRelayUrlDraft(remote.relayUrl ?? '');
    setRelayCodeDraft(remote.relayCode ?? status?.relayCode ?? '');
  }, [remote.port, remote.relayUrl, remote.relayCode, status?.relayCode]);

  const patchRemote = (patch: Partial<typeof remote>) => {
    setSettings({ remote: { ...remote, ...patch } });
  };

  const applyPort = () => {
    const parsed = Number.parseInt(portDraft, 10);
    const valid = Number.isFinite(parsed) && parsed >= 1024 && parsed <= 65535 ? parsed : DEFAULT_REMOTE_PORT;
    setPortDraft(String(valid));
    patchRemote({ port: valid });
  };

  const applyRelay = () => {
    patchRemote({
      relayUrl: relayUrlDraft.trim() || undefined,
      relayCode: relayCodeDraft.trim() || undefined,
    });
  };

  const hasPassword = Boolean(status?.hasPassword || remote.passwordHash);

  const savePassword = async () => {
    if (passwordBusy) {
      return;
    }
    if (passwordDraft.length < 4) {
      setPasswordNotice({ kind: 'error', text: t('Das Passwort muss mindestens 4 Zeichen lang sein.') });
      return;
    }
    setPasswordBusy(true);
    setPasswordNotice(null);
    try {
      const result = await hub.remoteSetPassword(passwordDraft);
      setStatus(result.status);
      patchRemote({ passwordHash: result.passwordHash });
      setPasswordDraft('');
      setPasswordNotice({ kind: 'ok', text: t('Remote-Passwort wurde als Argon2id-Hash gespeichert.') });
    } catch (error) {
      setPasswordNotice({
        kind: 'error',
        text: error instanceof Error ? error.message : t('Passwort konnte nicht gespeichert werden.'),
      });
    } finally {
      setPasswordBusy(false);
    }
  };

  const removePassword = async () => {
    if (passwordBusy) {
      return;
    }
    setPasswordBusy(true);
    setPasswordNotice(null);
    try {
      const result = await hub.remoteSetPassword(null);
      setStatus(result.status);
      patchRemote({ passwordHash: undefined });
      setPasswordDraft('');
      setPasswordNotice({ kind: 'ok', text: t('Remote-Passwort wurde entfernt.') });
    } catch (error) {
      setPasswordNotice({
        kind: 'error',
        text: error instanceof Error ? error.message : t('Passwort konnte nicht entfernt werden.'),
      });
    } finally {
      setPasswordBusy(false);
    }
  };

  const trustedDevices = remote.trustedDevices ?? [];
  const connectedIds = new Set((status?.clients ?? []).map((client) => client.deviceId));

  if (variant === 'settings') {
    return (
      <div className="space-y-5">
        <div className="flex flex-wrap items-start justify-between gap-3">
          <div>
            <h2 className="text-[17px] font-semibold tracking-tight">{t('Remote-Einstellungen')}</h2>
            <p className="mt-0.5 text-[12.5px] text-muted">
              {t('Konfiguriere Host-Port, Argon2-Passwort, Relay-Server und vertrauenswürdige Geräte.')}
            </p>
          </div>
          {onOpenWorkspace && (
            <button type="button" className="btn !gap-1.5 !py-1.5 text-[12px]" onClick={onOpenWorkspace}>
              <Icon name="lucide:external-link" size={13} />
              <span>{t('Remote-Tab öffnen')}</span>
            </button>
          )}
        </div>

        <section className="space-y-4 rounded-lumen-lg border border-edge bg-surface/55 p-4">
          <Toggle
            checked={Boolean(remote.enabled)}
            onChange={(enabled) => patchRemote({ enabled })}
            label={t('Remote-Host auf diesem PC aktivieren')}
            hint={t('Erlaubt anderen Quorum-Desktops und der Android-App den Zugriff auf deine Chats.')}
          />
          {status?.error && (
            <p className="rounded-lumen-sm border border-bad/30 bg-bad/10 px-3 py-2 text-[12px] text-bad">
              {status.error}
            </p>
          )}
          <div className="flex flex-wrap items-end justify-between gap-3 border-t border-edge/70 pt-3">
            <div>
              <Label hint={t('Standard: 3847 (TCP/WebSocket im LAN)')}>{t('Host-Port')}</Label>
              <div className="flex items-center gap-2">
                <input
                  type="number"
                  min={1024}
                  max={65535}
                  className="field !w-28 font-mono text-[12px]"
                  value={portDraft}
                  onChange={(event) => setPortDraft(event.target.value)}
                  onBlur={applyPort}
                />
                <button type="button" className="btn !py-1 text-[11.5px]" onClick={applyPort}>
                  {t('Speichern')}
                </button>
              </div>
            </div>
            <span className={cx(
              'rounded-full px-2.5 py-0.5 text-[11px] font-medium',
              status?.listening ? 'bg-ok/15 text-ok' : 'bg-surface text-subtle',
            )}>
              {status?.listening ? `${t('Lauscht auf')} :${status.port}` : t('Host gestoppt')}
            </span>
          </div>
        </section>

        <section className="space-y-3.5 rounded-lumen-lg border border-edge bg-surface/55 p-4">
          <div className="flex items-start justify-between gap-2">
            <div>
              <h3 className="text-[13px] font-semibold text-fg">{t('Sicherheit · Passwort-Zugang (Argon2id)')}</h3>
              <p className="text-[11.5px] text-subtle">
                {t('Optionales Host-Passwort für direkte Verbindungen ohne 6-stelligen Code. Gespeichert ausschließlich als Argon2id-Hash.')}
              </p>
            </div>
            <span className={cx(
              'shrink-0 rounded-full px-2.5 py-0.5 text-[11px] font-medium',
              hasPassword ? 'bg-ok/15 text-ok' : 'bg-surface text-subtle',
            )}>
              {hasPassword ? t('Aktiv') : t('Nicht gesetzt')}
            </span>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <div className="relative min-w-[220px] flex-1">
              <input
                type={showPassword ? 'text' : 'password'}
                autoComplete="new-password"
                className="field !pr-9 text-[12.5px]"
                placeholder={hasPassword ? t('Neues Passwort zum Ändern …') : t('Remote-Passwort festlegen (min. 4 Zeichen) …')}
                value={passwordDraft}
                disabled={passwordBusy}
                onChange={(event) => {
                  setPasswordDraft(event.target.value);
                  if (passwordNotice) {
                    setPasswordNotice(null);
                  }
                }}
                onKeyDown={(event) => {
                  if (event.key === 'Enter' && passwordDraft.length > 0) {
                    void savePassword();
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
            <button
              type="button"
              className="btn btn-primary !py-1.5 text-[12px]"
              disabled={passwordBusy || passwordDraft.length === 0}
              onClick={() => void savePassword()}
            >
              {passwordBusy ? t('Speichert …') : hasPassword ? t('Ändern') : t('Speichern')}
            </button>
            {hasPassword && (
              <button
                type="button"
                className="btn btn-ghost !py-1.5 text-[12px] text-bad"
                disabled={passwordBusy}
                onClick={() => void removePassword()}
              >
                {t('Entfernen')}
              </button>
            )}
          </div>
          {passwordNotice && (
            <p className={cx('text-[12px]', passwordNotice.kind === 'error' ? 'text-bad' : 'text-ok')}>
              {passwordNotice.text}
            </p>
          )}
        </section>

        <section className="space-y-3.5 rounded-lumen-lg border border-edge bg-surface/55 p-4">
          <div className="flex items-center justify-between gap-2">
            <div>
              <h3 className="text-[13px] font-semibold text-fg">{t('Relay-Server')}</h3>
              <p className="text-[11.5px] text-subtle">
                {t('Verbindungsdaten für Zugriff außerhalb des lokalen Netzwerks.')}
              </p>
            </div>
            {Boolean(remote.relayEnabled) && (
              <span className={cx(
                'rounded-full px-2.5 py-0.5 text-[11px] font-medium',
                status?.relayConnected ? 'bg-ok/15 text-ok' : 'bg-warn/15 text-warn',
              )}>
                {status?.relayConnected ? t('Verbunden') : t('Getrennt')}
              </span>
            )}
          </div>
          <Toggle
            checked={Boolean(remote.relayEnabled)}
            onChange={(relayEnabled) => patchRemote({ relayEnabled })}
            label={t('Relay-Verbindung aktivieren')}
          />
          {Boolean(remote.relayEnabled) && (
            <div className="space-y-3">
              <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                <div>
                  <Label>{t('Relay-URL')}</Label>
                  <input
                    className="field font-mono text-[12px]"
                    placeholder="wss://relay.example.com/ws"
                    value={relayUrlDraft}
                    onChange={(event) => setRelayUrlDraft(event.target.value)}
                  />
                </div>
                <div>
                  <Label>{t('Relay-Code')}</Label>
                  <div className="flex items-center gap-1.5">
                    <input
                      className="field font-mono text-[12px] uppercase"
                      placeholder="ABCD-1234"
                      value={relayCodeDraft}
                      onChange={(event) => setRelayCodeDraft(event.target.value)}
                    />
                    {relayCodeDraft && <CopyButton text={relayCodeDraft} title={t('Code kopieren')} />}
                  </div>
                </div>
              </div>
              <button type="button" className="btn btn-primary !py-1 text-[12px]" onClick={applyRelay}>
                {t('Relay speichern & verbinden')}
              </button>
              {status?.relayError && <p className="text-[12px] text-bad">{status.relayError}</p>}
            </div>
          )}
        </section>

        <section className="space-y-2.5 rounded-lumen-lg border border-edge bg-surface/55 p-4">
          <div className="flex items-center justify-between">
            <h3 className="text-[13px] font-semibold text-fg">{t('Vertrauenswürdige Geräte')}</h3>
            <span className="text-[11px] text-subtle">{trustedDevices.length}</span>
          </div>
          {trustedDevices.length === 0 ? (
            <p className="text-[12px] text-subtle">{t('Noch keine gekoppelten Geräte.')}</p>
          ) : (
            <div className="divide-y divide-edge/70 rounded-lumen border border-edge bg-bg/50">
              {trustedDevices.map((device) => {
                const online = connectedIds.has(device.id);
                return (
                  <div key={device.id} className="flex items-center justify-between gap-3 px-3 py-2">
                    <div className="flex min-w-0 items-center gap-2.5">
                      <span className={cx('size-2 shrink-0 rounded-full', online ? 'bg-ok' : 'bg-subtle')} />
                      <div className="min-w-0">
                        <div className="truncate text-[12.5px] font-medium text-fg">{device.name}</div>
                        <div className="text-[11px] text-subtle">{online ? t('Verbunden') : t('Offline')}</div>
                      </div>
                    </div>
                    <button
                      type="button"
                      className="btn btn-ghost !py-1 text-[11.5px] text-bad"
                      onClick={() => void hub.remoteRevoke(device.id)}
                    >
                      {t('Widerrufen')}
                    </button>
                  </div>
                );
              })}
            </div>
          )}
        </section>
      </div>
    );
  }

  return (
    <div className="space-y-5">
      <div className="flex items-start justify-between gap-3">
        <div>
          <h2 className="text-[17px] font-semibold tracking-tight">Quorum Remote</h2>
          <p className="mt-0.5 text-[12.5px] text-muted">
            {t('Spiegele deine Chats auf dein Android-Gerät – direkt per interner IP mit Code-Bestätigung oder über einen Relay-Server.')}
          </p>
        </div>
        <div className="flex items-center gap-2">
          {onOpenSettings && (
            <button type="button" className="btn !gap-1.5 !py-1 text-[11.5px]" onClick={onOpenSettings}>
              <Icon name="lucide:settings" size={13} />
              <span>{t('Host-Einstellungen')}</span>
            </button>
          )}
          <span className={cx(
            'rounded-full px-2.5 py-0.5 text-[11px] font-medium',
            status?.listening ? 'bg-ok/15 text-ok' : 'bg-surface text-subtle',
          )}>
            {status?.listening ? `${t('Aktiv')} · :${status.port}` : t('Aus')}
          </span>
        </div>
      </div>

      <section className="space-y-4 rounded-lumen-lg border border-edge bg-surface/55 p-4">
        <Toggle
          checked={Boolean(remote.enabled)}
          onChange={(enabled) => patchRemote({ enabled })}
          label={t('Remote-Zugriff aktivieren')}
          hint={t('Startet den lokalen WebSocket-Host für Quorum Remote auf Android.')}
        />

        {status?.error && (
          <p className="rounded-lumen-sm border border-bad/30 bg-bad/10 px-3 py-2 text-[12px] text-bad">
            {status.error}
          </p>
        )}

        {Boolean(remote.enabled) && (
          <>
            <div className="grid grid-cols-1 gap-4 border-t border-edge/70 pt-4 sm:grid-cols-2">
              <div className="space-y-2">
                <Label hint={t('Interne IP-Adresse im WLAN/LAN')}>{t('Direkte Verbindung (LAN)')}</Label>
                <div className="space-y-1.5">
                  {(status?.addresses.length ? status.addresses : ['127.0.0.1']).map((ip) => {
                    const endpoint = `${ip}:${status?.port ?? (remote.port ?? DEFAULT_REMOTE_PORT)}`;
                    return (
                      <div key={ip} className="flex items-center justify-between gap-2 rounded-lumen-sm border border-edge bg-bg/60 px-2.5 py-1.5 font-mono text-[12px]">
                        <span className="truncate">{endpoint}</span>
                        <CopyButton text={endpoint} title={t('Adresse kopieren')} />
                      </div>
                    );
                  })}
                </div>
                <div className="flex items-center gap-2 pt-1">
                  <input
                    type="number"
                    min={1024}
                    max={65535}
                    className="field !w-28 font-mono text-[12px]"
                    value={portDraft}
                    onChange={(event) => setPortDraft(event.target.value)}
                    onBlur={applyPort}
                  />
                  <button type="button" className="btn !py-1 text-[11.5px]" onClick={applyPort}>
                    {t('Port übernehmen')}
                  </button>
                </div>
              </div>

              <div className="space-y-2">
                <Label hint={t('Für schnelle Kopplung oder Bestätigung')}>{t('Bestätigungscode')}</Label>
                <div className="flex items-center justify-between gap-2 rounded-lumen-sm border border-accent/40 bg-accent/10 px-3 py-2.5">
                  <span className="font-mono text-[20px] font-semibold tracking-[0.18em] text-fg">
                    {formatCode(status?.pairingCode ?? '------')}
                  </span>
                  <div className="flex items-center gap-1">
                    {status?.pairingCode && <CopyButton text={status.pairingCode} title={t('Code kopieren')} />}
                    <button
                      type="button"
                      className="icon-btn !size-7"
                      title={t('Neuen Code erzeugen')}
                      onClick={() => void hub.remoteRegenerateCode().then(setStatus)}
                    >
                      <Icon name="lucide:refresh-cw" size={13} />
                    </button>
                  </div>
                </div>
                <p className="text-[11px] text-subtle">
                  {t('Ohne Code-Eingabe auf dem Handy erscheint hier eine Bestätigungsabfrage mit 6-stelligem Code.')}
                </p>
              </div>
            </div>
          </>
        )}
      </section>

      {Boolean(remote.enabled) && (
        <section className="space-y-3.5 rounded-lumen-lg border border-edge bg-surface/55 p-4">
          <div className="flex items-start justify-between gap-2">
            <div>
              <h3 className="text-[13px] font-semibold text-fg">{t('Passwort-Zugang (Argon2)')}</h3>
              <p className="text-[11.5px] text-subtle">
                {t('Optionales Host-Passwort, um Geräte direkt ohne 6-stelligen Code oder Bestätigungs-Popup zu verbinden. Gespeichert ausschließlich als Argon2id-Hash.')}
              </p>
            </div>
            <span className={cx(
              'shrink-0 rounded-full px-2.5 py-0.5 text-[11px] font-medium',
              hasPassword ? 'bg-ok/15 text-ok' : 'bg-surface text-subtle',
            )}>
              {hasPassword ? t('Aktiv') : t('Nicht gesetzt')}
            </span>
          </div>

          <div className="flex flex-wrap items-center gap-2">
            <div className="relative min-w-[220px] flex-1">
              <input
                type={showPassword ? 'text' : 'password'}
                autoComplete="new-password"
                className="field !pr-9 text-[12.5px]"
                placeholder={hasPassword ? t('Neues Passwort zum Ändern eingeben …') : t('Remote-Passwort festlegen (min. 4 Zeichen) …')}
                value={passwordDraft}
                disabled={passwordBusy}
                onChange={(event) => {
                  setPasswordDraft(event.target.value);
                  if (passwordNotice) {
                    setPasswordNotice(null);
                  }
                }}
                onKeyDown={(event) => {
                  if (event.key === 'Enter' && passwordDraft.length > 0) {
                    void savePassword();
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
            <button
              type="button"
              className="btn btn-primary !py-1.5 text-[12px]"
              disabled={passwordBusy || passwordDraft.length === 0}
              onClick={() => void savePassword()}
            >
              {passwordBusy ? t('Speichert …') : hasPassword ? t('Passwort ändern') : t('Passwort speichern')}
            </button>
            {hasPassword && (
              <button
                type="button"
                className="btn btn-ghost !py-1.5 text-[12px] text-bad"
                disabled={passwordBusy}
                onClick={() => void removePassword()}
              >
                {t('Entfernen')}
              </button>
            )}
          </div>

          {passwordNotice && (
            <p className={cx('text-[12px]', passwordNotice.kind === 'error' ? 'text-bad' : 'text-ok')}>
              {passwordNotice.text}
            </p>
          )}
        </section>
      )}

      {Boolean(remote.enabled) && (
        <section className="space-y-4 rounded-lumen-lg border border-edge bg-surface/55 p-4">
          <div className="flex items-center justify-between gap-2">
            <div>
              <h3 className="text-[13px] font-semibold text-fg">{t('Relay-Server')}</h3>
              <p className="text-[11.5px] text-subtle">
                {t('Verbindung von unterwegs über einen Quorum-Relay-Server per Kopplungscode.')}
              </p>
            </div>
            {Boolean(remote.relayEnabled) && (
              <span className={cx(
                'rounded-full px-2.5 py-0.5 text-[11px] font-medium',
                status?.relayConnected ? 'bg-ok/15 text-ok' : 'bg-warn/15 text-warn',
              )}>
                {status?.relayConnected ? t('Verbunden') : t('Getrennt')}
              </span>
            )}
          </div>

          <Toggle
            checked={Boolean(remote.relayEnabled)}
            onChange={(relayEnabled) => patchRemote({ relayEnabled })}
            label={t('Relay-Verbindung aktivieren')}
          />

          {Boolean(remote.relayEnabled) && (
            <div className="space-y-3">
              <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                <div>
                  <Label>{t('Relay-URL')}</Label>
                  <input
                    className="field font-mono text-[12px]"
                    placeholder="wss://relay.example.com/ws"
                    value={relayUrlDraft}
                    onChange={(event) => setRelayUrlDraft(event.target.value)}
                  />
                </div>
                <div>
                  <Label>{t('Relay-Code')}</Label>
                  <div className="flex items-center gap-1.5">
                    <input
                      className="field font-mono text-[12px] uppercase"
                      placeholder="ABCD-1234"
                      value={relayCodeDraft}
                      onChange={(event) => setRelayCodeDraft(event.target.value)}
                    />
                    {relayCodeDraft && <CopyButton text={relayCodeDraft} title={t('Code kopieren')} />}
                  </div>
                </div>
              </div>
              <div className="flex items-center gap-2">
                <button type="button" className="btn btn-primary !py-1 text-[12px]" onClick={applyRelay}>
                  {t('Relay speichern & verbinden')}
                </button>
              </div>
              {status?.relayError && (
                <p className="text-[12px] text-bad">{status.relayError}</p>
              )}
            </div>
          )}
        </section>
      )}

      {(status?.pendingPairs.length ?? 0) > 0 && (
        <section className="space-y-2.5 rounded-lumen-lg border border-accent/50 bg-accent/5 p-4">
          <h3 className="text-[13px] font-semibold text-fg">{t('Offene Kopplungsanfragen')}</h3>
          {status!.pendingPairs.map((pair) => (
            <div key={pair.requestId} className="flex flex-wrap items-center justify-between gap-3 rounded-lumen border border-edge bg-surface px-3 py-2.5">
              <div>
                <div className="text-[12.5px] font-medium text-fg">
                  {pair.deviceName} <span className="text-[11px] text-subtle">({pair.via === 'relay' ? 'Relay' : 'LAN'})</span>
                </div>
                <div className="font-mono text-[15px] font-semibold tracking-widest text-accent">
                  {formatCode(pair.confirmCode)}
                </div>
              </div>
              <div className="flex items-center gap-2">
                <button type="button" className="btn btn-primary !py-1 text-[12px]" onClick={() => void hub.remoteApprove(pair.requestId)}>
                  {t('Zulassen')}
                </button>
                <button type="button" className="btn !py-1 text-[12px]" onClick={() => void hub.remoteDeny(pair.requestId)}>
                  {t('Ablehnen')}
                </button>
              </div>
            </div>
          ))}
        </section>
      )}

      {trustedDevices.length > 0 && (
        <section className="space-y-2.5 rounded-lumen-lg border border-edge bg-surface/55 p-4">
          <h3 className="text-[13px] font-semibold text-fg">{t('Gekoppelte Geräte')}</h3>
          <div className="divide-y divide-edge/70 rounded-lumen border border-edge bg-bg/50">
            {trustedDevices.map((device) => {
              const online = connectedIds.has(device.id);
              return (
                <div key={device.id} className="flex items-center justify-between gap-3 px-3 py-2">
                  <div className="flex min-w-0 items-center gap-2.5">
                    <span className={cx('size-2 shrink-0 rounded-full', online ? 'bg-ok' : 'bg-subtle')} />
                    <div className="min-w-0">
                      <div className="truncate text-[12.5px] font-medium text-fg">{device.name}</div>
                      <div className="text-[11px] text-subtle">
                        {online ? t('Verbunden') : t('Offline')}
                      </div>
                    </div>
                  </div>
                  <button
                    type="button"
                    className="btn btn-ghost !py-1 text-[11.5px] text-bad"
                    onClick={() => void hub.remoteRevoke(device.id)}
                  >
                    {t('Widerrufen')}
                  </button>
                </div>
              );
            })}
          </div>
        </section>
      )}
    </div>
  );
}

/** Schwebende Bestätigungskarte, sobald ein Gerät per LAN oder Relay eine Code-Bestätigung anfordert. */
export function RemotePairBanner() {
  const [pending, setPending] = useState<RemoteHostStatus['pendingPairs']>([]);

  useEffect(() => {
    let alive = true;
    void hub.remoteStatus().then((status) => {
      if (alive) {
        setPending(status.pendingPairs);
      }
    }).catch(() => {});
    const off = hub.onRemoteStatus((status) => {
      if (alive) {
        setPending(status.pendingPairs);
      }
    });
    return () => {
      alive = false;
      off();
    };
  }, []);

  if (pending.length === 0) {
    return null;
  }

  return (
    <div className="fixed bottom-4 right-4 z-[95] flex w-80 max-w-[calc(100vw-2rem)] flex-col gap-2">
      {pending.map((pair) => (
        <div key={pair.requestId} className="island island-float space-y-2.5 p-3.5 shadow-2xl">
          <div className="flex items-center gap-2 text-[12.5px] font-semibold text-fg">
            <Icon name="lucide:smartphone" size={15} className="text-accent" />
            <span className="min-w-0 flex-1 truncate">{t('Quorum Remote koppeln?')}</span>
            <span className="rounded-full bg-surface px-2 py-0.5 text-[10px] font-medium text-subtle">
              {pair.via === 'relay' ? 'Relay' : 'LAN'}
            </span>
          </div>
          <p className="text-[12px] text-muted">
            <span className="font-medium text-fg">{pair.deviceName}</span> {t('möchte sich verbinden. Prüfe den Code auf dem Gerät:')}
          </p>
          <div className="rounded-lumen-sm border border-accent/40 bg-accent/10 py-2 text-center font-mono text-[22px] font-bold tracking-[0.22em] text-fg">
            {formatCode(pair.confirmCode)}
          </div>
          <div className="flex justify-end gap-2">
            <button type="button" className="btn !py-1 text-[12px]" onClick={() => void hub.remoteDeny(pair.requestId)}>
              {t('Ablehnen')}
            </button>
            <button type="button" className="btn btn-primary !py-1 text-[12px]" onClick={() => void hub.remoteApprove(pair.requestId)}>
              {t('Zulassen')}
            </button>
          </div>
        </div>
      ))}
    </div>
  );
}
