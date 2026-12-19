import React, { useEffect, useRef } from 'react';
import type { CompPostFxState, StudioState } from '../ipc/types';

export interface StageFrameRect {
  fx: number;
  fy: number;
  fw: number;
  fh: number;
}

export function computeContainFrameRect(
  slotW: number,
  slotH: number,
  projW: number,
  projH: number,
): StageFrameRect {
  const aspect = Math.max(0.2, projW / Math.max(1, projH));
  const pad = 10;
  const availW = Math.max(64, slotW - pad * 2);
  const availH = Math.max(48, slotH - pad * 2);
  let fw = availW;
  let fh = fw / aspect;
  if (fh > availH) {
    fh = availH;
    fw = fh * aspect;
  }
  return {
    fx: (slotW - fw) * 0.5,
    fy: (slotH - fh) * 0.5,
    fw,
    fh,
  };
}

interface MockViewportCanvasProps {
  state: StudioState;
  orbit: { yaw: number; pitch: number; zoom: number };
  optimisticClipTransform?: { x: number; y: number; scale: number; rotationDeg: number } | null;
  optimisticAeLayer?: { id: string; x: number; y: number; width: number; rotationDeg: number } | null;
  abCompareEnabled?: boolean;
  abSplitRatio?: number;
}

const DEFAULT_POSTFX: CompPostFxState = {
  bloomIntensity: 0,
  chromaticAberrationPx: 0,
  vignette: 0,
  scanlines: 0,
  filmGrain: 0,
  halationStrength: 0,
  radialBlurStrength: 0,
  halftoneStrength: 0,
  quadtreeStrength: 0,
  exposure: 1,
};

function clamp(v: number, lo: number, hi: number): number {
  return Math.max(lo, Math.min(hi, v));
}

function project3D(
  x: number,
  y: number,
  z: number,
  yaw: number,
  pitch: number,
  cx: number,
  cy: number,
  scale: number,
): { sx: number; sy: number; depth: number } {
  const cyaw = Math.cos(yaw);
  const syaw = Math.sin(yaw);
  const cp = Math.cos(pitch);
  const sp = Math.sin(pitch);

  const rx = x * cyaw - z * syaw;
  const rz1 = x * syaw + z * cyaw;
  const ry = y * cp - rz1 * sp;
  const rz = y * sp + rz1 * cp;

  const dist = 4.4;
  const persp = dist / Math.max(0.8, dist - rz);
  return { sx: cx + rx * scale * persp, sy: cy + ry * scale * persp, depth: rz };
}

function deterministicRand(seed: number): number {
  const x = Math.sin(seed * 12.9898 + 78.233) * 43758.5453;
  return x - Math.floor(x);
}

function renderBaseScene(
  ctx: CanvasRenderingContext2D,
  fw: number,
  fh: number,
  state: StudioState,
  orbit: { yaw: number; pitch: number; zoom: number },
  optimisticClipTransform?: { x: number; y: number; scale: number; rotationDeg: number } | null,
  optimisticAeLayer?: { id: string; x: number; y: number; width: number; rotationDeg: number } | null,
): void {
  const t = state.transport.seconds;
  const beatPhase = state.transport.beat % 1;
  const beatPulse = Math.pow(1 - beatPhase, 3);
  const tf = optimisticClipTransform
    ? { ...state.editInspector.transform, ...optimisticClipTransform }
    : state.editInspector.transform;

  const sx = fw / Math.max(1, state.project.width);
  const sy = fh / Math.max(1, state.project.height);

  // Neutral cinema studio backdrop (Color Grade + PostFX will grade over this cleanly)
  const bgGrad = ctx.createLinearGradient(0, 0, fw, fh);
  bgGrad.addColorStop(0, '#131826');
  bgGrad.addColorStop(0.55, '#0e1320');
  bgGrad.addColorStop(1, '#090c16');
  ctx.fillStyle = bgGrad;
  ctx.fillRect(0, 0, fw, fh);

  // Subtle ambient rim glow behind the hero composition so exposure/bloom/contrast read deeply
  const rimGrad = ctx.createRadialGradient(fw * 0.5, fh * 0.48, fw * 0.04, fw * 0.5, fh * 0.48, fw * 0.52);
  rimGrad.addColorStop(0, 'rgba(72, 128, 198, 0.22)');
  rimGrad.addColorStop(0.55, 'rgba(182, 68, 76, 0.08)');
  rimGrad.addColorStop(1, 'rgba(0, 0, 0, 0)');
  ctx.fillStyle = rimGrad;
  ctx.fillRect(0, 0, fw, fh);

  // Subtle architectural grid
  ctx.strokeStyle = 'rgba(255, 255, 255, 0.04)';
  ctx.lineWidth = 1;
  const step = Math.max(20, fw / 18);
  for (let gx = 0; gx < fw; gx += step) {
    ctx.beginPath();
    ctx.moveTo(gx, 0);
    ctx.lineTo(gx, fh);
    ctx.stroke();
  }
  for (let gy = 0; gy < fh; gy += step) {
    ctx.beginPath();
    ctx.moveTo(0, gy);
    ctx.lineTo(fw, gy);
    ctx.stroke();
  }

  if (state.workspace === 'forge3d' || (state.workspace === 'overview' && state.project.kind === 'model3d')) {
    const cx = fw * 0.5;
    const cy = fh * 0.5;
    const activeMat =
      state.forge3d.materials.find(
        (m) => m.id === state.forge3d.nodes.find((n) => n.id === state.forge3d.selectedNodeId)?.materialId,
      ) ?? state.forge3d.materials[0];
    const yaw = orbit.yaw + t * 0.5;
    const pitch = orbit.pitch + Math.sin(t * 0.8) * 0.08;
    const sc = Math.min(fw, fh) * 0.28 * orbit.zoom;

    ctx.strokeStyle = 'rgba(130, 146, 210, 0.18)';
    for (let i = -4; i <= 4; i++) {
      const a = project3D(i * 0.55, 1.05, -2.2, yaw, pitch, cx, cy, sc);
      const b = project3D(i * 0.55, 1.05, 2.2, yaw, pitch, cx, cy, sc);
      ctx.beginPath();
      ctx.moveTo(a.sx, a.sy);
      ctx.lineTo(b.sx, b.sy);
      ctx.stroke();
      const c = project3D(-2.2, 1.05, i * 0.55, yaw, pitch, cx, cy, sc);
      const d = project3D(2.2, 1.05, i * 0.55, yaw, pitch, cx, cy, sc);
      ctx.beginPath();
      ctx.moveTo(c.sx, c.sy);
      ctx.lineTo(d.sx, d.sy);
      ctx.stroke();
    }

    const verts: Array<[number, number, number]> = [
      [0, -1.25, 0],
      [0.95, -0.25, 0.95],
      [-0.95, -0.25, 0.95],
      [-0.95, -0.25, -0.95],
      [0.95, -0.25, -0.95],
      [0.58, 0.92, 0.58],
      [-0.58, 0.92, 0.58],
      [-0.58, 0.92, -0.58],
      [0.58, 0.92, -0.58],
    ];
    const edges: Array<[number, number]> = [
      [0, 1], [0, 2], [0, 3], [0, 4],
      [1, 2], [2, 3], [3, 4], [4, 1],
      [1, 5], [2, 6], [3, 7], [4, 8],
      [5, 6], [6, 7], [7, 8], [8, 5],
    ];
    const proj = verts.map(([x, y, z]) => project3D(x, y, z, yaw, pitch, cx, cy, sc));

    const glow = ctx.createRadialGradient(cx, cy, 4, cx, cy, sc * 1.45);
    glow.addColorStop(0, activeMat?.emissive > 0.3 ? 'rgba(201, 72, 68, 0.36)' : 'rgba(76, 134, 196, 0.3)');
    glow.addColorStop(1, 'rgba(0,0,0,0)');
    ctx.fillStyle = glow;
    ctx.beginPath();
    ctx.arc(cx, cy, sc * 1.45, 0, Math.PI * 2);
    ctx.fill();

    ctx.strokeStyle = activeMat?.baseColor ?? '#cbd5e1';
    ctx.lineWidth = 1.6;
    for (const [ia, ib] of edges) {
      ctx.beginPath();
      ctx.moveTo(proj[ia].sx, proj[ia].sy);
      ctx.lineTo(proj[ib].sx, proj[ib].sy);
      ctx.stroke();
    }
    for (const p of proj) {
      ctx.fillStyle = '#7db0e3';
      ctx.beginPath();
      ctx.arc(p.sx, p.sy, 2.5, 0, Math.PI * 2);
      ctx.fill();
    }
  } else if (state.workspace === 'music' || (state.workspace === 'overview' && state.project.kind === 'music')) {
    const cx = fw * 0.5;
    const cy = fh * 0.5;
    const bars = 40;
    const bw = (fw - 48) / bars;
    for (let i = 0; i < bars; i++) {
      const freq = Math.abs(Math.sin(t * 4.2 + i * 0.42)) * (0.35 + 0.65 * beatPulse);
      const bh = Math.max(5, freq * fh * 0.48);
      ctx.fillStyle = i % 4 === 0 ? '#c94844' : '#4c86c4';
      ctx.fillRect(24 + i * bw, cy + fh * 0.24 - bh, Math.max(2, bw - 3), bh);
    }
    ctx.fillStyle = '#e4e4ec';
    ctx.font = `600 ${Math.round(clamp(fw * 0.032, 13, 24))}px "JetBrains Mono", monospace`;
    ctx.textAlign = 'center';
    ctx.fillText(`${state.music.bpm} BPM · ${state.music.scaleLock}`, cx, fh * 0.28);
    ctx.textAlign = 'start';
  } else {
    // Edit / Motion / Color / Overview live composition
    const cx = fw * 0.5 + tf.x * sx;
    const cy = fh * 0.5 + tf.y * sy;
    ctx.save();
    ctx.globalAlpha = clamp(tf.opacity, 0, 1);
    ctx.translate(cx, cy);
    ctx.rotate((tf.rotationDeg * Math.PI) / 180);
    ctx.scale(tf.scale, tf.scale);

    // 3D CardRing preview
    const ringNode = state.motionNodes.find((n) => n.id === 'hero/ring');
    const radius = Number(ringNode?.props.radius ?? 3.4);
    const cardCount = 8;
    const rx = fw * 0.24 * (radius / 3.4);
    const ry = fh * 0.14;
    for (let i = 0; i < cardCount; i++) {
      const ang = t * 0.65 + (i / cardCount) * Math.PI * 2;
      const px = Math.cos(ang) * rx;
      const py = Math.sin(ang) * ry;
      const depth = (Math.sin(ang) + 1) * 0.5;
      const cw = (24 + depth * 22) * (fw / 640);
      const ch = (34 + depth * 30) * (fh / 360);
      ctx.fillStyle = `rgba(26, 33, 52, ${0.46 + depth * 0.48})`;
      ctx.strokeStyle = i % 2 === 0 ? 'rgba(92, 162, 232, 0.85)' : 'rgba(222, 86, 82, 0.8)';
      ctx.lineWidth = 1.25;
      ctx.beginPath();
      ctx.roundRect(px - cw * 0.5, py - ch * 0.5, cw, ch, 3);
      ctx.fill();
      ctx.stroke();

      // Inner accent highlight bar inside each card so Bloom & Halation catch specular edges
      ctx.fillStyle = i % 2 === 0 ? 'rgba(130, 198, 255, 0.34)' : 'rgba(244, 128, 124, 0.3)';
      ctx.fillRect(px - cw * 0.32, py - ch * 0.32, cw * 0.64, Math.max(1.5, ch * 0.1));
    }

    // Main hero title from motion node
    const titleNode = state.motionNodes.find((n) => n.id === 'hero/title');
    const fontSize = Number(titleNode?.props.fontSize ?? 56) * sx;
    const titleColor = String(titleNode?.props.color ?? '#eef2f8');
    ctx.fillStyle = titleColor;
    ctx.font = `700 ${Math.round(clamp(fontSize, 13, 52))}px "Segoe UI", sans-serif`;
    ctx.textAlign = 'center';
    ctx.fillText('world.execute(me);', 0, -fh * 0.15);

    ctx.fillStyle = 'rgba(186, 198, 218, 0.82)';
    ctx.font = `500 ${Math.round(clamp(fw * 0.017, 9, 13))}px "JetBrains Mono", monospace`;
    const playheadVidClip = state.timeline.clips.find((c) => {
      const tr = state.timeline.tracks.find((item) => item.id === c.trackId);
      return tr?.kind === 'video' && !tr.muted && t >= c.startSec && t < c.startSec + c.durationSec;
    });
    const activeClip =
      playheadVidClip ?? state.timeline.clips.find((c) => c.id === state.timeline.selectedClipId);
    ctx.fillText(activeClip ? activeClip.label : state.project.name, 0, fh * 0.312);
    ctx.textAlign = 'start';
    ctx.restore();

    // AE Visual Layers at exact project coordinates
    const aeLayers = state.editInspector.aeLayers ?? [];
    for (const rawLayer of aeLayers) {
      if (!rawLayer.enabled) continue;
      if (t < rawLayer.startSec || t > rawLayer.endSec) continue;
      const layer =
        optimisticAeLayer && optimisticAeLayer.id === rawLayer.id
          ? { ...rawLayer, ...optimisticAeLayer }
          : rawLayer;

      const lx = layer.x * sx;
      const ly = layer.y * sy;
      const lw = layer.width * sx;
      const lh = layer.height * sy;

      ctx.save();
      ctx.translate(lx, ly);
      ctx.rotate((layer.rotationDeg * Math.PI) / 180);

      if (layer.kind === 'glass') {
        ctx.fillStyle = 'rgba(255, 255, 255, 0.14)';
        ctx.strokeStyle = 'rgba(255, 255, 255, 0.38)';
        ctx.lineWidth = 1.2;
        ctx.beginPath();
        ctx.roundRect(-lw * 0.5, -lh * 0.5, lw, lh, 8);
        ctx.fill();
        ctx.stroke();
      } else if (layer.kind === 'shape') {
        ctx.strokeStyle = layer.color || '#7db0e3';
        ctx.lineWidth = Math.max(1.5, (layer.strokeWidth ?? 4) * sx);
        ctx.beginPath();
        ctx.arc(0, 0, Math.max(10, lw * 0.35), 0, Math.PI * 2);
        ctx.stroke();
      } else {
        const fs = Math.max(11, (layer.fontSize ?? 72) * sx);
        ctx.fillStyle = layer.color || '#ffffff';
        ctx.font = `700 ${Math.round(fs)}px "Segoe UI", "Microsoft YaHei UI", sans-serif`;
        ctx.textAlign = 'center';
        ctx.textBaseline = 'middle';
        ctx.fillText(layer.text || layer.name || 'AE 文字', 0, 0);
        ctx.textAlign = 'start';
        ctx.textBaseline = 'alphabetic';
      }
      ctx.restore();
    }

    // Active Subtitle Cue burn-in
    const activeSub = state.timeline.clips.find((c) => {
      const tr = state.timeline.tracks.find((trItem) => trItem.id === c.trackId);
      return tr?.kind === 'subtitle' && !tr.muted && t >= c.startSec && t <= c.startSec + c.durationSec;
    });
    if (activeSub) {
      const subFont = Math.round(clamp(fw * 0.024, 11, 20));
      ctx.font = `600 ${subFont}px "Segoe UI", "Microsoft YaHei UI", sans-serif`;
      const subW = Math.min(fw * 0.86, ctx.measureText(activeSub.label).width + 24);
      const subH = subFont + 12;
      const subX = (fw - subW) * 0.5;
      const subY = fh - subH - Math.max(12, fh * 0.055);
      ctx.fillStyle = 'rgba(10, 12, 16, 0.76)';
      ctx.beginPath();
      ctx.roundRect(subX, subY, subW, subH, 4);
      ctx.fill();
      ctx.fillStyle = '#f4f6fa';
      ctx.textAlign = 'center';
      ctx.textBaseline = 'middle';
      ctx.fillText(activeSub.label, fw * 0.5, subY + subH * 0.5 + 0.5);
      ctx.textAlign = 'start';
      ctx.textBaseline = 'alphabetic';
    }
  }
}

export const MockViewportCanvas: React.FC<MockViewportCanvasProps> = ({
  state,
  orbit,
  optimisticClipTransform,
  optimisticAeLayer,
  abCompareEnabled = false,
  abSplitRatio = 0.5,
}) => {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const sceneBufRef = useRef<HTMLCanvasElement | null>(null);
  const fxBufRef = useRef<HTMLCanvasElement | null>(null);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const parent = canvas.parentElement;
    if (!parent) return;

    if (!sceneBufRef.current) sceneBufRef.current = document.createElement('canvas');
    if (!fxBufRef.current) fxBufRef.current = document.createElement('canvas');

    const render = () => {
      const rect = parent.getBoundingClientRect();
      // Prefer layout clientWidth/clientHeight so outer CSS zoom transform never skews frameRect alignment
      const w = Math.max(120, Math.floor(parent.clientWidth || rect.width));
      const h = Math.max(90, Math.floor(parent.clientHeight || rect.height));
      const dpr = Math.min(2, window.devicePixelRatio || 1);
      if (canvas.width !== Math.floor(w * dpr) || canvas.height !== Math.floor(h * dpr)) {
        canvas.width = Math.floor(w * dpr);
        canvas.height = Math.floor(h * dpr);
      }
      const ctx = canvas.getContext('2d');
      if (!ctx) return;

      const { grade, vectorMask } = state.editInspector;
      const pfx: CompPostFxState = { ...DEFAULT_POSTFX, ...(state.editInspector.postFx ?? {}) };

      const { fx, fy, fw, fh } = computeContainFrameRect(w, h, state.project.width, state.project.height);
      const sx = fw / Math.max(1, state.project.width);

      // Prepare crisp offscreen base scene buffer (exact frame size at DPR)
      const sceneBuf = sceneBufRef.current!;
      const bufW = Math.max(2, Math.round(fw * dpr));
      const bufH = Math.max(2, Math.round(fh * dpr));
      if (sceneBuf.width !== bufW || sceneBuf.height !== bufH) {
        sceneBuf.width = bufW;
        sceneBuf.height = bufH;
      }
      const sctx = sceneBuf.getContext('2d');
      if (!sctx) return;
      sctx.save();
      sctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      sctx.clearRect(0, 0, fw, fh);
      renderBaseScene(sctx, fw, fh, state, orbit, optimisticClipTransform, optimisticAeLayer);
      sctx.restore();

      ctx.save();
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);

      // Calm neutral stage well
      ctx.fillStyle = '#0d0e11';
      ctx.fillRect(0, 0, w, h);

      // Frame clip
      ctx.save();
      ctx.beginPath();
      ctx.roundRect(fx, fy, fw, fh, 3);
      ctx.clip();

      const splitRatio = clamp(abSplitRatio, 0.02, 0.98);
      const splitX = fx + fw * splitRatio;

      // ── LEFT SLICE (RAW / UNGRADED) when A/B Compare is active ──
      if (abCompareEnabled) {
        ctx.save();
        ctx.beginPath();
        ctx.rect(fx, fy, Math.max(0, splitX - fx), fh);
        ctx.clip();
        // Authentic flat Log/Rec.709 ungraded preview (lower contrast & neutral saturation, zero PostFX)
        ctx.filter = 'brightness(0.95) contrast(0.86) saturate(0.72)';
        ctx.drawImage(sceneBuf, 0, 0, bufW, bufH, fx, fy, fw, fh);
        ctx.filter = 'none';
        ctx.restore();
      }

      // ── RIGHT SLICE (or FULL FRAME) — Full Color Grade + PostFX ──
      ctx.save();
      if (abCompareEnabled) {
        ctx.beginPath();
        ctx.rect(splitX, fy, Math.max(0, fx + fw - splitX), fh);
        ctx.clip();
      }

      // 1. Exposure + 3-Way Luma + Contrast + Saturation + Tint filter pass
      const gammaMean = (grade.gamma[0] + grade.gamma[1] + grade.gamma[2]) / 3;
      const gainMean = (grade.gain[0] + grade.gain[1] + grade.gain[2]) / 3;
      const liftMean = (grade.lift[0] + grade.lift[1] + grade.lift[2]) / 3;
      const brightFactor = clamp(
        pfx.exposure * (0.45 + 0.55 * gammaMean) * (0.4 + 0.6 * gainMean) + liftMean * 0.38,
        0.18,
        2.8,
      );
      const contrastFactor = clamp(grade.contrast, 0.3, 2.5);
      const satFactor = clamp(grade.saturation, 0, 2.6);
      const hueDeg = clamp(-grade.tint * 24, -36, 36);

      ctx.filter = `brightness(${brightFactor.toFixed(3)}) contrast(${contrastFactor.toFixed(3)}) saturate(${satFactor.toFixed(3)}) hue-rotate(${hueDeg.toFixed(1)}deg)`;
      ctx.drawImage(sceneBuf, 0, 0, bufW, bufH, fx, fy, fw, fh);
      ctx.filter = 'none';

      // 2. Color Wheel (Lift / Gamma / Gain) & Temperature/Tint Chromatic Cast
      const rCast = (grade.gain[0] - 1) * 1.1 + (grade.gamma[0] - 1) * 0.75 + grade.lift[0] * 1.2 + grade.temperature * 0.8;
      const gCast = (grade.gain[1] - 1) * 1.1 + (grade.gamma[1] - 1) * 0.75 + grade.lift[1] * 1.2 - grade.tint * 0.65;
      const bCast = (grade.gain[2] - 1) * 1.1 + (grade.gamma[2] - 1) * 0.75 + grade.lift[2] * 1.2 - grade.temperature * 0.8;
      const castMag = Math.max(Math.abs(rCast), Math.abs(gCast), Math.abs(bCast));

      if (castMag > 0.015) {
        const tintR = Math.round(clamp(128 + rCast * 140, 20, 255));
        const tintG = Math.round(clamp(128 + gCast * 140, 20, 255));
        const tintB = Math.round(clamp(128 + bCast * 140, 20, 255));
        ctx.save();
        ctx.globalCompositeOperation = 'soft-light';
        ctx.globalAlpha = clamp(castMag * 0.55, 0.04, 0.65);
        ctx.fillStyle = `rgb(${tintR}, ${tintG}, ${tintB})`;
        ctx.fillRect(fx, fy, fw, fh);
        ctx.restore();

        // Lift shadow veil when Lift wheel is raised
        const liftPosR = Math.max(0, grade.lift[0]);
        const liftPosG = Math.max(0, grade.lift[1]);
        const liftPosB = Math.max(0, grade.lift[2]);
        const liftMax = Math.max(liftPosR, liftPosG, liftPosB);
        if (liftMax > 0.015) {
          ctx.save();
          ctx.globalCompositeOperation = 'screen';
          ctx.globalAlpha = clamp(liftMax * 0.45, 0.02, 0.35);
          ctx.fillStyle = `rgb(${Math.round(clamp(liftPosR * 255, 0, 255))}, ${Math.round(clamp(liftPosG * 255, 0, 255))}, ${Math.round(clamp(liftPosB * 255, 0, 255))})`;
          ctx.fillRect(fx, fy, fw, fh);
          ctx.restore();
        }
      }

      // 3. Radial Blur (subtle concentric optical zoom streak)
      if (pfx.radialBlurStrength > 0.02) {
        ctx.save();
        ctx.globalCompositeOperation = 'screen';
        const steps = [1.016, 1.034, 1.054];
        for (let i = 0; i < steps.length; i++) {
          const z = steps[i];
          const zw = fw * z;
          const zh = fh * z;
          ctx.globalAlpha = clamp(pfx.radialBlurStrength * (0.14 - i * 0.03), 0.02, 0.16);
          ctx.drawImage(sceneBuf, 0, 0, bufW, bufH, fx - (zw - fw) * 0.5, fy - (zh - fh) * 0.5, zw, zh);
        }
        ctx.restore();
      }

      // Helper for channel-multiplied optical effects (Chromatic Aberration & Film Halation)
      const needsFxBuf = pfx.chromaticAberrationPx > 0.08 || pfx.halationStrength > 0.02;
      let fxBuf: HTMLCanvasElement | null = null;
      let fctx: CanvasRenderingContext2D | null = null;
      if (needsFxBuf) {
        fxBuf = fxBufRef.current!;
        const fxW = Math.max(2, Math.round(fw));
        const fxH = Math.max(2, Math.round(fh));
        if (fxBuf.width !== fxW || fxBuf.height !== fxH) {
          fxBuf.width = fxW;
          fxBuf.height = fxH;
        }
        fctx = fxBuf.getContext('2d');
      }

      // 4. Chromatic Aberration (optical Red/Cyan RGB fringe separation)
      if (pfx.chromaticAberrationPx > 0.08 && fxBuf && fctx) {
        const caShift = clamp(pfx.chromaticAberrationPx * Math.max(0.95, sx * 2.1), 0.7, 14);
        const caAlpha = clamp(0.16 + pfx.chromaticAberrationPx * 0.06, 0.16, 0.56);

        // Red-shifted fringe (+caShift)
        fctx.save();
        fctx.globalCompositeOperation = 'source-over';
        fctx.clearRect(0, 0, fxBuf.width, fxBuf.height);
        fctx.drawImage(sceneBuf, 0, 0, bufW, bufH, 0, 0, fxBuf.width, fxBuf.height);
        fctx.globalCompositeOperation = 'multiply';
        fctx.fillStyle = '#ff1c30';
        fctx.fillRect(0, 0, fxBuf.width, fxBuf.height);
        fctx.restore();

        ctx.save();
        ctx.globalCompositeOperation = 'screen';
        ctx.globalAlpha = caAlpha;
        ctx.drawImage(fxBuf, 0, 0, fxBuf.width, fxBuf.height, fx + caShift, fy, fw, fh);

        // Cyan-shifted fringe (-caShift)
        fctx.save();
        fctx.globalCompositeOperation = 'source-over';
        fctx.clearRect(0, 0, fxBuf.width, fxBuf.height);
        fctx.drawImage(sceneBuf, 0, 0, bufW, bufH, 0, 0, fxBuf.width, fxBuf.height);
        fctx.globalCompositeOperation = 'multiply';
        fctx.fillStyle = '#00c8ff';
        fctx.fillRect(0, 0, fxBuf.width, fxBuf.height);
        fctx.restore();

        ctx.drawImage(fxBuf, 0, 0, fxBuf.width, fxBuf.height, fx - caShift, fy, fw, fh);
        ctx.restore();
      }

      // 5. Film Halation (Kodak crimson-amber highlight scatter)
      if (pfx.halationStrength > 0.02 && fxBuf && fctx) {
        fctx.save();
        fctx.globalCompositeOperation = 'source-over';
        fctx.clearRect(0, 0, fxBuf.width, fxBuf.height);
        fctx.drawImage(sceneBuf, 0, 0, bufW, bufH, 0, 0, fxBuf.width, fxBuf.height);
        fctx.globalCompositeOperation = 'multiply';
        fctx.fillStyle = '#ff431c';
        fctx.fillRect(0, 0, fxBuf.width, fxBuf.height);
        fctx.restore();

        const halBlur = clamp(5 + pfx.halationStrength * 14, 4, 24);
        ctx.save();
        ctx.globalCompositeOperation = 'screen';
        ctx.globalAlpha = clamp(pfx.halationStrength * 0.68, 0.05, 0.85);
        ctx.filter = `blur(${halBlur.toFixed(1)}px) brightness(${(1.1 + pfx.halationStrength * 0.65).toFixed(2)}) contrast(1.55)`;
        ctx.drawImage(fxBuf, 0, 0, fxBuf.width, fxBuf.height, fx, fy, fw, fh);
        ctx.filter = 'none';
        ctx.restore();
      }

      // 6. HDR Bloom (silky Kawase-like luminous highlight glow)
      if (pfx.bloomIntensity > 0.02) {
        const bloomBlur = clamp(4 + pfx.bloomIntensity * 13, 4, 28);
        ctx.save();
        ctx.globalCompositeOperation = 'screen';
        ctx.globalAlpha = clamp(pfx.bloomIntensity * 0.56, 0.04, 0.88);
        ctx.filter = `blur(${bloomBlur.toFixed(1)}px) brightness(${(1.05 + pfx.bloomIntensity * 0.5).toFixed(2)}) contrast(1.4)`;
        ctx.drawImage(sceneBuf, 0, 0, bufW, bufH, fx, fy, fw, fh);
        ctx.filter = 'none';
        ctx.restore();
      }

      // 7. Deterministic Film Grain (zero random seeking drift)
      if (pfx.filmGrain > 0.02) {
        const count = Math.round(clamp(pfx.filmGrain * 260, 12, 260));
        const frameSeed = state.transport.frame * 97 + 13;
        ctx.save();
        for (let i = 0; i < count; i++) {
          const gx = fx + deterministicRand(frameSeed + i * 3.1) * fw;
          const gy = fy + deterministicRand(frameSeed + i * 7.3 + 19) * fh;
          const light = deterministicRand(frameSeed + i * 11.7) > 0.5;
          ctx.fillStyle = light
            ? `rgba(255, 255, 255, ${clamp(pfx.filmGrain * 0.24, 0.03, 0.22)})`
            : `rgba(0, 0, 0, ${clamp(pfx.filmGrain * 0.28, 0.03, 0.25)})`;
          ctx.fillRect(gx, gy, 1.3, 1.3);
        }
        ctx.restore();
      }

      // 8. PostFX Vignette & Scanlines
      if (pfx.vignette > 0.02) {
        const vg = ctx.createRadialGradient(fx + fw * 0.5, fy + fh * 0.5, fw * 0.26, fx + fw * 0.5, fy + fh * 0.5, fw * 0.66);
        vg.addColorStop(0, 'rgba(0,0,0,0)');
        vg.addColorStop(1, `rgba(0,0,0,${clamp(pfx.vignette * 0.8, 0, 0.78)})`);
        ctx.fillStyle = vg;
        ctx.fillRect(fx, fy, fw, fh);
      }
      if (pfx.scanlines > 0.04) {
        ctx.fillStyle = `rgba(0,0,0,${clamp(pfx.scanlines * 0.26, 0, 0.24)})`;
        for (let syLine = fy; syLine < fy + fh; syLine += 4) {
          ctx.fillRect(fx, syLine, fw, 1);
        }
      }

      ctx.restore(); // end graded slice clip

      // Subtle A/B split seam right inside canvas so snapshots also reflect split state
      if (abCompareEnabled) {
        ctx.save();
        ctx.strokeStyle = 'rgba(240, 244, 250, 0.65)';
        ctx.lineWidth = 1;
        ctx.beginPath();
        ctx.moveTo(Math.round(splitX) + 0.5, fy);
        ctx.lineTo(Math.round(splitX) + 0.5, fy + fh);
        ctx.stroke();
        ctx.restore();
      }

      // Vector Mask preview
      if (vectorMask.shape !== 'none') {
        ctx.save();
        ctx.strokeStyle = 'rgba(110, 196, 173, 0.85)';
        ctx.lineWidth = 1.4;
        ctx.setLineDash([5, 4]);
        const mx = fx + vectorMask.cx * fw;
        const my = fy + vectorMask.cy * fh;
        const rx = vectorMask.rx * fw;
        const ry = vectorMask.ry * fh;
        ctx.beginPath();
        if (vectorMask.shape === 'rect') ctx.rect(mx - rx, my - ry, rx * 2, ry * 2);
        else ctx.ellipse(mx, my, rx, ry, 0, 0, Math.PI * 2);
        ctx.stroke();
        ctx.restore();
      }

      ctx.restore(); // end frame clip

      // Crisp 1px presentation frame border
      ctx.strokeStyle = 'rgba(255, 255, 255, 0.1)';
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.roundRect(fx + 0.5, fy + 0.5, fw - 1, fh - 1, 3);
      ctx.stroke();

      ctx.restore();
    };

    render();
    const ro = new ResizeObserver(render);
    ro.observe(parent);
    return () => ro.disconnect();
  }, [state, orbit, optimisticClipTransform, optimisticAeLayer, abCompareEnabled, abSplitRatio]);

  return <canvas ref={canvasRef} className="mock-stage-canvas" />;
};
