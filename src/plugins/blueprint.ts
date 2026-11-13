import type { ToolDefinition } from '../mcp/tool-definition.js';
import {
  blueprintInspectSchema,
  blueprintPackExportSchema,
  blueprintPackImportSchema,
  blueprintPlanSchema,
  blueprintProvidersUpdateSchema,
  blueprintRunSchema,
  executeBlueprintPackExport,
  executeBlueprintRun,
  inspectBlueprints,
  planBlueprint,
  planBlueprintPackImport,
  saveLocalProviders,
} from '../service/blueprint/index.js';
import { defineRpcHandler, inlineRpcSchema, invokeRpcHandler } from './rpc-handler.js';
import type { BuiltinPluginHost, BuiltinPluginModule } from './types.js';

export const blueprintPlugin: BuiltinPluginModule = {
  id: 'vmotion.blueprint',
  name: 'UE 蓝图编排、组件蓝图与系列模板包',
  version: '1.0.0',
  dependencies: { 'vmotion.editing': '^1.0.0', 'vmotion.composition': '^1.0.0' },
  methods: new Set([
    'blueprintInspect',
    'blueprintPlan',
    'blueprintRun',
    'blueprintPackExport',
    'blueprintPackImport',
    'blueprintProviders',
  ]),
  tools(): ToolDefinition[] {
    return (
      [
        {
          name: 'blueprint_inspect',
          method: 'blueprintInspect',
          schema: blueprintInspectSchema.shape,
          effect: 'read',
          description:
            'List or inspect UE-style Film & Component Blueprints (.bp.json): compile diagnostics, public eye-enabled variables, instance values, subgraph counts, content-hash cache stats, and local providers.',
          categories: ['blueprint', 'editing', 'composition'],
          keywords: '蓝图 UE blueprint 节点图 变量 公开参数 宏 子图 编译 检查 系列模板',
          annotations: {
            readOnlyHint: true,
            destructiveHint: false,
            idempotentHint: true,
            openWorldHint: false,
          },
        },
        {
          name: 'blueprint_plan',
          method: 'blueprintPlan',
          schema: blueprintPlanSchema.shape,
          effect: 'plan',
          description:
            'Create or edit a Film or Component Blueprint (.bp.json): createStarter, upsert/remove typed variables with public eye toggle, setInstanceValues for series episodes, add/update/remove UE nodes, links, comment boxes, or collapse selected nodes into a reusable Macro subgraph. Returns a stored candidate plan.',
          categories: ['blueprint', 'editing', 'composition'],
          keywords: '蓝图 编辑 创建 连线 引脚 变量 折叠宏 子图 实例填参 候选 plan',
          annotations: {
            readOnlyHint: true,
            destructiveHint: false,
            idempotentHint: true,
            openWorldHint: false,
          },
        },
        {
          name: 'blueprint_run',
          method: 'blueprintRun',
          schema: blueprintRunSchema.shape,
          effect: 'write',
          description:
            'Execute a Film Blueprint (Event Build Film ▷): runs control-flow loops/branches/macros, generative/HTTP nodes (with automatic SHA-256 content-hash caching), spawns Component Blueprint scenes, and assembles multi-track Sequence clips & subtitles in one undoable transaction (or mode="plan" candidate).',
          categories: ['blueprint', 'editing'],
          keywords: '运行蓝图 执行 成片 循环 配音 生图 缓存 序列 组装 run film blueprint',
          annotations: {
            readOnlyHint: false,
            destructiveHint: false,
            idempotentHint: false,
            openWorldHint: true,
          },
        },
        {
          name: 'blueprint_pack_export',
          method: 'blueprintPackExport',
          schema: blueprintPackExportSchema.shape,
          effect: 'write',
          description:
            'Export a portable deterministic .vmbp Blueprint Pack ZIP bundling the Blueprint, referenced sub-macros, Component Blueprints, and locked style/brand assets while stripping local caches and private endpoints.',
          categories: ['blueprint'],
          keywords: '导出 蓝图包 vmbp 母版 系列模板 复用 打包 export pack',
          annotations: {
            readOnlyHint: false,
            destructiveHint: false,
            idempotentHint: true,
            openWorldHint: false,
          },
        },
        {
          name: 'blueprint_pack_import',
          method: 'blueprintPackImport',
          schema: blueprintPackImportSchema.shape,
          effect: 'plan',
          description:
            'Verify SHA-256 checksums and import a .vmbp Blueprint Pack archive (or inspectOnly=true to read public variables & manifest) as an atomic stored candidate plan.',
          categories: ['blueprint'],
          keywords: '导入 蓝图包 vmbp 母版 系列模板 安装 import pack',
          annotations: {
            readOnlyHint: true,
            destructiveHint: false,
            idempotentHint: true,
            openWorldHint: false,
          },
        },
        {
          name: 'blueprint_providers',
          method: 'blueprintProviders',
          schema: blueprintProvidersUpdateSchema.shape,
          effect: 'write',
          description:
            'Save local/LAN HTTP or custom workflow provider endpoints in git-ignored .vmotion/providers.local.json without exposing keys in project files.',
          categories: ['blueprint'],
          keywords: '本地模型 接口 端点 provider http tts 生图 配置',
          annotations: {
            readOnlyHint: false,
            destructiveHint: false,
            idempotentHint: true,
            openWorldHint: false,
          },
        },
      ] satisfies ToolDefinition[]
    ).map((t) => ({
      ...t,
      plugin: { id: 'vmotion.blueprint', version: '1.0.0', origin: 'builtin' as const },
    }));
  },
  dispatch(host: BuiltinPluginHost, method: string, params: unknown) {
    return invokeRpcHandler(blueprintRpcHandlers, host, method, params);
  },
};

export const blueprintRpcHandlers = {
  blueprintInspect: defineRpcHandler(
    inlineRpcSchema(blueprintInspectSchema),
    async (host, params) => {
      return inspectBlueprints(host.root, host.snapshot, params);
    },
  ),
  blueprintPlan: defineRpcHandler(
    inlineRpcSchema(blueprintPlanSchema),
    async (host, params) => {
      return planBlueprint(host.root, structuredClone(host.snapshot), params);
    },
  ),
  blueprintRun: defineRpcHandler(
    inlineRpcSchema(blueprintRunSchema),
    async (host, params) => {
      return executeBlueprintRun(
        host.root,
        structuredClone(host.snapshot),
        params,
        (ops, rev) => host.transact(ops, rev),
      );
    },
  ),
  blueprintPackExport: defineRpcHandler(
    inlineRpcSchema(blueprintPackExportSchema),
    async (host, params) => {
      return executeBlueprintPackExport(host.root, host.snapshot, params);
    },
  ),
  blueprintPackImport: defineRpcHandler(
    inlineRpcSchema(blueprintPackImportSchema),
    async (host, params) => {
      return planBlueprintPackImport(host.root, structuredClone(host.snapshot), params);
    },
  ),
  blueprintProviders: defineRpcHandler(
    inlineRpcSchema(blueprintProvidersUpdateSchema),
    async (host, params) => {
      const saved = await saveLocalProviders(host.root, {
        version: 1,
        providers: params.providers,
      });
      return {
        committed: false,
        providersCount: saved.providers.length,
        providers: saved.providers.map((p) => ({
          id: p.id,
          name: p.name,
          kind: p.kind,
          baseUrl: p.baseUrl,
        })),
      };
    },
  ),
};
