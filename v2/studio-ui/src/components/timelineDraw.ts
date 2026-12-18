import type { TimelineClip, TimelineState } from '../ipc/types';
import type { StudioTheme } from './TopBar';

export const RULER_H = 26;
export const TRACK_H = 36;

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
  fps: number;
  pxPerSec: number;
  beatSec: number;
  durationSec: number;
  drag: TimelineDrag | null;
  hoverSec: number | null;
  hoverClipId: string | null;
  theme: StudioTheme;
}

function fmtResolveRulerTc(sec: number, fps: number): string {
  const safeFps = Math.max(1, Math.round(fps));
  const totalFrames = Math.max(0, Math.round(sec * safeFps));
  const ff = totalFrames % safeFps;
  const totalSec = Math.floor(totalFrames / safeFps);
  const ss = totalSec % 60;
  const mm = Math.floor(totalSec / 60) % 60;
  const hh = 1 + Math.floor(totalSec / 3600);
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${pad(hh)}:${pad(mm)}:${pad(ss)}:${pad(ff)}`;
}

export function drawTimelineCanvas({
  canvas,
  width,
  height,
  timeline,
  playheadSec,
  fps,
  pxPerSec,
  beatSec,
  durationSec,
  drag,
  hoverSec,
  hoverClipId,
  theme,
}: DrawTimelineArgs): void {
  const dpr = window.devicePixelRatio || 1;
  canvas.width = Math.floor(width * dpr);
  canvas.height = Math.floor(height * dpr);
  const ctx = canvas.getContext('2d');
  if (!ctx) return;

  const isLight = theme === 'light';
  const pal = isLight
    ? {
        bg: '#F2F2EE',
        ruler: '#EAE9E3',
        rulerBorder: 'rgba(17,21,32,0.1)',
        rowEven: '#F6F6F2',
        rowOdd: '#EFEFE9',
        rowBorder: 'rgba(17,21,32,0.07)',
        barLine: 'rgba(2,132,199,0.14)',
        beatLine: 'rgba(17,21,32,0.045)',
        tickBar: '#768299',
        tickSub: '#C5C7C0',
        tickText: '#4A5568',
        markerBg: 'rgba(255,255,255,0.92)',
        clipText: '#111520',
        mutedOverlay: 'rgba(242,242,238,0.58)',
        playhead: '#0284C7',
        hoverLine: 'rgba(17,21,32,0.28)',
        hoverPillBg: '#111520',
        hoverPillText: '#FFFFFF',
      }
    : {
        bg: '#17171a',
        ruler: '#202024',
        rulerBorder: '#313138',
        rowEven: '#19191d',
        rowOdd: '#1d1d22',
        rowBorder: '#2a2a31',
        barLine: 'rgba(255,255,255,0.09)',
        beatLine: 'rgba(255,255,255,0.032)',
        tickBar: '#7c7c88',
        tickSub: '#3c3c45',
        tickText: '#9a9aa4',
        markerBg: 'rgba(34,34,40,0.95)',
        clipText: '#ececf0',
        mutedOverlay: 'rgba(20,20,24,0.62)',
        playhead: '#E03E3E',
        hoverLine: 'rgba(255,255,255,0.22)',
        hoverPillBg: '#2b2b31',
        hoverPillText: '#ececf0',
      };

  ctx.save();
  ctx.scale(dpr, dpr);

  ctx.fillStyle = pal.bg;
  ctx.fillRect(0, 0, width, height);

  // Ruler
  ctx.fillStyle = pal.ruler;
  ctx.fillRect(0, 0, width, RULER_H);
  ctx.strokeStyle = pal.rulerBorder;
  ctx.beginPath();
  ctx.moveTo(0, RULER_H + 0.5);
  ctx.lineTo(width, RULER_H + 0.5);
  ctx.stroke();

  // BPM beat grid ticks
  const maxVisSec = Math.min(durationSec + 2, width / pxPerSec + 1);
  for (let b = 0; b * beatSec <= maxVisSec; b++) {
    const x = Math.round(b * beatSec * pxPerSec) + 0.5;
    const isBar = b % 4 === 0;
    ctx.strokeStyle = isBar ? pal.barLine : pal.beatLine;
    ctx.beginPath();
    ctx.moveTo(x, RULER_H);
    ctx.lineTo(x, height);
    ctx.stroke();

    ctx.strokeStyle = isBar ? pal.tickBar : pal.tickSub;
    ctx.beginPath();
    ctx.moveTo(x, isBar ? 9 : 18);
    ctx.lineTo(x, RULER_H);
    ctx.stroke();

    if (isBar && pxPerSec >= 24) {
      ctx.fillStyle = pal.tickText;
      ctx.font = '10px "JetBrains Mono", Consolas, monospace';
      ctx.fillText(fmtResolveRulerTc(b * beatSec, fps), x + 4, 12);
    }
  }

  // Section markers
  for (const m of timeline.markers) {
    const mx = m.timeSec * pxPerSec;
    ctx.fillStyle = m.color;
    ctx.fillRect(mx, 14, 2, RULER_H - 14);
    ctx.font = '600 9.5px "Inter", "Segoe UI", sans-serif';
    const lw = ctx.measureText(m.label).width + 10;
    ctx.fillStyle = pal.markerBg;
    ctx.beginPath();
    ctx.roundRect(mx + 3, 13, lw, 13, 4);
    ctx.fill();
    ctx.fillStyle = m.color;
    ctx.fillText(m.label, mx + 7, 22.5);
  }

  // Track rows
  timeline.tracks.forEach((tr, idx) => {
    const y = RULER_H + idx * TRACK_H;
    ctx.fillStyle = idx % 2 === 0 ? pal.rowEven : pal.rowOdd;
    ctx.fillRect(0, y, width, TRACK_H);
    if (tr.muted) {
      ctx.fillStyle = pal.mutedOverlay;
      ctx.fillRect(0, y, width, TRACK_H);
    }
    ctx.strokeStyle = pal.rowBorder;
    ctx.beginPath();
    ctx.moveTo(0, y + TRACK_H + 0.5);
    ctx.lineTo(width, y + TRACK_H + 0.5);
    ctx.stroke();
  });

  // Clips + Stereo PCM waveforms + Crisp Left/Right Trim Handles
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
    const cw = Math.max(10, durSec * pxPerSec);
    const y = RULER_H + trackIdx * TRACK_H + 4;
    const ch = TRACK_H - 8;
    const isSel = timeline.selectedClipId === clip.id;
    const isHover = hoverClipId === clip.id;

    ctx.save();
    ctx.beginPath();
    ctx.roundRect(x, y, cw, ch, 3);
    ctx.fillStyle = isLight ? `${clip.color}2a` : `${clip.color}42`;
    ctx.fill();
    ctx.lineWidth = isSel ? 1.5 : isHover ? 1.2 : 1;
    ctx.strokeStyle = isSel ? '#f05252' : isHover ? '#d4d4dc' : `${clip.color}aa`;
    ctx.stroke();
    ctx.clip();

    // Top accent bar
    ctx.fillStyle = clip.color;
    ctx.fillRect(x, y, cw, 3);

    // Stereo waveform
    if (clip.waveform && clip.waveform.left.length > 0) {
      const { left, right } = clip.waveform;
      const midY = y + ch * 0.58;
      const amp = ch * 0.34;
      const bars = Math.min(left.length, Math.max(12, Math.floor(cw / 2.6)));
      const stepX = cw / bars;
      for (let i = 0; i < bars; i++) {
        const si = Math.floor((i / bars) * left.length);
        const lv = (left[si] ?? 0) * amp;
        const rv = (right[si] ?? lv) * amp;
        ctx.fillStyle = isLight ? 'rgba(2, 132, 199, 0.55)' : 'rgba(56, 189, 248, 0.58)';
        ctx.fillRect(x + i * stepX, midY - lv, Math.max(1, stepX - 0.9), lv);
        ctx.fillStyle = isLight ? 'rgba(5, 150, 105, 0.48)' : 'rgba(52, 211, 153, 0.48)';
        ctx.fillRect(x + i * stepX, midY, Math.max(1, stepX - 0.9), rv);
      }
    }

    if (clip.transitionIn) {
      ctx.fillStyle = 'rgba(225, 29, 72, 0.42)';
      ctx.beginPath();
      ctx.moveTo(x, y);
      ctx.lineTo(x + Math.min(26, cw * 0.28), y);
      ctx.lineTo(x, y + ch);
      ctx.closePath();
      ctx.fill();
    }

    // Crisp left/right trim grab handles on selected or hovered clips
    if ((isSel || isHover) && cw >= 26) {
      ctx.fillStyle = isSel ? pal.playhead : 'rgba(255,255,255,0.45)';
      ctx.beginPath();
      ctx.roundRect(x + 2, y + 6, 3, ch - 10, 2);
      ctx.roundRect(x + cw - 5, y + 6, 3, ch - 10, 2);
      ctx.fill();
    }

    ctx.fillStyle = pal.clipText;
    ctx.font = '500 10.5px "Inter", "Segoe UI", sans-serif';
    ctx.fillText(clip.label, x + (isSel || isHover ? 9 : 7), y + 15);
    if (clip.hasOverride) {
      ctx.fillStyle = '#E11D48';
      ctx.beginPath();
      ctx.arc(x + cw - 10, y + 10, 3.2, 0, Math.PI * 2);
      ctx.fill();
    }
    ctx.restore();
  }

  // Hover timecode crosshair + floating pill on ruler
  if (hoverSec !== null && !drag) {
    const hx = hoverSec * pxPerSec;
    ctx.save();
    ctx.strokeStyle = pal.hoverLine;
    ctx.lineWidth = 1;
    ctx.setLineDash([3, 3]);
    ctx.beginPath();
    ctx.moveTo(hx + 0.5, RULER_H);
    ctx.lineTo(hx + 0.5, height);
    ctx.stroke();
    ctx.setLineDash([]);

    const label = fmtResolveRulerTc(hoverSec, fps);
    ctx.font = '600 9.5px "JetBrains Mono", monospace';
    const tw = ctx.measureText(label).width + 10;
    const px = Math.max(4, Math.min(width - tw - 4, hx - tw * 0.5));
    ctx.fillStyle = pal.hoverPillBg;
    ctx.beginPath();
    ctx.roundRect(px, 4, tw, 17, 5);
    ctx.fill();
    ctx.strokeStyle = pal.playhead;
    ctx.lineWidth = 1;
    ctx.stroke();
    ctx.fillStyle = pal.hoverPillText;
    ctx.fillText(label, px + 5, 15.5);
    ctx.restore();
  }

  // Glowing playhead
  const phX = playheadSec * pxPerSec;
  ctx.save();
  ctx.strokeStyle = pal.playhead;
  ctx.lineWidth = 1.6;
  ctx.shadowColor = pal.playhead;
  ctx.shadowBlur = 8;
  ctx.beginPath();
  ctx.moveTo(phX + 0.5, 0);
  ctx.lineTo(phX + 0.5, height);
  ctx.stroke();
  ctx.shadowBlur = 0;

  ctx.fillStyle = pal.playhead;
  ctx.beginPath();
  ctx.moveTo(phX - 6, 0);
  ctx.lineTo(phX + 6, 0);
  ctx.lineTo(phX + 6, 8);
  ctx.lineTo(phX, 14);
  ctx.lineTo(phX - 6, 8);
  ctx.closePath();
  ctx.fill();
  ctx.restore();

  ctx.restore();
}
