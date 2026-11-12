import React from 'react';
import type { Asset, Scene } from '../../../core/model.js';
import type { FlowNode, FlowSoundBed } from '../../../core/flow-schema.js';
import type { GenerativeWorkflow } from '../../../core/workflow-schema.js';
import type { StudioContext } from '../types.js';
import { CandidateActions, NumberControl, SelectControl, Toggle } from '../Controls.js';
import {
  formatFlowTimingBadge,
  type FlowOutlineNodeItem,
  type FlowOutlineView,
} from './flow-helpers.js';
import { FlowShotFields } from './FlowShotFields.js';

export interface FlowCapsuleInspectorProps {
  context: StudioContext;
  outline: FlowOutlineView;
  spineItems: FlowOutlineNodeItem[];
  inspectorTab: 'capsule' | 'variables' | 'soundbed';
  setInspectorTab: React.Dispatch<React.SetStateAction<'capsule' | 'variables' | 'soundbed'>>;
  draftNode: FlowNode | null;
  setDraftNode: React.Dispatch<React.SetStateAction<FlowNode | null>>;
  draftNodeFile: string;
  varsDraft: Record<string, string | number | boolean>;
  setVarsDraft: React.Dispatch<React.SetStateAction<Record<string, string | number | boolean>>>;
  newVarKey: string;
  setNewVarKey: React.Dispatch<React.SetStateAction<string>>;
  newVarVal: string;
  setNewVarVal: React.Dispatch<React.SetStateAction<string>>;
  soundBedDraft: FlowSoundBed | null;
  setSoundBedDraft: React.Dispatch<React.SetStateAction<FlowSoundBed | null>>;
  previewPng: string;
  setPreviewPng: React.Dispatch<React.SetStateAction<string>>;
  previewLocalSec: number;
  setPreviewLocalSec: React.Dispatch<React.SetStateAction<number>>;
  busyMsg: string;
  setBusyMsg: React.Dispatch<React.SetStateAction<string>>;
  setErrorMsg: React.Dispatch<React.SetStateAction<string>>;
  baseScenes: Scene[];
  componentFiles: string[];
  workflowFiles: string[];
  visualAssets: Asset[];
  audioAssets: Asset[];
  boundVisualWorkflow: GenerativeWorkflow | null;
  workflowDrawerOpen: boolean;
  setWorkflowDrawerOpen: React.Dispatch<React.SetStateAction<boolean>>;
  onOpenWorkflowModal: (workflowPath: string | undefined, slot: 'visual' | 'voice') => void;
  onReloadOutline: () => void;
  onMoveCapsuleToDraftShelf: (nodeId: string) => void;
}

export function FlowCapsuleInspector({
  context,
  outline,
  spineItems,
  inspectorTab,
  setInspectorTab,
  draftNode,
  setDraftNode,
  draftNodeFile,
  varsDraft,
  setVarsDraft,
  newVarKey,
  setNewVarKey,
  newVarVal,
  setNewVarVal,
  soundBedDraft,
  setSoundBedDraft,
  previewPng,
  setPreviewPng,
  previewLocalSec,
  setPreviewLocalSec,
  busyMsg,
  setBusyMsg,
  setErrorMsg,
  baseScenes,
  componentFiles,
  workflowFiles,
  visualAssets,
  audioAssets,
  boundVisualWorkflow,
  workflowDrawerOpen,
  setWorkflowDrawerOpen,
  onOpenWorkflowModal,
  onReloadOutline,
  onMoveCapsuleToDraftShelf,
}: FlowCapsuleInspectorProps) {
  return (
    <aside className="flow-inspector-pane" aria-label="对点胶囊检查器">
      <div className="studio-tools">
        <button
          className={inspectorTab === 'capsule' ? 'pressed' : ''}
          onClick={() => setInspectorTab('capsule')}
        >
          胶囊对点编辑
        </button>
        <button
          className={inspectorTab === 'variables' ? 'pressed' : ''}
          onClick={() => setInspectorTab('variables')}
        >
          全局变量 ($var)
        </button>
        <button
          className={inspectorTab === 'soundbed' ? 'pressed' : ''}
          onClick={() => setInspectorTab('soundbed')}
        >
          BGM 与闪避
        </button>
      </div>

      {inspectorTab === 'capsule' && draftNode && (
        <div className="flow-capsule-editor">
          <div className="flow-file-banner">
            <span>对点目标胶囊（仅写入此文件）：</span>
            <code>{draftNodeFile || `${outline.nodesDir}/${draftNode.id}.json`}</code>
            <span className="flow-timing-pill">{formatFlowTimingBadge(draftNode)}</span>
          </div>

          <div className="studio-grid">
            <label className="studio-field">
              <span>胶囊标题</span>
              <input
                aria-label="胶囊标题"
                value={draftNode.name ?? ''}
                onChange={(e) =>
                  setDraftNode((n) => (n ? { ...n, name: e.target.value || undefined } : n))
                }
              />
            </label>
            <label className="studio-field">
              <span>分镜意图 (Intent / AI 提示上下文)</span>
              <input
                aria-label="分镜意图"
                placeholder="例如：特写展示核心卖点，节奏紧凑"
                value={draftNode.intent ?? ''}
                onChange={(e) =>
                  setDraftNode((n) => (n ? { ...n, intent: e.target.value || undefined } : n))
                }
              />
            </label>
          </div>
          <Toggle
            label="启用此胶囊（关闭后不占时间轴时长，但保留胶囊数据）"
            value={draftNode.enabled !== false}
            onChange={(enabled) => setDraftNode((n) => (n ? { ...n, enabled } : n))}
          />

          {draftNode.type === 'shot' && (
            <FlowShotFields
              draftNode={draftNode}
              setDraftNode={setDraftNode}
              fallbackSceneId={context.sceneId}
              fps={context.snapshot.project.fps}
              baseScenes={baseScenes}
              componentFiles={componentFiles}
              workflowFiles={workflowFiles}
              visualAssets={visualAssets}
              audioAssets={audioAssets}
              boundVisualWorkflow={boundVisualWorkflow}
              workflowDrawerOpen={workflowDrawerOpen}
              setWorkflowDrawerOpen={setWorkflowDrawerOpen}
              onOpenWorkflowModal={onOpenWorkflowModal}
            />
          )}

          {draftNode.type === 'transcript-cut' && (
            <>
              <h4>文稿口播粗剪 (勾选保留，取消勾选即剔除气口/废话并自动波纹拼接)</h4>
              <div className="studio-grid">
                <SelectControl
                  label="源口播素材"
                  value={draftNode.assetId}
                  options={[
                    [draftNode.assetId, draftNode.assetId],
                    ...visualAssets
                      .concat(audioAssets)
                      .map((a) => [a.id, `${a.name} (${a.type})`] as [string, string]),
                  ]}
                  onChange={(assetId) =>
                    setDraftNode((n) => (n && n.type === 'transcript-cut' ? { ...n, assetId } : n))
                  }
                />
                <NumberControl
                  label="句尾余量 (s)"
                  value={draftNode.padEnd}
                  min={0}
                  max={2}
                  step={0.02}
                  onChange={(padEnd) =>
                    setDraftNode((n) => (n && n.type === 'transcript-cut' ? { ...n, padEnd } : n))
                  }
                />
              </div>
              <div className="flow-transcript-list">
                {draftNode.segments.map((seg, idx) => (
                  <label
                    key={seg.id}
                    className={`flow-segment-row ${seg.keep === false ? 'cut' : 'kept'}`}
                  >
                    <input
                      type="checkbox"
                      checked={seg.keep !== false}
                      onChange={(e) => {
                        const keep = e.target.checked;
                        setDraftNode((n) => {
                          if (!n || n.type !== 'transcript-cut') return n;
                          const segments = n.segments.map((s, i) =>
                            i === idx ? { ...s, keep } : s,
                          );
                          return { ...n, segments };
                        });
                      }}
                    />
                    <code>
                      {seg.start.toFixed(2)}s–{seg.end.toFixed(2)}s
                    </code>
                    <input
                      value={seg.text ?? ''}
                      onChange={(e) => {
                        const text = e.target.value;
                        setDraftNode((n) => {
                          if (!n || n.type !== 'transcript-cut') return n;
                          const segments = n.segments.map((s, i) =>
                            i === idx ? { ...s, text } : s,
                          );
                          return { ...n, segments };
                        });
                      }}
                    />
                  </label>
                ))}
              </div>
            </>
          )}

          {draftNode.type === 'beat-cut' && (
            <>
              <h4>音乐节拍快剪 (Beat-Cut)</h4>
              <div className="studio-grid">
                <NumberControl
                  label="BPM"
                  value={typeof draftNode.bpm === 'number' ? draftNode.bpm : 120}
                  min={20}
                  max={320}
                  step={1}
                  onChange={(bpm) =>
                    setDraftNode((n) => (n && n.type === 'beat-cut' ? { ...n, bpm } : n))
                  }
                />
                <NumberControl
                  label="每切拍数 (Beats Per Cut)"
                  value={draftNode.beatsPerCut}
                  min={0.25}
                  max={32}
                  step={0.5}
                  onChange={(beatsPerCut) =>
                    setDraftNode((n) => (n && n.type === 'beat-cut' ? { ...n, beatsPerCut } : n))
                  }
                />
              </div>
            </>
          )}

          {draftNode.type === 'broll-overlay' && (
            <>
              <h4>语义锚点 (跟随目标主干镜头自动移动，绝不因前序增删错位)</h4>
              <div className="studio-grid">
                <SelectControl
                  label="锚定主干镜头"
                  value={draftNode.anchor.nodeId}
                  options={spineItems.map((s) => [s.id, `${s.name} (${s.id})`] as [string, string])}
                  onChange={(anchorNodeId) =>
                    setDraftNode((n) =>
                      n && n.type === 'broll-overlay'
                        ? { ...n, anchor: { ...n.anchor, nodeId: anchorNodeId } }
                        : n,
                    )
                  }
                />
                <NumberControl
                  label="锚点偏移秒数 (s)"
                  value={draftNode.anchor.offsetSeconds}
                  min={-30}
                  max={600}
                  step={0.1}
                  onChange={(offsetSeconds) =>
                    setDraftNode((n) =>
                      n && n.type === 'broll-overlay'
                        ? { ...n, anchor: { ...n.anchor, offsetSeconds } }
                        : n,
                    )
                  }
                />
                <NumberControl
                  label="覆叠持续秒数 (s)"
                  value={draftNode.anchor.durationSeconds ?? 2}
                  min={0.2}
                  max={600}
                  step={0.1}
                  onChange={(durationSeconds) =>
                    setDraftNode((n) =>
                      n && n.type === 'broll-overlay'
                        ? { ...n, anchor: { ...n.anchor, durationSeconds } }
                        : n,
                    )
                  }
                />
              </div>
            </>
          )}

          <div className="flow-preview-box">
            <div className="flow-preview-controls">
              <NumberControl
                label="胶囊内预览时刻 (s)"
                value={previewLocalSec}
                min={0}
                max={120}
                step={0.2}
                onChange={setPreviewLocalSec}
              />
              <button
                type="button"
                className="secondary"
                disabled={Boolean(busyMsg)}
                onClick={async () => {
                  setBusyMsg('正在单镜头隔离渲染…');
                  setErrorMsg('');
                  try {
                    const res = await context.run('flowPreviewNode', {
                      flowPath: outline.flowPath,
                      nodeId: draftNode.id,
                      localSeconds: previewLocalSec,
                      width: 640,
                      inline: true,
                    });
                    if (res?.data) setPreviewPng(res.data);
                  } catch (e) {
                    setErrorMsg((e as Error).message);
                  } finally {
                    setBusyMsg('');
                  }
                }}
              >
                单镜头隔离预览
              </button>
              <button
                type="button"
                className="secondary"
                disabled={Boolean(busyMsg)}
                onClick={() => onMoveCapsuleToDraftShelf(draftNode.id)}
              >
                移至草稿架
              </button>
            </div>
            {previewPng && (
              <img
                className="flow-preview-img"
                alt={`${draftNode.name ?? draftNode.id} 单镜头预览`}
                src={`data:image/png;base64,${previewPng}`}
              />
            )}
          </div>

          <CandidateActions
            context={context}
            changeKey={JSON.stringify(draftNode)}
            onApplied={onReloadOutline}
            prepare={() =>
              context.run('flowPlan', {
                revision: context.snapshot.revision,
                flowPath: outline.flowPath,
                action: {
                  op: 'upsertNode',
                  node: draftNode,
                },
                inline: true,
              })
            }
          />
        </div>
      )}

      {inspectorTab === 'variables' && (
        <div className="flow-capsule-editor">
          <p className="flow-hint">
            在任意胶囊字段中写入 <code>$var.变量名</code> 或 <code>{'${var.变量名}'}</code>{' '}
            即可实现全片主题色、讲者名、BPM 等统一联动更新，无需逐个修改镜头文件。
          </p>
          <div className="flow-var-list">
            {Object.entries(varsDraft).map(([k, v]) => (
              <div key={k} className="flow-var-row">
                <code>$var.{k}</code>
                <input
                  value={String(v)}
                  onChange={(e) => {
                    const raw = e.target.value;
                    const num = Number(raw);
                    const parsed =
                      raw === 'true'
                        ? true
                        : raw === 'false'
                          ? false
                          : raw !== '' && Number.isFinite(num)
                            ? num
                            : raw;
                    setVarsDraft((prev) => ({ ...prev, [k]: parsed }));
                  }}
                />
                <button
                  type="button"
                  className="secondary"
                  onClick={() =>
                    setVarsDraft((prev) => {
                      const next = { ...prev };
                      delete next[k];
                      return next;
                    })
                  }
                >
                  删除
                </button>
              </div>
            ))}
          </div>
          <div className="flow-var-add">
            <input
              placeholder="变量名 (如 brandColor)"
              value={newVarKey}
              onChange={(e) => setNewVarKey(e.target.value)}
            />
            <input
              placeholder="变量值 (如 coral 或 128)"
              value={newVarVal}
              onChange={(e) => setNewVarVal(e.target.value)}
            />
            <button
              type="button"
              className="secondary"
              onClick={() => {
                const key = newVarKey.trim();
                if (!key) return;
                const num = Number(newVarVal);
                const val =
                  newVarVal === 'true'
                    ? true
                    : newVarVal === 'false'
                      ? false
                      : newVarVal.trim() !== '' && Number.isFinite(num)
                        ? num
                        : newVarVal;
                setVarsDraft((prev) => ({ ...prev, [key]: val }));
                setNewVarKey('');
                setNewVarVal('');
              }}
            >
              添加变量
            </button>
          </div>
          <CandidateActions
            context={context}
            changeKey={JSON.stringify(varsDraft)}
            onApplied={onReloadOutline}
            prepare={() =>
              context.run('flowPlan', {
                revision: context.snapshot.revision,
                flowPath: outline.flowPath,
                action: {
                  op: 'setVariables',
                  variables: varsDraft,
                  merge: false,
                },
                inline: true,
              })
            }
          />
        </div>
      )}

      {inspectorTab === 'soundbed' && (
        <div className="flow-capsule-editor">
          <p className="flow-hint">
            全局背景音乐床会自动铺满整条场景流时长，并在有人声/TTS 的镜头区间自动启用侧链压限闪避
            (Sidechain Ducking)。
          </p>
          <Toggle
            label="启用全局背景音乐床 (SoundBed)"
            value={Boolean(soundBedDraft)}
            onChange={(on) =>
              setSoundBedDraft(
                on
                  ? {
                      assetId: audioAssets[0]?.id ?? 'bgm-1',
                      sourceIn: 0,
                      volume: 0.45,
                      fadeInSeconds: 0.3,
                      fadeOutSeconds: 1.0,
                      ducking: {
                        enabled: true,
                        reductionDb: -10,
                        thresholdDb: -28,
                        attackMs: 25,
                        releaseMs: 280,
                      },
                    }
                  : null,
              )
            }
          />
          {soundBedDraft && (
            <div className="studio-grid">
              <SelectControl
                label="BGM 音频素材"
                value={soundBedDraft.assetId}
                options={[
                  [soundBedDraft.assetId, soundBedDraft.assetId],
                  ...audioAssets.map((a) => [a.id, a.name] as [string, string]),
                ]}
                onChange={(assetId) => setSoundBedDraft((s) => (s ? { ...s, assetId } : s))}
              />
              <NumberControl
                label="基础音量 (0–4)"
                value={soundBedDraft.volume}
                min={0}
                max={4}
                step={0.05}
                onChange={(volume) => setSoundBedDraft((s) => (s ? { ...s, volume } : s))}
              />
              <Toggle
                label="遇人声自动闪避压低 BGM (Sidechain Ducking)"
                value={soundBedDraft.ducking.enabled}
                onChange={(enabled) =>
                  setSoundBedDraft((s) => (s ? { ...s, ducking: { ...s.ducking, enabled } } : s))
                }
              />
              {soundBedDraft.ducking.enabled && (
                <NumberControl
                  label="闪避压低幅度 (dB)"
                  value={soundBedDraft.ducking.reductionDb}
                  min={-40}
                  max={0}
                  step={1}
                  onChange={(reductionDb) =>
                    setSoundBedDraft((s) =>
                      s ? { ...s, ducking: { ...s.ducking, reductionDb } } : s,
                    )
                  }
                />
              )}
            </div>
          )}
          <CandidateActions
            context={context}
            changeKey={JSON.stringify(soundBedDraft)}
            onApplied={onReloadOutline}
            prepare={() =>
              context.run('flowPlan', {
                revision: context.snapshot.revision,
                flowPath: outline.flowPath,
                action: {
                  op: 'setSoundBed',
                  soundBed: soundBedDraft,
                },
                inline: true,
              })
            }
          />
        </div>
      )}
    </aside>
  );
}
