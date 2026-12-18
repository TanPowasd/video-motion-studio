import React, { useEffect, useRef, useState } from 'react';
import type { FrameProfileState } from '../ipc/types';
import type { StudioPage } from '../config/keybindings';
import {
  CubeIcon,
  ExportIcon,
  FilmIcon,
  FolderIcon,
  HelpIcon,
  MusicNoteIcon,
  SparkIcon,
} from './Icons';

export type ResolvePageId = StudioPage;

interface ResolvePageBarProps {
  activePage: StudioPage;
  perf: FrameProfileState;
  onSelectPage: (page: StudioPage) => void;
  onOpenDeliver: () => void;
  onOpenProjectManager: () => void;
  onOpenShortcuts: () => void;
}

const ColorWheelIcon: React.FC<{ size?: number }> = ({ size = 12 }) => (
  <svg width={size} height={size} viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.35">
    <circle cx="8" cy="5.2" r="2.6" />
    <circle cx="5.4" cy="10.2" r="2.6" />
    <circle cx="10.6" cy="10.2" r="2.6" />
  </svg>
);

const OverviewScreenIcon: React.FC<{ size?: number }> = ({ size = 12 }) => (
  <svg width={size} height={size} viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.4" strokeLinecap="round" strokeLinejoin="round">
    <rect x="2" y="2.8" width="12" height="8.4" rx="1.3" />
    <polygon points="6.8,5.3 10.2,7 6.8,8.7" fill="currentColor" stroke="none" />
    <line x1="5.2" y1="13.2" x2="10.8" y2="13.2" />
  </svg>
);

const PAGE_ITEMS: Array<{ id: StudioPage; label: string; keyHint: string; icon: React.ReactNode }> = [
  { id: 'edit', label: '剪辑', keyHint: '1', icon: <FilmIcon size={12} /> },
  { id: 'motion', label: '动效', keyHint: '2', icon: <SparkIcon size={12} /> },
  { id: 'color', label: '调色', keyHint: '3', icon: <ColorWheelIcon size={12} /> },
  { id: 'music', label: '音频', keyHint: '4', icon: <MusicNoteIcon size={12} /> },
  { id: 'forge3d', label: '3D', keyHint: '5', icon: <CubeIcon size={12} /> },
  { id: 'overview', label: '总览', keyHint: '6', icon: <OverviewScreenIcon size={12} /> },
];

const PASS_COLORS = ['#4c86c4', '#c94844', '#7a62b8', '#c78b36', '#348a74', '#6ec4ad'];

export const ResolvePageBar: React.FC<ResolvePageBarProps> = ({
  activePage,
  perf,
  onSelectPage,
  onOpenDeliver,
  onOpenProjectManager,
  onOpenShortcuts,
}) => {
  const [perfOpen, setPerfOpen] = useState(false);
  const popRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!perfOpen) return;
    const onDown = (e: MouseEvent) => {
      if (popRef.current && !popRef.current.contains(e.target as Node)) setPerfOpen(false);
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') setPerfOpen(false);
    };
    window.addEventListener('mousedown', onDown);
    window.addEventListener('keydown', onKey);
    return () => {
      window.removeEventListener('mousedown', onDown);
      window.removeEventListener('keydown', onKey);
    };
  }, [perfOpen]);

  const totalPassMicros = Math.max(1, perf.passes.reduce((acc, p) => acc + p.micros, 0));

  return (
    <footer className="resolve-pagebar" aria-label="底边工作区切换栏">
      <div className="resolve-pagebar-left" ref={popRef}>
        <span>Vmotion Studio</span>
        <button
          type="button"
          className={`perf-badge-btn mono ${perfOpen ? 'active' : ''}`}
          onClick={() => setPerfOpen((v) => !v)}
          title="查看实时 GPU 渲染帧耗时剖析"
        >
          <span>{perf.fps.toFixed(0)} FPS</span>
          <span style={{ color: 'var(--text-muted)' }}>·</span>
          <span>{(perf.totalMicros / 1000).toFixed(1)}ms</span>
        </button>

        {perfOpen && (
          <div className="perf-popover" role="dialog" aria-label="GPU 帧性能剖析">
            <div className="modal-head" style={{ padding: '7px 10px' }}>
              <strong style={{ fontSize: 11, color: 'var(--text-primary)' }}>GPU 实时帧剖析</strong>
              <span className="tag green mono">{perf.fps.toFixed(1)} FPS</span>
            </div>
            <div style={{ padding: 10, display: 'flex', flexDirection: 'column', gap: 8 }}>
              <div className="field-grid-3 mono">
                <div className="kpi-tile">
                  <span className="card-sub">帧耗时</span>
                  <span className="kpi-val">{(perf.totalMicros / 1000).toFixed(2)}ms</span>
                </div>
                <div className="kpi-tile">
                  <span className="card-sub">显存</span>
                  <span className="kpi-val">{perf.vramMb}MB</span>
                </div>
                <div className="kpi-tile">
                  <span className="card-sub">Draw</span>
                  <span className="kpi-val">{perf.drawCalls}</span>
                </div>
              </div>

              <div className="heatbar">
                {perf.passes.map((p, idx) => (
                  <div
                    key={p.name}
                    style={{
                      width: `${(p.micros / totalPassMicros) * 100}%`,
                      background: PASS_COLORS[idx % PASS_COLORS.length],
                    }}
                    title={`${p.name}: ${(p.micros / 1000).toFixed(2)} ms`}
                  />
                ))}
              </div>

              <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                {perf.passes.map((p, idx) => (
                  <div key={p.name} className="field-row">
                    <span style={{ display: 'inline-flex', alignItems: 'center', gap: 6, fontSize: 10.5 }}>
                      <span
                        style={{
                          width: 7,
                          height: 7,
                          borderRadius: 2,
                          background: PASS_COLORS[idx % PASS_COLORS.length],
                        }}
                      />
                      {p.name}
                    </span>
                    <span className="mono" style={{ fontSize: 10, color: 'var(--text-primary)' }}>
                      {(p.micros / 1000).toFixed(2)}ms
                    </span>
                  </div>
                ))}
              </div>
            </div>
          </div>
        )}
      </div>

      {/* Single Authoritative 6-Page Workspace Switcher */}
      <nav className="resolve-pagebar-center" aria-label="工作区页面">
        {PAGE_ITEMS.map((page) => {
          const active = activePage === page.id;
          return (
            <button
              key={page.id}
              type="button"
              className={`resolve-page-btn ${active ? 'active' : ''}`}
              onClick={() => onSelectPage(page.id)}
              title={`切换到 ${page.label} (${page.keyHint})`}
            >
              {page.icon}
              <span>{page.label}</span>
            </button>
          );
        })}
      </nav>

      <div className="resolve-pagebar-right">
        <button
          type="button"
          className="resolve-tl-tool"
          onClick={onOpenDeliver}
          title="导出与跨软件交付 (Ctrl+Shift+E)"
        >
          <ExportIcon size={11} />
          <span>交付导出</span>
        </button>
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
          title="快捷键速查 (?)"
          aria-label="快捷键"
        >
          <HelpIcon size={12} />
        </button>
      </div>
    </footer>
  );
};
