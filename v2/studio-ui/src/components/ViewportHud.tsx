import React from 'react';
import type { PreviewScale, TransportState, ViewportTool } from '../ipc/types';
import {
  CloseIcon,
  LoopIcon,
  PauseIcon,
  PlayIcon,
  SafeFrameIcon,
  SendIcon,
  StepBackIcon,
  StepFwdIcon,
} from './Icons';

const QUICK_INTENT_CHIPS = [
  '避让遮挡',
  '提高对比度',
  '精修字号排版',
  '增强光影氛围',
  '节拍提速',
];

const SCALES: PreviewScale[] = ['1/1', '1/2', '1/4'];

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

interface ViewportHudProps {
  tool: ViewportTool;
  transport: TransportState;
  safeArea: boolean;
  hasMask: boolean;
  promptText: string;
  inputRef: React.RefObject<HTMLInputElement | null>;
  onPromptChange: (val: string) => void;
  onAppendChip: (chip: string) => void;
  onSubmitInbox: (e: React.FormEvent) => void;
  onCancelMask: () => void;
  onPlayToggle: () => void;
  onLoopToggle: () => void;
  onStep: (delta: number) => void;
  onPreviewScale: (scale: PreviewScale) => void;
  onToggleSafeArea: () => void;
}

export const ViewportHud: React.FC<ViewportHudProps> = ({
  tool,
  transport,
  safeArea,
  hasMask,
  promptText,
  inputRef,
  onPromptChange,
  onAppendChip,
  onSubmitInbox,
  onCancelMask,
  onPlayToggle,
  onLoopToggle,
  onStep,
  onPreviewScale,
  onToggleSafeArea,
}) => {
  const beatWhole = Math.floor(transport.beat) + 1;
  const beatFrac = Math.floor((transport.beat % 1) * 4) + 1;

  return (
    <div className="vp-bottom-stack">
      {(tool === 'box' || tool === 'brush') && (
        <form className="vp-ai-popover" onSubmit={onSubmitInbox}>
          <div className="field-row">
            <div style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}>
              <span className={`tag ${tool === 'brush' ? 'crimson' : 'cyan'}`}>
                {tool === 'box' ? 'BOX 框选区域' : 'BRUSH 画笔涂抹'}
              </span>
              <span className="card-sub">
                {hasMask
                  ? 'Region captured · Choose a chip or type instruction'
                  : 'Drag directly on viewport to mark target area…'}
              </span>
            </div>
            <button
              type="button"
              className="icon-btn"
              style={{ width: 22, height: 22 }}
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
              placeholder="Tell AI Director how to edit this region… 输入自然语言指令后按 Enter 派单"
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
              <SendIcon size={12} />
              <span>Send 派单</span>
            </button>
          </div>
        </form>
      )}

      <div className={`vp-transport-pill ${transport.playing ? 'is-playing' : ''}`}>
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
          title="Loop 循环播放"
          aria-label="Toggle loop"
        >
          <LoopIcon size={13} />
        </button>

        <div className="timecode-readout mono">
          <span className="tc-main">{formatTimecode(transport.frame, transport.fps)}</span>
          <span className="tc-badge">F{String(transport.frame).padStart(4, '0')}</span>
          <span className="tc-badge beat">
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

        <button
          type="button"
          className={`icon-btn ${safeArea ? 'active' : ''}`}
          onClick={onToggleSafeArea}
          title="Toggle Safe-Area Title/Action Guides 安全框"
          aria-label="Toggle safe area guides"
        >
          <SafeFrameIcon size={14} />
        </button>
      </div>
    </div>
  );
};
