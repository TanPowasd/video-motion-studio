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

interface ResolvePageBarProps {
  workspace: WorkspaceMode;
  zenMode: boolean;
  isNativeHost: boolean;
  fps: number;
  width: number;
  height: number;
  onWorkspaceChange: (mode: WorkspaceMode) => void;
  onOpenDeliver: () => void;
  onOpenProjectManager: () => void;
  onOpenShortcuts: () => void;
  onToggleZen: () => void;
}

const RESOLVE_PAGES: Array<{
  id: WorkspaceMode;
  en: string;
  zh: string;
  title: string;
  icon: React.ReactNode;
}> = [
  { id: 'edit', en: 'Edit', zh: '剪辑', title: 'Edit Page 剪辑工作区 (DaVinci NLE)', icon: <FilmIcon size={14} /> },
  { id: 'motion', en: 'Motion', zh: '动效', title: 'Motion / Fusion Page 动效合成', icon: <SparkIcon size={14} /> },
  { id: 'music', en: 'Music', zh: '音频', title: 'Music / Fairlight Page 音频编曲', icon: <MusicNoteIcon size={14} /> },
  { id: 'forge3d', en: '3D Forge', zh: '建模', title: '3D Forge Page 参数化建模与绑定', icon: <CubeIcon size={14} /> },
];

export const ResolvePageBar: React.FC<ResolvePageBarProps> = ({
  workspace,
  zenMode,
  isNativeHost,
  fps,
  width,
  height,
  onWorkspaceChange,
  onOpenDeliver,
  onOpenProjectManager,
  onOpenShortcuts,
  onToggleZen,
}) => {
  return (
    <footer className="resolve-pagebar" aria-label="Workspace Page Switcher">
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
          {width}×{height} · {fps} fps
        </span>
      </div>

      <nav className="resolve-pagebar-center" aria-label="DaVinci Resolve Style Pages">
        {RESOLVE_PAGES.map((page) => {
          const active = workspace === page.id;
          return (
            <button
              key={page.id}
              type="button"
              className={`resolve-page-btn ${active ? 'active' : ''}`}
              onClick={() => onWorkspaceChange(page.id)}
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
          title="Deliver Page 渲染与交付导出 (MP4 / ProRes / GLB / Stems)"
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
          title="Open Local Project / Templates 工程管理器"
          aria-label="Project manager"
        >
          <FolderIcon size={13} />
        </button>
        <button
          type="button"
          className={`icon-btn ${zenMode ? 'active' : ''}`}
          onClick={onToggleZen}
          title="Cinema Fullscreen Viewer 全屏审片 (Tab)"
          aria-label="Toggle cinema viewer"
        >
          <ZenIcon size={13} />
        </button>
        <button
          type="button"
          className="icon-btn"
          onClick={onOpenShortcuts}
          title="Preferences & Keyboard Shortcuts 快捷键 (?)"
          aria-label="Keyboard shortcuts"
        >
          <HelpIcon size={13} />
        </button>
      </div>
    </footer>
  );
};
