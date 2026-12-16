import React, { useEffect, useRef, useState } from 'react';
import type {
  HotReloadError,
  InboxCreatePayload,
  ProjectMeta,
  ViewportBounds,
  ViewportTool,
  WorkspaceMode,
} from '../ipc/types';
import { AlertIcon, BoxIcon, BrushIcon, CloseIcon, CursorIcon, OrbitIcon } from './Icons';

interface ViewportOverlayProps {
  isNativeHost: boolean;
  workspace: WorkspaceMode;
  project: ProjectMeta;
  tool: ViewportTool;
  hotReloadError: HotReloadError | null;
  onToolChange: (tool: ViewportTool) => void;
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
  workspace,
  project,
  tool,
  hotReloadError,
  onToolChange,
  onBoundsChange,
  onViewportPointer,
  onSubmitInbox,
  onOpenDiagnostics,
}) => {
  const slotRef = useRef<HTMLDivElement | null>(null);
  const lastBoundsRef = useRef<string>('');
  const [safeArea, setSafeArea] = useState(false);
  const [boundsInfo, setBoundsInfo] = useState<ViewportBounds | null>(null);

  // Canvas Inbox overlay geometry (normalized 0..1)
  const [boxNorm, setBoxNorm] = useState<{ x: number; y: number; w: number; h: number } | null>(null);
  const [strokes, setStrokes] = useState<NormPoint[][]>([]);
  const [drawing, setDrawing] = useState(false);
  const dragOriginRef = useRef<NormPoint | null>(null);
  const orbitPrevRef = useRef<{ x: number; y: number } | null>(null);
  const [promptText, setPromptText] = useState('');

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
    const ro = new ResizeObserver(emitBounds);
    ro.observe(el);
    window.addEventListener('resize', emitBounds);
    return () => {
      ro.disconnect();
      window.removeEventListener('resize', emitBounds);
    };
  }, [onBoundsChange]);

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
  };

  const handleStagePointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    const target = e.target as HTMLElement;
    if (target.closest('.vp-hud-top-left, .vp-hud-top-right, .vp-hud-top-center, .vp-hud-bottom')) {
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
      onViewportPointer({ kind: 'orbit', nx: pt.x, ny: pt.y, dx, dy });
    }
  };

  const handleStagePointerUp = () => {
    orbitPrevRef.current = null;
  };

  const handleWheel = (e: React.WheelEvent<HTMLDivElement>) => {
    if (workspace === 'forge3d' || tool === 'orbit') {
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
      {/* Standalone browser preview placeholder (never shown inside native wgpu host) */}
      {!isNativeHost && (
        <>
          <div className="mock-stage-grid" />
          <div className="mock-stage-center">
            <div className="mock-stage-frame">
              <div style={{ fontSize: 12, fontWeight: 600, color: 'var(--accent-cyan)' }}>
                ZERO-COPY WGPU VIEWPORT SLOT · 原生渲染视口槽位
              </div>
              <div className="mono" style={{ fontSize: 10.5, color: 'var(--text-secondary)', marginTop: 4 }}>
                {project.width}×{project.height}@{project.fps}fps · Slot{' '}
                {boundsInfo ? `${boundsInfo.width}×${boundsInfo.height}px (DPR ${boundsInfo.dpr.toFixed(2)})` : 'measuring…'}
              </div>
              <div style={{ fontSize: 10.5, color: 'var(--text-muted)', marginTop: 4 }}>
                Standalone Browser Mock Preview — transparent cutout in vmotion-studio.exe
              </div>
            </div>
          </div>
        </>
      )}

      {/* Non-blocking Safe-Area Title (80%) & Action (90%) Guides */}
      {safeArea && (
        <svg className="vp-safe-area" viewBox="0 0 100 100" preserveAspectRatio="none">
          <rect x="5" y="5" width="90" height="90" fill="none" stroke="rgba(56,189,248,0.55)" strokeWidth="0.25" strokeDasharray="1.2 1" />
          <rect x="10" y="10" width="80" height="80" fill="none" stroke="rgba(225,29,72,0.55)" strokeWidth="0.25" strokeDasharray="1 1" />
          <line x1="50" y1="47" x2="50" y2="53" stroke="rgba(56,189,248,0.6)" strokeWidth="0.25" />
          <line x1="47" y1="50" x2="53" y2="50" stroke="rgba(56,189,248,0.6)" strokeWidth="0.25" />
        </svg>
      )}

      {/* Interactive Canvas Inbox Mask Surface (strictly mounted when Box/Brush active) */}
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
              fill="rgba(56, 189, 248, 0.14)"
              stroke="#38BDF8"
              strokeWidth="2.5"
              strokeDasharray="8 5"
            />
          )}
          {strokes.map((pts, idx) => (
            <polyline
              key={idx}
              fill="none"
              stroke="rgba(225, 29, 72, 0.85)"
              strokeWidth="16"
              strokeLinecap="round"
              strokeLinejoin="round"
              points={pts.map((p) => `${p.x * 1000},${p.y * 1000}`).join(' ')}
            />
          ))}
        </svg>
      )}

      {/* Edge-only Top-Left HUD */}
      <div className="vp-hud-top-left">
        <span className="vp-pill mono">
          <span
            style={{
              width: 6,
              height: 6,
              borderRadius: '50%',
              background: isNativeHost ? 'var(--accent-green)' : 'var(--accent-amber)',
            }}
          />
          {isNativeHost ? 'wgpu 0-copy' : 'mock-host'}
        </span>
        <button
          type="button"
          className={`vp-pill ${safeArea ? 'active' : ''}`}
          onClick={() => setSafeArea((v) => !v)}
          title="Toggle Broadcast Title/Action Safe Area Guides 安全框"
        >
          Safe Area 安全框
        </button>
        {boundsInfo && (
          <span className="vp-pill mono" style={{ fontSize: 10 }}>
            {boundsInfo.width}×{boundsInfo.height}
          </span>
        )}
      </div>

      {/* Edge-only Top-Center Last-Good-Frame Hot-Reload Error Banner */}
      {hotReloadError && (
        <div className="vp-hud-top-center">
          <div className="vp-error-banner" role="status">
            <AlertIcon size={14} />
            <span className="tag crimson">Last-Good Frame 保留健康帧</span>
            <span className="vp-error-text mono">
              {hotReloadError.file}:{hotReloadError.line}:{hotReloadError.col} — {hotReloadError.message}
            </span>
            <button type="button" className="pill-btn" onClick={onOpenDiagnostics}>
              Inspect 定位
            </button>
          </div>
        </div>
      )}

      {/* Edge-only Top-Right Canvas Inbox Tool Toggle */}
      <div className="vp-hud-top-right">
        <button
          type="button"
          className={`vp-pill ${tool === 'select' ? 'active' : ''}`}
          onClick={() => {
            clearMask();
            onToolChange('select');
          }}
          title="Select Node 选择"
        >
          <CursorIcon size={12} /> Select 选择
        </button>
        <button
          type="button"
          className={`vp-pill ${tool === 'box' ? 'active' : ''}`}
          onClick={() => {
            clearMask();
            onToolChange('box');
          }}
          title="Canvas Inbox Box Mask 框选指令"
        >
          <BoxIcon size={12} /> Box 框选
        </button>
        <button
          type="button"
          className={`vp-pill ${tool === 'brush' ? 'active' : ''}`}
          onClick={() => {
            clearMask();
            onToolChange('brush');
          }}
          title="Canvas Inbox Brush Mask 画笔涂抹"
        >
          <BrushIcon size={12} /> Brush 画笔
        </button>
        {workspace === 'forge3d' && (
          <button
            type="button"
            className={`vp-pill ${tool === 'orbit' ? 'active' : ''}`}
            onClick={() => {
              clearMask();
              onToolChange('orbit');
            }}
            title="Orbit 3D Viewport Camera 旋转视角"
          >
            <OrbitIcon size={12} /> Orbit 视角
          </button>
        )}
      </div>

      {/* Bottom-Edge Canvas Inbox Prompt Submission Bar (only shown while Box/Brush armed) */}
      {(tool === 'box' || tool === 'brush') && (
        <div className="vp-hud-bottom">
          <form className="vp-inbox-bar" onSubmit={submitInbox}>
            <span className="tag cyan">
              {tool === 'box' ? 'BOX 框选' : 'BRUSH 画笔'}
            </span>
            <input
              type="text"
              className="vp-inbox-input"
              placeholder={
                hasMask
                  ? 'Describe edit for external AI Agent… 输入给 AI 的修改指令'
                  : 'Draw a region on the viewport first, then enter prompt… 先在画面框选或涂抹'
              }
              value={promptText}
              onChange={(e) => setPromptText(e.target.value)}
            />
            <button
              type="submit"
              className="pill-btn primary"
              disabled={!hasMask || !promptText.trim()}
            >
              Send Inbox 派单
            </button>
            <button
              type="button"
              className="icon-btn"
              onClick={() => {
                clearMask();
                onToolChange('select');
              }}
              title="Cancel Mask"
            >
              <CloseIcon size={13} />
            </button>
          </form>
        </div>
      )}
    </section>
  );
};
