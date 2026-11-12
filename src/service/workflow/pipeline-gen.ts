import { readdir, readFile } from 'node:fs/promises';
import path from 'node:path';
import { VmotionError, type Snapshot } from '../../core/model.js';
import type {
  FlowCue,
  FlowNode,
  PipelineBrandPackNode,
  PipelineGenImageNode,
  PipelineGenTtsNode,
  PipelineGenVideoNode,
  PipelineSlotMap,
  PipelineStyleCardNode,
  PipelineVoiceProfileNode,
} from '../../core/flow-schema.js';
import type { CompiledFlowResult, ResolvedFlowBundle } from '../../core/flow-compiler.js';
import {
  alignLatentFrames4n1,
  generativeWorkflowSchema,
  type GenerativeWorkflow,
  type WorkflowInputValue,
  type WorkflowModality,
} from '../../core/workflow-schema.js';
import {
  applyRecipeSlotValues,
  inferRecipeSlotMap,
} from '../../core/workflow-convert.js';
import { safePath } from '../project.js';
import { GEN_TAKES_REL_DIR } from './providers.js';
import { buildStarterWorkflow } from './templates.js';
import { uploadToComfyUi } from './bridges.js';

export interface StagedTakeRecord {
  takeId: string;
  runId: string;
  scope: string;
  workflowPath?: string;
  workflowId: string;
  modality: WorkflowModality;
  provider: 'comfyui' | 'http-local' | 'agent-inbox';
  flowPath?: string;
  nodeId?: string;
  itemId?: string;
  sceneId?: string;
  seed?: number;
  params: Record<string, unknown>;
  file: string;
  ext: string;
  bytes: number;
  sha256: string;
  width?: number;
  height?: number;
  durationSeconds?: number;
  sampleRate?: number;
  cues?: FlowCue[];
  createdAt: string;
}

export function sanitizeScopePart(raw: string | undefined): string {
  return (raw ?? 'general').replace(/[^a-zA-Z0-9_-]/g, '_').slice(0, 64) || 'general';
}

export function summarizeTake(t: StagedTakeRecord) {
  return {
    takeId: t.takeId,
    scope: t.scope,
    modality: t.modality,
    provider: t.provider,
    ...(t.workflowPath ? { workflowPath: t.workflowPath } : {}),
    ...(t.nodeId ? { nodeId: t.nodeId } : {}),
    ...(t.itemId ? { itemId: t.itemId } : {}),
    ...(t.sceneId ? { sceneId: t.sceneId } : {}),
    ...(t.seed !== undefined ? { seed: t.seed } : {}),
    file: t.file,
    ext: t.ext,
    bytes: t.bytes,
    sha256: t.sha256.slice(0, 16),
    ...(t.width ? { width: t.width, height: t.height } : {}),
    ...(t.durationSeconds !== undefined ? { durationSeconds: t.durationSeconds } : {}),
    ...(t.cues ? { cuesCount: t.cues.length } : {}),
    createdAt: t.createdAt,
  };
}

export async function scanStagedTakes(
  root: string,
  filterScope?: string,
): Promise<StagedTakeRecord[]> {
  const baseDir = safePath(root, GEN_TAKES_REL_DIR);
  const found: StagedTakeRecord[] = [];
  let scopes: string[] = [];
  try {
    scopes = await readdir(baseDir);
  } catch {
    return [];
  }

  for (const sc of scopes) {
    if (filterScope && sc !== sanitizeScopePart(filterScope)) continue;
    const scDir = path.join(baseDir, sc);
    let takeDirs: string[] = [];
    try {
      takeDirs = await readdir(scDir);
    } catch {
      continue;
    }
    for (const td of takeDirs) {
      try {
        const raw = JSON.parse(
          await readFile(path.join(scDir, td, 'take.json'), 'utf8'),
        ) as StagedTakeRecord;
        if (raw && typeof raw.takeId === 'string') found.push(raw);
      } catch {}
    }
  }
  found.sort((a, b) => b.createdAt.localeCompare(a.createdAt));
  return found;
}

export type PipelineGenNode =
  | PipelineGenImageNode
  | PipelineGenVideoNode
  | PipelineGenTtsNode;

export function isPipelineGenNode(node: FlowNode): node is PipelineGenNode {
  return node.type === 'gen-image' || node.type === 'gen-video' || node.type === 'gen-tts';
}

export interface ResolvedPipelineItemJob {
  itemId: string;
  index: number;
  label: string;
  modality: WorkflowModality;
  provider: 'comfyui' | 'http-local' | 'agent-inbox';
  workflow: GenerativeWorkflow;
  workflowPath?: string;
  slotMap: PipelineSlotMap;
  composedPrompt: string;
  negativePrompt: string;
  voiceText: string;
  width: number;
  height: number;
  durationSeconds: number;
  frames4n1: number;
  seed?: number;
  refAssetId?: string;
  styleRefAssetId?: string;
  voiceRefAssetId?: string;
  ttsPreset?: string;
  voicePreset?: string;
  speed: number;
  params: Record<string, WorkflowInputValue>;
}

function computeAspectDimensions(
  policy: 'project' | '16:9' | '9:16' | '1:1' | undefined,
  projectWidth: number,
  projectHeight: number,
): { width: number; height: number } {
  const align8 = (v: number) => Math.max(64, Math.round(v / 8) * 8);
  if (!policy || policy === 'project') {
    return { width: align8(projectWidth), height: align8(projectHeight) };
  }
  const longSide = Math.min(1536, Math.max(768, Math.max(projectWidth, projectHeight)));
  if (policy === '16:9') {
    return { width: align8(longSide), height: align8((longSide * 9) / 16) };
  }
  if (policy === '9:16') {
    return { width: align8((longSide * 9) / 16), height: align8(longSide) };
  }
  const sq = align8(Math.min(1024, longSide));
  return { width: sq, height: sq };
}

function findUpstreamConnectedNode<T extends FlowNode['type']>(
  bundle: ResolvedFlowBundle,
  toNode: string,
  toPort: string,
  expectedType: T,
): Extract<FlowNode, { type: T }> | undefined {
  const edge = bundle.document.edges.find((e) => e.toNode === toNode && e.toPort === toPort);
  if (!edge) return undefined;
  const entry = bundle.entries.get(edge.fromNode);
  if (!entry || !entry.node.enabled || entry.node.type !== expectedType) return undefined;
  return entry.node as Extract<FlowNode, { type: T }>;
}

/**
 * Resolves one or more concrete generation jobs for a pipeline `gen-image`, `gen-video`, or
 * `gen-tts` node, automatically pulling composed style prompts, negative prompts, aspect ratio,
 * voice profiles, and upstream reference visuals from the 2D pipeline graph.
 */
export function resolvePipelineGenJobs(
  snapshot: Snapshot,
  bundle: ResolvedFlowBundle,
  compiled: CompiledFlowResult,
  node: PipelineGenNode,
  options: {
    itemId?: string;
    allUnbaked?: boolean;
    explicitWorkflowPath?: string;
    explicitWorkflow?: GenerativeWorkflow;
    explicitParams?: Record<string, WorkflowInputValue>;
    explicitSeed?: number;
  },
): ResolvedPipelineItemJob[] {
  const report = compiled.bakeReports?.[node.id];
  if (!report || report.items.length === 0) {
    throw new VmotionError(
      'FLOW_GEN_EMPTY',
      `Pipeline node "${node.id}" has no evaluated items to generate`,
      { nodeId: node.id },
    );
  }

  let selectedItems = report.items;
  if (options.itemId) {
    const exact = report.items.find((it) => it.itemId === options.itemId);
    if (!exact) {
      throw new VmotionError(
        'FLOW_MISSING_ITEM',
        `Item "${options.itemId}" not found on pipeline node "${node.id}" (available: ${report.items.map((i) => i.itemId).join(', ')})`,
        { nodeId: node.id, itemId: options.itemId },
      );
    }
    selectedItems = [exact];
  } else if (options.allUnbaked) {
    selectedItems = report.items.filter((it) => !it.isBaked);
  } else {
    const firstUnbaked = report.items.find((it) => !it.isBaked) ?? report.items[0];
    selectedItems = [firstUnbaked];
  }

  const styleCard: PipelineStyleCardNode | undefined =
    node.type === 'gen-image' || node.type === 'gen-video'
      ? findUpstreamConnectedNode(bundle, node.id, 'style', 'style-card')
      : undefined;
  const voiceProfile: PipelineVoiceProfileNode | undefined =
    node.type === 'gen-tts'
      ? findUpstreamConnectedNode(bundle, node.id, 'voiceStyle', 'voice-profile')
      : undefined;
  const brandPack: PipelineBrandPackNode | undefined = [...bundle.entries.values()]
    .map((e) => e.node)
    .find((n): n is PipelineBrandPackNode => n.enabled && n.type === 'brand-pack');

  const modality: WorkflowModality =
    node.type === 'gen-video' ? 'video' : node.type === 'gen-tts' ? 'tts' : 'image';

  // Determine backend & workflow recipe
  const effectiveBackend =
    node.type === 'gen-tts' && voiceProfile?.provider === 'comfyui'
      ? 'comfyui-recipe'
      : node.type === 'gen-tts' && voiceProfile?.provider === 'agent-inbox'
        ? 'agent-inbox'
        : node.engine.backend;

  const wfPath =
    options.explicitWorkflowPath ??
    node.engine.workflow ??
    (node.type === 'gen-tts' ? voiceProfile?.workflow : undefined);

  let baseWorkflow: GenerativeWorkflow;
  if (options.explicitWorkflow) {
    baseWorkflow = options.explicitWorkflow;
  } else if (wfPath && snapshot.files[wfPath] !== undefined) {
    baseWorkflow = generativeWorkflowSchema.parse(JSON.parse(snapshot.files[wfPath]));
  } else if (wfPath) {
    throw new VmotionError(
      'WORKFLOW_NOT_FOUND',
      `Recipe workflow "${wfPath}" bound to "${node.id}" was not found in project`,
      { workflowPath: wfPath, nodeId: node.id },
    );
  } else if (effectiveBackend === 'agent-inbox') {
    baseWorkflow = buildStarterWorkflow(
      'inbox-gen',
      `${node.id}-inbox`,
      node.name ?? node.id,
      modality,
    );
  } else if (effectiveBackend === 'http-local') {
    baseWorkflow = buildStarterWorkflow(
      'local-tts',
      `${node.id}-http`,
      node.name ?? node.id,
      modality,
    );
    baseWorkflow.modality = modality;
  } else {
    // Starter ComfyUI recipe fallback when no custom `.workflow.json` is bound yet
    const starterKind =
      modality === 'video'
        ? 'comfy-i2v-4n1'
        : modality === 'tts'
          ? 'local-tts'
          : 'comfy-txt2img';
    baseWorkflow = buildStarterWorkflow(
      starterKind,
      `${node.id}-recipe`,
      node.name ?? node.id,
      modality,
    );
  }

  const inferredSlots = inferRecipeSlotMap(baseWorkflow);
  const mergedSlotMap: PipelineSlotMap = {
    ...inferredSlots,
    ...node.engine.slotMap,
  };

  const dims = computeAspectDimensions(
    styleCard?.aspectPolicy,
    snapshot.project.width,
    snapshot.project.height,
  );
  const projectFps = snapshot.project.fps.num / snapshot.project.fps.den;

  const provider: 'comfyui' | 'http-local' | 'agent-inbox' =
    effectiveBackend === 'agent-inbox'
      ? 'agent-inbox'
      : effectiveBackend === 'http-local'
        ? 'http-local'
        : baseWorkflow.provider;

  return selectedItems.map((item, jobIdx) => {
    const durSec =
      item.durationSeconds ??
      (node.type === 'gen-video'
        ? node.defaultSeconds
        : brandPack?.defaultTiming.seconds ?? 3);
    const frames4n1 = alignLatentFrames4n1(Math.max(1, Math.round(durSec * projectFps)));

    const computedSeed =
      options.explicitSeed !== undefined
        ? options.explicitSeed + jobIdx
        : styleCard?.seedBase !== undefined
          ? styleCard.seedBase + item.index
          : undefined;

    const mergedParams: Record<string, WorkflowInputValue> = {
      ...node.engine.params,
      ...(options.explicitParams ?? {}),
    };

    const ttsPreset =
      node.type === 'gen-tts'
        ? voiceProfile?.provider &&
          !['comfyui', 'agent-inbox', 'local-tts'].includes(voiceProfile.provider)
          ? voiceProfile.provider
          : (node.engine.preset || 'cosyvoice')
        : node.engine.preset;

    return {
      itemId: item.itemId,
      index: item.index,
      label: item.label,
      modality,
      provider,
      workflow: structuredClone(baseWorkflow),
      ...(wfPath ? { workflowPath: wfPath } : {}),
      slotMap: mergedSlotMap,
      composedPrompt: item.composedPrompt,
      negativePrompt: item.negativePrompt,
      voiceText: item.voiceText,
      width: dims.width,
      height: dims.height,
      durationSeconds: durSec,
      frames4n1,
      ...(computedSeed !== undefined ? { seed: computedSeed } : {}),
      ...(item.refAssetId && node.type !== 'gen-tts' ? { refAssetId: item.refAssetId } : {}),
      ...(styleCard?.referenceAssetIds[0]
        ? { styleRefAssetId: styleCard.referenceAssetIds[0] }
        : {}),
      ...(node.type === 'gen-tts'
        ? {
            voiceRefAssetId: voiceProfile?.voiceRefAssetId ?? item.refAssetId,
            voicePreset: voiceProfile?.voicePreset ?? 'narrator',
          }
        : {}),
      ...(ttsPreset ? { ttsPreset } : {}),
      speed: voiceProfile?.speed ?? 1.0,
      params: mergedParams,
    };
  });
}

/**
 * Uploads any referenced project assets (`refAssetId`, `styleRefAssetId`, `voiceRefAssetId`)
 * to ComfyUI and applies `job.slotMap` overrides onto `job.workflow` before `compileWorkflowToComfyApi`.
 */
export async function hydrateComfyRecipeForJob(
  root: string,
  snapshot: Snapshot,
  baseUrl: string,
  job: ResolvedPipelineItemJob,
  signal: AbortSignal,
): Promise<GenerativeWorkflow> {
  const uploadAssetById = async (assetId: string | undefined): Promise<string | undefined> => {
    if (!assetId) return undefined;
    const asset = snapshot.project.assets.find((a) => a.id === assetId);
    if (!asset) return undefined;
    const bytes = await readFile(safePath(root, asset.path));
    const ext = path.extname(asset.path).toLowerCase() || '.png';
    const mime =
      asset.type === 'audio' ? 'audio/wav' : asset.type === 'video' ? 'video/mp4' : 'image/png';
    return uploadToComfyUi(
      baseUrl,
      `vmotion_pipe_${asset.id}${ext}`,
      bytes,
      mime,
      signal,
    );
  };

  const [upRefImage, upStyleImage, upVoiceAudio] = await Promise.all([
    job.slotMap.refImage && job.refAssetId ? uploadAssetById(job.refAssetId) : Promise.resolve(undefined),
    job.slotMap.styleRefImage && job.styleRefAssetId
      ? uploadAssetById(job.styleRefAssetId)
      : Promise.resolve(undefined),
    job.slotMap.voiceRefAudio && job.voiceRefAssetId
      ? uploadAssetById(job.voiceRefAssetId)
      : Promise.resolve(undefined),
  ]);

  return applyRecipeSlotValues(job.workflow, job.slotMap, {
    prompt: job.modality === 'tts' ? job.voiceText : job.composedPrompt,
    negativePrompt: job.negativePrompt || undefined,
    refImage: upRefImage,
    styleRefImage: upStyleImage,
    voiceRefAudio: upVoiceAudio,
    seed: job.seed,
    width: job.width,
    height: job.height,
    frames: job.modality === 'video' ? job.frames4n1 : undefined,
    speed: job.speed,
  });
}
