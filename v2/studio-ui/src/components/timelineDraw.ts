import type { TimelineClip, TimelineState } from '../ipc/types';

export const RULER_H = 26;
export const TRACK_H = 38;

export type TimelineDrag =
  | { kind: 'scrub' }
  | { kind: 'move'; clip: TimelineClip; originSec: number; startMouseSec: number; previewSec: number }
  | { kind: 'trim'; clip: TimelineClip; edge: 'in' | 'out'; startMouseSec: number; previewDeltaSec: number };

interface DrawTimelineArgs {
  canvas: HTMLCanvasElement;
  width: number;
  height: number;
  timeline: TimelineState;
  playheadSec: number;
  pxPerSec: number;
  beatSec: number;
  durationSec: number;
  drag: TimelineDrag | null;
}

export function drawTimelineCanvas({
  canvas,
  width,
  height,
  timeline,
  playheadSec,
  pxPerSec,
  beatSec,
  durationSec,
  drag,
}: DrawTimelineArgs): void {
  const dpr = window.devicePixelRatio || 1;
  canvas.width = Math.floor(width * dpr);
  canvas.height = Math.floor(height * dpr);
  const ctx = canvas.getContext('2d');
  if (!ctx) return;

  ctx.save();
  ctx.scale(dpr, dpr);

  ctx.fillStyle = '#0B0D12';
  ctx.fillRect(0, 0, width, height);

  // Ruler
  ctx.fillStyle = '#111520';
  ctx.fillRect(0, 0, width, RULER_H);
  ctx.strokeStyle = '#1E2433';
  ctx.beginPath();
  ctx.moveTo(0, RULER_H + 0.5);
  ctx.lineTo(width, RULER_H + 0.5);
  ctx.stroke();

  // BPM beat grid ticks
  const maxVisSec = Math.min(durationSec + 2, width / pxPerSec + 1);
  for (let b = 0; b * beatSec <= maxVisSec; b++) {
    const x = Math.round(b * beatSec * pxPerSec) + 0.5;
    const isBar = b % 4 === 0;
    ctx.strokeStyle = isBar ? 'rgba(56,189,248,0.16)' : 'rgba(255,255,255,0.04)';
    ctx.beginPath();
    ctx.moveTo(x, RULER_H);
    ctx.lineTo(x, height);
    ctx.stroke();

    ctx.strokeStyle = isBar ? '#64708A' : '#2C354C';
    ctx.beginPath();
    ctx.moveTo(x, isBar ? 8 : 16);
    ctx.lineTo(x, RULER_H);
    ctx.stroke();

    if (isBar && pxPerSec >= 22) {
      ctx.fillStyle = '#7E8BA6';
      ctx.font = '10px "JetBrains Mono", Consolas, monospace';
      ctx.fillText(`${(b * beatSec).toFixed(1)}s`, x + 3, 12);
    }
  }

  // Section markers
  for (const m of timeline.markers) {
    const mx = m.timeSec * pxPerSec;
    ctx.fillStyle = m.color;
    ctx.fillRect(mx, 14, 2, RULER_H - 14);
    ctx.font = '600 9.5px "Inter", "Segoe UI", sans-serif';
    const lw = ctx.measureText(m.label).width + 8;
    ctx.fillStyle = 'rgba(19, 23, 34, 0.9)';
    ctx.fillRect(mx + 2, 13, lw, 12);
    ctx.fillStyle = m.color;
    ctx.fillText(m.label, mx + 5, 22);
  }

  // Track rows
  timeline.tracks.forEach((tr, idx) => {
    const y = RULER_H + idx * TRACK_H;
    ctx.fillStyle = idx % 2 === 0 ? '#0C0F16' : '#0F131C';
    ctx.fillRect(0, y, width, TRACK_H);
    if (tr.muted) {
      ctx.fillStyle = 'rgba(11, 13, 18, 0.52)';
      ctx.fillRect(0, y, width, TRACK_H);
    }
    ctx.strokeStyle = '#192030';
    ctx.beginPath();
    ctx.moveTo(0, y + TRACK_H + 0.5);
    ctx.lineTo(width, y + TRACK_H + 0.5);
    ctx.stroke();
  });

  // Clips + Stereo PCM waveforms
  for (const clip of timeline.clips) {
    const trackIdx = timeline.tracks.findIndex((t) => t.id === clip.trackId);
    if (trackIdx < 0) continue;

    let startSec = clip.startSec;
    let durSec = clip.durationSec;
    if (drag?.kind === 'move' && drag.clip.id === clip.id) startSec = drag.previewSec;
    else if (drag?.kind === 'trim' && drag.clip.id === clip.id) {
      if (drag.edge === 'out') durSec = Math.max(0.25, clip.durationSec + drag.previewDeltaSec);
      else {
        const clamped = Math.min(clip.durationSec - 0.25, drag.previewDeltaSec);
        startSec = Math.max(0, clip.startSec + clamped);
        durSec = clip.durationSec - clamped;
      }
    }

    const x = startSec * pxPerSec;
    const cw = Math.max(8, durSec * pxPerSec);
    const y = RULER_H + trackIdx * TRACK_H + 4;
    const ch = TRACK_H - 8;
    const isSel = timeline.selectedClipId === clip.id;

    ctx.save();
    ctx.beginPath();
    ctx.roundRect(x, y, cw, ch, 4);
    ctx.fillStyle = `${clip.color}33`;
    ctx.fill();
    ctx.lineWidth = isSel ? 1.6 : 1;
    ctx.strokeStyle = isSel ? '#38BDF8' : `${clip.color}AA`;
    ctx.stroke();
    ctx.clip();

    ctx.fillStyle = clip.color;
    ctx.fillRect(x, y, cw, 3);

    if (clip.waveform && clip.waveform.left.length > 0) {
      const { left, right } = clip.waveform;
      const midY = y + ch * 0.56;
      const amp = ch * 0.36;
      const bars = Math.min(left.length, Math.max(12, Math.floor(cw / 2.5)));
      const stepX = cw / bars;
      for (let i = 0; i < bars; i++) {
        const si = Math.floor((i / bars) * left.length);
        const lv = (left[si] ?? 0) * amp;
        const rv = (right[si] ?? lv) * amp;
        ctx.fillStyle = 'rgba(56, 189, 248, 0.55)';
        ctx.fillRect(x + i * stepX, midY - lv, Math.max(1, stepX - 0.8), lv);
        ctx.fillStyle = 'rgba(20, 184, 166, 0.5)';
        ctx.fillRect(x + i * stepX, midY, Math.max(1, stepX - 0.8), rv);
      }
    }

    if (clip.transitionIn) {
      ctx.fillStyle = 'rgba(225, 29, 72, 0.45)';
      ctx.beginPath();
      ctx.moveTo(x, y);
      ctx.lineTo(x + Math.min(26, cw * 0.3), y);
      ctx.lineTo(x, y + ch);
      ctx.closePath();
      ctx.fill();
    }

    ctx.fillStyle = '#EEF2F8';
    ctx.font = '500 10.5px "Inter", "Segoe UI", sans-serif';
    ctx.fillText(clip.label, x + 6, y + 14);
    if (clip.hasOverride) {
      ctx.fillStyle = '#E11D48';
      ctx.beginPath();
      ctx.arc(x + cw - 7, y + 9, 3, 0, Math.PI * 2);
      ctx.fill();
    }
    ctx.restore();
  }

  // Cyan playhead
  const phX = playheadSec * pxPerSec;
  ctx.strokeStyle = '#38BDF8';
  ctx.lineWidth = 1.5;
  ctx.beginPath();
  ctx.moveTo(phX + 0.5, 0);
  ctx.lineTo(phX + 0.5, height);
  ctx.stroke();

  ctx.fillStyle = '#38BDF8';
  ctx.beginPath();
  ctx.moveTo(phX - 6, 0);
  ctx.lineTo(phX + 6, 0);
  ctx.lineTo(phX + 6, 7);
  ctx.lineTo(phX, 13);
  ctx.lineTo(phX - 6, 7);
  ctx.closePath();
  ctx.fill();

  ctx.restore();
}
