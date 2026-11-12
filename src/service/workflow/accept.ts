import { createHash } from 'node:crypto';
import { copyFile, mkdir, readFile } from 'node:fs/promises';
import path from 'node:path';
import { z } from 'zod';
import {
  assetSchema,
  newNode,
  nodeSchema,
  VmotionError,
  type Asset,
  type Operation,
  type Snapshot,
} from '../../core/model.js';
import type { FileEdit } from '../../core/file-edits.js';
import {
  flowIdSchema,
  flowNodeIdSchema,
  flowNodeSchema,
} from '../../core/flow-schema.js';
import {
  compileFlow,
  isVirtualFlowSceneFile,
  resolveFlowBundle,
  visualExpectationHash,
  voiceExpectationHash,
} from '../../core/flow-compiler.js';
import { writeNodeToBundleFiles } from '../../core/flow-edit.js';
import {
  workflowModalitySchema,
  type WorkflowModality,
} from '../../core/workflow-schema.js';
import { applyOperations } from '../operations.js';
import { hash, safePath, validateSnapshot } from '../project.js';
import { builtinCandidate } from '../agent-plans.js';
import { GEN_TAKES_REL_DIR } from './providers.js';
import {
  parseMp4DurationSeconds,
  parsePngDimensions,
  parseWavDurationSeconds,
  synthesizeProportionalCues,
} from './media-parsers.js';
import { isPipelineGenNode } from './pipeline-gen.js';
import { scanStagedTakes, type StagedTakeRecord } from './execute.js';

export const workflowAcceptSchema = z
  .object({
    takeId: z.string().min(1).max(120).optional(),
    sourceFile: z.string().min(1).max(400).optional(),
    modality: workflowModalitySchema.optional(),
    assetId: flowIdSchema.optional(),
    flowPath: z.string().min(1).max(300).optional(),
    sequenceId: z.string().min(1).max(200).optional(),
    nodeId: flowNodeIdSchema.optional(),
    itemId: flowNodeIdSchema.optional(),
    slot: z.enum(['visual', 'voice']).optional(),
    fitPolicy: z.enum(['trim', 'fit-speed', 'extend-shot', 'freeze-frame']).optional(),
    durationSeconds: z.number().finite().positive().optional(),
    cues: z
      .array(
        z.object({
          text: z.string().min(1).max(500),
          start: z.number().finite().nonnegative(),
          end: z.number().finite().positive(),
        }),
      )
      .max(500)
      .optional(),
    sceneId: z.string().min(1).max(200).optional(),
    layerId: z.string().min(1).max(120).optional(),
    layerName: z.string().min(1).max(200).optional(),
    inline: z.boolean().default(false),
  })
  .strict();

export async function workflowAccept(root: string, snapshot: Snapshot, raw: unknown) {
  const req = workflowAcceptSchema.parse(raw ?? {});

  let take: StagedTakeRecord | undefined;
  if (req.takeId) {
    const all = await scanStagedTakes(root);
    take = all.find((t) => t.takeId === req.takeId);
    if (!take) {
      throw new VmotionError(
        'WORKFLOW_TAKE_NOT_FOUND',
        `Staged take "${req.takeId}" not found in ${GEN_TAKES_REL_DIR}`,
        { takeId: req.takeId },
      );
    }
  } else if (!req.sourceFile) {
    throw new VmotionError(
      'WORKFLOW_ACCEPT_SOURCE',
      'workflow_accept requires either takeId (from workflow_run) or sourceFile',
    );
  }

  const srcRel = take ? take.file : req.sourceFile!;
  const srcFull = safePath(root, srcRel);
  const srcBytes = new Uint8Array(await readFile(srcFull));
  const sha256 = take?.sha256 ?? createHash('sha256').update(srcBytes).digest('hex');
  const ext = (take?.ext ?? path.extname(srcFull).slice(1) ?? 'png').toLowerCase();

  const modality: WorkflowModality =
    req.modality ??
    take?.modality ??
    (/^(wav|mp3|ogg|flac|m4a)$/.test(ext)
      ? 'tts'
      : /^(mp4|webm|mov|mkv)$/.test(ext)
        ? 'video'
        : 'image');

  const assetType: Asset['type'] =
    modality === 'tts' ? 'audio' : modality === 'video' ? 'video' : 'image';

  const cleanSuffix = (take?.takeId ?? sha256.slice(0, 12)).replace(/[^a-zA-Z0-9_-]/g, '_');
  const assetId = req.assetId ?? `gen_${cleanSuffix}`;
  const destRel = `assets/gen/${assetId}.${ext}`;
  const destFull = safePath(root, destRel);
  await mkdir(path.dirname(destFull), { recursive: true });
  await copyFile(srcFull, destFull);

  const wavInfo = ext === 'wav' ? parseWavDurationSeconds(srcBytes) : {};
  const mp4Info = ext === 'mp4' || ext === 'mov' ? parseMp4DurationSeconds(srcBytes) : {};
  const pngInfo = ext === 'png' ? parsePngDimensions(srcBytes) : {};
  const measuredDuration =
    req.durationSeconds ??
    take?.durationSeconds ??
    wavInfo.durationSeconds ??
    mp4Info.durationSeconds;

  const assetMetadata: Record<string, unknown> = {
    ...(measuredDuration !== undefined ? { duration: measuredDuration } : {}),
    ...(take?.width ?? pngInfo.width
      ? { width: take?.width ?? pngInfo.width, height: take?.height ?? pngInfo.height }
      : {}),
    ...(take?.sampleRate ?? wavInfo.sampleRate
      ? { sampleRate: take?.sampleRate ?? wavInfo.sampleRate }
      : {}),
    generativeProvenance: {
      ...(take
        ? {
            takeId: take.takeId,
            workflowId: take.workflowId,
            ...(take.workflowPath ? { workflowPath: take.workflowPath } : {}),
            provider: take.provider,
            ...(take.seed !== undefined ? { seed: take.seed } : {}),
            params: take.params,
          }
        : { provider: 'external', sourceFile: srcRel }),
      modality,
      acceptedAt: new Date().toISOString(),
    },
  };

  const newAsset = assetSchema.parse({
    id: assetId,
    name: `${modality.toUpperCase()} · ${req.nodeId ?? req.sceneId ?? assetId}`,
    path: destRel,
    type: assetType,
    managed: true,
    fingerprint: sha256,
    metadata: assetMetadata,
  });

  const operations: Operation[] = [];
  const existingAssetIdx = snapshot.project.assets.findIndex((a) => a.id === assetId);
  if (existingAssetIdx >= 0) {
    const nextAssets = structuredClone(snapshot.project.assets);
    nextAssets[existingAssetIdx] = newAsset;
    operations.push({ type: 'updateProject', patch: { assets: nextAssets } });
  } else {
    operations.push({ type: 'addAsset', asset: newAsset });
  }

  // Target 1: Flow Node Capsule (`flowPath` / `sequenceId` + `nodeId`), unless caller explicitly passed `sceneId`
  const explicitSceneTarget = Boolean(req.sceneId && !req.nodeId);
  const targetNodeId = explicitSceneTarget ? undefined : (req.nodeId ?? take?.nodeId);
  let targetFlowPath = explicitSceneTarget ? undefined : (req.flowPath ?? take?.flowPath);
  if (!targetFlowPath && req.sequenceId) {
    targetFlowPath = snapshot.sequences.find((s) => s.id === req.sequenceId)?.flowSource;
  }
  if (!targetFlowPath && targetNodeId) {
    targetFlowPath = snapshot.sequences.find(
      (s) => s.id === snapshot.project.activeSequence,
    )?.flowSource;
  }

  const targetSceneId = req.sceneId ?? (!targetNodeId ? take?.sceneId : undefined);
  const requestedItemId = req.itemId ?? take?.itemId;
  let acceptedItemId: string | undefined;
  let targetSummary = '';

  if (targetFlowPath && targetNodeId) {
    const baseScenes = snapshot.scenes.filter(
      (_, i) => !isVirtualFlowSceneFile(snapshot.project.scenes[i]),
    );
    const bundle = resolveFlowBundle(snapshot.files, targetFlowPath, snapshot.project, baseScenes);
    const entry = bundle.entries.get(targetNodeId);
    if (!entry) {
      throw new VmotionError(
        'FLOW_MISSING_NODE',
        `Flow node "${targetNodeId}" not found in "${targetFlowPath}"`,
      );
    }

    const updatedNode = structuredClone(entry.rawNode);

    if (isPipelineGenNode(updatedNode)) {
      if (updatedNode.type === 'gen-tts' && modality !== 'tts') {
        throw new VmotionError(
          'FLOW_NODE_KIND',
          `Cannot bake "${modality}" media onto TTS node "${targetNodeId}"`,
        );
      }
      if (updatedNode.type !== 'gen-tts' && modality === 'tts') {
        throw new VmotionError(
          'FLOW_NODE_KIND',
          `Cannot bake TTS audio onto visual node "${targetNodeId}"`,
        );
      }

      const nextProjectAssets =
        existingAssetIdx >= 0
          ? snapshot.project.assets.map((a, idx) => (idx === existingAssetIdx ? newAsset : a))
          : [...snapshot.project.assets, newAsset];
      const nextProject = { ...snapshot.project, assets: nextProjectAssets };

      const preCompiled = compileFlow(bundle, {
        project: nextProject,
        scenes: baseScenes,
        files: snapshot.files,
      });
      const preReport = preCompiled.bakeReports?.[targetNodeId];
      const resolvedKey =
        requestedItemId ??
        preReport?.items.find((it) => !it.isBaked)?.itemId ??
        preReport?.items[0]?.itemId ??
        'default';
      const targetReportItem = preReport?.items.find((it) => it.itemId === resolvedKey);

      let cues = req.cues ?? take?.cues;
      if (
        updatedNode.type === 'gen-tts' &&
        (!cues || cues.length === 0) &&
        measuredDuration !== undefined &&
        targetReportItem?.voiceText
      ) {
        cues = synthesizeProportionalCues(targetReportItem.voiceText, measuredDuration);
      }

      const effWidth = take?.width ?? pngInfo.width;
      const effHeight = take?.height ?? pngInfo.height;
      updatedNode.bakedItems = {
        ...updatedNode.bakedItems,
        [resolvedKey]: {
          assetId,
          ...(targetReportItem?.expectedHash ? { itemHash: targetReportItem.expectedHash } : {}),
          ...(take?.seed !== undefined ? { seed: take.seed } : {}),
          ...(effWidth && effHeight ? { width: effWidth, height: effHeight } : {}),
          ...(measuredDuration !== undefined ? { durationSeconds: measuredDuration } : {}),
          ...(cues?.length ? { cues } : {}),
        },
      };
      if (take?.workflowPath && !updatedNode.engine.workflow) {
        updatedNode.engine = { ...updatedNode.engine, workflow: take.workflowPath };
      }

      let parsedDraft = flowNodeSchema.parse(updatedNode);
      let { files: nextFiles } = writeNodeToBundleFiles(
        snapshot.files,
        bundle.flowPath,
        parsedDraft,
      );

      // Re-evaluate exact expectedHash after engine/workflow updates so itemHash matches 100%
      const postBundle = resolveFlowBundle(nextFiles, targetFlowPath, nextProject, baseScenes);
      const postCompiled = compileFlow(postBundle, {
        project: nextProject,
        scenes: baseScenes,
        files: nextFiles,
      });
      const exactHash = postCompiled.bakeReports?.[targetNodeId]?.items.find(
        (it) => it.itemId === resolvedKey,
      )?.expectedHash;
      if (
        exactHash &&
        isPipelineGenNode(parsedDraft) &&
        parsedDraft.bakedItems[resolvedKey] &&
        parsedDraft.bakedItems[resolvedKey].itemHash !== exactHash
      ) {
        parsedDraft.bakedItems[resolvedKey].itemHash = exactHash;
        nextFiles = writeNodeToBundleFiles(snapshot.files, bundle.flowPath, parsedDraft).files;
      }

      const edits: FileEdit[] = [];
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
      if (edits.length > 0) operations.push({ type: 'editFiles', edits });
      acceptedItemId = resolvedKey;
      targetSummary = `flow:${targetFlowPath}#${targetNodeId}[${resolvedKey}]`;
    } else {
      const slot = req.slot ?? (modality === 'tts' ? 'voice' : 'visual');
      if (slot === 'voice') {
      if (updatedNode.type !== 'shot') {
        throw new VmotionError(
          'FLOW_NODE_KIND',
          `Cannot bake TTS voice onto "${updatedNode.type}" node "${targetNodeId}"`,
        );
      }
      const cues = req.cues ?? take?.cues;
      const existingVoice = updatedNode.voice;
      const text =
        existingVoice?.kind === 'tts' ? existingVoice.text : (updatedNode.intent ?? assetId);
      updatedNode.voice = {
        kind: 'tts',
        text,
        provider:
          take?.provider === 'comfyui'
            ? 'comfyui'
            : take?.provider === 'agent-inbox'
              ? 'agent-inbox'
              : 'http-local',
        ...(take?.workflowPath
          ? { workflow: take.workflowPath }
          : existingVoice?.kind === 'tts' && existingVoice.workflow
            ? { workflow: existingVoice.workflow }
            : {}),
        ...(existingVoice?.kind === 'tts' && existingVoice.voiceRefAssetId
          ? { voiceRefAssetId: existingVoice.voiceRefAssetId }
          : {}),
        ...(existingVoice?.kind === 'tts' && existingVoice.voicePreset
          ? { voicePreset: existingVoice.voicePreset }
          : {}),
        speed: existingVoice?.kind === 'tts' ? existingVoice.speed : 1,
        volume: existingVoice?.kind === 'tts' ? existingVoice.volume : 1,
        bakedAssetId: assetId,
        ...(cues?.length ? { cues } : {}),
      };
      // Compute exact voiceExpectationHash so unbaked.voice turns false!
      const parsedDraft = flowNodeSchema.parse(updatedNode);
      if (parsedDraft.type === 'shot' && parsedDraft.voice?.kind === 'tts') {
        parsedDraft.voice.bakedHash = voiceExpectationHash(parsedDraft);
      }
      const { files: nextFiles } = writeNodeToBundleFiles(
        snapshot.files,
        bundle.flowPath,
        parsedDraft,
      );
      const edits: FileEdit[] = [];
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
      if (edits.length > 0) operations.push({ type: 'editFiles', edits });
      targetSummary = `flow:${targetFlowPath}#${targetNodeId}.voice`;
    } else {
      if (updatedNode.type !== 'shot' && updatedNode.type !== 'broll-overlay') {
        throw new VmotionError(
          'FLOW_NODE_KIND',
          `Cannot bake visual onto "${updatedNode.type}" node "${targetNodeId}"`,
        );
      }
      const existingVis = updatedNode.visual;
      const wfRel =
        take?.workflowPath ??
        (existingVis.kind === 'workflow'
          ? existingVis.workflow
          : `components/workflows/${take?.workflowId ?? 'imported'}.workflow.json`);
      const fitPolicy =
        req.fitPolicy ?? (existingVis.kind === 'workflow' ? existingVis.fitPolicy : 'trim');

      updatedNode.visual = {
        kind: 'workflow',
        workflow: wfRel,
        modality: modality === 'video' ? 'video' : 'image',
        params: existingVis.kind === 'workflow' ? existingVis.params : (take?.params ?? {}),
        bakedAssetId: assetId,
        fitPolicy: fitPolicy === 'freeze-frame' ? 'trim' : fitPolicy,
        ...(existingVis.kind === 'workflow' && existingVis.fallbackSceneId
          ? { fallbackSceneId: existingVis.fallbackSceneId }
          : {}),
        fallbackColor: existingVis.kind === 'workflow' ? existingVis.fallbackColor : '#1a2234',
      };
      const parsedDraft = flowNodeSchema.parse(updatedNode);
      if (
        (parsedDraft.type === 'shot' || parsedDraft.type === 'broll-overlay') &&
        parsedDraft.visual.kind === 'workflow'
      ) {
        parsedDraft.visual.bakedHash = visualExpectationHash(parsedDraft, snapshot.files);
      }
      const { files: nextFiles } = writeNodeToBundleFiles(
        snapshot.files,
        bundle.flowPath,
        parsedDraft,
      );
      const edits: FileEdit[] = [];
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
      if (edits.length > 0) operations.push({ type: 'editFiles', edits });
      targetSummary = `flow:${targetFlowPath}#${targetNodeId}.visual`;
      }
    }
  } else if (targetSceneId) {
    // Target 2: Traditional Scene or Still Artboard Layer
    const scene = snapshot.scenes.find((s) => s.id === targetSceneId);
    if (!scene) {
      throw new VmotionError('NOT_FOUND', `Scene "${targetSceneId}" not found`);
    }
    const layerType = modality === 'video' ? 'video' : 'image';
    if (req.layerId && scene.nodes.some((n) => n.id === req.layerId)) {
      operations.push({
        type: 'updateNode',
        sceneId: targetSceneId,
        nodeId: req.layerId,
        patch: {
          type: layerType,
          assetId,
          fit: 'cover',
        },
      });
      targetSummary = `scene:${targetSceneId}#${req.layerId}`;
    } else {
      const lid = req.layerId ?? `layer_${assetId}`;
      operations.push({
        type: 'addNode',
        sceneId: targetSceneId,
        node: nodeSchema.parse(
          newNode({
            id: lid,
            type: layerType,
            name: req.layerName ?? newAsset.name,
            x: 0,
            y: 0,
            width: snapshot.project.width,
            height: snapshot.project.height,
            assetId,
            fit: 'cover',
          }),
        ),
      });
      targetSummary = `scene:${targetSceneId}#${lid}`;
    }
  } else {
    targetSummary = `asset:${assetId}`;
  }

  const candidateSnapshot = applyOperations(root, snapshot, operations);
  const diagnostics = await validateSnapshot(root, candidateSnapshot);
  const errors = diagnostics.filter((d) => d.severity === 'error');
  if (errors.length > 0) {
    throw new VmotionError(
      'VALIDATION_FAILED',
      `Workflow accept candidate failed validation: ${errors.map((d) => `${d.code}: ${d.message}`).join('; ')}`,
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
      accepted: true,
      summary: `Accept ${modality} take -> ${targetSummary} (${assetId})`,
      modality,
      assetId,
      assetPath: destRel,
      ...(acceptedItemId ? { itemId: acceptedItemId } : {}),
      ...(measuredDuration !== undefined ? { durationSeconds: measuredDuration } : {}),
      target: targetSummary,
    },
  );
}
