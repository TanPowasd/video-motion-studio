import React, { useEffect, useRef, useState } from 'react';
import type { EditInspectorState } from '../ipc/types';
import { ColorWheel } from './ColorAndEditInspector';
import { ScrubNumber } from './ScrubNumber';

interface ColorDeckProps {
  state: EditInspectorState;
  onPatch: (patch: Partial<EditInspectorState>, coalesceKey?: string) => void;
}

export const ColorDeck: React.FC<ColorDeckProps> = ({ state, onPatch }) => {
  const { grade, scopes } = state;
  const maxBin = Math.max(0.01, ...scopes.histogramLuma);
  const paradeWrapRef = useRef<HTMLDivElement | null>(null);
  const paradeCanvasRef = useRef<HTMLCanvasElement | null>(null);
  const [paradeSize, setParadeSize] = useState({ w: 196, h: 108 });

  useEffect(() => {
    const el = paradeWrapRef.current;
    if (!el) return;
    const update = () => {
      const r = el.getBoundingClientRect();
      setParadeSize({
        w: Math.max(120, Math.floor(r.width)),
        h: Math.max(76, Math.floor(r.height)),
      });
    };
    update();
    const ro = new ResizeObserver(update);
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  // Real-time high-DPI RGB Parade canvas driven deterministically by scopes + 3-way grade
  useEffect(() => {
    const canvas = paradeCanvasRef.current;
    if (!canvas) return;
    const { w, h } = paradeSize;
    const dpr = window.devicePixelRatio || 1;
    canvas.width = w * dpr;
    canvas.height = h * dpr;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;

    ctx.save();
    ctx.scale(dpr, dpr);

    const padT = 8;
    const padB = 16;
    const padL = 22;
    const padR = 6;
    const plotW = Math.max(60, w - padL - padR);
    const plotH = Math.max(40, h - padT - padB);

    ctx.fillStyle = '#121215';
    ctx.fillRect(0, 0, w, h);

    // IRE horizontal graticule (100, 75, 50, 25, 0)
    ctx.font = '8px "JetBrains Mono", monospace';
    ctx.textAlign = 'right';
    for (let i = 0; i <= 4; i++) {
      const ire = 100 - i * 25;
      const y = Math.round(padT + (plotH * i) / 4) + 0.5;
      ctx.strokeStyle = i === 2 ? 'rgba(255,255,255,0.09)' : 'rgba(255,255,255,0.045)';
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.moveTo(padL, y);
      ctx.lineTo(w - padR, y);
      ctx.stroke();
      if (i === 0 || i === 2 || i === 4) {
        ctx.fillStyle = '#5c5c66';
        ctx.fillText(String(ire), padL - 4, y + 2.5);
      }
    }

    const colW = plotW / 3;
    const channels = [
      {
        label: 'R',
        mean: scopes.rMean,
        lift: grade.lift[0],
        gamma: grade.gamma[0],
        gain: grade.gain[0],
        shift: grade.temperature * 0.14,
        color: '#e55b5b',
        glow: 'rgba(229, 91, 91, 0.24)',
        seed: 0.7,
      },
      {
        label: 'G',
        mean: scopes.gMean,
        lift: grade.lift[1],
        gamma: grade.gamma[1],
        gain: grade.gain[1],
        shift: -grade.tint * 0.12,
        color: '#4bc98a',
        glow: 'rgba(75, 201, 138, 0.24)',
        seed: 1.9,
      },
      {
        label: 'B',
        mean: scopes.bMean,
        lift: grade.lift[2],
        gamma: grade.gamma[2],
        gain: grade.gain[2],
        shift: -grade.temperature * 0.14,
        color: '#4ca6ee',
        glow: 'rgba(76, 166, 238, 0.24)',
        seed: 3.1,
      },
    ];

    const hist = scopes.histogramLuma.length > 0 ? scopes.histogramLuma : [10, 30, 60, 80, 50, 25];

    channels.forEach((ch, ci) => {
      const x0 = padL + ci * colW;
      const innerX = x0 + 3;
      const innerW = Math.max(16, colW - 6);

      // Column separator
      if (ci > 0) {
        ctx.strokeStyle = 'rgba(255,255,255,0.065)';
        ctx.beginPath();
        ctx.moveTo(Math.round(x0) + 0.5, padT);
        ctx.lineTo(Math.round(x0) + 0.5, padT + plotH);
        ctx.stroke();
      }

      const samples = 24;
      const spread = Math.max(0.14, Math.min(0.46, 0.24 * grade.contrast * (0.7 + grade.saturation * 0.25)));
      const floorIre = Math.max(0.01, Math.min(0.88, ch.mean - spread + ch.lift * 0.85 + ch.shift * 0.4));
      const ceilIre = Math.max(floorIre + 0.08, Math.min(0.99, ch.mean + spread * ch.gain + ch.shift * 0.6));
      const midIre = Math.max(
        floorIre + 0.02,
        Math.min(ceilIre - 0.02, floorIre + (ceilIre - floorIre) * Math.pow(0.5, 1 / Math.max(0.35, ch.gamma))),
      );

      // Draw vertical parade scanlines (phosphor density look)
      for (let s = 0; s < samples; s++) {
        const u = s / (samples - 1);
        const hIdx = Math.min(hist.length - 1, Math.floor(u * hist.length));
        const hNorm = hist[hIdx] / maxBin;
        const wave = 0.5 + 0.32 * Math.sin(u * Math.PI * 2.4 + ch.seed) + 0.18 * Math.cos(u * Math.PI * 5.2 - ch.seed);
        const localTop = Math.min(0.99, Math.max(0.04, midIre + (ceilIre - midIre) * (0.35 + 0.65 * wave * (0.55 + 0.45 * hNorm))));
        const localBot = Math.max(0.01, Math.min(localTop - 0.04, floorIre + (midIre - floorIre) * (0.2 + 0.5 * (1 - wave))));
        const localCore = localBot + (localTop - localBot) * (0.45 + 0.25 * hNorm);

        const px = innerX + u * innerW;
        const yTop = padT + (1 - localTop) * plotH;
        const yBot = padT + (1 - localBot) * plotH;
        const yCore = padT + (1 - localCore) * plotH;

        ctx.strokeStyle = ch.glow;
        ctx.lineWidth = Math.max(1.2, innerW / samples);
        ctx.beginPath();
        ctx.moveTo(px, yTop);
        ctx.lineTo(px, yBot);
        ctx.stroke();

        // Bright core trace band
        ctx.strokeStyle = ch.color;
        ctx.lineWidth = Math.max(1.2, (innerW / samples) * 0.85);
        ctx.beginPath();
        ctx.moveTo(px, Math.max(yTop, yCore - 3.5));
        ctx.lineTo(px, Math.min(yBot, yCore + 3.5));
        ctx.stroke();
      }

      // Mean indicator hairline per channel
      const meanY = Math.round(padT + (1 - ch.mean) * plotH) + 0.5;
      ctx.strokeStyle = ch.color;
      ctx.globalAlpha = 0.55;
      ctx.lineWidth = 1;
      ctx.setLineDash([2, 2]);
      ctx.beginPath();
      ctx.moveTo(innerX, meanY);
      ctx.lineTo(innerX + innerW, meanY);
      ctx.stroke();
      ctx.setLineDash([]);
      ctx.globalAlpha = 1;

      // Footer channel label
      ctx.fillStyle = ch.color;
      ctx.font = '600 8.5px "JetBrains Mono", monospace';
      ctx.textAlign = 'center';
      ctx.fillText(ch.label, x0 + colW / 2, h - 4);
    });

    ctx.restore();
  }, [paradeSize, scopes, grade, maxBin]);

  const resetGrade = () =>
    onPatch({
      grade: {
        lift: [0, 0, 0],
        gamma: [1, 1, 1],
        gain: [1, 1, 1],
        contrast: 1,
        saturation: 1,
        temperature: 0,
        tint: 0,
      },
    });

  const applyLook = (preset: 'neutral' | 'teal_orange' | 'film_2383' | 'bleach') => {
    if (preset === 'neutral') return resetGrade();
    if (preset === 'teal_orange') {
      onPatch({
        grade: {
          ...grade,
          lift: [-0.04, 0.01, 0.05],
          gamma: [1.02, 1.0, 0.96],
          gain: [1.08, 1.01, 0.92],
          contrast: 1.15,
          saturation: 1.18,
          temperature: 0.14,
          tint: -0.04,
        },
      });
    } else if (preset === 'film_2383') {
      onPatch({
        grade: {
          ...grade,
          lift: [-0.02, -0.01, 0.02],
          gamma: [1.0, 0.99, 0.97],
          gain: [1.05, 1.02, 0.96],
          contrast: 1.22,
          saturation: 1.08,
          temperature: 0.08,
          tint: 0.02,
        },
      });
    } else {
      onPatch({
        grade: {
          ...grade,
          lift: [-0.05, -0.05, -0.04],
          gamma: [0.96, 0.96, 0.98],
          gain: [1.14, 1.14, 1.12],
          contrast: 1.38,
          saturation: 0.55,
          temperature: -0.06,
          tint: 0.0,
        },
      });
    }
  };

  return (
    <section className="resolve-color-deck" aria-label="一级调色台">
      {/* Left Pane: Primary Color Wheels (Lift / Gamma / Gain) with Resolve Luma Master & RGB Readouts */}
      <div className="resolve-color-pane">
        <div className="resolve-color-pane-head">
          <span className="resolve-color-head-title">
            三色轮 <span className="mono card-sub">YRGB</span>
          </span>
          <button type="button" className="resolve-tl-tool" onClick={resetGrade}>
            重置全部
          </button>
        </div>
        <div className="resolve-color-pane-body">
          <div className="wheels-row deck-wheels">
            <ColorWheel
              label="暗部 Lift"
              rgb={grade.lift}
              neutral={0}
              size={92}
              showMaster
              onChange={(lift) => onPatch({ grade: { ...grade, lift } }, 'deck:grade:lift')}
            />
            <ColorWheel
              label="中灰 Gamma"
              rgb={grade.gamma}
              neutral={1}
              size={92}
              showMaster
              onChange={(gamma) => onPatch({ grade: { ...grade, gamma } }, 'deck:grade:gamma')}
            />
            <ColorWheel
              label="高光 Gain"
              rgb={grade.gain}
              neutral={1}
              size={92}
              showMaster
              onChange={(gain) => onPatch({ grade: { ...grade, gain } }, 'deck:grade:gain')}
            />
          </div>
        </div>
      </div>

      {/* Middle Pane: Primary Controls & Film Look Presets */}
      <div className="resolve-color-pane">
        <div className="resolve-color-pane-head">
          <span>一级校色</span>
          <span className="mono" style={{ color: 'var(--text-muted)' }}>Rec.709</span>
        </div>
        <div className="resolve-color-pane-body">
          <div className="field-grid-2">
            <ScrubNumber label="对比度" value={grade.contrast} min={0.4} max={2.0} step={0.02} precision={2} defaultValue={1} onChange={(contrast) => onPatch({ grade: { ...grade, contrast } }, 'deck:grade:contrast')} />
            <ScrubNumber label="饱和度" value={grade.saturation} min={0} max={2.0} step={0.02} precision={2} defaultValue={1} onChange={(saturation) => onPatch({ grade: { ...grade, saturation } }, 'deck:grade:sat')} />
            <ScrubNumber label="色温" value={grade.temperature} min={-1} max={1} step={0.02} precision={2} defaultValue={0} onChange={(temperature) => onPatch({ grade: { ...grade, temperature } }, 'deck:grade:temp')} />
            <ScrubNumber label="色调" value={grade.tint} min={-1} max={1} step={0.02} precision={2} defaultValue={0} onChange={(tint) => onPatch({ grade: { ...grade, tint } }, 'deck:grade:tint')} />
          </div>
          <div className="field-grid-2" style={{ gap: 5 }}>
            <button type="button" className="pill-btn" style={{ justifyContent: 'center' }} onClick={() => applyLook('neutral')}>
              中性还原
            </button>
            <button type="button" className="pill-btn" style={{ justifyContent: 'center' }} onClick={() => applyLook('teal_orange')}>
              青橙电影
            </button>
            <button type="button" className="pill-btn" style={{ justifyContent: 'center' }} onClick={() => applyLook('film_2383')}>
              2383 胶片
            </button>
            <button type="button" className="pill-btn" style={{ justifyContent: 'center' }} onClick={() => applyLook('bleach')}>
              银留白
            </button>
          </div>
        </div>
      </div>

      {/* Right Pane: Real-Time Dual Scopes (RGB Parade + Luma Histogram) */}
      <div className="resolve-color-pane">
        <div className="resolve-color-pane-head">
          <span>实时示波器 · RGB 分量 + 亮度</span>
          <span className="mono" style={{ color: 'var(--text-muted)' }}>
            Y {Math.round(scopes.lumaMean * 100)}%
          </span>
        </div>
        <div className="resolve-color-pane-body scope-deck-body">
          <div className="deck-scope-split">
            <div className="deck-parade-wrap" ref={paradeWrapRef} title="RGB 分量示波器 (RGB Parade)">
              <span className="deck-scope-badge mono">RGB PARADE</span>
              <canvas ref={paradeCanvasRef} className="deck-parade-canvas" />
            </div>

            <div className="deck-hist-wrap" title="亮度直方图 (Luma Histogram)">
              <span className="deck-scope-badge mono">LUMA</span>
              <div className="scope-hist deck-hist">
                {scopes.histogramLuma.map((v, i) => (
                  <div
                    key={i}
                    className="scope-hist-bar"
                    style={{ height: `${Math.max(4, Math.round((v / maxBin) * 100))}%` }}
                  />
                ))}
              </div>
            </div>
          </div>

          <div className="deck-scope-footer mono">
            <div className="deck-scope-rgb-stats">
              <span className="wheel-rgb-key r">R {Math.round(scopes.rMean * 100)}%</span>
              <span className="wheel-rgb-key g">G {Math.round(scopes.gMean * 100)}%</span>
              <span className="wheel-rgb-key b">B {Math.round(scopes.bMean * 100)}%</span>
            </div>
            <div className="deck-scope-clip-stats">
              <span>暗裁 {scopes.blackClipPct.toFixed(1)}%</span>
              <span>亮裁 {scopes.whiteClipPct.toFixed(1)}%</span>
            </div>
          </div>
        </div>
      </div>
    </section>
  );
};
