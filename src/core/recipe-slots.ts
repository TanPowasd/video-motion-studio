import {
  isWorkflowLink,
  type GenerativeWorkflow,
  type WorkflowInputValue,
} from './workflow-schema.js';
import type { PipelineSlotMap, PipelineSlotTarget } from './pipeline-schema.js';

export interface RecipeModelDependency {
  nodeId: string;
  classType: string;
  inputName: string;
  filename: string;
}

export interface RecipeCandidateInputSlot {
  nodeId: string;
  title: string;
  classType: string;
  inputName: string;
  valueType: 'string' | 'number' | 'boolean' | 'image' | 'audio';
  currentValue: unknown;
}

export interface RecipeDependencyReport {
  classTypes: string[];
  models: RecipeModelDependency[];
  candidateSlots: RecipeCandidateInputSlot[];
}

export interface RecipeSlotRuntimeValues {
  prompt?: string;
  negativePrompt?: string;
  refImage?: string;
  endImage?: string;
  styleRefImage?: string;
  voiceRefAudio?: string;
  seed?: number;
  width?: number;
  height?: number;
  frames?: number;
  speed?: number;
}

const MODEL_INPUT_NAMES = new Set([
  'ckpt_name',
  'unet_name',
  'lora_name',
  'vae_name',
  'clip_name',
  'clip_name1',
  'clip_name2',
  'control_net_name',
  'ipadapter_file',
  'style_model_name',
  'model_name',
  'audio_model',
]);

/**
 * Inspects a `GenerativeWorkflow` recipe to extract all required ComfyUI node `classTypes`,
 * referenced model/checkpoint/LoRA filenames, and unlinked scalar/media inputs eligible for slot mapping.
 */
export function inspectRecipeDependencies(workflow: GenerativeWorkflow): RecipeDependencyReport {
  const classTypeSet = new Set<string>();
  const models: RecipeModelDependency[] = [];
  const candidateSlots: RecipeCandidateInputSlot[] = [];

  for (const [nodeId, node] of Object.entries(workflow.nodes)) {
    if (node.mute || node.bypass) continue;
    classTypeSet.add(node.classType);
    const title = node.title || node.classType;

    if (node.classType === 'LoadImage' || node.classType === 'vmotion.AssetInput' || node.classType === 'vmotion.CanvasFrame') {
      const inName = node.classType === 'vmotion.AssetInput' ? 'assetId' : 'image';
      candidateSlots.push({
        nodeId,
        title,
        classType: node.classType,
        inputName: inName,
        valueType: 'image',
        currentValue: node.inputs[inName] ?? '',
      });
    }
    if (node.classType === 'LoadAudio') {
      candidateSlots.push({
        nodeId,
        title,
        classType: node.classType,
        inputName: 'audio',
        valueType: 'audio',
        currentValue: node.inputs.audio ?? '',
      });
    }

    for (const [inputName, val] of Object.entries(node.inputs)) {
      if (isWorkflowLink(val)) continue;
      if (
        typeof val === 'string' &&
        val.trim() &&
        (MODEL_INPUT_NAMES.has(inputName) || /\.(safetensors|ckpt|pt|pth|bin|onnx|gguf)$/i.test(val))
      ) {
        models.push({
          nodeId,
          classType: node.classType,
          inputName,
          filename: val.trim(),
        });
        continue;
      }

      if (
        (node.classType === 'LoadImage' && inputName === 'image') ||
        (node.classType === 'LoadAudio' && inputName === 'audio') ||
        (node.classType === 'vmotion.AssetInput' && inputName === 'assetId')
      ) {
        continue;
      }

      if (typeof val === 'string' || typeof val === 'number' || typeof val === 'boolean') {
        candidateSlots.push({
          nodeId,
          title,
          classType: node.classType,
          inputName,
          valueType:
            typeof val === 'number' ? 'number' : typeof val === 'boolean' ? 'boolean' : 'string',
          currentValue: val,
        });
      }
    }
  }

  return {
    classTypes: [...classTypeSet].sort((a, b) => a.localeCompare(b, 'en')),
    models,
    candidateSlots,
  };
}

/**
 * Automatically infers semantic `PipelineSlotMap` bindings from an arbitrary ComfyUI or Vmotion
 * workflow graph so users never have to wire `KSampler` / `CLIPTextEncode` / `LoadImage` manually.
 */
export function inferRecipeSlotMap(workflow: GenerativeWorkflow): PipelineSlotMap {
  const slotMap: PipelineSlotMap = {};
  const nodes = workflow.nodes;

  // 1. Trace positive & negative conditioning upstream from sampler nodes
  const positiveTargets = new Set<string>();
  const negativeTargets = new Set<string>();
  const styleImageNodes = new Set<string>();
  const endImageNodes = new Set<string>();

  const traceUpstreamTextEncode = (
    startId: string,
    branch: 'positive' | 'negative',
    seen = new Set<string>(),
  ): string | undefined => {
    if (seen.has(startId)) return undefined;
    seen.add(startId);
    const n = nodes[startId];
    if (!n) return undefined;
    if (
      /CLIPTextEncode|TextEncode|Prompt/i.test(n.classType) &&
      (typeof n.inputs.text === 'string' || typeof n.inputs.prompt === 'string')
    ) {
      return startId;
    }
    // Prefer matching `positive` or `negative` conditioning input when traversing a multi-conditioning node (e.g. WanImageToVideo)
    const branchVal = n.inputs[branch];
    if (isWorkflowLink(branchVal)) {
      const hit = traceUpstreamTextEncode(branchVal.$link[0], branch, seen);
      if (hit) return hit;
    }
    for (const [inKey, v] of Object.entries(n.inputs)) {
      if (inKey === 'positive' || inKey === 'negative') continue;
      if (isWorkflowLink(v)) {
        const hit = traceUpstreamTextEncode(v.$link[0], branch, seen);
        if (hit) return hit;
      }
    }
    return undefined;
  };

  for (const node of Object.values(nodes)) {
    if (node.mute || node.bypass) continue;
    if (isWorkflowLink(node.inputs.positive)) {
      const hit = traceUpstreamTextEncode(node.inputs.positive.$link[0], 'positive');
      if (hit) positiveTargets.add(hit);
    }
    if (isWorkflowLink(node.inputs.negative)) {
      const hit = traceUpstreamTextEncode(node.inputs.negative.$link[0], 'negative');
      if (hit) negativeTargets.add(hit);
    }
    if (/Sampler|Guider/i.test(node.classType) && isWorkflowLink(node.inputs.conditioning)) {
      const hit = traceUpstreamTextEncode(node.inputs.conditioning.$link[0], 'positive');
      if (hit) positiveTargets.add(hit);
    }
    if (/IPAdapter|StyleModel|Redux/i.test(node.classType)) {
      for (const v of Object.values(node.inputs)) {
        if (isWorkflowLink(v)) styleImageNodes.add(v.$link[0]);
      }
    }
    for (const [inKey, v] of Object.entries(node.inputs)) {
      if (isWorkflowLink(v) && /^(end_image|last_image|image_end)$/i.test(inKey)) {
        endImageNodes.add(v.$link[0]);
      }
    }
  }

  // Also respect explicit `pinnedInputs` if already curated
  if (workflow.pinnedInputs.prompt && nodes[workflow.pinnedInputs.prompt.nodeId]) {
    slotMap.prompt = {
      nodeId: workflow.pinnedInputs.prompt.nodeId,
      inputName: workflow.pinnedInputs.prompt.inputName,
    };
  } else if (workflow.pinnedInputs.text && nodes[workflow.pinnedInputs.text.nodeId]) {
    slotMap.prompt = {
      nodeId: workflow.pinnedInputs.text.nodeId,
      inputName: workflow.pinnedInputs.text.inputName,
    };
  }
  if (workflow.pinnedInputs.negativePrompt && nodes[workflow.pinnedInputs.negativePrompt.nodeId]) {
    slotMap.negativePrompt = {
      nodeId: workflow.pinnedInputs.negativePrompt.nodeId,
      inputName: workflow.pinnedInputs.negativePrompt.inputName,
    };
  }
  if (workflow.pinnedInputs.seed && nodes[workflow.pinnedInputs.seed.nodeId]) {
    slotMap.seed = {
      nodeId: workflow.pinnedInputs.seed.nodeId,
      inputName: workflow.pinnedInputs.seed.inputName,
    };
  }

  for (const [nodeId, node] of Object.entries(nodes)) {
    if (node.mute || node.bypass) continue;
    const ct = node.classType;

    // Prompt & Negative Prompt
    if (/CLIPTextEncode|TextEncode/i.test(ct)) {
      const textField =
        typeof node.inputs.text === 'string'
          ? 'text'
          : typeof node.inputs.prompt === 'string'
            ? 'prompt'
            : undefined;
      if (textField) {
        if (negativeTargets.has(nodeId) || /neg|反向|负面/i.test(node.title ?? '')) {
          if (!slotMap.negativePrompt) slotMap.negativePrompt = { nodeId, inputName: textField };
        } else if (positiveTargets.has(nodeId) || !slotMap.prompt) {
          if (!slotMap.prompt || positiveTargets.has(nodeId)) {
            slotMap.prompt = { nodeId, inputName: textField };
          }
        }
      }
    } else if (ct === 'http.LocalModel' && !slotMap.prompt) {
      if (typeof node.inputs.text === 'string') {
        slotMap.prompt = { nodeId, inputName: 'text' };
      }
      if (typeof node.inputs.speed === 'number' && !slotMap.speed) {
        slotMap.speed = { nodeId, inputName: 'speed' };
      }
    } else if (ct === 'inbox.AgentGen' && !slotMap.prompt) {
      slotMap.prompt = { nodeId, inputName: 'prompt' };
    }

    // Seed
    if (!slotMap.seed && (/Sampler/i.test(ct) || ct === 'RandomNoise')) {
      if (typeof node.inputs.seed === 'number') {
        slotMap.seed = { nodeId, inputName: 'seed' };
      } else if (typeof node.inputs.noise_seed === 'number') {
        slotMap.seed = { nodeId, inputName: 'noise_seed' };
      }
    }

    // Dimensions & Video Frame Length
    if (
      /Empty.*Latent|WanImageToVideo|WanFirstLastFrameToVideo|LTXVImgToVideo|EmptyHunyuanLatentVideo/i.test(
        ct,
      )
    ) {
      if (typeof node.inputs.width === 'number' && !slotMap.width) {
        slotMap.width = { nodeId, inputName: 'width' };
      }
      if (typeof node.inputs.height === 'number' && !slotMap.height) {
        slotMap.height = { nodeId, inputName: 'height' };
      }
      if (typeof node.inputs.length === 'number' && !slotMap.frames) {
        slotMap.frames = { nodeId, inputName: 'length' };
      } else if (
        typeof node.inputs.batch_size === 'number' &&
        /AnimateDiff|Video/i.test(ct) &&
        !slotMap.frames
      ) {
        slotMap.frames = { nodeId, inputName: 'batch_size' };
      }
    }

    // Reference Images & Style Reference Images
    if (ct === 'LoadImage' || ct === 'vmotion.AssetInput' || ct === 'vmotion.CanvasFrame') {
      const isAudioAsset =
        ct === 'vmotion.AssetInput' &&
        typeof node.inputs.assetId === 'string' &&
        /voice|audio|tts|wav|mp3/i.test(node.inputs.assetId);
      if (isAudioAsset) {
        if (!slotMap.voiceRefAudio) slotMap.voiceRefAudio = { nodeId, inputName: 'assetId' };
        continue;
      }
      const inName = ct === 'vmotion.AssetInput' ? 'assetId' : 'image';
      if (styleImageNodes.has(nodeId) || /style|风格|垫图/i.test(node.title ?? '')) {
        if (!slotMap.styleRefImage) slotMap.styleRefImage = { nodeId, inputName: inName };
      } else if (endImageNodes.has(nodeId) || /end|last|尾帧/i.test(node.title ?? '')) {
        if (!slotMap.endImage) slotMap.endImage = { nodeId, inputName: inName };
      } else if (!slotMap.refImage) {
        slotMap.refImage = { nodeId, inputName: inName };
      } else if (!slotMap.styleRefImage) {
        slotMap.styleRefImage = { nodeId, inputName: inName };
      }
    }

    if (ct === 'LoadAudio' && !slotMap.voiceRefAudio) {
      slotMap.voiceRefAudio = { nodeId, inputName: 'audio' };
    }
  }

  return slotMap;
}

/**
 * Applies semantic slot values onto a cloned `GenerativeWorkflow` before compiling to ComfyUI API.
 * If a mapped image/audio slot points to `vmotion.CanvasFrame` or `vmotion.AssetInput` and a direct
 * ComfyUI uploaded filename is supplied, converts that node to `LoadImage` / `LoadAudio` in-memory.
 */
export function applyRecipeSlotValues(
  workflow: GenerativeWorkflow,
  slotMap: PipelineSlotMap,
  values: RecipeSlotRuntimeValues,
): GenerativeWorkflow {
  const next = structuredClone(workflow);

  const setTarget = (
    target: PipelineSlotTarget | undefined,
    val: WorkflowInputValue | undefined,
    mediaKind?: 'image' | 'audio',
  ) => {
    if (!target || val === undefined) return;
    const node = next.nodes[target.nodeId];
    if (!node) return;
    if (mediaKind === 'image' && typeof val === 'string') {
      if (node.classType === 'vmotion.CanvasFrame' || node.classType === 'vmotion.AssetInput') {
        node.classType = 'LoadImage';
        node.inputs = { image: val };
        return;
      }
    }
    if (mediaKind === 'audio' && typeof val === 'string') {
      if (node.classType === 'vmotion.AssetInput') {
        node.classType = 'LoadAudio';
        node.inputs = { audio: val };
        return;
      }
    }
    node.inputs[target.inputName] = val;
  };

  setTarget(slotMap.prompt, values.prompt);
  setTarget(slotMap.negativePrompt, values.negativePrompt);
  setTarget(slotMap.refImage, values.refImage, 'image');
  setTarget(slotMap.endImage, values.endImage, 'image');
  setTarget(slotMap.styleRefImage, values.styleRefImage, 'image');
  setTarget(slotMap.voiceRefAudio, values.voiceRefAudio, 'audio');
  setTarget(slotMap.seed, values.seed);
  setTarget(slotMap.width, values.width);
  setTarget(slotMap.height, values.height);
  setTarget(slotMap.frames, values.frames);
  setTarget(slotMap.speed, values.speed);

  return next;
}

/**
 * Rewrites referenced checkpoint/LoRA/VAE filenames inside a `GenerativeWorkflow` according to
 * `modelRemap` (oldFilename -> newFilename), used when importing `.vmpack` templates onto another machine.
 */
export function remapRecipeModels(
  workflow: GenerativeWorkflow,
  modelRemap: Record<string, string>,
): { workflow: GenerativeWorkflow; replacedCount: number } {
  const entries = Object.entries(modelRemap).filter(([k, v]) => k.trim() && v.trim() && k !== v);
  if (entries.length === 0) return { workflow, replacedCount: 0 };

  const remapLookup = new Map(entries);
  const next = structuredClone(workflow);
  let replacedCount = 0;

  for (const node of Object.values(next.nodes)) {
    for (const [inName, val] of Object.entries(node.inputs)) {
      if (typeof val === 'string' && remapLookup.has(val)) {
        node.inputs[inName] = remapLookup.get(val)!;
        replacedCount++;
      }
    }
  }
  return { workflow: next, replacedCount };
}
