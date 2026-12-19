import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type {
  Forge3DState,
  InboxRequest,
  MediaPoolItem,
  NleOp,
  NleToolMode,
  TimelineMarker,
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
  estimateMarkerPillWidth,
  RULER_H,
  TRACK_H,
  type SnapSource,
  type TimelineDrag,
  type TimelineDropPreview,
} from './timelineDraw';
import '../styles/timeline-pro.css';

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
const SNAP_THRESHOLD_PX = 8;
const MARKER_PALETTE = ['#38bdf8', '#f59e0b', '#a855f7', '#22c55e', '#f43f5e'];

// Persist work-area In/Out & user local markers across page switches within session
let sessionWorkRange: { inSec: number | null; outSec: number | null } = { inSec: null, outSec: null };
let sessionLocalMarkers: TimelineMarker[] = [];

type RulerHoverTarget =
  | { kind: 'inbox'; request: InboxRequest; clientX: number; clientY: number }
  | { kind: 'marker'; marker: TimelineMarker; clientX: number; clientY: number };

interface SnapResult {
  sec: number;
  snapped: boolean;
  snapSec: number | null;
  source: SnapSource | null;
}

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
  const overviewTrackRef = useRef<HTMLDivElement | null>(null);
  const markerBtnRef = useRef<HTMLButtonElement | null>(null);

  const [pxPerSec, setPxPerSec] = useState(64);
  const [drag, setDrag] = useState<TimelineDrag | null>(null);
  const [dropPreview, setDropPreview] = useState<TimelineDropPreview | null>(null);
  const [hoverSec, setHoverSec] = useState<number | null>(null);
  const [hoverClipId, setHoverClipId] = useState<string | null>(null);
  const [hoverCursor, setHoverCursor] = useState<string>('default');
  const [rulerHover, setRulerHover] = useState<RulerHoverTarget | null>(null);
  const [canvasSize, setCanvasSize] = useState({ w: 960, h: 200 });
  const [scrollMetrics, setScrollMetrics] = useState({
    left: 0,
    top: 0,
    clientW: 960,
    clientH: 200,
    scrollW: 960,
    scrollH: 200,
  });

  // Work-Area In/Out & Local Markers
  const [workInSec, setWorkInSec] = useState<number | null>(() => sessionWorkRange.inSec);
  const [workOutSec, setWorkOutSec] = useState<number | null>(() => sessionWorkRange.outSec);
  const [localMarkers, setLocalMarkers] = useState<TimelineMarker[]>(() => sessionLocalMarkers);
  const [markerPopPos, setMarkerPopPos] = useState<{ left: number; bottom: number } | null>(null);

  // Multi-clip selection state synced cleanly with external timeline.selectedClipId
  const [selectedClipIds, setSelectedClipIds] = useState<string[]>(() =>
    timeline.selectedClipId ? [timeline.selectedClipId] : [],
  );
  const internalPrimarySelRef = useRef<string | null>(timeline.selectedClipId);

  // Overview viewport pan/resize drag state
  const [overviewDragging, setOverviewDragging] = useState(false);
  const overviewDragRef = useRef<{
    mode: 'pan' | 'resize-l' | 'resize-r';
    startX: number;
    trackW: number;
    startScrollLeft: number;
    startVisStartSec: number;
    startVisEndSec: number;
    moved: boolean;
  } | null>(null);

  const pendingSeekRef = useRef<number | null>(null);
  const rafSeekRef = useRef<number | null>(null);

  const durationSec = Math.max(4, transport.totalFrames / Math.max(1, transport.fps));
  const beatSec = 60 / Math.max(20, transport.bpm);

  const hasWorkRange = workInSec !== null || workOutSec !== null;
  const effectiveInSec = Math.max(0, Math.min(durationSec, workInSec ?? 0));
  const effectiveOutSec = Math.max(effectiveInSec, Math.min(durationSec, workOutSec ?? durationSec));

  useEffect(() => {
    sessionWorkRange = { inSec: workInSec, outSec: workOutSec };
  }, [workInSec, workOutSec]);

  useEffect(() => {
    sessionLocalMarkers = localMarkers;
  }, [localMarkers]);

  // Sync external selection updates without breaking Shift+Click / Marquee multi-select
  useEffect(() => {
    if (timeline.selectedClipId !== internalPrimarySelRef.current) {
      internalPrimarySelRef.current = timeline.selectedClipId;
      setSelectedClipIds(timeline.selectedClipId ? [timeline.selectedClipId] : []);
    }
  }, [timeline.selectedClipId]);

  // Prune deleted clips from multi-selection
  useEffect(() => {
    const validIds = new Set(timeline.clips.map((c) => c.id));
    setSelectedClipIds((prev) => {
      const next = prev.filter((id) => validIds.has(id));
      return next.length === prev.length ? prev : next;
    });
  }, [timeline.clips]);

  const commitSelection = useCallback(
    (ids: string[], explicitPrimary?: string | null) => {
      const unique = Array.from(new Set(ids));
      const primary =
        explicitPrimary !== undefined
          ? explicitPrimary
          : unique.length > 0
            ? unique[unique.length - 1]
            : null;
      internalPrimarySelRef.current = primary;
      setSelectedClipIds(unique);
      onSelectClip(primary);
    },
    [onSelectClip],
  );

  const allMarkers = useMemo(
    () => [...timeline.markers, ...localMarkers].sort((a, b) => a.timeSec - b.timeSec),
    [timeline.markers, localMarkers],
  );

  const emitSeek = useCallback(
    (frame: number) => {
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
    },
    [onSeek],
  );

  const snapTimeWithMeta = useCallback(
    (sec: number, excludeClipIds?: Set<string>): SnapResult => {
      const clamped = Math.max(0, Math.min(durationSec, sec));
      if (!snapBeat) {
        return { sec: clamped, snapped: false, snapSec: null, source: null };
      }

      const candidates: Array<{ t: number; source: SnapSource; biasPx: number }> = [
        { t: transport.seconds, source: 'playhead', biasPx: -1.2 },
      ];

      if (hasWorkRange) {
        candidates.push(
          { t: effectiveInSec, source: 'inout', biasPx: -0.6 },
          { t: effectiveOutSec, source: 'inout', biasPx: -0.6 },
        );
      }

      for (const m of allMarkers) {
        candidates.push({ t: m.timeSec, source: 'marker', biasPx: -0.5 });
      }

      for (const c of timeline.clips) {
        if (excludeClipIds?.has(c.id)) continue;
        candidates.push(
          { t: c.startSec, source: 'clip', biasPx: -0.4 },
          { t: c.startSec + c.durationSec, source: 'clip', biasPx: -0.4 },
        );
      }

      const step = beatSec * 0.5;
      candidates.push({ t: Math.round(clamped / step) * step, source: 'beat', biasPx: 0 });

      let bestSec = clamped;
      let bestScore = SNAP_THRESHOLD_PX;
      let bestSource: SnapSource | null = null;
      for (const cand of candidates) {
        const distPx = Math.abs(cand.t - clamped) * pxPerSec;
        if (distPx <= SNAP_THRESHOLD_PX && distPx + cand.biasPx < bestScore) {
          bestScore = distPx + cand.biasPx;
          bestSec = cand.t;
          bestSource = cand.source;
        }
      }

      if (bestSource !== null) {
        const finalSec = Math.max(0, Math.min(durationSec, bestSec));
        return { sec: finalSec, snapped: true, snapSec: finalSec, source: bestSource };
      }
      return { sec: clamped, snapped: false, snapSec: null, source: null };
    },
    [
      durationSec,
      snapBeat,
      transport.seconds,
      hasWorkRange,
      effectiveInSec,
      effectiveOutSec,
      allMarkers,
      timeline.clips,
      beatSec,
      pxPerSec,
    ],
  );

  const syncScrollMetrics = useCallback(() => {
    const wrapEl = wrapRef.current;
    if (!wrapEl) return;
    setScrollMetrics({
      left: wrapEl.scrollLeft,
      top: wrapEl.scrollTop,
      clientW: Math.max(1, wrapEl.clientWidth),
      clientH: Math.max(1, wrapEl.clientHeight),
      scrollW: Math.max(1, wrapEl.scrollWidth),
      scrollH: Math.max(1, wrapEl.scrollHeight),
    });
  }, []);

  useEffect(() => {
    const bodyEl = bodyRef.current;
    const wrapEl = wrapRef.current;
    if (!bodyEl || !wrapEl) return;
    const update = () => {
      const br = bodyEl.getBoundingClientRect();
      const wr = wrapEl.getBoundingClientRect();
      setCanvasSize({ w: Math.max(240, Math.floor(wr.width)), h: Math.max(100, Math.floor(br.height)) });
      syncScrollMetrics();
    };
    update();
    const ro = new ResizeObserver(update);
    ro.observe(bodyEl);
    ro.observe(wrapEl);
    return () => ro.disconnect();
  }, [syncScrollMetrics]);

  const totalTracksH = RULER_H + timeline.tracks.length * TRACK_H + 2;
  const effectiveCanvasH = Math.max(scrollMetrics.clientH, totalTracksH);
  const effectiveCanvasW = Math.max(canvasSize.w, Math.ceil((durationSec + 4) * pxPerSec));

  useEffect(() => {
    const raf = window.requestAnimationFrame(syncScrollMetrics);
    return () => window.cancelAnimationFrame(raf);
  }, [pxPerSec, effectiveCanvasW, effectiveCanvasH, syncScrollMetrics]);

  // Draw timeline canvas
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
      selectedClipIds,
      markers: allMarkers,
      workInSec,
      workOutSec,
      hoverInboxId: rulerHover?.kind === 'inbox' ? rulerHover.request.id : null,
      hoverMarkerId: rulerHover?.kind === 'marker' ? rulerHover.marker.id : null,
      viewportLeftPx: scrollMetrics.left,
      viewportWidthPx: scrollMetrics.clientW,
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
    selectedClipIds,
    allMarkers,
    workInSec,
    workOutSec,
    rulerHover,
    scrollMetrics.left,
    scrollMetrics.clientW,
  ]);

  // Work-Area & Marker actions
  const handleSetInPoint = useCallback(() => {
    const nextIn = Number(Math.max(0, Math.min(durationSec - 0.1, transport.seconds)).toFixed(3));
    setWorkInSec(nextIn);
    setWorkOutSec((prevOut) => (prevOut !== null && prevOut <= nextIn + 0.05 ? durationSec : prevOut));
  }, [durationSec, transport.seconds]);

  const handleSetOutPoint = useCallback(() => {
    const nextOut = Number(Math.max(0.1, Math.min(durationSec, transport.seconds)).toFixed(3));
    setWorkOutSec(nextOut);
    setWorkInSec((prevIn) => (prevIn !== null && prevIn >= nextOut - 0.05 ? 0 : prevIn));
  }, [durationSec, transport.seconds]);

  const handleClearWorkRange = useCallback(() => {
    setWorkInSec(null);
    setWorkOutSec(null);
  }, []);

  const handleAddMarker = useCallback(() => {
    const t = Number(Math.max(0, Math.min(durationSec, transport.seconds)).toFixed(3));
    setLocalMarkers((prev) => {
      const existingIdx = prev.findIndex((m) => Math.abs(m.timeSec - t) < 0.06);
      if (existingIdx >= 0) {
        const cur = prev[existingIdx];
        const nextColor =
          MARKER_PALETTE[(MARKER_PALETTE.indexOf(cur.color) + 1) % MARKER_PALETTE.length];
        return prev.map((m, i) => (i === existingIdx ? { ...m, color: nextColor } : m));
      }
      const nextNum = prev.length + 1;
      const color = MARKER_PALETTE[(nextNum - 1) % MARKER_PALETTE.length];
      return [
        ...prev,
        {
          id: `local-m-${Date.now()}-${nextNum}`,
          timeSec: t,
          label: `标记 ${String(nextNum).padStart(2, '0')}`,
          color,
        },
      ];
    });
  }, [durationSec, transport.seconds]);

  const scrollTimeIntoView = useCallback(
    (sec: number) => {
      const wrapEl = wrapRef.current;
      if (!wrapEl) return;
      const targetX = sec * pxPerSec;
      const margin = 48;
      if (targetX < wrapEl.scrollLeft + margin || targetX > wrapEl.scrollLeft + wrapEl.clientWidth - margin) {
        wrapEl.scrollLeft = Math.max(0, targetX - wrapEl.clientWidth * 0.4);
        syncScrollMetrics();
      }
    },
    [pxPerSec, syncScrollMetrics],
  );

  const handleJumpMarker = useCallback(
    (dir: -1 | 1) => {
      if (allMarkers.length === 0) return;
      const cur = transport.seconds;
      let target: TimelineMarker;
      if (dir === -1) {
        const prev = [...allMarkers].reverse().find((m) => m.timeSec < cur - 0.05);
        target = prev ?? allMarkers[allMarkers.length - 1];
      } else {
        const next = allMarkers.find((m) => m.timeSec > cur + 0.05);
        target = next ?? allMarkers[0];
      }
      onSeek(Math.round(target.timeSec * transport.fps));
      scrollTimeIntoView(target.timeSec);
    },
    [allMarkers, transport.seconds, transport.fps, onSeek, scrollTimeIntoView],
  );

  const handleBatchRippleDelete = useCallback(() => {
    const idsToDel = new Set(selectedClipIds);
    const clips = timeline.clips
      .filter((c) => {
        if (!idsToDel.has(c.id)) return false;
        const tr = timeline.tracks.find((t) => t.id === c.trackId);
        return tr && !tr.locked;
      })
      .sort((a, b) => b.startSec - a.startSec);

    if (clips.length === 0) return;
    for (const clip of clips) {
      onNleOp({ op: 'ripple_delete', trackId: clip.trackId, clipId: clip.id });
    }
    commitSelection([], null);
  }, [selectedClipIds, timeline.clips, timeline.tracks, onNleOp, commitSelection]);

  const handleFitZoom = useCallback(() => {
    const wrapEl = wrapRef.current;
    const availW = Math.max(240, (wrapEl?.clientWidth ?? canvasSize.w) - 24);
    const fitPx = Math.max(16, Math.min(180, Math.floor(availW / durationSec)));
    setPxPerSec(fitPx);
    if (wrapEl) {
      wrapEl.scrollLeft = 0;
      window.requestAnimationFrame(syncScrollMetrics);
    }
  }, [canvasSize.w, durationSec, syncScrollMetrics]);

  // Scoped non-conflicting keyboard shortcuts (Alt+I / Alt+O / Alt+X / M + multi-select Delete/Escape)
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement | null;
      const tag = target?.tagName;
      if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT' || target?.isContentEditable) {
        return;
      }

      if (e.key === 'Escape') {
        if (markerPopPos) setMarkerPopPos(null);
        if (selectedClipIds.length > 1) {
          commitSelection(timeline.selectedClipId ? [timeline.selectedClipId] : []);
        }
        return;
      }

      if ((e.key === 'Delete' || e.key === 'Backspace') && selectedClipIds.length > 1) {
        e.preventDefault();
        e.stopPropagation();
        handleBatchRippleDelete();
        return;
      }

      const lower = e.key.toLowerCase();
      if (e.altKey && !e.ctrlKey && !e.metaKey) {
        if (lower === 'i') {
          e.preventDefault();
          handleSetInPoint();
        } else if (lower === 'o') {
          e.preventDefault();
          handleSetOutPoint();
        } else if (lower === 'x') {
          e.preventDefault();
          handleClearWorkRange();
        }
        return;
      }

      if (!e.ctrlKey && !e.metaKey && !e.altKey && lower === 'm' && workspace === 'edit') {
        e.preventDefault();
        handleAddMarker();
      }
    };

    window.addEventListener('keydown', onKeyDown, true);
    return () => window.removeEventListener('keydown', onKeyDown, true);
  }, [
    workspace,
    markerPopPos,
    selectedClipIds.length,
    timeline.selectedClipId,
    commitSelection,
    handleBatchRippleDelete,
    handleSetInPoint,
    handleSetOutPoint,
    handleClearWorkRange,
    handleAddMarker,
  ]);

  // Close marker popover on outside click
  useEffect(() => {
    if (!markerPopPos) return;
    const onDown = (e: MouseEvent) => {
      const el = e.target as HTMLElement | null;
      if (el?.closest('.tlp-marker-popover') || el?.closest('.tlp-marker-count-btn')) return;
      setMarkerPopPos(null);
    };
    window.addEventListener('pointerdown', onDown);
    return () => window.removeEventListener('pointerdown', onDown);
  }, [markerPopPos]);

  const hitTest = (lx: number, ly: number) => {
    const sec = Math.max(0, lx / pxPerSec);
    if (ly <= RULER_H) {
      // 1. Work-Area In/Out bracket handles
      if (hasWorkRange) {
        if (Math.abs(lx - effectiveInSec * pxPerSec) <= 7) {
          return { zone: 'inout-handle' as const, edge: 'in' as const, sec: effectiveInSec };
        }
        if (Math.abs(lx - effectiveOutSec * pxPerSec) <= 7) {
          return { zone: 'inout-handle' as const, edge: 'out' as const, sec: effectiveOutSec };
        }
      }
      // 2. Pending AI Inbox diamond markers (drawn at y=17.5 above tick baseline)
      for (const req of inbox) {
        if (req.status === 'done') continue;
        const rx = req.seconds * pxPerSec;
        if (Math.abs(lx - rx) <= 9 && ly >= 8 && ly <= RULER_H) {
          return { zone: 'inbox-marker' as const, sec: req.seconds, request: req };
        }
      }
      // 3. Section & Local markers on ruler
      for (let i = allMarkers.length - 1; i >= 0; i--) {
        const m = allMarkers[i];
        const mx = m.timeSec * pxPerSec;
        const mw = estimateMarkerPillWidth(m.label);
        if (lx >= mx - 3 && lx <= mx + mw + 4 && ly >= 11 && ly <= RULER_H) {
          return { zone: 'marker' as const, sec: m.timeSec, marker: m };
        }
      }
      return { zone: 'ruler' as const, sec };
    }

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
    const lx = e.clientX - rect.left;
    const ly = e.clientY - rect.top;
    const hit = hitTest(lx, ly);

    // Right-click selects the hit clip immediately (preserving multi-selection if already included)
    if (e.button === 2) {
      if (hit.zone === 'clip' && !selectedClipIds.includes(hit.clip.id)) {
        commitSelection([hit.clip.id], hit.clip.id);
      }
      return;
    }
    if (e.button !== 0) return;

    // Direct click on AI Inbox diamond -> seek to exact frame
    if (hit.zone === 'inbox-marker') {
      onSeek(hit.request.frame);
      return;
    }

    // Direct click on section / local marker -> seek directly
    if (hit.zone === 'marker') {
      onSeek(Math.round(hit.marker.timeSec * transport.fps));
      return;
    }

    e.currentTarget.setPointerCapture(e.pointerId);

    // Drag Work-Area In/Out bracket handle on ruler
    if (hit.zone === 'inout-handle') {
      setDrag({ kind: 'inout', edge: hit.edge, snapGuideSec: null, snapSource: null });
      return;
    }

    // Scrub playhead on ruler
    if (hit.zone === 'ruler') {
      setDrag({ kind: 'scrub' });
      const snapped = snapTimeWithMeta(hit.sec);
      onSeek(Math.round(snapped.sec * transport.fps));
      return;
    }

    // Empty track area -> start marquee selection box drag (plain click still seeks on pointerUp!)
    if (hit.zone !== 'clip') {
      setDrag({
        kind: 'marquee',
        startX: lx,
        startY: ly,
        currX: lx,
        currY: ly,
        additive: e.shiftKey || e.ctrlKey || e.metaKey,
        initialSelection: selectedClipIds,
        moved: false,
      });
      return;
    }

    // Shift+Click / Ctrl+Click toggles multi-clip selection cleanly
    if (e.shiftKey || e.ctrlKey || e.metaKey) {
      if (selectedClipIds.includes(hit.clip.id)) {
        const next = selectedClipIds.filter((id) => id !== hit.clip.id);
        commitSelection(next);
      } else {
        commitSelection([...selectedClipIds, hit.clip.id], hit.clip.id);
      }
      return;
    }

    const alreadyInMulti = selectedClipIds.length > 1 && selectedClipIds.includes(hit.clip.id);
    if (!alreadyInMulti) {
      commitSelection([hit.clip.id], hit.clip.id);
    }

    if (hit.track.locked) return;
    if (workspace === 'edit' && nleTool === 'razor') {
      const snapped = snapTimeWithMeta(hit.sec);
      onNleOp({ op: 'razor_cut', trackId: hit.track.id, timeSec: snapped.sec });
      return;
    }

    if (hit.edge || nleTool === 'ripple') {
      const edge = hit.edge ?? (hit.sec - hit.clip.startSec < hit.clip.durationSec * 0.5 ? 'in' : 'out');
      setDrag({
        kind: 'trim',
        clip: hit.clip,
        edge,
        startMouseSec: hit.sec,
        previewDeltaSec: 0,
        snapGuideSec: null,
        snapSource: null,
      });
    } else {
      const movingIds = alreadyInMulti
        ? selectedClipIds.filter((id) => {
            const c = timeline.clips.find((x) => x.id === id);
            const tr = c ? timeline.tracks.find((t) => t.id === c.trackId) : null;
            return Boolean(c && tr && !tr.locked);
          })
        : [hit.clip.id];

      setDrag({
        kind: 'move',
        clip: hit.clip,
        originSec: hit.clip.startSec,
        originTrackId: hit.clip.trackId,
        startMouseSec: hit.sec,
        previewSec: hit.clip.startSec,
        previewTrackId: hit.clip.trackId,
        movingClipIds: movingIds,
        snapGuideSec: null,
        snapSource: null,
        moved: false,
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
      if (hit.zone === 'inbox-marker') {
        setHoverClipId(null);
        setHoverCursor('pointer');
        setRulerHover({
          kind: 'inbox',
          request: hit.request,
          clientX: rect.left + hit.request.seconds * pxPerSec,
          clientY: rect.top,
        });
      } else if (hit.zone === 'marker') {
        setHoverClipId(null);
        setHoverCursor('pointer');
        setRulerHover({
          kind: 'marker',
          marker: hit.marker,
          clientX: rect.left + hit.marker.timeSec * pxPerSec,
          clientY: rect.top,
        });
      } else if (hit.zone === 'inout-handle') {
        setRulerHover(null);
        setHoverClipId(null);
        setHoverCursor('ew-resize');
      } else if (hit.zone === 'clip') {
        setRulerHover(null);
        setHoverClipId(hit.clip.id);
        if (workspace === 'edit' && nleTool === 'razor') setHoverCursor('crosshair');
        else if (hit.edge || nleTool === 'ripple') setHoverCursor('ew-resize');
        else setHoverCursor('grab');
      } else {
        setRulerHover(null);
        setHoverClipId(null);
        setHoverCursor(workspace === 'edit' && nleTool === 'razor' ? 'crosshair' : 'default');
      }
      return;
    }

    setRulerHover(null);

    if (drag.kind === 'scrub') {
      emitSeek(Math.round(Math.min(durationSec, sec) * transport.fps));
    } else if (drag.kind === 'inout') {
      const snapped = snapTimeWithMeta(sec);
      if (drag.edge === 'in') {
        const clamped = Number(Math.max(0, Math.min(effectiveOutSec - 0.1, snapped.sec)).toFixed(3));
        setWorkInSec(clamped);
      } else {
        const clamped = Number(Math.max(effectiveInSec + 0.1, Math.min(durationSec, snapped.sec)).toFixed(3));
        setWorkOutSec(clamped);
      }
      setDrag({ ...drag, snapGuideSec: snapped.snapSec, snapSource: snapped.source });
    } else if (drag.kind === 'marquee') {
      const moved = drag.moved || Math.hypot(lx - drag.startX, ly - drag.startY) > 4;
      const nextDrag = { ...drag, currX: lx, currY: ly, moved };
      setDrag(nextDrag);

      if (moved) {
        const rx1 = Math.min(drag.startX, lx);
        const rx2 = Math.max(drag.startX, lx);
        const ry1 = Math.max(RULER_H, Math.min(drag.startY, ly));
        const ry2 = Math.max(drag.startY, ly);
        const hitIds: string[] = [];

        for (const clip of timeline.clips) {
          const trackIdx = timeline.tracks.findIndex((t) => t.id === clip.trackId);
          if (trackIdx < 0) continue;
          const cx1 = clip.startSec * pxPerSec;
          const cx2 = (clip.startSec + clip.durationSec) * pxPerSec;
          const cy1 = RULER_H + trackIdx * TRACK_H + 3;
          const cy2 = cy1 + TRACK_H - 6;
          if (cx2 >= rx1 && cx1 <= rx2 && cy2 >= ry1 && cy1 <= ry2) {
            hitIds.push(clip.id);
          }
        }
        const nextSel = drag.additive
          ? Array.from(new Set([...drag.initialSelection, ...hitIds]))
          : hitIds;
        setSelectedClipIds(nextSel);
      }
    } else if (drag.kind === 'move') {
      const movingIds = drag.movingClipIds && drag.movingClipIds.length > 0 ? drag.movingClipIds : [drag.clip.id];
      const excludeSet = new Set(movingIds);
      const isMulti = movingIds.length > 1;

      // Prevent any clip in a multi-selection from dragging past 0s
      const minGroupStart = movingIds.reduce((minV, id) => {
        const c = timeline.clips.find((x) => x.id === id);
        return c ? Math.min(minV, c.startSec) : minV;
      }, drag.originSec);
      const minPrimaryStart = Math.max(0, drag.originSec - minGroupStart);

      const rawStart = Math.max(minPrimaryStart, drag.originSec + (sec - drag.startMouseSec));
      const headSnap = snapTimeWithMeta(rawStart, excludeSet);
      const tailSnap = snapTimeWithMeta(rawStart + drag.clip.durationSec, excludeSet);

      let nextSec = rawStart;
      let snapGuideSec: number | null = null;
      let snapSource: SnapSource | null = null;

      const headDist = headSnap.snapped ? Math.abs(headSnap.sec - rawStart) : Infinity;
      const tailDist = tailSnap.snapped
        ? Math.abs(tailSnap.sec - (rawStart + drag.clip.durationSec))
        : Infinity;

      if (headSnap.snapped && headDist <= tailDist) {
        nextSec = Math.max(minPrimaryStart, headSnap.sec);
        snapGuideSec = headSnap.snapSec;
        snapSource = headSnap.source;
      } else if (tailSnap.snapped) {
        nextSec = Math.max(minPrimaryStart, tailSnap.sec - drag.clip.durationSec);
        snapGuideSec = tailSnap.snapSec;
        snapSource = tailSnap.source;
      }

      const originTrack = timeline.tracks.find((t) => t.id === drag.originTrackId);
      const hoverTrackIdx = Math.floor((ly - RULER_H) / TRACK_H);
      const hoverTrack = timeline.tracks[hoverTrackIdx];
      const nextTrackId =
        !isMulti && hoverTrack && !hoverTrack.locked && isCompatibleTrack(originTrack?.kind, hoverTrack.kind)
          ? hoverTrack.id
          : drag.previewTrackId;
      const moved =
        drag.moved ||
        Math.abs(nextSec - drag.originSec) > 0.01 ||
        nextTrackId !== drag.originTrackId;

      setDrag({
        ...drag,
        previewSec: nextSec,
        previewTrackId: nextTrackId,
        snapGuideSec,
        snapSource,
        moved,
      });
    } else {
      const rawEdgeSec =
        drag.edge === 'out'
          ? drag.clip.startSec + drag.clip.durationSec + (sec - drag.startMouseSec)
          : drag.clip.startSec + (sec - drag.startMouseSec);
      const snapped = snapTimeWithMeta(rawEdgeSec, new Set([drag.clip.id]));
      const snappedDelta =
        drag.edge === 'out'
          ? snapped.sec - (drag.clip.startSec + drag.clip.durationSec)
          : snapped.sec - drag.clip.startSec;
      setDrag({
        ...drag,
        previewDeltaSec: snappedDelta,
        snapGuideSec: snapped.snapSec,
        snapSource: snapped.source,
      });
    }
  };

  const handlePointerUp = () => {
    if (!drag) return;
    if (drag.kind === 'marquee') {
      if (!drag.moved) {
        const sec = Math.max(0, drag.startX / pxPerSec);
        if (!drag.additive) {
          commitSelection([], null);
        }
        onSeek(Math.round(snapTimeWithMeta(sec).sec * transport.fps));
      } else {
        commitSelection(selectedClipIds);
      }
    } else if (drag.kind === 'move') {
      const movingIds = drag.movingClipIds && drag.movingClipIds.length > 0 ? drag.movingClipIds : [drag.clip.id];
      const deltaSec = drag.previewSec - drag.originSec;
      const movedTime = Math.abs(deltaSec) > 0.01;
      const movedTrack = movingIds.length === 1 && drag.previewTrackId !== drag.originTrackId;

      if (!movedTime && !movedTrack && movingIds.length > 1) {
        // Plain click on an already-multi-selected clip collapses to just that clip
        commitSelection([drag.clip.id], drag.clip.id);
      } else if (movedTime || movedTrack) {
        if (movingIds.length > 1) {
          for (const id of movingIds) {
            const c = timeline.clips.find((x) => x.id === id);
            if (!c) continue;
            const tr = timeline.tracks.find((t) => t.id === c.trackId);
            const nextStart = Number(Math.max(0, c.startSec + deltaSec).toFixed(3));
            if (tr?.kind === 'motion') {
              onSetOverride(c.id, 'startSec', nextStart);
            } else {
              onNleOp({ op: 'move_clip', clipId: c.id, trackId: c.trackId, newStartSec: nextStart });
            }
          }
        } else {
          const track = timeline.tracks.find((t) => t.id === drag.originTrackId);
          if (track?.kind === 'motion') {
            onSetOverride(drag.clip.id, 'startSec', Number(drag.previewSec.toFixed(3)));
          } else if (nleTool === 'slip') {
            onNleOp({
              op: 'slip_edit',
              clipId: drag.clip.id,
              deltaSec: Number(deltaSec.toFixed(3)),
            });
          } else {
            onNleOp({
              op: 'move_clip',
              clipId: drag.clip.id,
              trackId: drag.previewTrackId,
              newStartSec: Number(drag.previewSec.toFixed(3)),
            });
          }
        }
      }
    } else if (drag.kind === 'trim' && Math.abs(drag.previewDeltaSec) > 0.01) {
      const track = timeline.tracks.find((t) => t.id === drag.clip.trackId);
      if (track?.kind === 'motion') {
        const val =
          drag.edge === 'out'
            ? Math.max(0.25, drag.clip.durationSec + drag.previewDeltaSec)
            : Math.max(0, drag.clip.startSec + drag.previewDeltaSec);
        onSetOverride(
          drag.clip.id,
          drag.edge === 'out' ? 'durationSec' : 'startSec',
          Number(val.toFixed(3)),
        );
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
      const wrapEl = wrapRef.current;
      const rect = wrapEl?.getBoundingClientRect();
      const pointerOffset = rect ? e.clientX - rect.left : 0;
      const anchorSec = wrapEl ? (wrapEl.scrollLeft + pointerOffset) / pxPerSec : 0;
      const factor = e.deltaY < 0 ? 1.14 : 0.88;
      const nextPx = Math.max(16, Math.min(180, Math.round(pxPerSec * factor)));
      setPxPerSec(nextPx);
      if (wrapEl) {
        window.requestAnimationFrame(() => {
          wrapEl.scrollLeft = Math.max(0, anchorSec * nextPx - pointerOffset);
          syncScrollMetrics();
        });
      }
    } else if (e.shiftKey && wrapRef.current) {
      e.preventDefault();
      wrapRef.current.scrollLeft += e.deltaY;
      syncScrollMetrics();
    }
  };

  const handleScrollSync = (e: React.UIEvent<HTMLDivElement>) => {
    if (headersRef.current) {
      headersRef.current.scrollTop = e.currentTarget.scrollTop;
    }
    syncScrollMetrics();
  };

  // Drag-and-drop from Media Pool OR OS Files directly onto a track
  const computeDropTarget = (e: React.DragEvent<HTMLDivElement>, mediaKind?: string) => {
    const canvas = canvasRef.current;
    if (!canvas) return null;
    const rect = canvas.getBoundingClientRect();
    const lx = Math.max(0, e.clientX - rect.left);
    const ly = e.clientY - rect.top;
    const snapped = snapTimeWithMeta(lx / pxPerSec);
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
    return track
      ? {
          trackId: track.id,
          startSec: Number(snapped.sec.toFixed(3)),
          snapGuideSec: snapped.snapSec,
          snapSource: snapped.source,
        }
      : null;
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
        snapGuideSec: target.snapGuideSec,
        snapSource: target.snapSource,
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

  const scrubOverviewAtClientX = useCallback(
    (clientX: number) => {
      const el = overviewTrackRef.current;
      if (!el) return;
      const rect = el.getBoundingClientRect();
      const ratio = Math.max(0, Math.min(1, (clientX - rect.left) / Math.max(1, rect.width)));
      emitSeek(Math.round(ratio * Math.max(1, transport.totalFrames - 1)));
    },
    [emitSeek, transport.totalFrames],
  );

  // Overview Zoom Viewport Window Pointer Handlers (smooth horizontal pan + edge zoom)
  const startOverviewViewportDrag = (
    e: React.PointerEvent<HTMLDivElement>,
    mode: 'pan' | 'resize-l' | 'resize-r',
  ) => {
    e.stopPropagation();
    const trackEl = overviewTrackRef.current;
    const wrapEl = wrapRef.current;
    if (!trackEl || !wrapEl) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    const visStart = wrapEl.scrollLeft / pxPerSec;
    const visEnd = Math.min(durationSec, (wrapEl.scrollLeft + wrapEl.clientWidth) / pxPerSec);
    overviewDragRef.current = {
      mode,
      startX: e.clientX,
      trackW: Math.max(1, trackEl.getBoundingClientRect().width),
      startScrollLeft: wrapEl.scrollLeft,
      startVisStartSec: visStart,
      startVisEndSec: visEnd,
      moved: false,
    };
    setOverviewDragging(true);
  };

  const moveOverviewViewportDrag = (e: React.PointerEvent<HTMLDivElement>) => {
    const st = overviewDragRef.current;
    const wrapEl = wrapRef.current;
    if (!st || !wrapEl) return;
    e.stopPropagation();
    const dx = e.clientX - st.startX;
    if (Math.abs(dx) > 2) st.moved = true;
    const deltaSec = (dx / st.trackW) * durationSec;

    if (st.mode === 'pan') {
      const maxScroll = Math.max(0, wrapEl.scrollWidth - wrapEl.clientWidth);
      const nextScroll = Math.max(0, Math.min(maxScroll, st.startScrollLeft + deltaSec * pxPerSec));
      wrapEl.scrollLeft = nextScroll;
      syncScrollMetrics();
    } else {
      const minSpanSec = Math.max(1.2, wrapEl.clientWidth / 180);
      let nextStart = st.startVisStartSec;
      let nextEnd = st.startVisEndSec;
      if (st.mode === 'resize-l') {
        nextStart = Math.max(0, Math.min(st.startVisEndSec - minSpanSec, st.startVisStartSec + deltaSec));
      } else {
        nextEnd = Math.min(durationSec, Math.max(st.startVisStartSec + minSpanSec, st.startVisEndSec + deltaSec));
      }
      const nextSpan = Math.max(minSpanSec, nextEnd - nextStart);
      const nextPx = Math.max(16, Math.min(180, Math.round(wrapEl.clientWidth / nextSpan)));
      setPxPerSec(nextPx);
      window.requestAnimationFrame(() => {
        if (!wrapRef.current) return;
        wrapRef.current.scrollLeft = Math.max(0, nextStart * nextPx);
        syncScrollMetrics();
      });
    }
  };

  const endOverviewViewportDrag = (e: React.PointerEvent<HTMLDivElement>) => {
    const st = overviewDragRef.current;
    if (!st) return;
    e.stopPropagation();
    if (!st.moved && st.mode === 'pan') {
      // Plain click inside overview viewport seeks playhead cleanly
      scrubOverviewAtClientX(e.clientX);
    }
    overviewDragRef.current = null;
    setOverviewDragging(false);
  };

  const selectedClip = timeline.clips.find((c) => c.id === timeline.selectedClipId) ?? null;
  const selectedSet = useMemo(() => new Set(selectedClipIds), [selectedClipIds]);
  const multiCount = selectedClipIds.length;
  const playheadPct = Math.max(0, Math.min(100, (transport.seconds / durationSec) * 100));

  // Overview horizontal zoom viewport geometry
  const visStartSec = scrollMetrics.left / pxPerSec;
  const visDurSec = scrollMetrics.clientW / pxPerSec;
  const vpWidthPct = Math.max(5, Math.min(100, (visDurSec / durationSec) * 100));
  const vpLeftPct = Math.max(0, Math.min(100 - vpWidthPct, (visStartSec / durationSec) * 100));
  const canPanOverview = effectiveCanvasW > scrollMetrics.clientW + 4;

  // Vertical hidden tracks indicator (if user shrinks bottom panel or adds many tracks)
  const hiddenTracksBelow = Math.max(
    0,
    Math.ceil((totalTracksH - (scrollMetrics.top + scrollMetrics.clientH) - 4) / TRACK_H),
  );

  const inPct = Math.max(0, Math.min(100, (effectiveInSec / durationSec) * 100));
  const outPct = Math.max(inPct, Math.min(100, (effectiveOutSec / durationSec) * 100));

  const toggleMarkerPopover = () => {
    if (markerPopPos) {
      setMarkerPopPos(null);
      return;
    }
    const rect = markerBtnRef.current?.getBoundingClientRect();
    if (!rect) return;
    const popW = 268;
    setMarkerPopPos({
      left: Math.max(10, Math.min(window.innerWidth - popW - 10, rect.left - 80)),
      bottom: window.innerHeight - rect.top + 6,
    });
  };

  return (
    <section className="studio-bottom">
      {/* Pro Timeline Toolbar */}
      <div className="bottom-toolbar" style={{ display: 'flex', justifyContent: 'space-between' }}>
        <div className="dr-spine-left tlp-toolbar-left">
          {workspace === 'edit' ? (
            <>
              <div className="tlp-tool-capsule" role="group" aria-label="剪辑工具">
                <button
                  type="button"
                  className={`resolve-tl-tool ${nleTool === 'select' ? 'active' : ''}`}
                  onClick={() => onNleToolChange('select')}
                  title="选择与框选拖拽片段 (A) · Shift+点击多选 · 空白处拖框多选"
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
              </div>

              <div className="topbar-sep" />

              <button
                type="button"
                className={`resolve-tl-tool ${snapBeat ? 'active-soft' : ''}`}
                onClick={onToggleSnap}
                title="磁铁吸附：播放头、片段边缘、标记与节拍 (N)"
              >
                吸附
              </button>
              <button
                type="button"
                className={`resolve-tl-tool ${multiCount > 1 ? 'tlp-batch-delete-btn' : ''}`}
                disabled={multiCount === 0 && !selectedClip}
                onClick={() => {
                  if (multiCount > 1) {
                    handleBatchRippleDelete();
                  } else if (selectedClip) {
                    onNleOp({
                      op: 'ripple_delete',
                      trackId: selectedClip.trackId,
                      clipId: selectedClip.id,
                    });
                  }
                }}
                title={
                  multiCount > 1
                    ? `批量波纹删除已选的 ${multiCount} 个片段 (Del)`
                    : '波纹删除选中片段 (Shift+Del)'
                }
              >
                {multiCount > 1 ? `批量删除 (${multiCount})` : '波纹删除'}
              </button>
              <button
                type="button"
                className="resolve-tl-tool"
                disabled={!selectedClip}
                onClick={() =>
                  selectedClip &&
                  onNleOp({
                    op: 'split_av_jl_cut',
                    clipId: selectedClip.id,
                    audioHeadDeltaSec: -0.6,
                    audioTailDeltaSec: 0,
                  })
                }
                title="将选中片段音频前置 0.6s"
              >
                J-Cut
              </button>
              <button
                type="button"
                className="resolve-tl-tool"
                disabled={!selectedClip}
                onClick={() =>
                  selectedClip &&
                  onNleOp({
                    op: 'auto_silence_cut',
                    clipId: selectedClip.id,
                    thresholdDb: -36,
                    minSilenceSec: 0.35,
                  })
                }
                title="自动检测并切除静音气口"
              >
                切气口
              </button>

              <div className="topbar-sep" />

              {/* Work-Area In/Out Range Controls */}
              <div className="tlp-tool-capsule" role="group" aria-label="工作区间入出点">
                <button
                  type="button"
                  className={`resolve-tl-tool tlp-btn-inout ${workInSec !== null ? 'has-range' : ''}`}
                  onClick={handleSetInPoint}
                  title="在当前播放头设置工作区入点 (Alt+I)"
                >
                  [ 入点
                </button>
                <button
                  type="button"
                  className={`resolve-tl-tool tlp-btn-inout ${workOutSec !== null ? 'has-range' : ''}`}
                  onClick={handleSetOutPoint}
                  title="在当前播放头设置工作区出点 (Alt+O)"
                >
                  出点 ]
                </button>
              </div>

              {/* Local Marker Add & Jump Capsule */}
              <div className="tlp-tool-capsule" role="group" aria-label="时间轴标记">
                <button
                  type="button"
                  className="tlp-btn-icon-mini"
                  disabled={allMarkers.length === 0}
                  onClick={() => handleJumpMarker(-1)}
                  title="跳至上一个标记"
                  aria-label="上一个标记"
                >
                  ‹
                </button>
                <button
                  type="button"
                  className="resolve-tl-tool"
                  onClick={handleAddMarker}
                  title="在当前播放头添加本地标记，重复点击切换颜色 (M)"
                >
                  + 标记
                </button>
                <button
                  type="button"
                  className="tlp-btn-icon-mini"
                  disabled={allMarkers.length === 0}
                  onClick={() => handleJumpMarker(1)}
                  title="跳至下一个标记"
                  aria-label="下一个标记"
                >
                  ›
                </button>
                <button
                  ref={markerBtnRef}
                  type="button"
                  className={`tlp-marker-count-btn ${markerPopPos ? 'open' : ''}`}
                  onClick={toggleMarkerPopover}
                  title="查看并管理全部标记"
                >
                  {allMarkers.length}
                </button>
              </div>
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

        <div className="dr-spine-right tlp-toolbar-right">
          {hasWorkRange && (
            <button
              type="button"
              className="tlp-range-pill mono"
              onClick={handleClearWorkRange}
              title={`工作区间 ${effectiveInSec.toFixed(2)}s – ${effectiveOutSec.toFixed(2)}s · 点击清除入出点 (Alt+X)`}
            >
              <span>区间 {(effectiveOutSec - effectiveInSec).toFixed(1)}s</span>
              <span>×</span>
            </button>
          )}

          {multiCount > 1 ? (
            <span className="tlp-sel-pill mono">
              <span>已选 {multiCount} 片段</span>
              <button
                type="button"
                className="tlp-sel-clear"
                onClick={() => commitSelection([], null)}
                title="取消多选 (Esc)"
                aria-label="取消多选"
              >
                ×
              </button>
            </span>
          ) : (
            selectedClip && (
              <span
                className="card-sub mono"
                style={{
                  maxWidth: 148,
                  overflow: 'hidden',
                  textOverflow: 'ellipsis',
                  whiteSpace: 'nowrap',
                }}
                title={selectedClip.label}
              >
                已选：{selectedClip.label}
              </span>
            )
          )}

          <button
            type="button"
            className="tlp-fit-btn"
            onClick={handleFitZoom}
            title="缩放到全片适应当前窗口"
          >
            适应
          </button>
          <span className="card-sub">缩放</span>
          <input
            type="range"
            className="range-slider"
            style={{ width: 72 }}
            min={16}
            max={180}
            value={pxPerSec}
            onChange={(e) => setPxPerSec(Number(e.target.value))}
            title={`缩放时间轴 (${pxPerSec}px/s · Ctrl/Alt+滚轮)`}
            aria-label="缩放时间轴"
          />
        </div>
      </div>

      {/* Upper Full-Extent Overview Mini-Timeline with Draggable Zoom Viewport Window */}
      <div className="dr-overview-row">
        <div className="dr-overview-gutter">
          <span>全片总览</span>
        </div>
        <div
          ref={overviewTrackRef}
          className="dr-overview-track"
          onPointerDown={(e) => {
            e.currentTarget.setPointerCapture(e.pointerId);
            scrubOverviewAtClientX(e.clientX);
          }}
          onPointerMove={(e) => {
            if (e.buttons === 1 && !overviewDragRef.current) scrubOverviewAtClientX(e.clientX);
          }}
          title="全片总览条：点击标尺快速跳转，拖动半透明视口框水平平移时间轴"
        >
          <div className="dr-overview-ruler">
            <span>00:00:00:00</span>
            <span>{formatTimecode(Math.round(durationSec * 0.5 * transport.fps), transport.fps)}</span>
            <span>{formatTimecode(Math.round(durationSec * transport.fps), transport.fps)}</span>
          </div>

          {/* Work-Area In/Out brackets on Overview Bar */}
          {hasWorkRange && (
            <>
              {inPct > 0 && (
                <div className="tlp-overview-inout-curtain" style={{ left: 0, width: `${inPct}%` }} />
              )}
              {outPct < 100 && (
                <div
                  className="tlp-overview-inout-curtain"
                  style={{ left: `${outPct}%`, width: `${100 - outPct}%` }}
                />
              )}
              <div
                className="tlp-overview-inout-band"
                style={{ left: `${inPct}%`, width: `${Math.max(0.6, outPct - inPct)}%` }}
              />
            </>
          )}

          {/* Overview Marker Ticks */}
          {allMarkers.map((m) => {
            const leftPct = Math.max(0, Math.min(100, (m.timeSec / durationSec) * 100));
            return (
              <div
                key={m.id}
                className="tlp-overview-marker-tick"
                style={{ left: `${leftPct}%`, background: m.color }}
              />
            );
          })}

          {/* Overview Pending AI Inbox Diamonds */}
          {inbox
            .filter((r) => r.status !== 'done')
            .map((r) => {
              const leftPct = Math.max(0, Math.min(100, (r.seconds / durationSec) * 100));
              const bg =
                r.status === 'question' ? '#f59e0b' : r.status === 'claimed' ? '#60a5fa' : '#34d399';
              return (
                <div
                  key={r.id}
                  className="tlp-overview-inbox-dot"
                  style={{ left: `${leftPct}%`, background: bg }}
                />
              );
            })}

          <div className="dr-overview-bars">
            {timeline.clips.map((c) => {
              const isAudio = timeline.tracks.find((t) => t.id === c.trackId)?.kind === 'audio';
              const leftPct = Math.max(0, Math.min(100, (c.startSec / durationSec) * 100));
              const wPct = Math.max(1.2, Math.min(100 - leftPct, (c.durationSec / durationSec) * 100));
              const isSel = selectedSet.has(c.id);
              return (
                <div
                  key={c.id}
                  className={`dr-overview-clip ${isAudio ? 'audio' : ''} ${isSel ? 'tlp-overview-clip-selected' : ''}`}
                  style={{ left: `${leftPct}%`, width: `${wPct}%` }}
                />
              );
            })}
          </div>

          {/* Interactive Translucent Draggable Zoom-Viewport Indicator */}
          <div
            className={`tlp-overview-viewport ${overviewDragging ? 'dragging' : ''} ${!canPanOverview ? 'full-fit' : ''}`}
            style={{ left: `${vpLeftPct}%`, width: `${vpWidthPct}%` }}
            onPointerDown={(e) => startOverviewViewportDrag(e, 'pan')}
            onPointerMove={moveOverviewViewportDrag}
            onPointerUp={endOverviewViewportDrag}
            onPointerCancel={endOverviewViewportDrag}
            onDoubleClick={(e) => {
              e.stopPropagation();
              handleFitZoom();
            }}
            title={
              canPanOverview
                ? '当前时间轴可视窗口：左右拖动平移视图，拖动两端把手缩放，双击适应全片'
                : '当前已显示全片：拖动左右把手放大局部视图'
            }
          >
            <div className="tlp-overview-vp-grip" />
            <div
              className="tlp-overview-vp-handle left"
              onPointerDown={(e) => startOverviewViewportDrag(e, 'resize-l')}
              onPointerMove={moveOverviewViewportDrag}
              onPointerUp={endOverviewViewportDrag}
              onPointerCancel={endOverviewViewportDrag}
            />
            <div
              className="tlp-overview-vp-handle right"
              onPointerDown={(e) => startOverviewViewportDrag(e, 'resize-r')}
              onPointerMove={moveOverviewViewportDrag}
              onPointerUp={endOverviewViewportDrag}
              onPointerCancel={endOverviewViewportDrag}
            />
          </div>

          <div className="dr-overview-playhead" style={{ left: `${playheadPct}%` }} />
        </div>
      </div>

      {/* Lower Multi-Track Timeline with Synced Vertical Scroll & Drag-Drop */}
      <div
        className={`timeline-body tlp-timeline-body ${dropPreview ? 'drop-active' : ''}`}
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
            const badge =
              tr.id.length <= 4 ? tr.id.toUpperCase() : isAudio ? `A${idx + 1}` : `V${idx + 1}`;
            return (
              <div key={tr.id} className="track-header-row tlp-track-row" title={tr.name}>
                <span className={`resolve-track-badge ${isAudio ? 'audio' : isFx ? 'fx' : ''}`}>
                  {badge}
                </span>
                <div style={{ display: 'flex', gap: 1 }}>
                  <button
                    type="button"
                    className={`track-mini-btn ${tr.muted ? 'on-mute' : ''}`}
                    onClick={() => onTrackToggle(tr.id, 'muted')}
                    title="静音 / 隐藏"
                  >
                    M
                  </button>
                  <button
                    type="button"
                    className={`track-mini-btn ${tr.solo ? 'on-solo' : ''}`}
                    onClick={() => onTrackToggle(tr.id, 'solo')}
                    title="独奏"
                  >
                    S
                  </button>
                  <button
                    type="button"
                    className={`track-mini-btn ${tr.locked ? 'on-lock' : ''}`}
                    onClick={() => onTrackToggle(tr.id, 'locked')}
                    title="锁定轨道"
                  >
                    L
                  </button>
                </div>
              </div>
            );
          })}
        </div>

        {hiddenTracksBelow > 0 && (
          <button
            type="button"
            className="tlp-more-tracks-cue"
            onClick={() => {
              if (wrapRef.current) {
                wrapRef.current.scrollTo({
                  top: wrapRef.current.scrollHeight,
                  behavior: 'smooth',
                });
              }
            }}
            title="点击向下滚动查看折叠在底部的轨道"
          >
            ↓ 还有 {hiddenTracksBelow} 轨
          </button>
        )}

        <div
          className="timeline-scroll-wrap"
          ref={wrapRef}
          onWheel={handleWheel}
          onScroll={handleScrollSync}
        >
          <div
            className="timeline-canvas-wrap"
            style={{ width: effectiveCanvasW, minHeight: effectiveCanvasH }}
          >
            <canvas
              ref={canvasRef}
              className="timeline-canvas"
              style={{
                width: effectiveCanvasW,
                height: effectiveCanvasH,
                cursor:
                  drag?.kind === 'move'
                    ? 'grabbing'
                    : drag?.kind === 'marquee' && drag.moved
                      ? 'crosshair'
                      : drag?.kind === 'inout' || drag?.kind === 'trim'
                        ? 'ew-resize'
                        : hoverCursor,
              }}
              onPointerDown={handlePointerDown}
              onPointerMove={handlePointerMove}
              onPointerUp={handlePointerUp}
              onPointerLeave={() => {
                setHoverSec(null);
                setHoverClipId(null);
                setRulerHover(null);
              }}
            />
          </div>
        </div>
      </div>

      {/* Fixed-Position Hover Tooltip for AI Inbox Diamonds & Ruler Markers */}
      {rulerHover && !drag && (
        <div
          className={`tlp-ruler-tooltip ${rulerHover.kind === 'inbox' ? rulerHover.request.status : ''}`}
          style={{
            left: Math.max(10, Math.min(window.innerWidth - 282, rulerHover.clientX - 110)),
            bottom: window.innerHeight - rulerHover.clientY + 8,
          }}
        >
          {rulerHover.kind === 'inbox' ? (
            <>
              <div className="tlp-tooltip-head">
                <span className={`tlp-tooltip-status ${rulerHover.request.status}`}>
                  ◆{' '}
                  {rulerHover.request.status === 'question'
                    ? 'AI 待答复'
                    : rulerHover.request.status === 'claimed'
                      ? 'AI 处理中'
                      : 'AI 批注'}
                </span>
                <span className="mono card-sub">
                  {formatTimecode(rulerHover.request.frame, transport.fps)} · F
                  {rulerHover.request.frame}
                </span>
              </div>
              <div className="tlp-tooltip-body">{rulerHover.request.prompt}</div>
              <div className="tlp-tooltip-foot">
                <span className="mono">
                  {rulerHover.request.sourceRef ?? rulerHover.request.hitNodeId ?? '画面批注'}
                </span>
                <span>点击跳转至该帧</span>
              </div>
            </>
          ) : (
            <>
              <div className="tlp-tooltip-head">
                <span style={{ display: 'inline-flex', alignItems: 'center', gap: 5, fontWeight: 600 }}>
                  <span
                    className="tlp-marker-swatch"
                    style={{ background: rulerHover.marker.color }}
                  />
                  <span>{rulerHover.marker.label}</span>
                </span>
                <span className="mono card-sub">
                  {formatTimecode(
                    Math.round(rulerHover.marker.timeSec * transport.fps),
                    transport.fps,
                  )}
                </span>
              </div>
              <div className="tlp-tooltip-foot">
                <span>
                  {rulerHover.marker.id.startsWith('local-') ? '本地标记' : '工程章节标记'}
                </span>
                <span>点击跳转</span>
              </div>
            </>
          )}
        </div>
      )}

      {/* Fixed-Position Upward Marker Directory Popover */}
      {markerPopPos && (
        <div
          className="tlp-marker-popover"
          style={{ left: markerPopPos.left, bottom: markerPopPos.bottom }}
        >
          <div className="tlp-marker-pop-head">
            <span>时间轴标记 ({allMarkers.length})</span>
            <button
              type="button"
              className="resolve-tl-tool"
              style={{ height: 19, padding: '0 6px' }}
              onClick={handleAddMarker}
            >
              + 当前帧
            </button>
          </div>
          <div className="tlp-marker-pop-list">
            {allMarkers.length === 0 ? (
              <div className="card-sub" style={{ padding: '8px 6px' }}>
                暂无标记，点击上方「+ 标记」或按 M 添加
              </div>
            ) : (
              allMarkers.map((m) => {
                const isLocal = m.id.startsWith('local-');
                return (
                  <div
                    key={m.id}
                    className="tlp-marker-pop-item"
                    onClick={() => {
                      onSeek(Math.round(m.timeSec * transport.fps));
                      scrollTimeIntoView(m.timeSec);
                    }}
                  >
                    <span className="tlp-marker-swatch" style={{ background: m.color }} />
                    {isLocal ? (
                      <input
                        type="text"
                        className="tlp-marker-label-input"
                        value={m.label}
                        onClick={(e) => e.stopPropagation()}
                        onChange={(e) => {
                          const val = e.target.value;
                          setLocalMarkers((prev) =>
                            prev.map((x) => (x.id === m.id ? { ...x, label: val } : x)),
                          );
                        }}
                        aria-label="编辑标记名称"
                      />
                    ) : (
                      <span
                        style={{
                          flex: 1,
                          overflow: 'hidden',
                          textOverflow: 'ellipsis',
                          whiteSpace: 'nowrap',
                        }}
                      >
                        {m.label}
                      </span>
                    )}
                    <span className="mono card-sub">{m.timeSec.toFixed(2)}s</span>
                    {isLocal && (
                      <button
                        type="button"
                        className="tlp-marker-del-btn"
                        title="删除本地标记"
                        onClick={(e) => {
                          e.stopPropagation();
                          setLocalMarkers((prev) => prev.filter((x) => x.id !== m.id));
                        }}
                      >
                        ×
                      </button>
                    )}
                  </div>
                );
              })
            )}
          </div>
        </div>
      )}
    </section>
  );
};
