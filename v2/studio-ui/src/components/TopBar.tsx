import React, { useEffect, useRef, useState } from 'react';
import type {
  ProjectMeta,
  TransportState,
  WorkspaceTrustState,
} from '../ipc/types';
import type { ResolvePageId } from './ResolvePageBar';
import {
  ChevronDownIcon,
  CubeIcon,
  DiffIcon,
  ExportIcon,
  FilmIcon,
  FolderIcon,
  HelpIcon,
  MoonIcon,
  MusicNoteIcon,
  PanelBottomIcon,
  PanelRightIcon,
  RedoIcon,
  SearchIcon,
  ShieldIcon,
  SparkIcon,
  SunIcon,
  UndoIcon,
  ZenIcon,
} from './Icons';

export type StudioTheme = 'dark' | 'light';

export const SHOWCASE_PRESETS: Array<{
  template: string;
  title: string;
  subtitle: string;
  tag: string;
}> = [
  { template: 'tsx-pv', title: 'world.execute(me);', subtitle: 'TSX 音画同步 PV 示例', tag: '动效' },
  { template: 'geometry', title: 'Monolith 2D+3D', subtitle: '几何动态与排版宣传片', tag: '几何' },
  { template: 'nle-edit', title: '多轨剪辑示例', subtitle: '多轨切剪、抠像与三色轮调色', tag: '剪辑' },
  { template: 'music-pv', title: '音乐编曲示例', subtitle: '步进音序器、钢琴卷帘与混音台', tag: '音乐' },
  { template: 'model3d', title: 'Aegis 机甲 3D', subtitle: '参数化建模、骨骼与 Blender 导出', tag: '3D' },
];

const ColorIcon: React.FC<{ size?: number }> = ({ size = 14 }) => (
  <svg width={size} height={size} viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.45">
    <circle cx="8" cy="5.2" r="2.6" />
    <circle cx="5.4" cy="10.2" r="2.6" />
    <circle cx="10.6" cy="10.2" r="2.6" />
  </svg>
);

const MODES: Array<{ id: ResolvePageId; label: string; icon: React.ReactNode }> = [
  { id: 'edit', label: '剪辑', icon: <FilmIcon size={14} /> },
  { id: 'motion', label: '动效', icon: <SparkIcon size={14} /> },
  { id: 'color', label: '调色', icon: <ColorIcon size={14} /> },
  { id: 'music', label: '音乐', icon: <MusicNoteIcon size={14} /> },
  { id: 'forge3d', label: '建模', icon: <CubeIcon size={14} /> },
];

interface TopBarProps {
  project: ProjectMeta;
  activePage: ResolvePageId;
  transport: TransportState;
  trust: WorkspaceTrustState;
  overrideCount: number;
  theme: StudioTheme;
  sidebarOpen: boolean;
  inspectorOpen: boolean;
  bottomOpen: boolean;
  zenMode: boolean;
  onSelectPage: (page: ResolvePageId) => void;
  onToggleSidebar: () => void;
  onToggleInspector: () => void;
  onToggleBottom: () => void;
  onToggleZen: () => void;
  onOpenProject: (template?: string) => void;
  onHoldToggle: () => void;
  onUndo: () => void;
  onRedo: () => void;
  onOpenWriteback: () => void;
  onOpenExport: () => void;
  onOpenHome: () => void;
  onOpenMcp: () => void;
  onToggleTheme: () => void;
  onOpenPalette: () => void;
  onOpenShortcuts: () => void;
  onTrustWorkspace: () => void;
  onInspectTrust: () => void;
}

export const TopBar: React.FC<TopBarProps> = ({
  project,
  activePage,
  transport,
  trust,
  overrideCount,
  theme,
  sidebarOpen,
  inspectorOpen,
  bottomOpen,
  zenMode,
  onSelectPage,
  onToggleSidebar,
  onToggleInspector,
  onToggleBottom,
  onToggleZen,
  onOpenProject,
  onHoldToggle,
  onUndo,
  onRedo,
  onOpenWriteback,
  onOpenExport,
  onOpenHome,
  onOpenMcp,
  onToggleTheme,
  onOpenPalette,
  onOpenShortcuts,
  onTrustWorkspace,
  onInspectTrust,
}) => {
  const [projMenuOpen, setProjMenuOpen] = useState(false);
  const [moreOpen, setMoreOpen] = useState(false);
  const projRef = useRef<HTMLDivElement | null>(null);
  const moreRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!projMenuOpen && !moreOpen) return;
    const onDown = (e: MouseEvent) => {
      if (projRef.current && !projRef.current.contains(e.target as Node)) setProjMenuOpen(false);
      if (moreRef.current && !moreRef.current.contains(e.target as Node)) setMoreOpen(false);
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        setProjMenuOpen(false);
        setMoreOpen(false);
      }
    };
    window.addEventListener('mousedown', onDown);
    window.addEventListener('keydown', onKey);
    return () => {
      window.removeEventListener('mousedown', onDown);
      window.removeEventListener('keydown', onKey);
    };
  }, [projMenuOpen, moreOpen]);

  return (
    <>
      <header className="topbar">
        {/* Left: V1 Iconic Ring Logo (opens Project Home) + Project Switcher */}
        <div className="topbar-left">
          <button
            type="button"
            className="st-logo"
            onClick={onOpenHome}
            title="返回项目首页与新建向导"
            aria-label="项目首页"
          >
            <i />
          </button>

          <div className="project-switcher" ref={projRef}>
            <button
              type="button"
              className={`project-pill ${projMenuOpen ? 'open' : ''}`}
              onClick={() => setProjMenuOpen((v) => !v)}
              title={`${project.path} (${project.entryFile})`}
              aria-expanded={projMenuOpen}
            >
              <span className="project-name">{project.name}</span>
              <span className="project-meta-tag mono">{project.fps}fps</span>
              <ChevronDownIcon size={12} />
            </button>

            {projMenuOpen && (
              <div className="popover-menu" role="menu">
                <div className="popover-section-label">示例工程</div>
                {SHOWCASE_PRESETS.map((preset) => (
                  <button
                    key={preset.template}
                    type="button"
                    className="popover-item"
                    role="menuitem"
                    onClick={() => {
                      setProjMenuOpen(false);
                      onOpenProject(preset.template);
                    }}
                  >
                    <span className="popover-item-main">
                      <strong style={{ fontWeight: 500, color: 'var(--text-primary)' }}>{preset.title}</strong>
                      <span className="popover-item-sub">{preset.subtitle}</span>
                    </span>
                    <span className="tag">{preset.tag}</span>
                  </button>
                ))}
                <div className="popover-divider" />
                <button
                  type="button"
                  className="popover-item"
                  role="menuitem"
                  onClick={() => {
                    setProjMenuOpen(false);
                    onOpenProject();
                  }}
                >
                  <span style={{ display: 'inline-flex', alignItems: 'center', gap: 8, color: 'var(--text-primary)' }}>
                    <FolderIcon size={13} />
                    <span>打开本地工程…</span>
                  </span>
                  <span className="kbd">Ctrl O</span>
                </button>
              </div>
            )}
          </div>
        </div>

        {/* Center: V1 Iconic White-Pill Mode Switcher */}
        <nav className="topbar-center" aria-label="创作模式">
          <div className="st-mode-pill" role="tablist">
            {MODES.map((m) => {
              const active = activePage === m.id;
              return (
                <button
                  key={m.id}
                  type="button"
                  role="tab"
                  aria-selected={active}
                  className={`st-mode-btn ${active ? 'active' : ''}`}
                  onClick={() => onSelectPage(m.id)}
                >
                  {m.icon}
                  <span>{m.label}</span>
                </button>
              );
            })}
          </div>
        </nav>

        {/* Right: Mint AI/MCP Connect Pill + Undo/Redo + More (...) + Solid Coral Export */}
        <div className="topbar-right">
          <button
            type="button"
            className={`st-pill ${transport.agentOnHold ? 'held' : ''}`}
            onClick={onOpenMcp}
            title="查看 MCP 配置、复制工程路径或暂停 AI 修改"
          >
            <i className="st-dot" />
            <span>{transport.agentOnHold ? '已暂停 AI' : '连接 AI · MCP'}</span>
          </button>

          {overrideCount > 0 && (
            <button
              type="button"
              className="pill-btn cyan"
              onClick={onOpenWriteback}
              title="查看并回写属性改动到源码"
            >
              <DiffIcon size={12} />
              <span>写回源码</span>
              <span className="badge-count">{overrideCount}</span>
            </button>
          )}

          <div className="topbar-group">
            <button
              type="button"
              className="icon-btn"
              disabled={!transport.canUndo}
              onClick={onUndo}
              title={transport.undoLabel ? `撤销：${transport.undoLabel} (Ctrl+Z)` : '撤销 (Ctrl+Z)'}
              aria-label="撤销"
            >
              <UndoIcon size={15} />
            </button>
            <button
              type="button"
              className="icon-btn"
              disabled={!transport.canRedo}
              onClick={onRedo}
              title={transport.redoLabel ? `重做：${transport.redoLabel} (Ctrl+Shift+Z)` : '重做 (Ctrl+Shift+Z)'}
              aria-label="重做"
            >
              <RedoIcon size={15} />
            </button>
          </div>

          <div className="st-more" ref={moreRef}>
            <button
              type="button"
              className={`icon-btn ${moreOpen ? 'active' : ''}`}
              onClick={() => setMoreOpen((v) => !v)}
              title="更多视图与工具"
              aria-label="更多"
            >
              <span style={{ fontSize: 16, letterSpacing: 1, lineHeight: 1 }}>···</span>
            </button>

            {moreOpen && (
              <div className="popover-menu align-right" role="menu">
                <button
                  type="button"
                  className="popover-item"
                  onClick={() => {
                    setMoreOpen(false);
                    onOpenHome();
                  }}
                >
                  <span style={{ display: 'inline-flex', alignItems: 'center', gap: 8 }}>
                    <FolderIcon size={13} /> 项目首页与新建向导
                  </span>
                </button>
                <button
                  type="button"
                  className="popover-item"
                  onClick={() => {
                    setMoreOpen(false);
                    onHoldToggle();
                  }}
                >
                  <span style={{ display: 'inline-flex', alignItems: 'center', gap: 8 }}>
                    <ShieldIcon size={13} /> {transport.agentOnHold ? '恢复 AI 写入' : '暂停 AI 写入 (Hold)'}
                  </span>
                  <span className="kbd">H</span>
                </button>
                <button
                  type="button"
                  className="popover-item"
                  onClick={() => {
                    setMoreOpen(false);
                    onOpenPalette();
                  }}
                >
                  <span style={{ display: 'inline-flex', alignItems: 'center', gap: 8 }}>
                    <SearchIcon size={13} /> 命令面板
                  </span>
                  <span className="kbd">Ctrl K</span>
                </button>
                <button
                  type="button"
                  className="popover-item"
                  onClick={() => {
                    setMoreOpen(false);
                    onOpenWriteback();
                  }}
                >
                  <span style={{ display: 'inline-flex', alignItems: 'center', gap: 8 }}>
                    <DiffIcon size={13} /> 写回源码 Diff
                  </span>
                </button>
                <div className="popover-divider" />
                <button type="button" className="popover-item" onClick={onToggleSidebar}>
                  <span style={{ display: 'inline-flex', alignItems: 'center', gap: 8 }}>
                    <FolderIcon size={13} /> 左侧面板
                  </span>
                  <span className="tag">{sidebarOpen ? '开' : '关'}</span>
                </button>
                <button type="button" className="popover-item" onClick={onToggleInspector}>
                  <span style={{ display: 'inline-flex', alignItems: 'center', gap: 8 }}>
                    <PanelRightIcon size={13} /> 右侧检查器
                  </span>
                  <span className="tag">{inspectorOpen ? '开' : '关'}</span>
                </button>
                <button type="button" className="popover-item" onClick={onToggleBottom}>
                  <span style={{ display: 'inline-flex', alignItems: 'center', gap: 8 }}>
                    <PanelBottomIcon size={13} /> 底部时间轴
                  </span>
                  <span className="tag">{bottomOpen ? '开' : '关'}</span>
                </button>
                <button
                  type="button"
                  className="popover-item"
                  onClick={() => {
                    setMoreOpen(false);
                    onToggleZen();
                  }}
                >
                  <span style={{ display: 'inline-flex', alignItems: 'center', gap: 8 }}>
                    <ZenIcon size={13} /> {zenMode ? '退出专注审片' : '专注审片模式'}
                  </span>
                  <span className="kbd">Tab</span>
                </button>
                <div className="popover-divider" />
                <button type="button" className="popover-item" onClick={onToggleTheme}>
                  <span style={{ display: 'inline-flex', alignItems: 'center', gap: 8 }}>
                    {theme === 'dark' ? <SunIcon size={13} /> : <MoonIcon size={13} />}
                    {theme === 'dark' ? '切换浅色纸感主题' : '切换深色石墨主题'}
                  </span>
                </button>
                <button
                  type="button"
                  className="popover-item"
                  onClick={() => {
                    setMoreOpen(false);
                    onOpenShortcuts();
                  }}
                >
                  <span style={{ display: 'inline-flex', alignItems: 'center', gap: 8 }}>
                    <HelpIcon size={13} /> 快捷键说明
                  </span>
                  <span className="kbd">?</span>
                </button>
              </div>
            )}
          </div>

          <button type="button" className="st-export-btn" onClick={onOpenExport} title="导出视频、音频或 3D 资产">
            <ExportIcon size={14} />
            <span>导出</span>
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
              <strong>安全预览模式</strong> — 当前工程目录尚未信任，已禁用脚本与外部资产读取
            </span>
          </div>
          <div className="topbar-group">
            <button type="button" className="pill-btn" onClick={onInspectTrust}>
              查看详情
            </button>
            <button type="button" className="pill-btn primary" onClick={onTrustWorkspace}>
              信任此目录
            </button>
          </div>
        </div>
      )}
    </>
  );
};
