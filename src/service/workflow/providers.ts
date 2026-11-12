import { mkdir, readFile } from 'node:fs/promises';
import path from 'node:path';
import { z } from 'zod';
import {
  generativeWorkflowSchema,
  VMOTION_BRIDGE_SPECS,
  type WorkflowNodeSignature,
} from '../../core/workflow-schema.js';
import { parseComfyObjectInfoEntry } from '../../core/workflow-convert.js';
import { atomicWrite, json, safePath } from '../project.js';

export const PROVIDERS_REL_PATH = '.vmotion/providers.local.json';
export const OBJECT_INFO_CACHE_REL_PATH = '.vmotion/comfy-object-info.json';
export const GEN_TAKES_REL_DIR = '.vmotion/gen-takes';

export const httpLocalPresetSchema = z.enum([
  'cosyvoice',
  'gpt-sovits',
  'indextts',
  'fish-speech',
  'custom',
]);

export const httpLocalEndpointConfigSchema = z
  .object({
    preset: httpLocalPresetSchema.default('cosyvoice'),
    endpoint: z.string().url().max(500),
    method: z.enum(['POST', 'GET']).default('POST'),
    defaultVoice: z.string().max(200).optional(),
    timeoutMs: z.number().int().min(500).max(600_000).default(120_000),
  })
  .strict();

export const localProvidersConfigSchema = z
  .object({
    version: z.literal(1).default(1),
    comfyui: z
      .object({
        baseUrl: z.string().url().max(500).default('http://127.0.0.1:8188'),
        timeoutMs: z.number().int().min(500).max(1_800_000).default(300_000),
      })
      .strict()
      .default({ baseUrl: 'http://127.0.0.1:8188', timeoutMs: 300_000 }),
    httpLocal: z.record(httpLocalEndpointConfigSchema).default({
      cosyvoice: {
        preset: 'cosyvoice',
        endpoint: 'http://127.0.0.1:9880/tts',
        method: 'POST',
        timeoutMs: 120_000,
      },
    }),
    agentInbox: z
      .object({
        enabled: z.boolean().default(true),
      })
      .strict()
      .default({ enabled: true }),
  })
  .strict();

export type LocalProvidersConfig = z.output<typeof localProvidersConfigSchema>;

export function sanitizeUrlForDisplay(rawUrl: string): string {
  try {
    const parsed = new URL(rawUrl);
    parsed.username = '';
    parsed.password = '';
    for (const key of [...parsed.searchParams.keys()]) {
      if (/key|token|secret|auth|password/i.test(key)) {
        parsed.searchParams.set(key, '***');
      }
    }
    return parsed.toString().replace(/\/$/, '');
  } catch {
    return rawUrl;
  }
}

export async function readLocalProvidersConfig(root: string): Promise<LocalProvidersConfig> {
  const full = safePath(root, PROVIDERS_REL_PATH);
  try {
    const raw = JSON.parse(await readFile(full, 'utf8'));
    return localProvidersConfigSchema.parse(raw);
  } catch {
    return localProvidersConfigSchema.parse({});
  }
}

async function writeLocalProvidersConfig(
  root: string,
  config: LocalProvidersConfig,
): Promise<LocalProvidersConfig> {
  const validated = localProvidersConfigSchema.parse(config);
  const full = safePath(root, PROVIDERS_REL_PATH);
  await mkdir(path.dirname(full), { recursive: true });
  await atomicWrite(full, json(validated));
  return validated;
}

// ── 1. workflow_providers ────────────────────────────────────────────────────────────────

export const workflowProvidersSchema = z
  .object({
    action: z.enum(['inspect', 'configure']).default('inspect'),
    probe: z.boolean().default(false),
    comfyui: z
      .object({
        baseUrl: z.string().url().max(500).optional(),
        timeoutMs: z.number().int().min(500).max(1_800_000).optional(),
      })
      .strict()
      .optional(),
    httpLocal: z.record(httpLocalEndpointConfigSchema).optional(),
    agentInbox: z.object({ enabled: z.boolean() }).strict().optional(),
  })
  .strict();

export async function workflowProviders(root: string, raw: unknown) {
  const req = workflowProvidersSchema.parse(raw ?? {});
  let cfg = await readLocalProvidersConfig(root);

  if (req.action === 'configure') {
    cfg = await writeLocalProvidersConfig(root, {
      version: 1,
      comfyui: {
        baseUrl: (req.comfyui?.baseUrl ?? cfg.comfyui.baseUrl).replace(/\/$/, ''),
        timeoutMs: req.comfyui?.timeoutMs ?? cfg.comfyui.timeoutMs,
      },
      httpLocal: req.httpLocal ? { ...cfg.httpLocal, ...req.httpLocal } : cfg.httpLocal,
      agentInbox: req.agentInbox ?? cfg.agentInbox,
    });
  }

  let comfyProbe:
    | { reachable: boolean; latencyMs?: number; devices?: unknown; error?: string }
    | undefined;
  const httpProbes: Record<string, { reachable: boolean; status?: number; error?: string }> = {};

  if (req.probe) {
    const start = Date.now();
    try {
      const res = await fetch(`${cfg.comfyui.baseUrl.replace(/\/$/, '')}/system_stats`, {
        signal: AbortSignal.timeout(2500),
      });
      if (res.ok) {
        const body = (await res.json()) as { devices?: unknown };
        comfyProbe = {
          reachable: true,
          latencyMs: Date.now() - start,
          ...(body.devices ? { devices: body.devices } : {}),
        };
      } else {
        comfyProbe = { reachable: false, error: `HTTP ${res.status}` };
      }
    } catch (e) {
      comfyProbe = { reachable: false, error: (e as Error).message };
    }

    for (const [id, entry] of Object.entries(cfg.httpLocal)) {
      try {
        const u = new URL(entry.endpoint);
        const res = await fetch(`${u.origin}/`, {
          method: 'HEAD',
          signal: AbortSignal.timeout(1500),
        });
        httpProbes[id] = { reachable: true, status: res.status };
      } catch (e) {
        httpProbes[id] = { reachable: false, error: (e as Error).message };
      }
    }
  }

  return {
    configFile: PROVIDERS_REL_PATH,
    committed: false,
    aiCloudKeysEmbedded: false,
    comfyui: {
      baseUrl: sanitizeUrlForDisplay(cfg.comfyui.baseUrl),
      timeoutMs: cfg.comfyui.timeoutMs,
      ...(comfyProbe ? { probe: comfyProbe } : {}),
    },
    httpLocal: Object.fromEntries(
      Object.entries(cfg.httpLocal).map(([k, v]) => [
        k,
        {
          preset: v.preset,
          endpoint: sanitizeUrlForDisplay(v.endpoint),
          method: v.method,
          ...(v.defaultVoice ? { defaultVoice: v.defaultVoice } : {}),
          ...(httpProbes[k] ? { probe: httpProbes[k] } : {}),
        },
      ]),
    ),
    agentInbox: cfg.agentInbox,
  };
}

// ── 2. workflow_nodes_query (`/object_info` dynamic discovery + offline cache) ───────────

export const workflowNodesQuerySchema = z
  .object({
    search: z.string().max(200).optional(),
    category: z.string().max(200).optional(),
    inputType: z.string().max(80).optional(),
    outputType: z.string().max(80).optional(),
    classTypes: z.array(z.string().min(1).max(200)).min(1).max(30).optional(),
    workflowPath: z.string().max(300).optional(),
    refresh: z.boolean().default(false),
    detail: z.boolean().default(false),
    offset: z.number().int().nonnegative().default(0),
    limit: z.number().int().min(1).max(100).default(25),
  })
  .strict();

export async function loadObjectInfoCatalog(
  root: string,
  options: {
    refresh?: boolean;
    snapshotFiles?: Record<string, string>;
    workflowPath?: string;
  } = {},
): Promise<{
  source: 'live' | 'cached' | 'builtin-only';
  signatures: Record<string, WorkflowNodeSignature>;
}> {
  const cacheFull = safePath(root, OBJECT_INFO_CACHE_REL_PATH);
  let comfySigs: Record<string, WorkflowNodeSignature> = {};
  let source: 'live' | 'cached' | 'builtin-only' = 'builtin-only';

  const tryReadCache = async () => {
    try {
      const raw = JSON.parse(await readFile(cacheFull, 'utf8')) as {
        signatures?: Record<string, WorkflowNodeSignature>;
      };
      if (raw?.signatures && typeof raw.signatures === 'object') {
        comfySigs = raw.signatures;
        source = 'cached';
        return true;
      }
    } catch {}
    return false;
  };

  const tryFetchLive = async () => {
    const cfg = await readLocalProvidersConfig(root);
    const baseUrl = cfg.comfyui.baseUrl.replace(/\/$/, '');
    try {
      const res = await fetch(`${baseUrl}/object_info`, {
        signal: AbortSignal.timeout(4000),
      });
      if (!res.ok) return false;
      const rawObj = (await res.json()) as Record<string, unknown>;
      const parsed: Record<string, WorkflowNodeSignature> = {};
      for (const [classType, spec] of Object.entries(rawObj)) {
        if (!spec || typeof spec !== 'object' || Array.isArray(spec)) continue;
        parsed[classType] = parseComfyObjectInfoEntry(
          classType,
          spec as Record<string, unknown>,
        );
      }
      comfySigs = parsed;
      source = 'live';
      await mkdir(path.dirname(cacheFull), { recursive: true });
      await atomicWrite(
        cacheFull,
        json({ fetchedAt: new Date().toISOString(), baseUrl: sanitizeUrlForDisplay(baseUrl), signatures: parsed }),
      );
      return true;
    } catch {
      return false;
    }
  };

  if (options.refresh) {
    const ok = await tryFetchLive();
    if (!ok) await tryReadCache();
  } else {
    const cached = await tryReadCache();
    if (!cached) await tryFetchLive();
  }

  // Merge embedded workflow portSignatures if requested
  const workflowEmbedded: Record<string, WorkflowNodeSignature> = {};
  if (options.workflowPath && options.snapshotFiles?.[options.workflowPath]) {
    try {
      const wf = generativeWorkflowSchema.parse(
        JSON.parse(options.snapshotFiles[options.workflowPath]),
      );
      Object.assign(workflowEmbedded, wf.portSignatures);
    } catch {}
  }

  return {
    source,
    signatures: {
      ...workflowEmbedded,
      ...comfySigs,
      ...VMOTION_BRIDGE_SPECS,
    },
  };
}

export async function workflowNodesQuery(
  root: string,
  snapshotFiles: Record<string, string>,
  raw: unknown,
) {
  const req = workflowNodesQuerySchema.parse(raw ?? {});
  const { source, signatures } = await loadObjectInfoCatalog(root, {
    refresh: req.refresh,
    snapshotFiles,
    workflowPath: req.workflowPath,
  });

  let entries = Object.entries(signatures);

  if (req.classTypes?.length) {
    const set = new Set(req.classTypes);
    entries = entries.filter(([ct]) => set.has(ct));
  }
  if (req.category) {
    const catLower = req.category.toLowerCase();
    entries = entries.filter(([, sig]) => (sig.category ?? '').toLowerCase().includes(catLower));
  }
  if (req.inputType) {
    const tUpper = req.inputType.toUpperCase();
    entries = entries.filter(([, sig]) =>
      sig.inputs.some((p) => p.type.toUpperCase() === tUpper || p.type === 'ANY' || p.type === '*'),
    );
  }
  if (req.outputType) {
    const tUpper = req.outputType.toUpperCase();
    entries = entries.filter(([, sig]) =>
      sig.outputs.some((p) => p.type.toUpperCase() === tUpper || p.type === 'ANY' || p.type === '*'),
    );
  }
  if (req.search?.trim()) {
    const q = req.search.trim().toLowerCase();
    entries = entries.filter(
      ([ct, sig]) =>
        ct.toLowerCase().includes(q) ||
        (sig.displayName ?? '').toLowerCase().includes(q) ||
        (sig.category ?? '').toLowerCase().includes(q) ||
        (sig.description ?? '').toLowerCase().includes(q),
    );
  }

  entries.sort(([a, sa], [b, sb]) => {
    const aBridge = a.startsWith('vmotion.') ? 0 : 1;
    const bBridge = b.startsWith('vmotion.') ? 0 : 1;
    if (aBridge !== bBridge) return aBridge - bBridge;
    return (sa.category ?? '').localeCompare(sb.category ?? '', 'en') || a.localeCompare(b, 'en');
  });

  const categories = [...new Set(entries.map(([, s]) => s.category ?? 'comfyui'))].slice(0, 40);
  const total = entries.length;
  const page = entries.slice(req.offset, req.offset + req.limit);
  const includeFullPorts = req.detail || Boolean(req.classTypes?.length);

  return {
    source,
    total,
    offset: req.offset,
    hasMore: req.offset + page.length < total,
    categories,
    items: page.map(([classType, sig]) =>
      includeFullPorts
        ? {
            classType,
            displayName: sig.displayName ?? classType,
            category: sig.category ?? 'comfyui',
            ...(sig.description ? { description: sig.description } : {}),
            outputNode: sig.outputNode,
            inputs: sig.inputs,
            outputs: sig.outputs,
          }
        : {
            classType,
            displayName: sig.displayName ?? classType,
            category: sig.category ?? 'comfyui',
            outputNode: sig.outputNode,
            inputTypes: [...new Set(sig.inputs.map((i) => i.type))],
            outputTypes: [...new Set(sig.outputs.map((o) => o.type))],
          },
    ),
  };
}
