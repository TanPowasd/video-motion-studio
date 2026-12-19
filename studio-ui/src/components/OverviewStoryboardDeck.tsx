import React, { useEffect, useMemo, useRef } from 'react';
import type { StudioState } from '../ipc/types';
import { formatTimecode } from './ViewportHud';
import '../styles/overview-stage.css';

interface OverviewStoryboardDeckProps {
  state: StudioState;
  onSeek: (frame: number) => void;
  onPlayAtFrame: (frame: number) => void;
}

interface StoryboardSlot {
  id: string;
  label: string;
  timeSec: number;
  endSec: number;
  color: string;
  clipLabel: string;
  subtitleText: string | null;
  aeCount: number;
}

function clamp(v: number, lo: number, hi: number): number {
  return Math.max(lo, Math.min(hi, v));
}

const StoryboardThumbCanvas: React.FC<{
  state: StudioState;
  slot: StoryboardSlot;
}> = ({ state, slot }) => {
  const ref = useRef<HTMLCanvasElement | null>(null);

  useEffect(() => {
    const canvas = ref.current;
    if (!canvas) return;
    const w = 158;
    const h = 76;
    const dpr = Math.min(2, window.devicePixelRatio || 1);
    canvas.width = w * dpr;
    canvas.height = h * dpr;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;

    ctx.save();
    ctx.scale(dpr, dpr);

    const { grade, postFx } = state.editInspector;
    const t = slot.timeSec;
    const exposure = postFx?.exposure ?? 1;
    const rShift = Math.round(clamp((grade.gain[0] - 1) * 90 + grade.temperature * 48 + grade.lift[0] * 70, -40, 55));
    const gShift = Math.round(clamp((grade.gamma[1] - 1) * 80 - grade.tint * 32, -35, 45));
    const bShift = Math.round(clamp((grade.gain[2] - 1) * 90 - grade.temperature * 48 + grade.lift[2] * 70, -40, 55));

    ctx.filter = `brightness(${clamp(exposure, 0.4, 2.0).toFixed(2)}) contrast(${clamp(grade.contrast, 0.5, 2.0).toFixed(2)}) saturate(${clamp(grade.saturation, 0, 2.2).toFixed(2)})`;

    const bg = ctx.createLinearGradient(0, 0, w, h);
    bg.addColorStop(0, `rgb(${clamp(16 + rShift, 6, 72)}, ${clamp(20 + gShift, 8, 68)}, ${clamp(34 + bShift, 12, 86)})`);
    bg.addColorStop(1, `rgb(${clamp(8 + rShift * 0.5, 4, 48)}, ${clamp(10 + gShift * 0.5, 5, 44)}, ${clamp(20 + bShift * 0.5, 8, 56)})`);
    ctx.fillStyle = bg;
    ctx.fillRect(0, 0, w, h);

    // Subtle grid
    ctx.strokeStyle = 'rgba(255,255,255,0.04)';
    ctx.lineWidth = 1;
    for (let x = 20; x < w; x += 20) {
      ctx.beginPath();
      ctx.moveTo(x, 0);
      ctx.lineTo(x, h);
      ctx.stroke();
    }

    // Safe artwork band below top badge strip (y = 20..60) so corner pills never collide with thumbnail text
    const cx = w * 0.5;
    const artTop = 20;
    const artH = h - 35;
    const cy = artTop + artH * 0.56;

    // Visual motion card-ring snapshot at timestamp t
    for (let i = 0; i < 6; i++) {
      const ang = t * 0.65 + (i / 6) * Math.PI * 2;
      const px = cx + Math.cos(ang) * 32;
      const py = cy + Math.sin(ang) * 9.5;
      const depth = (Math.sin(ang) + 1) * 0.5;
      const cw = 7.5 + depth * 5.5;
      const ch = 10 + depth * 7;
      ctx.fillStyle = `rgba(22, 27, 42, ${0.48 + depth * 0.46})`;
      ctx.strokeStyle = i % 2 === 0 ? 'rgba(76, 134, 196, 0.78)' : 'rgba(201, 72, 68, 0.7)';
      ctx.lineWidth = 0.85;
      ctx.beginPath();
      ctx.roundRect(px - cw * 0.5, py - ch * 0.5, cw, ch, 1.5);
      ctx.fill();
      ctx.stroke();
    }

    // Active AE layers mapped inside the safe central band clear of top corner timecode/AE pills
    for (const layer of state.editInspector.aeLayers ?? []) {
      if (!layer.enabled || t < layer.startSec || t > layer.endSec) continue;
      const lx = (layer.x / Math.max(1, state.project.width)) * w;
      const ly = artTop + (layer.y / Math.max(1, state.project.height)) * artH;
      if (layer.kind === 'text') {
        ctx.fillStyle = layer.color || '#eef2f8';
        ctx.font = '600 6.5px "Segoe UI", sans-serif';
        ctx.textAlign = 'center';
        ctx.fillText((layer.text || layer.name).slice(0, 18), lx, clamp(ly, 26, h - 20));
        ctx.textAlign = 'start';
      } else if (layer.kind === 'shape') {
        ctx.strokeStyle = layer.color || '#7db0e3';
        ctx.lineWidth = 1;
        ctx.beginPath();
        ctx.arc(lx, clamp(ly, 27, h - 20), 7, 0, Math.PI * 2);
        ctx.stroke();
      } else {
        ctx.fillStyle = 'rgba(255,255,255,0.16)';
        ctx.fillRect(lx - 15, clamp(ly, 25, h - 22) - 5, 30, 10);
      }
    }

    // Center hero title
    ctx.fillStyle = '#eef2f8';
    ctx.font = '700 9px "Segoe UI", sans-serif';
    ctx.textAlign = 'center';
    ctx.fillText(
      state.project.name === 'world-execute-demo' ? 'world.execute(me);' : state.project.name.slice(0, 18),
      cx,
      cy - 3,
    );

    ctx.filter = 'none';

    // Subtle Bloom glow cue on thumbnail
    if ((postFx?.bloomIntensity ?? 0) > 0.1) {
      const bloomGrad = ctx.createRadialGradient(cx, cy, 4, cx, cy, w * 0.42);
      bloomGrad.addColorStop(0, `rgba(110, 175, 240, ${clamp((postFx?.bloomIntensity ?? 0) * 0.2, 0, 0.28)})`);
      bloomGrad.addColorStop(1, 'rgba(0,0,0,0)');
      ctx.fillStyle = bloomGrad;
      ctx.fillRect(0, 0, w, h);
    }

    // Active subtitle strip at bottom of exported frame (inset left of duration pill)
    if (slot.subtitleText) {
      ctx.fillStyle = 'rgba(10, 12, 16, 0.8)';
      ctx.beginPath();
      ctx.roundRect(5, h - 15, w - 42, 10.5, 2);
      ctx.fill();
      ctx.fillStyle = '#f4f6fa';
      ctx.font = '500 6.8px "Segoe UI", sans-serif';
      ctx.textAlign = 'center';
      ctx.fillText(slot.subtitleText.slice(0, 19), 5 + (w - 42) * 0.5, h - 7.5);
    }
    ctx.textAlign = 'start';

    // Subtle PostFX vignette preview
    if ((postFx?.vignette ?? 0) > 0.05) {
      const vg = ctx.createRadialGradient(cx, h * 0.5, w * 0.25, cx, h * 0.5, w * 0.65);
      vg.addColorStop(0, 'rgba(0,0,0,0)');
      vg.addColorStop(1, `rgba(0,0,0,${Math.min(0.75, (postFx?.vignette ?? 0) * 0.85)})`);
      ctx.fillStyle = vg;
      ctx.fillRect(0, 0, w, h);
    }

    ctx.restore();
  }, [state, slot]);

  return <canvas ref={ref} className="ov-thumb-canvas" />;
};

export const OverviewStoryboardDeck: React.FC<OverviewStoryboardDeckProps> = ({
  state,
  onSeek,
  onPlayAtFrame,
}) => {
  const { timeline, transport, editInspector } = state;
  const durationSec = Math.max(1, transport.totalFrames / Math.max(1, transport.fps));

  const slots = useMemo<StoryboardSlot[]>(() => {
    const anchors: Array<{ timeSec: number; label: string; color: string }> = [];

    if (timeline.markers.length >= 2) {
      for (const m of timeline.markers) {
        anchors.push({ timeSec: m.timeSec, label: m.label, color: m.color });
      }
      // Ensure we cover the tail section cleanly too
      const lastMarker = timeline.markers[timeline.markers.length - 1];
      if (durationSec - lastMarker.timeSec > durationSec * 0.22) {
        const tailT = Number(Math.min(durationSec - 0.5, lastMarker.timeSec + (durationSec - lastMarker.timeSec) * 0.55).toFixed(2));
        anchors.push({ timeSec: tailT, label: '尾声 · 收束', color: '#6ec4ad' });
      }
    } else {
      const count = 6;
      for (let i = 0; i < count; i++) {
        const t = Number(((i / count) * durationSec).toFixed(2));
        anchors.push({ timeSec: t, label: `镜头 ${i + 1}`, color: '#4c86c4' });
      }
    }

    // Add intermediate shots if fewer than 5 cards so contact sheet feels rich
    if (anchors.length < 5 && durationSec >= 6) {
      const extras: typeof anchors = [];
      for (let i = 0; i < anchors.length; i++) {
        extras.push(anchors[i]);
        const nextT = i + 1 < anchors.length ? anchors[i + 1].timeSec : durationSec;
        if (nextT - anchors[i].timeSec >= 5 && extras.length < 6) {
          extras.push({
            timeSec: Number(((anchors[i].timeSec + nextT) * 0.5).toFixed(2)),
            label: `${anchors[i].label} · 中段`,
            color: anchors[i].color,
          });
        }
      }
      anchors.splice(0, anchors.length, ...extras);
    }

    anchors.sort((a, b) => a.timeSec - b.timeSec);

    return anchors.map((a, idx) => {
      const endSec = idx + 1 < anchors.length ? anchors[idx + 1].timeSec : durationSec;
      const vidClip = timeline.clips.find((c) => {
        const tr = timeline.tracks.find((t) => t.id === c.trackId);
        return tr?.kind === 'video' && a.timeSec >= c.startSec - 0.05 && a.timeSec < c.startSec + c.durationSec;
      });
      const subClip = timeline.clips.find((c) => {
        const tr = timeline.tracks.find((t) => t.id === c.trackId);
        return tr?.kind === 'subtitle' && a.timeSec >= c.startSec && a.timeSec <= c.startSec + c.durationSec;
      });
      const aeCount = (editInspector.aeLayers ?? []).filter(
        (l) => l.enabled && a.timeSec >= l.startSec && a.timeSec <= l.endSec,
      ).length;

      return {
        id: `sb-${idx}`,
        label: a.label,
        timeSec: a.timeSec,
        endSec,
        color: a.color,
        clipLabel: vidClip?.label ?? state.project.entryFile,
        subtitleText: subClip?.label ?? null,
        aeCount,
      };
    });
  }, [timeline, durationSec, editInspector.aeLayers, state.project.entryFile]);

  const scrubStrip = (e: React.PointerEvent<HTMLDivElement>) => {
    const rect = e.currentTarget.getBoundingClientRect();
    const ratio = Math.max(0, Math.min(1, (e.clientX - rect.left) / Math.max(1, rect.width)));
    onSeek(Math.round(ratio * Math.max(1, transport.totalFrames - 1)));
  };

  const playheadPct = Math.max(0, Math.min(100, (transport.seconds / durationSec) * 100));

  return (
    <section className="studio-bottom ov-deck" aria-label="最终成片分幕故事板总览">
      <div className="bottom-toolbar" style={{ display: 'flex', justifyContent: 'space-between' }}>
        <div className="topbar-group">
          <span className="tag cyan">成片故事板总览</span>
          <span className="card-sub">
            共 {slots.length} 个分幕快照 · 单击跳转帧，双击从该幕起播
          </span>
        </div>
        <div className="topbar-group mono card-sub">
          <span>
            全片区间：{formatTimecode(0, transport.fps)} — {formatTimecode(transport.totalFrames, transport.fps)}
          </span>
          <span>·</span>
          <span>
            {state.project.width}×{state.project.height} {state.project.fps}p
          </span>
        </div>
      </div>

      {/* Contact Sheet Strip */}
      <div className="ov-storyboard-row">
        {slots.map((slot, idx) => {
          const isLast = idx === slots.length - 1;
          const active =
            transport.seconds >= slot.timeSec - 0.05 &&
            (isLast ? transport.seconds <= slot.endSec + 0.05 : transport.seconds < slot.endSec);
          const slotDur = Math.max(0.1, slot.endSec - slot.timeSec);
          const chapterPct = active
            ? clamp(((transport.seconds - slot.timeSec) / slotDur) * 100, 0, 100)
            : 0;
          const frame = Math.round(slot.timeSec * transport.fps);
          return (
            <button
              key={slot.id}
              type="button"
              className={`ov-story-card ${active ? 'active' : ''}`}
              onClick={() => onSeek(frame)}
              onDoubleClick={() => onPlayAtFrame(frame)}
              title={`跳转到 ${slot.label} (${formatTimecode(frame, transport.fps)} · 时长 ${slotDur.toFixed(1)}s) · 双击直接播放`}
            >
              <div className="ov-thumb-wrap">
                <StoryboardThumbCanvas state={state} slot={slot} />
                <span className="ov-thumb-tc mono">{formatTimecode(frame, transport.fps)}</span>
                {slot.aeCount > 0 && <span className="ov-thumb-ae">AE×{slot.aeCount}</span>}
                <span className="ov-thumb-dur mono">{slotDur.toFixed(1)}s</span>
              </div>
              <div className="ov-story-meta">
                <div className="field-row" style={{ gap: 4 }}>
                  <span style={{ display: 'inline-flex', alignItems: 'center', gap: 4, minWidth: 0 }}>
                    <span style={{ width: 6, height: 6, borderRadius: 2, background: slot.color, flexShrink: 0 }} />
                    <span className="ov-story-title">{slot.label}</span>
                  </span>
                </div>
                <span className="ov-story-sub">{slot.clipLabel}</span>
              </div>
              {/* Live Mini Playhead Progress Bar pinned at the bottom edge of active card */}
              <div className="ov-card-progress-track" aria-hidden="true">
                {active && (
                  <div
                    className="ov-card-progress-fill"
                    style={{ width: `${chapterPct.toFixed(1)}%` }}
                  />
                )}
              </div>
            </button>
          );
        })}
      </div>

      {/* Full-Export Composite Master Track Strip */}
      <div className="ov-master-bar-wrap">
        <div className="ov-master-gutter">成片音画轨</div>
        <div
          className="ov-master-track"
          onPointerDown={(e) => {
            e.currentTarget.setPointerCapture(e.pointerId);
            scrubStrip(e);
          }}
          onPointerMove={(e) => {
            if (e.buttons === 1) scrubStrip(e);
          }}
          title="拖动预览最终导出成片任意时间点"
        >
          {slots.slice(1).map((s) => (
            <div
              key={`tick-${s.id}`}
              className="ov-master-chapter-tick"
              style={{ left: `${clamp((s.timeSec / durationSec) * 100, 0, 100)}%` }}
            />
          ))}
          {timeline.clips.map((c) => {
            const tr = timeline.tracks.find((t) => t.id === c.trackId);
            const leftPct = Math.max(0, Math.min(100, (c.startSec / durationSec) * 100));
            const wPct = Math.max(1, Math.min(100 - leftPct, (c.durationSec / durationSec) * 100));
            const rowTop =
              tr?.kind === 'video' ? 3 : tr?.kind === 'motion' || tr?.kind === 'subtitle' ? 12 : tr?.kind === 'audio' ? 20 : 12;
            return (
              <div
                key={c.id}
                className="ov-master-seg"
                style={{
                  left: `${leftPct}%`,
                  width: `${wPct}%`,
                  top: rowTop,
                  background: c.color,
                }}
              />
            );
          })}
          <div className="dr-overview-playhead" style={{ left: `${playheadPct}%` }} />
        </div>
      </div>
    </section>
  );
};
