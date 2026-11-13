import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type { Operation, Snapshot } from '../../core/model.js';
import {
  blueprintDocumentSchema,
  collapseNodesToMacro,
  compileBlueprint,
  createStarterTimelineBlueprint,
  isBlueprintPath,
  type BlueprintDocument,
  type BlueprintGraph,
  type BlueprintNode,
  type BlueprintVariable,
} from '../../core/blueprint/index.js';
import { Icon } from '../Icons.js';
import { BlueprintCanvas } from './BlueprintCanvas.js';
import {
  BlueprintInstanceSheet,
  BlueprintPackModal,
  type BlueprintRunSummary,
} from './BlueprintInstanceSheet.js';
import { BlueprintRightPane, type QuickSpliceKind } from './BlueprintRightPane.js';
import { MyBlueprintPane, type BlueprintFileEntry } from './MyBlueprintPane.js';
import { spliceNodeAfterInGraph } from './ui-model.js';
import './blueprint.css';

export interface BlueprintWorkspaceProps {
  snapshot: Snapshot;
  activeSceneId: string;
  saving: boolean;
  callRpc: (method: string, params?: unknown) => Promise<any>;
  transact: (operations: Operation[]) => Promise<unknown>;
  onJumpToEditMode: () => void;
  onError: (msg: string) => void;
}

export function BlueprintWorkspace({
  snapshot,
  saving,
  callRpc,
  transact,
  onJumpToEditMode,
  onError,
}: BlueprintWorkspaceProps) {
  // Parse all .bp.json documents from snapshot.files
  const entries: BlueprintFileEntry[] = useMemo(() => {
    const list: BlueprintFileEntry[] = [];
    for (const [file, text] of Object.entries(snapshot.files)) {
      if (!file.startsWith('components/') || !file.endsWith('.json')) continue;
      if (!isBlueprintPath(file) && !text.includes('"blueprint"')) continue;
      try {
        const raw = JSON.parse(text);
        if (raw?.kind !== 'blueprint') continue;
        list.push({ file, doc: blueprintDocumentSchema.parse(raw) });
      } catch {}
    }
    return list.sort((a, b) => a.file.localeCompare(b.file, 'en'));
  }, [snapshot.files]);

  const [activeFile, setActiveFile] = useState<string>('');
  const [activeGraphId, setActiveGraphId] = useState<string>('event-graph');
  const [viewTab, setViewTab] = useState<'graph' | 'sheet'>('graph');
  const [selectedNodeIds, setSelectedNodeIds] = useState<string[]>([]);
  const [selectedCommentId, setSelectedCommentId] = useState<string | undefined>();
  const [selectedVarName, setSelectedVarName] = useState<string | undefined>();
  const [fitTrigger, setFitTrigger] = useState(0);
  const [busy, setBusy] = useState(false);
  const [executedNodeIds, setExecutedNodeIds] = useState<Set<string>>(new Set());
  const [lastRun, setLastRun] = useState<BlueprintRunSummary | undefined>();
  const [statusNote, setStatusNote] = useState<string>('');
  const [packModalOpen, setPackModalOpen] = useState(false);
  const [templates, setTemplates] = useState<string[]>([]);

  // Local optimistic Blueprint document for smooth typing before debounced writeSource commit
  const [draftDoc, setDraftDoc] = useState<BlueprintDocument | undefined>();
  const debounceTimer = useRef<ReturnType<typeof setTimeout> | null>(null);

  useEffect(() => {
    if (entries.length === 0) {
      setActiveFile('');
      setDraftDoc(undefined);
      return;
    }
    if (!activeFile || !entries.some((e) => e.file === activeFile)) {
      const preferred = entries.find((e) => e.doc.scope === 'timeline') ?? entries[0];
      setActiveFile(preferred.file);
      setActiveGraphId(preferred.doc.graphs[0]?.id ?? 'event-graph');
      setSelectedNodeIds([]);
      setSelectedCommentId(undefined);
      setSelectedVarName(undefined);
    }
  }, [entries, activeFile]);

  const committedEntry = useMemo(
    () => entries.find((e) => e.file === activeFile),
    [entries, activeFile],
  );

  useEffect(() => {
    setDraftDoc(committedEntry?.doc);
  }, [committedEntry?.doc, activeFile]);

  const refreshMeta = useCallback(async () => {
    try {
      const res = await callRpc('blueprintInspect', {
        includeTemplates: true,
        limit: 1,
      });
      if (Array.isArray(res?.templates)) setTemplates(res.templates);
    } catch {}
  }, [callRpc]);

  useEffect(() => {
    void refreshMeta();
  }, [refreshMeta]);

  const doc = draftDoc ?? committedEntry?.doc;

  const resolveExternal = useCallback(
    (extPath: string) => entries.find((e) => e.file === extPath)?.doc,
    [entries],
  );

  const compileReport = useMemo(
    () => (doc ? compileBlueprint(doc, resolveExternal) : undefined),
    [doc, resolveExternal],
  );

  const commitDocument = useCallback(
    (nextDoc: BlueprintDocument, immediate = false) => {
      const validated = blueprintDocumentSchema.parse(nextDoc);
      setDraftDoc(validated);
      if (debounceTimer.current) clearTimeout(debounceTimer.current);
      const write = () => {
        if (!activeFile) return;
        void transact([
          {
            type: 'writeSource',
            path: activeFile,
            content: JSON.stringify(validated, null, 2) + '\n',
          },
        ]).catch((e) => onError((e as Error).message));
      };
      if (immediate) write();
      else debounceTimer.current = setTimeout(write, 180);
    },
    [activeFile, transact, onError],
  );

  const flushPendingDraft = useCallback(async () => {
    if (debounceTimer.current && doc && activeFile) {
      clearTimeout(debounceTimer.current);
      debounceTimer.current = null;
      await transact([
        {
          type: 'writeSource',
          path: activeFile,
          content: JSON.stringify(doc, null, 2) + '\n',
        },
      ]);
    }
  }, [doc, activeFile, transact]);

  const activeGraph: BlueprintGraph | undefined = useMemo(() => {
    if (!doc) return undefined;
    return doc.graphs.find((g) => g.id === activeGraphId) ?? doc.graphs[0];
  }, [doc, activeGraphId]);

  const mutateActiveGraph = useCallback(
    (mutator: (graph: BlueprintGraph) => BlueprintGraph, immediate = true) => {
      if (!doc || !activeGraph) return;
      const updatedGraph = mutator(structuredClone(activeGraph));
      const nextDoc: BlueprintDocument = {
        ...doc,
        graphs: doc.graphs.map((g) => (g.id === activeGraph.id ? updatedGraph : g)),
      };
      commitDocument(nextDoc, immediate);
    },
    [doc, activeGraph, commitDocument],
  );

  const handleCreateStarter = async () => {
    setBusy(true);
    try {
      const idx = entries.length + 1;
      const slug = `timeline-flow-${idx}`;
      const file = `components/blueprints/${slug}.bp.json`;
      const sceneIds = snapshot.scenes.filter((s) => !s.still).map((s) => s.id);
      const starter = createStarterTimelineBlueprint(
        slug,
        `时间线拆分与动效蓝图 ${idx}`,
        sceneIds,
      );
      await transact([
        {
          type: 'writeSource',
          path: file,
          content: JSON.stringify(starter, null, 2) + '\n',
        },
      ]);
      setActiveFile(file);
      setActiveGraphId(starter.graphs[0].id);
      setViewTab('graph');
      setFitTrigger((c) => c + 1);
      setStatusNote(`已创建示例蓝图：${starter.name}`);
    } catch (e) {
      onError((e as Error).message);
    } finally {
      setBusy(false);
    }
  };

  const handleDecomposeCurrentTimeline = async () => {
    setBusy(true);
    setStatusNote('正在拆解当前时间线轨道为蓝图连线节点…');
    try {
      const activeSeq =
        snapshot.sequences.find((s) => s.id === snapshot.project.activeSequence) ??
        snapshot.sequences[0];
      const idx = entries.length + 1;
      const slug = activeFile ? activeFile.split('/').at(-1)!.replace(/\.bp\.json$/i, '') : `decomposed-seq-${idx}`;
      const targetFile =
        entries.length === 0
          ? 'components/blueprints/timeline-decomposed.bp.json'
          : `components/blueprints/decomposed-${idx}.bp.json`;

      const planned = await callRpc('blueprintPlan', {
        file: targetFile,
        actions: [
          {
            type: 'decomposeTimeline',
            sequenceId: activeSeq?.id,
            id: slug,
            name: `${activeSeq?.name ?? '主序列'} · 拆解蓝图`,
          },
        ],
      });
      await callRpc('projectApply', planned.apply);
      setActiveFile(targetFile);
      setActiveGraphId('event-graph');
      setViewTab('graph');
      setFitTrigger((c) => c + 1);
      setStatusNote(`已将序列「${activeSeq?.name ?? '主序列'}」拆解为节点链，可在任意片段间串入 AI 要求或动效节点`);
    } catch (e) {
      onError((e as Error).message);
      setStatusNote('');
    } finally {
      setBusy(false);
    }
  };

  const handleRunTimelineBlueprint = async (overrides?: Record<string, unknown>) => {
    if (!doc || !activeFile || doc.scope !== 'timeline') return;
    setBusy(true);
    setStatusNote('正在执行 Event Build Timeline ▷ 并同步到时间线…');
    try {
      await flushPendingDraft();
      const res = await callRpc('blueprintRun', {
        file: activeFile,
        mode: 'apply',
        ...(overrides ? { instanceOverrides: overrides } : {}),
      });
      const bp = res?.blueprint;
      if (bp) {
        setExecutedNodeIds(new Set((activeGraph?.nodes ?? []).map((n) => n.id)));
        setLastRun({
          sequenceId: bp.sequenceId,
          durationFrames: bp.durationFrames,
          durationSec: bp.durationSec,
          placedClips: bp.placedClips ?? 0,
          transitionsCreated: bp.transitionsCreated ?? 0,
          createdScenes: bp.createdScenes ?? [],
          pendingAiCount: Array.isArray(bp.pendingAiTasks) ? bp.pendingAiTasks.length : 0,
        });
        setStatusNote(
          `已同步到时间线 · ${bp.placedClips} 段入轨 · ${bp.transitionsCreated ?? 0} 处转场 · ${bp.durationSec}s`,
        );
      }
    } catch (e) {
      onError((e as Error).message);
      setStatusNote('');
    } finally {
      setBusy(false);
    }
  };

  const handleAiTaskAction = useCallback(
    async (
      action: 'dispatch' | 'complete' | 'reset',
      nodeId?: string,
      payload?: { boundSceneId?: string; boundComponentPath?: string; summary?: string },
    ) => {
      if (!activeFile) return;
      setBusy(true);
      try {
        await flushPendingDraft();
        const res = await callRpc('blueprintAiTask', {
          file: activeFile,
          action,
          ...(nodeId ? { nodeId } : {}),
          ...(payload?.boundSceneId !== undefined ? { boundSceneId: payload.boundSceneId } : {}),
          ...(payload?.boundComponentPath !== undefined
            ? { boundComponentPath: payload.boundComponentPath }
            : {}),
          ...(payload?.summary !== undefined ? { summary: payload.summary } : {}),
        });
        const count = res?.updatedCount ?? 0;
        if (action === 'dispatch') {
          setStatusNote(
            count > 0
              ? `已将 ${count} 个 AI 要求节点连同上下游上下文派发至 .vmotion/requests/ 收件箱`
              : '当前没有待派发的 AI 要求节点',
          );
        } else if (action === 'complete') {
          setStatusNote('已保存外部 AI 产物绑定并标记要求节点为已完成');
        } else {
          setStatusNote('已将 AI 要求节点重置为待办状态');
        }
      } catch (e) {
        onError((e as Error).message);
      } finally {
        setBusy(false);
      }
    },
    [activeFile, callRpc, flushPendingDraft, onError],
  );

  const handleQuickSpliceAfter = useCallback(
    (afterNodeId: string, kind: QuickSpliceKind) => {
      if (!doc || !activeGraph) return;
      const newId = `nd-${crypto.randomUUID().slice(0, 8)}`;
      const node: BlueprintNode =
        kind === 'ai.requirement'
          ? {
              id: newId,
              type: 'ai.requirement',
              title: 'AI 要求节点 (MCP)',
              x: 0,
              y: 0,
              pinDefaults: {
                requirement: '在此段落上添加动态高亮标注与节奏卡点动效',
                deliverable: 'modify-scene',
                styleNotes: '保持当前工程字体与色调一致，随机跳转确定性',
                durationFrames: 90,
              },
              aiTask: { status: 'pending', deliverable: 'modify-scene' },
            }
          : kind === 'motion.applyPreset'
            ? {
                id: newId,
                type: 'motion.applyPreset',
                x: 0,
                y: 0,
                pinDefaults: { preset: 'pop', startOffset: 0, durationFrames: 24 },
              }
            : kind === 'motion.cameraMove'
              ? {
                  id: newId,
                  type: 'motion.cameraMove',
                  x: 0,
                  y: 0,
                  pinDefaults: { move: 'push-in', intensity: 0.14, durationFrames: 0 },
                }
              : kind === 'fx.visualFilter'
                ? {
                    id: newId,
                    type: 'fx.visualFilter',
                    x: 0,
                    y: 0,
                    pinDefaults: { effectType: 'glow', intensity: 1.1, radius: 24 },
                  }
                : {
                    id: newId,
                    type: 'timeline.splitSegment',
                    x: 0,
                    y: 0,
                    pinDefaults: { splitFrame: 45 },
                  };

      mutateActiveGraph((g) => spliceNodeAfterInGraph(doc, g, afterNodeId, node, resolveExternal), true);
      setSelectedNodeIds([newId]);
      setStatusNote(`已在节点后串入「${node.title ?? kind}」并自动重连执行线与片段线`);
    },
    [doc, activeGraph, mutateActiveGraph, resolveExternal],
  );

  const handleCollapseToMacro = () => {
    if (!doc || !activeGraph || selectedNodeIds.length === 0) return;
    try {
      const collapsed = collapseNodesToMacro(
        doc,
        activeGraph.id,
        selectedNodeIds,
        `动效封装宏 ${doc.graphs.filter((g) => g.kind === 'macro').length + 1}`,
      );
      commitDocument(collapsed.document, true);
      setSelectedNodeIds([collapsed.callNodeId]);
      setStatusNote(`已折叠为局部宏子图：${collapsed.macroGraphId}（双击宏节点可进入编辑）`);
    } catch (e) {
      onError((e as Error).message);
    }
  };

  const handleAddVariable = () => {
    if (!doc) return;
    const idx = doc.variables.length + 1;
    const newVar: BlueprintVariable = {
      id: `var-${crypto.randomUUID().slice(0, 8)}`,
      name: `customParam${idx}`,
      label: `自定义参数 ${idx}`,
      type: 'string',
      isArray: false,
      defaultValue: '',
      instanceEditable: true,
      category: '自定义公开参数',
    };
    commitDocument({ ...doc, variables: [...doc.variables, newVar] }, true);
    setSelectedNodeIds([]);
    setSelectedCommentId(undefined);
    setSelectedVarName(newVar.name);
  };

  const selectedNode = useMemo(
    () =>
      selectedNodeIds.length === 1 && activeGraph
        ? activeGraph.nodes.find((n) => n.id === selectedNodeIds[0])
        : undefined,
    [selectedNodeIds, activeGraph],
  );

  const selectedComment = useMemo(
    () =>
      selectedCommentId && activeGraph
        ? activeGraph.comments.find((c) => c.id === selectedCommentId)
        : undefined,
    [selectedCommentId, activeGraph],
  );

  const selectedVariable = useMemo(
    () => (selectedVarName && doc ? doc.variables.find((v) => v.name === selectedVarName) : undefined),
    [selectedVarName, doc],
  );

  const pendingAiCount = useMemo(() => {
    if (!doc) return 0;
    let count = 0;
    for (const g of doc.graphs) {
      for (const n of g.nodes) {
        if (n.type === 'ai.requirement' && (n.aiTask?.status ?? 'pending') === 'pending') {
          count++;
        }
      }
    }
    return count;
  }, [doc]);

  // Empty Project Onboarding State
  if (entries.length === 0 || !doc || !activeGraph) {
    return (
      <div className="bp-workspace bp-empty-stage">
        <div className="bp-onboarding-card">
          <div className="bp-onboarding-badge">VMOTION BLUEPRINT · TIMELINE & MCP WORKFLOW</div>
          <h1>虚幻引擎式时间线拆解、动效串联与 MCP 要求节点工作台</h1>
          <p>
            将一条时间线的各个片段拆解出来并通过执行线（<code>▷</code>）与轨道片段线（<code>●</code>）自由连接：在任意两段之间串入动效预设、弹簧曲线、镜头推拉、视觉滤镜、转场桥接，或放置供外部 MCP AI 读取实现的「AI 要求节点」。
          </p>
          <div className="bp-onboarding-actions">
            <button
              type="button"
              className="bp-btn bp-btn-run-lg"
              disabled={busy}
              onClick={() => void handleDecomposeCurrentTimeline()}
            >
              <Icon name="blueprint" size={16} />
              <span>⇄ 一键拆解当前时间线为连线蓝图</span>
            </button>
            <button
              type="button"
              className="bp-btn"
              disabled={busy}
              onClick={() => void handleCreateStarter()}
            >
              + 创建「片段拆分 + AI 要求 + 动效转场」示例蓝图
            </button>
          </div>
        </div>
      </div>
    );
  }

  const errorCount = compileReport?.diagnostics.filter((d) => d.severity === 'error').length ?? 0;
  const eventGraphId = doc.graphs.find((g) => g.kind === 'eventGraph')?.id ?? doc.graphs[0].id;

  return (
    <div className="bp-workspace" data-bp-scope={doc.scope}>
      {/* Top UE5 Blueprint Action & Breadcrumb Toolbar */}
      <header className="bp-toolbar">
        <div className="bp-toolbar-left">
          <span className={`bp-scope-pill ${doc.scope}`}>时间线蓝图 · TIMELINE</span>

          <button
            type="button"
            className={`bp-btn bp-compile-btn ${errorCount > 0 ? 'error' : 'ok'}`}
            title={
              errorCount > 0
                ? compileReport?.diagnostics.map((d) => d.message).join('\n')
                : '蓝图拓扑与引脚类型校验通过'
            }
            onClick={() => {
              setStatusNote(
                errorCount > 0
                  ? `编译发现 ${errorCount} 处错误：${compileReport?.diagnostics[0]?.message ?? ''}`
                  : `编译通过 · ${doc.graphs.length} 张图表 · ${doc.variables.length} 个变量`,
              );
            }}
          >
            <Icon name={errorCount > 0 ? 'close' : 'check'} size={14} />
            <span>{errorCount > 0 ? `编译错误 (${errorCount})` : '编译通过'}</span>
          </button>

          <button
            type="button"
            className="bp-btn"
            disabled={busy || saving}
            title="将当前活跃序列的时间线轨道一键拆解为连线节点图"
            onClick={() => void handleDecomposeCurrentTimeline()}
          >
            <Icon name="repeat" size={13} />
            <span>拆解当前时间线</span>
          </button>

          {pendingAiCount > 0 && (
            <button
              type="button"
              className="bp-btn bp-btn-ai"
              disabled={busy || saving}
              title="将所有待办 AI 要求节点连同上下游片段上下文派发至 .vmotion/requests/ 供外部 MCP AI 读取"
              onClick={() => void handleAiTaskAction('dispatch')}
            >
              <Icon name="sparkles" size={13} />
              <span>派发 AI 节点 ({pendingAiCount})</span>
            </button>
          )}

          {doc.scope === 'timeline' && (
            <button
              type="button"
              className="bp-btn bp-btn-run"
              disabled={busy || saving || errorCount > 0}
              onClick={() => void handleRunTimelineBlueprint(doc.instanceValues)}
            >
              <Icon name="play" size={14} />
              <span>{busy ? '正在同步…' : '应用到时间线'}</span>
            </button>
          )}

          <button
            type="button"
            className="bp-btn"
            title="切换到剪辑模式查看同步后的多轨时间线"
            onClick={onJumpToEditMode}
          >
            <Icon name="film" size={13} />
            <span>查看时间线</span>
          </button>
        </div>

        <div className="bp-toolbar-center">
          <nav className="bp-breadcrumbs" aria-label="子图导航">
            <button
              type="button"
              className={activeGraph.id === eventGraphId ? 'current' : ''}
              onClick={() => {
                setViewTab('graph');
                setActiveGraphId(eventGraphId);
              }}
            >
              EventGraph
            </button>
            {activeGraph.id !== eventGraphId && (
              <>
                <span>›</span>
                <span className="current">{activeGraph.name}</span>
              </>
            )}
          </nav>

          <div className="bp-view-seg" role="tablist" aria-label="蓝图视图切换">
            <button
              type="button"
              role="tab"
              aria-selected={viewTab === 'graph'}
              className={viewTab === 'graph' ? 'active' : ''}
              onClick={() => setViewTab('graph')}
            >
              节点蓝图
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={viewTab === 'sheet'}
              className={viewTab === 'sheet' ? 'active' : ''}
              onClick={() => setViewTab('sheet')}
            >
              实例填参页 ({doc.variables.filter((v) => v.instanceEditable).length})
            </button>
          </div>
        </div>

        <div className="bp-toolbar-right">
          {statusNote && <span className="bp-status-pill">{statusNote}</span>}

          {viewTab === 'graph' && (
            <>
              <button
                type="button"
                className="bp-btn"
                disabled={selectedNodeIds.length === 0}
                title="将选中的节点折叠封装为可复用局部宏子图 (Collapse to Macro)"
                onClick={handleCollapseToMacro}
              >
                <Icon name="macro" size={13} />
                <span>折叠为宏</span>
              </button>
              <button
                type="button"
                className="bp-icon-btn"
                title="居中适配全部节点"
                onClick={() => setFitTrigger((c) => c + 1)}
              >
                <Icon name="fit" size={14} />
              </button>
            </>
          )}

          <button
            type="button"
            className="bp-btn"
            title="导出或导入可移植 .vmbp 蓝图模板包"
            onClick={() => setPackModalOpen(true)}
          >
            <Icon name="export" size={13} />
            <span>.vmbp 模板包</span>
          </button>
        </div>
      </header>

      {/* Main 3-Column UE5 Blueprint Body */}
      <div className="bp-body">
        <MyBlueprintPane
          entries={entries}
          activeFile={activeFile}
          activeDoc={doc}
          activeGraphId={activeGraph.id}
          selectedNodeId={selectedNode?.id}
          selectedVarName={selectedVarName}
          busy={busy}
          onSelectBlueprint={(file) => {
            const target = entries.find((e) => e.file === file);
            setActiveFile(file);
            setActiveGraphId(target?.doc.graphs[0]?.id ?? 'event-graph');
            setSelectedNodeIds([]);
            setSelectedCommentId(undefined);
            setSelectedVarName(undefined);
            setExecutedNodeIds(new Set());
          }}
          onSelectGraph={(gid) => {
            setViewTab('graph');
            setActiveGraphId(gid);
            setSelectedNodeIds([]);
            setSelectedCommentId(undefined);
          }}
          onDecomposeTimeline={() => void handleDecomposeCurrentTimeline()}
          onCreateStarter={() => void handleCreateStarter()}
          onJumpToAiNode={(gid, nid) => {
            setViewTab('graph');
            setActiveGraphId(gid);
            setSelectedNodeIds([nid]);
            setSelectedCommentId(undefined);
            setSelectedVarName(undefined);
          }}
          onSelectVariable={(varName) => {
            setSelectedNodeIds([]);
            setSelectedCommentId(undefined);
            setSelectedVarName(varName);
          }}
          onAddVariable={handleAddVariable}
          onToggleVarExposed={(varName, nextExposed) => {
            commitDocument(
              {
                ...doc,
                variables: doc.variables.map((v) =>
                  v.name === varName ? { ...v, instanceEditable: nextExposed } : v,
                ),
              },
              true,
            );
          }}
          onSpawnVarNode={(varName, mode) => {
            setViewTab('graph');
            const newId = `nd-${crypto.randomUUID().slice(0, 8)}`;
            const offset = activeGraph.nodes.length * 18;
            mutateActiveGraph((g) => ({
              ...g,
              nodes: [
                ...g.nodes,
                {
                  id: newId,
                  type: mode === 'get' ? 'var.get' : 'var.set',
                  variableName: varName,
                  x: 180 + (offset % 240),
                  y: 260 + (offset % 180),
                  pinDefaults: {},
                },
              ],
            }));
            setSelectedNodeIds([newId]);
          }}
        />

        {viewTab === 'sheet' ? (
          <BlueprintInstanceSheet
            snapshot={snapshot}
            doc={doc}
            busy={busy}
            lastRun={lastRun}
            onUpdateInstanceValues={(nextValues) => {
              commitDocument({ ...doc, instanceValues: nextValues }, false);
            }}
            onRunWithOverrides={(overrides) => void handleRunTimelineBlueprint(overrides)}
            onJumpToEditTimeline={onJumpToEditMode}
            onSwitchToGraph={() => setViewTab('graph')}
          />
        ) : (
          <>
            <BlueprintCanvas
              doc={doc}
              activeGraph={activeGraph}
              resolveExternal={resolveExternal}
              snapshotFiles={snapshot.files}
              assets={snapshot.project.assets}
              scenes={snapshot.scenes}
              selectedNodeIds={selectedNodeIds}
              selectedCommentId={selectedCommentId}
              executedNodeIds={executedNodeIds}
              fitTrigger={fitTrigger}
              onSelectNodes={(ids, cmtId) => {
                setSelectedNodeIds(ids);
                setSelectedCommentId(cmtId);
                if (ids.length > 0 || cmtId) setSelectedVarName(undefined);
              }}
              onMutateGraph={(mutator) => mutateActiveGraph(mutator, true)}
              onOpenMacro={(macroId) => {
                setActiveGraphId(macroId);
                setSelectedNodeIds([]);
              }}
              onDispatchAiNode={(nodeId) => void handleAiTaskAction('dispatch', nodeId)}
            />

            <BlueprintRightPane
              snapshot={snapshot}
              activeFile={activeFile}
              doc={doc}
              activeGraph={activeGraph}
              resolveExternal={resolveExternal}
              selectedNode={selectedNode}
              selectedComment={selectedComment}
              selectedVariable={selectedVariable}
              allBlueprints={entries.map((e) => ({ file: e.file, name: e.doc.name }))}
              busy={busy}
              onUpdateBlueprintMeta={(patch) => commitDocument({ ...doc, ...patch }, false)}
              onMutateGraph={(mutator) => mutateActiveGraph(mutator, false)}
              onQuickSpliceAfter={handleQuickSpliceAfter}
              onAiTaskAction={(action, nodeId, payload) =>
                void handleAiTaskAction(action, nodeId, payload)
              }
              onUpsertVariable={(prevName, nextVar) => {
                commitDocument(
                  {
                    ...doc,
                    variables: doc.variables.map((v) => (v.name === prevName ? nextVar : v)),
                  },
                  false,
                );
              }}
              onRemoveVariable={(varName) => {
                commitDocument(
                  {
                    ...doc,
                    variables: doc.variables.filter((v) => v.name !== varName),
                  },
                  true,
                );
                setSelectedVarName(undefined);
              }}
            />
          </>
        )}
      </div>

      {packModalOpen && (
        <BlueprintPackModal
          activeFile={activeFile}
          templates={templates}
          busy={busy}
          onClose={() => setPackModalOpen(false)}
          onExportPack={async (outputPath) => {
            setBusy(true);
            try {
              const res = await callRpc('blueprintPackExport', {
                file: activeFile,
                outputPath,
                saveToLibrary: true,
              });
              setStatusNote(`已导出模板包：${res.outputPath} (${res.pack?.files ?? 1} 个蓝图)`);
              await refreshMeta();
              setPackModalOpen(false);
            } catch (e) {
              onError((e as Error).message);
            } finally {
              setBusy(false);
            }
          }}
          onImportPack={async (archivePath, overwrite) => {
            setBusy(true);
            try {
              const planned = await callRpc('blueprintPackImport', {
                archivePath,
                overwrite,
              });
              await callRpc('projectApply', planned.apply);
              if (planned.pack?.entryBlueprint) {
                setActiveFile(planned.pack.entryBlueprint);
              }
              setStatusNote(`已导入模板包：${planned.pack?.name ?? archivePath}`);
              setPackModalOpen(false);
            } catch (e) {
              onError((e as Error).message);
            } finally {
              setBusy(false);
            }
          }}
        />
      )}
    </div>
  );
}
