import React, { useMemo } from 'react';
import type { StudioContext } from './types.js';
import { PanelIntro } from './Controls.js';
import { isPipelineOnlyNodeType, type FlowNode } from '../../core/flow-schema.js';
import { ComfyGraphCanvas } from './ComfyGraphCanvas.js';
import {
  createStarterNode,
  discoverFlowFiles,
  findActiveFlowNodeAtFrame,
  formatFlowTimingBadge,
  type FlowOutlineNodeItem,
  type FlowOutlineView,
} from './flow/flow-helpers.js';
import { FlowFreeformCanvas } from './flow/FlowFreeformCanvas.js';
import { FlowCapsuleInspector } from './flow/FlowCapsuleInspector.js';
import { FlowTemplateModal } from './flow/FlowTemplateModal.js';
import { FlowEmptyState, FlowToolbar } from './flow/FlowToolbar.js';
import { useFlowPanelState } from './flow/use-flow-panel-state.js';

export {
  discoverFlowFiles,
  findActiveFlowNodeAtFrame,
  formatFlowTimingBadge,
  type FlowOutlineNodeItem,
  type FlowOutlineView,
};

export default function FlowPanel({ context }: { context: StudioContext }) {
  const s = useFlowPanelState(context);
  const { outline } = s;

  const spineItems = useMemo(
    () => (outline?.items ?? []).filter((it) => it.role === 'spine'),
    [outline],
  );
  const overlayItems = useMemo(
    () => (outline?.items ?? []).filter((it) => it.role === 'overlay'),
    [outline],
  );

  const runDirectPlanAndApply = async (
    label: string,
    params: Record<string, unknown>,
    afterFlowPath?: (plan: any) => void,
  ) => {
    s.setBusyMsg(label);
    s.setErrorMsg('');
    try {
      const plan = await context.run('flowPlan', params);
      await context.run('projectApply', plan.apply);
      if (afterFlowPath) afterFlowPath(plan);
    } catch (e) {
      s.setErrorMsg((e as Error).message);
    } finally {
      s.setBusyMsg('');
    }
  };

  const handleAddNode = (kind: FlowNode['type'], customPos?: [number, number]) => {
    if (!outline) return;
    const node = createStarterNode(
      kind,
      outline.counts.total,
      s.baseScenes[0]?.id ?? context.sceneId,
      s.audioAssets[0]?.id ?? '',
      spineItems[0]?.id ?? 'shot-01',
      customPos,
      s.visualAssets[0]?.id ?? '',
    );
    const role =
      outline.isGraph || isPipelineOnlyNodeType(kind)
        ? 'graph'
        : kind === 'broll-overlay'
          ? 'overlay'
          : 'spine';
    void runDirectPlanAndApply(
      '正在新增流水线节点…',
      { flowPath: outline.flowPath, action: { op: 'upsertNode', node, role } },
      () => {
        s.setSelectedNodeId(String(node.id));
        s.setInspectorTab('capsule');
      },
    );
  };

  const handleExecuteGenJob = async (
    nodeId: string,
    options: { itemId?: string; allUnbaked?: boolean },
  ) => {
    if (!outline) return;
    s.setBusyMsg(options.allUnbaked ? '正在批量执行未烘焙镜头…' : '正在提交生成任务…');
    s.setErrorMsg('');
    try {
      const targetItem = outline.items.find((it) => it.id === nodeId);
      const wfPath = targetItem?.bakeSummary?.workflow;
      const res = await context.run('workflowExecute', {
        flowPath: outline.flowPath,
        nodeId,
        ...(wfPath ? { workflowPath: wfPath } : {}),
        ...(options.itemId ? { itemId: options.itemId } : {}),
        ...(options.allUnbaked ? { allUnbaked: true } : {}),
      });
      if (res?.takes?.[0]?.takeId) {
        s.setActiveWorkflowModal({
          nodeId,
          workflowPath: wfPath,
          itemId: options.itemId,
          slot: targetItem?.type === 'gen-tts' ? 'voice' : 'visual',
        });
      }
      await s.loadOutline(outline.flowPath);
    } catch (e) {
      s.setErrorMsg((e as Error).message);
    } finally {
      s.setBusyMsg('');
    }
  };

  if (s.activeWorkflowModal) {
    return (
      <div className="flow-panel">
        <PanelIntro title="生成配方导入与语义槽位映射器 (Recipe & Slot Mapper)">
          导入你在 ComfyUI 调好的 API/Web JSON 或带工作流 PNG，仅绑定正向词、参考图、种子等高层语义槽位，无需在 Vmotion 内手工拉连底层采样器算子。
        </PanelIntro>
        <ComfyGraphCanvas
          context={context}
          initialWorkflowPath={s.activeWorkflowModal.workflowPath}
          flowPath={outline?.flowPath}
          flowNodeId={s.activeWorkflowModal.nodeId ?? (s.selectedNodeId || undefined)}
          flowItemId={s.activeWorkflowModal.itemId}
          slot={s.activeWorkflowModal.slot}
          onBack={() => s.setActiveWorkflowModal(null)}
          onAccepted={() => {
            s.setActiveWorkflowModal(null);
            if (outline?.flowPath) void s.loadOutline(outline.flowPath);
          }}
        />
      </div>
    );
  }

  if (!s.selectedFlowPath || !outline) {
    return (
      <>
        <FlowEmptyState
          projectName={context.snapshot.project.name}
          firstSceneId={s.baseScenes[0]?.id ?? context.sceneId}
          activeSeqId={s.activeSeq?.id}
          activeSeqName={s.activeSeq?.name}
          busyMsg={s.busyMsg}
          errorMsg={s.errorMsg}
          onRunAction={(label, params, after) => void runDirectPlanAndApply(label, params, after)}
          onFlowCreated={(flowPath, starterNodeId) => {
            if (flowPath) s.setSelectedFlowPath(flowPath);
            if (starterNodeId) s.setSelectedNodeId(starterNodeId);
          }}
          onOpenComfyCanvas={() =>
            s.setActiveWorkflowModal({ workflowPath: s.workflowFiles[0], slot: 'visual' })
          }
          onOpenTemplateModal={(tab) => s.setTemplateModalTab(tab)}
        />
        {s.templateModalTab && (
          <FlowTemplateModal
            context={context}
            initialTab={s.templateModalTab}
            activeSeqId={s.activeSeq?.id}
            onClose={() => s.setTemplateModalTab(null)}
            onImported={(fp) => {
              s.setTemplateModalTab(null);
              s.setSelectedFlowPath(fp);
            }}
          />
        )}
      </>
    );
  }

  const isMountedOnActive = Boolean(
    s.activeSeq && outline.mountedSequences.includes(s.activeSeq.id),
  );

  return (
    <div className="flow-panel">
      <PanelIntro title="全片级自由创作流水线画布 (Scene-Flow Pipeline)">
        分镜脚本表、风格/音色/包装锁、生成模型与可编程 JSX 场景在同一张 2D 自由画布上连接，修改任意节点后自动实时重算下方时间轴。
      </PanelIntro>

      <FlowToolbar
        selectedFlowPath={s.selectedFlowPath}
        flowFiles={s.flowFiles}
        onSelectFlowPath={s.setSelectedFlowPath}
        outline={outline}
        activeSeqId={s.activeSeq?.id}
        activeSeqName={s.activeSeq?.name}
        isMountedOnActive={isMountedOnActive}
        busyMsg={s.busyMsg}
        onRunAction={(label, params, after) => void runDirectPlanAndApply(label, params, after)}
        onAddNode={(kind) => handleAddNode(kind)}
        onOpenComfyCanvas={() =>
          s.setActiveWorkflowModal({
            nodeId: s.selectedNodeId || undefined,
            workflowPath:
              s.draftNode &&
              (s.draftNode.type === 'gen-image' ||
                s.draftNode.type === 'gen-video' ||
                s.draftNode.type === 'gen-tts')
                ? s.draftNode.engine.workflow
                : s.workflowFiles[0],
            slot: s.draftNode?.type === 'gen-tts' ? 'voice' : 'visual',
          })
        }
        onOpenTemplateModal={(tab) => s.setTemplateModalTab(tab)}
        onOpenEpisodeFill={() => s.setInspectorTab('episode')}
      />

      {s.errorMsg && (
        <p className="studio-error" role="alert">
          {s.errorMsg}
        </p>
      )}

      <div className="flow-workspace-grid">
        <FlowFreeformCanvas
          outline={outline}
          selectedNodeId={s.selectedNodeId}
          activeItemByNode={s.activeItemByNode}
          onChangeActiveItem={(nid, iid) =>
            s.setActiveItemByNode((prev) => ({ ...prev, [nid]: iid }))
          }
          playheadNodeId={s.playheadNodeId}
          busyMsg={s.busyMsg}
          onSelectNode={(id) => {
            s.setSelectedNodeId(id);
            s.setInspectorTab('capsule');
          }}
          onToggleLock={(nodeId, nextLocked) =>
            void runDirectPlanAndApply('正在切换节点锁定状态…', {
              flowPath: outline.flowPath,
              action: { op: 'patchNode', nodeId, patch: { locked: nextLocked } },
            })
          }
          onLayoutNodes={(positions) =>
            void runDirectPlanAndApply('正在保存画布坐标…', {
              flowPath: outline.flowPath,
              action: { op: 'layoutNodes', positions },
            })
          }
          onConnectPorts={(fromNode, fromPort, toNode, toPort) =>
            void runDirectPlanAndApply('正在建立语义连线…', {
              flowPath: outline.flowPath,
              action: { op: 'connect', fromNode, fromPort, toNode, toPort },
            })
          }
          onDisconnectEdge={(edge) =>
            void runDirectPlanAndApply('正在断开连线…', {
              flowPath: outline.flowPath,
              action: { op: 'disconnect', edgeId: edge.id },
            })
          }
          onQuickCreateConnectedNode={async (args) => {
            const node = createStarterNode(
              args.kind,
              outline.counts.total,
              s.baseScenes[0]?.id ?? context.sceneId,
              s.audioAssets[0]?.id ?? '',
              'shot-01',
              args.pos,
              s.visualAssets[0]?.id ?? '',
            );
            const newNodeId = String(node.id);
            s.setBusyMsg('正在创建节点并自动连线…');
            s.setErrorMsg('');
            try {
              const p1 = await context.run('flowPlan', {
                flowPath: outline.flowPath,
                action: { op: 'upsertNode', node, role: 'graph' },
              });
              await context.run('projectApply', p1.apply);
              const connAction =
                args.direction === 'from-output'
                  ? {
                      op: 'connect',
                      fromNode: args.existingNodeId,
                      fromPort: args.existingPort,
                      toNode: newNodeId,
                      toPort: args.newNodePort,
                    }
                  : {
                      op: 'connect',
                      fromNode: newNodeId,
                      fromPort: args.newNodePort,
                      toNode: args.existingNodeId,
                      toPort: args.existingPort,
                    };
              const p2 = await context.run('flowPlan', {
                flowPath: outline.flowPath,
                action: connAction,
              });
              await context.run('projectApply', p2.apply);
              s.setSelectedNodeId(newNodeId);
              s.setInspectorTab('capsule');
            } catch (e) {
              s.setErrorMsg((e as Error).message);
            } finally {
              s.setBusyMsg('');
            }
          }}
          onOpenRecipeMapper={(nodeId, wfPath, itemId) =>
            s.setActiveWorkflowModal({
              nodeId,
              workflowPath: wfPath,
              itemId,
              slot:
                outline.items.find((it) => it.id === nodeId)?.type === 'gen-tts'
                  ? 'voice'
                  : 'visual',
            })
          }
          onRunSingleItem={(nodeId, itemId) => void handleExecuteGenJob(nodeId, { itemId })}
          onMoveLegacySpine={(nodeId, delta) => {
            const ids = spineItems.map((it) => it.id);
            const idx = ids.indexOf(nodeId);
            const target = idx + delta;
            if (idx < 0 || target < 0 || target >= ids.length) return;
            const next = [...ids];
            const [moved] = next.splice(idx, 1);
            next.splice(target, 0, moved);
            void runDirectPlanAndApply('正在重排镜头…', {
              flowPath: outline.flowPath,
              action: { op: 'reorder', spine: next },
            });
          }}
          onRestoreLegacyDraft={(item) => {
            const nextRole = item.type === 'broll-overlay' ? 'overlay' : 'spine';
            void runDirectPlanAndApply('正在接入胶囊…', {
              flowPath: outline.flowPath,
              action:
                nextRole === 'spine'
                  ? { op: 'reorder', spine: [...spineItems.map((sItem) => sItem.id), item.id] }
                  : { op: 'reorder', overlays: [...overlayItems.map((o) => o.id), item.id] },
            });
          }}
        />

        <FlowCapsuleInspector
          context={context}
          outline={outline}
          spineItems={spineItems}
          inspectorTab={s.inspectorTab}
          setInspectorTab={s.setInspectorTab}
          draftNode={s.draftNode}
          setDraftNode={s.setDraftNode}
          draftNodeFile={s.draftNodeFile}
          varsDraft={s.varsDraft}
          setVarsDraft={s.setVarsDraft}
          newVarKey={s.newVarKey}
          setNewVarKey={s.setNewVarKey}
          newVarVal={s.newVarVal}
          setNewVarVal={s.setNewVarVal}
          soundBedDraft={s.soundBedDraft}
          setSoundBedDraft={s.setSoundBedDraft}
          previewPng={s.previewPng}
          setPreviewPng={s.setPreviewPng}
          previewLocalSec={s.previewLocalSec}
          setPreviewLocalSec={s.setPreviewLocalSec}
          busyMsg={s.busyMsg}
          setBusyMsg={s.setBusyMsg}
          setErrorMsg={s.setErrorMsg}
          baseScenes={s.baseScenes}
          componentFiles={s.componentFiles}
          workflowFiles={s.workflowFiles}
          visualAssets={s.visualAssets}
          audioAssets={s.audioAssets}
          boundVisualWorkflow={s.boundVisualWorkflow}
          workflowDrawerOpen={s.workflowDrawerOpen}
          setWorkflowDrawerOpen={s.setWorkflowDrawerOpen}
          onOpenWorkflowModal={(workflowPath, slot, itemId) =>
            s.setActiveWorkflowModal({
              nodeId: s.selectedNodeId || undefined,
              workflowPath,
              slot,
              itemId,
            })
          }
          onExecuteGenJob={(nodeId, opts) => void handleExecuteGenJob(nodeId, opts)}
          onReloadOutline={() => void s.loadOutline(outline.flowPath)}
          onMoveCapsuleToDraftShelf={(nodeId) =>
            void runDirectPlanAndApply(
              '正在移出胶囊…',
              { flowPath: outline.flowPath, action: { op: 'removeNode', nodeId, deleteFile: false } },
              () => s.setSelectedNodeId(outline.items[0]?.id ?? ''),
            )
          }
          onDeleteNode={(nodeId) =>
            void runDirectPlanAndApply(
              '正在删除节点…',
              { flowPath: outline.flowPath, action: { op: 'removeNode', nodeId, deleteFile: true } },
              () => s.setSelectedNodeId(outline.items.find((it) => it.id !== nodeId)?.id ?? ''),
            )
          }
        />
      </div>

      {s.templateModalTab && (
        <FlowTemplateModal
          context={context}
          initialTab={s.templateModalTab}
          activeFlowPath={outline.flowPath}
          activeFlowId={outline.flowId}
          activeFlowName={outline.name}
          activeSeqId={s.activeSeq?.id}
          onClose={() => s.setTemplateModalTab(null)}
          onImported={(fp) => {
            s.setTemplateModalTab(null);
            s.setSelectedFlowPath(fp);
          }}
        />
      )}
    </div>
  );
}
