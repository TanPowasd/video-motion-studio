import { hash } from '../platform/project-files.js';
import type { Asset, Project, Scene } from './model.js';
import {
  detectPipelineCycle,
  flowDocumentSchema,
  flowNodeSchema,
  isPipelineOnlyNodeType,
  type FlowCue,
  type FlowDocument,
  type FlowNode,
  type FlowShotNode,
  type FlowSoundBed,
  type FlowSubtitle,
  type FlowTiming,
  type FlowTransition,
  type PipelineEdge,
  type PipelineEpisodeInput,
  type PipelineGroup,
  type ScriptSheetItem,
} from './flow-schema.js';
import type { z } from 'zod';

type FlowVisual = FlowShotNode['visual'];
type FlowVoice = NonNullable<FlowShotNode['voice']>;

export interface EvaluatedGenItemStatus {
  itemId: string;
  index: number;
  label: string;
  prompt: string;
  composedPrompt: string;
  negativePrompt: string;
  voiceText: string;
  expectedHash: string;
  isBaked: boolean;
  bakedAssetId?: string;
  refAssetId?: string;
  durationSeconds?: number;
  cues?: FlowCue[];
}

export interface PipelineNodeBakeReport {
  nodeId: string;
  modality: 'image' | 'video' | 'tts';
  backend: 'comfyui-recipe' | 'http-local' | 'agent-inbox';
  workflow?: string;
  totalItems: number;
  bakedCount: number;
  unbakedItemIds: string[];
  items: EvaluatedGenItemStatus[];
}

export interface LoweredUnitMeta {
  loweredId: string;
  sourceNodeId: string;
  itemId?: string;
  originFile: string;
  unbaked: { visual: boolean; voice: boolean };
}

export interface LoweredPipelineResult {
  spineIds: string[];
  overlayIds: string[];
  synthesizedNodes: Map<string, { node: FlowNode; file: string; unbaked: { visual: boolean; voice: boolean } }>;
  unitMeta: Map<string, LoweredUnitMeta>;
  soundBed?: FlowSoundBed;
  bakeReports: Map<string, PipelineNodeBakeReport>;
}

interface StyleToken {
  nodeId: string;
  promptPrefix: string;
  promptSuffix: string;
  negativePrompt: string;
  referenceAssetIds: string[];
  aspectPolicy: 'project' | '16:9' | '9:16' | '1:1';
  seedBase?: number;
}

interface VoiceStyleToken {
  nodeId: string;
  provider: string;
  voicePreset: string;
  voiceRefAssetId?: string;
  workflow?: string;
  speed: number;
  volume: number;
}

interface BrandToken {
  nodeId: string;
  themeId?: string;
  subtitle: z.output<typeof import('./flow-schema.js').flowSubtitleSchema>;
  defaultTiming: z.output<typeof import('./flow-schema.js').flowTimingSchema>;
  defaultTransition: z.output<typeof import('./flow-schema.js').flowTransitionSchema>;
  introSceneId?: string;
  introSeconds: number;
  outroSceneId?: string;
  outroSeconds: number;
  watermarkSceneId?: string;
}

interface VisualStreamItem {
  itemId: string;
  label?: string;
  visual: FlowVisual;
  durationSeconds?: number;
  sourceNodeId: string;
  unbaked: boolean;
  bakedOrRefAssetId?: string;
}

interface AudioStreamItem {
  itemId: string;
  label?: string;
  voice: FlowVoice;
  sourceNodeId: string;
  unbaked: boolean;
}

interface ClipStreamUnit {
  loweredId: string;
  sourceNodeId: string;
  itemId?: string;
  originFile: string;
  node: FlowNode;
  unbaked: { visual: boolean; voice: boolean };
}

interface NodePortOutputs {
  specs?: ScriptSheetItem[];
  style?: StyleToken;
  voiceStyle?: VoiceStyleToken;
  brand?: BrandToken;
  bed?: FlowSoundBed;
  visual?: VisualStreamItem[];
  audio?: AudioStreamItem[];
  stream?: ClipStreamUnit[];
}

export function isPipelineGraphDocument(
  doc: FlowDocument,
  nodes: Iterable<FlowNode>,
): boolean {
  if (doc.edges.length > 0 || doc.groups.length > 0 || doc.episodeInputs.length > 0) {
    return true;
  }
  for (const n of nodes) {
    if (isPipelineOnlyNodeType(n.type)) return true;
  }
  return false;
}

export function composeStyledPrompt(
  rawPrompt: string,
  style?: Pick<StyleToken, 'promptPrefix' | 'promptSuffix'>,
): string {
  const parts = [
    style?.promptPrefix?.trim() ?? '',
    rawPrompt.trim(),
    style?.promptSuffix?.trim() ?? '',
  ].filter((p) => p.length > 0);
  return parts.join(', ');
}

function interpolateItemParams<T>(
  value: T,
  item: ScriptSheetItem,
  index: number,
): T {
  if (typeof value === 'string') {
    if (value === '$item.prompt') return item.prompt as unknown as T;
    if (value === '$item.voiceText') return (item.voiceText ?? '') as unknown as T;
    if (value === '$item.label') return (item.label ?? item.id) as unknown as T;
    if (value === '$item.id') return item.id as unknown as T;
    if (value === '$item.index') return index as unknown as T;
    return value
      .replaceAll('${item.prompt}', item.prompt)
      .replaceAll('${item.voiceText}', item.voiceText ?? '')
      .replaceAll('${item.label}', item.label ?? item.id)
      .replaceAll('${item.id}', item.id)
      .replaceAll('${item.index}', String(index + 1)) as unknown as T;
  }
  if (Array.isArray(value)) {
    return value.map((v) => interpolateItemParams(v, item, index)) as unknown as T;
  }
  if (value && typeof value === 'object') {
    const out: Record<string, unknown> = {};
    for (const [k, v] of Object.entries(value)) {
      out[k] = interpolateItemParams(v, item, index);
    }
    return out as T;
  }
  return value;
}

function topologicalOrder(
  nodeIds: readonly string[],
  edges: readonly PipelineEdge[],
): string[] {
  const known = new Set(nodeIds);
  const indeg = new Map<string, number>();
  const adj = new Map<string, string[]>();
  for (const id of nodeIds) {
    indeg.set(id, 0);
    adj.set(id, []);
  }
  for (const e of edges) {
    if (!known.has(e.fromNode) || !known.has(e.toNode)) continue;
    adj.get(e.fromNode)!.push(e.toNode);
    indeg.set(e.toNode, (indeg.get(e.toNode) ?? 0) + 1);
  }
  const queue = nodeIds.filter((id) => (indeg.get(id) ?? 0) === 0);
  const order: string[] = [];
  while (queue.length > 0) {
    const u = queue.shift()!;
    order.push(u);
    for (const v of adj.get(u) ?? []) {
      const next = (indeg.get(v) ?? 1) - 1;
      indeg.set(v, next);
      if (next === 0) queue.push(v);
    }
  }
  // Append any remaining nodes gracefully if malformed data bypassed validation
  if (order.length < nodeIds.length) {
    const seen = new Set(order);
    for (const id of nodeIds) {
      if (!seen.has(id)) order.push(id);
    }
  }
  return order;
}

export function evaluatePipelineGraph(
  doc: FlowDocument,
  nodeMap: ReadonlyMap<string, { node: FlowNode; file: string }>,
  context: {
    files: Record<string, string>;
    project?: Project;
    scenes?: Scene[];
  },
): LoweredPipelineResult {
  const cycle = detectPipelineCycle(doc.edges);
  if (cycle) {
    throw new Error(`Pipeline graph contains a cycle: ${cycle.join(' -> ')}`);
  }

  const assetsById = new Map<string, Asset>(
    (context.project?.assets ?? []).map((a) => [a.id, a]),
  );
  const allIds = [...nodeMap.keys()];
  const order = topologicalOrder(allIds, doc.edges);

  const incomingByTarget = new Map<string, Map<string, PipelineEdge[]>>();
  const outgoingCount = new Map<string, number>();
  for (const id of allIds) {
    incomingByTarget.set(id, new Map());
    outgoingCount.set(id, 0);
  }
  for (const e of doc.edges) {
    if (!nodeMap.has(e.fromNode) || !nodeMap.has(e.toNode)) continue;
    const portMap = incomingByTarget.get(e.toNode)!;
    const list = portMap.get(e.toPort) ?? [];
    list.push(e);
    portMap.set(e.toPort, list);
    outgoingCount.set(e.fromNode, (outgoingCount.get(e.fromNode) ?? 0) + 1);
  }

  const outputs = new Map<string, NodePortOutputs>();
  const bakeReports = new Map<string, PipelineNodeBakeReport>();

  const readPort = <T>(
    toNode: string,
    toPort: string,
    pick: (out: NodePortOutputs, fromPort: string) => T | undefined,
  ): T | undefined => {
    const edges = incomingByTarget.get(toNode)?.get(toPort) ?? [];
    for (const edge of edges) {
      const src = outputs.get(edge.fromNode);
      if (!src) continue;
      const val = pick(src, edge.fromPort);
      if (val !== undefined) return val;
    }
    return undefined;
  };

  for (const id of order) {
    const rec = nodeMap.get(id)!;
    const { node, file } = rec;
    if (!node.enabled) {
      outputs.set(id, {});
      continue;
    }

    if (node.type === 'script-sheet') {
      outputs.set(id, { specs: node.items });
      continue;
    }

    if (node.type === 'media-source') {
      if (node.mediaKind === 'visual') {
        const items: VisualStreamItem[] = node.assetIds.map((assetId, idx) => ({
          itemId: node.assetIds.length === 1 ? 'default' : `m${idx + 1}`,
          label: assetId,
          visual: {
            kind: 'asset',
            assetId,
            sourceIn: node.sourceIn,
            ...(node.durationSeconds !== undefined ? { duration: node.durationSeconds } : {}),
            speed: node.speed,
            audioEnabled: false,
            volume: node.volume,
          },
          durationSeconds: node.durationSeconds,
          sourceNodeId: node.id,
          unbaked: !assetsById.has(assetId),
          bakedOrRefAssetId: assetId,
        }));
        outputs.set(id, { visual: items, audio: [] });
      } else {
        const items: AudioStreamItem[] = node.assetIds.map((assetId, idx) => ({
          itemId: node.assetIds.length === 1 ? 'default' : `a${idx + 1}`,
          label: assetId,
          voice: {
            kind: 'asset',
            assetId,
            sourceIn: node.sourceIn,
            ...(node.durationSeconds !== undefined ? { duration: node.durationSeconds } : {}),
            volume: node.volume,
            fadeIn: 0,
            fadeOut: 0,
          },
          sourceNodeId: node.id,
          unbaked: !assetsById.has(assetId),
        }));
        outputs.set(id, { visual: [], audio: items });
      }
      continue;
    }

    if (node.type === 'style-card') {
      outputs.set(id, {
        style: {
          nodeId: node.id,
          promptPrefix: node.promptPrefix,
          promptSuffix: node.promptSuffix,
          negativePrompt: node.negativePrompt,
          referenceAssetIds: node.referenceAssetIds,
          aspectPolicy: node.aspectPolicy,
          seedBase: node.seedBase,
        },
      });
      continue;
    }

    if (node.type === 'voice-profile') {
      outputs.set(id, {
        voiceStyle: {
          nodeId: node.id,
          provider: node.provider,
          voicePreset: node.voicePreset,
          voiceRefAssetId: node.voiceRefAssetId,
          workflow: node.workflow,
          speed: node.speed,
          volume: node.volume,
        },
      });
      continue;
    }

    if (node.type === 'brand-pack') {
      outputs.set(id, {
        brand: {
          nodeId: node.id,
          themeId: node.themeId,
          subtitle: node.subtitle,
          defaultTiming: node.defaultTiming,
          defaultTransition: node.defaultTransition,
          introSceneId: node.introSceneId,
          introSeconds: node.introSeconds,
          outroSceneId: node.outroSceneId,
          outroSeconds: node.outroSeconds,
          watermarkSceneId: node.watermarkSceneId,
        },
      });
      continue;
    }

    if (node.type === 'sound-bed') {
      outputs.set(id, { bed: node.bed });
      continue;
    }

    if (node.type === 'gen-image' || node.type === 'gen-video') {
      const modality = node.type === 'gen-image' ? 'image' : 'video';
      const upstreamSpecs = readPort(id, 'spec', (o) => o.specs);
      const style = readPort(id, 'style', (o) => o.style);
      const refVisuals = readPort(id, 'refVisual', (o) => o.visual);
      const wfPath = node.engine.workflow;
      const wfHash = wfPath && context.files[wfPath] ? hash(context.files[wfPath]).slice(0, 16) : null;

      const count = Math.max(
        upstreamSpecs ? upstreamSpecs.length : 0,
        refVisuals ? refVisuals.length : 0,
        upstreamSpecs === undefined ? 1 : 0,
      );

      const visualItems: VisualStreamItem[] = [];
      const evalStatuses: EvaluatedGenItemStatus[] = [];

      for (let i = 0; i < count; i++) {
        const spec = upstreamSpecs
          ? upstreamSpecs[Math.min(i, upstreamSpecs.length - 1)]
          : undefined;
        const refVis =
          refVisuals && refVisuals.length > 0
            ? refVisuals[Math.min(i, refVisuals.length - 1)]
            : undefined;
        const itemId = spec?.id ?? refVis?.itemId ?? 'default';
        const rawPrompt = spec?.prompt || node.promptFallback || spec?.voiceText || '';
        const composedPrompt = composeStyledPrompt(rawPrompt, style);
        const negativePrompt = style?.negativePrompt ?? '';
        const refAssetId = refVis?.bakedOrRefAssetId;

        const expectedHash = hash(
          JSON.stringify({
            modality,
            backend: node.engine.backend,
            workflow: wfPath ?? null,
            wfHash,
            preset: node.engine.preset ?? null,
            slotMap: node.engine.slotMap,
            params: node.engine.params,
            composedPrompt,
            negativePrompt,
            styleRefs: style?.referenceAssetIds ?? [],
            aspectPolicy: style?.aspectPolicy ?? 'project',
            refAssetId: refAssetId ?? null,
          }),
        ).slice(0, 16);

        const baked = node.bakedItems[itemId];
        const isBaked = Boolean(
          baked?.assetId &&
            assetsById.has(baked.assetId) &&
            (!baked.itemHash || baked.itemHash === expectedHash),
        );

        const fitPolicy = node.type === 'gen-video' ? node.fitPolicy : 'trim';
        const defaultDur =
          spec?.durationSeconds ?? (node.type === 'gen-video' ? node.defaultSeconds : 3);

        const visual: FlowVisual = isBaked
          ? modality === 'video' && fitPolicy !== 'trim'
            ? {
                kind: 'workflow',
                workflow: wfPath ?? `pipeline:${node.id}`,
                modality: 'video',
                params: { prompt: composedPrompt, itemId },
                bakedAssetId: baked!.assetId,
                bakedHash: expectedHash,
                fitPolicy,
                fallbackColor: node.fallbackColor,
              }
            : {
                kind: 'asset',
                assetId: baked!.assetId,
                sourceIn: 0,
                ...(baked!.durationSeconds ? { duration: baked!.durationSeconds } : {}),
                speed: 1,
                audioEnabled: false,
                volume: 1,
              }
          : {
              kind: 'workflow',
              workflow: wfPath ?? `pipeline:${node.id}`,
              modality,
              params: {
                prompt: composedPrompt || node.name || node.id,
                itemId,
              },
              fitPolicy,
              fallbackColor: node.fallbackColor,
            };

        visualItems.push({
          itemId,
          label: spec?.label ?? spec?.id ?? `镜头 ${i + 1}`,
          visual,
          durationSeconds: baked?.durationSeconds ?? defaultDur,
          sourceNodeId: node.id,
          unbaked: !isBaked,
          bakedOrRefAssetId: isBaked ? baked!.assetId : undefined,
        });

        evalStatuses.push({
          itemId,
          index: i,
          label: spec?.label ?? spec?.id ?? (count === 1 ? '默认项' : `第 ${i + 1} 镜`),
          prompt: rawPrompt,
          composedPrompt,
          negativePrompt,
          voiceText: spec?.voiceText ?? '',
          expectedHash,
          isBaked,
          bakedAssetId: isBaked ? baked!.assetId : undefined,
          refAssetId,
          durationSeconds: baked?.durationSeconds ?? defaultDur,
        });
      }

      bakeReports.set(node.id, {
        nodeId: node.id,
        modality,
        backend: node.engine.backend,
        workflow: wfPath,
        totalItems: evalStatuses.length,
        bakedCount: evalStatuses.filter((it) => it.isBaked).length,
        unbakedItemIds: evalStatuses.filter((it) => !it.isBaked).map((it) => it.itemId),
        items: evalStatuses,
      });

      outputs.set(id, { visual: visualItems });
      continue;
    }

    if (node.type === 'gen-tts') {
      const upstreamSpecs = readPort(id, 'spec', (o) => o.specs);
      const voiceStyle = readPort(id, 'voiceStyle', (o) => o.voiceStyle);
      const wfPath = node.engine.workflow ?? voiceStyle?.workflow;
      const wfHash = wfPath && context.files[wfPath] ? hash(context.files[wfPath]).slice(0, 16) : null;
      const provider = voiceStyle?.provider ?? node.engine.preset ?? 'cosyvoice';
      const voicePreset = voiceStyle?.voicePreset ?? 'narrator';
      const voiceRefAssetId = voiceStyle?.voiceRefAssetId;
      const speed = voiceStyle?.speed ?? 1;
      const volume = voiceStyle?.volume ?? 1;

      const count = upstreamSpecs ? upstreamSpecs.length : 1;
      const audioItems: AudioStreamItem[] = [];
      const evalStatuses: EvaluatedGenItemStatus[] = [];

      for (let i = 0; i < count; i++) {
        const spec = upstreamSpecs ? upstreamSpecs[i] : undefined;
        const itemId = spec?.id ?? 'default';
        const rawText = (spec?.voiceText || node.textFallback || spec?.prompt || '').trim();
        const effectiveText = rawText || '（待输入配音台词）';

        const expectedHash = hash(
          JSON.stringify({
            modality: 'tts',
            backend: node.engine.backend,
            workflow: wfPath ?? null,
            wfHash,
            provider,
            voicePreset,
            voiceRefAssetId: voiceRefAssetId ?? null,
            speed,
            text: effectiveText,
          }),
        ).slice(0, 16);

        const baked = node.bakedItems[itemId];
        const isBaked = Boolean(
          baked?.assetId &&
            assetsById.has(baked.assetId) &&
            (!baked.itemHash || baked.itemHash === expectedHash),
        );

        const voice: FlowVoice = {
          kind: 'tts',
          text: effectiveText,
          provider,
          ...(wfPath ? { workflow: wfPath } : {}),
          ...(voiceRefAssetId ? { voiceRefAssetId } : {}),
          ...(voicePreset ? { voicePreset } : {}),
          speed,
          volume,
          ...(isBaked
            ? {
                bakedAssetId: baked!.assetId,
                bakedHash: expectedHash,
                ...(baked!.cues ? { cues: baked!.cues } : {}),
              }
            : {}),
        };

        audioItems.push({
          itemId,
          label: spec?.label ?? spec?.id ?? `配音 ${i + 1}`,
          voice,
          sourceNodeId: node.id,
          unbaked: !isBaked,
        });

        evalStatuses.push({
          itemId,
          index: i,
          label: spec?.label ?? spec?.id ?? (count === 1 ? '默认项' : `第 ${i + 1} 句`),
          prompt: spec?.prompt ?? '',
          composedPrompt: effectiveText,
          negativePrompt: '',
          voiceText: effectiveText,
          expectedHash,
          isBaked,
          bakedAssetId: isBaked ? baked!.assetId : undefined,
          refAssetId: voiceRefAssetId,
          durationSeconds: baked?.durationSeconds,
          cues: isBaked ? baked!.cues : undefined,
        });
      }

      bakeReports.set(node.id, {
        nodeId: node.id,
        modality: 'tts',
        backend: node.engine.backend,
        workflow: wfPath,
        totalItems: evalStatuses.length,
        bakedCount: evalStatuses.filter((it) => it.isBaked).length,
        unbakedItemIds: evalStatuses.filter((it) => !it.isBaked).map((it) => it.itemId),
        items: evalStatuses,
      });

      outputs.set(id, { audio: audioItems });
      continue;
    }

    if (node.type === 'scene-render') {
      const upstreamSpecs = readPort(id, 'spec', (o) => o.specs);
      const brand = readPort(id, 'brand', (o) => o.brand);
      const count = upstreamSpecs ? upstreamSpecs.length : 1;
      const visuals: VisualStreamItem[] = [];
      const clips: ClipStreamUnit[] = [];

      for (let i = 0; i < count; i++) {
        const spec = upstreamSpecs ? upstreamSpecs[i] : undefined;
        const itemId = spec?.id ?? 'default';
        const resolvedParams = spec
          ? interpolateItemParams(node.params, spec, i)
          : node.params;
        const dur = spec?.durationSeconds ?? node.durationSeconds;

        const vis: FlowVisual =
          node.target.kind === 'scene'
            ? {
                kind: 'scene',
                sceneId: node.target.sceneId,
                sourceIn: 0,
                speed: node.speed,
                ...(Object.keys(resolvedParams).length > 0 ? { params: resolvedParams } : {}),
              }
            : {
                kind: 'component',
                source: node.target.source,
                params: resolvedParams,
                background: node.target.background,
              };

        visuals.push({
          itemId,
          label: spec?.label ?? node.name ?? node.id,
          visual: vis,
          durationSeconds: dur,
          sourceNodeId: node.id,
          unbaked: false,
        });

        const loweredId = count === 1 && itemId === 'default' ? node.id : `${node.id}__${itemId}`;
        const shotNode = flowNodeSchema.parse({
          kind: 'flow-node',
          version: 1,
          id: loweredId,
          type: 'shot',
          name: spec?.label ?? node.name ?? node.id,
          ...(spec?.chapter ? { chapter: spec.chapter } : node.chapter ? { chapter: node.chapter } : {}),
          timing: { mode: 'fixed', seconds: dur },
          ...(spec?.transitionIn
            ? { transitionIn: spec.transitionIn }
            : i > 0 && brand?.defaultTransition
              ? { transitionIn: brand.defaultTransition }
              : {}),
          visual: vis,
        });

        clips.push({
          loweredId,
          sourceNodeId: node.id,
          itemId: count === 1 && itemId === 'default' ? undefined : itemId,
          originFile: file,
          node: shotNode,
          unbaked: { visual: false, voice: false },
        });
      }

      outputs.set(id, { visual: visuals, stream: clips });
      continue;
    }

    if (node.type === 'shot-compose') {
      const visuals = readPort(id, 'visual', (o) => o.visual) ?? [];
      const audios = readPort(id, 'audio', (o) => o.audio) ?? [];
      const brand = readPort(id, 'brand', (o) => o.brand);
      const specs = readPort(id, 'spec', (o) => o.specs);

      const count = Math.max(visuals.length, audios.length, specs ? specs.length : 0);
      const clips: ClipStreamUnit[] = [];

      for (let i = 0; i < count; i++) {
        const visItem =
          visuals.length > 0 ? visuals[Math.min(i, visuals.length - 1)] : undefined;
        const audItem =
          audios.length > 0 ? audios[Math.min(i, audios.length - 1)] : undefined;
        const spec = specs && specs.length > 0 ? specs[Math.min(i, specs.length - 1)] : undefined;

        const itemId =
          spec?.id ?? visItem?.itemId ?? audItem?.itemId ?? `s${String(i + 1).padStart(2, '0')}`;
        const loweredId =
          count === 1 && itemId === 'default' ? node.id : `${node.id}__${itemId}`;

        const fallbackVisual: FlowVisual = visItem?.visual ?? {
          kind: 'workflow',
          workflow: `pipeline:${node.id}`,
          modality: 'image',
          params: { prompt: spec?.prompt ?? spec?.voiceText ?? node.name ?? node.id, itemId },
          fitPolicy: 'trim',
          fallbackColor: '#161d2e',
        };

        let timing: FlowTiming;
        if (spec?.durationSeconds !== undefined) {
          timing = {
            mode: 'fixed',
            seconds: spec.durationSeconds,
            padStart: 0,
            padEnd: 0,
            beatsPerBar: 4,
          };
        } else if (node.timing) {
          timing = node.timing;
        } else if (audItem) {
          timing = brand?.defaultTiming ?? {
            mode: 'follow-voice',
            padStart: 0.08,
            padEnd: 0.18,
            beatsPerBar: 4,
          };
        } else {
          timing = {
            mode: 'fixed',
            seconds: visItem?.durationSeconds ?? 3,
            padStart: 0,
            padEnd: 0,
            beatsPerBar: 4,
          };
        }

        const subtitle: FlowSubtitle | undefined =
          node.subtitle ??
          (audItem ? (brand?.subtitle ?? { mode: 'from-voice', fontSize: 44, color: '#f5f7fb', background: 'rgba(10, 14, 24, 0.72)', yRatio: 0.86 }) : undefined);

        const transitionIn: FlowTransition | undefined =
          spec?.transitionIn ??
          (i > 0 ? (node.transitionIn ?? brand?.defaultTransition) : node.transitionIn);

        const shotNode = flowNodeSchema.parse({
          kind: 'flow-node',
          version: 1,
          id: loweredId,
          type: 'shot',
          name: spec?.label ?? visItem?.label ?? audItem?.label ?? `${node.name ?? node.id} #${i + 1}`,
          ...(spec?.prompt ? { intent: spec.prompt } : {}),
          ...(spec?.chapter ? { chapter: spec.chapter } : node.chapter ? { chapter: node.chapter } : {}),
          timing,
          ...(transitionIn ? { transitionIn } : {}),
          visual: fallbackVisual,
          ...(audItem ? { voice: audItem.voice } : {}),
          ...(subtitle ? { subtitle } : {}),
        });

        clips.push({
          loweredId,
          sourceNodeId: node.id,
          itemId: count === 1 && itemId === 'default' ? undefined : itemId,
          originFile: file,
          node: shotNode,
          unbaked: {
            visual: visItem ? visItem.unbaked : true,
            voice: audItem ? audItem.unbaked : false,
          },
        });
      }

      outputs.set(id, { stream: clips });
      continue;
    }

    if (node.type === 'shot' || node.type === 'transcript-cut' || node.type === 'beat-cut') {
      const brand = readPort(id, 'brand', (o) => o.brand);
      let effectiveNode: FlowNode = node;
      if (brand && node.type === 'shot' && !node.subtitle && node.voice) {
        effectiveNode = { ...node, subtitle: brand.subtitle };
      } else if (brand && node.type === 'transcript-cut' && !node.subtitle) {
        effectiveNode = { ...node, subtitle: brand.subtitle };
      }
      const unbakedVis =
        node.type === 'shot' &&
        node.visual.kind === 'workflow' &&
        (!node.visual.bakedAssetId || !assetsById.has(node.visual.bakedAssetId));
      const unbakedVoice =
        node.type === 'shot' &&
        node.voice?.kind === 'tts' &&
        (!node.voice.bakedAssetId || !assetsById.has(node.voice.bakedAssetId));
      outputs.set(id, {
        stream: [
          {
            loweredId: node.id,
            sourceNodeId: node.id,
            originFile: file,
            node: effectiveNode,
            unbaked: { visual: unbakedVis, voice: Boolean(unbakedVoice) },
          },
        ],
      });
      continue;
    }

    outputs.set(id, {});
  }

  // Coerce direct VISUAL stream into CLIP_STREAM when plugged straight into sequence-out.seg_k
  const readSegmentUnits = (seqOutId: string, portName: string): ClipStreamUnit[] => {
    const edges = incomingByTarget.get(seqOutId)?.get(portName) ?? [];
    const collected: ClipStreamUnit[] = [];
    for (const e of edges) {
      const out = outputs.get(e.fromNode);
      if (!out) continue;
      if (out.stream) {
        collected.push(...out.stream);
      } else if (out.visual) {
        const srcRec = nodeMap.get(e.fromNode);
        for (const [idx, v] of out.visual.entries()) {
          const loweredId =
            out.visual.length === 1 && v.itemId === 'default'
              ? e.fromNode
              : `${e.fromNode}__${v.itemId}`;
          const wrapped = flowNodeSchema.parse({
            kind: 'flow-node',
            version: 1,
            id: loweredId,
            type: 'shot',
            name: v.label ?? `${e.fromNode} #${idx + 1}`,
            timing: { mode: 'fixed', seconds: v.durationSeconds ?? 3 },
            visual: v.visual,
          });
          collected.push({
            loweredId,
            sourceNodeId: e.fromNode,
            itemId: out.visual.length === 1 && v.itemId === 'default' ? undefined : v.itemId,
            originFile: srcRec?.file ?? 'project.vmotion.json',
            node: wrapped,
            unbaked: { visual: v.unbaked, voice: false },
          });
        }
      }
    }
    return collected;
  };

  const seqOutEntries = [...nodeMap.values()].filter(
    (r) => r.node.enabled && r.node.type === 'sequence-out',
  );
  const synthesizedNodes = new Map<
    string,
    { node: FlowNode; file: string; unbaked: { visual: boolean; voice: boolean } }
  >();
  const unitMeta = new Map<string, LoweredUnitMeta>();
  const spineIds: string[] = [];
  const overlayIds: string[] = [];
  let resolvedSoundBed: FlowSoundBed | undefined = doc.soundBed;

  const pushUnit = (unit: ClipStreamUnit, role: 'spine' | 'overlay' = 'spine') => {
    if (synthesizedNodes.has(unit.loweredId)) return;
    synthesizedNodes.set(unit.loweredId, {
      node: unit.node,
      file: unit.originFile,
      unbaked: unit.unbaked,
    });
    unitMeta.set(unit.loweredId, {
      loweredId: unit.loweredId,
      sourceNodeId: unit.sourceNodeId,
      itemId: unit.itemId,
      originFile: unit.originFile,
      unbaked: unit.unbaked,
    });
    if (role === 'spine') spineIds.push(unit.loweredId);
    else overlayIds.push(unit.loweredId);
  };

  if (seqOutEntries.length > 0) {
    const primaryOut = seqOutEntries[0];
    const outNode = primaryOut.node as Extract<FlowNode, { type: 'sequence-out' }>;
    const brand = readPort(outNode.id, 'brand', (o) => o.brand);
    const bed = readPort(outNode.id, 'soundBed', (o) => o.bed);
    if (bed) resolvedSoundBed = bed;

    if (brand?.introSceneId) {
      const introId = `${outNode.id}__intro`;
      const introShot = flowNodeSchema.parse({
        kind: 'flow-node',
        version: 1,
        id: introId,
        type: 'shot',
        name: '栏目固定片头',
        chapter: '片头',
        timing: { mode: 'fixed', seconds: brand.introSeconds },
        visual: { kind: 'scene', sceneId: brand.introSceneId },
      });
      pushUnit({
        loweredId: introId,
        sourceNodeId: brand.nodeId,
        itemId: 'intro',
        originFile: primaryOut.file,
        node: introShot,
        unbaked: { visual: false, voice: false },
      });
    }

    for (let s = 1; s <= outNode.segmentCount; s++) {
      const segUnits = readSegmentUnits(outNode.id, `seg_${s}`);
      for (const u of segUnits) pushUnit(u, 'spine');
    }

    if (brand?.outroSceneId) {
      const outroId = `${outNode.id}__outro`;
      const outroShot = flowNodeSchema.parse({
        kind: 'flow-node',
        version: 1,
        id: outroId,
        type: 'shot',
        name: '栏目固定片尾',
        chapter: '片尾',
        timing: { mode: 'fixed', seconds: brand.outroSeconds },
        transitionIn: brand.defaultTransition,
        visual: { kind: 'scene', sceneId: brand.outroSceneId },
      });
      pushUnit({
        loweredId: outroId,
        sourceNodeId: brand.nodeId,
        itemId: 'outro',
        originFile: primaryOut.file,
        node: outroShot,
        unbaked: { visual: false, voice: false },
      });
    }

    if (brand?.watermarkSceneId && spineIds.length > 0) {
      const wmId = `${outNode.id}__watermark`;
      const wmOverlay = flowNodeSchema.parse({
        kind: 'flow-node',
        version: 1,
        id: wmId,
        name: '栏目固定角标',
        type: 'broll-overlay',
        anchor: { nodeId: spineIds[0], offsetSeconds: 0 },
        visual: { kind: 'scene', sceneId: brand.watermarkSceneId },
      });
      pushUnit(
        {
          loweredId: wmId,
          sourceNodeId: brand.nodeId,
          itemId: 'watermark',
          originFile: primaryOut.file,
          node: wmOverlay,
          unbaked: { visual: false, voice: false },
        },
        'overlay',
      );
    }
  } else {
    // Graceful fallback if no `sequence-out` node exists yet: gather terminal CLIP_STREAM producers
    const candidates = order
      .filter((nid) => (outgoingCount.get(nid) ?? 0) === 0 && outputs.get(nid)?.stream)
      .sort((a, b) => {
        const pa = nodeMap.get(a)?.node.pos ?? [0, 0];
        const pb = nodeMap.get(b)?.node.pos ?? [0, 0];
        return pa[0] - pb[0] || pa[1] - pb[1];
      });
    for (const cid of candidates) {
      for (const u of outputs.get(cid)?.stream ?? []) pushUnit(u, 'spine');
    }
    if (!resolvedSoundBed) {
      for (const nid of order) {
        const b = outputs.get(nid)?.bed;
        if (b) {
          resolvedSoundBed = b;
          break;
        }
      }
    }
  }

  // Attach any explicit enabled `broll-overlay` nodes whose anchor exists in lowered spine
  const spineSet = new Set(spineIds);
  for (const [id, rec] of nodeMap.entries()) {
    const ovNode = rec.node;
    if (!ovNode.enabled || ovNode.type !== 'broll-overlay') continue;
    const anchorNodeId = ovNode.anchor.nodeId;
    const targetAnchor = spineSet.has(anchorNodeId)
      ? anchorNodeId
      : spineIds.find((sid) => sid.startsWith(`${anchorNodeId}__`));
    if (!targetAnchor) continue;
    const adjusted: FlowNode =
      targetAnchor === anchorNodeId
        ? ovNode
        : { ...ovNode, anchor: { ...ovNode.anchor, nodeId: targetAnchor } };
    const unbakedVis =
      ovNode.visual.kind === 'workflow' &&
      (!ovNode.visual.bakedAssetId || !assetsById.has(ovNode.visual.bakedAssetId));
    pushUnit(
      {
        loweredId: id,
        sourceNodeId: id,
        originFile: rec.file,
        node: adjusted,
        unbaked: { visual: unbakedVis, voice: false },
      },
      'overlay',
    );
  }

  return {
    spineIds,
    overlayIds,
    synthesizedNodes,
    unitMeta,
    soundBed: resolvedSoundBed,
    bakeReports,
  };
}

/**
 * Computes clean left-to-right column positions (`[x, y]`) for all nodes in a pipeline DAG.
 */
export function autoLayoutPipelineNodes(
  nodes: ReadonlyMap<string, FlowNode>,
  edges: readonly PipelineEdge[],
): Record<string, [number, number]> {
  const ids = [...nodes.keys()];
  const order = topologicalOrder(ids, edges);
  const rank = new Map<string, number>();

  for (const id of ids) {
    const n = nodes.get(id)!;
    if (n.type === 'script-sheet' || n.type === 'media-source') rank.set(id, 0);
    else if (
      n.type === 'style-card' ||
      n.type === 'voice-profile' ||
      n.type === 'brand-pack' ||
      n.type === 'sound-bed'
    )
      rank.set(id, 0);
    else rank.set(id, 0);
  }

  for (const u of order) {
    const r = rank.get(u) ?? 0;
    for (const e of edges) {
      if (e.fromNode === u && nodes.has(e.toNode)) {
        rank.set(e.toNode, Math.max(rank.get(e.toNode) ?? 0, r + 1));
      }
    }
  }

  const byCol = new Map<number, string[]>();
  for (const id of order) {
    const col = rank.get(id) ?? 0;
    const list = byCol.get(col) ?? [];
    list.push(id);
    byCol.set(col, list);
  }

  const COL_X = 340;
  const ROW_Y = 230;
  const START_X = 80;
  const START_Y = 90;
  const positions: Record<string, [number, number]> = {};

  for (const [col, colIds] of [...byCol.entries()].sort(([a], [b]) => a - b)) {
    colIds.forEach((id, rowIdx) => {
      positions[id] = [START_X + col * COL_X, START_Y + rowIdx * ROW_Y];
    });
  }
  return positions;
}

/**
 * Builds a complete, ready-to-run Series Video Pipeline Graph (`script-sheet` + `style-card` +
 * `voice-profile` + `brand-pack` + `gen-image` + `gen-tts` + `shot-compose` + `sequence-out`)
 * with clean 2D group regions and `episodeInputs` contract.
 */
export function buildStarterSeriesPipeline(
  flowId: string,
  name: string,
  options?: { introSceneId?: string; soundBedAssetId?: string },
): {
  document: FlowDocument;
  nodes: FlowNode[];
} {
  const nodes: FlowNode[] = [
    flowNodeSchema.parse({
      id: 'ep-script',
      type: 'script-sheet',
      name: '本期分镜文案表',
      pos: [80, 110],
      items: [
        {
          id: 's01',
          label: '开场引入',
          prompt: 'wide cinematic establishing shot of a glowing studio desk at dusk',
          voiceText: '欢迎回到本期视频，今天我们用统一风格快速拆解核心主题。',
        },
        {
          id: 's02',
          label: '核心拆解',
          prompt: 'close-up technical diagram floating in warm volumetric light',
          voiceText: '只要锁定画风、音色与字幕包装，每一期只需要替换左边的分镜文案。',
          transitionIn: { type: 'dissolve', seconds: 0.3 },
        },
      ],
    }),
    flowNodeSchema.parse({
      id: 'style-main',
      type: 'style-card',
      name: '全局画风与角色锁',
      locked: true,
      pos: [80, 410],
      promptPrefix: 'editorial stylized illustration, cohesive teal and amber palette, crisp lighting',
      promptSuffix: '35mm film grain, clean composition, high detail',
      negativePrompt: 'blurry, watermark, distorted text, deformed hands, oversaturated',
      referenceAssetIds: [],
      aspectPolicy: 'project',
    }),
    flowNodeSchema.parse({
      id: 'voice-main',
      type: 'voice-profile',
      name: '固定主播音色锁',
      locked: true,
      pos: [80, 650],
      provider: 'cosyvoice',
      voicePreset: 'narrator',
      speed: 1.0,
      volume: 1.0,
    }),
    flowNodeSchema.parse({
      id: 'brand-main',
      type: 'brand-pack',
      name: '栏目字幕与包装锁',
      locked: true,
      pos: [450, 650],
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
      ...(options?.introSceneId ? { introSceneId: options.introSceneId, introSeconds: 2.0 } : {}),
    }),
    flowNodeSchema.parse({
      id: 'gen-visual',
      type: 'gen-image',
      name: '主画面生成模型',
      pos: [450, 140],
      engine: {
        backend: 'comfyui-recipe',
        preset: 'txt2img-default',
      },
    }),
    flowNodeSchema.parse({
      id: 'gen-voice',
      type: 'gen-tts',
      name: '配音合成模型 (TTS)',
      pos: [450, 390],
      engine: {
        backend: 'http-local',
        preset: 'cosyvoice',
      },
    }),
    flowNodeSchema.parse({
      id: 'compose-body',
      type: 'shot-compose',
      name: '正文镜头与字幕合成',
      pos: [820, 260],
    }),
    flowNodeSchema.parse({
      id: 'seq-out',
      type: 'sequence-out',
      name: '成片序列输出',
      pos: [1170, 260],
      segmentCount: 3,
    }),
  ];

  const edges: PipelineEdge[] = [
    { id: 'e-spec-vis', fromNode: 'ep-script', fromPort: 'specs', toNode: 'gen-visual', toPort: 'spec' },
    { id: 'e-style-vis', fromNode: 'style-main', fromPort: 'style', toNode: 'gen-visual', toPort: 'style' },
    { id: 'e-spec-tts', fromNode: 'ep-script', fromPort: 'specs', toNode: 'gen-voice', toPort: 'spec' },
    { id: 'e-vstyle-tts', fromNode: 'voice-main', fromPort: 'voiceStyle', toNode: 'gen-voice', toPort: 'voiceStyle' },
    { id: 'e-vis-comp', fromNode: 'gen-visual', fromPort: 'visual', toNode: 'compose-body', toPort: 'visual' },
    { id: 'e-aud-comp', fromNode: 'gen-voice', fromPort: 'audio', toNode: 'compose-body', toPort: 'audio' },
    { id: 'e-spec-comp', fromNode: 'ep-script', fromPort: 'specs', toNode: 'compose-body', toPort: 'spec' },
    { id: 'e-brand-comp', fromNode: 'brand-main', fromPort: 'brand', toNode: 'compose-body', toPort: 'brand' },
    { id: 'e-comp-out', fromNode: 'compose-body', fromPort: 'stream', toNode: 'seq-out', toPort: 'seg_1' },
    { id: 'e-brand-out', fromNode: 'brand-main', fromPort: 'brand', toNode: 'seq-out', toPort: 'brand' },
  ];

  if (options?.soundBedAssetId) {
    nodes.push(
      flowNodeSchema.parse({
        id: 'bgm-lock',
        type: 'sound-bed',
        name: '固定 BGM 与闪避锁',
        locked: true,
        pos: [820, 650],
        bed: {
          assetId: options.soundBedAssetId,
          volume: 0.4,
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
      }),
    );
    edges.push({
      id: 'e-bed-out',
      fromNode: 'bgm-lock',
      fromPort: 'bed',
      toNode: 'seq-out',
      toPort: 'soundBed',
    });
  }

  const groups: PipelineGroup[] = [
    {
      id: 'grp-input',
      title: '① 本期可变输入区（每期仅替换此处）',
      color: 'var(--vm-ai)',
      bounds: [48, 56, 330, 290],
      locked: false,
    },
    {
      id: 'grp-style',
      title: '② 风格与栏目包装锁死区（跨期复用）',
      color: 'var(--vm-purple)',
      bounds: [48, 366, 700, 460],
      locked: true,
    },
    {
      id: 'grp-pipeline',
      title: '③ 生成模型与合成流水线',
      color: 'var(--vm-gold)',
      bounds: [418, 56, 1040, 540],
      locked: false,
    },
  ];

  const episodeInputs: PipelineEpisodeInput[] = [
    {
      key: 'episodeScript',
      nodeId: 'ep-script',
      field: 'items',
      label: '本期分镜与配音台词表',
      description: '输入新一期视频的 N 条画面主体词与台词，画风/音色/花字/节奏将自动保持与母版一致。',
      kind: 'script-items',
    },
  ];

  const document = flowDocumentSchema.parse({
    kind: 'flow',
    version: 1,
    id: flowId,
    name,
    spine: [],
    overlays: [],
    edges,
    groups,
    episodeInputs,
    variables: {},
  });

  return { document, nodes };
}
