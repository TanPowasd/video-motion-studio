import React, { useEffect, useMemo, useState } from 'react';
import type { Snapshot } from '../../core/model.js';
import {
  blueprintCommentTones,
  blueprintVariableTypes,
  defaultPinValue,
  resolveBlueprintNodePins,
  type BlueprintComment,
  type BlueprintDocument,
  type BlueprintGraph,
  type BlueprintNode,
  type BlueprintVariable,
  type BlueprintVariableType,
} from '../../core/blueprint/index.js';
import { Icon } from '../Icons.js';
import { commentToneVar, pinTypeLabel } from './ui-model.js';

export type QuickSpliceKind =
  | 'ai.requirement'
  | 'motion.applyPreset'
  | 'motion.cameraMove'
  | 'fx.visualFilter'
  | 'timeline.splitSegment';

export interface BlueprintRightPaneProps {
  snapshot: Snapshot;
  activeFile: string;
  doc: BlueprintDocument;
  activeGraph: BlueprintGraph;
  resolveExternal: (path: string) => BlueprintDocument | undefined;
  selectedNode?: BlueprintNode;
  selectedComment?: BlueprintComment;
  selectedVariable?: BlueprintVariable;
  allBlueprints: Array<{ file: string; name: string }>;
  busy: boolean;
  onUpdateBlueprintMeta: (
    patch: Partial<
      Pick<
        BlueprintDocument,
        'name' | 'description' | 'parentBlueprint' | 'targetSequenceId' | 'lockedAssetIds'
      >
    >,
  ) => void;
  onMutateGraph: (mutator: (graph: BlueprintGraph) => BlueprintGraph) => void;
  onQuickSpliceAfter: (afterNodeId: string, kind: QuickSpliceKind) => void;
  onAiTaskAction: (
    action: 'dispatch' | 'complete' | 'reset',
    nodeId: string,
    payload?: { boundSceneId?: string; boundComponentPath?: string; summary?: string },
  ) => void;
  onUpsertVariable: (prevName: string, nextVar: BlueprintVariable) => void;
  onRemoveVariable: (varName: string) => void;
}

export function BlueprintRightPane({
  snapshot,
  activeFile,
  doc,
  activeGraph,
  resolveExternal,
  selectedNode,
  selectedComment,
  selectedVariable,
  allBlueprints,
  busy,
  onUpdateBlueprintMeta,
  onMutateGraph,
  onQuickSpliceAfter,
  onAiTaskAction,
  onUpsertVariable,
  onRemoveVariable,
}: BlueprintRightPaneProps) {
  const fps = snapshot.project.fps.num / snapshot.project.fps.den;

  const activeSequence = useMemo(
    () =>
      snapshot.sequences.find(
        (s) => s.id === (doc.targetSequenceId ?? snapshot.project.activeSequence),
      ) ?? snapshot.sequences[0],
    [snapshot.sequences, snapshot.project.activeSequence, doc.targetSequenceId],
  );

  const previewDuration = Math.max(1, activeSequence?.duration ?? 150);
  const [previewFrame, setPreviewFrame] = useState(15);
  const [playing, setPlaying] = useState(false);

  useEffect(() => {
    if (previewFrame >= previewDuration) setPreviewFrame(0);
  }, [previewDuration, previewFrame]);

  useEffect(() => {
    if (!playing) return;
    const intervalMs = Math.max(33, Math.round(1000 / Math.min(24, fps)));
    const step = Math.max(1, Math.round(fps / Math.min(24, fps)));
    const timer = setInterval(() => {
      setPreviewFrame((f) => (f + step >= previewDuration ? 0 : f + step));
    }, intervalMs);
    return () => clearInterval(timer);
  }, [playing, fps, previewDuration]);

  const frameUrl = `/api/frame?frame=${previewFrame}&width=480&height=270&rev=${encodeURIComponent(snapshot.revision)}`;

  const resolvedNode = useMemo(
    () =>
      selectedNode
        ? resolveBlueprintNodePins(selectedNode, doc, activeGraph, resolveExternal)
        : undefined,
    [selectedNode, doc, activeGraph, resolveExternal],
  );

  const canSpliceAfter = useMemo(() => {
    if (!resolvedNode || !selectedNode) return false;
    return (
      resolvedNode.outputs.some((p) => p.type === 'clip') ||
      resolvedNode.outputs.some((p) => p.type === 'exec')
    );
  }, [resolvedNode, selectedNode]);

  const tsxFiles = useMemo(
    () =>
      Object.keys(snapshot.files)
        .filter(
          (f) =>
            f.startsWith('components/') &&
            (f.endsWith('.tsx') || f.endsWith('.ts')) &&
            !f.includes('/transitions/'),
        )
        .sort(),
    [snapshot.files],
  );

  const [aiBindScene, setAiBindScene] = useState('');
  const [aiBindComp, setAiBindComp] = useState('');
  const [aiSummary, setAiSummary] = useState('');

  useEffect(() => {
    if (selectedNode?.type === 'ai.requirement') {
      setAiBindScene(selectedNode.aiTask?.boundSceneId ?? '');
      setAiBindComp(selectedNode.aiTask?.boundComponentPath ?? '');
      setAiSummary(selectedNode.aiTask?.summary ?? '');
    }
  }, [selectedNode?.id, selectedNode?.aiTask?.boundSceneId, selectedNode?.aiTask?.boundComponentPath]);

  return (
    <aside className="bp-right-pane" aria-label="实时视口与细节检查器">
      {/* Top: Live Preview Mini-Viewport */}
      <section className="bp-viewport-panel">
        <header className="bp-pane-titlebar">
          <strong>实时视口 (Viewport)</strong>
          <span className="bp-viewport-tag">序列 · {activeSequence?.name ?? '主序列'}</span>
        </header>

        <div className="bp-viewport-stage">
          <img className="bp-viewport-img" src={frameUrl} alt="时间线实时画面预览" />
        </div>

        <div className="bp-viewport-Scrub">
          <button
            type="button"
            className="bp-icon-btn"
            aria-label={playing ? '暂停预览' : '播放预览'}
            onClick={() => setPlaying((p) => !p)}
          >
            <Icon name={playing ? 'pause' : 'play'} size={13} />
          </button>
          <input
            type="range"
            min={0}
            max={Math.max(0, previewDuration - 1)}
            value={Math.min(previewFrame, Math.max(0, previewDuration - 1))}
            onChange={(e) => {
              setPlaying(false);
              setPreviewFrame(Number(e.target.value));
            }}
          />
          <span className="bp-timecode">
            F{previewFrame} · {(previewFrame / fps).toFixed(2)}s
          </span>
        </div>
      </section>

      {/* Bottom: Details Inspector */}
      <section className="bp-details-panel">
        <header className="bp-pane-titlebar">
          <strong>细节 (Details)</strong>
          <span className="bp-details-kind">
            {selectedNode
              ? '节点属性与串联'
              : selectedComment
                ? '注释框'
                : selectedVariable
                  ? '变量元数据'
                  : '时间线蓝图设置'}
          </span>
        </header>

        <div className="bp-details-body">
          {/* 1. Node Inspector */}
          {selectedNode && resolvedNode && (
            <div className="bp-form-stack">
              <div className="bp-field">
                <label>节点显示标题</label>
                <input
                  type="text"
                  value={selectedNode.title ?? ''}
                  placeholder={resolvedNode.title}
                  onChange={(e) => {
                    const val = e.target.value;
                    onMutateGraph((g) => ({
                      ...g,
                      nodes: g.nodes.map((n) =>
                        n.id === selectedNode.id ? { ...n, title: val || undefined } : n,
                      ),
                    }));
                  }}
                />
              </div>

              <div className="bp-meta-kv">
                <span>节点类型</span>
                <code>{selectedNode.type}</code>
              </div>

              {/* Quick Wire-Splice Bar */}
              {canSpliceAfter && (
                <div className="bp-form-group">
                  <div className="bp-group-title">在此节点后串入 (自动重连执行线与片段线)</div>
                  <div className="bp-splice-grid">
                    <button
                      type="button"
                      className="bp-splice-btn ai"
                      onClick={() => onQuickSpliceAfter(selectedNode.id, 'ai.requirement')}
                    >
                      + AI 要求节点
                    </button>
                    <button
                      type="button"
                      className="bp-splice-btn"
                      onClick={() => onQuickSpliceAfter(selectedNode.id, 'motion.applyPreset')}
                    >
                      + 动效预设
                    </button>
                    <button
                      type="button"
                      className="bp-splice-btn"
                      onClick={() => onQuickSpliceAfter(selectedNode.id, 'motion.cameraMove')}
                    >
                      + 镜头推拉
                    </button>
                    <button
                      type="button"
                      className="bp-splice-btn"
                      onClick={() => onQuickSpliceAfter(selectedNode.id, 'fx.visualFilter')}
                    >
                      + 视觉滤镜
                    </button>
                    <button
                      type="button"
                      className="bp-splice-btn"
                      onClick={() => onQuickSpliceAfter(selectedNode.id, 'timeline.splitSegment')}
                    >
                      + 一拆二拆分
                    </button>
                  </div>
                </div>
              )}

              {/* MCP External AI Requirement Workflow Inspector */}
              {selectedNode.type === 'ai.requirement' && (
                <div className="bp-form-group bp-ai-inspector-box">
                  <div className="bp-group-title-row">
                    <span>MCP 外部 AI 任务协作</span>
                    <span className={`bp-ai-chip ${selectedNode.aiTask?.status ?? 'pending'}`}>
                      {selectedNode.aiTask?.status ?? 'pending'}
                    </span>
                  </div>

                  {selectedNode.aiTask?.inboxRequestId && (
                    <div className="bp-meta-kv">
                      <span>收件箱请求 ID</span>
                      <code>{selectedNode.aiTask.inboxRequestId}</code>
                    </div>
                  )}

                  <p className="bp-ai-note">
                    Vmotion 不内置或调用任何生成模型。点击下方按钮将自动打包上游镜头/拆分范围与公开变量写入{' '}
                    <code>.vmotion/requests/</code> 供 MCP 连接的外部 AI 读取实现。
                  </p>

                  <div className="bp-inline-action-row">
                    <button
                      type="button"
                      className="bp-btn bp-btn-primary"
                      disabled={busy}
                      onClick={() => onAiTaskAction('dispatch', selectedNode.id)}
                    >
                      <Icon name="sparkles" size={13} />
                      <span>派发给 MCP 收件箱</span>
                    </button>
                    {selectedNode.aiTask?.status && selectedNode.aiTask.status !== 'pending' && (
                      <button
                        type="button"
                        className="bp-btn"
                        disabled={busy}
                        onClick={() => onAiTaskAction('reset', selectedNode.id)}
                      >
                        重置待办
                      </button>
                    )}
                  </div>

                  <div className="bp-field">
                    <label>绑定已完成场景 (boundSceneId)</label>
                    <select value={aiBindScene} onChange={(e) => setAiBindScene(e.target.value)}>
                      <option value="">（未绑定独立场景 · 沿用上游片段）</option>
                      {snapshot.scenes
                        .filter((s) => !s.still)
                        .map((s) => (
                          <option key={s.id} value={s.id}>
                            {s.name} ({s.id})
                          </option>
                        ))}
                    </select>
                  </div>

                  <div className="bp-field">
                    <label>或绑定 TSX 动效组件 (boundComponentPath)</label>
                    <select value={aiBindComp} onChange={(e) => setAiBindComp(e.target.value)}>
                      <option value="">（未绑定叠加组件）</option>
                      {tsxFiles.map((f) => (
                        <option key={f} value={f}>
                          {f}
                        </option>
                      ))}
                    </select>
                  </div>

                  <div className="bp-field">
                    <label>完成摘要 (Summary)</label>
                    <input
                      type="text"
                      value={aiSummary}
                      placeholder="例如：已完成科技感数据框 TSX 组件与弹性入场"
                      onChange={(e) => setAiSummary(e.target.value)}
                    />
                  </div>

                  <button
                    type="button"
                    className="bp-btn"
                    disabled={busy}
                    onClick={() =>
                      onAiTaskAction('complete', selectedNode.id, {
                        boundSceneId: aiBindScene,
                        boundComponentPath: aiBindComp,
                        summary: aiSummary,
                      })
                    }
                  >
                    保存绑定并标为已完成
                  </button>
                </div>
              )}

              {/* Pin Default Values */}
              {resolvedNode.inputs.filter((p) => p.type !== 'exec' && p.type !== 'clip').length >
                0 && (
                <div className="bp-form-group">
                  <div className="bp-group-title">输入引脚默认值 (Pin Defaults)</div>
                  {resolvedNode.inputs
                    .filter((p) => p.type !== 'exec' && p.type !== 'clip')
                    .map((pin) => {
                      const val =
                        selectedNode.pinDefaults[pin.name] !== undefined
                          ? selectedNode.pinDefaults[pin.name]
                          : pin.defaultValue !== undefined
                            ? pin.defaultValue
                            : defaultPinValue(pin.type, pin.isArray);
                      return (
                        <div key={pin.name} className="bp-field">
                          <label>
                            {pin.label || pin.name}
                            <small>{pinTypeLabel(pin.type, pin.isArray)}</small>
                          </label>
                          {pin.options?.length ? (
                            <select
                              value={String(val ?? pin.options[0])}
                              onChange={(e) =>
                                onMutateGraph((g) => ({
                                  ...g,
                                  nodes: g.nodes.map((n) =>
                                    n.id === selectedNode.id
                                      ? { ...n, pinDefaults: { ...n.pinDefaults, [pin.name]: e.target.value } }
                                      : n,
                                  ),
                                }))
                              }
                            >
                              {pin.options.map((opt) => (
                                <option key={opt} value={opt}>
                                  {opt}
                                </option>
                              ))}
                            </select>
                          ) : pin.type === 'scene' ? (
                            <select
                              value={String(val ?? '')}
                              onChange={(e) =>
                                onMutateGraph((g) => ({
                                  ...g,
                                  nodes: g.nodes.map((n) =>
                                    n.id === selectedNode.id
                                      ? { ...n, pinDefaults: { ...n.pinDefaults, [pin.name]: e.target.value } }
                                      : n,
                                  ),
                                }))
                              }
                            >
                              <option value="">（自动选择）</option>
                              {snapshot.scenes
                                .filter((s) => !s.still)
                                .map((s) => (
                                  <option key={s.id} value={s.id}>
                                    {s.name} ({s.id})
                                  </option>
                                ))}
                            </select>
                          ) : pin.type === 'asset' ? (
                            <select
                              value={String(val ?? '')}
                              onChange={(e) =>
                                onMutateGraph((g) => ({
                                  ...g,
                                  nodes: g.nodes.map((n) =>
                                    n.id === selectedNode.id
                                      ? { ...n, pinDefaults: { ...n.pinDefaults, [pin.name]: e.target.value } }
                                      : n,
                                  ),
                                }))
                              }
                            >
                              <option value="">（无素材）</option>
                              {snapshot.project.assets.map((a) => (
                                <option key={a.id} value={a.id}>
                                  {a.name} ({a.type})
                                </option>
                              ))}
                            </select>
                          ) : pin.multiline || pin.type === 'struct' || pin.isArray ? (
                            <textarea
                              rows={pin.multiline ? 4 : 2}
                              value={
                                typeof val === 'string'
                                  ? val
                                  : JSON.stringify(val ?? (pin.isArray ? [] : {}), null, 2)
                              }
                              onChange={(e) => {
                                const text = e.target.value;
                                let parsed: unknown = text;
                                if (pin.type === 'struct' || pin.isArray) {
                                  try {
                                    parsed = JSON.parse(text);
                                  } catch {
                                    return;
                                  }
                                }
                                onMutateGraph((g) => ({
                                  ...g,
                                  nodes: g.nodes.map((n) =>
                                    n.id === selectedNode.id
                                      ? { ...n, pinDefaults: { ...n.pinDefaults, [pin.name]: parsed } }
                                      : n,
                                  ),
                                }));
                              }}
                            />
                          ) : pin.type === 'boolean' ? (
                            <input
                              type="checkbox"
                              checked={Boolean(val)}
                              onChange={(e) =>
                                onMutateGraph((g) => ({
                                  ...g,
                                  nodes: g.nodes.map((n) =>
                                    n.id === selectedNode.id
                                      ? { ...n, pinDefaults: { ...n.pinDefaults, [pin.name]: e.target.checked } }
                                      : n,
                                  ),
                                }))
                              }
                            />
                          ) : pin.type === 'int' || pin.type === 'float' ? (
                            <input
                              type="number"
                              step={pin.step ?? (pin.type === 'int' ? 1 : 0.1)}
                              value={Number.isFinite(Number(val)) ? Number(val) : 0}
                              onChange={(e) => {
                                const num = Number(e.target.value);
                                onMutateGraph((g) => ({
                                  ...g,
                                  nodes: g.nodes.map((n) =>
                                    n.id === selectedNode.id
                                      ? {
                                          ...n,
                                          pinDefaults: {
                                            ...n.pinDefaults,
                                            [pin.name]: Number.isFinite(num) ? num : 0,
                                          },
                                        }
                                      : n,
                                  ),
                                }));
                              }}
                            />
                          ) : (
                            <input
                              type="text"
                              value={String(val ?? '')}
                              onChange={(e) =>
                                onMutateGraph((g) => ({
                                  ...g,
                                  nodes: g.nodes.map((n) =>
                                    n.id === selectedNode.id
                                      ? { ...n, pinDefaults: { ...n.pinDefaults, [pin.name]: e.target.value } }
                                      : n,
                                  ),
                                }))
                              }
                            />
                          )}
                        </div>
                      );
                    })}
                </div>
              )}
            </div>
          )}

          {/* 2. Comment Box Inspector */}
          {!selectedNode && selectedComment && (
            <div className="bp-form-stack">
              <div className="bp-field">
                <label>注释标题</label>
                <input
                  type="text"
                  value={selectedComment.title}
                  onChange={(e) => {
                    const title = e.target.value;
                    onMutateGraph((g) => ({
                      ...g,
                      comments: g.comments.map((c) =>
                        c.id === selectedComment.id ? { ...c, title } : c,
                      ),
                    }));
                  }}
                />
              </div>

              <div className="bp-field">
                <label>注释框色调</label>
                <div className="bp-swatch-row">
                  {blueprintCommentTones.map((tone) => (
                    <button
                      key={tone}
                      type="button"
                      className={`bp-swatch ${selectedComment.tone === tone ? 'active' : ''}`}
                      style={{ background: commentToneVar(tone) }}
                      onClick={() =>
                        onMutateGraph((g) => ({
                          ...g,
                          comments: g.comments.map((c) =>
                            c.id === selectedComment.id ? { ...c, tone } : c,
                          ),
                        }))
                      }
                    />
                  ))}
                </div>
              </div>

              <div className="bp-grid-2">
                <div className="bp-field">
                  <label>宽度</label>
                  <input
                    type="number"
                    min={160}
                    step={16}
                    value={selectedComment.width}
                    onChange={(e) => {
                      const width = Math.max(160, Number(e.target.value) || 320);
                      onMutateGraph((g) => ({
                        ...g,
                        comments: g.comments.map((c) =>
                          c.id === selectedComment.id ? { ...c, width } : c,
                        ),
                      }));
                    }}
                  />
                </div>
                <div className="bp-field">
                  <label>高度</label>
                  <input
                    type="number"
                    min={100}
                    step={16}
                    value={selectedComment.height}
                    onChange={(e) => {
                      const height = Math.max(100, Number(e.target.value) || 220);
                      onMutateGraph((g) => ({
                        ...g,
                        comments: g.comments.map((c) =>
                          c.id === selectedComment.id ? { ...c, height } : c,
                        ),
                      }));
                    }}
                  />
                </div>
              </div>
            </div>
          )}

          {/* 3. Variable Inspector */}
          {!selectedNode && !selectedComment && selectedVariable && (
            <div className="bp-form-stack">
              <div className="bp-field">
                <label>显示名称 (Label)</label>
                <input
                  type="text"
                  value={selectedVariable.label ?? ''}
                  placeholder={selectedVariable.name}
                  onChange={(e) =>
                    onUpsertVariable(selectedVariable.name, {
                      ...selectedVariable,
                      label: e.target.value || undefined,
                    })
                  }
                />
              </div>

              <div className="bp-field">
                <label>数据类型 (Pin Type)</label>
                <select
                  value={selectedVariable.type}
                  onChange={(e) =>
                    onUpsertVariable(selectedVariable.name, {
                      ...selectedVariable,
                      type: e.target.value as BlueprintVariableType,
                    })
                  }
                >
                  {blueprintVariableTypes.map((t) => (
                    <option key={t} value={t}>
                      {pinTypeLabel(t)}
                    </option>
                  ))}
                </select>
              </div>

              <label className="bp-check-row">
                <input
                  type="checkbox"
                  checked={selectedVariable.isArray}
                  onChange={(e) =>
                    onUpsertVariable(selectedVariable.name, {
                      ...selectedVariable,
                      isArray: e.target.checked,
                      defaultValue: e.target.checked ? [] : selectedVariable.defaultValue,
                    })
                  }
                />
                <span>数组容器 (Array 3×3)</span>
              </label>

              <label className="bp-check-row">
                <input
                  type="checkbox"
                  checked={selectedVariable.instanceEditable}
                  onChange={(e) =>
                    onUpsertVariable(selectedVariable.name, {
                      ...selectedVariable,
                      instanceEditable: e.target.checked,
                    })
                  }
                />
                <span>公开到实例填参页与 MCP AI 上下文（眼睛图标开启）</span>
              </label>

              <div className="bp-field">
                <label>分组名称 (Category Group)</label>
                <input
                  type="text"
                  value={selectedVariable.category ?? ''}
                  placeholder="例如：本期文案 / 动效与节奏"
                  onChange={(e) =>
                    onUpsertVariable(selectedVariable.name, {
                      ...selectedVariable,
                      category: e.target.value || undefined,
                    })
                  }
                />
              </div>

              <div className="bp-field">
                <label>母版默认值</label>
                <textarea
                  rows={3}
                  value={
                    typeof selectedVariable.defaultValue === 'string'
                      ? selectedVariable.defaultValue
                      : JSON.stringify(selectedVariable.defaultValue ?? '', null, 2)
                  }
                  onChange={(e) => {
                    const txt = e.target.value;
                    let val: unknown = txt;
                    if (selectedVariable.type === 'int') val = parseInt(txt, 10) || 0;
                    else if (selectedVariable.type === 'float') val = parseFloat(txt) || 0;
                    else if (selectedVariable.type === 'boolean') val = txt === 'true';
                    else if (selectedVariable.isArray || selectedVariable.type === 'struct') {
                      try {
                        val = JSON.parse(txt);
                      } catch {
                        return;
                      }
                    }
                    onUpsertVariable(selectedVariable.name, {
                      ...selectedVariable,
                      defaultValue: val,
                    });
                  }}
                />
              </div>

              <button
                type="button"
                className="bp-btn bp-btn-danger"
                onClick={() => onRemoveVariable(selectedVariable.name)}
              >
                删除此变量
              </button>
            </div>
          )}

          {/* 4. Blueprint Class Defaults */}
          {!selectedNode && !selectedComment && !selectedVariable && (
            <div className="bp-form-stack">
              <div className="bp-field">
                <label>蓝图名称</label>
                <input
                  type="text"
                  value={doc.name}
                  onChange={(e) => onUpdateBlueprintMeta({ name: e.target.value || doc.name })}
                />
              </div>

              <div className="bp-field">
                <label>绑定目标时间线序列 (Target Sequence)</label>
                <select
                  value={doc.targetSequenceId ?? ''}
                  onChange={(e) =>
                    onUpdateBlueprintMeta({ targetSequenceId: e.target.value || undefined })
                  }
                >
                  <option value="">（同步至工程当前活跃序列）</option>
                  {snapshot.sequences.map((seq) => (
                    <option key={seq.id} value={seq.id}>
                      {seq.name} ({seq.id})
                    </option>
                  ))}
                </select>
              </div>

              <div className="bp-field">
                <label>蓝图说明</label>
                <textarea
                  rows={2}
                  value={doc.description ?? ''}
                  placeholder="描述此时间线蓝图的段落拆分逻辑、动效规范与 AI 协作要求…"
                  onChange={(e) =>
                    onUpdateBlueprintMeta({ description: e.target.value || undefined })
                  }
                />
              </div>

              <div className="bp-field">
                <label>继承父蓝图 (Parent Blueprint)</label>
                <select
                  value={doc.parentBlueprint ?? ''}
                  onChange={(e) =>
                    onUpdateBlueprintMeta({ parentBlueprint: e.target.value || undefined })
                  }
                >
                  <option value="">（无父蓝图 · 独立母版）</option>
                  {allBlueprints
                    .filter((b) => b.file !== activeFile)
                    .map((b) => (
                      <option key={b.file} value={b.file}>
                        {b.name} ({b.file.split('/').at(-1)})
                      </option>
                    ))}
                </select>
              </div>

              <div className="bp-form-group">
                <div className="bp-group-title">随 .vmbp 母版打包的固定品牌素材</div>
                {snapshot.project.assets.length === 0 ? (
                  <div className="bp-empty-note">当前工程暂无导入的固定素材</div>
                ) : (
                  <div className="bp-asset-checklist">
                    {snapshot.project.assets.slice(0, 12).map((asset) => {
                      const locked = doc.lockedAssetIds.includes(asset.id);
                      return (
                        <label key={asset.id} className="bp-check-row">
                          <input
                            type="checkbox"
                            checked={locked}
                            onChange={(e) => {
                              const next = e.target.checked
                                ? [...new Set([...doc.lockedAssetIds, asset.id])]
                                : doc.lockedAssetIds.filter((id) => id !== asset.id);
                              onUpdateBlueprintMeta({ lockedAssetIds: next });
                            }}
                          />
                          <span>
                            {asset.name} <small>({asset.type})</small>
                          </span>
                        </label>
                      );
                    })}
                  </div>
                )}
              </div>
            </div>
          )}
        </div>
      </section>
    </aside>
  );
}
