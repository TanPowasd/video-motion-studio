import { z } from 'zod';
import { flowIdSchema } from './flow-primitives.js';
import { pipelineEpisodeInputSchema } from './pipeline-schema.js';

export const PIPELINE_PACK_FORMAT = 'vmotion-pipeline-pack/1' as const;

export const pipelinePackFileEntrySchema = z
  .object({
    path: z.string().min(1).max(400),
    sha256: z.string().regex(/^[a-f0-9]{64}$/),
    bytes: z.number().int().nonnegative(),
  })
  .strict();
export type PipelinePackFileEntry = z.output<typeof pipelinePackFileEntrySchema>;

export const pipelinePackModelRefSchema = z
  .object({
    workflowPath: z.string().min(1).max(300),
    nodeId: z.string().min(1).max(120),
    classType: z.string().min(1).max(200),
    inputName: z.string().min(1).max(120),
    filename: z.string().min(1).max(300),
  })
  .strict();
export type PipelinePackModelRef = z.output<typeof pipelinePackModelRefSchema>;

/**
 * Deterministic manifest (`vmpack.json`) stored at the root of a `.vmpack` archive
 * for portable fixed-style multi-episode video pipeline templates.
 */
export const pipelinePackManifestSchema = z
  .object({
    format: z.literal(PIPELINE_PACK_FORMAT),
    id: flowIdSchema,
    name: z.string().min(1).max(240),
    version: z.string().min(1).max(64).default('1.0.0'),
    description: z.string().max(2000).optional(),
    tags: z.array(z.string().min(1).max(64)).max(24).default([]),
    sourceFlowId: flowIdSchema,
    sourceFlowPath: z.string().min(1).max(300),
    isGraph: z.boolean(),
    nodeCount: z.number().int().nonnegative(),
    edgeCount: z.number().int().nonnegative(),
    episodeInputs: z.array(pipelineEpisodeInputSchema).default([]),
    requiredClassTypes: z.array(z.string().min(1).max(200)).max(1000).default([]),
    requiredModels: z.array(pipelinePackModelRefSchema).max(500).default([]),
    lockedAssetIds: z.array(z.string().min(1).max(200)).max(500).default([]),
    files: z.array(pipelinePackFileEntrySchema).max(2048),
    contentHash: z.string().min(8).max(128),
  })
  .strict();
export type PipelinePackManifest = z.output<typeof pipelinePackManifestSchema>;
