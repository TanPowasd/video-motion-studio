import React, { useEffect, useMemo, useRef, useState } from 'react';
import type {
  AeLayerItem,
  EditInspectorState,
  KeyframeItem,
  NleOp,
  StudioState,
} from '../ipc/types';
import { ScrubNumber } from './ScrubNumber';
import { LoopIcon, PauseIcon, PlayIcon, StepBackIcon, StepFwdIcon } from './Icons';

interface AeWorkspaceDeckProps {
  state: StudioState;
  selectedAeLayerId: string | null;
  onSelectAeLayer: (layerId: string | null) => void;
  onPlayToggle: () => void;
  onLoopToggle: () => void;
  onStep: (delta: number) => void;
  onSeek: (frame: number) => void;
  onNleOp: (op: NleOp) => void;
  onEditPatch: (patch: Partial<EditInspectorState>) => void;
}

const CLIP_CHANNELS: Array<{
  key: string;
  label: string;
  min: number;
  max: number;
  step: number;
  precision: number;
  unit?: string;
}> = [
  { key: 'x', label: '位置 X', min: -960, max: 960, step: 1, precision: 0, unit: 'px' },
  { key: 'y', label: '位置 Y', min: -540, max: 540, step: 1, precision: 0, unit: 'px' },
  { key: 'scale', label: '缩放', min: 0.1, max: 4.0, step: 0.02, precision: 2, unit: '×' },
  { key: 'rotationDeg', label: '旋转', min: -360, max: 360, step: 1, precision: 1, unit: '°' },
  { key: 'opacity', label: '不透明度', min: 0, max: 1, step: 0.02, precision: 2 },
];

const LAYER_CHANNELS: Array<{
  key: string;
  label: string;
  min: number;
  max: number;
  step: number;
  precision: number;
  unit?: string;
}> = [
  { key: 'x', label: '位置 X', min: -400, max: 2200, step: 2, precision: 0, unit: 'px' },
  { key: 'y', label: '位置 Y', min: -400, max: 1400, step: 2, precision: 0, unit: 'px' },
  { key: 'width', label: '宽度 / 尺寸', min: 20, max: 2200, step: 4, precision: 0, unit: 'px' },
  { key: 'rotationDeg', label: '旋转', min: -360, max: 360, step: 1, precision: 1, unit: '°' },
];

const EASING_OPTS: Array<{ id: string; label: string }> = [
  { id: 'linear', label: '线性' },
  { id: 'ease_in_out', label: '缓入缓出 F9' },
  { id: 'ease_out', label: '指数缓出' },
  { id: 'ease_in', label: '指数缓入' },
  { id: 'back_out', label: '弹性过冲' },
  { id: 'hold', label: '定格 Hold' },
];

function sampleEase(easing: string, u: number): number {
  const t = Math.max(0, Math.min(1, u));
  switch (easing) {
    case 'hold':
      return 0;
    case 'ease_in_out':
      return t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2;
    case 'ease_out':
      return t >= 1 ? 1 : 1 - Math.pow(2, -10 * t);
    case 'ease_in':
      return t <= 0 ? 0 : Math.pow(2, 10 * t - 10);
    case 'back_out': {
      const c1 = 1.70158;
      const c3 = c1 + 1;
      return 1 + c3 * Math.pow(t - 1, 3) + c1 * Math.pow(t - 1, 2);
    }
    default:
      return t;
  }
}

function evalCurve(keys: KeyframeItem[], t: number, fallback: number): number {
  if (keys.length === 0) return fallback;
  const sorted = [...keys].sort((a, b) => a.timeSec - b.timeSec);
  if (t <= sorted[0].timeSec) return sorted[0].value;
  const last = sorted[sorted.length - 1];
  if (t >= last.timeSec) return last.value;
  for (let i = 0; i < sorted.length - 1; i++) {
    const a = sorted[i];
    const b = sorted[i + 1];
    if (t >= a.timeSec && t <= b.timeSec) {
      const span = Math.max(1e-5, b.timeSec - a.timeSec);
      const u = (t - a.timeSec) / span;
      return a.value + (b.value - a.value) * sampleEase(a.easing, u);
    }
  }
  return last.value;
}

function formatTc(seconds: number, fps: number): string {
  const safeFps = Math.max(1, Math.round(fps));
  const totalFrames = Math.max(0, Math.round(seconds * safeFps));
  const ff = totalFrames % safeFps;
  const totalSec = Math.floor(totalFrames / safeFps);
  const ss = totalSec % 60;
  const mm = Math.floor(totalSec / 60) % 60;
  const hh = Math.floor(totalSec / 3600);
  return `${String(hh).padStart(2, '0')}:${String(mm).padStart(2, '0')}:${String(ss).padStart(2, '0')}:${String(ff).padStart(2, '0')}`;
}

export const AeWorkspaceDeck: React.FC<AeWorkspaceDeckProps> = ({
  state,
  selectedAeLayerId,
  onSelectAeLayer,
  onPlayToggle,
  onLoopToggle,
  onStep,
  onSeek,
  onNleOp,
  onEditPatch,
}) => {
  const [viewMode, setViewMode] = useState<'graph' | 'dopesheet'>('graph');
  const [activeChannel, setActiveChannel] = useState<string>('scale');
  const [selectedKfIdx, setSelectedKfIdx] = useState<number>(0);
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const dragKfRef = useRef<number | null>(null);

  const aeLayers = state.editInspector.aeLayers ?? [];
  const selectedLayer: AeLayerItem | null = useMemo(
    () => aeLayers.find((l) => l.id === selectedAeLayerId) ?? null,
    [aeLayers, selectedAeLayerId],
  );
  const selectedClip =
    state.timeline.clips.find((c) => c.id === state.timeline.selectedClipId && c.trackId !== 'AE1') ??
    state.timeline.clips.find((c) => c.trackId.startsWith('V')) ??
    null;

  const isLayerTarget = selectedLayer !== null;
  const channels = useMemo(() => {
    if (!isLayerTarget) return CLIP_CHANNELS;
    if (selectedLayer.kind === 'text') {
      return LAYER_CHANNELS.filter((c) => c.key !== 'width');
    }
    return LAYER_CHANNELS;
  }, [isLayerTarget, selectedLayer]);

  const effectiveChannel = channels.some((c) => c.key === activeChannel)
    ? activeChannel
    : channels[0].key;
  const channelDef = channels.find((c) => c.key === effectiveChannel) ?? channels[0];

  const targetStart = isLayerTarget
    ? selectedLayer.startSec
    : (state.editInspector.clipStartSec ?? selectedClip?.startSec ?? 0);
  const targetDuration = Math.max(
    0.5,
    isLayerTarget
      ? selectedLayer.endSec - selectedLayer.startSec
      : (state.editInspector.clipDurationSec || selectedClip?.durationSec || state.project.durationSec || 4),
  );
  const localTime = Math.max(0, Math.min(targetDuration, state.transport.seconds - targetStart));

  const keyframesMap: Record<string, KeyframeItem[]> = isLayerTarget
    ? (selectedLayer.keyframes ?? {})
    : (state.editInspector.keyframes ?? {});

  // When switching target layer/clip, auto-pick the first channel that has keyframes so the Graph Editor lights up!
  useEffect(() => {
    const firstKeyed = channels.find((c) => (keyframesMap[c.key]?.length ?? 0) > 0);
    if (firstKeyed && (keyframesMap[effectiveChannel]?.length ?? 0) === 0) {
      setActiveChannel(firstKeyed.key);
    }
  }, [selectedAeLayerId, selectedClip?.id]);

  const currentKeys = useMemo(
    () => [...(keyframesMap[effectiveChannel] ?? [])].sort((a, b) => a.timeSec - b.timeSec),
    [keyframesMap, effectiveChannel],
  );

  const getChannelValue = (ch: string): number => {
    if (isLayerTarget && selectedLayer) {
      if (ch === 'x') return selectedLayer.x;
      if (ch === 'y') return selectedLayer.y;
      if (ch === 'width') return selectedLayer.width;
      if (ch === 'rotationDeg') return selectedLayer.rotationDeg;
      return 0;
    }
    const tf = state.editInspector.transform;
    if (ch === 'x') return tf.x;
    if (ch === 'y') return tf.y;
    if (ch === 'scale') return tf.scale;
    if (ch === 'rotationDeg') return tf.rotationDeg;
    if (ch === 'opacity') return tf.opacity;
    return 0;
  };

  const setChannelValue = (ch: string, val: number) => {
    if (isLayerTarget && selectedLayer) {
      onNleOp({
        op: 'update_ae_layer',
        layerId: selectedLayer.id,
        patch: { [ch]: val },
        timeSec: state.transport.seconds,
      });
    } else if (selectedClip) {
      onEditPatch({
        transform: { ...state.editInspector.transform, [ch]: val },
      });
    }
  };

  const upsertKeyframe = (ch: string, tLocal: number, value: number, easing = 'ease_in_out') => {
    if (isLayerTarget && selectedLayer) {
      onNleOp({
        op: 'set_ae_layer_keyframe',
        layerId: selectedLayer.id,
        channel: ch,
        timeSec: Number(tLocal.toFixed(3)),
        value: Number(value.toFixed(3)),
        easing,
      });
    } else if (selectedClip) {
      onNleOp({
        op: 'set_keyframe',
        clipId: selectedClip.id,
        channel: ch,
        timeSec: Number(tLocal.toFixed(3)),
        value: Number(value.toFixed(3)),
        easing,
      });
    }
  };

  const deleteKeyframe = (ch: string, tLocal: number) => {
    if (isLayerTarget && selectedLayer) {
      onNleOp({ op: 'delete_ae_layer_keyframe', layerId: selectedLayer.id, channel: ch, timeSec: tLocal });
    } else if (selectedClip) {
      onNleOp({ op: 'delete_keyframe', clipId: selectedClip.id, channel: ch, timeSec: tLocal });
    }
  };

  const toggleKeyframeAtPlayhead = (ch: string) => {
    const chKeys = keyframesMap[ch] ?? [];
    const hit = chKeys.find((k) => Math.abs(k.timeSec - localTime) <= 0.04);
    if (hit) {
      deleteKeyframe(ch, hit.timeSec);
    } else {
      upsertKeyframe(ch, localTime, getChannelValue(ch), 'ease_in_out');
    }
  };

  const jumpKeyframe = (ch: string, dir: -1 | 1) => {
    const chKeys = [...(keyframesMap[ch] ?? [])].sort((a, b) => a.timeSec - b.timeSec);
    if (chKeys.length === 0) return;
    const found =
      dir < 0
        ? [...chKeys].reverse().find((k) => k.timeSec < localTime - 0.03)
        : chKeys.find((k) => k.timeSec > localTime + 0.03);
    if (found) {
      const targetFrame = Math.round((targetStart + found.timeSec) * state.transport.fps);
      onSeek(Math.max(0, Math.min(state.transport.totalFrames - 1, targetFrame)));
    }
  };

  const graphRange = useMemo(() => {
    const vals = currentKeys.map((k) => k.value);
    const curVal = getChannelValue(effectiveChannel);
    const all = vals.length > 0 ? vals : [curVal];
    let lo = Math.min(...all);
    let hi = Math.max(...all);
    const pad = Math.max(
      effectiveChannel === 'opacity' ? 0.2 : effectiveChannel === 'scale' ? 0.35 : 80,
      (hi - lo) * 0.28,
    );
    lo = Math.max(channelDef.min, lo - pad);
    hi = Math.min(channelDef.max, hi + pad);
    if (hi - lo < 0.05) {
      lo -= 0.5;
      hi += 0.5;
    }
    return { lo, hi };
  }, [currentKeys, effectiveChannel, channelDef, state.editInspector.transform, selectedLayer]);

  // Draw the AE Bezier / Easing Graph Editor canvas
  useEffect(() => {
    if (viewMode !== 'graph') return;
    const canvas = canvasRef.current;
    if (!canvas) return;
    const rect = canvas.getBoundingClientRect();
    const w = Math.max(240, Math.floor(rect.width));
    const h = Math.max(120, Math.floor(rect.height));
    const dpr = window.devicePixelRatio || 1;
    canvas.width = w * dpr;
    canvas.height = h * dpr;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;

    ctx.save();
    ctx.scale(dpr, dpr);
    ctx.fillStyle = '#141416';
    ctx.fillRect(0, 0, w, h);

    const padL = 44;
    const padR = 16;
    const padT = 18;
    const padB = 22;
    const plotW = Math.max(40, w - padL - padR);
    const plotH = Math.max(40, h - padT - padB);
    const tToX = (t: number) => padL + (t / targetDuration) * plotW;
    const vToY = (v: number) =>
      padT + (1 - (v - graphRange.lo) / (graphRange.hi - graphRange.lo)) * plotH;

    // Subtle monochrome grid
    ctx.strokeStyle = 'rgba(255,255,255,0.05)';
    ctx.lineWidth = 1;
    ctx.font = '10px "JetBrains Mono", monospace';
    ctx.fillStyle = '#686872';
    for (let i = 0; i <= 4; i++) {
      const y = padT + (plotH * i) / 4;
      ctx.beginPath();
      ctx.moveTo(padL, y);
      ctx.lineTo(padL + plotW, y);
      ctx.stroke();
      const v = graphRange.hi - ((graphRange.hi - graphRange.lo) * i) / 4;
      ctx.fillText(v.toFixed(channelDef.precision), 4, y + 3);
    }
    const cols = 6;
    for (let i = 0; i <= cols; i++) {
      const x = padL + (plotW * i) / cols;
      ctx.beginPath();
      ctx.moveTo(x, padT);
      ctx.lineTo(x, padT + plotH);
      ctx.stroke();
      const t = (targetDuration * i) / cols;
      ctx.fillText(`${t.toFixed(1)}s`, x - 10, h - 6);
    }

    // Interpolated easing curve
    const fallbackVal = getChannelValue(effectiveChannel);
    ctx.strokeStyle = currentKeys.length > 0 ? '#7ab2e6' : '#585862';
    ctx.lineWidth = 2;
    ctx.beginPath();
    const samples = 140;
    for (let i = 0; i <= samples; i++) {
      const t = (targetDuration * i) / samples;
      const v = evalCurve(currentKeys, t, fallbackVal);
      const px = tToX(t);
      const py = vToY(v);
      if (i === 0) ctx.moveTo(px, py);
      else ctx.lineTo(px, py);
    }
    ctx.stroke();

    // Playhead vertical hairline
    const phX = tToX(localTime);
    ctx.strokeStyle = '#dcdce2';
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(phX, 0);
    ctx.lineTo(phX, h - padB);
    ctx.stroke();

    // Diamond keyframes
    currentKeys.forEach((k, idx) => {
      const kx = tToX(k.timeSec);
      const ky = vToY(k.value);
      const active = idx === selectedKfIdx;
      ctx.save();
      ctx.translate(kx, ky);
      ctx.rotate(Math.PI / 4);
      ctx.fillStyle = active ? '#ffffff' : '#7ab2e6';
      ctx.strokeStyle = '#111114';
      ctx.lineWidth = 1.5;
      const r = active ? 5.2 : 4.2;
      ctx.fillRect(-r, -r, r * 2, r * 2);
      ctx.strokeRect(-r, -r, r * 2, r * 2);
      ctx.restore();
    });

    ctx.restore();
  }, [viewMode, currentKeys, localTime, targetDuration, graphRange, effectiveChannel, selectedKfIdx, channelDef]);

  const mapCanvasEvent = (e: React.MouseEvent<HTMLCanvasElement>) => {
    const rect = e.currentTarget.getBoundingClientRect();
    const padL = 44;
    const padR = 16;
    const padT = 18;
    const padB = 22;
    const plotW = Math.max(40, rect.width - padL - padR);
    const plotH = Math.max(40, rect.height - padT - padB);
    const x = e.clientX - rect.left;
    const y = e.clientY - rect.top;
    const t = Math.max(0, Math.min(targetDuration, ((x - padL) / plotW) * targetDuration));
    const v = Math.max(
      channelDef.min,
      Math.min(
        channelDef.max,
        graphRange.hi - ((y - padT) / plotH) * (graphRange.hi - graphRange.lo),
      ),
    );
    return { x, y, t, v, padL, padT, plotW, plotH };
  };

  const handleGraphDown = (e: React.PointerEvent<HTMLCanvasElement>) => {
    const { x, y, t, padL, padT, plotW, plotH } = mapCanvasEvent(e);
    const hitIdx = currentKeys.findIndex((k) => {
      const kx = padL + (k.timeSec / targetDuration) * plotW;
      const ky = padT + (1 - (k.value - graphRange.lo) / (graphRange.hi - graphRange.lo)) * plotH;
      return Math.hypot(x - kx, y - ky) <= 12;
    });
    if (hitIdx >= 0) {
      setSelectedKfIdx(hitIdx);
      dragKfRef.current = hitIdx;
      e.currentTarget.setPointerCapture(e.pointerId);
    } else {
      const targetFrame = Math.round((targetStart + t) * state.transport.fps);
      onSeek(Math.max(0, Math.min(state.transport.totalFrames - 1, targetFrame)));
    }
  };

  const handleGraphUp = (e: React.PointerEvent<HTMLCanvasElement>) => {
    if (dragKfRef.current === null) return;
    const idx = dragKfRef.current;
    dragKfRef.current = null;
    const kf = currentKeys[idx];
    if (!kf) return;
    const { v } = mapCanvasEvent(e);
    upsertKeyframe(effectiveChannel, kf.timeSec, v, kf.easing);
  };

  const handleGraphDoubleClick = (e: React.MouseEvent<HTMLCanvasElement>) => {
    const { t, v } = mapCanvasEvent(e);
    upsertKeyframe(effectiveChannel, t, v, 'ease_in_out');
  };

  const activeKf = currentKeys[selectedKfIdx] ?? currentKeys[0] ?? null;

  return (
    <section className="studio-bottom" aria-label="AE 动效合成与关键帧曲线">
      {/* 32px Quiet Monochrome Spine Bar matching DaVinci Resolve 20 */}
      <div className="bottom-toolbar">
        <div className="dr-spine-left">
          <button
            type="button"
            className="resolve-tl-tool active-soft"
            onClick={() =>
              onNleOp({
                op: 'add_ae_layer',
                kind: 'text',
                text: 'AE 动态标题',
                startSec: state.transport.seconds,
                durationSec: 4.0,
              })
            }
          >
            + 文字层
          </button>
          <button
            type="button"
            className="resolve-tl-tool"
            onClick={() =>
              onNleOp({
                op: 'add_ae_layer',
                kind: 'shape',
                shape: 'ring',
                startSec: state.transport.seconds,
                durationSec: 4.0,
              })
            }
          >
            + 形状层
          </button>
          <button
            type="button"
            className="resolve-tl-tool"
            onClick={() =>
              onNleOp({
                op: 'add_ae_layer',
                kind: 'glass',
                startSec: state.transport.seconds,
                durationSec: 4.0,
              })
            }
          >
            + 毛玻璃
          </button>
          <button
            type="button"
            className="resolve-tl-tool"
            onClick={() =>
              onNleOp({
                op: 'add_adjustment',
                label: 'AE 调整层',
                startSec: state.transport.seconds,
                durationSec: 4.0,
              })
            }
          >
            + 调整层
          </button>
        </div>

        <div className="dr-spine-center">
          <button type="button" className="icon-btn" onClick={() => onSeek(0)} title="跳到开头">
            <StepBackIcon size={12} />
          </button>
          <button type="button" className="icon-btn" onClick={() => onStep(-1)} title="上一帧">
            <StepBackIcon size={10} />
          </button>
          <button
            type="button"
            className={`icon-btn ${state.transport.playing ? 'active' : ''}`}
            onClick={onPlayToggle}
            title="播放 / 暂停 (Space)"
          >
            {state.transport.playing ? <PauseIcon size={12} /> : <PlayIcon size={12} />}
          </button>
          <button type="button" className="icon-btn" onClick={() => onStep(1)} title="下一帧">
            <StepFwdIcon size={10} />
          </button>
          <button
            type="button"
            className={`icon-btn ${state.transport.loop ? 'active' : ''}`}
            onClick={onLoopToggle}
            title="循环播放"
          >
            <LoopIcon size={12} />
          </button>
        </div>

        <div className="dr-spine-right">
          <div className="seg-group">
            <button
              type="button"
              className={`seg-btn ${viewMode === 'graph' ? 'active' : ''}`}
              onClick={() => setViewMode('graph')}
            >
              曲线图
            </button>
            <button
              type="button"
              className={`seg-btn ${viewMode === 'dopesheet' ? 'active' : ''}`}
              onClick={() => setViewMode('dopesheet')}
            >
              关键帧轨
            </button>
          </div>
          <span className="dr-spine-tc">{formatTc(state.transport.seconds, state.transport.fps)}</span>
        </div>
      </div>

      {/* AE Composition Split: Left Layer & Keyframe Properties | Right Graph Editor / Dopesheet */}
      <div className="ae-deck-body">
        {/* Left: AE Layer Stack + Stopwatch Transform Properties */}
        <div className="ae-layer-panel">
          <div className="ae-sub-title">
            <span>合成层栈</span>
            <span className="mono">{aeLayers.length + (selectedClip ? 1 : 0)} 层</span>
          </div>
          <div className="ae-layer-list">
            {aeLayers.map((layer) => (
              <div
                key={layer.id}
                className={`ae-layer-row ${selectedAeLayerId === layer.id ? 'selected' : ''}`}
                onClick={() => onSelectAeLayer(layer.id)}
              >
                <button
                  type="button"
                  className={`ae-eye-btn ${layer.enabled ? 'on' : ''}`}
                  title="显示 / 隐藏图层"
                  onClick={(e) => {
                    e.stopPropagation();
                    onNleOp({
                      op: 'update_ae_layer',
                      layerId: layer.id,
                      patch: { enabled: !layer.enabled },
                    });
                  }}
                >
                  ●
                </button>
                <span className={`resolve-track-badge ${layer.kind === 'glass' ? 'audio' : 'fx'}`}>
                  {layer.kind === 'text' ? 'T' : layer.kind === 'glass' ? 'G' : '◇'}
                </span>
                <span className="ae-layer-name">{layer.name}</span>
                <select
                  className="ae-mini-select"
                  value={layer.blend}
                  onClick={(e) => e.stopPropagation()}
                  onChange={(e) =>
                    onNleOp({
                      op: 'update_ae_layer',
                      layerId: layer.id,
                      patch: { blend: e.target.value },
                    })
                  }
                  title="混合模式"
                >
                  <option value="alpha">正常</option>
                  <option value="additive">线性减淡</option>
                  <option value="screen">滤色</option>
                  <option value="multiply">正片叠底</option>
                  <option value="difference">差值</option>
                </select>
                <button
                  type="button"
                  className="ae-del-btn"
                  title="删除图层"
                  onClick={(e) => {
                    e.stopPropagation();
                    onNleOp({ op: 'delete_ae_layer', layerId: layer.id });
                    if (selectedAeLayerId === layer.id) onSelectAeLayer(null);
                  }}
                >
                  ×
                </button>
              </div>
            ))}

            {selectedClip && (
              <div
                className={`ae-layer-row ${selectedAeLayerId === null ? 'selected' : ''}`}
                onClick={() => onSelectAeLayer(null)}
              >
                <span className="ae-eye-btn on">●</span>
                <span className="resolve-track-badge">V1</span>
                <span className="ae-layer-name">{selectedClip.label}</span>
                <select
                  className="ae-mini-select"
                  value={state.editInspector.blendMode ?? 'alpha'}
                  onClick={(e) => e.stopPropagation()}
                  onChange={(e) =>
                    onNleOp({ op: 'set_clip_blend', clipId: selectedClip.id, blend: e.target.value })
                  }
                  title="混合模式"
                >
                  <option value="alpha">正常</option>
                  <option value="additive">线性减淡</option>
                  <option value="screen">滤色</option>
                  <option value="multiply">正片叠底</option>
                  <option value="difference">差值</option>
                </select>
              </div>
            )}

            {aeLayers.length === 0 && !selectedClip && (
              <div className="ae-empty-hint">点击上方「+ 文字层」「+ 形状层」或「+ 毛玻璃」创建无代码动效层</div>
            )}
          </div>

          {/* Stopwatch Keyframe Properties */}
          <div className="ae-sub-title" style={{ marginTop: 4 }}>
            <span>变换关键帧</span>
            <span className="mono">{localTime.toFixed(2)}s</span>
          </div>
          <div className="ae-prop-rows">
            {channels.map((ch) => {
              const chKeys = keyframesMap[ch.key] ?? [];
              const atKey = chKeys.some((k) => Math.abs(k.timeSec - localTime) <= 0.04);
              const hasAny = chKeys.length > 0;
              return (
                <div
                  key={ch.key}
                  className={`ae-kf-row ${effectiveChannel === ch.key ? 'active' : ''}`}
                  onClick={() => setActiveChannel(ch.key)}
                >
                  <button
                    type="button"
                    className={`ae-kf-diamond ${atKey ? 'on' : hasAny ? 'armed' : ''}`}
                    title="在当前时间添加 / 删除关键帧"
                    onClick={(e) => {
                      e.stopPropagation();
                      toggleKeyframeAtPlayhead(ch.key);
                    }}
                  >
                    ◆
                  </button>
                  <button
                    type="button"
                    className="ae-kf-nav"
                    title="上一关键帧"
                    onClick={(e) => {
                      e.stopPropagation();
                      jumpKeyframe(ch.key, -1);
                    }}
                  >
                    ‹
                  </button>
                  <button
                    type="button"
                    className="ae-kf-nav"
                    title="下一关键帧"
                    onClick={(e) => {
                      e.stopPropagation();
                      jumpKeyframe(ch.key, 1);
                    }}
                  >
                    ›
                  </button>
                  <div style={{ flex: 1, minWidth: 0 }}>
                    <ScrubNumber
                      label={ch.label}
                      value={getChannelValue(ch.key)}
                      min={ch.min}
                      max={ch.max}
                      step={ch.step}
                      precision={ch.precision}
                      unit={ch.unit}
                      onChange={(v) => setChannelValue(ch.key, v)}
                    />
                  </div>
                </div>
              );
            })}
          </div>

          {/* One-click AE Motion Presets */}
          <div className="ae-preset-bar">
            {isLayerTarget && selectedLayer ? (
              <>
                <button type="button" className="resolve-tl-tool" onClick={() => onNleOp({ op: 'apply_ae_layer_preset', layerId: selectedLayer.id, preset: 'slide_up' })}>上滑入场</button>
                <button type="button" className="resolve-tl-tool" onClick={() => onNleOp({ op: 'apply_ae_layer_preset', layerId: selectedLayer.id, preset: 'pop_scale' })}>弹性缩放</button>
                <button type="button" className="resolve-tl-tool" onClick={() => onNleOp({ op: 'apply_ae_layer_preset', layerId: selectedLayer.id, preset: 'spin' })}>旋转</button>
                <button type="button" className="resolve-tl-tool" onClick={() => onNleOp({ op: 'apply_ae_layer_preset', layerId: selectedLayer.id, preset: 'beat_pulse' })}>节拍律动</button>
                <button type="button" className="resolve-tl-tool" onClick={() => onNleOp({ op: 'apply_ae_layer_preset', layerId: selectedLayer.id, preset: 'reset' })}>重置</button>
              </>
            ) : selectedClip ? (
              <>
                <button type="button" className="resolve-tl-tool" onClick={() => onNleOp({ op: 'apply_motion_preset', clipId: selectedClip.id, preset: 'fade_in_out' })}>淡入淡出</button>
                <button type="button" className="resolve-tl-tool" onClick={() => onNleOp({ op: 'apply_motion_preset', clipId: selectedClip.id, preset: 'zoom_in' })}>缓推 Zoom</button>
                <button type="button" className="resolve-tl-tool" onClick={() => onNleOp({ op: 'apply_motion_preset', clipId: selectedClip.id, preset: 'slide_in_left' })}>滑入 Slide</button>
                <button type="button" className="resolve-tl-tool" onClick={() => onNleOp({ op: 'apply_motion_preset', clipId: selectedClip.id, preset: 'pop_bounce' })}>弹性弹出</button>
                <button type="button" className="resolve-tl-tool" onClick={() => onNleOp({ op: 'apply_motion_preset', clipId: selectedClip.id, preset: 'spin_in' })}>旋入</button>
                <button type="button" className="resolve-tl-tool" onClick={() => onNleOp({ op: 'apply_motion_preset', clipId: selectedClip.id, preset: 'reset' })}>重置</button>
              </>
            ) : null}
          </div>
        </div>

        {/* Right: AE Graph Editor / Keyframe Dopesheet */}
        <div className="ae-graph-panel">
          <div className="ae-graph-header">
            <span style={{ fontSize: 10.5, color: 'var(--text-primary)', fontWeight: 500 }}>
              {isLayerTarget ? selectedLayer?.name : (selectedClip?.label ?? '未选中图层')} · {channelDef.label}
            </span>
            <div className="topbar-group">
              {activeKf && (
                <>
                  <span className="mono" style={{ fontSize: 10, color: 'var(--text-muted)' }}>
                    {activeKf.timeSec.toFixed(2)}s = {activeKf.value.toFixed(channelDef.precision)}
                  </span>
                  <select
                    className="ae-mini-select"
                    value={activeKf.easing}
                    onChange={(e) =>
                      upsertKeyframe(effectiveChannel, activeKf.timeSec, activeKf.value, e.target.value)
                    }
                    title="关键帧缓动曲线"
                  >
                    {EASING_OPTS.map((opt) => (
                      <option key={opt.id} value={opt.id}>
                        {opt.label}
                      </option>
                    ))}
                  </select>
                  <button
                    type="button"
                    className="resolve-tl-tool"
                    onClick={() => deleteKeyframe(effectiveChannel, activeKf.timeSec)}
                  >
                    删除此帧
                  </button>
                </>
              )}
              <button
                type="button"
                className="resolve-tl-tool active-soft"
                onClick={() => upsertKeyframe(effectiveChannel, localTime, getChannelValue(effectiveChannel), 'ease_in_out')}
              >
                + 打关键帧
              </button>
            </div>
          </div>

          {viewMode === 'graph' ? (
            <div className="ae-graph-canvas-wrap">
              <canvas
                ref={canvasRef}
                className="ae-graph-canvas"
                onPointerDown={handleGraphDown}
                onPointerUp={handleGraphUp}
                onDoubleClick={handleGraphDoubleClick}
                title="双击曲线添加关键帧 · 拖动关键帧调数值 · 单击空白移动播放头"
              />
            </div>
          ) : (
            <div className="ae-dopesheet">
              {channels.map((ch) => {
                const keys = keyframesMap[ch.key] ?? [];
                return (
                  <div
                    key={ch.key}
                    className={`ae-dope-row ${effectiveChannel === ch.key ? 'active' : ''}`}
                    onClick={() => setActiveChannel(ch.key)}
                  >
                    <span className="ae-dope-label">{ch.label}</span>
                    <div className="ae-dope-lane">
                      <span
                        className="ae-dope-playhead"
                        style={{ left: `${(localTime / targetDuration) * 100}%` }}
                      />
                      {keys.map((k, i) => (
                        <button
                          key={`${ch.key}-${i}`}
                          type="button"
                          className="ae-dope-diamond"
                          style={{ left: `${(k.timeSec / targetDuration) * 100}%` }}
                          title={`${ch.label} @ ${k.timeSec.toFixed(2)}s = ${k.value.toFixed(ch.precision)} (${k.easing})`}
                          onClick={(e) => {
                            e.stopPropagation();
                            setActiveChannel(ch.key);
                            setSelectedKfIdx(i);
                            const f = Math.round((targetStart + k.timeSec) * state.transport.fps);
                            onSeek(Math.max(0, Math.min(state.transport.totalFrames - 1, f)));
                          }}
                        />
                      ))}
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </div>
      </div>
    </section>
  );
};
