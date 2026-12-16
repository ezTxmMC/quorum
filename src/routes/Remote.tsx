import { useEffect, useState } from 'react';
import type { RemoteHostStatus } from '@shared/remote';
import { RemoteSettingsTab } from '@/components/RemoteSettings';
import { cx } from '@/components/ui';
import { hub } from '@/lib/api';
import { t } from '@/lib/i18n';
import { Icon } from '@/lib/icons';

const RELEASES_URL = 'https://github.com/ezTxmMC/quorum/releases';

export function RemotePage() {
  const [status, setStatus] = useState<RemoteHostStatus | null>(null);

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

  const connectedCount = status?.clients.length ?? 0;
  const pendingCount = status?.pendingPairs.length ?? 0;

  return (
    <div className="h-full overflow-y-auto">
      <div className="mx-auto max-w-4xl space-y-6 px-6 py-8">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="flex items-center gap-3">
            <div className="grid size-10 place-items-center rounded-lumen-lg border border-edge bg-surface text-accent">
              <Icon name="lucide:smartphone" size={20} />
            </div>
            <div>
              <div className="flex items-center gap-2">
                <h1 className="text-[20px] font-semibold tracking-tight">{t('Quorum Remote')}</h1>
                <span className={cx(
                  'inline-flex items-center gap-1.5 rounded-full px-2.5 py-0.5 text-[11px] font-medium',
                  connectedCount > 0
                    ? 'bg-ok/15 text-ok'
                    : status?.listening
                      ? 'bg-accent/15 text-accent'
                      : 'bg-surface text-subtle',
                )}>
                  <span className={cx(
                    'size-1.5 rounded-full',
                    connectedCount > 0 ? 'bg-ok' : status?.listening ? 'bg-accent' : 'bg-subtle',
                  )} />
                  {connectedCount > 0
                    ? `${connectedCount} ${connectedCount === 1 ? t('Gerät verbunden') : t('Geräte verbunden')}`
                    : status?.listening
                      ? t('Bereit für Verbindungen')
                      : t('Deaktiviert')}
                </span>
                {pendingCount > 0 && (
                  <span className="inline-flex items-center gap-1 rounded-full bg-warn/15 px-2.5 py-0.5 text-[11px] font-medium text-warn">
                    {pendingCount} {t('Anfrage offen')}
                  </span>
                )}
              </div>
              <p className="text-[12.5px] text-muted">
                {t('Steuere und spiegle deine Desktop-Chats direkt von der Quorum Remote Android-App.')}
              </p>
            </div>
          </div>
          <button
            type="button"
            className="btn !gap-2 text-[12px]"
            onClick={() => void hub.openExternal(RELEASES_URL)}
          >
            <Icon name="lucide:download" size={14} />
            <span>{t('Android-App laden')}</span>
          </button>
        </div>

        <RemoteSettingsTab />
      </div>
    </div>
  );
}
