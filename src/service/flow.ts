import { performance } from 'node:perf_hooks';
import { z } from 'zod';
import {
  sceneSchema,
  sequenceSchema,
  VmotionError,
  type Operation,
  type Project,
  type Scene,
  type Sequence,
  type Snapshot,
} from '../core/model.js';
import type { FileEdit } from '../core/file-edits.js';
import {
  arePipelinePortsCompatible,
  detectPipelineCycle,
  flowDocumentSchema,
  flowIdSchema,
  flowNodeIdSchema,
  flowNodeSchema,
  flowSoundBedSchema,
  getPipelineNodeDescriptor,
  isPipelineOnlyNodeType,
  pipelineEdgeSchema,
  pipelineEpisodeInputSchema,
  pipelineGroupSchema,
  pipelinePortNameSchema,
  pipelineViewportSchema,
  scriptSheetItemSchema,
  type FlowNode,
} from '../core/flow-schema.js';
import {
  autoLayoutPipelineNodes,
  buildStarterSeriesPipeline,
} from '../core/pipeline-compiler.js';
import {
  compileFlow,
  compileSingleFlowNode,
  diffFlowCompilations,
  FLOW_TRACK_PREFIX,
  flowNodesDir,
  isVirtualFlowSceneFile,
  resolveFlowBundle,
  type CompiledFlowResult,
} from '../core/flow-compiler.js';
import {
  applyTimelineEditToFlow,
  defaultFlowPath,
  packFlowToSingleFile,
  sequenceToSplitFlow,
  splitFlowToFiles,
  writeNodeToBundleFiles,
  type TimelineFlowEdit,
} from '../core/flow-edit.js';
import { hash, json, validateSnapshot } from './project.js';
import { applyOperations } from './operations.js';
import { builtinCandidate } from './agent-plans.js';
import type { RenderPreviewHost } from './host-types.js';

function baseProjectScenes(snapshot: Snapshot): Scene[] {
  return snapshot.scenes.filter((_, i) => !isVirtualFlowSceneFile(snapshot.project.scenes[i]));
}

export function discoverFlows(snapshot: Snapshot) {
  const mountedByFlow = new Map<string, string[]>();
  for (const seq of snapshot.sequences) {
    if (!seq.flowSource) continue;
    const list = mountedByFlow.get(seq.flowSource) ?? [];
    list.push(seq.id);
    mountedByFlow.set(seq.flowSource, list);
  }
  const flows: Array<{
    flowPath: string;
    id: string;
    name: string;
    split: boolean;
    spineCount: number;
    overlayCount: number;
    draftCount: number;
    mountedSequences: string[];
  }> = [];

  for (const [file, content] of Object.entries(snapshot.files).sort(([a], [b]) =>
    a.localeCompare(b, 'en'),
  )) {
    if (!file.startsWith('components/') || !file.endsWith('.json')) continue;
    if (file.includes('/nodes/') || file.endsWith('.workflow.json')) continue;
    try {
      const parsed = JSON.parse(content);
      if (parsed?.kind !== 'flow') continue;
      const bundle = resolveFlowBundle(
        snapshot.files,
        file,
        snapshot.project,
        baseProjectScenes(snapshot),
      );
      flows.push({
        flowPath: file,
        id: bundle.document.id,
        name: bundle.document.name,
        split: bundle.split,
        spineCount: bundle.document.spine.length,
        overlayCount: bundle.document.overlays.length,
        draftCount: bundle.draftNodeIds.length,
        mountedSequences: mountedByFlow.get(file) ?? [],
      });
    } catch {
      // Invalid flow files are surfaced by project_diagnostics / validateSnapshot.
    }
  }
  return flows;
}

export function resolveTargetFlowPath(
  snapshot: Snapshot,
  flowPath?: string,
  sequenceId?: string,
): { flowPath: string; sequence?: Sequence } {
  if (flowPath) {
    const normalized = flowPath.replace(/\\/g, '/');
    const seq = sequenceId
      ? snapshot.sequences.find((s) => s.id === sequenceId)
      : snapshot.sequences.find((s) => s.flowSource === normalized);
    return { flowPath: normalized, sequence: seq };
  }
  const targetSeqId = sequenceId ?? snapshot.project.activeSequence;
  const seq = snapshot.sequences.find((s) => s.id === targetSeqId);
  if (seq?.flowSource) {
    return { flowPath: seq.flowSource, sequence: seq };
  }
  const all = discoverFlows(snapshot);
  if (all.length === 1) {
    return { flowPath: all[0].flowPath, sequence: seq };
  }
  throw new VmotionError(
    'FLOW_NOT_FOUND',
    all.length === 0
      ? 'No flow resource exists in this project yet; use flow_plan with op="init" or op="fromSequence"'
      : `Multiple flows exist (${all.map((f) => f.flowPath).join(', ')}); pass flowPath explicitly`,
    { availableFlows: all.map((f) => f.flowPath) },
  );
}

function summarizeNode(node: FlowNode): string {
  if (node.type === 'shot') {
    const vis =
      node.visual.kind === 'scene'
        ? `scene:${node.visual.sceneId}`
        : node.visual.kind === 'component'
          ? `component:${node.visual.source}`
          : node.visual.kind === 'asset'
            ? `asset:${node.visual.assetId}`
            : `workflow(${node.visual.modality}):${node.visual.workflow}${node.visual.bakedAssetId ? `->${node.visual.bakedAssetId}` : ' [pending]'}`;
    const voice = !node.voice
      ? ''
      : node.voice.kind === 'asset'
        ? ` + voice:${node.voice.assetId}`
        : ` + tts(${node.voice.provider})${node.voice.bakedAssetId ? `->${node.voice.bakedAssetId}` : ' [est]'}`;
    return `${vis} [${node.timing.mode}]${voice}`;
  }
  if (node.type === 'transcript-cut') {
    const keepSet = node.keepIds ? new Set(node.keepIds) : undefined;
    const kept = node.segments.filter((s) => (keepSet ? keepSet.has(s.id) : s.keep)).length;
    return `transcript:${node.assetId} (${kept}/${node.segments.length} kept)`;
  }
  if (node.type === 'beat-cut') {
    return `beat-cut:${node.soundAssetId} (${node.items.length} cuts, every ${node.beatsPerCut} beat(s))`;
  }
  if (node.type === 'broll-overlay') {
    return `broll->${node.anchor.nodeId}${node.anchor.segmentId ? `#${node.anchor.segmentId}` : ''} (+${node.anchor.offsetSeconds}s)`;
  }
  if (node.type === 'script-sheet') {
    return `分镜表 · ${node.items.length} 条镜头`;
  }
  if (node.type === 'media-source') {
    return `素材源(${node.mediaKind}) · ${node.assetIds.length} 项`;
  }
  if (node.type === 'style-card') {
    const refs = node.referenceAssetIds.length ? ` · ${node.referenceAssetIds.length} 参考图` : '';
    return `画风锁${refs}${node.promptPrefix ? ` · ${node.promptPrefix.slice(0, 28)}` : ''}`;
  }
  if (node.type === 'voice-profile') {
    return `音色锁 · ${node.provider}:${node.voicePreset} (${node.speed}x)`;
  }
  if (node.type === 'brand-pack') {
    return `包装锁 · 字幕:${node.subtitle.mode} · ${node.defaultTiming.mode}`;
  }
  if (node.type === 'sound-bed') {
    return `BGM锁 · ${node.bed.assetId}${node.bed.ducking?.enabled ? ' (闪避)' : ''}`;
  }
  if (node.type === 'gen-image' || node.type === 'gen-video' || node.type === 'gen-tts') {
    const baked = Object.keys(node.bakedItems).length;
    return `${node.type}(${node.engine.backend})${node.engine.workflow ? `:${node.engine.workflow}` : ''}${baked ? ` · 已烘焙 ${baked}` : ''}`;
  }
  if (node.type === 'scene-render') {
    return node.target.kind === 'scene'
      ? `动态场景 · ${node.target.sceneId}`
      : `JSX组件 · ${node.target.source}`;
  }
  if (node.type === 'shot-compose') {
    return `镜头与字幕组装${node.timing ? ` [${node.timing.mode}]` : ''}`;
  }
  return `成片序列输出 · ${node.segmentCount} 段插槽`;
}

export const flowOutlineSchema = z
  .object({
    flowPath: z.string().min(1).max(300).optional(),
    sequenceId: z.string().min(1).max(200).optional(),
    listAll: z.boolean().default(false),
    offset: z.number().int().nonnegative().default(0),
    limit: z.number().int().min(1).max(200).default(50),
    includeVariables: z.boolean().default(true),
  })
  .strict();

export function flowOutline(snapshot: Snapshot, raw: unknown) {
  const req = flowOutlineSchema.parse(raw ?? {});
  const allFlows = discoverFlows(snapshot);
  if (req.listAll || (!req.flowPath && !req.sequenceId && allFlows.length === 0)) {
    return {
      revision: snapshot.revision,
      flows: allFlows,
      totalFlows: allFlows.length,
    };
  }
  const { flowPath } = resolveTargetFlowPath(snapshot, req.flowPath, req.sequenceId);
  const baseScenes = baseProjectScenes(snapshot);
  const bundle = resolveFlowBundle(snapshot.files, flowPath, snapshot.project, baseScenes);
  const compiled = compileFlow(bundle, {
    project: snapshot.project,
    scenes: baseScenes,
    files: snapshot.files,
  });
  const placementMap = new Map(compiled.placements.map((p) => [p.nodeId, p]));
  const placementsBySource = new Map<string, typeof compiled.placements>();
  for (const p of compiled.placements) {
    const srcId = p.sourceNodeId ?? p.nodeId;
    const list = placementsBySource.get(srcId) ?? [];
    list.push(p);
    placementsBySource.set(srcId, list);
  }
  const graphIds = [...bundle.entries.keys()].filter(
    (id) => bundle.entries.get(id)?.role === 'graph',
  );
  const orderedIds = [
    ...bundle.document.spine,
    ...bundle.document.overlays,
    ...graphIds,
    ...bundle.draftNodeIds,
  ];
  const pageIds = orderedIds.slice(req.offset, req.offset + req.limit);
  let unbakedVisual = 0;
  let unbakedVoice = 0;
  for (const e of bundle.entries.values()) {
    if (e.unbaked.visual) unbakedVisual++;
    if (e.unbaked.voice) unbakedVoice++;
  }

  return {
    revision: snapshot.revision,
    flowPath: bundle.flowPath,
    flowId: bundle.document.id,
    name: bundle.document.name,
    isGraph: bundle.isGraph,
    split: bundle.split,
    nodesDir: bundle.nodesDir,
    mountedSequences: snapshot.sequences
      .filter((s) => s.flowSource === bundle.flowPath)
      .map((s) => s.id),
    durationFrames: compiled.durationFrames,
    durationSeconds: compiled.durationSeconds,
    counts: {
      total: orderedIds.length,
      spine: bundle.document.spine.length,
      overlays: bundle.document.overlays.length,
      graph: graphIds.length,
      drafts: bundle.draftNodeIds.length,
      edges: bundle.document.edges.length,
      unbakedVisual,
      unbakedVoice,
    },
    ...(bundle.isGraph
      ? {
          edges: bundle.document.edges,
          groups: bundle.document.groups,
          ...(bundle.document.viewport ? { viewport: bundle.document.viewport } : {}),
          ...(bundle.document.episodeInputs.length > 0
            ? { episodeInputs: bundle.document.episodeInputs }
            : {}),
          ...(bundle.document.templateOrigin
            ? { templateOrigin: bundle.document.templateOrigin }
            : {}),
        }
      : {}),
    ...(bundle.document.soundBed
      ? {
          soundBed: {
            assetId: bundle.document.soundBed.assetId,
            volume: bundle.document.soundBed.volume,
            ducking: Boolean(bundle.document.soundBed.ducking?.enabled),
          },
        }
      : {}),
    ...(req.includeVariables ? { variables: bundle.document.variables } : {}),
    offset: req.offset,
    hasMore: req.offset + pageIds.length < orderedIds.length,
    items: pageIds.map((id) => {
      const entry = bundle.entries.get(id)!;
      const directPlacement = placementMap.get(id);
      const sourcePlacements = placementsBySource.get(id);
      const firstP = directPlacement ?? sourcePlacements?.[0];
      const lastP = directPlacement ?? sourcePlacements?.at(-1);
      const descriptor = getPipelineNodeDescriptor(
        entry.node as { type: string; segmentCount?: number },
      );
      const bakeRep = compiled.bakeReports?.[id];
      return {
        id,
        role: entry.role,
        type: entry.node.type,
        name: entry.node.name ?? id,
        enabled: entry.node.enabled,
        locked: entry.node.locked,
        ...(entry.node.pos ? { pos: entry.node.pos } : {}),
        ...(entry.node.chapter ? { chapter: entry.node.chapter } : {}),
        file: entry.file,
        ports: {
          category: descriptor.category,
          badge: descriptor.badge,
          inputs: descriptor.inputs,
          outputs: descriptor.outputs,
        },
        ...(firstP && lastP
          ? {
              startSeconds: Number(firstP.startSeconds.toFixed(3)),
              endSeconds: Number(lastP.endSeconds.toFixed(3)),
              startFrame: firstP.startFrame,
              durationFrames: Math.max(1, lastP.endFrame - firstP.startFrame),
              ...(sourcePlacements && sourcePlacements.length > 1
                ? {
                    itemSpans: sourcePlacements.slice(0, 64).map((sp) => ({
                      itemId: sp.itemId ?? sp.nodeId,
                      startFrame: sp.startFrame,
                      endFrame: sp.endFrame,
                      startSeconds: Number(sp.startSeconds.toFixed(3)),
                      endSeconds: Number(sp.endSeconds.toFixed(3)),
                    })),
                  }
                : {}),
            }
          : {}),
        ...(bakeRep
          ? {
              bakeSummary: {
                modality: bakeRep.modality,
                backend: bakeRep.backend,
                ...(bakeRep.workflow ? { workflow: bakeRep.workflow } : {}),
                totalItems: bakeRep.totalItems,
                bakedCount: bakeRep.bakedCount,
                unbakedItemIds: bakeRep.unbakedItemIds,
                items: bakeRep.items.slice(0, 32).map((it) => ({
                  itemId: it.itemId,
                  label: it.label,
                  isBaked: it.isBaked,
                  ...(it.bakedAssetId ? { bakedAssetId: it.bakedAssetId } : {}),
                  composedPrompt: it.composedPrompt.slice(0, 160),
                })),
              },
            }
          : {}),
        contentHash: entry.contentHash,
        unbaked: entry.unbaked,
        summary: summarizeNode(entry.node),
      };
    }),
  };
}

export const flowFocusSchema = z
  .object({
    flowPath: z.string().min(1).max(300).optional(),
    sequenceId: z.string().min(1).max(200).optional(),
    nodeId: flowNodeIdSchema.optional(),
    atFrame: z.number().int().nonnegative().optional(),
    atSeconds: z.number().finite().nonnegative().optional(),
    neighbors: z.number().int().min(0).max(3).default(1),
  })
  .strict();

export function flowFocus(snapshot: Snapshot, raw: unknown) {
  const req = flowFocusSchema.parse(raw ?? {});
  const { flowPath } = resolveTargetFlowPath(snapshot, req.flowPath, req.sequenceId);
  const baseScenes = baseProjectScenes(snapshot);
  const bundle = resolveFlowBundle(snapshot.files, flowPath, snapshot.project, baseScenes);
  const compiled = compileFlow(bundle, {
    project: snapshot.project,
    scenes: baseScenes,
    files: snapshot.files,
  });

  let targetId = req.nodeId;
  let activeItemId: string | undefined;
  let querySeconds: number | undefined = req.atSeconds;
  if (!targetId) {
    if (req.atFrame !== undefined) {
      querySeconds = (req.atFrame * snapshot.project.fps.den) / snapshot.project.fps.num;
    }
    if (querySeconds !== undefined) {
      const spineHit = compiled.placements
        .filter(
          (p) => p.role === 'spine' && querySeconds! >= p.startSeconds && querySeconds! < p.endSeconds,
        )
        .at(-1);
      const anyHit =
        spineHit ??
        compiled.placements.find(
          (p) => querySeconds! >= p.startSeconds && querySeconds! <= p.endSeconds,
        ) ??
        compiled.placements.at(-1);
      targetId = anyHit?.sourceNodeId ?? anyHit?.nodeId;
      activeItemId = anyHit?.itemId;
    } else {
      targetId =
        bundle.document.spine[0] ??
        bundle.document.overlays[0] ??
        [...bundle.entries.keys()][0] ??
        bundle.draftNodeIds[0];
    }
  }
  if (!targetId) {
    throw new VmotionError('FLOW_EMPTY', `Flow "${flowPath}" has no nodes to focus`, { flowPath });
  }
  const entry = bundle.entries.get(targetId);
  if (!entry) {
    throw new VmotionError('FLOW_MISSING_NODE', `Flow node "${targetId}" does not exist`, {
      flowPath,
      nodeId: targetId,
    });
  }
  const placement =
    compiled.placements.find((p) => p.nodeId === targetId) ??
    compiled.placements.find(
      (p) => p.sourceNodeId === targetId && (!activeItemId || p.itemId === activeItemId),
    );
  const spineIdx = bundle.document.spine.indexOf(targetId);
  const prevIds =
    spineIdx > 0
      ? bundle.document.spine.slice(Math.max(0, spineIdx - req.neighbors), spineIdx)
      : [];
  const nextIds =
    spineIdx >= 0
      ? bundle.document.spine.slice(spineIdx + 1, spineIdx + 1 + req.neighbors)
      : [];

  const anchoredOverlays = bundle.document.overlays
    .map((oid) => bundle.entries.get(oid)!)
    .filter((e) => e.node.type === 'broll-overlay' && e.node.anchor.nodeId === targetId)
    .map((e) => {
      const n = e.node as Extract<FlowNode, { type: 'broll-overlay' }>;
      return {
        id: n.id,
        file: e.file,
        segmentId: n.anchor.segmentId,
        offsetSeconds: n.anchor.offsetSeconds,
        durationSeconds: n.anchor.durationSeconds,
        summary: summarizeNode(n),
      };
    });

  const rawJson = JSON.stringify(entry.rawNode);
  const resolvedJson = JSON.stringify(entry.node);
  const nodeFileText = snapshot.files[entry.file];

  return {
    revision: snapshot.revision,
    flowPath: bundle.flowPath,
    nodeId: targetId,
    role: entry.role,
    nodeFile: entry.file,
    nodeFileHash: nodeFileText !== undefined ? hash(nodeFileText) : undefined,
    contentHash: entry.contentHash,
    unbaked: entry.unbaked,
    ...(placement
      ? {
          placement: {
            startSeconds: Number(placement.startSeconds.toFixed(4)),
            endSeconds: Number(placement.endSeconds.toFixed(4)),
            startFrame: placement.startFrame,
            endFrame: placement.endFrame,
            durationFrames: placement.durationFrames,
            ...(querySeconds !== undefined
              ? {
                  localSeconds: Number(
                    Math.max(0, querySeconds - placement.startSeconds).toFixed(4),
                  ),
                }
              : {}),
            ...(placement.segmentSpans ? { segmentSpans: placement.segmentSpans } : {}),
          },
        }
      : {}),
    node: entry.rawNode,
    ...(activeItemId ? { activeItemId } : {}),
    ...(compiled.bakeReports?.[targetId] ? { bakeReport: compiled.bakeReports[targetId] } : {}),
    ...(rawJson !== resolvedJson ? { resolvedNode: entry.node } : {}),
    neighbors: {
      previous: prevIds.map((id) => {
        const e = bundle.entries.get(id)!;
        const p = compiled.placements.find((x) => x.nodeId === id);
        return {
          id,
          name: e.node.name ?? id,
          type: e.node.type,
          endSeconds: p ? Number(p.endSeconds.toFixed(3)) : undefined,
          summary: summarizeNode(e.node),
        };
      }),
      next: nextIds.map((id) => {
        const e = bundle.entries.get(id)!;
        const p = compiled.placements.find((x) => x.nodeId === id);
        return {
          id,
          name: e.node.name ?? id,
          type: e.node.type,
          startSeconds: p ? Number(p.startSeconds.toFixed(3)) : undefined,
          transitionIn:
            e.node.type === 'shot' || e.node.type === 'transcript-cut' || e.node.type === 'beat-cut'
              ? e.node.transitionIn
              : undefined,
          summary: summarizeNode(e.node),
        };
      }),
      anchoredOverlays,
    },
  };
}

const timelineFlowEditSchema: z.ZodType<TimelineFlowEdit> = z.discriminatedUnion('op', [
  z
    .object({
      op: z.literal('trimNode'),
      nodeId: flowNodeIdSchema,
      durationFrames: z.number().int().positive().max(216000).optional(),
      durationSeconds: z.number().finite().positive().max(3600).optional(),
      sourceInSeconds: z.number().finite().nonnegative().max(7200).optional(),
    })
    .strict(),
  z
    .object({
      op: z.literal('reorderSpine'),
      spine: z.array(flowNodeIdSchema).max(500),
    })
    .strict(),
  z
    .object({
      op: z.literal('moveOverlay'),
      nodeId: flowNodeIdSchema,
      anchorNodeId: flowNodeIdSchema,
      segmentId: z.string().min(1).max(120).optional(),
      offsetSeconds: z.number().finite().nonnegative().max(3600),
      durationSeconds: z.number().finite().positive().max(3600).optional(),
    })
    .strict(),
  z
    .object({
      op: z.literal('toggleNode'),
      nodeId: flowNodeIdSchema,
      enabled: z.boolean(),
    })
    .strict(),
]);

const flowNodeTypeEnumSchema = z.enum([
  'shot',
  'transcript-cut',
  'beat-cut',
  'broll-overlay',
  'script-sheet',
  'media-source',
  'style-card',
  'voice-profile',
  'brand-pack',
  'sound-bed',
  'gen-image',
  'gen-video',
  'gen-tts',
  'scene-render',
  'shot-compose',
  'sequence-out',
]);

/**
 * Compact JSON-Schema input wrapper for MCP `flow_plan` (`< 9 kB` instead of inlining all 16 node
 * union branches twice), while delegating 100% strict validation to `flowNodeSchema`.
 */
const flowNodeInputSchema = z
  .object({
    id: flowNodeIdSchema,
    type: flowNodeTypeEnumSchema,
    name: z.string().min(1).max(240).optional(),
    pos: z.tuple([z.number().finite(), z.number().finite()]).optional(),
    locked: z.boolean().optional(),
    enabled: z.boolean().optional(),
  })
  .passthrough()
  .superRefine((val, ctx) => {
    const res = flowNodeSchema.safeParse(val);
    if (!res.success) {
      for (const issue of res.error.issues) ctx.addIssue(issue);
    }
  });

const rawFlowPlanActionSchema = z.discriminatedUnion('op', [
  z
    .object({
      op: z.literal('init'),
      flowId: flowIdSchema,
      name: z.string().min(1).max(240).optional(),
      preset: z.enum(['series-pipeline', 'blank-canvas', 'linear']).optional(),
      split: z.boolean().default(true),
      mountSequenceId: z.string().min(1).max(200).optional(),
      variables: z.record(z.union([z.string(), z.number().finite(), z.boolean()])).default({}),
      soundBed: flowSoundBedSchema.optional(),
      nodes: z.array(flowNodeInputSchema).max(500).default([]),
      spine: z.array(flowNodeIdSchema).max(500).optional(),
      overlays: z.array(flowNodeIdSchema).max(200).optional(),
      edges: z.array(pipelineEdgeSchema).max(2000).optional(),
      groups: z.array(pipelineGroupSchema).max(64).optional(),
      episodeInputs: z.array(pipelineEpisodeInputSchema).max(64).optional(),
    })
    .strict(),
  z
    .object({
      op: z.literal('fromSequence'),
      sequenceId: z.string().min(1).max(200).optional(),
      flowId: flowIdSchema.optional(),
      split: z.boolean().default(true),
      mount: z.boolean().default(true),
    })
    .strict(),
  z
    .object({
      op: z.literal('upsertNode'),
      node: flowNodeInputSchema,
      role: z.enum(['spine', 'overlay', 'graph', 'draft']).optional(),
      index: z.number().int().nonnegative().optional(),
      afterNodeId: flowNodeIdSchema.optional(),
    })
    .strict(),
  z
    .object({
      op: z.literal('patchNode'),
      nodeId: flowNodeIdSchema,
      patch: z.record(z.unknown()),
    })
    .strict(),
  z
    .object({
      op: z.literal('removeNode'),
      nodeId: flowNodeIdSchema,
      deleteFile: z.boolean().default(true),
    })
    .strict(),
  z
    .object({
      op: z.literal('connect'),
      edgeId: flowNodeIdSchema.optional(),
      fromNode: flowNodeIdSchema,
      fromPort: pipelinePortNameSchema,
      toNode: flowNodeIdSchema,
      toPort: pipelinePortNameSchema,
      appendMulti: z.boolean().default(false),
    })
    .strict(),
  z
    .object({
      op: z.literal('disconnect'),
      edgeId: flowNodeIdSchema.optional(),
      fromNode: flowNodeIdSchema.optional(),
      fromPort: pipelinePortNameSchema.optional(),
      toNode: flowNodeIdSchema.optional(),
      toPort: pipelinePortNameSchema.optional(),
    })
    .strict(),
  z
    .object({
      op: z.literal('layoutNodes'),
      positions: z
        .record(z.tuple([z.number().finite(), z.number().finite()]))
        .optional(),
      autoLayout: z.boolean().default(false),
      groups: z.array(pipelineGroupSchema).max(64).optional(),
      viewport: pipelineViewportSchema.optional(),
    })
    .strict(),
  z
    .object({
      op: z.literal('setEpisodeInputs'),
      episodeInputs: z.array(pipelineEpisodeInputSchema).max(64),
    })
    .strict(),
  z
    .object({
      op: z.literal('fillEpisode'),
      values: z.record(z.unknown()),
      clearEpisodeBakes: z.boolean().default(true),
    })
    .strict(),
  z
    .object({
      op: z.literal('reorder'),
      spine: z.array(flowNodeIdSchema).max(500).optional(),
      overlays: z.array(flowNodeIdSchema).max(200).optional(),
    })
    .strict(),
  z
    .object({
      op: z.literal('setVariables'),
      variables: z.record(z.union([z.string(), z.number().finite(), z.boolean(), z.null()])),
      merge: z.boolean().default(true),
    })
    .strict(),
  z
    .object({
      op: z.literal('setSoundBed'),
      soundBed: flowSoundBedSchema.nullable(),
    })
    .strict(),
  z
    .object({
      op: z.literal('mountSequence'),
      sequenceId: z.string().min(1).max(200).optional(),
      unmount: z.boolean().default(false),
    })
    .strict(),
  z
    .object({
      op: z.literal('timelineEdit'),
      edit: timelineFlowEditSchema,
    })
    .strict(),
  z
    .object({
      op: z.literal('split'),
    })
    .strict(),
  z
    .object({
      op: z.literal('pack'),
      targetPath: z.string().min(1).max(300).optional(),
    })
    .strict(),
  z
    .object({
      op: z.literal('bakeSequence'),
      sequenceId: z.string().min(1).max(200).optional(),
      keepFlowFiles: z.boolean().default(true),
    })
    .strict(),
]);
export const flowPlanActionSchema = rawFlowPlanActionSchema as unknown as z.ZodType<
  z.output<typeof rawFlowPlanActionSchema>,
  z.ZodTypeDef,
  z.input<typeof rawFlowPlanActionSchema>
>;

export const flowPlanSchema = z
  .object({
    revision: z.string().optional(),
    flowPath: z.string().min(1).max(300).optional(),
    sequenceId: z.string().min(1).max(200).optional(),
    action: flowPlanActionSchema,
    operations: z.array(z.record(z.unknown())).max(500).default([]),
    inline: z.boolean().default(false),
  })
  .strict();

function diffToFileEdits(
  beforeFiles: Record<string, string>,
  afterFiles: Record<string, string>,
): FileEdit[] {
  const edits: FileEdit[] = [];
  const allKeys = [...new Set([...Object.keys(beforeFiles), ...Object.keys(afterFiles)])].sort();
  for (const path of allKeys) {
    if (isVirtualFlowSceneFile(path)) continue;
    const prev = beforeFiles[path];
    const next = afterFiles[path];
    if (prev === next) continue;
    if (next === undefined) {
      if (prev !== undefined) {
        edits.push({
          type: 'delete',
          path,
          expectedHash: hash(prev),
        });
      }
    } else {
      edits.push({
        type: 'replace',
        path,
        content: next,
        expectedHash: prev === undefined ? null : hash(prev),
      });
    }
  }
  return edits;
}

export async function flowPlan(root: string, snapshot: Snapshot, raw: unknown) {
  const req = flowPlanSchema.parse(raw);
  if (req.revision && req.revision !== snapshot.revision) {
    throw new VmotionError(
      'REVISION_CONFLICT',
      'Project revision changed before planning flow edit; reload and retry',
      { expected: req.revision, actual: snapshot.revision },
    );
  }

  const preOps = req.operations as Operation[];
  const working = preOps.length
    ? applyOperations(root, snapshot, preOps)
    : structuredClone(snapshot);
  const baseScenes = baseProjectScenes(working);

  let targetFlowPath = req.flowPath?.replace(/\\/g, '/');
  let beforeCompiled: CompiledFlowResult | undefined;
  let nextFiles: Record<string, string> = { ...working.files };
  let summary = '';

  const act = req.action;

  if (act.op === 'init') {
    targetFlowPath = targetFlowPath ?? defaultFlowPath(act.flowId, act.split);
    if (nextFiles[targetFlowPath] !== undefined) {
      throw new VmotionError('DUPLICATE_ID', `Flow "${targetFlowPath}" already exists`, {
        file: targetFlowPath,
      });
    }

    let seedNodes: FlowNode[] = act.nodes.map((n) => flowNodeSchema.parse(n));
    let seedEdges = act.edges ?? [];
    let seedGroups = act.groups ?? [];
    let seedEpisodeInputs = act.episodeInputs ?? [];
    let isPresetGraph = false;

    if (act.preset === 'series-pipeline' && seedNodes.length === 0) {
      const audioAsset = working.project.assets.find((a) => a.type === 'audio');
      const starter = buildStarterSeriesPipeline(act.flowId, act.name ?? act.flowId, {
        introSceneId: baseScenes[0]?.id,
        soundBedAssetId: audioAsset?.id,
      });
      seedNodes = starter.nodes;
      seedEdges = act.edges ?? starter.document.edges;
      seedGroups = act.groups ?? starter.document.groups;
      seedEpisodeInputs = act.episodeInputs ?? starter.document.episodeInputs;
      isPresetGraph = true;
    } else if (act.preset === 'blank-canvas' && seedNodes.length === 0) {
      seedNodes = [
        flowNodeSchema.parse({
          id: 'seq-out',
          type: 'sequence-out',
          name: '成片序列输出',
          pos: [640, 220],
          segmentCount: 3,
        }),
      ];
      isPresetGraph = true;
    }

    const useGraphTopology =
      isPresetGraph ||
      seedEdges.length > 0 ||
      seedNodes.some((n) => isPipelineOnlyNodeType(n.type));

    const inferredSpine = useGraphTopology
      ? (act.spine ?? [])
      : (act.spine ?? seedNodes.filter((n) => n.type !== 'broll-overlay').map((n) => n.id));
    const inferredOverlays = useGraphTopology
      ? (act.overlays ?? [])
      : (act.overlays ?? seedNodes.filter((n) => n.type === 'broll-overlay').map((n) => n.id));

    if (act.split) {
      const nodesDir = flowNodesDir(targetFlowPath);
      for (const node of seedNodes) {
        const parsedNode = flowNodeSchema.parse(node);
        nextFiles[`${nodesDir}/${parsedNode.id}.json`] = json(parsedNode);
      }
      const doc = flowDocumentSchema.parse({
        kind: 'flow',
        version: 1,
        id: act.flowId,
        name: act.name ?? act.flowId,
        spine: inferredSpine,
        overlays: inferredOverlays,
        ...(seedEdges.length > 0 ? { edges: seedEdges } : {}),
        ...(seedGroups.length > 0 ? { groups: seedGroups } : {}),
        ...(seedEpisodeInputs.length > 0 ? { episodeInputs: seedEpisodeInputs } : {}),
        variables: act.variables,
        ...(act.soundBed ? { soundBed: act.soundBed } : {}),
      });
      nextFiles[targetFlowPath] = json(doc);
    } else {
      const inlineNodes = Object.fromEntries(seedNodes.map((n) => [n.id, n]));
      const doc = flowDocumentSchema.parse({
        kind: 'flow',
        version: 1,
        id: act.flowId,
        name: act.name ?? act.flowId,
        spine: inferredSpine,
        overlays: inferredOverlays,
        ...(seedEdges.length > 0 ? { edges: seedEdges } : {}),
        ...(seedGroups.length > 0 ? { groups: seedGroups } : {}),
        ...(seedEpisodeInputs.length > 0 ? { episodeInputs: seedEpisodeInputs } : {}),
        variables: act.variables,
        ...(act.soundBed ? { soundBed: act.soundBed } : {}),
        nodes: inlineNodes,
      });
      nextFiles[targetFlowPath] = json(doc);
    }

    if (act.mountSequenceId) {
      const seqIdx = working.sequences.findIndex((s) => s.id === act.mountSequenceId);
      if (seqIdx < 0) {
        throw new VmotionError(
          'MISSING_SEQUENCE',
          `Sequence "${act.mountSequenceId}" does not exist`,
          { sequenceId: act.mountSequenceId },
        );
      }
      const seqFile = working.project.sequences[seqIdx];
      const diskSeq = sequenceSchema.parse(JSON.parse(nextFiles[seqFile]));
      nextFiles[seqFile] = json({ ...diskSeq, flowSource: targetFlowPath });
    }
    summary = `Initialized ${act.split ? 'split' : 'packed'} flow "${act.flowId}" at ${targetFlowPath}`;
  } else if (act.op === 'fromSequence') {
    const seqId = act.sequenceId ?? req.sequenceId ?? working.project.activeSequence;
    const converted = sequenceToSplitFlow(working, seqId, {
      flowId: act.flowId,
      flowPath: targetFlowPath,
      split: act.split,
      mount: act.mount,
    });
    nextFiles = converted.files;
    targetFlowPath = converted.flowPath;
    summary = `Converted sequence "${seqId}" to ${act.split ? 'split' : 'packed'} flow (${converted.createdNodes.length} nodes)`;
  } else {
    const resolved = resolveTargetFlowPath(working, targetFlowPath, req.sequenceId);
    targetFlowPath = resolved.flowPath;
    const beforeBundle = resolveFlowBundle(nextFiles, targetFlowPath, working.project, baseScenes);
    beforeCompiled = compileFlow(beforeBundle, {
      project: working.project,
      scenes: baseScenes,
      files: nextFiles,
    });

    if (act.op === 'upsertNode') {
      const parsedUpsertNode = flowNodeSchema.parse(act.node);
      const res = writeNodeToBundleFiles(nextFiles, targetFlowPath, parsedUpsertNode, beforeBundle.split);
      nextFiles = res.files;

      const defaultRole =
        beforeBundle.isGraph || isPipelineOnlyNodeType(parsedUpsertNode.type)
          ? 'graph'
          : parsedUpsertNode.type === 'broll-overlay'
            ? 'overlay'
            : 'spine';
      const existingRole = beforeBundle.entries.get(parsedUpsertNode.id)?.role;
      const desiredRole = act.role ?? existingRole ?? defaultRole;

      let nextSpine = beforeBundle.document.spine.filter((id) => id !== parsedUpsertNode.id);
      let nextOverlays = beforeBundle.document.overlays.filter((id) => id !== parsedUpsertNode.id);

      if (desiredRole === 'spine') {
        if (parsedUpsertNode.type === 'broll-overlay' || isPipelineOnlyNodeType(parsedUpsertNode.type)) {
          throw new VmotionError(
            'FLOW_ROLE_MISMATCH',
            `Node "${parsedUpsertNode.id}" of type "${parsedUpsertNode.type}" uses freeform graph ports rather than legacy spine[]`,
          );
        }
        if (beforeBundle.document.spine.includes(parsedUpsertNode.id) && act.index === undefined && !act.afterNodeId) {
          nextSpine = [...beforeBundle.document.spine];
        } else if (act.afterNodeId) {
          const idx = nextSpine.indexOf(act.afterNodeId);
          if (idx < 0) {
            throw new VmotionError(
              'FLOW_MISSING_NODE',
              `afterNodeId "${act.afterNodeId}" is not in spine`,
            );
          }
          nextSpine.splice(idx + 1, 0, parsedUpsertNode.id);
        } else if (act.index !== undefined) {
          nextSpine.splice(Math.min(nextSpine.length, act.index), 0, parsedUpsertNode.id);
        } else {
          nextSpine.push(parsedUpsertNode.id);
        }
      } else if (desiredRole === 'overlay') {
        if (parsedUpsertNode.type !== 'broll-overlay') {
          throw new VmotionError(
            'FLOW_ROLE_MISMATCH',
            `Node "${parsedUpsertNode.id}" of type "${parsedUpsertNode.type}" cannot be placed in overlays[]`,
          );
        }
        if (beforeBundle.document.overlays.includes(parsedUpsertNode.id) && act.index === undefined) {
          nextOverlays = [...beforeBundle.document.overlays];
        } else if (act.index !== undefined) {
          nextOverlays.splice(Math.min(nextOverlays.length, act.index), 0, parsedUpsertNode.id);
        } else {
          nextOverlays.push(parsedUpsertNode.id);
        }
      }

      if (
        JSON.stringify(nextSpine) !== JSON.stringify(beforeBundle.document.spine) ||
        JSON.stringify(nextOverlays) !== JSON.stringify(beforeBundle.document.overlays)
      ) {
        const currentManifest = flowDocumentSchema.parse(JSON.parse(nextFiles[targetFlowPath]));
        nextFiles[targetFlowPath] = json(
          flowDocumentSchema.parse({
            ...currentManifest,
            spine: nextSpine,
            overlays: nextOverlays,
          }),
        );
      }
      summary = `Upserted flow node "${act.node.id}" (${desiredRole}) in ${res.nodeFile}`;
    } else if (act.op === 'patchNode') {
      const existing = beforeBundle.entries.get(act.nodeId);
      if (!existing) {
        throw new VmotionError('FLOW_MISSING_NODE', `Flow node "${act.nodeId}" does not exist`, {
          flowPath: targetFlowPath,
          nodeId: act.nodeId,
        });
      }
      const merged = flowNodeSchema.parse({
        ...existing.rawNode,
        ...act.patch,
        id: act.nodeId,
        kind: 'flow-node',
        version: 1,
      });
      const res = writeNodeToBundleFiles(nextFiles, targetFlowPath, merged, beforeBundle.split);
      nextFiles = res.files;
      summary = `Patched flow node "${act.nodeId}" in ${res.nodeFile}`;
    } else if (act.op === 'removeNode') {
      const existing = beforeBundle.entries.get(act.nodeId);
      if (!existing) {
        throw new VmotionError('FLOW_MISSING_NODE', `Flow node "${act.nodeId}" does not exist`, {
          flowPath: targetFlowPath,
          nodeId: act.nodeId,
        });
      }
      const nextSpine = beforeBundle.document.spine.filter((id) => id !== act.nodeId);
      const nextOverlays = beforeBundle.document.overlays.filter((id) => id !== act.nodeId);
      const nextEdges = beforeBundle.document.edges.filter(
        (e) => e.fromNode !== act.nodeId && e.toNode !== act.nodeId,
      );
      const nextEpisodeInputs = beforeBundle.document.episodeInputs.filter(
        (ep) => ep.nodeId !== act.nodeId,
      );
      const nextInline = beforeBundle.document.nodes
        ? { ...beforeBundle.document.nodes }
        : undefined;
      if (nextInline) delete nextInline[act.nodeId];

      const docObj: Record<string, unknown> = {
        ...beforeBundle.document,
        spine: nextSpine,
        overlays: nextOverlays,
        edges: nextEdges,
        episodeInputs: nextEpisodeInputs,
      };
      if (nextInline && Object.keys(nextInline).length > 0) docObj.nodes = nextInline;
      else delete docObj.nodes;
      nextFiles[targetFlowPath] = json(flowDocumentSchema.parse(docObj));

      if (act.deleteFile && existing.file !== targetFlowPath) {
        delete nextFiles[existing.file];
      }
      summary = `Removed flow node "${act.nodeId}"${act.deleteFile ? '' : ' (kept as draft file)'}`;
    } else if (act.op === 'connect') {
      const srcEntry = beforeBundle.entries.get(act.fromNode);
      const dstEntry = beforeBundle.entries.get(act.toNode);
      if (!srcEntry) {
        throw new VmotionError('FLOW_MISSING_NODE', `Source node "${act.fromNode}" does not exist`);
      }
      if (!dstEntry) {
        throw new VmotionError('FLOW_MISSING_NODE', `Target node "${act.toNode}" does not exist`);
      }
      const srcSpec = getPipelineNodeDescriptor(
        srcEntry.node as { type: string; segmentCount?: number },
      );
      const dstSpec = getPipelineNodeDescriptor(
        dstEntry.node as { type: string; segmentCount?: number },
      );
      const outPort = srcSpec.outputs.find((p) => p.name === act.fromPort);
      const inPort = dstSpec.inputs.find((p) => p.name === act.toPort);
      if (!outPort) {
        throw new VmotionError(
          'FLOW_INVALID_PORT',
          `Node "${act.fromNode}" (${srcEntry.node.type}) has no output port "${act.fromPort}"`,
        );
      }
      if (!inPort) {
        throw new VmotionError(
          'FLOW_INVALID_PORT',
          `Node "${act.toNode}" (${dstEntry.node.type}) has no input port "${act.toPort}"`,
        );
      }
      if (!arePipelinePortsCompatible(outPort.type, inPort.type)) {
        throw new VmotionError(
          'FLOW_PORT_TYPE_MISMATCH',
          `Cannot wire ${outPort.type} (${act.fromNode}.${act.fromPort}) into ${inPort.type} (${act.toNode}.${act.toPort})`,
        );
      }

      const filtered = act.appendMulti
        ? beforeBundle.document.edges.filter(
            (e) =>
              !(
                e.fromNode === act.fromNode &&
                e.fromPort === act.fromPort &&
                e.toNode === act.toNode &&
                e.toPort === act.toPort
              ),
          )
        : beforeBundle.document.edges.filter(
            (e) => !(e.toNode === act.toNode && e.toPort === act.toPort),
          );

      const cleanId =
        act.edgeId ??
        `e-${act.fromNode}-${act.fromPort}-${act.toNode}-${act.toPort}`.replace(
          /[^a-zA-Z0-9_-]/g,
          '-',
        ).slice(0, 76);
      const candidateEdges = [
        ...filtered.filter((e) => e.id !== cleanId),
        {
          id: cleanId,
          fromNode: act.fromNode,
          fromPort: act.fromPort,
          toNode: act.toNode,
          toPort: act.toPort,
        },
      ];
      const cyc = detectPipelineCycle(candidateEdges);
      if (cyc) {
        throw new VmotionError(
          'FLOW_CYCLE',
          `Connecting ${act.fromNode} -> ${act.toNode} would create a cycle: ${cyc.join(' -> ')}`,
        );
      }
      nextFiles[targetFlowPath] = json(
        flowDocumentSchema.parse({
          ...beforeBundle.document,
          edges: candidateEdges,
        }),
      );
      summary = `Connected ${act.fromNode}.${act.fromPort} -> ${act.toNode}.${act.toPort}`;
    } else if (act.op === 'disconnect') {
      const nextEdges = beforeBundle.document.edges.filter((e) => {
        if (act.edgeId && e.id === act.edgeId) return false;
        if (
          !act.edgeId &&
          (!act.fromNode || e.fromNode === act.fromNode) &&
          (!act.fromPort || e.fromPort === act.fromPort) &&
          (!act.toNode || e.toNode === act.toNode) &&
          (!act.toPort || e.toPort === act.toPort)
        ) {
          return false;
        }
        return true;
      });
      nextFiles[targetFlowPath] = json(
        flowDocumentSchema.parse({
          ...beforeBundle.document,
          edges: nextEdges,
        }),
      );
      summary = `Disconnected ${beforeBundle.document.edges.length - nextEdges.length} wire(s)`;
    } else if (act.op === 'layoutNodes') {
      const computedPositions = act.autoLayout
        ? autoLayoutPipelineNodes(
            new Map([...beforeBundle.entries.entries()].map(([id, e]) => [id, e.rawNode])),
            beforeBundle.document.edges,
          )
        : {};
      const mergedPositions = { ...computedPositions, ...(act.positions ?? {}) };
      for (const [nid, pos] of Object.entries(mergedPositions)) {
        const entry = beforeBundle.entries.get(nid);
        if (!entry) continue;
        const updated = flowNodeSchema.parse({
          ...entry.rawNode,
          pos: [Math.round(pos[0]), Math.round(pos[1])],
        });
        nextFiles = writeNodeToBundleFiles(nextFiles, targetFlowPath, updated, beforeBundle.split).files;
      }
      if (act.groups !== undefined || act.viewport !== undefined) {
        const currentManifest = flowDocumentSchema.parse(JSON.parse(nextFiles[targetFlowPath]));
        nextFiles[targetFlowPath] = json(
          flowDocumentSchema.parse({
            ...currentManifest,
            ...(act.groups !== undefined ? { groups: act.groups } : {}),
            ...(act.viewport !== undefined ? { viewport: act.viewport } : {}),
          }),
        );
      }
      summary = act.autoLayout
        ? `Auto-laid out ${Object.keys(mergedPositions).length} pipeline nodes`
        : `Updated canvas layout in ${targetFlowPath}`;
    } else if (act.op === 'setEpisodeInputs') {
      nextFiles[targetFlowPath] = json(
        flowDocumentSchema.parse({
          ...beforeBundle.document,
          episodeInputs: act.episodeInputs,
        }),
      );
      summary = `Configured ${act.episodeInputs.length} episode input slot(s)`;
    } else if (act.op === 'fillEpisode') {
      let updatedCount = 0;
      for (const ep of beforeBundle.document.episodeInputs) {
        if (!Object.hasOwn(act.values, ep.key)) continue;
        const val = act.values[ep.key];
        const targetEntry = beforeBundle.entries.get(ep.nodeId);
        if (!targetEntry) continue;
        let nextNodeObj: Record<string, unknown> = { ...targetEntry.rawNode };
        if (ep.kind === 'script-items' && targetEntry.rawNode.type === 'script-sheet') {
          const parsedItems = z.array(scriptSheetItemSchema).max(500).parse(val);
          nextNodeObj = { ...targetEntry.rawNode, items: parsedItems };
        } else {
          nextNodeObj[ep.field] = val;
        }
        const validated = flowNodeSchema.parse(nextNodeObj);
        nextFiles = writeNodeToBundleFiles(nextFiles, targetFlowPath, validated, beforeBundle.split).files;
        updatedCount++;
      }
      if (act.clearEpisodeBakes) {
        for (const entry of beforeBundle.entries.values()) {
          if (
            (entry.rawNode.type === 'gen-image' ||
              entry.rawNode.type === 'gen-video' ||
              entry.rawNode.type === 'gen-tts') &&
            !entry.rawNode.locked &&
            Object.keys(entry.rawNode.bakedItems).length > 0
          ) {
            const cleared = flowNodeSchema.parse({ ...entry.rawNode, bakedItems: {} });
            nextFiles = writeNodeToBundleFiles(nextFiles, targetFlowPath, cleared, beforeBundle.split).files;
          }
        }
      }
      summary = `Populated ${updatedCount} episode input slot(s) for new episode`;
    } else if (act.op === 'reorder') {
      const nextDoc = flowDocumentSchema.parse({
        ...beforeBundle.document,
        ...(act.spine !== undefined ? { spine: act.spine } : {}),
        ...(act.overlays !== undefined ? { overlays: act.overlays } : {}),
      });
      nextFiles[targetFlowPath] = json(nextDoc);
      summary = `Reordered topology in ${targetFlowPath}`;
    } else if (act.op === 'setVariables') {
      const nextVars = act.merge ? { ...beforeBundle.document.variables } : {};
      for (const [k, v] of Object.entries(act.variables)) {
        if (v === null) delete nextVars[k];
        else nextVars[k] = v;
      }
      const nextDoc = flowDocumentSchema.parse({
        ...beforeBundle.document,
        variables: nextVars,
      });
      nextFiles[targetFlowPath] = json(nextDoc);
      summary = `Updated flow variables in ${targetFlowPath}`;
    } else if (act.op === 'setSoundBed') {
      const docObj: Record<string, unknown> = { ...beforeBundle.document };
      if (act.soundBed === null) delete docObj.soundBed;
      else docObj.soundBed = act.soundBed;
      nextFiles[targetFlowPath] = json(flowDocumentSchema.parse(docObj));
      summary = act.soundBed ? `Set flow soundBed (${act.soundBed.assetId})` : 'Cleared flow soundBed';
    } else if (act.op === 'mountSequence') {
      const seqId = act.sequenceId ?? req.sequenceId ?? working.project.activeSequence;
      const seqIdx = working.sequences.findIndex((s) => s.id === seqId);
      if (seqIdx < 0) {
        throw new VmotionError('MISSING_SEQUENCE', `Sequence "${seqId}" does not exist`, {
          sequenceId: seqId,
        });
      }
      const seqFile = working.project.sequences[seqIdx];
      const diskSeq = sequenceSchema.parse(JSON.parse(nextFiles[seqFile]));
      const nextSeq: Record<string, unknown> = { ...diskSeq };
      if (act.unmount) delete nextSeq.flowSource;
      else nextSeq.flowSource = targetFlowPath;
      nextFiles[seqFile] = json(sequenceSchema.parse(nextSeq));
      summary = act.unmount
        ? `Unmounted flow from sequence "${seqId}"`
        : `Mounted "${targetFlowPath}" onto sequence "${seqId}"`;
    } else if (act.op === 'timelineEdit') {
      const res = applyTimelineEditToFlow(
        nextFiles,
        targetFlowPath,
        act.edit,
        working.project.fps,
      );
      nextFiles = res.files;
      summary = res.summary;
    } else if (act.op === 'split') {
      const res = splitFlowToFiles(nextFiles, targetFlowPath);
      nextFiles = res.files;
      targetFlowPath = res.flowPath;
      summary = `Split flow into ${res.flowPath} + ${res.nodeFiles.length} node capsules`;
    } else if (act.op === 'pack') {
      const res = packFlowToSingleFile(nextFiles, targetFlowPath, act.targetPath);
      nextFiles = res.files;
      targetFlowPath = res.flowPath;
      summary = `Packed flow into single file ${res.flowPath}`;
    } else if (act.op === 'bakeSequence') {
      const seqId = act.sequenceId ?? req.sequenceId ?? working.project.activeSequence;
      const seqIdx = working.sequences.findIndex((s) => s.id === seqId);
      if (seqIdx < 0) {
        throw new VmotionError('MISSING_SEQUENCE', `Sequence "${seqId}" does not exist`, {
          sequenceId: seqId,
        });
      }
      const seqFile = working.project.sequences[seqIdx];
      const manifest = JSON.parse(nextFiles['project.vmotion.json']) as Project;
      const cleanManifestScenes = manifest.scenes.filter((f) => !isVirtualFlowSceneFile(f));
      const sceneIdRemap = new Map<string, string>();

      // Materialize virtual scenes into real scenes/flow-*.json files
      for (const vs of beforeCompiled.virtualScenes) {
        const cleanId = vs.scene.id.replace(/[^a-zA-Z0-9_-]+/g, '-');
        const outSceneFile = `scenes/${cleanId}.json`;
        const bakedScene = sceneSchema.parse({ ...vs.scene, id: cleanId });
        nextFiles[outSceneFile] = json(bakedScene);
        if (!cleanManifestScenes.includes(outSceneFile)) cleanManifestScenes.push(outSceneFile);
        sceneIdRemap.set(vs.scene.id, cleanId);
      }
      nextFiles['project.vmotion.json'] = json({ ...manifest, scenes: cleanManifestScenes });

      const diskSeq = sequenceSchema.parse(JSON.parse(nextFiles[seqFile]));
      const manualTracks = diskSeq.tracks.filter((t) => !t.id.startsWith(FLOW_TRACK_PREFIX));
      const manualMarkers = diskSeq.markers.filter((m) => !m.id.startsWith(FLOW_TRACK_PREFIX));
      const bakedTracks = beforeCompiled.tracks.map((t) => ({
        ...t,
        id: t.id.replace(/^flow\//, 'baked-'),
        clips: t.clips.map((c) => ({
          ...c,
          id: c.id.replace(/^flow\//, 'baked-'),
          ...(c.sceneId && sceneIdRemap.has(c.sceneId)
            ? { sceneId: sceneIdRemap.get(c.sceneId)! }
            : {}),
        })),
      }));
      const bakedMarkers = beforeCompiled.markers.map((m) => ({
        ...m,
        id: m.id.replace(/^flow\//, 'baked-'),
      }));
      const nextSeqObj: Record<string, unknown> = {
        ...diskSeq,
        duration: Math.max(diskSeq.duration, beforeCompiled.durationFrames),
        tracks: [...bakedTracks, ...manualTracks],
        markers: [...bakedMarkers, ...manualMarkers],
      };
      delete nextSeqObj.flowSource;
      if (beforeCompiled.mix) {
        const remappedMixTracks = Object.fromEntries(
          Object.entries(beforeCompiled.mix.tracks).map(([k, v]) => [
            k.replace(/^flow\//, 'baked-'),
            v.ducking
              ? {
                  ...v,
                  ducking: {
                    ...v.ducking,
                    source: {
                      ...v.ducking.source,
                      id: v.ducking.source.id.replace(/^flow\//, 'baked-'),
                    },
                  },
                }
              : v,
          ]),
        );
        nextSeqObj.mix = {
          ...(diskSeq.mix ?? beforeCompiled.mix),
          tracks: {
            ...remappedMixTracks,
            ...(diskSeq.mix?.tracks ?? {}),
          },
        };
      }
      nextFiles[seqFile] = json(sequenceSchema.parse(nextSeqObj));

      if (!act.keepFlowFiles) {
        delete nextFiles[targetFlowPath];
        for (const entry of beforeBundle.entries.values()) {
          if (entry.file !== targetFlowPath) delete nextFiles[entry.file];
        }
      }
      summary = `Baked flow "${beforeBundle.document.id}" into standalone sequence "${seqId}"`;
    }
  }

  const fileEdits = diffToFileEdits(working.files, nextFiles);
  if (fileEdits.length === 0 && preOps.length === 0) {
    throw new VmotionError('NO_CHANGES', 'Flow plan produced no file changes');
  }

  const finalOps: Operation[] = [
    ...preOps,
    ...(fileEdits.length > 0 ? [{ type: 'editFiles' as const, edits: fileEdits }] : []),
  ];
  const finalSnapshot = applyOperations(root, snapshot, finalOps);
  const diagnostics = await validateSnapshot(root, finalSnapshot);
  const errors = diagnostics.filter((d) => d.severity === 'error');
  if (errors.length > 0) {
    throw new VmotionError(
      'VALIDATION_FAILED',
      `Flow candidate failed validation: ${errors.map((d) => `${d.code}: ${d.message}`).join('; ')}`,
      errors,
    );
  }

  let afterCompiled: CompiledFlowResult | undefined;
  if (targetFlowPath && Object.hasOwn(finalSnapshot.files, targetFlowPath)) {
    const afterBaseScenes = baseProjectScenes(finalSnapshot);
    const afterBundle = resolveFlowBundle(
      finalSnapshot.files,
      targetFlowPath,
      finalSnapshot.project,
      afterBaseScenes,
    );
    afterCompiled = compileFlow(afterBundle, {
      project: finalSnapshot.project,
      scenes: afterBaseScenes,
      files: finalSnapshot.files,
    });
  }

  const diff = afterCompiled
    ? diffFlowCompilations(beforeCompiled, afterCompiled)
    : {
        dirtyNodes: [],
        shiftedNodes: [],
        addedNodes: [],
        removedNodes: [],
        unbakedNodes: [],
        dirtyFrameRanges: [],
      };

  const mountedSeq =
    finalSnapshot.sequences.find((s) => s.flowSource === targetFlowPath) ??
    finalSnapshot.sequences.find((s) => s.id === (req.sequenceId ?? finalSnapshot.project.activeSequence));

  // Pinpoint sample frames: ONLY dirty nodes (never mere downstream shifted nodes!)
  const sampleFrames: Array<{ sequenceId: string; frame: number }> = [];
  if (mountedSeq && diff.dirtyFrameRanges.length > 0) {
    const seen = new Set<number>();
    for (const r of diff.dirtyFrameRanges) {
      const mid = Math.min(
        Math.max(0, mountedSeq.duration - 1),
        Math.floor((r.startFrame + Math.max(r.startFrame, r.endFrame - 1)) / 2),
      );
      if (!seen.has(mid)) {
        seen.add(mid);
        sampleFrames.push({ sequenceId: mountedSeq.id, frame: mid });
      }
      if (sampleFrames.length >= 8) break;
    }
  }

  const candidateInput = {
    revision: snapshot.revision,
    operations: finalOps,
    assetChecks: [],
    samples: sampleFrames,
    width: 320,
    visual: sampleFrames.length > 0,
    determinism: true,
  };

  return builtinCandidate(
    root,
    candidateInput,
    finalSnapshot.revision,
    req.inline ? 'inline' : 'stored',
    {
      flowPath: targetFlowPath,
      summary,
      touchedFiles: fileEdits.map((e) => ({ path: e.path, type: e.type })),
      diff,
      warnings: diagnostics.filter((d) => d.severity === 'warning'),
      ...(afterCompiled
        ? {
            durationFrames: afterCompiled.durationFrames,
            durationSeconds: afterCompiled.durationSeconds,
          }
        : {}),
    },
  );
}

export const flowPreviewNodeSchema = z
  .object({
    flowPath: z.string().min(1).max(300).optional(),
    sequenceId: z.string().min(1).max(200).optional(),
    nodeId: flowNodeIdSchema,
    itemId: flowNodeIdSchema.optional(),
    localSeconds: z.number().finite().nonnegative().optional(),
    progress: z.number().finite().min(0).max(1).default(0.5),
    width: z.number().int().min(64).max(1920).default(480),
    media: z.boolean().default(true),
    inline: z.boolean().default(true),
  })
  .strict();

export async function flowPreviewNode(host: RenderPreviewHost, raw: unknown) {
  const req = flowPreviewNodeSchema.parse(raw);
  const snapshot = host.snapshot;
  const { flowPath } = resolveTargetFlowPath(snapshot, req.flowPath, req.sequenceId);
  const baseScenes = baseProjectScenes(snapshot);
  const bundle = resolveFlowBundle(snapshot.files, flowPath, snapshot.project, baseScenes);
  const single = compileSingleFlowNode(
    bundle,
    req.nodeId,
    {
      project: snapshot.project,
      scenes: baseScenes,
      files: snapshot.files,
    },
    req.itemId,
  );

  const fps = snapshot.project.fps;
  const targetFrame =
    req.localSeconds !== undefined
      ? Math.min(
          single.durationFrames - 1,
          Math.max(0, Math.round((req.localSeconds * fps.num) / fps.den)),
        )
      : Math.min(
          single.durationFrames - 1,
          Math.max(0, Math.floor((single.durationFrames - 1) * req.progress)),
        );

  const previewSeqId = '__flow_node_preview__';
  const isolatedProject: Project = {
    ...snapshot.project,
    activeSequence: previewSeqId,
    scenes: [
      ...snapshot.project.scenes.filter((f) => !isVirtualFlowSceneFile(f)),
      ...single.virtualScenes.map((vs) => vs.file),
    ],
    sequences: [...snapshot.project.sequences, '__virtual/flow/preview-seq.json'],
  };
  const isolatedSequence: Sequence = sequenceSchema.parse({
    id: previewSeqId,
    name: `Preview ${req.nodeId}`,
    duration: single.durationFrames,
    tracks: single.tracks,
    markers: single.markers,
  });
  const isolatedSnapshot: Snapshot = {
    project: isolatedProject,
    scenes: [...baseScenes, ...single.virtualScenes.map((vs) => vs.scene)],
    sequences: [...snapshot.sequences, isolatedSequence],
    files: snapshot.files,
    revision: `${snapshot.revision}:flow-node:${req.nodeId}:${bundle.bundleHash}`,
  };

  const rendered = await host.withMediaTask(async () => {
    const start = performance.now();
    const canvas = await host.renderer.render(isolatedSnapshot, targetFrame, {
      width: req.width,
    });
    const renderMs = Number((performance.now() - start).toFixed(2));
    const png = req.media && req.inline ? await canvas.encode('png') : undefined;
    return {
      width: canvas.width,
      height: canvas.height,
      renderMs,
      png,
    };
  });

  const entry = bundle.entries.get(req.nodeId)!;
  return {
    revision: snapshot.revision,
    flowPath: bundle.flowPath,
    nodeId: req.nodeId,
    nodeFile: entry.file,
    contentHash: entry.contentHash,
    unbaked: entry.unbaked,
    durationFrames: single.durationFrames,
    durationSeconds: single.durationSeconds,
    localFrame: targetFrame,
    localSeconds: Number(((targetFrame * fps.den) / fps.num).toFixed(4)),
    width: rendered.width,
    height: rendered.height,
    renderMs: rendered.renderMs,
    ...(rendered.png ? { data: rendered.png.toString('base64') } : {}),
  };
}
