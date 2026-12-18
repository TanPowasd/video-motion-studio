import React, { useEffect, useRef, useState } from 'react';
import type {
  InboxCreatePayload,
  PreviewScale,
  StudioState,
  ViewportBounds,
  ViewportTool,
} from '../ipc/types';
import { AlertIcon } from './Icons';
import { MockViewportCanvas } from './MockViewportCanvas';
import { formatTimecode, ViewportAiPopover, ViewportHud } from './ViewportHud';

interface ViewportOverlayProps {
  isNativeHost: boolean;
  nativeFrameSeq: number;
  state: StudioState;
  tool: ViewportTool;
  zenMode: boolean;
  layoutKey: string;
  onToolChange: (tool: ViewportTool) => void;
  onQuickInbox: () => void;
  onExitZen: () => void;
  onSeek: (frame: number) => void;
  onPlayToggle: () => void;
  onLoopToggle: () => void;
  onStep: (delta: number) => void;
  onPreviewScale: (scale: PreviewScale) => void;
  onBoundsChange: (bounds: ViewportBounds) => void;
  onViewportPointer: (payload: {
    kind: 'click' | 'orbit';
    nx: number;
    ny: number;
    dx?: number;
    dy?: number;
    wheel?: number;
  }) => void;
  onDragMoveSelected: (dxCanvasPx: number, dyCanvasPx: number) => void;
  volume: number;
  muted: boolean;
  onVolumeChange: (volume: number, muted: boolean) => void;
  onSubmitInbox: (payload: InboxCreatePayload) => void;
  onOpenDiagnostics: () => void;
}

interface NormPoint {
  x: number;
  y: number;
}

export const ViewportOverlay: React.FC<ViewportOverlayProps> = ({
  isNativeHost,
  nativeFrameSeq,
  state,
  tool,
  zenMode,
  layoutKey,
  onToolChange,
  onQuickInbox,
  onExitZen,
  onSeek,
  onPlayToggle,
  onLoopToggle,
  onStep,
  onPreviewScale,
  onBoundsChange,
  onViewportPointer,
  onDragMoveSelected,
  volume,
  muted,
  onVolumeChange,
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
  const [safeArea, setSafeArea] = useState(false);
  const [boundsInfo, setBoundsInfo] = useState<ViewportBounds | null>(null);

  const [boxNorm, setBoxNorm] = useState<{ x: number; y: number; w: number; h: number } | null>(null);
  const [strokes, setStrokes] = useState<NormPoint[][]>([]);
  const [drawing, setDrawing] = useState(false);
  const dragOriginRef = useRef<NormPoint | null>(null);
  const orbitPrevRef = useRef<{ x: number; y: number } | null>(null);
  const selectDragRef = useRef<{ lastX: number; lastY: number; moved: boolean } | null>(null);
  const [draggingCanvas, setDraggingCanvas] = useState(false);
  const [promptText, setPromptText] = useState('');
  const [mockOrbit, setMockOrbit] = useState({ yaw: 0.45, pitch: 0.24, zoom: 1 });

  useEffect(() => {
    const el = slotRef.current;
    if (!el) return;

    const emitBounds = () => {
      const rect = el.getBoundingClientRect();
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
        setBoundsInfo(bounds);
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
      .catch((err) => {
        if (mountedRef.current) {
          console.warn('[vmotion-studio] viewport-frame fetch error:', err);
          if (!hasPaintedNativeRef.current) {
            retryTimerRef.current = window.setTimeout(() => {
              retryTimerRef.current = null;
              pullNativeFrameRef.current(seq);
            }, 120);
          }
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

  const handleStagePointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    const target = e.target as HTMLElement;
    if (target.closest('.vp-ai-popover, .vp-hud-top-center')) {
      return;
    }
    if (tool === 'orbit') {
      e.currentTarget.setPointerCapture(e.pointerId);
      orbitPrevRef.current = { x: e.clientX, y: e.clientY };
      setDraggingCanvas(true);
    } else if (tool === 'select') {
      e.currentTarget.setPointerCapture(e.pointerId);
      selectDragRef.current = { lastX: e.clientX, lastY: e.clientY, moved: false };
      setDraggingCanvas(true);
      const pt = toNorm(e);
      onViewportPointer({ kind: 'click', nx: pt.x, ny: pt.y });
    }
  };

  const handleStagePointerMove = (e: React.PointerEvent<HTMLDivElement>) => {
    if (tool === 'orbit' && orbitPrevRef.current) {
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
    } else if (tool === 'select' && selectDragRef.current) {
      const dx = e.clientX - selectDragRef.current.lastX;
      const dy = e.clientY - selectDragRef.current.lastY;
      if (!selectDragRef.current.moved && Math.hypot(dx, dy) < 3) return;
      selectDragRef.current.moved = true;
      selectDragRef.current.lastX = e.clientX;
      selectDragRef.current.lastY = e.clientY;
      const rect = slotRef.current?.getBoundingClientRect();
      const scaleX = rect && rect.width > 0 ? project.width / rect.width : 1;
      const scaleY = rect && rect.height > 0 ? project.height / rect.height : 1;
      onDragMoveSelected(dx * scaleX, dy * scaleY);
    }
  };

  const handleStagePointerUp = () => {
    orbitPrevRef.current = null;
    selectDragRef.current = null;
    setDraggingCanvas(false);
  };

  const handleWheel = (e: React.WheelEvent<HTMLDivElement>) => {
    if (workspace === 'forge3d' || tool === 'orbit') {
      if (!isNativeHost) {
        setMockOrbit((o) => ({
          ...o,
          zoom: Math.max(0.55, Math.min(1.85, o.zoom - e.deltaY * 0.001)),
        }));
      }
      onViewportPointer({ kind: 'orbit', nx: 0.5, ny: 0.5, wheel: e.deltaY });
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

  const beatWhole = Math.floor(transport.beat) + 1;
  const beatFrac = Math.floor((transport.beat % 1) * 4) + 1;

  return (
    <div className="resolve-viewer-col">
      {/* Classic DaVinci Resolve Viewer Header Bar */}
      <div className="resolve-viewer-header">
        <div className="topbar-group">
          <span
            style={{
              width: 6,
              height: 6,
              borderRadius: '50%',
              background: isNativeHost ? 'var(--accent-green)' : 'var(--accent-cyan)',
              flexShrink: 0,
            }}
          />
          <span className="mono" style={{ fontSize: 10, color: 'var(--text-secondary)' }}>
            {isNativeHost ? 'wgpu Live' : 'Preview'}
          </span>
          {boundsInfo && (
            <span className="mono" style={{ fontSize: 9.5, color: 'var(--text-muted)' }}>
              {boundsInfo.width}×{boundsInfo.height}
            </span>
          )}
        </div>

        <span className="resolve-viewer-title">
          Timeline Viewer — {project.name}
        </span>

        <div className="resolve-tc-display">
          <span className="resolve-tc-sub">F{String(transport.frame).padStart(4, '0')}</span>
          <span className="resolve-tc-sub">B{String(beatWhole).padStart(2, '0')}.{beatFrac}</span>
          <span className={`resolve-tc-digits ${transport.playing ? 'playing' : ''}`}>
            {formatTimecode(transport.frame, transport.fps)}
          </span>
        </div>
      </div>

      {/* Pure Matte DaVinci Viewer Chamber — Zero Floating Pills Blocking Video! */}
      <div className="resolve-viewer-chamber">
        <section
          id="viewport-slot"
          ref={slotRef}
          className={[isNativeHost ? '' : 'is-mock', draggingCanvas ? 'is-dragging' : ''].join(' ')}
          onPointerDown={tool === 'select' || tool === 'orbit' ? handleStagePointerDown : undefined}
          onPointerMove={tool === 'select' || tool === 'orbit' ? handleStagePointerMove : undefined}
          onPointerUp={tool === 'select' || tool === 'orbit' ? handleStagePointerUp : undefined}
          onWheel={handleWheel}
        >
        {isNativeHost ? (
          <canvas ref={nativeCanvasRef} className="vp-native-canvas" />
        ) : (
          <MockViewportCanvas state={state} orbit={mockOrbit} />
        )}

        {safeArea && (
          <svg className="vp-safe-area" viewBox="0 0 100 100" preserveAspectRatio="none">
            <rect x="5" y="5" width="90" height="90" fill="none" stroke="rgba(84,152,216,0.58)" strokeWidth="0.22" strokeDasharray="1.2 1" />
            <rect x="10" y="10" width="80" height="80" fill="none" stroke="rgba(220,58,62,0.58)" strokeWidth="0.22" strokeDasharray="1 1" />
            <line x1="50" y1="47.5" x2="50" y2="52.5" stroke="rgba(84,152,216,0.6)" strokeWidth="0.22" />
            <line x1="47.5" y1="50" x2="52.5" y2="50" stroke="rgba(84,152,216,0.6)" strokeWidth="0.22" />
          </svg>
        )}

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
                rx="4"
                fill="rgba(84, 152, 216, 0.16)"
                stroke="#5498D8"
                strokeWidth="2.4"
                strokeDasharray="8 5"
              />
            )}
            {strokes.map((pts, idx) => (
              <polyline
                key={idx}
                fill="none"
                stroke="rgba(220, 58, 62, 0.88)"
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
              <AlertIcon size={13} />
              <span className="tag crimson">Last-Good Frame</span>
              <span className="vp-error-text mono">
                {hotReloadError.file}:{hotReloadError.line}:{hotReloadError.col} — {hotReloadError.message}
              </span>
              <button type="button" className="pill-btn" onClick={onOpenDiagnostics}>
                Inspect 定位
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

      {/* Docked DaVinci Scrubber, Transport & Volume Controls */}
      <ViewportHud
        tool={tool}
        transport={transport}
        safeArea={safeArea}
        zenMode={zenMode}
        volume={volume}
        muted={muted}
        onVolumeChange={onVolumeChange}
        onToolChange={(next) => {
          clearMask();
          onToolChange(next);
        }}
        onQuickInbox={onQuickInbox}
        onSeek={onSeek}
        onPlayToggle={onPlayToggle}
        onLoopToggle={onLoopToggle}
        onStep={onStep}
        onPreviewScale={onPreviewScale}
        onToggleSafeArea={() => setSafeArea((v) => !v)}
        onExitZen={onExitZen}
      />
    </div>
  );
};
