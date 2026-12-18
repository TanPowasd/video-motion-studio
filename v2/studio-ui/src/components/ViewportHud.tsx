import React from 'react';
import type { PreviewScale, TransportState, ViewportTool } from '../ipc/types';
import {
  BoxIcon,
  BrushIcon,
  CloseIcon,
  CursorIcon,
  InboxIcon,
  LoopIcon,
  OrbitIcon,
  PauseIcon,
  PlayIcon,
  SafeFrameIcon,
  SendIcon,
  StepBackIcon,
  StepFwdIcon,
  ZenIcon,
} from './Icons';

const QUICK_INTENT_CHIPS = [
  '避让遮挡',
  '提高对比度',
  '精修字号排版',
  '增强光影氛围',
  '节拍提速',
];

const SCALES: PreviewScale[] = ['1/1', '1/2', '1/4'];

export function formatTimecode(frame: number, fps: number): string {
  const safeFps = Math.max(1, Math.round(fps));
  const totalSec = Math.floor(frame / safeFps);
  const ff = frame % safeFps;
  const ss = totalSec % 60;
  const mm = Math.floor(totalSec / 60) % 60;
  const hh = Math.floor(totalSec / 3600);
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${pad(hh)}:${pad(mm)}:${pad(ss)}:${pad(ff)}`;
}

interface ViewportAiPopoverProps {
  tool: ViewportTool;
  hasMask: boolean;
  promptText: string;
  inputRef: React.RefObject<HTMLInputElement | null>;
  onPromptChange: (val: string) => void;
  onAppendChip: (chip: string) => void;
  onSubmitInbox: (e: React.FormEvent) => void;
  onCancelMask: () => void;
}

export const ViewportAiPopover: React.FC<ViewportAiPopoverProps> = ({
  tool,
  hasMask,
  promptText,
  inputRef,
  onPromptChange,
  onAppendChip,
  onSubmitInbox,
  onCancelMask,
}) => {
  if (tool !== 'box' && tool !== 'brush') return null;

  return (
    <form className="vp-ai-popover" onSubmit={onSubmitInbox}>
      <div className="field-row">
        <div style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}>
          <span className={`tag ${tool === 'brush' ? 'crimson' : 'cyan'}`}>
            {tool === 'box' ? 'BOX 框选区域' : 'BRUSH 画笔涂抹'}
          </span>
          <span className="card-sub">
            {hasMask
              ? 'Region captured · Type instruction for AI Agent'
              : 'Drag directly on viewer to mark target area…'}
          </span>
        </div>
        <button
          type="button"
          className="icon-btn"
          style={{ width: 20, height: 20 }}
          onClick={onCancelMask}
          title="Cancel Mask (Esc)"
        >
          <CloseIcon size={12} />
        </button>
      </div>

      <div className="vp-ai-chips">
        {QUICK_INTENT_CHIPS.map((chip) => (
          <button
            key={chip}
            type="button"
            className="vp-ai-chip"
            onClick={() => onAppendChip(chip)}
          >
            + {chip}
          </button>
        ))}
      </div>

      <div className="vp-inbox-row">
        <input
          ref={inputRef}
          type="text"
          className="vp-inbox-input"
          placeholder="Tell AI Director how to edit this region… 输入指令后按 Enter 派单"
          value={promptText}
          onChange={(e) => onPromptChange(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === 'Escape') {
              e.preventDefault();
              e.stopPropagation();
              onCancelMask();
            }
          }}
        />
        <button
          type="submit"
          className="pill-btn primary"
          disabled={!hasMask || !promptText.trim()}
        >
          <SendIcon size={11} />
          <span>Send 派单</span>
        </button>
      </div>
    </form>
  );
};

interface ViewportTransportBarProps {
  tool: ViewportTool;
  transport: TransportState;
  safeArea: boolean;
  zenMode: boolean;
  volume: number;
  muted: boolean;
  onVolumeChange: (volume: number, muted: boolean) => void;
  onToolChange: (tool: ViewportTool) => void;
  onQuickInbox: () => void;
  onSeek: (frame: number) => void;
  onPlayToggle: () => void;
  onLoopToggle: () => void;
  onStep: (delta: number) => void;
  onPreviewScale: (scale: PreviewScale) => void;
  onToggleSafeArea: () => void;
  onExitZen: () => void;
}

export const ViewportHud: React.FC<ViewportTransportBarProps> = ({
  tool,
  transport,
  safeArea,
  zenMode,
  volume,
  muted,
  onVolumeChange,
  onToolChange,
  onQuickInbox,
  onSeek,
  onPlayToggle,
  onLoopToggle,
  onStep,
  onPreviewScale,
  onToggleSafeArea,
  onExitZen,
}) => {
  const totalFrames = Math.max(1, transport.totalFrames - 1);
  const progressPct = Math.max(0, Math.min(100, (transport.frame / totalFrames) * 100));
  const pendingSeekRef = React.useRef<number | null>(null);
  const rafSeekRef = React.useRef<number | null>(null);

  const scrubAt = (e: React.PointerEvent<HTMLDivElement>) => {
    const rect = e.currentTarget.getBoundingClientRect();
    const ratio = Math.max(0, Math.min(1, (e.clientX - rect.left) / Math.max(1, rect.width)));
    pendingSeekRef.current = Math.round(ratio * totalFrames);
    if (rafSeekRef.current === null) {
      rafSeekRef.current = window.requestAnimationFrame(() => {
        rafSeekRef.current = null;
        if (pendingSeekRef.current !== null) {
          onSeek(pendingSeekRef.current);
          pendingSeekRef.current = null;
        }
      });
    }
  };

  return (
    <div className="resolve-viewer-footer">
      {/* Classic DaVinci Red-Needle Viewer Scrubber Strip */}
      <div
        className="resolve-scrubber-bar"
        onPointerDown={(e) => {
          e.currentTarget.setPointerCapture(e.pointerId);
          scrubAt(e);
        }}
        onPointerMove={(e) => {
          if (e.buttons === 1) scrubAt(e);
        }}
        title="Scrub Viewer Timeline 拖动检视器进度"
      >
        <div className="resolve-scrubber-track">
          <div className="resolve-scrubber-fill" style={{ width: `${progressPct}%` }} />
          <div className="resolve-scrubber-head" style={{ left: `${progressPct}%` }} />
        </div>
      </div>

      {/* Docked DaVinci Viewer Controls — Never overlaps video! */}
      <div className="resolve-transport-row">
        <div className="resolve-transport-left" role="toolbar" aria-label="Viewer tools">
          <button
            type="button"
            className={`vp-tool-btn ${tool === 'select' ? 'active' : ''}`}
            onClick={() => onToolChange('select')}
            title="Select Node 选择节点 (V)"
          >
            <CursorIcon size={13} />
          </button>
          <button
            type="button"
            className={`vp-tool-btn ${tool === 'box' ? 'active' : ''}`}
            onClick={() => onToolChange('box')}
            title="AI Canvas Box Mask 框选派单 (B)"
          >
            <BoxIcon size={13} />
          </button>
          <button
            type="button"
            className={`vp-tool-btn ${tool === 'brush' ? 'active-crimson' : ''}`}
            onClick={() => onToolChange('brush')}
            title="AI Canvas Brush Mask 涂抹派单 (P)"
          >
            <BrushIcon size={13} />
          </button>
          <button
            type="button"
            className={`vp-tool-btn ${tool === 'orbit' ? 'active' : ''}`}
            onClick={() => onToolChange('orbit')}
            title="3D Camera Orbit 旋转视角 (O)"
          >
            <OrbitIcon size={13} />
          </button>
          <div className="topbar-sep" />
          <button
            type="button"
            className="vp-tool-btn"
            onClick={onQuickInbox}
            title="AI Director Quick Inbox 快速批注 (I)"
          >
            <InboxIcon size={13} />
          </button>
          <button
            type="button"
            className={`vp-tool-btn ${safeArea ? 'active' : ''}`}
            onClick={onToggleSafeArea}
            title="Title / Action Safe Guides 安全框"
          >
            <SafeFrameIcon size={13} />
          </button>
        </div>

        <div className="resolve-transport-center">
          <button
            type="button"
            className="icon-btn"
            onClick={() => onSeek(0)}
            title="Jump to Start 回到起点"
            aria-label="Jump to start"
          >
            <span className="mono" style={{ fontSize: 10 }}>|&lt;</span>
          </button>
          <button
            type="button"
            className="icon-btn"
            onClick={() => onStep(-1)}
            title="Previous Frame 上一帧 (←)"
            aria-label="Previous frame"
          >
            <StepBackIcon size={13} />
          </button>
          <button
            type="button"
            className={`vp-play-btn ${transport.playing ? 'playing' : ''}`}
            onClick={onPlayToggle}
            title="Play / Pause 播放/暂停 (Space / K / L)"
            aria-label={transport.playing ? 'Pause' : 'Play'}
          >
            {transport.playing ? <PauseIcon size={13} /> : <PlayIcon size={13} />}
          </button>
          <button
            type="button"
            className="icon-btn"
            onClick={() => onStep(1)}
            title="Next Frame 下一帧 (→)"
            aria-label="Next frame"
          >
            <StepFwdIcon size={13} />
          </button>
          <button
            type="button"
            className={`icon-btn ${transport.loop ? 'active' : ''}`}
            onClick={onLoopToggle}
            title="Loop Playback 循环播放"
            aria-label="Toggle loop"
          >
            <LoopIcon size={13} />
          </button>
        </div>

        <div className="resolve-transport-right">
          <div className="resolve-vol-wrap" title="Master Monitoring Volume 监听音量">
            <button
              type="button"
              className={`vp-tool-btn ${muted ? 'active-crimson' : ''}`}
              onClick={() => onVolumeChange(volume, !muted)}
              title={muted ? 'Unmute 取消静音' : 'Mute 静音'}
              aria-label="Toggle mute"
            >
              <span className="mono" style={{ fontSize: 10 }}>{muted || volume === 0 ? '✕' : '♪'}</span>
            </button>
            <input
              type="range"
              className="range-slider"
              style={{ width: 58 }}
              min={0}
              max={1}
              step={0.02}
              value={muted ? 0 : volume}
              onChange={(e) => onVolumeChange(Number(e.target.value), false)}
              aria-label="Monitoring volume"
            />
          </div>
          <div className="topbar-sep" />
          <div className="scale-group" title="Proxy Preview Scale 预览分辨率">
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
          {zenMode && (
            <button type="button" className="pill-btn primary" onClick={onExitZen} title="Exit Fullscreen (Tab)">
              <ZenIcon size={11} />
              <span>Exit</span>
            </button>
          )}
        </div>
      </div>
    </div>
  );
};
