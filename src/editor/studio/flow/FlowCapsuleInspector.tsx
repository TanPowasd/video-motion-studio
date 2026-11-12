import React, { useEffect, useState } from 'react';
import type { Asset, Scene } from '../../../core/model.js';
import {
  isPipelineOnlyNodeType,
  type FlowNode,
  type FlowSoundBed,
  type ScriptSheetItem,
} from '../../../core/flow-schema.js';
import type { GenerativeWorkflow } from '../../../core/workflow-schema.js';
import type { StudioContext } from '../types.js';
import { CandidateActions, NumberControl, SelectControl, Toggle } from '../Controls.js';
import {
  formatFlowTimingBadge,
  type FlowOutlineNodeItem,
  type FlowOutlineView,
} from './flow-helpers.js';
import { FlowPipelineFields } from './FlowPipelineFields.js';
import { FlowShotFields } from './FlowShotFields.js';

export type FlowInspectorTab = 'capsule' | 'episode' | 'variables' | 'soundbed';

export interface FlowCapsuleInspectorProps {
  context: StudioContext;
  outline: FlowOutlineView;
  spineItems: FlowOutlineNodeItem[];
  inspectorTab: FlowInspectorTab;
  setInspectorTab: React.Dispatch<React.SetStateAction<FlowInspectorTab>>;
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
  onOpenWorkflowModal: (
    workflowPath: string | undefined,
    slot: 'visual' | 'voice',
    itemId?: string,
  ) => void;
  onExecuteGenJob: (nodeId: string, options: { itemId?: string; allUnbaked?: boolean }) => void;
  onReloadOutline: () => void;
  onMoveCapsuleToDraftShelf: (nodeId: string) => void;
  onDeleteNode: (nodeId: string) => void;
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
  onExecuteGenJob,
  onReloadOutline,
  onMoveCapsuleToDraftShelf,
  onDeleteNode,
}: FlowCapsuleInspectorProps) {
  const [episodeRowsDraft, setEpisodeRowsDraft] = useState<ScriptSheetItem[]>([]);
  const [bulkLinesText, setBulkLinesText] = useState<string>('');

  const primaryScriptInput = (outline.episodeInputs ?? []).find(
    (inp) => inp.kind === 'script-items',
  );

  // Hydrate quick episode fill rows from the target script-sheet node file when switching flows
  useEffect(() => {
    if (!primaryScriptInput) {
      setEpisodeRowsDraft([]);
      return;
    }
    const targetItem = outline.items.find((it) => it.id === primaryScriptInput.nodeId);
    const raw = targetItem ? context.snapshot.files[targetItem.file] : undefined;
    if (!raw) return;
    try {
      const parsed = JSON.parse(raw);
      if (Array.isArray(parsed?.items)) {
        setEpisodeRowsDraft(parsed.items);
      }
    } catch {}
  }, [outline.flowPath, outline.revision, primaryScriptInput?.nodeId, context.snapshot.files]);

  const outlineItem = draftNode
    ? outline.items.find((it) => it.id === draftNode.id)
    : undefined;

  return (
    <aside className="flow-inspector-pane" aria-label="对点节点检查器">
      <div className="studio-tools">
        <button
          type="button"
          className={inspectorTab === 'capsule' ? 'pressed' : ''}
          onClick={() => setInspectorTab('capsule')}
        >
          节点属性
        </button>
        {(outline.episodeInputs?.length ?? 0) > 0 && (
          <button
            type="button"
            className={inspectorTab === 'episode' ? 'pressed' : ''}
            onClick={() => setInspectorTab('episode')}
          >
            本期填词
          </button>
        )}
        <button
          type="button"
          className={inspectorTab === 'variables' ? 'pressed' : ''}
          onClick={() => setInspectorTab('variables')}
        >
          全局变量 ($var)
        </button>
        <button
          type="button"
          className={inspectorTab === 'soundbed' ? 'pressed' : ''}
          onClick={() => setInspectorTab('soundbed')}
        >
          全局 BGM
        </button>
      </div>

      {inspectorTab === 'capsule' && draftNode && (
        <div className="flow-capsule-editor">
          <div className="flow-file-banner">
            <span>独立节点文件：</span>
            <code>{draftNodeFile || `${outline.nodesDir}/${draftNode.id}.json`}</code>
            <span className="flow-timing-pill">{formatFlowTimingBadge(draftNode)}</span>
          </div>

          <div className="studio-grid">
            <label className="studio-field">
              <span>节点标题</span>
              <input
                aria-label="节点标题"
                value={draftNode.name ?? ''}
                onChange={(e) =>
                  setDraftNode((n) => (n ? { ...n, name: e.target.value || undefined } : n))
                }
              />
            </label>
            <label className="studio-field">
              <span>创作意图备注 (Intent)</span>
              <input
                aria-label="创作意图备注"
                placeholder="例如：特写展示核心卖点，节奏紧凑"
                value={draftNode.intent ?? ''}
                onChange={(e) =>
                  setDraftNode((n) => (n ? { ...n, intent: e.target.value || undefined } : n))
                }
              />
            </label>
          </div>
          <Toggle
            label="启用此节点（关闭后暂时旁路跳过，保留全部配置数据）"
            value={draftNode.enabled !== false}
            onChange={(enabled) => setDraftNode((n) => (n ? { ...n, enabled } : n))}
          />

          {isPipelineOnlyNodeType(draftNode.type) && (
            <FlowPipelineFields
              draftNode={draftNode}
              setDraftNode={setDraftNode}
              outlineItem={outlineItem}
              fallbackSceneId={context.sceneId}
              baseScenes={baseScenes}
              componentFiles={componentFiles}
              workflowFiles={workflowFiles}
              visualAssets={visualAssets}
              audioAssets={audioAssets}
              busyMsg={busyMsg}
              onOpenRecipeMapper={(wfPath, itemId) =>
                onOpenWorkflowModal(
                  wfPath,
                  draftNode.type === 'gen-tts' ? 'voice' : 'visual',
                  itemId,
                )
              }
              onExecuteGenJob={(opts) => onExecuteGenJob(draftNode.id, opts)}
            />
          )}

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
              onOpenWorkflowModal={(wf, slot) => onOpenWorkflowModal(wf, slot)}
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
              <h4>语义锚点 (跟随目标主干镜头自动移动)</h4>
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
                label="节点内预览时刻 (s)"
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
                  setBusyMsg('正在单节点隔离渲染…');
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
                隔离预览画面
              </button>
              {!outline.isGraph && (
                <button
                  type="button"
                  className="secondary"
                  disabled={Boolean(busyMsg)}
                  onClick={() => onMoveCapsuleToDraftShelf(draftNode.id)}
                >
                  移至草稿架
                </button>
              )}
              <button
                type="button"
                className="secondary"
                disabled={Boolean(busyMsg)}
                onClick={() => onDeleteNode(draftNode.id)}
              >
                删除节点
              </button>
            </div>
            {previewPng && (
              <img
                className="flow-preview-img"
                alt={`${draftNode.name ?? draftNode.id} 隔离预览`}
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

      {inspectorTab === 'episode' && primaryScriptInput && (
        <div className="flow-capsule-editor">
          <div className="flow-file-banner">
            <span>本期可变输入槽：</span>
            <strong>{primaryScriptInput.label}</strong>
            <code>({primaryScriptInput.key} → {primaryScriptInput.nodeId})</code>
          </div>
          <p className="flow-hint">
            只替换本期分镜画面词与配音台词，所有已上锁的画风前后缀、垫图、克隆音色、花字样式、片头片尾与 BGM 均保持 100% 不变。
          </p>

          <label className="studio-field">
            <span>批量速填（每行一镜，格式：`画面主体词 | 配音台词`）</span>
            <textarea
              rows={4}
              placeholder={
                'neon cyberpunk alleyway under rain | 欢迎来到新一期栏目，今天我们看固定画风工作流。\nminimalist workstation with warm desk lamp | 只需填入新文案，整期视频即可自动组装。'
              }
              value={bulkLinesText}
              onChange={(e) => setBulkLinesText(e.target.value)}
            />
          </label>
          <div className="flow-inline-actions">
            <button
              type="button"
              className="secondary"
              disabled={!bulkLinesText.trim()}
              onClick={() => {
                const parsed: ScriptSheetItem[] = bulkLinesText
                  .split(/\r?\n/)
                  .map((l) => l.trim())
                  .filter(Boolean)
                  .map((line, i) => {
                    const [pPart, ...vParts] = line.split('|');
                    const suffix = String(i + 1).padStart(2, '0');
                    return {
                      id: `ep_${suffix}`,
                      label: `镜头 ${suffix}`,
                      prompt: (pPart ?? '').trim(),
                      voiceText: vParts.join('|').trim() || (pPart ?? '').trim(),
                    };
                  });
                if (parsed.length > 0) {
                  setEpisodeRowsDraft(parsed);
                  setBulkLinesText('');
                }
              }}
            >
              解析批量行至下方列表
            </button>
            <button
              type="button"
              className="secondary"
              onClick={() =>
                setEpisodeRowsDraft((prev) => [
                  ...prev,
                  {
                    id: `ep_${String(prev.length + 1).padStart(2, '0')}`,
                    label: `镜头 ${String(prev.length + 1).padStart(2, '0')}`,
                    prompt: '',
                    voiceText: '',
                  },
                ])
              }
            >
              + 新增一镜
            </button>
          </div>

          <div className="flow-script-table">
            {episodeRowsDraft.map((row, idx) => (
              <div key={row.id} className="flow-script-row">
                <div className="flow-row-between">
                  <code>
                    #{idx + 1} · {row.label ?? row.id}
                  </code>
                  <button
                    type="button"
                    className="secondary"
                    disabled={episodeRowsDraft.length <= 1}
                    onClick={() =>
                      setEpisodeRowsDraft((prev) => prev.filter((_, i) => i !== idx))
                    }
                  >
                    删除
                  </button>
                </div>
                <input
                  placeholder="画面主体描述 (Prompt)"
                  value={row.prompt}
                  onChange={(e) => {
                    const prompt = e.target.value;
                    setEpisodeRowsDraft((prev) =>
                      prev.map((r, i) => (i === idx ? { ...r, prompt } : r)),
                    );
                  }}
                />
                <input
                  placeholder="配音与字幕台词 (Voice Text)"
                  value={row.voiceText}
                  onChange={(e) => {
                    const voiceText = e.target.value;
                    setEpisodeRowsDraft((prev) =>
                      prev.map((r, i) => (i === idx ? { ...r, voiceText } : r)),
                    );
                  }}
                />
              </div>
            ))}
          </div>

          <button
            type="button"
            className="primary"
            disabled={Boolean(busyMsg) || episodeRowsDraft.length === 0}
            onClick={async () => {
              setBusyMsg('正在写入本期分镜文案并重算流水线…');
              setErrorMsg('');
              try {
                const plan = await context.run('flowTemplatePlan', {
                  action: {
                    op: 'fillEpisode',
                    flowPath: outline.flowPath,
                    episodeValues: {
                      [primaryScriptInput.key]: episodeRowsDraft,
                    },
                  },
                  inline: true,
                });
                await context.run('projectApply', plan.apply);
                onReloadOutline();
              } catch (e) {
                setErrorMsg((e as Error).message);
              } finally {
                setBusyMsg('');
              }
            }}
          >
            ✓ 一键应用本期内容（保留全部锁死风格与包装）
          </button>
        </div>
      )}

      {inspectorTab === 'variables' && (
        <div className="flow-capsule-editor">
          <p className="flow-hint">
            在任意胶囊字段中写入 <code>$var.变量名</code> 或 <code>{'${var.变量名}'}</code>{' '}
            即可实现全片主题色、讲者名、BPM 等统一联动更新。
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
            全局背景音乐床会自动铺满整条场景流时长，并在有人声/TTS 的镜头区间自动启用侧链压限闪避。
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
