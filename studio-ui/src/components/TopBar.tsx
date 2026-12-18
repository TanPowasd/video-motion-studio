import React, { useEffect, useRef, useState } from 'react';
import type {
  ProjectMeta,
  TransportState,
  WorkspaceTrustState,
} from '../ipc/types';
import type { LeftPaneTab } from './MediaPoolPane';
import {
  ChevronDownIcon,
  ExportIcon,
  FilmIcon,
  FolderIcon,
  InboxIcon,
  PanelRightIcon,
  RedoIcon,
  ShieldIcon,
  SparkIcon,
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
  { template: 'nle-empty', title: '新建空白剪辑工程', subtitle: '1080p 60fps 空白媒体池，直接导入素材剪辑', tag: '空白' },
  { template: 'nle-edit', title: '多轨剪辑与调色示例', subtitle: '内置多轨切剪、抠像与三色轮示例', tag: '剪辑' },
  { template: 'tsx-pv', title: 'world.execute(me);', subtitle: 'AI 代码动效 PV 示例', tag: '动效' },
  { template: 'music-pv', title: 'AI 音乐编曲示例', subtitle: '步进音序器、钢琴卷帘与混音台', tag: '音乐' },
  { template: 'model3d', title: 'Aegis 机甲 3D 示例', subtitle: '参数化建模与 Blender 导出', tag: '3D' },
];

interface TopBarProps {
  project: ProjectMeta;
  leftTab: LeftPaneTab;
  transport: TransportState;
  trust: WorkspaceTrustState;
  inspectorOpen: boolean;
  zenMode: boolean;
  onLeftTabChange: (tab: LeftPaneTab) => void;
  onToggleInspector: () => void;
  onToggleZen: () => void;
  onOpenProject: (template?: string) => void;
  onUndo: () => void;
  onRedo: () => void;
  onOpenExport: () => void;
  onTrustWorkspace: () => void;
  onInspectTrust: () => void;
}

export const TopBar: React.FC<TopBarProps> = ({
  project,
  leftTab,
  transport,
  trust,
  inspectorOpen,
  zenMode,
  onLeftTabChange,
  onToggleInspector,
  onToggleZen,
  onOpenProject,
  onUndo,
  onRedo,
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

  return (
    <>
      <header className="topbar">
        {/* Left: Quiet DaVinci Resolve 20 Left-Pane Switcher */}
        <div className="topbar-left">
          <button
            type="button"
            className={`dr-top-tab ${leftTab === 'media' ? 'active' : ''}`}
            onClick={() => onLeftTabChange('media')}
          >
            <FolderIcon size={11} />
            <span>媒体池</span>
          </button>
          <button
            type="button"
            className={`dr-top-tab ${leftTab === 'titles' ? 'active' : ''}`}
            onClick={() => onLeftTabChange('titles')}
          >
            <SparkIcon size={11} />
            <span>字幕与调整层</span>
          </button>
          <button
            type="button"
            className={`dr-top-tab ${leftTab === 'ae' ? 'active' : ''}`}
            onClick={() => onLeftTabChange('ae')}
          >
            <SparkIcon size={11} />
            <span>AE 特效</span>
          </button>
          <button
            type="button"
            className={`dr-top-tab ${leftTab === 'nodes' ? 'active' : ''}`}
            onClick={() => onLeftTabChange('nodes')}
          >
            <FilmIcon size={11} />
            <span>节点</span>
          </button>
          <button
            type="button"
            className={`dr-top-tab ${leftTab === 'ai' ? 'active' : ''}`}
            onClick={() => onLeftTabChange('ai')}
          >
            <InboxIcon size={11} />
            <span>AI 协同 · MCP</span>
          </button>
        </div>

        {/* Center: Quiet DaVinci Project Title */}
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
              <ChevronDownIcon size={10} />
            </button>

            {menuOpen && (
              <div className="popover-menu" role="menu">
                <div className="popover-section-label">新建与示例</div>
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
                  <span className="kbd">Ctrl O</span>
                </button>
              </div>
            )}
          </div>
        </div>

        {/* Right: Quiet Monochrome DaVinci Controls (Quick Export / Fullscreen / Inspector) */}
        <div className="topbar-right">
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

          <div className="topbar-sep" />

          <button type="button" className="dr-top-tab" onClick={onOpenExport} title="快速导出 MP4 / ProRes / 音频">
            <ExportIcon size={11} />
            <span>快速导出</span>
          </button>
          <button
            type="button"
            className={`dr-top-tab ${zenMode ? 'active' : ''}`}
            onClick={onToggleZen}
            title="全屏审片 (Tab)"
          >
            <ZenIcon size={11} />
            <span>全屏</span>
          </button>
          <button
            type="button"
            className={`dr-top-tab ${inspectorOpen ? 'active' : ''}`}
            onClick={onToggleInspector}
            title="展开或收起右侧检查器 (])"
          >
            <PanelRightIcon size={11} />
            <span>检查器</span>
          </button>
        </div>
      </header>

      {!trust.trusted && (
        <div className="trust-banner" role="alert">
          <div className="trust-banner-left">
            <span className="trust-banner-icon">
              <ShieldIcon size={12} />
            </span>
            <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
              安全预览模式：外部目录已禁用脚本与越界读取 ({trust.workspacePath})
            </span>
          </div>
          <div className="topbar-group">
            <button type="button" className="pill-btn" onClick={onInspectTrust}>
              详情
            </button>
            <button type="button" className="pill-btn primary" onClick={onTrustWorkspace}>
              信任目录
            </button>
          </div>
        </div>
      )}
    </>
  );
};
