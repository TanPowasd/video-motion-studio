import type { InboxRequest, TimelineClip, TimelineState } from '../ipc/types';
import type { StudioTheme } from './TopBar';
import { formatTimecode } from './ViewportHud';

export const RULER_H = 24;
export const TRACK_H = 38;

export type TimelineDrag =
  | { kind: 'scrub' }
  | {
      kind: 'move';
      clip: TimelineClip;
      originSec: number;
      originTrackId: string;
      startMouseSec: number;
      previewSec: number;
      previewTrackId: string;
    }
  | {
      kind: 'trim';
      clip: TimelineClip;
      edge: 'in' | 'out';
      startMouseSec: number;
      previewDeltaSec: number;
    };

export interface TimelineDropPreview {
  trackId: string;
  startSec: number;
  durationSec: number;
  label: string;
}

interface DrawTimelineArgs {
  canvas: HTMLCanvasElement;
  width: number;
  height: number;
  timeline: TimelineState;
  inbox: InboxRequest[];
  playheadSec: number;
  fps: number;
  pxPerSec: number;
  beatSec: number;
  durationSec: number;
  drag: TimelineDrag | null;
  dropPreview: TimelineDropPreview | null;
  hoverSec: number | null;
  hoverClipId: string | null;
  theme: StudioTheme;
}

function fmtRulerTc(sec: number, fps: number): string {
  return formatTimecode(Math.max(0, Math.round(sec * Math.max(1, fps))), fps);
}

export function drawTimelineCanvas({
  canvas,
  width,
  height,
  timeline,
  inbox,
  playheadSec,
  fps,
  pxPerSec,
  beatSec,
  durationSec,
  drag,
  dropPreview,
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
        bg: '#1a1a1d',
        ruler: '#18181b',
        rulerBorder: '#131315',
        rowEven: '#1a1a1d',
        rowOdd: '#1c1c20',
        rowBorder: '#232328',
        barLine: 'rgba(255,255,255,0.055)',
        beatLine: 'rgba(255,255,255,0.02)',
        tickBar: '#565660',
        tickSub: '#2d2d34',
        tickText: '#7a7a86',
        markerBg: 'rgba(30,30,35,0.95)',
        clipText: '#e4e4ec',
        mutedOverlay: 'rgba(20,20,24,0.62)',
        playhead: '#e4e4ec',
        hoverLine: 'rgba(255,255,255,0.16)',
        hoverPillBg: '#26262a',
        hoverPillText: '#e4e4ec',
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

  // BPM beat grid ticks (consistent 00:00:00:00 timecode base!)
  const maxVisSec = Math.min(durationSec + 4, width / pxPerSec + 1);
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
      ctx.fillText(fmtRulerTc(b * beatSec, fps), x + 4, 12);
    }
  }

  // Section markers
  for (const m of timeline.markers) {
    const mx = m.timeSec * pxPerSec;
    ctx.fillStyle = m.color;
    ctx.fillRect(mx, 14, 2, RULER_H - 14);
    ctx.font = '600 9.5px "Segoe UI", sans-serif';
    const lw = ctx.measureText(m.label).width + 10;
    ctx.fillStyle = pal.markerBg;
    ctx.beginPath();
    ctx.roundRect(mx + 3, 12, lw, 12, 3);
    ctx.fill();
    ctx.fillStyle = m.color;
    ctx.fillText(m.label, mx + 7, 21);
  }

  // Pending AI Inbox markers on ruler
  for (const req of inbox) {
    if (req.status === 'done') continue;
    const rx = req.seconds * pxPerSec;
    ctx.save();
    ctx.translate(rx, 6);
    ctx.rotate(Math.PI / 4);
    ctx.fillStyle = req.status === 'question' ? '#c78b36' : '#348a74';
    ctx.fillRect(-3.5, -3.5, 7, 7);
    ctx.restore();
  }

  // Track rows
  timeline.tracks.forEach((tr, idx) => {
    const y = RULER_H + idx * TRACK_H;
    const isDropTarget =
      (drag?.kind === 'move' && drag.previewTrackId === tr.id && drag.originTrackId !== tr.id) ||
      dropPreview?.trackId === tr.id;
    ctx.fillStyle = isDropTarget ? 'rgba(76, 134, 196, 0.14)' : idx % 2 === 0 ? pal.rowEven : pal.rowOdd;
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

  // Clips + Stereo waveforms + Crisp Trim Handles
  for (const clip of timeline.clips) {
    const effectiveTrackId =
      drag?.kind === 'move' && drag.clip.id === clip.id ? drag.previewTrackId : clip.trackId;
    const trackIdx = timeline.tracks.findIndex((t) => t.id === effectiveTrackId);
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
    ctx.roundRect(x, y, cw, ch, 2);
    ctx.fillStyle = isLight ? `${clip.color}2a` : `${clip.color}44`;
    ctx.fill();
    ctx.lineWidth = isSel ? 1.5 : 1;
    ctx.strokeStyle = isSel ? '#ffffff' : isHover ? '#9c9ca5' : `${clip.color}88`;
    ctx.stroke();
    ctx.clip();

    ctx.fillStyle = clip.color;
    ctx.fillRect(x, y, cw, 3);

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
      ctx.fillStyle = 'rgba(201, 72, 68, 0.45)';
      ctx.beginPath();
      ctx.moveTo(x, y);
      ctx.lineTo(x + Math.min(24, cw * 0.28), y);
      ctx.lineTo(x, y + ch);
      ctx.closePath();
      ctx.fill();
    }

    if ((isSel || isHover) && cw >= 26) {
      ctx.fillStyle = isSel ? '#ffffff' : 'rgba(255,255,255,0.45)';
      ctx.beginPath();
      ctx.roundRect(x + 2, y + 6, 3, ch - 10, 2);
      ctx.roundRect(x + cw - 5, y + 6, 3, ch - 10, 2);
      ctx.fill();
    }

    ctx.fillStyle = pal.clipText;
    ctx.font = '500 10.5px "Segoe UI", sans-serif';
    ctx.fillText(clip.label, x + (isSel || isHover ? 9 : 7), y + 15);
    if (clip.hasOverride) {
      ctx.fillStyle = '#4c86c4';
      ctx.beginPath();
      ctx.arc(x + cw - 10, y + 10, 3.2, 0, Math.PI * 2);
      ctx.fill();
    }
    ctx.restore();
  }

  // Media Pool drag-over drop ghost preview
  if (dropPreview) {
    const trackIdx = timeline.tracks.findIndex((t) => t.id === dropPreview.trackId);
    if (trackIdx >= 0) {
      const gx = dropPreview.startSec * pxPerSec;
      const gw = Math.max(24, dropPreview.durationSec * pxPerSec);
      const gy = RULER_H + trackIdx * TRACK_H + 4;
      const gh = TRACK_H - 8;
      ctx.save();
      ctx.fillStyle = 'rgba(76, 134, 196, 0.28)';
      ctx.strokeStyle = '#7db0e3';
      ctx.lineWidth = 1.5;
      ctx.setLineDash([4, 3]);
      ctx.beginPath();
      ctx.roundRect(gx, gy, gw, gh, 2);
      ctx.fill();
      ctx.stroke();
      ctx.setLineDash([]);
      ctx.fillStyle = '#ffffff';
      ctx.font = '500 10px "Segoe UI", sans-serif';
      ctx.fillText(`+ ${dropPreview.label}`, gx + 7, gy + 16);
      ctx.restore();
    }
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

    const label = fmtRulerTc(hoverSec, fps);
    ctx.font = '600 9.5px "JetBrains Mono", monospace';
    const tw = ctx.measureText(label).width + 10;
    const px = Math.max(4, Math.min(width - tw - 4, hx - tw * 0.5));
    ctx.fillStyle = pal.hoverPillBg;
    ctx.beginPath();
    ctx.roundRect(px, 4, tw, 17, 3);
    ctx.fill();
    ctx.strokeStyle = '#565662';
    ctx.lineWidth = 1;
    ctx.stroke();
    ctx.fillStyle = pal.hoverPillText;
    ctx.fillText(label, px + 5, 15.5);
    ctx.restore();
  }

  // Playhead
  const phX = playheadSec * pxPerSec;
  ctx.save();
  ctx.strokeStyle = pal.playhead;
  ctx.lineWidth = 1.25;
  ctx.beginPath();
  ctx.moveTo(phX + 0.5, 0);
  ctx.lineTo(phX + 0.5, height);
  ctx.stroke();

  ctx.fillStyle = pal.playhead;
  ctx.beginPath();
  ctx.moveTo(phX - 4.5, 0);
  ctx.lineTo(phX + 4.5, 0);
  ctx.lineTo(phX + 4.5, 5);
  ctx.lineTo(phX, 10);
  ctx.lineTo(phX - 4.5, 5);
  ctx.closePath();
  ctx.fill();
  ctx.restore();

  ctx.restore();
}
