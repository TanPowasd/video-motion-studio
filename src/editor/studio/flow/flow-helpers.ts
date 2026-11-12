import {
  arePipelinePortsCompatible,
  getPipelineNodeDescriptor,
  type FlowNode,
  type PipelineEdge,
  type PipelineEpisodeInput,
  type PipelineGroup,
  type PipelineNodeCategory,
  type PipelinePortDescriptor,
  type PipelinePortType,
  type PipelineTemplateOrigin,
  type PipelineViewport,
} from '../../../core/flow-schema.js';

export interface FlowOutlineNodeItem {
  id: string;
  role: 'spine' | 'overlay' | 'graph' | 'draft';
  type: FlowNode['type'];
  name: string;
  enabled: boolean;
  locked?: boolean;
  pos?: [number, number];
  chapter?: string;
  file: string;
  ports?: {
    category: PipelineNodeCategory;
    badge: string;
    inputs: PipelinePortDescriptor[];
    outputs: PipelinePortDescriptor[];
  };
  startSeconds?: number;
  endSeconds?: number;
  startFrame?: number;
  durationFrames?: number;
  itemSpans?: Array<{
    itemId: string;
    startFrame: number;
    endFrame: number;
    startSeconds: number;
    endSeconds: number;
  }>;
  bakeSummary?: {
    modality: 'image' | 'video' | 'tts';
    backend: 'comfyui-recipe' | 'http-local' | 'agent-inbox';
    workflow?: string;
    totalItems: number;
    bakedCount: number;
    unbakedItemIds: string[];
    items: Array<{
      itemId: string;
      label: string;
      isBaked: boolean;
      bakedAssetId?: string;
      composedPrompt: string;
    }>;
  };
  contentHash: string;
  unbaked: { visual: boolean; voice: boolean };
  summary: string;
}

export interface FlowOutlineView {
  revision: string;
  flowPath: string;
  flowId: string;
  name: string;
  isGraph?: boolean;
  split: boolean;
  nodesDir: string;
  mountedSequences: string[];
  durationFrames: number;
  durationSeconds: number;
  counts: {
    total: number;
    spine: number;
    overlays: number;
    graph?: number;
    drafts: number;
    edges?: number;
    unbakedVisual: number;
    unbakedVoice: number;
  };
  edges?: PipelineEdge[];
  groups?: PipelineGroup[];
  viewport?: PipelineViewport;
  episodeInputs?: PipelineEpisodeInput[];
  templateOrigin?: PipelineTemplateOrigin;
  soundBed?: {
    assetId: string;
    volume: number;
    ducking: boolean;
  };
  variables?: Record<string, unknown>;
  items: FlowOutlineNodeItem[];
}

export interface PipelineCatalogEntry {
  type: FlowNode['type'];
  label: string;
  shortHint: string;
  category: PipelineNodeCategory;
}

export const PIPELINE_NODE_CATALOG: PipelineCatalogEntry[] = [
  {
    type: 'script-sheet',
    label: '分镜脚本与台词表',
    shortHint: '输入本期 N 条画面词与台词，整条管线自动批处理',
    category: 'episode-input',
  },
  {
    type: 'media-source',
    label: '实拍 / 媒体素材源',
    shortHint: '输出工程内的图片、视频或音频资产流',
    category: 'episode-input',
  },
  {
    type: 'style-card',
    label: '画风与视觉锁',
    shortHint: '跨期锁定画风前后缀、反向词、画幅与参考垫图',
    category: 'style-lock',
  },
  {
    type: 'voice-profile',
    label: '音色与配音锁',
    shortHint: '跨期锁定克隆参考干声、TTS 引擎与语速',
    category: 'style-lock',
  },
  {
    type: 'brand-pack',
    label: '栏目花字与包装锁',
    shortHint: '锁定字幕样式、默认转场、固定片头片尾与角标',
    category: 'style-lock',
  },
  {
    type: 'sound-bed',
    label: '固定 BGM 与闪避锁',
    shortHint: '锁定栏目背景音乐与人声自动闪避参数',
    category: 'style-lock',
  },
  {
    type: 'gen-image',
    label: '生图模型节点',
    shortHint: 'ComfyUI 配方 / 外部 Agent 批量关键帧生成',
    category: 'generative',
  },
  {
    type: 'gen-video',
    label: '生视频模型节点',
    shortHint: 'I2V / T2V 动态视频生成并按策略对齐时长',
    category: 'generative',
  },
  {
    type: 'gen-tts',
    label: '配音合成节点 (TTS)',
    shortHint: '本地 HTTP / ComfyUI 批量配音并驱动镜头时长',
    category: 'generative',
  },
  {
    type: 'scene-render',
    label: '可编程场景 / JSX 组件',
    shortHint: '直接把 Vmotion Scene 或 TSX Motion 组件接入管线',
    category: 'programmable',
  },
  {
    type: 'shot-compose',
    label: '镜头与字幕合成',
    shortHint: '汇聚画面流、配音流、字幕与栏目包装生成成片片段',
    category: 'programmable',
  },
  {
    type: 'sequence-out',
    label: '成片序列输出',
    shortHint: '按 seg_1..seg_N 拼接片头、正文与片尾并实时挂载时间轴',
    category: 'output',
  },
];

/** Maps semantic pipeline port types strictly to `--vm-*` CSS variables. */
export function pipelinePortColorVar(portType: PipelinePortType): string {
  switch (portType) {
    case 'SHOT_SPEC':
      return 'var(--vm-ai)';
    case 'STYLE':
      return 'var(--vm-purple)';
    case 'VOICE_STYLE':
      return 'var(--vm-orange)';
    case 'BRAND':
      return 'var(--vm-gold)';
    case 'AUDIO_BED':
    case 'AUDIO':
      return 'var(--vm-success)';
    case 'VISUAL':
      return 'var(--vm-coral)';
    case 'CLIP_STREAM':
      return 'var(--vm-text-1)';
    default:
      return 'var(--vm-text-3)';
  }
}

/** Maps pipeline node categories strictly to `--vm-*` CSS variables. */
export function pipelineCategoryColorVar(category: PipelineNodeCategory | undefined): string {
  switch (category) {
    case 'episode-input':
      return 'var(--vm-ai)';
    case 'style-lock':
      return 'var(--vm-purple)';
    case 'generative':
      return 'var(--vm-coral)';
    case 'programmable':
      return 'var(--vm-gold)';
    case 'output':
      return 'var(--vm-success)';
    default:
      return 'var(--vm-line-3)';
  }
}

/** Returns compatible node types + target port name when dropping a dragged wire onto empty space. */
export function findCompatibleNodesForWireDrop(
  dragDirection: 'from-output' | 'from-input',
  portType: PipelinePortType,
): Array<{ entry: PipelineCatalogEntry; targetPort: PipelinePortDescriptor }> {
  const matches: Array<{ entry: PipelineCatalogEntry; targetPort: PipelinePortDescriptor }> = [];
  for (const entry of PIPELINE_NODE_CATALOG) {
    const sig = getPipelineNodeDescriptor({ type: entry.type, segmentCount: 3 });
    if (dragDirection === 'from-output') {
      const hit = sig.inputs.find((inp) => arePipelinePortsCompatible(portType, inp.type));
      if (hit) matches.push({ entry, targetPort: hit });
    } else {
      const hit = sig.outputs.find((out) => arePipelinePortsCompatible(out.type, portType));
      if (hit) matches.push({ entry, targetPort: hit });
    }
  }
  return matches;
}

/** Pure helper: discovers all Flow manifest paths (`kind: "flow"`) in `snapshot.files`. */
export function discoverFlowFiles(files: Record<string, string>): string[] {
  const found: string[] = [];
  for (const [file, text] of Object.entries(files)) {
    if (!file.startsWith('components/') || !file.endsWith('.json')) continue;
    if (file.includes('/nodes/') || file.endsWith('.workflow.json')) continue;
    try {
      const parsed = JSON.parse(text);
      if (parsed?.kind === 'flow') found.push(file);
    } catch {
      // Ignore malformed JSON files here; surfaced via diagnostics.
    }
  }
  return found.sort((a, b) => a.localeCompare(b, 'en'));
}

/** Pure helper: finds the active Flow node ID covering `frame` on the timeline playhead. */
export function findActiveFlowNodeAtFrame(
  items: readonly FlowOutlineNodeItem[],
  frame: number,
): string | undefined {
  for (const it of items) {
    if (!it.enabled || !it.itemSpans?.length) continue;
    if (it.itemSpans.some((sp) => frame >= sp.startFrame && frame < sp.endFrame)) {
      return it.id;
    }
  }
  const covering = items.filter(
    (it) =>
      it.enabled &&
      typeof it.startFrame === 'number' &&
      typeof it.durationFrames === 'number' &&
      frame >= it.startFrame &&
      frame < it.startFrame + it.durationFrames,
  );
  const overlayHit = covering.find((it) => it.role === 'overlay');
  if (overlayHit) return overlayHit.id;
  const spineHit = covering.find((it) => it.role === 'spine' || it.role === 'graph');
  return spineHit?.id;
}

/** Pure helper: formats a concise human-readable timing/type badge for a Flow node. */
export function formatFlowTimingBadge(node: Partial<FlowNode> | undefined): string {
  if (!node || !node.type) return '未知节点';
  switch (node.type) {
    case 'script-sheet':
      return `脚本表 ${(node.items ?? []).length} 镜`;
    case 'media-source':
      return `媒体源 ${node.mediaKind ?? 'visual'}`;
    case 'style-card':
      return node.locked ? '画风已锁定' : '画风卡';
    case 'voice-profile':
      return node.locked ? '音色已锁定' : '音色卡';
    case 'brand-pack':
      return node.locked ? '包装已锁定' : '栏目包装';
    case 'sound-bed':
      return node.locked ? 'BGM 已锁定' : '背景音乐';
    case 'gen-image':
      return `生图 · ${node.engine?.backend ?? 'comfyui-recipe'}`;
    case 'gen-video':
      return `生视频 · ${node.defaultSeconds ?? 4}s`;
    case 'gen-tts':
      return `TTS · ${node.engine?.backend ?? 'http-local'}`;
    case 'scene-render':
      return `场景 ${node.durationSeconds ?? 3}s`;
    case 'shot-compose':
      return '镜头合成';
    case 'sequence-out':
      return `序列输出 (${node.segmentCount ?? 3} 段)`;
    case 'transcript-cut': {
      const segs = node.segments ?? [];
      const kept = segs.filter((s) => s.keep !== false).length;
      return `粗剪 ${kept}/${segs.length} 句`;
    }
    case 'beat-cut':
      return `踩点 ${node.bpm ?? 120} BPM`;
    case 'broll-overlay':
      return `锚定 +${node.anchor?.offsetSeconds ?? 0}s`;
    case 'shot': {
      const t = node.timing;
      if (!t) return '固定时长';
      if (t.mode === 'follow-voice') return '跟随配音';
      if (t.mode === 'follow-visual') return '跟随素材';
      if (t.mode === 'bars') return `${t.bars ?? 2} 小节`;
      if (typeof t.seconds === 'number') return `固定 ${t.seconds}s`;
      if (typeof t.frames === 'number') return `固定 ${t.frames} 帧`;
      return '固定时长';
    }
  }
}

export function shortCapsuleFile(file: string): string {
  const parts = file.split('/');
  return parts.length >= 2 ? parts.slice(-2).join('/') : file;
}

export function createStarterNode(
  kind: FlowNode['type'],
  index: number,
  defaultSceneId: string,
  defaultAudioAssetId: string,
  anchorSpineId: string,
  pos?: [number, number],
  defaultVisualAssetId?: string,
): Record<string, unknown> {
  const suffix = String(index + 1).padStart(2, '0');
  const xy: [number, number] = pos ?? [140 + (index % 4) * 320, 120 + Math.floor(index / 4) * 230];

  switch (kind) {
    case 'script-sheet':
      return {
        kind: 'flow-node',
        version: 1,
        id: `script-${suffix}`,
        type: 'script-sheet',
        name: `本期分镜脚本 ${index + 1}`,
        enabled: true,
        pos: xy,
        items: [
          {
            id: 's01',
            label: '镜头 01',
            prompt: 'cinematic wide establishing shot of futuristic studio desk',
            voiceText: '欢迎收看本期视频，这里输入第一镜配音台词。',
          },
          {
            id: 's02',
            label: '镜头 02',
            prompt: 'macro close-up of glowing mechanical keyboard switches',
            voiceText: '只需修改分镜表文案，全片画风与音色将自动保持一致。',
          },
        ],
      };
    case 'media-source':
      return {
        kind: 'flow-node',
        version: 1,
        id: `media-${suffix}`,
        type: 'media-source',
        name: `媒体素材 ${index + 1}`,
        enabled: true,
        pos: xy,
        mediaKind: defaultVisualAssetId ? 'visual' : defaultAudioAssetId ? 'audio' : 'visual',
        assetIds: defaultVisualAssetId
          ? [defaultVisualAssetId]
          : defaultAudioAssetId
            ? [defaultAudioAssetId]
            : [],
        sourceIn: 0,
        speed: 1,
        volume: 1,
      };
    case 'style-card':
      return {
        kind: 'flow-node',
        version: 1,
        id: `style-${suffix}`,
        type: 'style-card',
        name: '全局画风锁',
        enabled: true,
        locked: true,
        pos: xy,
        promptPrefix: 'editorial stylized illustration, unified warm teal & coral palette, ',
        promptSuffix: ', crisp rim light, high detail',
        negativePrompt: 'blurry, watermark, low quality, deformed, text artifacts',
        referenceAssetIds: [],
        aspectPolicy: 'project',
        seedBase: 4200,
      };
    case 'voice-profile':
      return {
        kind: 'flow-node',
        version: 1,
        id: `voice-${suffix}`,
        type: 'voice-profile',
        name: '主播音色锁',
        enabled: true,
        locked: true,
        pos: xy,
        provider: 'cosyvoice',
        voicePreset: 'warm-narrator',
        ...(defaultAudioAssetId ? { voiceRefAssetId: defaultAudioAssetId } : {}),
        speed: 1,
        volume: 1,
      };
    case 'brand-pack':
      return {
        kind: 'flow-node',
        version: 1,
        id: `brand-${suffix}`,
        type: 'brand-pack',
        name: '栏目花字与包装锁',
        enabled: true,
        locked: true,
        pos: xy,
        subtitle: {
          mode: 'from-voice',
          fontSize: 44,
          color: '#f5f7fb',
          background: 'rgba(10, 14, 24, 0.76)',
          yRatio: 0.86,
        },
        defaultTiming: {
          mode: 'follow-voice',
          padStart: 0.1,
          padEnd: 0.22,
          beatsPerBar: 4,
        },
        defaultTransition: {
          type: 'dissolve',
          seconds: 0.25,
        },
      };
    case 'sound-bed':
      return {
        kind: 'flow-node',
        version: 1,
        id: `bgm-${suffix}`,
        type: 'sound-bed',
        name: '固定 BGM 与闪避锁',
        enabled: true,
        locked: true,
        pos: xy,
        bed: {
          assetId: defaultAudioAssetId || 'bgm-asset',
          volume: 0.38,
          sourceIn: 0,
          fadeInSeconds: 0.3,
          fadeOutSeconds: 1.0,
          ducking: {
            enabled: true,
            reductionDb: -10,
            thresholdDb: -28,
            attackMs: 25,
            releaseMs: 280,
          },
        },
      };
    case 'gen-image':
      return {
        kind: 'flow-node',
        version: 1,
        id: `gen-img-${suffix}`,
        type: 'gen-image',
        name: `生图模型 ${index + 1}`,
        enabled: true,
        pos: xy,
        engine: { backend: 'comfyui-recipe', preset: 'txt2img-default', params: {} },
        bakedItems: {},
      };
    case 'gen-video':
      return {
        kind: 'flow-node',
        version: 1,
        id: `gen-vid-${suffix}`,
        type: 'gen-video',
        name: `生视频模型 ${index + 1}`,
        enabled: true,
        pos: xy,
        engine: { backend: 'comfyui-recipe', preset: 'i2v-4n1', params: {} },
        defaultSeconds: 4,
        fitPolicy: 'trim',
        bakedItems: {},
      };
    case 'gen-tts':
      return {
        kind: 'flow-node',
        version: 1,
        id: `gen-tts-${suffix}`,
        type: 'gen-tts',
        name: `配音合成 TTS ${index + 1}`,
        enabled: true,
        pos: xy,
        engine: { backend: 'http-local', preset: 'cosyvoice', params: {} },
        textFallback: '',
        bakedItems: {},
      };
    case 'scene-render':
      return {
        kind: 'flow-node',
        version: 1,
        id: `scene-${suffix}`,
        type: 'scene-render',
        name: `可编程场景 ${index + 1}`,
        enabled: true,
        pos: xy,
        target: { kind: 'scene', sceneId: defaultSceneId },
        params: {},
        durationSeconds: 3,
        speed: 1,
      };
    case 'shot-compose':
      return {
        kind: 'flow-node',
        version: 1,
        id: `compose-${suffix}`,
        type: 'shot-compose',
        name: `镜头与字幕合成 ${index + 1}`,
        enabled: true,
        pos: xy,
      };
    case 'sequence-out':
      return {
        kind: 'flow-node',
        version: 1,
        id: `seq-out-${suffix}`,
        type: 'sequence-out',
        name: '成片序列输出',
        enabled: true,
        pos: xy,
        segmentCount: 3,
      };
    case 'transcript-cut':
      return {
        kind: 'flow-node',
        version: 1,
        id: `talk-${suffix}`,
        type: 'transcript-cut',
        name: `口播粗剪 ${index + 1}`,
        enabled: true,
        pos: xy,
        assetId: defaultAudioAssetId || 'voice-raw',
        padStart: 0.05,
        padEnd: 0.08,
        jCutSeconds: 0,
        lCutSeconds: 0,
        volume: 1,
        subtitle: { mode: 'from-voice' },
        segments: [
          { id: 's1', start: 0, end: 2.4, text: '第一句口播内容，取消勾选即可无损剔除', keep: true },
          { id: 's2', start: 2.5, end: 4.8, text: '第二句口播内容，后续镜头自动波纹前移', keep: true },
        ],
      };
    case 'beat-cut':
      return {
        kind: 'flow-node',
        version: 1,
        id: `beat-${suffix}`,
        type: 'beat-cut',
        name: `踩点快剪 ${index + 1}`,
        enabled: true,
        pos: xy,
        ...(defaultAudioAssetId ? { soundAssetId: defaultAudioAssetId } : {}),
        bpm: 120,
        beatsPerCut: 2,
        items: [
          {
            id: 'cut-1',
            kind: 'scene',
            refId: defaultSceneId,
            beats: 2,
            sourceIn: 0,
          },
        ],
      };
    case 'broll-overlay':
      return {
        kind: 'flow-node',
        version: 1,
        id: `broll-${suffix}`,
        type: 'broll-overlay',
        name: `B-Roll 空镜 ${index + 1}`,
        enabled: true,
        pos: xy,
        anchor: {
          nodeId: anchorSpineId,
          offsetSeconds: 0.5,
          durationSeconds: 2,
        },
        visual: {
          kind: 'scene',
          sceneId: defaultSceneId,
          sourceIn: 0,
          speed: 1,
        },
      };
    case 'shot':
    default:
      return {
        kind: 'flow-node',
        version: 1,
        id: `shot-${suffix}`,
        type: 'shot',
        name: `镜头 ${index + 1}`,
        enabled: true,
        pos: xy,
        visual: {
          kind: 'scene',
          sceneId: defaultSceneId,
          sourceIn: 0,
          speed: 1,
        },
        timing: {
          mode: 'fixed',
          seconds: 3,
          beatsPerBar: 4,
          padStart: 0,
          padEnd: 0,
        },
        overlays: [],
      };
  }
}
