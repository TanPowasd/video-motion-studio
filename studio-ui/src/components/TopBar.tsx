import React, { useEffect, useRef, useState } from 'react';
import type {
  ProjectMeta,
  TransportState,
  WorkspaceTrustState,
} from '../ipc/types';
import { STUDIO_PAGES, type StudioPage } from '../config/keybindings';
import {
  ChevronDownIcon,
  DiffIcon,
  ExportIcon,
  FolderIcon,
  InboxIcon,
  LockIcon,
  PanelBottomIcon,
  PanelLeftIcon,
  PanelRightIcon,
  RedoIcon,
  SearchIcon,
  ShieldIcon,
  UndoIcon,
  UnlockIcon,
  ZenIcon,
} from './Icons';

export type StudioTheme = 'dark' | 'light';

export const SHOWCASE_PRESETS: Array<{
  template: string;
  title: string;
  subtitle: string;
  tag: string;
}> = [
  { template: 'nle-empty', title: '新建空白剪辑工程', subtitle: '1080p 60fps 空白媒体池，直接导入素材剪辑', tag: '空白' },
  { template: 'nle-edit', title: '多轨剪辑与调色示例', subtitle: '内置多轨切剪、抠像与三色轮示例', tag: '剪辑' },
  { template: 'tsx-pv', title: 'world.execute(me);', subtitle: 'AI 代码动效 PV 示例', tag: '动效' },
  { template: 'music-pv', title: 'AI 音乐编曲示例', subtitle: '步进音序器、钢琴卷帘与混音台', tag: '音乐' },
  { template: 'model3d', title: 'Aegis 机甲 3D 示例', subtitle: '参数化建模与 Blender 导出', tag: '3D' },
];

interface TopBarProps {
  project: ProjectMeta;
  activePage: StudioPage;
  transport: TransportState;
  trust: WorkspaceTrustState;
  pendingInboxCount: number;
  hasInboxQuestion: boolean;
  overridesCount: number;
  leftOpen: boolean;
  bottomOpen: boolean;
  rightOpen: boolean;
  copilotOpen: boolean;
  zenMode: boolean;
  onOpenProject: (template?: string) => void;
  onUndo: () => void;
  onRedo: () => void;
  onOpenCopilot: () => void;
  onOpenWriteback: () => void;
  onToggleHold: () => void;
  onToggleLeft: () => void;
  onToggleBottom: () => void;
  onToggleRight: () => void;
  onToggleZen: () => void;
  onOpenPalette: () => void;
  onOpenExport: () => void;
  onTrustWorkspace: () => void;
  onInspectTrust: () => void;
}

export const TopBar: React.FC<TopBarProps> = ({
  project,
  activePage,
  transport,
  trust,
  pendingInboxCount,
  hasInboxQuestion,
  overridesCount,
  leftOpen,
  bottomOpen,
  rightOpen,
  copilotOpen,
  zenMode,
  onOpenProject,
  onUndo,
  onRedo,
  onOpenCopilot,
  onOpenWriteback,
  onToggleHold,
  onToggleLeft,
  onToggleBottom,
  onToggleRight,
  onToggleZen,
  onOpenPalette,
  onOpenExport,
  onTrustWorkspace,
  onInspectTrust,
}) => {
  const [menuOpen, setMenuOpen] = useState(false);
  const switcherRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!menuOpen) return;
    const onDown = (e: MouseEvent) => {
      if (switcherRef.current && !switcherRef.current.contains(e.target as Node)) setMenuOpen(false);
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') setMenuOpen(false);
    };
    window.addEventListener('mousedown', onDown);
    window.addEventListener('keydown', onKey);
    return () => {
      window.removeEventListener('mousedown', onDown);
      window.removeEventListener('keydown', onKey);
    };
  }, [menuOpen]);

  const pageLabel = STUDIO_PAGES.find((p) => p.id === activePage)?.label ?? '剪辑';

  return (
    <>
      <header className="topbar">
        {/* Left: Brand + Project Switcher + Shared Undo/Redo */}
        <div className="topbar-left">
          <span className="brand-mark" title="Vmotion Studio v2">
            V
          </span>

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
              <ChevronDownIcon size={10} />
            </button>

            {menuOpen && (
              <div className="popover-menu" role="menu">
                <div className="popover-section-label">新建与示例工程</div>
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
                    setMenuOpen(false);
                    onOpenProject();
                  }}
                >
                  <span style={{ display: 'inline-flex', alignItems: 'center', gap: 7, color: 'var(--text-primary)' }}>
                    <FolderIcon size={12} />
                    <span>打开本地工程…</span>
                  </span>
                  <span className="kbd">Ctrl+O</span>
                </button>
              </div>
            )}
          </div>

          <div className="topbar-sep" />

          <button
            type="button"
            className="icon-btn"
            disabled={!transport.canUndo}
            onClick={onUndo}
            title={transport.undoLabel ? `撤销：${transport.undoLabel} (Ctrl+Z)` : '撤销 (Ctrl+Z)'}
            aria-label="撤销"
          >
            <UndoIcon size={12} />
          </button>
          <button
            type="button"
            className="icon-btn"
            disabled={!transport.canRedo}
            onClick={onRedo}
            title={transport.redoLabel ? `重做：${transport.redoLabel} (Ctrl+Shift+Z)` : '重做 (Ctrl+Shift+Z)'}
            aria-label="重做"
          >
            <RedoIcon size={12} />
          </button>
        </div>

        {/* Center: Quiet Active Context Indicator */}
        <div className="topbar-center">
          <span className="tag" style={{ background: 'var(--bg-input)', color: 'var(--text-secondary)' }}>
            {pageLabel}工作区
          </span>
          <span className="mono" style={{ fontSize: 10, color: 'var(--text-muted)' }}>
            {project.entryFile}
          </span>
        </div>

        {/* Right: First-Class AI Co-Edit Capsule + Layout Toggles + Global Actions */}
        <div className="topbar-right">
          <div className="ai-capsule" role="group" aria-label="AI 协同状态">
            <button
              type="button"
              className={`ai-cap-btn ${hasInboxQuestion ? 'warn' : copilotOpen ? 'active' : ''}`}
              onClick={onOpenCopilot}
              title="打开右侧 AI 协同与画布批注流"
            >
              <InboxIcon size={11} />
              <span>AI 协同</span>
              {pendingInboxCount > 0 && <span className="ai-cap-badge">{pendingInboxCount}</span>}
            </button>

            <button
              type="button"
              className={`ai-cap-btn ${overridesCount > 0 ? 'active' : ''}`}
              onClick={onOpenWriteback}
              title="审阅可视化微调并写回源码 (Ctrl+Shift+W)"
            >
              <DiffIcon size={11} />
              <span>写回</span>
              {overridesCount > 0 && <span className="ai-cap-badge">{overridesCount}</span>}
            </button>

            <button
              type="button"
              className={`ai-cap-btn ${transport.agentOnHold ? 'hold' : ''}`}
              onClick={onToggleHold}
              title={
                transport.agentOnHold
                  ? '已暂停外部 AI 写入 · 点击恢复 (H)'
                  : '允许外部 AI 写入 · 点击锁定防覆盖 (H)'
              }
            >
              {transport.agentOnHold ? <LockIcon size={11} /> : <UnlockIcon size={11} />}
              <span>{transport.agentOnHold ? 'AI 已锁' : 'AI 锁'}</span>
            </button>
          </div>

          <div className="panel-toggle-group" role="group" aria-label="面板显隐">
            <button
              type="button"
              className={`panel-toggle-btn ${leftOpen ? 'active' : ''}`}
              onClick={onToggleLeft}
              title="展开 / 折叠左侧栏 (\)"
              aria-label="切换左侧栏"
            >
              <PanelLeftIcon size={12} />
            </button>
            <button
              type="button"
              className={`panel-toggle-btn ${bottomOpen ? 'active' : ''}`}
              onClick={onToggleBottom}
              title="展开 / 折叠底部栏 ([)"
              aria-label="切换底部栏"
            >
              <PanelBottomIcon size={12} />
            </button>
            <button
              type="button"
              className={`panel-toggle-btn ${rightOpen ? 'active' : ''}`}
              onClick={onToggleRight}
              title="展开 / 折叠右侧检查器 (])"
              aria-label="切换右侧检查器"
            >
              <PanelRightIcon size={12} />
            </button>
          </div>

          <button
            type="button"
            className="icon-btn"
            onClick={onOpenPalette}
            title="命令面板 (Ctrl+K)"
            aria-label="命令面板"
          >
            <SearchIcon size={12} />
          </button>

          <button
            type="button"
            className={`icon-btn ${zenMode ? 'active' : ''}`}
            onClick={onToggleZen}
            title="全屏沉浸审片 (Tab)"
            aria-label="全屏审片"
          >
            <ZenIcon size={12} />
          </button>

          <button
            type="button"
            className="pill-btn primary"
            onClick={onOpenExport}
            title="导出 MP4 / GLB / 音频 / 非编工程 (Ctrl+Shift+E)"
          >
            <ExportIcon size={11} />
            <span>导出</span>
          </button>
        </div>
      </header>

      {!trust.trusted && (
        <div className="trust-banner" role="alert">
          <div className="trust-banner-left">
            <span className="trust-banner-icon">
              <ShieldIcon size={11} />
            </span>
            <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
              安全预览模式：已限制脚本与越界读取（{trust.workspacePath}）
            </span>
          </div>
          <div className="topbar-group">
            <button type="button" className="resolve-tl-tool" onClick={onInspectTrust}>
              查看详情
            </button>
            <button
              type="button"
              className="pill-btn primary"
              style={{ height: 20, padding: '0 8px', fontSize: 10 }}
              onClick={onTrustWorkspace}
            >
              信任此目录
            </button>
          </div>
        </div>
      )}
    </>
  );
};
