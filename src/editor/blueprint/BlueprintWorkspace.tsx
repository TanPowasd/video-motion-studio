import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { newNode, type Operation, type Snapshot } from '../../core/model.js';
import {
  blueprintDocumentSchema,
  collapseNodesToMacro,
  compileBlueprint,
  createStarterComponentBlueprint,
  createStarterFilmBlueprint,
  isBlueprintPath,
  type BlueprintComment,
  type BlueprintDocument,
  type BlueprintGraph,
  type BlueprintVariable,
} from '../../core/blueprint/index.js';
import { Icon } from '../Icons.js';
import { BlueprintCanvas } from './BlueprintCanvas.js';
import {
  BlueprintInstanceSheet,
  BlueprintPackAndProvidersModal,
  type BlueprintRunSummary,
} from './BlueprintInstanceSheet.js';
import { BlueprintRightPane, type LocalProviderSummary } from './BlueprintRightPane.js';
import { MyBlueprintPane, type BlueprintFileEntry } from './MyBlueprintPane.js';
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
  activeSceneId,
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
  const [cachedNodeIds, setCachedNodeIds] = useState<Set<string>>(new Set());
  const [lastRun, setLastRun] = useState<BlueprintRunSummary | undefined>();
  const [statusNote, setStatusNote] = useState<string>('');
  const [modalMode, setModalMode] = useState<'pack' | 'providers' | null>(null);
  const [providers, setProviders] = useState<LocalProviderSummary[]>([]);
  const [templates, setTemplates] = useState<string[]>([]);

  // Local optimistic Blueprint document for smooth typing before debounced writeSource commit
  const [draftDoc, setDraftDoc] = useState<BlueprintDocument | undefined>();
  const debounceTimer = useRef<ReturnType<typeof setTimeout> | null>(null);

  // Pick initial activeFile when entries change
  useEffect(() => {
    if (entries.length === 0) {
      setActiveFile('');
      setDraftDoc(undefined);
      return;
    }
    if (!activeFile || !entries.some((e) => e.file === activeFile)) {
      const preferred = entries.find((e) => e.doc.scope === 'film') ?? entries[0];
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

  // Fetch local providers & template packs metadata once on mount
  const refreshMeta = useCallback(async () => {
    try {
      const res = await callRpc('blueprintInspect', {
        includeProviders: true,
        includeTemplates: true,
        limit: 1,
      });
      if (Array.isArray(res?.providers)) setProviders(res.providers);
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

  const handleCreateBlueprint = async (scope: 'film' | 'component') => {
    setBusy(true);
    try {
      const idx = entries.filter((e) => e.doc.scope === scope).length + 1;
      const slug = scope === 'film' ? `episode-master-${idx}` : `motion-widget-${idx}`;
      const file = `components/blueprints/${slug}.bp.json`;
      const starter =
        scope === 'film'
          ? createStarterFilmBlueprint(slug, `系列成片母版 ${idx}`)
          : createStarterComponentBlueprint(slug, `动态包装组件 ${idx}`);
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
      setStatusNote(`已创建${scope === 'film' ? '全片蓝图' : '组件蓝图'}：${starter.name}`);
    } catch (e) {
      onError((e as Error).message);
    } finally {
      setBusy(false);
    }
  };

  const handleSeedDualSuite = async () => {
    setBusy(true);
    try {
      const compPath = 'components/blueprints/lower-third-card.bp.json';
      const filmPath = 'components/blueprints/series-episode-master.bp.json';
      const compDoc = createStarterComponentBlueprint('lower-third-card', '栏目动态角标组件蓝图');
      const filmDoc = createStarterFilmBlueprint('series-episode-master', '系列节目全片母版蓝图');
      await transact([
        {
          type: 'writeSource',
          path: compPath,
          content: JSON.stringify(compDoc, null, 2) + '\n',
        },
        {
          type: 'writeSource',
          path: filmPath,
          content: JSON.stringify(filmDoc, null, 2) + '\n',
        },
      ]);
      setActiveFile(filmPath);
      setActiveGraphId(filmDoc.graphs[0].id);
      setViewTab('graph');
      setFitTrigger((c) => c + 1);
      setStatusNote('已初始化全片母版蓝图与动态角标组件蓝图');
    } catch (e) {
      onError((e as Error).message);
    } finally {
      setBusy(false);
    }
  };

  const handleRunFilmBlueprint = async (
    overrides?: Record<string, unknown>,
    bypassCache = false,
  ) => {
    if (!doc || !activeFile || doc.scope !== 'film') return;
    setBusy(true);
    setStatusNote('正在编译并执行 Event Build Film ▷ …');
    try {
      // Flush any pending optimistic edit first
      if (debounceTimer.current) {
        clearTimeout(debounceTimer.current);
        await transact([
          {
            type: 'writeSource',
            path: activeFile,
            content: JSON.stringify(doc, null, 2) + '\n',
          },
        ]);
      }
      const res = await callRpc('blueprintRun', {
        file: activeFile,
        mode: 'apply',
        ...(overrides ? { instanceOverrides: overrides } : {}),
        bypassCache,
      });
      const bp = res?.blueprint;
      if (bp) {
        setExecutedNodeIds(new Set(bp.executedNodeIds ?? []));
        setCachedNodeIds(new Set(bp.cachedNodeIds ?? []));
        setLastRun({
          sequenceId: bp.sequenceId,
          durationFrames: bp.durationFrames,
          durationSec: bp.durationSec,
          clipCount: bp.clipCount,
          createdScenes: bp.createdScenes ?? [],
          generatedAssets: bp.generatedAssets ?? [],
          executedNodes: bp.executedNodes ?? 0,
          cacheHits: bp.cacheHits ?? 0,
        });
        setStatusNote(
          `成片构建完成 · ${bp.clipCount} 段入轨 · ${bp.durationSec}s · 缓存命中 ${bp.cacheHits} 次`,
        );
      }
    } catch (e) {
      onError((e as Error).message);
      setStatusNote('');
    } finally {
      setBusy(false);
    }
  };

  const handleMountComponentPreview = async () => {
    if (!doc || !activeFile || doc.scope !== 'component') return;
    const targetScene =
      snapshot.scenes.find((s) => s.id === activeSceneId && !s.still) ??
      snapshot.scenes.find((s) => !s.still);
    if (!targetScene) return;
    setBusy(true);
    try {
      const layer = newNode({
        id: `bp-layer-${crypto.randomUUID().slice(0, 8)}`,
        type: 'component',
        name: doc.name,
        component: activeFile,
        width: snapshot.project.width,
        height: snapshot.project.height,
      });
      await transact([{ type: 'addNode', sceneId: targetScene.id, node: layer }]);
      setStatusNote(`已将组件蓝图挂载至场景「${targetScene.name}」`);
    } catch (e) {
      onError((e as Error).message);
    } finally {
      setBusy(false);
    }
  };

  const handleAddComment = useCallback(() => {
    if (!activeGraph) return;
    const picked = activeGraph.nodes.filter((n) => selectedNodeIds.includes(n.id));
    let x = 180,
      y = 140,
      width = 420,
      height = 240;
    if (picked.length > 0) {
      const minX = Math.min(...picked.map((n) => n.x));
      const minY = Math.min(...picked.map((n) => n.y));
      const maxX = Math.max(...picked.map((n) => n.x + 260));
      const maxY = Math.max(...picked.map((n) => n.y + 180));
      x = minX - 28;
      y = minY - 46;
      width = Math.max(300, maxX - minX + 56);
      height = Math.max(180, maxY - minY + 72);
    }
    const cmt: BlueprintComment = {
      id: `cmt-${crypto.randomUUID().slice(0, 8)}`,
      title: '逻辑分区注释 (Comment)',
      x: Math.round(x),
      y: Math.round(y),
      width: Math.round(width),
      height: Math.round(height),
      tone: 'blue',
    };
    mutateActiveGraph((g) => ({ ...g, comments: [...g.comments, cmt] }));
    setSelectedNodeIds([]);
    setSelectedCommentId(cmt.id);
  }, [activeGraph, selectedNodeIds, mutateActiveGraph]);

  const handleCollapseToMacro = () => {
    if (!doc || !activeGraph || selectedNodeIds.length === 0) return;
    try {
      const collapsed = collapseNodesToMacro(
        doc,
        activeGraph.id,
        selectedNodeIds,
        `封装宏 ${doc.graphs.filter((g) => g.kind === 'macro').length + 1}`,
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

  // Empty Project Onboarding State
  if (entries.length === 0 || !doc || !activeGraph) {
    return (
      <div className="bp-workspace bp-empty-stage">
        <div className="bp-onboarding-card">
          <div className="bp-onboarding-badge">VMOTION BLUEPRINT · UE VISUAL SCRIPTING</div>
          <h1>虚幻引擎式全片与动态组件蓝图工作台</h1>
          <p>
            使用白色执行流引脚（<code>▷</code>）与类型化数据引脚编排分支、循环、局部宏、本地/远端生成接口与多轨剪辑装片；点亮变量眼睛图标即可在系列节目中每期一键换参出片。
          </p>
          <div className="bp-onboarding-actions">
            <button
              type="button"
              className="bp-btn bp-btn-run-lg"
              disabled={busy}
              onClick={handleSeedDualSuite}
            >
              <Icon name="blueprint" size={16} />
              <span>一键创建「系列全片母版 + 动态角标组件」双蓝图示例</span>
            </button>
            <button
              type="button"
              className="bp-btn"
              disabled={busy}
              onClick={() => void handleCreateBlueprint('film')}
            >
              + 仅新建全片蓝图
            </button>
            <button
              type="button"
              className="bp-btn"
              disabled={busy}
              onClick={() => void handleCreateBlueprint('component')}
            >
              + 仅新建组件蓝图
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
          <span className={`bp-scope-pill ${doc.scope}`}>
            {doc.scope === 'film' ? '全片蓝图 · FILM' : '组件蓝图 · COMPONENT'}
          </span>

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

          {doc.scope === 'film' ? (
            <button
              type="button"
              className="bp-btn bp-btn-run"
              disabled={busy || saving || errorCount > 0}
              onClick={() => void handleRunFilmBlueprint(doc.instanceValues, false)}
            >
              <Icon name="play" size={14} />
              <span>{busy ? '正在运行蓝图…' : '运行蓝图出片'}</span>
            </button>
          ) : (
            <button
              type="button"
              className="bp-btn bp-btn-primary"
              disabled={busy || saving}
              onClick={() => void handleMountComponentPreview()}
            >
              <Icon name="layers" size={14} />
              <span>实例化到场景</span>
            </button>
          )}

          {lastRun && doc.scope === 'film' && (
            <button
              type="button"
              className="bp-btn"
              title="切换到剪辑模式查看生成的序列轨道"
              onClick={onJumpToEditMode}
            >
              <Icon name="film" size={13} />
              <span>查看成片时间线</span>
            </button>
          )}
        </div>

        <div className="bp-toolbar-center">
          {/* Subgraph Breadcrumbs */}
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

          {/* Segmented View Switcher: Node Graph vs Episode Instance Sheet */}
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
                title="围绕选中节点创建半透明注释框 (快捷键 C)"
                onClick={handleAddComment}
              >
                <Icon name="comment" size={13} />
                <span>注释框</span>
              </button>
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
            title="导出或导入可移植 .vmbp 蓝图母版包"
            onClick={() => setModalMode('pack')}
          >
            <Icon name="export" size={13} />
            <span>.vmbp 母版包</span>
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
            setCachedNodeIds(new Set());
          }}
          onSelectGraph={(gid) => {
            setViewTab('graph');
            setActiveGraphId(gid);
            setSelectedNodeIds([]);
            setSelectedCommentId(undefined);
          }}
          onCreateBlueprint={(scope) => void handleCreateBlueprint(scope)}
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
            onRunWithOverrides={(overrides, bypass) => void handleRunFilmBlueprint(overrides, bypass)}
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
              selectedNodeIds={selectedNodeIds}
              selectedCommentId={selectedCommentId}
              executedNodeIds={executedNodeIds}
              cachedNodeIds={cachedNodeIds}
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
              onAddCommentForSelection={handleAddComment}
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
              providers={providers}
              allFilmBlueprints={entries
                .filter((e) => e.doc.scope === 'film')
                .map((e) => ({ file: e.file, name: e.doc.name }))}
              onUpdateBlueprintMeta={(patch) => commitDocument({ ...doc, ...patch }, false)}
              onMutateGraph={(mutator) => mutateActiveGraph(mutator, false)}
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
              onMountComponentPreview={() => void handleMountComponentPreview()}
              onOpenProvidersModal={() => setModalMode('providers')}
            />
          </>
        )}
      </div>

      {modalMode && (
        <BlueprintPackAndProvidersModal
          mode={modalMode}
          activeFile={activeFile}
          templates={templates}
          providers={providers}
          busy={busy}
          onClose={() => setModalMode(null)}
          onExportPack={async (outputPath) => {
            setBusy(true);
            try {
              const res = await callRpc('blueprintPackExport', {
                file: activeFile,
                outputPath,
                saveToLibrary: true,
              });
              setStatusNote(`已导出母版包：${res.outputPath} (${res.pack?.files ?? 1} 个蓝图)`);
              await refreshMeta();
              setModalMode(null);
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
              setStatusNote(`已导入母版包：${planned.pack?.name ?? archivePath}`);
              setModalMode(null);
            } catch (e) {
              onError((e as Error).message);
            } finally {
              setBusy(false);
            }
          }}
          onSaveProviders={async (nextProviders) => {
            setBusy(true);
            try {
              await callRpc('blueprintProviders', { providers: nextProviders });
              await refreshMeta();
              setStatusNote('已保存本机私有生成端点配置 (.vmotion/providers.local.json)');
              setModalMode(null);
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
