import React, { useEffect, useMemo, useRef, useState } from 'react';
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

/**
 * Parses user-entered timecodes or seconds into a clamped frame index:
 * - Plain seconds: `12.5`, `12.5s`, `8`
 * - Frame literal: `f142`, `#142`
 * - Colon formats: `HH:MM:SS:FF`, `MM:SS:FF`, `MM:SS` / `SS:FF`
 */
export function parseTimecodeToFrame(raw: string, fps: number, totalFrames: number): number | null {
  const text = raw.trim();
  if (!text) return null;
  const safeFps = Math.max(1, fps);
  const maxFrame = Math.max(0, totalFrames - 1);
  const clampFrame = (f: number) => Math.max(0, Math.min(maxFrame, Math.round(f)));

  // Explicit frame index (`f142` or `#142`)
  if (/^[f#]\d+$/i.test(text)) {
    const f = Number.parseInt(text.slice(1), 10);
    return Number.isFinite(f) ? clampFrame(f) : null;
  }

  // Colon-separated timecode
  if (text.includes(':')) {
    const parts = text.split(':').map((p) => p.trim());
    if (parts.some((p) => p === '' || Number.isNaN(Number(p)))) return null;
    const nums = parts.map(Number);
    if (nums.some((n) => n < 0)) return null;

    const roundFps = Math.max(1, Math.round(safeFps));
    if (nums.length === 4) {
      const [hh, mm, ss, ff] = nums;
      return clampFrame((hh * 3600 + mm * 60 + ss) * roundFps + ff);
    }
    if (nums.length === 3) {
      const [mm, ss, ff] = nums;
      return clampFrame((mm * 60 + ss) * roundFps + ff);
    }
    if (nums.length === 2) {
      const [a, b] = nums;
      if (parts[1].includes('.')) {
        return clampFrame((a * 60 + b) * safeFps);
      }
      const asMmSs = (a * 60 + b) * roundFps;
      if (asMmSs <= totalFrames) {
        return clampFrame(asMmSs);
      }
      return clampFrame(a * roundFps + b);
    }
    return null;
  }

  // Plain seconds (`12.5` or `12.5s`)
  const secStr = text.replace(/s$/i, '').trim();
  if (!/^\d+(\.\d+)?$/.test(secStr)) return null;
  const sec = Number.parseFloat(secStr);
  if (!Number.isFinite(sec) || sec < 0) return null;
  return clampFrame(sec * safeFps);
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
  onPlayFromStart?: () => void;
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
  onPlayFromStart,
}) => {
  const totalFrames = Math.max(1, transport.totalFrames - 1);
  const durationSec = Math.max(1, transport.totalFrames / Math.max(1, transport.fps));
  const progressPct = Math.max(0, Math.min(100, (transport.frame / totalFrames) * 100));
  const pendingSeekRef = useRef<number | null>(null);
  const rafSeekRef = useRef<number | null>(null);

  const [editingTc, setEditingTc] = useState(false);
  const [tcDraft, setTcDraft] = useState('');
  const [tcError, setTcError] = useState(false);
  const tcInputRef = useRef<HTMLInputElement | null>(null);

  useEffect(() => {
    if (editingTc && tcInputRef.current) {
      tcInputRef.current.focus();
      tcInputRef.current.select();
    }
  }, [editingTc]);

  // Chapter anchors matching OverviewStoryboardDeck so Prev/Next stepping aligns with cards
  const chapters = useMemo(() => {
    const anchors: Array<{ timeSec: number; label: string }> = [];
    if (markers.length >= 2) {
      for (const m of markers) {
        anchors.push({ timeSec: m.timeSec, label: m.label });
      }
      const last = markers[markers.length - 1];
      if (durationSec - last.timeSec > durationSec * 0.22) {
        const tailT = Number(Math.min(durationSec - 0.5, last.timeSec + (durationSec - last.timeSec) * 0.55).toFixed(2));
        anchors.push({ timeSec: tailT, label: '尾声 · 收束' });
      }
    } else {
      const count = 6;
      for (let i = 0; i < count; i++) {
        anchors.push({ timeSec: Number(((i / count) * durationSec).toFixed(2)), label: `镜头 ${i + 1}` });
      }
    }
    if (anchors.length < 5 && durationSec >= 6) {
      const extras: typeof anchors = [];
      for (let i = 0; i < anchors.length; i++) {
        extras.push(anchors[i]);
        const nextT = i + 1 < anchors.length ? anchors[i + 1].timeSec : durationSec;
        if (nextT - anchors[i].timeSec >= 5 && extras.length < 6) {
          extras.push({
            timeSec: Number(((anchors[i].timeSec + nextT) * 0.5).toFixed(2)),
            label: `${anchors[i].label} · 中段`,
          });
        }
      }
      anchors.splice(0, anchors.length, ...extras);
    }
    anchors.sort((a, b) => a.timeSec - b.timeSec);
    return anchors;
  }, [markers, durationSec]);

  const prevChapter = useMemo(() => {
    const threshold = transport.seconds - 0.15;
    for (let i = chapters.length - 1; i >= 0; i--) {
      if (chapters[i].timeSec < threshold) return chapters[i];
    }
    return transport.frame > 0 ? { timeSec: 0, label: chapters[0]?.label ?? '片头' } : null;
  }, [chapters, transport.seconds, transport.frame]);

  const nextChapter = useMemo(() => {
    const threshold = transport.seconds + 0.15;
    for (let i = 0; i < chapters.length; i++) {
      if (chapters[i].timeSec > threshold) return chapters[i];
    }
    return null;
  }, [chapters, transport.seconds]);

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

  const openTimecodeEdit = () => {
    setTcDraft(formatTimecode(transport.frame, transport.fps));
    setTcError(false);
    setEditingTc(true);
  };

  const commitTimecode = (closeOnFail: boolean) => {
    const parsed = parseTimecodeToFrame(tcDraft, transport.fps, transport.totalFrames);
    if (parsed !== null) {
      onSeek(parsed);
      setEditingTc(false);
      setTcError(false);
      return;
    }
    if (closeOnFail) {
      setEditingTc(false);
      setTcError(false);
    } else {
      setTcError(true);
    }
  };

  const handlePlayFromStart = () => {
    if (onPlayFromStart) {
      onPlayFromStart();
    } else {
      onSeek(0);
      if (!transport.playing) onPlayToggle();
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
      <div className={`resolve-transport-row ${isOverview ? 'is-overview' : ''}`}>
        <div className="resolve-transport-left" role="toolbar" aria-label={isOverview ? '成片审片快捷工具' : '画布工具'}>
          {isOverview ? (
            <>
              <button
                type="button"
                className={`vp-tool-btn ${tool === 'box' ? 'active-ai' : ''}`}
                onClick={() => onToolChange(tool === 'box' ? 'select' : 'box')}
                title="审片时发现瑕疵？直接框选画面派单给外部 AI (Q)"
              >
                <BoxIcon size={12} />
                <span>框选给 AI</span>
              </button>
              <button
                type="button"
                className="vp-rehearse-btn"
                onClick={handlePlayFromStart}
                title="立即回到 00:00:00:00 从头连续预演最终成片"
              >
                <PlayIcon size={10} />
                <span>从头预演</span>
              </button>
            </>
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
                title="抓手平移画布视图 (G 或中键拖动 · 双击画布复位适应)"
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
          {isOverview && (
            <button
              type="button"
              className="vp-chapter-btn"
              disabled={!prevChapter}
              onClick={() => {
                if (prevChapter) onSeek(Math.round(prevChapter.timeSec * transport.fps));
              }}
              title={
                prevChapter
                  ? `上一幕：${prevChapter.label} (${formatTimecode(Math.round(prevChapter.timeSec * transport.fps), transport.fps)})`
                  : '已在片头第一幕'
              }
            >
              <span>‹ 上一幕</span>
            </button>
          )}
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
          {isOverview && (
            <button
              type="button"
              className="vp-chapter-btn"
              disabled={!nextChapter}
              onClick={() => {
                if (nextChapter) onSeek(Math.round(nextChapter.timeSec * transport.fps));
              }}
              title={
                nextChapter
                  ? `下一幕：${nextChapter.label} (${formatTimecode(Math.round(nextChapter.timeSec * transport.fps), transport.fps)})`
                  : '已在最后一幕'
              }
            >
              <span>下一幕 ›</span>
            </button>
          )}

          {editingTc ? (
            <input
              ref={tcInputRef}
              type="text"
              className={`vp-tc-input mono ${tcError ? 'error' : ''}`}
              value={tcDraft}
              onChange={(e) => {
                setTcDraft(e.target.value);
                if (tcError) setTcError(false);
              }}
              onKeyDown={(e) => {
                if (e.key === 'Enter') {
                  e.preventDefault();
                  e.stopPropagation();
                  commitTimecode(false);
                } else if (e.key === 'Escape') {
                  e.preventDefault();
                  e.stopPropagation();
                  setEditingTc(false);
                  setTcError(false);
                }
              }}
              onBlur={() => commitTimecode(true)}
              placeholder="12.5 或 MM:SS:FF"
              aria-label="输入时间码或秒数跳转"
              title="输入秒数 (如 12.5) 或时间码 (MM:SS:FF) 后按 Enter 跳转"
            />
          ) : (
            <button
              type="button"
              className={`resolve-tc-digits vp-tc-btn mono ${transport.playing ? 'playing' : ''}`}
              onClick={openTimecodeEdit}
              title="点击输入秒数 (如 12.5) 或时间码 (MM:SS:FF) 精准跳转"
              aria-label="编辑当前时间码"
            >
              <span>{formatTimecode(transport.frame, transport.fps)}</span>
              {isOverview && (
                <span style={{ color: 'var(--text-muted)', fontWeight: 400 }}>
                  {' / '}
                  {formatTimecode(transport.totalFrames, transport.fps)}
                </span>
              )}
            </button>
          )}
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
              style={{ width: 54 }}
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
