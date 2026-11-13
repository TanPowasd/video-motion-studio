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

export interface LocalProviderSummary {
  id: string;
  name: string;
  kind: 'http' | 'workflow' | 'mcp-agent';
  baseUrl?: string;
}

export interface BlueprintRightPaneProps {
  snapshot: Snapshot;
  activeFile: string;
  doc: BlueprintDocument;
  activeGraph: BlueprintGraph;
  resolveExternal: (path: string) => BlueprintDocument | undefined;
  selectedNode?: BlueprintNode;
  selectedComment?: BlueprintComment;
  selectedVariable?: BlueprintVariable;
  providers: LocalProviderSummary[];
  allFilmBlueprints: Array<{ file: string; name: string }>;
  onUpdateBlueprintMeta: (patch: Partial<Pick<BlueprintDocument, 'name' | 'description' | 'parentBlueprint' | 'lockedAssetIds'>>) => void;
  onMutateGraph: (mutator: (graph: BlueprintGraph) => BlueprintGraph) => void;
  onUpsertVariable: (prevName: string, nextVar: BlueprintVariable) => void;
  onRemoveVariable: (varName: string) => void;
  onMountComponentPreview: () => void;
  onOpenProvidersModal: () => void;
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
  providers,
  allFilmBlueprints,
  onUpdateBlueprintMeta,
  onMutateGraph,
  onUpsertVariable,
  onRemoveVariable,
  onMountComponentPreview,
  onOpenProvidersModal,
}: BlueprintRightPaneProps) {
  const fps = snapshot.project.fps.num / snapshot.project.fps.den;

  // Locate preview target: for Component Blueprint, find scene containing a layer referencing activeFile
  const componentScene = useMemo(() => {
    if (doc.scope !== 'component') return undefined;
    return snapshot.scenes.find((s) =>
      s.nodes.some((n) => n.type === 'component' && n.component === activeFile),
    );
  }, [doc.scope, snapshot.scenes, activeFile]);

  const activeSequence = useMemo(
    () =>
      snapshot.sequences.find((s) => s.id === (doc.targetSequenceId ?? snapshot.project.activeSequence)) ??
      snapshot.sequences[0],
    [snapshot.sequences, snapshot.project.activeSequence, doc.targetSequenceId],
  );

  const previewDuration = Math.max(
    1,
    doc.scope === 'component'
      ? componentScene?.duration ?? 150
      : activeSequence?.duration ?? 150,
  );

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

  const canRenderViewport = doc.scope === 'film' || Boolean(componentScene);
  const frameUrl = canRenderViewport
    ? `/api/frame?frame=${previewFrame}&width=480&height=270${
        doc.scope === 'component' && componentScene
          ? `&scene=${encodeURIComponent(componentScene.id)}`
          : ''
      }&rev=${encodeURIComponent(snapshot.revision)}`
    : '';

  const resolvedNode = useMemo(
    () =>
      selectedNode
        ? resolveBlueprintNodePins(selectedNode, doc, activeGraph, resolveExternal)
        : undefined,
    [selectedNode, doc, activeGraph, resolveExternal],
  );

  const [workflowDraft, setWorkflowDraft] = useState('');
  useEffect(() => {
    if (selectedNode?.backend?.workflowTemplate) {
      setWorkflowDraft(JSON.stringify(selectedNode.backend.workflowTemplate, null, 2));
    } else {
      setWorkflowDraft('{\n  "prompt": ""\n}');
    }
  }, [selectedNode?.id]);

  return (
    <aside className="bp-right-pane" aria-label="实时视口与细节检查器">
      {/* Top: Live Preview Mini-Viewport */}
      <section className="bp-viewport-panel">
        <header className="bp-pane-titlebar">
          <strong>实时视口 (Viewport)</strong>
          <span className="bp-viewport-tag">
            {doc.scope === 'component'
              ? componentScene
                ? `场景 · ${componentScene.name}`
                : '未挂载预览层'
              : `序列 · ${activeSequence?.name ?? '主序列'}`}
          </span>
        </header>

        <div className="bp-viewport-stage">
          {canRenderViewport ? (
            <img
              className="bp-viewport-img"
              src={frameUrl}
              alt="蓝图实时画面预览"
            />
          ) : (
            <div className="bp-viewport-empty">
              <p>将此动态组件蓝图实例化到场景即可实时拖动帧检查动画</p>
              <button type="button" className="bp-btn bp-btn-primary" onClick={onMountComponentPreview}>
                + 挂载到预览场景
              </button>
            </div>
          )}
        </div>

        <div className="bp-viewport-Scrub">
          <button
            type="button"
            className="bp-icon-btn"
            disabled={!canRenderViewport}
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
            disabled={!canRenderViewport}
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
              ? '节点属性'
              : selectedComment
                ? '注释框'
                : selectedVariable
                  ? '变量元数据'
                  : '蓝图类默认设置'}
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

              {/* Pin Default Values */}
              {resolvedNode.inputs.filter((p) => p.type !== 'exec').length > 0 && (
                <div className="bp-form-group">
                  <div className="bp-group-title">输入引脚默认值 (Pin Defaults)</div>
                  {resolvedNode.inputs
                    .filter((p) => p.type !== 'exec')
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
                          {pin.multiline || pin.type === 'struct' || pin.isArray ? (
                            <textarea
                              rows={pin.multiline ? 3 : 2}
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
                              value={Number(val) || 0}
                              onChange={(e) => {
                                const num = Number(e.target.value);
                                onMutateGraph((g) => ({
                                  ...g,
                                  nodes: g.nodes.map((n) =>
                                    n.id === selectedNode.id
                                      ? { ...n, pinDefaults: { ...n.pinDefaults, [pin.name]: Number.isFinite(num) ? num : 0 } }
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

              {/* Generative / HTTP Node Dual-Backend Inspector */}
              {(selectedNode.type.startsWith('gen.') || selectedNode.type === 'net.httpJson') && (
                <div className="bp-form-group">
                  <div className="bp-group-title-row">
                    <span>执行后端与缓存策略</span>
                    <button type="button" className="bp-link-btn" onClick={onOpenProvidersModal}>
                      管理本地端点
                    </button>
                  </div>

                  <div className="bp-field">
                    <label>后端执行模式</label>
                    <select
                      value={selectedNode.backend?.mode ?? 'auto'}
                      onChange={(e) => {
                        const mode = e.target.value as NonNullable<BlueprintNode['backend']>['mode'];
                        onMutateGraph((g) => ({
                          ...g,
                          nodes: g.nodes.map((n) =>
                            n.id === selectedNode.id
                              ? {
                                  ...n,
                                  backend: {
                                    cachePolicy: 'content-hash',
                                    ...(n.backend ?? {}),
                                    mode,
                                  },
                                }
                              : n,
                          ),
                        }));
                      }}
                    >
                      <option value="auto">自动（优先本地端点，离线程序化保底）</option>
                      <option value="local-http">本地 / 局域网标准 HTTP 接口</option>
                      <option value="workflow-json">导入 API 工作流 JSON 模板 + 引脚映射</option>
                      <option value="mcp-agent">外部 MCP Agent 托管执行</option>
                      <option value="mock-placeholder">纯离线程序化快速打样</option>
                    </select>
                  </div>

                  <div className="bp-field">
                    <label>本地私有端点 (.vmotion/providers.local.json)</label>
                    <select
                      value={selectedNode.backend?.providerId ?? ''}
                      onChange={(e) => {
                        const providerId = e.target.value || undefined;
                        onMutateGraph((g) => ({
                          ...g,
                          nodes: g.nodes.map((n) =>
                            n.id === selectedNode.id
                              ? {
                                  ...n,
                                  backend: {
                                    mode: n.backend?.mode ?? 'auto',
                                    cachePolicy: n.backend?.cachePolicy ?? 'content-hash',
                                    ...n.backend,
                                    providerId,
                                  },
                                }
                              : n,
                          ),
                        }));
                      }}
                    >
                      <option value="">（自动匹配默认端点）</option>
                      {providers.map((p) => (
                        <option key={p.id} value={p.id}>
                          {p.name} ({p.kind})
                        </option>
                      ))}
                    </select>
                  </div>

                  <div className="bp-field">
                    <label>缓存策略</label>
                    <select
                      value={selectedNode.backend?.cachePolicy ?? 'content-hash'}
                      onChange={(e) => {
                        const cachePolicy = e.target.value as 'content-hash' | 'bypass';
                        onMutateGraph((g) => ({
                          ...g,
                          nodes: g.nodes.map((n) =>
                            n.id === selectedNode.id
                              ? {
                                  ...n,
                                  backend: {
                                    mode: n.backend?.mode ?? 'auto',
                                    ...n.backend,
                                    cachePolicy,
                                  },
                                }
                              : n,
                          ),
                        }));
                      }}
                    >
                      <option value="content-hash">SHA-256 内容哈希缓存（未改引脚秒级复用）</option>
                      <option value="bypass">每次强制重新请求</option>
                    </select>
                  </div>

                  {selectedNode.backend?.mode === 'workflow-json' && (
                    <>
                      <div className="bp-field">
                        <label>自定义 API 工作流 JSON 模板</label>
                        <textarea
                          rows={5}
                          className="bp-code-area"
                          value={workflowDraft}
                          onChange={(e) => {
                            const txt = e.target.value;
                            setWorkflowDraft(txt);
                            try {
                              const parsed = JSON.parse(txt);
                              if (parsed && typeof parsed === 'object' && !Array.isArray(parsed)) {
                                onMutateGraph((g) => ({
                                  ...g,
                                  nodes: g.nodes.map((n) =>
                                    n.id === selectedNode.id
                                      ? {
                                          ...n,
                                          backend: {
                                            mode: 'workflow-json',
                                            cachePolicy: n.backend?.cachePolicy ?? 'content-hash',
                                            ...n.backend,
                                            workflowTemplate: parsed,
                                          },
                                        }
                                      : n,
                                  ),
                                }));
                              }
                            } catch {}
                          }}
                        />
                      </div>

                      <div className="bp-field">
                        <label>引脚 → JSON Pointer 注入映射 (pinBindings)</label>
                        {resolvedNode.inputs
                          .filter((p) => p.type !== 'exec')
                          .map((p) => (
                            <div key={p.name} className="bp-pointer-row">
                              <span>{p.name}</span>
                              <input
                                type="text"
                                placeholder={`例如 /6/inputs/${p.name}`}
                                value={selectedNode.backend?.pinBindings?.[p.name] ?? ''}
                                onChange={(e) => {
                                  const ptr = e.target.value.trim();
                                  onMutateGraph((g) => ({
                                    ...g,
                                    nodes: g.nodes.map((n) => {
                                      if (n.id !== selectedNode.id) return n;
                                      const nextBindings = { ...(n.backend?.pinBindings ?? {}) };
                                      if (ptr) nextBindings[p.name] = ptr;
                                      else delete nextBindings[p.name];
                                      return {
                                        ...n,
                                        backend: {
                                          mode: 'workflow-json',
                                          cachePolicy: n.backend?.cachePolicy ?? 'content-hash',
                                          ...n.backend,
                                          pinBindings: nextBindings,
                                        },
                                      };
                                    }),
                                  }));
                                }}
                              />
                            </div>
                          ))}
                      </div>
                    </>
                  )}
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
                <span>公开到实例填参页 / 组件属性面板（眼睛图标开启）</span>
              </label>

              <div className="bp-field">
                <label>分组名称 (Category Group)</label>
                <input
                  type="text"
                  value={selectedVariable.category ?? ''}
                  placeholder="例如：本期文案 / 视觉风格"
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
                <label>母版说明</label>
                <textarea
                  rows={2}
                  value={doc.description ?? ''}
                  placeholder="描述此蓝图的用途与系列节目规范…"
                  onChange={(e) => onUpdateBlueprintMeta({ description: e.target.value || undefined })}
                />
              </div>

              {doc.scope === 'film' && (
                <div className="bp-field">
                  <label>继承父蓝图 (Parent Blueprint)</label>
                  <select
                    value={doc.parentBlueprint ?? ''}
                    onChange={(e) =>
                      onUpdateBlueprintMeta({ parentBlueprint: e.target.value || undefined })
                    }
                  >
                    <option value="">（无父蓝图 · 独立母版）</option>
                    {allFilmBlueprints
                      .filter((b) => b.file !== activeFile)
                      .map((b) => (
                        <option key={b.file} value={b.file}>
                          {b.name} ({b.file.split('/').at(-1)})
                        </option>
                      ))}
                  </select>
                </div>
              )}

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
