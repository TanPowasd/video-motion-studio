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
  ZenIcon,
} from './Icons';

export type ResolvePageId = WorkspaceMode | 'color';

interface ResolvePageBarProps {
  activePage: ResolvePageId;
  zenMode: boolean;
  isNativeHost: boolean;
  fps: number;
  width: number;
  height: number;
  onSelectPage: (page: ResolvePageId) => void;
  onOpenDeliver: () => void;
  onOpenProjectManager: () => void;
  onOpenShortcuts: () => void;
  onToggleZen: () => void;
}

const ColorWheelIcon: React.FC<{ size?: number }> = ({ size = 14 }) => (
  <svg width={size} height={size} viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.4">
    <circle cx="8" cy="5.2" r="2.7" />
    <circle cx="5.4" cy="10.2" r="2.7" />
    <circle cx="10.6" cy="10.2" r="2.7" />
  </svg>
);

const RESOLVE_PAGES: Array<{
  id: ResolvePageId;
  en: string;
  zh: string;
  title: string;
  icon: React.ReactNode;
}> = [
  { id: 'edit', en: 'Edit', zh: '剪辑', title: 'Edit Page 剪辑 (DaVinci NLE)', icon: <FilmIcon size={14} /> },
  { id: 'motion', en: 'Fusion', zh: '动效', title: 'Fusion / Motion Page 节点动效', icon: <SparkIcon size={14} /> },
  { id: 'color', en: 'Color', zh: '调色', title: 'Color Page 达芬奇三色轮与示波器', icon: <ColorWheelIcon size={14} /> },
  { id: 'music', en: 'Fairlight', zh: '音频', title: 'Fairlight / Music Page 音频编曲', icon: <MusicNoteIcon size={14} /> },
  { id: 'forge3d', en: '3D', zh: '建模', title: '3D Forge Page 参数化建模', icon: <CubeIcon size={14} /> },
];

export const ResolvePageBar: React.FC<ResolvePageBarProps> = ({
  activePage,
  zenMode,
  isNativeHost,
  fps,
  width,
  height,
  onSelectPage,
  onOpenDeliver,
  onOpenProjectManager,
  onOpenShortcuts,
  onToggleZen,
}) => {
  return (
    <footer className="resolve-pagebar" aria-label="DaVinci Resolve Page Switcher">
      <div className="resolve-pagebar-left mono">
        <span
          style={{
            width: 6,
            height: 6,
            borderRadius: '50%',
            background: isNativeHost ? 'var(--accent-green)' : 'var(--accent-cyan)',
          }}
        />
        <span>{isNativeHost ? 'wgpu' : 'Preview'}</span>
        <span>·</span>
        <span>
          {width}×{height} · {fps}fps
        </span>
      </div>

      <nav className="resolve-pagebar-center" aria-label="Workspace Pages">
        {RESOLVE_PAGES.map((page) => {
          const active = activePage === page.id;
          return (
            <button
              key={page.id}
              type="button"
              className={`resolve-page-btn ${active ? 'active' : ''}`}
              onClick={() => onSelectPage(page.id)}
              title={page.title}
            >
              {page.icon}
              <span>{page.en}</span>
              <span className="resolve-page-zh">{page.zh}</span>
            </button>
          );
        })}
        <button
          type="button"
          className="resolve-page-btn"
          onClick={onOpenDeliver}
          title="Deliver Page 渲染交付 (MP4 / ProRes / GLB / Stems)"
        >
          <ExportIcon size={14} />
          <span>Deliver</span>
          <span className="resolve-page-zh">交付</span>
        </button>
      </nav>

      <div className="resolve-pagebar-right">
        <button
          type="button"
          className="icon-btn"
          onClick={onOpenProjectManager}
          title="Project Manager 工程管理器 (Ctrl+O)"
          aria-label="Project manager"
        >
          <FolderIcon size={13} />
        </button>
        <button
          type="button"
          className={`icon-btn ${zenMode ? 'active' : ''}`}
          onClick={onToggleZen}
          title="Cinema Fullscreen 全屏审片 (Tab)"
          aria-label="Toggle cinema viewer"
        >
          <ZenIcon size={13} />
        </button>
        <button
          type="button"
          className="icon-btn"
          onClick={onOpenShortcuts}
          title="Preferences & Shortcuts 快捷键 (?)"
          aria-label="Keyboard shortcuts"
        >
          <HelpIcon size={13} />
        </button>
      </div>
    </footer>
  );
};
