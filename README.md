# Vmotion v2 (`v0.1.0-pre.1`) — AI 原生全栈影音创作工作站

> **Native Rust + C++20 GPU Workstation · 零内置 AI 模型 · 本地文件即真理源（Files First → CLI Second → Compact 15-Tool MCP Last）**

Vmotion v2 是一个面向**外部 AI Agent（Claude Code / Cursor / Antigravity / Codex 等）与人类导演双向协同**的本地原生影音创作平台。程序本身绝不内置或调用 AI 模型——外部 Agent 直接读写纯文本工程文件并用原生命令行与极简 MCP 完成创作、视觉自检和导出；人类在统一的原生桌面 Studio 中以 60/120fps 实时审片、精修参数、画布涂抹派单与单步撤销。

---

## 一、四大正交创作支柱

| 支柱 | 工程格式 / 组件 | 核心能力 | 外部专业软件互通 |
|---|---|---|---|
| **1. 程序化 PV & 动效引擎** | `video.tsx`<br>`.vmotion.json` | Rust 内嵌 `oxc` + `QuickJS-NG`（零 Node.js 依赖）、无上限二进制 `<Canvas>` 流（单帧 10 万+ 折线/发丝/粒子/3D 线框）、`<Scene3D>`（4× MSAA + 2048² PCF 软阴影 + `<CardRing>`/`<CardTexture>` 子场景 RTT）、DXR 1.1 光追与光学玻璃、内联多 Pass WGSL `<Shader>`、HDR Kawase Bloom / 水面倒影 / PV 风格化、`prepare()` 确定性预模拟缓存、以及 Workspace Trust 管控的 `<PythonLayer>`（SHM）与 `<WebLayer>`（离屏 WebView2） | 硬件编码 MP4（H.264 / HEVC / AV1 + `-14 LUFS` AAC）、高清 PNG / 拼图抽帧 |
| **2. AI 原生多轨非编与调色** | `NleTimelineSpec`<br>`.fcpxml` / `.otio` | 无限 `V1..Vn` / `A1..An` / 调节层 / 字幕轨、复合片段与标记；零手算偏移的原子非编操作（`razor_cut`、`ripple_delete`、`ripple_trim`、`roll_edit`、`slip_edit`、`slide_edit`、`split_av_jl_cut` J/L-Cut、`auto_silence_cut` 静音切除、`auto_beat_assembly` 卡点混剪）；GPU 绿幕抠像（含溢色抑制）、矢量遮罩与轨道遮罩、达芬奇三色轮 + 256 点 RGB/Luma 曲线 + HSL 限定器 + 3D LUT；AI 可读视频示波器数值与 720p 编辑代理 | **FCPXML v1.10 (`.fcpxml`) & OpenTimelineIO (`.otio`) 双向导入/导出**（Premiere Pro / DaVinci Resolve / Final Cut Pro） |
| **3. AI 原生音乐制作引擎（AI 版 FL Studio）** | `.vmmusic.json`<br>`<Music>` | Scale Lock 调性锁、Pattern / 钢琴卷帘 / 16-32 步与欧几里得鼓机 / 和弦与琶音器 / 确定性 Humanize / Playlist 编曲与参数自动化；纯 Rust 确定性复音合成器（减法/波表/7 声部 Unison、4-Op FM、808/909 物理建模鼓机）+ `.wav` 采样器 + `.sf2` SoundFont 真实乐器（`rustysynth`）；多总线混音台（4 段参数 EQ、**真实侧链压缩**、节拍延迟、FDN 混响、饱和、母带 `-14 LUFS`）；帧级 `audio.musicTriggers` 直接驱动画面 | **双向 Standard MIDI (`.mid`)、Master WAV & 逐轨分轨 Stems WAV 导出**（FL Studio / Ableton / Logic / Cubase） |
| **4. AI 原生 3D 建模与绑定动画** | `.vm3d.json`<br>`<Model3D>` | 参数化硬表面建模（SVG/Bezier `Extrude2D` 倒角挤出、`Lathe` 旋转车床、`LoftSweep` 3D 样条放样、Catmull-Clark/Loop 细分、镜像/阵列/弯曲/折痕、`AutoUV`）+ **平滑 SDF 布尔雕刻**（`smooth_union`/`subtract`/`intersect`/`twist`/`onion_shell` → Surface Nets 流形网格）+ 声明式骨骼 / 自动热权重蒙皮 / 解析 **2-Bone IK** / Look-At / 确定性弹簧物理链 / Morph 形态键 / 关键帧与节拍动画；直接进入 `vmotion-gpu` 线性混合蒙皮实时渲染 | **无损标准 `.glb`（glTF 2.0 二进制）+ 一键 `import_to_blender.py` 灯光/材质脚本**直入 Blender 精修 |

### 混合原生桌面 Studio 与人机共编

- **`vmotion-studio.exe`**：原生 `winit` 主窗口 + 零拷贝 `wgpu` 60/120fps 子视口 + `cpal` 实时音频主时钟（AudioMasterClock）+ `wry` 系统 WebView2 嵌入式轻量 React 19 UI（`rust-embed` 单文件打包，无需捆绑 Chromium）。
- **四合一工作区**：顶栏一键切换 **Edit（剪辑调色）| Motion（动效代码）| Music（音乐编曲）| 3D Forge（3D 建模绑定）**，共享同一实时 GPU 视口与同一份持久化撤销栈（`.vmotion/journal.json`）。
- **双向可逆协同**：`< 50ms` `notify` 热重载（错误编辑始终保留上一健康帧并标出精确 `file:line:col`）、稳定 ID `.vmotion/overrides.json` + `oxc` AST 源码字面量写回与 Diff 审阅、GPU Canvas Inbox 框选/画笔涂抹派单与 AI 追问弹窗、`AGENT_ON_HOLD` 写保护锁、双级 Workspace Trust。

---

## 二、3 分钟快速上手

### 1. 免安装便携版启动 Studio（Windows x64）

1. 解压发行包 `vmotion-v0.1.0-pre.1-win-x64.zip` 至任意本地目录（内置同级 `bin/ffmpeg.exe` 与 `fonts/` 开源 CJK 字体，开箱即用，无需配置系统 PATH 或安装 Node.js）。
2. 双击运行 **`vmotion-studio.exe`**，或从命令行直接打开工程：

```powershell
.\vmotion-studio.exe .\examples\world-execute-demo\video.tsx
# 或通过统一 CLI 启动：
.\vmotion.exe studio .\examples\ai-model3d-demo\mecha.vm3d.json
```

### 2. 原生单二进制 CLI（冷启动 `< 30ms`）

```powershell
# 环境体检（GPU / DXR / 同级 FFmpeg / 硬件编码器实测 / 字体 / WebView2）
vmotion doctor

# 初始化新工程（tsx-pv | nle-edit | music-pv | model3d | geometry | antibody | glass）
vmotion init ./my-pv/video.tsx --template tsx-pv

# 静态校验与资产检查（非法返回退出码 2）
vmotion validate ./my-pv/video.tsx

# 极速抽帧拼图 + 单帧高清快照（供 AI 视觉自检）
vmotion sample ./my-pv/video.tsx --every-section --cols 4 -o .vmotion/review-sheet.png
vmotion snapshot ./my-pv/video.tsx --time 2.5 -o .vmotion/hero.png

# 视觉 + 示波器 + 响度 (-14 LUFS) + 位级确定性 (max_diff == 0) 综合体检
vmotion audit ./my-pv/video.tsx

# 像素差异热力图对比（修改前后局部验证）
vmotion diff ./my-pv/video.tsx --frame 90 -o .vmotion/diff.png

# 将 Studio 内的视觉 Overrides 安全写回 video.tsx 源码字面量
vmotion writeback ./my-pv/video.tsx --apply

# 硬件加速渲染 MP4（自动探测 NVENC -> QSV -> AMF -> VideoToolbox -> libx264）
vmotion render ./my-pv/video.tsx -o ./out/final.mp4 --codec h264 --speed balanced

# 跨软件专业导出（Blender .glb + .py / PR & Resolve .fcpxml & .otio / DAW .mid & Stems）
vmotion export ./examples/ai-model3d-demo/mecha.vm3d.json --format glb -o ./out/mecha.glb
vmotion export ./examples/ai-model3d-demo/mecha.vm3d.json --format blender-py -o ./out/import_to_blender.py
vmotion export ./examples/ai-nle-montage-demo/edit.vmotion.json --format fcpxml -o ./out/edit.fcpxml
vmotion export ./examples/ai-nle-montage-demo/edit.vmotion.json --format otio -o ./out/edit.otio
vmotion export ./examples/ai-music-demo/song.vmmusic.json --format midi -o ./out/song.mid
vmotion export ./examples/ai-music-demo/song.vmmusic.json --format stems -o ./out/stems/

# 按需查看紧凑 Schema 指南（overview | tsx | nle | music | model3d，每次 < 3KB）
vmotion schema --topic model3d
```

### 3. 接入外部 AI Agent（Claude Code / Cursor / Antigravity / Codex）

1. **安装官方 Agent Skill**：将 [skills/vmotion/SKILL.md](skills/vmotion/SKILL.md) 提供给你的 Agent（包含黄金工作流、四大领域速查模板与强制视觉自检协议）。
2. **TypeScript 智能提示**：在 `video.tsx` 工程中引用 [sdk/index.d.ts](sdk/index.d.ts)（`@vmotion/sdk` `0.1.0-pre.1`，覆盖全部 24 个 JSX 组件、`Canvas2DContext` 批量原语、以及 `ProjectSpec` / `NleTimelineSpec` / `MusicSongSpec` / `Model3DSpec`）。
3. **配置 Compact 15-Tool Stdio MCP**：直接复制 [mcp-config.example.json](mcp-config.example.json) 中对应客户端的配置片段指向 `vmotion.exe mcp`：

```json
{
  "mcpServers": {
    "vmotion": {
      "command": "C:/Program Files/Vmotion/vmotion.exe",
      "args": ["mcp"]
    }
  }
}
```

> **Codex CLI 一键添加**：`codex mcp add vmotion -- "C:/Program Files/Vmotion/vmotion.exe" mcp`

**Compact MCP 工具清单（严格 15 个正交工具，启动目录 `< 4KB`，零 Base64 媒体泄漏）**：
- **感知与按需 Schema**：`project_context`、`schema_reference(topic=...)`、`probe_media`
- **原子编辑与协同**：`project_init`、`project_validate`、`project_edit`（遵守 `AGENT_ON_HOLD`）、`project_undo`、`project_writeback`
- **视觉自检与性能**：`frame_sample`、`visual_audit`（含视频示波器数值）、`perf_profile`
- **GPU Canvas Inbox**：`inbox_list`、`inbox_get`、`inbox_reply`
- **统一专业导出**：`export_artifact`（`mp4` / `glb` / `blender-py` / `midi` / `stems` / `wav` / `fcpxml` / `otio`）

---

## 三、跨软件专业工作流速查

- **导出至 Blender**：在 Studio **3D Forge** 点击导出或运行 `vmotion export <model.vm3d.json> --format glb`（可选追加 `--format blender-py`）。在 Blender 中 `File → Import → glTF 2.0 (.glb/.gltf)` 即可无损获得完整网格、自动 UV、PBR/透射/发光材质、骨骼层级、蒙皮权重、Morph 形态键与多段动画，或在 Blender Scripting 面板一键执行 `import_to_blender.py` 自动架设灯光与相机。
- **导出至 Premiere Pro / DaVinci Resolve**：通过 `vmotion export <proj> --format fcpxml` 或 `--format otio` 导出，保留多轨剪辑点、J/L-Cut 音画错切与标记，也可将外部 `.fcpxml` / `.otio` 直接导入 Vmotion 叠加程序化动效与 GPU 调色。
- **导出至 FL Studio / Ableton / 外部 DAW**：通过 `vmotion export <song.vmmusic.json> --format midi` 与 `--format stems` 分别输出标准多轨 `.mid`、`-14 LUFS` Master WAV 以及各乐器分轨 Stem WAV。

---

## 四、已验证基准性能与质量门禁

| 指标 | 实测 / 硬性门禁 | 说明 |
|---|---|---|
| **1080p60 2D+3D 混合渲染吞吐** | **`552.7 FPS`** | RTX 5080, 4× MSAA + 2048² PCF 阴影 + GPU-NV12 零拷贝硬件编码 |
| **跨次 / 随机 Seek 位级确定性** | **`determinism_max_diff == 0`** | 2D/3D、GPU 线性蒙皮、NLE 抠像/遮罩/曲线、音乐 DSP 与 `video.tsx` 全链路零差异 |
| **CLI 冷启动延迟** | **`< 30 ms`** | 原生静态编译二进制，告别 Node/`tsx` 首次编译等待 |
| **热重载响应** | **`< 50 ms`** | `notify` 防抖监听；语法错误保留上一健康帧并报告精确 `file:line:col` |
| **Compact MCP 上下文开销** | **`≤ 15` 工具 / `< 4,096 B`** | `schema_reference(topic=...)` 单次 `< 3 KB`；图像工具仅返回本地路径 |
| **工程静态检查** | **0 Clippy 警告** | `cargo clippy --workspace --all-targets -- -D warnings` + 全量单元测试 |

---

## 五、严格单向 15-Crate 架构图（编译期锁死无回环）

```mermaid
flowchart BT
    L0["Layer 0: vmotion-native-cpp (C++20 AVX2 Pixels, NV12, Bezier/Trim/Earcut)"]

    L1C["Layer 1: vmotion-core (Clock, IR, DrawStream, Geom2D, Mesh3D, Skin/Morph, RT, NLE/Grade IR)"]
    L1A["Layer 1: vmotion-audio (Symphonia, Mixer, LUFS, FFT, Lyrics, cpal AudioMaster Player)"]
    L1S["Layer 1: vmotion-assets (HarfBuzz/Bundled Fonts, Taffy, glTF, Image/HDRI/LUT)"]
    L1MU["Layer 1: vmotion-music (AI FL Studio: Score IR, Sub/FM/Drum/SF2 Synth, Mixer/Sidechain, MIDI/Stems)"]
    L1M3["Layer 1: vmotion-model3d (AI 3D: Parametric + Smooth SDF Sculpt, Rig/Skin/IK/Morph, .glb + Blender .py)"]
    L1NL["Layer 1: vmotion-nle (AI PR/Resolve: Multi-Track NLE Ops, Silence/Proxy, Scopes, FCPXML/OTIO)"]
    L1G["Layer 1: vmotion-gpu (wgpu HDR Graph: 4xMSAA, PCF, Skin/Morph VS, ChromaKey/Curves/Mask, 2D SDF, DXR)"]
    L1M["Layer 1: vmotion-media (HW Encoder Probe+Fallback, CREATE_NO_WINDOW, Sibling FFmpeg, VideoDecoder)"]

    L2P["Layer 2: vmotion-project (Unified .vmotion.json Schema & Evaluator)"]
    L2R["Layer 2: vmotion-runtime (oxc TSX/Resolver + QuickJS-NG + Binary Canvas + prepare() + Python SHM + WebLayer)"]

    L3["Layer 3: vmotion-service (Dual Loader, Hot-Reload, Overrides, AST Write-Back, Journal Undo, Trust, Canvas Inbox, Audit/Diff)"]

    L4C["Layer 4: vmotion-cli (Production CLI + Compact 15-Tool Stdio MCP)"]
    L4S["Layer 4: vmotion-studio (winit + Zero-Copy wgpu Viewport + wry WebView2 Embedded studio-ui)"]

    L0 --> L1C
    L0 --> L1G
    L0 --> L1M
    L1C --> L1A
    L1C --> L1S
    L1C --> L1MU
    L1C --> L1M3
    L1C --> L1NL
    L1C --> L1G
    L1C --> L1M
    L1A --> L1MU
    L1A --> L1NL
    L1M --> L1NL
    L1C --> L2P
    L1A --> L2P
    L1S --> L2P
    L1MU --> L2P
    L1M3 --> L2P
    L1NL --> L2P
    L1M --> L2P
    L1C --> L2R
    L1A --> L2R
    L1S --> L2R
    L1MU --> L2R
    L1M3 --> L2R
    L1NL --> L2R
    L2P --> L3
    L2R --> L3
    L1G --> L3
    L1M --> L3
    L3 --> L4C
    L3 --> L4S
    L1A --> L4S
    L1G --> L4S
```

---

## 六、从源码构建与便携发版验收

环境要求：Rust 1.98+（推荐 `x86_64-pc-windows-gnu` + GCC / MinGW-w64 或 MSVC）、Node.js 22+（仅构建 `studio-ui` 时需要，运行时零 Node 依赖）、FFmpeg 7+/8+。

```powershell
# 1. 全工作区严格 Lint 与测试
cargo clippy --manifest-path .\Cargo.toml --workspace --all-targets -- -D warnings
cargo test --manifest-path .\Cargo.toml --workspace

# 2. 构建嵌入式 Studio 前端
Push-Location .\studio-ui; npm install; npm run typecheck; npm run build; Pop-Location

# 3. 打包 Windows x64 便携版 Zip + SHA256SUMS.txt
powershell -ExecutionPolicy Bypass -File .\scripts\package.ps1

# 4. 隔离洁净 PATH 端到端发行验收（验证内置 FFmpeg / 示例渲染 / Compact MCP / Studio 截图）
powershell -ExecutionPolicy Bypass -File .\scripts\verify-release.ps1
```

---

## 七、延伸文档与许可

- [CHANGELOG.md](CHANGELOG.md) — `v0.1.0-pre.1` 完整发布记录
- [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) — 开源依赖与随包字体/FFmpeg/WebView2 许可声明
- [skills/vmotion/SKILL.md](skills/vmotion/SKILL.md) — 外部 AI Agent 官方 Skill 指南
- [sdk/index.d.ts](sdk/index.d.ts) — `@vmotion/sdk` 严格 TypeScript 类型声明
- [mcp-config.example.json](mcp-config.example.json) — Claude Code / Cursor / Antigravity / Codex MCP 配置模板
- [studio-ui/IPC_PROTOCOL.md](studio-ui/IPC_PROTOCOL.md) — 混合原生 Studio IPC 协议契约
- [docs/](docs/) — 底层架构、HDR Render Graph、AI 创作模型与人机协同深度设计文档

Vmotion v2 采用 **Apache-2.0** 协议开源（见根目录 [../LICENSE](../LICENSE)）。
