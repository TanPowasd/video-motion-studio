import React, { useEffect, useRef, useState } from 'react';
import type {
  Forge3DState,
  NleOp,
  NleToolMode,
  TimelineState,
  TransportState,
  ViewportTool,
  WorkspaceMode,
} from '../ipc/types';
import type { StudioTheme } from './TopBar';
import {
  BoxIcon,
  CursorIcon,
  LoopIcon,
  PauseIcon,
  PlayIcon,
  ScissorsIcon,
  StepBackIcon,
  StepFwdIcon,
} from './Icons';
import { formatTimecode } from './ViewportHud';
import { drawTimelineCanvas, RULER_H, TRACK_H, type TimelineDrag } from './timelineDraw';

interface TimelinePanelProps {
  workspace: WorkspaceMode;
  timeline: TimelineState;
  transport: TransportState;
  forge3d: Forge3DState;
  theme: StudioTheme;
  vpTool: ViewportTool;
  volume: number;
  muted: boolean;
  onVpToolChange: (tool: ViewportTool) => void;
  onVolumeChange: (volume: number, muted: boolean) => void;
  onPlayToggle: () => void;
  onLoopToggle: () => void;
  onStep: (delta: number) => void;
  onSeek: (frame: number) => void;
  onSelectClip: (clipId: string | null) => void;
  onTrackToggle: (trackId: string, field: 'muted' | 'solo' | 'locked' | 'visible') => void;
  onNleOp: (op: NleOp) => void;
  onSetOverride: (nodeId: string, prop: string, value: number | string | boolean) => void;
  onSelectAnimation: (animId: string) => void;
}

const EDGE_HIT_PX = 8;

export const TimelinePanel: React.FC<TimelinePanelProps> = ({
  workspace,
  timeline,
  transport,
  forge3d,
  theme,
  vpTool,
  volume,
  muted,
  onVpToolChange,
  onVolumeChange,
  onPlayToggle,
  onLoopToggle,
  onStep,
  onSeek,
  onSelectClip,
  onTrackToggle,
  onNleOp,
  onSetOverride,
  onSelectAnimation,
}) => {
  const bodyRef = useRef<HTMLDivElement | null>(null);
  const wrapRef = useRef<HTMLDivElement | null>(null);
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const [nleTool, setNleTool] = useState<NleToolMode>('select');
  const [pxPerSec, setPxPerSec] = useState(64);
  const [snapBeat, setSnapBeat] = useState(true);
  const [drag, setDrag] = useState<TimelineDrag | null>(null);
  const [hoverSec, setHoverSec] = useState<number | null>(null);
  const [hoverClipId, setHoverClipId] = useState<string | null>(null);
  const [hoverCursor, setHoverCursor] = useState<string>('default');
  const [canvasSize, setCanvasSize] = useState({ w: 960, h: 240 });
  const pendingSeekRef = useRef<number | null>(null);
  const rafSeekRef = useRef<number | null>(null);

  const durationSec = Math.max(4, transport.totalFrames / Math.max(1, transport.fps));
  const beatSec = 60 / Math.max(20, transport.bpm);

  const emitSeek = (frame: number) => {
    pendingSeekRef.current = frame;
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

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const tag = (e.target as HTMLElement | null)?.tagName;
      if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return;
      if (e.ctrlKey || e.metaKey || e.altKey) return;
      const k = e.key.toLowerCase();
      if (k === 'a') setNleTool('select');
      else if (k === 'b' && workspace === 'edit') setNleTool('razor');
      else if (k === 't' && workspace === 'edit') setNleTool('ripple');
      else if (k === 'n') setSnapBeat((v) => !v);
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [workspace]);

  const snapTime = (sec: number): number => {
    const clamped = Math.max(0, Math.min(durationSec, sec));
    if (!snapBeat) return clamped;
    const step = beatSec * 0.5;
    const nearest = Math.round(clamped / step) * step;
    return Math.abs(nearest - clamped) * pxPerSec < 8 ? nearest : clamped;
  };

  useEffect(() => {
    const bodyEl = bodyRef.current;
    const wrapEl = wrapRef.current;
    if (!bodyEl || !wrapEl) return;
    const update = () => {
      const br = bodyEl.getBoundingClientRect();
      const wr = wrapEl.getBoundingClientRect();
      setCanvasSize({ w: Math.max(240, Math.floor(wr.width)), h: Math.max(120, Math.floor(br.height)) });
    };
    update();
    const ro = new ResizeObserver(update);
    ro.observe(bodyEl);
    ro.observe(wrapEl);
    return () => ro.disconnect();
  }, []);

  const totalTracksH = RULER_H + timeline.tracks.length * TRACK_H + 8;
  const effectiveCanvasH = Math.max(canvasSize.h, totalTracksH);
  const effectiveCanvasW = Math.max(canvasSize.w, Math.ceil((durationSec + 4) * pxPerSec));

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    drawTimelineCanvas({
      canvas,
      width: effectiveCanvasW,
      height: effectiveCanvasH,
      timeline,
      playheadSec: transport.seconds,
      fps: transport.fps,
      pxPerSec,
      beatSec,
      durationSec,
      drag,
      hoverSec,
      hoverClipId,
      theme,
    });
  }, [
    effectiveCanvasW,
    effectiveCanvasH,
    timeline,
    transport.seconds,
    transport.fps,
    pxPerSec,
    beatSec,
    durationSec,
    drag,
    hoverSec,
    hoverClipId,
    theme,
  ]);

  const hitTest = (lx: number, ly: number) => {
    const sec = Math.max(0, lx / pxPerSec);
    if (ly <= RULER_H) return { zone: 'ruler' as const, sec };
    const track = timeline.tracks[Math.floor((ly - RULER_H) / TRACK_H)];
    if (!track) return { zone: 'empty' as const, sec };
    for (const clip of timeline.clips) {
      if (clip.trackId !== track.id) continue;
      const x1 = clip.startSec * pxPerSec;
      const x2 = (clip.startSec + clip.durationSec) * pxPerSec;
      if (lx >= x1 - 2 && lx <= x2 + 2) {
        const edge =
          Math.abs(lx - x1) <= EDGE_HIT_PX
            ? ('in' as const)
            : Math.abs(lx - x2) <= EDGE_HIT_PX
              ? ('out' as const)
              : null;
        return { zone: 'clip' as const, sec, track, clip, edge };
      }
    }
    return { zone: 'track' as const, sec, track };
  };

  const handlePointerDown = (e: React.PointerEvent<HTMLCanvasElement>) => {
    const rect = e.currentTarget.getBoundingClientRect();
    const hit = hitTest(e.clientX - rect.left, e.clientY - rect.top);
    e.currentTarget.setPointerCapture(e.pointerId);

    if (hit.zone !== 'clip') {
      setDrag({ kind: 'scrub' });
      onSeek(Math.round(snapTime(hit.sec) * transport.fps));
      return;
    }

    onSelectClip(hit.clip.id);
    if (hit.track.locked) return;
    if (workspace === 'edit' && nleTool === 'razor') {
      onNleOp({ op: 'razor_cut', trackId: hit.track.id, timeSec: snapTime(hit.sec) });
      return;
    }
    if (hit.edge) {
      setDrag({ kind: 'trim', clip: hit.clip, edge: hit.edge, startMouseSec: hit.sec, previewDeltaSec: 0 });
    } else {
      setDrag({ kind: 'move', clip: hit.clip, originSec: hit.clip.startSec, startMouseSec: hit.sec, previewSec: hit.clip.startSec });
    }
  };

  const handlePointerMove = (e: React.PointerEvent<HTMLCanvasElement>) => {
    const rect = e.currentTarget.getBoundingClientRect();
    const lx = e.clientX - rect.left;
    const ly = e.clientY - rect.top;
    const sec = Math.max(0, lx / pxPerSec);

    if (!drag) {
      setHoverSec(Math.min(durationSec, sec));
      const hit = hitTest(lx, ly);
      if (hit.zone === 'clip') {
        setHoverClipId(hit.clip.id);
        if (workspace === 'edit' && nleTool === 'razor') setHoverCursor('cell');
        else if (hit.edge) setHoverCursor('ew-resize');
        else setHoverCursor('grab');
      } else {
        setHoverClipId(null);
        setHoverCursor(workspace === 'edit' && nleTool === 'razor' ? 'cell' : 'default');
      }
      return;
    }

    if (drag.kind === 'scrub') emitSeek(Math.round(Math.min(durationSec, sec) * transport.fps));
    else if (drag.kind === 'move') setDrag({ ...drag, previewSec: snapTime(Math.max(0, drag.originSec + (sec - drag.startMouseSec))) });
    else setDrag({ ...drag, previewDeltaSec: sec - drag.startMouseSec });
  };

  const handlePointerUp = () => {
    if (!drag) return;
    if (drag.kind === 'move' && Math.abs(drag.previewSec - drag.originSec) > 0.01) {
      const track = timeline.tracks.find((t) => t.id === drag.clip.trackId);
      if (track?.kind === 'motion') onSetOverride(drag.clip.id, 'startSec', Number(drag.previewSec.toFixed(3)));
      else if (nleTool === 'slip') onNleOp({ op: 'slip_edit', clipId: drag.clip.id, deltaSec: drag.previewSec - drag.originSec });
      else onNleOp({ op: 'move_clip', clipId: drag.clip.id, trackId: drag.clip.trackId, newStartSec: drag.previewSec });
    } else if (drag.kind === 'trim' && Math.abs(drag.previewDeltaSec) > 0.01) {
      const track = timeline.tracks.find((t) => t.id === drag.clip.trackId);
      if (track?.kind === 'motion') {
        const val = drag.edge === 'out' ? Math.max(0.25, drag.clip.durationSec + drag.previewDeltaSec) : Math.max(0, drag.clip.startSec + drag.previewDeltaSec);
        onSetOverride(drag.clip.id, drag.edge === 'out' ? 'durationSec' : 'startSec', Number(val.toFixed(3)));
      } else {
        onNleOp({ op: 'ripple_trim', clipId: drag.clip.id, edge: drag.edge, deltaSec: Number(drag.previewDeltaSec.toFixed(3)) });
      }
    }
    setDrag(null);
  };

  const handleWheel = (e: React.WheelEvent<HTMLDivElement>) => {
    if (e.ctrlKey || e.metaKey || e.altKey) {
      e.preventDefault();
      const factor = e.deltaY < 0 ? 1.14 : 0.88;
      setPxPerSec((z) => Math.max(16, Math.min(180, Math.round(z * factor))));
    } else if (e.shiftKey && wrapRef.current) {
      e.preventDefault();
      wrapRef.current.scrollLeft += e.deltaY;
    }
  };

  const scrubOverview = (e: React.PointerEvent<HTMLDivElement>) => {
    const rect = e.currentTarget.getBoundingClientRect();
    const ratio = Math.max(0, Math.min(1, (e.clientX - rect.left) / Math.max(1, rect.width)));
    emitSeek(Math.round(ratio * Math.max(1, transport.totalFrames - 1)));
  };

  const selectedClip = timeline.clips.find((c) => c.id === timeline.selectedClipId) ?? null;
  const playheadPct = Math.max(0, Math.min(100, (transport.seconds / durationSec) * 100));

  return (
    <section className="studio-bottom">
      {/* Exact DaVinci Resolve 20 Middle 32px Spine Bar (Tools Left | Transport Center | Timecode Right) */}
      <div className="bottom-toolbar">
        <div className="dr-spine-left">
          <button
            type="button"
            className={`resolve-tl-tool ${nleTool === 'select' ? 'active' : ''}`}
            onClick={() => setNleTool('select')}
            title="选择模式 (A)"
          >
            <CursorIcon size={11} /> <span>选择</span>
          </button>
          <button
            type="button"
            className={`resolve-tl-tool ${nleTool === 'razor' ? 'active' : ''}`}
            onClick={() => setNleTool('razor')}
            title="切刀分割 (B)"
          >
            <ScissorsIcon size={11} /> <span>切刀</span>
          </button>
          <button
            type="button"
            className="resolve-tl-tool"
            disabled={!selectedClip}
            onClick={() => selectedClip && onNleOp({ op: 'ripple_delete', trackId: selectedClip.trackId, clipId: selectedClip.id })}
            title="波纹删除选中片段"
          >
            波纹删除
          </button>
          <button
            type="button"
            className={`resolve-tl-tool ${snapBeat ? 'active-soft' : ''}`}
            onClick={() => setSnapBeat((v) => !v)}
            title="磁铁吸附 (N)"
          >
            吸附
          </button>
          <div className="topbar-sep" />
          <button
            type="button"
            className="resolve-tl-tool"
            disabled={!selectedClip}
            onClick={() => selectedClip && onNleOp({ op: 'split_av_jl_cut', clipId: selectedClip.id, audioHeadDeltaSec: -0.6, audioTailDeltaSec: 0 })}
          >
            J-Cut
          </button>
          <button
            type="button"
            className="resolve-tl-tool"
            disabled={!selectedClip}
            onClick={() => selectedClip && onNleOp({ op: 'auto_silence_cut', clipId: selectedClip.id, thresholdDb: -36, minSilenceSec: 0.35 })}
          >
            切气口
          </button>
          <button
            type="button"
            className={`resolve-tl-tool ${vpTool === 'box' ? 'active' : ''}`}
            onClick={() => onVpToolChange(vpTool === 'box' ? 'select' : 'box')}
            title="在画面上框选区域交给 AI 修改"
          >
            <BoxIcon size={11} /> <span>框选给 AI</span>
          </button>
          {workspace === 'forge3d' &&
            forge3d.animations.slice(0, 2).map((a) => (
              <button
                key={a.id}
                type="button"
                className={`resolve-tl-tool ${forge3d.activeAnimationId === a.id ? 'active' : ''}`}
                onClick={() => onSelectAnimation(a.id)}
              >
                {a.name}
              </button>
            ))}
        </div>

        {/* Centered Monochrome DaVinci Transport */}
        <div className="dr-spine-center">
          <button type="button" className="icon-btn" onClick={() => onSeek(0)} title="跳到开头 (Home)">
            <span className="mono" style={{ fontSize: 10 }}>|&lt;</span>
          </button>
          <button type="button" className="icon-btn" onClick={() => onStep(-1)} title="上一帧 (←)">
            <StepBackIcon size={12} />
          </button>
          <button
            type="button"
            className={`icon-btn ${transport.playing ? 'active' : ''}`}
            onClick={onPlayToggle}
            title="播放 / 暂停 (Space)"
          >
            {transport.playing ? <PauseIcon size={13} /> : <PlayIcon size={13} />}
          </button>
          <button type="button" className="icon-btn" onClick={() => onStep(1)} title="下一帧 (→)">
            <StepFwdIcon size={12} />
          </button>
          <button
            type="button"
            className={`icon-btn ${transport.loop ? 'active' : ''}`}
            onClick={onLoopToggle}
            title="循环播放"
          >
            <LoopIcon size={12} />
          </button>
        </div>

        {/* Right: Volume + Zoom + Pure White DaVinci Timecode */}
        <div className="dr-spine-right">
          <button
            type="button"
            className="icon-btn"
            onClick={() => onVolumeChange(volume, !muted)}
            title={muted ? '取消静音' : '静音'}
          >
            <span className="mono" style={{ fontSize: 10 }}>{muted || volume === 0 ? '✕' : '♪'}</span>
          </button>
          <input
            type="range"
            className="range-slider"
            style={{ width: 52 }}
            min={0}
            max={1}
            step={0.02}
            value={muted ? 0 : volume}
            onChange={(e) => onVolumeChange(Number(e.target.value), false)}
            aria-label="音量"
          />
          <div className="topbar-sep" />
          <input
            type="range"
            className="range-slider"
            style={{ width: 64 }}
            min={16}
            max={180}
            value={pxPerSec}
            onChange={(e) => setPxPerSec(Number(e.target.value))}
            title="缩放时间轴 (Alt/Ctrl+滚轮)"
            aria-label="缩放时间轴"
          />
          <span className="dr-spine-tc">{formatTimecode(transport.frame, transport.fps)}</span>
        </div>
      </div>

      {/* DaVinci Resolve 20 Iconic Upper Full-Extent Overview Mini-Timeline */}
      <div className="dr-overview-row">
        <div className="dr-overview-gutter">
          <span>全片总览</span>
        </div>
        <div
          className="dr-overview-track"
          onPointerDown={(e) => {
            e.currentTarget.setPointerCapture(e.pointerId);
            scrubOverview(e);
          }}
          onPointerMove={(e) => {
            if (e.buttons === 1) scrubOverview(e);
          }}
          title="全片总览条：点击或拖动快速跳转到任意位置"
        >
          <div className="dr-overview-ruler">
            <span>01:00:00:00</span>
            <span>{formatTimecode(Math.round((durationSec * 0.5) * transport.fps), transport.fps)}</span>
            <span>{formatTimecode(Math.round(durationSec * transport.fps), transport.fps)}</span>
          </div>
          <div className="dr-overview-bars">
            {timeline.clips.map((c) => {
              const isAudio = timeline.tracks.find((t) => t.id === c.trackId)?.kind === 'audio';
              const leftPct = Math.max(0, Math.min(100, (c.startSec / durationSec) * 100));
              const wPct = Math.max(1.2, Math.min(100 - leftPct, (c.durationSec / durationSec) * 100));
              return (
                <div
                  key={c.id}
                  className={`dr-overview-clip ${isAudio ? 'audio' : ''}`}
                  style={{ left: `${leftPct}%`, width: `${wPct}%` }}
                />
              );
            })}
          </div>
          <div className="dr-overview-playhead" style={{ left: `${playheadPct}%` }} />
        </div>
      </div>

      {/* Lower Detailed Multi-Track Timeline */}
      <div className="timeline-body" ref={bodyRef}>
        <div className="track-headers">
          <div className="track-header-spacer mono">
            <span>轨道</span>
            <span>{timeline.tracks.length}</span>
          </div>
          {timeline.tracks.map((tr, idx) => {
            const isAudio = tr.kind === 'audio';
            const isFx = tr.kind === 'motion' || tr.kind === 'subtitle' || tr.kind === 'adjustment';
            const badge = tr.id.length <= 4 ? tr.id : isAudio ? `A${idx + 1}` : `V${idx + 1}`;
            return (
              <div key={tr.id} className="track-header-row">
                <span className={`resolve-track-badge ${isAudio ? 'audio' : isFx ? 'fx' : ''}`}>
                  {badge}
                </span>
                <div style={{ display: 'flex', gap: 1 }}>
                  <button type="button" className={`track-mini-btn ${tr.muted ? 'on-mute' : ''}`} onClick={() => onTrackToggle(tr.id, 'muted')} title="静音 / 隐藏">M</button>
                  <button type="button" className={`track-mini-btn ${tr.solo ? 'on-solo' : ''}`} onClick={() => onTrackToggle(tr.id, 'solo')} title="独奏">S</button>
                  <button type="button" className={`track-mini-btn ${tr.locked ? 'on-lock' : ''}`} onClick={() => onTrackToggle(tr.id, 'locked')} title="锁定">L</button>
                </div>
              </div>
            );
          })}
        </div>

        <div className="timeline-scroll-wrap" ref={wrapRef} onWheel={handleWheel}>
          <div className="timeline-canvas-wrap" style={{ width: effectiveCanvasW, minHeight: effectiveCanvasH }}>
            <canvas
              ref={canvasRef}
              className="timeline-canvas"
              style={{ width: effectiveCanvasW, height: effectiveCanvasH, cursor: drag?.kind === 'move' ? 'grabbing' : hoverCursor }}
              onPointerDown={handlePointerDown}
              onPointerMove={handlePointerMove}
              onPointerUp={handlePointerUp}
              onPointerLeave={() => {
                setHoverSec(null);
                setHoverClipId(null);
              }}
            />
          </div>
        </div>
      </div>
    </section>
  );
};
