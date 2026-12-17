import React, { useEffect, useRef, useState } from 'react';
import type {
  ProjectMeta,
  TransportState,
  WorkspaceMode,
  WorkspaceTrustState,
} from '../ipc/types';
import {
  ChevronDownIcon,
  CubeIcon,
  DiffIcon,
  ExportIcon,
  FilmIcon,
  FolderIcon,
  HelpIcon,
  LockIcon,
  MoonIcon,
  MusicNoteIcon,
  RedoIcon,
  SearchIcon,
  ShieldIcon,
  SparkIcon,
  SunIcon,
  UndoIcon,
  UnlockIcon,
  VmotionMonogram,
  ZenIcon,
} from './Icons';

export type StudioTheme = 'dark' | 'light';

export const SHOWCASE_PRESETS: Array<{
  template: string;
  title: string;
  subtitle: string;
  tag: string;
}> = [
  { template: 'tsx-pv', title: 'world.execute(me); TSX PV', subtitle: 'Reactive TSX + Audio-Master', tag: 'TSX' },
  { template: 'geometry', title: 'Monolith 2D+3D Promo', subtitle: 'Swiss-Tech Vector & Motion', tag: '2D+3D' },
  { template: 'nle-edit', title: 'AI NLE Montage', subtitle: 'Multi-Track Cuts + 3-Way Grade', tag: 'NLE' },
  { template: 'music-pv', title: 'AI Music DAW', subtitle: '16/32-Step Rack + Piano Roll', tag: 'DAW' },
  { template: 'model3d', title: 'Aegis Mecha 3D', subtitle: 'SDF / PBR Rig + Blender Export', tag: '3D' },
];

interface TopBarProps {
  project: ProjectMeta;
  workspace: WorkspaceMode;
  transport: TransportState;
  trust: WorkspaceTrustState;
  overrideCount: number;
  theme: StudioTheme;
  zenMode: boolean;
  onWorkspaceChange: (mode: WorkspaceMode) => void;
  onOpenProject: (template?: string) => void;
  onHoldToggle: () => void;
  onUndo: () => void;
  onRedo: () => void;
  onOpenWriteback: () => void;
  onOpenExport: () => void;
  onToggleTheme: () => void;
  onToggleZen: () => void;
  onOpenPalette: () => void;
  onOpenShortcuts: () => void;
  onTrustWorkspace: () => void;
  onInspectTrust: () => void;
}

const WORKSPACES: Array<{
  id: WorkspaceMode;
  en: string;
  zh: string;
  dotColor: string;
  icon: React.ReactNode;
}> = [
  { id: 'edit', en: 'Edit', zh: '剪辑', dotColor: '#38BDF8', icon: <FilmIcon size={13} /> },
  { id: 'motion', en: 'Motion', zh: '动效', dotColor: '#E11D48', icon: <SparkIcon size={13} /> },
  { id: 'music', en: 'Music', zh: '编曲', dotColor: '#34D399', icon: <MusicNoteIcon size={13} /> },
  { id: 'forge3d', en: '3D Forge', zh: '建模', dotColor: '#A78BFA', icon: <CubeIcon size={13} /> },
];

export const TopBar: React.FC<TopBarProps> = ({
  project,
  workspace,
  transport,
  trust,
  overrideCount,
  theme,
  zenMode,
  onWorkspaceChange,
  onOpenProject,
  onHoldToggle,
  onUndo,
  onRedo,
  onOpenWriteback,
  onOpenExport,
  onToggleTheme,
  onToggleZen,
  onOpenPalette,
  onOpenShortcuts,
  onTrustWorkspace,
  onInspectTrust,
}) => {
  const [menuOpen, setMenuOpen] = useState(false);
  const switcherRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!menuOpen) return;
    const onPointerDown = (e: MouseEvent) => {
      if (switcherRef.current && !switcherRef.current.contains(e.target as Node)) {
        setMenuOpen(false);
      }
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') setMenuOpen(false);
    };
    window.addEventListener('mousedown', onPointerDown);
    window.addEventListener('keydown', onKey);
    return () => {
      window.removeEventListener('mousedown', onPointerDown);
      window.removeEventListener('keydown', onKey);
    };
  }, [menuOpen]);

  return (
    <>
      <header className="topbar">
        {/* Left: Sculpted Brand Monogram + Project Switcher Pill */}
        <div className="topbar-left">
          <div className="brand-mark" title="Vmotion v2 Native Creative Studio">
            <VmotionMonogram size={20} />
            <span className="brand-word">VMOTION</span>
            <span className="brand-ver mono">v2</span>
          </div>

          <div className="project-switcher" ref={switcherRef}>
            <button
              type="button"
              className={`project-pill ${menuOpen ? 'open' : ''}`}
              onClick={() => setMenuOpen((v) => !v)}
              title={`${project.path} (${project.entryFile})`}
              aria-expanded={menuOpen}
            >
              <FolderIcon size={13} />
              <span className="project-name">{project.name}</span>
              <span className="project-meta-tag mono">
                {project.fps}p
              </span>
              <ChevronDownIcon size={12} />
            </button>

            {menuOpen && (
              <div className="popover-menu" role="menu">
                <div className="popover-section-label">Showcase Presets 精选示例</div>
                {SHOWCASE_PRESETS.map((preset) => (
                  <button
                    key={preset.template}
                    type="button"
                    className="popover-item"
                    role="menuitem"
                    onClick={() => {
                      setMenuOpen(false);
                      onOpenProject(preset.template);
                    }}
                  >
                    <span className="popover-item-main">
                      <strong style={{ fontWeight: 600 }}>{preset.title}</strong>
                      <span className="popover-item-sub">{preset.subtitle}</span>
                    </span>
                    <span className="tag mono">{preset.tag}</span>
                  </button>
                ))}
                <div className="popover-divider" />
                <button
                  type="button"
                  className="popover-item"
                  role="menuitem"
                  onClick={() => {
                    setMenuOpen(false);
                    onOpenProject();
                  }}
                >
                  <span style={{ display: 'inline-flex', alignItems: 'center', gap: 7, fontWeight: 500 }}>
                    <FolderIcon size={13} />
                    <span>Open Local File… 打开本地工程</span>
                  </span>
                  <span className="kbd">⌘O</span>
                </button>
              </div>
            )}
          </div>
        </div>

        {/* Center: Clean Segmented Pill Workspace Switcher */}
        <div className="topbar-center">
          <nav className="workspace-segment" aria-label="Workspace modes">
            {WORKSPACES.map((tab) => {
              const active = workspace === tab.id;
              return (
                <button
                  key={tab.id}
                  type="button"
                  className={`ws-pill ${active ? 'active' : ''}`}
                  onClick={() => onWorkspaceChange(tab.id)}
                >
                  <span className="ws-dot" style={{ background: tab.dotColor, color: tab.dotColor }} />
                  {tab.icon}
                  <span>{tab.en}</span>
                  <span className="ws-zh">{tab.zh}</span>
                </button>
              );
            })}
          </nav>
        </div>

        {/* Right: Compact High-Craft Action Cluster */}
        <div className="topbar-right">
          <button
            type="button"
            className="cmd-trigger-pill"
            onClick={onOpenPalette}
            title="Open Command Palette 命令面板 (Ctrl+K)"
          >
            <SearchIcon size={12} />
            <span className="kbd">⌘K</span>
          </button>

          <button
            type="button"
            className={`pill-btn ${transport.agentOnHold ? 'hold-active' : ''}`}
            onClick={onHoldToggle}
            title="Lock project against external MCP / Agent writes (H)"
          >
            {transport.agentOnHold ? <LockIcon size={12} /> : <UnlockIcon size={12} />}
            <span className="mono" style={{ fontSize: 10 }}>
              {transport.agentOnHold ? 'HOLD' : 'Shield'}
            </span>
          </button>

          <div className="topbar-sep" />

          <button
            type="button"
            className="icon-btn"
            disabled={!transport.canUndo}
            onClick={onUndo}
            title={transport.undoLabel ? `Undo: ${transport.undoLabel} (Ctrl+Z)` : 'Undo (Ctrl+Z)'}
            aria-label="Undo"
          >
            <UndoIcon size={13} />
          </button>
          <button
            type="button"
            className="icon-btn"
            disabled={!transport.canRedo}
            onClick={onRedo}
            title={transport.redoLabel ? `Redo: ${transport.redoLabel} (Ctrl+Shift+Z)` : 'Redo (Ctrl+Shift+Z)'}
            aria-label="Redo"
          >
            <RedoIcon size={13} />
          </button>

          <button
            type="button"
            className={`pill-btn ${overrideCount > 0 ? 'cyan' : ''}`}
            onClick={onOpenWriteback}
            title="Review oxc AST source write-back diff"
          >
            <DiffIcon size={12} />
            <span>Write-Back</span>
            {overrideCount > 0 && <span className="badge-count mono">{overrideCount}</span>}
          </button>

          <div className="topbar-sep" />

          <button
            type="button"
            className="icon-btn"
            onClick={onToggleTheme}
            title={theme === 'dark' ? 'Switch to Swiss Porcelain (Light Theme)' : 'Switch to Obsidian Atelier (Dark Theme)'}
            aria-label="Toggle color theme"
          >
            {theme === 'dark' ? <SunIcon size={14} /> : <MoonIcon size={14} />}
          </button>

          <button
            type="button"
            className={`icon-btn ${zenMode ? 'active' : ''}`}
            onClick={onToggleZen}
            title="Zen Cinema Review Mode 沉浸审片 (Tab)"
            aria-label="Toggle Zen mode"
          >
            <ZenIcon size={14} />
          </button>

          <button
            type="button"
            className="icon-btn"
            onClick={onOpenShortcuts}
            title="Keyboard Shortcuts 快捷键速查 (?)"
            aria-label="Keyboard shortcuts"
          >
            <HelpIcon size={14} />
          </button>

          <button
            type="button"
            className="pill-btn primary"
            onClick={onOpenExport}
            title="Export MP4 / .glb / MIDI / FCPXML / OTIO"
          >
            <ExportIcon size={12} />
            <span>Export 导出</span>
          </button>
        </div>
      </header>

      {!trust.trusted && (
        <div className="trust-banner" role="alert">
          <div className="trust-banner-left">
            <span className="trust-banner-icon">
              <ShieldIcon size={14} />
            </span>
            <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
              <strong>Untrusted Workspace 未信任工作区</strong> —{' '}
              {trust.reason ?? 'PythonLayer / WebLayer execution is sandbox-blocked.'}
            </span>
            <span className="mono card-sub" style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
              {trust.workspacePath}
            </span>
          </div>
          <div className="topbar-group">
            <button type="button" className="pill-btn" onClick={onInspectTrust}>
              Details 详情
            </button>
            <button type="button" className="pill-btn primary" onClick={onTrustWorkspace}>
              Trust 信任
            </button>
          </div>
        </div>
      )}
    </>
  );
};
