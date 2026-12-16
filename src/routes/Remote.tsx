import { useEffect, useState } from 'react';
import type { RemoteHostStatus } from '@shared/remote';
import { RemoteClientWorkspace } from '@/components/RemoteClientWorkspace';
import { RemoteSettingsTab } from '@/components/RemoteSettings';
import { cx } from '@/components/ui';
import { hub } from '@/lib/api';
import { t } from '@/lib/i18n';
import { Icon } from '@/lib/icons';
import { useRemoteClient } from '@/lib/remoteClient';
import { useHub } from '@/lib/store';

const RELEASES_URL = 'https://github.com/ezTxmMC/quorum/releases';

type RemoteTabView = 'client' | 'host';

export function RemotePage() {
  const [view, setView] = useState<RemoteTabView>('client');
  const [hostStatus, setHostStatus] = useState<RemoteHostStatus | null>(null);
  const clientStatus = useRemoteClient((state) => state.status);
  const openSettings = useHub.getState().openSettings;

  useEffect(() => {
    let alive = true;
    void hub.remoteStatus().then((next) => {
      if (alive) {
        setHostStatus(next);
      }
    }).catch(() => {});
    const off = hub.onRemoteStatus((next) => {
      if (alive) {
        setHostStatus(next);
      }
    });
    return () => {
      alive = false;
      off();
    };
  }, []);

  const connectedClients = hostStatus?.clients.length ?? 0;
  const pendingPairs = hostStatus?.pendingPairs.length ?? 0;

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-edge/80 px-4 py-2">
        <div className="inline-flex rounded-lumen border border-edge bg-surface/70 p-0.5">
          <button
            type="button"
            className={cx(
              'flex items-center gap-1.5 rounded-[7px] px-3 py-1 text-[12px] font-medium transition-colors',
              view === 'client' ? 'bg-active text-fg' : 'text-muted hover:text-fg',
            )}
            onClick={() => setView('client')}
          >
            <Icon name="lucide:monitor" size={13} />
            <span>{t('Mit Host verbinden')}</span>
            {clientStatus.phase === 'connected' && (
              <span className="inline-flex items-center gap-1 rounded-full bg-ok/15 px-1.5 py-0.5 text-[10px] text-ok">
                <span className="size-1.5 rounded-full bg-ok" />
                {clientStatus.hostName}
              </span>
            )}
          </button>

          <button
            type="button"
            className={cx(
              'flex items-center gap-1.5 rounded-[7px] px-3 py-1 text-[12px] font-medium transition-colors',
              view === 'host' ? 'bg-active text-fg' : 'text-muted hover:text-fg',
            )}
            onClick={() => setView('host')}
          >
            <Icon name="lucide:radio" size={13} />
            <span>{t('Dieser PC (Host)')}</span>
            {pendingPairs > 0 ? (
              <span className="rounded-full bg-warn/20 px-1.5 py-0.5 text-[10px] font-semibold text-warn">
                {pendingPairs}
              </span>
            ) : connectedClients > 0 ? (
              <span className="rounded-full bg-ok/15 px-1.5 py-0.5 text-[10px] font-semibold text-ok">
                {connectedClients}
              </span>
            ) : hostStatus?.listening ? (
              <span className="size-1.5 rounded-full bg-accent" />
            ) : null}
          </button>
        </div>

        <button
          type="button"
          className="btn !gap-1.5 !py-1 text-[11.5px]"
          onClick={() => void hub.openExternal(RELEASES_URL)}
        >
          <Icon name="lucide:smartphone" size={13} />
          <span>{t('Android-App laden')}</span>
        </button>
      </div>

      <div className="min-h-0 flex-1">
        {view === 'client' ? (
          <RemoteClientWorkspace />
        ) : (
          <div className="h-full overflow-y-auto">
            <div className="mx-auto max-w-4xl px-6 py-6">
              <RemoteSettingsTab variant="workspace" onOpenSettings={() => openSettings('remote')} />
            </div>
          </div>
        )}
      </div>
    </div>
  );
}
