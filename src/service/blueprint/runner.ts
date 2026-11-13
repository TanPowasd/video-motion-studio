import {
  clipSchema,
  newNode,
  sceneSchema,
  VmotionError,
  type Clip,
  type Effect,
  type Keyframe,
  type Node,
  type Operation,
  type Scene,
  type Sequence,
  type Snapshot,
  type Track,
} from '../../core/model.js';
import { applyMotionCues, builtinMotions } from '../../core/motion-template.js';
import { transitionStyles, type TransitionStyle } from '../../sdk/transitions.js';
import {
  blueprintDocumentSchema,
  compileBlueprint,
  resolveBlueprintNodePins,
  type BlueprintDocument,
  type BlueprintGraph,
  type BlueprintNode,
} from '../../core/blueprint/index.js';
import { applyOperations } from '../operations.js';
import { validateSnapshot } from '../project.js';

interface MotionPresetSpec {
  preset: 'pop' | 'fadeSlide' | 'pulse' | 'wipeText' | 'fadeOut';
  startOffset: number;
  durationFrames: number;
  targetNodeId: string;
}

interface SpringCurveSpec {
  property: 'scale' | 'x' | 'y' | 'rotation' | 'opacity';
  fromValue: number;
  toValue: number;
  startOffset: number;
  durationFrames: number;
  easing: 'overshoot' | 'easeOut' | 'easeInOut' | 'linear';
  targetNodeId: string;
}

interface TextRevealSpec {
  unit: 'grapheme' | 'word';
  startOffset: number;
  durationFrames: number;
  stagger: number;
  offsetY: number;
  scale: number;
}

interface CameraMoveSpec {
  move: 'push-in' | 'pull-out' | 'pan-right' | 'pan-left' | 'ken-burns' | 'shake';
  intensity: number;
  durationFrames: number;
}

interface VisualFilterSpec {
  effectType: 'glow' | 'bloom' | 'blur' | 'color' | 'rgbSplit' | 'shadow';
  intensity: number;
  radius: number;
  tintColor: string;
}

interface OverlaySpec {
  overlaySceneId: string;
  componentPath: string;
  x: number;
  y: number;
  scale: number;
  opacity: number;
}

export interface BlueprintClipValue {
  __kind: 'bp-clip';
  token: string;
  label: string;
  baseSceneId?: string;
  assetId?: string;
  fit: 'cover' | 'contain' | 'fill';
  durationFrames: number;
  sourceIn: number;
  speed: number;
  fadeIn: number;
  fadeOut: number;
  motions: MotionPresetSpec[];
  springs: SpringCurveSpec[];
  textReveals: TextRevealSpec[];
  cameraMoves: CameraMoveSpec[];
  filters: VisualFilterSpec[];
  overlays: OverlaySpec[];
  placeholderPrompt?: string;
}

function isClipValue(v: unknown): v is BlueprintClipValue {
  return Boolean(v && typeof v === 'object' && (v as BlueprintClipValue).__kind === 'bp-clip');
}

function cloneClipValue(base: BlueprintClipValue, nextToken: string): BlueprintClipValue {
  return {
    ...structuredClone(base),
    token: nextToken,
  };
}

function sanitizeId(raw: string): string {
  return raw.replace(/[^a-zA-Z0-9_-]/g, '-').slice(0, 80) || 'item';
}

function upsertChannelKeyframes(
  node: Node,
  property: string,
  keys: Keyframe[],
) {
  const idx = node.animations.findIndex((a) => a.property === property);
  if (idx >= 0) {
    node.animations[idx] = { property, keys };
  } else {
    node.animations.push({ property, keys });
  }
}

function buildEffectRecord(spec: VisualFilterSpec, id: string): Effect {
  const intensity = Math.max(0, Math.min(4, spec.intensity));
  const radius = Math.max(0, Math.min(200, spec.radius));
  const hex = /^#[0-9a-f]{6}$/i.test(spec.tintColor) ? spec.tintColor : '#38bdf8';
  switch (spec.effectType) {
    case 'bloom':
      return {
        id,
        enabled: true,
        type: 'bloom',
        radius: Math.max(4, radius),
        threshold: 0.58,
        intensity: Math.max(0.1, intensity),
        levels: 4,
        color: hex,
      };
    case 'blur':
      return {
        id,
        enabled: true,
        type: 'blur',
        radius: Math.max(1, radius * Math.max(0.2, intensity)),
      };
    case 'color':
      return {
        id,
        enabled: true,
        type: 'color',
        brightness: Math.max(0.2, Math.min(2.5, 0.95 + (intensity - 1) * 0.25)),
        contrast: Math.max(0.2, Math.min(2.5, 1 + (intensity - 1) * 0.35)),
        saturation: Math.max(0, Math.min(3, 1 + (intensity - 1) * 0.45)),
        hue: 0,
      };
    case 'rgbSplit':
      return {
        id,
        enabled: true,
        type: 'rgbSplit',
        space: 'layer',
        edge: 'clamp',
        amountX: Math.max(1, Math.round((radius * 0.35 || 6) * Math.max(0.25, intensity))),
        amountY: 0,
        intensity: Math.max(0, Math.min(1, intensity > 1 ? 1 : intensity)),
      };
    case 'shadow':
      return {
        id,
        enabled: true,
        type: 'shadow',
        color: hex,
        blur: Math.max(2, radius),
        x: Math.round(radius * 0.35),
        y: Math.round(radius * 0.45),
      };
    case 'glow':
    default:
      return {
        id,
        enabled: true,
        type: 'glow',
        color: hex,
        radius: Math.max(4, radius),
        intensity: Math.max(0.1, Math.min(4, intensity)),
        threshold: 0.35,
      };
  }
}

export interface BlueprintRunResult {
  operations: Operation[];
  candidate: Snapshot;
  sequenceId: string;
  durationFrames: number;
  placedClips: number;
  createdScenes: string[];
  transitionsCreated: number;
  pendingAiTasks: Array<{ nodeId: string; title: string; requirement: string }>;
}

export async function runTimelineBlueprint(
  root: string,
  snapshot: Snapshot,
  blueprintFile: string,
  options: {
    instanceOverrides?: Record<string, unknown>;
    targetSequenceId?: string;
  } = {},
): Promise<BlueprintRunResult> {
  const rawText = snapshot.files[blueprintFile];
  if (!rawText) {
    throw new VmotionError('BLUEPRINT_NOT_FOUND', `找不到蓝图文件: ${blueprintFile}`);
  }
  const doc = blueprintDocumentSchema.parse(JSON.parse(rawText));
  if (doc.scope !== 'timeline') {
    throw new VmotionError(
      'BLUEPRINT_SCOPE',
      `蓝图 "${doc.name}" 类型为 "${doc.scope}"，仅时间线蓝图 (timeline) 可直接同步到时间线`,
    );
  }

  const resolveExternal = (extPath: string): BlueprintDocument | undefined => {
    const extRaw = snapshot.files[extPath];
    if (!extRaw) return undefined;
    try {
      return blueprintDocumentSchema.parse(JSON.parse(extRaw));
    } catch {
      return undefined;
    }
  };

  const compiled = compileBlueprint(doc, resolveExternal);
  const firstError = compiled.diagnostics.find((d) => d.severity === 'error');
  if (firstError) {
    throw new VmotionError('BLUEPRINT_COMPILE', firstError.message, {
      file: blueprintFile,
      diagnostics: compiled.diagnostics,
    });
  }

  const eventGraph = doc.graphs.find((g) => g.kind === 'eventGraph')!;
  const entryNode = eventGraph.nodes.find((n) => n.type === 'event.buildTimeline')!;

  let candidate = structuredClone(snapshot);
  const operations: Operation[] = [];
  const pushOp = (op: Operation) => {
    candidate = applyOperations(root, candidate, [op]);
    operations.push(op);
  };

  const projectWidth = candidate.project.width;
  const projectHeight = candidate.project.height;
  const fps = candidate.project.fps.num / candidate.project.fps.den;

  // Variable store
  const variables = new Map<string, unknown>();
  for (const v of doc.variables) {
    let val = v.defaultValue;
    if (Object.hasOwn(doc.instanceValues, v.name)) val = doc.instanceValues[v.name];
    if (options.instanceOverrides && Object.hasOwn(options.instanceOverrides, v.name)) {
      val = options.instanceOverrides[v.name];
    }
    variables.set(v.name, structuredClone(val));
  }

  // Target sequence setup
  let activeSeqId =
    options.targetSequenceId ?? doc.targetSequenceId ?? candidate.project.activeSequence;
  let defaultBgColor = candidate.scenes.find((s) => !s.still)?.background ?? '#101525';
  const getSequence = (): Sequence => {
    const seq =
      candidate.sequences.find((s) => s.id === activeSeqId) ?? candidate.sequences[0];
    if (!seq) throw new VmotionError('SEQUENCE_NOT_FOUND', `找不到目标序列: ${activeSeqId}`);
    return structuredClone(seq);
  };

  let workingSeq = getSequence();
  let seqMutated = false;

  const ensureTrack = (name: string, type: 'video' | 'audio'): Track => {
    let found = workingSeq.tracks.find((t) => t.type === type && t.name === name && !t.locked);
    if (!found) {
      found = {
        id: `bp-trk-${sanitizeId(doc.id)}-${workingSeq.tracks.length + 1}`,
        name,
        type,
        muted: false,
        clips: [],
      };
      if (type === 'video') {
        const firstAudio = workingSeq.tracks.findIndex((t) => t.type === 'audio');
        if (firstAudio >= 0) workingSeq.tracks.splice(firstAudio, 0, found);
        else workingSeq.tracks.push(found);
      } else {
        workingSeq.tracks.push(found);
      }
      seqMutated = true;
    }
    return found;
  };

  let tokenCounter = 1;
  let slotCounter = 1;
  let transitionCounter = 1;
  const createdScenes: string[] = [];
  const pendingAiTasks: Array<{ nodeId: string; title: string; requirement: string }> = [];
  const placedClipsByToken = new Map<
    string,
    { trackName: string; clipId: string; sceneId: string; start: number; duration: number }
  >();

  const upsertScene = (scene: Scene) => {
    const parsed = sceneSchema.parse(scene);
    const exists = candidate.scenes.some((s) => s.id === parsed.id);
    if (exists) {
      pushOp({
        type: 'updateScene',
        sceneId: parsed.id,
        patch: {
          name: parsed.name,
          duration: parsed.duration,
          width: parsed.width,
          height: parsed.height,
          background: parsed.background,
          nodes: parsed.nodes,
          ...(parsed.camera ? { camera: parsed.camera } : {}),
        },
      });
    } else {
      pushOp({ type: 'addScene', scene: parsed });
      createdScenes.push(parsed.id);
    }
  };

  const materializeClipScene = (clipVal: BlueprintClipValue, forceScene: boolean): {
    sceneId?: string;
    assetId?: string;
  } => {
    const hasModifiers =
      clipVal.motions.length > 0 ||
      clipVal.springs.length > 0 ||
      clipVal.textReveals.length > 0 ||
      clipVal.cameraMoves.length > 0 ||
      clipVal.filters.length > 0 ||
      clipVal.overlays.length > 0 ||
      Boolean(clipVal.placeholderPrompt);

    if (!hasModifiers && !forceScene) {
      if (clipVal.baseSceneId && candidate.scenes.some((s) => s.id === clipVal.baseSceneId)) {
        return { sceneId: clipVal.baseSceneId };
      }
      if (clipVal.assetId && candidate.project.assets.some((a) => a.id === clipVal.assetId)) {
        return { assetId: clipVal.assetId };
      }
    }

    const slotId = `bp-scn-${sanitizeId(doc.id)}-${slotCounter++}`;
    const dur = Math.max(2, Math.round(clipVal.durationFrames));
    const baseScene = clipVal.baseSceneId
      ? candidate.scenes.find((s) => s.id === clipVal.baseSceneId)
      : undefined;

    // Pure unmodified valid baseScene when forceScene=true (e.g. for sceneTransition)
    if (!hasModifiers && baseScene) {
      return { sceneId: baseScene.id };
    }

    let nodes: Node[] = [];
    let bgColor = baseScene?.background ?? defaultBgColor;

    if (baseScene) {
      nodes = structuredClone(baseScene.nodes);
    } else if (clipVal.assetId) {
      const asset = candidate.project.assets.find((a) => a.id === clipVal.assetId);
      const mediaType = asset?.type === 'video' ? 'video' : 'image';
      nodes = [
        newNode({
          id: 'bp-media-root',
          type: mediaType,
          name: clipVal.label || asset?.name || '媒体画面',
          assetId: clipVal.assetId,
          x: 0,
          y: 0,
          width: projectWidth,
          height: projectHeight,
          fit: clipVal.fit,
        }),
      ];
    } else {
      const headline = clipVal.placeholderPrompt
        ? `[待 MCP AI 实现] ${clipVal.label}`
        : clipVal.label || '蓝图段落';
      const detail =
        clipVal.placeholderPrompt ||
        String(variables.get('episodeTitle') ?? doc.name);
      nodes = [
        newNode({
          id: 'bp-card-bg',
          type: 'rect',
          name: '背景卡片',
          x: Math.round(projectWidth * 0.08),
          y: Math.round(projectHeight * 0.2),
          width: Math.round(projectWidth * 0.84),
          height: Math.round(projectHeight * 0.6),
          radius: 28,
          fill: '#162038',
          stroke: '#38bdf8',
          strokeWidth: 2,
          opacity: 0.94,
        }),
        newNode({
          id: 'bp-card-title',
          type: 'text',
          name: '段落主标题',
          text: headline,
          x: Math.round(projectWidth * 0.13),
          y: Math.round(projectHeight * 0.34),
          width: Math.round(projectWidth * 0.74),
          height: 84,
          fontSize: Math.max(28, Math.round(projectWidth * 0.028)),
          fontWeight: 700,
          fill: '#f8fafc',
          align: 'left',
        }),
        newNode({
          id: 'bp-card-sub',
          type: 'text',
          name: '段落说明',
          text: detail.slice(0, 180),
          x: Math.round(projectWidth * 0.13),
          y: Math.round(projectHeight * 0.48),
          width: Math.round(projectWidth * 0.74),
          height: 120,
          fontSize: Math.max(20, Math.round(projectWidth * 0.018)),
          fontWeight: 400,
          fill: '#94a3b8',
          align: 'left',
        }),
      ];
    }

    const pickTargetNodes = (targetNodeId: string): Node[] => {
      if (targetNodeId) {
        const hit = nodes.find((n) => n.id === targetNodeId);
        if (hit) return [hit];
      }
      const roots = nodes.filter((n) => !n.parentId);
      return roots.length > 0 ? roots : nodes.slice(0, 1);
    };

    // 1. Apply builtin motion presets via Vmotion native applyMotionCues
    for (const [mIdx, m] of clipVal.motions.entries()) {
      const targets =
        m.preset === 'wipeText'
          ? nodes.filter((n) => n.type === 'text')
          : pickTargetNodes(m.targetNodeId);
      const effectivePreset =
        m.preset === 'wipeText' && targets.length === 0 ? 'fadeSlide' : m.preset;
      const actualTargets =
        targets.length > 0 ? targets : pickTargetNodes(m.targetNodeId);
      const tpl = builtinMotions[effectivePreset];
      for (const target of actualTargets) {
        try {
          const applied = applyMotionCues(
            target,
            [
              {
                id: `bp-cue-${mIdx + 1}`,
                template: tpl,
                start: Math.max(0, m.startOffset),
                duration: Math.max(4, m.durationFrames),
              },
            ],
            { fps, units: 'frames', collision: 'replaceChannels' },
          );
          const idx = nodes.findIndex((n) => n.id === target.id);
          if (idx >= 0) nodes[idx] = applied.node;
        } catch {
          // Keep node intact if incompatible channel
        }
      }
    }

    // 2. Apply Spring / Ease curves
    for (const sp of clipVal.springs) {
      const easingMap: Record<SpringCurveSpec['easing'], Keyframe['easing']> = {
        overshoot: 'spring',
        easeOut: 'easeOut',
        easeInOut: 'easeInOut',
        linear: 'linear',
      };
      const startF = Math.max(0, Math.round(sp.startOffset));
      const endF = startF + Math.max(2, Math.round(sp.durationFrames));
      const kfEasing = easingMap[sp.easing] ?? 'easeOut';
      for (const target of pickTargetNodes(sp.targetNodeId)) {
        if (sp.property === 'scale') {
          upsertChannelKeyframes(target, 'scaleX', [
            { frame: startF, value: sp.fromValue, easing: kfEasing },
            { frame: endF, value: sp.toValue, easing: 'linear' },
          ]);
          upsertChannelKeyframes(target, 'scaleY', [
            { frame: startF, value: sp.fromValue, easing: kfEasing },
            { frame: endF, value: sp.toValue, easing: 'linear' },
          ]);
        } else {
          upsertChannelKeyframes(target, sp.property, [
            { frame: startF, value: sp.fromValue, easing: kfEasing },
            { frame: endF, value: sp.toValue, easing: 'linear' },
          ]);
        }
      }
    }

    // 3. Apply Text Reveal (textMotion)
    for (const tr of clipVal.textReveals) {
      for (const node of nodes) {
        if (node.type !== 'text') continue;
        node.textMotion = {
          unit: tr.unit,
          start: Math.max(0, Math.round(tr.startOffset)),
          duration: Math.max(2, Math.round(tr.durationFrames)),
          stagger: Math.max(0, Math.round(tr.stagger)),
          offsetX: 0,
          offsetY: tr.offsetY,
          rotation: 0,
          scale: Math.max(0.1, Math.min(3, tr.scale)),
        };
      }
    }

    // 4. Apply Visual Filters
    for (const [fIdx, flt] of clipVal.filters.entries()) {
      const targets = pickTargetNodes('');
      for (const target of targets) {
        if (target.effects.length >= 16) continue;
        target.effects.push(buildEffectRecord(flt, `bp-fx-${fIdx + 1}-${target.id}`));
      }
    }

    // 5. Apply Overlays (PiP Scene or TSX Component)
    for (const [oIdx, ov] of clipVal.overlays.entries()) {
      if (ov.overlaySceneId && candidate.scenes.some((s) => s.id === ov.overlaySceneId)) {
        nodes.push(
          newNode({
            id: `bp-ov-scn-${oIdx + 1}`,
            type: 'scene',
            name: '叠加子场景',
            sceneId: ov.overlaySceneId,
            x: ov.x,
            y: ov.y,
            width: Math.round(projectWidth * ov.scale),
            height: Math.round(projectHeight * ov.scale),
            opacity: Math.max(0, Math.min(1, ov.opacity)),
          }),
        );
      } else if (ov.componentPath && Object.hasOwn(candidate.files, ov.componentPath)) {
        nodes.push(
          newNode({
            id: `bp-ov-cmp-${oIdx + 1}`,
            type: 'component',
            name: '叠加包装组件',
            component: ov.componentPath,
            x: ov.x,
            y: ov.y,
            width: Math.round(projectWidth * ov.scale),
            height: Math.round(projectHeight * ov.scale),
            opacity: Math.max(0, Math.min(1, ov.opacity)),
          }),
        );
      }
    }

    // 6. Apply 2D Camera Moves via root camera rig group
    if (clipVal.cameraMoves.length > 0 && nodes.length > 0) {
      const camGroupId = 'bp-camera-rig';
      for (const n of nodes) {
        if (!n.parentId) n.parentId = camGroupId;
      }
      const rig = newNode({
        id: camGroupId,
        type: 'group',
        name: '蓝图运镜组',
        x: 0,
        y: 0,
        width: projectWidth,
        height: projectHeight,
        originX: projectWidth / 2,
        originY: projectHeight / 2,
      });
      for (const cm of clipVal.cameraMoves) {
        const span = cm.durationFrames > 0 ? cm.durationFrames : Math.max(2, dur - 1);
        const amt = Math.max(0.02, Math.min(0.8, cm.intensity));
        if (cm.move === 'push-in') {
          upsertChannelKeyframes(rig, 'scaleX', [
            { frame: 0, value: 1, easing: 'easeInOut' },
            { frame: span, value: 1 + amt, easing: 'linear' },
          ]);
          upsertChannelKeyframes(rig, 'scaleY', [
            { frame: 0, value: 1, easing: 'easeInOut' },
            { frame: span, value: 1 + amt, easing: 'linear' },
          ]);
        } else if (cm.move === 'pull-out') {
          upsertChannelKeyframes(rig, 'scaleX', [
            { frame: 0, value: 1 + amt, easing: 'easeOut' },
            { frame: span, value: 1, easing: 'linear' },
          ]);
          upsertChannelKeyframes(rig, 'scaleY', [
            { frame: 0, value: 1 + amt, easing: 'easeOut' },
            { frame: span, value: 1, easing: 'linear' },
          ]);
        } else if (cm.move === 'pan-right' || cm.move === 'pan-left') {
          const shift = Math.round(projectWidth * amt * 0.5) * (cm.move === 'pan-right' ? -1 : 1);
          upsertChannelKeyframes(rig, 'scaleX', [{ frame: 0, value: 1 + amt * 0.6, easing: 'linear' }]);
          upsertChannelKeyframes(rig, 'scaleY', [{ frame: 0, value: 1 + amt * 0.6, easing: 'linear' }]);
          upsertChannelKeyframes(rig, 'x', [
            { frame: 0, value: -shift * 0.5, easing: 'easeInOut' },
            { frame: span, value: shift * 0.5, easing: 'linear' },
          ]);
        } else if (cm.move === 'ken-burns') {
          upsertChannelKeyframes(rig, 'scaleX', [
            { frame: 0, value: 1.02, easing: 'easeInOut' },
            { frame: span, value: 1 + amt, easing: 'linear' },
          ]);
          upsertChannelKeyframes(rig, 'scaleY', [
            { frame: 0, value: 1.02, easing: 'easeInOut' },
            { frame: span, value: 1 + amt, easing: 'linear' },
          ]);
          upsertChannelKeyframes(rig, 'x', [
            { frame: 0, value: 0, easing: 'easeInOut' },
            { frame: span, value: -Math.round(projectWidth * amt * 0.22), easing: 'linear' },
          ]);
          upsertChannelKeyframes(rig, 'y', [
            { frame: 0, value: 0, easing: 'easeInOut' },
            { frame: span, value: -Math.round(projectHeight * amt * 0.16), easing: 'linear' },
          ]);
        } else if (cm.move === 'shake') {
          const amp = Math.round(28 * amt * 4);
          upsertChannelKeyframes(rig, 'x', [
            { frame: 0, value: 0, easing: 'easeOut' },
            { frame: 2, value: -amp, easing: 'easeInOut' },
            { frame: 5, value: amp * 0.75, easing: 'easeInOut' },
            { frame: 8, value: -amp * 0.45, easing: 'easeInOut' },
            { frame: 12, value: 0, easing: 'linear' },
          ]);
          upsertChannelKeyframes(rig, 'y', [
            { frame: 0, value: 0, easing: 'easeOut' },
            { frame: 3, value: amp * 0.6, easing: 'easeInOut' },
            { frame: 6, value: -amp * 0.4, easing: 'easeInOut' },
            { frame: 12, value: 0, easing: 'linear' },
          ]);
        }
      }
      nodes.unshift(rig);
    }

    upsertScene({
      id: slotId,
      name: `${clipVal.label || '蓝图片段'} (BP)`,
      duration: Math.max(dur, Math.round(clipVal.sourceIn + dur)),
      width: projectWidth,
      height: projectHeight,
      background: bgColor,
      nodes,
    });
    return { sceneId: slotId };
  };

  const placeClipOnVideoTrack = (
    clipVal: BlueprintClipValue,
    trackName: string,
    gapFrames: number,
    forceScene = false,
  ) => {
    const existing = placedClipsByToken.get(clipVal.token);
    if (existing && existing.trackName === trackName) {
      return existing;
    }
    const track = ensureTrack(trackName || '主画面轨', 'video');
    const trackEnd = track.clips.reduce((m, c) => Math.max(m, c.start + c.duration), 0);
    const start = trackEnd + Math.max(0, Math.round(gapFrames));
    const duration = Math.max(2, Math.round(clipVal.durationFrames));
    const mat = materializeClipScene(clipVal, forceScene);
    const clipId = `bp-clip-${sanitizeId(doc.id)}-${slotCounter++}`;
    const clipObj: Clip = clipSchema.parse({
      id: clipId,
      ...(mat.sceneId ? { sceneId: mat.sceneId } : { assetId: mat.assetId }),
      start,
      duration,
      sourceIn: Math.max(0, clipVal.sourceIn),
      speed: Math.max(0.1, clipVal.speed || 1),
      volume: 1,
      fadeIn: Math.max(0, Math.round(clipVal.fadeIn)),
      fadeOut: Math.max(0, Math.round(clipVal.fadeOut)),
      name: clipVal.label || '片段',
    });
    track.clips.push(clipObj);
    seqMutated = true;
    const record = {
      trackName: track.name,
      clipId,
      sceneId: mat.sceneId ?? '',
      start,
      duration,
    };
    placedClipsByToken.set(clipVal.token, record);
    return record;
  };

  // Graph execution context
  interface GraphFrame {
    doc: BlueprintDocument;
    graph: BlueprintGraph;
    actionOutputs: Map<string, Record<string, unknown>>;
    pureMemo: Map<string, Record<string, unknown>>;
  }

  let stepBudget = 0;
  const checkBudget = () => {
    if (++stepBudget > 10000) {
      throw new VmotionError('BLUEPRINT_STEP_LIMIT', '蓝图执行步数超过 10,000 步上限，请检查循环终止条件');
    }
  };

  const evaluateNodeOutput = async (
    frame: GraphFrame,
    nodeId: string,
    pinName: string,
  ): Promise<unknown> => {
    const cachedAction = frame.actionOutputs.get(nodeId);
    if (cachedAction && Object.hasOwn(cachedAction, pinName)) return cachedAction[pinName];
    const cachedPure = frame.pureMemo.get(nodeId);
    if (cachedPure && Object.hasOwn(cachedPure, pinName)) return cachedPure[pinName];

    const node = frame.graph.nodes.find((n) => n.id === nodeId);
    if (!node) return undefined;

    if (node.type === 'event.buildTimeline') {
      return {
        projectWidth,
        projectHeight,
        fps,
      }[pinName];
    }

    const resolved = resolveBlueprintNodePins(node, frame.doc, frame.graph, resolveExternal);
    if (resolved.headerTone !== 'pure') {
      return cachedAction?.[pinName];
    }

    const readInput = async (inName: string, fallback?: unknown): Promise<unknown> => {
      const link = frame.graph.links.find((l) => l.toNodeId === node.id && l.toPin === inName);
      if (link) return evaluateNodeOutput(frame, link.fromNodeId, link.fromPin);
      if (Object.hasOwn(node.pinDefaults, inName)) return node.pinDefaults[inName];
      const spec = resolved.inputs.find((p) => p.name === inName);
      return spec?.defaultValue !== undefined ? spec.defaultValue : fallback;
    };

    let out: Record<string, unknown> = {};
    switch (node.type) {
      case 'var.get': {
        out = { value: node.variableName ? variables.get(node.variableName) : undefined };
        break;
      }
      case 'str.split': {
        const text = String((await readInput('text', '')) ?? '');
        const rawDelim = String((await readInput('delimiter', '\\n')) ?? '\\n');
        const delim = rawDelim === '\\n' ? '\n' : rawDelim;
        const trimEmpty = Boolean(await readInput('trimEmpty', true));
        let items = text.split(delim).map((s) => s.trim());
        if (trimEmpty) items = items.filter(Boolean);
        out = { items, count: items.length };
        break;
      }
      case 'str.format': {
        const tpl = String((await readInput('template', '{0} — {1}')) ?? '');
        const count = Math.max(1, Math.min(8, node.sequenceCount ?? 2));
        const args: string[] = [];
        for (let i = 0; i < count; i++) {
          args.push(String((await readInput(`arg${i}`, '')) ?? ''));
        }
        const formatted = tpl.replace(/\{(\d+)\}/g, (_, idx) => args[Number(idx)] ?? '');
        out = { text: formatted };
        break;
      }
      case 'arr.make': {
        const count = Math.max(1, Math.min(12, node.sequenceCount ?? 2));
        const arr: unknown[] = [];
        for (let i = 0; i < count; i++) arr.push(await readInput(`item${i}`, ''));
        out = { array: arr };
        break;
      }
      case 'arr.get': {
        const arr = (await readInput('array', [])) as unknown[];
        const idx = Math.max(0, Math.trunc(Number(await readInput('index', 0)) || 0));
        out = { item: Array.isArray(arr) ? arr[idx] : undefined };
        break;
      }
      case 'arr.length': {
        const arr = (await readInput('array', [])) as unknown[];
        out = { length: Array.isArray(arr) ? arr.length : 0 };
        break;
      }
      case 'math.secondsToFrames': {
        const sec = Number(await readInput('seconds', 3)) || 0;
        const inFps = Number(await readInput('fps', fps)) || fps;
        out = { frames: Math.max(1, Math.round(sec * inFps)) };
        break;
      }
      case 'math.op': {
        const op = String(await readInput('op', 'add'));
        const a = Number(await readInput('a', 0)) || 0;
        const b = Number(await readInput('b', 1)) || 0;
        const res =
          op === 'sub'
            ? a - b
            : op === 'mul'
              ? a * b
              : op === 'div'
                ? b === 0
                  ? 0
                  : a / b
                : op === 'min'
                  ? Math.min(a, b)
                  : op === 'max'
                    ? Math.max(a, b)
                    : a + b;
        out = { result: res };
        break;
      }
      case 'math.compare': {
        const op = String(await readInput('op', 'gt'));
        const a = Number(await readInput('a', 0)) || 0;
        const b = Number(await readInput('b', 0)) || 0;
        const res =
          op === 'gte'
            ? a >= b
            : op === 'lt'
              ? a < b
              : op === 'lte'
                ? a <= b
                : op === 'eq'
                  ? a === b
                  : op === 'neq'
                    ? a !== b
                    : a > b;
        out = { result: res };
        break;
      }
      case 'flow.select': {
        const pickA = Boolean(await readInput('pickA', true));
        out = { value: pickA ? await readInput('a', '') : await readInput('b', '') };
        break;
      }
      default:
        break;
    }
    frame.pureMemo.set(nodeId, out);
    return out[pinName];
  };

  const runExecFromPin = async (frame: GraphFrame, fromNodeId: string, fromPin: string) => {
    const link = frame.graph.links.find(
      (l) => l.fromNodeId === fromNodeId && l.fromPin === fromPin,
    );
    if (!link) return;
    await executeNode(frame, link.toNodeId);
  };

  const executeNode = async (frame: GraphFrame, nodeId: string): Promise<void> => {
    checkBudget();
    const node = frame.graph.nodes.find((n) => n.id === nodeId);
    if (!node) return;
    frame.pureMemo.clear();
    const resolved = resolveBlueprintNodePins(node, frame.doc, frame.graph, resolveExternal);

    const readInput = async (inName: string, fallback?: unknown): Promise<unknown> => {
      const link = frame.graph.links.find((l) => l.toNodeId === node.id && l.toPin === inName);
      if (link) return evaluateNodeOutput(frame, link.fromNodeId, link.fromPin);
      if (Object.hasOwn(node.pinDefaults, inName)) return node.pinDefaults[inName];
      const spec = resolved.inputs.find((p) => p.name === inName);
      return spec?.defaultValue !== undefined ? spec.defaultValue : fallback;
    };

    const coerceClip = (raw: unknown, fallbackDur = 90): BlueprintClipValue => {
      if (isClipValue(raw)) return raw;
      if (typeof raw === 'string' && raw.trim()) {
        const str = raw.trim();
        const hitScene = candidate.scenes.find((s) => s.id === str);
        if (hitScene) {
          return {
            __kind: 'bp-clip',
            token: `tok-${tokenCounter++}`,
            label: hitScene.name,
            baseSceneId: hitScene.id,
            fit: 'cover',
            durationFrames: hitScene.duration,
            sourceIn: 0,
            speed: 1,
            fadeIn: 0,
            fadeOut: 0,
            motions: [],
            springs: [],
            textReveals: [],
            cameraMoves: [],
            filters: [],
            overlays: [],
          };
        }
        const hitAsset = candidate.project.assets.find((a) => a.id === str);
        if (hitAsset) {
          return {
            __kind: 'bp-clip',
            token: `tok-${tokenCounter++}`,
            label: hitAsset.name,
            assetId: hitAsset.id,
            fit: 'cover',
            durationFrames: fallbackDur,
            sourceIn: 0,
            speed: 1,
            fadeIn: 0,
            fadeOut: 0,
            motions: [],
            springs: [],
            textReveals: [],
            cameraMoves: [],
            filters: [],
            overlays: [],
          };
        }
      }
      const fallbackScene = candidate.scenes.find((s) => !s.still) ?? candidate.scenes[0];
      return {
        __kind: 'bp-clip',
        token: `tok-${tokenCounter++}`,
        label: fallbackScene?.name ?? '默认片段',
        baseSceneId: fallbackScene?.id,
        fit: 'cover',
        durationFrames: fallbackDur,
        sourceIn: 0,
        speed: 1,
        fadeIn: 0,
        fadeOut: 0,
        motions: [],
        springs: [],
        textReveals: [],
        cameraMoves: [],
        filters: [],
        overlays: [],
      };
    };

    switch (node.type) {
      case 'flow.sequence': {
        const count = Math.max(2, Math.min(12, node.sequenceCount ?? 2));
        for (let i = 0; i < count; i++) {
          await runExecFromPin(frame, node.id, `then${i}`);
        }
        return;
      }
      case 'flow.branch': {
        const cond = Boolean(await readInput('condition', true));
        await runExecFromPin(frame, node.id, cond ? 'true' : 'false');
        return;
      }
      case 'flow.forEach': {
        const arr = (await readInput('array', [])) as unknown[];
        const list = Array.isArray(arr) ? arr : [];
        for (let i = 0; i < list.length; i++) {
          frame.actionOutputs.set(node.id, { element: list[i], index: i });
          await runExecFromPin(frame, node.id, 'loopBody');
        }
        await runExecFromPin(frame, node.id, 'completed');
        return;
      }
      case 'flow.forLoop': {
        const first = Math.trunc(Number(await readInput('firstIndex', 0)) || 0);
        const last = Math.trunc(Number(await readInput('lastIndex', 2)) || 0);
        for (let i = first; i <= last; i++) {
          frame.actionOutputs.set(node.id, { index: i });
          await runExecFromPin(frame, node.id, 'loopBody');
        }
        await runExecFromPin(frame, node.id, 'completed');
        return;
      }
      case 'var.set': {
        const val = await readInput('value');
        if (node.variableName) variables.set(node.variableName, val);
        frame.actionOutputs.set(node.id, { value: val });
        await runExecFromPin(frame, node.id, 'then');
        return;
      }
      case 'macro.call': {
        let macroDoc = frame.doc;
        let macroGraph: BlueprintGraph | undefined;
        if (node.macroGraphId) {
          macroGraph = frame.doc.graphs.find((g) => g.id === node.macroGraphId);
        } else if (node.macroSource) {
          const ext = resolveExternal(node.macroSource);
          if (ext) {
            macroDoc = ext;
            macroGraph = ext.graphs.find((g) => g.kind === 'macro') ?? ext.graphs[0];
          }
        }
        if (macroGraph) {
          const entry = macroGraph.nodes.find((n) => n.type === 'macro.entry');
          const exit = macroGraph.nodes.find((n) => n.type === 'macro.exit');
          const subFrame: GraphFrame = {
            doc: macroDoc,
            graph: macroGraph,
            actionOutputs: new Map(),
            pureMemo: new Map(),
          };
          if (entry) {
            const entryVals: Record<string, unknown> = {};
            for (const p of macroGraph.inputs) {
              if (p.type !== 'exec') entryVals[p.name] = await readInput(p.name, p.defaultValue);
            }
            subFrame.actionOutputs.set(entry.id, entryVals);
            const execInPin = macroGraph.inputs.find((p) => p.type === 'exec');
            if (execInPin) {
              await runExecFromPin(subFrame, entry.id, execInPin.name);
            }
          }
          if (exit) {
            const outVals: Record<string, unknown> = {};
            for (const p of macroGraph.outputs) {
              if (p.type === 'exec') continue;
              const l = macroGraph.links.find((lk) => lk.toNodeId === exit.id && lk.toPin === p.name);
              outVals[p.name] = l
                ? await evaluateNodeOutput(subFrame, l.fromNodeId, l.fromPin)
                : p.defaultValue;
            }
            frame.actionOutputs.set(node.id, outVals);
          }
        }
        const execOut = resolved.outputs.find((p) => p.type === 'exec');
        if (execOut) await runExecFromPin(frame, node.id, execOut.name);
        return;
      }
      case 'macro.exit': {
        return;
      }
      case 'timeline.prepareSequence': {
        const seqName = String((await readInput('sequenceName', '蓝图编排时间线')) ?? '').trim();
        const clearExisting = Boolean(await readInput('clearExisting', true));
        const bgColor = String((await readInput('bgColor', '#101525')) ?? '#101525');
        if (bgColor) defaultBgColor = bgColor;
        if (seqName) workingSeq.name = seqName;
        if (clearExisting) {
          workingSeq.tracks = workingSeq.tracks
            .filter((t) => Boolean(t.locked))
            .map((t) => structuredClone(t));
          workingSeq.markers = [];
          placedClipsByToken.clear();
        }
        seqMutated = true;
        frame.actionOutputs.set(node.id, { sequenceId: workingSeq.id });
        await runExecFromPin(frame, node.id, 'then');
        return;
      }
      case 'timeline.sceneSegment': {
        const rawSceneId = String((await readInput('sceneId', '')) ?? '').trim();
        const fallbackScene = candidate.scenes.find((s) => !s.still) ?? candidate.scenes[0];
        const chosenScene =
          (rawSceneId ? candidate.scenes.find((s) => s.id === rawSceneId) : undefined) ??
          fallbackScene;
        const dur = Math.max(
          2,
          Math.round(Number(await readInput('durationFrames', chosenScene?.duration ?? 90)) || 90),
        );
        const sourceIn = Math.max(0, Math.round(Number(await readInput('sourceIn', 0)) || 0));
        const label =
          String((await readInput('label', '')) ?? '').trim() ||
          chosenScene?.name ||
          '场景片段';
        const clipVal: BlueprintClipValue = {
          __kind: 'bp-clip',
          token: `tok-${tokenCounter++}`,
          label,
          baseSceneId: chosenScene?.id,
          fit: 'cover',
          durationFrames: dur,
          sourceIn,
          speed: 1,
          fadeIn: 0,
          fadeOut: 0,
          motions: [],
          springs: [],
          textReveals: [],
          cameraMoves: [],
          filters: [],
          overlays: [],
        };
        frame.actionOutputs.set(node.id, { clip: clipVal, durationFrames: dur });
        await runExecFromPin(frame, node.id, 'then');
        return;
      }
      case 'timeline.assetSegment': {
        const assetId = String((await readInput('assetId', '')) ?? '').trim();
        const asset = candidate.project.assets.find((a) => a.id === assetId);
        const dur = Math.max(2, Math.round(Number(await readInput('durationFrames', 90)) || 90));
        const sourceIn = Math.max(0, Math.round(Number(await readInput('sourceIn', 0)) || 0));
        const rawFit = String(await readInput('fit', 'cover'));
        const fit: 'cover' | 'contain' | 'fill' =
          rawFit === 'contain' || rawFit === 'fill' ? rawFit : 'cover';
        const label =
          String((await readInput('label', '')) ?? '').trim() ||
          asset?.name ||
          '素材片段';
        const clipVal: BlueprintClipValue = {
          __kind: 'bp-clip',
          token: `tok-${tokenCounter++}`,
          label,
          ...(asset ? { assetId: asset.id } : {}),
          fit,
          durationFrames: dur,
          sourceIn,
          speed: 1,
          fadeIn: 0,
          fadeOut: 0,
          motions: [],
          springs: [],
          textReveals: [],
          cameraMoves: [],
          filters: [],
          overlays: [],
        };
        frame.actionOutputs.set(node.id, { clip: clipVal, durationFrames: dur });
        await runExecFromPin(frame, node.id, 'then');
        return;
      }
      case 'timeline.splitSegment': {
        const base = coerceClip(await readInput('clip'));
        const splitAt = Math.max(
          2,
          Math.min(
            Math.max(2, base.durationFrames - 2),
            Math.round(Number(await readInput('splitFrame', Math.floor(base.durationFrames / 2))) || 45),
          ),
        );
        const firstClip = cloneClipValue(base, `tok-${tokenCounter++}`);
        firstClip.durationFrames = splitAt;
        firstClip.label = `${base.label} (前段)`;

        const secondClip = cloneClipValue(base, `tok-${tokenCounter++}`);
        secondClip.sourceIn = base.sourceIn + splitAt;
        secondClip.durationFrames = Math.max(2, base.durationFrames - splitAt);
        secondClip.label = `${base.label} (后段)`;

        frame.actionOutputs.set(node.id, { firstClip, secondClip });
        await runExecFromPin(frame, node.id, 'then');
        return;
      }
      case 'timeline.trimSpeed': {
        const next = cloneClipValue(coerceClip(await readInput('clip')), `tok-${tokenCounter++}`);
        const trimStart = Math.max(0, Math.round(Number(await readInput('trimStart', 0)) || 0));
        const trimEnd = Math.max(0, Math.round(Number(await readInput('trimEnd', 0)) || 0));
        const speed = Math.max(0.1, Math.min(8, Number(await readInput('speed', 1)) || 1));
        next.sourceIn += trimStart;
        const trimmedDur = Math.max(2, next.durationFrames - trimStart - trimEnd);
        next.durationFrames = Math.max(2, Math.round(trimmedDur / speed));
        next.speed = speed;
        next.fadeIn = Math.max(0, Math.round(Number(await readInput('fadeIn', 0)) || 0));
        next.fadeOut = Math.max(0, Math.round(Number(await readInput('fadeOut', 0)) || 0));
        frame.actionOutputs.set(node.id, { clip: next, durationFrames: next.durationFrames });
        await runExecFromPin(frame, node.id, 'then');
        return;
      }
      case 'timeline.overlayLayer': {
        const next = cloneClipValue(coerceClip(await readInput('baseClip')), `tok-${tokenCounter++}`);
        next.overlays.push({
          overlaySceneId: String((await readInput('overlaySceneId', '')) ?? '').trim(),
          componentPath: String((await readInput('componentPath', '')) ?? '').trim(),
          x: Number(await readInput('x', 80)) || 0,
          y: Number(await readInput('y', 80)) || 0,
          scale: Math.max(0.05, Number(await readInput('scale', 1)) || 1),
          opacity: Math.max(0, Math.min(1, Number(await readInput('opacity', 1)) ?? 1)),
        });
        frame.actionOutputs.set(node.id, { clip: next });
        await runExecFromPin(frame, node.id, 'then');
        return;
      }
      case 'ai.requirement': {
        const rawIn = await readInput('inputClip');
        const hasUpstream = isClipValue(rawIn) || (typeof rawIn === 'string' && rawIn.trim().length > 0);
        const dur = Math.max(2, Math.round(Number(await readInput('durationFrames', 90)) || 90));
        const requirement = String((await readInput('requirement', '')) ?? '').trim();
        const task = node.aiTask;

        let outClip: BlueprintClipValue;
        if (task?.status === 'done' && task.boundSceneId && candidate.scenes.some((s) => s.id === task.boundSceneId)) {
          const boundScene = candidate.scenes.find((s) => s.id === task.boundSceneId)!;
          outClip = {
            __kind: 'bp-clip',
            token: `tok-${tokenCounter++}`,
            label: boundScene.name,
            baseSceneId: boundScene.id,
            fit: 'cover',
            durationFrames: hasUpstream ? coerceClip(rawIn, dur).durationFrames : dur,
            sourceIn: 0,
            speed: 1,
            fadeIn: 0,
            fadeOut: 0,
            motions: [],
            springs: [],
            textReveals: [],
            cameraMoves: [],
            filters: [],
            overlays: [],
          };
        } else if (task?.status === 'done' && task.boundComponentPath && Object.hasOwn(candidate.files, task.boundComponentPath)) {
          outClip = hasUpstream
            ? cloneClipValue(coerceClip(rawIn, dur), `tok-${tokenCounter++}`)
            : {
                __kind: 'bp-clip',
                token: `tok-${tokenCounter++}`,
                label: node.title || 'AI 组件段落',
                fit: 'cover',
                durationFrames: dur,
                sourceIn: 0,
                speed: 1,
                fadeIn: 0,
                fadeOut: 0,
                motions: [],
                springs: [],
                textReveals: [],
                cameraMoves: [],
                filters: [],
                overlays: [],
              };
          outClip.overlays.push({
            overlaySceneId: '',
            componentPath: task.boundComponentPath,
            x: 0,
            y: 0,
            scale: 1,
            opacity: 1,
          });
        } else {
          pendingAiTasks.push({
            nodeId: node.id,
            title: node.title || 'AI 要求节点',
            requirement,
          });
          if (hasUpstream) {
            outClip = cloneClipValue(coerceClip(rawIn, dur), `tok-${tokenCounter++}`);
          } else {
            outClip = {
              __kind: 'bp-clip',
              token: `tok-${tokenCounter++}`,
              label: node.title || 'AI 待制作段落',
              fit: 'cover',
              durationFrames: dur,
              sourceIn: 0,
              speed: 1,
              fadeIn: 0,
              fadeOut: 0,
              motions: [],
              springs: [],
              textReveals: [],
              cameraMoves: [],
              filters: [],
              overlays: [],
              placeholderPrompt: requirement || '等待外部 MCP AI 读取要求并写入场景/动效',
            };
          }
        }
        frame.actionOutputs.set(node.id, {
          clip: outClip,
          sceneId: outClip.baseSceneId ?? '',
        });
        await runExecFromPin(frame, node.id, 'then');
        return;
      }
      case 'motion.applyPreset': {
        const next = cloneClipValue(coerceClip(await readInput('clip')), `tok-${tokenCounter++}`);
        const rawPreset = String(await readInput('preset', 'pop'));
        const preset: MotionPresetSpec['preset'] =
          rawPreset === 'fadeSlide' ||
          rawPreset === 'pulse' ||
          rawPreset === 'wipeText' ||
          rawPreset === 'fadeOut'
            ? rawPreset
            : 'pop';
        next.motions.push({
          preset,
          startOffset: Math.max(0, Math.round(Number(await readInput('startOffset', 0)) || 0)),
          durationFrames: Math.max(4, Math.round(Number(await readInput('durationFrames', 24)) || 24)),
          targetNodeId: String((await readInput('targetNodeId', '')) ?? '').trim(),
        });
        frame.actionOutputs.set(node.id, { clip: next });
        await runExecFromPin(frame, node.id, 'then');
        return;
      }
      case 'motion.springCurve': {
        const next = cloneClipValue(coerceClip(await readInput('clip')), `tok-${tokenCounter++}`);
        const rawProp = String(await readInput('property', 'scale'));
        const property: SpringCurveSpec['property'] =
          rawProp === 'x' || rawProp === 'y' || rawProp === 'rotation' || rawProp === 'opacity'
            ? rawProp
            : 'scale';
        const rawEase = String(await readInput('easing', 'overshoot'));
        const easing: SpringCurveSpec['easing'] =
          rawEase === 'easeOut' || rawEase === 'easeInOut' || rawEase === 'linear'
            ? rawEase
            : 'overshoot';
        next.springs.push({
          property,
          fromValue: Number(await readInput('fromValue', 0.82)) || 0,
          toValue: Number(await readInput('toValue', 1)) ?? 1,
          startOffset: Math.max(0, Math.round(Number(await readInput('startOffset', 0)) || 0)),
          durationFrames: Math.max(2, Math.round(Number(await readInput('durationFrames', 24)) || 24)),
          easing,
          targetNodeId: String((await readInput('targetNodeId', '')) ?? '').trim(),
        });
        frame.actionOutputs.set(node.id, { clip: next });
        await runExecFromPin(frame, node.id, 'then');
        return;
      }
      case 'motion.textReveal': {
        const next = cloneClipValue(coerceClip(await readInput('clip')), `tok-${tokenCounter++}`);
        const rawUnit = String(await readInput('unit', 'grapheme'));
        next.textReveals.push({
          unit: rawUnit === 'word' ? 'word' : 'grapheme',
          startOffset: Math.max(0, Math.round(Number(await readInput('startOffset', 0)) || 0)),
          durationFrames: Math.max(2, Math.round(Number(await readInput('durationFrames', 16)) || 16)),
          stagger: Math.max(0, Math.round(Number(await readInput('stagger', 2)) || 0)),
          offsetY: Number(await readInput('offsetY', 24)) || 0,
          scale: Math.max(0.1, Number(await readInput('scale', 0.85)) || 0.85),
        });
        frame.actionOutputs.set(node.id, { clip: next });
        await runExecFromPin(frame, node.id, 'then');
        return;
      }
      case 'motion.cameraMove': {
        const next = cloneClipValue(coerceClip(await readInput('clip')), `tok-${tokenCounter++}`);
        const rawMove = String(await readInput('move', 'push-in'));
        const move: CameraMoveSpec['move'] =
          rawMove === 'pull-out' ||
          rawMove === 'pan-right' ||
          rawMove === 'pan-left' ||
          rawMove === 'ken-burns' ||
          rawMove === 'shake'
            ? rawMove
            : 'push-in';
        next.cameraMoves.push({
          move,
          intensity: Math.max(0.02, Math.min(0.8, Number(await readInput('intensity', 0.14)) || 0.14)),
          durationFrames: Math.max(0, Math.round(Number(await readInput('durationFrames', 0)) || 0)),
        });
        frame.actionOutputs.set(node.id, { clip: next });
        await runExecFromPin(frame, node.id, 'then');
        return;
      }
      case 'fx.visualFilter': {
        const next = cloneClipValue(coerceClip(await readInput('clip')), `tok-${tokenCounter++}`);
        const rawFx = String(await readInput('effectType', 'glow'));
        const effectType: VisualFilterSpec['effectType'] =
          rawFx === 'bloom' ||
          rawFx === 'blur' ||
          rawFx === 'color' ||
          rawFx === 'rgbSplit' ||
          rawFx === 'shadow'
            ? rawFx
            : 'glow';
        next.filters.push({
          effectType,
          intensity: Number(await readInput('intensity', 1)) ?? 1,
          radius: Number(await readInput('radius', 24)) || 24,
          tintColor: String((await readInput('tintColor', '#38bdf8')) ?? '#38bdf8'),
        });
        frame.actionOutputs.set(node.id, { clip: next });
        await runExecFromPin(frame, node.id, 'then');
        return;
      }
      case 'timeline.appendTrack': {
        const clipVal = coerceClip(await readInput('clip'));
        const trackName = String((await readInput('trackName', '主画面轨')) ?? '主画面轨').trim();
        const gap = Math.max(0, Math.round(Number(await readInput('gapFrames', 0)) || 0));
        const placed = placeClipOnVideoTrack(clipVal, trackName, gap, false);
        frame.actionOutputs.set(node.id, {
          placedClip: clipVal,
          startFrame: placed.start,
          endFrame: placed.start + placed.duration,
        });
        await runExecFromPin(frame, node.id, 'then');
        return;
      }
      case 'fx.transition': {
        const fromVal = coerceClip(await readInput('fromClip'));
        const toVal = coerceClip(await readInput('toClip'));
        const trackName = String((await readInput('trackName', '主画面轨')) ?? '主画面轨').trim();
        const rawStyle = String(await readInput('style', 'zoom'));
        const style: TransitionStyle = (transitionStyles as readonly string[]).includes(rawStyle)
          ? (rawStyle as TransitionStyle)
          : 'crossfade';
        const rawDir = String(await readInput('direction', 'left'));
        const direction: 'left' | 'right' | 'up' | 'down' =
          rawDir === 'right' || rawDir === 'up' || rawDir === 'down' ? rawDir : 'left';
        const requestedDur = Math.max(
          4,
          Math.min(180, Math.round(Number(await readInput('durationFrames', 18)) || 18)),
        );

        const placedFrom = placeClipOnVideoTrack(fromVal, trackName, 0, true);
        const trDur = Math.max(
          2,
          Math.min(
            requestedDur,
            Math.max(2, Math.floor(placedFrom.duration / 2)),
            Math.max(2, Math.floor(toVal.durationFrames / 2)),
          ),
        );

        // Trim tail of fromClip by half or overlap cleanly with a real native sceneTransition bridge
        const mainTrack = ensureTrack(trackName, 'video');
        const fromClipRef = mainTrack.clips.find((c) => c.id === placedFrom.clipId);
        const cutStart = Math.max(0, placedFrom.start + placedFrom.duration - trDur);
        if (fromClipRef && placedFrom.duration > trDur + 2) {
          fromClipRef.duration = cutStart - placedFrom.start;
        }

        const matTo = materializeClipScene(toVal, true);
        let trEnd = cutStart + trDur;

        if (placedFrom.sceneId && matTo.sceneId && placedFrom.sceneId !== matTo.sceneId) {
          const trId = `bp-tr-${sanitizeId(doc.id)}-${transitionCounter++}`;
          const trModule = `components/transitions/${encodeURIComponent(trId)}.ts`;
          const trSource = `import {defineComponent,sceneTransition,clamp,easings} from '@vmotion/sdk';export default defineComponent({name:${JSON.stringify(`转场 ${style}`)},parameters:{style:{type:'enum',options:${JSON.stringify(transitionStyles)},default:${JSON.stringify(style)}},direction:{type:'enum',options:['left','right','up','down'],default:${JSON.stringify(direction)}},start:{type:'number',default:0,min:0},duration:{type:'number',default:${trDur},min:2},fromOffset:{type:'number',default:${Math.max(0, placedFrom.duration - trDur)}},toOffset:{type:'number',default:0},fromRate:{type:'number',default:1,min:-8,max:8},toRate:{type:'number',default:1,min:-8,max:8},color:{type:'color',default:${JSON.stringify(defaultBgColor)}}},render(ctx,p){const t=easings.inOutCubic(clamp((ctx.frame-p.start)/Math.max(1,p.duration-1)));return sceneTransition({id:'mix',fromSceneId:${JSON.stringify(placedFrom.sceneId)},toSceneId:${JSON.stringify(matTo.sceneId)},progress:t,width:ctx.width,height:ctx.height,style:p.style,direction:p.direction,color:p.color,fromOffset:p.fromOffset,toOffset:p.toOffset,fromRate:p.fromRate,toRate:p.toRate});}});`;
          pushOp({ type: 'writeSource', path: trModule, content: trSource });
          upsertScene({
            id: trId,
            name: `转场：${fromVal.label} → ${toVal.label}`,
            duration: trDur,
            width: projectWidth,
            height: projectHeight,
            background: 'transparent',
            nodes: [
              newNode({
                id: 'transition',
                type: 'component',
                component: trModule,
                width: projectWidth,
                height: projectHeight,
                sceneDependencies: [placedFrom.sceneId, matTo.sceneId],
              }),
            ],
          });
          mainTrack.clips.push(
            clipSchema.parse({
              id: `bp-clip-tr-${transitionCounter}`,
              sceneId: trId,
              start: cutStart,
              duration: trDur,
              name: `${style} 转场`,
            }),
          );
          trEnd = cutStart + trDur;
        }

        const remDuration = Math.max(2, Math.round(toVal.durationFrames) - trDur);
        const toClipId = `bp-clip-${sanitizeId(doc.id)}-${slotCounter++}`;
        mainTrack.clips.push(
          clipSchema.parse({
            id: toClipId,
            ...(matTo.sceneId ? { sceneId: matTo.sceneId } : { assetId: matTo.assetId }),
            start: trEnd,
            duration: remDuration,
            sourceIn: Math.max(0, toVal.sourceIn + trDur),
            speed: Math.max(0.1, toVal.speed || 1),
            volume: 1,
            fadeIn: 0,
            fadeOut: Math.max(0, Math.round(toVal.fadeOut)),
            name: toVal.label || '片段',
          }),
        );
        seqMutated = true;
        const placedTo = {
          trackName: mainTrack.name,
          clipId: toClipId,
          sceneId: matTo.sceneId ?? '',
          start: trEnd,
          duration: remDuration,
        };
        placedClipsByToken.set(toVal.token, placedTo);

        frame.actionOutputs.set(node.id, {
          tailClip: toVal,
          endFrame: trEnd + remDuration,
        });
        await runExecFromPin(frame, node.id, 'then');
        return;
      }
      case 'fx.attachCaptions': {
        const rawLines = await readInput('lines', []);
        const lines = (Array.isArray(rawLines) ? rawLines : [rawLines])
          .map((item) => String(item ?? '').trim())
          .filter(Boolean);
        const startFrame = Math.max(0, Math.round(Number(await readInput('startFrame', 0)) || 0));
        const framesPerLine = Math.max(10, Math.round(Number(await readInput('framesPerLine', 75)) || 75));
        const fontSize = Math.max(16, Math.min(140, Math.round(Number(await readInput('fontSize', 42)) || 42)));
        const textColor = String((await readInput('textColor', '#f8fafc')) ?? '#f8fafc');

        let cursor = startFrame;
        if (lines.length > 0) {
          const capTrack = ensureTrack('字幕轨', 'video');
          for (const [idx, line] of lines.entries()) {
            const capSceneId = `bp-cap-${sanitizeId(doc.id)}-${idx + 1}`;
            upsertScene({
              id: capSceneId,
              name: `字幕 ${idx + 1}`,
              duration: framesPerLine,
              width: projectWidth,
              height: projectHeight,
              background: 'transparent',
              nodes: [
                newNode({
                  id: 'cap-pill',
                  type: 'rect',
                  name: '字幕底条',
                  x: Math.round(projectWidth * 0.12),
                  y: Math.round(projectHeight * 0.84),
                  width: Math.round(projectWidth * 0.76),
                  height: Math.round(fontSize * 1.9),
                  radius: 14,
                  fill: '#0b1020',
                  opacity: 0.76,
                }),
                newNode({
                  id: 'cap-text',
                  type: 'text',
                  name: '字幕文本',
                  text: line,
                  x: Math.round(projectWidth * 0.14),
                  y: Math.round(projectHeight * 0.84 + fontSize * 0.35),
                  width: Math.round(projectWidth * 0.72),
                  height: Math.round(fontSize * 1.4),
                  fontSize,
                  fontWeight: 600,
                  fill: textColor,
                  align: 'center',
                }),
              ],
            });
            capTrack.clips.push(
              clipSchema.parse({
                id: `bp-cap-clip-${sanitizeId(doc.id)}-${idx + 1}`,
                sceneId: capSceneId,
                start: cursor,
                duration: framesPerLine,
                fadeIn: 4,
                fadeOut: 4,
                name: line.slice(0, 24),
              }),
            );
            cursor += framesPerLine;
          }
          seqMutated = true;
        }
        frame.actionOutputs.set(node.id, { endFrame: cursor });
        await runExecFromPin(frame, node.id, 'then');
        return;
      }
      case 'timeline.placeAudio': {
        const assetId = String((await readInput('assetId', '')) ?? '').trim();
        const asset = candidate.project.assets.find((a) => a.id === assetId && a.type === 'audio');
        const trackName = String((await readInput('trackName', '配乐轨')) ?? '配乐轨').trim();
        const startFrame = Math.max(0, Math.round(Number(await readInput('startFrame', 0)) || 0));
        const rawDur = Math.max(0, Math.round(Number(await readInput('durationFrames', 0)) || 0));
        const volume = Math.max(0, Math.min(2, Number(await readInput('volume', 0.8)) ?? 0.8));
        const fadeIn = Math.max(0, Math.round(Number(await readInput('fadeIn', 15)) || 0));
        const fadeOut = Math.max(0, Math.round(Number(await readInput('fadeOut', 24)) || 0));
        let endFrame = startFrame + rawDur;

        if (asset) {
          const videoSpan = workingSeq.tracks
            .filter((t) => t.type === 'video')
            .flatMap((t) => t.clips)
            .reduce((m, c) => Math.max(m, c.start + c.duration), 120);
          const dur = rawDur > 0 ? rawDur : Math.max(30, videoSpan - startFrame);
          const audTrack = ensureTrack(trackName, 'audio');
          audTrack.clips.push(
            clipSchema.parse({
              id: `bp-aud-${sanitizeId(doc.id)}-${slotCounter++}`,
              assetId: asset.id,
              start: startFrame,
              duration: dur,
              volume,
              fadeIn,
              fadeOut,
              name: asset.name,
            }),
          );
          endFrame = startFrame + dur;
          seqMutated = true;
        }
        frame.actionOutputs.set(node.id, { endFrame });
        await runExecFromPin(frame, node.id, 'then');
        return;
      }
      case 'timeline.addMarker': {
        const frameAt = Math.max(0, Math.round(Number(await readInput('frame', 0)) || 0));
        const label = String((await readInput('label', '标记')) ?? '标记').trim() || '标记';
        const rawKind = String(await readInput('kind', 'chapter'));
        const kind: 'chapter' | 'beat' | 'marker' =
          rawKind === 'beat' || rawKind === 'marker' ? rawKind : 'chapter';
        workingSeq.markers.push({
          id: `bp-mkr-${workingSeq.markers.length + 1}`,
          frame: frameAt,
          label,
          kind,
        });
        seqMutated = true;
        await runExecFromPin(frame, node.id, 'then');
        return;
      }
      default: {
        const execOut = resolved.outputs.find((p) => p.type === 'exec');
        if (execOut) await runExecFromPin(frame, node.id, execOut.name);
      }
    }
  };

  const rootFrame: GraphFrame = {
    doc,
    graph: eventGraph,
    actionOutputs: new Map(),
    pureMemo: new Map(),
  };
  await runExecFromPin(rootFrame, entryNode.id, 'then');

  const maxClipEnd = workingSeq.tracks
    .flatMap((t) => t.clips)
    .reduce((m, c) => Math.max(m, c.start + c.duration), 0);
  workingSeq.duration = Math.max(30, maxClipEnd || workingSeq.duration);

  if (seqMutated) {
    pushOp({
      type: 'updateSequence',
      sequenceId: workingSeq.id,
      patch: {
        name: workingSeq.name,
        duration: workingSeq.duration,
        tracks: workingSeq.tracks,
        markers: workingSeq.markers,
      },
    });
  }

  const issues = await validateSnapshot(root, candidate);
  const fatal = issues.find((i) => i.severity === 'error');
  if (fatal) {
    throw new VmotionError(fatal.code, fatal.message, { file: fatal.file });
  }

  const totalPlacedClips = workingSeq.tracks.reduce((sum, t) => sum + t.clips.length, 0);
  return {
    operations,
    candidate,
    sequenceId: workingSeq.id,
    durationFrames: workingSeq.duration,
    placedClips: totalPlacedClips,
    createdScenes,
    transitionsCreated: transitionCounter - 1,
    pendingAiTasks,
  };
}
