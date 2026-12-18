import React, { useEffect, useRef, useState } from 'react';
import type {
  InboxCreatePayload,
  PreviewScale,
  StudioState,
  ViewportBounds,
  ViewportTool,
} from '../ipc/types';
import { AlertIcon, SafeFrameIcon } from './Icons';
import { MockViewportCanvas } from './MockViewportCanvas';
import { formatTimecode, ViewportAiPopover } from './ViewportHud';

const SCALES: PreviewScale[] = ['1/1', '1/2', '1/4'];

interface ViewportOverlayProps {
  isNativeHost: boolean;
  nativeFrameSeq: number;
  state: StudioState;
  tool: ViewportTool;
  layoutKey: string;
  onToolChange: (tool: ViewportTool) => void;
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
  layoutKey,
  onToolChange,
  onPreviewScale,
  onBoundsChange,
  onViewportPointer,
  onDragMoveSelected,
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
    if (target.closest('.vp-ai-popover, .vp-hud-top-center')) return;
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

  const masterStrip = state.music.mixer.find((m) => m.id === 'master') ?? state.music.mixer[0];
  const peakL = transport.playing ? Math.round((masterStrip?.peakL ?? 0.55) * 100) : 0;
  const peakR = transport.playing ? Math.round((masterStrip?.peakR ?? 0.52) * 100) : 0;

  return (
    <div className="resolve-viewer-col">
      {/* Slim 28px DaVinci Viewer Top Strip */}
      <div className="dr-viewer-topstrip">
        <div className="topbar-group">
          {SCALES.map((s) => (
            <button
              key={s}
              type="button"
              className={`resolve-tl-tool mono ${transport.previewScale === s ? 'active' : ''}`}
              onClick={() => onPreviewScale(s)}
              title="预览分辨率比例"
            >
              {s}
            </button>
          ))}
          <button
            type="button"
            className={`icon-btn ${safeArea ? 'active' : ''}`}
            onClick={() => setSafeArea((v) => !v)}
            title="安全框参考线"
          >
            <SafeFrameIcon size={12} />
          </button>
        </div>

        <span className="mono" style={{ fontSize: 10.5, color: 'var(--text-secondary)' }}>
          {formatTimecode(transport.frame, transport.fps)}
        </span>
      </div>

      {/* Main Viewer Chamber + Far-Right 24px Vertical Stereo dB Meter */}
      <div className="dr-viewer-main">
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
                <rect x="5" y="5" width="90" height="90" fill="none" stroke="rgba(220,220,226,0.35)" strokeWidth="0.22" strokeDasharray="1.2 1" />
                <rect x="10" y="10" width="80" height="80" fill="none" stroke="rgba(220,220,226,0.22)" strokeWidth="0.22" strokeDasharray="1 1" />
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
                    rx="3"
                    fill="rgba(76, 134, 196, 0.16)"
                    stroke="#7db0e3"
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
                    定位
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

        {/* Exact DaVinci Resolve 20 Ultra-Thin Far-Right Vertical dB Audio Meter */}
        <aside className="dr-vmeter" aria-label="音频电平表" title="立体声主输出电平">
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
    </div>
  );
};
