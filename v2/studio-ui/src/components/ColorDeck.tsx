import React from 'react';
import type { EditInspectorState } from '../ipc/types';
import { ColorWheel } from './ColorAndEditInspector';
import { ScrubNumber } from './ScrubNumber';

interface ColorDeckProps {
  state: EditInspectorState;
  onPatch: (patch: Partial<EditInspectorState>) => void;
}

export const ColorDeck: React.FC<ColorDeckProps> = ({ state, onPatch }) => {
  const { grade, scopes } = state;
  const maxBin = Math.max(0.01, ...scopes.histogramLuma);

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
    <section className="resolve-color-deck" aria-label="DaVinci Color Primary Deck">
      {/* Left Pane: Primary Color Wheels (Lift / Gamma / Gain) */}
      <div className="resolve-color-pane">
        <div className="resolve-color-pane-head">
          <span>Primary Color Wheels · 三色轮</span>
          <button type="button" className="resolve-tl-tool" onClick={resetGrade}>
            ↺ Reset
          </button>
        </div>
        <div className="resolve-color-pane-body">
          <div className="wheels-row">
            <ColorWheel
              label="Lift 暗部"
              rgb={grade.lift}
              neutral={0}
              size={104}
              onChange={(lift) => onPatch({ grade: { ...grade, lift } })}
            />
            <ColorWheel
              label="Gamma 中灰"
              rgb={grade.gamma}
              neutral={1}
              size={104}
              onChange={(gamma) => onPatch({ grade: { ...grade, gamma } })}
            />
            <ColorWheel
              label="Gain 高光"
              rgb={grade.gain}
              neutral={1}
              size={104}
              onChange={(gain) => onPatch({ grade: { ...grade, gain } })}
            />
          </div>
        </div>
      </div>

      {/* Middle Pane: Primary Bars & Quick Resolve Look Presets */}
      <div className="resolve-color-pane">
        <div className="resolve-color-pane-head">
          <span>Primary Balance · 一级校色</span>
          <span className="mono" style={{ color: 'var(--text-muted)' }}>
            Rec.709
          </span>
        </div>
        <div className="resolve-color-pane-body">
          <div className="field-grid-2">
            <ScrubNumber
              label="Contrast 对比"
              value={grade.contrast}
              min={0.3}
              max={2.2}
              step={0.02}
              precision={2}
              isModified={Math.abs(grade.contrast - 1) > 0.01}
              onChange={(contrast) => onPatch({ grade: { ...grade, contrast } })}
              onReset={() => onPatch({ grade: { ...grade, contrast: 1 } })}
            />
            <ScrubNumber
              label="Saturation 饱和"
              value={grade.saturation}
              min={0}
              max={2.5}
              step={0.02}
              precision={2}
              isModified={Math.abs(grade.saturation - 1) > 0.01}
              onChange={(saturation) => onPatch({ grade: { ...grade, saturation } })}
              onReset={() => onPatch({ grade: { ...grade, saturation: 1 } })}
            />
            <ScrubNumber
              label="Temp 色温"
              value={grade.temperature}
              min={-1}
              max={1}
              step={0.02}
              precision={2}
              isModified={Math.abs(grade.temperature) > 0.01}
              onChange={(temperature) => onPatch({ grade: { ...grade, temperature } })}
              onReset={() => onPatch({ grade: { ...grade, temperature: 0 } })}
            />
            <ScrubNumber
              label="Tint 色调"
              value={grade.tint}
              min={-1}
              max={1}
              step={0.02}
              precision={2}
              isModified={Math.abs(grade.tint) > 0.01}
              onChange={(tint) => onPatch({ grade: { ...grade, tint } })}
              onReset={() => onPatch({ grade: { ...grade, tint: 0 } })}
            />
          </div>
          <div className="field-row" style={{ gap: 4 }}>
            <span className="field-label">Quick Look 预设</span>
            <div style={{ display: 'flex', gap: 3 }}>
              <button type="button" className="resolve-tl-tool" onClick={() => applyLook('teal_orange')}>Teal/Orange</button>
              <button type="button" className="resolve-tl-tool" onClick={() => applyLook('film_2383')}>2383 Film</button>
              <button type="button" className="resolve-tl-tool" onClick={() => applyLook('bleach')}>Bleach</button>
            </div>
          </div>
        </div>
      </div>

      {/* Right Pane: Live Video Scopes (Histogram + RGB Parade) */}
      <div className="resolve-color-pane">
        <div className="resolve-color-pane-head">
          <span>Video Scopes · 实时示波器</span>
          <span className="mono" style={{ color: 'var(--text-muted)' }}>
            Y {Math.round(scopes.lumaMean * 100)}%
          </span>
        </div>
        <div className="resolve-color-pane-body">
          <div className="scope-grid">
            <div className="scope-hist" title="Luma Histogram">
              {scopes.histogramLuma.map((v, idx) => (
                <div
                  key={idx}
                  className="scope-hist-bar"
                  style={{ height: `${Math.max(4, Math.round((v / maxBin) * 100))}%` }}
                />
              ))}
            </div>
            <div className="scope-bars" title="RGB / Y Parade">
              {[
                { k: 'R', v: scopes.rMean, c: '#e05a54' },
                { k: 'G', v: scopes.gMean, c: '#4ab883' },
                { k: 'B', v: scopes.bMean, c: '#5492ce' },
                { k: 'Y', v: scopes.lumaMean, c: '#c8c8d2' },
              ].map((col) => (
                <div key={col.k} className="scope-col">
                  <div
                    className="scope-fill"
                    style={{ height: `${Math.max(5, Math.round(col.v * 100))}%`, background: col.c }}
                  />
                  <span className="mono" style={{ fontSize: 9, color: 'var(--text-muted)' }}>
                    {col.k}
                  </span>
                </div>
              ))}
            </div>
          </div>
          <div className="field-row mono" style={{ fontSize: 10, color: 'var(--text-muted)' }}>
            <span>Black Clip: {scopes.blackClipPct.toFixed(1)}%</span>
            <span>White Clip: {scopes.whiteClipPct.toFixed(1)}%</span>
          </div>
        </div>
      </div>
    </section>
  );
};
