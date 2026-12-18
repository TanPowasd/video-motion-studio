# 04 · 人机共编、Canvas Inbox、Compact MCP 与视觉闭环

如果只有「极高自由度的代码渲染」，Vmotion 就只是更快的 Remotion；真正让 Vmotion 不可替代的，是我们在 v1 里验证成功、并在 v2 用原生架构彻底放大的一整套**人机双向共编体验**。

---

## 一、人机协作黄金通道：Files First → CLI Second → Compact MCP Last

| 优先级 | 通道 | 适用场景 | v2 相对 v1 的升级 |
|---|---|---|---|
| **1** | **直接编辑工程文件**（`video.tsx` / `.wgsl` / `.py` / `.json`） | 95% 的主创作、改结构、写动效与 Shader | 原生 Rust `notify` 热重载 `< 50ms`；非法改动保持上一份可运行画面，绝不白屏崩溃 |
| **2** | **`vmotion` 单二进制 CLI** | 校验、抽帧看图（`sample`）、视觉审计（`audit`）、硬件渲染导出 | Rust 静态二进制冷启动 `< 30ms`（告别 `tsx` 首次编译等几十秒）；结构化 JSON 输出与标准退出码 |
| **3** | **`vmotion mcp` Compact MCP** | 实时连接运行中的 Studio：接收 Canvas Inbox 派单、读取当前播放头与选中态、主动追问 | 彻底砍掉 163 个细碎预设工具，收敛为 **12–15 个正交核心工具**，上下文体积极致压缩 |

---

## 二、稳定 ID Overrides + AST 字面量写回（双向可逆编辑）

保留并精炼 v1 最巧妙的机制之一：
1. **人在 Studio 里直接拖改（不破坏 AI 的源码）**：
   - 人类选中保留式 JSX 生成的任意具名元素（例如字幕 `caption`、标题 `hero/title`、终端面板 `hud/log`）调整位置、字号、配色、透明度或外露参数（`parameters`）。
   - 修改原子写入 `.vmotion/overrides.json`（按稳定嵌套 ID 索引），立即反映在实时 GPU 视口和导出成片中，**AI 的 `.tsx` 源码一字未动**。
2. **源码安全写回（Write-back）**：
   - 当人类确认微调满意，可点击「写回源码」或由 Agent 运行 `vmotion writeback --apply`。
   - 基于 Rust `oxc` AST 精确替换 `.tsx` 中的字面量属性（如 `fontSize={32}` → `fontSize={38}`），对表达式驱动或布局驱动属性自动跳过并保留在 Overrides 中，同时生成标准 diff 供审查。
3. **共享单步撤销与 `AGENT_ON_HOLD`**：
   - 人类 UI 操作、外部 Agent 直接改文件、以及 MCP 修改全部进入同一条变更流（Change Feed）与同一份共享撤销栈（`Ctrl+Z` 一键回退外部 AI 的误改）。
   - 人类在 Studio 顶部可一键开启「暂停外部写入（`AGENT_ON_HOLD`）」，此时 MCP 写请求返回明确状态码，文件热重载暂缓直到人工恢复。

---

## 三、GPU 加速画布指令（Canvas Inbox）

Canvas Inbox 是「人类导演 + 外部 Coding Agent 执行」最自然的交互界面，v2 将其从 v1 的 2D DOM 叠加升级为 **GPU 原生交互体验**：

```text
人类在 60fps 视口暂停在 01:25.4 ──▶ 用框选/画笔直接圈出「少女右侧发丝遮住了终端文字」
                                        │
                                        ▼
                vmotion-service 打包结构化请求至 .vmotion/requests/<id>.json
                ├── 时间定位：frame / seconds / beatIndex / 当前所在 Section
                ├── 空间定位：画笔遮罩 PNG (<id>-mask.png) + 归一化包围盒
                ├── 精确源码映射：命中的节点稳定 ID、对应 .tsx/.wgsl 文件路径与精确行号、当前求值属性
                └── 可选视觉上下文：当前帧高清截图 PNG（默认按需拉取，省 Token）
                                        │
                    ┌───────────────────┴───────────────────┐
                    ▼ (支持 MCP Sampling)                    ▼ (普通 CLI/MCP Agent)
         主动推送给已连接 AI，支持 AI 结构化追问         Agent 通过 vmotion inbox wait / claim 接单
         （问题仅在 Studio 弹窗，不打断终端）             修改文件 → 抽帧自检 → inbox done 提交总结
```

- **Shader / `<canvas>` 区域的精准归属**：即使人类画笔圈中的是 `<canvas>` 直绘或 `<shader>` 区域（没有细粒度 JSX 子节点），Inbox 也会精确返回**承载该区域的 `<canvas>` / `<shader>` 源码文件、行号、当前帧所有传入参数与音频状态**，让 AI 立刻知道该改哪段代码。

---

## 四、Compact MCP 精简协议设计（从 163 个减到 ~14 个）

v1 的 163 个工具本质是把大量「只需直接编辑代码/JSON 或调用通用原语」的操作硬拆成了专用 RPC（如 `slides_*`、`glyphs_*`、`blueprint_*`、`repeater_*` 等）。

v2 的 MCP **回归克制与正交**，默认只提供两类共约 14 个核心工具（全部带严格标注 `readOnlyHint` / `idempotentHint`）：

1. **感知与导航（Read）**：
   - `project_context`：一页返回工程结构、时间线分幕、音频/BPM、当前播放头、选中项、未解决诊断与外部改动摘要。
   - `frame_sample`：按时间点/分幕/节拍批量生成拼图缩略图（contact sheet）或单帧原图（返回本地路径，默认绝不把巨型 Base64 塞进文本 JSON）。
   - `visual_audit`：对指定帧/区间执行自动化视觉体检（文本截断、元素越界、意外遮挡、对比度过低、全黑/全透帧、确定性双渲染零差检测）。
   - `perf_profile`：返回单帧各 Render Graph Pass（Skia / 3D / Shader / Audio / Script）的真实 GPU/CPU 耗时热力，帮 AI 精准定位掉帧元凶。
2. **协同与控制（Co-edit & Inbox）**：
   - `inbox_wait` / `inbox_get` / `inbox_ask` / `inbox_done`：完整 Canvas Inbox 接单、按需拉取遮罩与截图、向 Studio 内的人类发起结构化反问、提交结果。
   - `project_validate` / `project_preflight`：静态校验 + 抽帧试渲染候选方案（无需落盘破坏当前工程）。
   - `project_writeback`：规划或执行 Overrides 写回源码。
   - `project_undo` / `render_export`：撤销与异步硬件编码导出控制。
   - `tools_search` / `tool_call`：保留轻量扩展入口，供未来用户安装的第三方工程插件按需发现，**核心不再膨胀**。

---

## 五、视觉自检闭环：让 AI 真正「看得见自己做的片子」

AI 写程序化 PV 最怕「代码没报错，但画面黑屏/文字叠在一起/节奏错半拍」。v2 把视觉自检做成极速一等命令行体验：

1. **按分幕 / 节拍自动抽帧拼图**：
   - `vmotion sample --every-section --cols 4 -o .vmotion/review.png`：几十毫秒内用 GPU 渲染整部 3 分半 PV 的关键幕拼图，AI 看一张图就能全局验收构图、配色转场与字幕位置。
2. **结构化视觉体检（`vmotion audit`）**：
   - 检测保留式文字节点溢出与截断、关键节点相互遮挡、空帧/黑帧异常、HDR 过曝比例失控、以及音画响度超标（LUFS / True Peak）。
3. **单帧差异对照（`vmotion diff`）**：
   - 修改代码后可一键与上一版本（或 Git HEAD）输出指定帧的并排对照图 + 像素热力差图，让 AI 精准确认「只改到了想改的地方」。

---

## 六、拥抱原生 Git，彻底取消自研版本控制系统

- v1 在 `.vmotion/history/` 自己实现了分支、HEAD、三路合并、变基和冲突面板，却与用户真实的 `.git` 割裂成两套历史。
- v2 的明确策略：
  - **本地瞬时保护**：保留轻量的「操作撤销栈 + 原子写盘日志（`.vmotion/journal.json`）」，保证单次会话内人机互编随时 `Ctrl+Z` 零风险。
  - **长期版本、分支、历史对比**：100% 交给标准 **Git**（所有工程源码均为人类与 AI 原生可读的纯文本 `.tsx`/`.wgsl`/`.json`，Studio 内如需展示历史，仅做薄薄一层 `git` 只读封装，绝不重造第二套 VCS）。
