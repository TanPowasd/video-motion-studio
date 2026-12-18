import React, { useEffect, useRef } from 'react';
import type { StudioState } from '../ipc/types';

interface MockViewportCanvasProps {
  state: StudioState;
  orbit: { yaw: number; pitch: number; zoom: number };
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

export const MockViewportCanvas: React.FC<MockViewportCanvasProps> = ({ state, orbit }) => {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const parent = canvas.parentElement;
    if (!parent) return;

    const render = () => {
      const rect = parent.getBoundingClientRect();
      const w = Math.max(120, Math.floor(rect.width));
      const h = Math.max(120, Math.floor(rect.height));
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
      const { grade, transform, vectorMask } = state.editInspector;

      // Subtle architectural letterbox stage
      ctx.fillStyle = '#07090F';
      ctx.fillRect(0, 0, w, h);

      // Compute 16:9 presentation frame
      const aspect = state.project.width / Math.max(1, state.project.height);
      const padX = 56;
      const padY = 58;
      let fw = Math.max(180, w - padX * 2);
      let fh = fw / aspect;
      if (fh > h - padY * 2) {
        fh = Math.max(120, h - padY * 2);
        fw = fh * aspect;
      }
      const fx = (w - fw) * 0.5;
      const fy = (h - fh) * 0.5 - 6;

      // Stage soft halo
      const halo = ctx.createRadialGradient(w * 0.5, h * 0.48, 20, w * 0.5, h * 0.48, Math.max(fw, fh) * 0.65);
      halo.addColorStop(0, 'rgba(56, 189, 248, 0.09)');
      halo.addColorStop(0.55, 'rgba(225, 29, 72, 0.05)');
      halo.addColorStop(1, 'rgba(7, 9, 15, 0)');
      ctx.fillStyle = halo;
      ctx.fillRect(0, 0, w, h);

      // Frame container clip
      ctx.save();
      ctx.beginPath();
      ctx.roundRect(fx, fy, fw, fh, 10);
      ctx.clip();

      // Dynamic color-graded backdrop reacting to Color Wheels & Temp/Tint
      const rShift = Math.round(clamp((grade.gain[0] - 1) * 90 + grade.temperature * 48 + grade.lift[0] * 70, -45, 55));
      const gShift = Math.round(clamp((grade.gamma[1] - 1) * 80 - grade.tint * 32, -40, 45));
      const bShift = Math.round(clamp((grade.gain[2] - 1) * 90 - grade.temperature * 48 + grade.lift[2] * 70, -45, 55));

      const bgGrad = ctx.createLinearGradient(fx, fy, fx + fw, fy + fh);
      bgGrad.addColorStop(0, `rgb(${clamp(14 + rShift, 6, 68)}, ${clamp(18 + gShift, 8, 64)}, ${clamp(30 + bShift, 12, 82)})`);
      bgGrad.addColorStop(1, `rgb(${clamp(8 + rShift * 0.5, 4, 48)}, ${clamp(10 + gShift * 0.5, 5, 44)}, ${clamp(18 + bShift * 0.5, 8, 56)})`);
      ctx.fillStyle = bgGrad;
      ctx.fillRect(fx, fy, fw, fh);

      // Subtle Swiss architectural coordinate grid
      ctx.strokeStyle = 'rgba(255, 255, 255, 0.04)';
      ctx.lineWidth = 1;
      const step = Math.max(24, fw / 18);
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

      const cx = fx + fw * 0.5 + transform.x * 0.25;
      const cy = fy + fh * 0.5 + transform.y * 0.25;

      if (state.workspace === 'forge3d') {
        const activeMat =
          state.forge3d.materials.find(
            (m) => m.id === state.forge3d.nodes.find((n) => n.id === state.forge3d.selectedNodeId)?.materialId,
          ) ?? state.forge3d.materials[0];
        const yaw = orbit.yaw + t * 0.7;
        const pitch = orbit.pitch + Math.sin(t * 0.9) * 0.12;
        const sc = Math.min(fw, fh) * 0.26 * orbit.zoom;

        // Perspective floor grid
        ctx.strokeStyle = 'rgba(167, 139, 250, 0.16)';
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

        // Sculpted dual-core mecha crystal/prism
        const verts: Array<[number, number, number]> = [
          [0, -1.25, 0],
          [0.95, -0.25, 0.95],
          [-0.95, -0.25, 0.95],
          [-0.95, -0.25, -0.95],
          [0.95, -0.25, -0.95],
          [0.62, 0.82, 0.62],
          [-0.62, 0.82, 0.62],
          [-0.62, 0.82, -0.62],
          [0.62, 0.82, -0.62],
        ];
        const edges: Array<[number, number]> = [
          [0, 1], [0, 2], [0, 3], [0, 4],
          [1, 2], [2, 3], [3, 4], [4, 1],
          [1, 5], [2, 6], [3, 7], [4, 8],
          [5, 6], [6, 7], [7, 8], [8, 5],
        ];
        const proj = verts.map(([x, y, z]) => project3D(x, y, z, yaw, pitch, cx, cy, sc));

        // Translucent PBR core fill
        ctx.fillStyle = `${activeMat?.baseColor ?? '#38BDF8'}44`;
        ctx.beginPath();
        ctx.moveTo(proj[0].sx, proj[0].sy);
        ctx.lineTo(proj[1].sx, proj[1].sy);
        ctx.lineTo(proj[5].sx, proj[5].sy);
        ctx.lineTo(proj[6].sx, proj[6].sy);
        ctx.lineTo(proj[2].sx, proj[2].sy);
        ctx.closePath();
        ctx.fill();

        // Emissive wireframe
        ctx.strokeStyle = activeMat && activeMat.emissive > 0.4 ? activeMat.baseColor : '#A78BFA';
        ctx.lineWidth = 1.6;
        ctx.shadowColor = activeMat?.baseColor ?? '#A78BFA';
        ctx.shadowBlur = 10 + (activeMat?.emissive ?? 0.4) * 10;
        for (const [a, b] of edges) {
          ctx.beginPath();
          ctx.moveTo(proj[a].sx, proj[a].sy);
          ctx.lineTo(proj[b].sx, proj[b].sy);
          ctx.stroke();
        }
        ctx.shadowBlur = 0;

        // Orbiting telemetry ring
        ctx.strokeStyle = 'rgba(56, 189, 248, 0.55)';
        ctx.lineWidth = 1;
        ctx.beginPath();
        ctx.ellipse(cx, cy + sc * 0.1, sc * 1.55, sc * 0.42, -0.18, 0, Math.PI * 2);
        ctx.stroke();
      } else if (state.workspace === 'music') {
        // Live beat-synced radial visualizer + oscilloscope ribbon
        const bars = 40;
        const barW = (fw * 0.72) / bars;
        const startX = fx + fw * 0.14;
        const baseY = fy + fh * 0.72;
        for (let i = 0; i < bars; i++) {
          const ch = state.music.channels[i % state.music.channels.length];
          const stepIdx = (Math.floor(state.transport.beat * 4) + i) % state.music.stepCount;
          const active = ch?.steps[stepIdx] ? 1 : 0.32;
          const wave = Math.abs(Math.sin(t * 4.5 + i * 0.36)) * (0.45 + beatPulse * 0.55);
          const bh = Math.max(6, fh * 0.38 * wave * active);
          ctx.fillStyle = ch?.color ?? '#38BDF8';
          ctx.globalAlpha = 0.78;
          ctx.beginPath();
          ctx.roundRect(startX + i * barW + 1, baseY - bh, Math.max(2, barW - 3), bh, 3);
          ctx.fill();
        }
        ctx.globalAlpha = 1;

        // Oscilloscope ribbon
        ctx.strokeStyle = '#38BDF8';
        ctx.lineWidth = 2;
        ctx.beginPath();
        for (let x = 0; x <= fw; x += 6) {
          const norm = x / fw;
          const amp = (14 + beatPulse * 24) * Math.sin(norm * Math.PI);
          const y = fy + fh * 0.32 + Math.sin(norm * 26 + t * 11) * amp;
          if (x === 0) ctx.moveTo(fx + x, y);
          else ctx.lineTo(fx + x, y);
        }
        ctx.stroke();

        ctx.fillStyle = 'rgba(241,244,250,0.85)';
        ctx.font = '600 11px "JetBrains Mono", monospace';
        ctx.fillText(`${state.music.bpm} BPM · ${state.music.scaleLock} · ${state.music.masterLufs.toFixed(1)} LUFS`, fx + 18, fy + 26);
      } else if (state.workspace === 'edit') {
        // Cinematic color-graded NLE monitor frame
        ctx.save();
        ctx.translate(cx, cy);
        ctx.rotate((transform.rotationDeg * Math.PI) / 180);
        ctx.scale(transform.scale, transform.scale);
        ctx.globalAlpha = clamp(transform.opacity, 0.1, 1);

        // Stylized cinema horizon & anamorphic flare
        const sunGrad = ctx.createRadialGradient(-fw * 0.12, -fh * 0.1, 6, -fw * 0.12, -fh * 0.1, fw * 0.45);
        sunGrad.addColorStop(0, `rgba(${clamp(244 + rShift, 150, 255)}, ${clamp(95 + gShift, 40, 220)}, ${clamp(130 + bShift, 60, 255)}, 0.75)`);
        sunGrad.addColorStop(0.45, `rgba(${clamp(56 + rShift, 10, 180)}, ${clamp(165 + gShift, 60, 240)}, ${clamp(245 + bShift, 110, 255)}, 0.25)`);
        sunGrad.addColorStop(1, 'rgba(0, 0, 0, 0)');
        ctx.fillStyle = sunGrad;
        ctx.fillRect(-fw * 0.5, -fh * 0.5, fw, fh);

        // Anamorphic streak
        ctx.fillStyle = 'rgba(56, 189, 248, 0.35)';
        ctx.fillRect(-fw * 0.44, -fh * 0.1, fw * 0.88, 2);

        // Architectural monolith silhouettes
        const shift = Math.sin(t * 0.8) * 14;
        ctx.fillStyle = 'rgba(10, 13, 22, 0.86)';
        ctx.strokeStyle = 'rgba(255, 255, 255, 0.14)';
        ctx.lineWidth = 1.2;
        ctx.beginPath();
        ctx.roundRect(-fw * 0.22 + shift, -fh * 0.24, fw * 0.16, fh * 0.48, 6);
        ctx.fill();
        ctx.stroke();

        ctx.beginPath();
        ctx.roundRect(fw * 0.04 - shift * 0.7, -fh * 0.16, fw * 0.22, fh * 0.36, 6);
        ctx.fill();
        ctx.stroke();

        ctx.restore();

        // Crop bars preview
        if (transform.cropLeft > 0) {
          const cw = fw * transform.cropLeft;
          ctx.fillStyle = '#040508';
          ctx.fillRect(fx, fy, cw, fh);
          ctx.fillRect(fx + fw - cw, fy, cw, fh);
        }

        // Vector mask outline preview
        if (vectorMask.shape !== 'none') {
          ctx.strokeStyle = '#38BDF8';
          ctx.lineWidth = 1.5;
          ctx.setLineDash([5, 4]);
          ctx.beginPath();
          if (vectorMask.shape === 'ellipse') {
            ctx.ellipse(fx + vectorMask.cx * fw, fy + vectorMask.cy * fh, vectorMask.rx * fw, vectorMask.ry * fh, 0, 0, Math.PI * 2);
          } else {
            ctx.rect(fx + (vectorMask.cx - vectorMask.rx) * fw, fy + (vectorMask.cy - vectorMask.ry) * fh, vectorMask.rx * 2 * fw, vectorMask.ry * 2 * fh);
          }
          ctx.stroke();
          ctx.setLineDash([]);
        }
      } else {
        // Motion Workspace: Swiss-Tech kinetic typography + orbiting CardRing
        const titleNode = state.motionNodes.find((n) => n.id === 'hero/title');
        const ringNode = state.motionNodes.find((n) => n.id === 'hero/ring');
        const ringRadius = Number(ringNode?.props.radius ?? 3.4);
        const fontSizeProp = Number(titleNode?.props.fontSize ?? 56);
        const titleColor = String(titleNode?.props.color ?? '#F1F4FA');
        const titleOpacity = Number(titleNode?.props.opacity ?? 1);

        const baseR = Math.min(fw, fh) * (0.22 + (ringRadius / 12) + beatPulse * 0.035);

        // Orbiting glowing rings
        ctx.strokeStyle = 'rgba(56, 189, 248, 0.45)';
        ctx.lineWidth = 1.6;
        ctx.beginPath();
        ctx.ellipse(cx, cy, baseR * 1.38, baseR * 0.56, t * 0.28, 0, Math.PI * 2);
        ctx.stroke();

        ctx.strokeStyle = 'rgba(225, 29, 72, 0.55)';
        ctx.lineWidth = 1.4;
        ctx.beginPath();
        ctx.ellipse(cx, cy, baseR * 1.12, baseR * 0.46, -t * 0.35 + 0.5, 0, Math.PI * 2);
        ctx.stroke();

        // Orbiting floating cards
        for (let i = 0; i < 8; i++) {
          const ang = t * 0.7 + (i / 8) * Math.PI * 2;
          const px = cx + Math.cos(ang) * baseR * 1.38;
          const py = cy + Math.sin(ang) * baseR * 0.56;
          ctx.fillStyle = i % 2 === 0 ? 'rgba(56, 189, 248, 0.22)' : 'rgba(225, 29, 72, 0.24)';
          ctx.strokeStyle = i % 2 === 0 ? '#38BDF8' : '#E11D48';
          ctx.lineWidth = 1;
          ctx.beginPath();
          ctx.roundRect(px - 14, py - 9, 28, 18, 4);
          ctx.fill();
          ctx.stroke();
        }

        // Kinetic Hero Title reacting live to Overrides
        ctx.save();
        ctx.globalAlpha = clamp(titleOpacity, 0.1, 1);
        ctx.fillStyle = titleColor;
        const scaledFont = clamp(fontSizeProp * (fw / 1100), 18, 52);
        ctx.font = `700 ${scaledFont.toFixed(0)}px "Inter", "Segoe UI", sans-serif`;
        ctx.textAlign = 'center';
        ctx.textBaseline = 'middle';
        ctx.shadowColor = 'rgba(56, 189, 248, 0.38)';
        ctx.shadowBlur = 18;
        ctx.fillText(state.project.name === 'world-execute-demo' ? 'world.execute(me);' : state.project.name.toUpperCase(), cx, cy - 8);
        ctx.shadowBlur = 0;
        ctx.font = '600 11px "JetBrains Mono", monospace';
        ctx.fillStyle = '#38BDF8';
        ctx.fillText(`FRAME ${String(state.transport.frame).padStart(4, '0')} · ${state.project.width}×${state.project.height} · ${state.transport.bpm} BPM`, cx, cy + scaledFont * 0.68);
        ctx.restore();
      }

      // Contrast & saturation subtle post overlay
      if (Math.abs(grade.contrast - 1) > 0.03) {
        ctx.fillStyle = grade.contrast > 1 ? `rgba(0, 0, 0, ${clamp((grade.contrast - 1) * 0.18, 0, 0.2)})` : `rgba(255, 255, 255, ${clamp((1 - grade.contrast) * 0.12, 0, 0.15)})`;
        ctx.fillRect(fx, fy, fw, fh);
      }

      ctx.restore();

      // Subtle architectural monitor frame border
      ctx.strokeStyle = 'rgba(255, 255, 255, 0.11)';
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.roundRect(fx + 0.5, fy + 0.5, fw - 1, fh - 1, 10);
      ctx.stroke();

      ctx.restore();
    };

    render();
    const ro = new ResizeObserver(render);
    ro.observe(parent);
    return () => ro.disconnect();
  }, [state, orbit]);

  return <canvas ref={canvasRef} className="mock-stage-canvas" aria-hidden="true" />;
};
