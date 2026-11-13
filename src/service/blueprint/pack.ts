import { mkdir, readFile, stat, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { strToU8, unzipSync, zipSync, type Zippable } from 'fflate';
import { z } from 'zod';
import { VmotionError, type Asset, type Operation, type Snapshot } from '../../core/model.js';
import {
  blueprintDocumentSchema,
  blueprintExternalDependencies,
  type BlueprintDocument,
} from '../../core/blueprint/index.js';
import { atomicWrite, hash, safePath } from '../../platform/project-files.js';

export const VMBP_FORMAT = 'vmotion-blueprint-pack';
const zipTime = () => new Date(1980, 0, 1, 0, 0, 0);

const PACK_LIMITS = {
  archiveBytes: 64 * 1024 * 1024,
  totalBytes: 128 * 1024 * 1024,
  entries: 1024,
};

export const vmbpManifestSchema = z
  .object({
    format: z.literal(VMBP_FORMAT),
    version: z.literal(1),
    packId: z.string().min(1).max(160),
    name: z.string().min(1).max(200),
    description: z.string().max(1000).optional(),
    entryBlueprint: z.string().min(1).max(320),
    scope: z.enum(['film', 'component', 'macro']),
    publicVariables: z.array(
      z
        .object({
          name: z.string(),
          label: z.string().optional(),
          type: z.string(),
          isArray: z.boolean(),
          defaultValue: z.unknown().optional(),
          category: z.string().optional(),
        })
        .strict(),
    ),
    files: z.array(
      z
        .object({
          path: z.string().min(1).max(360),
          sha256: z.string().length(64),
          bytes: z.number().int().nonnegative(),
        })
        .strict(),
    ),
    assets: z.array(
      z
        .object({
          id: z.string().min(1).max(200),
          name: z.string().min(1).max(200),
          type: z.enum(['image', 'video', 'audio', 'font', 'drawing']),
          archiveEntry: z.string().min(1).max(360),
          sha256: z.string().length(64),
          bytes: z.number().int().nonnegative(),
          metadata: z.record(z.unknown()).default({}),
        })
        .strict(),
    ),
    digest: z.string().length(64),
  })
  .strict();

export type VmbpManifest = z.infer<typeof vmbpManifestSchema>;

function sanitizeBlueprintForExport(
  doc: BlueprintDocument,
  lockedIds: Set<string>,
): BlueprintDocument {
  const clean = structuredClone(doc);
  for (const g of clean.graphs) {
    for (const n of g.nodes) {
      if (n.backend?.providerId) {
        // Strip local machine provider IDs while keeping backend mode & pinBindings portable
        delete n.backend.providerId;
      }
      if (n.preview && (!n.preview.assetId || !lockedIds.has(n.preview.assetId))) {
        delete n.preview;
      }
    }
  }
  return clean;
}

export async function exportBlueprintPack(
  root: string,
  snapshot: Snapshot,
  blueprintFile: string,
  outputPath: string,
  options: { saveToLibrary?: boolean } = {},
): Promise<{ outputPath: string; bytes: number; manifest: VmbpManifest; libraryPath?: string }> {
  const raw = snapshot.files[blueprintFile];
  if (!raw) {
    throw new VmotionError('BLUEPRINT_NOT_FOUND', `找不到蓝图文件: ${blueprintFile}`);
  }
  const rootDoc = blueprintDocumentSchema.parse(JSON.parse(raw));

  // Discover full component/blueprint closure
  const visitedFiles = new Set<string>();
  const lockedAssetIds = new Set<string>(rootDoc.lockedAssetIds);
  const queue = [blueprintFile];

  while (queue.length > 0) {
    const cur = queue.shift()!;
    if (visitedFiles.has(cur) || !Object.hasOwn(snapshot.files, cur)) continue;
    visitedFiles.add(cur);
    if (cur.endsWith('.json')) {
      try {
        const parsed = blueprintDocumentSchema.parse(JSON.parse(snapshot.files[cur]));
        for (const aid of parsed.lockedAssetIds) lockedAssetIds.add(aid);
        for (const dep of blueprintExternalDependencies(parsed)) {
          if (!visitedFiles.has(dep) && Object.hasOwn(snapshot.files, dep)) queue.push(dep);
        }
      } catch {}
    }
  }

  const zipEntries: Zippable = {};
  const manifestFiles: VmbpManifest['files'] = [];
  for (const relFile of [...visitedFiles].sort((a, b) => a.localeCompare(b, 'en'))) {
    let text = snapshot.files[relFile];
    if (relFile.endsWith('.json')) {
      try {
        const bp = blueprintDocumentSchema.parse(JSON.parse(text));
        text = JSON.stringify(sanitizeBlueprintForExport(bp, lockedAssetIds), null, 2) + '\n';
      } catch {}
    }
    const bytes = strToU8(text);
    zipEntries[`files/${relFile}`] = [bytes, { level: 6, mtime: zipTime() }];
    manifestFiles.push({
      path: relFile,
      sha256: hash(Buffer.from(bytes)),
      bytes: bytes.byteLength,
    });
  }

  const manifestAssets: VmbpManifest['assets'] = [];
  for (const assetId of [...lockedAssetIds].sort((a, b) => a.localeCompare(b, 'en'))) {
    const asset = snapshot.project.assets.find((a) => a.id === assetId);
    if (!asset || asset.soundSource) continue;
    const absPath = path.resolve(root, asset.path);
    const data = await readFile(absPath);
    const ext = path.extname(asset.path) || '.bin';
    const archiveEntry = `assets/${asset.id.replace(/[^\w-]/g, '_')}${ext}`;
    zipEntries[archiveEntry] = [new Uint8Array(data), { level: 6, mtime: zipTime() }];
    manifestAssets.push({
      id: asset.id,
      name: asset.name,
      type: asset.type,
      archiveEntry,
      sha256: hash(data),
      bytes: data.byteLength,
      metadata: asset.metadata,
    });
  }

  const digest = hash(
    JSON.stringify({
      entryBlueprint: blueprintFile,
      files: manifestFiles.map((f) => [f.path, f.sha256]),
      assets: manifestAssets.map((a) => [a.id, a.sha256]),
    }),
  );

  const manifest: VmbpManifest = {
    format: VMBP_FORMAT,
    version: 1,
    packId: rootDoc.id,
    name: rootDoc.name,
    description: rootDoc.description,
    entryBlueprint: blueprintFile,
    scope: rootDoc.scope,
    publicVariables: rootDoc.variables
      .filter((v) => v.instanceEditable)
      .map((v) => ({
        name: v.name,
        label: v.label,
        type: v.type,
        isArray: v.isArray,
        defaultValue: v.defaultValue,
        category: v.category,
      })),
    files: manifestFiles,
    assets: manifestAssets,
    digest,
  };

  zipEntries['vmbp.json'] = [
    strToU8(JSON.stringify(manifest, null, 2) + '\n'),
    { level: 6, mtime: zipTime() },
  ];

  const zipped = Buffer.from(zipSync(zipEntries));
  const resolvedOut = path.isAbsolute(outputPath) ? outputPath : safePath(root, outputPath);
  await mkdir(path.dirname(resolvedOut), { recursive: true });
  await atomicWrite(resolvedOut, zipped);

  let libraryPath: string | undefined;
  if (options.saveToLibrary) {
    libraryPath = safePath(root, `.vmotion/blueprint-templates/${rootDoc.id}.vmbp`);
    await mkdir(path.dirname(libraryPath), { recursive: true });
    await atomicWrite(libraryPath, zipped);
  }

  return {
    outputPath: resolvedOut,
    bytes: zipped.byteLength,
    manifest,
    libraryPath,
  };
}

function assertSafeRelativeEntry(rel: string) {
  const normalized = path.posix.normalize(rel).replace(/^\/+/, '');
  if (!normalized || normalized.startsWith('..') || normalized.includes('/../') || path.isAbsolute(rel)) {
    throw new VmotionError('VMBP_UNSAFE_PATH', `Unsafe archive path in .vmbp: ${rel}`);
  }
}

export async function inspectBlueprintPack(archivePath: string): Promise<VmbpManifest> {
  const info = await stat(archivePath);
  if (info.size > PACK_LIMITS.archiveBytes) {
    throw new VmotionError('VMBP_TOO_LARGE', '.vmbp archive exceeds 64 MiB limit');
  }
  const rawZip = await readFile(archivePath);
  const unzipped = unzipSync(new Uint8Array(rawZip));
  const keys = Object.keys(unzipped);
  if (keys.length > PACK_LIMITS.entries) {
    throw new VmotionError('VMBP_ENTRIES', '.vmbp entry count exceeds limit');
  }
  const manifestBytes = unzipped['vmbp.json'];
  if (!manifestBytes) {
    throw new VmotionError('VMBP_MANIFEST', 'Archive is missing vmbp.json');
  }
  return vmbpManifestSchema.parse(JSON.parse(Buffer.from(manifestBytes).toString('utf8')));
}

export async function importBlueprintPack(
  root: string,
  snapshot: Snapshot,
  archivePath: string,
  options: { overwrite?: boolean } = {},
): Promise<{ manifest: VmbpManifest; operations: Operation[] }> {
  const info = await stat(archivePath);
  if (info.size > PACK_LIMITS.archiveBytes) {
    throw new VmotionError('VMBP_TOO_LARGE', '.vmbp archive exceeds 64 MiB limit');
  }
  const rawZip = await readFile(archivePath);
  const unzipped = unzipSync(new Uint8Array(rawZip));
  const manifestBytes = unzipped['vmbp.json'];
  if (!manifestBytes) {
    throw new VmotionError('VMBP_MANIFEST', 'Archive is missing vmbp.json');
  }
  const manifest = vmbpManifestSchema.parse(JSON.parse(Buffer.from(manifestBytes).toString('utf8')));

  let totalUnpacked = 0;
  const operations: Operation[] = [];
  const existingAssetIds = new Set(snapshot.project.assets.map((a) => a.id));

  for (const assetEntry of manifest.assets) {
    assertSafeRelativeEntry(assetEntry.archiveEntry);
    const bytes = unzipped[assetEntry.archiveEntry];
    if (!bytes) {
      throw new VmotionError('VMBP_CORRUPT', `Missing locked asset payload: ${assetEntry.archiveEntry}`);
    }
    totalUnpacked += bytes.byteLength;
    if (totalUnpacked > PACK_LIMITS.totalBytes) {
      throw new VmotionError('VMBP_TOO_LARGE', 'Unpacked .vmbp payload exceeds 128 MiB');
    }
    const buf = Buffer.from(bytes);
    if (hash(buf) !== assetEntry.sha256) {
      throw new VmotionError('VMBP_HASH_MISMATCH', `SHA-256 mismatch on ${assetEntry.archiveEntry}`);
    }
    const ext = path.extname(assetEntry.archiveEntry) || '.bin';
    const destRel = `assets/blueprint-packs/${manifest.packId.replace(/[^\w-]/g, '_')}/${assetEntry.id.replace(/[^\w-]/g, '_')}${ext}`;
    const destAbs = safePath(root, destRel);
    await mkdir(path.dirname(destAbs), { recursive: true });
    await writeFile(destAbs, buf);

    if (!existingAssetIds.has(assetEntry.id)) {
      const asset: Asset = {
        id: assetEntry.id,
        name: assetEntry.name,
        type: assetEntry.type,
        path: destRel,
        managed: true,
        metadata: assetEntry.metadata,
      };
      operations.push({ type: 'addAsset', asset });
    }
  }

  for (const fileEntry of manifest.files) {
    assertSafeRelativeEntry(fileEntry.path);
    if (!fileEntry.path.startsWith('components/')) {
      throw new VmotionError('VMBP_UNSAFE_PATH', `Blueprint file must reside under components/: ${fileEntry.path}`);
    }
    if (!options.overwrite && Object.hasOwn(snapshot.files, fileEntry.path)) {
      throw new VmotionError(
        'VMBP_CONFLICT',
        `工程中已存在 "${fileEntry.path}"，请开启 overwrite 覆盖导入`,
      );
    }
    const bytes = unzipped[`files/${fileEntry.path}`];
    if (!bytes) {
      throw new VmotionError('VMBP_CORRUPT', `Missing blueprint file in archive: ${fileEntry.path}`);
    }
    const buf = Buffer.from(bytes);
    if (hash(buf) !== fileEntry.sha256) {
      throw new VmotionError('VMBP_HASH_MISMATCH', `SHA-256 mismatch on ${fileEntry.path}`);
    }
    operations.push({
      type: 'writeSource',
      path: fileEntry.path,
      content: buf.toString('utf8'),
    });
  }

  return { manifest, operations };
}
