import { z } from 'zod';
import { VmotionError, type Operation, type Snapshot } from '../../core/model.js';
import type { InboxContext } from '../../core/inbox-model.js';
import {
  blueprintAiDeliverables,
  blueprintDocumentSchema,
  type BlueprintAiDeliverable,
  type BlueprintAiStatus,
  type BlueprintDocument,
  type BlueprintGraph,
  type BlueprintNode,
} from '../../core/blueprint/index.js';
import { hash } from '../../platform/project-files.js';
import type { FrameRequest } from '../host-types.js';
import { InboxStore } from '../inbox.js';

export interface BlueprintAiUpstreamInfo {
  sourceNodeId?: string;
  sourceNodeType?: string;
  sceneId?: string;
  sceneName?: string;
  assetId?: string;
  assetName?: string;
  segmentLabel?: string;
  splitBranch?: 'firstClip' | 'secondClip';
  durationFrames: number;
}

export interface BlueprintAiTaskReport {
  blueprintFile: string;
  graphId: string;
  nodeId: string;
  nodeTitle: string;
  status: BlueprintAiStatus;
  stale: boolean;
  deliverable: BlueprintAiDeliverable;
  requirement: string;
  styleNotes: string;
  referenceAssetId?: string;
  durationFrames: number;
  upstream: BlueprintAiUpstreamInfo;
  downstreamNodes: Array<{ nodeId: string; type: string; title: string }>;
  publicVariables: Record<string, unknown>;
  inboxRequestId?: string;
  boundSceneId?: string;
  boundComponentPath?: string;
  boundAssetId?: string;
  summary?: string;
  promptHash: string;
}

function resolvePinScalar(
  doc: BlueprintDocument,
  graph: BlueprintGraph,
  node: BlueprintNode,
  pinName: string,
  fallback: unknown,
): unknown {
  const inLink = graph.links.find((l) => l.toNodeId === node.id && l.toPin === pinName);
  if (!inLink) {
    return node.pinDefaults[pinName] !== undefined ? node.pinDefaults[pinName] : fallback;
  }
  const srcNode = graph.nodes.find((n) => n.id === inLink.fromNodeId);
  if (!srcNode) return fallback;
  if (srcNode.type === 'var.get' && srcNode.variableName) {
    if (Object.hasOwn(doc.instanceValues, srcNode.variableName)) {
      return doc.instanceValues[srcNode.variableName];
    }
    const v = doc.variables.find((item) => item.name === srcNode.variableName);
    return v?.defaultValue ?? fallback;
  }
  if (srcNode.type === 'str.format') {
    const tpl = String(resolvePinScalar(doc, graph, srcNode, 'template', '{0} — {1}') ?? '');
    const count = Math.max(1, Math.min(8, srcNode.sequenceCount ?? 2));
    return tpl.replace(/\{(\d+)\}/g, (_, idxStr) => {
      const idx = Number(idxStr);
      if (idx < 0 || idx >= count) return '';
      return String(resolvePinScalar(doc, graph, srcNode, `arg${idx}`, '') ?? '');
    });
  }
  return srcNode.pinDefaults[inLink.fromPin] ?? fallback;
}

function traceUpstreamSegment(
  snapshot: Snapshot,
  doc: BlueprintDocument,
  graph: BlueprintGraph,
  aiNode: BlueprintNode,
  fallbackDuration: number,
): BlueprintAiUpstreamInfo {
  const visited = new Set<string>();
  let curNode = aiNode;
  let curPin = 'inputClip';
  let splitBranch: 'firstClip' | 'secondClip' | undefined;

  while (!visited.has(`${curNode.id}:${curPin}`)) {
    visited.add(`${curNode.id}:${curPin}`);
    const link = graph.links.find((l) => l.toNodeId === curNode.id && l.toPin === curPin);
    if (!link) break;
    const prev = graph.nodes.find((n) => n.id === link.fromNodeId);
    if (!prev) break;

    if (prev.type === 'timeline.splitSegment') {
      if (link.fromPin === 'firstClip' || link.fromPin === 'secondClip') {
        splitBranch = link.fromPin;
      }
      curNode = prev;
      curPin = 'clip';
      continue;
    }

    if (prev.type === 'timeline.sceneSegment') {
      const sceneId = String(resolvePinScalar(doc, graph, prev, 'sceneId', '') ?? '').trim();
      const scene = snapshot.scenes.find((s) => s.id === sceneId);
      const rawDur = Number(resolvePinScalar(doc, graph, prev, 'durationFrames', fallbackDuration));
      return {
        sourceNodeId: prev.id,
        sourceNodeType: prev.type,
        sceneId: sceneId || undefined,
        sceneName: scene?.name,
        segmentLabel: String(resolvePinScalar(doc, graph, prev, 'label', '') ?? ''),
        splitBranch,
        durationFrames: Number.isFinite(rawDur) && rawDur > 0 ? Math.round(rawDur) : fallbackDuration,
      };
    }

    if (prev.type === 'timeline.assetSegment') {
      const assetId = String(resolvePinScalar(doc, graph, prev, 'assetId', '') ?? '').trim();
      const asset = snapshot.project.assets.find((a) => a.id === assetId);
      const rawDur = Number(resolvePinScalar(doc, graph, prev, 'durationFrames', fallbackDuration));
      return {
        sourceNodeId: prev.id,
        sourceNodeType: prev.type,
        assetId: assetId || undefined,
        assetName: asset?.name,
        segmentLabel: String(resolvePinScalar(doc, graph, prev, 'label', '') ?? ''),
        splitBranch,
        durationFrames: Number.isFinite(rawDur) && rawDur > 0 ? Math.round(rawDur) : fallbackDuration,
      };
    }

    if (prev.type === 'timeline.overlayLayer') {
      curNode = prev;
      curPin = 'baseClip';
      continue;
    }

    if (prev.type === 'fx.transition') {
      curNode = prev;
      curPin = 'toClip';
      continue;
    }

    if (prev.type === 'ai.requirement') {
      if (prev.aiTask?.boundSceneId) {
        const scene = snapshot.scenes.find((s) => s.id === prev.aiTask!.boundSceneId);
        return {
          sourceNodeId: prev.id,
          sourceNodeType: prev.type,
          sceneId: prev.aiTask.boundSceneId,
          sceneName: scene?.name,
          splitBranch,
          durationFrames: fallbackDuration,
        };
      }
      curNode = prev;
      curPin = 'inputClip';
      continue;
    }

    curNode = prev;
    curPin = 'clip';
  }

  return { durationFrames: fallbackDuration, splitBranch };
}

export function inspectBlueprintAiTasks(
  snapshot: Snapshot,
  blueprintFile: string,
  doc: BlueprintDocument,
): BlueprintAiTaskReport[] {
  const publicVariables: Record<string, unknown> = {};
  for (const v of doc.variables) {
    if (!v.instanceEditable) continue;
    publicVariables[v.name] = Object.hasOwn(doc.instanceValues, v.name)
      ? doc.instanceValues[v.name]
      : v.defaultValue;
  }

  const reports: BlueprintAiTaskReport[] = [];
  for (const graph of doc.graphs) {
    for (const node of graph.nodes) {
      if (node.type !== 'ai.requirement') continue;
      const requirement = String(
        resolvePinScalar(
          doc,
          graph,
          node,
          'requirement',
          '为当前镜头添加科技感动态信息框与节奏卡点动效',
        ) ?? '',
      ).trim();
      const rawDeliverable = String(
        resolvePinScalar(doc, graph, node, 'deliverable', node.aiTask?.deliverable ?? 'modify-scene'),
      );
      const deliverable: BlueprintAiDeliverable = (
        blueprintAiDeliverables as readonly string[]
      ).includes(rawDeliverable)
        ? (rawDeliverable as BlueprintAiDeliverable)
        : 'modify-scene';
      const styleNotes = String(resolvePinScalar(doc, graph, node, 'styleNotes', '') ?? '').trim();
      const refAsset = String(resolvePinScalar(doc, graph, node, 'referenceAsset', '') ?? '').trim();
      const rawDur = Number(resolvePinScalar(doc, graph, node, 'durationFrames', 90));
      const durationFrames = Number.isFinite(rawDur) && rawDur > 0 ? Math.round(rawDur) : 90;

      const upstream = traceUpstreamSegment(snapshot, doc, graph, node, durationFrames);
      const outLinks = graph.links.filter(
        (l) => l.fromNodeId === node.id && (l.fromPin === 'clip' || l.fromPin === 'then'),
      );
      const seenDown = new Set<string>();
      const downstreamNodes: Array<{ nodeId: string; type: string; title: string }> = [];
      for (const link of outLinks) {
        if (seenDown.has(link.toNodeId)) continue;
        seenDown.add(link.toNodeId);
        const target = graph.nodes.find((n) => n.id === link.toNodeId);
        if (target) {
          downstreamNodes.push({
            nodeId: target.id,
            type: target.type,
            title: target.title || target.type,
          });
        }
      }

      const promptHash = hash(
        JSON.stringify({
          requirement,
          deliverable,
          styleNotes,
          refAsset,
          durationFrames,
          upstreamSceneId: upstream.sceneId ?? '',
          upstreamAssetId: upstream.assetId ?? '',
          splitBranch: upstream.splitBranch ?? '',
        }),
      );
      const status: BlueprintAiStatus = node.aiTask?.status ?? 'pending';
      const stale =
        status === 'done' &&
        Boolean(node.aiTask?.promptHash) &&
        node.aiTask!.promptHash !== promptHash;

      reports.push({
        blueprintFile,
        graphId: graph.id,
        nodeId: node.id,
        nodeTitle: node.title || 'AI 要求节点 (MCP)',
        status,
        stale,
        deliverable,
        requirement,
        styleNotes,
        ...(refAsset ? { referenceAssetId: refAsset } : {}),
        durationFrames,
        upstream,
        downstreamNodes,
        publicVariables,
        ...(node.aiTask?.inboxRequestId ? { inboxRequestId: node.aiTask.inboxRequestId } : {}),
        ...(node.aiTask?.boundSceneId ? { boundSceneId: node.aiTask.boundSceneId } : {}),
        ...(node.aiTask?.boundComponentPath
          ? { boundComponentPath: node.aiTask.boundComponentPath }
          : {}),
        ...(node.aiTask?.boundAssetId ? { boundAssetId: node.aiTask.boundAssetId } : {}),
        ...(node.aiTask?.summary ? { summary: node.aiTask.summary } : {}),
        promptHash,
      });
    }
  }
  return reports;
}

export function formatAiTaskInboxMessage(report: BlueprintAiTaskReport): string {
  const lines = [
    `[蓝图 AI 要求节点] ${report.blueprintFile} :: ${report.nodeId} (${report.nodeTitle})`,
    `要求内容: ${report.requirement || '(未填写要求)'}`,
    `期望交付: ${report.deliverable} · 段落时长: ${report.durationFrames} 帧`,
  ];
  if (report.styleNotes) lines.push(`风格与约束: ${report.styleNotes}`);
  if (report.upstream.sceneId) {
    lines.push(
      `上游绑定场景: ${report.upstream.sceneId}${report.upstream.sceneName ? ` (${report.upstream.sceneName})` : ''}${report.upstream.splitBranch ? ` [拆分支: ${report.upstream.splitBranch}]` : ''}`,
    );
  } else if (report.upstream.assetId) {
    lines.push(
      `上游绑定素材: ${report.upstream.assetId}${report.upstream.assetName ? ` (${report.upstream.assetName})` : ''}`,
    );
  }
  if (report.referenceAssetId) lines.push(`参考素材 ID: ${report.referenceAssetId}`);
  if (report.downstreamNodes.length > 0) {
    lines.push(
      `下游衔接节点: ${report.downstreamNodes.map((n) => `${n.title}(${n.type})`).join(' -> ')}`,
    );
  }
  if (Object.keys(report.publicVariables).length > 0) {
    lines.push(`当前公开变量: ${JSON.stringify(report.publicVariables)}`);
  }
  lines.push(
    `完成后请调用 blueprint_ai_task { action: "complete", file: "${report.blueprintFile}", nodeId: "${report.nodeId}", summary: "...", boundSceneId / boundComponentPath } 写回绑定。`,
  );
  return lines.join('\n');
}

const bpFileField = z
  .string()
  .min(1)
  .max(320)
  .refine((p) => p.startsWith('components/') && p.endsWith('.json'), {
    message: 'Blueprint path must be components/.../*.bp.json',
  });

export const blueprintAiTaskActionSchema = z
  .object({
    revision: z.string().optional(),
    file: bpFileField,
    action: z.enum(['dispatch', 'claim', 'complete', 'reset']),
    nodeId: z.string().min(1).max(200).optional(),
    summary: z.string().max(1000).optional(),
    boundSceneId: z.string().max(200).optional(),
    boundComponentPath: z.string().max(320).optional(),
    boundAssetId: z.string().max(200).optional(),
    captureFrame: z.boolean().optional(),
    client: z.string().max(120).optional(),
  })
  .strict();

export interface BlueprintAiTaskHostContext {
  root: string;
  snapshot: Snapshot;
  inbox?: InboxStore;
  transact: (operations: Operation[], expectedRevision?: string) => Promise<unknown>;
  frame?: (req: FrameRequest) => Promise<{ buffer: Buffer }>;
}

function omitRpcEnvelope(raw: unknown): unknown {
  if (!raw || typeof raw !== 'object' || Array.isArray(raw)) return raw;
  const { inline: _inline, ...rest } = raw as Record<string, unknown>;
  return rest;
}

export async function executeBlueprintAiTask(
  ctx: BlueprintAiTaskHostContext,
  raw: unknown,
) {
  const req = blueprintAiTaskActionSchema.parse(omitRpcEnvelope(raw));
  const { snapshot } = ctx;
  if (req.revision && req.revision !== snapshot.revision) {
    throw new VmotionError('REVISION_CONFLICT', '执行蓝图 AI 任务流转前工程版本已变化');
  }
  const rawJson = snapshot.files[req.file];
  if (!rawJson) {
    throw new VmotionError('BLUEPRINT_NOT_FOUND', `找不到蓝图文件: ${req.file}`);
  }
  const doc = blueprintDocumentSchema.parse(JSON.parse(rawJson));
  const reports = inspectBlueprintAiTasks(snapshot, req.file, doc);
  const targets = req.nodeId
    ? reports.filter((r) => r.nodeId === req.nodeId)
    : req.action === 'dispatch'
      ? reports.filter((r) => r.status === 'pending' || r.stale)
      : reports;

  if (req.nodeId && targets.length === 0) {
    throw new VmotionError('NODE_NOT_FOUND', `找不到 AI 要求节点: ${req.nodeId}`);
  }

  const inbox = ctx.inbox ?? new InboxStore(ctx.root).loadSync();
  const nextDoc = structuredClone(doc);
  const nowIso = new Date().toISOString();
  const fps = snapshot.project.fps.num / snapshot.project.fps.den;
  const updatedTasks: Array<{
    nodeId: string;
    status: BlueprintAiStatus;
    inboxRequestId?: string;
    boundSceneId?: string;
    boundComponentPath?: string;
  }> = [];

  for (const report of targets) {
    const graph = nextDoc.graphs.find((g) => g.id === report.graphId);
    const node = graph?.nodes.find((n) => n.id === report.nodeId);
    if (!node) continue;

    if (req.action === 'dispatch') {
      let snapshotPng: Buffer | undefined;
      if (req.captureFrame !== false && ctx.frame && report.upstream.sceneId) {
        try {
          const rendered = await ctx.frame({
            sceneId: report.upstream.sceneId,
            frame: 0,
            width: Math.min(960, snapshot.project.width),
            height: Math.min(540, snapshot.project.height),
          });
          snapshotPng = rendered.buffer;
        } catch {
          snapshotPng = undefined;
        }
      }
      const inboxContext: InboxContext = {
        workspace: 'blueprint',
        sceneId: report.upstream.sceneId,
        sceneName: report.upstream.sceneName,
        sequenceId: doc.targetSequenceId ?? snapshot.project.activeSequence,
        frame: 0,
        seconds: 0,
        fps,
        range: { start: 0, end: report.durationFrames },
        revision: snapshot.revision,
        project: {
          name: snapshot.project.name,
          width: snapshot.project.width,
          height: snapshot.project.height,
        },
        selection: [
          {
            id: report.nodeId,
            name: report.nodeTitle,
            type: 'ai.requirement',
            props: {
              blueprintFile: req.file,
              deliverable: report.deliverable,
              requirement: report.requirement,
              styleNotes: report.styleNotes,
              upstreamSceneId: report.upstream.sceneId ?? null,
              upstreamAssetId: report.upstream.assetId ?? null,
              durationFrames: report.durationFrames,
            },
          },
        ],
      };
      const created = await inbox.create(
        inboxContext,
        formatAiTaskInboxMessage(report),
        snapshotPng,
      );
      node.aiTask = {
        ...node.aiTask,
        status: 'dispatched',
        deliverable: report.deliverable,
        inboxRequestId: created.id,
        promptHash: report.promptHash,
        updatedAt: nowIso,
      };
      updatedTasks.push({
        nodeId: node.id,
        status: 'dispatched',
        inboxRequestId: created.id,
      });
    } else if (req.action === 'claim') {
      if (node.aiTask?.inboxRequestId) {
        await inbox.claim(node.aiTask.inboxRequestId, req.client ?? 'mcp-agent').catch(() => {});
      }
      node.aiTask = {
        ...node.aiTask,
        status: 'claimed',
        deliverable: report.deliverable,
        promptHash: report.promptHash,
        updatedAt: nowIso,
      };
      updatedTasks.push({
        nodeId: node.id,
        status: 'claimed',
        inboxRequestId: node.aiTask.inboxRequestId,
      });
    } else if (req.action === 'complete') {
      const summary = req.summary?.trim() || '已按蓝图 AI 要求节点完成场景与动效制作';
      if (node.aiTask?.inboxRequestId) {
        await inbox
          .done({ id: node.aiTask.inboxRequestId, summary }, req.client ?? 'mcp-agent')
          .catch(() => {});
      }
      node.aiTask = {
        ...node.aiTask,
        status: 'done',
        deliverable: report.deliverable,
        ...(req.boundSceneId !== undefined ? { boundSceneId: req.boundSceneId || undefined } : {}),
        ...(req.boundComponentPath !== undefined
          ? { boundComponentPath: req.boundComponentPath || undefined }
          : {}),
        ...(req.boundAssetId !== undefined ? { boundAssetId: req.boundAssetId || undefined } : {}),
        summary,
        promptHash: report.promptHash,
        updatedAt: nowIso,
      };
      updatedTasks.push({
        nodeId: node.id,
        status: 'done',
        inboxRequestId: node.aiTask.inboxRequestId,
        boundSceneId: node.aiTask.boundSceneId,
        boundComponentPath: node.aiTask.boundComponentPath,
      });
    } else if (req.action === 'reset') {
      node.aiTask = {
        deliverable: report.deliverable,
        status: 'pending',
        updatedAt: nowIso,
      };
      updatedTasks.push({
        nodeId: node.id,
        status: 'pending',
      });
    }
  }

  let nextRevision = snapshot.revision;
  if (updatedTasks.length > 0) {
    const validated = blueprintDocumentSchema.parse(nextDoc);
    const state = (await ctx.transact(
      [
        {
          type: 'writeSource',
          path: req.file,
          content: JSON.stringify(validated, null, 2) + '\n',
        },
      ],
      snapshot.revision,
    )) as { snapshot?: Snapshot } | undefined;
    if (state?.snapshot?.revision) nextRevision = state.snapshot.revision;
  }

  return {
    committed: updatedTasks.length > 0,
    file: req.file,
    action: req.action,
    revision: nextRevision,
    updatedCount: updatedTasks.length,
    tasks: updatedTasks,
  };
}
