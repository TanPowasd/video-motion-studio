import {
  newNode,
  sceneSchema,
  sequenceSchema,
  VmotionError,
  type Asset,
  type Clip,
  type Operation,
  type Scene,
  type Sequence,
  type Snapshot,
  type Track,
} from '../../core/model.js';
import {
  asBool,
  asNum,
  asStr,
  blueprintDocumentSchema,
  compileBlueprint,
  defaultPinValue,
  evaluatePureBuiltinNode,
  extractAssetId,
  initialBlueprintVariables,
  MAX_BLUEPRINT_STEPS,
  resolveBlueprintNodePins,
  type BlueprintDocument,
  type BlueprintGraph,
  type BlueprintNode,
  type BlueprintNodePreview,
} from '../../core/blueprint/index.js';
import { hash } from '../../platform/project-files.js';
import {
  computeBlueprintNodeCacheKey,
  lookupBlueprintCache,
  storeBlueprintCache,
} from './cache.js';
import { executeGenerativeOrHttpNode, readLocalProviders } from './providers.js';

export interface BlueprintNodeTrace {
  nodeId: string;
  nodeType: string;
  executions: number;
  cacheHits: number;
  cacheMisses: number;
  preview?: BlueprintNodePreview;
}

export interface RunFilmBlueprintOptions {
  instanceOverrides?: Record<string, unknown>;
  bypassCache?: boolean;
  targetSequenceId?: string;
}

export interface RunFilmBlueprintResult {
  operations: Operation[];
  updatedBlueprint: BlueprintDocument;
  sequenceId: string;
  durationFrames: number;
  durationSec: number;
  clipCount: number;
  createdScenes: string[];
  generatedAssets: string[];
  executedNodeIds: string[];
  cachedNodeIds: string[];
  traces: BlueprintNodeTrace[];
}

function resolveEffectiveBlueprint(
  snapshot: Snapshot,
  doc: BlueprintDocument,
): BlueprintDocument {
  if (!doc.parentBlueprint) return structuredClone(doc);
  const parentRaw = snapshot.files[doc.parentBlueprint];
  if (!parentRaw) return structuredClone(doc);
  try {
    const parent = blueprintDocumentSchema.parse(JSON.parse(parentRaw));
    const mergedVars = structuredClone(parent.variables);
    for (const childVar of doc.variables) {
      const idx = mergedVars.findIndex((v) => v.name === childVar.name);
      if (idx >= 0) mergedVars[idx] = structuredClone(childVar);
      else mergedVars.push(structuredClone(childVar));
    }
    return {
      ...structuredClone(parent),
      id: doc.id,
      name: doc.name,
      description: doc.description ?? parent.description,
      targetSequenceId: doc.targetSequenceId ?? parent.targetSequenceId,
      lockedAssetIds: [...new Set([...parent.lockedAssetIds, ...doc.lockedAssetIds])],
      variables: mergedVars,
      instanceValues: { ...parent.instanceValues, ...doc.instanceValues },
      graphs: doc.graphs.length > 0 && doc.graphs[0].nodes.length > 0 ? structuredClone(doc.graphs) : structuredClone(parent.graphs),
    };
  } catch {
    return structuredClone(doc);
  }
}

export async function runFilmBlueprint(
  root: string,
  snapshot: Snapshot,
  blueprintFile: string,
  options: RunFilmBlueprintOptions = {},
): Promise<RunFilmBlueprintResult> {
  const raw = snapshot.files[blueprintFile];
  if (!raw) {
    throw new VmotionError('BLUEPRINT_NOT_FOUND', `找不到蓝图文件: ${blueprintFile}`);
  }
  const parsedDoc = blueprintDocumentSchema.parse(JSON.parse(raw));
  if (parsedDoc.scope !== 'film') {
    throw new VmotionError(
      'BLUEPRINT_SCOPE',
      `蓝图 "${parsedDoc.name}" 的作用域为 "${parsedDoc.scope}"，仅全片蓝图 (film) 支持构建序列`,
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

  const effectiveDoc = resolveEffectiveBlueprint(snapshot, parsedDoc);
  const compiled = compileBlueprint(effectiveDoc, resolveExternal);
  const firstErr = compiled.diagnostics.find((d) => d.severity === 'error');
  if (firstErr) {
    throw new VmotionError('BLUEPRINT_COMPILE', firstErr.message, { file: blueprintFile });
  }

  const providersConfig = await readLocalProviders(root);
  const fps = snapshot.project.fps.num / snapshot.project.fps.den;
  const projectWidth = snapshot.project.width;
  const projectHeight = snapshot.project.height;

  const variables = initialBlueprintVariables(effectiveDoc, options.instanceOverrides);
  const updatedBlueprint = structuredClone(parsedDoc);
  if (options.instanceOverrides) {
    updatedBlueprint.instanceValues = {
      ...updatedBlueprint.instanceValues,
      ...options.instanceOverrides,
    };
  }

  // Mutable staging state for atomic Operations
  const existingAssetIds = new Set(snapshot.project.assets.map((a) => a.id));
  const existingSceneIds = new Set(snapshot.scenes.map((s) => s.id));
  const addedAssets = new Map<string, Asset>();
  const stagedScenes = new Map<string, { scene: Scene; isNew: boolean }>();

  let targetSeqId =
    options.targetSequenceId ??
    effectiveDoc.targetSequenceId ??
    snapshot.project.activeSequence;
  const baseSequence =
    snapshot.sequences.find((s) => s.id === targetSeqId) ?? snapshot.sequences[0];
  if (!baseSequence) {
    throw new VmotionError('MISSING_SEQUENCE', '工程中没有可用的时间线序列');
  }
  targetSeqId = baseSequence.id;

  let workingSeq: Sequence = structuredClone(baseSequence);
  let shotCursorSec = 0;
  let shotCounter = 0;
  let steps = 0;

  const traceMap = new Map<string, BlueprintNodeTrace>();
  const executedSet = new Set<string>();
  const cachedSet = new Set<string>();

  const recordTrace = (
    nodeId: string,
    nodeType: string,
    delta: { cacheHit?: boolean; cacheMiss?: boolean; preview?: BlueprintNodePreview },
  ) => {
    executedSet.add(nodeId);
    const cur = traceMap.get(nodeId) ?? {
      nodeId,
      nodeType,
      executions: 0,
      cacheHits: 0,
      cacheMisses: 0,
    };
    cur.executions++;
    if (delta.cacheHit) {
      cur.cacheHits++;
      cachedSet.add(nodeId);
    }
    if (delta.cacheMiss) cur.cacheMisses++;
    if (delta.preview) cur.preview = delta.preview;
    traceMap.set(nodeId, cur);

    for (const g of updatedBlueprint.graphs) {
      const targetNode = g.nodes.find((n) => n.id === nodeId);
      if (targetNode && delta.preview) {
        targetNode.preview = { ...delta.preview, cached: !!delta.cacheHit };
      }
    }
  };

  const ensureTrack = (id: string, name: string, type: 'video' | 'audio'): Track => {
    let found = workingSeq.tracks.find((t) => t.id === id);
    if (!found) {
      found = { id, name, type, muted: false, clips: [] };
      workingSeq.tracks.push(found);
    }
    return found;
  };

  const registerAssetIfNeeded = (asset: Asset | undefined) => {
    if (!asset) return;
    if (!existingAssetIds.has(asset.id) && !addedAssets.has(asset.id)) {
      addedAssets.set(asset.id, asset);
    }
  };

  const upsertBlueprintScene = (scene: Scene) => {
    stagedScenes.set(scene.id, { scene, isNew: !existingSceneIds.has(scene.id) });
  };

  const eventGraph =
    effectiveDoc.graphs.find((g) => g.kind === 'eventGraph') ?? effectiveDoc.graphs[0];
  const entryNode = eventGraph.nodes.find((n) => n.type === 'event.buildFilm')!;

  const executeGraphAsync = async (
    activeDoc: BlueprintDocument,
    graph: BlueprintGraph,
    startNode: BlueprintNode,
    startExecPin: string | null,
    tunnelInputs: Record<string, unknown>,
    callDepth: number,
  ): Promise<{ exitPin?: string; outputs: Record<string, unknown> }> => {
    if (callDepth > 16) {
      throw new VmotionError('BLUEPRINT_CALL_DEPTH', '蓝图宏调用层级超过 16 层上限');
    }
    const nodeMap = new Map(graph.nodes.map((n) => [n.id, n]));
    const pinMap = new Map(
      graph.nodes.map((n) => [
        n.id,
        resolveBlueprintNodePins(n, activeDoc, graph, resolveExternal),
      ]),
    );
    const incomingDataLink = new Map<string, { fromNodeId: string; fromPin: string }>();
    const outgoingExecLink = new Map<string, { toNodeId: string; toPin: string }>();

    for (const link of graph.links) {
      const fromPins = pinMap.get(link.fromNodeId);
      const outSpec = fromPins?.outputs.find((p) => p.name === link.fromPin);
      if (!outSpec) continue;
      if (outSpec.type === 'exec') {
        outgoingExecLink.set(`${link.fromNodeId}:${link.fromPin}`, {
          toNodeId: link.toNodeId,
          toPin: link.toPin,
        });
      } else {
        incomingDataLink.set(`${link.toNodeId}:${link.toPin}`, {
          fromNodeId: link.fromNodeId,
          fromPin: link.fromPin,
        });
      }
    }

    const nodeOutputs = new Map<string, Record<string, unknown>>();
    const pureEpoch = { value: 0 };
    const pureCache = new Map<string, { epoch: number; values: Record<string, unknown> }>();

    nodeOutputs.set(entryNode.id, {
      projectWidth,
      projectHeight,
      fps,
    });
    if (startNode.type === 'macro.entry') {
      nodeOutputs.set(startNode.id, { ...tunnelInputs });
    }

    const readInput = async (
      node: BlueprintNode,
      pinName: string,
      pureStack: Set<string>,
    ): Promise<unknown> => {
      const wire = incomingDataLink.get(`${node.id}:${pinName}`);
      if (wire) {
        const upstream = nodeMap.get(wire.fromNodeId);
        if (!upstream) return undefined;
        const upPins = pinMap.get(upstream.id);
        if (upPins?.headerTone === 'pure') {
          if (pureStack.has(upstream.id)) return undefined;
          const cached = pureCache.get(upstream.id);
          if (cached && cached.epoch === pureEpoch.value) {
            return cached.values[wire.fromPin];
          }
          pureStack.add(upstream.id);
          const evaluated = await evalPureNode(upstream, pureStack);
          pureStack.delete(upstream.id);
          pureCache.set(upstream.id, { epoch: pureEpoch.value, values: evaluated });
          return evaluated[wire.fromPin];
        }
        return nodeOutputs.get(upstream.id)?.[wire.fromPin];
      }
      if (Object.hasOwn(node.pinDefaults, pinName)) return node.pinDefaults[pinName];
      const spec = pinMap.get(node.id)?.inputs.find((p) => p.name === pinName);
      return spec?.defaultValue !== undefined
        ? spec.defaultValue
        : spec
          ? defaultPinValue(spec.type, spec.isArray)
          : undefined;
    };

    const gatherInputs = async (
      node: BlueprintNode,
      pureStack: Set<string>,
    ): Promise<Record<string, unknown>> => {
      const resolved = pinMap.get(node.id);
      const res: Record<string, unknown> = {};
      for (const pin of resolved?.inputs ?? []) {
        if (pin.type === 'exec') continue;
        res[pin.name] = await readInput(node, pin.name, pureStack);
      }
      return res;
    };

    const evalPureNode = async (
      node: BlueprintNode,
      pureStack: Set<string>,
    ): Promise<Record<string, unknown>> => {
      if (++steps > MAX_BLUEPRINT_STEPS) {
        throw new VmotionError(
          'BLUEPRINT_STEP_LIMIT',
          `蓝图 "${effectiveDoc.name}" 执行步数超过 ${MAX_BLUEPRINT_STEPS}`,
        );
      }
      if (node.type === 'var.get') {
        return { value: node.variableName ? variables.get(node.variableName) : undefined };
      }
      if (node.type === 'macro.call') {
        const callInputs = await gatherInputs(node, pureStack);
        const out = await invokeMacro(activeDoc, node, null, callInputs, callDepth + 1);
        return out.outputs;
      }
      const inputs = await gatherInputs(node, pureStack);
      return evaluatePureBuiltinNode(node.type, inputs, {
        frame: 0,
        seconds: 0,
        fps,
        width: projectWidth,
        height: projectHeight,
      });
    };

    let macroExitResult: { exitPin?: string; outputs: Record<string, unknown> } | undefined;

    const followExec = async (fromNodeId: string, outExecPin: string) => {
      const target = outgoingExecLink.get(`${fromNodeId}:${outExecPin}`);
      if (!target) return;
      const nextNode = nodeMap.get(target.toNodeId);
      if (nextNode) await runExecNode(nextNode, target.toPin);
    };

    const invokeMacro = async (
      callerDoc: BlueprintDocument,
      callNode: BlueprintNode,
      execPin: string | null,
      callInputs: Record<string, unknown>,
      nextDepth: number,
    ): Promise<{ exitPin?: string; outputs: Record<string, unknown> }> => {
      let targetDoc = callerDoc;
      let targetGraph: BlueprintGraph | undefined;
      if (callNode.macroGraphId) {
        targetGraph = callerDoc.graphs.find((g) => g.id === callNode.macroGraphId);
      } else if (callNode.macroSource) {
        const ext = resolveExternal(callNode.macroSource);
        if (ext) {
          targetDoc = ext;
          targetGraph = ext.graphs.find((g) => g.kind === 'macro') ?? ext.graphs[0];
        }
      }
      if (!targetGraph) return { outputs: {} };
      const macroEntry = targetGraph.nodes.find((n) => n.type === 'macro.entry');
      if (!macroEntry) return { outputs: {} };
      return executeGraphAsync(
        targetDoc,
        targetGraph,
        macroEntry,
        execPin ?? '__pure__',
        callInputs,
        nextDepth,
      );
    };

    const runExecNode = async (node: BlueprintNode, incomingExecPin: string) => {
      if (macroExitResult) return;
      if (++steps > MAX_BLUEPRINT_STEPS) {
        throw new VmotionError(
          'BLUEPRINT_STEP_LIMIT',
          `蓝图 "${effectiveDoc.name}" 执行步数超过 ${MAX_BLUEPRINT_STEPS}`,
        );
      }

      if (node.type === 'macro.exit') {
        const outValues = await gatherInputs(node, new Set());
        macroExitResult = { exitPin: incomingExecPin, outputs: outValues };
        return;
      }

      if (node.type === 'flow.sequence') {
        recordTrace(node.id, node.type, {});
        const pins = pinMap.get(node.id)?.outputs ?? [];
        for (const outPin of pins) {
          if (outPin.type === 'exec') await followExec(node.id, outPin.name);
        }
        return;
      }

      if (node.type === 'flow.branch') {
        recordTrace(node.id, node.type, {});
        const cond = asBool(await readInput(node, 'condition', new Set()), false);
        await followExec(node.id, cond ? 'true' : 'false');
        return;
      }

      if (node.type === 'flow.forEach') {
        recordTrace(node.id, node.type, {});
        const rawArr = await readInput(node, 'array', new Set());
        const arr = Array.isArray(rawArr) ? rawArr : [];
        for (let i = 0; i < arr.length; i++) {
          pureEpoch.value++;
          nodeOutputs.set(node.id, { element: arr[i], index: i });
          await followExec(node.id, 'loopBody');
          if (macroExitResult) return;
        }
        pureEpoch.value++;
        await followExec(node.id, 'completed');
        return;
      }

      if (node.type === 'flow.forLoop') {
        recordTrace(node.id, node.type, {});
        const first = Math.trunc(asNum(await readInput(node, 'firstIndex', new Set()), 0));
        const last = Math.trunc(asNum(await readInput(node, 'lastIndex', new Set()), 0));
        for (let i = first; i <= last; i++) {
          pureEpoch.value++;
          nodeOutputs.set(node.id, { index: i });
          await followExec(node.id, 'loopBody');
          if (macroExitResult) return;
        }
        pureEpoch.value++;
        await followExec(node.id, 'completed');
        return;
      }

      if (node.type === 'var.set') {
        recordTrace(node.id, node.type, {});
        const val = await readInput(node, 'value', new Set());
        if (node.variableName) {
          variables.set(node.variableName, val);
          pureEpoch.value++;
        }
        nodeOutputs.set(node.id, { value: val });
        await followExec(node.id, 'then');
        return;
      }

      if (node.type === 'macro.call') {
        recordTrace(node.id, node.type, {});
        const callInputs = await gatherInputs(node, new Set());
        const res = await invokeMacro(activeDoc, node, incomingExecPin, callInputs, callDepth + 1);
        nodeOutputs.set(node.id, res.outputs);
        if (res.exitPin) await followExec(node.id, res.exitPin);
        return;
      }

      const inputs = await gatherInputs(node, new Set());

      // Generative & HTTP Async Nodes with Automatic Content-Hash Caching
      if (node.type.startsWith('gen.') || node.type === 'net.httpJson') {
        const useCache =
          !options.bypassCache && (node.backend?.cachePolicy ?? 'content-hash') !== 'bypass';
        const backendSig = {
          mode: node.backend?.mode ?? 'auto',
          providerId: node.backend?.providerId ?? '',
          endpointPath: node.backend?.endpointPath ?? '',
          pinBindings: node.backend?.pinBindings ?? {},
        };
        const cacheKey = computeBlueprintNodeCacheKey(node.type, inputs, backendSig);

        if (useCache) {
          const hit = await lookupBlueprintCache(root, cacheKey);
          if (hit) {
            registerAssetIfNeeded(hit.asset);
            nodeOutputs.set(node.id, hit.outputs);
            recordTrace(node.id, node.type, { cacheHit: true, preview: hit.preview });
            await followExec(node.id, 'then');
            return;
          }
        }

        const executed = await executeGenerativeOrHttpNode(
          root,
          node.type,
          inputs,
          node.backend,
          providersConfig,
          { file: blueprintFile, nodeId: node.id },
        );
        registerAssetIfNeeded(executed.asset);
        nodeOutputs.set(node.id, executed.outputs);
        if (useCache) {
          await storeBlueprintCache(root, {
            key: cacheKey,
            nodeType: node.type,
            createdAt: new Date().toISOString(),
            outputs: executed.outputs,
            preview: executed.preview,
            asset: executed.asset,
          });
        }
        recordTrace(node.id, node.type, { cacheMiss: true, preview: executed.preview });
        await followExec(node.id, 'then');
        return;
      }

      // Film Assembly Nodes
      if (node.type === 'film.prepareSequence') {
        const seqName = asStr(inputs.sequenceName, workingSeq.name || '蓝图成片序列');
        const clearExisting = asBool(inputs.clearExisting, true);
        workingSeq.name = seqName;
        workingSeq.workflow = 'film';
        if (clearExisting) {
          workingSeq.tracks = [
            { id: 'bp-video-main', name: '主画面轨 (V1)', type: 'video', muted: false, clips: [] },
            { id: 'bp-video-overlay', name: '字幕与包装轨 (V2)', type: 'video', muted: false, clips: [] },
            { id: 'bp-audio-voice', name: '口播配音轨 (A1)', type: 'audio', muted: false, clips: [] },
            { id: 'bp-audio-bgm', name: '背景音乐轨 (A2)', type: 'audio', muted: false, clips: [] },
          ];
          shotCursorSec = 0;
          shotCounter = 0;
        }
        nodeOutputs.set(node.id, { sequenceId: workingSeq.id });
        recordTrace(node.id, node.type, {});
        await followExec(node.id, 'then');
        return;
      }

      if (node.type === 'film.spawnComponentScene') {
        const idx = ++shotCounter;
        const durationSec = Math.max(0.5, asNum(inputs.durationSec, 4));
        const durationFrames = Math.max(1, Math.round(durationSec * fps));
        const sceneName = asStr(inputs.sceneName, `蓝图镜头 ${String(idx).padStart(2, '0')}`);
        const compPath = asStr(inputs.componentPath, '').trim();
        const bgAssetId = extractAssetId(inputs.backgroundMedia);
        const compParams =
          inputs.params && typeof inputs.params === 'object' && !Array.isArray(inputs.params)
            ? (inputs.params as Record<string, unknown>)
            : {};
        const sceneId = `bp-scene-${hash(`${effectiveDoc.id}:${node.id}:${idx}`).slice(0, 10)}`;

        const nodes = [];
        if (bgAssetId) {
          nodes.push(
            newNode({
              id: `${sceneId}-bg`,
              name: '背景画面',
              type: 'image',
              assetId: bgAssetId,
              width: projectWidth,
              height: projectHeight,
              fit: 'cover',
            }),
          );
        }
        if (compPath) {
          nodes.push(
            newNode({
              id: `${sceneId}-comp`,
              name: '动态组件层',
              type: 'component',
              component: compPath,
              width: projectWidth,
              height: projectHeight,
              params: compParams,
            }),
          );
        }

        const scene = sceneSchema.parse({
          id: sceneId,
          name: sceneName,
          duration: durationFrames,
          background: '#0b1020',
          nodes,
        });
        upsertBlueprintScene(scene);
        nodeOutputs.set(node.id, { scene: sceneId, durationSec });
        recordTrace(node.id, node.type, {
          preview: { mediaType: 'text', summary: `${sceneName} (${durationSec.toFixed(1)}s)` },
        });
        await followExec(node.id, 'then');
        return;
      }

      if (node.type === 'film.appendShot') {
        const idx = ++shotCounter;
        const voiceVal = inputs.voiceAudio;
        const voiceAssetId = extractAssetId(voiceVal);
        const voiceDurSec =
          voiceVal && typeof voiceVal === 'object' && typeof (voiceVal as any).durationSec === 'number'
            ? Number((voiceVal as any).durationSec)
            : undefined;
        const fallbackSec = Math.max(0.5, asNum(inputs.durationSec, 4));
        const paddingSec = Math.max(0, asNum(inputs.paddingSec, 0.15));
        const shotSec = (voiceDurSec ?? fallbackSec) + (voiceDurSec ? paddingSec : 0);

        const startSec = shotCursorSec;
        const endSec = startSec + shotSec;
        const startFrame = Math.max(0, Math.round(startSec * fps));
        const endFrame = Math.max(startFrame + 1, Math.round(endSec * fps));
        const clipFrames = endFrame - startFrame;
        shotCursorSec = endSec;

        const transitionType = asStr(inputs.transitionType, 'fade');
        const transitionFrames =
          transitionType === 'none'
            ? 0
            : Math.min(Math.floor(clipFrames / 3), Math.max(0, Math.trunc(asNum(inputs.transitionFrames, 8))));

        const v1 = ensureTrack('bp-video-main', '主画面轨 (V1)', 'video');
        const visualStr = extractAssetId(inputs.visual) || asStr(inputs.visual, '').trim();
        const isKnownScene =
          existingSceneIds.has(visualStr) || stagedScenes.has(visualStr);

        let visualClip: Clip;
        if (isKnownScene) {
          visualClip = {
            id: `bp-clip-v-${idx}`,
            name: `镜头 ${String(idx).padStart(2, '0')}`,
            sceneId: visualStr,
            start: startFrame,
            duration: clipFrames,
            sourceIn: 0,
            speed: 1,
            volume: 1,
            fadeIn: idx > 1 ? transitionFrames : 0,
            fadeOut: transitionFrames,
          };
        } else if (visualStr) {
          visualClip = {
            id: `bp-clip-v-${idx}`,
            name: `镜头 ${String(idx).padStart(2, '0')}`,
            assetId: visualStr,
            start: startFrame,
            duration: clipFrames,
            sourceIn: 0,
            speed: 1,
            volume: 1,
            fadeIn: idx > 1 ? transitionFrames : 0,
            fadeOut: transitionFrames,
          };
        } else {
          // Fallback solid card scene if neither asset nor scene was wired
          const fallbackSceneId = `bp-shot-card-${idx}`;
          upsertBlueprintScene(
            sceneSchema.parse({
              id: fallbackSceneId,
              name: `默认镜头 ${idx}`,
              duration: clipFrames,
              background: '#111827',
              nodes: [],
            }),
          );
          visualClip = {
            id: `bp-clip-v-${idx}`,
            name: `镜头 ${String(idx).padStart(2, '0')}`,
            sceneId: fallbackSceneId,
            start: startFrame,
            duration: clipFrames,
            sourceIn: 0,
            speed: 1,
            volume: 1,
            fadeIn: 0,
            fadeOut: 0,
          };
        }
        v1.clips.push(visualClip);

        if (voiceAssetId) {
          const a1 = ensureTrack('bp-audio-voice', '口播配音轨 (A1)', 'audio');
          const voiceFrames = voiceDurSec
            ? Math.max(1, Math.min(clipFrames, Math.round(voiceDurSec * fps)))
            : clipFrames;
          a1.clips.push({
            id: `bp-clip-a-${idx}`,
            name: `配音 ${String(idx).padStart(2, '0')}`,
            assetId: voiceAssetId,
            start: startFrame,
            duration: voiceFrames,
            sourceIn: 0,
            speed: 1,
            volume: 1,
            fadeIn: 2,
            fadeOut: 3,
          });
        }

        const subtitleText = asStr(inputs.subtitleText, '').trim();
        if (subtitleText) {
          const subSceneId = `bp-sub-${hash(`${effectiveDoc.id}:${idx}`).slice(0, 10)}`;
          const subScene = sceneSchema.parse({
            id: subSceneId,
            name: `字幕 ${String(idx).padStart(2, '0')}`,
            duration: clipFrames,
            background: 'rgba(0,0,0,0)',
            nodes: [
              newNode({
                id: `${subSceneId}-bar`,
                name: '字幕底条',
                type: 'rect',
                x: Math.round(projectWidth * 0.12),
                y: Math.round(projectHeight * 0.85),
                width: Math.round(projectWidth * 0.76),
                height: Math.round(projectHeight * 0.085),
                fill: '#090d16',
                opacity: 0.78,
                radius: 16,
              }),
              newNode({
                id: `${subSceneId}-txt`,
                name: '字幕文本',
                type: 'text',
                text: subtitleText,
                x: Math.round(projectWidth * 0.14),
                y: Math.round(projectHeight * 0.868),
                width: Math.round(projectWidth * 0.72),
                height: Math.round(projectHeight * 0.065),
                fontSize: Math.max(24, Math.round(projectHeight * 0.036)),
                fontWeight: 600,
                fill: '#f8fafc',
                align: 'center',
              }),
            ],
          });
          upsertBlueprintScene(subScene);
          const v2 = ensureTrack('bp-video-overlay', '字幕与包装轨 (V2)', 'video');
          v2.clips.push({
            id: `bp-clip-sub-${idx}`,
            name: subtitleText.slice(0, 24),
            sceneId: subSceneId,
            start: startFrame,
            duration: clipFrames,
            sourceIn: 0,
            speed: 1,
            volume: 1,
            fadeIn: 3,
            fadeOut: 3,
          });
        }

        nodeOutputs.set(node.id, {
          clip: { clipId: visualClip.id, trackId: v1.id, start: startFrame, duration: clipFrames },
          startSec,
          endSec,
        });
        recordTrace(node.id, node.type, {});
        await followExec(node.id, 'then');
        return;
      }

      if (node.type === 'film.addOverlay') {
        const visualStr = extractAssetId(inputs.visual) || asStr(inputs.visual, '').trim();
        if (visualStr) {
          const trackName = asStr(inputs.trackName, '包装叠加轨');
          const trackId = `bp-ov-${hash(trackName).slice(0, 8)}`;
          const ovTrack = ensureTrack(trackId, trackName, 'video');
          const startFrame = Math.max(0, Math.round(asNum(inputs.startSec, 0) * fps));
          const durFrames = Math.max(1, Math.round(Math.max(0.2, asNum(inputs.durationSec, 4)) * fps));
          const isScene = existingSceneIds.has(visualStr) || stagedScenes.has(visualStr);
          const clip: Clip = {
            id: `bp-ov-clip-${ovTrack.clips.length + 1}`,
            ...(isScene ? { sceneId: visualStr } : { assetId: visualStr }),
            start: startFrame,
            duration: durFrames,
            sourceIn: 0,
            speed: 1,
            volume: 1,
            fadeIn: 4,
            fadeOut: 4,
          };
          ovTrack.clips.push(clip);
          nodeOutputs.set(node.id, {
            clip: { clipId: clip.id, trackId: ovTrack.id, start: startFrame, duration: durFrames },
          });
        }
        recordTrace(node.id, node.type, {});
        await followExec(node.id, 'then');
        return;
      }

      if (node.type === 'film.setSoundBed') {
        const bgmId = extractAssetId(inputs.audio);
        if (bgmId) {
          const totalFrames = Math.max(
            30,
            Math.round(shotCursorSec * fps) || workingSeq.duration,
          );
          const fadeOutFrames = Math.max(0, Math.round(asNum(inputs.fadeOutSec, 1.2) * fps));
          const a2 = ensureTrack('bp-audio-bgm', '背景音乐轨 (A2)', 'audio');
          a2.clips = [
            {
              id: 'bp-clip-bgm-1',
              name: 'BGM 配乐床',
              assetId: bgmId,
              start: 0,
              duration: totalFrames,
              sourceIn: 0,
              speed: 1,
              volume: Math.max(0, Math.min(2, asNum(inputs.volume, 0.22))),
              fadeIn: Math.min(15, Math.floor(totalFrames / 4)),
              fadeOut: Math.min(fadeOutFrames, Math.floor(totalFrames / 2)),
            },
          ];
        }
        recordTrace(node.id, node.type, {});
        await followExec(node.id, 'then');
        return;
      }

      recordTrace(node.id, node.type, {});
      await followExec(node.id, 'then');
    };

    if (startExecPin === '__pure__') {
      const exitNode = graph.nodes.find((n) => n.type === 'macro.exit');
      if (!exitNode) return { outputs: {} };
      return { outputs: await gatherInputs(exitNode, new Set()) };
    }

    if (startExecPin) {
      await followExec(startNode.id, startExecPin);
    }

    return macroExitResult ?? { outputs: {} };
  };

  await executeGraphAsync(effectiveDoc, eventGraph, entryNode, 'then', {}, 0);

  // Finalize sequence duration & drop unused empty tracks if at least 1 clip exists
  const maxClipEnd = workingSeq.tracks.reduce(
    (m, t) => Math.max(m, ...t.clips.map((c) => c.start + c.duration)),
    0,
  );
  workingSeq.duration = Math.max(30, maxClipEnd || workingSeq.duration);
  workingSeq = sequenceSchema.parse(workingSeq);

  const operations: Operation[] = [];
  for (const asset of addedAssets.values()) {
    operations.push({ type: 'addAsset', asset });
  }
  for (const { scene, isNew } of stagedScenes.values()) {
    if (isNew) operations.push({ type: 'addScene', scene });
    else operations.push({ type: 'updateScene', sceneId: scene.id, patch: scene });
  }
  operations.push({
    type: 'updateSequence',
    sequenceId: workingSeq.id,
    patch: workingSeq,
  });
  operations.push({
    type: 'writeSource',
    path: blueprintFile,
    content: JSON.stringify(updatedBlueprint, null, 2) + '\n',
  });

  const clipCount = workingSeq.tracks.reduce((s, t) => s + t.clips.length, 0);

  return {
    operations,
    updatedBlueprint,
    sequenceId: workingSeq.id,
    durationFrames: workingSeq.duration,
    durationSec: Math.round((workingSeq.duration / fps) * 100) / 100,
    clipCount,
    createdScenes: [...stagedScenes.keys()],
    generatedAssets: [...addedAssets.keys()],
    executedNodeIds: [...executedSet],
    cachedNodeIds: [...cachedSet],
    traces: [...traceMap.values()],
  };
}
