import { z } from 'zod';
import { FORMAT_VERSION } from '../model.js';
import type { Parameter, ParameterDefinitions } from '../parameters.js';

function collapseZodType<S extends z.ZodTypeAny>(
  schema: S,
): z.ZodType<z.output<S>, z.ZodTypeDef, z.input<S>> {
  return schema;
}

export const blueprintPinTypes = [
  'exec',
  'boolean',
  'int',
  'float',
  'string',
  'color',
  'vec2',
  'asset',
  'image',
  'video',
  'audio',
  'scene',
  'clip',
  'layer',
  'struct',
  'any',
] as const;
export type BlueprintPinType = (typeof blueprintPinTypes)[number];

export const blueprintVariableTypes = [
  'boolean',
  'int',
  'float',
  'string',
  'color',
  'vec2',
  'asset',
  'image',
  'video',
  'audio',
  'scene',
  'struct',
] as const;
export type BlueprintVariableType = (typeof blueprintVariableTypes)[number];

export const blueprintScopes = ['film', 'component', 'macro'] as const;
export type BlueprintScope = (typeof blueprintScopes)[number];

export const blueprintHeaderTones = ['event', 'flow', 'action', 'pure', 'async'] as const;
export type BlueprintHeaderTone = (typeof blueprintHeaderTones)[number];

export const blueprintCommentTones = [
  'slate',
  'blue',
  'emerald',
  'amber',
  'purple',
  'rose',
] as const;
export type BlueprintCommentTone = (typeof blueprintCommentTones)[number];

export const blueprintBackendModes = [
  'auto',
  'local-http',
  'workflow-json',
  'mcp-agent',
  'mock-placeholder',
] as const;
export type BlueprintBackendMode = (typeof blueprintBackendModes)[number];

export interface BlueprintPinSpec {
  name: string;
  label: string;
  type: BlueprintPinType;
  isArray?: boolean;
  defaultValue?: unknown;
  options?: string[];
  min?: number;
  max?: number;
  step?: number;
  multiline?: boolean;
  description?: string;
}

export interface BlueprintVariable {
  id: string;
  name: string;
  label?: string;
  type: BlueprintVariableType;
  isArray: boolean;
  defaultValue?: unknown;
  instanceEditable: boolean;
  category?: string;
  description?: string;
  min?: number;
  max?: number;
  step?: number;
  options?: string[];
}

export interface BlueprintNodeBackend {
  mode: BlueprintBackendMode;
  providerId?: string;
  endpointPath?: string;
  workflowTemplate?: Record<string, unknown>;
  pinBindings?: Record<string, string>;
  cachePolicy?: 'content-hash' | 'bypass';
}

export interface BlueprintNodePreview {
  mediaType: 'image' | 'video' | 'audio' | 'text';
  assetId?: string;
  path?: string;
  summary?: string;
  cached?: boolean;
}

export interface BlueprintNode {
  id: string;
  type: string;
  title?: string;
  x: number;
  y: number;
  collapsed?: boolean;
  variableName?: string;
  macroGraphId?: string;
  macroSource?: string;
  sequenceCount?: number;
  pinDefaults: Record<string, unknown>;
  customPins?: BlueprintPinSpec[];
  backend?: BlueprintNodeBackend;
  preview?: BlueprintNodePreview;
}

export interface BlueprintLink {
  id: string;
  fromNodeId: string;
  fromPin: string;
  toNodeId: string;
  toPin: string;
}

export interface BlueprintComment {
  id: string;
  title: string;
  x: number;
  y: number;
  width: number;
  height: number;
  tone: BlueprintCommentTone;
}

export interface BlueprintViewport {
  x: number;
  y: number;
  zoom: number;
}

export interface BlueprintGraph {
  id: string;
  name: string;
  kind: 'eventGraph' | 'macro';
  inputs: BlueprintPinSpec[];
  outputs: BlueprintPinSpec[];
  nodes: BlueprintNode[];
  links: BlueprintLink[];
  comments: BlueprintComment[];
  viewport?: BlueprintViewport;
}

export interface BlueprintDocument {
  kind: 'blueprint';
  version: number;
  id: string;
  name: string;
  description?: string;
  scope: BlueprintScope;
  parentBlueprint?: string;
  targetSequenceId?: string;
  variables: BlueprintVariable[];
  instanceValues: Record<string, unknown>;
  lockedAssetIds: string[];
  graphs: BlueprintGraph[];
}

const finite = z.number().finite();
const idSchema = z.string().min(1).max(200);
const identifierSchema = z
  .string()
  .min(1)
  .max(120)
  .regex(/^[a-zA-Z][\w-]*$/);

export const blueprintPinSpecSchema = collapseZodType(
  z
    .object({
      name: identifierSchema,
      label: z.string().min(1).max(160),
      type: z.enum(blueprintPinTypes),
      isArray: z.boolean().optional(),
      defaultValue: z.unknown().optional(),
      options: z.array(z.string().min(1).max(120)).max(64).optional(),
      min: finite.optional(),
      max: finite.optional(),
      step: finite.positive().optional(),
      multiline: z.boolean().optional(),
      description: z.string().max(400).optional(),
    })
    .strict(),
);

export const blueprintVariableSchema = collapseZodType(
  z
    .object({
      id: idSchema,
      name: identifierSchema,
      label: z.string().max(160).optional(),
      type: z.enum(blueprintVariableTypes),
      isArray: z.boolean().default(false),
      defaultValue: z.unknown().optional(),
      instanceEditable: z.boolean().default(false),
      category: z.string().max(120).optional(),
      description: z.string().max(600).optional(),
      min: finite.optional(),
      max: finite.optional(),
      step: finite.positive().optional(),
      options: z.array(z.string().min(1).max(120)).max(64).optional(),
    })
    .strict(),
);

export const blueprintNodeBackendSchema = collapseZodType(
  z
    .object({
      mode: z.enum(blueprintBackendModes).default('auto'),
      providerId: z.string().max(160).optional(),
      endpointPath: z.string().max(400).optional(),
      workflowTemplate: z.record(z.unknown()).optional(),
      pinBindings: z.record(z.string().max(240)).optional(),
      cachePolicy: z.enum(['content-hash', 'bypass']).optional(),
    })
    .strict(),
);

export const blueprintNodePreviewSchema = collapseZodType(
  z
    .object({
      mediaType: z.enum(['image', 'video', 'audio', 'text']),
      assetId: z.string().max(200).optional(),
      path: z.string().max(400).optional(),
      summary: z.string().max(500).optional(),
      cached: z.boolean().optional(),
    })
    .strict(),
);

export const blueprintNodeSchema = collapseZodType(
  z
    .object({
      id: idSchema,
      type: z.string().min(1).max(160),
      title: z.string().max(200).optional(),
      x: finite.default(0),
      y: finite.default(0),
      collapsed: z.boolean().optional(),
      variableName: identifierSchema.optional(),
      macroGraphId: idSchema.optional(),
      macroSource: z.string().max(320).optional(),
      sequenceCount: z.number().int().min(1).max(12).optional(),
      pinDefaults: z.record(z.unknown()).default({}),
      customPins: z.array(blueprintPinSpecSchema).max(32).optional(),
      backend: blueprintNodeBackendSchema.optional(),
      preview: blueprintNodePreviewSchema.optional(),
    })
    .strict(),
);

export const blueprintLinkSchema = collapseZodType(
  z
    .object({
      id: idSchema,
      fromNodeId: idSchema,
      fromPin: identifierSchema,
      toNodeId: idSchema,
      toPin: identifierSchema,
    })
    .strict(),
);

export const blueprintCommentSchema = collapseZodType(
  z
    .object({
      id: idSchema,
      title: z.string().max(240).default('注释框'),
      x: finite,
      y: finite,
      width: finite.min(80).max(20000),
      height: finite.min(60).max(20000),
      tone: z.enum(blueprintCommentTones).default('slate'),
    })
    .strict(),
);

export const blueprintGraphSchema = collapseZodType(
  z
    .object({
      id: idSchema,
      name: z.string().min(1).max(160),
      kind: z.enum(['eventGraph', 'macro']).default('eventGraph'),
      inputs: z.array(blueprintPinSpecSchema).max(32).default([]),
      outputs: z.array(blueprintPinSpecSchema).max(32).default([]),
      nodes: z.array(blueprintNodeSchema).max(4000).default([]),
      links: z.array(blueprintLinkSchema).max(8000).default([]),
      comments: z.array(blueprintCommentSchema).max(500).default([]),
      viewport: z
        .object({
          x: finite,
          y: finite,
          zoom: finite.min(0.1).max(4),
        })
        .strict()
        .optional(),
    })
    .strict(),
);

export type BlueprintDocumentInput = {
  kind: 'blueprint';
  version?: number;
  id: string;
  name: string;
  description?: string;
  scope?: BlueprintScope;
  parentBlueprint?: string;
  targetSequenceId?: string;
  variables?: Array<z.input<typeof blueprintVariableSchema>>;
  instanceValues?: Record<string, unknown>;
  lockedAssetIds?: string[];
  graphs: Array<z.input<typeof blueprintGraphSchema>>;
};

export const blueprintDocumentSchema = collapseZodType(
  z
    .object({
      kind: z.literal('blueprint'),
      version: z.literal(FORMAT_VERSION).default(FORMAT_VERSION),
      id: idSchema,
      name: z.string().min(1).max(200),
      description: z.string().max(1000).optional(),
      scope: z.enum(blueprintScopes).default('film'),
      parentBlueprint: z.string().max(320).optional(),
      targetSequenceId: idSchema.optional(),
      variables: z.array(blueprintVariableSchema).max(256).default([]),
      instanceValues: z.record(z.unknown()).default({}),
      lockedAssetIds: z.array(idSchema).max(512).default([]),
      graphs: z.array(blueprintGraphSchema).min(1).max(64),
    })
    .strict()
    .superRefine((doc, ctx) => {
      const varNames = doc.variables.map((v) => v.name);
      if (new Set(varNames).size !== varNames.length)
        ctx.addIssue({
          code: 'custom',
          message: 'Blueprint variable names must be unique',
          path: ['variables'],
        });
      const graphIds = doc.graphs.map((g) => g.id);
      if (new Set(graphIds).size !== graphIds.length)
        ctx.addIssue({
          code: 'custom',
          message: 'Blueprint graph IDs must be unique',
          path: ['graphs'],
        });
      for (const [gi, g] of doc.graphs.entries()) {
        const nodeIds = g.nodes.map((n) => n.id);
        if (new Set(nodeIds).size !== nodeIds.length)
          ctx.addIssue({
            code: 'custom',
            message: `Duplicate node ID in graph "${g.name}"`,
            path: ['graphs', gi, 'nodes'],
          });
      }
    }),
) as unknown as z.ZodType<BlueprintDocument, z.ZodTypeDef, BlueprintDocumentInput>;

export function isBlueprintPath(file: string): boolean {
  return file.startsWith('components/') && (file.endsWith('.bp.json') || file.includes('/blueprints/'));
}

export function defaultPinValue(type: BlueprintPinType, isArray = false): unknown {
  if (isArray) return [];
  switch (type) {
    case 'boolean':
      return false;
    case 'int':
    case 'float':
      return 0;
    case 'color':
      return '#4f8cff';
    case 'vec2':
      return { x: 0, y: 0 };
    case 'struct':
      return {};
    case 'exec':
      return undefined;
    default:
      return '';
  }
}

const mediaScalarTypes = new Set<BlueprintPinType>(['asset', 'image', 'video', 'audio']);
const stringConvertibleTypes = new Set<BlueprintPinType>([
  'int',
  'float',
  'boolean',
  'color',
  'asset',
  'image',
  'video',
  'audio',
  'scene',
]);

export function arePinsCompatible(
  from: Pick<BlueprintPinSpec, 'type' | 'isArray'>,
  to: Pick<BlueprintPinSpec, 'type' | 'isArray'>,
): boolean {
  if (from.type === 'exec' || to.type === 'exec') return from.type === 'exec' && to.type === 'exec';
  const fromArr = !!from.isArray;
  const toArr = !!to.isArray;
  if (fromArr !== toArr) {
    return (from.type === 'any' && !fromArr && !toArr) || false;
  }
  if (from.type === to.type) return true;
  if (from.type === 'any' || to.type === 'any') return true;
  if (from.type === 'int' && to.type === 'float') return true;
  if (!fromArr && to.type === 'string' && stringConvertibleTypes.has(from.type)) return true;
  if (mediaScalarTypes.has(from.type) && mediaScalarTypes.has(to.type)) return true;
  return false;
}

function scalarVariableParameter(v: BlueprintVariable): Parameter {
  const meta = {
    ...(v.label ? { label: v.label } : {}),
    ...(v.description ? { description: v.description } : {}),
  };
  if (v.options?.length && !v.isArray && (v.type === 'string' || v.type === 'int' || v.type === 'float')) {
    const fallback =
      typeof v.defaultValue === 'string' && v.options.includes(v.defaultValue)
        ? v.defaultValue
        : v.options[0];
    return { ...meta, type: 'enum', options: v.options, default: fallback };
  }
  switch (v.type) {
    case 'boolean':
      return {
        ...meta,
        type: 'boolean',
        default: typeof v.defaultValue === 'boolean' ? v.defaultValue : false,
      };
    case 'int':
      return {
        ...meta,
        type: 'number',
        integer: true,
        ...(v.min !== undefined ? { min: v.min } : {}),
        ...(v.max !== undefined ? { max: v.max } : {}),
        ...(v.step !== undefined ? { step: v.step } : { step: 1 }),
        default:
          typeof v.defaultValue === 'number' && Number.isFinite(v.defaultValue)
            ? Math.trunc(v.defaultValue)
            : 0,
      };
    case 'float':
      return {
        ...meta,
        type: 'number',
        ...(v.min !== undefined ? { min: v.min } : {}),
        ...(v.max !== undefined ? { max: v.max } : {}),
        ...(v.step !== undefined ? { step: v.step } : {}),
        default:
          typeof v.defaultValue === 'number' && Number.isFinite(v.defaultValue)
            ? v.defaultValue
            : 0,
      };
    case 'color':
      return {
        ...meta,
        type: 'color',
        default:
          typeof v.defaultValue === 'string' && v.defaultValue.length > 0
            ? v.defaultValue
            : '#4f8cff',
      };
    case 'vec2': {
      const rec =
        v.defaultValue && typeof v.defaultValue === 'object' && !Array.isArray(v.defaultValue)
          ? (v.defaultValue as Record<string, unknown>)
          : {};
      return {
        ...meta,
        type: 'vec2',
        default: {
          x: typeof rec.x === 'number' && Number.isFinite(rec.x) ? rec.x : 0,
          y: typeof rec.y === 'number' && Number.isFinite(rec.y) ? rec.y : 0,
        },
      };
    }
    case 'struct':
      return {
        ...meta,
        type: 'string',
        default:
          typeof v.defaultValue === 'string'
            ? v.defaultValue
            : JSON.stringify(v.defaultValue ?? {}),
      };
    default:
      return {
        ...meta,
        type: 'string',
        default: typeof v.defaultValue === 'string' ? v.defaultValue : '',
      };
  }
}

/**
 * Converts eye-enabled (`instanceEditable: true`) Blueprint variables into standard Vmotion
 * `ParameterDefinitions` so Component Blueprints work seamlessly with `ComponentHost`, `Scene`
 * component instances, and `ParameterInspector`.
 */
export function blueprintParameters(doc: BlueprintDocument): ParameterDefinitions {
  const specs: ParameterDefinitions = {};
  for (const v of doc.variables) {
    if (!v.instanceEditable) continue;
    const itemSpec = scalarVariableParameter({ ...v, isArray: false });
    if (v.isArray) {
      const rawDefault = Array.isArray(v.defaultValue) ? v.defaultValue : [];
      specs[v.name] = {
        ...(v.label ? { label: v.label } : {}),
        ...(v.description ? { description: v.description } : {}),
        type: 'array',
        items: itemSpec,
        default: rawDefault,
      };
    } else {
      specs[v.name] = itemSpec;
    }
  }
  return specs;
}
