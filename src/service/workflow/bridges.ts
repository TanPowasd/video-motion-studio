import { readFile } from 'node:fs/promises';
import { createCanvas, loadImage } from '@napi-rs/canvas';
import {
  sequenceSchema,
  VmotionError,
  type Project,
  type Sequence,
  type Snapshot,
} from '../../core/model.js';
import {
  compileSingleFlowNode,
  isVirtualFlowSceneFile,
  resolveFlowBundle,
} from '../../core/flow-compiler.js';
import type { InboxMaskStroke } from '../../core/inbox-model.js';
import { safePath } from '../project.js';
import type { RenderPreviewHost } from '../host-types.js';

export async function renderSceneOrNodeFramePng(
  host: RenderPreviewHost,
  options: {
    flowPath?: string;
    nodeId?: string;
    sceneId?: string;
    localSeconds?: number;
  },
): Promise<Buffer> {
  const snapshot = host.snapshot;
  const fps = snapshot.project.fps;
  const baseScenes = snapshot.scenes.filter(
    (_, i) => !isVirtualFlowSceneFile(snapshot.project.scenes[i]),
  );

  if (options.flowPath && options.nodeId) {
    const bundle = resolveFlowBundle(
      snapshot.files,
      options.flowPath,
      snapshot.project,
      baseScenes,
    );
    const single = compileSingleFlowNode(bundle, options.nodeId, {
      project: snapshot.project,
      scenes: baseScenes,
      files: snapshot.files,
    });
    const targetFrame = Math.min(
      Math.max(0, single.durationFrames - 1),
      Math.max(0, Math.round(((options.localSeconds ?? 0) * fps.num) / fps.den)),
    );
    const previewSeqId = '__wf_bridge_preview__';
    const isolatedProject: Project = {
      ...snapshot.project,
      activeSequence: previewSeqId,
      scenes: [
        ...snapshot.project.scenes.filter((f) => !isVirtualFlowSceneFile(f)),
        ...single.virtualScenes.map((vs) => vs.file),
      ],
      sequences: [...snapshot.project.sequences, '__virtual/flow/wf-bridge-seq.json'],
    };
    const isolatedSeq: Sequence = sequenceSchema.parse({
      id: previewSeqId,
      name: 'Bridge Preview',
      duration: single.durationFrames,
      tracks: single.tracks,
      markers: single.markers,
    });
    const isolatedSnap: Snapshot = {
      project: isolatedProject,
      scenes: [...baseScenes, ...single.virtualScenes.map((vs) => vs.scene)],
      sequences: [...snapshot.sequences, isolatedSeq],
      files: snapshot.files,
      revision: `${snapshot.revision}:wf-bridge:${options.nodeId}:${bundle.bundleHash}`,
    };
    return host.withMediaTask(async () => {
      const canvas = await host.renderer.render(isolatedSnap, targetFrame);
      return canvas.encode('png');
    });
  }

  const targetSceneId = options.sceneId || snapshot.scenes[0]?.id;
  const frame = Math.max(0, Math.round(((options.localSeconds ?? 0) * fps.num) / fps.den));
  return host.withMediaTask(async () => {
    const canvas = await host.renderer.render(
      snapshot,
      frame,
      targetSceneId ? { sceneId: targetSceneId } : undefined,
    );
    return canvas.encode('png');
  });
}

export async function buildComfyInpaintRgbaPng(
  root: string,
  projectWidth: number,
  projectHeight: number,
  baseFramePng: Buffer | undefined,
  inboxRequestId: string | undefined,
  invert: boolean,
): Promise<Buffer> {
  const w = Math.max(16, projectWidth);
  const h = Math.max(16, projectHeight);
  const canvas = createCanvas(w, h);
  const ctx = canvas.getContext('2d');

  if (baseFramePng) {
    try {
      const img = await loadImage(baseFramePng);
      ctx.drawImage(img, 0, 0, w, h);
    } catch {
      ctx.fillStyle = '#000000';
      ctx.fillRect(0, 0, w, h);
    }
  } else {
    ctx.fillStyle = '#000000';
    ctx.fillRect(0, 0, w, h);
  }

  let strokes: InboxMaskStroke[] | undefined;
  let maskBounds: { x: number; y: number; width: number; height: number } | undefined;

  if (inboxRequestId) {
    try {
      const reqPath = safePath(root, `.vmotion/requests/${inboxRequestId}.json`);
      const parsed = JSON.parse(await readFile(reqPath, 'utf8')) as {
        context?: { mask?: { strokes?: InboxMaskStroke[]; bounds?: typeof maskBounds } };
      };
      strokes = parsed.context?.mask?.strokes;
      maskBounds = parsed.context?.mask?.bounds;
    } catch {}
  }

  // ComfyUI LoadImage MASK output = 1.0 - alpha!
  // So painted mask areas must have alpha = 0 (transparent) when invert=false.
  const maskCanvas = createCanvas(w, h);
  const mctx = maskCanvas.getContext('2d');
  mctx.lineCap = 'round';
  mctx.lineJoin = 'round';

  if (strokes && strokes.length > 0) {
    for (const s of strokes) {
      if (!s.points.length) continue;
      mctx.save();
      mctx.globalCompositeOperation = s.mode === 'erase' ? 'destination-out' : 'source-over';
      mctx.strokeStyle = '#ffffff';
      mctx.fillStyle = '#ffffff';
      mctx.lineWidth = Math.max(1, s.radius * 2);
      if (s.points.length === 1) {
        mctx.beginPath();
        mctx.arc(s.points[0].x, s.points[0].y, Math.max(1, s.radius), 0, Math.PI * 2);
        mctx.fill();
      } else {
        mctx.beginPath();
        mctx.moveTo(s.points[0].x, s.points[0].y);
        for (let i = 1; i < s.points.length; i++) {
          mctx.lineTo(s.points[i].x, s.points[i].y);
        }
        mctx.stroke();
      }
      mctx.restore();
    }
  } else if (maskBounds) {
    mctx.fillStyle = '#ffffff';
    mctx.fillRect(maskBounds.x, maskBounds.y, maskBounds.width, maskBounds.height);
  } else {
    // Center 50% fallback region if no inbox request strokes exist
    mctx.fillStyle = '#ffffff';
    mctx.fillRect(Math.round(w * 0.25), Math.round(h * 0.25), Math.round(w * 0.5), Math.round(h * 0.5));
  }

  ctx.save();
  ctx.globalCompositeOperation = invert ? 'destination-in' : 'destination-out';
  ctx.drawImage(maskCanvas, 0, 0);
  ctx.restore();

  return canvas.encode('png');
}

export async function uploadToComfyUi(
  baseUrl: string,
  filename: string,
  bytes: Uint8Array,
  mimeType: string,
  signal: AbortSignal,
): Promise<string> {
  const form = new FormData();
  form.append('image', new Blob([new Uint8Array(bytes)], { type: mimeType }), filename);
  form.append('overwrite', 'true');
  const res = await fetch(`${baseUrl}/upload/image`, {
    method: 'POST',
    body: form,
    signal,
  });
  if (!res.ok) {
    throw new VmotionError(
      'COMFYUI_UPLOAD_FAILED',
      `ComfyUI /upload/image failed with HTTP ${res.status}`,
      { status: res.status, filename },
    );
  }
  const data = (await res.json()) as { name?: string; subfolder?: string };
  if (data.subfolder && data.name) return `${data.subfolder}/${data.name}`;
  return data.name ?? filename;
}
