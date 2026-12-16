# Vmotion v2 — 下一代原生可编程视频引擎与 AI 协同工作站（设计蓝图）

> 本目录当前处于**纯架构设计阶段（无源码）**。目标是从 Vmotion v1（14.5 万行 TypeScript + Node/Electron + 多子进程）中提取经过验证的核心思想，彻底卸下历史范围包袱，以 **Rust + 极薄 C++ ABI** 重建面向未来 3–5 年的最优底层引擎，同时把 **AI 创作自由度** 释放到无上限级别（基准验收：轻松超越《world.execute(me);》1080p60/4K60 纯代码程序化 PV）。

---

## 一、核心宣言（Design North Star）

1. **底层极致原生，上层极致自由**
   - 底层用 **Rust + 极薄 C++（Skia GPU / FFmpeg `libav*`）** 做到全链路显存驻留、零拷贝硬编硬解、线性色彩 HDR 合成、实时 60/120fps 视口回放与毫秒级冷启动。
   - 上层绝不逼迫 AI 写 Rust/C++ 或背诵几百个预设菜单，而是把 **TS/JS 整片脚本 + 无上限二进制 Canvas2D 指令流 + 一等的多 Pass WGSL Shader + 真 3D 点云/线框/子场景纹理卡片 + 可选离屏 Web/Three.js 层 + Python 共享内存渲染器** 直接接入 GPU Render Graph。
2. **程序永不内置 AI 模型，本地文件即真理源**
   - 坚持 **Files First → CLI Second → Compact MCP Last**。
   - 外部 Agent（Codex / Claude Code / Cursor / 未来的任意编程模型）用原生文件工具和命令行创作；人类用 Studio 实时审片、时间轴精修、**Canvas Inbox 圈选派单**，双方共同编辑同一份本地工程，共用统一校验、原子事务与单步撤销。
3. **默认宽容，按需严格（Progressive Strictness）**
   - 先让 AI 零摩擦把作品做出来，再按需提升为 UI 精细可编辑（稳定 ID Overrides + 字面量写回），绝不把「编辑器内部假设」变成「AI 创作入口的硬拦截」。
4. **宁缺毋滥，拒绝功能拼盘**
   - 专注做好一件事：**可编程动态视觉与音画合成引擎 + 人机共编工作站**。任何不属于主轴的垂直软件形态（PPT、完整 DAW、造字、手绘、自研 Git、重型蓝图画布）一律不进入核心仓库，未来需要时只通过隔离插件协议扩展。

---

## 二、从 Vmotion v1 提取的资产 vs 坚决舍弃的包袱

| 维度 | 从 v1 提取并升级的黄金思想 | 这次重构坚决舍弃的历史包袱 |
|---|---|---|
| **人机协同** | Files-First、稳定 ID Overrides、JSX 字面量写回、Canvas Inbox（框选/遮罩+源码行号+MCP Sampling 追问）、`AGENT_ON_HOLD` | 163 个细碎领域预设工具、强路径正则与冗长多文件手动登记 |
| **渲染引擎** | 确定性时钟与种子随机、预览/导出完全同源、视觉自检闭环（`sample` / `audit` / `determinism`） | Node 单线程驱动 Skia CPU、跨 stdio 管道来回拷贝 RGBA、`fullSceneGpu: false` 3 算子 GPU、CPU 玩具 3D 光栅器、HTTP 整帧拉取预览 |
| **音频能力** | 响度规范化（LUFS/True Peak）与音画精确对齐 | FL Studio 式完整 DAW（Pattern/Piano Roll/Channel Rack/Mixer）；v2 改为真实时回放混音 + 完整 FFT 频谱与 PCM 波形分析 |
| **布局与文字** | Rust `taffy` Flex/Grid 布局、开箱即用的内置 CJK 字体 | WASM 包装层与弱化的 CSS 子集拦截；v2 同进程直连 `taffy` + Skia GPU + HarfBuzz/DirectWrite 精排 |
| **工程与版本** | 原子事务写盘、单步共享撤销、候选预检（Preflight） | `.vmotion/history/` 自研 Git（直接拥抱真实 Git）；V1 暂不做多机高并发协同服务器 |
| **品类边界** | 纯粹的视频 / 动效 / PV / 数据可视化 / 静态高分海报引擎 | PPTX 双向解析（1,900 行）、偏旁造字、逐帧手绘、UE 风格蓝图画布 |
| **工程基础设施** | 单向分层 DAG 架构门禁、严格性能取证 | 14.5 万行单体 TS 与 35 层 OOM 绕过脚本 `typecheck.mjs` |

---

## 三、文档导航

| 文档 | 内容说明 |
|---|---|
| [01-ARCHITECTURE.md](docs/01-ARCHITECTURE.md) | 总体分层架构、Rust Cargo Workspace 与极薄 C++ ABI 边界、线程与显存模型、Studio 混合原生 UI 选型、安全与信任边界 |
| [02-RENDER-GRAPH-AND-MEDIA.md](docs/02-RENDER-GRAPH-AND-MEDIA.md) | 线性光 HDR `wgpu` Render Graph、Skia GPU 2D 与二进制绘制指令流、3D 粒子/线框/子场景纹理、多 Pass WGSL 后处理、`libav*` 零拷贝编解码、实时音频与 FFT/波形管线 |
| [03-AI-AUTHORING-AND-FREEDOM.md](docs/03-AI-AUTHORING-AND-FREEDOM.md) | 面向《world.execute(me);》及以上级别作品的 AI 五大自由创作面：Code-First 单文件整片、`<canvas>` 无上限直绘、内联多 Pass `<shader>`、`prepare()` 预模拟、`<web>` 零拷贝 Three.js/HTML 层与 Python 共享内存 |
| [04-HUMAN-AI-COEDITING-AND-MCP.md](docs/04-HUMAN-AI-COEDITING-AND-MCP.md) | 人机双向协同协议：稳定 ID Overrides 与 AST 写回、GPU Canvas Inbox、原子事务与共享撤销、原生 Git 协作、Compact MCP 精简协议（≤15 核心工具）与视觉自检闭环 |
| [05-ROADMAP-AND-MILESTONES.md](docs/05-ROADMAP-AND-MILESTONES.md) | 防烂尾分阶段落地路线（Phase 0 → Phase 3）、每个阶段的硬性量化验收指标与明确 Non-Goals |
