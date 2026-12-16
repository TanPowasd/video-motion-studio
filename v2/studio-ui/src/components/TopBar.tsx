import React, { useState } from 'react';
import type {
  PreviewScale,
  ProjectMeta,
  TransportState,
  WorkspaceMode,
  WorkspaceTrustState,
} from '../ipc/types';
import {
  CubeIcon,
  DiffIcon,
  ExportIcon,
  FilmIcon,
  FolderIcon,
  LockIcon,
  LoopIcon,
  MusicNoteIcon,
  PauseIcon,
  PlayIcon,
  RedoIcon,
  ShieldIcon,
  SparkIcon,
  StepBackIcon,
  StepFwdIcon,
  UndoIcon,
  UnlockIcon,
} from './Icons';

interface TopBarProps {
  project: ProjectMeta;
  workspace: WorkspaceMode;
  transport: TransportState;
  trust: WorkspaceTrustState;
  overrideCount: number;
  onWorkspaceChange: (mode: WorkspaceMode) => void;
  onOpenProject: (template?: string) => void;
  onPlayToggle: () => void;
  onLoopToggle: () => void;
  onStep: (delta: number) => void;
  onPreviewScale: (scale: PreviewScale) => void;
  onHoldToggle: () => void;
  onUndo: () => void;
  onRedo: () => void;
  onOpenWriteback: () => void;
  onOpenExport: () => void;
  onTrustWorkspace: () => void;
  onInspectTrust: () => void;
}

function formatTimecode(frame: number, fps: number): string {
  const safeFps = Math.max(1, Math.round(fps));
  const totalSec = Math.floor(frame / safeFps);
  const ff = frame % safeFps;
  const ss = totalSec % 60;
  const mm = Math.floor(totalSec / 60) % 60;
  const hh = Math.floor(totalSec / 3600);
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${pad(hh)}:${pad(mm)}:${pad(ss)}:${pad(ff)}`;
}

const WORKSPACES: Array<{
  id: WorkspaceMode;
  en: string;
  zh: string;
  icon: React.ReactNode;
}> = [
  { id: 'edit', en: 'Edit', zh: '剪辑', icon: <FilmIcon size={13} /> },
  { id: 'motion', en: 'Motion', zh: '动效', icon: <SparkIcon size={13} /> },
  { id: 'music', en: 'Music', zh: '音乐', icon: <MusicNoteIcon size={13} /> },
  { id: 'forge3d', en: '3D Forge', zh: '建模', icon: <CubeIcon size={13} /> },
];

const SCALES: PreviewScale[] = ['1/1', '1/2', '1/4'];

export const TopBar: React.FC<TopBarProps> = ({
  project,
  workspace,
  transport,
  trust,
  overrideCount,
  onWorkspaceChange,
  onOpenProject,
  onPlayToggle,
  onLoopToggle,
  onStep,
  onPreviewScale,
  onHoldToggle,
  onUndo,
  onRedo,
  onOpenWriteback,
  onOpenExport,
  onTrustWorkspace,
  onInspectTrust,
}) => {
  const [menuOpen, setMenuOpen] = useState(false);

  const beatWhole = Math.floor(transport.beat) + 1;
  const beatFrac = Math.floor((transport.beat % 1) * 4) + 1;

  return (
    <>
      <header className="topbar">
        <div className="topbar-group">
          <div className="brand-chip" title="Vmotion v2 Native Studio">
            <span className="brand-dot" />
            <span>VMOTION</span>
            <span className="mono" style={{ fontSize: 9.5, color: 'var(--accent-cyan)' }}>
              v2
            </span>
          </div>

          <div style={{ position: 'relative' }}>
            <button
              type="button"
              className="project-btn"
              onClick={() => setMenuOpen((v) => !v)}
              title={`${project.path} (${project.entryFile})`}
            >
              <FolderIcon size={13} />
              <span className="project-name">{project.name}</span>
            </button>
            {menuOpen && (
              <div
                style={{
                  position: 'absolute',
                  top: '100%',
                  left: 0,
                  marginTop: 4,
                  width: 210,
                  background: 'var(--bg-elevated)',
                  border: '1px solid var(--border-strong)',
                  borderRadius: 'var(--radius-sm)',
                  padding: 4,
                  zIndex: 40,
                  boxShadow: '0 12px 28px rgba(0,0,0,0.55)',
                  display: 'flex',
                  flexDirection: 'column',
                  gap: 2,
                }}
              >
                <button
                  type="button"
                  className="tree-item"
                  onClick={() => {
                    setMenuOpen(false);
                    onOpenProject();
                  }}
                >
                  <span>Open Folder… 打开工程</span>
                </button>
                <div style={{ height: 1, background: 'var(--border)', margin: '2px 0' }} />
                {[
                  { tpl: 'tsx-pv', label: 'Init · TSX Motion PV' },
                  { tpl: 'nle-edit', label: 'Init · Multi-Track NLE' },
                  { tpl: 'music-pv', label: 'Init · AI Music Song' },
                  { tpl: 'model3d', label: 'Init · 3D Forge Rig' },
                ].map((item) => (
                  <button
                    key={item.tpl}
                    type="button"
                    className="tree-item"
                    onClick={() => {
                      setMenuOpen(false);
                      onOpenProject(item.tpl);
                    }}
                  >
                    <span>{item.label}</span>
                  </button>
                ))}
              </div>
            )}
          </div>

          <nav className="mode-tabs" aria-label="Workspace modes">
            {WORKSPACES.map((tab) => (
              <button
                key={tab.id}
                type="button"
                className={`mode-tab ${workspace === tab.id ? 'active' : ''}`}
                onClick={() => onWorkspaceChange(tab.id)}
              >
                {tab.icon}
                <span>{tab.en}</span>
                <span className="zh">{tab.zh}</span>
              </button>
            ))}
          </nav>
        </div>

        <div className="topbar-group">
          <div className="transport-bar">
            <button
              type="button"
              className="icon-btn"
              onClick={() => onStep(-1)}
              title="Previous Frame 上一帧 (←)"
            >
              <StepBackIcon size={13} />
            </button>
            <button
              type="button"
              className={`icon-btn ${transport.playing ? 'play-active' : ''}`}
              onClick={onPlayToggle}
              title="Play / Pause 播放/暂停 (Space)"
            >
              {transport.playing ? <PauseIcon size={13} /> : <PlayIcon size={13} />}
            </button>
            <button
              type="button"
              className="icon-btn"
              onClick={() => onStep(1)}
              title="Next Frame 下一帧 (→)"
            >
              <StepFwdIcon size={13} />
            </button>
            <button
              type="button"
              className={`icon-btn ${transport.loop ? 'active' : ''}`}
              onClick={onLoopToggle}
              title="Loop 循环播放"
            >
              <LoopIcon size={13} />
            </button>

            <div className="timecode-readout mono">
              <span className="tc-main">{formatTimecode(transport.frame, transport.fps)}</span>
              <span className="tc-sub">F{String(transport.frame).padStart(4, '0')}</span>
              <span className="tc-sub">
                B{String(beatWhole).padStart(2, '0')}.{beatFrac}
              </span>
            </div>

            <div className="scale-group" title="Preview Resolution Scale 预览分辨率">
              {SCALES.map((s) => (
                <button
                  key={s}
                  type="button"
                  className={`scale-btn mono ${transport.previewScale === s ? 'active' : ''}`}
                  onClick={() => onPreviewScale(s)}
                >
                  {s}
                </button>
              ))}
            </div>
          </div>
        </div>

        <div className="topbar-group">
          <button
            type="button"
            className={`pill-btn ${transport.agentOnHold ? 'hold-active' : ''}`}
            onClick={onHoldToggle}
            title="Lock project against external MCP / Agent writes (H)"
          >
            {transport.agentOnHold ? <LockIcon size={12} /> : <UnlockIcon size={12} />}
            <span className="mono" style={{ fontSize: 10.5 }}>
              {transport.agentOnHold ? 'HOLD ON 锁定' : 'AGENT_ON_HOLD'}
            </span>
          </button>

          <button
            type="button"
            className="icon-btn"
            disabled={!transport.canUndo}
            onClick={onUndo}
            title={transport.undoLabel ? `Undo: ${transport.undoLabel} (Ctrl+Z)` : 'Undo (Ctrl+Z)'}
          >
            <UndoIcon size={13} />
          </button>
          <button
            type="button"
            className="icon-btn"
            disabled={!transport.canRedo}
            onClick={onRedo}
            title={transport.redoLabel ? `Redo: ${transport.redoLabel}` : 'Redo (Ctrl+Shift+Z)'}
          >
            <RedoIcon size={13} />
          </button>

          <button
            type="button"
            className="pill-btn cyan"
            onClick={onOpenWriteback}
            title="Review oxc AST source write-back diff"
          >
            <DiffIcon size={12} />
            <span>Write-Back 写回</span>
            {overrideCount > 0 && <span className="badge-count">{overrideCount}</span>}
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
            <ShieldIcon size={14} />
            <span>
              <strong>Untrusted Workspace 未信任工作区</strong> —{' '}
              {trust.reason ?? 'PythonLayer / WebLayer execution is sandbox-blocked.'}
            </span>
            <span className="mono" style={{ opacity: 0.78 }}>
              {trust.workspacePath}
            </span>
          </div>
          <div className="topbar-group">
            <button type="button" className="pill-btn" onClick={onInspectTrust}>
              Details 详情
            </button>
            <button type="button" className="pill-btn primary" onClick={onTrustWorkspace}>
              Trust Workspace 信任
            </button>
          </div>
        </div>
      )}
    </>
  );
};
