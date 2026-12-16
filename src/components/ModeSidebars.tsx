import { useEffect, useState } from 'react';
import { hub } from '@/lib/api';
import { t } from '@/lib/i18n';
import { Icon } from '@/lib/icons';
import { useHub } from '@/lib/store';
import { ThreeDTools } from './ThreeDTools';
import { Modal, cx } from './ui';

interface SidebarProps {
  pinned?: boolean;
  onClose?: () => void;
}

type ThreeDProject = Awaited<ReturnType<typeof hub.threedList>>[number];

export function ThreeDSidebar({ pinned, onClose }: SidebarProps) {
  const projectId = useHub((state) => state.threeDProjectId);
  const revision = useHub((state) => state.threeDRevision);
  const { setThreeDProjectId, bumpThreeDRevision } = useHub.getState();

  const [projects, setProjects] = useState<ThreeDProject[]>([]);
  const [toolsOpen, setToolsOpen] = useState(false);

  useEffect(() => {
    let alive = true;
    void hub.threedList()
      .then((list) => {
        if (!alive) {
          return;
        }
        setProjects(list);
        if (!useHub.getState().threeDProjectId && list.length > 0) {
          setThreeDProjectId(list[0].id);
        }
      })
      .catch(() => {});
    return () => { alive = false; };
  }, [revision, setThreeDProjectId]);

  const createProject = async () => {
    const created = await hub.threedCreate(t('Neues 3D-Projekt'));
    setThreeDProjectId(created.id);
    bumpThreeDRevision();
  };

  const deleteProject = async (id: string) => {
    await hub.threedDelete(id);
    const list = await hub.threedList();
    setProjects(list);
    if (projectId === id) {
      setThreeDProjectId(list[0]?.id ?? '');
    }
    bumpThreeDRevision();
  };

  return (
    <aside className="flex h-full min-h-0 w-full min-w-0 flex-col select-none">
      <div className="flex items-center gap-1.5 px-2.5 pb-2 pt-2.5">
        <button className="btn btn-primary min-w-0 flex-1 justify-center gap-2" onClick={() => void createProject()}>
          <Icon name="lucide:plus" size={15} />
          <span className="truncate">{t('Neues 3D-Projekt')}</span>
        </button>
        {!pinned && onClose && (
          <button className="icon-btn !size-8 shrink-0 text-muted hover:text-fg md:hidden" title={t('Schließen')} onClick={onClose}>
            <Icon name="lucide:x" size={15} />
          </button>
        )}
      </div>

      <div className="px-3 pb-1 pt-1 text-[10.5px] font-semibold uppercase tracking-wider text-subtle">
        {t('Projekte')} ({projects.length})
      </div>

      <div className="sidebar-scroll min-h-0 flex-1 space-y-0.5 overflow-y-auto px-2 pb-3">
        {projects.length === 0 && (
          <p className="px-2 py-6 text-center text-[12px] text-subtle">{t('Noch keine 3D-Projekte.')}</p>
        )}
        {projects.map((project) => {
          const selected = project.id === projectId;
          return (
            <div
              key={project.id}
              className={cx(
                'group flex items-center gap-2 rounded-lumen-sm px-2.5 py-2 transition-colors',
                selected ? 'bg-active text-fg' : 'text-muted hover:bg-hover hover:text-fg',
              )}
            >
              <button className="min-w-0 flex-1 text-left" onClick={() => setThreeDProjectId(project.id)}>
                <span className="block truncate text-[12.5px] font-medium">{project.name}</span>
                <span className="block text-[10.5px] text-subtle">{new Date(project.updatedAt).toLocaleDateString()}</span>
              </button>
              <button
                className="icon-btn hidden !size-6 group-hover:grid"
                title={t('Projekt löschen')}
                onClick={() => void deleteProject(project.id)}
              >
                <Icon name="lucide:trash-2" size={12} />
              </button>
            </div>
          );
        })}
      </div>

      <div className="border-t border-edge p-2">
        <button
          className="flex w-full items-center justify-between rounded-lumen-sm px-2.5 py-2 text-[12px] text-muted transition-colors hover:bg-hover hover:text-fg"
          onClick={() => setToolsOpen(true)}
        >
          <span className="flex items-center gap-2">
            <Icon name="lucide:wrench" size={13} />
            <span>{t('Blockbench & Blender')}</span>
          </span>
          <Icon name="lucide:chevron-right" size={13} className="text-subtle" />
        </button>
      </div>
      {toolsOpen && (
        <Modal title={t('Blockbench & Blender')} onClose={() => setToolsOpen(false)}>
          <ThreeDTools embedded />
        </Modal>
      )}
    </aside>
  );
}
