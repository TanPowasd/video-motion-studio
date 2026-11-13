import { existsSync } from 'node:fs';
import { mkdir, readFile, rm } from 'node:fs/promises';
import path from 'node:path';
import type { Asset } from '../../core/model.js';
import type { BlueprintNodePreview } from '../../core/blueprint/index.js';
import { atomicWrite, hash, safePath } from '../../platform/project-files.js';

export interface BlueprintCacheEntry {
  key: string;
  nodeType: string;
  createdAt: string;
  outputs: Record<string, unknown>;
  preview?: BlueprintNodePreview;
  asset?: Asset;
}

interface BlueprintCacheIndex {
  version: 1;
  entries: Record<string, BlueprintCacheEntry>;
}

const CACHE_DIR = '.vmotion/blueprint-cache';
const CACHE_INDEX_FILE = '.vmotion/blueprint-cache/index.json';
const MAX_CACHE_ENTRIES = 512;

function canonicalJson(value: unknown): string {
  return JSON.stringify(value, (_k, v) => {
    if (v && typeof v === 'object' && !Array.isArray(v)) {
      return Object.fromEntries(
        Object.keys(v as Record<string, unknown>)
          .sort()
          .map((key) => [key, (v as Record<string, unknown>)[key]]),
      );
    }
    return v;
  });
}

export function computeBlueprintNodeCacheKey(
  nodeType: string,
  inputs: Record<string, unknown>,
  backendSignature: Record<string, unknown>,
): string {
  return hash(canonicalJson({ nodeType, inputs, backendSignature }));
}

async function readCacheIndex(root: string): Promise<BlueprintCacheIndex> {
  try {
    const raw = await readFile(safePath(root, CACHE_INDEX_FILE), 'utf8');
    const parsed = JSON.parse(raw) as BlueprintCacheIndex;
    if (parsed && parsed.version === 1 && parsed.entries && typeof parsed.entries === 'object') {
      return parsed;
    }
  } catch {}
  return { version: 1, entries: {} };
}

export async function lookupBlueprintCache(
  root: string,
  key: string,
): Promise<BlueprintCacheEntry | undefined> {
  const index = await readCacheIndex(root);
  const entry = index.entries[key];
  if (!entry) return undefined;
  if (entry.asset?.path) {
    const abs = path.resolve(root, entry.asset.path);
    if (!existsSync(abs)) return undefined;
  }
  return structuredClone(entry);
}

export async function storeBlueprintCache(root: string, entry: BlueprintCacheEntry): Promise<void> {
  await mkdir(safePath(root, CACHE_DIR), { recursive: true });
  const index = await readCacheIndex(root);
  index.entries[entry.key] = structuredClone(entry);

  const keys = Object.keys(index.entries);
  if (keys.length > MAX_CACHE_ENTRIES) {
    const sorted = keys.sort((a, b) =>
      index.entries[a].createdAt.localeCompare(index.entries[b].createdAt),
    );
    for (const stale of sorted.slice(0, keys.length - MAX_CACHE_ENTRIES)) {
      delete index.entries[stale];
    }
  }

  await atomicWrite(safePath(root, CACHE_INDEX_FILE), JSON.stringify(index, null, 2) + '\n');
}

export async function blueprintCacheStats(root: string): Promise<{ entries: number }> {
  const index = await readCacheIndex(root);
  return { entries: Object.keys(index.entries).length };
}

export async function clearBlueprintCache(root: string): Promise<void> {
  await rm(safePath(root, CACHE_DIR), { recursive: true, force: true }).catch(() => {});
}
