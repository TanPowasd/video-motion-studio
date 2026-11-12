# 架构重构实施记录与验收总结（R1–R3 已全部完成）

更新时间：2026-11-12 · 分支：`main` · 状态：**阶段 R1、R2、R3 已全部完成并通过全量验证**

本文档记录 Vmotion「架构破环、类型瘦身与超长模块拆分」三阶段重构（R1–R3）的实施结果、模块边界、低内存运行守则与门禁指标。所有阶段均严格保持**外部契约零破坏**。

---

## 1. 核心约束与兼容底线（所有阶段必须遵守）

1. **外部契约 100% 保持不变**
   - 工程磁盘格式保持 `formatVersion = 1`，不触发存量工程迁移。
   - 全部 MCP 工具名、参数 JSON Schema、条件 Schema hash、默认 10 入口紧凑目录与响应投影语义不变（应用内绝不接入任何 AI 模型或密钥）。
   - 全部 `Application.dispatch(method, params)` 字符串方法名、`RpcMethodMap` 输入/输出结构、CLI 命令与参数名、`@vmotion/sdk` 导出符号、CSS 自定义属性保持兼容。
2. **门面重导出（Facade Re-export）优先**
   - 下沉或拆分已有公共模块时，原路径保留薄门面 `export *` / 具名重导出，确保现有测试、脚本、示例与外部调用方无需同步改路径即可工作。
3. **受限内存容器运行守则**
   - 在总内存约 `2.9 GB`（常驻后台进程约占 `2.1 GB`，可用余量约 `0.8 GB`）的容器环境中，**严禁并发启动多个 Node/Vitest/tsc 子进程**。
   - `scripts/typecheck.mjs` 父协调进程必须在 `--max-old-space-size=64` 下运行（绝不在父进程顶层静态导入 `typescript`），由子进程在 `--max-old-space-size=500 --max-semi-space-size=8` 下严格串行逐层执行。

---

## 2. 当前进度快照：阶段 R1（跨层破环与分层低内存类型检查）

### 2.1 已完成落地的代码改动

1. **跨层反向依赖与双向循环解耦（强制单向分层 DAG：`platform -> core / sdk / media -> service -> plugins / mcp -> cli / desktop / editor`）**
   - **`service -> desktop` 破除**：将 `projectFolder` 下沉至 `src/platform/project-files.ts`，`src/desktop/projects.ts` 改为兼容重导出，`src/service/remote-host.ts` 直接依赖 `platform/project-files.ts`。
   - **`service -> plugins` 破除**：将 `builtinCandidate`、`StoredAgentPlanRef`、`BuiltinCandidateEnvelope`、`BuiltinCandidateResult<T>` 归位至 `src/service/agent-plans.ts`，`src/plugins/candidate.ts` 保留兼容重导出；全量 `src/service/*` 业务模块不再反向引用 `src/plugins/*`。
   - **`Application` 宿主巨型环路解耦**：新增纯契约层 `src/service/host-types.ts`（承载 `EmptyRequest`、`FrameRequest`、`FrameResult`、`AgentPresenceClient`、`AgentPresenceState`、`McpConnectionSpec`、`ProxyJobSnapshot`、`ApplicationCapabilities`、`ApplicationState`、`RenderPreviewHost`、`RemoteCoordinatorOwner`、`RemoteWorkspaceHost`、`RemoteHostStatus`、`RemoteProbeResult` 及 `Remote*Input`），解除 `src/plugins/types.ts`、`src/service/{rpc-contract,version-remote,remote-client,flow,workflow-runner}.ts` 与 `src/service/application.ts` 的双向导入环；`src/editor/{desktop-api.ts,RemoteCollaboration.tsx}` 改从 `src/service/host-types.ts` 导入远程协作类型，不再依赖后端 `remote-host.ts`。
   - **`mcp/catalog <-> 19 plugins` 环路打断**：将 `categorySchema` 与 `ToolCategory` 下沉至 `src/mcp/tool-definition.ts`（`src/mcp/discovery.ts` 保留重导出），更新 `src/plugins/types.ts`、`src/mcp/{discovery,sampling-runner}.ts` 与全部 18 个内置插件模块直接引用 `tool-definition.ts`；同时在 `src/mcp/invoke.ts` 内联结构兼容的 `ContentBlock` 与 `CallToolResult`，剥离对 `@modelcontextprotocol/sdk/types.js` 重型类型图的传递依赖。
   - **JSX / DOM 全局配置隔离**：新增 `tsconfig.base.json` 承载纯后端公共编译选项，将 `"jsx": "react-jsx"` 与浏览器 `DOM` 库收敛至 `tsconfig.json`（IDE 视图）及分层检查器的前端/测试层；清理 `src/core/layout/taffy.ts`、`src/media/artwork.ts`、`src/service/remote-client.ts` 中对浏览器全局 DOM 类型的隐式依赖。

2. **核心模型声明瘦身与 Zod 泛型折叠**
   - 在 `src/core/model.ts` 中将 `Node`、`NodeInput`、`ComponentStructure`、`Scene`、`Sequence`、`Project`、`Asset`、`Clip`、`Track`、`Keyframe` 收敛为具名 `interface`，并收口 `nodeBaseSchema`、`nodeSchema`、`sceneSchema`、`effectDefinitions` 的导出声明形态（保留运行时 `ZodObject` 实例与 `.shape` 访问兼容），消除 `.d.ts` 中重复展开 260 KB `Node` 字面量与 300 KB `ZodDiscriminatedUnion` 的体积爆炸。
   - 在 `src/core/structure.ts`（`structureActionSchema`）、`src/service/{flow,workflow-runner,preflight,schemas}.ts` 及多处高频 Schema 中采用显式输入/输出类型折叠，解决 TypeScript `TS7056` 序列化超限与 `TS4023` 私有符号泄漏。
   - 在 `src/plugins/rpc-handler.ts` 新增 `inlineRpcSchema`、`passthroughRpcSchema` 与 `SimplifyRpcInput<T>`，并在 `src/plugins/rpc-handlers.ts` 扁平化 `BuiltinRpcHandlers` 接口合并，使生成的插件 `.d.ts` 不再携带 `z.objectInputType<...>` 条件类型与 `zod` 导入。

3. **分层 `.d.ts` 传递式类型检查器（`scripts/typecheck.mjs` + `package.json`）**
   - `npm run typecheck` 改为 `node --max-old-space-size=64 scripts/typecheck.mjs`。
   - 按拓扑顺序划分为 `compiler-ast`、`core`、`service-1..8`、`plugins-1..4`、`plugins-barrels`、`host-service-1..2`、`mcp-server`、`cli`、`desktop`、`editor-leaf`、`editor-studio-1..2`、`editor-top`、`scripts-examples`、`tests-1..10` 共 35 个串行检查层，上游层向 `.vmotion/typecheck/dts/` 发射真实 `.d.ts` 供下游层按模块边界消费（全量跑完自动清理 `.vmotion/typecheck/`）。
   - 支持调试参数：`--diagnostics`（输出每层文件数、V8 堆与 RSS）、`--keep-cache`（保留 `.vmotion/typecheck` 增量调试）、`--layer=<name>`（单跑指定层）、`--from=<name>`（从指定层续跑）。

4. **顺带修复的存量类型/运行时缺陷（此前被全量 `tsc` OOM 掩盖）**
   - `src/core/project-references.ts`：修复 `generative-workflow` 分支引用未定义变量 `refId` 的 `ReferenceError`。
   - `src/core/flow-schema.ts`：补齐缺失的 `FlowCue` 类型导出。
   - `src/core/jsx-lint.ts`、`src/core/jsx-writeback.ts`：补齐 `ts.ModifierLike` 与 `ts.ObjectLiteralElementLike` 显式参数注解。
   - `src/service/flow.ts`：修复 `transcript-cut` 片段保留集过滤（基于 `keepIds` / `s.keep`）、收窄 `broll-overlay` 转场类型、移除 `renderer.render(...)` 多余的 `sequenceId` 参数。
   - `src/service/workflow-runner.ts`：补齐 `tts` 节点默认 `volume: 1`、收窄 Flow 视觉槽位 `fitPolicy`（`'freeze-frame' -> 'trim'`）、修正 `InboxContext` 字段结构（`project` 与 `startFrame/endFrame`）、修正 `Uint8Array -> Blob` 构造与 `renderer.render` 调用参数。
   - `src/editor/studio/SlidesPanel.tsx`：显式引入 `../desktop-api.js` 类型增强，消除独立编译时的 `window.vmotionDesktop` 缺失。
   - `tests/{comfyui-workflow,flow-orchestration,flow-ui-inbox}.test.ts`：补齐 `buildInboxContext` 的 `snapshot: false` 入参与多分支返回联合类型的显式收窄断言。

### 2.2 阶段 R1 收尾与门禁落地（已完成 · `adf2824`）

- 消除最后两处向上跨层反向引用：
  - 新增 `src/platform/errors.ts` 承载 `VmotionError`（`src/core/model.ts` 保留重导出），`src/platform` 彻底零上层导入。
  - `src/media/export.ts` 的 `RenderManager` 改为注入式 `validate` 回调（`src/service/application.ts` 注入 `validateSnapshot`），`src/media` 彻底脱离 `src/service`。
- 全量 35 层 `npm run typecheck`（含 `tests-1..10`）零错误通过；重新生成因 `collapseZodType` 更新同步演进的 `schemas/{node,operation,scene,templateAuthor}.schema.json`。
- 在 `tests/architecture.test.ts` 落地 6 项单向分层 DAG 静态边界门禁。

---

## 3. 阶段 R2 实施结果：三大超长单文件按职责边界拆分（已完成 · `d8d5af5`）

> 已消除仓库内 3 个 `1,978–3,190` 行的超长文件，原路径全部保留为薄桶重导出或顶层协调器，外部导入与测试 100% 兼容。

### 3.1 `src/service/workflow-runner.ts`（3,190 行 → 7 行 `export *` 门面 + 7 个子模块）

| 子模块 | 职责范围 |
|---|---|
| `src/service/workflow/providers.ts` | 常量、本地提供商配置 Schema、SSRF 白名单校验、ComfyUI/本地 TTS 探测与 `/object_info` 动态内省查询 |
| `src/service/workflow/templates.ts` | 内置生成式工作流起始模板工厂（`buildStarterWorkflow`） |
| `src/service/workflow/media-parsers.ts` | WAV/MP4 容器时长解析、PNG 尺寸探测与比例字幕时间轴合成 |
| `src/service/workflow/inspect-plan.ts` | `.workflow.json` 发现、`workflowInspect` 大纲摘要与 `workflowPlan` 候选编辑规划 |
| `src/service/workflow/bridges.ts` | 画布帧 PNG 渲染桥接、ComfyUI Inpaint RGBA 遮罩合成与上传 |
| `src/service/workflow/execute.ts` | `workflowRun` 与 `workflowTakes` 执行管线（ComfyUI HTTP+WS、本地 HTTP 端点、Agent Inbox 待办槽位与暂存 take 扫描） |
| `src/service/workflow/accept.ts` | `workflowAccept` 三模态原子烘焙（图片、视频 `trim/fit-speed/extend-shot`、配音与涟漪字幕）及单步撤销 |
| `src/service/workflow-runner.ts` | 薄门面（7 行，`<= 40` 行）：`export *` 完整重导出全部公共函数、常量、Schema 与类型 |

### 3.2 `src/cli/index.ts`（2,087 行 → 21 行入口 + `shared.ts` + 4 个命令组）

| 子模块 | 职责范围 |
|---|---|
| `src/cli/shared.ts` | `output`、`fail`、`createProjectCommandHelper`、`withProject`、`withSession`、`renderQualityOptions` |
| `src/cli/commands/project-render.ts` | `registerProjectRenderCommands`（工程初始化、校验、上下文、Schema、预检/应用、渲染、MCP、HTTP 服务） |
| `src/cli/commands/media-creative.ts` | `registerMediaCreativeCommands`（图片、演示文稿、声音、字形、绘画、跟踪、三维、效果、插件等创作命令） |
| `src/cli/commands/flow-workflow.ts` | `registerFlowWorkflowCommands`（`flow-*`、`workflow-*` 与 `inbox-*` 命令） |
| `src/cli/commands/history-remote.ts` | `registerHistoryRemoteCommands`（版本历史分支合并与网络远程协调命令） |
| `src/cli/index.ts` | Commander 顶层实例与 4 个命令组注册入口（21 行，`<= 140` 行）；`tests/agent-skill.test.ts` 已同步递归扫描 `src/cli/` |

### 3.3 `src/editor/studio/FlowPanel.tsx`（1,978 行 → 428 行协调器 + 5 个子模块）

| 子模块 | 职责范围 |
|---|---|
| `src/editor/studio/flow/flow-helpers.ts` | `discoverFlowFiles`、`findActiveFlowNodeAtFrame`、`formatFlowTimingBadge`、`createStarterNode` 等纯函数与大纲类型 |
| `src/editor/studio/flow/FlowToolbar.tsx` | 受控空白流引导卡（`FlowEmptyState`）与场景流顶部状态栏/操作区（`FlowToolbar`） |
| `src/editor/studio/flow/FlowCanvasLanes.tsx` | 受控左栏三泳道画布（`overlay-lane`、`spine-lane`、`draft-lane`） |
| `src/editor/studio/flow/FlowShotFields.tsx` | 受控 `shot` 胶囊视觉、工作流绑定、配音与字幕表单 |
| `src/editor/studio/flow/FlowCapsuleInspector.tsx` | 受控右栏检查器（`capsule` / `variables` / `soundbed` 标签页、单镜隔离预览与 `CandidateActions`） |
| `src/editor/studio/FlowPanel.tsx` | 顶层状态协调器（428 行，`<= 450` 行），保留 `discoverFlowFiles`、`findActiveFlowNodeAtFrame`、`formatFlowTimingBadge` 等具名重导出 |

---

## 4. 阶段 R3 实施结果：Studio 工作台清理、状态订阅切片隔离、按需懒加载分包与架构门禁（已完成）

### 4.1 清理交错声明、死导入与面板 `React.memo` 订阅隔离
- 清理 `src/editor/Workbench.tsx`、`src/editor/panels/InspectorPanel.tsx`、`src/editor/panels/AssetPanel.tsx` 中夹在 `import` 之间的 `type` 声明与约 60 处遗留未用静态导入，并移除 `src/editor/state/workbench-controller.tsx` 中 5 处未用 `lazy(...)` 声明。
- **状态订阅切片隔离**：解除 `AssetPanel` 对高频时间轴播放帧 `sequenceFrame` 的订阅（改用稳定闭包回调 `placeAssetOnSequence` 与空高亮常量引用），解除 `InspectorPanel` 对根 `ApplicationState`（`state`）对象的订阅，确保时间轴播放与外部 `inbox` / `changeLog` / `agents` 状态刷新不会击穿两侧面板的 `React.memo`。
- **工作台拆分（消除前端 `> 2,000` 行单文件）**：拆出 `src/editor/panels/palette-commands.ts`（仅在打开命令面板时按需构造，避免每帧分配约 50 个命令闭包）、`src/editor/panels/CanvasStageToolbar.tsx` 与 `src/editor/panels/WorkbenchModals.tsx`，将 `src/editor/Workbench.tsx` 从 `2,591` 行降至 `1,851` 行（`< 2,000` 行）。

### 4.2 轻量壳层解耦与次级重型视图按需分包
- 新增 `src/editor/remote-indicator.tsx`（承载 `openRemoteCollaboration`、`notifyRemoteStateChanged`、`useRemoteIndicator`、`RemoteCollaborationButton`）并在 `src/editor/main.tsx` 通过 `RemoteCollaborationGate` 立即挂载 `dataset.remoteCollabReady = 'true'`，仅在首次触发 `vmotion:remote-collab` 时异步加载 `RemoteCollaboration.tsx`（原路径保留完整重导出）。
- 新增 `src/editor/project-actions.tsx`（承载 `NewProjectForm` 与 `ProjectActions`），解除 `StudioTopBar`、`WorkbenchHeader`、`MusicToolbar` 对 `ProjectHome.tsx` 的静态依赖（`ProjectHome.tsx` 保留重导出并异步加载 `RemoteCloneForm`）。
- 对路由级工作区（`ProjectHome`、`Workbench`）及非首屏常驻面板/弹窗（`InspectorPanel`、`CodeEditor`、`CodeCheck`、`MediaManager`、`VisualAuditPanel`、`TrackingInspector`、`CommandPalette`、`ShortcutSheet`、`NewImageDialog`、`ImageExportDialog`、`VideoEncodeFields`）启用 `React.lazy` + `<Suspense>`。
- **实测客户端构建分包指标（`npx vite build`）**：
  - 主入口 `dist/client/assets/index-*.js`：**`716.07 kB` → `352.38 kB`**（gzip `105.61 kB`，下降 **`-50.8%`**）。
  - 工作台核心 chunk `Workbench-*.js`：`191.36 kB`（gzip `65.69 kB`）；`InspectorPanel-*.js`：`54.32 kB`；`RemoteCollaboration-*.js`：`36.25 kB`。
  - 全量客户端 JS chunk 均显著低于 `500 kB`，Vite 零超限告警。

### 4.3 架构回归门禁（`tests/architecture.test.ts`，共 12 项断言）
- **R1 单向分层 DAG 守卫（6 项）**：禁止 `platform`、`core/sdk/media`、`service`、`plugins`、`mcp`、`editor/agent-editor` 任何反向跨层或环路复发。
- **R2/R3 模块体积守卫（2 项）**：严格锁定 `workflow-runner.ts <= 40` 行、`cli/index.ts <= 140` 行、`FlowPanel.tsx <= 450` 行及领域子模块 `< 1,200` 行，禁止 `src/` 新增 `> 2,000` 行超长文件（前端已零特例）。
- **R3 导入卫生、Memo 订阅隔离与分包预算守卫（4 项）**：禁止 `Workbench` / `AssetPanel` / `InspectorPanel` 顶层 `import` 混排，禁止 `AssetPanel` / `InspectorPanel` 重新订阅高频播放帧或根 `state`，禁止首屏顶部栏静态引入 `RemoteCollaboration` / `ProjectHome`，并断言 `dist/client/assets/*.js` 全部 chunk `< 500 kB`。
