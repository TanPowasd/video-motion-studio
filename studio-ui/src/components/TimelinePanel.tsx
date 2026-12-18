import React, { useEffect, useRef, useState } from 'react';
import type {
  Forge3DState,
  InboxRequest,
  MediaPoolItem,
  NleOp,
  NleToolMode,
  TimelineState,
  TrackKind,
  TransportState,
  WorkspaceMode,
} from '../ipc/types';
import type { StudioTheme } from './TopBar';
import { MEDIA_DRAG_MIME } from './LeftRail';
import { CursorIcon, ScissorsIcon } from './Icons';
import { formatTimecode } from './ViewportHud';
import {
  drawTimelineCanvas,
  RULER_H,
  TRACK_H,
  type TimelineDrag,
  type TimelineDropPreview,
} from './timelineDraw';

interface TimelinePanelProps {
  workspace: WorkspaceMode;
  timeline: TimelineState;
  inbox: InboxRequest[];
  transport: TransportState;
  forge3d: Forge3DState;
  theme: StudioTheme;
  nleTool: NleToolMode;
  snapBeat: boolean;
  onNleToolChange: (tool: NleToolMode) => void;
  onToggleSnap: () => void;
  onSeek: (frame: number) => void;
  onSelectClip: (clipId: string | null) => void;
  onTrackToggle: (trackId: string, field: 'muted' | 'solo' | 'locked' | 'visible') => void;
  onNleOp: (op: NleOp) => void;
  onSetOverride: (nodeId: string, prop: string, value: number | string | boolean) => void;
  onSelectAnimation: (animId: string) => void;
}

const EDGE_HIT_PX = 8;

function isCompatibleTrack(srcKind: TrackKind | undefined, dstKind: TrackKind): boolean {
  if (!srcKind) return true;
  return srcKind === dstKind;
}

export const TimelinePanel: React.FC<TimelinePanelProps> = ({
  workspace,
  timeline,
  inbox,
  transport,
  forge3d,
  theme,
  nleTool,
  snapBeat,
  onNleToolChange,
  onToggleSnap,
  onSeek,
  onSelectClip,
  onTrackToggle,
  onNleOp,
  onSetOverride,
  onSelectAnimation,
}) => {
  const bodyRef = useRef<HTMLDivElement | null>(null);
  const headersRef = useRef<HTMLDivElement | null>(null);
  const wrapRef = useRef<HTMLDivElement | null>(null);
  const canvasRef = useRef<HTMLCanvasElement | null>(null);

  const [pxPerSec, setPxPerSec] = useState(64);
  const [drag, setDrag] = useState<TimelineDrag | null>(null);
  const [dropPreview, setDropPreview] = useState<TimelineDropPreview | null>(null);
  const [hoverSec, setHoverSec] = useState<number | null>(null);
  const [hoverClipId, setHoverClipId] = useState<string | null>(null);
  const [hoverCursor, setHoverCursor] = useState<string>('default');
  const [canvasSize, setCanvasSize] = useState({ w: 960, h: 200 });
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

  const snapTime = (sec: number, excludeClipId?: string): number => {
    const clamped = Math.max(0, Math.min(durationSec, sec));
    if (!snapBeat) return clamped;

    const candidates: number[] = [transport.seconds];
    const step = beatSec * 0.5;
    candidates.push(Math.round(clamped / step) * step);
    for (const c of timeline.clips) {
      if (c.id === excludeClipId) continue;
      candidates.push(c.startSec, c.startSec + c.durationSec);
    }

    let best = clamped;
    let bestPx = 8;
    for (const cand of candidates) {
      const distPx = Math.abs(cand - clamped) * pxPerSec;
      if (distPx < bestPx) {
        bestPx = distPx;
        best = cand;
      }
    }
    return Math.max(0, Math.min(durationSec, best));
  };

  useEffect(() => {
    const bodyEl = bodyRef.current;
    const wrapEl = wrapRef.current;
    if (!bodyEl || !wrapEl) return;
    const update = () => {
      const br = bodyEl.getBoundingClientRect();
      const wr = wrapEl.getBoundingClientRect();
      setCanvasSize({ w: Math.max(240, Math.floor(wr.width)), h: Math.max(100, Math.floor(br.height)) });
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
      inbox,
      playheadSec: transport.seconds,
      fps: transport.fps,
      pxPerSec,
      beatSec,
      durationSec,
      drag,
      dropPreview,
      hoverSec,
      hoverClipId,
      theme,
    });
  }, [
    effectiveCanvasW,
    effectiveCanvasH,
    timeline,
    inbox,
    transport.seconds,
    transport.fps,
    pxPerSec,
    beatSec,
    durationSec,
    drag,
    dropPreview,
    hoverSec,
    hoverClipId,
    theme,
  ]);

  const hitTest = (lx: number, ly: number) => {
    const sec = Math.max(0, lx / pxPerSec);
    if (ly <= RULER_H) return { zone: 'ruler' as const, sec };
    const trackIdx = Math.floor((ly - RULER_H) / TRACK_H);
    const track = timeline.tracks[trackIdx];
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

    // Right-click selects the hit clip immediately before opening context menu!
    if (e.button === 2) {
      if (hit.zone === 'clip') onSelectClip(hit.clip.id);
      return;
    }
    if (e.button !== 0) return;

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
    if (hit.edge || nleTool === 'ripple') {
      const edge = hit.edge ?? (hit.sec - hit.clip.startSec < hit.clip.durationSec * 0.5 ? 'in' : 'out');
      setDrag({ kind: 'trim', clip: hit.clip, edge, startMouseSec: hit.sec, previewDeltaSec: 0 });
    } else {
      setDrag({
        kind: 'move',
        clip: hit.clip,
        originSec: hit.clip.startSec,
        originTrackId: hit.clip.trackId,
        startMouseSec: hit.sec,
        previewSec: hit.clip.startSec,
        previewTrackId: hit.clip.trackId,
      });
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
        if (workspace === 'edit' && nleTool === 'razor') setHoverCursor('crosshair');
        else if (hit.edge || nleTool === 'ripple') setHoverCursor('ew-resize');
        else setHoverCursor('grab');
      } else {
        setHoverClipId(null);
        setHoverCursor(workspace === 'edit' && nleTool === 'razor' ? 'crosshair' : 'default');
      }
      return;
    }

    if (drag.kind === 'scrub') {
      emitSeek(Math.round(Math.min(durationSec, sec) * transport.fps));
    } else if (drag.kind === 'move') {
      const nextSec = snapTime(Math.max(0, drag.originSec + (sec - drag.startMouseSec)), drag.clip.id);
      const originTrack = timeline.tracks.find((t) => t.id === drag.originTrackId);
      const hoverTrackIdx = Math.floor((ly - RULER_H) / TRACK_H);
      const hoverTrack = timeline.tracks[hoverTrackIdx];
      const nextTrackId =
        hoverTrack && !hoverTrack.locked && isCompatibleTrack(originTrack?.kind, hoverTrack.kind)
          ? hoverTrack.id
          : drag.previewTrackId;
      setDrag({ ...drag, previewSec: nextSec, previewTrackId: nextTrackId });
    } else {
      const rawEdgeSec =
        drag.edge === 'out'
          ? drag.clip.startSec + drag.clip.durationSec + (sec - drag.startMouseSec)
          : drag.clip.startSec + (sec - drag.startMouseSec);
      const snappedEdge = snapTime(rawEdgeSec, drag.clip.id);
      const snappedDelta =
        drag.edge === 'out'
          ? snappedEdge - (drag.clip.startSec + drag.clip.durationSec)
          : snappedEdge - drag.clip.startSec;
      setDrag({ ...drag, previewDeltaSec: snappedDelta });
    }
  };

  const handlePointerUp = () => {
    if (!drag) return;
    if (drag.kind === 'move') {
      const movedTime = Math.abs(drag.previewSec - drag.originSec) > 0.01;
      const movedTrack = drag.previewTrackId !== drag.originTrackId;
      if (movedTime || movedTrack) {
        const track = timeline.tracks.find((t) => t.id === drag.originTrackId);
        if (track?.kind === 'motion') {
          onSetOverride(drag.clip.id, 'startSec', Number(drag.previewSec.toFixed(3)));
        } else if (nleTool === 'slip') {
          onNleOp({ op: 'slip_edit', clipId: drag.clip.id, deltaSec: Number((drag.previewSec - drag.originSec).toFixed(3)) });
        } else {
          onNleOp({
            op: 'move_clip',
            clipId: drag.clip.id,
            trackId: drag.previewTrackId,
            newStartSec: Number(drag.previewSec.toFixed(3)),
          });
        }
      }
    } else if (drag.kind === 'trim' && Math.abs(drag.previewDeltaSec) > 0.01) {
      const track = timeline.tracks.find((t) => t.id === drag.clip.trackId);
      if (track?.kind === 'motion') {
        const val =
          drag.edge === 'out'
            ? Math.max(0.25, drag.clip.durationSec + drag.previewDeltaSec)
            : Math.max(0, drag.clip.startSec + drag.previewDeltaSec);
        onSetOverride(drag.clip.id, drag.edge === 'out' ? 'durationSec' : 'startSec', Number(val.toFixed(3)));
      } else {
        onNleOp({
          op: 'ripple_trim',
          clipId: drag.clip.id,
          edge: drag.edge,
          deltaSec: Number(drag.previewDeltaSec.toFixed(3)),
        });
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

  // Sync track headers vertical scroll with timeline scroll wrap
  const handleScrollSync = (e: React.UIEvent<HTMLDivElement>) => {
    if (headersRef.current) {
      headersRef.current.scrollTop = e.currentTarget.scrollTop;
    }
  };

  // Drag-and-drop from Media Pool OR OS Files directly onto a track!
  const computeDropTarget = (e: React.DragEvent<HTMLDivElement>, mediaKind?: string) => {
    const canvas = canvasRef.current;
    if (!canvas) return null;
    const rect = canvas.getBoundingClientRect();
    const lx = Math.max(0, e.clientX - rect.left);
    const ly = e.clientY - rect.top;
    const sec = snapTime(lx / pxPerSec);
    const idx = Math.max(0, Math.min(timeline.tracks.length - 1, Math.floor((ly - RULER_H) / TRACK_H)));
    let track = timeline.tracks[idx];
    if (mediaKind === 'audio') {
      if (!track || track.kind !== 'audio') {
        track = timeline.tracks.find((t) => t.kind === 'audio') ?? track;
      }
    } else if (mediaKind === 'video' || mediaKind === 'image') {
      if (!track || track.kind !== 'video') {
        track = timeline.tracks.find((t) => t.kind === 'video') ?? track;
      }
    }
    return track ? { trackId: track.id, startSec: Number(sec.toFixed(3)) } : null;
  };

  const handleDragOverTimeline = (e: React.DragEvent<HTMLDivElement>) => {
    const hasMedia = e.dataTransfer.types.includes(MEDIA_DRAG_MIME);
    const hasFiles = e.dataTransfer.types.includes('Files');
    if (!hasMedia && !hasFiles) return;
    e.preventDefault();
    e.dataTransfer.dropEffect = 'copy';

    const target = computeDropTarget(e);
    if (target) {
      setDropPreview({
        trackId: target.trackId,
        startSec: target.startSec,
        durationSec: 4.0,
        label: hasFiles ? '导入文件上轨' : '拖放落轨',
      });
    }
  };

  const handleDropTimeline = (e: React.DragEvent<HTMLDivElement>) => {
    e.preventDefault();
    setDropPreview(null);

    const rawMedia = e.dataTransfer.getData(MEDIA_DRAG_MIME);
    if (rawMedia) {
      try {
        const item = JSON.parse(rawMedia) as MediaPoolItem;
        const target = computeDropTarget(e, item.kind);
        onNleOp({
          op: 'append_clip',
          mediaId: item.id,
          trackId: target?.trackId,
          startSec: target?.startSec,
        });
        return;
      } catch {
        // Fallback below
      }
    }

    const files = Array.from(e.dataTransfer.files ?? []);
    if (files.length > 0) {
      const paths = files
        .map((f) => (f as File & { path?: string }).path || f.name)
        .filter(Boolean);
      onNleOp({ op: 'import_media', paths, autoAppend: true });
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
      {/* Pure Timeline Toolbar (Zero Duplicate Transport or AI Box Clutter) */}
      <div className="bottom-toolbar" style={{ display: 'flex', justifyContent: 'space-between' }}>
        <div className="dr-spine-left">
          {workspace === 'edit' ? (
            <>
              <button
                type="button"
                className={`resolve-tl-tool ${nleTool === 'select' ? 'active' : ''}`}
                onClick={() => onNleToolChange('select')}
                title="选择与拖拽片段 (A)"
              >
                <CursorIcon size={11} /> <span>选择</span>
              </button>
              <button
                type="button"
                className={`resolve-tl-tool ${nleTool === 'razor' ? 'active' : ''}`}
                onClick={() => onNleToolChange('razor')}
                title="切刀分割片段 (B)"
              >
                <ScissorsIcon size={11} /> <span>切刀</span>
              </button>
              <button
                type="button"
                className={`resolve-tl-tool ${nleTool === 'ripple' ? 'active' : ''}`}
                onClick={() => onNleToolChange('ripple')}
                title="波纹修剪入出点 (T)"
              >
                修剪
              </button>
              <button
                type="button"
                className={`resolve-tl-tool ${nleTool === 'slip' ? 'active' : ''}`}
                onClick={() => onNleToolChange('slip')}
                title="滑移素材内容 (Y)"
              >
                滑移
              </button>
              <div className="topbar-sep" />
              <button
                type="button"
                className={`resolve-tl-tool ${snapBeat ? 'active-soft' : ''}`}
                onClick={onToggleSnap}
                title="磁铁吸附：节拍、播放头与片段边缘 (N)"
              >
                吸附
              </button>
              <button
                type="button"
                className="resolve-tl-tool"
                disabled={!selectedClip}
                onClick={() => selectedClip && onNleOp({ op: 'ripple_delete', trackId: selectedClip.trackId, clipId: selectedClip.id })}
                title="波纹删除选中片段 (Shift+Del)"
              >
                波纹删除
              </button>
              <button
                type="button"
                className="resolve-tl-tool"
                disabled={!selectedClip}
                onClick={() => selectedClip && onNleOp({ op: 'split_av_jl_cut', clipId: selectedClip.id, audioHeadDeltaSec: -0.6, audioTailDeltaSec: 0 })}
                title="将选中片段音频前置 0.6s"
              >
                J-Cut
              </button>
              <button
                type="button"
                className="resolve-tl-tool"
                disabled={!selectedClip}
                onClick={() => selectedClip && onNleOp({ op: 'auto_silence_cut', clipId: selectedClip.id, thresholdDb: -36, minSilenceSec: 0.35 })}
                title="自动检测并切除静音气口"
              >
                切气口
              </button>
            </>
          ) : (
            <>
              <span className="tag violet">3D 动作片段轨</span>
              {forge3d.animations.map((a) => (
                <button
                  key={a.id}
                  type="button"
                  className={`resolve-tl-tool ${forge3d.activeAnimationId === a.id ? 'active' : ''}`}
                  onClick={() => onSelectAnimation(a.id)}
                >
                  {a.name} ({a.durationSec}s)
                </button>
              ))}
            </>
          )}
        </div>

        <div className="dr-spine-right">
          {selectedClip && (
            <span className="card-sub mono" style={{ maxWidth: 160, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
              已选：{selectedClip.label}
            </span>
          )}
          <span className="card-sub">缩放</span>
          <input
            type="range"
            className="range-slider"
            style={{ width: 80 }}
            min={16}
            max={180}
            value={pxPerSec}
            onChange={(e) => setPxPerSec(Number(e.target.value))}
            title="缩放时间轴 (Ctrl/Alt+滚轮)"
            aria-label="缩放时间轴"
          />
        </div>
      </div>

      {/* Upper Full-Extent Overview Mini-Timeline (Consistent 00:00:00:00 base!) */}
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
            <span>00:00:00:00</span>
            <span>{formatTimecode(Math.round(durationSec * 0.5 * transport.fps), transport.fps)}</span>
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

      {/* Lower Multi-Track Timeline with Synced Vertical Scroll & Drag-Drop */}
      <div
        className={`timeline-body ${dropPreview ? 'drop-active' : ''}`}
        ref={bodyRef}
        onDragOver={handleDragOverTimeline}
        onDragLeave={() => setDropPreview(null)}
        onDrop={handleDropTimeline}
      >
        <div className="track-headers" ref={headersRef}>
          <div className="track-header-spacer mono">
            <span>轨道</span>
            <span>{timeline.tracks.length}</span>
          </div>
          {timeline.tracks.map((tr, idx) => {
            const isAudio = tr.kind === 'audio';
            const isFx = tr.kind === 'motion' || tr.kind === 'subtitle' || tr.kind === 'adjustment';
            const badge = tr.id.length <= 4 ? tr.id.toUpperCase() : isAudio ? `A${idx + 1}` : `V${idx + 1}`;
            return (
              <div key={tr.id} className="track-header-row" title={tr.name}>
                <span className={`resolve-track-badge ${isAudio ? 'audio' : isFx ? 'fx' : ''}`}>
                  {badge}
                </span>
                <div style={{ display: 'flex', gap: 1 }}>
                  <button type="button" className={`track-mini-btn ${tr.muted ? 'on-mute' : ''}`} onClick={() => onTrackToggle(tr.id, 'muted')} title="静音 / 隐藏">M</button>
                  <button type="button" className={`track-mini-btn ${tr.solo ? 'on-solo' : ''}`} onClick={() => onTrackToggle(tr.id, 'solo')} title="独奏">S</button>
                  <button type="button" className={`track-mini-btn ${tr.locked ? 'on-lock' : ''}`} onClick={() => onTrackToggle(tr.id, 'locked')} title="锁定轨道">L</button>
                </div>
              </div>
            );
          })}
        </div>

        <div
          className="timeline-scroll-wrap"
          ref={wrapRef}
          onWheel={handleWheel}
          onScroll={handleScrollSync}
        >
          <div className="timeline-canvas-wrap" style={{ width: effectiveCanvasW, minHeight: effectiveCanvasH }}>
            <canvas
              ref={canvasRef}
              className="timeline-canvas"
              style={{
                width: effectiveCanvasW,
                height: effectiveCanvasH,
                cursor: drag?.kind === 'move' ? 'grabbing' : hoverCursor,
              }}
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
