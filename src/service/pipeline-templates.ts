import { createHash } from 'node:crypto';
import { mkdir, readdir, readFile, rm, writeFile } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { strToU8, strFromU8, unzipSync, zipSync, type Zippable } from 'fflate';
import { z } from 'zod';
import {
  assetSchema,
  sceneSchema,
  sequenceSchema,
  VmotionError,
  type Asset,
  type Operation,
  type Scene,
  type Snapshot,
} from '../core/model.js';
import type { FileEdit } from '../core/file-edits.js';
import {
  flowDocumentSchema,
  flowIdSchema,
  flowNodeSchema,
  scriptSheetItemSchema,
  type FlowDocument,
  type FlowNode,
  type PipelineEpisodeInput,
} from '../core/flow-schema.js';
import {
  compileFlow,
  flowNodesDir,
  isVirtualFlowSceneFile,
  resolveFlowBundle,
} from '../core/flow-compiler.js';
import { defaultFlowPath, writeNodeToBundleFiles } from '../core/flow-edit.js';
import {
  PIPELINE_PACK_FORMAT,
  pipelinePackManifestSchema,
  type PipelinePackFileEntry,
  type PipelinePackManifest,
  type PipelinePackModelRef,
} from '../core/pipeline-pack-schema.js';
import { generativeWorkflowSchema } from '../core/workflow-schema.js';
import { inspectRecipeDependencies, remapRecipeModels } from '../core/workflow-convert.js';
import { applyOperations } from './operations.js';
import { atomicWrite, hash, json, safePath, validateSnapshot } from './project.js';
import { builtinCandidate } from './agent-plans.js';
import { loadObjectInfoCatalog } from './workflow/providers.js';

const VMPACK_LIMITS = {
  archiveBytes: 96 * 1024 * 1024,
  totalBytes: 192 * 1024 * 1024,
  fileBytes: 48 * 1024 * 1024,
  entries: 2048,
} as const;

const zipEpoch = () => new Date(1980, 0, 1, 0, 0, 0);

function sha256Hex(bytes: Uint8Array): string {
  return createHash('sha256').update(bytes).digest('hex');
}

function assertSafeArchiveRelPath(relPath: string): string {
  const clean = relPath.replace(/\\/g, '/');
  if (
    !clean ||
    clean.startsWith('/') ||
    clean.includes('..') ||
    clean.includes(':') ||
    clean.includes('\0')
  ) {
    throw new VmotionError('VMPACK_UNSAFE_PATH', `Unsafe path inside .vmpack archive: "${relPath}"`);
  }
  return clean;
}

export function resolveTemplateLibraryDir(): string {
  const envDir = process.env.VMOTION_TEMPLATE_LIBRARY_DIR?.trim();
  if (envDir) return path.resolve(envDir);
  return path.join(os.homedir(), '.vmotion', 'pipeline-templates');
}

function baseProjectScenes(snapshot: Snapshot): Scene[] {
  return snapshot.scenes.filter((_, i) => !isVirtualFlowSceneFile(snapshot.project.scenes[i]));
}

function resolveTargetFlowPath(
  snapshot: Snapshot,
  flowPathArg?: string,
  sequenceIdArg?: string,
): string {
  if (flowPathArg) return flowPathArg.replace(/\\/g, '/');
  const seq =
    snapshot.sequences.find((s) => s.id === (sequenceIdArg ?? snapshot.project.activeSequence)) ??
    snapshot.sequences.find((s) => Boolean(s.flowSource));
  if (seq?.flowSource) return seq.flowSource;
  throw new VmotionError(
    'FLOW_REQUIRED',
    'Pass flowPath or sequenceId mounted to a flow (e.g. "components/flows/main/flow.json")',
  );
}

function collectTransitiveComponentImports(
  snapshotFiles: Record<string, string>,
  entryRelPath: string,
  collected: Set<string>,
) {
  const norm = entryRelPath.replace(/\\/g, '/');
  if (collected.has(norm) || snapshotFiles[norm] === undefined) return;
  collected.add(norm);
  const src = snapshotFiles[norm];
  const dir = path.posix.dirname(norm);
  const importRegex = /(?:from|import)\s+['"](\.[^'"]+)['"]/g;
  for (const m of src.matchAll(importRegex)) {
    const spec = m[1];
    const resolvedBase = path.posix.normalize(path.posix.join(dir, spec)).replace(/\.(js|jsx|ts|tsx)$/, '');
    for (const ext of ['.tsx', '.ts', '.json']) {
      const candidate = `${resolvedBase}${ext}`;
      if (candidate.startsWith('components/') && snapshotFiles[candidate] !== undefined) {
        collectTransitiveComponentImports(snapshotFiles, candidate, collected);
      }
    }
  }
}

function collectNodeReferences(
  node: FlowNode,
  stripEpisodeContent: boolean,
  out: {
    workflowPaths: Set<string>;
    sceneIds: Set<string>;
    componentPaths: Set<string>;
    themeIds: Set<string>;
    assetIds: Set<string>;
  },
) {
  const includeUnlockedEpisodeMedia = !stripEpisodeContent || node.locked;

  if (node.type === 'style-card') {
    for (const aid of node.referenceAssetIds) out.assetIds.add(aid);
  } else if (node.type === 'voice-profile') {
    if (node.voiceRefAssetId) out.assetIds.add(node.voiceRefAssetId);
    if (node.workflow) out.workflowPaths.add(node.workflow);
  } else if (node.type === 'brand-pack') {
    if (node.themeId) out.themeIds.add(node.themeId);
    if (node.introSceneId) out.sceneIds.add(node.introSceneId);
    if (node.outroSceneId) out.sceneIds.add(node.outroSceneId);
    if (node.watermarkSceneId) out.sceneIds.add(node.watermarkSceneId);
  } else if (node.type === 'sound-bed') {
    out.assetIds.add(node.bed.assetId);
  } else if (node.type === 'media-source') {
    if (includeUnlockedEpisodeMedia) {
      for (const aid of node.assetIds) out.assetIds.add(aid);
    }
  } else if (node.type === 'scene-render') {
    if (node.target.kind === 'scene') out.sceneIds.add(node.target.sceneId);
    else out.componentPaths.add(node.target.source);
  } else if (node.type === 'gen-image' || node.type === 'gen-video' || node.type === 'gen-tts') {
    if (node.engine.workflow) out.workflowPaths.add(node.engine.workflow);
    if (includeUnlockedEpisodeMedia) {
      for (const item of Object.values(node.bakedItems)) {
        out.assetIds.add(item.assetId);
      }
    }
  } else if (node.type === 'shot' || node.type === 'broll-overlay') {
    if (node.visual.kind === 'workflow') {
      out.workflowPaths.add(node.visual.workflow);
      if (node.visual.fallbackSceneId) out.sceneIds.add(node.visual.fallbackSceneId);
      if (includeUnlockedEpisodeMedia && node.visual.bakedAssetId) {
        out.assetIds.add(node.visual.bakedAssetId);
      }
    } else if (node.visual.kind === 'scene') {
      out.sceneIds.add(node.visual.sceneId);
    } else if (node.visual.kind === 'component') {
      out.componentPaths.add(node.visual.source);
    } else if (node.visual.kind === 'asset' && includeUnlockedEpisodeMedia) {
      out.assetIds.add(node.visual.assetId);
    }
    if (node.type === 'shot' && node.voice) {
      if (node.voice.kind === 'tts') {
        if (node.voice.workflow) out.workflowPaths.add(node.voice.workflow);
        if (node.voice.voiceRefAssetId) out.assetIds.add(node.voice.voiceRefAssetId);
        if (includeUnlockedEpisodeMedia && node.voice.bakedAssetId) {
          out.assetIds.add(node.voice.bakedAssetId);
        }
      } else if (node.voice.kind === 'asset' && includeUnlockedEpisodeMedia) {
        out.assetIds.add(node.voice.assetId);
      }
    }
  } else if (node.type === 'transcript-cut' && includeUnlockedEpisodeMedia) {
    out.assetIds.add(node.assetId);
  } else if (node.type === 'beat-cut' && includeUnlockedEpisodeMedia) {
    if (node.soundAssetId) out.assetIds.add(node.soundAssetId);
    for (const it of node.items) {
      if (it.kind === 'scene') out.sceneIds.add(it.refId);
      else if (it.kind === 'asset') out.assetIds.add(it.refId);
    }
  }
}

function sanitizeNodeForTemplate(
  rawNode: FlowNode,
  options: { stripEpisodeContent: boolean; clearScriptText: boolean },
): FlowNode {
  const next = structuredClone(rawNode);
  if (!options.stripEpisodeContent || next.locked) return next;

  if (next.type === 'gen-image' || next.type === 'gen-video' || next.type === 'gen-tts') {
    next.bakedItems = {};
  } else if (next.type === 'shot' || next.type === 'broll-overlay') {
    if (next.visual.kind === 'workflow') {
      delete next.visual.bakedAssetId;
      delete next.visual.bakedHash;
    }
    if (next.type === 'shot' && next.voice?.kind === 'tts') {
      delete next.voice.bakedAssetId;
      delete next.voice.bakedHash;
      delete next.voice.cues;
    }
  } else if (next.type === 'script-sheet' && options.clearScriptText) {
    next.items = [
      scriptSheetItemSchema.parse({
        id: 's01',
        label: '镜头 01',
        prompt: '请填写本期第 1 镜画面主体描述',
        voiceText: '请填写本期第 1 镜旁白台词。',
      }),
    ];
  }
  return flowNodeSchema.parse(next);
}

// ---------------------------------------------------------------------------
// 1. Inspect Local Template Library or a `.vmpack` Archive
// ---------------------------------------------------------------------------

export const flowTemplateInspectSchema = z
  .object({
    templateId: flowIdSchema.optional(),
    packPath: z.string().min(1).max(1000).optional(),
    base64: z.string().max(130_000_000).optional(),
    checkComfyCompatibility: z.boolean().default(true),
  })
  .strict();

function unpackVmpackBytes(rawBytes: Uint8Array): {
  manifest: PipelinePackManifest;
  bundledAssets: Asset[];
  payloadFiles: Map<string, Uint8Array>;
} {
  if (rawBytes.byteLength > VMPACK_LIMITS.archiveBytes) {
    throw new VmotionError(
      'VMPACK_TOO_LARGE',
      `Template archive (${rawBytes.byteLength} B) exceeds ${VMPACK_LIMITS.archiveBytes} B limit`,
    );
  }
  let entries: Record<string, Uint8Array>;
  try {
    entries = unzipSync(rawBytes);
  } catch (e) {
    throw new VmotionError('VMPACK_CORRUPT', `Invalid .vmpack ZIP archive: ${(e as Error).message}`);
  }
  const entryKeys = Object.keys(entries);
  if (entryKeys.length > VMPACK_LIMITS.entries) {
    throw new VmotionError('VMPACK_TOO_LARGE', 'Too many entries in .vmpack archive');
  }
  const manifestBytes = entries['vmpack.json'];
  if (!manifestBytes) {
    throw new VmotionError('VMPACK_INVALID', 'Missing vmpack.json manifest at root of .vmpack');
  }
  const manifest = pipelinePackManifestSchema.parse(JSON.parse(strFromU8(manifestBytes)));

  let bundledAssets: Asset[] = [];
  if (entries['bundle-assets.json']) {
    const rawAssets = JSON.parse(strFromU8(entries['bundle-assets.json']));
    bundledAssets = z.array(assetSchema).parse(rawAssets);
  }

  let totalBytes = 0;
  const payloadFiles = new Map<string, Uint8Array>();
  for (const fEntry of manifest.files) {
    const safeRel = assertSafeArchiveRelPath(fEntry.path);
    const zipKey = `files/${safeRel}`;
    const fileBytes = entries[zipKey];
    if (!fileBytes) {
      throw new VmotionError(
        'VMPACK_CORRUPT',
        `Missing declared file "${safeRel}" inside .vmpack archive`,
      );
    }
    if (fileBytes.byteLength > VMPACK_LIMITS.fileBytes) {
      throw new VmotionError('VMPACK_TOO_LARGE', `Entry "${safeRel}" exceeds per-file limit`);
    }
    totalBytes += fileBytes.byteLength;
    if (totalBytes > VMPACK_LIMITS.totalBytes) {
      throw new VmotionError('VMPACK_TOO_LARGE', 'Unpacked .vmpack total size exceeds limit');
    }
    const actualSha = sha256Hex(fileBytes);
    if (actualSha !== fEntry.sha256) {
      throw new VmotionError(
        'VMPACK_CHECKSUM_MISMATCH',
        `SHA-256 mismatch for "${safeRel}" in .vmpack`,
      );
    }
    payloadFiles.set(safeRel, fileBytes);
  }

  return { manifest, bundledAssets, payloadFiles };
}

async function readPackSourceBytes(
  root: string,
  opts: { templateId?: string; packPath?: string; base64?: string },
): Promise<Uint8Array> {
  if (opts.base64) {
    return new Uint8Array(Buffer.from(opts.base64, 'base64'));
  }
  if (opts.templateId) {
    const libFile = path.join(resolveTemplateLibraryDir(), `${opts.templateId}.vmpack`);
    try {
      return new Uint8Array(await readFile(libFile));
    } catch {
      throw new VmotionError(
        'TEMPLATE_NOT_FOUND',
        `Series template "${opts.templateId}" was not found in local library (${resolveTemplateLibraryDir()})`,
        { templateId: opts.templateId },
      );
    }
  }
  if (opts.packPath) {
    const resolved = path.isAbsolute(opts.packPath)
      ? opts.packPath
      : path.resolve(root, opts.packPath);
    return new Uint8Array(await readFile(resolved));
  }
  throw new VmotionError(
    'TEMPLATE_SOURCE_REQUIRED',
    'Specify templateId (from local library), packPath (.vmpack), or base64',
  );
}

export async function flowTemplateInspect(root: string, snapshot: Snapshot, raw: unknown) {
  const req = flowTemplateInspectSchema.parse(raw ?? {});

  // List Local Series Template Library when no specific pack is requested
  if (!req.templateId && !req.packPath && !req.base64) {
    const libDir = resolveTemplateLibraryDir();
    let files: string[] = [];
    try {
      files = await readdir(libDir);
    } catch {
      return { libraryDir: libDir, templates: [] };
    }
    const templates: Array<{
      id: string;
      name: string;
      version: string;
      description?: string;
      tags: string[];
      isGraph: boolean;
      nodeCount: number;
      edgeCount: number;
      episodeInputCount: number;
      lockedAssetCount: number;
      requiredModelCount: number;
      contentHash: string;
      packFile: string;
    }> = [];

    for (const f of files.filter((x) => x.endsWith('.vmpack')).sort()) {
      const stem = f.slice(0, -'.vmpack'.length);
      const metaPath = path.join(libDir, `${stem}.meta.json`);
      try {
        const metaRaw = JSON.parse(await readFile(metaPath, 'utf8')) as PipelinePackManifest;
        templates.push({
          id: metaRaw.id,
          name: metaRaw.name,
          version: metaRaw.version,
          ...(metaRaw.description ? { description: metaRaw.description } : {}),
          tags: metaRaw.tags,
          isGraph: metaRaw.isGraph,
          nodeCount: metaRaw.nodeCount,
          edgeCount: metaRaw.edgeCount,
          episodeInputCount: metaRaw.episodeInputs.length,
          lockedAssetCount: metaRaw.lockedAssetIds.length,
          requiredModelCount: metaRaw.requiredModels.length,
          contentHash: metaRaw.contentHash,
          packFile: path.join(libDir, f),
        });
      } catch {
        try {
          const bytes = new Uint8Array(await readFile(path.join(libDir, f)));
          const { manifest } = unpackVmpackBytes(bytes);
          templates.push({
            id: manifest.id,
            name: manifest.name,
            version: manifest.version,
            ...(manifest.description ? { description: manifest.description } : {}),
            tags: manifest.tags,
            isGraph: manifest.isGraph,
            nodeCount: manifest.nodeCount,
            edgeCount: manifest.edgeCount,
            episodeInputCount: manifest.episodeInputs.length,
            lockedAssetCount: manifest.lockedAssetIds.length,
            requiredModelCount: manifest.requiredModels.length,
            contentHash: manifest.contentHash,
            packFile: path.join(libDir, f),
          });
        } catch {}
      }
    }

    return {
      libraryDir: libDir,
      templates,
    };
  }

  const rawBytes = await readPackSourceBytes(root, req);
  const { manifest, bundledAssets } = unpackVmpackBytes(rawBytes);

  let compatibility:
    | {
        catalogSource: string;
        missingClassTypes: string[];
        availableModelOptions: Record<string, string[]>;
      }
    | undefined;

  if (req.checkComfyCompatibility && manifest.requiredClassTypes.length > 0) {
    const { signatures, source } = await loadObjectInfoCatalog(root, {
      snapshotFiles: snapshot.files,
    });
    const hasCatalog = Object.keys(signatures).length > 8;
    const missingClassTypes = hasCatalog
      ? manifest.requiredClassTypes.filter(
          (ct) =>
            !ct.startsWith('vmotion.') &&
            ct !== 'http.LocalModel' &&
            ct !== 'inbox.AgentGen' &&
            !signatures[ct],
        )
      : [];
    const availableModelOptions: Record<string, string[]> = {};
    for (const m of manifest.requiredModels) {
      const sig = signatures[m.classType];
      const port = sig?.inputs.find((p) => p.name === m.inputName);
      if (port?.widget?.options?.length) {
        availableModelOptions[`${m.classType}.${m.inputName}`] = port.widget.options.slice(0, 50);
      }
    }
    compatibility = {
      catalogSource: source,
      missingClassTypes,
      availableModelOptions,
    };
  }

  return {
    manifest,
    bundledAssets: bundledAssets.map((a) => ({
      id: a.id,
      name: a.name,
      type: a.type,
      path: a.path,
    })),
    ...(compatibility ? { compatibility } : {}),
  };
}

// ---------------------------------------------------------------------------
// 2. Export `.vmpack` / Manage Local Series Template Library
// ---------------------------------------------------------------------------

export const flowTemplateExportSchema = z
  .object({
    action: z.enum(['export', 'deleteLibrary']).default('export'),
    flowPath: z.string().min(1).max(300).optional(),
    sequenceId: z.string().min(1).max(200).optional(),
    templateId: flowIdSchema.optional(),
    name: z.string().min(1).max(240).optional(),
    version: z.string().min(1).max(64).default('1.0.0'),
    description: z.string().max(2000).optional(),
    tags: z.array(z.string().min(1).max(64)).max(24).default([]),
    stripEpisodeContent: z.boolean().default(true),
    clearScriptText: z.boolean().default(false),
    output: z.string().min(1).max(1000).optional(),
    saveToLibrary: z.boolean().default(true),
    base64: z.boolean().default(false),
  })
  .strict();

export async function flowTemplateExport(root: string, snapshot: Snapshot, raw: unknown) {
  const req = flowTemplateExportSchema.parse(raw ?? {});

  if (req.action === 'deleteLibrary') {
    if (!req.templateId) {
      throw new VmotionError('TEMPLATE_ID_REQUIRED', 'deleteLibrary requires templateId');
    }
    const libDir = resolveTemplateLibraryDir();
    await rm(path.join(libDir, `${req.templateId}.vmpack`), { force: true });
    await rm(path.join(libDir, `${req.templateId}.meta.json`), { force: true });
    return { deleted: true, templateId: req.templateId, libraryDir: libDir };
  }

  const targetFlowPath = resolveTargetFlowPath(snapshot, req.flowPath, req.sequenceId);
  const baseScenes = baseProjectScenes(snapshot);
  const bundle = resolveFlowBundle(snapshot.files, targetFlowPath, snapshot.project, baseScenes);

  const refs = {
    workflowPaths: new Set<string>(),
    sceneIds: new Set<string>(),
    componentPaths: new Set<string>(),
    themeIds: new Set<string>(),
    assetIds: new Set<string>(),
  };
  if (bundle.document.soundBed?.assetId) {
    refs.assetIds.add(bundle.document.soundBed.assetId);
  }

  const textPayloads = new Map<string, string>();
  const sanitizedDoc: FlowDocument = structuredClone(bundle.document);
  delete sanitizedDoc.templateOrigin;

  if (bundle.split) {
    for (const [nodeId, entry] of bundle.entries.entries()) {
      collectNodeReferences(entry.rawNode, req.stripEpisodeContent, refs);
      const cleanNode = sanitizeNodeForTemplate(entry.rawNode, {
        stripEpisodeContent: req.stripEpisodeContent,
        clearScriptText: req.clearScriptText,
      });
      textPayloads.set(`${bundle.nodesDir}/${nodeId}.json`, json(cleanNode));
    }
    delete sanitizedDoc.nodes;
    textPayloads.set(bundle.flowPath, json(flowDocumentSchema.parse(sanitizedDoc)));
  } else {
    const inlineNodes: Record<string, FlowNode> = {};
    for (const [nodeId, entry] of bundle.entries.entries()) {
      collectNodeReferences(entry.rawNode, req.stripEpisodeContent, refs);
      inlineNodes[nodeId] = sanitizeNodeForTemplate(entry.rawNode, {
        stripEpisodeContent: req.stripEpisodeContent,
        clearScriptText: req.clearScriptText,
      });
    }
    sanitizedDoc.nodes = inlineNodes;
    textPayloads.set(bundle.flowPath, json(flowDocumentSchema.parse(sanitizedDoc)));
  }

  // Referenced workflows + model/class extraction
  const classTypeSet = new Set<string>();
  const requiredModels: PipelinePackModelRef[] = [];
  for (const wfPath of [...refs.workflowPaths].sort()) {
    const wfText = snapshot.files[wfPath];
    if (wfText === undefined) continue;
    textPayloads.set(wfPath, wfText);
    try {
      const wf = generativeWorkflowSchema.parse(JSON.parse(wfText));
      const dep = inspectRecipeDependencies(wf);
      for (const ct of dep.classTypes) classTypeSet.add(ct);
      for (const m of dep.models) {
        requiredModels.push({
          workflowPath: wfPath,
          nodeId: m.nodeId,
          classType: m.classType,
          inputName: m.inputName,
          filename: m.filename,
        });
      }
    } catch {}
  }

  // Referenced scenes (e.g. brand-pack intro/outro/watermark or custom scene-render nodes)
  for (const sceneId of [...refs.sceneIds].sort()) {
    const sceneIdx = snapshot.scenes.findIndex((s) => s.id === sceneId);
    if (sceneIdx < 0) continue;
    const sceneFile = snapshot.project.scenes[sceneIdx];
    if (!sceneFile || isVirtualFlowSceneFile(sceneFile)) continue;
    const sceneObj = snapshot.scenes[sceneIdx];
    textPayloads.set(sceneFile, snapshot.files[sceneFile] ?? json(sceneObj));
    for (const n of sceneObj.nodes) {
      if (n.assetId) refs.assetIds.add(n.assetId);
      if (n.component) refs.componentPaths.add(n.component);
      if (n.type === 'component' && n.source) refs.componentPaths.add(n.source);
    }
  }

  // Referenced TSX/TS components (with transitive local imports)
  const resolvedComponents = new Set<string>();
  for (const comp of refs.componentPaths) {
    collectTransitiveComponentImports(snapshot.files, comp, resolvedComponents);
  }
  for (const compFile of [...resolvedComponents].sort()) {
    textPayloads.set(compFile, snapshot.files[compFile]);
  }

  // Referenced theme JSON files
  for (const themeId of [...refs.themeIds].sort()) {
    const themePath = `components/themes/${themeId}.json`;
    if (snapshot.files[themePath] !== undefined) {
      textPayloads.set(themePath, snapshot.files[themePath]);
    }
  }

  // Referenced locked/structural binary assets
  const binaryPayloads = new Map<string, Uint8Array>();
  const bundledAssets: Asset[] = [];
  for (const assetId of [...refs.assetIds].sort()) {
    const asset = snapshot.project.assets.find((a) => a.id === assetId);
    if (!asset) continue;
    const absAsset = safePath(root, asset.path);
    const bytes = new Uint8Array(await readFile(absAsset));
    const normRel = assertSafeArchiveRelPath(asset.path);
    binaryPayloads.set(normRel, bytes);
    bundledAssets.push(structuredClone(asset));
  }

  const allPaths = [
    ...[...textPayloads.keys()].map(assertSafeArchiveRelPath),
    ...[...binaryPayloads.keys()].map(assertSafeArchiveRelPath),
  ].sort((a, b) => a.localeCompare(b, 'en'));

  const zipTree: Zippable = {};
  const fileEntries: PipelinePackFileEntry[] = [];
  for (const rel of allPaths) {
    const bytes = binaryPayloads.get(rel) ?? strToU8(textPayloads.get(rel)!);
    fileEntries.push({
      path: rel,
      sha256: sha256Hex(bytes),
      bytes: bytes.byteLength,
    });
    zipTree[`files/${rel}`] = [bytes, { level: 6, mtime: zipEpoch() }];
  }

  if (bundledAssets.length > 0) {
    zipTree['bundle-assets.json'] = [
      strToU8(json(bundledAssets)),
      { level: 6, mtime: zipEpoch() },
    ];
  }

  const tplId = req.templateId ?? bundle.document.id;
  const tplName = req.name ?? bundle.document.name;
  const contentHash = sha256Hex(
    strToU8(
      JSON.stringify([
        tplId,
        req.version,
        fileEntries.map((f) => [f.path, f.sha256]),
      ]),
    ),
  ).slice(0, 32);

  const manifest: PipelinePackManifest = pipelinePackManifestSchema.parse({
    format: PIPELINE_PACK_FORMAT,
    id: tplId,
    name: tplName,
    version: req.version,
    ...(req.description ? { description: req.description } : {}),
    tags: req.tags,
    sourceFlowId: bundle.document.id,
    sourceFlowPath: bundle.flowPath,
    isGraph: bundle.isGraph,
    nodeCount: bundle.entries.size,
    edgeCount: bundle.document.edges.length,
    episodeInputs: bundle.document.episodeInputs,
    requiredClassTypes: [...classTypeSet].sort(),
    requiredModels,
    lockedAssetIds: bundledAssets.map((a) => a.id),
    files: fileEntries,
    contentHash,
  });

  zipTree['vmpack.json'] = [strToU8(json(manifest)), { level: 6, mtime: zipEpoch() }];
  const archiveBytes = zipSync(zipTree, { level: 6, mtime: zipEpoch() });

  let outputPath: string | undefined;
  if (req.output) {
    outputPath = path.isAbsolute(req.output) ? req.output : path.resolve(root, req.output);
    await mkdir(path.dirname(outputPath), { recursive: true });
    await writeFile(outputPath, archiveBytes);
  }

  let libraryPath: string | undefined;
  if (req.saveToLibrary) {
    const libDir = resolveTemplateLibraryDir();
    await mkdir(libDir, { recursive: true });
    libraryPath = path.join(libDir, `${manifest.id}.vmpack`);
    await writeFile(libraryPath, archiveBytes);
    await atomicWrite(path.join(libDir, `${manifest.id}.meta.json`), json(manifest));
  }

  return {
    exported: true,
    templateId: manifest.id,
    name: manifest.name,
    version: manifest.version,
    contentHash: manifest.contentHash,
    bytes: archiveBytes.byteLength,
    fileCount: fileEntries.length,
    lockedAssetCount: bundledAssets.length,
    requiredModels: manifest.requiredModels,
    episodeInputs: manifest.episodeInputs,
    ...(outputPath ? { outputPath } : {}),
    ...(libraryPath ? { libraryPath } : {}),
    ...(req.base64 ? { base64: Buffer.from(archiveBytes).toString('base64') } : {}),
  };
}

// ---------------------------------------------------------------------------
// 3. Import `.vmpack` or Fill Episode Content (`flow_template_plan`, 1-step Undo)
// ---------------------------------------------------------------------------

function applyEpisodeValuesToFlowFiles(
  files: Record<string, string>,
  flowPath: string,
  episodeInputs: PipelineEpisodeInput[],
  episodeValues: Record<string, unknown>,
): { nextFiles: Record<string, string>; appliedKeys: string[] } {
  const nextFiles = { ...files };
  const appliedKeys: string[] = [];
  if (Object.keys(episodeValues).length === 0) return { nextFiles, appliedKeys };

  const rawDoc = flowDocumentSchema.parse(JSON.parse(nextFiles[flowPath]));
  const inputsToUse = episodeInputs.length > 0 ? episodeInputs : rawDoc.episodeInputs;
  const split = !rawDoc.nodes;
  const nDir = flowNodesDir(flowPath);

  for (const [key, rawVal] of Object.entries(episodeValues)) {
    const spec = inputsToUse.find((inp) => inp.key === key);
    if (!spec) {
      // Fallback: if key matches a Flow variable or `episodeScript` on `ep-script`
      if (
        typeof rawVal === 'string' ||
        typeof rawVal === 'number' ||
        typeof rawVal === 'boolean'
      ) {
        rawDoc.variables = { ...rawDoc.variables, [key]: rawVal };
        appliedKeys.push(key);
      }
      continue;
    }

    const nodeFile = split ? `${nDir}/${spec.nodeId}.json` : undefined;
    const targetNodeRaw = split
      ? nodeFile && nextFiles[nodeFile]
        ? JSON.parse(nextFiles[nodeFile])
        : undefined
      : rawDoc.nodes?.[spec.nodeId];
    if (!targetNodeRaw) continue;

    const clonedNode = structuredClone(targetNodeRaw) as Record<string, unknown>;
    if (spec.kind === 'script-items' && Array.isArray(rawVal)) {
      clonedNode[spec.field] = z.array(scriptSheetItemSchema).min(1).max(500).parse(rawVal);
    } else if (spec.kind === 'asset-list' && Array.isArray(rawVal)) {
      clonedNode[spec.field] = z.array(z.string().min(1).max(200)).parse(rawVal);
    } else {
      clonedNode[spec.field] = rawVal;
    }

    const validatedNode = flowNodeSchema.parse(clonedNode);
    if (split && nodeFile) {
      nextFiles[nodeFile] = json(validatedNode);
    } else if (rawDoc.nodes) {
      rawDoc.nodes[spec.nodeId] = validatedNode;
    }
    appliedKeys.push(key);
  }

  nextFiles[flowPath] = json(flowDocumentSchema.parse(rawDoc));
  return { nextFiles, appliedKeys };
}

const rawTemplatePlanActionSchema = z.discriminatedUnion('op', [
  z
    .object({
      op: z.literal('import'),
      templateId: flowIdSchema.optional(),
      packPath: z.string().min(1).max(1000).optional(),
      base64: z.string().max(130_000_000).optional(),
      flowId: flowIdSchema.optional(),
      name: z.string().min(1).max(240).optional(),
      mountSequenceId: z.string().min(1).max(200).optional(),
      overwrite: z.boolean().default(true),
      modelRemap: z.record(z.string().min(1).max(300)).default({}),
      episodeValues: z.record(z.unknown()).default({}),
    })
    .strict(),
  z
    .object({
      op: z.literal('fillEpisode'),
      flowPath: z.string().min(1).max(300).optional(),
      sequenceId: z.string().min(1).max(200).optional(),
      episodeValues: z.record(z.unknown()),
      clearUnlockedBakes: z.boolean().default(false),
    })
    .strict(),
]);

export const flowTemplatePlanActionSchema = rawTemplatePlanActionSchema as unknown as z.ZodType<
  z.output<typeof rawTemplatePlanActionSchema>,
  z.ZodTypeDef,
  z.input<typeof rawTemplatePlanActionSchema>
>;

export const flowTemplatePlanSchema = z
  .object({
    action: flowTemplatePlanActionSchema,
    inline: z.boolean().default(false),
  })
  .strict();

export async function flowTemplatePlan(root: string, snapshot: Snapshot, raw: unknown) {
  const req = flowTemplatePlanSchema.parse(raw ?? {});
  const act = req.action;
  const operations: Operation[] = [];
  let nextFiles: Record<string, string> = { ...snapshot.files };
  let targetFlowPath = '';
  let summary = '';
  let remappedModelsCount = 0;
  let appliedEpisodeKeys: string[] = [];

  if (act.op === 'import') {
    const rawBytes = await readPackSourceBytes(root, act);
    const { manifest, bundledAssets, payloadFiles } = unpackVmpackBytes(rawBytes);

    const targetFlowId = act.flowId ?? manifest.id;
    const srcFlowPath = manifest.sourceFlowPath;
    const srcNodesPrefix = `${flowNodesDir(srcFlowPath)}/`;
    const srcIsSplit = [...payloadFiles.keys()].some((p) => p.startsWith(srcNodesPrefix));
    targetFlowPath = defaultFlowPath(targetFlowId, srcIsSplit);
    const dstNodesPrefix = `${flowNodesDir(targetFlowPath)}/`;

    if (snapshot.files[targetFlowPath] !== undefined && !act.overwrite) {
      throw new VmotionError(
        'DUPLICATE_ID',
        `Flow "${targetFlowPath}" already exists (pass overwrite: true or a new flowId)`,
        { flowPath: targetFlowPath },
      );
    }

    // 1. Copy bundled binary assets onto disk & register Asset entries
    const nextAssets = structuredClone(snapshot.project.assets);
    let assetsMutated = false;
    const binaryAssetRelSet = new Set(bundledAssets.map((a) => assertSafeArchiveRelPath(a.path)));

    for (const asset of bundledAssets) {
      const origRel = assertSafeArchiveRelPath(asset.path);
      const bytes = payloadFiles.get(origRel);
      if (!bytes) continue;

      const existingIdx = nextAssets.findIndex((a) => a.id === asset.id);
      let destRel = origRel;
      if (
        existingIdx < 0 &&
        nextAssets.some((a) => a.path === origRel && a.fingerprint !== asset.fingerprint)
      ) {
        destRel = `assets/tpl-${manifest.id}/${path.posix.basename(origRel)}`;
      }
      const destAbs = safePath(root, destRel);
      await mkdir(path.dirname(destAbs), { recursive: true });
      await writeFile(destAbs, bytes);

      const finalAsset = assetSchema.parse({ ...asset, path: destRel, managed: true });
      if (existingIdx >= 0) {
        nextAssets[existingIdx] = finalAsset;
        assetsMutated = true;
      } else {
        operations.push({ type: 'addAsset', asset: finalAsset });
        nextAssets.push(finalAsset);
      }
    }
    if (assetsMutated) {
      operations.push({ type: 'updateProject', patch: { assets: nextAssets } });
    }

    // 2. Materialize text files (flow, capsules, workflows with modelRemap, scenes, TSX, themes)
    const addedScenes: Array<{ file: string; scene: Scene }> = [];

    for (const [rel, bytes] of payloadFiles.entries()) {
      if (binaryAssetRelSet.has(rel)) continue;
      const text = strFromU8(bytes);

      if (rel === srcFlowPath) {
        const doc = flowDocumentSchema.parse(JSON.parse(text));
        doc.id = targetFlowId;
        doc.name = act.name ?? manifest.name;
        doc.templateOrigin = {
          id: manifest.id,
          name: manifest.name,
          version: manifest.version,
          contentHash: manifest.contentHash,
          importedAt: new Date().toISOString(),
        };
        nextFiles[targetFlowPath] = json(doc);
      } else if (rel.startsWith(srcNodesPrefix)) {
        const subName = rel.slice(srcNodesPrefix.length);
        const parsedNode = flowNodeSchema.parse(JSON.parse(text));
        nextFiles[`${dstNodesPrefix}${subName}`] = json(parsedNode);
      } else if (rel.endsWith('.workflow.json')) {
        let wf = generativeWorkflowSchema.parse(JSON.parse(text));
        if (Object.keys(act.modelRemap).length > 0) {
          const r = remapRecipeModels(wf, act.modelRemap);
          wf = r.workflow;
          remappedModelsCount += r.replacedCount;
        }
        nextFiles[rel] = json(wf);
      } else if (rel.startsWith('scenes/') && rel.endsWith('.json')) {
        const parsedScene = sceneSchema.parse(JSON.parse(text));
        const existingSceneIdx = snapshot.scenes.findIndex((s) => s.id === parsedScene.id);
        if (existingSceneIdx < 0) {
          addedScenes.push({ file: rel, scene: parsedScene });
        } else {
          const existingFile = snapshot.project.scenes[existingSceneIdx];
          nextFiles[existingFile] = json(parsedScene);
        }
      } else {
        nextFiles[rel] = text;
      }
    }

    for (const s of addedScenes) {
      operations.push({ type: 'addScene', scene: s.scene });
    }

    // 3. Apply initial episodeValues if supplied
    if (Object.keys(act.episodeValues).length > 0) {
      const filled = applyEpisodeValuesToFlowFiles(
        nextFiles,
        targetFlowPath,
        manifest.episodeInputs,
        act.episodeValues,
      );
      nextFiles = filled.nextFiles;
      appliedEpisodeKeys = filled.appliedKeys;
    }

    // 4. Mount onto target sequence if requested
    if (act.mountSequenceId) {
      const seqIdx = snapshot.sequences.findIndex((s) => s.id === act.mountSequenceId);
      if (seqIdx < 0) {
        throw new VmotionError(
          'MISSING_SEQUENCE',
          `Sequence "${act.mountSequenceId}" does not exist`,
          { sequenceId: act.mountSequenceId },
        );
      }
      const seqFile = snapshot.project.sequences[seqIdx];
      const diskSeq = sequenceSchema.parse(JSON.parse(nextFiles[seqFile]));
      nextFiles[seqFile] = json({ ...diskSeq, flowSource: targetFlowPath });
    }

    summary = `Imported series template "${manifest.name}" (${manifest.id}@${manifest.version}) -> ${targetFlowPath}`;
  } else {
    targetFlowPath = resolveTargetFlowPath(snapshot, act.flowPath, act.sequenceId);
    const baseScenes = baseProjectScenes(snapshot);
    const bundle = resolveFlowBundle(snapshot.files, targetFlowPath, snapshot.project, baseScenes);

    const filled = applyEpisodeValuesToFlowFiles(
      nextFiles,
      targetFlowPath,
      bundle.document.episodeInputs,
      act.episodeValues,
    );
    nextFiles = filled.nextFiles;
    appliedEpisodeKeys = filled.appliedKeys;

    if (act.clearUnlockedBakes) {
      const updatedBundle = resolveFlowBundle(
        nextFiles,
        targetFlowPath,
        snapshot.project,
        baseScenes,
      );
      for (const entry of updatedBundle.entries.values()) {
        if (entry.rawNode.locked) continue;
        if (
          entry.rawNode.type === 'gen-image' ||
          entry.rawNode.type === 'gen-video' ||
          entry.rawNode.type === 'gen-tts'
        ) {
          if (Object.keys(entry.rawNode.bakedItems).length > 0) {
            const cleared = { ...entry.rawNode, bakedItems: {} };
            nextFiles = writeNodeToBundleFiles(nextFiles, targetFlowPath, cleared).files;
          }
        }
      }
    }

    summary = `Filled episode inputs (${appliedEpisodeKeys.join(', ') || 'none'}) on ${targetFlowPath}`;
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
  if (edits.length > 0) {
    operations.push({ type: 'editFiles', edits });
  }

  if (operations.length === 0) {
    throw new VmotionError('NO_CHANGES', 'Template plan produced no project changes');
  }

  const candidateSnapshot = applyOperations(root, snapshot, operations);
  const diagnostics = await validateSnapshot(root, candidateSnapshot);
  const errors = diagnostics.filter((d) => d.severity === 'error');
  if (errors.length > 0) {
    throw new VmotionError(
      'VALIDATION_FAILED',
      `Template candidate failed validation: ${errors.map((d) => `${d.code}: ${d.message}`).join('; ')}`,
      errors,
    );
  }

  const afterBaseScenes = baseProjectScenes(candidateSnapshot);
  const afterBundle = resolveFlowBundle(
    candidateSnapshot.files,
    targetFlowPath,
    candidateSnapshot.project,
    afterBaseScenes,
  );
  const afterCompiled = compileFlow(afterBundle, {
    project: candidateSnapshot.project,
    scenes: afterBaseScenes,
    files: candidateSnapshot.files,
  });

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
      action: act.op,
      flowPath: targetFlowPath,
      summary,
      durationFrames: afterCompiled.durationFrames,
      durationSeconds: afterCompiled.durationSeconds,
      remappedModelsCount,
      appliedEpisodeKeys,
      changedFiles: edits.map((e) => e.path),
    },
  );
}
