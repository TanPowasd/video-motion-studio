import type { InboxRequest, TimelineClip, TimelineMarker, TimelineState } from '../ipc/types';
import type { StudioTheme } from './TopBar';
import { formatTimecode } from './ViewportHud';

export const RULER_H = 24;
export const TRACK_H = 30;

export type SnapSource = 'playhead' | 'clip' | 'beat' | 'marker' | 'inout';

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
      movingClipIds?: string[];
      snapGuideSec?: number | null;
      snapSource?: SnapSource | null;
      moved?: boolean;
    }
  | {
      kind: 'trim';
      clip: TimelineClip;
      edge: 'in' | 'out';
      startMouseSec: number;
      previewDeltaSec: number;
      snapGuideSec?: number | null;
      snapSource?: SnapSource | null;
    }
  | {
      kind: 'marquee';
      startX: number;
      startY: number;
      currX: number;
      currY: number;
      additive: boolean;
      initialSelection: string[];
      moved: boolean;
    }
  | {
      kind: 'inout';
      edge: 'in' | 'out';
      snapGuideSec?: number | null;
      snapSource?: SnapSource | null;
    };

export interface TimelineDropPreview {
  trackId: string;
  startSec: number;
  durationSec: number;
  label: string;
  snapGuideSec?: number | null;
  snapSource?: SnapSource | null;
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
  selectedClipIds?: string[];
  markers?: TimelineMarker[];
  workInSec?: number | null;
  workOutSec?: number | null;
  hoverInboxId?: string | null;
  hoverMarkerId?: string | null;
  viewportLeftPx?: number;
  viewportWidthPx?: number;
}

const SNAP_SOURCE_LABEL: Record<SnapSource, string> = {
  playhead: '播放头',
  clip: '片段边缘',
  beat: '节拍',
  marker: '标记',
  inout: '入出点',
};

function fmtRulerTc(sec: number, fps: number): string {
  return formatTimecode(Math.max(0, Math.round(sec * Math.max(1, fps))), fps);
}

function fmtHudSec(sec: number): string {
  const clamped = Math.max(0, sec);
  if (clamped >= 60) {
    const mm = Math.floor(clamped / 60);
    const ss = (clamped % 60).toFixed(2).padStart(5, '0');
    return `${mm}:${ss}`;
  }
  return `${clamped.toFixed(2)}s`;
}

export function estimateMarkerPillWidth(label: string): number {
  let w = 0;
  for (const ch of label) {
    w += ch.charCodeAt(0) > 255 ? 9.5 : 5.8;
  }
  return Math.max(24, Math.ceil(w) + 12);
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
  selectedClipIds,
  markers,
  workInSec,
  workOutSec,
  hoverInboxId,
  hoverMarkerId,
  viewportLeftPx,
  viewportWidthPx,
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
        snapColor: '#0284C7',
        snapGlow: 'rgba(2, 132, 199, 0.22)',
        outOfRangeDim: 'rgba(17, 21, 32, 0.08)',
        rangeFill: 'rgba(2, 132, 199, 0.14)',
        rangeAccent: '#0284C7',
        marqueeFill: 'rgba(2, 132, 199, 0.12)',
        marqueeStroke: '#0284C7',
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
        snapColor: '#38bdf8',
        snapGlow: 'rgba(56, 189, 248, 0.28)',
        outOfRangeDim: 'rgba(8, 8, 12, 0.34)',
        rangeFill: 'rgba(56, 189, 248, 0.15)',
        rangeAccent: '#38bdf8',
        marqueeFill: 'rgba(56, 189, 248, 0.13)',
        marqueeStroke: '#38bdf8',
      };

  const hasWorkRange = workInSec != null || workOutSec != null;
  const rangeIn = Math.max(0, workInSec ?? 0);
  const rangeOut = Math.max(rangeIn, Math.min(durationSec, workOutSec ?? durationSec));
  const rangeInX = rangeIn * pxPerSec;
  const rangeOutX = rangeOut * pxPerSec;

  const selSet = new Set<string>(
    selectedClipIds !== undefined
      ? selectedClipIds
      : timeline.selectedClipId
        ? [timeline.selectedClipId]
        : [],
  );
  const allMarkers = markers ?? timeline.markers;

  const movingSet =
    drag?.kind === 'move'
      ? new Set(drag.movingClipIds && drag.movingClipIds.length > 0 ? drag.movingClipIds : [drag.clip.id])
      : null;
  const moveDeltaSec = drag?.kind === 'move' ? drag.previewSec - drag.originSec : 0;
  const isMultiMove = Boolean(movingSet && movingSet.size > 1);

  ctx.save();
  ctx.scale(dpr, dpr);

  ctx.fillStyle = pal.bg;
  ctx.fillRect(0, 0, width, height);

  // Ruler
  ctx.fillStyle = pal.ruler;
  ctx.fillRect(0, 0, width, RULER_H);

  // Work-Area In/Out span highlight on ruler
  if (hasWorkRange) {
    ctx.fillStyle = pal.rangeFill;
    ctx.fillRect(rangeInX, 0, Math.max(2, rangeOutX - rangeInX), RULER_H);
    ctx.fillStyle = pal.rangeAccent;
    ctx.fillRect(rangeInX, 0, Math.max(2, rangeOutX - rangeInX), 2);
  }

  ctx.strokeStyle = pal.rulerBorder;
  ctx.beginPath();
  ctx.moveTo(0, RULER_H + 0.5);
  ctx.lineTo(width, RULER_H + 0.5);
  ctx.stroke();

  // BPM beat grid ticks (consistent 00:00:00:00 timecode base)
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
    ctx.moveTo(x, isBar ? 14 : 19);
    ctx.lineTo(x, RULER_H);
    ctx.stroke();

    if (isBar && pxPerSec >= 24) {
      ctx.fillStyle = pal.tickText;
      ctx.font = '9px "JetBrains Mono", Consolas, monospace';
      ctx.fillText(fmtRulerTc(b * beatSec, fps), x + 3, 12.5);
    }
  }

  // Track rows
  timeline.tracks.forEach((tr, idx) => {
    const y = RULER_H + idx * TRACK_H;
    const isDropTarget =
      (drag?.kind === 'move' && !isMultiMove && drag.previewTrackId === tr.id && drag.originTrackId !== tr.id) ||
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

  // Work-Area out-of-range subtle curtains on track lanes
  if (hasWorkRange) {
    ctx.save();
    ctx.fillStyle = pal.outOfRangeDim;
    if (rangeInX > 0) {
      ctx.fillRect(0, RULER_H, rangeInX, height - RULER_H);
    }
    if (rangeOutX < width) {
      ctx.fillRect(rangeOutX, RULER_H, width - rangeOutX, height - RULER_H);
    }
    ctx.strokeStyle = isLight ? 'rgba(2, 132, 199, 0.4)' : 'rgba(56, 189, 248, 0.36)';
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(Math.round(rangeInX) + 0.5, RULER_H);
    ctx.lineTo(Math.round(rangeInX) + 0.5, height);
    ctx.moveTo(Math.round(rangeOutX) + 0.5, RULER_H);
    ctx.lineTo(Math.round(rangeOutX) + 0.5, height);
    ctx.stroke();
    ctx.restore();
  }

  // Original position dashed ghost outline while moving/trimming
  if (drag && (drag.kind === 'move' || drag.kind === 'trim')) {
    const ghostClips =
      drag.kind === 'move' && movingSet
        ? timeline.clips.filter((c) => movingSet.has(c.id))
        : [drag.clip];
    for (const gc of ghostClips) {
      const originTrackIdx = timeline.tracks.findIndex((t) => t.id === gc.trackId);
      if (originTrackIdx < 0) continue;
      const gx = gc.startSec * pxPerSec;
      const gw = Math.max(10, gc.durationSec * pxPerSec);
      const gy = RULER_H + originTrackIdx * TRACK_H + 3;
      const gh = TRACK_H - 6;
      ctx.save();
      ctx.strokeStyle = isLight ? 'rgba(17, 21, 32, 0.25)' : 'rgba(255, 255, 255, 0.22)';
      ctx.lineWidth = 1;
      ctx.setLineDash([3, 3]);
      ctx.beginPath();
      ctx.roundRect(gx + 0.5, gy + 0.5, gw - 1, gh - 1, 2);
      ctx.stroke();
      ctx.restore();
    }
  }

  // Clips + Stereo waveforms + Multi-Selection highlight + Crisp Trim Handles
  for (const clip of timeline.clips) {
    const isThisPrimaryDrag = drag?.kind === 'move' && drag.clip.id === clip.id;
    const isThisMoving = Boolean(movingSet?.has(clip.id));
    const isThisTrimming = drag?.kind === 'trim' && drag.clip.id === clip.id;

    const effectiveTrackId =
      isThisPrimaryDrag && !isMultiMove ? drag.previewTrackId : clip.trackId;
    const trackIdx = timeline.tracks.findIndex((t) => t.id === effectiveTrackId);
    if (trackIdx < 0) continue;

    let startSec = clip.startSec;
    let durSec = clip.durationSec;
    if (drag?.kind === 'move' && isThisMoving) {
      startSec = Math.max(0, clip.startSec + moveDeltaSec);
    } else if (isThisTrimming && drag?.kind === 'trim') {
      if (drag.edge === 'out') {
        durSec = Math.max(0.25, clip.durationSec + drag.previewDeltaSec);
      } else {
        const clamped = Math.min(clip.durationSec - 0.25, drag.previewDeltaSec);
        startSec = Math.max(0, clip.startSec + clamped);
        durSec = clip.durationSec - clamped;
      }
    }

    const x = startSec * pxPerSec;
    const cw = Math.max(10, durSec * pxPerSec);
    const y = RULER_H + trackIdx * TRACK_H + 3;
    const ch = TRACK_H - 6;
    const isPrimarySel = timeline.selectedClipId === clip.id;
    const isMultiSel = selSet.has(clip.id);
    const isHover = hoverClipId === clip.id;
    const isActivelyDragged = isThisMoving || isThisTrimming;

    ctx.save();
    ctx.beginPath();
    ctx.roundRect(x, y, cw, ch, 2);
    ctx.fillStyle = isLight ? `${clip.color}2a` : `${clip.color}44`;
    ctx.fill();

    // Multi-selection subtle tint overlay
    if (isMultiSel && selSet.size > 1) {
      ctx.fillStyle = isLight ? 'rgba(2, 132, 199, 0.14)' : 'rgba(56, 189, 248, 0.16)';
      ctx.fill();
    }

    ctx.lineWidth = isActivelyDragged || isPrimarySel || isMultiSel ? 1.5 : 1;
    ctx.strokeStyle = isActivelyDragged
      ? (drag?.kind === 'move' || drag?.kind === 'trim') && drag.snapGuideSec != null
        ? pal.snapColor
        : '#ffffff'
      : isPrimarySel
        ? '#ffffff'
        : isMultiSel
          ? '#7dd3fc'
          : isHover
            ? '#9c9ca5'
            : `${clip.color}88`;
    ctx.stroke();
    ctx.clip();

    ctx.fillStyle = isMultiSel && selSet.size > 1 ? '#38bdf8' : clip.color;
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

    if ((isMultiSel || isHover) && cw >= 26) {
      ctx.fillStyle = isPrimarySel ? '#ffffff' : isMultiSel ? '#7dd3fc' : 'rgba(255,255,255,0.45)';
      ctx.beginPath();
      ctx.roundRect(x + 2, y + 5, 3, ch - 9, 2);
      ctx.roundRect(x + cw - 5, y + 5, 3, ch - 9, 2);
      ctx.fill();
    }

    ctx.fillStyle = pal.clipText;
    ctx.font = '500 10px "Segoe UI", "Microsoft YaHei UI", sans-serif';
    ctx.fillText(clip.label, x + (isMultiSel || isHover ? 9 : 7), y + 14);
    if (clip.hasOverride) {
      ctx.fillStyle = '#4c86c4';
      ctx.beginPath();
      ctx.arc(x + cw - 9, y + 9, 2.8, 0, Math.PI * 2);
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
      const gy = RULER_H + trackIdx * TRACK_H + 3;
      const gh = TRACK_H - 6;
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
      ctx.font = '500 10px "Segoe UI", "Microsoft YaHei UI", sans-serif';
      ctx.fillText(`+ ${dropPreview.label}`, gx + 7, gy + 16);
      ctx.restore();
    }
  }

  // Section & Local markers on ruler (collision-aware pills; hovered marker always draws cleanly on top)
  const orderedMarkers = [...allMarkers].sort((a, b) => a.timeSec - b.timeSec);
  let lastMarkerPillRight = -Infinity;
  let hoveredMarkerObj: TimelineMarker | null = null;

  for (const m of orderedMarkers) {
    if (hoverMarkerId === m.id) {
      hoveredMarkerObj = m;
      continue;
    }
    const mx = Math.max(1, m.timeSec * pxPerSec);
    const isLocal = m.id.startsWith('local-');

    ctx.fillStyle = m.color;
    ctx.fillRect(mx, 13, 2, RULER_H - 13);

    ctx.font = '600 9px "Segoe UI", "Microsoft YaHei UI", sans-serif';
    const lw = ctx.measureText(m.label).width + 9;
    const pillX = mx + 3;
    if (pillX >= lastMarkerPillRight + 3) {
      ctx.fillStyle = pal.markerBg;
      ctx.beginPath();
      ctx.roundRect(pillX, 13, lw, 10.5, 2.5);
      ctx.fill();
      if (isLocal) {
        ctx.strokeStyle = `${m.color}70`;
        ctx.lineWidth = 0.8;
        ctx.stroke();
      }
      ctx.fillStyle = m.color;
      ctx.fillText(m.label, pillX + 4, 21);
      lastMarkerPillRight = pillX + lw;
    }
  }

  if (hoveredMarkerObj) {
    const m = hoveredMarkerObj;
    const mx = Math.max(1, m.timeSec * pxPerSec);
    ctx.save();
    ctx.strokeStyle = `${m.color}66`;
    ctx.lineWidth = 1;
    ctx.setLineDash([3, 3]);
    ctx.beginPath();
    ctx.moveTo(Math.round(mx) + 0.5, RULER_H);
    ctx.lineTo(Math.round(mx) + 0.5, height);
    ctx.stroke();
    ctx.restore();

    ctx.fillStyle = m.color;
    ctx.fillRect(mx, 13, 2, RULER_H - 13);
    ctx.font = '600 9px "Segoe UI", "Microsoft YaHei UI", sans-serif';
    const lw = ctx.measureText(m.label).width + 9;
    const pillX = Math.min(width - lw - 2, mx + 3);
    ctx.fillStyle = pal.markerBg;
    ctx.beginPath();
    ctx.roundRect(pillX, 13, lw, 10.5, 2.5);
    ctx.fill();
    ctx.strokeStyle = m.color;
    ctx.lineWidth = 1.2;
    ctx.stroke();
    ctx.fillStyle = m.color;
    ctx.fillText(m.label, pillX + 4, 21);
  }

  // Work-Area In/Out bracket handles on ruler
  if (hasWorkRange) {
    ctx.save();
    ctx.fillStyle = pal.rangeAccent;
    // Left '[' bracket handle
    ctx.fillRect(rangeInX - 1, 2, 2.2, RULER_H - 3);
    ctx.fillRect(rangeInX - 1, 2, 7, 2.2);
    ctx.fillRect(rangeInX - 1, RULER_H - 3.2, 7, 2.2);
    // Right ']' bracket handle
    ctx.fillRect(rangeOutX - 1.2, 2, 2.2, RULER_H - 3);
    ctx.fillRect(rangeOutX - 6, 2, 7, 2.2);
    ctx.fillRect(rangeOutX - 6, RULER_H - 3.2, 7, 2.2);
    ctx.restore();
  }

  // Marquee Selection Box
  if (drag?.kind === 'marquee' && drag.moved) {
    const mx1 = Math.min(drag.startX, drag.currX);
    const my1 = Math.max(RULER_H, Math.min(drag.startY, drag.currY));
    const mx2 = Math.max(drag.startX, drag.currX);
    const my2 = Math.min(height, Math.max(drag.startY, drag.currY));
    const mw = Math.max(1, mx2 - mx1);
    const mh = Math.max(1, my2 - my1);

    ctx.save();
    ctx.fillStyle = pal.marqueeFill;
    ctx.fillRect(mx1, my1, mw, mh);
    ctx.strokeStyle = pal.marqueeStroke;
    ctx.lineWidth = 1;
    ctx.setLineDash([4, 2]);
    ctx.strokeRect(mx1 + 0.5, my1 + 0.5, mw, mh);
    ctx.setLineDash([]);

    if (selSet.size > 0) {
      const badge = `已选 ${selSet.size} 片段`;
      ctx.font = '600 9.5px "JetBrains Mono", "Microsoft YaHei UI", monospace';
      const bw = ctx.measureText(badge).width + 10;
      const bx = Math.max(4, Math.min(width - bw - 4, mx2 - bw));
      const by = Math.min(height - 20, my2 + 4);
      ctx.fillStyle = 'rgba(14, 18, 26, 0.92)';
      ctx.beginPath();
      ctx.roundRect(bx, by, bw, 16, 3);
      ctx.fill();
      ctx.strokeStyle = pal.marqueeStroke;
      ctx.lineWidth = 1;
      ctx.stroke();
      ctx.fillStyle = '#bae6fd';
      ctx.fillText(badge, bx + 5, by + 11.5);
    }
    ctx.restore();
  }

  // Hover timecode crosshair + floating pill on ruler (suppressed when hovering diamond/marker)
  if (hoverSec !== null && !drag && !hoverInboxId && !hoverMarkerId) {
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

  // Playhead (compact top notch y=0..4.5 so ruler timestamps y=6.2..12.5 stay 100% legible)
  const phX = playheadSec * pxPerSec;
  ctx.save();
  // Softened hairline inside the ruler timestamp band so digits never obscure
  ctx.strokeStyle = isLight ? 'rgba(2, 132, 199, 0.32)' : 'rgba(228, 228, 236, 0.34)';
  ctx.lineWidth = 1;
  ctx.beginPath();
  ctx.moveTo(phX + 0.5, 4.5);
  ctx.lineTo(phX + 0.5, RULER_H);
  ctx.stroke();

  // Crisp full-contrast playhead line through track lanes
  ctx.strokeStyle = pal.playhead;
  ctx.lineWidth = 1.25;
  ctx.beginPath();
  ctx.moveTo(phX + 0.5, RULER_H);
  ctx.lineTo(phX + 0.5, height);
  ctx.stroke();

  // Compact top notch cap (stays strictly above y=4.5, clear air gap above timecodes)
  ctx.fillStyle = pal.playhead;
  ctx.beginPath();
  ctx.moveTo(phX - 4, 0);
  ctx.lineTo(phX + 4, 0);
  ctx.lineTo(phX + 4, 1.8);
  ctx.lineTo(phX, 4.5);
  ctx.lineTo(phX - 4, 1.8);
  ctx.closePath();
  ctx.fill();
  ctx.restore();

  // Pending AI Inbox diamond markers drawn ABOVE playhead & above tick baseline (cy=18.5)
  // so even an AI marker sitting at the exact initial playhead frame (e.g. req-101 @ F142) shines clearly!
  for (const req of inbox) {
    if (req.status === 'done') continue;
    const rx = req.seconds * pxPerSec;
    const isInboxHover = hoverInboxId === req.id;
    const baseColor = req.status === 'question' ? '#f59e0b' : req.status === 'claimed' ? '#60a5fa' : '#34d399';

    if (isInboxHover) {
      ctx.save();
      ctx.strokeStyle = `${baseColor}88`;
      ctx.lineWidth = 1;
      ctx.setLineDash([3, 3]);
      ctx.beginPath();
      ctx.moveTo(Math.round(rx) + 0.5, RULER_H);
      ctx.lineTo(Math.round(rx) + 0.5, height);
      ctx.stroke();
      ctx.restore();
    }

    ctx.save();
    ctx.translate(rx, 18.5);
    ctx.rotate(Math.PI / 4);
    // Dark halo ring so diamond stays unmistakable over playhead or ticks
    const halo = isInboxHover ? 6.0 : 5.0;
    ctx.fillStyle = isInboxHover ? `${baseColor}55` : 'rgba(13, 14, 18, 0.94)';
    ctx.fillRect(-halo, -halo, halo * 2, halo * 2);

    const sz = isInboxHover ? 4.4 : 3.8;
    ctx.fillStyle = baseColor;
    ctx.fillRect(-sz, -sz, sz * 2, sz * 2);
    ctx.strokeStyle = isInboxHover ? '#ffffff' : '#fef3c7';
    ctx.lineWidth = isInboxHover ? 1.3 : 0.9;
    ctx.strokeRect(-sz, -sz, sz * 2, sz * 2);
    ctx.restore();
  }

  // Crisp Cyan Vertical Magnetic Snap Guide Line
  const activeSnapSec =
    drag && (drag.kind === 'move' || drag.kind === 'trim' || drag.kind === 'inout')
      ? drag.snapGuideSec ?? null
      : dropPreview?.snapGuideSec ?? null;
  const activeSnapSource =
    drag && (drag.kind === 'move' || drag.kind === 'trim' || drag.kind === 'inout')
      ? drag.snapSource ?? null
      : dropPreview?.snapSource ?? null;

  if (activeSnapSec !== null) {
    const sx = Math.round(activeSnapSec * pxPerSec) + 0.5;
    ctx.save();
    ctx.strokeStyle = pal.snapGlow;
    ctx.lineWidth = 4.5;
    ctx.beginPath();
    ctx.moveTo(sx, 0);
    ctx.lineTo(sx, height);
    ctx.stroke();

    ctx.strokeStyle = pal.snapColor;
    ctx.lineWidth = 1.5;
    ctx.beginPath();
    ctx.moveTo(sx, 0);
    ctx.lineTo(sx, height);
    ctx.stroke();

    // Snap diamond on ruler baseline
    ctx.fillStyle = pal.snapColor;
    ctx.beginPath();
    ctx.moveTo(sx, RULER_H - 5);
    ctx.lineTo(sx + 4.5, RULER_H);
    ctx.lineTo(sx, RULER_H + 5);
    ctx.lineTo(sx - 4.5, RULER_H);
    ctx.closePath();
    ctx.fill();

    // Compact snap-source tag on ruler (skip when HUD pill occupies track 0 ruler band)
    const hudOnTrack0 =
      drag &&
      (drag.kind === 'move' || drag.kind === 'trim') &&
      timeline.tracks.findIndex((t) =>
        t.id === (drag.kind === 'move' && !isMultiMove ? drag.previewTrackId : drag.clip.trackId),
      ) === 0;

    if (activeSnapSource && !hudOnTrack0) {
      const snapLabel = `磁吸·${SNAP_SOURCE_LABEL[activeSnapSource]}`;
      ctx.font = '600 9px "JetBrains Mono", "Microsoft YaHei UI", sans-serif';
      const sw = ctx.measureText(snapLabel).width + 10;
      const visLeft = viewportLeftPx ?? 0;
      const visRight = viewportWidthPx ? visLeft + viewportWidthPx : width;
      const bx = Math.max(visLeft + 4, Math.min(visRight - sw - 4, sx + 6));
      ctx.fillStyle = 'rgba(11, 23, 36, 0.94)';
      ctx.beginPath();
      ctx.roundRect(bx, 3, sw, 15, 3);
      ctx.fill();
      ctx.strokeStyle = pal.snapColor;
      ctx.lineWidth = 1;
      ctx.stroke();
      ctx.fillStyle = '#7dd3fc';
      ctx.fillText(snapLabel, bx + 5, 13.5);
    }
    ctx.restore();
  }

  // Live Floating Drag / Trim Precision HUD Pill right above the clip
  if (drag && (drag.kind === 'move' || drag.kind === 'trim')) {
    let hudStartSec = drag.clip.startSec;
    let hudDurSec = drag.clip.durationSec;
    let hudDeltaSec = 0;
    let hudTrackId = drag.clip.trackId;
    let prefix = '';

    if (drag.kind === 'move') {
      hudStartSec = drag.previewSec;
      hudDurSec = drag.clip.durationSec;
      hudDeltaSec = drag.previewSec - drag.originSec;
      hudTrackId = isMultiMove ? drag.clip.trackId : drag.previewTrackId;
      if (isMultiMove && movingSet) prefix = `${movingSet.size}片段 · `;
    } else {
      if (drag.edge === 'out') {
        hudStartSec = drag.clip.startSec;
        hudDurSec = Math.max(0.25, drag.clip.durationSec + drag.previewDeltaSec);
        hudDeltaSec = hudDurSec - drag.clip.durationSec;
        prefix = '出点 · ';
      } else {
        const clamped = Math.min(drag.clip.durationSec - 0.25, drag.previewDeltaSec);
        hudStartSec = Math.max(0, drag.clip.startSec + clamped);
        hudDurSec = drag.clip.durationSec - clamped;
        hudDeltaSec = hudStartSec - drag.clip.startSec;
        prefix = '入点 · ';
      }
    }

    const trackIdx = timeline.tracks.findIndex((t) => t.id === hudTrackId);
    if (trackIdx >= 0) {
      const clipX = hudStartSec * pxPerSec;
      const clipW = Math.max(10, hudDurSec * pxPerSec);
      const clipY = RULER_H + trackIdx * TRACK_H + 3;
      const snapped = drag.snapGuideSec != null;

      const deltaSign = hudDeltaSec >= 0.005 ? '+' : hudDeltaSec <= -0.005 ? '-' : '±';
      const deltaText = `Δ${deltaSign}${Math.abs(hudDeltaSec).toFixed(2)}s`;
      const deltaColor =
        hudDeltaSec >= 0.005 ? '#38bdf8' : hudDeltaSec <= -0.005 ? '#fbbf24' : '#94a3b8';

      const parts: Array<{ text: string; color: string; bold?: boolean }> = [];
      if (snapped && drag.snapSource && trackIdx === 0) {
        parts.push({ text: `磁吸·${SNAP_SOURCE_LABEL[drag.snapSource]} · `, color: '#38bdf8', bold: true });
      }
      if (prefix) parts.push({ text: prefix, color: '#93c5fd', bold: true });
      parts.push({ text: '开始 ', color: '#94a3b8' });
      parts.push({ text: fmtHudSec(hudStartSec), color: '#f8fafc', bold: true });
      parts.push({ text: '  时长 ', color: '#94a3b8' });
      parts.push({ text: `${hudDurSec.toFixed(2)}s`, color: '#f8fafc', bold: true });
      parts.push({ text: '  偏移 ', color: '#94a3b8' });
      parts.push({ text: `(${deltaText})`, color: deltaColor, bold: true });

      ctx.save();
      const padX = snapped ? 16 : 9;
      let contentW = 0;
      for (const p of parts) {
        ctx.font = `${p.bold ? '600' : '500'} 10px "JetBrains Mono", "Microsoft YaHei UI", Consolas, monospace`;
        contentW += ctx.measureText(p.text).width;
      }
      const pillW = Math.ceil(contentW) + padX + 9;
      const pillH = 21;

      const visLeft = viewportLeftPx ?? 0;
      const visRight = viewportWidthPx ? visLeft + viewportWidthPx : width;
      const anchorX = Math.max(visLeft + 16, Math.min(visRight - 16, clipX + clipW * 0.5));
      const pillX = Math.max(visLeft + 6, Math.min(visRight - pillW - 6, anchorX - pillW * 0.5));
      const pillY = Math.max(2, clipY - pillH - 4);

      // Drop shadow + dark frosted pill
      ctx.shadowColor = 'rgba(0, 0, 0, 0.55)';
      ctx.shadowBlur = 10;
      ctx.shadowOffsetY = 3;
      ctx.fillStyle = 'rgba(15, 17, 23, 0.96)';
      ctx.beginPath();
      ctx.roundRect(pillX, pillY, pillW, pillH, 4);
      ctx.fill();
      ctx.shadowColor = 'transparent';
      ctx.shadowBlur = 0;
      ctx.shadowOffsetY = 0;

      ctx.strokeStyle = snapped ? pal.snapColor : 'rgba(148, 163, 184, 0.45)';
      ctx.lineWidth = snapped ? 1.25 : 1;
      ctx.stroke();

      // Tiny downward caret pointing to the clip (when pill is above clip)
      if (pillY + pillH <= clipY) {
        const caretX = Math.max(pillX + 8, Math.min(pillX + pillW - 8, anchorX));
        ctx.fillStyle = snapped ? pal.snapColor : 'rgba(148, 163, 184, 0.45)';
        ctx.beginPath();
        ctx.moveTo(caretX - 4, pillY + pillH);
        ctx.lineTo(caretX + 4, pillY + pillH);
        ctx.lineTo(caretX, pillY + pillH + 3.5);
        ctx.closePath();
        ctx.fill();
      }

      if (snapped) {
        ctx.fillStyle = pal.snapColor;
        ctx.beginPath();
        ctx.arc(pillX + 9, pillY + pillH * 0.5, 2.8, 0, Math.PI * 2);
        ctx.fill();
      }

      let cursorX = pillX + padX;
      for (const p of parts) {
        ctx.font = `${p.bold ? '600' : '500'} 10px "JetBrains Mono", "Microsoft YaHei UI", Consolas, monospace`;
        ctx.fillStyle = p.color;
        ctx.fillText(p.text, cursorX, pillY + 14);
        cursorX += ctx.measureText(p.text).width;
      }
      ctx.restore();
    }
  }

  ctx.restore();
}
