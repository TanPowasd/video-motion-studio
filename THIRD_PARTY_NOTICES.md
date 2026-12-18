# Third-Party Notices & Open-Source Attributions

Vmotion v2 (`v0.1.0-pre.1`) is licensed under the **Apache License, Version 2.0**.  
This distribution incorporates or interacts with the following third-party open-source software, fonts, and system runtimes. All license identifiers below use SPDX expressions verified against upstream package metadata.

---

## 1. Embedded JavaScript / TypeScript Engine & Compiler

| Component | Upstream Project | License | Role in Vmotion v2 |
|---|---|---|---|
| **QuickJS-NG** (`rquickjs` `0.15.0` / `rquickjs-sys`) | [quickjs-ng/quickjs](https://github.com/quickjs-ng/quickjs) & [DelSkayn/rquickjs](https://github.com/DelSkayn/rquickjs) | **MIT** | Embedded deterministic JavaScript runtime executing `video.tsx` with zero external Node.js dependency. |
| **oxc** (`oxc` `0.163.0`, `oxc_resolver` `11.25.0`) | [oxc-project/oxc](https://github.com/oxc-project/oxc) | **MIT** | High-speed TSX/TypeScript transpilation, JSX source-location annotation, local `node_modules` resolution, and AST literal write-back. |

### QuickJS-NG & Oxc Attribution Notice (MIT)
> Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:  
> The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.  
> THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT.

---

## 2. Rust Workspace Direct Dependencies (`v2/Cargo.toml`)

| Crate | Version | License (SPDX) | Purpose |
|---|---|---|---|
| `bytemuck` | `1.25.2` | `Zlib OR Apache-2.0 OR MIT` | Zero-copy POD casts for GPU buffers & binary `DrawStream` |
| `cc` | `1.14.0` | `MIT OR Apache-2.0` | Build-time compilation of Layer 0 C++20 SIMD/curve kernels |
| `cosmic-text` | `0.19.0` | `MIT OR Apache-2.0` | Multi-script CJK/Latin HarfBuzz shaping & glyph rasterization |
| `cpal` | `0.18.2` | `Apache-2.0` | Real-time low-latency cross-platform audio output (`AudioMasterClock`) |
| `crossbeam-channel` | `0.5.17` | `MIT OR Apache-2.0` | Bounded lock-free render/encode pipeline channels |
| `glam` | `0.34.3` | `MIT OR Apache-2.0` | SIMD linear algebra (`Vec2/3/4`, `Mat4`, `Quat`) |
| `gltf` | `1.4.1` | `MIT OR Apache-2.0` | glTF 2.0 / `.glb` import and export roundtrip validation |
| `image` | `0.25.10` | `MIT OR Apache-2.0` | PNG, JPEG, WebP, and Radiance HDR image decoding/encoding |
| `memmap2` | `0.9.12` | `MIT OR Apache-2.0` | Shared-memory double-buffered frame transport (`<PythonLayer>`) |
| `midly` | `0.5.3` | `Unlicense` | Bidirectional Standard MIDI File (`.mid`) reading and writing |
| `notify` | `9.0.0` | `CC0-1.0` | Sub-50ms filesystem hot-reload watcher |
| `oxc` | `0.163.0` | `MIT` | TSX/TS parser, semantic analyzer, transformer, codegen & AST visitor |
| `oxc_resolver` | `11.25.0` | `MIT` | Project-local ESM/CJS/`node_modules` module resolver |
| `parking_lot` | `0.13.0` | `MIT OR Apache-2.0` | Compact synchronization primitives |
| `png` | `0.18.1` | `MIT OR Apache-2.0` | Fast lossless PNG snapshot & contact-sheet encoding |
| `pollster` | `1.0.3` | `MIT OR Apache-2.0` | Minimal blocking executor for `wgpu` initialization |
| `quick-xml` | `0.42.0` | `MIT` | Bidirectional FCPXML v1.10 import & export |
| `rayon` | `1.12.0` | `MIT OR Apache-2.0` | Parallel CPU audio/geometry/SDF extraction workloads |
| `rfd` | `0.18.0` | `MIT` | Native OS file open/save dialogs in `vmotion-studio` |
| `rquickjs` | `0.15.0` | `MIT` | Safe Rust bindings to QuickJS-NG |
| `rust-embed` | `8.14.0` | `MIT` | Single-binary embedding of compiled `studio-ui` static assets |
| `rustfft` | `6.4.1` | `MIT OR Apache-2.0` | 2048-point Hann-windowed FFT audio spectrum analyzer |
| `rustysynth` | `1.3.8` | `MIT` | Deterministic pure-Rust SoundFont 2 (`.sf2`) synthesizer |
| `serde` | `1.0.230` | `MIT OR Apache-2.0` | Declarative project IR serialization framework |
| `serde_json` | `1.0.149` | `MIT OR Apache-2.0` | JSON parsing/serialization (`.vmotion.json`, `.otio`, MCP JSON-RPC) |
| `sha2` | `0.11.3` | `MIT OR Apache-2.0` | Content hashing for `prepare()` cache and release checksums |
| `symphonia` | `0.6.1` | `MPL-2.0` | Pure-Rust audio decoding (WAV, MP3, FLAC, OGG/Vorbis, PCM) |
| `taffy` | `0.16.1` | `MIT` | Native CSS Flexbox and Grid layout engine |
| `thiserror` | `2.0.21` | `MIT OR Apache-2.0` | Typed error definitions |
| `tracing` | `0.1.44` | `MIT` | Structured instrumentation and diagnostics |
| `tracing-subscriber` | `0.3.23` | `MIT` | Configurable diagnostic log filtering (`RUST_LOG`) |
| `wgpu` | `31.0.1` | `MIT OR Apache-2.0` | Cross-platform WebGPU HDR Render Graph (DX12 / Vulkan / Metal) |
| `winit` | `0.30.12` | `Apache-2.0` | Native OS windowing and event loop |
| `wry` | `0.58.2` | `Apache-2.0 OR MIT` | System WebView2 / WKWebView host for Studio chrome and `<WebLayer>` |

*Note on `symphonia` (MPL-2.0):* `symphonia` is used unmodified as a Rust dependency from crates.io under the Mozilla Public License 2.0 ([https://www.mozilla.org/en-US/MPL/2.0/](https://www.mozilla.org/en-US/MPL/2.0/)). Source code is publicly available at [https://github.com/pdeljanov/Symphonia](https://github.com/pdeljanov/Symphonia).

---

## 3. Embedded Studio Frontend Dependencies (`v2/studio-ui/`)

Bundled statically inside `vmotion-studio.exe` via `rust-embed`:

| Package | License | Copyright / Upstream |
|---|---|---|
| `react` & `react-dom` (`19.x`) | **MIT** | Meta Platforms, Inc. and affiliates ([https://react.dev](https://react.dev)) |
| `vite` (`6.x`, build tool) | **MIT** | Evan You & Vite contributors ([https://vite.dev](https://vite.dev)) |
| `@vitejs/plugin-react` (build tool) | **MIT** | Vite contributors |
| `typescript` (`5.x`, build-time typecheck) | **Apache-2.0** | Microsoft Corporation |

---

## 4. Bundled Media Tools — FFmpeg (`bin/ffmpeg.exe`, `bin/ffprobe.exe`)

Portable Vmotion v2 Windows distributions may bundle prebuilt **FFmpeg** and **FFprobe** executables (`bin/ffmpeg.exe`, `bin/ffprobe.exe`) from [https://ffmpeg.org](https://ffmpeg.org).

- **License**: FFmpeg is licensed under the **GNU Lesser General Public License (LGPL) version 2.1 or later**, or the **GNU General Public License (GPL) version 2 or version 3** when built with `--enable-gpl` / `--enable-version3` components (such as `libx264` / `libx265`). Run `bin/ffmpeg.exe -version` and `bin/ffmpeg.exe -buildconf` to inspect the exact license flags and enabled libraries of the bundled binary.
- **Process Boundary & Replaceability**: Vmotion v2 invokes FFmpeg and FFprobe strictly as separate external OS subprocesses (never statically linked into Vmotion's Rust/C++ binaries). Users may freely replace `bin/ffmpeg.exe` / `bin/ffprobe.exe` with any LGPL or GPL build of their choice, or point the `VMOTION_FFMPEG` and `VMOTION_FFPROBE` environment variables to a custom installation.
- **Source & Build Attribution**: FFmpeg source code and build configuration scripts are available from [https://ffmpeg.org/download.html](https://ffmpeg.org/download.html) and the respective upstream binary distributor (e.g. BtbN / Gyan.dev builds when packaged on Windows). FFmpeg is a trademark of Fabrice Bellard.

---

## 5. Bundled Typography — Noto Fonts (`fonts/`)

Portable Vmotion v2 distributions bundle open-source CJK, Latin, and monospace fonts under `<exe_dir>/fonts/` (auto-discovered by `vmotion-assets::TextEngine`) so Chinese/Japanese/Korean and code-terminal typography render identically on clean machines:

- **Noto Sans SC / Noto Serif SC / Noto Sans Mono** — Copyright Google LLC, licensed under the **SIL Open Font License, Version 1.1 (OFL-1.1)** ([https://openfontlicense.org](https://openfontlicense.org)).
  - These Font Software packages may be freely used, embedded, and redistributed with Vmotion projects provided the font software itself is not sold by itself and modified versions do not use Reserved Font Names without permission.

---

## 6. System Runtimes & Toolchain Libraries (Not Bundled)

- **Microsoft Edge WebView2 Runtime (Windows)**: Used dynamically by `vmotion-studio.exe` (via `wry`) and `<WebLayer>` on Windows 10/11. WebView2 is provided by the Windows operating system / Microsoft Edge WebView2 Evergreen Runtime under the [Microsoft Edge WebView2 License Terms](https://learn.microsoft.com/en-us/microsoft-edge/webview2/) and is **not** redistributed inside the Vmotion portable archive.
- **MinGW-w64 / GCC Runtime (Windows GNU Toolchain)**: Executables built with `x86_64-pc-windows-gnu` may link portions of `libgcc` / `libstdc++` under the **GPL-3.0-or-later WITH GCC-exception-3.1** (GCC Runtime Library Exception) and MinGW-w64 headers/CRT under **ZPL-2.1 / MIT / Public Domain**.
