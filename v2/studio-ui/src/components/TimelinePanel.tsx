import React, { useEffect, useRef, useState } from 'react';
import type {
  Forge3DState,
  NleOp,
  NleToolMode,
  TimelineState,
  TransportState,
  WorkspaceMode,
} from '../ipc/types';
import type { StudioTheme } from './TopBar';
import { CursorIcon, ScissorsIcon } from './Icons';
import { drawTimelineCanvas, RULER_H, TRACK_H, type TimelineDrag } from './timelineDraw';

interface TimelinePanelProps {
  workspace: WorkspaceMode;
  timeline: TimelineState;
  transport: TransportState;
  forge3d: Forge3DState;
  theme: StudioTheme;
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
  const [pxPerSec, setPxPerSec] = useState(50);
  const [snapBeat, setSnapBeat] = useState(true);
  const [drag, setDrag] = useState<TimelineDrag | null>(null);
  const [hoverSec, setHoverSec] = useState<number | null>(null);
  const [hoverClipId, setHoverClipId] = useState<string | null>(null);
  const [hoverCursor, setHoverCursor] = useState<string>('default');
  const [canvasSize, setCanvasSize] = useState({ w: 800, h: 220 });
  const pendingSeekRef = useRef<number | null>(null);
  const rafSeekRef = useRef<number | null>(null);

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
    if (workspace !== 'edit') return;
    const onKey = (e: KeyboardEvent) => {
      const tag = (e.target as HTMLElement | null)?.tagName;
      if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return;
      if (e.ctrlKey || e.metaKey || e.altKey) return;
      const k = e.key.toLowerCase();
      if (k === 'a') setNleTool('select');
      else if (k === 'b') setNleTool('razor');
      else if (k === 't') setNleTool('ripple');
      else if (k === 'n') setSnapBeat((v) => !v);
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [workspace]);

  const durationSec = Math.max(1, transport.totalFrames / Math.max(1, transport.fps));
  const beatSec = 60 / Math.max(20, transport.bpm);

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
      setCanvasSize({ w: Math.max(200, Math.floor(wr.width)), h: Math.max(120, Math.floor(br.height)) });
    };
    update();
    const ro = new ResizeObserver(update);
    ro.observe(bodyEl);
    ro.observe(wrapEl);
    return () => ro.disconnect();
  }, []);

  const totalTracksH = RULER_H + timeline.tracks.length * TRACK_H + 6;
  const effectiveCanvasH = Math.max(canvasSize.h, totalTracksH);
  const effectiveCanvasW = Math.max(canvasSize.w, Math.ceil((durationSec + 2) * pxPerSec));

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
  }, [effectiveCanvasW, effectiveCanvasH, timeline, transport.seconds, transport.fps, pxPerSec, beatSec, durationSec, drag, hoverSec, hoverClipId, theme]);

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
        const edge = Math.abs(lx - x1) <= EDGE_HIT_PX ? ('in' as const) : Math.abs(lx - x2) <= EDGE_HIT_PX ? ('out' as const) : null;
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

  const zoomToFit = () => {
    const avail = Math.max(240, canvasSize.w - 40);
    setPxPerSec(Math.max(16, Math.min(160, Math.floor(avail / Math.max(1, durationSec)))));
  };

  const selectedClip = timeline.clips.find((c) => c.id === timeline.selectedClipId) ?? null;

  return (
    <section className="studio-bottom">
      <div className="bottom-toolbar">
        <div className="topbar-group">
          {workspace === 'edit' && (
            <>
              <button type="button" className={`resolve-tl-tool ${nleTool === 'select' ? 'active' : ''}`} onClick={() => setNleTool('select')} title="选择工具 (A)">
                <CursorIcon size={12} /> <span>选择</span>
              </button>
              <button type="button" className={`resolve-tl-tool ${nleTool === 'ripple' ? 'active' : ''}`} onClick={() => setNleTool('ripple')} title="波纹裁剪 (T)">
                <span>裁剪</span>
              </button>
              <button type="button" className={`resolve-tl-tool ${nleTool === 'razor' ? 'active' : ''}`} onClick={() => setNleTool('razor')} title="切刀分割 (B)">
                <ScissorsIcon size={12} /> <span>切刀</span>
              </button>
              <button type="button" className={`resolve-tl-tool ${nleTool === 'slip' ? 'active' : ''}`} onClick={() => setNleTool('slip')} title="滑移编辑">
                <span>滑移</span>
              </button>
              <div className="topbar-sep" />
              <button type="button" className="resolve-tl-tool" disabled={!selectedClip} onClick={() => selectedClip && onNleOp({ op: 'ripple_delete', trackId: selectedClip.trackId, clipId: selectedClip.id })}>
                波纹删除
              </button>
              <button type="button" className="resolve-tl-tool" disabled={!selectedClip} onClick={() => selectedClip && onNleOp({ op: 'split_av_jl_cut', clipId: selectedClip.id, audioHeadDeltaSec: -0.6, audioTailDeltaSec: 0 })}>
                J-Cut
              </button>
              <button type="button" className="resolve-tl-tool" disabled={!selectedClip} onClick={() => selectedClip && onNleOp({ op: 'split_av_jl_cut', clipId: selectedClip.id, audioHeadDeltaSec: 0, audioTailDeltaSec: 0.6 })}>
                L-Cut
              </button>
              <button type="button" className="resolve-tl-tool" disabled={!selectedClip} onClick={() => selectedClip && onNleOp({ op: 'auto_silence_cut', clipId: selectedClip.id, thresholdDb: -36, minSilenceSec: 0.35 })}>
                自动切气口
              </button>
            </>
          )}

          {workspace === 'motion' && (
            <>
              <span style={{ fontSize: 12, fontWeight: 600, color: 'var(--text-primary)', paddingRight: 4 }}>时间轴</span>
              {timeline.markers.slice(0, 8).map((m) => (
                <button key={m.id} type="button" className="resolve-tl-tool" onClick={() => onSeek(Math.round(m.timeSec * transport.fps))}>
                  <span style={{ width: 6, height: 6, borderRadius: '50%', background: m.color }} />
                  {m.label}
                </button>
              ))}
            </>
          )}

          {workspace === 'forge3d' && (
            <>
              <span style={{ fontSize: 12, fontWeight: 600, color: 'var(--text-primary)', paddingRight: 4 }}>动画片段</span>
              {forge3d.animations.map((a) => (
                <button key={a.id} type="button" className={`resolve-tl-tool ${forge3d.activeAnimationId === a.id ? 'active-soft' : ''}`} onClick={() => onSelectAnimation(a.id)}>
                  {a.name} ({a.durationSec}s)
                </button>
              ))}
            </>
          )}
        </div>

        <div className="topbar-group">
          <button type="button" className={`resolve-tl-tool ${snapBeat ? 'active-soft' : ''}`} onClick={() => setSnapBeat((v) => !v)} title="节拍吸附 (N)">
            吸附
          </button>
          <span className="mono card-sub">{transport.bpm} BPM</span>
          <div className="topbar-sep" />
          <button type="button" className="resolve-tl-tool" onClick={zoomToFit} title="适配全长">
            适配
          </button>
          <button type="button" className="icon-btn" onClick={() => setPxPerSec((z) => Math.max(16, z - 12))} title="Zoom Out">
            −
          </button>
          <input
            type="range"
            className="range-slider"
            style={{ width: 88 }}
            min={16}
            max={180}
            value={pxPerSec}
            onChange={(e) => setPxPerSec(Number(e.target.value))}
            title="Timeline Zoom (Alt/Ctrl+Wheel)"
            aria-label="Timeline zoom"
          />
          <button type="button" className="icon-btn" onClick={() => setPxPerSec((z) => Math.min(180, z + 12))} title="Zoom In">
            +
          </button>
        </div>
      </div>

      <div className="timeline-body" ref={bodyRef}>
        <div className="track-headers">
          <div className="track-header-spacer">
            <span>轨道</span>
            <span className="mono">{timeline.tracks.length}</span>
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
                <span style={{ flex: 1, minWidth: 0, fontSize: 10.5, fontWeight: 500, color: tr.muted ? 'var(--text-muted)' : 'var(--text-primary)', overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                  {tr.name}
                </span>
                <div style={{ display: 'flex', gap: 1 }}>
                  <button type="button" className={`track-mini-btn ${tr.muted ? 'on-mute' : ''}`} onClick={() => onTrackToggle(tr.id, 'muted')} title="Mute">M</button>
                  <button type="button" className={`track-mini-btn ${tr.solo ? 'on-solo' : ''}`} onClick={() => onTrackToggle(tr.id, 'solo')} title="Solo">S</button>
                  <button type="button" className={`track-mini-btn ${tr.locked ? 'on-lock' : ''}`} onClick={() => onTrackToggle(tr.id, 'locked')} title="Lock">L</button>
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
