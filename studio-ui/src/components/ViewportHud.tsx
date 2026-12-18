import React from 'react';
import type { TimelineMarker, TransportState, ViewportTool } from '../ipc/types';
import {
  BoxIcon,
  BrushIcon,
  CloseIcon,
  CursorIcon,
  HandIcon,
  LoopIcon,
  OrbitIcon,
  PauseIcon,
  PlayIcon,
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

export function formatTimecode(frame: number, fps: number): string {
  const safeFps = Math.max(1, Math.round(fps));
  const clamped = Math.max(0, Math.round(frame));
  const totalSec = Math.floor(clamped / safeFps);
  const ff = clamped % safeFps;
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
            {tool === 'box' ? 'AI 框选区域 (Q)' : 'AI 画笔涂抹 (W)'}
          </span>
          <span className="card-sub">
            {hasMask ? '已标记目标区域，请输入修改指令' : '直接在画面上拖动框选或涂抹需要修改的区域…'}
          </span>
        </div>
        <button
          type="button"
          className="icon-btn"
          style={{ width: 20, height: 20 }}
          onClick={onCancelMask}
          title="取消标注 (Esc)"
          aria-label="取消标注"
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
          placeholder="输入对选中区域的修改需求，按 Enter 派单给外部 AI…"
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
          <span>派单</span>
        </button>
      </div>
    </form>
  );
};

interface ViewportTransportBarProps {
  isOverview?: boolean;
  markers?: TimelineMarker[];
  tool: ViewportTool;
  transport: TransportState;
  zenMode: boolean;
  volume: number;
  muted: boolean;
  onVolumeChange: (volume: number, muted: boolean) => void;
  onToolChange: (tool: ViewportTool) => void;
  onSeek: (frame: number) => void;
  onPlayToggle: () => void;
  onLoopToggle: () => void;
  onStep: (delta: number) => void;
  onExitZen: () => void;
}

export const ViewportHud: React.FC<ViewportTransportBarProps> = ({
  isOverview = false,
  markers = [],
  tool,
  transport,
  zenMode,
  volume,
  muted,
  onVolumeChange,
  onToolChange,
  onSeek,
  onPlayToggle,
  onLoopToggle,
  onStep,
  onExitZen,
}) => {
  const totalFrames = Math.max(1, transport.totalFrames - 1);
  const durationSec = Math.max(1, transport.totalFrames / Math.max(1, transport.fps));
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
      {/* Always-On Viewer Scrubber Strip */}
      <div
        className="resolve-scrubber-bar"
        onPointerDown={(e) => {
          e.currentTarget.setPointerCapture(e.pointerId);
          scrubAt(e);
        }}
        onPointerMove={(e) => {
          if (e.buttons === 1) scrubAt(e);
        }}
        title="拖动检视器进度条"
      >
        <div className="resolve-scrubber-track">
          <div className="resolve-scrubber-fill" style={{ width: `${progressPct}%` }} />
          {markers.map((m) => (
            <div
              key={m.id}
              className="resolve-scrubber-marker"
              style={{ left: `${Math.max(0, Math.min(100, (m.timeSec / durationSec) * 100))}%`, background: m.color }}
              title={`${m.label} (${m.timeSec.toFixed(1)}s)`}
            />
          ))}
          <div className="resolve-scrubber-head" style={{ left: `${progressPct}%` }} />
        </div>
      </div>

      {/* Always-On Canvas Tools + Transport + Volume */}
      <div className="resolve-transport-row">
        <div className="resolve-transport-left" role="toolbar" aria-label={isOverview ? '成片审片快捷工具' : '画布工具'}>
          {isOverview ? (
            <button
              type="button"
              className={`vp-tool-btn ${tool === 'box' ? 'active-ai' : ''}`}
              onClick={() => onToolChange(tool === 'box' ? 'select' : 'box')}
              title="审片时发现瑕疵？直接框选画面派单给外部 AI (Q)"
            >
              <BoxIcon size={12} />
              <span>发现问题？框选给 AI</span>
            </button>
          ) : (
            <>
              <button
                type="button"
                className={`vp-tool-btn ${tool === 'select' ? 'active' : ''}`}
                onClick={() => onToolChange('select')}
                title="选择并直接变换画面元素 (V)"
              >
                <CursorIcon size={12} />
                <span>选择</span>
              </button>
              <button
                type="button"
                className={`vp-tool-btn ${tool === 'hand' ? 'active' : ''}`}
                onClick={() => onToolChange('hand')}
                title="抓手平移画布视图 (G 或中键拖动)"
              >
                <HandIcon size={12} />
              </button>
              <button
                type="button"
                className={`vp-tool-btn ${tool === 'box' ? 'active-ai' : ''}`}
                onClick={() => onToolChange(tool === 'box' ? 'select' : 'box')}
                title="在画面框选区域派单给 AI (Q)"
              >
                <BoxIcon size={12} />
                <span>框选</span>
              </button>
              <button
                type="button"
                className={`vp-tool-btn ${tool === 'brush' ? 'active-ai' : ''}`}
                onClick={() => onToolChange(tool === 'brush' ? 'select' : 'brush')}
                title="用画笔涂抹区域派单给 AI (W)"
              >
                <BrushIcon size={12} />
                <span>涂抹</span>
              </button>
              <button
                type="button"
                className={`vp-tool-btn ${tool === 'orbit' ? 'active' : ''}`}
                onClick={() => onToolChange(tool === 'orbit' ? 'select' : 'orbit')}
                title="旋转 3D 预览相机视角 (O)"
              >
                <OrbitIcon size={12} />
              </button>
            </>
          )}
        </div>

        <div className="resolve-transport-center">
          <button
            type="button"
            className="icon-btn"
            onClick={() => onSeek(0)}
            title="跳到开头 (Home)"
            aria-label="跳到开头"
          >
            <span className="mono" style={{ fontSize: 10 }}>|&lt;</span>
          </button>
          <button
            type="button"
            className="icon-btn"
            onClick={() => onStep(-1)}
            title="上一帧 (←)"
            aria-label="上一帧"
          >
            <StepBackIcon size={13} />
          </button>
          <button
            type="button"
            className={`vp-play-btn ${transport.playing ? 'playing' : ''}`}
            onClick={onPlayToggle}
            title="播放 / 暂停 (Space)"
            aria-label={transport.playing ? '暂停' : '播放'}
          >
            {transport.playing ? <PauseIcon size={13} /> : <PlayIcon size={13} />}
          </button>
          <button
            type="button"
            className="icon-btn"
            onClick={() => onStep(1)}
            title="下一帧 (→)"
            aria-label="下一帧"
          >
            <StepFwdIcon size={13} />
          </button>
          <button
            type="button"
            className={`icon-btn ${transport.loop ? 'active' : ''}`}
            onClick={onLoopToggle}
            title="循环播放"
            aria-label="循环播放"
          >
            <LoopIcon size={13} />
          </button>
          <span className={`resolve-tc-digits mono ${transport.playing ? 'playing' : ''}`}>
            {formatTimecode(transport.frame, transport.fps)}
            {isOverview && (
              <span style={{ color: 'var(--text-muted)', fontWeight: 400 }}>
                {' / '}
                {formatTimecode(transport.totalFrames, transport.fps)}
              </span>
            )}
          </span>
        </div>

        <div className="resolve-transport-right">
          <div className="resolve-vol-wrap" title="主监听音量">
            <button
              type="button"
              className={`icon-btn ${muted ? 'active' : ''}`}
              onClick={() => onVolumeChange(volume, !muted)}
              title={muted ? '取消静音' : '静音'}
              aria-label="切换静音"
            >
              <span className="mono" style={{ fontSize: 10 }}>{muted || volume === 0 ? '✕' : '♪'}</span>
            </button>
            <input
              type="range"
              className="range-slider"
              style={{ width: 60 }}
              min={0}
              max={1}
              step={0.02}
              value={muted ? 0 : volume}
              onChange={(e) => onVolumeChange(Number(e.target.value), false)}
              aria-label="监听音量"
            />
          </div>
          {zenMode && (
            <button type="button" className="pill-btn primary" onClick={onExitZen} title="退出全屏 (Tab)">
              <ZenIcon size={11} />
              <span>退出全屏</span>
            </button>
          )}
        </div>
      </div>
    </div>
  );
};
