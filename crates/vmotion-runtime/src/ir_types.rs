//! Output IR structures emitted by [`crate::ir_compile`] (`CompiledFrame`, `EvaluatedNodeMeta`,
//! `CollectedAudioClip`, `DiscoveredAsset`, `PythonLayerRequest`, `WebLayerRequest`, `OverridesMap`).

use crate::canvas_stream::CanvasDecodeStats;
use crate::error::{CompileDiagnostic, SourceLocation};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as JsonValue};
use std::collections::HashMap;
use vmotion_core::{BlendMode, FramePlan};

/// Map of stable node ID -> JSON object of prop overrides (applied non-destructively at IR compile time).
pub type OverridesMap = HashMap<String, JsonValue>;

/// Per-node evaluated metadata emitted alongside every `FramePlan` to power Studio Inspector,
/// Overrides, `oxc` AST Write-Back, and Canvas Inbox hit-testing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvaluatedNodeMeta {
    /// Stable node identifier (explicit `id="..."` or deterministic structural path ID).
    pub id: String,
    /// Canonical component tag (`"Text"`, `"Shape2D"`, `"CardRing"`, etc.).
    pub tag: String,
    /// Screen-space bounding box `[x, y, width, height]` in canvas pixels.
    pub bbox: [f32; 4],
    /// Exact 1-based `file:line:col` injected during `oxc` transpilation.
    pub source: Option<SourceLocation>,
    /// Final evaluated props (including any active overrides).
    pub props: Map<String, JsonValue>,
}

/// First-class `<Audio>` clip collected from any `<Section>` or root component in `video.tsx`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CollectedAudioClip {
    /// Owning node stable ID.
    pub node_id: String,
    /// Relative asset path (e.g. `"assets/sfx/spark.wav"`).
    pub src: String,
    /// Absolute timeline start timestamp in seconds.
    pub timeline_start_sec: f64,
    /// Trim-in offset within the source file in seconds.
    pub source_in_sec: f64,
    /// Optional explicit playback duration in seconds.
    pub duration_sec: Option<f64>,
    /// Linear gain multiplier (`1.0` unity).
    pub gain: f32,
    /// Gain in decibels (`gain_db` combined with linear `gain`).
    pub gain_db: f32,
    /// Fade-in duration in seconds.
    pub fade_in_sec: f64,
    /// Fade-out duration in seconds.
    pub fade_out_sec: f64,
    /// Stereo pan in `[-1.0, 1.0]`.
    pub pan: f32,
    /// Loop audio clip.
    pub loop_clip: bool,
    /// Mark as voiceover/dialogue to duck background music.
    pub is_voiceover: bool,
    /// Source file location of this `<Audio>` element.
    pub source: Option<SourceLocation>,
}

/// Automatic zero-registration asset discovered while compiling a frame.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DiscoveredAsset {
    /// Asset category (`"audio"`, `"video"`, `"image"`, `"shader"`, `"lut"`, `"model3d"`, `"music"`, `"nle"`, `"python"`, `"web"`).
    pub kind: String,
    /// Relative path authored in `video.tsx`.
    pub path: String,
}

/// Pending `<PythonLayer>` escape-hatch invocation collected during JSX lowering.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PythonLayerRequest {
    /// Stable node ID.
    pub node_id: String,
    /// Relative path to Python script.
    pub src: String,
    /// Render width in pixels.
    pub width: u32,
    /// Render height in pixels.
    pub height: u32,
    /// Optional CLI args forwarded to worker.
    pub args: Vec<String>,
    /// Arbitrary JSON params passed to `render_frame`.
    pub params: JsonValue,
    /// Optional per-frame timeout override in ms.
    pub timeout_ms: Option<u64>,
    /// SHM ring slot count (default `2`).
    pub shm_buffers: u32,
    /// Screen placement `[x, y, w, h]`.
    pub rect: [f32; 4],
    /// Opacity in `[0, 1]`.
    pub opacity: f32,
    /// Compositing blend mode.
    pub blend: BlendMode,
    /// Source location.
    pub source: Option<SourceLocation>,
}

/// Pending `<WebLayer>` offscreen WebView2 escape-hatch invocation collected during JSX lowering.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WebLayerRequest {
    /// Stable node ID.
    pub node_id: String,
    /// Relative path to local HTML file.
    pub src: String,
    /// Capture width in pixels.
    pub width: u32,
    /// Capture height in pixels.
    pub height: u32,
    /// Device pixel ratio (default `1.0`).
    pub dpr: f32,
    /// Arbitrary JSON params passed to `window.__VMOTION__.seek`.
    pub params: JsonValue,
    /// Optional per-frame timeout override in ms.
    pub timeout_ms: Option<u64>,
    /// Transparent page background flag.
    pub transparent: bool,
    /// Screen placement `[x, y, w, h]`.
    pub rect: [f32; 4],
    /// Opacity in `[0, 1]`.
    pub opacity: f32,
    /// Compositing blend mode.
    pub blend: BlendMode,
    /// Source location.
    pub source: Option<SourceLocation>,
}

/// Complete output of compiling an evaluated JSX tree for one frame.
#[derive(Debug, Clone)]
pub struct CompiledFrame {
    /// GPU-ready declarative `FramePlan` consumed by `vmotion-gpu`.
    pub plan: FramePlan,
    /// Per-node metadata (stable ID, tag, screen bbox, `__source`, evaluated props).
    pub nodes: Vec<EvaluatedNodeMeta>,
    /// Timeline `<Audio>` clips collected across sections.
    pub audio_clips: Vec<CollectedAudioClip>,
    /// Zero-registration discovered project assets.
    pub asset_paths: Vec<DiscoveredAsset>,
    /// Declarative `<Music>` specs/references for `vmotion-service` -> `vmotion-music`.
    pub embedded_music_specs: Vec<JsonValue>,
    /// Declarative `<Model3D>` specs/references for `vmotion-service` -> `vmotion-model3d`.
    pub embedded_model3d_specs: Vec<JsonValue>,
    /// Declarative `<NleSequence>` specs/references for `vmotion-service` -> `vmotion-nle`.
    pub embedded_nle_specs: Vec<JsonValue>,
    /// Pending `<PythonLayer>` requests (executed when `TrustPolicy::Trusted` host is attached).
    pub python_layers: Vec<PythonLayerRequest>,
    /// Pending `<WebLayer>` requests (executed when `TrustPolicy::Trusted` host is attached).
    pub web_layers: Vec<WebLayerRequest>,
    /// Aggregate binary `<Canvas>` decoding statistics for this frame.
    pub canvas_stats: CanvasDecodeStats,
    /// Non-fatal diagnostics encountered during compilation.
    pub diagnostics: Vec<CompileDiagnostic>,
}
