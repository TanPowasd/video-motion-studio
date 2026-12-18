# 05 · 分阶段落地路线图、基准验收与防膨胀红线

重写原生引擎最大的风险不是技术难点，而是**「一口气写大半年连一张成片都出不来」**或者**「边写边塞无关功能导致再次膨胀」**。
本路线图采用 **「引擎先出核弹级成片 → 再建 60fps 审片与人机共编 → 最后接通终极逃生舱与分发」** 的四阶段演进策略，每个阶段都有不可含糊的量化验收门禁。

---

## Phase 0 · 骨架、原生依赖清单与架构门禁

**目标**：建立干净的编译与跨层门禁地基，消灭后期构建泥潭。

- **交付物**：
  - Rust Cargo Workspace 骨架与单向依赖检查（编译期锁定 `Layer 0 → Layer 4` DAG）。
  - `native/skia-bridge` 与 `native/ffmpeg-bridge` 的固定版本预构建清单与 CMake/C ABI 绑定验证（支持 Windows x64 首发，预留 macOS/Linux 条件编译接口）。
  - 确定性基础测试框架（CI 自动跑核心构建 + GPU 渲染黄金帧比对，Windows CI 支持 DX12 硬件或 WARP 回退验证）。
- **过关门禁**：
  - 全仓干净增量构建 `< 15s`（告别 v1 的 35 层 `tsc` OOM 脚本）。
  - 能同进程完成「Skia GPU 画中文标题 + 矢量路径 → 共享给 `wgpu` 纹理 → `libavcodec` 硬件编码输出 3 秒 MP4」最小通路。

---

## Phase 1 · 原生核心渲染内核 + 《world.execute(me);》级标杆实测（最关键阶段）

**目标**：先不做复杂编辑器 UI，集中全部火力把**原生渲染性能**与**AI 创作自由度**一次性打穿到目标上限。

- **交付物**：
  1. **`vmotion-graph` 完整线性光 HDR Render Graph**：
     - `RGBA16F` 线性工作空间、显存纹理池、多 Pass WGSL 后处理链（内置 HDR Bloom、水面倒影折射、CRT/色散）。
     - 5 大原生 3D 原语：GPU Instanced 点云粒子、抗锯齿发光线框/丝带、网格 Morph Targets、**Sub-Scene Render-to-Texture 3D 卡片**、可动画摄像机。
  2. **`vmotion-runtime` 高自由度脚本引擎**：
     - 支持 Code-First 单文件 `video.tsx` + 自动资产发现 + 组件内 `<audio>` 声明。
     - `<canvas draw={(ctx, clock, audio) => ...} />` 二进制绘制指令流（零 10,000 节点限制）。
     - `prepare()` / `simulate()` 确定性预模拟缓存与项目本地 `node_modules` 解析。
  3. **`vmotion-audio` 音频分析与混音**：
     - 解码、多轨混音、响度标准化（LUFS/True Peak）、完整 `spectrum[128]` + `waveform[512]` + 节拍与 LRC/SRT 歌词时钟。
  4. **`vmotion-layout` & `vmotion-cli`**：
     - 原生 `taffy` 布局、`vmotion validate / sample / frame / audit / render` 单二进制命令。
- **硬性过关门禁（标杆验收）**：
  - 让外部 AI Agent 仅靠读写文件 + CLI，从零创作一段 **60 秒 1080p60（3,600 帧）《world.execute(me);》风格基准短片**，必须同时包含：
    - ≥ 50,000 粒子的 3D 点云人形 + 旋转星座线框
    - ≥ 1,000 锚点的程序化发丝/雕花 `<canvas>` 直绘 + 水面倒影
    - 至少 6 个实时子场景贴图的 3D 悬浮旋转卡片环
    - 全局多级 HDR Bloom 与冷青→猩红瞬间反转
    - 真音频 `spectrum` + `waveform` 驱动的示波器、频谱柱与歌词同步终端 HUD
  - **性能指标**：1080p60 导出帧率显著高于实时（目标 `≥ 120fps` 硬件编码吞吐，即 3 分半全片在主流独显上 `≤ 2 分钟` 导出完毕）；双渲染确定性像素最大误差 `0`。

---

## Phase 2 · 实时 60fps Studio 工作台 + 人机双向共编闭环

**目标**：把 Phase 1 的核弹级引擎装进真正好用的原生桌面工作台，打通「人类导演 + 外部 AI 协同」。

- **交付物**：
  1. **`vmotion-studio` 混合原生壳**：
     - OS 原生窗口 + **`wgpu` 零拷贝 60/120fps 实时视口**（带实时声卡音频主时钟同步播放，彻底告别离线回退）。
     - 轻量化系统 WebView UI 面板：极简多轨时间轴（含音频真实波形）、场景与参数检查器、性能热力条、变更流与 Diff 审阅。
  2. **双向可逆编辑闭环**：
     - 文件热重载（`< 50ms` 生效，错误改动保留上一好帧）、稳定 ID Overrides 拖改、Rust `oxc` AST 字面量写回、原子事务日志、共享 `Ctrl+Z` 撤销与 `AGENT_ON_HOLD`。
  3. **GPU Canvas Inbox & Compact MCP**：
     - 视口内直接 GPU 框选/画笔涂抹遮罩，打包源码行号/属性/遮罩图到 `.vmotion/requests/`。
     - `vmotion mcp` 精简核心协议（≤ 15 个工具）+ MCP Sampling 主动推送与 Studio 内结构化追问。
     - 配套新版 `skills/vmotion/SKILL.md`（同步精简，无历史包袱）。
- **硬性过关门禁**：
  - Phase 1 的《world.execute(me);》标杆工程在 Studio 中可 **1080p 实时 60fps 音画同步回放**、任意拖动时间轴 `< 16ms` 出帧。
  - 完成一次完整端到端人机协同实测：人类用 Canvas Inbox 圈选画布某处要求修改 → 外部 Agent 接单改代码 → Studio 热重载验证 → 人类微调某行字幕字号并一键写回源码 → 最终无损导出。

---

## Phase 3 · 终极自由逃生舱、4K60/HDR 压测与正式分发

**目标**：封顶表达力上限与工程交付品质，达到公开稳定发布标准。

- **交付物**：
  1. **`<web>` 零拷贝离屏 Web/Three.js/HTML 渲染层**（`native/webtex-bridge`）：
     - 确定性时钟注入 + DXGI/Metal 共享 GPU 纹理直接进入 `wgpu` Render Graph，AI 可无缝混用 Three.js、HTML+Tailwind、ECharts、SVG 与原生 3D/Bloom。
  2. **升级版 Python 共享内存渲染器（`<python>`）**：
     - 零拷贝共享内存帧传递，兼容 NumPy / PyTorch / SciPy / Manim 离线或逐帧算法生成。
  3. **长片 / 4K60 / 10-bit HDR 压力验收**：
     - 真实 30 分钟+ 长片与 4K60 工程的显存池上限控制、断点续渲染与内存零泄漏验收。
  4. **极简便携版 & 安装包分发**：
     - 单一干净目录（内置 CJK 字体、Skia/FFmpeg 必要动态库、合规开源许可与源码清单），无需用户预装 Node.js 或 FFmpeg，支持 Windows 双击即用与一键注册 CLI/MCP。

---

## 长期守卫：明确的 Non-Goals（V2 核心仓坚决不做清单）

为防止 Vmotion v2 重蹈 v1「什么都做、最后 14.5 万行压垮核心」的覆辙，以下事项**永久不进入核心引擎与默认 UI**（仅允许未来作为外部独立插件或生态工具存在）：

1. **绝不内置 AI 模型、API Key 管理或内置对话聊天壳**（始终做最强本地创作引擎，服务所有外部 Agent）。
2. **绝不重造 Git 版本控制系统**（只做瞬时撤销栈与原子写盘，历史分支归属真实 Git）。
3. **绝不内置完整 DAW 编曲工作站**（不做 Pattern / Piano Roll / Channel Rack；专注音画混音、实时播放、响度与频谱分析）。
4. **绝不内置 PPTX 办公演示编辑器、偏旁造字器、逐帧手绘软件或 UE 风格重型节点蓝图画布**。
5. **绝不以「牺牲核心 60fps 实时性与 AI 代码自由度」为代价去堆叠上百个细碎预设 MCP 工具**。
