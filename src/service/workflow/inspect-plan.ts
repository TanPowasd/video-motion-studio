import { readFile } from 'node:fs/promises';
import { z } from 'zod';
import { VmotionError, type Operation, type Snapshot } from '../../core/model.js';
import type { FileEdit } from '../../core/file-edits.js';
import {
  flowNodeIdSchema,
  flowNodeSchema,
  pipelineSlotMapSchema,
} from '../../core/flow-schema.js';
import { isVirtualFlowSceneFile, resolveFlowBundle } from '../../core/flow-compiler.js';
import { writeNodeToBundleFiles } from '../../core/flow-edit.js';
import {
  generativeWorkflowSchema,
  isWorkflowLink,
  workflowGraphNodeSchema,
  workflowIdSchema,
  workflowInputValueSchema,
  workflowModalitySchema,
  workflowNodeKeySchema,
  workflowNodeSignatureSchema,
  workflowPinnedInputSchema,
  workflowProviderKindSchema,
  type GenerativeWorkflow,
  type WorkflowModality,
} from '../../core/workflow-schema.js';
import {
  autoLayoutWorkflowNodes,
  extractComfyWorkflowFromPng,
  importAnyWorkflowJson,
  inferRecipeSlotMap,
  inspectRecipeDependencies,
} from '../../core/workflow-convert.js';
import { applyOperations } from '../operations.js';
import { hash, json, safePath, validateSnapshot } from '../project.js';
import { builtinCandidate } from '../agent-plans.js';
import { loadObjectInfoCatalog } from './providers.js';
import { buildStarterWorkflow } from './templates.js';
import { isPipelineGenNode } from './pipeline-gen.js';

export const workflowInspectSchema = z
  .object({
    workflowPath: z.string().min(1).max(300).optional(),
    detail: z.boolean().default(false),
  })
  .strict();

export function discoverWorkflows(snapshot: Snapshot) {
  const list: Array<{
    workflowPath: string;
    id: string;
    name: string;
    modality: WorkflowModality;
    provider: string;
    nodeCount: number;
    pinnedInputs: string[];
  }> = [];

  for (const [file, content] of Object.entries(snapshot.files).sort(([a], [b]) =>
    a.localeCompare(b, 'en'),
  )) {
    if (!file.startsWith('components/') || !file.endsWith('.json')) continue;
    try {
      const parsed = JSON.parse(content);
      if (parsed?.kind !== 'generative-workflow') continue;
      const wf = generativeWorkflowSchema.parse(parsed);
      list.push({
        workflowPath: file,
        id: wf.id,
        name: wf.name,
        modality: wf.modality,
        provider: wf.provider,
        nodeCount: Object.keys(wf.nodes).length,
        pinnedInputs: Object.keys(wf.pinnedInputs),
      });
    } catch {}
  }
  return list;
}

export function workflowInspect(snapshot: Snapshot, raw: unknown) {
  const req = workflowInspectSchema.parse(raw ?? {});
  if (!req.workflowPath) {
    return {
      revision: snapshot.revision,
      workflows: discoverWorkflows(snapshot),
    };
  }
  const text = snapshot.files[req.workflowPath];
  if (text === undefined) {
    throw new VmotionError(
      'WORKFLOW_NOT_FOUND',
      `Workflow file "${req.workflowPath}" does not exist in project`,
      { workflowPath: req.workflowPath },
    );
  }
  const wf = generativeWorkflowSchema.parse(JSON.parse(text));
  const edges: Array<{ fromNode: string; fromSlot: number; toNode: string; toInput: string }> = [];
  const bridgeNodes: Array<{ nodeId: string; classType: string }> = [];

  for (const [nodeId, node] of Object.entries(wf.nodes)) {
    if (
      node.classType.startsWith('vmotion.') ||
      node.classType === 'http.LocalModel' ||
      node.classType === 'inbox.AgentGen'
    ) {
      bridgeNodes.push({ nodeId, classType: node.classType });
    }
    for (const [inputName, val] of Object.entries(node.inputs)) {
      if (isWorkflowLink(val)) {
        edges.push({
          fromNode: val.$link[0],
          fromSlot: val.$link[1],
          toNode: nodeId,
          toInput: inputName,
        });
      }
    }
  }

  return {
    revision: snapshot.revision,
    workflowPath: req.workflowPath,
    fileHash: hash(text),
    id: wf.id,
    name: wf.name,
    ...(wf.description ? { description: wf.description } : {}),
    modality: wf.modality,
    provider: wf.provider,
    pinnedInputs: wf.pinnedInputs,
    nodeCount: Object.keys(wf.nodes).length,
    edgeCount: edges.length,
    bridgeNodes,
    edges,
    nodes: wf.nodes,
    inferredSlotMap: inferRecipeSlotMap(wf),
    dependencies: inspectRecipeDependencies(wf),
    ...(req.detail ? { portSignatures: wf.portSignatures } : {}),
  };
}

const optionalPipelineBindSchema = z
  .object({
    flowPath: z.string().min(1).max(300),
    nodeId: flowNodeIdSchema,
    slotMap: pipelineSlotMapSchema.optional(),
  })
  .strict()
  .optional();

const workflowPlanActionOptions = [
  z
    .object({
      op: z.literal('create'),
      id: workflowIdSchema,
      name: z.string().min(1).max(240).optional(),
      template: z
        .enum([
          'empty',
          'comfy-txt2img',
          'comfy-inpaint-canvas',
          'comfy-i2v-4n1',
          'local-tts',
          'inbox-gen',
        ])
        .default('comfy-txt2img'),
      modality: workflowModalitySchema.optional(),
      bindToNode: optionalPipelineBindSchema,
    })
    .strict(),
  z
    .object({
      op: z.literal('importJson'),
      id: workflowIdSchema.optional(),
      name: z.string().min(1).max(240).optional(),
      modality: workflowModalitySchema.optional(),
      workflowJson: z.record(z.unknown()),
      bindToNode: optionalPipelineBindSchema,
    })
    .strict(),
  z
    .object({
      op: z.literal('importPng'),
      id: workflowIdSchema.optional(),
      name: z.string().min(1).max(240).optional(),
      modality: workflowModalitySchema.optional(),
      pngPath: z.string().min(1).max(300).optional(),
      pngBase64: z.string().min(16).max(30_000_000).optional(),
      bindToNode: optionalPipelineBindSchema,
    })
    .strict(),
  z
    .object({
      op: z.literal('upsertNode'),
      nodeId: workflowNodeKeySchema,
      node: workflowGraphNodeSchema,
      signature: workflowNodeSignatureSchema.optional(),
    })
    .strict(),
  z
    .object({
      op: z.literal('removeNode'),
      nodeId: workflowNodeKeySchema,
    })
    .strict(),
  z
    .object({
      op: z.literal('connect'),
      fromNode: workflowNodeKeySchema,
      fromSlot: z.number().int().nonnegative().max(128).default(0),
      toNode: workflowNodeKeySchema,
      toInput: z.string().min(1).max(120),
    })
    .strict(),
  z
    .object({
      op: z.literal('disconnect'),
      nodeId: workflowNodeKeySchema,
      inputName: z.string().min(1).max(120),
      fallbackValue: workflowInputValueSchema.optional(),
    })
    .strict(),
  z
    .object({
      op: z.literal('setInputs'),
      nodeId: workflowNodeKeySchema.optional(),
      inputs: z.record(workflowInputValueSchema).optional(),
      params: z.record(workflowInputValueSchema).optional(),
      name: z.string().min(1).max(240).optional(),
      modality: workflowModalitySchema.optional(),
      provider: workflowProviderKindSchema.optional(),
    })
    .strict(),
  z
    .object({
      op: z.literal('pinInput'),
      pinKey: z.string().min(1).max(80),
      pin: workflowPinnedInputSchema,
    })
    .strict(),
  z
    .object({
      op: z.literal('unpinInput'),
      pinKey: z.string().min(1).max(80),
    })
    .strict(),
  z
    .object({
      op: z.literal('replaceGraph'),
      workflow: generativeWorkflowSchema,
    })
    .strict(),
  z
    .object({
      op: z.literal('bindToFlowNode'),
      flowPath: z.string().min(1).max(300),
      nodeId: flowNodeIdSchema,
      slot: z.enum(['visual', 'voice']).default('visual'),
      backend: z.enum(['comfyui-recipe', 'http-local', 'agent-inbox']).optional(),
      slotMap: pipelineSlotMapSchema.optional(),
      preset: z.string().max(120).optional(),
      params: z.record(z.unknown()).optional(),
      fitPolicy: z.enum(['trim', 'fit-speed', 'extend-shot', 'freeze-frame']).optional(),
    })
    .strict(),
] as const;

const rawWorkflowPlanActionSchema = z.discriminatedUnion('op', workflowPlanActionOptions);
export const workflowPlanActionSchema = rawWorkflowPlanActionSchema as unknown as z.ZodType<
  z.output<typeof rawWorkflowPlanActionSchema>,
  z.ZodTypeDef,
  z.input<typeof rawWorkflowPlanActionSchema>
>;

export const workflowPlanSchema = z
  .object({
    workflowPath: z.string().min(1).max(300).optional(),
    action: workflowPlanActionSchema,
    inline: z.boolean().default(false),
  })
  .strict();

function resolveExistingWorkflow(
  snapshot: Snapshot,
  workflowPath: string | undefined,
): { path: string; text: string; doc: GenerativeWorkflow } {
  if (!workflowPath) {
    throw new VmotionError(
      'WORKFLOW_REQUIRED',
      'Pass workflowPath (e.g. "components/workflows/shot-gen.workflow.json")',
    );
  }
  const text = snapshot.files[workflowPath];
  if (text === undefined) {
    throw new VmotionError(
      'WORKFLOW_NOT_FOUND',
      `Workflow "${workflowPath}" does not exist`,
      { workflowPath },
    );
  }
  return {
    path: workflowPath,
    text,
    doc: generativeWorkflowSchema.parse(JSON.parse(text)),
  };
}

function appendFlowNodeBindEdits(
  snapshot: Snapshot,
  edits: FileEdit[],
  wfPath: string,
  wfDoc: GenerativeWorkflow,
  opts: {
    flowPath: string;
    nodeId: string;
    slot?: 'visual' | 'voice';
    backend?: 'comfyui-recipe' | 'http-local' | 'agent-inbox';
    slotMap?: z.infer<typeof pipelineSlotMapSchema>;
    preset?: string;
    params?: Record<string, unknown>;
    fitPolicy?: 'trim' | 'fit-speed' | 'extend-shot' | 'freeze-frame';
  },
) {
  const baseScenes = snapshot.scenes.filter(
    (_, i) => !isVirtualFlowSceneFile(snapshot.project.scenes[i]),
  );
  const bundle = resolveFlowBundle(
    snapshot.files,
    opts.flowPath,
    snapshot.project,
    baseScenes,
  );
  const entry = bundle.entries.get(opts.nodeId);
  if (!entry) {
    throw new VmotionError(
      'FLOW_MISSING_NODE',
      `Flow node "${opts.nodeId}" not found in "${opts.flowPath}"`,
    );
  }
  const updatedNode = structuredClone(entry.rawNode);
  if (isPipelineGenNode(updatedNode)) {
    const cleanParams: Record<string, string | number | boolean> = { ...updatedNode.engine.params };
    for (const [k, v] of Object.entries(opts.params ?? {})) {
      if (typeof v === 'string' || typeof v === 'number' || typeof v === 'boolean') {
        cleanParams[k] = v;
      }
    }
    const inferredBackend: 'comfyui-recipe' | 'http-local' | 'agent-inbox' =
      opts.backend ??
      (wfDoc.provider === 'http-local'
        ? 'http-local'
        : wfDoc.provider === 'agent-inbox'
          ? 'agent-inbox'
          : 'comfyui-recipe');
    updatedNode.engine = {
      ...updatedNode.engine,
      backend: inferredBackend,
      workflow: wfPath,
      slotMap: opts.slotMap ?? inferRecipeSlotMap(wfDoc),
      ...(opts.preset !== undefined ? { preset: opts.preset } : {}),
      params: cleanParams,
    };
    if (opts.fitPolicy && updatedNode.type === 'gen-video') {
      updatedNode.fitPolicy = opts.fitPolicy === 'freeze-frame' ? 'trim' : opts.fitPolicy;
    }
  } else if (opts.slot === 'voice') {
    if (updatedNode.type !== 'shot') {
      throw new VmotionError(
        'FLOW_NODE_KIND',
        `Only "shot" or "gen-tts" nodes support voice workflow binding (got "${updatedNode.type}")`,
      );
    }
    const existingText =
      updatedNode.voice?.kind === 'tts'
        ? updatedNode.voice.text
        : (updatedNode.intent ?? '请填写台词');
    updatedNode.voice = {
      kind: 'tts',
      text: existingText,
      provider:
        wfDoc.provider === 'comfyui'
          ? 'comfyui'
          : wfDoc.provider === 'agent-inbox'
            ? 'agent-inbox'
            : 'http-local',
      workflow: wfPath,
      speed: updatedNode.voice?.kind === 'tts' ? updatedNode.voice.speed : 1,
      volume: updatedNode.voice?.kind === 'tts' ? updatedNode.voice.volume : 1,
    };
  } else {
    if (updatedNode.type !== 'shot' && updatedNode.type !== 'broll-overlay') {
      throw new VmotionError(
        'FLOW_NODE_KIND',
        `Only "shot", "broll-overlay", or "gen-*" nodes support workflow binding`,
      );
    }
    updatedNode.visual = {
      kind: 'workflow',
      workflow: wfPath,
      modality: wfDoc.modality === 'video' ? 'video' : 'image',
      params: opts.params ?? {},
      fitPolicy: opts.fitPolicy === 'freeze-frame' ? 'trim' : (opts.fitPolicy ?? 'trim'),
      fallbackColor: '#1a2234',
    };
  }
  const validatedNode = flowNodeSchema.parse(updatedNode);
  const { files: nextFiles } = writeNodeToBundleFiles(
    snapshot.files,
    bundle.flowPath,
    validatedNode,
  );
  for (const [f, content] of Object.entries(nextFiles)) {
    if (snapshot.files[f] !== content) {
      const orig = snapshot.files[f];
      edits.push({
        type: 'replace',
        path: f,
        expectedHash: orig === undefined ? null : hash(orig),
        content,
      });
    }
  }
}

export async function workflowPlan(root: string, snapshot: Snapshot, raw: unknown) {
  const req = workflowPlanSchema.parse(raw ?? {});
  const { action } = req;
  const edits: FileEdit[] = [];
  let targetPath = req.workflowPath;
  let resultDoc: GenerativeWorkflow | undefined;

  const { signatures: catalogSigs } = await loadObjectInfoCatalog(root, {
    snapshotFiles: snapshot.files,
    workflowPath: req.workflowPath,
  });

  if (action.op === 'create') {
    targetPath = targetPath ?? `components/workflows/${action.id}.workflow.json`;
    const existing = snapshot.files[targetPath];
    resultDoc = buildStarterWorkflow(
      action.template,
      action.id,
      action.name ?? action.id,
      action.modality,
    );
    for (const n of Object.values(resultDoc.nodes)) {
      if (catalogSigs[n.classType]) resultDoc.portSignatures[n.classType] = catalogSigs[n.classType];
    }
    edits.push({
      type: 'replace',
      path: targetPath,
      expectedHash: existing === undefined ? null : hash(existing),
      content: json(resultDoc),
    });
    if (action.bindToNode) {
      appendFlowNodeBindEdits(snapshot, edits, targetPath, resultDoc, action.bindToNode);
    }
  } else if (action.op === 'importJson') {
    resultDoc = importAnyWorkflowJson(action.workflowJson, {
      id: action.id,
      name: action.name,
      modality: action.modality,
      objectInfo: catalogSigs,
    });
    targetPath = targetPath ?? `components/workflows/${resultDoc.id}.workflow.json`;
    const existing = snapshot.files[targetPath];
    edits.push({
      type: 'replace',
      path: targetPath,
      expectedHash: existing === undefined ? null : hash(existing),
      content: json(resultDoc),
    });
    if (action.bindToNode) {
      appendFlowNodeBindEdits(snapshot, edits, targetPath, resultDoc, action.bindToNode);
    }
  } else if (action.op === 'importPng') {
    let bytes: Uint8Array;
    if (action.pngBase64) {
      bytes = new Uint8Array(Buffer.from(action.pngBase64, 'base64'));
    } else if (action.pngPath) {
      bytes = new Uint8Array(await readFile(safePath(root, action.pngPath)));
    } else {
      throw new VmotionError(
        'WORKFLOW_PNG_INPUT',
        'importPng requires either pngPath (relative to project root) or pngBase64',
      );
    }
    resultDoc = extractComfyWorkflowFromPng(bytes, {
      id: action.id,
      name: action.name,
      modality: action.modality,
      objectInfo: catalogSigs,
    });
    targetPath = targetPath ?? `components/workflows/${resultDoc.id}.workflow.json`;
    const existing = snapshot.files[targetPath];
    edits.push({
      type: 'replace',
      path: targetPath,
      expectedHash: existing === undefined ? null : hash(existing),
      content: json(resultDoc),
    });
    if (action.bindToNode) {
      appendFlowNodeBindEdits(snapshot, edits, targetPath, resultDoc, action.bindToNode);
    }
  } else if (action.op === 'bindToFlowNode') {
    const wfCheck = resolveExistingWorkflow(snapshot, targetPath);
    resultDoc = wfCheck.doc;
    appendFlowNodeBindEdits(snapshot, edits, wfCheck.path, wfCheck.doc, {
      flowPath: action.flowPath,
      nodeId: action.nodeId,
      slot: action.slot,
      backend: action.backend,
      slotMap: action.slotMap,
      preset: action.preset,
      params: action.params,
      fitPolicy: action.fitPolicy,
    });
  } else {
    const cur = resolveExistingWorkflow(snapshot, targetPath);
    targetPath = cur.path;
    let draft = structuredClone(cur.doc);

    if (action.op === 'replaceGraph') {
      draft = structuredClone(action.workflow);
    } else if (action.op === 'upsertNode') {
      draft.nodes[action.nodeId] = action.node;
      const sig = action.signature ?? catalogSigs[action.node.classType];
      if (sig) draft.portSignatures[action.node.classType] = sig;
      draft.nodes = autoLayoutWorkflowNodes(draft.nodes);
    } else if (action.op === 'removeNode') {
      delete draft.nodes[action.nodeId];
      for (const node of Object.values(draft.nodes)) {
        for (const [inKey, inVal] of Object.entries(node.inputs)) {
          if (isWorkflowLink(inVal) && inVal.$link[0] === action.nodeId) {
            delete node.inputs[inKey];
          }
        }
      }
      for (const [pinKey, pin] of Object.entries(draft.pinnedInputs)) {
        if (pin.nodeId === action.nodeId) delete draft.pinnedInputs[pinKey];
      }
    } else if (action.op === 'connect') {
      if (!Object.hasOwn(draft.nodes, action.fromNode)) {
        throw new VmotionError('WORKFLOW_MISSING_NODE', `Source node "${action.fromNode}" not found`);
      }
      if (!Object.hasOwn(draft.nodes, action.toNode)) {
        throw new VmotionError('WORKFLOW_MISSING_NODE', `Target node "${action.toNode}" not found`);
      }
      draft.nodes[action.toNode].inputs[action.toInput] = {
        $link: [action.fromNode, action.fromSlot],
      };
    } else if (action.op === 'disconnect') {
      const target = draft.nodes[action.nodeId];
      if (!target) {
        throw new VmotionError('WORKFLOW_MISSING_NODE', `Node "${action.nodeId}" not found`);
      }
      if (action.fallbackValue !== undefined) {
        target.inputs[action.inputName] = action.fallbackValue;
      } else {
        delete target.inputs[action.inputName];
      }
    } else if (action.op === 'setInputs') {
      if (action.name) draft.name = action.name;
      if (action.modality) draft.modality = action.modality;
      if (action.provider) draft.provider = action.provider;
      if (action.nodeId && action.inputs) {
        const target = draft.nodes[action.nodeId];
        if (!target) {
          throw new VmotionError('WORKFLOW_MISSING_NODE', `Node "${action.nodeId}" not found`);
        }
        target.inputs = { ...target.inputs, ...action.inputs };
      }
      if (action.params) {
        for (const [pinKey, val] of Object.entries(action.params)) {
          const pin = draft.pinnedInputs[pinKey];
          if (pin && draft.nodes[pin.nodeId]) {
            draft.nodes[pin.nodeId].inputs[pin.inputName] = val;
          }
        }
      }
    } else if (action.op === 'pinInput') {
      draft.pinnedInputs[action.pinKey] = action.pin;
    } else if (action.op === 'unpinInput') {
      delete draft.pinnedInputs[action.pinKey];
    }

    resultDoc = generativeWorkflowSchema.parse(draft);
    edits.push({
      type: 'replace',
      path: cur.path,
      expectedHash: hash(cur.text),
      content: json(resultDoc),
    });
  }

  if (edits.length === 0) {
    throw new VmotionError('NO_CHANGES', 'Workflow plan produced no file changes');
  }
  const operations: Operation[] = [{ type: 'editFiles', edits }];
  const candidateSnapshot = applyOperations(root, snapshot, operations);
  const diagnostics = await validateSnapshot(root, candidateSnapshot);
  const errors = diagnostics.filter((d) => d.severity === 'error');
  if (errors.length > 0) {
    throw new VmotionError(
      'VALIDATION_FAILED',
      `Workflow candidate failed validation: ${errors.map((d) => `${d.code}: ${d.message}`).join('; ')}`,
      errors,
    );
  }

  const candidateInput = {
    revision: snapshot.revision,
    operations,
    assetChecks: [],
    samples: [],
    width: 320,
    visual: false,
    determinism: true,
  };

  return builtinCandidate(
    root,
    candidateInput,
    candidateSnapshot.revision,
    req.inline ? 'inline' : 'stored',
    {
      action: action.op,
      workflowPath: targetPath,
      summary: `Workflow ${action.op}: ${targetPath}`,
      ...(resultDoc
        ? {
            workflowId: resultDoc.id,
            modality: resultDoc.modality,
            provider: resultDoc.provider,
            nodeCount: Object.keys(resultDoc.nodes).length,
            pinnedInputs: Object.keys(resultDoc.pinnedInputs),
          }
        : {}),
      changedFiles: edits.map((e) => e.path),
    },
  );
}
