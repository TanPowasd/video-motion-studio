import React from 'react';
import type { WorkspaceMode } from '../ipc/types';
import {
  CubeIcon,
  ExportIcon,
  FilmIcon,
  FolderIcon,
  HelpIcon,
  MusicNoteIcon,
  SparkIcon,
} from './Icons';

export type ResolvePageId = WorkspaceMode | 'color';

interface ResolvePageBarProps {
  activePage: ResolvePageId;
  onSelectPage: (page: ResolvePageId) => void;
  onOpenDeliver: () => void;
  onOpenProjectManager: () => void;
  onOpenShortcuts: () => void;
}

const ColorWheelIcon: React.FC<{ size?: number }> = ({ size = 13 }) => (
  <svg width={size} height={size} viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.35">
    <circle cx="8" cy="5.2" r="2.6" />
    <circle cx="5.4" cy="10.2" r="2.6" />
    <circle cx="10.6" cy="10.2" r="2.6" />
  </svg>
);

const RESOLVE_PAGES: Array<{ id: ResolvePageId; label: string; icon: React.ReactNode }> = [
  { id: 'edit', label: '快编', icon: <FilmIcon size={13} /> },
  { id: 'motion', label: '动效', icon: <SparkIcon size={13} /> },
  { id: 'color', label: '调色', icon: <ColorWheelIcon size={13} /> },
  { id: 'music', label: '音频', icon: <MusicNoteIcon size={13} /> },
  { id: 'forge3d', label: '3D', icon: <CubeIcon size={13} /> },
];

export const ResolvePageBar: React.FC<ResolvePageBarProps> = ({
  activePage,
  onSelectPage,
  onOpenDeliver,
  onOpenProjectManager,
  onOpenShortcuts,
}) => {
  return (
    <footer className="resolve-pagebar" aria-label="页面切换栏">
      <div className="resolve-pagebar-left">
        <span>Vmotion Studio v2</span>
      </div>

      <nav className="resolve-pagebar-center" aria-label="工作区页面">
        {RESOLVE_PAGES.map((page) => {
          const active = activePage === page.id;
          return (
            <button
              key={page.id}
              type="button"
              className={`resolve-page-btn ${active ? 'active' : ''}`}
              onClick={() => onSelectPage(page.id)}
            >
              {page.icon}
              <span>{page.label}</span>
            </button>
          );
        })}
        <button type="button" className="resolve-page-btn" onClick={onOpenDeliver}>
          <ExportIcon size={13} />
          <span>交付</span>
        </button>
      </nav>

      <div className="resolve-pagebar-right">
        <button
          type="button"
          className="icon-btn"
          onClick={onOpenProjectManager}
          title="打开本地工程 (Ctrl+O)"
          aria-label="打开工程"
        >
          <FolderIcon size={12} />
        </button>
        <button
          type="button"
          className="icon-btn"
          onClick={onOpenShortcuts}
          title="快捷键说明 (?)"
          aria-label="快捷键"
        >
          <HelpIcon size={12} />
        </button>
      </div>
    </footer>
  );
};
