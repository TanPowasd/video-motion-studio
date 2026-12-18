import React from 'react';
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
      {/* Left Pane: Primary Color Wheels (Lift / Gamma / Gain) */}
      <div className="resolve-color-pane">
        <div className="resolve-color-pane-head">
          <span>三色轮</span>
          <button type="button" className="resolve-tl-tool" onClick={resetGrade}>
            重置全部
          </button>
        </div>
        <div className="resolve-color-pane-body">
          <div className="wheels-row">
            <ColorWheel
              label="暗部 Lift"
              rgb={grade.lift}
              neutral={0}
              size={100}
              onChange={(lift) => onPatch({ grade: { ...grade, lift } }, 'deck:grade:lift')}
            />
            <ColorWheel
              label="中灰 Gamma"
              rgb={grade.gamma}
              neutral={1}
              size={100}
              onChange={(gamma) => onPatch({ grade: { ...grade, gamma } }, 'deck:grade:gamma')}
            />
            <ColorWheel
              label="高光 Gain"
              rgb={grade.gain}
              neutral={1}
              size={100}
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

      {/* Right Pane: Real-Time Scopes */}
      <div className="resolve-color-pane">
        <div className="resolve-color-pane-head">
          <span>实时示波器</span>
          <span className="mono" style={{ color: 'var(--text-muted)' }}>
            亮度 {Math.round(scopes.lumaMean * 100)}%
          </span>
        </div>
        <div className="resolve-color-pane-body">
          <div className="scope-hist" style={{ height: 76 }}>
            {scopes.histogramLuma.map((v, i) => (
              <div
                key={i}
                className="scope-hist-bar"
                style={{ height: `${Math.max(4, Math.round((v / maxBin) * 100))}%` }}
              />
            ))}
          </div>
          <div className="field-row mono card-sub">
            <span>暗部裁切 {scopes.blackClipPct.toFixed(1)}%</span>
            <span>高光裁切 {scopes.whiteClipPct.toFixed(1)}%</span>
          </div>
          <div className="field-row mono card-sub">
            <span>R {Math.round(scopes.rMean * 100)}%</span>
            <span>G {Math.round(scopes.gMean * 100)}%</span>
            <span>B {Math.round(scopes.bMean * 100)}%</span>
          </div>
        </div>
      </div>
    </section>
  );
};
