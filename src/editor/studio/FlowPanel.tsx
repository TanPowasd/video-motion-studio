import React, { useCallback, useEffect, useMemo, useState } from 'react';
import type { StudioContext } from './types.js';
import { PanelIntro } from './Controls.js';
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
import { FlowEmptyState, FlowToolbar } from './flow/FlowToolbar.js';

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
      <FlowEmptyState
        projectName={context.snapshot.project.name}
        firstSceneId={baseScenes[0]?.id ?? context.sceneId}
        activeSeqId={activeSeq?.id}
        activeSeqName={activeSeq?.name}
        busyMsg={busyMsg}
        errorMsg={errorMsg}
        onRunAction={(label, params, after) => void runDirectPlanAndApply(label, params, after)}
        onFlowCreated={(flowPath, starterNodeId) => {
          if (flowPath) setSelectedFlowPath(flowPath);
          if (starterNodeId) setSelectedNodeId(starterNodeId);
        }}
        onOpenComfyCanvas={() =>
          setActiveWorkflowModal({ workflowPath: workflowFiles[0], slot: 'visual' })
        }
      />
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

      <FlowToolbar
        selectedFlowPath={selectedFlowPath}
        flowFiles={flowFiles}
        onSelectFlowPath={setSelectedFlowPath}
        outline={outline}
        activeSeqId={activeSeq?.id}
        activeSeqName={activeSeq?.name}
        isMountedOnActive={isMountedOnActive}
        busyMsg={busyMsg}
        onRunAction={(label, params, after) => void runDirectPlanAndApply(label, params, after)}
        onOpenComfyCanvas={() =>
          setActiveWorkflowModal({
            workflowPath:
              draftNode?.type === 'shot' && draftNode.visual.kind === 'workflow'
                ? draftNode.visual.workflow
                : workflowFiles[0],
            slot: 'visual',
          })
        }
      />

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
