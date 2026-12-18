import React, { useEffect, useRef, useState } from 'react';
import type {
  ProjectMeta,
  TransportState,
  WorkspaceMode,
  WorkspaceTrustState,
} from '../ipc/types';
import {
  ChevronDownIcon,
  DiffIcon,
  ExportIcon,
  FolderIcon,
  InboxIcon,
  LockIcon,
  MoonIcon,
  PanelRightIcon,
  RedoIcon,
  SearchIcon,
  ShieldIcon,
  SunIcon,
  UndoIcon,
  UnlockIcon,
  VmotionMonogram,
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
  inboxCount: number;
  theme: StudioTheme;
  sidebarOpen: boolean;
  inspectorOpen: boolean;
  onToggleSidebar: () => void;
  onToggleInspector: () => void;
  onQuickInbox: () => void;
  onOpenProject: (template?: string) => void;
  onHoldToggle: () => void;
  onUndo: () => void;
  onRedo: () => void;
  onOpenWriteback: () => void;
  onOpenExport: () => void;
  onToggleTheme: () => void;
  onOpenPalette: () => void;
  onTrustWorkspace: () => void;
  onInspectTrust: () => void;
}

export const TopBar: React.FC<TopBarProps> = ({
  project,
  workspace,
  transport,
  trust,
  overrideCount,
  inboxCount,
  theme,
  sidebarOpen,
  inspectorOpen,
  onToggleSidebar,
  onToggleInspector,
  onQuickInbox,
  onOpenProject,
  onHoldToggle,
  onUndo,
  onRedo,
  onOpenWriteback,
  onOpenExport,
  onToggleTheme,
  onOpenPalette,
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

  const leftDrawerLabel =
    workspace === 'edit'
      ? 'Media Pool 媒体池'
      : workspace === 'motion'
        ? 'Nodes 节点池'
        : workspace === 'music'
          ? 'Sound Bank 音色库'
          : 'Outliner 场景';

  return (
    <>
      <header className="topbar">
        {/* Left: Compact Monogram + Resolve Left Drawer Toggles */}
        <div className="topbar-left">
          <div className="brand-mark" title="Vmotion Studio v2 — Resolve Edition">
            <VmotionMonogram size={16} />
            <span className="brand-word">VMOTION</span>
            <span className="brand-ver mono">v2</span>
          </div>

          <button
            type="button"
            className={`resolve-drawer-btn ${sidebarOpen ? 'active' : ''}`}
            onClick={onToggleSidebar}
            title="Toggle Left Browser Drawer 切换左侧媒体/节点池"
          >
            <FolderIcon size={12} />
            <span>{leftDrawerLabel}</span>
          </button>

          <button
            type="button"
            className="resolve-drawer-btn"
            onClick={onQuickInbox}
            title="AI Director Canvas Inbox 框选派单 (I)"
          >
            <InboxIcon size={12} />
            <span>AI Inbox</span>
            {inboxCount > 0 && <span className="badge-count mono">{inboxCount}</span>}
          </button>
        </div>

        {/* Center: DaVinci-style Project / Timeline Selector */}
        <div className="topbar-center">
          <div className="project-switcher" ref={switcherRef}>
            <button
              type="button"
              className={`project-pill ${menuOpen ? 'open' : ''}`}
              onClick={() => setMenuOpen((v) => !v)}
              title={`${project.path} (${project.entryFile})`}
              aria-expanded={menuOpen}
            >
              <span className="project-name">{project.name}</span>
              <span className="project-meta-tag mono">
                {project.width}×{project.height} · {project.fps}p
              </span>
              <ChevronDownIcon size={11} />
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
                    <FolderIcon size={12} />
                    <span>Open Local File… 打开本地工程</span>
                  </span>
                  <span className="kbd">⌘O</span>
                </button>
              </div>
            )}
          </div>
        </div>

        {/* Right: Resolve Inspector Toggle + Precision Tools */}
        <div className="topbar-right">
          <button
            type="button"
            className="cmd-trigger-pill"
            onClick={onOpenPalette}
            title="Command Palette 命令面板 (Ctrl+K)"
          >
            <SearchIcon size={11} />
            <span className="kbd">⌘K</span>
          </button>

          <button
            type="button"
            className={`pill-btn ${transport.agentOnHold ? 'hold-active' : ''}`}
            onClick={onHoldToggle}
            title="Lock project against external MCP / Agent writes (H)"
          >
            {transport.agentOnHold ? <LockIcon size={11} /> : <UnlockIcon size={11} />}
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
            <DiffIcon size={11} />
            <span>Write-Back</span>
            {overrideCount > 0 && <span className="badge-count mono">{overrideCount}</span>}
          </button>

          <div className="topbar-sep" />

          <button
            type="button"
            className={`resolve-drawer-btn ${inspectorOpen ? 'active' : ''}`}
            onClick={onToggleInspector}
            title="Toggle Inspector 右侧检查器 (])"
          >
            <PanelRightIcon size={12} />
            <span>Inspector 检查器</span>
          </button>

          <button
            type="button"
            className="icon-btn"
            onClick={onToggleTheme}
            title={theme === 'dark' ? 'Switch to Light Theme' : 'Switch to Resolve Charcoal (Dark)'}
            aria-label="Toggle color theme"
          >
            {theme === 'dark' ? <SunIcon size={13} /> : <MoonIcon size={13} />}
          </button>

          <button
            type="button"
            className="pill-btn primary"
            onClick={onOpenExport}
            title="Quick Deliver / Export 快速导出"
          >
            <ExportIcon size={11} />
            <span>Deliver 导出</span>
          </button>
        </div>
      </header>

      {!trust.trusted && (
        <div className="trust-banner" role="alert">
          <div className="trust-banner-left">
            <span className="trust-banner-icon">
              <ShieldIcon size={13} />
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
