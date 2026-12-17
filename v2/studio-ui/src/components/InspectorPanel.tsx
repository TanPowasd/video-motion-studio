import React from 'react';
import type {
  EditInspectorState,
  Forge3DMaterial,
  InspectorTab,
  MusicChannel,
  StudioState,
  SynthEngineKind,
  ViewportTool,
} from '../ipc/types';
import { ColorAndEditInspector } from './ColorAndEditInspector';
import { InspectorMetaTabs } from './InspectorMetaTabs';
import { CollapsibleCard } from './CollapsibleCard';
import { ScrubNumber } from './ScrubNumber';
import { CubeIcon, ExportIcon } from './Icons';

interface InspectorPanelProps {
  state: StudioState;
  activeTab: InspectorTab;
  onTabChange: (tab: InspectorTab) => void;
  onEditPatch: (patch: Partial<EditInspectorState>) => void;
  onSelectMotionNode: (nodeId: string) => void;
  onSetOverride: (nodeId: string, prop: string, value: number | string | boolean) => void;
  onClearOverride: (nodeId: string, prop?: string) => void;
  onUpdateMusicChannel: (channelId: string, patch: Partial<MusicChannel>) => void;
  onSelectForgeNode: (nodeId: string) => void;
  onUpdateForgeMaterial: (materialId: string, patch: Partial<Forge3DMaterial>) => void;
  onSelectForgeAnim: (animId: string) => void;
  onExportBlender: (generatePy: boolean) => void;
  onArmViewportTool: (tool: ViewportTool) => void;
  onAnswerInboxQuestion: (requestId: string, questionId: string, answer: string) => void;
  onResolveInbox: (requestId: string) => void;
  onRunAudit: () => void;
  onUpdateTrust: (trusted: boolean, allowPython: boolean, allowWeb: boolean) => void;
}

export const InspectorPanel: React.FC<InspectorPanelProps> = (props) => {
  const { state, activeTab, onTabChange } = props;
  const pendingInboxCount = state.inbox.filter((r) => r.status !== 'done').length;
  const diagCount =
    (state.diagnostics.hotReloadError ? 1 : 0) +
    state.diagnostics.auditWarnings.filter((w) => w.severity !== 'info').length;

  const selectedClip = state.timeline.clips.find((c) => c.id === state.timeline.selectedClipId) ?? null;
  const selectedMotion = state.motionNodes.find((n) => n.id === state.selectedMotionNodeId) ?? state.motionNodes[0];
  const selectedMusicCh = state.music.channels.find((c) => c.id === state.music.selectedChannelId) ?? state.music.channels[0];
  const selectedForgeNode = state.forge3d.nodes.find((n) => n.id === state.forge3d.selectedNodeId) ?? state.forge3d.nodes[0];
  const activeForgeMat =
    state.forge3d.materials.find((m) => m.id === selectedForgeNode?.materialId) ?? state.forge3d.materials[0];

  return (
    <aside className="inspector">
      <div className="inspector-tabs" role="tablist">
        <button type="button" className={`inspector-tab ${activeTab === 'properties' ? 'active' : ''}`} onClick={() => onTabChange('properties')}>
          Props 属性
        </button>
        <button type="button" className={`inspector-tab ${activeTab === 'perf' ? 'active' : ''}`} onClick={() => onTabChange('perf')}>
          Perf 性能
        </button>
        <button type="button" className={`inspector-tab ${activeTab === 'inbox' ? 'active' : ''}`} onClick={() => onTabChange('inbox')}>
          Inbox {pendingInboxCount > 0 && <span className="badge-count">{pendingInboxCount}</span>}
        </button>
        <button type="button" className={`inspector-tab ${activeTab === 'diagnostics' ? 'active' : ''}`} onClick={() => onTabChange('diagnostics')}>
          Diag {diagCount > 0 && <span className="badge-count">{diagCount}</span>}
        </button>
      </div>

      <div className="inspector-body">
        {activeTab !== 'properties' && (
          <InspectorMetaTabs
            tab={activeTab}
            state={state}
            onArmViewportTool={props.onArmViewportTool}
            onAnswerInboxQuestion={props.onAnswerInboxQuestion}
            onResolveInbox={props.onResolveInbox}
            onRunAudit={props.onRunAudit}
            onUpdateTrust={props.onUpdateTrust}
          />
        )}

        {activeTab === 'properties' && state.workspace === 'edit' && (
          <ColorAndEditInspector clipLabel={selectedClip?.label ?? null} state={state.editInspector} onPatch={props.onEditPatch} />
        )}

        {activeTab === 'properties' && state.workspace === 'motion' && (
          <>
            <CollapsibleCard
              title="Layer / Node Tree 节点树"
              right={<span className="tag cyan mono">{state.motionNodes.length}</span>}
            >
              <div className="tree-list">
                {state.motionNodes.map((node) => (
                  <button
                    key={node.id}
                    type="button"
                    className={`tree-item ${selectedMotion?.id === node.id ? 'selected' : ''}`}
                    style={{ paddingLeft: 8 + node.depth * 14 }}
                    onClick={() => props.onSelectMotionNode(node.id)}
                  >
                    <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                      <strong style={{ fontWeight: 500 }}>{node.label}</strong>{' '}
                      <span className="mono card-sub">{node.sourceFile}:{node.sourceLine}</span>
                    </span>
                    <span className={`tag ${node.hasOverride ? 'crimson' : ''}`}>
                      {node.hasOverride ? 'OVR' : node.kind}
                    </span>
                  </button>
                ))}
              </div>
            </CollapsibleCard>

            {selectedMotion && (
              <CollapsibleCard
                title={`Overrides · ${selectedMotion.label}`}
                right={
                  selectedMotion.hasOverride ? (
                    <button
                      type="button"
                      className="tag crimson"
                      onClick={() => props.onClearOverride(selectedMotion.id)}
                      title="Reset all overrides on this node"
                    >
                      Reset All
                    </button>
                  ) : (
                    <span className="tag mono">{selectedMotion.kind}</span>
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
                        onChange={(next) => props.onSetOverride(selectedMotion.id, prop, next)}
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
                <div className="card-sub">
                  Tip: Drag any numeric pill to scrub · Shift = 0.1× · Double-click to reset override
                </div>
              </CollapsibleCard>
            )}
          </>
        )}

        {activeTab === 'properties' && state.workspace === 'music' && selectedMusicCh && (
          <CollapsibleCard
            title={`Synth · ${selectedMusicCh.name}`}
            right={<span className="tag violet">{selectedMusicCh.engine.toUpperCase()}</span>}
          >
            <div className="field-row">
              <span className="field-label">Engine 引擎</span>
              <select
                className="select-input"
                style={{ width: '60%' }}
                value={selectedMusicCh.engine}
                onChange={(e) => props.onUpdateMusicChannel(selectedMusicCh.id, { engine: e.target.value as SynthEngineKind })}
              >
                <option value="subtractive">Subtractive 减法合成</option>
                <option value="wavetable">Wavetable 波表</option>
                <option value="fm4">4-Op FM 调频</option>
                <option value="drum">808/909 Drum 鼓机</option>
                <option value="sf2">SoundFont (.sf2)</option>
              </select>
            </div>
            {selectedMusicCh.sf2Preset && (
              <div className="field-row">
                <span className="card-sub">SF2 Preset</span>
                <span className="tag green">{selectedMusicCh.sf2Preset}</span>
              </div>
            )}
            <div className="field-grid-2">
              <ScrubNumber label="Cutoff" value={selectedMusicCh.cutoffHz} min={120} max={18000} step={50} unit="Hz" onChange={(cutoffHz) => props.onUpdateMusicChannel(selectedMusicCh.id, { cutoffHz })} />
              <ScrubNumber label="Resonance" value={selectedMusicCh.resonance} min={0} max={0.95} step={0.02} precision={2} onChange={(resonance) => props.onUpdateMusicChannel(selectedMusicCh.id, { resonance })} />
              <ScrubNumber label="Attack" value={selectedMusicCh.attackMs} min={1} max={400} step={1} unit="ms" onChange={(attackMs) => props.onUpdateMusicChannel(selectedMusicCh.id, { attackMs })} />
              <ScrubNumber label="Release" value={selectedMusicCh.releaseMs} min={20} max={1200} step={10} unit="ms" onChange={(releaseMs) => props.onUpdateMusicChannel(selectedMusicCh.id, { releaseMs })} />
              <ScrubNumber label="Unison" value={selectedMusicCh.unison} min={1} max={8} step={1} onChange={(unison) => props.onUpdateMusicChannel(selectedMusicCh.id, { unison })} />
              <ScrubNumber label="Detune" value={selectedMusicCh.detune} min={0} max={1} step={0.02} precision={2} onChange={(detune) => props.onUpdateMusicChannel(selectedMusicCh.id, { detune })} />
              <ScrubNumber label="Reverb 混响" value={selectedMusicCh.reverbSend} min={0} max={1} step={0.02} precision={2} onChange={(reverbSend) => props.onUpdateMusicChannel(selectedMusicCh.id, { reverbSend })} />
              <ScrubNumber label="Delay 延迟" value={selectedMusicCh.delaySend} min={0} max={1} step={0.02} precision={2} onChange={(delaySend) => props.onUpdateMusicChannel(selectedMusicCh.id, { delaySend })} />
            </div>
          </CollapsibleCard>
        )}

        {activeTab === 'properties' && state.workspace === 'forge3d' && (
          <>
            <CollapsibleCard
              title="Parametric / SDF Tree 雕刻树"
              right={<span className="mono card-sub">{state.forge3d.triangleCount.toLocaleString()} tris</span>}
            >
              <div className="tree-list">
                {state.forge3d.nodes.map((node) => (
                  <button
                    key={node.id}
                    type="button"
                    className={`tree-item ${selectedForgeNode?.id === node.id ? 'selected' : ''}`}
                    style={{ paddingLeft: 8 + node.depth * 14 }}
                    onClick={() => props.onSelectForgeNode(node.id)}
                  >
                    <span>{node.name}</span>
                    <span className="tag violet">{node.opKind}</span>
                  </button>
                ))}
              </div>
            </CollapsibleCard>

            {activeForgeMat && (
              <CollapsibleCard
                title={`PBR · ${activeForgeMat.name}`}
                right={
                  <input
                    type="color"
                    className="color-swatch-btn"
                    value={activeForgeMat.baseColor}
                    onChange={(e) => props.onUpdateForgeMaterial(activeForgeMat.id, { baseColor: e.target.value })}
                    title="Base Albedo Color"
                  />
                }
              >
                <div className="field-grid-2">
                  <ScrubNumber label="Metallic" value={activeForgeMat.metallic} min={0} max={1} step={0.02} precision={2} onChange={(metallic) => props.onUpdateForgeMaterial(activeForgeMat.id, { metallic })} />
                  <ScrubNumber label="Roughness" value={activeForgeMat.roughness} min={0.02} max={1} step={0.02} precision={2} onChange={(roughness) => props.onUpdateForgeMaterial(activeForgeMat.id, { roughness })} />
                  <ScrubNumber label="Emissive" value={activeForgeMat.emissive} min={0} max={3} step={0.05} precision={2} onChange={(emissive) => props.onUpdateForgeMaterial(activeForgeMat.id, { emissive })} />
                  <ScrubNumber label="Transmit" value={activeForgeMat.transmission} min={0} max={1} step={0.02} precision={2} onChange={(transmission) => props.onUpdateForgeMaterial(activeForgeMat.id, { transmission })} />
                </div>
                <ScrubNumber label="IOR 折射率" value={activeForgeMat.ior} min={1} max={2.4} step={0.02} precision={2} defaultValue={1.5} onChange={(ior) => props.onUpdateForgeMaterial(activeForgeMat.id, { ior })} />
              </CollapsibleCard>
            )}

            <CollapsibleCard
              title="Skeleton / IK & Blender Bridge"
              right={<span className="tag cyan">{state.forge3d.skeletonJoints.length} joints</span>}
            >
              <select className="select-input" value={state.forge3d.activeAnimationId} onChange={(e) => props.onSelectForgeAnim(e.target.value)}>
                {state.forge3d.animations.map((a) => (
                  <option key={a.id} value={a.id}>
                    {a.name} · {a.durationSec}s {a.beatSync ? '(Beat Sync)' : ''}
                  </option>
                ))}
              </select>
              <div style={{ display: 'flex', flexWrap: 'wrap', gap: 5 }}>
                {state.forge3d.skeletonJoints.map((j) => (
                  <span key={j.id} className={`tag ${j.ikTarget ? 'cyan' : ''}`}>
                    {j.name}
                  </span>
                ))}
              </div>
              <div style={{ display: 'flex', flexDirection: 'column', gap: 7, marginTop: 2 }}>
                <button type="button" className="pill-btn primary" style={{ justifyContent: 'center' }} onClick={() => props.onExportBlender(false)}>
                  <CubeIcon size={12} /> Export .glb to Blender 导出标准GLB
                </button>
                <button type="button" className="pill-btn cyan" style={{ justifyContent: 'center' }} onClick={() => props.onExportBlender(true)}>
                  <ExportIcon size={12} /> Generate import_to_blender.py
                </button>
              </div>
            </CollapsibleCard>
          </>
        )}
      </div>
    </aside>
  );
};
