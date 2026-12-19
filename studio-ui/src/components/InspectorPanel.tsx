import React from 'react';
import type {
  AeLayerItem,
  CompPostFxState,
  EditInspectorState,
  ExportJobConfig,
  ExportProgressEvent,
  Forge3DMaterial,
  InspectorTab,
  MusicChannel,
  NleOp,
  StudioState,
  SynthEngineKind,
  ViewportTool,
} from '../ipc/types';
import type { StudioPage } from '../config/keybindings';
import { ColorAndEditInspector } from './ColorAndEditInspector';
import { InspectorMetaTabs } from './InspectorMetaTabs';
import { OverviewDeliverInspector } from './OverviewDeliverInspector';
import { CollapsibleCard } from './CollapsibleCard';
import { ScrubNumber } from './ScrubNumber';
import { CubeIcon, DiffIcon, ExportIcon } from './Icons';

interface InspectorPanelProps {
  page: StudioPage;
  state: StudioState;
  activeTab: InspectorTab;
  selectedAeLayerId: string | null;
  onTabChange: (tab: InspectorTab) => void;
  onEditPatch: (patch: Partial<EditInspectorState>, coalesceKey?: string) => void;
  onNleOp: (op: NleOp) => void;
  onSelectAeLayer: (layerId: string | null) => void;
  onSetOverride: (nodeId: string, prop: string, value: number | string | boolean, coalesceKey?: string) => void;
  onClearOverride: (nodeId: string, prop?: string) => void;
  onUpdateMusicChannel: (channelId: string, patch: Partial<MusicChannel>) => void;
  onUpdateForgeMaterial: (materialId: string, patch: Partial<Forge3DMaterial>) => void;
  onExportBlender: (generatePy: boolean) => void;
  onArmViewportTool: (tool: ViewportTool) => void;
  onSeekFrame: (frame: number) => void;
  onOpenMcp: () => void;
  onOpenWriteback: () => void;
  onAnswerInboxQuestion: (requestId: string, questionId: string, answer: string) => void;
  onResolveInbox: (requestId: string) => void;
  onRunAudit: () => void;
  onUpdateTrust: (trusted: boolean, allowPython: boolean, allowWeb: boolean) => void;
  onCopyPrompt: (text: string) => void;
  exportProgress: ExportProgressEvent | null;
  onStartExport: (cfg: ExportJobConfig) => void;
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

const SHAPE_OPTIONS = [
  { id: 'ring', label: '圆环' },
  { id: 'rounded_rect', label: '圆角矩形' },
  { id: 'circle', label: '圆形' },
  { id: 'star', label: '五角星' },
  { id: 'swiss_sparkle', label: '四角星芒' },
  { id: 'polygon', label: '多边形' },
  { id: 'cross', label: '十字准星' },
  { id: 'chevron', label: '箭头' },
];

const BLEND_OPTIONS = [
  { id: 'alpha', label: '正常 (Normal)' },
  { id: 'additive', label: '线性减淡 (Add)' },
  { id: 'screen', label: '滤色 (Screen)' },
  { id: 'multiply', label: '正片叠底 (Multiply)' },
  { id: 'difference', label: '差值 (Difference)' },
];

export const InspectorPanel: React.FC<InspectorPanelProps> = (props) => {
  const { page, state, activeTab, selectedAeLayerId, onTabChange } = props;
  const pendingInboxCount = state.inbox.filter((r) => r.status !== 'done').length;
  const hasHotErr = Boolean(state.diagnostics.hotReloadError);

  const selectedClip = state.timeline.clips.find((c) => c.id === state.timeline.selectedClipId) ?? null;
  const aeLayers = state.editInspector.aeLayers ?? [];
  const selectedAeLayer: AeLayerItem | null =
    selectedAeLayerId ? aeLayers.find((l) => l.id === selectedAeLayerId) ?? null : null;
  const selectedMotion =
    state.motionNodes.find((n) => n.id === state.selectedMotionNodeId) ?? state.motionNodes[0] ?? null;
  const selectedMusicCh =
    state.music.channels.find((c) => c.id === state.music.selectedChannelId) ?? state.music.channels[0] ?? null;
  const selectedForgeNode =
    state.forge3d.nodes.find((n) => n.id === state.forge3d.selectedNodeId) ?? state.forge3d.nodes[0] ?? null;
  const activeForgeMat =
    state.forge3d.materials.find((m) => m.id === selectedForgeNode?.materialId) ?? state.forge3d.materials[0] ?? null;
  const postFx = state.editInspector.postFx ?? DEFAULT_POSTFX;

  const patchAeLayer = (patch: Record<string, unknown>, coalesceKey?: string) => {
    if (!selectedAeLayer) return;
    props.onNleOp({
      op: 'update_ae_layer',
      layerId: selectedAeLayer.id,
      patch,
      timeSec: state.transport.seconds,
      coalesceKey,
    });
  };

  const patchPostFx = (patch: Partial<CompPostFxState>, coalesceKey?: string) => {
    props.onNleOp({ op: 'update_post_fx', patch, coalesceKey });
  };

  const renderPostFxCard = (defaultOpen: boolean) => (
    <CollapsibleCard title="全局 GPU 后期特效 (PostFX)" defaultOpen={defaultOpen}>
      <div className="field-grid-2">
        <ScrubNumber label="曝光" value={postFx.exposure} min={0.2} max={2.5} step={0.02} precision={2} defaultValue={1} onChange={(exposure) => patchPostFx({ exposure }, 'postfx:exposure')} />
        <ScrubNumber label="辉光 Bloom" value={postFx.bloomIntensity} min={0} max={2} step={0.02} precision={2} defaultValue={0} onChange={(bloomIntensity) => patchPostFx({ bloomIntensity }, 'postfx:bloom')} />
        <ScrubNumber label="色差偏移" value={postFx.chromaticAberrationPx} min={0} max={12} step={0.2} precision={1} unit="px" defaultValue={0} onChange={(chromaticAberrationPx) => patchPostFx({ chromaticAberrationPx }, 'postfx:ca')} />
        <ScrubNumber label="暗角" value={postFx.vignette} min={0} max={1} step={0.02} precision={2} defaultValue={0} onChange={(vignette) => patchPostFx({ vignette }, 'postfx:vignette')} />
        <ScrubNumber label="胶片光晕" value={postFx.halationStrength} min={0} max={1} step={0.02} precision={2} defaultValue={0} onChange={(halationStrength) => patchPostFx({ halationStrength }, 'postfx:halation')} />
        <ScrubNumber label="胶片颗粒" value={postFx.filmGrain} min={0} max={1} step={0.02} precision={2} defaultValue={0} onChange={(filmGrain) => patchPostFx({ filmGrain }, 'postfx:grain')} />
        <ScrubNumber label="扫描线" value={postFx.scanlines} min={0} max={1} step={0.02} precision={2} defaultValue={0} onChange={(scanlines) => patchPostFx({ scanlines }, 'postfx:scanlines')} />
        <ScrubNumber label="径向模糊" value={postFx.radialBlurStrength} min={0} max={1} step={0.02} precision={2} defaultValue={0} onChange={(radialBlurStrength) => patchPostFx({ radialBlurStrength }, 'postfx:rblur')} />
      </div>
    </CollapsibleCard>
  );

  return (
    <aside className="inspector" aria-label="右侧属性与 AI 协同面板">
      <div className="inspector-tabs" role="tablist">
        <button
          type="button"
          role="tab"
          aria-selected={activeTab === 'properties'}
          className={`inspector-tab tab-properties ${activeTab === 'properties' ? 'active' : ''}`}
          onClick={() => onTabChange('properties')}
        >
          {page === 'overview' ? '成片与交付' : '属性检查器'}
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={activeTab === 'copilot'}
          className={`inspector-tab tab-copilot ${activeTab === 'copilot' ? 'active' : ''}`}
          onClick={() => onTabChange('copilot')}
        >
          <span>AI 协同</span>
          {(pendingInboxCount > 0 || hasHotErr) && (
            <span className="badge-count" style={hasHotErr ? { background: 'var(--accent-red-soft)', color: '#f0b2b0' } : undefined}>
              {hasHotErr ? '!' : pendingInboxCount}
            </span>
          )}
        </button>
      </div>

      <div className="inspector-body">
        {activeTab === 'copilot' && (
          <InspectorMetaTabs
            state={state}
            onArmViewportTool={props.onArmViewportTool}
            onSeekFrame={props.onSeekFrame}
            onOpenMcp={props.onOpenMcp}
            onOpenWriteback={props.onOpenWriteback}
            onAnswerInboxQuestion={props.onAnswerInboxQuestion}
            onResolveInbox={props.onResolveInbox}
            onRunAudit={props.onRunAudit}
            onUpdateTrust={props.onUpdateTrust}
            onCopyPrompt={props.onCopyPrompt}
          />
        )}

        {/* OVERVIEW DELIVER & PREFLIGHT */}
        {activeTab === 'properties' && page === 'overview' && (
          <OverviewDeliverInspector
            state={state}
            exportProgress={props.exportProgress}
            onStartExport={props.onStartExport}
            onRunAudit={props.onRunAudit}
            onOpenCopilot={() => onTabChange('copilot')}
            onOpenWriteback={props.onOpenWriteback}
          />
        )}

        {/* EDIT & COLOR PROPERTIES */}
        {activeTab === 'properties' && (page === 'edit' || page === 'color') && (
          <>
            <ColorAndEditInspector
              mode={page}
              clipLabel={selectedClip?.label ?? null}
              state={state.editInspector}
              onPatch={props.onEditPatch}
            />
            {page === 'edit' && renderPostFxCard(false)}
          </>
        )}

        {/* MOTION PROPERTIES (AE Layer OR TSX Motion Node + Global PostFX) */}
        {activeTab === 'properties' && page === 'motion' && (
          <>
            {selectedAeLayer ? (
              <CollapsibleCard
                title={`AE 图层 · ${selectedAeLayer.name || selectedAeLayer.id}`}
                right={
                  <button
                    type="button"
                    className="tag crimson"
                    onClick={() => {
                      props.onNleOp({ op: 'delete_ae_layer', layerId: selectedAeLayer.id });
                      props.onSelectAeLayer(null);
                    }}
                  >
                    删除图层
                  </button>
                }
              >
                {selectedAeLayer.kind === 'text' && (
                  <div className="field-row">
                    <span className="field-label">标题文字</span>
                    <input
                      type="text"
                      className="text-input"
                      style={{ width: '66%' }}
                      value={selectedAeLayer.text ?? ''}
                      onChange={(e) => patchAeLayer({ text: e.target.value }, `ae:${selectedAeLayer.id}:text`)}
                    />
                  </div>
                )}

                {selectedAeLayer.kind === 'shape' && (
                  <div className="field-row">
                    <span className="field-label">几何图形</span>
                    <select
                      className="select-input"
                      style={{ width: '66%' }}
                      value={selectedAeLayer.shape ?? 'ring'}
                      onChange={(e) => patchAeLayer({ shape: e.target.value })}
                    >
                      {SHAPE_OPTIONS.map((o) => (
                        <option key={o.id} value={o.id}>{o.label}</option>
                      ))}
                    </select>
                  </div>
                )}

                <div className="field-row">
                  <span className="field-label">混合模式</span>
                  <select
                    className="select-input"
                    style={{ width: '66%' }}
                    value={selectedAeLayer.blend ?? 'alpha'}
                    onChange={(e) => patchAeLayer({ blend: e.target.value })}
                  >
                    {BLEND_OPTIONS.map((o) => (
                      <option key={o.id} value={o.id}>{o.label}</option>
                    ))}
                  </select>
                </div>

                <div className="field-row">
                  <span className="field-label">主色调</span>
                  <div style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}>
                    <span className="mono card-sub">{selectedAeLayer.color}</span>
                    <input
                      type="color"
                      className="color-swatch-btn"
                      value={selectedAeLayer.color || '#ffffff'}
                      onChange={(e) => patchAeLayer({ color: e.target.value }, `ae:${selectedAeLayer.id}:color`)}
                    />
                  </div>
                </div>

                <div className="field-grid-2">
                  <ScrubNumber label="位置 X" value={selectedAeLayer.x} min={-400} max={2320} step={2} unit="px" defaultValue={960} onChange={(x) => patchAeLayer({ x }, `ae:${selectedAeLayer.id}:x`)} />
                  <ScrubNumber label="位置 Y" value={selectedAeLayer.y} min={-400} max={1480} step={2} unit="px" defaultValue={540} onChange={(y) => patchAeLayer({ y }, `ae:${selectedAeLayer.id}:y`)} />
                  <ScrubNumber label="宽度" value={selectedAeLayer.width} min={20} max={2200} step={4} unit="px" defaultValue={420} onChange={(width) => patchAeLayer({ width }, `ae:${selectedAeLayer.id}:w`)} />
                  <ScrubNumber label="旋转" value={selectedAeLayer.rotationDeg} min={-360} max={360} step={1} precision={1} unit="°" defaultValue={0} onChange={(rotationDeg) => patchAeLayer({ rotationDeg }, `ae:${selectedAeLayer.id}:rot`)} />
                  {selectedAeLayer.kind === 'text' && (
                    <ScrubNumber label="字号" value={selectedAeLayer.fontSize ?? 72} min={12} max={320} step={2} unit="px" defaultValue={72} onChange={(fontSize) => patchAeLayer({ fontSize }, `ae:${selectedAeLayer.id}:fs`)} />
                  )}
                  {selectedAeLayer.kind === 'glass' && (
                    <ScrubNumber label="模糊半径" value={selectedAeLayer.blurRadius ?? 24} min={0} max={80} step={1} unit="px" defaultValue={24} onChange={(blurRadius) => patchAeLayer({ blurRadius }, `ae:${selectedAeLayer.id}:blur`)} />
                  )}
                </div>
              </CollapsibleCard>
            ) : selectedMotion ? (
              <CollapsibleCard
                title={`代码节点 · ${selectedMotion.label}`}
                right={
                  selectedMotion.hasOverride ? (
                    <button
                      type="button"
                      className="tag crimson"
                      onClick={() => props.onClearOverride(selectedMotion.id)}
                      title="清除该节点全部可视化微调"
                    >
                      全部重置
                    </button>
                  ) : (
                    <span className="tag mono">
                      {selectedMotion.sourceFile}:{selectedMotion.sourceLine}
                    </span>
                  )
                }
              >
                {Object.entries(selectedMotion.props).map(([prop, val]) => {
                  const ovr = state.overrides.find(
                    (o) => o.nodeId === selectedMotion.id && o.prop === prop,
                  );
                  if (typeof val === 'number') {
                    const isSmall = Math.abs(val) <= 5 && prop !== 'y' && prop !== 'x' && prop !== 'fontSize';
                    const min = prop === 'opacity' || prop === 'glow' || prop === 'vignette' || prop === 'scanlines' ? 0 : isSmall ? 0 : -400;
                    const max = prop === 'opacity' || prop === 'vignette' || prop === 'scanlines' ? 1 : isSmall ? 10 : Math.max(240, Math.abs(val) * 2.5);
                    const step = isSmall ? 0.02 : 1;
                    return (
                      <ScrubNumber
                        key={prop}
                        label={prop}
                        value={val}
                        min={min}
                        max={max}
                        step={step}
                        precision={isSmall ? 2 : 0}
                        isModified={Boolean(ovr)}
                        onChange={(next) => props.onSetOverride(selectedMotion.id, prop, next, `ovr:${selectedMotion.id}:${prop}`)}
                        onReset={ovr ? () => props.onClearOverride(selectedMotion.id, prop) : undefined}
                      />
                    );
                  }
                  if (typeof val === 'string' && val.startsWith('#')) {
                    return (
                      <div key={prop} className="field-row">
                        <span className="field-label mono" style={{ display: 'inline-flex', alignItems: 'center', gap: 5 }}>
                          {ovr && <span className="scrub-dot" />}
                          {prop}
                        </span>
                        <div style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}>
                          <span className="mono card-sub">{val}</span>
                          <input
                            type="color"
                            className="color-swatch-btn"
                            value={val}
                            onChange={(e) => props.onSetOverride(selectedMotion.id, prop, e.target.value)}
                          />
                        </div>
                      </div>
                    );
                  }
                  return (
                    <div key={prop} className="field-row">
                      <span className="field-label mono">{prop}</span>
                      <input
                        type="text"
                        className="text-input mono"
                        style={{ width: '62%' }}
                        value={String(val)}
                        onChange={(e) => props.onSetOverride(selectedMotion.id, prop, e.target.value)}
                      />
                    </div>
                  );
                })}
                {selectedMotion.hasOverride && (
                  <button type="button" className="pill-btn cyan" style={{ justifyContent: 'center' }} onClick={props.onOpenWriteback}>
                    <DiffIcon size={11} /> 审阅并写回 {selectedMotion.sourceFile}
                  </button>
                )}
              </CollapsibleCard>
            ) : (
              <div className="card">
                <div className="card-sub">在左侧大纲新建或选中图层/节点以编辑其属性</div>
              </div>
            )}

            {renderPostFxCard(true)}
          </>
        )}

        {/* MUSIC PROPERTIES */}
        {activeTab === 'properties' && page === 'music' && selectedMusicCh && (
          <CollapsibleCard
            title={`合成器 · ${selectedMusicCh.name}`}
            right={<span className="tag violet">{selectedMusicCh.engine.toUpperCase()}</span>}
          >
            <div className="field-row">
              <span className="field-label">音源引擎</span>
              <select
                className="select-input"
                style={{ width: '62%' }}
                value={selectedMusicCh.engine}
                onChange={(e) => props.onUpdateMusicChannel(selectedMusicCh.id, { engine: e.target.value as SynthEngineKind })}
              >
                <option value="subtractive">减法合成 (Subtractive)</option>
                <option value="wavetable">波表合成 (Wavetable)</option>
                <option value="fm4">4-Op 调频 (FM)</option>
                <option value="drum">808/909 物理鼓机</option>
                <option value="sf2">SoundFont 采样 (.sf2)</option>
              </select>
            </div>
            {selectedMusicCh.sf2Preset && (
              <div className="field-row">
                <span className="card-sub">SF2 音色</span>
                <span className="tag green">{selectedMusicCh.sf2Preset}</span>
              </div>
            )}
            <div className="field-grid-2">
              <ScrubNumber label="截止频率" value={selectedMusicCh.cutoffHz} min={120} max={18000} step={50} unit="Hz" onChange={(cutoffHz) => props.onUpdateMusicChannel(selectedMusicCh.id, { cutoffHz })} />
              <ScrubNumber label="共鸣" value={selectedMusicCh.resonance} min={0} max={0.95} step={0.02} precision={2} onChange={(resonance) => props.onUpdateMusicChannel(selectedMusicCh.id, { resonance })} />
              <ScrubNumber label="起音" value={selectedMusicCh.attackMs} min={1} max={400} step={1} unit="ms" onChange={(attackMs) => props.onUpdateMusicChannel(selectedMusicCh.id, { attackMs })} />
              <ScrubNumber label="释音" value={selectedMusicCh.releaseMs} min={20} max={1200} step={10} unit="ms" onChange={(releaseMs) => props.onUpdateMusicChannel(selectedMusicCh.id, { releaseMs })} />
              <ScrubNumber label="叠音数" value={selectedMusicCh.unison} min={1} max={8} step={1} onChange={(unison) => props.onUpdateMusicChannel(selectedMusicCh.id, { unison })} />
              <ScrubNumber label="失谐" value={selectedMusicCh.detune} min={0} max={1} step={0.02} precision={2} onChange={(detune) => props.onUpdateMusicChannel(selectedMusicCh.id, { detune })} />
              <ScrubNumber label="混响发送" value={selectedMusicCh.reverbSend} min={0} max={1} step={0.02} precision={2} onChange={(reverbSend) => props.onUpdateMusicChannel(selectedMusicCh.id, { reverbSend })} />
              <ScrubNumber label="延迟发送" value={selectedMusicCh.delaySend} min={0} max={1} step={0.02} precision={2} onChange={(delaySend) => props.onUpdateMusicChannel(selectedMusicCh.id, { delaySend })} />
            </div>
          </CollapsibleCard>
        )}

        {/* 3D FORGE PROPERTIES */}
        {activeTab === 'properties' && page === 'forge3d' && (
          <>
            {activeForgeMat && (
              <CollapsibleCard
                title={`PBR 材质 · ${activeForgeMat.name}`}
                right={
                  <input
                    type="color"
                    className="color-swatch-btn"
                    value={activeForgeMat.baseColor}
                    onChange={(e) => props.onUpdateForgeMaterial(activeForgeMat.id, { baseColor: e.target.value })}
                    title="基础反照率颜色"
                  />
                }
              >
                <div className="field-grid-2">
                  <ScrubNumber label="金属度" value={activeForgeMat.metallic} min={0} max={1} step={0.02} precision={2} defaultValue={0.5} onChange={(metallic) => props.onUpdateForgeMaterial(activeForgeMat.id, { metallic })} />
                  <ScrubNumber label="粗糙度" value={activeForgeMat.roughness} min={0.02} max={1} step={0.02} precision={2} defaultValue={0.35} onChange={(roughness) => props.onUpdateForgeMaterial(activeForgeMat.id, { roughness })} />
                  <ScrubNumber label="自发光" value={activeForgeMat.emissive} min={0} max={3} step={0.05} precision={2} defaultValue={0} onChange={(emissive) => props.onUpdateForgeMaterial(activeForgeMat.id, { emissive })} />
                  <ScrubNumber label="透射度" value={activeForgeMat.transmission} min={0} max={1} step={0.02} precision={2} defaultValue={0} onChange={(transmission) => props.onUpdateForgeMaterial(activeForgeMat.id, { transmission })} />
                </div>
                <ScrubNumber label="折射率 (IOR)" value={activeForgeMat.ior} min={1} max={2.4} step={0.02} precision={2} defaultValue={1.5} onChange={(ior) => props.onUpdateForgeMaterial(activeForgeMat.id, { ior })} />
              </CollapsibleCard>
            )}

            <CollapsibleCard title="模型统计与 Blender 互通">
              <div className="field-grid-2 mono">
                <div className="kpi-tile">
                  <span className="card-sub">顶点数</span>
                  <span className="kpi-val">{state.forge3d.vertexCount.toLocaleString()}</span>
                </div>
                <div className="kpi-tile">
                  <span className="card-sub">三角面</span>
                  <span className="kpi-val">{state.forge3d.triangleCount.toLocaleString()}</span>
                </div>
              </div>
              <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
                <button type="button" className="pill-btn primary" style={{ justifyContent: 'center' }} onClick={() => props.onExportBlender(false)}>
                  <CubeIcon size={12} /> 导出标准 GLB 模型
                </button>
                <button type="button" className="pill-btn cyan" style={{ justifyContent: 'center' }} onClick={() => props.onExportBlender(true)}>
                  <ExportIcon size={12} /> 生成 Blender 一键导入脚本
                </button>
              </div>
            </CollapsibleCard>
          </>
        )}
      </div>
    </aside>
  );
};
