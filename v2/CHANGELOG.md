# Changelog — Vmotion v2

All notable changes to Vmotion v2 (`e:\Vmotion\v2`) are documented in this file.  
Format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

---

## [0.1.0-pre.1] — 2026-12-17

First complete end-to-end pre-release of **Vmotion v2**, a native Rust + C++20 GPU programmable video, AI non-linear editing, AI music production, and AI 3D modeling workstation built for external AI Agents and human directors working together over local files, CLI, Compact MCP, and a unified native Studio.

### Architecture & Performance Foundation (Milestone 0)
- **Strict Unidirectional 15-Crate Cargo Workspace (14 Production Crates + Benchmarks)** compiled with zero Clippy warnings (`-D warnings`) on `x86_64-pc-windows-gnu`:
  - Layer 0: `vmotion-native-cpp` (C++20 AVX2 pixel/NV12/Bezier/Trim/Earcut kernels).
  - Layer 1: `vmotion-core`, `vmotion-audio`, `vmotion-assets`, `vmotion-music`, `vmotion-model3d`, `vmotion-nle`, `vmotion-gpu`, `vmotion-media`.
  - Layer 2: `vmotion-project`, `vmotion-runtime`.
  - Layer 3: `vmotion-service`.
  - Layer 4: `vmotion-cli`, `vmotion-studio` (plus `vmotion-bench`).
- **Linear-Light HDR GPU Pipeline**: Verified `552.7 FPS` 1080p60 2D+3D hybrid baseline with bit-exact determinism (`determinism_max_diff == 0`), 4x MSAA + 2048² PCF soft shadows, DXR 1.1 path tracing & optical glass, Kawase HDR Bloom, water reflection, and GPU-packed BT.709 NV12 zero-copy hardware encoding.
- **Portable Media & Font Hardening (`vmotion-media`, `vmotion-assets`)**:
  - Automatic sibling FFmpeg/FFprobe discovery (`VMOTION_FFMPEG` -> `<exe_dir>/bin/ffmpeg.exe` -> `<exe_dir>/ffmpeg.exe` -> `PATH`).
  - Cached 2-frame real hardware encoder probe with automatic fallback chain (`nvenc` -> `qsv` -> `amf` -> `videotoolbox` -> `libx264`).
  - Windows `CREATE_NO_WINDOW` subprocess suppression so Studio exports never flash console windows.
  - `probe_media_environment()` powering `vmotion doctor`.
  - Automatic `<exe_dir>/fonts/` discovery for bundled open-source CJK and monospace fonts.
- **GPU Viewport & Shader Extensions (`vmotion-core`, `vmotion-gpu`)**:
  - Aspect-preserving letterbox/pillarbox sub-rect viewport presentation, GPU Canvas Inbox brush/box overlays, and structured per-pass `FrameProfile` telemetry.
  - Optional GPU linear-blend skinning in `mesh_3d.wgsl` and `shadow_depth.wgsl` (zero overhead when unskinned).
  - Real-time `nle_composite.wgsl` pass for Chroma Key + spill suppression, vector masks, 256-pt RGB/Luma curves, and HSL Qualifier.

### Pillar 1 · Real-Time Audio Sync & AI Music Production (`vmotion-audio`, `vmotion-music` — Milestone 1)
- **Real-Time Audio-Master Playback (`vmotion-audio::player`)**: Lock-free `cpal` playback (`RealtimeAudioPlayer` + `AudioMasterClock`) with play/pause/loop, click-free 5ms seek micro-fade, volume/mute, automatic sample-rate resampling, and headless monotonic clock fallback.
- **AI FL Studio Engine (`vmotion-music`, `.vmmusic.json`)**:
  - Declarative `SongSpec` IR with Tempo Map, time signatures, Scale Lock, reusable Patterns, Piano Roll notes, chord/arpeggio macros (`theory.rs`), Euclidean rhythms, deterministic Humanize, arrangement Playlist, and smooth parameter Automation.
  - Pure-Rust deterministic multi-engine synths: Subtractive/Wavetable (dual osc + sub, up to 7-voice unison, 4-pole Ladder/SVF filter, LFO, glide), 4-Operator FM (6 algorithms), physical-modeled 808/909 Drum Synth, multi-layer `.wav` Sampler, and `.sf2` SoundFont real instruments via `rustysynth`.
  - Multi-bus DAW Mixer & Mastering: 4-band parametric EQ, Compressor with true **Sidechain Ducking**, beat-synced stereo delay, FDN reverb, chorus/phaser, saturation/bitcrusher, stereo width, brickwall limiter, and EBU R128 `-14 LUFS` normalization.
  - **Interchange & Cross-Modal Sync**: Bidirectional Standard MIDI File (`.mid` via `midly`), Master WAV + per-track Stems WAV export, and frame-accurate `MusicTriggerTrack` streaming kick/snare/hat gates, active pitches, and sidechain envelopes directly into Vmotion visuals.

### Pillar 2 · AI 3D Modeling, Rigging & Blender `.glb` Interchange (`vmotion-model3d` — Milestone 2)
- **Declarative 3D Modeling & Rigging IR (`.vm3d.json` / `<Model3D>`)**:
  - **Parametric Hard-Surface Operators**: `Extrude2D` (SVG/Bezier with multi-segment bevel), `Lathe`, `LoftSweep` along 3D splines with twist/scale, Catmull-Clark/Loop `Subdivide`, non-destructive `Modifier` stack (Mirror, Linear/Polar/Grid Array, Taper, Bend, Twist, Crease normals), and `AutoUV` (Box/Cylindrical/Spherical/Triplanar).
  - **Smooth SDF Boolean Sculpting**: Recursive SDF tree (`sphere`, `round_box`, `capsule`, `torus`, `cone`, `cylinder`, `prism`, `ellipsoid`, `smooth_union`/`subtract`/`intersect`, symmetry/polar repeat/twist/bend/onion shell/3D FBM) extracted into watertight manifold meshes via Surface Nets / Dual Contouring with analytic gradient normals and feature-preserving smoothing.
  - **Rigging, Auto-Skinning & Animation**: Automatic Top-4 capsule/heat bone weighting, analytic 2-Bone IK, Look-At/Aim constraints, pre-baked deterministic spring physics chains, Morph Targets (Shape Keys), and keyframed/beat-synced animations rendered directly in `vmotion-gpu`.
  - **Lossless Blender Bridge**: Pure-Rust glTF 2.0 binary (`.glb`) writer packing meshes, PBR + `KHR_materials_transmission` / `KHR_materials_ior` / `KHR_materials_emissive_strength`, embedded PNG textures, skins/IBMs, morph targets, animations, and cameras (validated by `gltf` roundtrip), plus optional `import_to_blender.py` scene/lighting setup script.

### Pillar 3 · AI Non-Linear Video Editing & DaVinci-Class Grading (`vmotion-nle` — Milestone 3)
- **Multi-Track NLE Model**: Unlimited `V1..Vn`, `A1..An`, Adjustment Layers, Subtitle/Karaoke tracks (SRT/ASS), Compound Clips (nested sequences), timeline Markers, keyframeable Transform/Crop, and Bezier Speed Ramps.
- **Atomic AI NLE Operations**: `razor_cut`, `ripple_delete`, `ripple_trim`, `roll_edit`, `slip_edit`, `slide_edit`, `split_av_jl_cut` (J-Cut/L-Cut), `nest_compound_clip`, `auto_silence_cut` (RMS silence removal), and `auto_beat_assembly`.
- **GPU Composite, Proxy Media & AI Video Scopes**: GPU Chroma Key (with spill suppression & choke), keyframeable Vector Masks + Track Matte, 3-Way Color Wheels + 256-pt RGB/Luma Curves + HSL Qualifier + 3D LUTs, optional 720p edit proxies auto-switching back to master on render, and AI-readable video scopes (`compute_frame_scopes`: luma histogram, RGB means, black/highlight clip ratios, saturation, skin-tone vector deviation).
- **Bidirectional NLE Interchange**: FCPXML v1.10 (`.fcpxml` via `quick-xml`) and OpenTimelineIO (`.otio`) import and export for Premiere Pro, DaVinci Resolve, and Final Cut Pro.

### Pillar 4 · Code-First `video.tsx` Runtime, Unified Service, Compact MCP, Studio & Release (Milestones 4–8)
- **Zero-Node.js `video.tsx` Runtime (`vmotion-runtime` — Milestone 4)**:
  - Embedded `oxc` TSX/TS compiler + `oxc_resolver` local `node_modules` resolution + JSX `__source` line/column annotation.
  - Embedded `QuickJS-NG (rquickjs)` deterministic runtime with `config`, content-hashed `prepare()` cache, binary `<Canvas>` draw stream (`drawPolylines`, `drawParticles3D`, `drawWires3D`, `drawRadialRays`), and 24 first-class JSX components.
  - Phase 3 Escape Hatches under Workspace Trust: `<PythonLayer>` (`memmap2` double-buffered SHM worker for NumPy/PyTorch/Pillow/Matplotlib) and `<WebLayer>` (deterministic clock-locked offscreen WebView2 for Three.js/HTML+CSS3D/ECharts).
- **Unified Project Service & Co-Editing (`vmotion-service` — Milestone 5)**:
  - Unified loader across `video.tsx`, `.vmotion.json`, `.vmmusic.json`, `.vm3d.json`, `.fcpxml`, and `.otio` with `< 50ms` `notify` hot-reload preserving the last good frame on errors.
  - Stable-ID `.vmotion/overrides.json` + `oxc` AST literal write-back with Unified Diff review.
  - Crash-safe atomic writes, shared disk-persisted undo journal (`.vmotion/journal.json`), `AGENT_ON_HOLD` write lock, dual-level Workspace Trust, GPU Canvas Inbox (`.vmotion/requests/`), unified `audit` (visual + scopes + LUFS + determinism), and `diff_frames` heatmaps.
- **Production CLI, Compact 15-Tool MCP, `@vmotion/sdk` & Agent Skill (Milestone 6)**:
  - Single-binary CLI (`doctor`, `init`, `validate`, `inspect`, `probe`, `sample`, `snapshot`, `audit`, `diff`, `writeback`, `inbox`, `render`, `export`, `studio`, `preview`, `schema`, `mcp`).
  - Strictly `≤ 15` orthogonal Stdio MCP tools (`< 4KB` `tools/list`, `< 3KB` per-topic `schema_reference`, zero Base64 media leaks): `project_context`, `schema_reference`, `probe_media`, `project_init`, `project_validate`, `project_edit`, `project_undo`, `project_writeback`, `frame_sample`, `visual_audit`, `perf_profile`, `inbox_list`, `inbox_get`, `inbox_reply`, `export_artifact`.
  - Complete strict TypeScript `@vmotion/sdk` (`v2/sdk/index.d.ts`), concise V2 Agent Skill (`v2/skills/vmotion/SKILL.md`), and ready-to-paste MCP client configs (`v2/mcp-config.example.json`) for Claude Code, Cursor, Antigravity, and Codex.
- **Hybrid Native Desktop Studio (`vmotion-studio` + `studio-ui/` — Milestone 7)**:
  - Native `winit` window + zero-copy `wgpu` 60/120fps viewport + `cpal` AudioMasterClock + embedded `wry` WebView2 React 19 UI with 4 shared-undo workspaces: **Edit**, **Motion**, **Music**, and **3D Forge**.
- **Showcase Projects & Portable Windows x64 Release (Milestone 8)**:
  - 5 end-to-end showcase projects (`world-execute-demo`, `promo-2d3d-monolith`, `ai-nle-montage-demo`, `ai-music-demo`, `ai-model3d-demo`) and automated portable Windows x64 zip packaging & clean-PATH verification (`scripts/package.ps1`, `scripts/verify-release.ps1`, `SHA256SUMS.txt`).
