import React, { useEffect, useRef, useState } from 'react';
import type {
  InboxCreatePayload,
  PreviewScale,
  StudioState,
  ViewportBounds,
  ViewportTool,
} from '../ipc/types';
import {
  AlertIcon,
  BoxIcon,
  BrushIcon,
  CursorIcon,
  InboxIcon,
  OrbitIcon,
  ZenIcon,
} from './Icons';
import { MockViewportCanvas } from './MockViewportCanvas';
import { ViewportHud } from './ViewportHud';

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
  onPlayToggle,
  onLoopToggle,
  onStep,
  onPreviewScale,
  onBoundsChange,
  onViewportPointer,
  onSubmitInbox,
  onOpenDiagnostics,
}) => {
  const { workspace, transport, diagnostics } = state;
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
    if (
      target.closest(
        '.vp-hud-top-left, .vp-hud-top-right, .vp-hud-top-center, .vp-tool-dock, .vp-bottom-stack',
      )
    ) {
      return;
    }
    if (tool === 'orbit') {
      e.currentTarget.setPointerCapture(e.pointerId);
      orbitPrevRef.current = { x: e.clientX, y: e.clientY };
    } else if (tool === 'select') {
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
    }
  };

  const handleStagePointerUp = () => {
    orbitPrevRef.current = null;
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

  return (
    <section
      id="viewport-slot"
      ref={slotRef}
      className={isNativeHost ? '' : 'is-mock'}
      onPointerDown={tool === 'select' || tool === 'orbit' ? handleStagePointerDown : undefined}
      onPointerMove={tool === 'orbit' ? handleStagePointerMove : undefined}
      onPointerUp={tool === 'orbit' ? handleStagePointerUp : undefined}
      onWheel={handleWheel}
    >
      {isNativeHost ? (
        <canvas ref={nativeCanvasRef} className="vp-native-canvas" />
      ) : (
        <MockViewportCanvas state={state} orbit={mockOrbit} />
      )}

      {safeArea && (
        <svg className="vp-safe-area" viewBox="0 0 100 100" preserveAspectRatio="none">
          <rect x="5" y="5" width="90" height="90" fill="none" stroke="rgba(56,189,248,0.52)" strokeWidth="0.22" strokeDasharray="1.2 1" />
          <rect x="10" y="10" width="80" height="80" fill="none" stroke="rgba(225,29,72,0.52)" strokeWidth="0.22" strokeDasharray="1 1" />
          <line x1="50" y1="47.5" x2="50" y2="52.5" stroke="rgba(56,189,248,0.58)" strokeWidth="0.22" />
          <line x1="47.5" y1="50" x2="52.5" y2="50" stroke="rgba(56,189,248,0.58)" strokeWidth="0.22" />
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
              rx="6"
              fill="rgba(56, 189, 248, 0.14)"
              stroke="#38BDF8"
              strokeWidth="2.4"
              strokeDasharray="8 5"
            />
          )}
          {strokes.map((pts, idx) => (
            <polyline
              key={idx}
              fill="none"
              stroke="rgba(225, 29, 72, 0.86)"
              strokeWidth="16"
              strokeLinecap="round"
              strokeLinejoin="round"
              points={pts.map((p) => `${p.x * 1000},${p.y * 1000}`).join(' ')}
            />
          ))}
        </svg>
      )}

      <div className={`vp-hud-top-left ${zenMode ? 'zen-subtle' : ''}`}>
        <span className="vp-pill mono">
          <span
            style={{
              width: 6,
              height: 6,
              borderRadius: '50%',
              background: isNativeHost ? 'var(--accent-green)' : 'var(--accent-cyan)',
              boxShadow: isNativeHost ? '0 0 8px var(--accent-green)' : '0 0 8px var(--accent-cyan)',
            }}
          />
          {isNativeHost ? 'wgpu Live' : 'Live Preview'}
        </span>
        {boundsInfo && !zenMode && (
          <span className="vp-pill mono" style={{ fontSize: 10 }}>
            {boundsInfo.width}×{boundsInfo.height}
          </span>
        )}
      </div>

      {hotReloadError && (
        <div className="vp-hud-top-center">
          <div className="vp-error-banner" role="status">
            <AlertIcon size={14} />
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

      {zenMode && (
        <div className="vp-hud-top-right">
          <button type="button" className="vp-pill active" onClick={onExitZen} title="Exit Zen Cinema Mode (Tab)">
            <ZenIcon size={12} />
            <span>Exit Zen</span>
            <span className="kbd">Tab</span>
          </button>
        </div>
      )}

      {!zenMode && (
        <div className="vp-tool-dock" role="toolbar" aria-label="Viewport tools">
          <button type="button" className={`vp-tool-btn ${tool === 'select' ? 'active' : ''}`} onClick={() => { clearMask(); onToolChange('select'); }} title="Select Node 选择节点 (V)">
            <CursorIcon size={15} /><span className="vp-tool-key">V</span>
          </button>
          <button type="button" className={`vp-tool-btn ${tool === 'box' ? 'active' : ''}`} onClick={() => { clearMask(); onToolChange('box'); }} title="Canvas Inbox Box Mask 框选指令 (B)">
            <BoxIcon size={15} /><span className="vp-tool-key">B</span>
          </button>
          <button type="button" className={`vp-tool-btn ${tool === 'brush' ? 'active-crimson' : ''}`} onClick={() => { clearMask(); onToolChange('brush'); }} title="Canvas Inbox Brush Mask 画笔涂抹 (P)">
            <BrushIcon size={15} /><span className="vp-tool-key">P</span>
          </button>
          <button type="button" className={`vp-tool-btn ${tool === 'orbit' ? 'active' : ''}`} onClick={() => { clearMask(); onToolChange('orbit'); }} title="Orbit 3D Camera 3D视角旋转 (O)">
            <OrbitIcon size={15} /><span className="vp-tool-key">O</span>
          </button>
          <div className="vp-tool-sep" />
          <button type="button" className="vp-tool-btn" onClick={onQuickInbox} title="Quick AI Canvas Inbox 指哪改哪 (I)">
            <InboxIcon size={15} /><span className="vp-tool-key">I</span>
          </button>
        </div>
      )}

      <ViewportHud
        tool={tool}
        transport={transport}
        safeArea={safeArea}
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
        onPlayToggle={onPlayToggle}
        onLoopToggle={onLoopToggle}
        onStep={onStep}
        onPreviewScale={onPreviewScale}
        onToggleSafeArea={() => setSafeArea((v) => !v)}
      />
    </section>
  );
};
