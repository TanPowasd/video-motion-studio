import { createCanvas } from '@napi-rs/canvas';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { z } from 'zod';
import { VmotionError, type Asset } from '../../core/model.js';
import {
  asNum,
  asStr,
  seededFloat,
  type BlueprintNodeBackend,
  type BlueprintNodePreview,
} from '../../core/blueprint/index.js';
import { atomicWrite, hash, safePath } from '../../platform/project-files.js';

export interface LocalProviderEntry {
  id: string;
  name: string;
  kind: 'image' | 'video' | 'speech' | 'text' | 'workflow' | 'generic';
  baseUrl: string;
  apiKey?: string;
  model?: string;
  headers?: Record<string, string>;
}

export interface LocalProvidersConfig {
  version: 1;
  providers: LocalProviderEntry[];
}

export const localProviderEntrySchema = z
  .object({
    id: z.string().min(1).max(120),
    name: z.string().min(1).max(160),
    kind: z.enum(['image', 'video', 'speech', 'text', 'workflow', 'generic']).default('generic'),
    baseUrl: z.string().min(1).max(500),
    apiKey: z.string().max(500).optional(),
    model: z.string().max(200).optional(),
    headers: z.record(z.string().max(500)).optional(),
  })
  .strict();

export const localProvidersConfigSchema = z
  .object({
    version: z.literal(1).default(1),
    providers: z.array(localProviderEntrySchema).max(64).default([]),
  })
  .strict();

const PROVIDERS_FILE = '.vmotion/providers.local.json';

export async function readLocalProviders(root: string): Promise<LocalProvidersConfig> {
  try {
    const raw = await readFile(safePath(root, PROVIDERS_FILE), 'utf8');
    return localProvidersConfigSchema.parse(JSON.parse(raw));
  } catch {
    return { version: 1, providers: [] };
  }
}

export async function saveLocalProviders(
  root: string,
  config: LocalProvidersConfig,
): Promise<LocalProvidersConfig> {
  const validated = localProvidersConfigSchema.parse(config);
  for (const p of validated.providers) {
    let parsed: URL;
    try {
      parsed = new URL(p.baseUrl);
    } catch {
      throw new VmotionError('PROVIDER_URL', `Invalid provider URL: ${p.baseUrl}`);
    }
    if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') {
      throw new VmotionError('PROVIDER_URL', `Unsupported URL protocol: ${parsed.protocol}`);
    }
  }
  await atomicWrite(safePath(root, PROVIDERS_FILE), JSON.stringify(validated, null, 2) + '\n');
  return validated;
}

/**
 * Injects Blueprint pin values into an arbitrary imported workflow API JSON template via JSON pointers
 * (e.g. `{"prompt": "/6/inputs/text", "seed": "/3/inputs/seed"}`).
 */
export function applyWorkflowPinBindings(
  template: Record<string, unknown>,
  bindings: Record<string, string> | undefined,
  inputs: Record<string, unknown>,
): Record<string, unknown> {
  const payload = structuredClone(template);
  if (!bindings) return payload;
  for (const [pinName, pointer] of Object.entries(bindings)) {
    if (!Object.hasOwn(inputs, pinName) || !pointer.startsWith('/')) continue;
    const parts = pointer
      .slice(1)
      .split('/')
      .map((s) => s.replaceAll('~1', '/').replaceAll('~0', '~'));
    if (!parts.length) continue;
    let cursor: Record<string, unknown> = payload;
    for (let i = 0; i < parts.length - 1; i++) {
      const seg = parts[i];
      if (seg === '__proto__' || seg === 'constructor' || seg === 'prototype') break;
      const next = cursor[seg];
      if (!next || typeof next !== 'object') {
        cursor[seg] = {};
      }
      cursor = cursor[seg] as Record<string, unknown>;
    }
    const leaf = parts.at(-1)!;
    if (leaf !== '__proto__' && leaf !== 'constructor' && leaf !== 'prototype') {
      cursor[leaf] = inputs[pinName];
    }
  }
  return payload;
}

function renderProceduralPlatePng(
  prompt: string,
  width: number,
  height: number,
  seed: number,
  badge: string,
): Buffer {
  const w = Math.max(320, Math.min(3840, Math.round(width)));
  const h = Math.max(180, Math.min(2160, Math.round(height)));
  const canvas = createCanvas(w, h);
  const ctx = canvas.getContext('2d');

  const hueA = Math.round(seededFloat(seed, 1) * 360);
  const hueB = (hueA + 48 + Math.round(seededFloat(seed, 2) * 60)) % 360;
  const grad = ctx.createLinearGradient(0, 0, w, h);
  grad.addColorStop(0, `hsl(${hueA}, 52%, 14%)`);
  grad.addColorStop(0.55, `hsl(${hueB}, 48%, 19%)`);
  grad.addColorStop(1, `hsl(${(hueA + 180) % 360}, 44%, 10%)`);
  ctx.fillStyle = grad;
  ctx.fillRect(0, 0, w, h);

  // Subtle UE Blueprint technical framing grid
  ctx.strokeStyle = 'rgba(148, 163, 184, 0.14)';
  ctx.lineWidth = Math.max(1, Math.round(w / 960));
  const step = Math.round(w / 16);
  for (let x = step; x < w; x += step) {
    ctx.beginPath();
    ctx.moveTo(x, 0);
    ctx.lineTo(x, h);
    ctx.stroke();
  }
  for (let y = step; y < h; y += step) {
    ctx.beginPath();
    ctx.moveTo(0, y);
    ctx.lineTo(w, y);
    ctx.stroke();
  }

  // Accent glow orb
  const orbX = w * (0.28 + seededFloat(seed, 3) * 0.44);
  const orbY = h * (0.28 + seededFloat(seed, 4) * 0.36);
  const radial = ctx.createRadialGradient(orbX, orbY, 10, orbX, orbY, w * 0.36);
  radial.addColorStop(0, `hsla(${hueB}, 85%, 62%, 0.34)`);
  radial.addColorStop(1, 'rgba(15, 23, 42, 0)');
  ctx.fillStyle = radial;
  ctx.fillRect(0, 0, w, h);

  // Clean framing card & prompt typography
  const pad = Math.round(w * 0.06);
  ctx.fillStyle = 'rgba(9, 13, 24, 0.72)';
  ctx.fillRect(pad, h - Math.round(h * 0.34), w - pad * 2, Math.round(h * 0.24));
  ctx.strokeStyle = `hsla(${hueB}, 85%, 64%, 0.7)`;
  ctx.lineWidth = Math.max(2, Math.round(w / 640));
  ctx.strokeRect(pad, h - Math.round(h * 0.34), w - pad * 2, Math.round(h * 0.24));

  ctx.fillStyle = `hsl(${hueB}, 90%, 72%)`;
  ctx.font = `700 ${Math.max(16, Math.round(w * 0.018))}px "Microsoft YaHei", sans-serif`;
  ctx.fillText(`${badge}  ·  SEED ${seed}`, pad + 28, h - Math.round(h * 0.27));

  ctx.fillStyle = '#f8fafc';
  ctx.font = `600 ${Math.max(20, Math.round(w * 0.024))}px "Microsoft YaHei", sans-serif`;
  const cleanPrompt = (prompt || 'Blueprint Generated Visual').slice(0, 88);
  ctx.fillText(cleanPrompt, pad + 28, h - Math.round(h * 0.19));

  return canvas.toBuffer('image/png');
}

function synthesizeSpeechWav(text: string, speed: number, seed: number): { wav: Buffer; durationSec: number } {
  const charCount = [...text.trim()].length;
  const rawSec = Math.max(1.4, Math.min(24, (Math.max(4, charCount) * 0.21) / Math.max(0.5, speed)));
  const durationSec = Math.round(rawSec * 100) / 100;
  const sampleRate = 22050;
  const numSamples = Math.max(1, Math.round(durationSec * sampleRate));
  const dataSize = numSamples * 2;
  const buf = Buffer.alloc(44 + dataSize);

  buf.write('RIFF', 0);
  buf.writeUInt32LE(36 + dataSize, 4);
  buf.write('WAVE', 8);
  buf.write('fmt ', 12);
  buf.writeUInt32LE(16, 16);
  buf.writeUInt16LE(1, 20); // PCM
  buf.writeUInt16LE(1, 22); // Mono
  buf.writeUInt32LE(sampleRate, 24);
  buf.writeUInt32LE(sampleRate * 2, 28);
  buf.writeUInt16LE(2, 32);
  buf.writeUInt16LE(16, 34);
  buf.write('data', 36);
  buf.writeUInt32LE(dataSize, 40);

  const baseFreq = 165 + Math.round(seededFloat(seed, 7) * 55);
  for (let i = 0; i < numSamples; i++) {
    const t = i / sampleRate;
    const syllableGate = 0.55 + 0.45 * Math.sin(t * Math.PI * 6.5);
    const env =
      Math.min(1, t / 0.04) * Math.min(1, (durationSec - t) / 0.08) * Math.max(0.1, syllableGate);
    const sample =
      Math.sin(2 * Math.PI * baseFreq * t) * 0.12 * env +
      Math.sin(2 * Math.PI * baseFreq * 1.5 * t) * 0.05 * env;
    const pcm = Math.max(-32767, Math.min(32767, Math.round(sample * 32767)));
    buf.writeInt16LE(pcm, 44 + i * 2);
  }

  return { wav: buf, durationSec };
}

export interface ExecuteGenerativeNodeResult {
  outputs: Record<string, unknown>;
  preview?: BlueprintNodePreview;
  asset?: Asset;
}

async function callJsonEndpoint(
  url: string,
  method: string,
  headers: Record<string, string>,
  body?: unknown,
): Promise<{ status: number; json: Record<string, unknown>; text: string }> {
  let parsed: URL;
  try {
    parsed = new URL(url);
  } catch {
    throw new VmotionError('BLUEPRINT_HTTP_URL', `Invalid URL: ${url}`);
  }
  if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') {
    throw new VmotionError('BLUEPRINT_HTTP_URL', `Unsupported URL protocol: ${parsed.protocol}`);
  }
  const resp = await fetch(url, {
    method,
    headers: { 'content-type': 'application/json', ...headers },
    body: method === 'GET' ? undefined : JSON.stringify(body ?? {}),
    signal: AbortSignal.timeout(30_000),
  });
  const text = await resp.text();
  let jsonObj: Record<string, unknown> = {};
  try {
    const parsedBody = JSON.parse(text);
    jsonObj =
      parsedBody && typeof parsedBody === 'object' && !Array.isArray(parsedBody)
        ? (parsedBody as Record<string, unknown>)
        : { data: parsedBody };
  } catch {
    jsonObj = { raw: text };
  }
  return { status: resp.status, json: jsonObj, text };
}

export async function executeGenerativeOrHttpNode(
  root: string,
  nodeType: string,
  inputs: Record<string, unknown>,
  backend: BlueprintNodeBackend | undefined,
  providersConfig: LocalProvidersConfig,
  blueprintInfo: { file: string; nodeId: string },
): Promise<ExecuteGenerativeNodeResult> {
  const mode = backend?.mode ?? 'auto';
  const provider = backend?.providerId
    ? providersConfig.providers.find((p) => p.id === backend.providerId)
    : undefined;

  const authHeaders: Record<string, string> = { ...(provider?.headers ?? {}) };
  if (provider?.apiKey) authHeaders.authorization = `Bearer ${provider.apiKey}`;

  if (nodeType === 'net.httpJson') {
    const method = asStr(inputs.method, 'POST').toUpperCase();
    const rawUrl =
      asStr(inputs.url, '').trim() ||
      (provider ? new URL(backend?.endpointPath ?? '/', provider.baseUrl).toString() : '');
    if (!rawUrl) {
      return {
        outputs: { response: { ok: true, simulated: true }, text: '{"ok":true}', status: 200 },
      };
    }
    const res = await callJsonEndpoint(rawUrl, method, authHeaders, inputs.payload);
    return {
      outputs: { response: res.json, text: res.text, status: res.status },
      preview: { mediaType: 'text', summary: res.text.slice(0, 180) },
    };
  }

  // Record external MCP Agent fulfillment ticket when mode === 'mcp-agent'
  if (mode === 'mcp-agent') {
    const queueDir = safePath(root, '.vmotion/blueprint-agent-queue');
    await mkdir(queueDir, { recursive: true });
    const ticketHash = hash(JSON.stringify({ blueprintInfo, nodeType, inputs })).slice(0, 16);
    const ticketFile = path.join(queueDir, `${ticketHash}.json`);
    await atomicWrite(
      ticketFile,
      JSON.stringify(
        {
          id: ticketHash,
          status: 'queued-with-preview-fallback',
          blueprintFile: blueprintInfo.file,
          nodeId: blueprintInfo.nodeId,
          nodeType,
          inputs,
          createdAt: new Date().toISOString(),
        },
        null,
        2,
      ) + '\n',
    );
  }

  await mkdir(safePath(root, 'assets/blueprint'), { recursive: true });
  const contentId = hash(JSON.stringify({ nodeType, inputs, providerId: provider?.id ?? '' })).slice(0, 14);

  // Optional live HTTP / Workflow JSON call if a real local provider is configured
  if ((mode === 'local-http' || mode === 'workflow-json' || mode === 'auto') && provider) {
    const targetUrl = new URL(backend?.endpointPath ?? '', provider.baseUrl).toString();
    const body =
      mode === 'workflow-json' && backend?.workflowTemplate
        ? applyWorkflowPinBindings(backend.workflowTemplate, backend.pinBindings, inputs)
        : { model: provider.model, ...inputs };
    const res = await callJsonEndpoint(targetUrl, 'POST', authHeaders, body);
    if (nodeType === 'gen.text') {
      const outText =
        asStr((res.json as any)?.choices?.[0]?.message?.content, '') ||
        asStr(res.json.text, '') ||
        res.text;
      const lines = outText
        .split(/\r?\n/)
        .map((s) => s.trim())
        .filter(Boolean);
      return {
        outputs: { text: outText, lines },
        preview: { mediaType: 'text', summary: outText.slice(0, 180) },
      };
    }
    const b64 =
      asStr((res.json as any)?.data?.[0]?.b64_json, '') ||
      asStr((res.json as any)?.images?.[0], '') ||
      asStr(res.json.audioBase64, '');
    if (b64 && nodeType === 'gen.image') {
      const relPath = `assets/blueprint/img-${contentId}.png`;
      await writeFile(safePath(root, relPath), Buffer.from(b64, 'base64'));
      const assetId = `bp-img-${contentId}`;
      const width = Math.max(64, Math.trunc(asNum(inputs.width, 1920)));
      const height = Math.max(64, Math.trunc(asNum(inputs.height, 1080)));
      const asset: Asset = {
        id: assetId,
        name: `蓝图配图 ${contentId.slice(0, 6)}`,
        type: 'image',
        path: relPath,
        managed: true,
        metadata: { width, height, generator: provider.name },
      };
      const handle = { assetId, path: relPath, width, height };
      return {
        outputs: { image: handle, assetId },
        preview: { mediaType: 'image', assetId, path: relPath, summary: asStr(inputs.prompt, '').slice(0, 96) },
        asset,
      };
    }
  }

  // Built-in deterministic procedural synthesis (works 100% offline & zero external setup)
  if (nodeType === 'gen.image') {
    const prompt = asStr(inputs.prompt, 'Blueprint Shot Visual');
    const width = Math.max(320, Math.trunc(asNum(inputs.width, 1920)));
    const height = Math.max(180, Math.trunc(asNum(inputs.height, 1080)));
    const seed = Math.trunc(asNum(inputs.seed, 1024));
    const png = renderProceduralPlatePng(prompt, width, height, seed, 'BLUEPRINT IMAGE');
    const relPath = `assets/blueprint/img-${contentId}.png`;
    await writeFile(safePath(root, relPath), png);
    const assetId = `bp-img-${contentId}`;
    const asset: Asset = {
      id: assetId,
      name: `蓝图画面 ${contentId.slice(0, 6)}`,
      type: 'image',
      path: relPath,
      managed: true,
      metadata: { width, height, seed },
    };
    const handle = { assetId, path: relPath, width, height };
    return {
      outputs: { image: handle, assetId },
      preview: { mediaType: 'image', assetId, path: relPath, summary: prompt.slice(0, 96) },
      asset,
    };
  }

  if (nodeType === 'gen.video') {
    const prompt = asStr(inputs.prompt, 'Blueprint Motion Shot');
    const width = Math.max(320, Math.trunc(asNum(inputs.width, 1920)));
    const height = Math.max(180, Math.trunc(asNum(inputs.height, 1080)));
    const durationSec = Math.max(0.5, asNum(inputs.durationSec, 4));
    const seed = Math.trunc(asNum(inputs.seed, 1024));
    // Offline fallback creates a high-DPI keyframe plate asset so Sequence clip assembly always renders cleanly
    const png = renderProceduralPlatePng(prompt, width, height, seed, 'BLUEPRINT MOTION PLATE');
    const relPath = `assets/blueprint/vidplate-${contentId}.png`;
    await writeFile(safePath(root, relPath), png);
    const assetId = `bp-vid-${contentId}`;
    const asset: Asset = {
      id: assetId,
      name: `蓝图动态镜 ${contentId.slice(0, 6)}`,
      type: 'image',
      path: relPath,
      managed: true,
      metadata: { width, height, durationSec, seed },
    };
    const handle = { assetId, path: relPath, durationSec, width, height };
    return {
      outputs: { video: handle, assetId, durationSec },
      preview: { mediaType: 'image', assetId, path: relPath, summary: `${durationSec}s · ${prompt.slice(0, 80)}` },
      asset,
    };
  }

  if (nodeType === 'gen.speech') {
    const text = asStr(inputs.text, '蓝图自动合成口播');
    const speed = asNum(inputs.speed, 1);
    const seed = Math.trunc(asNum(inputs.seed, 42));
    const { wav, durationSec } = synthesizeSpeechWav(text, speed, seed);
    const relPath = `assets/blueprint/tts-${contentId}.wav`;
    await writeFile(safePath(root, relPath), wav);
    const assetId = `bp-tts-${contentId}`;
    const asset: Asset = {
      id: assetId,
      name: `口播音频 ${contentId.slice(0, 6)}`,
      type: 'audio',
      path: relPath,
      managed: true,
      metadata: { duration: durationSec, voice: asStr(inputs.voice, 'zh-CN-Narrator') },
    };
    const handle = { assetId, path: relPath, durationSec };
    return {
      outputs: { audio: handle, assetId, durationSec },
      preview: {
        mediaType: 'audio',
        assetId,
        path: relPath,
        summary: `${durationSec.toFixed(1)}s · ${text.slice(0, 72)}`,
      },
      asset,
    };
  }

  // gen.text fallback
  const userPrompt = asStr(inputs.userPrompt, '');
  const lines = userPrompt
    .split(/[。！？!?\r\n]+/)
    .map((s) => s.trim())
    .filter(Boolean);
  const outLines = lines.length ? lines : ['第一镜：确立主题与核心冲突', '第二镜：展开关键论据与视觉对比', '第三镜：收束结论并强化记忆点'];
  const outText = outLines.join('\n');
  return {
    outputs: { text: outText, lines: outLines },
    preview: { mediaType: 'text', summary: outText.slice(0, 160) },
  };
}
