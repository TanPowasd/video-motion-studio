# 01 · 总体架构：Rust 核心 + 极薄 C++ ABI + 自由脚本层

本文档定义 Vmotion v2 的宏观分层、模块职责、进程/线程模型、UI 宿主形态以及安全边界，所有设计围绕两个硬指标展开：
1. **性能目标**：1080p60 实时无丢帧预览、4K60 HDR 硬件编码高速导出、CLI/MCP 冷启动 `< 30ms`。
2. **自由目标**：AI 写任意视觉创意不被节点上限、僵硬 Schema 或方言规则卡死，且始终保持可随机 Seek 与人机可共编。

---

## 一、五层单向 DAG 架构

从底向上严格单向依赖（保留并升级 v1 的架构门禁思想，用 Cargo Workspace 依赖图在编译期强制锁死，不允许任何跨层回环）：

```text
Layer 4 · 交互与外部入口（无业务逻辑，纯薄外壳）
  ├── vmotion-cli        单二进制命令行（validate / sample / frame / render / audit / mcp）
  ├── vmotion-mcp        Compact MCP Stdio 服务端（精简核心入口 + 按需能力发现）
  └── vmotion-studio     桌面工作站（Rust 原生窗口 + wgpu 实时视口 + 轻量化 UI 面板）

Layer 3 · 统一工程服务与人机协同（UI / CLI / MCP 共享唯一真理源）
  └── vmotion-service    工程加载/热重载、候选预检、原子事务日志、共享撤销栈、
                         稳定 ID Overrides、AST 写回、Canvas Inbox 调度、视觉审计

Layer 2 · AI 高自由度创作运行时（多范式统一编译到 IR / 指令流 / 纹理）
  └── vmotion-runtime    Code-First TS/JS 执行桥（支持工程本地 node_modules）、
                         二进制 Canvas2D 指令流解码、prepare() 确定性预模拟缓存、
                         Python/外部渲染器共享内存 Worker、可选 WebView2/CEF 离屏层

Layer 1 · Rust 核心引擎（全显存驻留 · 确定性求值）
  ├── vmotion-model      有理数帧时钟、极简可扩展 IR、参数系统、时间线与音画轨道
  ├── vmotion-layout     原生 Rust Taffy（Flex/Grid）+ 文字度量缓存（零 WASM）
  ├── vmotion-audio      实时音频混合/播放（cpal）、音频解码、2048pt FFT 频谱与 PCM 波形、LRC/SRT
  └── vmotion-graph      统一 wgpu Render Graph（DX12 / Vulkan / Metal）：
                         3D 渲染管线 + 多 Pass WGSL 后处理 + 子场景纹理合成 + Swapchain 呈现

Layer 0 · 极薄 C++ 原生桥接层（只封装 C/C++ 工业库，经纯 C ABI 暴露给 Rust）
  ├── native-skia        Skia GPU（Ganesh / Graphite）2D 矢量、路径、混合模式、HarfBuzz/DirectWrite CJK 排版
  ├── native-ffmpeg      FFmpeg libavformat / libavcodec / libavfilter 同进程硬解（D3D11VA/NVDEC/VideoToolbox）与硬编（NVENC/QSV/AMF/VT）
  └── native-webtex      （Phase 3 可选）WebView2 (Win) / WKWebView (macOS) / CEF 离屏共享 GPU 纹理采集
```

---

## 二、为什么是「Rust 主导 + C++ 极薄胶水」，而不是全 C++ 或全 Rust？

| 模块 | 选型 | 核心理由 |
|---|---|---|
| **GPU Render Graph / 3D / WGSL** | **Rust (`wgpu`)** | 一次编写原生跑在 DX12 / Vulkan / Metal 上，天然原生支持 WGSL 计算/片元/顶点管线，内存安全无显存悬垂指针，且和 DX12/Vulkan 互操作（Shared Texture）成熟 |
| **Flex / Grid 布局** | **Rust (`taffy`)** | 与 v1 同一布局引擎，但从 WASM 变成同进程零开销调用，性能提升一个数量级 |
| **实时音频与 FFT 分析** | **Rust (`cpal` + `symphonia` + `rustfft`)** | 无 GC 抖动，可把音频解码、实时混音、响度测算、128 段频谱与波形分析统一进同一套零锁环形缓冲 |
| **工程服务 / CLI / MCP** | **Rust (`tokio` + `notify` + `serde`)** | 单静态二进制冷启动 `< 30ms`（彻底告别 Node + `tsx` 动辄几秒启动和 OOM `typecheck`） |
| **2D 矢量 / Canvas2D / CJK 精排** | **C++ (`Skia GPU` + C ABI)** | 2D 抗锯齿路径、复杂混合模式、阴影模糊、Canvas2D 语义 100% 完整度、以及中日韩混排/Emoji/字体回退（HarfBuzz + DirectWrite/CoreText），Skia 仍是不可替代的工业金标准；将其严格限制在 `native-skia` 薄 C ABI 内，绝不泄漏 C++ 复杂度到业务层 |
| **音视频编解码与容器封装** | **C++ (`FFmpeg libav*` + C ABI)** | 消灭旧版频繁 `spawn ffmpeg.exe` 与管道拷贝；直接同进程把 GPU 纹理或共享显存送进硬件编码器（NVENC/QSV/AMF/VideoToolbox），4K60 导出吞吐拉满 |

> **硬性红线（C++ 代码预算）**：`native-skia` 与 `native-ffmpeg` 每一层只做薄封装，禁止在 C++ 中写任何时间线逻辑、工程解析、UI 状态或业务策略。所有内存生命周期由 Rust RAII 句柄统一管理。

---

## 三、Studio 桌面工作站的未来最优 UI 形态

桌面 UI 的核心矛盾在于：
- **纯 Electron / 纯 Web UI**：拿不到真正的零拷贝原生 GPU 视口（像 v1 那样通过 HTTP 传整帧 RGBA/PNG 进 `<canvas>`，60fps/4K 必卡）。
- **纯 Rust 立即模式 UI（`egui` / `iced`）**：开发复杂中文时间轴、Diff 对比弹窗、Canvas Inbox 富文本输入、Windows/macOS CJK 输入法兼容性以及皮肤打磨耗时极大，容易拖垮迭代速度。

### 决策：混合原生壳（Native GPU Viewport + Thin System WebView Chrome）

```text
┌────────────────────────────────────────────────────────────────────┐
│  OS 原生主窗口（Rust winit / Win32 DirectComposition / Metal）       │
│  ┌──────────────────────────────┬────────────────────────────────┐ │
│  │  原生 wgpu GPU 视口（底层直出）  │  轻量化 WebView UI 面板         │ │
│  │  • 60/120fps Swapchain 直绘   │  • 顶栏 / 场景树 / 属性面板      │ │
│  │  • 零拷贝预览与实时帧同步       │  • 时间轴交互与音频波形          │ │
│  │  • GPU 画笔涂抹 Canvas Inbox  │  • Canvas Inbox 对话与 Diff 弹窗 │ │
│  │  • 实时 3D 线框与安全框叠加     │  • CJK 输入法与现代 CSS 排版     │ │
│  └──────────────────────────────┴────────────────────────────────┘ │
│            ↕ 同进程零序列化二进制命令 / 轻量 JSON-RPC                │
│                     vmotion-service + vmotion-graph                │
└────────────────────────────────────────────────────────────────────┘
```

**为什么这是未来 3–5 年的最优解**：
1. **视口零妥协**：视频画面 100% 由 Rust `wgpu` 直接呈现到原生窗口 Surface，绝不经过 WebView 像素拷贝，支持 HDR 与 120Hz 高刷拖轴。
2. **体积轻盈**：Windows 复用系统内置 WebView2、macOS 复用 WKWebView，不再捆绑 200MB 重复 Chromium（便携包体积大幅缩水）。
3. **UI 开发效率高 + CJK 完美**：所有表单、Diff、弹窗、中文 IME 享受现代 Web 生态，且 UI 层严禁持有任何渲染逻辑（永远不超过 1.5 万行代码预算）。
4. **顺手赋能 `<web>` 逃生舱**：系统 WebView2 / 离屏浏览器底座天然可复用来为 AI 提供可选的 HTML/CSS3D/Three.js 渲染通道。

---

## 四、线程与显存（GPU）执行模型

彻底摒弃 v1 的单线程事件循环 + 多子进程 stdio 拼接模式，采用**四条职责清晰、无阻塞的常驻线程域**：

1. **Main / Window Thread**：仅处理 OS 窗口事件、输入与 UI 调度，严禁做任何文件 I/O、脚本求值或像素计算。
2. **GPU Render Thread（唯一持有 `wgpu::Device` / Skia `DirectContext`）**：
   - 串行提交 GPU Command Buffer，保证确定性与零竞态。
   - 维护**显存纹理池（Texture Pool）**与**帧级 LRU 缓存**，中间图层、子场景纹理、多 Pass Bloom 缓冲全部留在 VRAM，按预算自动回收。
   - 预览时直接 Present 到窗口 Swapchain；导出时直接把最终纹理传递给硬件编码器队列（异步流水线：渲染帧 N+1 与编码帧 N 并行）。
3. **Script & Prepare Worker Pool**：
   - 运行 TS/JS 组件求值、二进制绘图指令生成、`prepare()` 预模拟与 Python 共享内存 Worker。
   - 导出阶段支持多帧**前瞻求值（Lookahead Frame Evaluation）**：在 GPU 渲染帧 N 时，Script Worker 已在准备帧 N+1、N+2 的二进制绘制指令，彻底消除 CPU-GPU 气泡。
4. **Real-Time Audio Thread（高优先级无锁）**：
   - 只从无锁环形缓冲读混音后的 PCM 样本推给声卡，确保拖动/播放时绝不爆音，同时以音频时钟作为回放主时钟（Audio-Master Sync）驱动视频帧号。

---

## 五、安全与信任边界（从第一天就补齐 v1 的盲区）

v1 的问题在于把「本地自由执行代码（无沙箱 `worker_threads` / Python）」和「远程协同 / 第三方包导入」混在了一起。v2 明确采用**双级信任模型**：

- **Trusted Local Project（默认本机信任模式）**：
  - 用户自己和信任的本地 AI Agent 在本机创作时，**零束缚开放全部能力**（本地 `node_modules`、Python 脚本、FFmpeg、系统字体、自由文件读取）。
  - 核心原则：**不对自己和自己的本地 Agent 设无意义的假沙箱**。
- **Untrusted / Imported Project（外部下载工程或社区模板）**：
  - 首次打开未签名/未知来源工程时，默认进入 **Safe Preview 只读模式**：禁用 Python Worker、禁用外部脚本执行、禁用网络与工程目录外文件访问，仅允许纯声明式/受限沙箱脚本预览。
  - 必须经用户显式点击「信任此工程目录」（写入本机信任清单，类似 VS Code Workspace Trust）后才开放完整代码执行权限。
- **无远程 RCE 面**：V1 不暴露接收任意代码推送的网络服务；未来若做远程渲染集群，也必须基于显式容器隔离与签名授权，不混入普通桌面客户端。

---

## 六、代码库与目录规划（未来实施时的目标骨架）

```text
vmotion-v2/
├── Cargo.toml                     # Rust Workspace 根配置
├── crates/
│   ├── vmotion-model/             # 帧时钟、IR、时间线、参数与诊断模型
│   ├── vmotion-layout/            # Taffy Flex/Grid + 文本度量
│   ├── vmotion-audio/             # 音频解码、实时混音、响度、FFT 频谱与波形、歌词
│   ├── vmotion-graph/             # wgpu Render Graph、3D、多 Pass WGSL、纹理池
│   ├── vmotion-runtime/           # TS/JS 脚本桥、二进制绘图指令流、pre-sim、Python SHM
│   ├── vmotion-service/           # 工程服务、事务、撤销、Overrides、Write-back、Canvas Inbox
│   ├── vmotion-mcp/               # Compact MCP 协议实现
│   ├── vmotion-cli/               # 单二进制 CLI 入口
│   └── vmotion-studio/            # 原生窗口 + wgpu 视口 + 轻量 WebView 宿主
├── native/
│   ├── skia-bridge/               # 极薄 C++ Skia GPU C ABI 封装
│   ├── ffmpeg-bridge/             # 极薄 C++ libav* 硬解/硬编 C ABI 封装
│   └── webtex-bridge/             # (Phase 3) 离屏共享 GPU 纹理采集 C++ 封装
├── sdk/                           # 面向 AI 与创作者的 @vmotion/sdk (TS 类型与轻薄 API)
├── studio-ui/                     # 极薄前端 UI 壳（严格控制在轻量化预算内）
├── skills/vmotion/                # 随引擎同步更新的外部 Agent Skill 指南
└── benchmarks/                    # 基准压测工程（含 world.execute(me) 级 1080p60 压力测试）
```

### 硬性反膨胀守则
1. **单文件预算**：源码文件原则上不超过 800 行（超出即按职责拆模块）。
2. **UI 零业务**：`studio-ui/` 不得包含任何渲染、时间线求值或工程校验逻辑，所有状态变更经 `vmotion-service` 统一处理。
3. **不重复造轮子**：不自研 Git、不自研 DAW、不自研 PPT/PSD 编辑器；所有超出「可编程动态视觉与音画合成」核心边界的需求，必须先证明其无法通过「自由脚本层 + 通用原语」解决，否则不入核心仓。
