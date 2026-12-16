#![deny(missing_docs)]
//! Layer 2: Zero-Node embedded `oxc` TSX/TS compiler + `oxc_resolver` + `rquickjs` (`QuickJS-NG`)
//! deterministic `video.tsx` runtime, binary `<Canvas>` draw stream, `prepare()` SHA-256 disk cache,
//! `<PythonLayer>` shared-memory worker, and `<WebLayer>` offscreen WebView2 host.

pub mod canvas_stream;
pub mod canvas_types;
pub mod error;
pub mod ir_compile;
pub mod ir_helpers;
pub mod ir_lower_3d;
pub mod ir_scene_helpers;
pub mod ir_types;
pub mod js_bridge;
pub mod js_builtins;
pub mod js_engine;
pub mod js_types;
pub mod prepare_cache;
pub mod python_shm;
pub mod transpile;
pub mod web_layer;

pub use canvas_stream::{
    CanvasDecodeStats, CanvasImageDraw, CanvasStreamEncoder, CanvasTextDraw, decode_canvas_buffer,
};
pub use error::{
    CompileDiagnostic, DiagnosticSeverity, RuntimeError, SourceLocation, TrustPolicy,
};
pub use ir_compile::{
    CollectedAudioClip, CompiledFrame, DiscoveredAsset, EvaluatedNodeMeta, OverridesMap,
    PythonLayerRequest, WebLayerRequest, compile_jsx_to_frame,
};
pub use js_engine::{
    CanvasPayload, EngineBudgets, EvaluatedJsxTree, JsRuntime, JsxElement, JsxNode,
    RuntimeAudioInput, TypedBuffer, VideoConfig, parse_color_json, parse_timecode_str,
    parse_timecode_value, transpile_file,
};
pub use prepare_cache::{compute_prepare_cache_key, load_cached_prepared, save_cached_prepared};
pub use python_shm::{
    DEFAULT_PYTHON_TIMEOUT_MS, PYTHON_SHM_RUNNER_SCRIPT, PythonFrameRequest, PythonShmWorker,
    PythonWorkerConfig, SHM_HEADER_BYTES, SHM_MAGIC, find_python_executable,
};
pub use transpile::{
    JsxSourceTag, ModuleResolver, ResolvedModule, TranspileOutput, VIRTUAL_JSX_DEV_RUNTIME_SPECIFIER,
    VIRTUAL_JSX_RUNTIME_SPECIFIER, VIRTUAL_SDK_SPECIFIER, normalize_source_path,
    source_type_for_path, transpile_source, transpile_source_with_type,
};
pub use web_layer::{
    WEB_CLOCK_SHIM_JS, WebCaptureBackend, WebCaptureRequest, WebLayerHost, WryWebView2Backend,
    decode_png_to_rgba8,
};

use serde_json::Value as JsonValue;
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::path::Path;
use std::time::Duration;
use vmotion_assets::TextEngine;
use vmotion_core::{FrameClock, HdrColor, ImageQuad2D};

/// Workspace version of `vmotion-runtime`.
pub const CRATE_VERSION: &str = env!("CARGO_PKG_VERSION");

/// High-level unified runtime wrapping a loaded `video.tsx` project, `TextEngine`,
/// optional `<PythonLayer>` SHM worker pool, and `<WebLayer>` offscreen host.
pub struct TsxProjectRuntime<W: WebCaptureBackend = WryWebView2Backend> {
    js: JsRuntime,
    text_engine: TextEngine,
    trust: TrustPolicy,
    python_workers: HashMap<String, PythonShmWorker>,
    web_host: WebLayerHost<W>,
}

impl TsxProjectRuntime<WryWebView2Backend> {
    /// Load a `video.tsx` file from disk under `trust` policy.
    pub fn load_file(
        entry_path: impl AsRef<Path>,
        user_params: JsonValue,
        trust: TrustPolicy,
    ) -> Result<Self, RuntimeError> {
        let js = JsRuntime::load_file(entry_path, user_params)?;
        let web_host = WebLayerHost::new(js.project_dir().to_path_buf(), trust);
        Ok(Self {
            js,
            text_engine: TextEngine::new(),
            trust,
            python_workers: HashMap::new(),
            web_host,
        })
    }

    /// Load an in-memory TSX source string rooted at `project_dir` under `trust` policy.
    pub fn load_source(
        project_dir: impl AsRef<Path>,
        entry_name: &str,
        source: &str,
        user_params: JsonValue,
        trust: TrustPolicy,
    ) -> Result<Self, RuntimeError> {
        let js = JsRuntime::load_source(project_dir, entry_name, source, user_params)?;
        let web_host = WebLayerHost::new(js.project_dir().to_path_buf(), trust);
        Ok(Self {
            js,
            text_engine: TextEngine::new(),
            trust,
            python_workers: HashMap::new(),
            web_host,
        })
    }
}

impl<W: WebCaptureBackend> TsxProjectRuntime<W> {
    /// Construct a runtime with an explicit [`WebCaptureBackend`] (for custom/headless hosts).
    pub fn with_web_backend(
        js: JsRuntime,
        trust: TrustPolicy,
        web_backend: W,
    ) -> Self {
        let web_host = WebLayerHost::with_backend(js.project_dir().to_path_buf(), trust, web_backend);
        Self {
            js,
            text_engine: TextEngine::new(),
            trust,
            python_workers: HashMap::new(),
            web_host,
        }
    }

    /// Borrow the underlying [`JsRuntime`].
    #[inline]
    pub fn js(&self) -> &JsRuntime {
        &self.js
    }

    /// Borrow the parsed [`VideoConfig`].
    #[inline]
    pub fn config(&self) -> &VideoConfig {
        self.js.config()
    }

    /// Borrow the shared [`TextEngine`].
    #[inline]
    pub fn text_engine(&self) -> &TextEngine {
        &self.text_engine
    }

    /// Borrow the [`WebLayerHost`].
    #[inline]
    pub fn web_host(&self) -> &WebLayerHost<W> {
        &self.web_host
    }

    /// Active [`TrustPolicy`].
    #[inline]
    pub fn trust_policy(&self) -> TrustPolicy {
        self.trust
    }

    /// Evaluate and compile a single frame into a GPU-ready [`CompiledFrame`], optionally
    /// executing `<PythonLayer>` and `<WebLayer>` escape hatches (gated by `TrustPolicy`).
    pub fn evaluate_frame(
        &mut self,
        clock: FrameClock,
        audio: &RuntimeAudioInput,
        overrides: Option<&OverridesMap>,
    ) -> Result<CompiledFrame, RuntimeError> {
        let tree = self.js.evaluate_jsx(clock, audio)?;
        let mut compiled = compile_jsx_to_frame(
            &tree,
            self.js.config(),
            self.js.project_dir(),
            &self.text_engine,
            overrides,
        )?;

        let audio_summary = serde_json::json!({
            "rms": audio.gpu.summary[0],
            "peak": audio.gpu.summary[1],
            "onset": audio.gpu.summary[2],
            "beatPulse": audio.gpu.summary[3],
            "bass": audio.gpu.bands_lo[1],
            "mid": audio.gpu.bands_lo[3],
            "bpm": audio.bpm,
        });

        let default_timeout = Duration::from_millis(self.js.config().budgets.escape_hatch_timeout_ms);

        // Execute any active `<PythonLayer>` requests (enforces TrustPolicy::Trusted).
        for req in &compiled.python_layers {
            if !self.trust.is_trusted() {
                return Err(RuntimeError::UntrustedSandbox {
                    feature: "PythonLayer",
                    path: req.src.clone(),
                });
            }
            let key = format!("{}:{}:{}x{}", req.node_id, req.src, req.width, req.height);
            let worker = match self.python_workers.entry(key) {
                Entry::Occupied(entry) => entry.into_mut(),
                Entry::Vacant(entry) => {
                    let mut wcfg = PythonWorkerConfig::new(
                        self.js.project_dir().join(&req.src),
                        req.width,
                        req.height,
                    );
                    wcfg.node_id = req.node_id.clone();
                    wcfg.slot_count = req.shm_buffers;
                    wcfg.extra_args = req.args.clone();
                    wcfg.timeout = req
                        .timeout_ms
                        .map(Duration::from_millis)
                        .unwrap_or(default_timeout);
                    entry.insert(PythonShmWorker::spawn(wcfg, self.trust)?)
                }
            };
            let asset = worker.render_frame(&PythonFrameRequest {
                frame: clock.frame,
                seconds: clock.seconds(),
                audio: audio_summary.clone(),
                params: req.params.clone(),
            })?;
            let img_id = asset.id;
            compiled.plan.images.push(asset);
            let mut quad =
                ImageQuad2D::new(img_id, req.rect[0], req.rect[1], req.rect[2], req.rect[3])
                    .with_tint(HdrColor::WHITE.with_alpha(req.opacity));
            quad.blend = req.blend;
            compiled.plan.image_quads.push(quad);
        }

        // Execute any active `<WebLayer>` requests (enforces TrustPolicy::Trusted).
        for req in &compiled.web_layers {
            let timeout = req
                .timeout_ms
                .map(Duration::from_millis)
                .unwrap_or(default_timeout);
            let asset = self.web_host.render_frame(
                &req.node_id,
                &req.src,
                req.width,
                req.height,
                req.dpr,
                clock.frame,
                clock.seconds(),
                clock.seed,
                req.transparent,
                audio_summary.clone(),
                req.params.clone(),
                timeout,
            )?;
            let img_id = asset.id;
            compiled.plan.images.push(asset);
            let mut quad =
                ImageQuad2D::new(img_id, req.rect[0], req.rect[1], req.rect[2], req.rect[3])
                    .with_tint(HdrColor::WHITE.with_alpha(req.opacity));
            quad.blend = req.blend;
            compiled.plan.image_quads.push(quad);
        }

        Ok(compiled)
    }
}
