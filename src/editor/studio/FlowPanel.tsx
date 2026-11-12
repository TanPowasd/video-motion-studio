import React, { useCallback, useEffect, useMemo, useState } from 'react';
import type { StudioContext } from './types.js';
import { PanelIntro, SelectControl } from './Controls.js';
import { Icon } from '../Icons.js';
import type { FlowNode, FlowSoundBed } from '../../core/flow-schema.js';
import type { GenerativeWorkflow } from '../../core/workflow-schema.js';
import { ComfyGraphCanvas } from './ComfyGraphCanvas.js';
import {
  createStarterNode,
  discoverFlowFiles,
  findActiveFlowNodeAtFrame,
  formatFlowTimingBadge,
  type FlowOutlineNodeItem,
  type FlowOutlineView,
} from './flow/flow-helpers.js';
import { FlowCanvasLanes } from './flow/FlowCanvasLanes.js';
import { FlowCapsuleInspector } from './flow/FlowCapsuleInspector.js';

export {
  discoverFlowFiles,
  findActiveFlowNodeAtFrame,
  formatFlowTimingBadge,
  type FlowOutlineNodeItem,
  type FlowOutlineView,
};

export default function FlowPanel({ context }: { context: StudioContext }) {
  const activeSeq = useMemo(
    () =>
      context.snapshot.sequences.find((s) => s.id === context.snapshot.project.activeSequence) ??
      context.snapshot.sequences[0],
    [context.snapshot],
  );

  const flowFiles = useMemo(
    () => discoverFlowFiles(context.snapshot.files),
    [context.snapshot.files],
  );

  const [selectedFlowPath, setSelectedFlowPath] = useState<string>(
    () => activeSeq?.flowSource ?? flowFiles[0] ?? '',
  );
  const [outline, setOutline] = useState<FlowOutlineView | null>(null);
  const [selectedNodeId, setSelectedNodeId] = useState<string>('');
  const [draftNode, setDraftNode] = useState<FlowNode | null>(null);
  const [draftNodeFile, setDraftNodeFile] = useState<string>('');
  const [inspectorTab, setInspectorTab] = useState<'capsule' | 'variables' | 'soundbed'>('capsule');
  const [varsDraft, setVarsDraft] = useState<Record<string, string | number | boolean>>({});
  const [newVarKey, setNewVarKey] = useState('');
  const [newVarVal, setNewVarVal] = useState('');
  const [soundBedDraft, setSoundBedDraft] = useState<FlowSoundBed | null>(null);
  const [previewPng, setPreviewPng] = useState<string>('');
  const [previewLocalSec, setPreviewLocalSec] = useState<number>(0);
  const [busyMsg, setBusyMsg] = useState<string>('');
  const [errorMsg, setErrorMsg] = useState<string>('');
  const [workflowDrawerOpen, setWorkflowDrawerOpen] = useState<boolean>(false);
  const [activeWorkflowModal, setActiveWorkflowModal] = useState<{
    workflowPath?: string;
    slot: 'visual' | 'voice';
  } | null>(null);

  const baseScenes = useMemo(
    () =>
      context.snapshot.scenes.filter(
        (_, i) => !context.snapshot.project.scenes[i]?.startsWith('__virtual/flow/'),
      ),
    [context.snapshot],
  );
  const componentFiles = useMemo(
    () =>
      Object.keys(context.snapshot.files)
        .filter((f) => f.startsWith('components/') && f.endsWith('.tsx'))
        .sort(),
    [context.snapshot.files],
  );
  const workflowFiles = useMemo(
    () =>
      Object.keys(context.snapshot.files)
        .filter((f) => f.endsWith('.workflow.json'))
        .sort(),
    [context.snapshot.files],
  );
  const visualAssets = useMemo(
    () => context.snapshot.project.assets.filter((a) => a.type === 'video' || a.type === 'image'),
    [context.snapshot.project.assets],
  );
  const audioAssets = useMemo(
    () => context.snapshot.project.assets.filter((a) => a.type === 'audio'),
    [context.snapshot.project.assets],
  );

  useEffect(() => {
    if (selectedFlowPath && context.snapshot.files[selectedFlowPath] !== undefined) return;
    const next = activeSeq?.flowSource ?? flowFiles[0] ?? '';
    if (next !== selectedFlowPath) setSelectedFlowPath(next);
  }, [activeSeq?.flowSource, context.snapshot.files, flowFiles, selectedFlowPath]);

  const loadOutline = useCallback(
    async (flowPath: string) => {
      if (!flowPath) {
        setOutline(null);
        return;
      }
      try {
        const res = (await context.run('flowOutline', {
          flowPath,
          limit: 200,
          includeVariables: true,
        })) as FlowOutlineView;
        setOutline(res);
        const scalarVars: Record<string, string | number | boolean> = {};
        for (const [k, v] of Object.entries(res.variables ?? {})) {
          if (typeof v === 'string' || typeof v === 'number' || typeof v === 'boolean') {
            scalarVars[k] = v;
          }
        }
        setVarsDraft(scalarVars);
        const rawText = context.snapshot.files[res.flowPath];
        if (rawText) {
          const parsed = JSON.parse(rawText);
          setSoundBedDraft(parsed?.soundBed ?? null);
        }
        setSelectedNodeId((prev) => {
          if (prev && res.items.some((it) => it.id === prev)) return prev;
          return findActiveFlowNodeAtFrame(res.items, context.frame) ?? res.items[0]?.id ?? '';
        });
      } catch (e) {
        setErrorMsg((e as Error).message);
      }
    },
    [context],
  );

  useEffect(() => {
    void loadOutline(selectedFlowPath);
  }, [selectedFlowPath, context.snapshot.revision, loadOutline]);

  useEffect(() => {
    if (!selectedFlowPath || !selectedNodeId) {
      setDraftNode(null);
      setDraftNodeFile('');
      return;
    }
    let cancelled = false;
    void (async () => {
      try {
        const res = await context.run('flowFocus', {
          flowPath: selectedFlowPath,
          nodeId: selectedNodeId,
          neighbors: 1,
        });
        if (cancelled) return;
        setDraftNode(structuredClone(res.node));
        setDraftNodeFile(res.nodeFile ?? '');
        setPreviewPng('');
      } catch {
        // Ignore transient focus lookup errors during rapid switching
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [selectedFlowPath, selectedNodeId, context.snapshot.revision, context]);

  const playheadNodeId = useMemo(
    () => (outline ? findActiveFlowNodeAtFrame(outline.items, context.frame) : undefined),
    [outline, context.frame],
  );

  const boundVisualWorkflow = useMemo<GenerativeWorkflow | null>(() => {
    if (!draftNode || draftNode.type !== 'shot' || draftNode.visual.kind !== 'workflow') {
      return null;
    }
    const raw = context.snapshot.files[draftNode.visual.workflow];
    if (!raw) return null;
    try {
      const parsed = JSON.parse(raw) as GenerativeWorkflow;
      return parsed?.kind === 'generative-workflow' ? parsed : null;
    } catch {
      return null;
    }
  }, [draftNode, context.snapshot.files]);

  const runDirectPlanAndApply = async (
    label: string,
    params: Record<string, unknown>,
    afterFlowPath?: (plan: any) => void,
  ) => {
    setBusyMsg(label);
    setErrorMsg('');
    try {
      const plan = await context.run('flowPlan', params);
      await context.run('projectApply', plan.apply);
      if (afterFlowPath) afterFlowPath(plan);
    } catch (e) {
      setErrorMsg((e as Error).message);
    } finally {
      setBusyMsg('');
    }
  };

  const spineItems = useMemo(
    () => (outline?.items ?? []).filter((it) => it.role === 'spine'),
    [outline],
  );
  const overlayItems = useMemo(
    () => (outline?.items ?? []).filter((it) => it.role === 'overlay'),
    [outline],
  );
  const draftItems = useMemo(
    () => (outline?.items ?? []).filter((it) => it.role === 'draft'),
    [outline],
  );

  const moveSpine = (nodeId: string, delta: -1 | 1) => {
    if (!outline) return;
    const ids = spineItems.map((it) => it.id);
    const idx = ids.indexOf(nodeId);
    const target = idx + delta;
    if (idx < 0 || target < 0 || target >= ids.length) return;
    const next = [...ids];
    const [moved] = next.splice(idx, 1);
    next.splice(target, 0, moved);
    void runDirectPlanAndApply('正在重排主干镜头…', {
      flowPath: outline.flowPath,
      action: { op: 'reorder', spine: next },
    });
  };

  const handleAddNode = (kind: FlowNode['type']) => {
    if (!outline) return;
    const defaultScene = baseScenes[0]?.id ?? context.sceneId;
    const defaultAudio = audioAssets[0]?.id ?? visualAssets[0]?.id ?? '';
    const anchorId =
      (selectedNodeId && spineItems.some((s) => s.id === selectedNodeId)
        ? selectedNodeId
        : spineItems[0]?.id) ?? 'shot-01';
    const node = createStarterNode(
      kind,
      outline.counts.total,
      defaultScene,
      defaultAudio,
      anchorId,
    );
    const role = kind === 'broll-overlay' ? 'overlay' : 'spine';
    void runDirectPlanAndApply(
      '正在新增胶囊节点…',
      {
        flowPath: outline.flowPath,
        action: {
          op: 'upsertNode',
          node,
          role,
          ...(role === 'spine' && selectedNodeId && spineItems.some((s) => s.id === selectedNodeId)
            ? { afterNodeId: selectedNodeId }
            : {}),
        },
      },
      () => setSelectedNodeId(String(node.id)),
    );
  };

  if (activeWorkflowModal) {
    return (
      <div className="flow-panel">
        <PanelIntro title="ComfyUI 动态工作流与三模态烘焙画布">
          直接读取本地 ComfyUI /object_info 节点生态，支持拖入 PNG/JSON、暴露参数到胶囊、多候选抽卡并在确认后原子一键回填。
        </PanelIntro>
        <ComfyGraphCanvas
          context={context}
          initialWorkflowPath={activeWorkflowModal.workflowPath}
          flowPath={outline?.flowPath}
          flowNodeId={selectedNodeId || undefined}
          slot={activeWorkflowModal.slot}
          onBack={() => setActiveWorkflowModal(null)}
          onAccepted={() => {
            setActiveWorkflowModal(null);
            if (outline?.flowPath) void loadOutline(outline.flowPath);
          }}
        />
      </div>
    );
  }

  if (!selectedFlowPath || !outline) {
    return (
      <div className="flow-panel">
        <PanelIntro title="场景流编排 (Scene-Flow)">
          不用生成式 AI 也能高效使用：将工程拆分为零帧号耦合的独立镜头胶囊（nodes/*.json），实时编译并挂载到传统时间轴。人类照常拖拽时间轴，AI 对点只改单个 ~25 行胶囊文件。
        </PanelIntro>
        {errorMsg && (
          <p className="studio-error" role="alert">
            {errorMsg}
          </p>
        )}
        <div className="flow-empty-cards">
          <div className="flow-empty-card">
            <Icon name="film" size={22} />
            <strong>将当前时间轴拆分为场景流</strong>
            <p>
              一键把序列「{activeSeq?.name ?? '主序列'}」的镜头、配音与背景音乐无损拆分为独立胶囊目录，并开启双向实时挂载。
            </p>
            <button
              className="primary"
              disabled={Boolean(busyMsg) || !activeSeq}
              onClick={() =>
                void runDirectPlanAndApply(
                  '正在拆分当前时间轴…',
                  {
                    action: {
                      op: 'fromSequence',
                      sequenceId: activeSeq?.id,
                      split: true,
                      mount: true,
                    },
                  },
                  (plan) => {
                    if (plan?.flowPath) setSelectedFlowPath(plan.flowPath);
                  },
                )
              }
            >
              {busyMsg || '从当前时间轴拆分'}
            </button>
          </div>
          <div className="flow-empty-card">
            <Icon name="repeat" size={22} />
            <strong>新建空白拆分场景流</strong>
            <p>
              创建 components/flows/main/flow.json 与首个独立镜头胶囊，可随时接入语音跟随、口播粗剪与 ComfyUI 节点子图。
            </p>
            <button
              className="secondary"
              disabled={Boolean(busyMsg)}
              onClick={() => {
                const firstScene = baseScenes[0]?.id ?? context.sceneId;
                const starter = createStarterNode('shot', 0, firstScene, '', 'shot-01');
                void runDirectPlanAndApply(
                  '正在创建场景流…',
                  {
                    action: {
                      op: 'init',
                      flowId: activeSeq?.id || 'main',
                      name: `${context.snapshot.project.name} 场景流`,
                      split: true,
                      mountSequenceId: activeSeq?.id,
                      nodes: [starter],
                    },
                  },
                  (plan) => {
                    if (plan?.flowPath) setSelectedFlowPath(plan.flowPath);
                    setSelectedNodeId(String(starter.id));
                  },
                );
              }}
            >
              {busyMsg || '新建空白场景流'}
            </button>
          </div>
          <div className="flow-empty-card">
            <Icon name="sliders" size={22} />
            <strong>打开 ComfyUI 动态节点画布</strong>
            <p>
              无需预先创建场景流也可直接导入 ComfyUI PNG/JSON、搜索自定义节点、生成生图 / 生视频 / 本地 TTS 资产。
            </p>
            <button
              className="secondary"
              disabled={Boolean(busyMsg)}
              onClick={() => setActiveWorkflowModal({ workflowPath: workflowFiles[0], slot: 'visual' })}
            >
              打开 ComfyUI 节点画布
            </button>
          </div>
        </div>
      </div>
    );
  }

  const isMountedOnActive = Boolean(
    activeSeq && outline.mountedSequences.includes(activeSeq.id),
  );

  return (
    <div className="flow-panel">
      <PanelIntro title="场景流编排 (Scene-Flow)">
        每个镜头独立存放在专属胶囊文件中，不写绝对帧号。修改台词、节拍或 ComfyUI 工作流时自动波纹重算整条传统时间轴。
      </PanelIntro>

      <div className="flow-toolbar">
        <SelectControl
          label="当前场景流"
          value={selectedFlowPath}
          options={flowFiles.map((f) => [f, f] as [string, string])}
          onChange={setSelectedFlowPath}
        />
        <div className="flow-status-chips">
          <span className="flow-chip">
            {outline.split ? '已拆分胶囊 (nodes/*.json)' : '单文件模式 (.flow.json)'}
          </span>
          <span className="flow-chip">
            {outline.counts.spine} 主干 · {outline.counts.overlays} 覆叠 · 总长{' '}
            {outline.durationSeconds.toFixed(1)}s ({outline.durationFrames} 帧)
          </span>
          {(outline.counts.unbakedVisual > 0 || outline.counts.unbakedVoice > 0) && (
            <span className="flow-chip unbaked">
              待烘焙：{outline.counts.unbakedVisual} 画面 / {outline.counts.unbakedVoice} 语音
            </span>
          )}
          <span className={isMountedOnActive ? 'flow-chip mounted' : 'flow-chip'}>
            {isMountedOnActive
              ? `已实时挂载 → ${activeSeq?.name ?? activeSeq?.id}`
              : '未挂载到当前序列'}
          </span>
        </div>
        <div className="flow-toolbar-actions">
          <button
            className="secondary"
            disabled={Boolean(busyMsg)}
            onClick={() =>
              setActiveWorkflowModal({
                workflowPath:
                  draftNode?.type === 'shot' && draftNode.visual.kind === 'workflow'
                    ? draftNode.visual.workflow
                    : workflowFiles[0],
                slot: 'visual',
              })
            }
          >
            ComfyUI 节点画布
          </button>
          <button
            className="secondary"
            disabled={Boolean(busyMsg)}
            onClick={() =>
              void runDirectPlanAndApply(
                outline.split ? '正在打包为单文件…' : '正在拆分为独立胶囊…',
                {
                  flowPath: outline.flowPath,
                  action: outline.split ? { op: 'pack' } : { op: 'split' },
                },
                (plan) => {
                  if (plan?.flowPath) setSelectedFlowPath(plan.flowPath);
                },
              )
            }
          >
            {outline.split ? '打包单文件' : '拆分为胶囊'}
          </button>
          {activeSeq && (
            <button
              className="secondary"
              disabled={Boolean(busyMsg)}
              onClick={() =>
                void runDirectPlanAndApply(
                  isMountedOnActive ? '正在解除时间轴挂载…' : '正在挂载到时间轴…',
                  {
                    flowPath: outline.flowPath,
                    action: {
                      op: 'mountSequence',
                      sequenceId: activeSeq.id,
                      unmount: isMountedOnActive,
                    },
                  },
                )
              }
            >
              {isMountedOnActive ? '解除挂载' : '挂载到时间轴'}
            </button>
          )}
          {activeSeq && isMountedOnActive && (
            <button
              className="secondary"
              disabled={Boolean(busyMsg)}
              onClick={() =>
                void runDirectPlanAndApply('正在烘焙为静态时间轴…', {
                  flowPath: outline.flowPath,
                  action: {
                    op: 'bakeSequence',
                    sequenceId: activeSeq.id,
                    keepFlowFiles: true,
                  },
                })
              }
            >
              固化为普通轨道
            </button>
          )}
        </div>
      </div>

      {errorMsg && (
        <p className="studio-error" role="alert">
          {errorMsg}
        </p>
      )}

      <div className="flow-workspace-grid">
        <FlowCanvasLanes
          flowPath={outline.flowPath}
          spineItems={spineItems}
          overlayItems={overlayItems}
          draftItems={draftItems}
          selectedNodeId={selectedNodeId}
          playheadNodeId={playheadNodeId}
          busyMsg={busyMsg}
          onSelectCapsule={(id) => {
            setSelectedNodeId(id);
            setInspectorTab('capsule');
          }}
          onAddNode={handleAddNode}
          onMoveSpine={moveSpine}
          onRestoreDraft={(item) => {
            const nextRole = item.type === 'broll-overlay' ? 'overlay' : 'spine';
            void runDirectPlanAndApply('正在接入胶囊…', {
              flowPath: outline.flowPath,
              action:
                nextRole === 'spine'
                  ? {
                      op: 'reorder',
                      spine: [...spineItems.map((s) => s.id), item.id],
                    }
                  : {
                      op: 'reorder',
                      overlays: [...overlayItems.map((o) => o.id), item.id],
                    },
            });
          }}
        />

        <FlowCapsuleInspector
          context={context}
          outline={outline}
          spineItems={spineItems}
          inspectorTab={inspectorTab}
          setInspectorTab={setInspectorTab}
          draftNode={draftNode}
          setDraftNode={setDraftNode}
          draftNodeFile={draftNodeFile}
          varsDraft={varsDraft}
          setVarsDraft={setVarsDraft}
          newVarKey={newVarKey}
          setNewVarKey={setNewVarKey}
          newVarVal={newVarVal}
          setNewVarVal={setNewVarVal}
          soundBedDraft={soundBedDraft}
          setSoundBedDraft={setSoundBedDraft}
          previewPng={previewPng}
          setPreviewPng={setPreviewPng}
          previewLocalSec={previewLocalSec}
          setPreviewLocalSec={setPreviewLocalSec}
          busyMsg={busyMsg}
          setBusyMsg={setBusyMsg}
          setErrorMsg={setErrorMsg}
          baseScenes={baseScenes}
          componentFiles={componentFiles}
          workflowFiles={workflowFiles}
          visualAssets={visualAssets}
          audioAssets={audioAssets}
          boundVisualWorkflow={boundVisualWorkflow}
          workflowDrawerOpen={workflowDrawerOpen}
          setWorkflowDrawerOpen={setWorkflowDrawerOpen}
          onOpenWorkflowModal={(workflowPath, slot) =>
            setActiveWorkflowModal({ workflowPath, slot })
          }
          onReloadOutline={() => void loadOutline(outline.flowPath)}
          onMoveCapsuleToDraftShelf={(nodeId) =>
            void runDirectPlanAndApply(
              '正在移出胶囊…',
              {
                flowPath: outline.flowPath,
                action: {
                  op: 'removeNode',
                  nodeId,
                  deleteFile: false,
                },
              },
              () => setSelectedNodeId(spineItems[0]?.id ?? ''),
            )
          }
        />
      </div>
    </div>
  );
}
