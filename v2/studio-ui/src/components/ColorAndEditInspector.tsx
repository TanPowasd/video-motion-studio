import React, { useEffect, useRef, useState } from 'react';
import type { CurveChannels, EditInspectorState } from '../ipc/types';

interface ColorAndEditInspectorProps {
  clipLabel: string | null;
  state: EditInspectorState;
  onPatch: (patch: Partial<EditInspectorState>) => void;
}

interface ColorWheelProps {
  label: string;
  rgb: [number, number, number];
  neutral: number;
  onChange: (next: [number, number, number]) => void;
}

const ColorWheel: React.FC<ColorWheelProps> = ({ label, rgb, neutral, onChange }) => {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const draggingRef = useRef(false);

  // Compute UI handle offsets from RGB tuple relative to neutral
  const dx = Math.max(-1, Math.min(1, (rgb[0] - rgb[2]) * 1.4));
  const dy = Math.max(-1, Math.min(1, ((rgb[0] + rgb[2]) * 0.5 - rgb[1]) * 1.4));

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const size = 82;
    const dpr = window.devicePixelRatio || 1;
    canvas.width = size * dpr;
    canvas.height = size * dpr;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;
    ctx.save();
    ctx.scale(dpr, dpr);

    const cx = size / 2;
    const cy = size / 2;
    const r = size / 2 - 3;

    // Color wheel ring via conic hue segments
    for (let deg = 0; deg < 360; deg += 3) {
      const a0 = ((deg - 1) * Math.PI) / 180;
      const a1 = ((deg + 3) * Math.PI) / 180;
      ctx.beginPath();
      ctx.moveTo(cx, cy);
      ctx.arc(cx, cy, r, a0, a1);
      ctx.closePath();
      ctx.fillStyle = `hsl(${deg}, 75%, 45%)`;
      ctx.fill();
    }

    // Center obsidian fade for precision grading
    const grad = ctx.createRadialGradient(cx, cy, 1, cx, cy, r);
    grad.addColorStop(0, '#141926');
    grad.addColorStop(0.72, 'rgba(20, 25, 38, 0.72)');
    grad.addColorStop(1, 'rgba(20, 25, 38, 0.15)');
    ctx.fillStyle = grad;
    ctx.beginPath();
    ctx.arc(cx, cy, r, 0, Math.PI * 2);
    ctx.fill();

    // Crosshair
    ctx.strokeStyle = 'rgba(255,255,255,0.16)';
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(cx - r, cy);
    ctx.lineTo(cx + r, cy);
    ctx.moveTo(cx, cy - r);
    ctx.lineTo(cx, cy + r);
    ctx.stroke();

    // Reticle
    const px = cx + dx * (r - 6);
    const py = cy + dy * (r - 6);
    ctx.strokeStyle = '#38BDF8';
    ctx.lineWidth = 1.6;
    ctx.beginPath();
    ctx.arc(px, py, 4.5, 0, Math.PI * 2);
    ctx.stroke();

    ctx.restore();
  }, [dx, dy]);

  const applyPointer = (e: React.PointerEvent<HTMLCanvasElement>) => {
    const rect = e.currentTarget.getBoundingClientRect();
    const nx = Math.max(-1, Math.min(1, ((e.clientX - rect.left) / rect.width) * 2 - 1));
    const ny = Math.max(-1, Math.min(1, ((e.clientY - rect.top) / rect.height) * 2 - 1));
    const rVal = Number((neutral + nx * 0.25 + ny * 0.12).toFixed(3));
    const gVal = Number((neutral - ny * 0.22).toFixed(3));
    const bVal = Number((neutral - nx * 0.25 + ny * 0.12).toFixed(3));
    onChange([rVal, gVal, bVal]);
  };

  return (
    <div className="wheel-box">
      <canvas
        ref={canvasRef}
        className="wheel-canvas"
        onPointerDown={(e) => {
          draggingRef.current = true;
          e.currentTarget.setPointerCapture(e.pointerId);
          applyPointer(e);
        }}
        onPointerMove={(e) => {
          if (draggingRef.current) applyPointer(e);
        }}
        onPointerUp={() => {
          draggingRef.current = false;
        }}
        onDoubleClick={() => onChange([neutral, neutral, neutral])}
        title="Drag to grade · Double-click to reset"
      />
      <span style={{ fontSize: 10, color: 'var(--text-secondary)' }}>{label}</span>
    </div>
  );
};

export const ColorAndEditInspector: React.FC<ColorAndEditInspectorProps> = ({
  clipLabel,
  state,
  onPatch,
}) => {
  const [curveChannel, setCurveChannel] = useState<keyof CurveChannels>('luma');
  const curveRef = useRef<HTMLCanvasElement | null>(null);

  const curveColors: Record<keyof CurveChannels, string> = {
    luma: '#EEF2F8',
    r: '#F43F5E',
    g: '#22C55E',
    b: '#38BDF8',
  };

  useEffect(() => {
    const canvas = curveRef.current;
    if (!canvas) return;
    const w = 300;
    const h = 118;
    const dpr = window.devicePixelRatio || 1;
    canvas.width = w * dpr;
    canvas.height = h * dpr;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;

    ctx.save();
    ctx.scale(dpr, dpr);
    ctx.fillStyle = '#0E1118';
    ctx.fillRect(0, 0, w, h);

    // 4x4 grid + neutral diagonal
    ctx.strokeStyle = 'rgba(255,255,255,0.06)';
    for (let i = 1; i < 4; i++) {
      ctx.beginPath();
      ctx.moveTo((w * i) / 4, 0);
      ctx.lineTo((w * i) / 4, h);
      ctx.moveTo(0, (h * i) / 4);
      ctx.lineTo(w, (h * i) / 4);
      ctx.stroke();
    }
    ctx.strokeStyle = 'rgba(255,255,255,0.14)';
    ctx.setLineDash([3, 3]);
    ctx.beginPath();
    ctx.moveTo(0, h);
    ctx.lineTo(w, 0);
    ctx.stroke();
    ctx.setLineDash([]);

    const pts = [...state.curves[curveChannel]].sort((a, b) => a.x - b.x);
    ctx.strokeStyle = curveColors[curveChannel];
    ctx.lineWidth = 2;
    ctx.beginPath();
    pts.forEach((p, i) => {
      const px = p.x * w;
      const py = (1 - p.y) * h;
      if (i === 0) ctx.moveTo(px, py);
      else ctx.lineTo(px, py);
    });
    ctx.stroke();

    for (const p of pts) {
      ctx.fillStyle = '#0B0D12';
      ctx.strokeStyle = curveColors[curveChannel];
      ctx.lineWidth = 1.6;
      ctx.beginPath();
      ctx.arc(p.x * w, (1 - p.y) * h, 4, 0, Math.PI * 2);
      ctx.fill();
      ctx.stroke();
    }
    ctx.restore();
  }, [state.curves, curveChannel]);

  const handleCurveClick = (e: React.MouseEvent<HTMLCanvasElement>) => {
    const rect = e.currentTarget.getBoundingClientRect();
    const nx = Math.max(0.05, Math.min(0.95, (e.clientX - rect.left) / rect.width));
    const ny = Math.max(0, Math.min(1, 1 - (e.clientY - rect.top) / rect.height));
    const existing = state.curves[curveChannel];
    const filtered = existing.filter((p) => p.x === 0 || p.x === 1 || Math.abs(p.x - nx) > 0.14);
    const next = [...filtered, { x: Number(nx.toFixed(2)), y: Number(ny.toFixed(2)) }].sort((a, b) => a.x - b.x);
    onPatch({ curves: { ...state.curves, [curveChannel]: next } });
  };

  const { transform, grade, chromaKey, vectorMask, scopes } = state;

  return (
    <>
      <div className="card">
        <div className="card-title">
          <span>Transform & Speed 变换与变速</span>
          <span className="tag cyan">{clipLabel ?? 'Master'}</span>
        </div>
        <div className="field-grid-3">
          <div>
            <div className="card-sub">Pos X</div>
            <input
              type="number"
              className="num-input mono"
              value={transform.x}
              onChange={(e) => onPatch({ transform: { ...transform, x: Number(e.target.value) } })}
            />
          </div>
          <div>
            <div className="card-sub">Pos Y</div>
            <input
              type="number"
              className="num-input mono"
              value={transform.y}
              onChange={(e) => onPatch({ transform: { ...transform, y: Number(e.target.value) } })}
            />
          </div>
          <div>
            <div className="card-sub">Scale 缩放</div>
            <input
              type="number"
              step={0.05}
              className="num-input mono"
              value={transform.scale}
              onChange={(e) => onPatch({ transform: { ...transform, scale: Number(e.target.value) } })}
            />
          </div>
        </div>
        <div className="field-grid-2">
          <div>
            <div className="field-row">
              <span className="card-sub">Speed Ramp 变速</span>
              <span className="mono card-sub">{transform.speed.toFixed(2)}×</span>
            </div>
            <input
              type="range"
              className="range-slider"
              min={0.25}
              max={4}
              step={0.05}
              value={transform.speed}
              onChange={(e) => onPatch({ transform: { ...transform, speed: Number(e.target.value) } })}
            />
          </div>
          <div>
            <div className="field-row">
              <span className="card-sub">Crop L/R 裁剪</span>
              <span className="mono card-sub">{Math.round(transform.cropLeft * 100)}%</span>
            </div>
            <input
              type="range"
              className="range-slider"
              min={0}
              max={0.45}
              step={0.01}
              value={transform.cropLeft}
              onChange={(e) => {
                const v = Number(e.target.value);
                onPatch({ transform: { ...transform, cropLeft: v, cropRight: v } });
              }}
            />
          </div>
        </div>
      </div>

      <div className="card">
        <div className="card-title">
          <span>DaVinci 3-Way Color 三色轮</span>
          <button
            type="button"
            className="tag"
            onClick={() =>
              onPatch({
                grade: {
                  lift: [0, 0, 0],
                  gamma: [1, 1, 1],
                  gain: [1, 1, 1],
                  contrast: 1,
                  saturation: 1,
                  temperature: 0,
                  tint: 0,
                },
              })
            }
          >
            Reset
          </button>
        </div>
        <div className="wheels-row">
          <ColorWheel label="Lift 暗部" rgb={grade.lift} neutral={0} onChange={(lift) => onPatch({ grade: { ...grade, lift } })} />
          <ColorWheel label="Gamma 中灰" rgb={grade.gamma} neutral={1} onChange={(gamma) => onPatch({ grade: { ...grade, gamma } })} />
          <ColorWheel label="Gain 高光" rgb={grade.gain} neutral={1} onChange={(gain) => onPatch({ grade: { ...grade, gain } })} />
        </div>
        <div className="field-grid-2">
          <div>
            <div className="field-row"><span className="card-sub">Contrast 对比</span><span className="mono card-sub">{grade.contrast.toFixed(2)}</span></div>
            <input type="range" className="range-slider" min={0.5} max={1.8} step={0.02} value={grade.contrast} onChange={(e) => onPatch({ grade: { ...grade, contrast: Number(e.target.value) } })} />
          </div>
          <div>
            <div className="field-row"><span className="card-sub">Saturation 饱和</span><span className="mono card-sub">{grade.saturation.toFixed(2)}</span></div>
            <input type="range" className="range-slider" min={0} max={2} step={0.02} value={grade.saturation} onChange={(e) => onPatch({ grade: { ...grade, saturation: Number(e.target.value) } })} />
          </div>
          <div>
            <div className="field-row"><span className="card-sub">Temp 色温</span><span className="mono card-sub">{grade.temperature.toFixed(2)}</span></div>
            <input type="range" className="range-slider" min={-1} max={1} step={0.02} value={grade.temperature} onChange={(e) => onPatch({ grade: { ...grade, temperature: Number(e.target.value) } })} />
          </div>
          <div>
            <div className="field-row"><span className="card-sub">Tint 色调</span><span className="mono card-sub">{grade.tint.toFixed(2)}</span></div>
            <input type="range" className="range-slider" min={-1} max={1} step={0.02} value={grade.tint} onChange={(e) => onPatch({ grade: { ...grade, tint: Number(e.target.value) } })} />
          </div>
        </div>
      </div>

      <div className="card">
        <div className="card-title">
          <span>RGB / Luma Curve 曲线</span>
          <div style={{ display: 'flex', gap: 3 }}>
            {(['luma', 'r', 'g', 'b'] as const).map((ch) => (
              <button
                key={ch}
                type="button"
                className={`tag ${curveChannel === ch ? 'cyan' : ''}`}
                onClick={() => setCurveChannel(ch)}
              >
                {ch.toUpperCase()}
              </button>
            ))}
          </div>
        </div>
        <canvas ref={curveRef} className="curve-canvas" onClick={handleCurveClick} title="Click to place curve control point" />
      </div>

      <div className="card">
        <div className="card-title">
          <span>Chroma Key & Vector Mask 抠像与遮罩</span>
          <label style={{ display: 'inline-flex', alignItems: 'center', gap: 4, fontSize: 10.5 }}>
            <input
              type="checkbox"
              checked={chromaKey.enabled}
              onChange={(e) => onPatch({ chromaKey: { ...chromaKey, enabled: e.target.checked } })}
            />
            Key 绿幕
          </label>
        </div>
        <div className="field-grid-2">
          <div className="field-row">
            <span className="card-sub">Key Color</span>
            <input
              type="color"
              value={chromaKey.keyColor}
              onChange={(e) => onPatch({ chromaKey: { ...chromaKey, keyColor: e.target.value } })}
              style={{ width: 28, height: 20, background: 'none', border: 'none' }}
            />
          </div>
          <div>
            <div className="field-row"><span className="card-sub">Spill 溢色抑制</span><span className="mono card-sub">{Math.round(chromaKey.spillSuppress * 100)}%</span></div>
            <input type="range" className="range-slider" min={0} max={1} step={0.02} value={chromaKey.spillSuppress} onChange={(e) => onPatch({ chromaKey: { ...chromaKey, spillSuppress: Number(e.target.value) } })} />
          </div>
        </div>
        <div className="field-grid-2">
          <select
            className="select-input"
            value={vectorMask.shape}
            onChange={(e) => onPatch({ vectorMask: { ...vectorMask, shape: e.target.value as 'none' | 'rect' | 'ellipse' } })}
          >
            <option value="none">Mask: None 无遮罩</option>
            <option value="rect">Mask: Rect 矩形</option>
            <option value="ellipse">Mask: Ellipse 椭圆</option>
          </select>
          <div className="field-row">
            <span className="card-sub">Feather {vectorMask.featherPx}px</span>
            <label style={{ fontSize: 10 }}>
              <input
                type="checkbox"
                checked={vectorMask.invert}
                onChange={(e) => onPatch({ vectorMask: { ...vectorMask, invert: e.target.checked } })}
              /> Inv
            </label>
          </div>
        </div>
      </div>

      <div className="card">
        <div className="card-title">
          <span>Live Video Scopes 实时示波器</span>
          <span className="mono card-sub">Skin Δ{scopes.skinDeviationDeg.toFixed(1)}°</span>
        </div>
        <div className="scope-bars">
          {[
            { label: 'LUMA', val: scopes.lumaMean, color: '#EEF2F8' },
            { label: 'R', val: scopes.rMean, color: '#F43F5E' },
            { label: 'G', val: scopes.gMean, color: '#22C55E' },
            { label: 'B', val: scopes.bMean, color: '#38BDF8' },
          ].map((b) => (
            <div key={b.label} className="scope-col">
              <div className="scope-fill" style={{ height: `${Math.round(b.val * 100)}%`, background: b.color }} />
              <span className="mono" style={{ fontSize: 9, color: 'var(--text-muted)' }}>{b.label}</span>
            </div>
          ))}
        </div>
        <div className="field-row mono card-sub">
          <span>Black Clip: {scopes.blackClipPct.toFixed(1)}%</span>
          <span>White Clip: {scopes.whiteClipPct.toFixed(1)}%</span>
        </div>
      </div>
    </>
  );
};
