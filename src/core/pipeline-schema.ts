import { z } from 'zod';
import {
  finite,
  flowCueSchema,
  flowNodeCommonFields,
  flowNodeIdSchema,
  flowSoundBedSchema,
  flowSubtitleSchema,
  flowTimingSchema,
  flowTransitionSchema,
  nonnegative,
  positive,
} from './flow-primitives.js';

export const pipelinePortTypeSchema = z.enum([
  'SHOT_SPEC',
  'STYLE',
  'VOICE_STYLE',
  'BRAND',
  'AUDIO_BED',
  'VISUAL',
  'AUDIO',
  'CLIP_STREAM',
]);
export type PipelinePortType = z.output<typeof pipelinePortTypeSchema>;

export type PipelineNodeCategory =
  | 'episode-input'
  | 'style-lock'
  | 'generative'
  | 'programmable'
  | 'output';

export interface PipelinePortDescriptor {
  name: string;
  label: string;
  type: PipelinePortType;
  optional?: boolean;
}

export interface PipelineNodeDescriptor {
  type: string;
  category: PipelineNodeCategory;
  title: string;
  badge: string;
  description: string;
  defaultLocked: boolean;
  inputs: PipelinePortDescriptor[];
  outputs: PipelinePortDescriptor[];
}

export const pipelinePortNameSchema = z
  .string()
  .min(1)
  .max(64)
  .regex(/^[a-zA-Z0-9_]+$/, 'Port names must use ASCII letters, digits or underscores');

export const pipelineEdgeSchema = z
  .object({
    id: flowNodeIdSchema,
    fromNode: flowNodeIdSchema,
    fromPort: pipelinePortNameSchema,
    toNode: flowNodeIdSchema,
    toPort: pipelinePortNameSchema,
  })
  .strict()
  .refine((e) => e.fromNode !== e.toNode, 'Pipeline edge cannot connect a node to itself');
export type PipelineEdge = z.output<typeof pipelineEdgeSchema>;

export const pipelineGroupSchema = z
  .object({
    id: flowNodeIdSchema,
    title: z.string().min(1).max(160),
    color: z.string().min(1).max(64).default('var(--vm-ai)'),
    bounds: z.tuple([finite, finite, positive.max(20000), positive.max(20000)]),
    locked: z.boolean().default(false),
  })
  .strict();
export type PipelineGroup = z.output<typeof pipelineGroupSchema>;

export const pipelineViewportSchema = z
  .object({
    x: finite.default(0),
    y: finite.default(0),
    zoom: positive.min(0.15).max(4).default(1),
  })
  .strict();
export type PipelineViewport = z.output<typeof pipelineViewportSchema>;

export const pipelineEpisodeInputSchema = z
  .object({
    key: flowNodeIdSchema,
    nodeId: flowNodeIdSchema,
    field: z.string().min(1).max(120),
    label: z.string().min(1).max(160),
    description: z.string().max(600).optional(),
    kind: z
      .enum(['script-items', 'string', 'asset', 'asset-list', 'number'])
      .default('script-items'),
  })
  .strict();
export type PipelineEpisodeInput = z.output<typeof pipelineEpisodeInputSchema>;

export const pipelineTemplateOriginSchema = z
  .object({
    id: flowNodeIdSchema,
    name: z.string().min(1).max(240),
    version: z.string().min(1).max(64).default('1.0.0'),
    contentHash: z.string().min(1).max(128),
    importedAt: z.string().max(80).optional(),
  })
  .strict();
export type PipelineTemplateOrigin = z.output<typeof pipelineTemplateOriginSchema>;

export function detectPipelineCycle(edges: readonly PipelineEdge[]): string[] | null {
  const adj = new Map<string, string[]>();
  for (const e of edges) {
    const list = adj.get(e.fromNode) ?? [];
    if (!list.includes(e.toNode)) list.push(e.toNode);
    adj.set(e.fromNode, list);
  }
  const state = new Map<string, 0 | 1 | 2>();
  const stack: string[] = [];

  const dfs = (u: string): string[] | null => {
    state.set(u, 1);
    stack.push(u);
    for (const v of adj.get(u) ?? []) {
      const st = state.get(v) ?? 0;
      if (st === 1) {
        const idx = stack.indexOf(v);
        return [...stack.slice(idx), v];
      }
      if (st === 0) {
        const cyc = dfs(v);
        if (cyc) return cyc;
      }
    }
    stack.pop();
    state.set(u, 2);
    return null;
  };

  for (const nodeId of adj.keys()) {
    if ((state.get(nodeId) ?? 0) === 0) {
      const cyc = dfs(nodeId);
      if (cyc) return cyc;
    }
  }
  return null;
}

export const scriptSheetItemSchema = z
  .object({
    id: flowNodeIdSchema,
    label: z.string().max(160).optional(),
    prompt: z.string().max(4000).default(''),
    voiceText: z.string().max(4000).default(''),
    durationSeconds: positive.max(600).optional(),
    chapter: z.string().max(240).optional(),
    transitionIn: flowTransitionSchema.optional(),
  })
  .strict();
export type ScriptSheetItem = z.output<typeof scriptSheetItemSchema>;

export const pipelineScriptSheetBaseSchema = z
  .object({
    ...flowNodeCommonFields,
    type: z.literal('script-sheet'),
    items: z.array(scriptSheetItemSchema).max(500).default([]),
  })
  .strict();

export function refineScriptSheet(
  node: z.output<typeof pipelineScriptSheetBaseSchema>,
  ctx: z.RefinementCtx,
) {
  const ids = node.items.map((it) => it.id);
  if (new Set(ids).size !== ids.length) {
    ctx.addIssue({
      code: 'custom',
      message: 'Script sheet item IDs must be unique',
      path: ['items'],
    });
  }
}

export const pipelineScriptSheetNodeSchema =
  pipelineScriptSheetBaseSchema.superRefine(refineScriptSheet);
export type PipelineScriptSheetNode = z.output<typeof pipelineScriptSheetNodeSchema>;

export const pipelineMediaSourceNodeSchema = z
  .object({
    ...flowNodeCommonFields,
    type: z.literal('media-source'),
    mediaKind: z.enum(['visual', 'audio']).default('visual'),
    assetIds: z.array(z.string().min(1).max(200)).max(200).default([]),
    sourceIn: nonnegative.default(0),
    durationSeconds: positive.max(7200).optional(),
    speed: positive.max(100).default(1),
    volume: finite.min(0).max(4).default(1),
  })
  .strict();
export type PipelineMediaSourceNode = z.output<typeof pipelineMediaSourceNodeSchema>;

export const pipelineStyleCardNodeSchema = z
  .object({
    ...flowNodeCommonFields,
    locked: z.boolean().default(true),
    type: z.literal('style-card'),
    promptPrefix: z.string().max(2000).default(''),
    promptSuffix: z.string().max(2000).default(''),
    negativePrompt: z.string().max(2000).default(''),
    referenceAssetIds: z.array(z.string().min(1).max(200)).max(16).default([]),
    aspectPolicy: z.enum(['project', '16:9', '9:16', '1:1']).default('project'),
    seedBase: z.number().int().nonnegative().max(2147483647).optional(),
  })
  .strict();
export type PipelineStyleCardNode = z.output<typeof pipelineStyleCardNodeSchema>;

export const pipelineVoiceProfileNodeSchema = z
  .object({
    ...flowNodeCommonFields,
    locked: z.boolean().default(true),
    type: z.literal('voice-profile'),
    provider: z
      .enum([
        'cosyvoice',
        'gpt-sovits',
        'indextts',
        'fish-speech',
        'local-tts',
        'comfyui',
        'agent-inbox',
        'custom',
      ])
      .default('cosyvoice'),
    voicePreset: z.string().max(160).default('narrator'),
    voiceRefAssetId: z.string().min(1).max(200).optional(),
    workflow: z.string().min(1).max(300).optional(),
    speed: positive.min(0.25).max(4).default(1),
    volume: finite.min(0).max(4).default(1),
  })
  .strict();
export type PipelineVoiceProfileNode = z.output<typeof pipelineVoiceProfileNodeSchema>;

export const pipelineBrandPackNodeSchema = z
  .object({
    ...flowNodeCommonFields,
    locked: z.boolean().default(true),
    type: z.literal('brand-pack'),
    themeId: z.string().min(1).max(200).optional(),
    subtitle: flowSubtitleSchema.default({ mode: 'from-voice' }),
    defaultTiming: flowTimingSchema.default({
      mode: 'follow-voice',
      padStart: 0.1,
      padEnd: 0.22,
    }),
    defaultTransition: flowTransitionSchema.default({ type: 'dissolve', seconds: 0.25 }),
    introSceneId: z.string().min(1).max(200).optional(),
    introSeconds: positive.max(120).default(2.5),
    outroSceneId: z.string().min(1).max(200).optional(),
    outroSeconds: positive.max(120).default(2.5),
    watermarkSceneId: z.string().min(1).max(200).optional(),
  })
  .strict();
export type PipelineBrandPackNode = z.output<typeof pipelineBrandPackNodeSchema>;

export const pipelineSoundBedNodeSchema = z
  .object({
    ...flowNodeCommonFields,
    locked: z.boolean().default(true),
    type: z.literal('sound-bed'),
    bed: flowSoundBedSchema,
  })
  .strict();
export type PipelineSoundBedNode = z.output<typeof pipelineSoundBedNodeSchema>;

export const pipelineSlotTargetSchema = z
  .object({
    nodeId: z.string().min(1).max(80),
    inputName: z.string().min(1).max(120),
  })
  .strict();
export type PipelineSlotTarget = z.output<typeof pipelineSlotTargetSchema>;

export const pipelineSlotMapSchema = z
  .object({
    prompt: pipelineSlotTargetSchema.optional(),
    negativePrompt: pipelineSlotTargetSchema.optional(),
    refImage: pipelineSlotTargetSchema.optional(),
    endImage: pipelineSlotTargetSchema.optional(),
    styleRefImage: pipelineSlotTargetSchema.optional(),
    voiceRefAudio: pipelineSlotTargetSchema.optional(),
    seed: pipelineSlotTargetSchema.optional(),
    width: pipelineSlotTargetSchema.optional(),
    height: pipelineSlotTargetSchema.optional(),
    frames: pipelineSlotTargetSchema.optional(),
    speed: pipelineSlotTargetSchema.optional(),
  })
  .strict();
export type PipelineSlotMap = z.output<typeof pipelineSlotMapSchema>;

export const pipelineGenEngineSchema = z
  .object({
    backend: z.enum(['comfyui-recipe', 'http-local', 'agent-inbox']).default('comfyui-recipe'),
    workflow: z.string().min(1).max(300).optional(),
    preset: z.string().max(120).optional(),
    slotMap: pipelineSlotMapSchema.default({}),
    params: z.record(z.union([z.string(), finite, z.boolean()])).default({}),
  })
  .strict();
export type PipelineGenEngine = z.output<typeof pipelineGenEngineSchema>;

export const pipelineBakedItemSchema = z
  .object({
    assetId: z.string().min(1).max(200),
    itemHash: z.string().max(128).optional(),
    seed: z.number().int().optional(),
    width: z.number().int().positive().optional(),
    height: z.number().int().positive().optional(),
    durationSeconds: positive.max(7200).optional(),
    cues: z.array(flowCueSchema).max(500).optional(),
  })
  .strict();
export type PipelineBakedItem = z.output<typeof pipelineBakedItemSchema>;

export const pipelineGenImageNodeSchema = z
  .object({
    ...flowNodeCommonFields,
    type: z.literal('gen-image'),
    engine: pipelineGenEngineSchema.default({ backend: 'comfyui-recipe' }),
    promptFallback: z.string().max(4000).default(''),
    fallbackColor: z.string().min(1).max(64).default('#161d2e'),
    bakedItems: z.record(pipelineBakedItemSchema).default({}),
  })
  .strict();
export type PipelineGenImageNode = z.output<typeof pipelineGenImageNodeSchema>;

export const pipelineGenVideoNodeSchema = z
  .object({
    ...flowNodeCommonFields,
    type: z.literal('gen-video'),
    engine: pipelineGenEngineSchema.default({ backend: 'comfyui-recipe' }),
    promptFallback: z.string().max(4000).default(''),
    defaultSeconds: positive.max(120).default(4),
    fitPolicy: z.enum(['trim', 'fit-speed', 'extend-shot']).default('trim'),
    fallbackColor: z.string().min(1).max(64).default('#141b2c'),
    bakedItems: z.record(pipelineBakedItemSchema).default({}),
  })
  .strict();
export type PipelineGenVideoNode = z.output<typeof pipelineGenVideoNodeSchema>;

export const pipelineGenTtsNodeSchema = z
  .object({
    ...flowNodeCommonFields,
    type: z.literal('gen-tts'),
    engine: pipelineGenEngineSchema.default({ backend: 'http-local', preset: 'cosyvoice' }),
    textFallback: z.string().max(4000).default(''),
    bakedItems: z.record(pipelineBakedItemSchema).default({}),
  })
  .strict();
export type PipelineGenTtsNode = z.output<typeof pipelineGenTtsNodeSchema>;

export const pipelineSceneTargetSchema = z.discriminatedUnion('kind', [
  z
    .object({
      kind: z.literal('scene'),
      sceneId: z.string().min(1).max(200),
    })
    .strict(),
  z
    .object({
      kind: z.literal('component'),
      source: z.string().min(1).max(300),
      background: z.string().min(1).max(64).default('#101525'),
    })
    .strict(),
]);

export const pipelineSceneRenderNodeSchema = z
  .object({
    ...flowNodeCommonFields,
    type: z.literal('scene-render'),
    target: pipelineSceneTargetSchema,
    params: z.record(z.unknown()).default({}),
    durationSeconds: positive.max(3600).default(3),
    speed: positive.max(100).default(1),
  })
  .strict();
export type PipelineSceneRenderNode = z.output<typeof pipelineSceneRenderNodeSchema>;

export const pipelineShotComposeNodeSchema = z
  .object({
    ...flowNodeCommonFields,
    type: z.literal('shot-compose'),
    timing: flowTimingSchema.optional(),
    transitionIn: flowTransitionSchema.optional(),
    subtitle: flowSubtitleSchema.optional(),
  })
  .strict();
export type PipelineShotComposeNode = z.output<typeof pipelineShotComposeNodeSchema>;

export const pipelineSequenceOutNodeSchema = z
  .object({
    ...flowNodeCommonFields,
    type: z.literal('sequence-out'),
    segmentCount: z.number().int().min(1).max(12).default(3),
  })
  .strict();
export type PipelineSequenceOutNode = z.output<typeof pipelineSequenceOutNodeSchema>;

export type PipelineOnlyNode =
  | PipelineScriptSheetNode
  | PipelineMediaSourceNode
  | PipelineStyleCardNode
  | PipelineVoiceProfileNode
  | PipelineBrandPackNode
  | PipelineSoundBedNode
  | PipelineGenImageNode
  | PipelineGenVideoNode
  | PipelineGenTtsNode
  | PipelineSceneRenderNode
  | PipelineShotComposeNode
  | PipelineSequenceOutNode;

export const PIPELINE_ONLY_NODE_TYPES = new Set<string>([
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

export function isPipelineOnlyNodeType(type: string): boolean {
  return PIPELINE_ONLY_NODE_TYPES.has(type);
}

const STATIC_NODE_SPECS: Record<string, PipelineNodeDescriptor> = {
  'script-sheet': {
    type: 'script-sheet',
    category: 'episode-input',
    title: '分镜文案表',
    badge: '剧本流',
    description: '输入本期 N 条画面描述与配音台词，输出批处理列表流驱动下游生成与组装。',
    defaultLocked: false,
    inputs: [],
    outputs: [{ name: 'specs', label: '分镜列表 (N)', type: 'SHOT_SPEC' }],
  },
  'media-source': {
    type: 'media-source',
    category: 'episode-input',
    title: '本地素材源',
    badge: '素材',
    description: '输入本期实拍视频、产品图或干声录音素材（单条或列表）。',
    defaultLocked: false,
    inputs: [],
    outputs: [
      { name: 'visual', label: '画面流', type: 'VISUAL' },
      { name: 'audio', label: '音频流', type: 'AUDIO' },
    ],
  },
  'style-card': {
    type: 'style-card',
    category: 'style-lock',
    title: '全局画风与角色卡',
    badge: '风格锁',
    description: '跨期锁定画风前后缀词、负面词与风格/角色参考图，可一线多连所有生成节点。',
    defaultLocked: true,
    inputs: [],
    outputs: [{ name: 'style', label: '视觉风格', type: 'STYLE' }],
  },
  'voice-profile': {
    type: 'voice-profile',
    category: 'style-lock',
    title: '固定主播音色卡',
    badge: '音色锁',
    description: '跨期锁定配音引擎、音色预设、克隆参考干声与语速倍率。',
    defaultLocked: true,
    inputs: [],
    outputs: [{ name: 'voiceStyle', label: '音色配置', type: 'VOICE_STYLE' }],
  },
  'brand-pack': {
    type: 'brand-pack',
    category: 'style-lock',
    title: '栏目包装与花字卡',
    badge: '包装锁',
    description: '锁定主题色板字体、统一字幕花字样式、默认气口留白、转场与固定片头片尾场景。',
    defaultLocked: true,
    inputs: [],
    outputs: [{ name: 'brand', label: '栏目包装', type: 'BRAND' }],
  },
  'sound-bed': {
    type: 'sound-bed',
    category: 'style-lock',
    title: 'BGM 与闪避规则',
    badge: '混音锁',
    description: '锁定全片铺底背景音乐、淡入淡出与对白侧链自动压低（Sidechain Ducking）。',
    defaultLocked: true,
    inputs: [],
    outputs: [{ name: 'bed', label: 'BGM 铺底', type: 'AUDIO_BED' }],
  },
  'gen-image': {
    type: 'gen-image',
    category: 'generative',
    title: '图像生成模型',
    badge: '生图',
    description: '统一高层生图节点（支持 ComfyUI API 配方 / 本地 HTTP / Agent 队列），支持 N 镜批处理与单镜重抽。',
    defaultLocked: false,
    inputs: [
      { name: 'spec', label: '分镜 / 提示词', type: 'SHOT_SPEC', optional: true },
      { name: 'style', label: '全局画风', type: 'STYLE', optional: true },
      { name: 'refVisual', label: '参考垫图', type: 'VISUAL', optional: true },
    ],
    outputs: [{ name: 'visual', label: '生成图像流', type: 'VISUAL' }],
  },
  'gen-video': {
    type: 'gen-video',
    category: 'generative',
    title: '视频生成模型',
    badge: '生视频',
    description: '统一高层生视频节点（自动 4n+1 潜空间帧对齐与首帧桥接），支持 ComfyUI 配方 / 本地 HTTP / Agent 队列。',
    defaultLocked: false,
    inputs: [
      { name: 'spec', label: '分镜 / 运镜词', type: 'SHOT_SPEC', optional: true },
      { name: 'style', label: '全局画风', type: 'STYLE', optional: true },
      { name: 'refVisual', label: '首帧 / 参考画面', type: 'VISUAL', optional: true },
    ],
    outputs: [{ name: 'visual', label: '生成视频流', type: 'VISUAL' }],
  },
  'gen-tts': {
    type: 'gen-tts',
    category: 'generative',
    title: '语音合成模型 (TTS)',
    badge: '配音',
    description: '统一语音合成节点（本地 HTTP / ComfyUI / Agent 队列），自动产出词句时间戳驱动字幕与镜头时长。',
    defaultLocked: false,
    inputs: [
      { name: 'spec', label: '分镜 / 台词', type: 'SHOT_SPEC', optional: true },
      { name: 'voiceStyle', label: '主播音色', type: 'VOICE_STYLE', optional: true },
    ],
    outputs: [{ name: 'audio', label: '配音与时间戳', type: 'AUDIO' }],
  },
  'scene-render': {
    type: 'scene-render',
    category: 'programmable',
    title: '可编程动态组件 (Scene)',
    badge: '组件',
    description: '渲染 Vmotion 原生 Scene 或 JSX 动态图形组件，支持按分镜列表批量参数化生成。',
    defaultLocked: false,
    inputs: [
      { name: 'spec', label: '数据驱动分镜', type: 'SHOT_SPEC', optional: true },
      { name: 'brand', label: '栏目包装', type: 'BRAND', optional: true },
    ],
    outputs: [
      { name: 'visual', label: '动态画面流', type: 'VISUAL' },
      { name: 'stream', label: '片段流', type: 'CLIP_STREAM' },
    ],
  },
  'shot-compose': {
    type: 'shot-compose',
    category: 'programmable',
    title: '镜头合成与字幕包装',
    badge: '组装',
    description: '将画面流、配音流与栏目花字包装按气口留白和转场规则自动合成为成片镜头流。',
    defaultLocked: false,
    inputs: [
      { name: 'visual', label: '画面流', type: 'VISUAL', optional: true },
      { name: 'audio', label: '配音流', type: 'AUDIO', optional: true },
      { name: 'brand', label: '栏目包装', type: 'BRAND', optional: true },
      { name: 'spec', label: '分镜元数据', type: 'SHOT_SPEC', optional: true },
    ],
    outputs: [{ name: 'stream', label: '镜头片段流', type: 'CLIP_STREAM' }],
  },
  shot: {
    type: 'shot',
    category: 'programmable',
    title: '独立定制镜头',
    badge: '单镜',
    description: '自包含单镜胶囊（适合独立片头、特殊转折镜或定制片尾分支）。',
    defaultLocked: false,
    inputs: [{ name: 'brand', label: '栏目包装', type: 'BRAND', optional: true }],
    outputs: [{ name: 'stream', label: '单镜片段', type: 'CLIP_STREAM' }],
  },
  'transcript-cut': {
    type: 'transcript-cut',
    category: 'programmable',
    title: '口播台词粗剪',
    badge: '粗剪',
    description: '按保留句时间戳自动切分实拍口播视频并平滑过渡气口。',
    defaultLocked: false,
    inputs: [{ name: 'brand', label: '字幕包装', type: 'BRAND', optional: true }],
    outputs: [{ name: 'stream', label: '粗剪片段流', type: 'CLIP_STREAM' }],
  },
  'beat-cut': {
    type: 'beat-cut',
    category: 'programmable',
    title: '音乐踩点快剪',
    badge: '卡点',
    description: '按 BPM 或乐曲节拍自动对齐多段画面切镜。',
    defaultLocked: false,
    inputs: [],
    outputs: [{ name: 'stream', label: '卡点片段流', type: 'CLIP_STREAM' }],
  },
  'broll-overlay': {
    type: 'broll-overlay',
    category: 'programmable',
    title: 'B-Roll 锚定覆叠',
    badge: '覆叠',
    description: '锚定到指定主干镜头或台词句上方自动漂移覆叠画面。',
    defaultLocked: false,
    inputs: [],
    outputs: [{ name: 'stream', label: '覆叠层', type: 'CLIP_STREAM' }],
  },
};

export function getPipelineNodeDescriptor(
  nodeOrType: { type: string; segmentCount?: number } | string,
): PipelineNodeDescriptor {
  const type = typeof nodeOrType === 'string' ? nodeOrType : nodeOrType.type;
  if (type === 'sequence-out') {
    const segCount =
      typeof nodeOrType === 'object' && typeof nodeOrType.segmentCount === 'number'
        ? Math.max(1, Math.min(12, Math.round(nodeOrType.segmentCount)))
        : 3;
    const segInputs: PipelinePortDescriptor[] = Array.from({ length: segCount }, (_, idx) => ({
      name: `seg_${idx + 1}`,
      label: `段落 #${idx + 1}`,
      type: 'CLIP_STREAM',
      optional: true,
    }));
    return {
      type: 'sequence-out',
      category: 'output',
      title: '成片序列输出',
      badge: '输出',
      description: '按段落插槽顺序汇聚片头、正文流水线与片尾分支，实时编译到底部多轨时间轴。',
      defaultLocked: false,
      inputs: [
        ...segInputs,
        { name: 'brand', label: '栏目首尾 / 角标', type: 'BRAND', optional: true },
        { name: 'soundBed', label: 'BGM 与闪避', type: 'AUDIO_BED', optional: true },
      ],
      outputs: [],
    };
  }
  return (
    STATIC_NODE_SPECS[type] ?? {
      type,
      category: 'programmable',
      title: type,
      badge: '节点',
      description: '',
      defaultLocked: false,
      inputs: [],
      outputs: [{ name: 'stream', label: '输出', type: 'CLIP_STREAM' }],
    }
  );
}

export function listPipelineCatalogDescriptors(): PipelineNodeDescriptor[] {
  return [
    STATIC_NODE_SPECS['script-sheet'],
    STATIC_NODE_SPECS['media-source'],
    STATIC_NODE_SPECS['style-card'],
    STATIC_NODE_SPECS['voice-profile'],
    STATIC_NODE_SPECS['brand-pack'],
    STATIC_NODE_SPECS['sound-bed'],
    STATIC_NODE_SPECS['gen-image'],
    STATIC_NODE_SPECS['gen-video'],
    STATIC_NODE_SPECS['gen-tts'],
    STATIC_NODE_SPECS['scene-render'],
    STATIC_NODE_SPECS['shot-compose'],
    getPipelineNodeDescriptor({ type: 'sequence-out', segmentCount: 3 }),
    STATIC_NODE_SPECS.shot,
    STATIC_NODE_SPECS['transcript-cut'],
    STATIC_NODE_SPECS['beat-cut'],
    STATIC_NODE_SPECS['broll-overlay'],
  ];
}

export function arePipelinePortsCompatible(
  fromType: PipelinePortType,
  toType: PipelinePortType,
): boolean {
  if (fromType === toType) return true;
  // Direct visual streams (e.g. a single Scene or generated video) can plug straight into a sequence segment!
  if (fromType === 'VISUAL' && toType === 'CLIP_STREAM') return true;
  return false;
}
