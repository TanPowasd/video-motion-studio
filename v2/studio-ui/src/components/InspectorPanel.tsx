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
          Inbox 指令 {pendingInboxCount > 0 && <span className="badge-count">{pendingInboxCount}</span>}
        </button>
        <button type="button" className={`inspector-tab ${activeTab === 'diagnostics' ? 'active' : ''}`} onClick={() => onTabChange('diagnostics')}>
          Diag 诊断 {diagCount > 0 && <span className="badge-count">{diagCount}</span>}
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
            <div className="card">
              <div className="card-title">
                <span>Layer / Node Tree 保留式节点树</span>
                <span className="tag cyan">{state.motionNodes.length} nodes</span>
              </div>
              <div className="tree-list">
                {state.motionNodes.map((node) => (
                  <button
                    key={node.id}
                    type="button"
                    className={`tree-item ${selectedMotion?.id === node.id ? 'selected' : ''}`}
                    style={{ paddingLeft: 7 + node.depth * 14 }}
                    onClick={() => props.onSelectMotionNode(node.id)}
                  >
                    <span>
                      <strong style={{ fontWeight: 500 }}>{node.label}</strong>{' '}
                      <span className="mono card-sub">{node.sourceFile}:{node.sourceLine}</span>
                    </span>
                    <span className={`tag ${node.hasOverride ? 'crimson' : ''}`}>{node.hasOverride ? 'OVR' : node.kind}</span>
                  </button>
                ))}
              </div>
            </div>

            {selectedMotion && (
              <div className="card">
                <div className="card-title">
                  <span>Live Overrides · {selectedMotion.id}</span>
                  {selectedMotion.hasOverride && (
                    <button type="button" className="tag crimson" onClick={() => props.onClearOverride(selectedMotion.id)}>
                      Reset 重置
                    </button>
                  )}
                </div>
                {Object.entries(selectedMotion.props).map(([prop, val]) => (
                  <div key={prop} className="field-row">
                    <span className="field-label mono">{prop}</span>
                    {typeof val === 'number' ? (
                      <div style={{ display: 'flex', alignItems: 'center', gap: 6, width: '62%' }}>
                        <input
                          type="range"
                          className="range-slider"
                          min={0}
                          max={val > 10 ? Math.max(120, val * 2) : 5}
                          step={val > 10 ? 1 : 0.05}
                          value={val}
                          onChange={(e) => props.onSetOverride(selectedMotion.id, prop, Number(e.target.value))}
                        />
                        <input
                          type="number"
                          className="num-input mono"
                          style={{ width: 58 }}
                          value={val}
                          onChange={(e) => props.onSetOverride(selectedMotion.id, prop, Number(e.target.value))}
                        />
                      </div>
                    ) : typeof val === 'string' && val.startsWith('#') ? (
                      <input type="color" value={val} onChange={(e) => props.onSetOverride(selectedMotion.id, prop, e.target.value)} style={{ width: 42, height: 22, background: 'none', border: 'none' }} />
                    ) : (
                      <input type="text" className="text-input mono" style={{ width: '62%' }} value={String(val)} onChange={(e) => props.onSetOverride(selectedMotion.id, prop, e.target.value)} />
                    )}
                  </div>
                ))}
              </div>
            )}
          </>
        )}

        {activeTab === 'properties' && state.workspace === 'music' && selectedMusicCh && (
          <div className="card">
            <div className="card-title">
              <span>Synth & Channel · {selectedMusicCh.name}</span>
              <span className="tag violet">{selectedMusicCh.engine.toUpperCase()}</span>
            </div>
            <div className="field-row">
              <span className="field-label">Engine 引擎</span>
              <select
                className="select-input"
                style={{ width: '58%' }}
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
              <div className="field-row"><span className="card-sub">SF2 Preset</span><span className="tag green">{selectedMusicCh.sf2Preset}</span></div>
            )}
            {[
              { key: 'cutoffHz', label: 'Cutoff 截止频率', min: 120, max: 18000, step: 50, unit: 'Hz' },
              { key: 'resonance', label: 'Resonance 谐振', min: 0, max: 0.95, step: 0.02, unit: '' },
              { key: 'attackMs', label: 'Attack 起音', min: 1, max: 400, step: 1, unit: 'ms' },
              { key: 'releaseMs', label: 'Release 释音', min: 20, max: 1200, step: 10, unit: 'ms' },
              { key: 'reverbSend', label: 'Reverb Send 混响', min: 0, max: 1, step: 0.02, unit: '' },
              { key: 'delaySend', label: 'Delay Send 延迟', min: 0, max: 1, step: 0.02, unit: '' },
            ].map((ctl) => {
              const v = Number(selectedMusicCh[ctl.key as keyof MusicChannel] ?? 0);
              return (
                <div key={ctl.key}>
                  <div className="field-row">
                    <span className="card-sub">{ctl.label}</span>
                    <span className="mono card-sub">{v.toFixed(ctl.step < 1 ? 2 : 0)}{ctl.unit}</span>
                  </div>
                  <input type="range" className="range-slider" min={ctl.min} max={ctl.max} step={ctl.step} value={v} onChange={(e) => props.onUpdateMusicChannel(selectedMusicCh.id, { [ctl.key]: Number(e.target.value) })} />
                </div>
              );
            })}
          </div>
        )}

        {activeTab === 'properties' && state.workspace === 'forge3d' && (
          <>
            <div className="card">
              <div className="card-title">
                <span>Parametric / SDF Tree 参数与雕刻树</span>
                <span className="mono card-sub">{state.forge3d.triangleCount.toLocaleString()} tris</span>
              </div>
              <div className="tree-list">
                {state.forge3d.nodes.map((node) => (
                  <button
                    key={node.id}
                    type="button"
                    className={`tree-item ${selectedForgeNode?.id === node.id ? 'selected' : ''}`}
                    style={{ paddingLeft: 7 + node.depth * 14 }}
                    onClick={() => props.onSelectForgeNode(node.id)}
                  >
                    <span>{node.name}</span>
                    <span className="tag violet">{node.opKind}</span>
                  </button>
                ))}
              </div>
            </div>

            {activeForgeMat && (
              <div className="card">
                <div className="card-title">
                  <span>Material PBR · {activeForgeMat.name}</span>
                  <input type="color" value={activeForgeMat.baseColor} onChange={(e) => props.onUpdateForgeMaterial(activeForgeMat.id, { baseColor: e.target.value })} style={{ width: 28, height: 18, background: 'none', border: 'none' }} />
                </div>
                {([
                  ['metallic', 'Metallic 金属度', 0, 1],
                  ['roughness', 'Roughness 粗糙度', 0.02, 1],
                  ['emissive', 'Emissive 自发光', 0, 3],
                  ['transmission', 'Transmission 透射', 0, 1],
                ] as const).map(([field, label, min, max]) => (
                  <div key={field}>
                    <div className="field-row"><span className="card-sub">{label}</span><span className="mono card-sub">{activeForgeMat[field].toFixed(2)}</span></div>
                    <input type="range" className="range-slider" min={min} max={max} step={0.02} value={activeForgeMat[field]} onChange={(e) => props.onUpdateForgeMaterial(activeForgeMat.id, { [field]: Number(e.target.value) })} />
                  </div>
                ))}
              </div>
            )}

            <div className="card">
              <div className="card-title">
                <span>Skeleton / IK & Animation 骨骼与动画</span>
                <span className="tag cyan">{state.forge3d.skeletonJoints.length} joints</span>
              </div>
              <select className="select-input" value={state.forge3d.activeAnimationId} onChange={(e) => props.onSelectForgeAnim(e.target.value)}>
                {state.forge3d.animations.map((a) => (
                  <option key={a.id} value={a.id}>{a.name} · {a.durationSec}s {a.beatSync ? '(Beat Sync)' : ''}</option>
                ))}
              </select>
              <div style={{ display: 'flex', flexWrap: 'wrap', gap: 4 }}>
                {state.forge3d.skeletonJoints.map((j) => (
                  <span key={j.id} className={`tag ${j.ikTarget ? 'cyan' : ''}`}>{j.name}</span>
                ))}
              </div>
              <div style={{ display: 'flex', flexDirection: 'column', gap: 6, marginTop: 4 }}>
                <button type="button" className="pill-btn primary" style={{ justifyContent: 'center' }} onClick={() => props.onExportBlender(false)}>
                  <CubeIcon size={12} /> Export .glb to Blender 导出标准GLB
                </button>
                <button type="button" className="pill-btn cyan" style={{ justifyContent: 'center' }} onClick={() => props.onExportBlender(true)}>
                  <ExportIcon size={12} /> Generate import_to_blender.py 生成脚本
                </button>
              </div>
            </div>
          </>
        )}
      </div>
    </aside>
  );
};
