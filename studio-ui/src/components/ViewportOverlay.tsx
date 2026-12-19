import React, { useEffect, useMemo, useRef, useState } from 'react';
import type {
  AeLayerItem,
  InboxCreatePayload,
  PreviewScale,
  StudioState,
  ViewportBounds,
  ViewportTool,
} from '../ipc/types';
import type { StudioPage } from '../config/keybindings';
import { AlertIcon, GizmoIcon, SafeFrameIcon } from './Icons';
import { computeContainFrameRect, MockViewportCanvas } from './MockViewportCanvas';
import { ViewportAiPopover, ViewportHud } from './ViewportHud';
import '../styles/overview-stage.css';

const SCALES: PreviewScale[] = ['1/1', '1/2', '1/4'];

interface ViewportOverlayProps {
  isNativeHost: boolean;
  nativeFrameSeq: number;
  page: StudioPage;
  state: StudioState;
  selectedAeLayerId: string | null;
  tool: ViewportTool;
  zenMode: boolean;
  volume: number;
  muted: boolean;
  layoutKey: string;
  viewResetToken: number;
  onToolChange: (tool: ViewportTool) => void;
  onPreviewScale: (scale: PreviewScale) => void;
  onVolumeChange: (volume: number, muted: boolean) => void;
  onSeek: (frame: number) => void;
  onPlayToggle: () => void;
  onLoopToggle: () => void;
  onStep: (delta: number) => void;
  onToggleZen: () => void;
  onExitZen: () => void;
  onBoundsChange: (bounds: ViewportBounds) => void;
  onViewportPointer: (payload: {
    kind: 'click' | 'orbit';
    nx: number;
    ny: number;
    dx?: number;
    dy?: number;
    wheel?: number;
  }) => void;
  onTransformClip: (
    next: { x: number; y: number; scale: number; rotationDeg: number },
    coalesceKey?: string,
  ) => void;
  onTransformAeLayer: (
    layerId: string,
    patch: { x?: number; y?: number; width?: number; rotationDeg?: number },
    coalesceKey?: string,
  ) => void;
  onResetSelectedTransform: () => void;
  onSubmitInbox: (payload: InboxCreatePayload) => void;
  onOpenDiagnostics: () => void;
}

interface NormPoint {
  x: number;
  y: number;
}

type GizmoDragMode = 'move' | 'scale' | 'rotate';

interface GizmoTelemetry {
  mode: GizmoDragMode;
  target: 'ae' | 'clip';
  x: number;
  y: number;
  dx: number;
  dy: number;
  scale: number;
  dScale: number;
  width: number;
  origWidth: number;
  dWidth: number;
  rot: number;
  dRot: number;
  snappedCenter: boolean;
  snappedAngle: boolean;
}

function clamp(v: number, lo: number, hi: number): number {
  return Math.max(lo, Math.min(hi, v));
}

function fmtSigned(val: number, decimals = 0): string {
  const fixed = decimals > 0 ? val.toFixed(decimals) : String(Math.round(val));
  return val >= 0 ? `+${fixed}` : fixed;
}

const SplitCompareIcon: React.FC<{ size?: number }> = ({ size = 12 }) => (
  <svg
    width={size}
    height={size}
    viewBox="0 0 16 16"
    fill="none"
    stroke="currentColor"
    strokeWidth="1.4"
    strokeLinecap="round"
    strokeLinejoin="round"
    aria-hidden="true"
  >
    <rect x="2" y="3" width="12" height="10" rx="1.4" />
    <line x1="8" y1="1.8" x2="8" y2="14.2" />
    <rect x="8.8" y="4.2" width="4" height="7.6" rx="0.6" fill="currentColor" stroke="none" opacity="0.35" />
  </svg>
);

export const ViewportOverlay: React.FC<ViewportOverlayProps> = ({
  isNativeHost,
  nativeFrameSeq,
  page,
  state,
  selectedAeLayerId,
  tool,
  zenMode,
  volume,
  muted,
  layoutKey,
  viewResetToken,
  onToolChange,
  onPreviewScale,
  onVolumeChange,
  onSeek,
  onPlayToggle,
  onLoopToggle,
  onStep,
  onToggleZen,
  onExitZen,
  onBoundsChange,
  onViewportPointer,
  onTransformClip,
  onTransformAeLayer,
  onResetSelectedTransform,
  onSubmitInbox,
  onOpenDiagnostics,
}) => {
  const { workspace, transport, diagnostics, project } = state;
  const hotReloadError = diagnostics.hotReloadError;

  const slotRef = useRef<HTMLDivElement | null>(null);
  const nativeCanvasRef = useRef<HTMLCanvasElement | null>(null);
  const abStageRef = useRef<HTMLDivElement | null>(null);
  const mountedRef = useRef(true);
  const hasPaintedNativeRef = useRef(false);
  const frameInFlightRef = useRef(false);
  const framePendingSeqRef = useRef<number | null>(null);
  const retryTimerRef = useRef<number | null>(null);
  const inputRef = useRef<HTMLInputElement | null>(null);
  const lastBoundsRef = useRef<string>('');
  const lastIpcEmitRef = useRef<number>(0);

  const [slotSize, setSlotSize] = useState({ w: 640, h: 360 });
  const [safeArea, setSafeArea] = useState(false);
  const [showGizmo, setShowGizmo] = useState(true);
  const [viewZoom, setViewZoom] = useState(1);
  const [viewPan, setViewPan] = useState({ x: 0, y: 0 });
  const [snapGuides, setSnapGuides] = useState<{ cx: boolean; cy: boolean }>({ cx: false, cy: false });

  // A/B Split-Screen "原片 vs 成片" Wipe Comparison state (Overview & Color pages)
  const [abCompare, setAbCompare] = useState(false);
  const [abSplit, setAbSplit] = useState(0.5);
  const [abDragging, setAbDragging] = useState(false);

  // Live Gizmo Drag Numeric Telemetry HUD
  const [gizmoTelemetry, setGizmoTelemetry] = useState<GizmoTelemetry | null>(null);

  const [boxNorm, setBoxNorm] = useState<{ x: number; y: number; w: number; h: number } | null>(null);
  const [strokes, setStrokes] = useState<NormPoint[][]>([]);
  const [drawing, setDrawing] = useState(false);
  const dragOriginRef = useRef<NormPoint | null>(null);
  const orbitPrevRef = useRef<{ x: number; y: number } | null>(null);
  const panPrevRef = useRef<{ x: number; y: number } | null>(null);
  const [draggingCanvas, setDraggingCanvas] = useState(false);
  const [promptText, setPromptText] = useState('');
  const [mockOrbit, setMockOrbit] = useState({ yaw: 0.45, pitch: 0.24, zoom: 1 });

  // Optimistic local transform while dragging Gizmo (60fps smooth, zero IPC lag)
  const [optClip, setOptClip] = useState<{ x: number; y: number; scale: number; rotationDeg: number } | null>(null);
  const [optAe, setOptAe] = useState<{ id: string; x: number; y: number; width: number; rotationDeg: number } | null>(null);
  const gizmoDragRef = useRef<{
    mode: GizmoDragMode;
    target: 'ae' | 'clip';
    layerId?: string;
    startClientX: number;
    startClientY: number;
    centerScreenX: number;
    centerScreenY: number;
    startDist: number;
    startAngle: number;
    origX: number;
    origY: number;
    origScale: number;
    origWidth: number;
    origRot: number;
    latestX: number;
    latestY: number;
    latestScale: number;
    latestWidth: number;
    latestRot: number;
  } | null>(null);

  useEffect(() => {
    setViewZoom(1);
    setViewPan({ x: 0, y: 0 });
    setMockOrbit({ yaw: 0.45, pitch: 0.24, zoom: 1 });
  }, [viewResetToken]);

  useEffect(() => {
    const el = slotRef.current;
    if (!el) return;

    const emitBounds = () => {
      const rect = el.getBoundingClientRect();
      setSlotSize({ w: Math.max(120, rect.width), h: Math.max(90, rect.height) });
      const dpr = window.devicePixelRatio || 1;
      const bounds: ViewportBounds = {
        x: Math.round(rect.left * dpr),
        y: Math.round(rect.top * dpr),
        width: Math.max(1, Math.round(rect.width * dpr)),
        height: Math.max(1, Math.round(rect.height * dpr)),
        dpr,
        cssWidth: Math.round(rect.width),
        cssHeight: Math.round(rect.height),
      };
      const key = `${bounds.x}:${bounds.y}:${bounds.width}:${bounds.height}:${bounds.dpr}`;
      if (key !== lastBoundsRef.current) {
        lastBoundsRef.current = key;
        onBoundsChange(bounds);
      }
    };

    emitBounds();
    const rafId = window.requestAnimationFrame(emitBounds);
    const ro = new ResizeObserver(emitBounds);
    ro.observe(el);
    window.addEventListener('resize', emitBounds);
    return () => {
      window.cancelAnimationFrame(rafId);
      ro.disconnect();
      window.removeEventListener('resize', emitBounds);
    };
  }, [onBoundsChange, layoutKey]);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      if (retryTimerRef.current !== null) {
        window.clearTimeout(retryTimerRef.current);
        retryTimerRef.current = null;
      }
    };
  }, []);

  const pullNativeFrameRef = useRef<(seq: number) => void>(() => {});
  pullNativeFrameRef.current = (seq: number) => {
    if (!mountedRef.current || !isNativeHost) return;
    if (frameInFlightRef.current) {
      framePendingSeqRef.current = seq;
      return;
    }
    if (retryTimerRef.current !== null) {
      window.clearTimeout(retryTimerRef.current);
      retryTimerRef.current = null;
    }
    frameInFlightRef.current = true;
    fetch(`./viewport-frame?seq=${seq}`, { cache: 'no-store' })
      .then(async (res) => {
        if (!mountedRef.current) return;
        if (res.status === 204 || !res.ok) {
          if (!hasPaintedNativeRef.current) {
            retryTimerRef.current = window.setTimeout(() => {
              retryTimerRef.current = null;
              pullNativeFrameRef.current(seq);
            }, 80);
          }
          return;
        }
        const buf = await res.arrayBuffer();
        if (!mountedRef.current || buf.byteLength < 16) return;
        const dv = new DataView(buf);
        const w = dv.getUint32(0, true);
        const h = dv.getUint32(4, true);
        const expected = 12 + w * h * 4;
        if (w === 0 || h === 0 || buf.byteLength < expected) return;
        const canvas = nativeCanvasRef.current;
        if (!canvas) return;
        if (canvas.width !== w || canvas.height !== h) {
          canvas.width = w;
          canvas.height = h;
        }
        const ctx = canvas.getContext('2d');
        if (!ctx) return;
        const pixels = new Uint8ClampedArray(buf, 12, w * h * 4);
        ctx.putImageData(new ImageData(pixels, w, h), 0, 0);
        hasPaintedNativeRef.current = true;
      })
      .catch(() => {
        if (mountedRef.current && !hasPaintedNativeRef.current) {
          retryTimerRef.current = window.setTimeout(() => {
            retryTimerRef.current = null;
            pullNativeFrameRef.current(seq);
          }, 120);
        }
      })
      .finally(() => {
        frameInFlightRef.current = false;
        const next = framePendingSeqRef.current;
        framePendingSeqRef.current = null;
        if (next !== null && mountedRef.current) {
          pullNativeFrameRef.current(next);
        }
      });
  };

  useEffect(() => {
    if (!isNativeHost) return;
    pullNativeFrameRef.current(nativeFrameSeq);
  }, [isNativeHost, nativeFrameSeq]);

  const frameRect = useMemo(
    () => computeContainFrameRect(slotSize.w, slotSize.h, project.width, project.height),
    [slotSize.w, slotSize.h, project.width, project.height],
  );
  const scaleX = frameRect.fw / Math.max(1, project.width);
  const scaleY = frameRect.fh / Math.max(1, project.height);

  const activeAeLayer: AeLayerItem | null = useMemo(() => {
    if (page !== 'motion' || !selectedAeLayerId) return null;
    return (state.editInspector.aeLayers ?? []).find((l) => l.id === selectedAeLayerId) ?? null;
  }, [page, state.editInspector.aeLayers, selectedAeLayerId]);

  const activeClipTf = optClip ?? state.editInspector.transform;
  const activeAeState =
    activeAeLayer && optAe && optAe.id === activeAeLayer.id
      ? { ...activeAeLayer, ...optAe }
      : activeAeLayer;

  const isOverview = page === 'overview';
  const canAbCompare = page === 'overview' || page === 'color';
  const abActive = canAbCompare && abCompare;
  const isCompactBar = slotSize.w < 790;
  const isWideBar = slotSize.w >= 920;

  const is2DManipulable =
    (page === 'edit' || page === 'motion' || page === 'color') &&
    tool === 'select' &&
    showGizmo &&
    !abActive;

  const isTransformed = activeAeState
    ? Math.abs(activeAeState.x - project.width * 0.5) > 2 ||
      Math.abs(activeAeState.y - project.height * 0.5) > 2 ||
      Math.abs(activeAeState.rotationDeg) > 0.5
    : Math.abs(activeClipTf.x) > 1 ||
      Math.abs(activeClipTf.y) > 1 ||
      Math.abs(activeClipTf.scale - 1) > 0.01 ||
      Math.abs(activeClipTf.rotationDeg) > 0.5;

  // Compute Gizmo Box in viewport local coordinates (before outer CSS viewZoom/viewPan).
  // Clip default box uses 0.56w × 0.52h so its compact rotation handle sits cleanly below top AE title bands.
  const gizmoBox = useMemo(() => {
    if (!is2DManipulable) return null;
    if (activeAeState) {
      const cx = frameRect.fx + activeAeState.x * scaleX;
      const cy = frameRect.fy + activeAeState.y * scaleY;
      const bw = Math.max(48, activeAeState.width * scaleX);
      const bh = Math.max(30, activeAeState.height * scaleY);
      return {
        target: 'ae' as const,
        label: activeAeState.name || activeAeState.id,
        cx,
        cy,
        bw,
        bh,
        rot: activeAeState.rotationDeg,
      };
    }
    const cx = frameRect.fx + frameRect.fw * 0.5 + activeClipTf.x * scaleX;
    const cy = frameRect.fy + frameRect.fh * 0.5 + activeClipTf.y * scaleY;
    const bw = Math.max(52, frameRect.fw * 0.56 * activeClipTf.scale);
    const bh = Math.max(34, frameRect.fh * 0.52 * activeClipTf.scale);
    const clip = state.timeline.clips.find((c) => c.id === state.timeline.selectedClipId);
    return {
      target: 'clip' as const,
      label: clip?.label ?? '主画面变换',
      cx,
      cy,
      bw,
      bh,
      rot: activeClipTf.rotationDeg,
    };
  }, [is2DManipulable, activeAeState, activeClipTf, frameRect, scaleX, scaleY, state.timeline.clips, state.timeline.selectedClipId]);

  const toNorm = (e: React.PointerEvent): NormPoint => {
    const rect = slotRef.current?.getBoundingClientRect();
    if (!rect || rect.width <= 0 || rect.height <= 0) return { x: 0.5, y: 0.5 };
    return {
      x: Math.max(0, Math.min(1, (e.clientX - rect.left) / rect.width)),
      y: Math.max(0, Math.min(1, (e.clientY - rect.top) / rect.height)),
    };
  };

  const clearMask = () => {
    setBoxNorm(null);
    setStrokes([]);
    setPromptText('');
  };

  const handleDrawPointerDown = (e: React.PointerEvent<SVGSVGElement>) => {
    if (e.button !== 0) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    const pt = toNorm(e);
    setDrawing(true);
    if (tool === 'box') {
      dragOriginRef.current = pt;
      setBoxNorm({ x: pt.x, y: pt.y, w: 0, h: 0 });
    } else if (tool === 'brush') {
      setStrokes((prev) => [...prev, [pt]]);
    }
  };

  const handleDrawPointerMove = (e: React.PointerEvent<SVGSVGElement>) => {
    if (!drawing) return;
    const pt = toNorm(e);
    if (tool === 'box' && dragOriginRef.current) {
      const o = dragOriginRef.current;
      setBoxNorm({
        x: Math.min(o.x, pt.x),
        y: Math.min(o.y, pt.y),
        w: Math.abs(pt.x - o.x),
        h: Math.abs(pt.y - o.y),
      });
    } else if (tool === 'brush') {
      setStrokes((prev) => {
        if (prev.length === 0) return [[pt]];
        const copy = prev.slice();
        copy[copy.length - 1] = [...copy[copy.length - 1], pt];
        return copy;
      });
    }
  };

  const handleDrawPointerUp = () => {
    setDrawing(false);
    dragOriginRef.current = null;
    window.setTimeout(() => inputRef.current?.focus(), 20);
  };

  const startGizmoDrag = (e: React.PointerEvent, mode: GizmoDragMode) => {
    if (e.button !== 0 || !gizmoBox) return;
    e.stopPropagation();
    (e.currentTarget as Element).setPointerCapture(e.pointerId);
    const rect = slotRef.current?.getBoundingClientRect();
    const centerScreenX = (rect?.left ?? 0) + (gizmoBox.cx - slotSize.w * 0.5) * viewZoom + slotSize.w * 0.5 + viewPan.x;
    const centerScreenY = (rect?.top ?? 0) + (gizmoBox.cy - slotSize.h * 0.5) * viewZoom + slotSize.h * 0.5 + viewPan.y;
    const startDist = Math.max(12, Math.hypot(e.clientX - centerScreenX, e.clientY - centerScreenY));
    const startAngle = Math.atan2(e.clientY - centerScreenY, e.clientX - centerScreenX);

    if (gizmoBox.target === 'ae' && activeAeLayer) {
      gizmoDragRef.current = {
        mode,
        target: 'ae',
        layerId: activeAeLayer.id,
        startClientX: e.clientX,
        startClientY: e.clientY,
        centerScreenX,
        centerScreenY,
        startDist,
        startAngle,
        origX: activeAeLayer.x,
        origY: activeAeLayer.y,
        origScale: 1,
        origWidth: activeAeLayer.width,
        origRot: activeAeLayer.rotationDeg,
        latestX: activeAeLayer.x,
        latestY: activeAeLayer.y,
        latestScale: 1,
        latestWidth: activeAeLayer.width,
        latestRot: activeAeLayer.rotationDeg,
      };
      setGizmoTelemetry({
        mode,
        target: 'ae',
        x: Math.round(activeAeLayer.x),
        y: Math.round(activeAeLayer.y),
        dx: 0,
        dy: 0,
        scale: 1,
        dScale: 0,
        width: Math.round(activeAeLayer.width),
        origWidth: Math.max(1, activeAeLayer.width),
        dWidth: 0,
        rot: activeAeLayer.rotationDeg,
        dRot: 0,
        snappedCenter: false,
        snappedAngle: false,
      });
    } else {
      const tf = state.editInspector.transform;
      gizmoDragRef.current = {
        mode,
        target: 'clip',
        startClientX: e.clientX,
        startClientY: e.clientY,
        centerScreenX,
        centerScreenY,
        startDist,
        startAngle,
        origX: tf.x,
        origY: tf.y,
        origScale: tf.scale,
        origWidth: 400,
        origRot: tf.rotationDeg,
        latestX: tf.x,
        latestY: tf.y,
        latestScale: tf.scale,
        latestWidth: 400,
        latestRot: tf.rotationDeg,
      };
      setGizmoTelemetry({
        mode,
        target: 'clip',
        x: Math.round(tf.x),
        y: Math.round(tf.y),
        dx: 0,
        dy: 0,
        scale: tf.scale,
        dScale: 0,
        width: 400,
        origWidth: 400,
        dWidth: 0,
        rot: tf.rotationDeg,
        dRot: 0,
        snappedCenter: false,
        snappedAngle: false,
      });
    }
    setDraggingCanvas(true);
  };

  const handleGizmoMove = (e: React.PointerEvent) => {
    const d = gizmoDragRef.current;
    if (!d) return;
    e.stopPropagation();

    const dxProj = (e.clientX - d.startClientX) / Math.max(0.05, scaleX * viewZoom);
    const dyProj = (e.clientY - d.startClientY) / Math.max(0.05, scaleY * viewZoom);
    let snappedCenter = false;
    let snappedAngle = false;

    if (d.mode === 'move') {
      let nx = Math.round(d.origX + dxProj);
      let ny = Math.round(d.origY + dyProj);
      let snapX = false;
      let snapY = false;
      if (!e.altKey) {
        const centerX = d.target === 'ae' ? project.width * 0.5 : 0;
        const centerY = d.target === 'ae' ? project.height * 0.5 : 0;
        if (Math.abs(nx - centerX) <= 14) {
          nx = Math.round(centerX);
          snapX = true;
        }
        if (Math.abs(ny - centerY) <= 14) {
          ny = Math.round(centerY);
          snapY = true;
        }
      }
      snappedCenter = snapX || snapY;
      setSnapGuides({ cx: snapX, cy: snapY });
      d.latestX = nx;
      d.latestY = ny;
    } else if (d.mode === 'scale') {
      const curDist = Math.max(12, Math.hypot(e.clientX - d.centerScreenX, e.clientY - d.centerScreenY));
      const ratio = curDist / d.startDist;
      if (d.target === 'ae') {
        d.latestWidth = Math.max(40, Math.min(2200, Math.round(d.origWidth * ratio)));
      } else {
        d.latestScale = Number(Math.max(0.1, Math.min(4.0, d.origScale * ratio)).toFixed(2));
      }
    } else if (d.mode === 'rotate') {
      const curAngle = Math.atan2(e.clientY - d.centerScreenY, e.clientX - d.centerScreenX);
      let deg = d.origRot + ((curAngle - d.startAngle) * 180) / Math.PI;
      if (e.shiftKey) {
        deg = Math.round(deg / 15) * 15;
        snappedAngle = true;
      } else if (!e.altKey && Math.abs(deg) < 4) {
        deg = 0;
        snappedAngle = true;
      }
      d.latestRot = Number(deg.toFixed(1));
    }

    setGizmoTelemetry({
      mode: d.mode,
      target: d.target,
      x: Math.round(d.latestX),
      y: Math.round(d.latestY),
      dx: Math.round(d.latestX - d.origX),
      dy: Math.round(d.latestY - d.origY),
      scale: d.latestScale,
      dScale: Number((d.latestScale - d.origScale).toFixed(2)),
      width: Math.round(d.latestWidth),
      origWidth: Math.max(1, d.origWidth),
      dWidth: Math.round(d.latestWidth - d.origWidth),
      rot: d.latestRot,
      dRot: Number((d.latestRot - d.origRot).toFixed(1)),
      snappedCenter,
      snappedAngle,
    });

    if (d.target === 'ae' && d.layerId) {
      setOptAe({ id: d.layerId, x: d.latestX, y: d.latestY, width: d.latestWidth, rotationDeg: d.latestRot });
    } else {
      setOptClip({ x: d.latestX, y: d.latestY, scale: d.latestScale, rotationDeg: d.latestRot });
    }

    const now = performance.now();
    if (now - lastIpcEmitRef.current >= 45) {
      lastIpcEmitRef.current = now;
      if (d.target === 'ae' && d.layerId) {
        onTransformAeLayer(
          d.layerId,
          { x: d.latestX, y: d.latestY, width: d.latestWidth, rotationDeg: d.latestRot },
          `gizmo:ae:${d.layerId}`,
        );
      } else {
        onTransformClip(
          { x: d.latestX, y: d.latestY, scale: d.latestScale, rotationDeg: d.latestRot },
          'gizmo:clip',
        );
      }
    }
  };

  const handleGizmoUp = (e: React.PointerEvent) => {
    const d = gizmoDragRef.current;
    if (!d) return;
    e.stopPropagation();
    gizmoDragRef.current = null;
    setDraggingCanvas(false);
    setSnapGuides({ cx: false, cy: false });
    setGizmoTelemetry(null);

    if (d.target === 'ae' && d.layerId) {
      onTransformAeLayer(
        d.layerId,
        { x: d.latestX, y: d.latestY, width: d.latestWidth, rotationDeg: d.latestRot },
        `gizmo:ae:${d.layerId}`,
      );
      setOptAe(null);
    } else {
      onTransformClip(
        { x: d.latestX, y: d.latestY, scale: d.latestScale, rotationDeg: d.latestRot },
        'gizmo:clip',
      );
      setOptClip(null);
    }
  };

  // A/B Wipe Handle drag handlers
  const updateAbSplitFromPointer = (clientX: number) => {
    const stageEl = abStageRef.current;
    if (!stageEl) return;
    const rect = stageEl.getBoundingClientRect();
    if (rect.width <= 0) return;
    setAbSplit(clamp((clientX - rect.left) / rect.width, 0.04, 0.96));
  };

  const handleAbPointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0) return;
    e.stopPropagation();
    e.preventDefault();
    e.currentTarget.setPointerCapture(e.pointerId);
    setAbDragging(true);
    updateAbSplitFromPointer(e.clientX);
  };

  const handleAbPointerMove = (e: React.PointerEvent<HTMLDivElement>) => {
    if (!abDragging) return;
    e.stopPropagation();
    updateAbSplitFromPointer(e.clientX);
  };

  const handleAbPointerUp = (e: React.PointerEvent<HTMLDivElement>) => {
    if (!abDragging) return;
    e.stopPropagation();
    setAbDragging(false);
  };

  const handleStagePointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    const target = e.target as HTMLElement;
    if (target.closest('.vp-ai-popover, .vp-hud-top-center, .vp-ab-divider')) return;

    // Middle mouse button OR Hand tool pans the canvas!
    if (e.button === 1 || (e.button === 0 && tool === 'hand')) {
      e.preventDefault();
      e.currentTarget.setPointerCapture(e.pointerId);
      panPrevRef.current = { x: e.clientX, y: e.clientY };
      setDraggingCanvas(true);
      return;
    }

    if (e.button !== 0) return;

    if (tool === 'orbit' || page === 'forge3d') {
      e.currentTarget.setPointerCapture(e.pointerId);
      orbitPrevRef.current = { x: e.clientX, y: e.clientY };
      setDraggingCanvas(true);
    } else if (tool === 'select') {
      const pt = toNorm(e);
      onViewportPointer({ kind: 'click', nx: pt.x, ny: pt.y });
    }
  };

  const handleStagePointerMove = (e: React.PointerEvent<HTMLDivElement>) => {
    if (panPrevRef.current) {
      const dx = e.clientX - panPrevRef.current.x;
      const dy = e.clientY - panPrevRef.current.y;
      panPrevRef.current = { x: e.clientX, y: e.clientY };
      setViewPan((p) => ({ x: p.x + dx, y: p.y + dy }));
      return;
    }

    if (orbitPrevRef.current) {
      const dx = e.clientX - orbitPrevRef.current.x;
      const dy = e.clientY - orbitPrevRef.current.y;
      orbitPrevRef.current = { x: e.clientX, y: e.clientY };
      const pt = toNorm(e);
      if (!isNativeHost) {
        setMockOrbit((o) => ({
          ...o,
          yaw: o.yaw + dx * 0.012,
          pitch: Math.max(-1.1, Math.min(1.1, o.pitch + dy * 0.01)),
        }));
      }
      onViewportPointer({ kind: 'orbit', nx: pt.x, ny: pt.y, dx, dy });
    }
  };

  const handleStagePointerUp = () => {
    orbitPrevRef.current = null;
    panPrevRef.current = null;
    setDraggingCanvas(false);
  };

  const handleStageDoubleClick = (e: React.MouseEvent<HTMLDivElement>) => {
    const target = e.target as HTMLElement;
    if (target.closest('.vp-ai-popover, .vp-hud-top-center, .vp-ab-divider')) return;
    if (tool === 'hand') {
      setViewZoom(1);
      setViewPan({ x: 0, y: 0 });
    }
  };

  const handleWheel = (e: React.WheelEvent<HTMLDivElement>) => {
    if (workspace === 'forge3d' || tool === 'orbit') {
      if (!isNativeHost) {
        setMockOrbit((o) => ({
          ...o,
          zoom: Math.max(0.55, Math.min(2.2, o.zoom - e.deltaY * 0.001)),
        }));
      }
      onViewportPointer({ kind: 'orbit', nx: 0.5, ny: 0.5, wheel: e.deltaY });
    } else if (e.ctrlKey || e.metaKey) {
      e.preventDefault();
      setViewZoom((z) => Math.max(0.35, Math.min(3.0, Number((z * (e.deltaY < 0 ? 1.12 : 0.9)).toFixed(2)))));
    }
  };

  const hasMask =
    (tool === 'box' && boxNorm !== null && boxNorm.w > 0.01 && boxNorm.h > 0.01) ||
    (tool === 'brush' && strokes.length > 0);

  const submitInbox = (e: React.FormEvent) => {
    e.preventDefault();
    const trimmed = promptText.trim();
    if (!trimmed) return;
    onSubmitInbox({
      prompt: trimmed,
      maskKind: tool === 'brush' ? 'brush' : 'box',
      boxNorm: tool === 'box' && boxNorm ? boxNorm : undefined,
      brushStrokesNorm: tool === 'brush' ? strokes : undefined,
    });
    clearMask();
    onToolChange('select');
  };

  const appendChip = (chip: string) => {
    setPromptText((prev) => (prev.trim() ? `${prev.trim()}，${chip}` : chip));
    inputRef.current?.focus();
  };

  const handlePlayFromStart = () => {
    onSeek(0);
    if (!transport.playing) onPlayToggle();
  };

  // Compute screen-clamped Gizmo Telemetry HUD anchor inside #viewport-slot
  const gizmoHudPos = useMemo(() => {
    if (!gizmoTelemetry || !gizmoBox) return null;
    const rawX = (gizmoBox.cx - slotSize.w * 0.5) * viewZoom + slotSize.w * 0.5 + viewPan.x;
    const rawY = (gizmoBox.cy - gizmoBox.bh * 0.5 - 24 - slotSize.h * 0.5) * viewZoom + slotSize.h * 0.5 + viewPan.y;
    return {
      left: clamp(rawX, 92, Math.max(92, slotSize.w - 92)),
      top: clamp(rawY, 34, Math.max(34, slotSize.h - 14)),
    };
  }, [gizmoTelemetry, gizmoBox, slotSize.w, slotSize.h, viewZoom, viewPan.x, viewPan.y]);

  // Compute Gizmo label pill dimensions inside top-left corner so it never collides with outer artwork
  const gizmoLabelPill = useMemo(() => {
    if (!gizmoBox) return null;
    const text = gizmoBox.label.length > 22 ? `${gizmoBox.label.slice(0, 21)}…` : gizmoBox.label;
    const estWidth = Math.min(Math.max(48, gizmoBox.bw - 10), Math.max(46, text.length * 6.4 + 12));
    return { text, width: estWidth };
  }, [gizmoBox]);

  // Real stereo peak telemetry from Rust AudioMasterClock / mockHost waveform
  const peakL = transport.playing && !muted ? Math.round(Math.min(1, (transport.peakL ?? 0) * volume) * 100) : 0;
  const peakR = transport.playing && !muted ? Math.round(Math.min(1, (transport.peakR ?? 0) * volume) * 100) : 0;

  return (
    <div className="resolve-viewer-col viewport-stage">
      {/* Slim 30px Viewer Top Strip: Master Preview Badge (on Overview) + View Zoom + Preview Scale + A/B Wipe + Overlays */}
      <div className="dr-viewer-topstrip">
        <div className="topbar-group">
          {isOverview && (
            <>
              <span
                className="tag cyan"
                style={{ fontWeight: 600 }}
                title={`最终成片预览 · MASTER (${project.width}×${project.height} · ${project.fps}p)`}
              >
                {isCompactBar ? '成片预览' : '最终成片预览 · MASTER'}
              </span>
              {isWideBar && (
                <span className="mono card-sub">
                  {project.width}×{project.height} · {project.fps}p
                </span>
              )}
              <div className="topbar-sep" />
            </>
          )}
          <div className="scale-group" title="检视器画面缩放 (Ctrl+滚轮)">
            <button
              type="button"
              className={`scale-btn ${viewZoom === 1 && viewPan.x === 0 && viewPan.y === 0 ? 'active' : ''}`}
              onClick={() => {
                setViewZoom(1);
                setViewPan({ x: 0, y: 0 });
              }}
            >
              适应
            </button>
            <button
              type="button"
              className="scale-btn mono"
              onClick={() => setViewZoom((z) => Math.max(0.5, Number((z - 0.25).toFixed(2))))}
              title="缩小视图"
            >
              -
            </button>
            <span className="scale-btn mono" style={{ cursor: 'default', color: 'var(--text-primary)' }}>
              {Math.round(viewZoom * 100)}%
            </span>
            <button
              type="button"
              className="scale-btn mono"
              onClick={() => setViewZoom((z) => Math.min(3, Number((z + 0.25).toFixed(2))))}
              title="放大视图"
            >
              +
            </button>
          </div>

          {page !== 'music' && (
            <>
              <div className="topbar-sep" />
              <div className="scale-group" title="GPU 预览渲染分辨率">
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
                onClick={() => setSafeArea((v) => !v)}
                title="显示 / 隐藏安全框参考线"
                aria-label="安全框参考线"
              >
                <SafeFrameIcon size={12} />
              </button>
              {!isOverview && (
                <button
                  type="button"
                  className={`icon-btn ${showGizmo ? 'active' : ''}`}
                  onClick={() => setShowGizmo((v) => !v)}
                  title="显示 / 隐藏画面变换操控框 (Gizmo)"
                  aria-label="画面变换框"
                >
                  <GizmoIcon size={12} />
                </button>
              )}
              {canAbCompare && (
                <button
                  type="button"
                  className={`vp-ab-toggle ${abCompare ? 'active' : ''}`}
                  onClick={() => setAbCompare((v) => !v)}
                  aria-pressed={abCompare}
                  title="开启 / 关闭 原片 vs 成片 分屏滑块对比（左原片 · 右调色与 PostFX 成片）"
                >
                  <SplitCompareIcon size={12} />
                  <span>原片对比</span>
                </button>
              )}
            </>
          )}
        </div>

        <div className="topbar-group">
          {isOverview && (
            <>
              <span
                className="tag mono"
                title={`${state.music.masterLufs.toFixed(1)} LUFS · Peak ${state.music.masterPeakDb.toFixed(1)} dB`}
              >
                {isCompactBar
                  ? `${state.music.masterLufs.toFixed(1)} LUFS`
                  : `${state.music.masterLufs.toFixed(1)} LUFS · Peak ${state.music.masterPeakDb.toFixed(1)} dB`}
              </span>
              <button type="button" className="resolve-tl-tool active-soft" onClick={onToggleZen} title="纯画面全屏审片 (Tab)">
                全屏审片
              </button>
            </>
          )}
          {!isOverview && page !== 'forge3d' && page !== 'music' && isTransformed && (
            <button
              type="button"
              className="resolve-tl-tool active-soft"
              onClick={onResetSelectedTransform}
              title="将当前选中元素恢复居中与默认缩放/旋转"
            >
              ↺ 复位变换
            </button>
          )}
          {page === 'forge3d' && (
            <button
              type="button"
              className="resolve-tl-tool"
              onClick={() => {
                setMockOrbit({ yaw: 0.45, pitch: 0.24, zoom: 1 });
                onViewportPointer({ kind: 'orbit', nx: 0.5, ny: 0.5, dx: 0, dy: 0, wheel: 0 });
              }}
              title="复位 3D 观察视角"
            >
              ↺ 复位视角
            </button>
          )}
        </div>
      </div>

      {/* Main Viewer Chamber + Far-Right Stereo dB Audio Meter */}
      <div className="dr-viewer-main">
        <div className="resolve-viewer-chamber">
          <section
            id="viewport-slot"
            ref={slotRef}
            className={[
              isNativeHost ? '' : 'is-mock',
              draggingCanvas ? 'is-dragging' : '',
              `tool-${tool}`,
            ].join(' ')}
            onPointerDown={handleStagePointerDown}
            onPointerMove={handleStagePointerMove}
            onPointerUp={handleStagePointerUp}
            onDoubleClick={handleStageDoubleClick}
            onWheel={handleWheel}
          >
            <div
              className="vp-canvas-transform"
              style={{
                transform: `translate(${viewPan.x}px, ${viewPan.y}px) scale(${viewZoom})`,
              }}
            >
              {isNativeHost ? (
                <canvas ref={nativeCanvasRef} className="vp-native-canvas" />
              ) : (
                <MockViewportCanvas
                  state={state}
                  orbit={mockOrbit}
                  optimisticClipTransform={optClip}
                  optimisticAeLayer={optAe}
                  abCompareEnabled={abActive}
                  abSplitRatio={abSplit}
                />
              )}

              {safeArea && (
                <svg className="vp-safe-area" viewBox={`0 0 ${slotSize.w} ${slotSize.h}`}>
                  <rect
                    x={frameRect.fx + frameRect.fw * 0.05}
                    y={frameRect.fy + frameRect.fh * 0.05}
                    width={frameRect.fw * 0.9}
                    height={frameRect.fh * 0.9}
                    fill="none"
                    stroke="rgba(220,220,226,0.35)"
                    strokeWidth="1"
                    strokeDasharray="4 3"
                  />
                  <rect
                    x={frameRect.fx + frameRect.fw * 0.1}
                    y={frameRect.fy + frameRect.fh * 0.1}
                    width={frameRect.fw * 0.8}
                    height={frameRect.fh * 0.8}
                    fill="none"
                    stroke="rgba(220,220,226,0.22)"
                    strokeWidth="1"
                    strokeDasharray="3 3"
                  />
                </svg>
              )}

              {/* Direct Manipulation SVG Transform Gizmo */}
              {gizmoBox && (
                <svg
                  className="vp-gizmo-layer"
                  viewBox={`0 0 ${slotSize.w} ${slotSize.h}`}
                  onPointerMove={handleGizmoMove}
                  onPointerUp={handleGizmoUp}
                  onPointerCancel={handleGizmoUp}
                >
                  {/* Magnetic Center Snap Guides */}
                  {snapGuides.cx && (
                    <line
                      x1={frameRect.fx + frameRect.fw * 0.5}
                      y1={frameRect.fy}
                      x2={frameRect.fx + frameRect.fw * 0.5}
                      y2={frameRect.fy + frameRect.fh}
                      stroke="#6ec4ad"
                      strokeWidth="1"
                      strokeDasharray="4 3"
                    />
                  )}
                  {snapGuides.cy && (
                    <line
                      x1={frameRect.fx}
                      y1={frameRect.fy + frameRect.fh * 0.5}
                      x2={frameRect.fx + frameRect.fw}
                      y2={frameRect.fy + frameRect.fh * 0.5}
                      stroke="#6ec4ad"
                      strokeWidth="1"
                      strokeDasharray="4 3"
                    />
                  )}

                  <g transform={`translate(${gizmoBox.cx}, ${gizmoBox.cy}) rotate(${gizmoBox.rot})`}>
                    {/* Move Body */}
                    <rect
                      className="vp-gizmo-body"
                      x={-gizmoBox.bw * 0.5}
                      y={-gizmoBox.bh * 0.5}
                      width={gizmoBox.bw}
                      height={gizmoBox.bh}
                      fill="rgba(76, 134, 196, 0.04)"
                      stroke="rgba(125, 176, 227, 0.82)"
                      strokeWidth="1.2"
                      strokeDasharray="5 3"
                      onPointerDown={(e) => startGizmoDrag(e, 'move')}
                    />

                    {/* Dark Translucent Target Tag Pill (inset top-left so it never collides with outer titles) */}
                    {gizmoLabelPill && gizmoBox.bh >= 28 && (
                      <g style={{ pointerEvents: 'none' }}>
                        <rect
                          x={-gizmoBox.bw * 0.5 + 5}
                          y={-gizmoBox.bh * 0.5 + 5}
                          width={gizmoLabelPill.width}
                          height={15}
                          rx={2.5}
                          fill="rgba(11, 13, 18, 0.88)"
                          stroke="rgba(125, 176, 227, 0.45)"
                          strokeWidth="0.9"
                        />
                        <text
                          x={-gizmoBox.bw * 0.5 + 10}
                          y={-gizmoBox.bh * 0.5 + 15.5}
                          fill="#cfe3f8"
                          fontSize="9.5"
                          fontFamily="var(--font-mono)"
                        >
                          {gizmoLabelPill.text}
                        </text>
                      </g>
                    )}

                    {/* Center Anchor */}
                    <circle cx={0} cy={0} r={3.2} fill="#14161b" stroke="#7db0e3" strokeWidth="1.2" />

                    {/* Compact High-Contrast Rotation Stem & Handle */}
                    <line
                      x1={0}
                      y1={-gizmoBox.bh * 0.5}
                      x2={0}
                      y2={-gizmoBox.bh * 0.5 - 10}
                      stroke="rgba(10, 12, 16, 0.85)"
                      strokeWidth="3.2"
                    />
                    <line
                      x1={0}
                      y1={-gizmoBox.bh * 0.5}
                      x2={0}
                      y2={-gizmoBox.bh * 0.5 - 10}
                      stroke="#8ec2f4"
                      strokeWidth="1.2"
                    />
                    <circle
                      className="vp-gizmo-rot"
                      cx={0}
                      cy={-gizmoBox.bh * 0.5 - 12}
                      r={4.2}
                      fill="#121620"
                      stroke="#8ec2f4"
                      strokeWidth="1.5"
                      onPointerDown={(e) => startGizmoDrag(e, 'rotate')}
                    />

                    {/* 4 Corner Scale Handles */}
                    {[
                      { cls: 'nw', hx: -gizmoBox.bw * 0.5, hy: -gizmoBox.bh * 0.5 },
                      { cls: 'ne', hx: gizmoBox.bw * 0.5, hy: -gizmoBox.bh * 0.5 },
                      { cls: 'se', hx: gizmoBox.bw * 0.5, hy: gizmoBox.bh * 0.5 },
                      { cls: 'sw', hx: -gizmoBox.bw * 0.5, hy: gizmoBox.bh * 0.5 },
                    ].map((h) => (
                      <rect
                        key={h.cls}
                        className={`vp-gizmo-handle ${h.cls}`}
                        x={h.hx - 4}
                        y={h.hy - 4}
                        width={8}
                        height={8}
                        rx={1}
                        fill="#ffffff"
                        stroke="#25405f"
                        strokeWidth="1.2"
                        onPointerDown={(e) => startGizmoDrag(e, 'scale')}
                      />
                    ))}
                  </g>
                </svg>
              )}

              {/* A/B Split-Screen "原片 vs 成片" Wipe Overlay */}
              {abActive && (
                <div
                  ref={abStageRef}
                  className="vp-ab-stage"
                  style={{
                    left: frameRect.fx,
                    top: frameRect.fy,
                    width: frameRect.fw,
                    height: frameRect.fh,
                  }}
                >
                  {isNativeHost && (
                    <div
                      className="vp-ab-native-raw-tint"
                      style={{ width: `${abSplit * 100}%` }}
                    />
                  )}
                  {abSplit >= 0.14 && (
                    <span className="vp-ab-badge left mono">
                      <span className="vp-ab-dot" />
                      <span>原片 · RAW</span>
                    </span>
                  )}
                  {abSplit <= 0.86 && (
                    <span className="vp-ab-badge right mono">
                      <span className="vp-ab-dot" />
                      <span>成片 · GRADED</span>
                    </span>
                  )}
                  <div
                    role="slider"
                    aria-label="原片与成片分屏对比滑块"
                    aria-valuemin={4}
                    aria-valuemax={96}
                    aria-valuenow={Math.round(abSplit * 100)}
                    tabIndex={0}
                    className={[
                      'vp-ab-divider',
                      abDragging ? 'dragging' : '',
                      tool === 'box' || tool === 'brush' ? 'passthrough' : '',
                    ].join(' ')}
                    style={{ left: `${abSplit * 100}%` }}
                    onPointerDown={handleAbPointerDown}
                    onPointerMove={handleAbPointerMove}
                    onPointerUp={handleAbPointerUp}
                    onPointerCancel={handleAbPointerUp}
                    onDoubleClick={(e) => {
                      e.stopPropagation();
                      setAbSplit(0.5);
                    }}
                    onKeyDown={(e) => {
                      if (e.key === 'ArrowLeft') {
                        e.stopPropagation();
                        setAbSplit((v) => clamp(v - 0.04, 0.04, 0.96));
                      } else if (e.key === 'ArrowRight') {
                        e.stopPropagation();
                        setAbSplit((v) => clamp(v + 0.04, 0.04, 0.96));
                      }
                    }}
                    title="左右拖动对比原片与调色成片（双击居中 50%）"
                  >
                    <div className="vp-ab-line" />
                    <div className="vp-ab-knob" aria-hidden="true">
                      ◂▸
                    </div>
                    {abDragging && (
                      <span className="vp-ab-ratio-pill">
                        原片 {Math.round(abSplit * 100)}% · 成片 {100 - Math.round(abSplit * 100)}%
                      </span>
                    )}
                  </div>
                </div>
              )}
            </div>

            {/* Live Gizmo Drag Numeric Telemetry HUD */}
            {gizmoTelemetry && gizmoHudPos && (
              <div
                className={`vp-gizmo-hud ${gizmoTelemetry.snappedCenter || gizmoTelemetry.snappedAngle ? 'snapped' : ''}`}
                style={{ left: gizmoHudPos.left, top: gizmoHudPos.top }}
                role="status"
                aria-live="polite"
              >
                {gizmoTelemetry.mode === 'move' && (
                  <>
                    <span className="vp-gizmo-hud-mode">位置</span>
                    <span>
                      X {gizmoTelemetry.x} · Y {gizmoTelemetry.y}
                    </span>
                    <span className="vp-gizmo-hud-delta">
                      ({fmtSigned(gizmoTelemetry.dx)}, {fmtSigned(gizmoTelemetry.dy)})
                    </span>
                    {gizmoTelemetry.snappedCenter && (
                      <span className="vp-gizmo-hud-snap">吸附中心</span>
                    )}
                  </>
                )}
                {gizmoTelemetry.mode === 'scale' && (
                  <>
                    <span className="vp-gizmo-hud-mode">缩放</span>
                    {gizmoTelemetry.target === 'ae' ? (
                      <>
                        <span>
                          ×{(gizmoTelemetry.width / gizmoTelemetry.origWidth).toFixed(2)} · {gizmoTelemetry.width}px
                        </span>
                        <span className="vp-gizmo-hud-delta">({fmtSigned(gizmoTelemetry.dWidth)}px)</span>
                      </>
                    ) : (
                      <>
                        <span>×{gizmoTelemetry.scale.toFixed(2)}</span>
                        <span className="vp-gizmo-hud-delta">({fmtSigned(gizmoTelemetry.dScale, 2)}×)</span>
                      </>
                    )}
                  </>
                )}
                {gizmoTelemetry.mode === 'rotate' && (
                  <>
                    <span className="vp-gizmo-hud-mode">旋转</span>
                    <span>{gizmoTelemetry.rot.toFixed(1)}°</span>
                    <span className="vp-gizmo-hud-delta">({fmtSigned(gizmoTelemetry.dRot, 1)}°)</span>
                    {gizmoTelemetry.snappedAngle && (
                      <span className="vp-gizmo-hud-snap">
                        {gizmoTelemetry.rot === 0 ? '归零' : '15°'}
                      </span>
                    )}
                  </>
                )}
              </div>
            )}

            {/* Armed AI Annotation Framing Hint (Q Box / W Brush) */}
            {(tool === 'box' || tool === 'brush') && (
              <div
                className={[
                  'vp-arm-frame',
                  tool === 'brush' ? 'brush' : 'box',
                  !hasMask && !drawing ? 'idle' : '',
                ].join(' ')}
                aria-hidden="true"
              >
                <span className="vp-arm-corner tl" />
                <span className="vp-arm-corner tr" />
                <span className="vp-arm-corner bl" />
                <span className="vp-arm-corner br" />
                <div className="vp-arm-badge">
                  <span className="vp-arm-dot" />
                  <span>
                    {hasMask
                      ? tool === 'brush'
                        ? 'AI 涂抹已锁定 · 输入修改指令或继续补绘'
                        : 'AI 框选已锁定 · 输入修改指令或重新框选'
                      : tool === 'brush'
                        ? 'AI 涂抹已就绪 (W) · 在画面拖动绘制目标区域'
                        : 'AI 框选已就绪 (Q) · 在画面拖动框选目标区域'}
                  </span>
                </div>
              </div>
            )}

            {/* Subtle Double-Click Reset Hint while Hand Tool is active & zoomed/panned */}
            {tool === 'hand' && (viewZoom !== 1 || viewPan.x !== 0 || viewPan.y !== 0) && (
              <div className="vp-hand-hint mono" aria-hidden="true">
                双击画布复位适应 (100%)
              </div>
            )}

            {/* AI Box / Brush Annotation Drawing Surface */}
            {(tool === 'box' || tool === 'brush') && (
              <svg
                className="vp-draw-surface"
                viewBox="0 0 1000 1000"
                preserveAspectRatio="none"
                onPointerDown={handleDrawPointerDown}
                onPointerMove={handleDrawPointerMove}
                onPointerUp={handleDrawPointerUp}
              >
                {boxNorm && (
                  <rect
                    x={boxNorm.x * 1000}
                    y={boxNorm.y * 1000}
                    width={boxNorm.w * 1000}
                    height={boxNorm.h * 1000}
                    rx="3"
                    fill="rgba(52, 138, 116, 0.18)"
                    stroke="#6ec4ad"
                    strokeWidth="2.2"
                    strokeDasharray="8 5"
                  />
                )}
                {strokes.map((pts, idx) => (
                  <polyline
                    key={idx}
                    fill="none"
                    stroke="rgba(201, 72, 68, 0.85)"
                    strokeWidth="16"
                    strokeLinecap="round"
                    strokeLinejoin="round"
                    points={pts.map((p) => `${p.x * 1000},${p.y * 1000}`).join(' ')}
                  />
                ))}
              </svg>
            )}

            {hotReloadError && (
              <div className="vp-hud-top-center">
                <div className="vp-error-banner" role="status">
                  <AlertIcon size={12} />
                  <span className="vp-error-text mono">
                    {hotReloadError.file}:{hotReloadError.line} — {hotReloadError.message}
                  </span>
                  <button type="button" className="pill-btn" onClick={onOpenDiagnostics}>
                    查看
                  </button>
                </div>
              </div>
            )}

            <ViewportAiPopover
              tool={tool}
              hasMask={hasMask}
              promptText={promptText}
              inputRef={inputRef}
              onPromptChange={setPromptText}
              onAppendChip={appendChip}
              onSubmitInbox={submitInbox}
              onCancelMask={() => {
                clearMask();
                onToolChange('select');
              }}
            />
          </section>
        </div>

        {/* Real Stereo Main Output Level Meter */}
        <aside className="dr-vmeter" aria-label="主输出立体声电平表" title="立体声主输出实时电平">
          <span className="dr-vmeter-scale">0</span>
          <div className="dr-vmeter-bars">
            <div className="dr-vmeter-col">
              <div className="dr-vmeter-fill" style={{ height: `${peakL}%` }} />
            </div>
            <div className="dr-vmeter-col">
              <div className="dr-vmeter-fill" style={{ height: `${peakR}%` }} />
            </div>
          </div>
          <span className="dr-vmeter-scale">-45</span>
        </aside>
      </div>

      {/* Always-On Viewer Transport & Canvas Tools Footer */}
      <ViewportHud
        isOverview={isOverview}
        markers={state.timeline.markers}
        tool={tool}
        transport={transport}
        zenMode={zenMode}
        volume={volume}
        muted={muted}
        onVolumeChange={onVolumeChange}
        onToolChange={onToolChange}
        onSeek={onSeek}
        onPlayToggle={onPlayToggle}
        onLoopToggle={onLoopToggle}
        onStep={onStep}
        onExitZen={onExitZen}
        onPlayFromStart={handlePlayFromStart}
      />
    </div>
  );
};
