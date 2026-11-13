import type { ToolDefinition } from '../mcp/tool-definition.js';
import {
  blueprintAiTaskActionSchema,
  blueprintInspectSchema,
  blueprintPackExportSchema,
  blueprintPackImportSchema,
  blueprintPlanSchema,
  blueprintRunSchema,
  executeBlueprintAiTask,
  executeBlueprintPackExport,
  executeBlueprintRun,
  inspectBlueprints,
  planBlueprint,
  planBlueprintPackImport,
} from '../service/blueprint/index.js';
import { defineRpcHandler, inlineRpcSchema, invokeRpcHandler } from './rpc-handler.js';
import type { BuiltinPluginHost, BuiltinPluginModule } from './types.js';

export const blueprintPlugin: BuiltinPluginModule = {
  id: 'vmotion.blueprint',
  name: 'UE 时间线蓝图拆解、动效串联与 MCP 要求节点',
  version: '1.0.0',
  dependencies: { 'vmotion.editing': '^1.0.0', 'vmotion.composition': '^1.0.0' },
  methods: new Set([
    'blueprintInspect',
    'blueprintPlan',
    'blueprintRun',
    'blueprintAiTask',
    'blueprintPackExport',
    'blueprintPackImport',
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
            'List or inspect UE-style Timeline Blueprints (.bp.json): compile diagnostics, public eye-enabled variables, instance values, MCP AI requirement nodes with resolved upstream/downstream segment context, and template packs.',
          categories: ['blueprint', 'editing', 'animation'],
          keywords:
            '蓝图 UE blueprint 时间线拆解 节点图 要求节点 ai提示词 变量 公开参数 宏 编译 检查',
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
            'Create, decompose, or edit a Timeline Blueprint (.bp.json): decomposeTimeline from an existing Sequence, createStarter, insertAfterNode wire splicing, AI requirement nodes, motion/camera/filter/transition nodes, public variables, or collapseToMacro. Returns a stored candidate plan.',
          categories: ['blueprint', 'editing', 'animation'],
          keywords:
            '蓝图 拆解时间线 编辑 创建 串入节点 连线 要求节点 动效 转场 变量 折叠宏 plan',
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
            'Execute a Timeline Blueprint (Event Build Timeline ▷): evaluates control flow, segment splits/trims, native motion cues/springs/camera moves/filters, bound AI requirement nodes, and sceneTransition chains into multi-track Sequence clips & captions in one undoable transaction (or mode="plan" candidate).',
          categories: ['blueprint', 'editing', 'animation'],
          keywords:
            '运行蓝图 应用到时间线 同步 片段 动效 运镜 滤镜 转场 字幕 序列 run timeline blueprint',
          annotations: {
            readOnlyHint: false,
            destructiveHint: false,
            idempotentHint: false,
            openWorldHint: false,
          },
        },
        {
          name: 'blueprint_ai_task',
          method: 'blueprintAiTask',
          schema: blueprintAiTaskActionSchema.shape,
          effect: 'write',
          description:
            'Manage MCP AI Requirement Nodes (ai.requirement) inside a Blueprint: dispatch pending requirement nodes with upstream clip/scene context into .vmotion/requests/ Inbox, claim, complete by binding boundSceneId/boundComponentPath/boundAssetId + summary, or reset.',
          categories: ['blueprint', 'editing'],
          keywords:
            '蓝图 AI要求节点 ai提示词 派发 认领 完成 绑定场景 收件箱 requirement inbox task',
          annotations: {
            readOnlyHint: false,
            destructiveHint: false,
            idempotentHint: false,
            openWorldHint: false,
          },
        },
        {
          name: 'blueprint_pack_export',
          method: 'blueprintPackExport',
          schema: blueprintPackExportSchema.shape,
          effect: 'write',
          description:
            'Export a portable deterministic .vmbp Blueprint Pack ZIP bundling the Timeline Blueprint, referenced sub-macros, TSX overlay components, and locked style/brand assets while stripping ephemeral request IDs.',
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
  blueprintAiTask: defineRpcHandler(
    inlineRpcSchema(blueprintAiTaskActionSchema),
    async (host, params) => {
      return executeBlueprintAiTask(
        {
          root: host.root,
          snapshot: host.snapshot,
          inbox: host.inbox,
          transact: (ops, rev) => host.transact(ops, rev),
          frame: host.frame,
        },
        params,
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
};
