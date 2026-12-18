import React, { useEffect, useRef, useState } from 'react';
import type { CurveChannels, EditInspectorState } from '../ipc/types';
import { CollapsibleCard } from './CollapsibleCard';
import { ScrubNumber } from './ScrubNumber';

interface ColorAndEditInspectorProps {
  mode?: 'edit' | 'color';
  clipLabel: string | null;
  state: EditInspectorState;
  onPatch: (patch: Partial<EditInspectorState>, coalesceKey?: string) => void;
}

export interface ColorWheelProps {
  label: string;
  rgb: [number, number, number];
  neutral: number;
  size?: number;
  onChange: (next: [number, number, number]) => void;
}

export const ColorWheel: React.FC<ColorWheelProps> = ({ label, rgb, neutral, size = 86, onChange }) => {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const draggingRef = useRef(false);

  const dx = Math.max(-1, Math.min(1, (rgb[0] - rgb[2]) * 1.4));
  const dy = Math.max(-1, Math.min(1, ((rgb[0] + rgb[2]) * 0.5 - rgb[1]) * 1.4));

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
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

    for (let deg = 0; deg < 360; deg += 2) {
      const a0 = ((deg - 1) * Math.PI) / 180;
      const a1 = ((deg + 2) * Math.PI) / 180;
      ctx.beginPath();
      ctx.moveTo(cx, cy);
      ctx.arc(cx, cy, r, a0, a1);
      ctx.closePath();
      ctx.fillStyle = `hsl(${deg}, 72%, 46%)`;
      ctx.fill();
    }

    const grad = ctx.createRadialGradient(cx, cy, 1, cx, cy, r);
    grad.addColorStop(0, '#1B1B1E');
    grad.addColorStop(0.72, 'rgba(27, 27, 30, 0.8)');
    grad.addColorStop(1, 'rgba(27, 27, 30, 0.12)');
    ctx.fillStyle = grad;
    ctx.beginPath();
    ctx.arc(cx, cy, r, 0, Math.PI * 2);
    ctx.fill();

    // DaVinci Resolve precision crosshair + neutral inner ring
    ctx.strokeStyle = 'rgba(255,255,255,0.14)';
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(cx - r, cy);
    ctx.lineTo(cx + r, cy);
    ctx.moveTo(cx, cy - r);
    ctx.lineTo(cx, cy + r);
    ctx.stroke();

    ctx.beginPath();
    ctx.arc(cx, cy, r * 0.48, 0, Math.PI * 2);
    ctx.strokeStyle = 'rgba(255,255,255,0.08)';
    ctx.stroke();

    const px = cx + dx * (r - 7);
    const py = cy + dy * (r - 7);
    ctx.strokeStyle = 'rgba(255, 255, 255, 0.45)';
    ctx.beginPath();
    ctx.moveTo(cx, cy);
    ctx.lineTo(px, py);
    ctx.stroke();

    ctx.fillStyle = '#141518';
    ctx.strokeStyle = '#ff8a5b';
    ctx.lineWidth = 1.8;
    ctx.beginPath();
    ctx.arc(px, py, 4.4, 0, Math.PI * 2);
    ctx.fill();
    ctx.stroke();

    ctx.restore();
  }, [dx, dy, size]);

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
        style={{ width: size, height: size }}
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
        title="拖动调色 · 双击复位"
      />
      <span style={{ fontSize: 10.5, fontWeight: 500, color: 'var(--text-secondary)' }}>{label}</span>
    </div>
  );
};

export const ColorAndEditInspector: React.FC<ColorAndEditInspectorProps> = ({
  mode = 'edit',
  clipLabel,
  state,
  onPatch,
}) => {
  const [curveChannel, setCurveChannel] = useState<keyof CurveChannels>('luma');
  const curveRef = useRef<HTMLCanvasElement | null>(null);

  const curveColors: Record<keyof CurveChannels, string> = {
    luma: '#F1F4FA',
    r: '#F43F5E',
    g: '#34D399',
    b: '#38BDF8',
  };

  useEffect(() => {
    const canvas = curveRef.current;
    if (!canvas) return;
    const w = 310;
    const h = 126;
    const dpr = window.devicePixelRatio || 1;
    canvas.width = w * dpr;
    canvas.height = h * dpr;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;

    ctx.save();
    ctx.scale(dpr, dpr);
    ctx.fillStyle = '#0C0F17';
    ctx.fillRect(0, 0, w, h);

    // Subtle 4x4 grid + neutral diagonal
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
    ctx.shadowColor = curveColors[curveChannel];
    ctx.shadowBlur = 8;
    ctx.beginPath();
    pts.forEach((p, i) => {
      const px = p.x * w;
      const py = (1 - p.y) * h;
      if (i === 0) ctx.moveTo(px, py);
      else {
        const prev = pts[i - 1];
        const cpx = ((prev.x + p.x) * 0.5) * w;
        ctx.quadraticCurveTo(cpx, (1 - prev.y) * h, px, py);
      }
    });
    ctx.stroke();
    ctx.shadowBlur = 0;

    for (const p of pts) {
      ctx.fillStyle = '#0C0F17';
      ctx.strokeStyle = curveColors[curveChannel];
      ctx.lineWidth = 1.8;
      ctx.beginPath();
      ctx.arc(p.x * w, (1 - p.y) * h, 4.2, 0, Math.PI * 2);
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

  const resetCurveChannel = () => {
    onPatch({
      curves: {
        ...state.curves,
        [curveChannel]: [{ x: 0, y: 0 }, { x: 0.5, y: 0.5 }, { x: 1, y: 1 }],
      },
    });
  };

  const { transform, grade, chromaKey, vectorMask, scopes } = state;
  const maxHist = Math.max(1, ...scopes.histogramLuma);

  return (
    <>
      {mode === 'edit' && (
        <CollapsibleCard
          title="变换与变速"
          right={<span className="tag cyan">{clipLabel ?? '全局'}</span>}
        >
          <div className="field-grid-2">
            <ScrubNumber
              label="位置 X"
              value={transform.x}
              min={-960}
              max={960}
              step={1}
              unit="px"
              defaultValue={0}
              onChange={(x) => onPatch({ transform: { ...transform, x } }, 'clip:tf:x')}
            />
            <ScrubNumber
              label="位置 Y"
              value={transform.y}
              min={-540}
              max={540}
              step={1}
              unit="px"
              defaultValue={0}
              onChange={(y) => onPatch({ transform: { ...transform, y } }, 'clip:tf:y')}
            />
            <ScrubNumber
              label="缩放"
              value={transform.scale}
              min={0.1}
              max={4}
              step={0.02}
              precision={2}
              unit="×"
              defaultValue={1}
              onChange={(scale) => onPatch({ transform: { ...transform, scale } }, 'clip:tf:scale')}
            />
            <ScrubNumber
              label="旋转"
              value={transform.rotationDeg}
              min={-180}
              max={180}
              step={0.5}
              precision={1}
              unit="°"
              defaultValue={0}
              onChange={(rotationDeg) => onPatch({ transform: { ...transform, rotationDeg } }, 'clip:tf:rot')}
            />
            <ScrubNumber
              label="变速"
              value={transform.speed}
              min={0.25}
              max={4}
              step={0.05}
              precision={2}
              unit="×"
              defaultValue={1}
              onChange={(speed) => onPatch({ transform: { ...transform, speed } }, 'clip:tf:speed')}
            />
            <ScrubNumber
              label="裁剪"
              value={Math.round(transform.cropLeft * 100)}
              min={0}
              max={45}
              step={1}
              unit="%"
              defaultValue={0}
              onChange={(pct) => {
                const v = Number((pct / 100).toFixed(3));
                onPatch({ transform: { ...transform, cropLeft: v, cropRight: v } }, 'clip:tf:crop');
              }}
            />
          </div>
          <ScrubNumber
            label="不透明度"
            value={Math.round(transform.opacity * 100)}
            min={0}
            max={100}
            step={1}
            unit="%"
            defaultValue={100}
            onChange={(pct) => onPatch({ transform: { ...transform, opacity: Number((pct / 100).toFixed(2)) } }, 'clip:tf:opacity')}
          />
        </CollapsibleCard>
      )}

      {mode === 'edit' && (
        <CollapsibleCard
          title="三色轮调色"
          defaultOpen={false}
          right={
            <button
              type="button"
              className="tag"
              onClick={(e) => {
                e.stopPropagation();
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
                });
              }}
            >
              重置
            </button>
          }
        >
          <div className="wheels-row">
            <ColorWheel label="暗部" rgb={grade.lift} neutral={0} onChange={(lift) => onPatch({ grade: { ...grade, lift } }, 'clip:grade:lift')} />
            <ColorWheel label="中灰" rgb={grade.gamma} neutral={1} onChange={(gamma) => onPatch({ grade: { ...grade, gamma } }, 'clip:grade:gamma')} />
            <ColorWheel label="高光" rgb={grade.gain} neutral={1} onChange={(gain) => onPatch({ grade: { ...grade, gain } }, 'clip:grade:gain')} />
          </div>
          <div className="field-grid-2">
            <ScrubNumber label="对比度" value={grade.contrast} min={0.5} max={1.8} step={0.02} precision={2} defaultValue={1} onChange={(contrast) => onPatch({ grade: { ...grade, contrast } }, 'clip:grade:contrast')} />
            <ScrubNumber label="饱和度" value={grade.saturation} min={0} max={2} step={0.02} precision={2} defaultValue={1} onChange={(saturation) => onPatch({ grade: { ...grade, saturation } }, 'clip:grade:sat')} />
            <ScrubNumber label="色温" value={grade.temperature} min={-1} max={1} step={0.02} precision={2} defaultValue={0} onChange={(temperature) => onPatch({ grade: { ...grade, temperature } }, 'clip:grade:temp')} />
            <ScrubNumber label="色调" value={grade.tint} min={-1} max={1} step={0.02} precision={2} defaultValue={0} onChange={(tint) => onPatch({ grade: { ...grade, tint } }, 'clip:grade:tint')} />
          </div>
        </CollapsibleCard>
      )}

      <CollapsibleCard
        title="色调曲线"
        defaultOpen={mode === 'color'}
        right={
          <div style={{ display: 'flex', gap: 3 }} onClick={(e) => e.stopPropagation()}>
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
        }
      >
        <canvas
          ref={curveRef}
          className="curve-canvas"
          onClick={handleCurveClick}
          onDoubleClick={resetCurveChannel}
          title="单击添加控制点 · 双击重置当前通道"
        />
      </CollapsibleCard>

      <CollapsibleCard
        title="绿幕抠像与矢量遮罩"
        defaultOpen={mode === 'color'}
        right={
          <label
            style={{ display: 'inline-flex', alignItems: 'center', gap: 5, fontSize: 10.5, cursor: 'pointer' }}
            onClick={(e) => e.stopPropagation()}
          >
            <input
              type="checkbox"
              checked={chromaKey.enabled}
              onChange={(e) => onPatch({ chromaKey: { ...chromaKey, enabled: e.target.checked } })}
            />
            启用抠像
          </label>
        }
      >
        <div className="field-row">
          <span className="field-label">抠像背景色</span>
          <input
            type="color"
            className="color-swatch-btn"
            value={chromaKey.keyColor}
            onChange={(e) => onPatch({ chromaKey: { ...chromaKey, keyColor: e.target.value } }, 'clip:key:color')}
          />
        </div>
        <div className="field-grid-2">
          <ScrubNumber
            label="容差"
            value={Math.round(chromaKey.similarity * 100)}
            min={0}
            max={100}
            step={1}
            unit="%"
            defaultValue={32}
            onChange={(v) => onPatch({ chromaKey: { ...chromaKey, similarity: Number((v / 100).toFixed(2)) } }, 'clip:key:sim')}
          />
          <ScrubNumber
            label="溢色抑制"
            value={Math.round(chromaKey.spillSuppress * 100)}
            min={0}
            max={100}
            step={1}
            unit="%"
            defaultValue={60}
            onChange={(v) => onPatch({ chromaKey: { ...chromaKey, spillSuppress: Number((v / 100).toFixed(2)) } }, 'clip:key:spill')}
          />
        </div>
        <div className="field-grid-2">
          <select
            className="select-input"
            value={vectorMask.shape}
            onChange={(e) => onPatch({ vectorMask: { ...vectorMask, shape: e.target.value as 'none' | 'rect' | 'ellipse' } })}
          >
            <option value="none">无遮罩</option>
            <option value="rect">矩形遮罩</option>
            <option value="ellipse">椭圆遮罩</option>
          </select>
          <ScrubNumber
            label="羽化"
            value={vectorMask.featherPx}
            min={0}
            max={120}
            step={1}
            unit="px"
            defaultValue={18}
            onChange={(featherPx) => onPatch({ vectorMask: { ...vectorMask, featherPx } }, 'clip:mask:feather')}
          />
        </div>
        <label className="field-row" style={{ cursor: 'pointer' }}>
          <span className="card-sub">反转矢量遮罩</span>
          <input
            type="checkbox"
            checked={vectorMask.invert}
            onChange={(e) => onPatch({ vectorMask: { ...vectorMask, invert: e.target.checked } })}
          />
        </label>
      </CollapsibleCard>

      <CollapsibleCard
        title="实时视频示波器"
        defaultOpen={mode === 'color'}
        right={<span className="mono card-sub">肤色偏移 {scopes.skinDeviationDeg.toFixed(1)}°</span>}
      >
        <div className="scope-grid">
          <div className="scope-hist" title="亮度直方图">
            {scopes.histogramLuma.map((v, i) => (
              <div
                key={i}
                className="scope-hist-bar"
                style={{ height: `${Math.max(5, Math.round((v / maxHist) * 100))}%` }}
              />
            ))}
          </div>
          <div className="scope-bars" title="RGB 与亮度分量">
            {[
              { label: 'Y', val: scopes.lumaMean, color: '#EEF2F8' },
              { label: 'R', val: scopes.rMean, color: '#F43F5E' },
              { label: 'G', val: scopes.gMean, color: '#34D399' },
              { label: 'B', val: scopes.bMean, color: '#38BDF8' },
            ].map((b) => (
              <div key={b.label} className="scope-col">
                <div className="scope-fill" style={{ height: `${Math.round(b.val * 100)}%`, background: b.color }} />
                <span className="mono" style={{ fontSize: 9, color: 'var(--text-muted)' }}>{b.label}</span>
              </div>
            ))}
          </div>
        </div>
        <div className="field-row mono card-sub">
          <span>暗部裁切: {scopes.blackClipPct.toFixed(1)}%</span>
          <span>高光裁切: {scopes.whiteClipPct.toFixed(1)}%</span>
        </div>
      </CollapsibleCard>
    </>
  );
};
