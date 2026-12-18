import React, { useEffect, useRef, useState } from 'react';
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
}

const KEY_W = 44;
const PITCH_MIN = 48; // C3
const PITCH_MAX = 79; // G5
const NOTE_NAMES = ['C', 'C#', 'D', 'D#', 'E', 'F', 'F#', 'G', 'G#', 'A', 'A#', 'B'];
const BLACK_KEYS = new Set([1, 3, 6, 8, 10]);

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
}) => {
  const [subView, setSubView] = useState<'split' | 'mixer'>('split');
  const rollWrapRef = useRef<HTMLDivElement | null>(null);
  const rollCanvasRef = useRef<HTMLCanvasElement | null>(null);
  const [rollSize, setRollSize] = useState({ w: 460, h: 260 });

  const activeStep = Math.floor(transport.beat * 4) % music.stepCount;
  const selectedChannel =
    music.channels.find((c) => c.id === music.selectedChannelId) ?? music.channels[0];
  const channelNotes = music.notes.filter((n) => n.channelId === selectedChannel?.id);

  useEffect(() => {
    if (subView !== 'split') return;
    const el = rollWrapRef.current;
    if (!el) return;
    const update = () => {
      const r = el.getBoundingClientRect();
      setRollSize({ w: Math.max(220, Math.floor(r.width)), h: Math.max(150, Math.floor(r.height)) });
    };
    update();
    const ro = new ResizeObserver(update);
    ro.observe(el);
    return () => ro.disconnect();
  }, [subView]);

  // High-DPI Theme-Aware Interactive Piano Roll Canvas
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
    const pitchCount = PITCH_MAX - PITCH_MIN + 1;
    const rowH = h / pitchCount;
    const gridW = w - KEY_W;
    const stepW = gridW / music.stepCount;

    for (let i = 0; i < pitchCount; i++) {
      const pitch = PITCH_MAX - i;
      const y = i * rowH;
      const semi = pitch % 12;
      const isBlack = BLACK_KEYS.has(semi);

      ctx.fillStyle = isLight
        ? isBlack ? '#EAE9E3' : '#F8F8F4'
        : isBlack ? '#0A0D14' : '#101521';
      ctx.fillRect(KEY_W, y, gridW, rowH);

      ctx.fillStyle = isBlack ? '#1C2231' : isLight ? '#FFFFFF' : '#D5DCE8';
      ctx.fillRect(0, y, KEY_W - 1, Math.max(1, rowH - 0.5));

      if (semi === 0) {
        ctx.fillStyle = '#0B0D14';
        ctx.font = '700 8.5px "JetBrains Mono", monospace';
        ctx.fillText(`C${Math.floor(pitch / 12) - 1}`, 5, y + rowH - 1.5);
        ctx.strokeStyle = isLight ? 'rgba(2,132,199,0.22)' : 'rgba(56,189,248,0.22)';
        ctx.beginPath();
        ctx.moveTo(KEY_W, y + rowH);
        ctx.lineTo(w, y + rowH);
        ctx.stroke();
      }
    }

    for (let s = 0; s <= music.stepCount; s++) {
      const x = Math.round(KEY_W + s * stepW) + 0.5;
      ctx.strokeStyle =
        s % 4 === 0
          ? isLight ? 'rgba(2,132,199,0.22)' : 'rgba(56,189,248,0.22)'
          : isLight ? 'rgba(17,21,32,0.06)' : 'rgba(255,255,255,0.045)';
      ctx.beginPath();
      ctx.moveTo(x, 0);
      ctx.lineTo(x, h);
      ctx.stroke();
    }

    // Active playhead column glow
    ctx.fillStyle = isLight ? 'rgba(2, 132, 199, 0.09)' : 'rgba(56, 189, 248, 0.09)';
    ctx.fillRect(KEY_W + activeStep * stepW, 0, stepW, h);

    const noteColor = selectedChannel?.color ?? '#34D399';
    for (const note of channelNotes) {
      if (note.pitch < PITCH_MIN || note.pitch > PITCH_MAX) continue;
      const row = PITCH_MAX - note.pitch;
      const nx = KEY_W + note.startStep * stepW + 1;
      const ny = row * rowH + 1;
      const nw = Math.max(6, note.durationSteps * stepW - 2);
      const nh = Math.max(4, rowH - 2);

      ctx.fillStyle = noteColor;
      ctx.beginPath();
      ctx.roundRect(nx, ny, nw, nh, 3.5);
      ctx.fill();

      ctx.fillStyle = 'rgba(255,255,255,0.28)';
      ctx.fillRect(nx + nw - 3, ny + 1, 2, nh - 2);

      if (nh >= 8 && nw >= 22) {
        ctx.fillStyle = '#08090D';
        ctx.font = '700 8px "JetBrains Mono", monospace';
        const label = `${NOTE_NAMES[note.pitch % 12]}${Math.floor(note.pitch / 12) - 1}`;
        ctx.fillText(label, nx + 4, ny + nh - 1.5);
      }
    }

    const phX = KEY_W + ((transport.beat * 4) % music.stepCount) * stepW;
    ctx.strokeStyle = isLight ? '#0284C7' : '#38BDF8';
    ctx.lineWidth = 1.6;
    ctx.beginPath();
    ctx.moveTo(phX, 0);
    ctx.lineTo(phX, h);
    ctx.stroke();

    ctx.restore();
  }, [subView, rollSize, music.stepCount, channelNotes, selectedChannel, activeStep, transport.beat, theme]);

  const handlePianoRollClick = (e: React.MouseEvent<HTMLCanvasElement>) => {
    if (!selectedChannel) return;
    const rect = e.currentTarget.getBoundingClientRect();
    const lx = e.clientX - rect.left;
    const ly = e.clientY - rect.top;
    if (lx < KEY_W) return;

    const pitchCount = PITCH_MAX - PITCH_MIN + 1;
    const row = Math.floor((ly / rollSize.h) * pitchCount);
    const pitch = Math.max(PITCH_MIN, Math.min(PITCH_MAX, PITCH_MAX - row));
    const step = Math.floor(((lx - KEY_W) / (rollSize.w - KEY_W)) * music.stepCount);

    const existing = channelNotes.find(
      (n) => n.pitch === pitch && step >= n.startStep && step < n.startStep + n.durationSteps,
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
      onEditNote('add', {
        channelId: selectedChannel.id,
        pitch,
        startStep: Math.max(0, Math.min(music.stepCount - 1, step)),
        durationSteps: 2,
        velocity: 0.88,
      });
    }
  };

  return (
    <section className="studio-bottom">
      <div className="bottom-toolbar" style={{ display: 'flex', justifyContent: 'space-between' }}>
        <div className="topbar-group">
          <span className="tag cyan">音乐编曲台</span>
          <select
            className="select-input"
            style={{ width: 164, padding: '2px 7px', height: 22 }}
            value={music.activePatternId}
            onChange={(e) => onSelectPattern(e.target.value)}
          >
            {music.patterns.map((p) => (
              <option key={p.id} value={p.id}>
                {p.name}
              </option>
            ))}
          </select>
          <span className="tag mono">{music.bpm} BPM</span>
          <span className="tag violet">{music.scaleLock}</span>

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

        <div className="topbar-group">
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
            <div className="field-row" style={{ marginBottom: 2 }}>
              <span className="card-sub">步进音序器 (Step Sequencer)</span>
              <span className="card-sub mono">第 {activeStep + 1}/{music.stepCount} 步</span>
            </div>
            {music.channels.map((ch) => (
              <div key={ch.id} className="drum-row">
                <div
                  className={`drum-label ${music.selectedChannelId === ch.id ? 'selected' : ''}`}
                  onClick={() => onSelectChannel(ch.id)}
                  role="button"
                  tabIndex={0}
                >
                  <span style={{ width: 6, height: 14, borderRadius: 3, background: ch.color, flexShrink: 0 }} />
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
                        on ? 'active' : '',
                        idx === activeStep ? 'playing' : '',
                      ].join(' ')}
                      style={on ? { background: ch.color, color: ch.color } : undefined}
                      onClick={() => onToggleStep(ch.id, idx)}
                      title={`${ch.name} · Step ${idx + 1}`}
                    />
                  ))}
                </div>
              </div>
            ))}
          </div>

          <div className="piano-roll-wrap" ref={rollWrapRef}>
            <div
              style={{
                position: 'absolute',
                top: 6,
                right: 10,
                zIndex: 4,
                pointerEvents: 'none',
                display: 'flex',
                gap: 6,
              }}
            >
              <span className="tag cyan">钢琴卷帘 · {selectedChannel?.name ?? '音轨'}</span>
              <span className="tag">单击增删音符 · Shift+单击调时值</span>
            </div>
            <canvas
              ref={rollCanvasRef}
              className="timeline-canvas"
              style={{ cursor: 'crosshair' }}
              onClick={handlePianoRollClick}
            />
          </div>
        </div>
      ) : (
        <div className="mixer-strip-row">
          {music.mixer.map((strip) => (
            <div key={strip.id} className="mixer-ch">
              <div style={{ fontSize: 11, fontWeight: 600, textAlign: 'center' }}>{strip.name}</div>
              {strip.sidechainSource ? (
                <span className={`tag ${strip.sidechainActive ? 'crimson' : ''}`} style={{ fontSize: 8.5 }}>
                  SC←{strip.sidechainSource}
                </span>
              ) : (
                <span className="tag" style={{ fontSize: 8.5, opacity: 0.55 }}>No SC</span>
              )}

              <div className="meter-pair">
                <div className="meter-bar" style={{ height: `${Math.round(strip.peakL * 100)}%` }} />
                <div className="meter-bar" style={{ height: `${Math.round(strip.peakR * 100)}%` }} />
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

              <input
                type="range"
                className="range-slider"
                min={-1}
                max={1}
                step={0.05}
                value={strip.pan}
                onChange={(e) => onSetMixer(strip.id, { pan: Number(e.target.value) })}
                title={`Pan ${strip.pan.toFixed(2)}`}
              />

              <div style={{ display: 'flex', gap: 5 }}>
                <button
                  type="button"
                  className={`track-mini-btn ${strip.muted ? 'on-mute' : ''}`}
                  onClick={() => onSetMixer(strip.id, { muted: !strip.muted })}
                >
                  M
                </button>
                <button
                  type="button"
                  className={`track-mini-btn ${strip.solo ? 'on-solo' : ''}`}
                  onClick={() => onSetMixer(strip.id, { solo: !strip.solo })}
                >
                  S
                </button>
              </div>
            </div>
          ))}

          <div className="mixer-ch master">
            <div style={{ fontSize: 11, fontWeight: 700, color: 'var(--accent-crimson)' }}>MASTER</div>
            <span className="tag green mono">{music.masterLufs.toFixed(1)} LUFS</span>
            <div className="meter-pair">
              <div className="meter-bar" style={{ height: '84%' }} />
              <div className="meter-bar" style={{ height: '81%' }} />
            </div>
            <span className="mono" style={{ fontSize: 10, color: 'var(--text-secondary)' }}>
              Peak {music.masterPeakDb.toFixed(1)} dBTP
            </span>
            <span className="card-sub">EBU R128 Limiter</span>
          </div>
        </div>
      )}
    </section>
  );
};
