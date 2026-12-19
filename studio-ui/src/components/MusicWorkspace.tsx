import React, { useEffect, useMemo, useRef, useState } from 'react';
import type {
  MixerStrip,
  MusicChannel,
  MusicState,
  PianoNote,
  TransportState,
} from '../ipc/types';
import type { StudioTheme } from './TopBar';
import { ScrubNumber } from './ScrubNumber';
import { ExportIcon } from './Icons';

interface MusicWorkspaceProps {
  music: MusicState;
  transport: TransportState;
  theme: StudioTheme;
  onSelectPattern: (patternId: string) => void;
  onSetStepCount: (stepCount: 16 | 32) => void;
  onToggleStep: (channelId: string, stepIndex: number) => void;
  onSelectChannel: (channelId: string, patch?: Partial<MusicChannel>) => void;
  onEditNote: (action: 'add' | 'delete' | 'resize', note: Partial<PianoNote> & { channelId: string }) => void;
  onSetMixer: (stripId: string, patch: Partial<MixerStrip>) => void;
  onQuickExportMusic: (kind: 'midi' | 'stems') => void;
  onSetBpm?: (bpm: number) => void;
  onSetScaleLock?: (scaleLock: string) => void;
}

const KEY_W = 44;
const ROLL_RULER_H = 20;
const PITCH_MIN = 48; // C3
const PITCH_MAX = 79; // G5
const NOTE_NAMES = ['C', 'C#', 'D', 'D#', 'E', 'F', 'F#', 'G', 'G#', 'A', 'A#', 'B'];
const BLACK_KEYS = new Set([1, 3, 6, 8, 10]);

const SCALE_OPTIONS: Array<{ id: string; short: string; root: number; intervals: number[] }> = [
  { id: 'C Minor', short: 'C min', root: 0, intervals: [0, 2, 3, 5, 7, 8, 10] },
  { id: 'A Minor', short: 'A min', root: 9, intervals: [0, 2, 3, 5, 7, 8, 10] },
  { id: 'D Minor', short: 'D min', root: 2, intervals: [0, 2, 3, 5, 7, 8, 10] },
  { id: 'C Major', short: 'C Maj', root: 0, intervals: [0, 2, 4, 5, 7, 9, 11] },
  { id: 'F# Minor', short: 'F# min', root: 6, intervals: [0, 2, 3, 5, 7, 8, 10] },
  { id: 'Pentatonic', short: 'Penta', root: 0, intervals: [0, 3, 5, 7, 10] },
];

function getScaleInfo(scaleName: string): { root: number; pcs: Set<number>; short: string } {
  const found = SCALE_OPTIONS.find((s) => s.id.toLowerCase() === scaleName.toLowerCase());
  const def = found ?? SCALE_OPTIONS[0];
  return {
    root: def.root,
    pcs: new Set(def.intervals.map((i) => (def.root + i) % 12)),
    short: found ? def.short : scaleName.slice(0, 6),
  };
}

function snapPitchToScale(pitch: number, pcs: Set<number>): number {
  if (pcs.has(pitch % 12)) return pitch;
  for (let delta = 1; delta <= 6; delta++) {
    const up = pitch + delta;
    if (up <= PITCH_MAX && pcs.has(up % 12)) return up;
    const down = pitch - delta;
    if (down >= PITCH_MIN && pcs.has(down % 12)) return down;
  }
  return pitch;
}

export const MusicWorkspace: React.FC<MusicWorkspaceProps> = ({
  music,
  transport,
  theme,
  onSelectPattern,
  onSetStepCount,
  onToggleStep,
  onSelectChannel,
  onEditNote,
  onSetMixer,
  onQuickExportMusic,
  onSetBpm,
  onSetScaleLock,
}) => {
  const [subView, setSubView] = useState<'split' | 'mixer'>('split');
  const [bpmOverride, setBpmOverride] = useState<number | null>(null);
  const [scaleLock, setScaleLock] = useState<string>(music.scaleLock);
  const rollWrapRef = useRef<HTMLDivElement | null>(null);
  const rollCanvasRef = useRef<HTMLCanvasElement | null>(null);
  const [rollSize, setRollSize] = useState({ w: 460, h: 240 });

  useEffect(() => {
    setBpmOverride(null);
  }, [music.bpm]);

  useEffect(() => {
    setScaleLock(music.scaleLock);
  }, [music.scaleLock]);

  const effectiveBpm = bpmOverride ?? music.bpm;
  const effectiveBeat =
    bpmOverride !== null ? transport.seconds * (effectiveBpm / 60) : transport.beat;
  const playheadSteps = ((effectiveBeat * 4) % music.stepCount + music.stepCount) % music.stepCount;
  const activeStep = Math.floor(playheadSteps) % music.stepCount;
  const activeBeatGroup = Math.floor(activeStep / 4);
  const beatGroupCount = Math.max(1, Math.floor(music.stepCount / 4));

  const scaleInfo = useMemo(() => getScaleInfo(scaleLock), [scaleLock]);
  const scaleSelectOptions = useMemo(() => {
    if (SCALE_OPTIONS.some((s) => s.id === scaleLock)) return SCALE_OPTIONS.map((s) => s.id);
    return [scaleLock, ...SCALE_OPTIONS.map((s) => s.id)];
  }, [scaleLock]);

  const selectedChannel =
    music.channels.find((c) => c.id === music.selectedChannelId) ?? music.channels[0];
  const channelNotes = music.notes.filter((n) => n.channelId === selectedChannel?.id);

  useEffect(() => {
    if (subView !== 'split') return;
    const el = rollWrapRef.current;
    if (!el) return;
    const update = () => {
      const r = el.getBoundingClientRect();
      setRollSize({
        w: Math.max(220, Math.floor(r.width)),
        h: Math.max(130, Math.floor(r.height)),
      });
    };
    update();
    const ro = new ResizeObserver(update);
    ro.observe(el);
    return () => ro.disconnect();
  }, [subView]);

  // High-DPI Interactive Piano Roll Canvas with Top Beat Ruler, Scale Lock Highlighting & Live Playhead Bar
  useEffect(() => {
    if (subView !== 'split') return;
    const canvas = rollCanvasRef.current;
    if (!canvas) return;
    const dpr = window.devicePixelRatio || 1;
    canvas.width = Math.floor(rollSize.w * dpr);
    canvas.height = Math.floor(rollSize.h * dpr);
    const ctx = canvas.getContext('2d');
    if (!ctx) return;

    const isLight = theme === 'light';
    ctx.save();
    ctx.scale(dpr, dpr);
    const { w, h } = rollSize;
    const gridH = Math.max(80, h - ROLL_RULER_H);
    const pitchCount = PITCH_MAX - PITCH_MIN + 1;
    const rowH = gridH / pitchCount;
    const gridW = Math.max(80, w - KEY_W);
    const stepW = gridW / music.stepCount;
    const phX = KEY_W + playheadSteps * stepW;

    // 1. Top Beat Ruler Strip
    ctx.fillStyle = isLight ? '#E6E6E0' : '#19191d';
    ctx.fillRect(0, 0, w, ROLL_RULER_H);

    // Subtle progress fill up to live playhead in ruler
    ctx.fillStyle = isLight ? 'rgba(2, 132, 199, 0.14)' : 'rgba(76, 134, 196, 0.22)';
    ctx.fillRect(KEY_W, 0, Math.max(0, phX - KEY_W), ROLL_RULER_H);
    ctx.fillStyle = isLight ? '#0284C7' : '#6ec4ad';
    ctx.fillRect(KEY_W, 0, Math.max(0, phX - KEY_W), 2);

    // Key gutter corner in ruler
    ctx.fillStyle = isLight ? '#DCDCD5' : '#202025';
    ctx.fillRect(0, 0, KEY_W - 1, ROLL_RULER_H);
    ctx.fillStyle = isLight ? '#485060' : '#a796d0';
    ctx.font = '600 8.5px "JetBrains Mono", monospace';
    ctx.textAlign = 'center';
    ctx.fillText(scaleInfo.short, (KEY_W - 1) / 2, 13);

    // Beat numbers & subdivision ticks in top ruler
    ctx.textAlign = 'left';
    for (let s = 0; s < music.stepCount; s++) {
      const x = Math.round(KEY_W + s * stepW) + 0.5;
      const isBeat = s % 4 === 0;
      const beatIdx = Math.floor(s / 4);
      ctx.strokeStyle = isBeat
        ? isLight ? 'rgba(17,21,32,0.22)' : 'rgba(255,255,255,0.16)'
        : isLight ? 'rgba(17,21,32,0.1)' : 'rgba(255,255,255,0.06)';
      ctx.beginPath();
      ctx.moveTo(x, isBeat ? 5 : 13);
      ctx.lineTo(x, ROLL_RULER_H);
      ctx.stroke();

      if (isBeat) {
        const isActiveBeat = beatIdx === activeBeatGroup;
        ctx.fillStyle = isActiveBeat
          ? isLight ? '#0284C7' : '#ffffff'
          : isLight ? '#555c6a' : '#8a8a96';
        ctx.font = `${isActiveBeat ? '700' : '500'} 9px "JetBrains Mono", monospace`;
        ctx.fillText(String(beatIdx + 1), x + 4, 13.5);
      }
    }

    // Ruler bottom divider
    ctx.strokeStyle = isLight ? 'rgba(17,21,32,0.14)' : '#111114';
    ctx.beginPath();
    ctx.moveTo(0, ROLL_RULER_H - 0.5);
    ctx.lineTo(w, ROLL_RULER_H - 0.5);
    ctx.stroke();

    // 2. Pitch Rows + Scale Lock Visual Guidance + Piano Keys
    for (let i = 0; i < pitchCount; i++) {
      const pitch = PITCH_MAX - i;
      const y = ROLL_RULER_H + i * rowH;
      const semi = pitch % 12;
      const isBlack = BLACK_KEYS.has(semi);
      const inScale = scaleInfo.pcs.has(semi);
      const isRoot = semi === scaleInfo.root;

      if (isLight) {
        ctx.fillStyle = isRoot ? '#EBF3FA' : inScale ? '#F8F8F4' : '#ECEBE6';
      } else {
        ctx.fillStyle = isRoot
          ? '#1a1f29'
          : inScale
            ? (isBlack ? '#13151b' : '#171920')
            : '#0f1014';
      }
      ctx.fillRect(KEY_W, y, gridW, rowH);

      // Piano keyboard strip on left
      ctx.fillStyle = isBlack ? '#1c1d24' : isLight ? '#FFFFFF' : '#cfd4de';
      ctx.fillRect(0, y, KEY_W - 1, Math.max(1, rowH - 0.5));

      // Scale-lock indicator tick along right edge of keyboard
      if (isRoot) {
        ctx.fillStyle = '#a796d0';
        ctx.fillRect(KEY_W - 4, y + 0.5, 3, Math.max(1, rowH - 1));
      } else if (inScale) {
        ctx.fillStyle = 'rgba(122, 178, 230, 0.32)';
        ctx.fillRect(KEY_W - 3, y + 0.5, 2, Math.max(1, rowH - 1));
      }

      if (semi === 0) {
        ctx.fillStyle = '#121318';
        ctx.font = '700 8px "JetBrains Mono", monospace';
        ctx.textAlign = 'left';
        ctx.fillText(`C${Math.floor(pitch / 12) - 1}`, 4, y + rowH - 1.5);
        ctx.strokeStyle = isLight ? 'rgba(2,132,199,0.22)' : 'rgba(122,178,230,0.18)';
        ctx.beginPath();
        ctx.moveTo(KEY_W, y + rowH);
        ctx.lineTo(w, y + rowH);
        ctx.stroke();
      }
    }

    // 3. Vertical Beat & Step Gridlines
    for (let s = 0; s <= music.stepCount; s++) {
      const x = Math.round(KEY_W + s * stepW) + 0.5;
      const isBar = s % 16 === 0 && s > 0;
      const isBeat = s % 4 === 0;
      ctx.strokeStyle = isBar
        ? 'rgba(167, 150, 208, 0.28)'
        : isBeat
          ? isLight ? 'rgba(2,132,199,0.22)' : 'rgba(122,178,230,0.17)'
          : isLight ? 'rgba(17,21,32,0.06)' : 'rgba(255,255,255,0.04)';
      ctx.beginPath();
      ctx.moveTo(x, ROLL_RULER_H);
      ctx.lineTo(x, h);
      ctx.stroke();
    }

    // 4. Active Step Column Glow
    ctx.fillStyle = isLight ? 'rgba(2, 132, 199, 0.09)' : 'rgba(110, 196, 173, 0.08)';
    ctx.fillRect(KEY_W + activeStep * stepW, ROLL_RULER_H, stepW, gridH);

    // 5. MIDI Notes
    const noteColor = selectedChannel?.color ?? '#34D399';
    for (const note of channelNotes) {
      if (note.pitch < PITCH_MIN || note.pitch > PITCH_MAX) continue;
      const row = PITCH_MAX - note.pitch;
      const nx = KEY_W + note.startStep * stepW + 1;
      const ny = ROLL_RULER_H + row * rowH + 1;
      const nw = Math.max(6, note.durationSteps * stepW - 2);
      const nh = Math.max(4, rowH - 2);
      const isHit =
        activeStep >= note.startStep && activeStep < note.startStep + note.durationSteps;

      ctx.fillStyle = noteColor;
      ctx.globalAlpha = isHit ? 1 : 0.88;
      ctx.beginPath();
      ctx.roundRect(nx, ny, nw, nh, 2.5);
      ctx.fill();
      ctx.globalAlpha = 1;

      if (isHit) {
        ctx.strokeStyle = '#ffffff';
        ctx.lineWidth = 1;
        ctx.stroke();
      }

      ctx.fillStyle = 'rgba(255,255,255,0.3)';
      ctx.fillRect(nx + nw - 3, ny + 1, 2, Math.max(1, nh - 2));

      if (nh >= 7.5 && nw >= 22) {
        ctx.fillStyle = '#08090D';
        ctx.font = '700 7.5px "JetBrains Mono", monospace';
        ctx.textAlign = 'left';
        const label = `${NOTE_NAMES[note.pitch % 12]}${Math.floor(note.pitch / 12) - 1}`;
        ctx.fillText(label, nx + 3.5, ny + nh - 1.5);
      }
    }

    // 6. Live Playhead Indicator Bar (Cap + Soft Beam + Crisp Needle)
    const beamGrad = ctx.createLinearGradient(phX - 8, 0, phX + 8, 0);
    beamGrad.addColorStop(0, 'rgba(110, 196, 173, 0)');
    beamGrad.addColorStop(0.5, isLight ? 'rgba(2, 132, 199, 0.2)' : 'rgba(110, 196, 173, 0.2)');
    beamGrad.addColorStop(1, 'rgba(110, 196, 173, 0)');
    ctx.fillStyle = beamGrad;
    ctx.fillRect(phX - 8, ROLL_RULER_H, 16, gridH);

    // Needle
    ctx.strokeStyle = isLight ? '#0284C7' : '#6ec4ad';
    ctx.lineWidth = 1.6;
    ctx.beginPath();
    ctx.moveTo(phX, 2);
    ctx.lineTo(phX, h);
    ctx.stroke();

    // Ruler Playhead Cap Triangle
    ctx.fillStyle = isLight ? '#0284C7' : '#8ae0c8';
    ctx.beginPath();
    ctx.moveTo(phX - 4.5, 2);
    ctx.lineTo(phX + 4.5, 2);
    ctx.lineTo(phX, 9.5);
    ctx.closePath();
    ctx.fill();

    ctx.restore();
  }, [
    subView,
    rollSize,
    music.stepCount,
    channelNotes,
    selectedChannel,
    activeStep,
    activeBeatGroup,
    playheadSteps,
    scaleInfo,
    theme,
  ]);

  const handlePianoRollClick = (e: React.MouseEvent<HTMLCanvasElement>) => {
    if (!selectedChannel) return;
    const rect = e.currentTarget.getBoundingClientRect();
    const lx = e.clientX - rect.left;
    const ly = e.clientY - rect.top;
    if (lx < KEY_W || ly < ROLL_RULER_H) return;

    const gridH = Math.max(80, rollSize.h - ROLL_RULER_H);
    const pitchCount = PITCH_MAX - PITCH_MIN + 1;
    const row = Math.floor(((ly - ROLL_RULER_H) / gridH) * pitchCount);
    const rawPitch = Math.max(PITCH_MIN, Math.min(PITCH_MAX, PITCH_MAX - row));
    const step = Math.floor(((lx - KEY_W) / Math.max(1, rollSize.w - KEY_W)) * music.stepCount);

    const existing = channelNotes.find(
      (n) => n.pitch === rawPitch && step >= n.startStep && step < n.startStep + n.durationSteps,
    );

    if (existing) {
      if (e.shiftKey) {
        onEditNote('resize', {
          id: existing.id,
          channelId: selectedChannel.id,
          durationSteps: (existing.durationSteps % 4) + 1,
        });
      } else {
        onEditNote('delete', { id: existing.id, channelId: selectedChannel.id });
      }
    } else {
      const pitch = e.altKey ? rawPitch : snapPitchToScale(rawPitch, scaleInfo.pcs);
      onEditNote('add', {
        channelId: selectedChannel.id,
        pitch,
        startStep: Math.max(0, Math.min(music.stepCount - 1, step)),
        durationSteps: 2,
        velocity: 0.88,
      });
    }
  };

  const handleBpmChange = (nextBpm: number) => {
    const clamped = Math.max(60, Math.min(200, Math.round(nextBpm)));
    setBpmOverride(clamped);
    onSetBpm?.(clamped);
  };

  const handleScaleChange = (nextScale: string) => {
    setScaleLock(nextScale);
    onSetScaleLock?.(nextScale);
  };

  const formatPan = (pan: number): string => {
    if (Math.abs(pan) < 0.03) return 'C';
    const pct = Math.round(Math.abs(pan) * 100);
    return pan < 0 ? `L${pct}` : `R${pct}`;
  };

  return (
    <section className="studio-bottom">
      <div className="bottom-toolbar music-toolbar">
        <div className="topbar-group music-toolbar-left">
          <span className="tag cyan">音乐编曲台</span>
          <select
            className="select-input music-pattern-select"
            value={music.activePatternId}
            onChange={(e) => onSelectPattern(e.target.value)}
            title="切换乐句 Pattern"
          >
            {music.patterns.map((p) => (
              <option key={p.id} value={p.id}>
                {p.name}
              </option>
            ))}
          </select>

          <div className="music-bpm-control" title="左右拖动或单击编辑工程 BPM">
            <ScrubNumber
              label="BPM"
              value={effectiveBpm}
              min={60}
              max={200}
              step={1}
              precision={0}
              defaultValue={music.bpm}
              onChange={handleBpmChange}
            />
          </div>

          <select
            className="select-input music-scale-select"
            value={scaleLock}
            onChange={(e) => handleScaleChange(e.target.value)}
            title="音阶锁定 (Scale Lock) — 钢琴卷帘高亮音阶内音高并自动吸附，按住 Alt 可自由半音"
            aria-label="Scale Lock 音阶锁定"
          >
            {scaleSelectOptions.map((opt) => (
              <option key={opt} value={opt}>
                {opt}
              </option>
            ))}
          </select>

          <div className="scale-group">
            {([16, 32] as const).map((sc) => (
              <button
                key={sc}
                type="button"
                className={`scale-btn mono ${music.stepCount === sc ? 'active' : ''}`}
                onClick={() => onSetStepCount(sc)}
              >
                {sc} 步
              </button>
            ))}
          </div>

          <div className="scale-group">
            <button type="button" className={`scale-btn ${subView === 'split' ? 'active' : ''}`} onClick={() => setSubView('split')}>
              音序 + 钢琴卷帘
            </button>
            <button type="button" className={`scale-btn ${subView === 'mixer' ? 'active' : ''}`} onClick={() => setSubView('mixer')}>
              混音台
            </button>
          </div>
        </div>

        <div className="topbar-group music-toolbar-right">
          <button type="button" className="resolve-tl-tool" onClick={() => onQuickExportMusic('midi')}>
            <ExportIcon size={11} /> 导出 MIDI
          </button>
          <button type="button" className="pill-btn cyan" style={{ height: 22, padding: '0 8px', fontSize: 10.5 }} onClick={() => onQuickExportMusic('stems')}>
            <ExportIcon size={11} /> 分轨 Stems
          </button>
        </div>
      </div>

      {subView === 'split' ? (
        <div className="music-grid-split">
          <div className="drum-rack">
            <div className="field-row" style={{ marginBottom: 1 }}>
              <span className="card-sub">步进音序器 (Step Sequencer)</span>
              <span className="card-sub mono">
                Beat {activeBeatGroup + 1} · 第 {activeStep + 1}/{music.stepCount} 步
              </span>
            </div>

            {/* Aligned Beat-Group Column Markers (1, 2, 3, 4 ...) */}
            <div className="drum-beat-header" aria-label="拍号分组标尺">
              <div className="drum-beat-spacer mono">
                <span>4/4</span>
                <span>{effectiveBpm} BPM</span>
              </div>
              <div
                className="drum-beat-groups"
                style={{ gridTemplateColumns: `repeat(${beatGroupCount}, minmax(0, 1fr))` }}
              >
                {Array.from({ length: beatGroupCount }, (_, bIdx) => {
                  const isActiveBeat = bIdx === activeBeatGroup;
                  const isBarStart = bIdx % 4 === 0 && bIdx > 0;
                  return (
                    <div
                      key={bIdx}
                      className={[
                        'drum-beat-marker mono',
                        bIdx % 2 === 1 ? 'alt' : '',
                        isActiveBeat ? 'active' : '',
                        isBarStart ? 'bar-start' : '',
                      ].join(' ')}
                    >
                      <span className="drum-beat-num">{bIdx + 1}</span>
                      <span className="drum-beat-subticks">
                        <i /><i /><i /><i />
                      </span>
                    </div>
                  );
                })}
              </div>
            </div>

            {music.channels.map((ch) => (
              <div key={ch.id} className="drum-row">
                <div
                  className={`drum-label ${music.selectedChannelId === ch.id ? 'selected' : ''}`}
                  onClick={() => onSelectChannel(ch.id)}
                  role="button"
                  tabIndex={0}
                >
                  <span style={{ width: 5, height: 14, borderRadius: 2, background: ch.color, flexShrink: 0 }} />
                  <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap', flex: 1 }}>
                    {ch.name}
                  </span>
                  <span className="mono" style={{ fontSize: 8.5, opacity: 0.72 }}>
                    {ch.engine.toUpperCase()}
                  </span>
                </div>

                <button
                  type="button"
                  className={`track-mini-btn ${ch.muted ? 'on-mute' : ''}`}
                  onClick={() => onSelectChannel(ch.id, { muted: !ch.muted })}
                  title="Mute Channel"
                >
                  M
                </button>

                <div
                  className="steps-strip"
                  style={{ gridTemplateColumns: `repeat(${music.stepCount}, minmax(8px, 1fr))` }}
                >
                  {ch.steps.slice(0, music.stepCount).map((on, idx) => (
                    <button
                      key={idx}
                      type="button"
                      className={[
                        'step-pad',
                        Math.floor(idx / 4) % 2 === 1 ? 'beat-alt' : '',
                        idx % 4 === 0 && idx > 0 ? 'beat-edge' : '',
                        on ? 'active' : '',
                        idx === activeStep ? 'playing' : '',
                      ].join(' ')}
                      style={on ? { background: ch.color, color: ch.color } : undefined}
                      onClick={() => onToggleStep(ch.id, idx)}
                      title={`${ch.name} · Beat ${Math.floor(idx / 4) + 1}.${(idx % 4) + 1} (Step ${idx + 1})`}
                    />
                  ))}
                </div>
              </div>
            ))}
          </div>

          <div className="piano-roll-col">
            <div className="piano-roll-head">
              <div className="topbar-group">
                <span className="tag cyan">钢琴卷帘 · {selectedChannel?.name ?? '音轨'}</span>
                <span className="tag violet">{scaleLock}</span>
              </div>
              <span className="card-sub">单击增删音符 · Shift 调时值 · Alt 半音</span>
            </div>
            <div className="piano-roll-wrap" ref={rollWrapRef}>
              <canvas
                ref={rollCanvasRef}
                className="timeline-canvas"
                style={{ cursor: 'crosshair' }}
                onClick={handlePianoRollClick}
              />
            </div>
          </div>
        </div>
      ) : (
        <div className="mixer-strip-row">
          {music.mixer.map((strip) => (
            <div key={strip.id} className="mixer-ch">
              <div className="mixer-ch-head">
                <div className="mixer-ch-name">{strip.name}</div>
                {strip.sidechainSource ? (
                  <span className={`tag ${strip.sidechainActive ? 'crimson' : ''}`} style={{ fontSize: 8.5 }}>
                    SC←{strip.sidechainSource}
                  </span>
                ) : (
                  <span className="tag" style={{ fontSize: 8.5, opacity: 0.55 }}>Direct</span>
                )}
              </div>

              <div className="mixer-meter-zone">
                <div className="mixer-db-scale mono" aria-hidden="true">
                  <span>+6</span>
                  <span>0</span>
                  <span>-12</span>
                  <span>-∞</span>
                </div>
                <div className="meter-pair">
                  <div className="meter-slot">
                    <div className="meter-bar" style={{ height: `${Math.round(strip.peakL * 100)}%` }} />
                  </div>
                  <div className="meter-slot">
                    <div className="meter-bar" style={{ height: `${Math.round(strip.peakR * 100)}%` }} />
                  </div>
                </div>
              </div>

              <div style={{ width: '100%' }}>
                <ScrubNumber
                  value={strip.gainDb}
                  min={-36}
                  max={6}
                  step={0.5}
                  precision={1}
                  unit="dB"
                  defaultValue={0}
                  onChange={(gainDb) => onSetMixer(strip.id, { gainDb })}
                />
              </div>

              <div className="mixer-pan-wrap">
                <span className="mono mixer-pan-label">PAN {formatPan(strip.pan)}</span>
                <input
                  type="range"
                  className="range-slider"
                  min={-1}
                  max={1}
                  step={0.05}
                  value={strip.pan}
                  onChange={(e) => onSetMixer(strip.id, { pan: Number(e.target.value) })}
                  title={`Pan ${formatPan(strip.pan)}`}
                />
              </div>

              <div style={{ display: 'flex', gap: 5 }}>
                <button
                  type="button"
                  className={`track-mini-btn ${strip.muted ? 'on-mute' : ''}`}
                  onClick={() => onSetMixer(strip.id, { muted: !strip.muted })}
                  title="静音"
                >
                  M
                </button>
                <button
                  type="button"
                  className={`track-mini-btn ${strip.solo ? 'on-solo' : ''}`}
                  onClick={() => onSetMixer(strip.id, { solo: !strip.solo })}
                  title="独奏"
                >
                  S
                </button>
              </div>
            </div>
          ))}

          <div className="mixer-ch master">
            <div className="mixer-ch-head">
              <div className="mixer-ch-name" style={{ color: '#e28683' }}>MASTER BUS</div>
              <span className="tag green mono">{music.masterLufs.toFixed(1)} LUFS</span>
            </div>

            <div className="mixer-master-body">
              <div className="mixer-meter-zone">
                <div className="mixer-db-scale mono" aria-hidden="true">
                  <span>0</span>
                  <span>-6</span>
                  <span>-14</span>
                  <span>-∞</span>
                </div>
                <div className="meter-pair">
                  <div className="meter-slot">
                    <div className="meter-bar" style={{ height: '84%' }} />
                  </div>
                  <div className="meter-slot">
                    <div className="meter-bar" style={{ height: '81%' }} />
                  </div>
                </div>
              </div>

              <div className="mixer-master-stats mono">
                <div className="mixer-stat-row">
                  <span className="card-sub">True Peak</span>
                  <span>{music.masterPeakDb.toFixed(1)} dBTP</span>
                </div>
                <div className="mixer-stat-row">
                  <span className="card-sub">Tempo</span>
                  <span>{effectiveBpm} BPM</span>
                </div>
                <div className="mixer-stat-row">
                  <span className="card-sub">Scale</span>
                  <span>{scaleInfo.short}</span>
                </div>
                <div className="mixer-stat-row">
                  <span className="card-sub">Limiter</span>
                  <span style={{ color: 'var(--accent-ai-text)' }}>EBU R128</span>
                </div>
              </div>
            </div>
          </div>
        </div>
      )}
    </section>
  );
};
