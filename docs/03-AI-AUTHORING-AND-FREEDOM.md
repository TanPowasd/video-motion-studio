# 03 · AI 高自由度创作模型（目标基准：超越《world.execute(me);》PV）

Vmotion v1 的核心教训之一是：**提供 163 个细碎工具和几十套严格 Schema 并不等于自由。** 在 v1 的真实 AI 作品（如 `you-become-stars`）中，AI 绕开了 95% 的预设功能，只靠 Shader + 薄脚本 + 外部 Python 才做出真正惊艳的画面。

Vmotion v2 重新定义「AI 自由」：
> **不替 AI 预设它能画什么，而是给它 5 套正交、可任意组合、无硬上限的底层创作原语；再把繁琐的工程登记、媒体探测、音画同步和压制打包全部自动化。**

---

## 一、零仪式感工程模型：Code-First 与目录即工程

### 1. 支持「单文件定义整部片子」
AI 不再必须同时手写 `project.vmotion.json` + 12 个 `scenes/*.json` + `sequences/main.json` + `renderers/*.json`。一个最简 Vmotion v2 工程甚至只需要**两个文件**：

```text
my-pv/
├── video.tsx                 # 单文件直接声明分辨率、帧率、音轨、歌词、分幕场景与转场
└── assets/
    ├── world_execute_me.flac # 放入目录即自动探测元数据与 FFT，无需手动 asset_import
    └── lyrics.lrc
```

- **双形态无缝统一**：
  - AI 可以只写 `video.tsx`（或拆成任意多个 `.ts/.tsx/.wgsl/.py` 模块）作为整片入口，引擎运行时自动把时间线展开成标准 Timeline IR 供 Studio 预览、拖轴与局部覆盖。
  - 如果人类想从空白可视化工程起步（非代码剪辑），仍然支持极简 `project.json` + 多轨素材剪辑，二者在内核层是同一套 Timeline IR。
- **自动资产发现（Zero-Registration Assets）**：
  - 引用 `'assets/song.flac'` 或 `'./shaders/bloom.wgsl'` 时自动按文件哈希懒加载并缓存 `ffprobe` / 音频 FFT / 图像尺寸元数据，彻底取消手动维护 `manifest.assets` 的苦力活。

### 2. 音画合一：组件内一等声明 `<audio>`
解除 v1 `JSX_AUDIO` 的强制割裂。AI 在任意时间容器或分幕组件内可直接写音效与配乐声明：

```tsx
<Section start="00:49.0" duration="13.0">
  <TerminalPingScene />
  <audio src="assets/sfx/spark.wav" at={1.45} gain={0.85} />
  <audio src="assets/sfx/shutdown.wav" at={11.2} />
</Section>
```

引擎在构建 Timeline IR 阶段自动把所有 `<audio>` 声明下沉汇总到 `vmotion-audio` 混音轨（支持绝对时间戳 `mm:ss.ms`、相对帧数、或直接绑定节拍 `beat(32)`），音画永远严丝合缝，不再需要写类似 v1 `author.ts` 的手工帧号换算脚本。

---

## 二、五大正交自由创作面（可自由混搭在同一帧内）

所有创作面最终都输出为 `vmotion-graph` 的统一 GPU Texture / Draw Command，支持**任意嵌套、任意混合模式、任意套用后处理**：

### 创作面 1：保留式声明 JSX + 原生 Taffy 布局（文字 / 终端 HUD / 可视化精修层）
- 用于标题卡、歌词排版、终端窗口、数据卡片等**需要人类后期在 Studio 里点选微调**的元素。
- 放宽 v1 的过度严苛约束：
  - 放开常用 CSS 能力（分角圆角、`clipPath`、2.5D `perspective / rotateX / rotateY`、标准文字装饰、等宽终端自动滚屏）。
  - 兼容常用直觉别名（支持合理推断而非直接打回重试），仅在真正存在歧义或确定性风险时报错。
  - **取消默认 `JSX_AUTO_ID` 刷屏警告**：未写 `id` 的节点自动按调用栈+结构哈希生成稳定 ID，只有在用户显式开启「精修/写回检查」时才提示补全具名 `id`。

### 创作面 2：`<canvas draw={(ctx, clock, audio) => ...} />` 二进制极速直绘层
- 面向高密度程序化 2D 艺术（上千根发丝、哥特雕花、示波器、赛博虹膜、分形几何、粒子拖尾）。
- 提供几乎 100% 标准化的 Canvas 2D API，外加批量高速原语（`drawPolylines(Float32Array)`、`drawParticles(Float32Array)`、`drawRadialRays(...)`），通过二进制指令缓冲直通 Skia GPU。
- **无 10,000 节点上限**，单帧画 10 万条矢量线段依旧丝滑。

### 创作面 3：原生 `<scene3d>` + 一等内联多 Pass `<shader>`（GPU 核心画笔）
- **内联或文件 WGSL 零配置**：不需要建 `components/renderers/*.json` 或遵守路径正则；支持直接包裹任意子节点作为输入纹理，并支持多 Pass 链与 HDR 亮度输出：
  ```tsx
  <PostFX passes={[hdrBloom({ threshold: 1.0, intensity: 1.4 }), waterReflection({ horizon: 0.72 }), crtScanlines({ opacity: 0.12 })]}>
    <Scene3D camera={cam}>
      <PointCloud data={humanoidPoints} size={3.2} additive />
      <WireframeMesh geometry={morphGeometry} glow={2.5} color="#a855f7" />
      <CardRing radius={4.2} rotationY={clock.seconds * 0.4}>
        {/* 直接把前面的实时子场景渲染成 3D 旋转卡片纹理 */}
        {memoryScenes.map((SceneComp, i) => (
          <CardTexture key={i} width={640} height={360}><SceneComp /></CardTexture>
        ))}
      </CardRing>
    </Scene3D>
  </PostFX>
  ```
- Shader 内置标准 Binding：上游输入纹理、音频 `spectrum[128]` Storage Buffer、`waveform[512]` Storage Buffer、统一时钟与用户任意结构体 Uniforms。

### 创作面 4：`prepare()` / `simulate()` 确定性预模拟 + 工程本地 `node_modules`
- **打破「只能写解析闭式解」的束缚**：组件可导出可选的 `prepare(meta, params)` 函数。在源码或参数变化时执行一次，允许 AI 跑：
  - 刚体物理 / 弹簧质点发丝动力学（如 `hair anchors = 1134` 的连贯物理摆动）
  - 粒子引力/流体模拟（逐帧烘焙成紧凑 `Float32Array` 轨迹缓存，支持随机 Seek 秒读）
  - 外部数据预处理、SVG 路径点云采样（把一张少女剪影 SVG 采样成 15,000 个 3D 点云坐标！）
- **完全拥抱项目本地 npm 生态**：组件打包器（基于 Rust `oxc` / `rolldown`）优先解析工程自身的 `node_modules`，AI 可以直接安装并 `import` `three`、`d3`、`simplex-noise`、`matter-js`、`earcut`、`svg-path-properties` 等任何纯 JS/TS 数学与图形库。

### 创作面 5：终极自由逃生舱——`<web>` 零拷贝离屏渲染层 & Python 共享内存 Worker
- **`<web src="./scenes/three-stage.html" />`（Phase 3）**：
  - 当 AI 想要直接用现成的 **Three.js 生态、完整 HTML+Tailwind+CSS3D、ECharts、Lottie、甚至现成开源 Web 可视化代码** 时，引擎通过系统 WebView2 / 离屏 Chromium 注入确定性时钟锁（接管 `requestAnimationFrame` / `Date.now` / `performance.now` / `Math.random` 并提供 `window.__VMOTION__` 帧步进钩子），以**共享 GPU 纹理零拷贝**直接合成进 `wgpu` Render Graph！
- **`<python src="./renderers/sim.py" />`（升级版 Python Worker）**：
  - 把 v1 的 stdio 管道升级为 **共享内存环形缓冲（Shared Memory）**，保留 AI 用 NumPy / PyTorch / SciPy / Matplotlib / Pillow / Manim 算法直接出帧或出音频的自由。

---

## 三、压力验证：用 Vmotion v2 实现《world.execute(me);》PV 的全景映射

逐项对照 B 站 `BV1ecywzxEMm` 的高难度镜头，验证没有任何一处需要「绕路或妥协」：

| PV 真实镜头 | Vmotion v2 原生实现方式 | 是否受限 |
|---|---|---|
| `00:03` 3D 星座球 + 轨道环 + 准星 | `<Scene3D>` 发光线框 + 点云 + 全局 `hdrBloom` Pass | 零受限，纯 GPU |
| `00:04` / `01:25` 少女剪影 + 1134 锚点发丝 + 144 径向光束 + 水面倒影 | `prepare()` 跑发丝物理 + `<canvas>` 二进制直绘剪影/发丝/光束 + GPU `waterReflection` Pass | 零受限，无节点上限 |
| `00:10` 数千粒子 3D 点云人形 | `prepare()` 采样 3D 人形点云 + `<PointCloud>` 单次 GPU Instancing 渲染 | 零受限，60fps 轻松跑 |
| `00:24` / `01:40` 实时示波器 + 双侧垂直频谱 + 3D 丝带波浪 | `clock.audio.waveform` + `clock.audio.spectrum` 直驱 `<canvas>` 与 3D 丝带网格 | 零受限，原生频谱数据 |
| `00:49` / `01:17` 毛玻璃终端 `ping User` / `tail -f world.log` + 歌词实时打字 | 声明式 JSX + Taffy + `clock.audio.lyrics` 驱动状态机（或 `<web>` HTML 终端） | 零受限，文字可 UI 精修 |
| `01:17` 3D 线框 `eggplant -> tomato` 网格变形 | `<WireframeMesh>` Morph Targets（或 `<web>` Three.js） | 零受限 |
| `01:53` / `02:42` 全局冷青→猩红瞬间切换 + 3D 展开立方体 | 全局 Theme/Uniform 参数随节拍切换 + 3D 展开网格 + GPU Bloom | 零受限 |
| `02:12` 3D 悬浮记忆卡片环形旋转（嵌套 12 个前序场景） | `<CardTexture>` 原生 Sub-Scene Render-to-Texture 贴到 3D 平面环 | 零受限，核心强项 |
| `02:30` / `02:55` 赛博虹膜纤维 + 高反差肖像 + CRT 扫描线 | `<canvas>` 程序化纤维 + 图像合成 + GPU `crtScanlines` Pass | 零受限 |
| 整片 `03:32` `1080p60`（12,720 帧）导出 | `wgpu` 显存零拷贝 + `libavcodec` NVENC/QSV/AMF 硬件编码流水线 | 分钟级高速直出 |

---

## 四、可配置预算，而非写死硬墙

v1 在代码里写死了 `5s 超时`、`128MB 堆`、`10,000 节点` 等静态上限。v2 改为**分层默认预算 + 工程可配置覆写**：
- 预览交互帧默认软告警（超过单帧预算时在 Studio 显示性能热力条提示哪一 Pass 最慢，但**不强行杀掉正在创作的组件**）。
- `prepare()` 预模拟允许长耗时计算（带进度条与可取消信号），结果落盘 `.vmotion/cache/` 按输入哈希复用。
- 导出阶段始终遵循显式配置，超时与显存上限均可在 `vmotion.config.ts` 中自由调整。
