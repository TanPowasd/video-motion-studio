import React, { useEffect, useMemo, useRef, useState } from 'react';
import type {
  AeLayerItem,
  EditInspectorState,
  KeyframeItem,
  NleOp,
  StudioState,
} from '../ipc/types';
import { ScrubNumber } from './ScrubNumber';

interface AeWorkspaceDeckProps {
  state: StudioState;
  selectedAeLayerId: string | null;
  onSelectAeLayer: (layerId: string | null) => void;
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

const QUICK_EASING_PILLS: Array<{ id: string; label: string; title: string }> = [
  { id: 'linear', label: '线性', title: '线性插值 (Linear)' },
  { id: 'ease_in_out', label: 'F9 缓动', title: '缓入缓出 (Easy Ease F9)' },
  { id: 'back_out', label: '弹性', title: '弹性过冲 (Back Out)' },
  { id: 'hold', label: '定格', title: '定格跳变 (Hold)' },
];

interface RulerTick {
  timeSec: number;
  pct: number;
  major: boolean;
  label?: string;
}

function computeRulerTicks(durationSec: number): RulerTick[] {
  const safeDur = Math.max(0.5, durationSec);
  const candidates = [0.25, 0.5, 1, 2, 5, 10, 15, 30];
  let step = 1;
  for (const c of candidates) {
    if (safeDur / c <= 9) {
      step = c;
      break;
    }
    step = c;
  }
  const minorStep = step / 4;
  const ticks: RulerTick[] = [];
  const count = Math.floor(safeDur / minorStep + 1e-6);
  for (let i = 0; i <= count; i++) {
    const t = Number((i * minorStep).toFixed(4));
    if (t > safeDur + 1e-4) break;
    const isMajor = i % 4 === 0;
    const label = isMajor
      ? step < 1
        ? `${t.toFixed(1)}s`
        : `${Number.isInteger(t) ? t.toFixed(0) : t.toFixed(1)}s`
      : undefined;
    ticks.push({
      timeSec: t,
      pct: (t / safeDur) * 100,
      major: isMajor,
      label,
    });
  }
  return ticks;
}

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

interface GraphDragState {
  idx: number;
  origTimeSec: number;
  timeSec: number;
  value: number;
  easing: string;
}

interface DopeDragState {
  channel: string;
  idx: number;
  origTimeSec: number;
  timeSec: number;
  value: number;
  easing: string;
  startX: number;
  laneLeft: number;
  laneWidth: number;
  moved: boolean;
}

const GRAPH_PAD_L = 46;
const GRAPH_PAD_R = 14;
const GRAPH_PAD_T = 12;
const GRAPH_PAD_B = 14;

export const AeWorkspaceDeck: React.FC<AeWorkspaceDeckProps> = ({
  state,
  selectedAeLayerId,
  onSelectAeLayer,
  onSeek,
  onNleOp,
  onEditPatch,
}) => {
  const [viewMode, setViewMode] = useState<'graph' | 'dopesheet'>('graph');
  const [activeChannel, setActiveChannel] = useState<string>('scale');
  const [selectedKfIdx, setSelectedKfIdx] = useState<number>(0);
  const [defaultEasing, setDefaultEasing] = useState<string>('ease_in_out');
  const [graphSize, setGraphSize] = useState({ w: 480, h: 160 });
  const [rulerScrubbing, setRulerScrubbing] = useState(false);

  const [graphDrag, setGraphDrag] = useState<GraphDragState | null>(null);
  const [dopeDrag, setDopeDrag] = useState<DopeDragState | null>(null);

  const graphWrapRef = useRef<HTMLDivElement | null>(null);
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const graphDragRef = useRef<GraphDragState | null>(null);
  const graphScrubRef = useRef(false);
  const rulerScrubRef = useRef(false);
  const dopeDragRef = useRef<DopeDragState | null>(null);
  const dopeLaneScrubRef = useRef(false);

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
  const localPct = (localTime / targetDuration) * 100;

  const keyframesMap: Record<string, KeyframeItem[]> = isLayerTarget
    ? (selectedLayer.keyframes ?? {})
    : (state.editInspector.keyframes ?? {});

  const rulerTicks = useMemo(() => computeRulerTicks(targetDuration), [targetDuration]);

  // Keep Graph Editor canvas crisp on any resize
  useEffect(() => {
    if (viewMode !== 'graph') return;
    const el = graphWrapRef.current;
    if (!el) return;
    const update = () => {
      const r = el.getBoundingClientRect();
      setGraphSize({
        w: Math.max(220, Math.floor(r.width)),
        h: Math.max(96, Math.floor(r.height)),
      });
    };
    update();
    const ro = new ResizeObserver(update);
    ro.observe(el);
    return () => ro.disconnect();
  }, [viewMode]);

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

  // Merge live graph drag preview into rendered curve
  const displayKeys = useMemo(() => {
    if (!graphDrag) return currentKeys;
    return currentKeys.map((k, idx) =>
      idx === graphDrag.idx ? { ...k, timeSec: graphDrag.timeSec, value: graphDrag.value } : k,
    );
  }, [currentKeys, graphDrag]);

  const seekLocalTime = (tLocal: number) => {
    const clamped = Math.max(0, Math.min(targetDuration, tLocal));
    const targetFrame = Math.round((targetStart + clamped) * state.transport.fps);
    onSeek(Math.max(0, Math.min(state.transport.totalFrames - 1, targetFrame)));
  };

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

  const upsertKeyframe = (ch: string, tLocal: number, value: number, easing = defaultEasing) => {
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

  const moveKeyframe = (
    ch: string,
    origTimeSec: number,
    nextTimeSec: number,
    value: number,
    easing: string,
  ) => {
    const cleanNext = Math.max(0, Math.min(targetDuration, Number(nextTimeSec.toFixed(3))));
    if (Math.abs(cleanNext - origTimeSec) > 0.015) {
      deleteKeyframe(ch, origTimeSec);
    }
    upsertKeyframe(ch, cleanNext, value, easing);
  };

  const toggleKeyframeAtPlayhead = (ch: string) => {
    const chKeys = keyframesMap[ch] ?? [];
    const hit = chKeys.find((k) => Math.abs(k.timeSec - localTime) <= 0.04);
    if (hit) {
      deleteKeyframe(ch, hit.timeSec);
    } else {
      upsertKeyframe(ch, localTime, getChannelValue(ch), defaultEasing);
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
      seekLocalTime(found.timeSec);
    }
  };

  const graphRange = useMemo(() => {
    const vals = displayKeys.map((k) => k.value);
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
  }, [displayKeys, effectiveChannel, channelDef, state.editInspector.transform, selectedLayer]);

  // Draw the AE Bezier / Easing Graph Editor canvas
  useEffect(() => {
    if (viewMode !== 'graph') return;
    const canvas = canvasRef.current;
    if (!canvas) return;
    const w = graphSize.w;
    const h = graphSize.h;
    const dpr = window.devicePixelRatio || 1;
    canvas.width = w * dpr;
    canvas.height = h * dpr;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;

    ctx.save();
    ctx.scale(dpr, dpr);
    ctx.fillStyle = '#141417';
    ctx.fillRect(0, 0, w, h);

    const padL = GRAPH_PAD_L;
    const padR = GRAPH_PAD_R;
    const padT = GRAPH_PAD_T;
    const padB = GRAPH_PAD_B;
    const plotW = Math.max(40, w - padL - padR);
    const plotH = Math.max(40, h - padT - padB);
    const tToX = (t: number) => padL + (t / targetDuration) * plotW;
    const vToY = (v: number) =>
      padT + (1 - (v - graphRange.lo) / (graphRange.hi - graphRange.lo)) * plotH;

    // Left value-axis well subtle separator
    ctx.fillStyle = '#18181c';
    ctx.fillRect(0, 0, padL, h);
    ctx.strokeStyle = 'rgba(255,255,255,0.06)';
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(padL - 0.5, 0);
    ctx.lineTo(padL - 0.5, h);
    ctx.stroke();

    // Horizontal value grid lines
    ctx.font = '9.5px "JetBrains Mono", monospace';
    ctx.textAlign = 'right';
    ctx.fillStyle = '#6c6c76';
    for (let i = 0; i <= 4; i++) {
      const y = Math.round(padT + (plotH * i) / 4) + 0.5;
      ctx.strokeStyle = i === 2 ? 'rgba(255,255,255,0.075)' : 'rgba(255,255,255,0.04)';
      ctx.beginPath();
      ctx.moveTo(padL, y);
      ctx.lineTo(padL + plotW, y);
      ctx.stroke();
      const v = graphRange.hi - ((graphRange.hi - graphRange.lo) * i) / 4;
      ctx.fillText(v.toFixed(channelDef.precision), padL - 6, y + 3);
    }

    // Vertical grid lines aligned pixel-for-pixel with the top time ruler
    for (const tick of rulerTicks) {
      if (!tick.major) continue;
      const x = Math.round(tToX(tick.timeSec)) + 0.5;
      ctx.strokeStyle = 'rgba(255,255,255,0.045)';
      ctx.beginPath();
      ctx.moveTo(x, 0);
      ctx.lineTo(x, h);
      ctx.stroke();
    }

    // Soft area fill beneath interpolated curve
    const fallbackVal = getChannelValue(effectiveChannel);
    const samples = 160;
    if (displayKeys.length > 0) {
      const fillGrad = ctx.createLinearGradient(0, padT, 0, padT + plotH);
      fillGrad.addColorStop(0, 'rgba(122, 178, 230, 0.14)');
      fillGrad.addColorStop(1, 'rgba(122, 178, 230, 0.0)');
      ctx.fillStyle = fillGrad;
      ctx.beginPath();
      for (let i = 0; i <= samples; i++) {
        const t = (targetDuration * i) / samples;
        const v = evalCurve(displayKeys, t, fallbackVal);
        const px = tToX(t);
        const py = vToY(v);
        if (i === 0) ctx.moveTo(px, py);
        else ctx.lineTo(px, py);
      }
      ctx.lineTo(tToX(targetDuration), padT + plotH);
      ctx.lineTo(tToX(0), padT + plotH);
      ctx.closePath();
      ctx.fill();
    }

    // Interpolated easing curve
    ctx.strokeStyle = displayKeys.length > 0 ? '#7ab2e6' : '#585862';
    ctx.lineWidth = 2;
    ctx.beginPath();
    for (let i = 0; i <= samples; i++) {
      const t = (targetDuration * i) / samples;
      const v = evalCurve(displayKeys, t, fallbackVal);
      const px = tToX(t);
      const py = vToY(v);
      if (i === 0) ctx.moveTo(px, py);
      else ctx.lineTo(px, py);
    }
    ctx.stroke();

    // Playhead vertical hairline
    const phX = Math.round(tToX(localTime)) + 0.5;
    ctx.strokeStyle = 'rgba(220, 220, 228, 0.85)';
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(phX, 0);
    ctx.lineTo(phX, h);
    ctx.stroke();

    // Current curve intersection dot on playhead
    const curY = vToY(evalCurve(displayKeys, localTime, fallbackVal));
    ctx.fillStyle = '#dcdce4';
    ctx.beginPath();
    ctx.arc(phX, curY, 2.5, 0, Math.PI * 2);
    ctx.fill();

    // Diamond keyframes
    displayKeys.forEach((k, idx) => {
      const kx = tToX(k.timeSec);
      const ky = vToY(k.value);
      const active = idx === selectedKfIdx || graphDrag?.idx === idx;
      ctx.save();
      ctx.translate(kx, ky);
      ctx.rotate(Math.PI / 4);
      ctx.fillStyle = active ? '#ffffff' : '#7ab2e6';
      ctx.strokeStyle = active ? '#4c86c4' : '#111114';
      ctx.lineWidth = active ? 2 : 1.5;
      const r = active ? 5.2 : 4.2;
      ctx.fillRect(-r, -r, r * 2, r * 2);
      ctx.strokeRect(-r, -r, r * 2, r * 2);
      ctx.restore();
    });

    // Live floating telemetry pill while dragging a keyframe on the graph
    if (graphDrag) {
      const kx = tToX(graphDrag.timeSec);
      const ky = vToY(graphDrag.value);
      const label = `${graphDrag.timeSec.toFixed(2)}s · ${graphDrag.value.toFixed(channelDef.precision)}${channelDef.unit ?? ''}`;
      ctx.font = '600 9.5px "JetBrains Mono", monospace';
      const tw = ctx.measureText(label).width + 12;
      const bx = Math.max(padL + 4, Math.min(w - tw - 6, kx - tw / 2));
      const by = ky > 28 ? ky - 26 : ky + 12;
      ctx.fillStyle = 'rgba(20, 22, 27, 0.94)';
      ctx.strokeStyle = '#4c86c4';
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.roundRect(bx, by, tw, 17, 2);
      ctx.fill();
      ctx.stroke();
      ctx.textAlign = 'center';
      ctx.fillStyle = '#f0f4fa';
      ctx.fillText(label, bx + tw / 2, by + 11.5);
    }

    ctx.restore();
  }, [
    viewMode,
    graphSize,
    displayKeys,
    localTime,
    targetDuration,
    graphRange,
    effectiveChannel,
    selectedKfIdx,
    channelDef,
    rulerTicks,
    graphDrag,
  ]);

  const mapCanvasEvent = (e: React.MouseEvent<HTMLCanvasElement>) => {
    const rect = e.currentTarget.getBoundingClientRect();
    const plotW = Math.max(40, rect.width - GRAPH_PAD_L - GRAPH_PAD_R);
    const plotH = Math.max(40, rect.height - GRAPH_PAD_T - GRAPH_PAD_B);
    const x = e.clientX - rect.left;
    const y = e.clientY - rect.top;
    const t = Math.max(0, Math.min(targetDuration, ((x - GRAPH_PAD_L) / plotW) * targetDuration));
    const v = Math.max(
      channelDef.min,
      Math.min(
        channelDef.max,
        graphRange.hi - ((y - GRAPH_PAD_T) / plotH) * (graphRange.hi - graphRange.lo),
      ),
    );
    return { x, y, t, v, plotW, plotH };
  };

  const handleGraphDown = (e: React.PointerEvent<HTMLCanvasElement>) => {
    const { x, y, t, plotW, plotH } = mapCanvasEvent(e);
    const hitIdx = currentKeys.findIndex((k) => {
      const kx = GRAPH_PAD_L + (k.timeSec / targetDuration) * plotW;
      const ky = GRAPH_PAD_T + (1 - (k.value - graphRange.lo) / (graphRange.hi - graphRange.lo)) * plotH;
      return Math.hypot(x - kx, y - ky) <= 12;
    });
    if (hitIdx >= 0) {
      const kf = currentKeys[hitIdx];
      setSelectedKfIdx(hitIdx);
      const drag: GraphDragState = {
        idx: hitIdx,
        origTimeSec: kf.timeSec,
        timeSec: kf.timeSec,
        value: kf.value,
        easing: kf.easing,
      };
      graphDragRef.current = drag;
      setGraphDrag(drag);
      e.currentTarget.setPointerCapture(e.pointerId);
    } else {
      graphScrubRef.current = true;
      e.currentTarget.setPointerCapture(e.pointerId);
      seekLocalTime(t);
    }
  };

  const handleGraphMove = (e: React.PointerEvent<HTMLCanvasElement>) => {
    if (graphDragRef.current) {
      const { t, v } = mapCanvasEvent(e);
      const next: GraphDragState = {
        ...graphDragRef.current,
        timeSec: e.shiftKey ? graphDragRef.current.origTimeSec : Number(t.toFixed(3)),
        value: Number(v.toFixed(Math.max(2, channelDef.precision))),
      };
      graphDragRef.current = next;
      setGraphDrag(next);
    } else if (graphScrubRef.current) {
      const { t } = mapCanvasEvent(e);
      seekLocalTime(t);
    }
  };

  const handleGraphUp = (e: React.PointerEvent<HTMLCanvasElement>) => {
    if (graphScrubRef.current) {
      graphScrubRef.current = false;
      if (e.currentTarget.hasPointerCapture(e.pointerId)) {
        e.currentTarget.releasePointerCapture(e.pointerId);
      }
      return;
    }
    const drag = graphDragRef.current;
    if (!drag) return;
    graphDragRef.current = null;
    setGraphDrag(null);
    if (e.currentTarget.hasPointerCapture(e.pointerId)) {
      e.currentTarget.releasePointerCapture(e.pointerId);
    }
    moveKeyframe(effectiveChannel, drag.origTimeSec, drag.timeSec, drag.value, drag.easing);
  };

  const handleGraphDoubleClick = (e: React.MouseEvent<HTMLCanvasElement>) => {
    const { t, v } = mapCanvasEvent(e);
    upsertKeyframe(effectiveChannel, t, v, defaultEasing);
  };

  // Interactive Time Ruler scrubbing (shared by Graph & Dopesheet)
  const scrubFromRulerEvent = (e: React.PointerEvent<HTMLDivElement>) => {
    const rect = e.currentTarget.getBoundingClientRect();
    const ratio = Math.max(0, Math.min(1, (e.clientX - rect.left) / Math.max(1, rect.width)));
    seekLocalTime(ratio * targetDuration);
  };

  const handleRulerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    e.stopPropagation();
    rulerScrubRef.current = true;
    setRulerScrubbing(true);
    e.currentTarget.setPointerCapture(e.pointerId);
    scrubFromRulerEvent(e);
  };

  const handleRulerMove = (e: React.PointerEvent<HTMLDivElement>) => {
    if (!rulerScrubRef.current) return;
    scrubFromRulerEvent(e);
  };

  const handleRulerUp = (e: React.PointerEvent<HTMLDivElement>) => {
    if (!rulerScrubRef.current) return;
    rulerScrubRef.current = false;
    setRulerScrubbing(false);
    if (e.currentTarget.hasPointerCapture(e.pointerId)) {
      e.currentTarget.releasePointerCapture(e.pointerId);
    }
  };

  // Dopesheet lane seek & double-click insert
  const mapDopeLaneTime = (el: HTMLElement, clientX: number): number => {
    const inner = el.classList.contains('ae-dope-lane-inner')
      ? el
      : (el.querySelector('.ae-dope-lane-inner') as HTMLElement | null) ?? el;
    const rect = inner.getBoundingClientRect();
    const ratio = Math.max(0, Math.min(1, (clientX - rect.left) / Math.max(1, rect.width)));
    return ratio * targetDuration;
  };

  const handleDopeLaneDown = (e: React.PointerEvent<HTMLDivElement>, chKey: string) => {
    if ((e.target as HTMLElement).closest('.ae-dope-diamond')) return;
    setActiveChannel(chKey);
    dopeLaneScrubRef.current = true;
    e.currentTarget.setPointerCapture(e.pointerId);
    seekLocalTime(mapDopeLaneTime(e.currentTarget, e.clientX));
  };

  const handleDopeLaneMove = (e: React.PointerEvent<HTMLDivElement>) => {
    if (!dopeLaneScrubRef.current) return;
    seekLocalTime(mapDopeLaneTime(e.currentTarget, e.clientX));
  };

  const handleDopeLaneUp = (e: React.PointerEvent<HTMLDivElement>) => {
    if (!dopeLaneScrubRef.current) return;
    dopeLaneScrubRef.current = false;
    if (e.currentTarget.hasPointerCapture(e.pointerId)) {
      e.currentTarget.releasePointerCapture(e.pointerId);
    }
  };

  const handleDopeDiamondDown = (
    e: React.PointerEvent<HTMLButtonElement>,
    chKey: string,
    idx: number,
    kf: KeyframeItem,
  ) => {
    e.stopPropagation();
    const laneEl = e.currentTarget.parentElement;
    if (!laneEl) return;
    const laneRect = laneEl.getBoundingClientRect();
    setActiveChannel(chKey);
    setSelectedKfIdx(idx);
    const drag: DopeDragState = {
      channel: chKey,
      idx,
      origTimeSec: kf.timeSec,
      timeSec: kf.timeSec,
      value: kf.value,
      easing: kf.easing,
      startX: e.clientX,
      laneLeft: laneRect.left,
      laneWidth: Math.max(1, laneRect.width),
      moved: false,
    };
    dopeDragRef.current = drag;
    setDopeDrag(drag);
    e.currentTarget.setPointerCapture(e.pointerId);
  };

  const handleDopeDiamondMove = (e: React.PointerEvent<HTMLButtonElement>) => {
    const drag = dopeDragRef.current;
    if (!drag) return;
    e.stopPropagation();
    const dx = Math.abs(e.clientX - drag.startX);
    if (!drag.moved && dx < 3) return;
    const ratio = Math.max(0, Math.min(1, (e.clientX - drag.laneLeft) / drag.laneWidth));
    const rawTime = ratio * targetDuration;
    const snapped = e.shiftKey ? Number((Math.round(rawTime * 10) / 10).toFixed(2)) : Number(rawTime.toFixed(3));
    const next: DopeDragState = {
      ...drag,
      moved: true,
      timeSec: Math.max(0, Math.min(targetDuration, snapped)),
    };
    dopeDragRef.current = next;
    setDopeDrag(next);
  };

  const handleDopeDiamondUp = (e: React.PointerEvent<HTMLButtonElement>) => {
    const drag = dopeDragRef.current;
    if (!drag) return;
    e.stopPropagation();
    dopeDragRef.current = null;
    setDopeDrag(null);
    if (e.currentTarget.hasPointerCapture(e.pointerId)) {
      e.currentTarget.releasePointerCapture(e.pointerId);
    }
    if (drag.moved && Math.abs(drag.timeSec - drag.origTimeSec) > 0.015) {
      moveKeyframe(drag.channel, drag.origTimeSec, drag.timeSec, drag.value, drag.easing);
      seekLocalTime(drag.timeSec);
    } else {
      seekLocalTime(drag.origTimeSec);
    }
  };

  const safeSelectedIdx =
    currentKeys.length === 0 ? -1 : Math.min(selectedKfIdx, currentKeys.length - 1);
  const activeKf = safeSelectedIdx >= 0 ? currentKeys[safeSelectedIdx] : null;
  const activeEasing = activeKf?.easing ?? defaultEasing;

  const handleSelectEasingPill = (easingId: string) => {
    setDefaultEasing(easingId);
    if (activeKf) {
      upsertKeyframe(effectiveChannel, activeKf.timeSec, activeKf.value, easingId);
    }
  };

  const handleDeleteActiveKf = () => {
    if (!activeKf) return;
    deleteKeyframe(effectiveChannel, activeKf.timeSec);
    setSelectedKfIdx((prev) => Math.max(0, prev - 1));
  };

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
          <span className="card-sub" style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
            当前目标：{selectedLayer ? `AE 图层 · ${selectedLayer.name || selectedLayer.id}` : selectedClip ? `视频片段 · ${selectedClip.label}` : '主合成'}
          </span>
        </div>

        <div className="dr-spine-right">
          <div className="scale-group">
            <button
              type="button"
              className={`scale-btn ${viewMode === 'graph' ? 'active' : ''}`}
              onClick={() => setViewMode('graph')}
            >
              曲线图
            </button>
            <button
              type="button"
              className={`scale-btn ${viewMode === 'dopesheet' ? 'active' : ''}`}
              onClick={() => setViewMode('dopesheet')}
            >
              关键帧轨
            </button>
          </div>
          <span className="mono card-sub">{formatTc(state.transport.seconds, state.transport.fps)}</span>
        </div>
      </div>

      {/* AE Composition Split: Left Stack + Keyframe Properties | Right Graph Editor / Dopesheet */}
      <div className="ae-deck-body">
        {/* Left: 2-Column Compact Layer Stack & Stopwatch Transform Properties (zero vertical clipping at 1280x720) */}
        <div className="ae-layer-panel">
          <div className="ae-stack-col">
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
                  <span className="ae-layer-name" title={layer.name}>{layer.name}</span>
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
                    <option value="additive">减淡</option>
                    <option value="screen">滤色</option>
                    <option value="multiply">叠底</option>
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
                  <span className="ae-layer-name" title={selectedClip.label}>{selectedClip.label}</span>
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
                    <option value="additive">减淡</option>
                    <option value="screen">滤色</option>
                    <option value="multiply">叠底</option>
                    <option value="difference">差值</option>
                  </select>
                </div>
              )}

              {aeLayers.length === 0 && !selectedClip && (
                <div className="ae-empty-hint">点击上方「+ 文字层」「+ 形状层」或「+ 毛玻璃」创建无代码动效层</div>
              )}
            </div>

            {/* One-click AE Motion Presets docked cleanly at bottom of Layer Stack column */}
            <div className="ae-preset-section">
              <div className="ae-sub-title">
                <span>动效预设</span>
                <span className="mono">{isLayerTarget ? '图层' : '片段'}</span>
              </div>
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
                    <button type="button" className="resolve-tl-tool" onClick={() => onNleOp({ op: 'apply_motion_preset', clipId: selectedClip.id, preset: 'zoom_in' })}>缓推</button>
                    <button type="button" className="resolve-tl-tool" onClick={() => onNleOp({ op: 'apply_motion_preset', clipId: selectedClip.id, preset: 'slide_in_left' })}>滑入</button>
                    <button type="button" className="resolve-tl-tool" onClick={() => onNleOp({ op: 'apply_motion_preset', clipId: selectedClip.id, preset: 'pop_bounce' })}>弹性弹出</button>
                    <button type="button" className="resolve-tl-tool" onClick={() => onNleOp({ op: 'apply_motion_preset', clipId: selectedClip.id, preset: 'spin_in' })}>旋入</button>
                    <button type="button" className="resolve-tl-tool" onClick={() => onNleOp({ op: 'apply_motion_preset', clipId: selectedClip.id, preset: 'reset' })}>重置</button>
                  </>
                ) : null}
              </div>
            </div>
          </div>

          {/* Stopwatch Keyframe Properties Column */}
          <div className="ae-props-col">
            <div className="ae-sub-title">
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
          </div>
        </div>

        {/* Right: AE Graph Editor / Keyframe Dopesheet with Top Time Ruler & Quick Easing Pills */}
        <div className="ae-graph-panel">
          <div className="ae-graph-header">
            <div className="ae-graph-title-wrap">
              <span className="ae-graph-title">
                {isLayerTarget ? selectedLayer?.name : (selectedClip?.label ?? '未选中图层')} · {channelDef.label}
              </span>
              {activeKf && (
                <span className="ae-kf-readout mono">
                  {activeKf.timeSec.toFixed(2)}s = {activeKf.value.toFixed(channelDef.precision)}
                  {channelDef.unit ?? ''}
                </span>
              )}
            </div>

            <div className="ae-graph-controls">
              <div className="scale-group ae-easing-pills" role="group" aria-label="快捷缓动曲线">
                {QUICK_EASING_PILLS.map((pill) => {
                  const isActive =
                    activeEasing === pill.id ||
                    (pill.id === 'ease_in_out' && (activeEasing === 'ease_in' || activeEasing === 'ease_out'));
                  return (
                    <button
                      key={pill.id}
                      type="button"
                      className={`scale-btn ${isActive ? 'active' : ''}`}
                      title={pill.title}
                      onClick={() => handleSelectEasingPill(pill.id)}
                    >
                      {pill.label}
                    </button>
                  );
                })}
              </div>

              <button
                type="button"
                className="resolve-tl-tool ae-btn-danger"
                disabled={!activeKf}
                onClick={handleDeleteActiveKf}
                title="删除当前选中关键帧"
              >
                删除关键帧
              </button>

              <button
                type="button"
                className="resolve-tl-tool active-soft"
                onClick={() =>
                  upsertKeyframe(effectiveChannel, localTime, getChannelValue(effectiveChannel), defaultEasing)
                }
              >
                + 打关键帧
              </button>
            </div>
          </div>

          {/* Crisp Time Ruler across top of both Graph Editor and Dopesheet */}
          <div className={`ae-time-ruler ${viewMode === 'graph' ? 'mode-graph' : 'mode-dope'}`}>
            <div
              className="ae-ruler-gutter mono"
              style={{ width: viewMode === 'graph' ? GRAPH_PAD_L : 96 }}
            >
              {viewMode === 'graph' ? (channelDef.unit || 'VAL') : '属性通道'}
            </div>
            <div
              className="ae-ruler-track-wrap"
              style={{
                paddingLeft: viewMode === 'graph' ? 0 : 10,
                paddingRight: viewMode === 'graph' ? GRAPH_PAD_R : 10,
              }}
            >
              <div
                className={`ae-ruler-track ${rulerScrubbing ? 'scrubbing' : ''}`}
                onPointerDown={handleRulerDown}
                onPointerMove={handleRulerMove}
                onPointerUp={handleRulerUp}
                onPointerCancel={handleRulerUp}
                title="拖动或点击标尺定位播放头"
              >
                {rulerTicks.map((tk, idx) => (
                  <div
                    key={idx}
                    className={`ae-ruler-tick ${tk.major ? 'major' : 'minor'}`}
                    style={{ left: `${tk.pct}%` }}
                  >
                    {tk.major && tk.label && (
                      <span
                        className={[
                          'ae-ruler-tick-label mono',
                          tk.pct < 4 ? 'edge-left' : tk.pct > 92 ? 'edge-right' : '',
                        ].join(' ')}
                      >
                        {tk.label}
                      </span>
                    )}
                  </div>
                ))}
                <div className="ae-ruler-playhead" style={{ left: `${localPct}%` }}>
                  <span className="ae-ruler-playhead-cap" />
                  {rulerScrubbing && (
                    <span className="ae-ruler-scrub-pill mono">{localTime.toFixed(2)}s</span>
                  )}
                </div>
              </div>
            </div>
          </div>

          {viewMode === 'graph' ? (
            <div className="ae-graph-canvas-wrap" ref={graphWrapRef}>
              <canvas
                ref={canvasRef}
                className="ae-graph-canvas"
                onPointerDown={handleGraphDown}
                onPointerMove={handleGraphMove}
                onPointerUp={handleGraphUp}
                onPointerCancel={handleGraphUp}
                onDoubleClick={handleGraphDoubleClick}
                title="双击曲线添加关键帧 · 拖动关键帧调时间与数值 (Shift 锁定时间) · 拖动空白定位播放头"
              />
            </div>
          ) : (
            <div className="ae-dopesheet">
              {channels.map((ch) => {
                const keys = [...(keyframesMap[ch.key] ?? [])].sort((a, b) => a.timeSec - b.timeSec);
                return (
                  <div
                    key={ch.key}
                    className={`ae-dope-row ${effectiveChannel === ch.key ? 'active' : ''}`}
                    onClick={() => setActiveChannel(ch.key)}
                  >
                    <span className="ae-dope-label">
                      <span className="ae-dope-label-text">{ch.label}</span>
                      {keys.length > 0 && <span className="ae-dope-count mono">{keys.length}</span>}
                    </span>
                    <div
                      className="ae-dope-lane"
                      onPointerDown={(e) => handleDopeLaneDown(e, ch.key)}
                      onPointerMove={handleDopeLaneMove}
                      onPointerUp={handleDopeLaneUp}
                      onPointerCancel={handleDopeLaneUp}
                      onDoubleClick={(e) => {
                        if ((e.target as HTMLElement).closest('.ae-dope-diamond')) return;
                        const inner = e.currentTarget.querySelector('.ae-dope-lane-inner') as HTMLElement | null;
                        if (!inner) return;
                        const t = mapDopeLaneTime(inner, e.clientX);
                        setActiveChannel(ch.key);
                        upsertKeyframe(ch.key, t, getChannelValue(ch.key), defaultEasing);
                      }}
                    >
                      <div className="ae-dope-lane-inner">
                        {rulerTicks.map((tk, ti) =>
                          tk.major ? (
                            <span
                              key={ti}
                              className="ae-dope-gridline"
                              style={{ left: `${tk.pct}%` }}
                            />
                          ) : null,
                        )}
                        <span
                          className="ae-dope-playhead"
                          style={{ left: `${localPct}%` }}
                        />
                        {keys.map((k, i) => {
                          const isDraggingThis =
                            dopeDrag?.channel === ch.key && dopeDrag.idx === i;
                          const displayTime = isDraggingThis ? dopeDrag.timeSec : k.timeSec;
                          const isSelected =
                            effectiveChannel === ch.key && safeSelectedIdx === i;
                          return (
                            <button
                              key={`${ch.key}-${i}`}
                              type="button"
                              className={[
                                'ae-dope-diamond',
                                isSelected ? 'selected' : '',
                                isDraggingThis ? 'dragging' : '',
                              ].join(' ')}
                              style={{ left: `${(displayTime / targetDuration) * 100}%` }}
                              title={`${ch.label} @ ${displayTime.toFixed(2)}s = ${k.value.toFixed(ch.precision)} (${k.easing}) · 左右拖动调整时间`}
                              onPointerDown={(e) => handleDopeDiamondDown(e, ch.key, i, k)}
                              onPointerMove={handleDopeDiamondMove}
                              onPointerUp={handleDopeDiamondUp}
                              onPointerCancel={handleDopeDiamondUp}
                              onClick={(e) => e.stopPropagation()}
                            />
                          );
                        })}
                        {dopeDrag?.channel === ch.key && dopeDrag.moved && (
                          <span
                            className="ae-dope-drag-tip mono"
                            style={{ left: `${(dopeDrag.timeSec / targetDuration) * 100}%` }}
                          >
                            {dopeDrag.timeSec.toFixed(2)}s
                          </span>
                        )}
                      </div>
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
