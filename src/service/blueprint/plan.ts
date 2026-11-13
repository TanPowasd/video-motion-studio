import { readdir } from 'node:fs/promises';
import path from 'node:path';
import { z } from 'zod';
import { VmotionError, type Operation, type Snapshot } from '../../core/model.js';
import {
  blueprintAiTaskSchema,
  blueprintCommentSchema,
  blueprintDocumentSchema,
  blueprintLinkSchema,
  blueprintNodeSchema,
  blueprintScopes,
  blueprintVariableSchema,
  collapseNodesToMacro,
  compileBlueprint,
  createStarterTimelineBlueprint,
  isBlueprintPath,
  resolveBlueprintNodePins,
  type BlueprintDocument,
} from '../../core/blueprint/index.js';
import { hash, safePath } from '../../platform/project-files.js';
import { builtinCandidate } from '../agent-plans.js';
import { applyOperations } from '../operations.js';
import { inspectBlueprintAiTasks } from './ai-tasks.js';
import { decomposeSequenceToBlueprint } from './decompose.js';
import { exportBlueprintPack, importBlueprintPack, inspectBlueprintPack } from './pack.js';
import { runTimelineBlueprint } from './runner.js';

const bpFileSchema = z
  .string()
  .min(1)
  .max(320)
  .refine((p) => p.startsWith('components/') && p.endsWith('.json'), {
    message: 'Blueprint path must be components/.../*.bp.json',
  });

export const blueprintInspectSchema = z
  .object({
    file: bpFileSchema.optional(),
    scope: z.enum(blueprintScopes).optional(),
    includeDocument: z.boolean().default(false),
    includeAiTasks: z.boolean().default(true),
    includeTemplates: z.boolean().default(false),
    offset: z.number().int().nonnegative().default(0),
    limit: z.number().int().min(1).max(100).default(24),
  })
  .strict();

export const blueprintPlanActionSchema = z.discriminatedUnion('type', [
  z
    .object({
      type: z.literal('createStarter'),
      id: z.string().min(1).max(120).optional(),
      name: z.string().min(1).max(200).optional(),
    })
    .strict(),
  z
    .object({
      type: z.literal('decomposeTimeline'),
      sequenceId: z.string().min(1).max(200).optional(),
      id: z.string().min(1).max(120).optional(),
      name: z.string().min(1).max(200).optional(),
    })
    .strict(),
  z
    .object({
      type: z.literal('replaceDocument'),
      document: blueprintDocumentSchema,
    })
    .strict(),
  z
    .object({
      type: z.literal('upsertVariable'),
      variable: blueprintVariableSchema,
    })
    .strict(),
  z
    .object({
      type: z.literal('removeVariable'),
      name: z.string().min(1).max(120),
    })
    .strict(),
  z
    .object({
      type: z.literal('setInstanceValues'),
      values: z.record(z.unknown()),
    })
    .strict(),
  z
    .object({
      type: z.literal('addNode'),
      graphId: z.string().min(1).max(200).optional(),
      node: blueprintNodeSchema,
    })
    .strict(),
  z
    .object({
      type: z.literal('insertAfterNode'),
      graphId: z.string().min(1).max(200).optional(),
      afterNodeId: z.string().min(1).max(200),
      afterClipPin: z.string().min(1).max(120).optional(),
      node: blueprintNodeSchema,
    })
    .strict(),
  z
    .object({
      type: z.literal('updateNode'),
      graphId: z.string().min(1).max(200).optional(),
      nodeId: z.string().min(1).max(200),
      patch: z
        .object({
          title: z.string().max(200).optional(),
          x: z.number().finite().optional(),
          y: z.number().finite().optional(),
          collapsed: z.boolean().optional(),
          sequenceCount: z.number().int().min(1).max(12).optional(),
          pinDefaults: z.record(z.unknown()).optional(),
          aiTask: blueprintAiTaskSchema.optional(),
        })
        .strict(),
    })
    .strict(),
  z
    .object({
      type: z.literal('removeNodes'),
      graphId: z.string().min(1).max(200).optional(),
      nodeIds: z.array(z.string().min(1).max(200)).min(1).max(500),
    })
    .strict(),
  z
    .object({
      type: z.literal('addLink'),
      graphId: z.string().min(1).max(200).optional(),
      link: blueprintLinkSchema,
    })
    .strict(),
  z
    .object({
      type: z.literal('removeLinks'),
      graphId: z.string().min(1).max(200).optional(),
      linkIds: z.array(z.string().min(1).max(200)).min(1).max(500),
    })
    .strict(),
  z
    .object({
      type: z.literal('addComment'),
      graphId: z.string().min(1).max(200).optional(),
      comment: blueprintCommentSchema,
    })
    .strict(),
  z
    .object({
      type: z.literal('removeComment'),
      graphId: z.string().min(1).max(200).optional(),
      commentId: z.string().min(1).max(200),
    })
    .strict(),
  z
    .object({
      type: z.literal('collapseToMacro'),
      graphId: z.string().min(1).max(200).optional(),
      nodeIds: z.array(z.string().min(1).max(200)).min(1).max(200),
      macroName: z.string().min(1).max(160).default('封装宏 (Macro)'),
    })
    .strict(),
]);

export const blueprintPlanSchema = z
  .object({
    revision: z.string().optional(),
    file: bpFileSchema,
    delivery: z.enum(['stored', 'inline']).default('stored'),
    actions: z.array(blueprintPlanActionSchema).min(1).max(128),
  })
  .strict();

export const blueprintRunSchema = z
  .object({
    revision: z.string().optional(),
    file: bpFileSchema,
    mode: z.enum(['apply', 'plan']).default('apply'),
    instanceOverrides: z.record(z.unknown()).optional(),
    targetSequenceId: z.string().min(1).max(200).optional(),
  })
  .strict();

export const blueprintPackExportSchema = z
  .object({
    file: bpFileSchema,
    outputPath: z.string().min(1).max(400),
    saveToLibrary: z.boolean().default(true),
  })
  .strict();

export const blueprintPackImportSchema = z
  .object({
    revision: z.string().optional(),
    archivePath: z.string().min(1).max(400),
    overwrite: z.boolean().default(false),
    inspectOnly: z.boolean().default(false),
    delivery: z.enum(['stored', 'inline']).default('stored'),
  })
  .strict();

function discoverBlueprintFiles(snapshot: Snapshot): Array<{
  file: string;
  doc: BlueprintDocument;
  rawHash: string;
}> {
  const list: Array<{ file: string; doc: BlueprintDocument; rawHash: string }> = [];
  for (const [file, text] of Object.entries(snapshot.files)) {
    if (!file.startsWith('components/') || !file.endsWith('.json')) continue;
    if (!isBlueprintPath(file) && !text.includes('"blueprint"')) continue;
    try {
      const parsed = JSON.parse(text);
      if (parsed?.kind !== 'blueprint') continue;
      const doc = blueprintDocumentSchema.parse(parsed);
      list.push({ file, doc, rawHash: hash(text) });
    } catch {}
  }
  return list.sort((a, b) => a.file.localeCompare(b.file, 'en'));
}

function omitRpcEnvelope(raw: unknown): unknown {
  if (!raw || typeof raw !== 'object' || Array.isArray(raw)) return raw;
  const { inline: _inline, ...rest } = raw as Record<string, unknown>;
  return rest;
}

export async function inspectBlueprints(root: string, snapshot: Snapshot, raw: unknown = {}) {
  const req = blueprintInspectSchema.parse(omitRpcEnvelope(raw));
  const resolveExt = (extPath: string): BlueprintDocument | undefined => {
    const extRaw = snapshot.files[extPath];
    if (!extRaw) return undefined;
    try {
      return blueprintDocumentSchema.parse(JSON.parse(extRaw));
    } catch {
      return undefined;
    }
  };

  let templates: string[] | undefined;
  if (req.includeTemplates) {
    try {
      const dir = safePath(root, '.vmotion/blueprint-templates');
      const entries = await readdir(dir);
      templates = entries.filter((f) => f.endsWith('.vmbp')).sort();
    } catch {
      templates = [];
    }
  }

  if (req.file) {
    const text = snapshot.files[req.file];
    if (!text) {
      throw new VmotionError('BLUEPRINT_NOT_FOUND', `找不到蓝图文件: ${req.file}`);
    }
    const doc = blueprintDocumentSchema.parse(JSON.parse(text));
    const compile = compileBlueprint(doc, resolveExt);
    const aiTasks = req.includeAiTasks ? inspectBlueprintAiTasks(snapshot, req.file, doc) : undefined;
    return {
      revision: snapshot.revision,
      file: req.file,
      hash: hash(text),
      id: doc.id,
      name: doc.name,
      scope: doc.scope,
      targetSequenceId: doc.targetSequenceId ?? snapshot.project.activeSequence,
      compile,
      variables: doc.variables,
      instanceValues: doc.instanceValues,
      graphs: doc.graphs.map((g) => ({
        id: g.id,
        name: g.name,
        kind: g.kind,
        nodeCount: g.nodes.length,
        linkCount: g.links.length,
        commentCount: g.comments.length,
      })),
      ...(aiTasks ? { aiTasks } : {}),
      ...(req.includeDocument ? { document: doc } : {}),
      ...(templates ? { templates } : {}),
    };
  }

  const all = discoverBlueprintFiles(snapshot).filter((item) =>
    req.scope ? item.doc.scope === req.scope : true,
  );
  const slice = all.slice(req.offset, req.offset + req.limit);

  return {
    revision: snapshot.revision,
    total: all.length,
    offset: req.offset,
    nextOffset: req.offset + req.limit < all.length ? req.offset + req.limit : null,
    items: slice.map(({ file, doc, rawHash }) => {
      const compiled = compileBlueprint(doc, resolveExt);
      const tasks = inspectBlueprintAiTasks(snapshot, file, doc);
      return {
        file,
        hash: rawHash,
        id: doc.id,
        name: doc.name,
        scope: doc.scope,
        ok: compiled.ok,
        errors: compiled.diagnostics.filter((d) => d.severity === 'error').length,
        graphs: doc.graphs.length,
        nodes: compiled.stats.nodeCount,
        aiTaskCounts: {
          total: tasks.length,
          pending: tasks.filter((t) => t.status === 'pending' || t.stale).length,
          dispatched: tasks.filter((t) => t.status === 'dispatched' || t.status === 'claimed').length,
          done: tasks.filter((t) => t.status === 'done' && !t.stale).length,
        },
        publicVariables: doc.variables
          .filter((v) => v.instanceEditable)
          .map((v) => ({ name: v.name, label: v.label, type: v.type, isArray: v.isArray })),
      };
    }),
    ...(templates ? { templates } : {}),
  };
}

export function applyBlueprintActions(
  snapshot: Snapshot,
  existing: BlueprintDocument | undefined,
  file: string,
  actions: Array<z.output<typeof blueprintPlanActionSchema>>,
): BlueprintDocument {
  let doc = existing ? structuredClone(existing) : undefined;
  const sceneIds = snapshot.scenes.filter((s) => !s.still).map((s) => s.id);

  for (const action of actions) {
    if (action.type === 'createStarter') {
      const defaultId = path.basename(file, '.json').replace(/\.bp$/, '') || 'bp-timeline';
      doc = createStarterTimelineBlueprint(action.id ?? defaultId, action.name, sceneIds);
      continue;
    }
    if (action.type === 'decomposeTimeline') {
      const defaultId = path.basename(file, '.json').replace(/\.bp$/, '') || 'bp-decomposed';
      doc = decomposeSequenceToBlueprint(snapshot, {
        id: action.id ?? defaultId,
        name: action.name,
        sequenceId: action.sequenceId,
      });
      continue;
    }
    if (action.type === 'replaceDocument') {
      doc = structuredClone(action.document);
      continue;
    }
    if (!doc) {
      throw new VmotionError(
        'BLUEPRINT_NOT_FOUND',
        `蓝图 "${file}" 尚不存在，请先使用 createStarter 或 decomposeTimeline 创建`,
      );
    }

    const pickGraph = (graphId?: string) => {
      const target = graphId
        ? doc!.graphs.find((g) => g.id === graphId)
        : (doc!.graphs.find((g) => g.kind === 'eventGraph') ?? doc!.graphs[0]);
      if (!target) throw new VmotionError('BLUEPRINT_GRAPH_MISSING', `找不到子图: ${graphId ?? 'default'}`);
      return target;
    };

    switch (action.type) {
      case 'upsertVariable': {
        const idx = doc.variables.findIndex(
          (v) => v.name === action.variable.name || v.id === action.variable.id,
        );
        if (idx >= 0) doc.variables[idx] = action.variable;
        else doc.variables.push(action.variable);
        break;
      }
      case 'removeVariable': {
        doc.variables = doc.variables.filter((v) => v.name !== action.name);
        delete doc.instanceValues[action.name];
        break;
      }
      case 'setInstanceValues': {
        doc.instanceValues = { ...doc.instanceValues, ...action.values };
        break;
      }
      case 'addNode': {
        const g = pickGraph(action.graphId);
        g.nodes.push(action.node);
        break;
      }
      case 'insertAfterNode': {
        const g = pickGraph(action.graphId);
        const afterNode = g.nodes.find((n) => n.id === action.afterNodeId);
        if (!afterNode) {
          throw new VmotionError('BLUEPRINT_NODE_MISSING', `找不到前置节点: ${action.afterNodeId}`);
        }
        const inserted = structuredClone(action.node);
        inserted.x = afterNode.x + 290;
        inserted.y = afterNode.y;
        // Shift nodes to the right on the same row so inserted node has clean visual breathing room
        for (const n of g.nodes) {
          if (n.id !== afterNode.id && n.x >= afterNode.x + 220 && Math.abs(n.y - afterNode.y) < 180) {
            n.x += 290;
          }
        }
        g.nodes.push(inserted);

        const afterPins = resolveBlueprintNodePins(afterNode, doc, g);
        const newPins = resolveBlueprintNodePins(inserted, doc, g);

        // 1. Splice execution wire (then -> exec -> then)
        const execOutPin = afterPins.outputs.find((p) => p.type === 'exec')?.name;
        const execInPin = newPins.inputs.find((p) => p.type === 'exec')?.name;
        const newExecOutPin = newPins.outputs.find((p) => p.type === 'exec')?.name;
        if (execOutPin && execInPin) {
          const oldExecIdx = g.links.findIndex(
            (l) => l.fromNodeId === afterNode.id && l.fromPin === execOutPin,
          );
          if (oldExecIdx >= 0 && newExecOutPin) {
            const oldTarget = g.links[oldExecIdx];
            g.links[oldExecIdx] = {
              ...oldTarget,
              fromNodeId: inserted.id,
              fromPin: newExecOutPin,
            };
          }
          g.links.push({
            id: `l-ins-exec-${inserted.id}`,
            fromNodeId: afterNode.id,
            fromPin: execOutPin,
            toNodeId: inserted.id,
            toPin: execInPin,
          });
        }

        // 2. Splice clip data wire (clip/firstClip/tailClip -> clip/inputClip/baseClip -> clip)
        const srcClipPin =
          action.afterClipPin ??
          afterPins.outputs.find((p) => p.type === 'clip')?.name;
        const dstClipInPin = newPins.inputs.find((p) => p.type === 'clip')?.name;
        const dstClipOutPin = newPins.outputs.find((p) => p.type === 'clip')?.name;
        if (srcClipPin && dstClipInPin) {
          if (dstClipOutPin) {
            for (const link of g.links) {
              if (link.fromNodeId === afterNode.id && link.fromPin === srcClipPin) {
                link.fromNodeId = inserted.id;
                link.fromPin = dstClipOutPin;
              }
            }
          }
          g.links.push({
            id: `l-ins-clip-${inserted.id}`,
            fromNodeId: afterNode.id,
            fromPin: srcClipPin,
            toNodeId: inserted.id,
            toPin: dstClipInPin,
          });
        }
        break;
      }
      case 'updateNode': {
        const g = pickGraph(action.graphId);
        const target = g.nodes.find((n) => n.id === action.nodeId);
        if (!target) throw new VmotionError('BLUEPRINT_NODE_MISSING', `找不到节点: ${action.nodeId}`);
        if (action.patch.title !== undefined) target.title = action.patch.title;
        if (action.patch.x !== undefined) target.x = action.patch.x;
        if (action.patch.y !== undefined) target.y = action.patch.y;
        if (action.patch.collapsed !== undefined) target.collapsed = action.patch.collapsed;
        if (action.patch.sequenceCount !== undefined) target.sequenceCount = action.patch.sequenceCount;
        if (action.patch.pinDefaults) {
          target.pinDefaults = { ...target.pinDefaults, ...action.patch.pinDefaults };
        }
        if (action.patch.aiTask) {
          target.aiTask = { ...target.aiTask, ...action.patch.aiTask };
        }
        break;
      }
      case 'removeNodes': {
        const g = pickGraph(action.graphId);
        const rem = new Set(action.nodeIds);
        g.nodes = g.nodes.filter((n) => !rem.has(n.id));
        g.links = g.links.filter((l) => !rem.has(l.fromNodeId) && !rem.has(l.toNodeId));
        break;
      }
      case 'addLink': {
        const g = pickGraph(action.graphId);
        g.links = g.links.filter(
          (l) =>
            !(
              l.toNodeId === action.link.toNodeId &&
              l.toPin === action.link.toPin &&
              action.link.toPin !== 'exec'
            ),
        );
        g.links.push(action.link);
        break;
      }
      case 'removeLinks': {
        const g = pickGraph(action.graphId);
        const rem = new Set(action.linkIds);
        g.links = g.links.filter((l) => !rem.has(l.id));
        break;
      }
      case 'addComment': {
        const g = pickGraph(action.graphId);
        g.comments.push(action.comment);
        break;
      }
      case 'removeComment': {
        const g = pickGraph(action.graphId);
        g.comments = g.comments.filter((c) => c.id !== action.commentId);
        break;
      }
      case 'collapseToMacro': {
        const g = pickGraph(action.graphId);
        doc = collapseNodesToMacro(doc, g.id, action.nodeIds, action.macroName).document;
        break;
      }
    }
  }

  return blueprintDocumentSchema.parse(doc);
}

export async function planBlueprint(root: string, snapshot: Snapshot, raw: unknown) {
  const req = blueprintPlanSchema.parse(omitRpcEnvelope(raw));
  const existingRaw = snapshot.files[req.file];
  const existingDoc = existingRaw ? blueprintDocumentSchema.parse(JSON.parse(existingRaw)) : undefined;
  const nextDoc = applyBlueprintActions(snapshot, existingDoc, req.file, req.actions);

  const operations: Operation[] = [
    {
      type: 'writeSource',
      path: req.file,
      content: JSON.stringify(nextDoc, null, 2) + '\n',
    },
  ];
  const candidate = applyOperations(root, snapshot, operations);
  const compiled = compileBlueprint(nextDoc, (ext) => {
    const r = candidate.files[ext];
    return r ? blueprintDocumentSchema.parse(JSON.parse(r)) : undefined;
  });
  const aiTasks = inspectBlueprintAiTasks(candidate, req.file, nextDoc);

  const input = {
    revision: req.revision ?? snapshot.revision,
    operations,
    visual: false,
  };
  return builtinCandidate(root, input, candidate.revision, req.delivery, {
    file: req.file,
    scope: nextDoc.scope,
    compile: compiled,
    aiTaskCount: aiTasks.length,
  });
}

export async function executeBlueprintRun(
  root: string,
  snapshot: Snapshot,
  raw: unknown,
  transact: (ops: Operation[], rev?: string) => Promise<Record<string, unknown>>,
) {
  const req = blueprintRunSchema.parse(omitRpcEnvelope(raw));
  const runResult = await runTimelineBlueprint(root, snapshot, req.file, {
    instanceOverrides: req.instanceOverrides,
    targetSequenceId: req.targetSequenceId,
  });

  const fps = snapshot.project.fps.num / snapshot.project.fps.den;
  const blueprintSummary = {
    file: req.file,
    sequenceId: runResult.sequenceId,
    durationFrames: runResult.durationFrames,
    durationSec: Math.round((runResult.durationFrames / fps) * 100) / 100,
    placedClips: runResult.placedClips,
    createdScenes: runResult.createdScenes,
    transitionsCreated: runResult.transitionsCreated,
    pendingAiTasks: runResult.pendingAiTasks,
  };

  if (req.mode === 'plan') {
    const input = {
      revision: req.revision ?? snapshot.revision,
      operations: runResult.operations,
      visual: false,
    };
    return builtinCandidate(root, input, runResult.candidate.revision, 'stored', {
      blueprint: blueprintSummary,
    });
  }

  const committedState = await transact(runResult.operations, req.revision ?? snapshot.revision);
  return {
    ...committedState,
    committed: true,
    blueprint: blueprintSummary,
  };
}

export async function executeBlueprintPackExport(root: string, snapshot: Snapshot, raw: unknown) {
  const req = blueprintPackExportSchema.parse(omitRpcEnvelope(raw));
  const exported = await exportBlueprintPack(root, snapshot, req.file, req.outputPath, {
    saveToLibrary: req.saveToLibrary,
  });
  return {
    committed: false,
    outputPath: exported.outputPath,
    bytes: exported.bytes,
    libraryPath: exported.libraryPath,
    pack: {
      packId: exported.manifest.packId,
      name: exported.manifest.name,
      scope: exported.manifest.scope,
      files: exported.manifest.files.length,
      lockedAssets: exported.manifest.assets.length,
      publicVariables: exported.manifest.publicVariables,
      digest: exported.manifest.digest,
    },
  };
}

export async function planBlueprintPackImport(root: string, snapshot: Snapshot, raw: unknown) {
  const req = blueprintPackImportSchema.parse(omitRpcEnvelope(raw));
  const absPath = path.isAbsolute(req.archivePath)
    ? req.archivePath
    : path.resolve(root, req.archivePath);

  if (req.inspectOnly) {
    const manifest = await inspectBlueprintPack(absPath);
    return {
      committed: false,
      inspectOnly: true,
      manifest,
    };
  }

  const imported = await importBlueprintPack(root, snapshot, absPath, {
    overwrite: req.overwrite,
  });
  const candidate = applyOperations(root, snapshot, imported.operations);
  const input = {
    revision: req.revision ?? snapshot.revision,
    operations: imported.operations,
    visual: false,
  };
  return builtinCandidate(root, input, candidate.revision, req.delivery, {
    pack: {
      packId: imported.manifest.packId,
      name: imported.manifest.name,
      entryBlueprint: imported.manifest.entryBlueprint,
      filesImported: imported.manifest.files.map((f) => f.path),
      assetsImported: imported.manifest.assets.map((a) => a.id),
      digest: imported.manifest.digest,
    },
  });
}
