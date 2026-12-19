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
  showMaster?: boolean;
  onChange: (next: [number, number, number]) => void;
}

function clampChannel(val: number, neutral: number): number {
  const lo = neutral === 0 ? -0.45 : 0.15;
  const hi = neutral === 0 ? 0.45 : 2.15;
  return Number(Math.max(lo, Math.min(hi, val)).toFixed(3));
}

function formatWheelNum(val: number, neutral: number): string {
  if (neutral === 0) {
    const rounded = Math.abs(val) < 0.004 ? 0 : val;
    return `${rounded >= 0 ? '+' : ''}${rounded.toFixed(2)}`;
  }
  return val.toFixed(2);
}

export const ColorWheel: React.FC<ColorWheelProps> = ({
  label,
  rgb,
  neutral,
  size = 86,
  showMaster = false,
  onChange,
}) => {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const draggingRef = useRef(false);
  const lumaDragRef = useRef<{ startX: number; startLuma: number; baseChroma: [number, number, number] } | null>(null);
  const channelDragRef = useRef<{ idx: 0 | 1 | 2; startX: number; startVal: number } | null>(null);
  const [lumaActive, setLumaActive] = useState(false);

  const baseLuma = (rgb[0] + rgb[1] + rgb[2]) / 3;
  const lumaSpan = neutral === 0 ? 0.35 : 0.65;
  const lumaNorm = Math.max(-1, Math.min(1, (baseLuma - neutral) / lumaSpan));
  const isModified =
    Math.abs(rgb[0] - neutral) > 0.004 ||
    Math.abs(rgb[1] - neutral) > 0.004 ||
    Math.abs(rgb[2] - neutral) > 0.004;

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

    // Color spectrum wheel
    for (let deg = 0; deg < 360; deg += 2) {
      const a0 = ((deg - 1) * Math.PI) / 180;
      const a1 = ((deg + 2) * Math.PI) / 180;
      ctx.beginPath();
      ctx.moveTo(cx, cy);
      ctx.arc(cx, cy, r, a0, a1);
      ctx.closePath();
      ctx.fillStyle = `hsl(${deg}, 70%, 45%)`;
      ctx.fill();
    }

    const grad = ctx.createRadialGradient(cx, cy, 1, cx, cy, r);
    grad.addColorStop(0, '#1A1A1E');
    grad.addColorStop(0.7, 'rgba(26, 26, 30, 0.82)');
    grad.addColorStop(0.92, 'rgba(26, 26, 30, 0.24)');
    grad.addColorStop(1, 'rgba(26, 26, 30, 0.08)');
    ctx.fillStyle = grad;
    ctx.beginPath();
    ctx.arc(cx, cy, r, 0, Math.PI * 2);
    ctx.fill();

    // Subtle machined rim ring
    ctx.beginPath();
    ctx.arc(cx, cy, r, 0, Math.PI * 2);
    ctx.strokeStyle = 'rgba(255, 255, 255, 0.14)';
    ctx.lineWidth = 1;
    ctx.stroke();

    // DaVinci Resolve precision crosshair + neutral inner ring
    ctx.strokeStyle = 'rgba(255,255,255,0.12)';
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
    ctx.strokeStyle = 'rgba(255, 255, 255, 0.48)';
    ctx.lineWidth = 1.1;
    ctx.beginPath();
    ctx.moveTo(cx, cy);
    ctx.lineTo(px, py);
    ctx.stroke();

    // Center dot
    ctx.fillStyle = 'rgba(255, 255, 255, 0.26)';
    ctx.beginPath();
    ctx.arc(cx, cy, 1.8, 0, Math.PI * 2);
    ctx.fill();

    // Active chroma puck
    ctx.fillStyle = '#141518';
    ctx.strokeStyle = isModified ? '#ff9364' : '#c8c8d2';
    ctx.lineWidth = 1.8;
    ctx.beginPath();
    ctx.arc(px, py, 4.4, 0, Math.PI * 2);
    ctx.fill();
    ctx.stroke();

    ctx.restore();
  }, [dx, dy, size, isModified]);

  const applyPointer = (e: React.PointerEvent<HTMLCanvasElement>) => {
    const rect = e.currentTarget.getBoundingClientRect();
    let nx = ((e.clientX - rect.left) / rect.width) * 2 - 1;
    let ny = ((e.clientY - rect.top) / rect.height) * 2 - 1;
    const len = Math.hypot(nx, ny);
    if (len > 1) {
      nx /= len;
      ny /= len;
    }
    // Zero-sum chromatic offsets preserve current Luma Master offset!
    const rOff = nx * 0.24 + ny * 0.12;
    const gOff = -ny * 0.24;
    const bOff = -nx * 0.24 + ny * 0.12;
    onChange([
      clampChannel(baseLuma + rOff, neutral),
      clampChannel(baseLuma + gOff, neutral),
      clampChannel(baseLuma + bOff, neutral),
    ]);
  };

  const handleLumaDown = (e: React.PointerEvent<HTMLDivElement>) => {
    e.currentTarget.setPointerCapture(e.pointerId);
    setLumaActive(true);
    lumaDragRef.current = {
      startX: e.clientX,
      startLuma: baseLuma,
      baseChroma: [rgb[0] - baseLuma, rgb[1] - baseLuma, rgb[2] - baseLuma],
    };
  };

  const handleLumaMove = (e: React.PointerEvent<HTMLDivElement>) => {
    const drag = lumaDragRef.current;
    if (!drag) return;
    const fine = e.shiftKey ? 0.25 : 1;
    const sensitivity = (lumaSpan / 72) * fine;
    const nextLuma = Math.max(
      neutral - lumaSpan,
      Math.min(neutral + lumaSpan, drag.startLuma + (e.clientX - drag.startX) * sensitivity),
    );
    onChange([
      clampChannel(nextLuma + drag.baseChroma[0], neutral),
      clampChannel(nextLuma + drag.baseChroma[1], neutral),
      clampChannel(nextLuma + drag.baseChroma[2], neutral),
    ]);
  };

  const handleLumaUp = (e: React.PointerEvent<HTMLDivElement>) => {
    if (!lumaDragRef.current) return;
    lumaDragRef.current = null;
    setLumaActive(false);
    if (e.currentTarget.hasPointerCapture(e.pointerId)) {
      e.currentTarget.releasePointerCapture(e.pointerId);
    }
  };

  const resetLumaOnly = () => {
    const chroma: [number, number, number] = [rgb[0] - baseLuma, rgb[1] - baseLuma, rgb[2] - baseLuma];
    onChange([
      clampChannel(neutral + chroma[0], neutral),
      clampChannel(neutral + chroma[1], neutral),
      clampChannel(neutral + chroma[2], neutral),
    ]);
  };

  const handleChannelDown = (idx: 0 | 1 | 2, e: React.PointerEvent<HTMLDivElement>) => {
    e.currentTarget.setPointerCapture(e.pointerId);
    channelDragRef.current = { idx, startX: e.clientX, startVal: rgb[idx] };
  };

  const handleChannelMove = (e: React.PointerEvent<HTMLDivElement>) => {
    const drag = channelDragRef.current;
    if (!drag) return;
    const fine = e.shiftKey ? 0.25 : 1;
    const nextVal = clampChannel(drag.startVal + (e.clientX - drag.startX) * 0.004 * fine, neutral);
    const next: [number, number, number] = [rgb[0], rgb[1], rgb[2]];
    next[drag.idx] = nextVal;
    onChange(next);
  };

  const handleChannelUp = (e: React.PointerEvent<HTMLDivElement>) => {
    if (!channelDragRef.current) return;
    channelDragRef.current = null;
    if (e.currentTarget.hasPointerCapture(e.pointerId)) {
      e.currentTarget.releasePointerCapture(e.pointerId);
    }
  };

  const fillLeftPct = lumaNorm >= 0 ? 50 : 50 + lumaNorm * 50;
  const fillWidthPct = Math.abs(lumaNorm) * 50;
  const thumbPct = 50 + lumaNorm * 46;

  return (
    <div className={`wheel-box ${showMaster ? 'with-master' : ''}`}>
      <div className="wheel-head">
        <span className="wheel-label">{label}</span>
        {showMaster && (
          <button
            type="button"
            className={`wheel-reset-btn ${isModified ? 'visible' : ''}`}
            title={`复位 ${label}`}
            onClick={() => onChange([neutral, neutral, neutral])}
            tabIndex={isModified ? 0 : -1}
          >
            ↺
          </button>
        )}
      </div>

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

      {showMaster && (
        <>
          {/* DaVinci Resolve-style Knurled Luma Master Wheel Row (Zero Label/Thumb Overlap) */}
          <div
            className={`wheel-luma-row ${lumaActive ? 'active' : ''}`}
            onPointerDown={handleLumaDown}
            onPointerMove={handleLumaMove}
            onPointerUp={handleLumaUp}
            onPointerCancel={handleLumaUp}
            onDoubleClick={resetLumaOnly}
            title={`Luma 主亮度 (${formatWheelNum(baseLuma, neutral)}) · 左右拖动微调 · Shift 精细 · 双击复位`}
          >
            <span className="wheel-luma-key mono">Y</span>
            <div className="wheel-luma-bar">
              <div className="wheel-luma-grooves" />
              <div className="wheel-luma-center-tick" />
              {fillWidthPct > 0.5 && (
                <div
                  className="wheel-luma-fill"
                  style={{ left: `${fillLeftPct}%`, width: `${fillWidthPct}%` }}
                />
              )}
              <div className="wheel-luma-thumb" style={{ left: `${thumbPct}%` }} />
            </div>
            <span className="wheel-luma-val mono">{formatWheelNum(baseLuma, neutral)}</span>
          </div>

          {/* Crisp R / G / B Numeric Micro-Readout */}
          <div className="wheel-rgb-row mono">
            {([
              { ch: 'R', idx: 0 as const, cls: 'r' },
              { ch: 'G', idx: 1 as const, cls: 'g' },
              { ch: 'B', idx: 2 as const, cls: 'b' },
            ]).map((item) => (
              <div
                key={item.ch}
                className={`wheel-rgb-cell ${item.cls}`}
                onPointerDown={(e) => handleChannelDown(item.idx, e)}
                onPointerMove={handleChannelMove}
                onPointerUp={handleChannelUp}
                onPointerCancel={handleChannelUp}
                onDoubleClick={() => {
                  const next: [number, number, number] = [rgb[0], rgb[1], rgb[2]];
                  next[item.idx] = neutral;
                  onChange(next);
                }}
                title={`${label} ${item.ch} 通道 · 左右拖动微调 · 双击复位`}
              >
                <span className={`wheel-rgb-key ${item.cls}`}>{item.ch}</span>
                <span className="wheel-rgb-val">{formatWheelNum(rgb[item.idx], neutral)}</span>
              </div>
            ))}
          </div>
        </>
      )}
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
    luma: '#E8EBF2',
    r: '#E55B5B',
    g: '#4BC98A',
    b: '#4CA6EE',
  };

  useEffect(() => {
    const canvas = curveRef.current;
    if (!canvas) return;
    const rect = canvas.getBoundingClientRect();
    const w = Math.max(220, Math.floor(rect.width || 274));
    const h = Math.max(104, Math.floor(rect.height || 116));
    const dpr = window.devicePixelRatio || 1;
    canvas.width = w * dpr;
    canvas.height = h * dpr;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;

    ctx.save();
    ctx.scale(dpr, dpr);
    ctx.fillStyle = '#141417';
    ctx.fillRect(0, 0, w, h);

    // Subtle 4x4 grid + neutral diagonal
    ctx.strokeStyle = 'rgba(255,255,255,0.055)';
    ctx.lineWidth = 1;
    for (let i = 1; i < 4; i++) {
      const gx = Math.round((w * i) / 4) + 0.5;
      const gy = Math.round((h * i) / 4) + 0.5;
      ctx.beginPath();
      ctx.moveTo(gx, 0);
      ctx.lineTo(gx, h);
      ctx.moveTo(0, gy);
      ctx.lineTo(w, gy);
      ctx.stroke();
    }
    ctx.strokeStyle = 'rgba(255,255,255,0.13)';
    ctx.setLineDash([3, 3]);
    ctx.beginPath();
    ctx.moveTo(0, h);
    ctx.lineTo(w, 0);
    ctx.stroke();
    ctx.setLineDash([]);

    const pts = [...state.curves[curveChannel]].sort((a, b) => a.x - b.x);
    ctx.strokeStyle = curveColors[curveChannel];
    ctx.lineWidth = 1.9;
    ctx.shadowColor = curveColors[curveChannel];
    ctx.shadowBlur = 5;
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
      ctx.fillStyle = '#141417';
      ctx.strokeStyle = curveColors[curveChannel];
      ctx.lineWidth = 1.7;
      ctx.beginPath();
      ctx.arc(p.x * w, (1 - p.y) * h, 3.8, 0, Math.PI * 2);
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
            <ColorWheel label="暗部" rgb={grade.lift} neutral={0} size={74} onChange={(lift) => onPatch({ grade: { ...grade, lift } }, 'clip:grade:lift')} />
            <ColorWheel label="中灰" rgb={grade.gamma} neutral={1} size={74} onChange={(gamma) => onPatch({ grade: { ...grade, gamma } }, 'clip:grade:gamma')} />
            <ColorWheel label="高光" rgb={grade.gain} neutral={1} size={74} onChange={(gain) => onPatch({ grade: { ...grade, gain } }, 'clip:grade:gain')} />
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
              { label: 'Y', val: scopes.lumaMean, color: '#DCE0E8' },
              { label: 'R', val: scopes.rMean, color: '#E55B5B' },
              { label: 'G', val: scopes.gMean, color: '#4BC98A' },
              { label: 'B', val: scopes.bMean, color: '#4CA6EE' },
            ].map((b) => (
              <div key={b.label} className="scope-col">
                <div className="scope-fill" style={{ height: `${Math.round(b.val * 100)}%`, background: b.color }} />
                <span className="mono" style={{ fontSize: 9, color: 'var(--text-muted)' }}>{b.label}</span>
              </div>
            ))}
          </div>
        </div>
        <div className="field-row mono card-sub">
          <span>暗部裁切 {scopes.blackClipPct.toFixed(1)}%</span>
          <span>高光裁切 {scopes.whiteClipPct.toFixed(1)}%</span>
        </div>
      </CollapsibleCard>
    </>
  );
};
