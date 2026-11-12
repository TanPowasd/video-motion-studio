import { createHash, randomUUID } from 'node:crypto';
import { mkdir, readFile } from 'node:fs/promises';
import path from 'node:path';
import { z } from 'zod';
import { VmotionError, type Snapshot } from '../../core/model.js';
import { flowNodeIdSchema, type FlowCue } from '../../core/flow-schema.js';
import {
  compileFlow,
  isVirtualFlowSceneFile,
  resolveFlowBundle,
} from '../../core/flow-compiler.js';
import {
  alignLatentFrames4n1,
  generativeWorkflowSchema,
  isWorkflowLink,
  workflowInputValueSchema,
  type GenerativeWorkflow,
  type WorkflowInputValue,
  type WorkflowModality,
} from '../../core/workflow-schema.js';
import {
  compileWorkflowToComfyApi,
  type BridgeRuntimeValues,
} from '../../core/workflow-convert.js';
import type { InboxContext } from '../../core/inbox-model.js';
import { InboxStore } from '../inbox.js';
import { atomicWrite, json, safePath } from '../project.js';
import type { RenderPreviewHost } from '../host-types.js';
import {
  GEN_TAKES_REL_DIR,
  readLocalProvidersConfig,
  sanitizeUrlForDisplay,
} from './providers.js';
import {
  parseMp4DurationSeconds,
  parsePngDimensions,
  parseWavDurationSeconds,
  synthesizeProportionalCues,
} from './media-parsers.js';
import {
  buildComfyInpaintRgbaPng,
  renderSceneOrNodeFramePng,
  uploadToComfyUi,
} from './bridges.js';
import {
  hydrateComfyRecipeForJob,
  isPipelineGenNode,
  resolvePipelineGenJobs,
  sanitizeScopePart,
  scanStagedTakes,
  summarizeTake,
  type ResolvedPipelineItemJob,
  type StagedTakeRecord,
} from './pipeline-gen.js';

export { scanStagedTakes, type StagedTakeRecord };

interface ActiveWorkflowRun {
  runId: string;
  root: string;
  provider: 'comfyui' | 'http-local' | 'agent-inbox';
  workflowId: string;
  scope: string;
  status: 'running' | 'completed' | 'failed' | 'cancelled';
  currentNode?: string;
  step?: number;
  maxSteps?: number;
  startedAt: string;
  abort: AbortController;
  comfyBaseUrl?: string;
}

const activeRuns = new Map<string, ActiveWorkflowRun>();

export const workflowRunSchema = z
  .object({
    workflowPath: z.string().min(1).max(300).optional(),
    workflow: generativeWorkflowSchema.optional(),
    flowPath: z.string().min(1).max(300).optional(),
    sequenceId: z.string().min(1).max(200).optional(),
    nodeId: flowNodeIdSchema.optional(),
    itemId: flowNodeIdSchema.optional(),
    allUnbaked: z.boolean().default(false),
    sceneId: z.string().min(1).max(200).optional(),
    inboxRequestId: z.string().min(1).max(200).optional(),
    params: z.record(workflowInputValueSchema).default({}),
    seed: z.number().int().nonnegative().optional(),
    takes: z.number().int().min(1).max(4).default(1),
  })
  .strict();

function resolveFlowContextForRun(
  snapshot: Snapshot,
  flowPathArg?: string,
  sequenceIdArg?: string,
  nodeIdArg?: string,
) {
  let flowPath = flowPathArg;
  if (!flowPath && sequenceIdArg) {
    flowPath = snapshot.sequences.find((s) => s.id === sequenceIdArg)?.flowSource;
  }
  if (!flowPath) {
    flowPath = snapshot.sequences.find((s) => s.id === snapshot.project.activeSequence)?.flowSource;
  }
  if (!flowPath) return undefined;
  const baseScenes = snapshot.scenes.filter(
    (_, i) => !isVirtualFlowSceneFile(snapshot.project.scenes[i]),
  );
  try {
    const bundle = resolveFlowBundle(snapshot.files, flowPath, snapshot.project, baseScenes);
    const compiled = compileFlow(bundle, {
      project: snapshot.project,
      scenes: baseScenes,
      files: snapshot.files,
    });
    const entry = nodeIdArg ? bundle.entries.get(nodeIdArg) : undefined;
    return { flowPath, bundle, compiled, entry, baseScenes };
  } catch {
    return undefined;
  }
}

export type WorkflowRunResult = {
  runId: string;
  status: 'completed' | 'queued-inbox';
  provider: 'comfyui' | 'http-local' | 'agent-inbox';
  modality: WorkflowModality;
  itemId?: string;
  inboxRequestId?: string;
  inboxRequestIds?: string[];
  skippedBakedCount?: number;
  takes: Array<ReturnType<typeof summarizeTake>>;
};

export async function workflowRun(
  host: RenderPreviewHost,
  raw: unknown,
): Promise<WorkflowRunResult> {
  const req = workflowRunSchema.parse(raw ?? {});
  const snapshot = host.snapshot;
  const flowCtx = resolveFlowContextForRun(snapshot, req.flowPath, req.sequenceId, req.nodeId);

  let pipeJob: ResolvedPipelineItemJob | undefined;
  if (flowCtx?.entry && isPipelineGenNode(flowCtx.entry.node)) {
    const jobs = resolvePipelineGenJobs(
      snapshot,
      flowCtx.bundle,
      flowCtx.compiled,
      flowCtx.entry.node,
      {
        itemId: req.itemId,
        allUnbaked: req.allUnbaked,
        explicitWorkflowPath: req.workflowPath,
        explicitWorkflow: req.workflow,
        explicitParams: req.params,
        explicitSeed: req.seed,
      },
    );
    if (jobs.length === 0) {
      const mod: WorkflowModality =
        flowCtx.entry.node.type === 'gen-video'
          ? 'video'
          : flowCtx.entry.node.type === 'gen-tts'
            ? 'tts'
            : 'image';
      const prov: 'comfyui' | 'http-local' | 'agent-inbox' =
        flowCtx.entry.node.engine.backend === 'agent-inbox'
          ? 'agent-inbox'
          : flowCtx.entry.node.engine.backend === 'http-local'
            ? 'http-local'
            : 'comfyui';
      return {
        runId: randomUUID(),
        status: 'completed' as const,
        provider: prov,
        modality: mod,
        skippedBakedCount: flowCtx.compiled.bakeReports?.[flowCtx.entry.node.id]?.bakedCount ?? 0,
        takes: [],
      };
    }
    if (jobs.length > 1) {
      const batchTakes: Array<ReturnType<typeof summarizeTake>> = [];
      const inboxRequestIds: string[] = [];
      let lastRes: WorkflowRunResult | undefined;
      for (const j of jobs) {
        lastRes = await workflowRun(host, {
          ...req,
          allUnbaked: false,
          itemId: j.itemId,
          ...(j.seed !== undefined ? { seed: j.seed } : {}),
        });
        batchTakes.push(...lastRes.takes);
        if (lastRes.inboxRequestId) inboxRequestIds.push(lastRes.inboxRequestId);
      }
      return {
        runId: lastRes?.runId ?? randomUUID(),
        status: inboxRequestIds.length > 0 && batchTakes.length === 0 ? 'queued-inbox' : 'completed',
        provider: jobs[0].provider,
        modality: jobs[0].modality,
        ...(inboxRequestIds[0] ? { inboxRequestId: inboxRequestIds[0], inboxRequestIds } : {}),
        takes: batchTakes,
      };
    }
    pipeJob = jobs[0];
  }

  // Auto-resolve workflowPath from capsule if omitted
  let workflowPath = pipeJob ? pipeJob.workflowPath : req.workflowPath;
  if (!pipeJob && !workflowPath && !req.workflow && flowCtx?.entry) {
    const n = flowCtx.entry.node;
    if ((n.type === 'shot' || n.type === 'broll-overlay') && n.visual.kind === 'workflow') {
      workflowPath = n.visual.workflow;
    } else if (n.type === 'shot' && n.voice?.kind === 'tts' && n.voice.workflow) {
      workflowPath = n.voice.workflow;
    }
  }

  let wf: GenerativeWorkflow;
  if (pipeJob) {
    wf = pipeJob.workflow;
  } else if (req.workflow) {
    wf = req.workflow;
  } else if (workflowPath) {
    const text = snapshot.files[workflowPath];
    if (text === undefined) {
      throw new VmotionError(
        'WORKFLOW_NOT_FOUND',
        `Workflow "${workflowPath}" not found in project`,
        { workflowPath },
      );
    }
    wf = generativeWorkflowSchema.parse(JSON.parse(text));
  } else {
    throw new VmotionError(
      'WORKFLOW_REQUIRED',
      'Pass workflowPath, inline workflow, or a nodeId bound to a workflow',
    );
  }

  // Merge capsule-level visual.params or pipeline job params with explicit req.params
  const mergedParams: Record<string, WorkflowInputValue> = {};
  if (pipeJob) {
    Object.assign(mergedParams, pipeJob.params);
    if (pipeJob.ttsPreset && mergedParams.preset === undefined) mergedParams.preset = pipeJob.ttsPreset;
    if (pipeJob.voicePreset && mergedParams.voice === undefined) mergedParams.voice = pipeJob.voicePreset;
    if (mergedParams.speed === undefined) mergedParams.speed = pipeJob.speed;
    if (pipeJob.modality === 'tts' && mergedParams.text === undefined) {
      mergedParams.text = pipeJob.voiceText;
    } else if (pipeJob.modality !== 'tts' && mergedParams.prompt === undefined) {
      mergedParams.prompt = pipeJob.composedPrompt;
    }
    if (pipeJob.negativePrompt && mergedParams.negativePrompt === undefined) {
      mergedParams.negativePrompt = pipeJob.negativePrompt;
    }
  } else if (flowCtx?.entry) {
    const n = flowCtx.entry.node;
    if ((n.type === 'shot' || n.type === 'broll-overlay') && n.visual.kind === 'workflow') {
      for (const [k, v] of Object.entries(n.visual.params ?? {})) {
        if (
          typeof v === 'string' ||
          typeof v === 'number' ||
          typeof v === 'boolean' ||
          v === null
        ) {
          mergedParams[k] = v;
        }
      }
    }
  }
  Object.assign(mergedParams, req.params);

  const effectiveItemId = pipeJob?.itemId ?? req.itemId;
  const effectiveBaseSeed = req.seed ?? pipeJob?.seed;

  const cfg = await readLocalProvidersConfig(host.root);
  const runId = randomUUID();
  const scope = sanitizeScopePart(req.nodeId ?? req.sceneId ?? wf.id);
  const abort = new AbortController();

  const runEntry: ActiveWorkflowRun = {
    runId,
    root: host.root,
    provider: wf.provider,
    workflowId: wf.id,
    scope,
    status: 'running',
    startedAt: new Date().toISOString(),
    abort,
    ...(wf.provider === 'comfyui' ? { comfyBaseUrl: cfg.comfyui.baseUrl.replace(/\/$/, '') } : {}),
  };
  activeRuns.set(runId, runEntry);

  try {
    const fpsNum = snapshot.project.fps.num;
    const fpsDen = snapshot.project.fps.den;
    const projectFps = Math.round((fpsNum / fpsDen) * 1000) / 1000;

    // Resolve capsule text & shot duration for bridge nodes
    let scriptText = pipeJob
      ? pipeJob.modality === 'tts'
        ? pipeJob.voiceText
        : pipeJob.composedPrompt
      : '';
    let shotDurationSeconds = pipeJob?.durationSeconds ?? 3;
    let shotFrames = Math.round(shotDurationSeconds * projectFps);
    if (!pipeJob && flowCtx?.entry) {
      const n = flowCtx.entry.node;
      if (n.type === 'shot') {
        scriptText = n.voice?.kind === 'tts' ? n.voice.text : (n.intent ?? '');
      } else if (n.type === 'broll-overlay') {
        scriptText = n.intent ?? '';
      }
      const placement = flowCtx.compiled.placements.find((p) => p.nodeId === n.id);
      if (placement) {
        shotDurationSeconds = Number((placement.endSeconds - placement.startSeconds).toFixed(4));
        shotFrames = placement.durationFrames;
      }
    }
    const shotAlignedFrames4n1 = pipeJob?.frames4n1 ?? alignLatentFrames4n1(shotFrames);

    // ── Provider A: `agent-inbox` (External Agent Handoff, Zero Cloud Keys) ──
    if (wf.provider === 'agent-inbox') {
      const agentNode = Object.values(wf.nodes).find((n) => n.classType === 'inbox.AgentGen');
      const promptVal =
        typeof mergedParams.prompt === 'string'
          ? mergedParams.prompt
          : typeof agentNode?.inputs.prompt === 'string' && agentNode.inputs.prompt
            ? agentNode.inputs.prompt
            : scriptText || wf.name;

      let snapshotPng: Buffer | undefined;
      if (!pipeJob && Object.values(wf.nodes).some((n) => n.classType === 'vmotion.CanvasFrame')) {
        snapshotPng = await renderSceneOrNodeFramePng(host, {
          flowPath: flowCtx?.flowPath,
          nodeId: req.nodeId,
          sceneId: req.sceneId,
          localSeconds: 0,
        });
      }

      const inboxStore = new InboxStore(host.root);
      const entryPlacement = flowCtx?.entry
        ? flowCtx.compiled.placements.find(
            (p) =>
              (p.sourceNodeId ?? p.nodeId) === flowCtx.entry!.node.id &&
              (!effectiveItemId || p.itemId === effectiveItemId),
          )
        : undefined;
      const inboxCtx: InboxContext = {
        workspace: flowCtx ? 'flow' : 'canvas',
        ...(req.sceneId ? { sceneId: req.sceneId } : {}),
        ...(req.sequenceId ? { sequenceId: req.sequenceId } : {}),
        frame: 0,
        fps: projectFps,
        seconds: 0,
        project: {
          name: snapshot.project.name,
          width: snapshot.project.width,
          height: snapshot.project.height,
        },
        revision: snapshot.revision,
        selection: [],
        ...(flowCtx?.entry
          ? {
              flowNode: {
                flowId: flowCtx.bundle.document.id,
                flowPath: flowCtx.flowPath,
                nodeId: flowCtx.entry.node.id,
                nodeFile: flowCtx.entry.file,
                role:
                  flowCtx.entry.role === 'overlay'
                    ? 'overlay'
                    : flowCtx.entry.role === 'graph'
                      ? 'graph'
                      : 'spine',
                nodeType: flowCtx.entry.node.type,
                ...(effectiveItemId ? { itemId: effectiveItemId } : {}),
                ...(flowCtx.entry.node.name ? { label: flowCtx.entry.node.name } : {}),
                localSeconds: 0,
                startFrame: entryPlacement?.startFrame ?? 0,
                endFrame:
                  entryPlacement?.endFrame ??
                  Math.max(1, Math.round(shotDurationSeconds * projectFps)),
              },
            }
          : {}),
      };

      const refAssetPaths = [pipeJob?.refAssetId, pipeJob?.styleRefAssetId, pipeJob?.voiceRefAssetId]
        .filter(Boolean)
        .map((aid) => snapshot.project.assets.find((a) => a.id === aid)?.path)
        .filter((p): p is string => Boolean(p));

      const ticketText = [
        `[生成工作流委托 · ${wf.modality.toUpperCase()}] ${wf.name}${effectiveItemId ? ` (${effectiveItemId})` : ''}`,
        `提示词/台词: ${promptVal}`,
        ...(pipeJob?.negativePrompt ? [`反向提示词: ${pipeJob.negativePrompt}`] : []),
        ...(refAssetPaths.length ? [`参考素材路径: ${refAssetPaths.join(', ')}`] : []),
        `目标画幅: ${pipeJob?.width ?? snapshot.project.width}x${pipeJob?.height ?? snapshot.project.height} @ ${projectFps}fps` +
          (wf.modality === 'video' ? ` (建议 4n+1 帧数: ${shotAlignedFrames4n1})` : ''),
        `完成后请将生成产物写入 .vmotion/gen-takes/${scope}/ 并调用 workflow_accept${effectiveItemId ? ` (nodeId="${req.nodeId}", itemId="${effectiveItemId}")` : ''} 原子烘焙回工程。`,
      ].join('\n');

      const created = await inboxStore.create(inboxCtx, ticketText, snapshotPng);
      runEntry.status = 'completed';
      return {
        runId,
        status: 'queued-inbox' as const,
        provider: 'agent-inbox' as const,
        modality: wf.modality,
        ...(effectiveItemId ? { itemId: effectiveItemId } : {}),
        inboxRequestId: created.id,
        takes: [],
      };
    }

    // ── Provider B: `http-local` (Local CosyVoice / GPT-SoVITS / IndexTTS / Fish-Speech) ──
    if (wf.provider === 'http-local') {
      const modelNode = Object.values(wf.nodes).find((n) => n.classType === 'http.LocalModel');
      const preset =
        typeof mergedParams.preset === 'string'
          ? mergedParams.preset
          : typeof modelNode?.inputs.preset === 'string'
            ? modelNode.inputs.preset
            : 'cosyvoice';
      const presetCfg = cfg.httpLocal[preset] ?? Object.values(cfg.httpLocal)[0];
      const endpoint =
        typeof mergedParams.endpoint === 'string' && mergedParams.endpoint
          ? mergedParams.endpoint
          : typeof modelNode?.inputs.endpoint === 'string' && modelNode.inputs.endpoint
            ? modelNode.inputs.endpoint
            : presetCfg?.endpoint;
      if (!endpoint) {
        throw new VmotionError(
          'WORKFLOW_PROVIDER_CONFIG',
          `No local HTTP endpoint configured for preset "${preset}". Configure via workflow_providers.`,
        );
      }

      const ttsText =
        typeof mergedParams.text === 'string' && mergedParams.text
          ? mergedParams.text
          : modelNode && typeof modelNode.inputs.text === 'string' && modelNode.inputs.text
            ? modelNode.inputs.text
            : scriptText;
      if (!ttsText.trim()) {
        throw new VmotionError(
          'WORKFLOW_EMPTY_TEXT',
          'TTS workflow requires non-empty text (via capsule voice.text, ScriptText fallback, or params.text)',
        );
      }

      const voice =
        typeof mergedParams.voice === 'string'
          ? mergedParams.voice
          : typeof modelNode?.inputs.voice === 'string'
            ? modelNode.inputs.voice
            : (presetCfg?.defaultVoice ?? 'default');
      const speed =
        typeof mergedParams.speed === 'number'
          ? mergedParams.speed
          : typeof modelNode?.inputs.speed === 'number'
            ? modelNode.inputs.speed
            : flowCtx?.entry?.node.type === 'shot' && flowCtx.entry.node.voice?.kind === 'tts'
              ? flowCtx.entry.node.voice.speed
              : 1.0;

      // Optional voice clone reference audio asset
      let refAudioBase64: string | undefined;
      const refAssetId =
        pipeJob?.voiceRefAssetId ??
        (flowCtx?.entry?.node.type === 'shot' && flowCtx.entry.node.voice?.kind === 'tts'
          ? flowCtx.entry.node.voice.voiceRefAssetId
          : undefined);
      if (refAssetId) {
        const refAsset = snapshot.project.assets.find((a) => a.id === refAssetId);
        if (refAsset) {
          try {
            const refBytes = await readFile(safePath(host.root, refAsset.path));
            refAudioBase64 = refBytes.toString('base64');
          } catch {}
        }
      }

      const stagedTakes: StagedTakeRecord[] = [];
      for (let tIdx = 0; tIdx < req.takes; tIdx++) {
        const takeSeed = effectiveBaseSeed !== undefined ? effectiveBaseSeed + tIdx : undefined;
        const timeoutSignal = AbortSignal.timeout(presetCfg?.timeoutMs ?? 120_000);
        const combinedSignal = AbortSignal.any([abort.signal, timeoutSignal]);

        const payload = {
          preset,
          text: ttsText,
          voice,
          speaker: voice,
          speed,
          ...(takeSeed !== undefined ? { seed: takeSeed } : {}),
          ...(refAudioBase64 ? { reference_audio_base64: refAudioBase64 } : {}),
        };

        const res = await fetch(endpoint, {
          method: presetCfg?.method ?? 'POST',
          headers: { 'content-type': 'application/json' },
          body: JSON.stringify(payload),
          signal: combinedSignal,
        });
        if (!res.ok) {
          throw new VmotionError(
            'HTTP_LOCAL_ERROR',
            `Local model endpoint returned HTTP ${res.status}`,
            { status: res.status, endpoint: sanitizeUrlForDisplay(endpoint) },
          );
        }

        const contentType = (res.headers.get('content-type') ?? '').toLowerCase();
        let mediaBytes: Uint8Array;
        let ext = wf.modality === 'tts' ? 'wav' : wf.modality === 'video' ? 'webm' : 'png';
        let serverCues: FlowCue[] | undefined;

        if (contentType.includes('application/json')) {
          const body = (await res.json()) as {
            audio_base64?: string;
            data_base64?: string;
            audio_url?: string;
            format?: string;
            cues?: Array<{ text: string; start: number; end: number }>;
          };
          if (typeof body.format === 'string' && /^[a-z0-9]{2,5}$/i.test(body.format)) {
            ext = body.format.toLowerCase();
          }
          if (body.audio_base64 || body.data_base64) {
            mediaBytes = new Uint8Array(
              Buffer.from((body.audio_base64 ?? body.data_base64)!, 'base64'),
            );
          } else if (body.audio_url) {
            const dl = await fetch(body.audio_url, { signal: combinedSignal });
            if (!dl.ok) throw new VmotionError('HTTP_LOCAL_DOWNLOAD', `Failed to download audio_url`);
            mediaBytes = new Uint8Array(await dl.arrayBuffer());
          } else {
            throw new VmotionError(
              'HTTP_LOCAL_FORMAT',
              'JSON response from local model must include audio_base64, data_base64 or audio_url',
            );
          }
          if (Array.isArray(body.cues)) {
            serverCues = body.cues
              .filter(
                (c) =>
                  typeof c?.text === 'string' &&
                  typeof c?.start === 'number' &&
                  typeof c?.end === 'number' &&
                  c.end > c.start,
              )
              .map((c) => ({
                text: c.text,
                start: Number(c.start.toFixed(3)),
                end: Number(c.end.toFixed(3)),
              }));
          }
        } else {
          if (contentType.includes('mpeg') || contentType.includes('mp3')) ext = 'mp3';
          else if (contentType.includes('ogg')) ext = 'ogg';
          else if (contentType.includes('mp4')) ext = 'mp4';
          else if (contentType.includes('webm')) ext = 'webm';
          else if (contentType.includes('png')) ext = 'png';
          mediaBytes = new Uint8Array(await res.arrayBuffer());
        }

        const wavInfo = ext === 'wav' ? parseWavDurationSeconds(mediaBytes) : {};
        const mp4Info = ext === 'mp4' || ext === 'mov' ? parseMp4DurationSeconds(mediaBytes) : {};
        const pngInfo = ext === 'png' ? parsePngDimensions(mediaBytes) : {};
        const durationSeconds =
          wavInfo.durationSeconds ??
          mp4Info.durationSeconds ??
          (serverCues?.length ? Math.max(...serverCues.map((c) => c.end)) : undefined);
        const speechOutNode = Object.values(wf.nodes).find(
          (n) => n.classType === 'vmotion.SpeechOut',
        );
        const wantCues = speechOutNode ? speechOutNode.inputs.alignCues !== false : true;
        const cues =
          wf.modality === 'tts' && wantCues
            ? serverCues && serverCues.length > 0
              ? serverCues
              : durationSeconds
                ? synthesizeProportionalCues(ttsText, durationSeconds)
                : undefined
            : undefined;

        const takeId = `take_${Date.now().toString(36)}_${randomUUID().slice(0, 8)}`;
        const takeRelDir = `${GEN_TAKES_REL_DIR}/${scope}/${takeId}`;
        const takeMediaRel = `${takeRelDir}/output.${ext}`;
        const takeMetaRel = `${takeRelDir}/take.json`;
        const fullDir = safePath(host.root, takeRelDir);
        await mkdir(fullDir, { recursive: true });
        await atomicWrite(safePath(host.root, takeMediaRel), Buffer.from(mediaBytes));

        const sha256 = createHash('sha256').update(mediaBytes).digest('hex');
        const record: StagedTakeRecord = {
          takeId,
          runId,
          scope,
          ...(workflowPath ? { workflowPath } : {}),
          workflowId: wf.id,
          modality: wf.modality,
          provider: 'http-local',
          ...(flowCtx?.flowPath ? { flowPath: flowCtx.flowPath } : {}),
          ...(req.nodeId ? { nodeId: req.nodeId } : {}),
          ...(effectiveItemId ? { itemId: effectiveItemId } : {}),
          ...(req.sceneId ? { sceneId: req.sceneId } : {}),
          ...(takeSeed !== undefined ? { seed: takeSeed } : {}),
          params: { ...mergedParams, preset, voice, speed, text: ttsText },
          file: takeMediaRel,
          ext,
          bytes: mediaBytes.byteLength,
          sha256,
          ...(pngInfo.width ? { width: pngInfo.width, height: pngInfo.height } : {}),
          ...(durationSeconds !== undefined ? { durationSeconds } : {}),
          ...(wavInfo.sampleRate ? { sampleRate: wavInfo.sampleRate } : {}),
          ...(cues ? { cues } : {}),
          createdAt: new Date().toISOString(),
        };
        await atomicWrite(safePath(host.root, takeMetaRel), json(record));
        stagedTakes.push(record);
      }

      runEntry.status = 'completed';
      return {
        runId,
        status: 'completed' as const,
        provider: 'http-local' as const,
        modality: wf.modality,
        ...(effectiveItemId ? { itemId: effectiveItemId } : {}),
        takes: stagedTakes.map(summarizeTake),
      };
    }

    // ── Provider C: `comfyui` (HTTP + WebSocket live progress + `/upload/image` + `/view`) ──
    const baseUrl = cfg.comfyui.baseUrl.replace(/\/$/, '');
    const timeoutSignal = AbortSignal.timeout(cfg.comfyui.timeoutMs);
    const combinedSignal = AbortSignal.any([abort.signal, timeoutSignal]);

    if (pipeJob) {
      wf = await hydrateComfyRecipeForJob(host.root, snapshot, baseUrl, pipeJob, combinedSignal);
    }

    // Upload any required Vmotion runtime bridge media once before running takes
    const uploadedFiles: NonNullable<BridgeRuntimeValues['uploadedFiles']> = {};
    let cachedCanvasFramePng: Buffer | undefined;

    for (const [bNodeId, bNode] of Object.entries(wf.nodes)) {
      if (bNode.mute || bNode.bypass) continue;

      if (bNode.classType === 'vmotion.CanvasFrame') {
        const nodeSceneId =
          typeof bNode.inputs.sceneId === 'string' && bNode.inputs.sceneId
            ? bNode.inputs.sceneId
            : req.sceneId;
        const localSeconds =
          typeof bNode.inputs.localSeconds === 'number' ? bNode.inputs.localSeconds : 0;
        const png = await renderSceneOrNodeFramePng(host, {
          flowPath: nodeSceneId ? undefined : flowCtx?.flowPath,
          nodeId: nodeSceneId ? undefined : req.nodeId,
          sceneId: nodeSceneId,
          localSeconds,
        });
        cachedCanvasFramePng = png;
        const uploadedName = await uploadToComfyUi(
          baseUrl,
          `vmotion_canvas_${scope}_${bNodeId}.png`,
          png,
          'image/png',
          combinedSignal,
        );
        uploadedFiles[bNodeId] = { ...uploadedFiles[bNodeId], image: uploadedName };
      } else if (bNode.classType === 'vmotion.InpaintMask') {
        const reqId =
          typeof bNode.inputs.inboxRequestId === 'string' && bNode.inputs.inboxRequestId
            ? bNode.inputs.inboxRequestId
            : req.inboxRequestId;
        const invert = Boolean(bNode.inputs.invert);
        const basePng =
          cachedCanvasFramePng ??
          (await renderSceneOrNodeFramePng(host, {
            flowPath: flowCtx?.flowPath,
            nodeId: req.nodeId,
            sceneId: req.sceneId,
            localSeconds: 0,
          }));
        const rgbaMaskPng = await buildComfyInpaintRgbaPng(
          host.root,
          snapshot.project.width,
          snapshot.project.height,
          basePng,
          reqId,
          invert,
        );
        const uploadedMask = await uploadToComfyUi(
          baseUrl,
          `vmotion_mask_${scope}_${bNodeId}.png`,
          rgbaMaskPng,
          'image/png',
          combinedSignal,
        );
        uploadedFiles[bNodeId] = { ...uploadedFiles[bNodeId], mask: uploadedMask };
      } else if (bNode.classType === 'vmotion.AssetInput') {
        const aid = typeof bNode.inputs.assetId === 'string' ? bNode.inputs.assetId.trim() : '';
        const asset = snapshot.project.assets.find((a) => a.id === aid);
        if (!asset) {
          throw new VmotionError(
            'WORKFLOW_MISSING_ASSET',
            `Workflow AssetInput node "${bNodeId}" references missing asset "${aid}"`,
          );
        }
        const bytes = await readFile(safePath(host.root, asset.path));
        const ext = path.extname(asset.path).toLowerCase() || '.png';
        const mime =
          asset.type === 'audio' ? 'audio/wav' : asset.type === 'video' ? 'video/mp4' : 'image/png';
        const uploaded = await uploadToComfyUi(
          baseUrl,
          `vmotion_asset_${asset.id}${ext}`,
          bytes,
          mime,
          combinedSignal,
        );
        uploadedFiles[bNodeId] =
          asset.type === 'audio' ? { audio: uploaded } : { image: uploaded };
      } else if (bNode.classType === 'vmotion.ShotContext' && flowCtx) {
        const targetNodeId =
          typeof bNode.inputs.nodeId === 'string' && bNode.inputs.nodeId
            ? bNode.inputs.nodeId
            : req.nodeId;
        if (targetNodeId) {
          const spine = flowCtx.bundle.document.spine;
          const idx = spine.indexOf(targetNodeId);
          // Check if any downstream node links to slot 0 (prev_end_frame) or slot 1 (next_start_frame)
          const needsPrev = Object.values(wf.nodes).some((dn) =>
            Object.values(dn.inputs).some(
              (iv) => isWorkflowLink(iv) && iv.$link[0] === bNodeId && iv.$link[1] === 0,
            ),
          );
          const needsNext = Object.values(wf.nodes).some((dn) =>
            Object.values(dn.inputs).some(
              (iv) => isWorkflowLink(iv) && iv.$link[0] === bNodeId && iv.$link[1] === 1,
            ),
          );
          if (needsPrev && idx > 0) {
            const prevId = spine[idx - 1];
            const prevPlacement = flowCtx.compiled.placements.find((p) => p.nodeId === prevId);
            const prevEndSec = prevPlacement
              ? Math.max(0, prevPlacement.endSeconds - prevPlacement.startSeconds - 0.04)
              : 0;
            const prevPng = await renderSceneOrNodeFramePng(host, {
              flowPath: flowCtx.flowPath,
              nodeId: prevId,
              localSeconds: prevEndSec,
            });
            const upPrev = await uploadToComfyUi(
              baseUrl,
              `vmotion_prev_${prevId}.png`,
              prevPng,
              'image/png',
              combinedSignal,
            );
            uploadedFiles[bNodeId] = { ...uploadedFiles[bNodeId], prevEndImage: upPrev };
          }
          if (needsNext && idx >= 0 && idx + 1 < spine.length) {
            const nextId = spine[idx + 1];
            const nextPng = await renderSceneOrNodeFramePng(host, {
              flowPath: flowCtx.flowPath,
              nodeId: nextId,
              localSeconds: 0,
            });
            const upNext = await uploadToComfyUi(
              baseUrl,
              `vmotion_next_${nextId}.png`,
              nextPng,
              'image/png',
              combinedSignal,
            );
            uploadedFiles[bNodeId] = { ...uploadedFiles[bNodeId], nextStartImage: upNext };
          }
        }
      }
    }

    const stagedTakes: StagedTakeRecord[] = [];

    for (let tIdx = 0; tIdx < req.takes; tIdx++) {
      const seedOverride =
        effectiveBaseSeed !== undefined
          ? effectiveBaseSeed + tIdx
          : tIdx > 0
            ? Math.floor(Math.random() * 2_000_000_000)
            : undefined;

      const compiledPrompt = compileWorkflowToComfyApi(wf, {
        params: mergedParams,
        seedOverride,
        bridge: {
          uploadedFiles,
          projectWidth: pipeJob?.width ?? snapshot.project.width,
          projectHeight: pipeJob?.height ?? snapshot.project.height,
          projectFps,
          shotAlignedFrames4n1,
          shotDurationSeconds,
          scriptText,
        },
      });

      const clientId = randomUUID();
      const wsUrl = baseUrl.replace(/^http/i, 'ws') + `/ws?clientId=${encodeURIComponent(clientId)}`;

      // Connect WebSocket BEFORE POST /prompt so fast local runs never miss completion messages
      let targetPromptId: string | undefined;
      let wsDoneResolve: (() => void) | undefined;
      let wsDoneReject: ((err: Error) => void) | undefined;
      const wsDonePromise = new Promise<void>((resolve, reject) => {
        wsDoneResolve = resolve;
        wsDoneReject = reject;
      });

      let ws: WebSocket | undefined;
      try {
        ws = new WebSocket(wsUrl);
        ws.addEventListener('message', (ev) => {
          if (typeof ev.data !== 'string') return;
          try {
            const msg = JSON.parse(ev.data) as {
              type?: string;
              data?: {
                prompt_id?: string;
                node?: string | null;
                value?: number;
                max?: number;
                exception_message?: string;
              };
            };
            if (msg.data?.prompt_id && targetPromptId && msg.data.prompt_id !== targetPromptId) {
              return;
            }
            if (msg.type === 'executing') {
              if (msg.data?.node === null) {
                wsDoneResolve?.();
              } else if (typeof msg.data?.node === 'string') {
                runEntry.currentNode = msg.data.node;
              }
            } else if (msg.type === 'progress') {
              runEntry.step = msg.data?.value;
              runEntry.maxSteps = msg.data?.max;
            } else if (msg.type === 'execution_success') {
              wsDoneResolve?.();
            } else if (msg.type === 'execution_error') {
              wsDoneReject?.(
                new VmotionError(
                  'COMFYUI_EXECUTION_ERROR',
                  msg.data?.exception_message ?? 'ComfyUI execution_error',
                ),
              );
            }
          } catch {}
        });
        // Wait up to 350ms for WS open (non-fatal if ComfyUI HTTP-only proxy doesn't upgrade WS)
        await Promise.race([
          new Promise<void>((res) => ws!.addEventListener('open', () => res(), { once: true })),
          new Promise<void>((res) => setTimeout(res, 350)),
        ]);
      } catch {
        ws = undefined;
      }

      try {
        const promptRes = await fetch(`${baseUrl}/prompt`, {
          method: 'POST',
          headers: { 'content-type': 'application/json' },
          body: JSON.stringify({
            prompt: compiledPrompt.apiPrompt,
            client_id: clientId,
          }),
          signal: combinedSignal,
        });
        if (!promptRes.ok) {
          const errText = await promptRes.text().catch(() => '');
          throw new VmotionError(
            'COMFYUI_PROMPT_ERROR',
            `ComfyUI POST /prompt failed with HTTP ${promptRes.status}: ${errText.slice(0, 300)}`,
            { status: promptRes.status },
          );
        }
        const promptBody = (await promptRes.json()) as { prompt_id?: string };
        if (!promptBody.prompt_id) {
          throw new VmotionError('COMFYUI_PROMPT_ID', 'ComfyUI /prompt did not return prompt_id');
        }
        targetPromptId = promptBody.prompt_id;

        // Race WebSocket completion + lightweight `/history/<promptId>` polling
        let historyEntry: Record<string, unknown> | undefined;
        while (!historyEntry) {
          combinedSignal.throwIfAborted();
          const histRes = await fetch(`${baseUrl}/history/${encodeURIComponent(targetPromptId)}`, {
            signal: combinedSignal,
          });
          if (histRes.ok) {
            const histJson = (await histRes.json()) as Record<string, unknown>;
            const found = histJson[targetPromptId] as Record<string, unknown> | undefined;
            if (found && found.outputs && typeof found.outputs === 'object') {
              historyEntry = found;
              break;
            }
          }
          await Promise.race([
            wsDonePromise,
            new Promise<void>((res) => setTimeout(res, 120)),
          ]);
          // One immediate check after wsDonePromise resolves
          const histRes2 = await fetch(`${baseUrl}/history/${encodeURIComponent(targetPromptId)}`, {
            signal: combinedSignal,
          });
          if (histRes2.ok) {
            const histJson2 = (await histRes2.json()) as Record<string, unknown>;
            const found2 = histJson2[targetPromptId] as Record<string, unknown> | undefined;
            if (found2 && found2.outputs && typeof found2.outputs === 'object') {
              historyEntry = found2;
              break;
            }
          }
        }

        // Extract output media descriptor from historyEntry.outputs
        const outputs = historyEntry.outputs as Record<string, Record<string, unknown>>;
        let chosenFile:
          | { filename: string; subfolder?: string; type?: string }
          | undefined;
        for (const nodeOut of Object.values(outputs)) {
          for (const key of ['videos', 'gifs', 'audio', 'images']) {
            const arr = nodeOut?.[key];
            if (Array.isArray(arr) && arr.length > 0 && typeof arr[0]?.filename === 'string') {
              chosenFile = {
                filename: String(arr[0].filename),
                subfolder: typeof arr[0].subfolder === 'string' ? arr[0].subfolder : '',
                type: typeof arr[0].type === 'string' ? arr[0].type : 'output',
              };
              break;
            }
          }
          if (chosenFile) break;
        }
        if (!chosenFile) {
          throw new VmotionError(
            'COMFYUI_NO_OUTPUT',
            `ComfyUI prompt "${targetPromptId}" finished without media outputs`,
          );
        }

        const viewParams = new URLSearchParams({
          filename: chosenFile.filename,
          subfolder: chosenFile.subfolder ?? '',
          type: chosenFile.type ?? 'output',
        });
        const viewRes = await fetch(`${baseUrl}/view?${viewParams.toString()}`, {
          signal: combinedSignal,
        });
        if (!viewRes.ok) {
          throw new VmotionError(
            'COMFYUI_VIEW_ERROR',
            `ComfyUI GET /view failed with HTTP ${viewRes.status}`,
          );
        }
        const mediaBytes = new Uint8Array(await viewRes.arrayBuffer());
        const ext = (path.extname(chosenFile.filename).slice(1) || 'png').toLowerCase();
        const pngInfo = ext === 'png' ? parsePngDimensions(mediaBytes) : {};
        const wavInfo = ext === 'wav' ? parseWavDurationSeconds(mediaBytes) : {};
        const mp4Info = ext === 'mp4' || ext === 'mov' ? parseMp4DurationSeconds(mediaBytes) : {};
        const durationSeconds =
          wavInfo.durationSeconds ??
          mp4Info.durationSeconds ??
          (wf.modality === 'video'
            ? Number((shotAlignedFrames4n1 / (projectFps || 24)).toFixed(4))
            : undefined);
        const cues =
          wf.modality === 'tts' && durationSeconds && scriptText
            ? synthesizeProportionalCues(scriptText, durationSeconds)
            : undefined;

        const takeId = `take_${Date.now().toString(36)}_${randomUUID().slice(0, 8)}`;
        const takeRelDir = `${GEN_TAKES_REL_DIR}/${scope}/${takeId}`;
        const takeMediaRel = `${takeRelDir}/output.${ext}`;
        const takeMetaRel = `${takeRelDir}/take.json`;
        await mkdir(safePath(host.root, takeRelDir), { recursive: true });
        await atomicWrite(safePath(host.root, takeMediaRel), Buffer.from(mediaBytes));

        const sha256 = createHash('sha256').update(mediaBytes).digest('hex');
        const record: StagedTakeRecord = {
          takeId,
          runId,
          scope,
          ...(workflowPath ? { workflowPath } : {}),
          workflowId: wf.id,
          modality: wf.modality,
          provider: 'comfyui',
          ...(flowCtx?.flowPath ? { flowPath: flowCtx.flowPath } : {}),
          ...(req.nodeId ? { nodeId: req.nodeId } : {}),
          ...(effectiveItemId ? { itemId: effectiveItemId } : {}),
          ...(req.sceneId ? { sceneId: req.sceneId } : {}),
          ...(compiledPrompt.effectiveSeed !== undefined
            ? { seed: compiledPrompt.effectiveSeed }
            : {}),
          params: compiledPrompt.effectiveParams,
          file: takeMediaRel,
          ext,
          bytes: mediaBytes.byteLength,
          sha256,
          ...(pngInfo.width ? { width: pngInfo.width, height: pngInfo.height } : {}),
          ...(durationSeconds !== undefined ? { durationSeconds } : {}),
          ...(wavInfo.sampleRate ? { sampleRate: wavInfo.sampleRate } : {}),
          ...(cues ? { cues } : {}),
          createdAt: new Date().toISOString(),
        };
        await atomicWrite(safePath(host.root, takeMetaRel), json(record));
        stagedTakes.push(record);
      } finally {
        try {
          ws?.close();
        } catch {}
      }
    }

    runEntry.status = 'completed';
    return {
      runId,
      status: 'completed' as const,
      provider: 'comfyui' as const,
      modality: wf.modality,
      ...(effectiveItemId ? { itemId: effectiveItemId } : {}),
      takes: stagedTakes.map(summarizeTake),
    };
  } catch (err) {
    runEntry.status = abort.signal.aborted ? 'cancelled' : 'failed';
    throw err;
  } finally {
    // Keep completed/failed run summary briefly, prune beyond 32 entries
    if (activeRuns.size > 32) {
      const oldest = activeRuns.keys().next().value;
      if (oldest) activeRuns.delete(oldest);
    }
  }
}

export const workflowTakesSchema = z
  .object({
    action: z.enum(['list', 'inspect', 'cancel']).default('list'),
    scope: z.string().max(100).optional(),
    takeId: z.string().max(120).optional(),
    runId: z.string().max(120).optional(),
    limit: z.number().int().min(1).max(100).default(24),
  })
  .strict();

export async function workflowTakes(root: string, raw: unknown) {
  const req = workflowTakesSchema.parse(raw ?? {});

  if (req.action === 'cancel') {
    if (!req.runId) {
      throw new VmotionError('WORKFLOW_RUN_ID', 'cancel requires runId');
    }
    const active = activeRuns.get(req.runId);
    if (!active || active.root !== root) {
      return { cancelled: false, runId: req.runId, note: 'Run not active' };
    }
    active.abort.abort();
    active.status = 'cancelled';
    if (active.comfyBaseUrl) {
      await fetch(`${active.comfyBaseUrl}/interrupt`, {
        method: 'POST',
        signal: AbortSignal.timeout(2000),
      }).catch(() => {});
    }
    return { cancelled: true, runId: req.runId };
  }

  const all = await scanStagedTakes(root, req.scope);

  if (req.action === 'inspect') {
    const found = all.find((t) => t.takeId === req.takeId);
    if (!found) {
      throw new VmotionError('WORKFLOW_TAKE_NOT_FOUND', `Take "${req.takeId}" not found`, {
        takeId: req.takeId,
      });
    }
    return { take: found };
  }

  const runs = [...activeRuns.values()]
    .filter((r) => r.root === root && r.status === 'running')
    .map((r) => ({
      runId: r.runId,
      provider: r.provider,
      workflowId: r.workflowId,
      scope: r.scope,
      status: r.status,
      ...(r.currentNode ? { currentNode: r.currentNode } : {}),
      ...(r.step !== undefined ? { step: r.step, maxSteps: r.maxSteps } : {}),
      startedAt: r.startedAt,
    }));

  return {
    activeRuns: runs,
    total: all.length,
    takes: all.slice(0, req.limit).map(summarizeTake),
  };
}
