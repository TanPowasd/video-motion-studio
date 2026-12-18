import React, { useState } from 'react';
import type {
  AeLayerItem,
  CompPostFxState,
  EditInspectorState,
  NleOp,
  StudioState,
} from '../ipc/types';
import { ScrubNumber } from './ScrubNumber';

interface AePropertiesPaneProps {
  compact: boolean;
  state: StudioState;
  selectedAeLayerId: string | null;
  onSelectAeLayer: (id: string | null) => void;
  onNleOp: (op: NleOp) => void;
  onEditPatch: (patch: Partial<EditInspectorState>) => void;
}

const DEFAULT_POSTFX: CompPostFxState = {
  bloomIntensity: 0,
  chromaticAberrationPx: 0,
  vignette: 0,
  scanlines: 0,
  filmGrain: 0,
  halationStrength: 0,
  radialBlurStrength: 0,
  halftoneStrength: 0,
  quadtreeStrength: 0,
  exposure: 1,
};

const SHAPE_OPTIONS: Array<{ id: string; label: string }> = [
  { id: 'ring', label: '圆环 Ring' },
  { id: 'rounded_rect', label: '圆角矩形' },
  { id: 'circle', label: '圆形' },
  { id: 'star', label: '五角星' },
  { id: 'swiss_sparkle', label: '四角星芒' },
  { id: 'polygon', label: '多边形' },
  { id: 'cross', label: '十字准星' },
  { id: 'chevron', label: '箭头' },
];

const TRANSITION_OPTIONS: Array<{ id: string; label: string }> = [
  { id: 'none', label: '无转场' },
  { id: 'cross_dissolve', label: '交叉叠化' },
  { id: 'hdr_flash', label: 'HDR 闪白' },
  { id: 'whip_pan', label: '甩镜模糊' },
  { id: 'zoom_punch', label: '冲击缩放' },
  { id: 'glitch_split', label: 'RGB 故障切' },
  { id: 'diagonal_wipe', label: '激光斜切' },
];

export const AePropertiesPane: React.FC<AePropertiesPaneProps> = ({
  compact,
  state,
  selectedAeLayerId,
  onSelectAeLayer,
  onNleOp,
  onEditPatch,
}) => {
  const [subTab, setSubTab] = useState<'layer' | 'postfx' | 'compositing'>('layer');
  const aeLayers = state.editInspector.aeLayers ?? [];
  const selectedLayer: AeLayerItem | null =
    aeLayers.find((l) => l.id === selectedAeLayerId) ?? null;
  const selectedClip =
    state.timeline.clips.find((c) => c.id === state.timeline.selectedClipId && c.trackId !== 'AE1') ??
    state.timeline.clips.find((c) => c.trackId.startsWith('V')) ??
    null;
  const postFx: CompPostFxState = state.editInspector.postFx ?? DEFAULT_POSTFX;

  const patchLayer = (patch: Record<string, unknown>) => {
    if (!selectedLayer) return;
    onNleOp({
      op: 'update_ae_layer',
      layerId: selectedLayer.id,
      patch,
      timeSec: state.transport.seconds,
    });
  };

  const patchPostFx = (patch: Partial<CompPostFxState>) => {
    onNleOp({ op: 'update_post_fx', patch });
  };

  return (
    <section className={`dr-media-pane ${compact ? 'compact' : ''}`} aria-label="AE 图层属性与 GPU 特效栈">
      <div className="dr-media-subbar">
        <div className="topbar-group">
          <button
            type="button"
            className={`resolve-tl-tool ${subTab === 'layer' ? 'active' : ''}`}
            onClick={() => setSubTab('layer')}
          >
            图层属性
          </button>
          <button
            type="button"
            className={`resolve-tl-tool ${subTab === 'postfx' ? 'active' : ''}`}
            onClick={() => setSubTab('postfx')}
          >
            GPU 特效栈
          </button>
          <button
            type="button"
            className={`resolve-tl-tool ${subTab === 'compositing' ? 'active' : ''}`}
            onClick={() => setSubTab('compositing')}
          >
            转场与遮罩
          </button>
        </div>
        <div className="topbar-group">
          <button
            type="button"
            className="resolve-tl-tool active-soft"
            onClick={() =>
              onNleOp({
                op: 'add_ae_layer',
                kind: 'text',
                text: 'AE 动态标题',
                startSec: state.transport.seconds,
                durationSec: 4.0,
              })
            }
          >
            + 文字
          </button>
          <button
            type="button"
            className="resolve-tl-tool"
            onClick={() =>
              onNleOp({
                op: 'add_ae_layer',
                kind: 'shape',
                shape: 'swiss_sparkle',
                startSec: state.transport.seconds,
                durationSec: 4.0,
              })
            }
          >
            + 形状
          </button>
          <button
            type="button"
            className="resolve-tl-tool"
            onClick={() =>
              onNleOp({
                op: 'add_ae_layer',
                kind: 'glass',
                startSec: state.transport.seconds,
                durationSec: 4.0,
              })
            }
          >
            + 毛玻璃
          </button>
        </div>
      </div>

      <div className="dr-media-body" style={{ gap: 10 }}>
        {subTab === 'layer' && selectedLayer && (
          <div className="ae-prop-card">
            <div className="ae-prop-card-head">
              <span>
                {selectedLayer.kind === 'text'
                  ? '文字图层'
                  : selectedLayer.kind === 'glass'
                    ? '毛玻璃图层'
                    : '几何形状图层'}{' '}
                · {selectedLayer.id}
              </span>
              <button
                type="button"
                className="resolve-tl-tool"
                onClick={() => onSelectAeLayer(null)}
              >
                切回主视频片段
              </button>
            </div>

            {selectedLayer.kind === 'text' && (
              <>
                <div className="field-row">
                  <span className="field-label">标题文字</span>
                  <input
                    type="text"
                    className="text-input"
                    style={{ width: '68%' }}
                    value={selectedLayer.text ?? ''}
                    onChange={(e) => patchLayer({ text: e.target.value })}
                  />
                </div>
                <div className="field-row">
                  <span className="field-label">字体风格</span>
                  <select
                    className="select-input"
                    style={{ width: '68%' }}
                    value={selectedLayer.textMode ?? 'standard'}
                    onChange={(e) => patchLayer({ textMode: e.target.value })}
                  >
                    <option value="standard">标准实心</option>
                    <option value="outlined">空心描边</option>
                    <option value="redaction_wipe">涂黑扫过</option>
                    <option value="karaoke">逐字卡拉OK</option>
                  </select>
                </div>
                <div className="field-grid-2">
                  <ScrubNumber
                    label="字号"
                    value={selectedLayer.fontSize ?? 84}
                    min={16}
                    max={260}
                    step={2}
                    unit="px"
                    onChange={(fontSize) => patchLayer({ fontSize })}
                  />
                  <ScrubNumber
                    label="发光半径"
                    value={selectedLayer.glowRadius ?? 2}
                    min={0}
                    max={12}
                    step={0.2}
                    precision={1}
                    unit="px"
                    onChange={(glowRadius) => patchLayer({ glowRadius })}
                  />
                </div>
              </>
            )}

            {selectedLayer.kind === 'shape' && (
              <>
                <div className="field-row">
                  <span className="field-label">几何图形</span>
                  <select
                    className="select-input"
                    style={{ width: '68%' }}
                    value={selectedLayer.shape ?? 'ring'}
                    onChange={(e) => patchLayer({ shape: e.target.value })}
                  >
                    {SHAPE_OPTIONS.map((opt) => (
                      <option key={opt.id} value={opt.id}>
                        {opt.label}
                      </option>
                    ))}
                  </select>
                </div>
                <div className="field-grid-2">
                  <ScrubNumber
                    label="圆角"
                    value={selectedLayer.cornerRadius ?? 24}
                    min={0}
                    max={240}
                    step={2}
                    unit="px"
                    onChange={(cornerRadius) => patchLayer({ cornerRadius })}
                  />
                  <ScrubNumber
                    label="描边宽度"
                    value={selectedLayer.strokeWidth ?? 4}
                    min={0}
                    max={32}
                    step={0.5}
                    precision={1}
                    unit="px"
                    onChange={(strokeWidth) => patchLayer({ strokeWidth })}
                  />
                </div>
              </>
            )}

            {selectedLayer.kind === 'glass' && (
              <div className="field-grid-2">
                <ScrubNumber
                  label="模糊半径"
                  value={selectedLayer.blurRadius ?? 14}
                  min={0}
                  max={48}
                  step={1}
                  unit="px"
                  onChange={(blurRadius) => patchLayer({ blurRadius })}
                />
                <ScrubNumber
                  label="圆角"
                  value={selectedLayer.cornerRadius ?? 18}
                  min={0}
                  max={180}
                  step={2}
                  unit="px"
                  onChange={(cornerRadius) => patchLayer({ cornerRadius })}
                />
              </div>
            )}

            <div className="field-grid-2">
              <ScrubNumber
                label="位置 X"
                value={selectedLayer.x}
                min={-400}
                max={2200}
                step={2}
                unit="px"
                onChange={(x) => patchLayer({ x })}
              />
              <ScrubNumber
                label="位置 Y"
                value={selectedLayer.y}
                min={-400}
                max={1400}
                step={2}
                unit="px"
                onChange={(y) => patchLayer({ y })}
              />
              <ScrubNumber
                label="宽度"
                value={selectedLayer.width}
                min={20}
                max={2400}
                step={4}
                unit="px"
                onChange={(width) => patchLayer({ width })}
              />
              <ScrubNumber
                label="高度"
                value={selectedLayer.height}
                min={20}
                max={1400}
                step={4}
                unit="px"
                onChange={(height) => patchLayer({ height })}
              />
              <ScrubNumber
                label="入点"
                value={selectedLayer.startSec}
                min={0}
                max={600}
                step={0.1}
                precision={2}
                unit="s"
                onChange={(startSec) => patchLayer({ startSec })}
              />
              <ScrubNumber
                label="出点"
                value={selectedLayer.endSec}
                min={0.1}
                max={600}
                step={0.1}
                precision={2}
                unit="s"
                onChange={(endSec) => patchLayer({ endSec })}
              />
            </div>

            <div className="field-row">
              <span className="field-label">主色 / 描边色</span>
              <div className="topbar-group">
                <input
                  type="color"
                  className="color-swatch-btn"
                  value={selectedLayer.color}
                  onChange={(e) => patchLayer({ color: e.target.value })}
                />
                <input
                  type="color"
                  className="color-swatch-btn"
                  value={selectedLayer.accentColor}
                  onChange={(e) => patchLayer({ accentColor: e.target.value })}
                />
              </div>
            </div>
          </div>
        )}

        {subTab === 'layer' && !selectedLayer && (
          <div className="ae-prop-card">
            <div className="ae-prop-card-head">
              <span>{selectedClip ? `视频片段变换 · ${selectedClip.label}` : '无代码 AE 动效工作台'}</span>
            </div>
            {selectedClip ? (
              <div className="field-grid-2">
                <ScrubNumber
                  label="位置 X"
                  value={state.editInspector.transform.x}
                  min={-960}
                  max={960}
                  step={1}
                  unit="px"
                  defaultValue={0}
                  onChange={(x) =>
                    onEditPatch({ transform: { ...state.editInspector.transform, x } })
                  }
                />
                <ScrubNumber
                  label="位置 Y"
                  value={state.editInspector.transform.y}
                  min={-540}
                  max={540}
                  step={1}
                  unit="px"
                  defaultValue={0}
                  onChange={(y) =>
                    onEditPatch({ transform: { ...state.editInspector.transform, y } })
                  }
                />
                <ScrubNumber
                  label="缩放"
                  value={state.editInspector.transform.scale}
                  min={0.1}
                  max={4}
                  step={0.02}
                  precision={2}
                  unit="×"
                  defaultValue={1}
                  onChange={(scale) =>
                    onEditPatch({ transform: { ...state.editInspector.transform, scale } })
                  }
                />
                <ScrubNumber
                  label="旋转"
                  value={state.editInspector.transform.rotationDeg}
                  min={-360}
                  max={360}
                  step={1}
                  precision={1}
                  unit="°"
                  defaultValue={0}
                  onChange={(rotationDeg) =>
                    onEditPatch({ transform: { ...state.editInspector.transform, rotationDeg } })
                  }
                />
                <ScrubNumber
                  label="不透明度"
                  value={state.editInspector.transform.opacity}
                  min={0}
                  max={1}
                  step={0.02}
                  precision={2}
                  defaultValue={1}
                  onChange={(opacity) =>
                    onEditPatch({ transform: { ...state.editInspector.transform, opacity } })
                  }
                />
                <ScrubNumber
                  label="变速倍率"
                  value={state.editInspector.transform.speed}
                  min={0.1}
                  max={8}
                  step={0.05}
                  precision={2}
                  unit="×"
                  defaultValue={1}
                  onChange={(speed) =>
                    onEditPatch({ transform: { ...state.editInspector.transform, speed } })
                  }
                />
              </div>
            ) : (
              <div className="ae-empty-hint" style={{ padding: '14px 4px' }}>
                点击右上角「+ 文字」「+ 形状」或「+ 毛玻璃」即可零代码叠加 AE 动效层，或回到「快编」导入本地视频素材。
              </div>
            )}
          </div>
        )}

        {subTab === 'postfx' && (
          <div className="ae-prop-card">
            <div className="ae-prop-card-head">
              <span>合成 GPU 后期特效栈</span>
              <div className="topbar-group">
                <button
                  type="button"
                  className="resolve-tl-tool"
                  onClick={() =>
                    patchPostFx({
                      bloomIntensity: 0.65,
                      chromaticAberrationPx: 2.2,
                      halationStrength: 0.35,
                      vignette: 0.25,
                      filmGrain: 0.02,
                    })
                  }
                >
                  赛博辉光
                </button>
                <button
                  type="button"
                  className="resolve-tl-tool"
                  onClick={() =>
                    patchPostFx({
                      bloomIntensity: 0.28,
                      chromaticAberrationPx: 0.6,
                      halationStrength: 0.48,
                      filmGrain: 0.045,
                      vignette: 0.32,
                      radialBlurStrength: 0,
                      halftoneStrength: 0,
                      quadtreeStrength: 0,
                    })
                  }
                >
                  胶片质感
                </button>
                <button
                  type="button"
                  className="resolve-tl-tool"
                  onClick={() => patchPostFx(DEFAULT_POSTFX)}
                >
                  重置
                </button>
              </div>
            </div>
            <div className="field-grid-2">
              <ScrubNumber label="Bloom 辉光" value={postFx.bloomIntensity} min={0} max={2.5} step={0.05} precision={2} defaultValue={0} onChange={(bloomIntensity) => patchPostFx({ bloomIntensity })} />
              <ScrubNumber label="RGB 色差" value={postFx.chromaticAberrationPx} min={0} max={14} step={0.2} precision={1} unit="px" defaultValue={0} onChange={(chromaticAberrationPx) => patchPostFx({ chromaticAberrationPx })} />
              <ScrubNumber label="径向动态模糊" value={postFx.radialBlurStrength} min={0} max={1} step={0.02} precision={2} defaultValue={0} onChange={(radialBlurStrength) => patchPostFx({ radialBlurStrength })} />
              <ScrubNumber label="胶片光晕" value={postFx.halationStrength} min={0} max={1} step={0.02} precision={2} defaultValue={0} onChange={(halationStrength) => patchPostFx({ halationStrength })} />
              <ScrubNumber label="胶片颗粒" value={postFx.filmGrain} min={0} max={0.18} step={0.005} precision={3} defaultValue={0} onChange={(filmGrain) => patchPostFx({ filmGrain })} />
              <ScrubNumber label="暗角 Vignette" value={postFx.vignette} min={0} max={1} step={0.02} precision={2} defaultValue={0} onChange={(vignette) => patchPostFx({ vignette })} />
              <ScrubNumber label="半调网点" value={postFx.halftoneStrength} min={0} max={1} step={0.02} precision={2} defaultValue={0} onChange={(halftoneStrength) => patchPostFx({ halftoneStrength })} />
              <ScrubNumber label="四叉树马赛克" value={postFx.quadtreeStrength} min={0} max={1} step={0.02} precision={2} defaultValue={0} onChange={(quadtreeStrength) => patchPostFx({ quadtreeStrength })} />
              <ScrubNumber label="CRT 扫描线" value={postFx.scanlines} min={0} max={1} step={0.02} precision={2} defaultValue={0} onChange={(scanlines) => patchPostFx({ scanlines })} />
              <ScrubNumber label="曝光 Exposure" value={postFx.exposure} min={0.2} max={2.5} step={0.05} precision={2} defaultValue={1} onChange={(exposure) => patchPostFx({ exposure })} />
            </div>
          </div>
        )}

        {subTab === 'compositing' && (
          <div className="ae-prop-card">
            <div className="ae-prop-card-head">
              <span>GPU 转场、混合模式与矢量遮罩</span>
            </div>
            {selectedClip && (
              <>
                <div className="field-row">
                  <span className="field-label">入场转场</span>
                  <select
                    className="select-input"
                    style={{ width: '65%' }}
                    value={state.editInspector.transitionIn?.kind ?? 'none'}
                    onChange={(e) =>
                      onNleOp({
                        op: 'set_clip_transition',
                        clipId: selectedClip.id,
                        kind: e.target.value,
                        durationSec: state.editInspector.transitionIn?.durationSec ?? 0.5,
                      })
                    }
                  >
                    {TRANSITION_OPTIONS.map((t) => (
                      <option key={t.id} value={t.id}>
                        {t.label}
                      </option>
                    ))}
                  </select>
                </div>
                {state.editInspector.transitionIn && (
                  <ScrubNumber
                    label="转场时长"
                    value={state.editInspector.transitionIn.durationSec}
                    min={0.1}
                    max={3.0}
                    step={0.05}
                    precision={2}
                    unit="s"
                    onChange={(durationSec) =>
                      onNleOp({
                        op: 'set_clip_transition',
                        clipId: selectedClip.id,
                        kind: state.editInspector.transitionIn?.kind ?? 'cross_dissolve',
                        durationSec,
                      })
                    }
                  />
                )}
              </>
            )}
            <div className="field-row">
              <span className="field-label">矢量遮罩 (Mask)</span>
              <div className="seg-group">
                {(['none', 'rect', 'ellipse'] as const).map((shape) => (
                  <button
                    key={shape}
                    type="button"
                    className={`seg-btn ${state.editInspector.vectorMask.shape === shape ? 'active' : ''}`}
                    onClick={() =>
                      onEditPatch({ vectorMask: { ...state.editInspector.vectorMask, shape } })
                    }
                  >
                    {shape === 'none' ? '关' : shape === 'rect' ? '矩形' : '椭圆'}
                  </button>
                ))}
              </div>
            </div>
            {state.editInspector.vectorMask.shape !== 'none' && (
              <div className="field-grid-2">
                <ScrubNumber
                  label="羽化 Feather"
                  value={state.editInspector.vectorMask.featherPx}
                  min={0}
                  max={160}
                  step={1}
                  unit="px"
                  onChange={(featherPx) =>
                    onEditPatch({ vectorMask: { ...state.editInspector.vectorMask, featherPx } })
                  }
                />
                <button
                  type="button"
                  className={`resolve-tl-tool ${state.editInspector.vectorMask.invert ? 'active' : ''}`}
                  onClick={() =>
                    onEditPatch({
                      vectorMask: {
                        ...state.editInspector.vectorMask,
                        invert: !state.editInspector.vectorMask.invert,
                      },
                    })
                  }
                >
                  {state.editInspector.vectorMask.invert ? '已反转遮罩' : '反转遮罩'}
                </button>
              </div>
            )}
          </div>
        )}
      </div>
    </section>
  );
};
