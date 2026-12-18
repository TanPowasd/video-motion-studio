# 02 · GPU Render Graph、Skia/FFmpeg 原生桥接与音频管线

本文档定义 Vmotion v2 的核心引擎层：如何做到 **全链路 GPU 显存驻留、线性光 HDR 合成、1080p60/4K60 无损确定性渲染、原生 3D/多 Pass 后期、零拷贝硬编硬解，以及音乐 PV 级实时音频分析**。

---

## 一、核心原则：一切皆为显存中的 DAG（Render Graph）

彻底抛弃 v1 的「CPU Canvas 逐层叠加 + 局部点算子来回拷给 GPU 子进程」架构。在 v2 中，每一帧渲染都会构建一张声明式的 **GPU Render Graph（有向无环渲染图）**：

```text
[脚本二进制绘制流] ──▶ Skia GPU Pass ──▶ Texture A (RGBA16F 线性光) ──┐
                                                                      ├──▶ 3D Scene Pass (把 Texture A 贴到旋转 3D 卡片)
[视频硬解 D3D11VA] ──▶ Zero-Copy Tex ──▶ Texture B (RGBA16F) ─────────┤      + GPU Instanced 10万粒子点云 / 抗锯齿线框
                                                                      │      + 网格变形 (Morph Targets)
[音频 FFT / PCM]   ──▶ Storage Buffer ────────────────────────────────┤
                                                                      ▼
                                                                HDR Scene Texture (RGBA16F)
                                                                      │
                                         ┌────────────────────────────┴────────────────────────────┐
                                         ▼ (Pass 1..N: 多 Pass WGSL 后处理 / Ping-Pong 反馈)         │
                                  HDR Threshold → 5级 Kawase Blur → Bloom 叠加 → 水面折射 / CRT     │
                                                                      ▼
                                                      Tone Mapping + 色彩空间输出 (sRGB / PQ)
                                                       ├── 预览：直接 Present 到窗口 Swapchain (60/120fps)
                                                       └── 导出：零拷贝送入 FFmpeg libavcodec (NVENC/QSV/AMF)
```

### 为什么内部强制采用 `RGBA16F` 线性浮点色彩空间？
- 看看《world.execute(me);》这类霓虹/赛博/星空 PV：**真正的 HDR Bloom（高光溢出泛光）与加法混合（Additive Glow）只能在 `> 1.0` 的线性浮点空间里成立**。
- v1 在 8-bit sRGB 画布里硬算像素辉光，不仅高光直接截断发灰、暗部色带严重，而且混合数学错误。
- v2 内部 Render Graph 统一采用 **`RGBA16F` 线性工作空间**（允许光源与发光线条输出 `1.5 ~ 8.0` 亮度值），只在最终输出节点做 ACES / AgX / 透传 Tone Mapping 转到 `8-bit sRGB` 或 `10-bit HDR10`，画质上限直接跃升到电影/游戏引擎级。

---

## 二、2D 矢量、CJK 文字与「二进制 Canvas2D 指令流」（`native-skia`）

### 1. Skia GPU 与 `wgpu` 共享显存纹理
- Windows（DX12 / D3D11 互操作）、macOS（Metal `MTLTexture`）、Linux（Vulkan `VkImage`）下，Skia GPU（Ganesh / Graphite）直接绘制到与 `wgpu` 共享的 GPU 纹理中。
- 零 CPU Readback：Skia 画完文字、矢量、阴影、剪影、哥特雕花后，同一份显存纹理直接进入下一个 `wgpu` Shader 或 3D 贴图 Pass。

### 2. 彻底消灭 `10,000` 节点上限：二进制立即绘制指令流（Binary Draw Stream）
- v1 的瓶颈之一：AI 要画 `6×224` 根发丝、144 道光束或 5,000 个星尘点，必须拼几千个 JS 对象 → 经 Worker 序列化 → 走 Schema 校验 → 逐节点合成，慢且撞上限。
- v2 把 2D 渲染拆为**两条并行高速通道**：
  1. **保留式声明树（Retained Node Tree）**：给需要 `taffy` 排版、UI 点击选中、稳定 ID Overrides 与 JSX Write-back 的关键图层（标题、字幕、卡片、容器）。
  2. **立即式二进制指令流（Immediate Binary Draw Stream）**：给 `<canvas draw={(ctx, clock, audio) => ...} />` 使用。JS 侧的 `ctx` 直接往 `ArrayBuffer` 写入紧凑操作码（`OP_MOVE_TO`, `OP_CUBIC_TO`, `OP_STROKE`, `OP_SET_GRADIENT`, `OP_DRAW_INSTANCED_CIRCLES`, `OP_DRAW_POLYLINE_BATCH` 等），Rust/Skia 侧单次循环零分配回放。
- **收益**：单帧轻松承载 **100,000+ 线条/锚点/粒子**，无序列化开销，完美支撑发丝动力学、雕花建筑、示波器波形与复杂科学可视化。

### 3. 文字排版与 CJK 原生体验
- 内置捆绑高质量开源 CJK 字体（Noto Sans SC / Noto Serif SC / 等宽终端字体）+ 系统字体回退，基于 HarfBuzz + SkParagraph 实现精准混排、行高、字距、等宽代码终端渲染与精确包围盒度量（直接喂给 `taffy` 与视觉审计）。
- 数学公式（TeX）采用原生轻量排版或矢量路径缓存，避免每次构建拉起巨型 `mathjax-full` 类型依赖。

---

## 三、原生 3D 与多 Pass WGSL 管线（`vmotion-graph`）

彻底替换 v1 的 CPU 软件三角形光栅器（`raster3d.ts`）与 3 算子 `vmotion-gpu`，在 `wgpu` 上构建轻巧但表达力拉满的原生 3D & Shader 引擎：

### 1. 五大原生 3D 原语（直击《world.execute(me);》级 PV 需求）
1. **GPU 实例化点云 / 粒子系统（Instanced Point Cloud）**：
   直接接收 `Float32Array`（位置 `xyz` + 颜色/HDR 亮度 `rgba` + 尺寸 `size`），单次 Draw Call 渲染 **50 万+ 发光粒子**（点云人形、星海、星座球体、景深虚化），支持 Additive 混合与软圆形/星形片元着色。
2. **屏幕空间抗锯齿发光线框 / 样条管（Glowing Wireframe & Ribbons）**：
   支持 3D 线段、贝塞尔曲线、轨道环、多面体线框、半透明丝带曲面，支持深度衰减、HDR 亮度与线宽控制（彻底解决原生 `LineList` 只能画 1px 锯齿线的问题）。
3. **程序化网格 & 顶点变形（Procedural Mesh & Morph Targets）**：
   支持基础几何体、glTF/OBJ 导入、以及 JS/WGSL 动态提交顶点与权重实现任意网格 Morph（如 `eggplant -> tomato`、展开立方体）。
4. **子场景作为 3D 纹理（Sub-Scene Render-to-Texture）**：
   **任何 2D 场景、终端 UI、文字卡片、视频或 Shader 输出都可以直接作为纹理贴到 3D 平面或立方体表面**（如 3D 悬浮记忆卡片环形旋转 `02:12`），同时自动参与深度排序与全局 HDR Bloom。
5. **物理/虚拟摄像机**：
   支持透视/正交投影、FOV、轨道运动、手抖/节拍震动、景深（DOF）参数，所有参数均可由帧时钟或音频驱动。

### 2. 一等的多 Pass WGSL Shader 管线
- **包裹式后处理**：任意图层、组或整个时间线都可以套用自定义 WGSL Shader（自动将上游渲染结果绑定为 `@binding(0) texture_2d<f32>`）。
- **多 Pass 与 Ping-Pong 缓冲**：支持在同一特效/渲染器内声明多阶段 Pass（例如：`extract_bright` → `kawase_down_1..4` → `kawase_up_1..4` → `composite_bloom`），并支持声明**确定性反馈缓冲**（配合固定步长从 `t=0` 或区间烘焙，保证 Seek 确定性）。
- **内置常用工业级 GPU 后处理库**（作为开箱即用的组合原语，同时源码开放给 AI 二次魔改）：
  - 多级 HDR Bloom（Karis Average 防闪烁）
  - 镜面/水面倒影与程序化波纹折射
  - CRT 扫描线 / RGB 色散 / Glitch 撕裂 / 暗角 / 胶片颗粒
  - 运动模糊（多采样时间累积）与景深模糊

---

## 四、零拷贝视频编解码管线（`native-ffmpeg`）

彻底告别 v1 的「`spawn ffmpeg` + `stdin` 灌原始帧字节」：

1. **同进程 `libavformat` / `libavcodec` / `libavfilter` 封装**：
   - **硬件解码**：读取素材视频时启用 `D3D11VA`（Windows）/ `VideoToolbox`（macOS）/ `VAAPI`（Linux），解码帧直接转为 `wgpu` 可采样纹理（含 YUV→RGB GPU 着色器转换），支持高速随机 Seek 与帧级解码缓存。
   - **硬件编码**：导出 MP4/MOV/MKV 时自动探测并优先启用 `NVENC` / `QSV` / `AMF` / `VideoToolbox`（H.264 / HEVC / AV1，8-bit & 10-bit），失败显式诊断或按策略回退 `libx264`/`libx265`/`SVT-AV1`。
2. **双缓冲异步流水线（Render-Encode Overlap）**：
   - GPU 渲染线程渲染帧 `N+1` 的同时，编码线程将帧 `N` 异步推入硬件编码器，实现接近硬件编码器理论上限的 1080p60 / 4K60 导出速度。
3. **确定性与质量红线（继承自 v1）**：
   - 严禁为追求速度而静默降低导出分辨率或帧率；分辨率/色彩空间/码率/编码器配置全部显式记录在导出取证报告中。
   - 预览支持显式切换 `1/1 | 1/2 | 1/4` 预览代理分辨率以保证超重场景实时 60fps，导出始终全分辨率。

---

## 五、实时音频引擎与音乐 PV 级分析管线（`vmotion-audio`）

放弃重造 FL Studio DAW，把全部工程精力聚焦在**视频与音乐 PV 创作真正最核心的音频体验**上：

### 1. 实时播放与音画主时钟同步
- 基于 Rust `cpal` 输出设备 + 无锁环形缓冲，多轨音视频音频、淡入淡出、增益自动化、内置广播级压缩/限幅器与响度标准化（EBU R128 / LUFS / True Peak）在预览和导出走**同一套 DSP 混音管线**，彻底消除 v1 实时预览回退离线的问题。
- 播放时以硬件音频采样计数作为主时钟，确保 3 分钟甚至 2 小时视频零音画漂移。

### 2. 音乐 PV 级全量音频分析（直接解决 v1 `analysis.ts` 的 6 标量阉割）
对工程内任意音轨按文件哈希缓存一次离线精确分析（几秒歌曲仅耗时数十毫秒），在每一帧通过 `clock.audio` 和 GPU Storage Buffer 同时提供：

| 数据字段 | 规格与类型 | 典型创作用途 |
|---|---|---|
| `spectrum` | `Float32Array(64 \| 128)`，对数频率分桶，平滑与峰值双模式，归一化 `0..1` | 垂直/环形频谱柱、GPU Shader 律动材质、粒子爆发 |
| `waveform` | `Float32Array(256 \| 512)`，当前帧居中时域 PCM 窗口 `[-1, 1]` | 实时示波器波形（如 `00:24` 场景）、声波丝带 |
| `bands` | `{ subBass, bass, lowMid, mid, highMid, presence, brilliance }` + `rms` / `peak` | 鼓点缩放、人声高亮、背景亮度呼吸 |
| `onset` / `beat` | 瞬态强度 `0..1`、自动/手动 BPM 网格、`beatIndex`、`beatPhase`、`bar`、`pulse` | 镜头卡点切换、色调反转、相机震动 |
| `lyrics` | 原生解析 `.lrc` / `.srt` / 逐字时间戳 JSON，提供 `currentLine`、`currentWord`、`progress`、`nextLine`、`timeToNext` | 精准歌词动效、同步打字终端日志（如 `world.log`） |

### 3. 确定性程序化音频（可选扩展）
- 支持组件/时间线声明触发音效片段（`<audio src="sfx/click.wav" at={frame} gain={0.8} />`），引擎自动收集并在时间线混音器中合成。
- 支持纯离线合成音频脚本（如 Python `score.py` 生成 WAV）放入目录后自动触发分析与重混，无需手动登记繁琐元数据。
