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
  const is2DManipulable =
    (page === 'edit' || page === 'motion' || page === 'color') &&
    tool === 'select' &&
    showGizmo;

  const isTransformed = activeAeState
    ? Math.abs(activeAeState.x - project.width * 0.5) > 2 ||
      Math.abs(activeAeState.y - project.height * 0.5) > 2 ||
      Math.abs(activeAeState.rotationDeg) > 0.5
    : Math.abs(activeClipTf.x) > 1 ||
      Math.abs(activeClipTf.y) > 1 ||
      Math.abs(activeClipTf.scale - 1) > 0.01 ||
      Math.abs(activeClipTf.rotationDeg) > 0.5;

  // Compute Gizmo Box in viewport local coordinates (before outer CSS viewZoom/viewPan)
  const gizmoBox = useMemo(() => {
    if (!is2DManipulable) return null;
    if (activeAeState) {
      const cx = frameRect.fx + activeAeState.x * scaleX;
      const cy = frameRect.fy + activeAeState.y * scaleY;
      const bw = Math.max(44, activeAeState.width * scaleX);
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
    const bw = Math.max(48, frameRect.fw * 0.62 * activeClipTf.scale);
    const bh = Math.max(32, frameRect.fh * 0.62 * activeClipTf.scale);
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
    }
    setDraggingCanvas(true);
  };

  const handleGizmoMove = (e: React.PointerEvent) => {
    const d = gizmoDragRef.current;
    if (!d) return;
    e.stopPropagation();

    const dxProj = (e.clientX - d.startClientX) / Math.max(0.05, scaleX * viewZoom);
    const dyProj = (e.clientY - d.startClientY) / Math.max(0.05, scaleY * viewZoom);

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
      if (e.shiftKey) deg = Math.round(deg / 15) * 15;
      else if (!e.altKey && Math.abs(deg) < 4) deg = 0;
      d.latestRot = Number(deg.toFixed(1));
    }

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

  const handleStagePointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    const target = e.target as HTMLElement;
    if (target.closest('.vp-ai-popover, .vp-hud-top-center')) return;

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

  // Real stereo peak telemetry from Rust AudioMasterClock / mockHost waveform!
  const peakL = transport.playing && !muted ? Math.round(Math.min(1, (transport.peakL ?? 0) * volume) * 100) : 0;
  const peakR = transport.playing && !muted ? Math.round(Math.min(1, (transport.peakR ?? 0) * volume) * 100) : 0;

  return (
    <div className="resolve-viewer-col viewport-stage">
      {/* Slim 30px Viewer Top Strip: Master Preview Badge (on Overview) or View Zoom + Preview Scale + Overlays */}
      <div className="dr-viewer-topstrip">
        <div className="topbar-group">
          {isOverview && (
            <>
              <span className="tag cyan" style={{ fontWeight: 600 }}>
                最终成片预览 · MASTER
              </span>
              <span className="mono card-sub">
                {project.width}×{project.height} · {project.fps}p
              </span>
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
            </>
          )}
        </div>

        <div className="topbar-group">
          {isOverview && (
            <>
              <span className="tag mono">
                {state.music.masterLufs.toFixed(1)} LUFS · Peak {state.music.masterPeakDb.toFixed(1)} dB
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
                    {/* Target Tag */}
                    <text
                      x={-gizmoBox.bw * 0.5 + 4}
                      y={-gizmoBox.bh * 0.5 - 5}
                      fill="#9fc8ef"
                      fontSize="10"
                      fontFamily="var(--font-mono)"
                      style={{ pointerEvents: 'none' }}
                    >
                      {gizmoBox.label}
                    </text>

                    {/* Center Anchor */}
                    <circle cx={0} cy={0} r={3.2} fill="#14161b" stroke="#7db0e3" strokeWidth="1.2" />

                    {/* Rotation Stem & Handle */}
                    <line
                      x1={0}
                      y1={-gizmoBox.bh * 0.5}
                      x2={0}
                      y2={-gizmoBox.bh * 0.5 - 18}
                      stroke="#7db0e3"
                      strokeWidth="1.2"
                    />
                    <circle
                      className="vp-gizmo-rot"
                      cx={0}
                      cy={-gizmoBox.bh * 0.5 - 20}
                      r={4.5}
                      fill="#181b22"
                      stroke="#7db0e3"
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
            </div>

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
      />
    </div>
  );
};
