import React, { useEffect, useRef } from 'react';
import type { StudioState } from '../ipc/types';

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
}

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

export const MockViewportCanvas: React.FC<MockViewportCanvasProps> = ({
  state,
  orbit,
  optimisticClipTransform,
  optimisticAeLayer,
}) => {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const parent = canvas.parentElement;
    if (!parent) return;

    const render = () => {
      const rect = parent.getBoundingClientRect();
      const w = Math.max(120, Math.floor(rect.width));
      const h = Math.max(90, Math.floor(rect.height));
      const dpr = Math.min(2, window.devicePixelRatio || 1);
      if (canvas.width !== Math.floor(w * dpr) || canvas.height !== Math.floor(h * dpr)) {
        canvas.width = Math.floor(w * dpr);
        canvas.height = Math.floor(h * dpr);
      }
      const ctx = canvas.getContext('2d');
      if (!ctx) return;

      ctx.save();
      ctx.scale(dpr, dpr);

      const t = state.transport.seconds;
      const beatPhase = state.transport.beat % 1;
      const beatPulse = Math.pow(1 - beatPhase, 3);
      const { grade, vectorMask } = state.editInspector;
      const tf = optimisticClipTransform
        ? { ...state.editInspector.transform, ...optimisticClipTransform }
        : state.editInspector.transform;

      // Calm neutral stage well
      ctx.fillStyle = '#0d0e11';
      ctx.fillRect(0, 0, w, h);

      const { fx, fy, fw, fh } = computeContainFrameRect(w, h, state.project.width, state.project.height);
      const sx = fw / Math.max(1, state.project.width);
      const sy = fh / Math.max(1, state.project.height);

      // Frame clip
      ctx.save();
      ctx.beginPath();
      ctx.roundRect(fx, fy, fw, fh, 3);
      ctx.clip();

      // Dynamic color-graded backdrop reacting to Color Wheels & Temp/Tint
      const rShift = Math.round(clamp((grade.gain[0] - 1) * 90 + grade.temperature * 48 + grade.lift[0] * 70, -45, 55));
      const gShift = Math.round(clamp((grade.gamma[1] - 1) * 80 - grade.tint * 32, -40, 45));
      const bShift = Math.round(clamp((grade.gain[2] - 1) * 90 - grade.temperature * 48 + grade.lift[2] * 70, -45, 55));

      const bgGrad = ctx.createLinearGradient(fx, fy, fx + fw, fy + fh);
      bgGrad.addColorStop(0, `rgb(${clamp(16 + rShift, 6, 72)}, ${clamp(20 + gShift, 8, 68)}, ${clamp(32 + bShift, 12, 86)})`);
      bgGrad.addColorStop(1, `rgb(${clamp(9 + rShift * 0.5, 4, 48)}, ${clamp(11 + gShift * 0.5, 5, 44)}, ${clamp(20 + bShift * 0.5, 8, 56)})`);
      ctx.fillStyle = bgGrad;
      ctx.fillRect(fx, fy, fw, fh);

      // Subtle architectural grid
      ctx.strokeStyle = 'rgba(255, 255, 255, 0.035)';
      ctx.lineWidth = 1;
      const step = Math.max(20, fw / 18);
      for (let gx = fx; gx < fx + fw; gx += step) {
        ctx.beginPath();
        ctx.moveTo(gx, fy);
        ctx.lineTo(gx, fy + fh);
        ctx.stroke();
      }
      for (let gy = fy; gy < fy + fh; gy += step) {
        ctx.beginPath();
        ctx.moveTo(fx, gy);
        ctx.lineTo(fx + fw, gy);
        ctx.stroke();
      }

      if (state.workspace === 'forge3d' || (state.workspace === 'overview' && state.project.kind === 'model3d')) {
        // 3D viewport is always centered cleanly (never displaced by 2D clip transform!)
        const cx = fx + fw * 0.5;
        const cy = fy + fh * 0.5;
        const activeMat =
          state.forge3d.materials.find(
            (m) => m.id === state.forge3d.nodes.find((n) => n.id === state.forge3d.selectedNodeId)?.materialId,
          ) ?? state.forge3d.materials[0];
        const yaw = orbit.yaw + t * 0.5;
        const pitch = orbit.pitch + Math.sin(t * 0.8) * 0.08;
        const sc = Math.min(fw, fh) * 0.28 * orbit.zoom;

        ctx.strokeStyle = 'rgba(130, 146, 210, 0.16)';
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
        glow.addColorStop(0, activeMat?.emissive > 0.3 ? 'rgba(201, 72, 68, 0.34)' : 'rgba(76, 134, 196, 0.28)');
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
        const cx = fx + fw * 0.5;
        const cy = fy + fh * 0.5;
        const bars = 40;
        const bw = (fw - 48) / bars;
        for (let i = 0; i < bars; i++) {
          const freq = Math.abs(Math.sin(t * 4.2 + i * 0.42)) * (0.35 + 0.65 * beatPulse);
          const bh = Math.max(5, freq * fh * 0.48);
          ctx.fillStyle = i % 4 === 0 ? '#c94844' : '#4c86c4';
          ctx.fillRect(fx + 24 + i * bw, cy + fh * 0.24 - bh, Math.max(2, bw - 3), bh);
        }
        ctx.fillStyle = '#e4e4ec';
        ctx.font = `600 ${Math.round(clamp(fw * 0.032, 13, 24))}px "JetBrains Mono", monospace`;
        ctx.textAlign = 'center';
        ctx.fillText(`${state.music.bpm} BPM · ${state.music.scaleLock}`, cx, fy + fh * 0.28);
        ctx.textAlign = 'start';
      } else {
        // Edit / Motion / Color live composition with exact clip transform mapping
        const cx = fx + fw * 0.5 + tf.x * sx;
        const cy = fy + fh * 0.5 + tf.y * sy;
        ctx.save();
        ctx.globalAlpha = clamp(tf.opacity, 0, 1);
        ctx.translate(cx, cy);
        ctx.rotate((tf.rotationDeg * Math.PI) / 180);
        ctx.scale(tf.scale, tf.scale);

        // Soft 3D CardRing preview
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
          ctx.fillStyle = `rgba(22, 27, 42, ${0.42 + depth * 0.5})`;
          ctx.strokeStyle = i % 2 === 0 ? 'rgba(76, 134, 196, 0.7)' : 'rgba(201, 72, 68, 0.65)';
          ctx.lineWidth = 1.1;
          ctx.beginPath();
          ctx.roundRect(px - cw * 0.5, py - ch * 0.5, cw, ch, 3);
          ctx.fill();
          ctx.stroke();
        }

        // Main hero title from motion node
        const titleNode = state.motionNodes.find((n) => n.id === 'hero/title');
        const fontSize = Number(titleNode?.props.fontSize ?? 56) * sx;
        const titleColor = String(titleNode?.props.color ?? '#eef2f8');
        ctx.fillStyle = titleColor;
        ctx.font = `700 ${Math.round(clamp(fontSize, 13, 52))}px "Segoe UI", sans-serif`;
        ctx.textAlign = 'center';
        ctx.fillText('world.execute(me);', 0, -fh * 0.16);

        ctx.fillStyle = 'rgba(180, 192, 212, 0.8)';
        ctx.font = `500 ${Math.round(clamp(fw * 0.017, 9, 13))}px "JetBrains Mono", monospace`;
        const playheadVidClip = state.timeline.clips.find((c) => {
          const tr = state.timeline.tracks.find((item) => item.id === c.trackId);
          return tr?.kind === 'video' && !tr.muted && t >= c.startSec && t < c.startSec + c.durationSec;
        });
        const activeClip =
          playheadVidClip ?? state.timeline.clips.find((c) => c.id === state.timeline.selectedClipId);
        ctx.fillText(activeClip ? activeClip.label : state.project.name, 0, fh * 0.28);
        ctx.textAlign = 'start';
        ctx.restore();

        // Render AE Visual Layers at exact project coordinates!
        const aeLayers = state.editInspector.aeLayers ?? [];
        for (const rawLayer of aeLayers) {
          if (!rawLayer.enabled) continue;
          if (t < rawLayer.startSec || t > rawLayer.endSec) continue;
          const layer =
            optimisticAeLayer && optimisticAeLayer.id === rawLayer.id
              ? { ...rawLayer, ...optimisticAeLayer }
              : rawLayer;

          const lx = fx + layer.x * sx;
          const ly = fy + layer.y * sy;
          const lw = layer.width * sx;
          const lh = layer.height * sy;

          ctx.save();
          ctx.translate(lx, ly);
          ctx.rotate((layer.rotationDeg * Math.PI) / 180);

          if (layer.kind === 'glass') {
            ctx.fillStyle = 'rgba(255, 255, 255, 0.12)';
            ctx.strokeStyle = 'rgba(255, 255, 255, 0.35)';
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

        // Active Subtitle Cue burn-in (so Overview & Edit show the true exported subtitle!)
        const activeSub = state.timeline.clips.find((c) => {
          const tr = state.timeline.tracks.find((trItem) => trItem.id === c.trackId);
          return tr?.kind === 'subtitle' && !tr.muted && t >= c.startSec && t <= c.startSec + c.durationSec;
        });
        if (activeSub) {
          const subFont = Math.round(clamp(fw * 0.024, 11, 20));
          ctx.font = `600 ${subFont}px "Segoe UI", "Microsoft YaHei UI", sans-serif`;
          const subW = Math.min(fw * 0.86, ctx.measureText(activeSub.label).width + 24);
          const subH = subFont + 12;
          const subX = fx + (fw - subW) * 0.5;
          const subY = fy + fh - subH - Math.max(12, fh * 0.055);
          ctx.fillStyle = 'rgba(10, 12, 16, 0.72)';
          ctx.beginPath();
          ctx.roundRect(subX, subY, subW, subH, 4);
          ctx.fill();
          ctx.fillStyle = '#f4f6fa';
          ctx.textAlign = 'center';
          ctx.textBaseline = 'middle';
          ctx.fillText(activeSub.label, fx + fw * 0.5, subY + subH * 0.5 + 0.5);
          ctx.textAlign = 'start';
          ctx.textBaseline = 'alphabetic';
        }

        // PostFX Vignette & Scanlines preview (baked into final export look)
        const pfx = state.editInspector.postFx;
        if (pfx && pfx.vignette > 0.02) {
          const vg = ctx.createRadialGradient(fx + fw * 0.5, fy + fh * 0.5, fw * 0.28, fx + fw * 0.5, fy + fh * 0.5, fw * 0.66);
          vg.addColorStop(0, 'rgba(0,0,0,0)');
          vg.addColorStop(1, `rgba(0,0,0,${clamp(pfx.vignette * 0.78, 0, 0.75)})`);
          ctx.fillStyle = vg;
          ctx.fillRect(fx, fy, fw, fh);
        }
        if (pfx && pfx.scanlines > 0.04) {
          ctx.fillStyle = `rgba(0,0,0,${clamp(pfx.scanlines * 0.25, 0, 0.22)})`;
          for (let syLine = fy; syLine < fy + fh; syLine += 4) {
            ctx.fillRect(fx, syLine, fw, 1);
          }
        }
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
  }, [state, orbit, optimisticClipTransform, optimisticAeLayer]);

  return <canvas ref={canvasRef} className="mock-stage-canvas" />;
};
