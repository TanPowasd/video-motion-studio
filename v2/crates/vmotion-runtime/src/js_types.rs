//! Configuration, audio telemetry, JSX tree IR, timecode, and color parsing types for [`crate::js_engine`].

use crate::canvas_stream::{CanvasImageDraw, CanvasTextDraw};
use crate::error::{RuntimeError, SourceLocation};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as JsonValue};
use std::collections::HashMap;
use vmotion_core::{ActiveLyric, AudioGpuFrame, HdrColor, Rational};

/// Configurable runtime performance & timeout budgets (`VideoConfig.budgets`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EngineBudgets {
    /// Preview frame soft-warning budget in milliseconds (default `16.67`).
    pub preview_frame_warn_ms: f64,
    /// Timeout for `prepare()` pre-simulation in milliseconds (default `60_000`).
    pub prepare_timeout_ms: u64,
    /// Per-frame timeout for `<PythonLayer>` / `<WebLayer>` in milliseconds (default `15_000`).
    pub escape_hatch_timeout_ms: u64,
    /// GPU texture pool budget in megabytes (default `1024`).
    pub vram_budget_mb: u64,
}

impl Default for EngineBudgets {
    fn default() -> Self {
        Self {
            preview_frame_warn_ms: 16.67,
            prepare_timeout_ms: 60_000,
            escape_hatch_timeout_ms: 15_000,
            vram_budget_mb: 1024,
        }
    }
}

/// Parsed `export const config` metadata from `video.tsx`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VideoConfig {
    /// Optional project display title.
    pub title: Option<String>,
    /// Output frame width in pixels (default `1920`).
    pub width: u32,
    /// Output frame height in pixels (default `1080`).
    pub height: u32,
    /// Exact rational frame rate (default `60/1`).
    pub fps: Rational,
    /// Total timeline duration in seconds.
    pub duration_sec: f64,
    /// Deterministic PRNG seed.
    pub seed: u64,
    /// Primary musical tempo in BPM.
    pub bpm: f64,
    /// Beat 0 offset in seconds.
    pub beat_offset_sec: f64,
    /// Beats per musical bar.
    pub beats_per_bar: u32,
    /// Optional default audio path or full `AudioSpec` JSON.
    pub audio: Option<JsonValue>,
    /// Optional `.lrc`/`.srt` lyrics file path or inline text.
    pub lyrics: Option<String>,
    /// Default clear background color.
    pub background: HdrColor,
    /// Resolved Studio parameter values (schema defaults merged with overrides).
    pub parameters: Map<String, JsonValue>,
    /// Runtime budget configuration.
    pub budgets: EngineBudgets,
}

impl Default for VideoConfig {
    fn default() -> Self {
        Self {
            title: None,
            width: 1920,
            height: 1080,
            fps: Rational::FPS_60,
            duration_sec: 10.0,
            seed: 42,
            bpm: 120.0,
            beat_offset_sec: 0.0,
            beats_per_bar: 4,
            audio: None,
            lyrics: None,
            background: HdrColor::BLACK,
            parameters: Map::new(),
            budgets: EngineBudgets::default(),
        }
    }
}

impl VideoConfig {
    /// Total frame count derived cleanly from `duration_sec` and `fps`.
    #[inline]
    pub fn duration_frames(&self) -> u64 {
        (self.duration_sec * self.fps.as_f64()).round().max(1.0) as u64
    }
}

/// Per-frame audio telemetry passed into [`crate::js_engine::JsRuntime::evaluate_jsx`].
#[derive(Debug, Clone)]
pub struct RuntimeAudioInput {
    /// GPU-ready FFT spectrum (128 bins), PCM waveform (512 samples), RMS, peak, onset, bands.
    pub gpu: AudioGpuFrame,
    /// Optional active lyric line at the current timestamp.
    pub lyric: Option<ActiveLyric>,
    /// Optional `MusicTriggersFrame` JSON from `vmotion-music`.
    pub music_triggers: Option<JsonValue>,
    /// Active BPM for beat clock telemetry.
    pub bpm: f64,
    /// Beat 0 offset in seconds.
    pub beat_offset_sec: f64,
    /// Beats per bar.
    pub beats_per_bar: u32,
}

impl Default for RuntimeAudioInput {
    fn default() -> Self {
        Self {
            gpu: AudioGpuFrame::default(),
            lyric: None,
            music_triggers: None,
            bpm: 120.0,
            beat_offset_sec: 0.0,
            beats_per_bar: 4,
        }
    }
}

/// Raw typed array extracted zero-JSON from JSX props (e.g., `<PointCloud data={Float32Array} />`).
#[derive(Debug, Clone)]
pub enum TypedBuffer {
    /// `Float32Array` backing values.
    F32(Vec<f32>),
    /// `Uint32Array` backing values.
    U32(Vec<u32>),
    /// `Uint8Array` backing values.
    U8(Vec<u8>),
}

/// Extracted binary `<Canvas>` command buffer + side-channel text/image draws.
#[derive(Debug, Clone, Default)]
pub struct CanvasPayload {
    /// 4-byte-aligned binary opcode buffer matching `crate::canvas_stream::opcodes`.
    pub bytes: Vec<u8>,
    /// Optional text draws recorded via `fillText` / `strokeText`.
    pub texts: Vec<CanvasTextDraw>,
    /// Optional image draws recorded via `drawImage`.
    pub images: Vec<CanvasImageDraw>,
}

/// Single evaluated JSX element node produced by QuickJS-NG and consumed by `ir_compile.rs`.
#[derive(Debug, Clone)]
pub struct JsxElement {
    /// Canonical PascalCase component tag (`"Video"`, `"Section"`, `"Text"`, `"Scene3D"`, etc.).
    pub tag: String,
    /// Optional React-style `key` attribute.
    pub key: Option<String>,
    /// Exact 1-based source file location injected by `transpile.rs`.
    pub source: Option<SourceLocation>,
    /// Evaluated literal/object props (excluding children, functions, and typed-array buffers).
    pub props: Map<String, JsonValue>,
    /// Evaluated child nodes.
    pub children: Vec<JsxNode>,
    /// Binary `<Canvas>` command buffer payload (present on `<Canvas>`).
    pub canvas: Option<CanvasPayload>,
    /// Zero-JSON TypedArray buffers keyed by prop name (`data`, `edges`, `vertices`, `indices`).
    pub buffers: HashMap<String, TypedBuffer>,
    /// Resolved matte children for `<MatteGroup matte={...}>`.
    pub matte: Vec<JsxNode>,
}

/// Evaluated JSX tree node.
#[derive(Debug, Clone)]
pub enum JsxNode {
    /// Raw text child (concatenated inside `<Text>`).
    Text(String),
    /// Retained Vmotion element node.
    Element(Box<JsxElement>),
}

/// Root evaluated JSX tree returned for a single frame.
#[derive(Debug, Clone, Default)]
pub struct EvaluatedJsxTree {
    /// Top-level evaluated nodes.
    pub roots: Vec<JsxNode>,
}

/// Parse a `Timecode` literal (seconds number, `"00:49.0"`, `"00:01:25:12"`, `"1.5s"`, `"90f"`, `"beat(32)"`).
pub fn parse_timecode_value(val: &JsonValue, fps: f64, bpm: f64, beat_offset: f64) -> f64 {
    if let Some(n) = val.as_f64() {
        return if n.is_finite() { n } else { 0.0 };
    }
    if let Some(s) = val.as_str() {
        return parse_timecode_str(s, fps, bpm, beat_offset);
    }
    0.0
}

/// Parse a string timecode into seconds deterministically.
pub fn parse_timecode_str(input: &str, fps: f64, bpm: f64, beat_offset: f64) -> f64 {
    let s = input.trim();
    if s.is_empty() {
        return 0.0;
    }
    let lower = s.to_ascii_lowercase();
    if let Some(inner) = lower.strip_prefix("beat(").and_then(|x| x.strip_suffix(')'))
        && let Ok(idx) = inner.trim().parse::<f64>()
    {
        return beat_offset + idx * 60.0 / bpm.max(1e-3);
    }
    if let Some(ms) = lower.strip_suffix("ms")
        && let Ok(v) = ms.trim().parse::<f64>()
    {
        return v / 1000.0;
    }
    if let Some(sec) = lower.strip_suffix('s')
        && let Ok(v) = sec.trim().parse::<f64>()
    {
        return v;
    }
    if let Some(frames) = lower.strip_suffix('f')
        && let Ok(v) = frames.trim().parse::<f64>()
    {
        return v / fps.max(1e-3);
    }
    let parts: Vec<&str> = s.split(':').collect();
    match parts.len() {
        2 => parts[0].parse::<f64>().unwrap_or(0.0) * 60.0 + parts[1].parse::<f64>().unwrap_or(0.0),
        3 => {
            parts[0].parse::<f64>().unwrap_or(0.0) * 3600.0
                + parts[1].parse::<f64>().unwrap_or(0.0) * 60.0
                + parts[2].parse::<f64>().unwrap_or(0.0)
        }
        4 => {
            parts[0].parse::<f64>().unwrap_or(0.0) * 3600.0
                + parts[1].parse::<f64>().unwrap_or(0.0) * 60.0
                + parts[2].parse::<f64>().unwrap_or(0.0)
                + parts[3].parse::<f64>().unwrap_or(0.0) / fps.max(1e-3)
        }
        _ => s.parse::<f64>().unwrap_or(0.0),
    }
}

/// Parse exported `config` JSON and merge caller parameter overrides into [`VideoConfig`].
pub fn parse_video_config(
    raw: &JsonValue,
    user_params: &JsonValue,
) -> Result<VideoConfig, RuntimeError> {
    let mut cfg = VideoConfig::default();
    let Some(obj) = raw.as_object() else {
        return Ok(cfg);
    };

    if let Some(title) = obj.get("title").and_then(JsonValue::as_str) {
        cfg.title = Some(title.to_owned());
    }
    if let Some(w) = obj.get("width").and_then(JsonValue::as_u64) {
        cfg.width = (w as u32).clamp(64, 16384);
    }
    if let Some(h) = obj.get("height").and_then(JsonValue::as_u64) {
        cfg.height = (h as u32).clamp(64, 16384);
    }
    if let Some(fps_val) = obj.get("fps") {
        if let Some(n) = fps_val.as_f64() {
            let num = (n * 1000.0).round().max(1000.0) as u32;
            cfg.fps = Rational::new(num, 1000)?;
        } else if let Some(fps_obj) = fps_val.as_object() {
            let num = fps_obj.get("num").and_then(JsonValue::as_u64).unwrap_or(60) as u32;
            let den = fps_obj.get("den").and_then(JsonValue::as_u64).unwrap_or(1) as u32;
            cfg.fps = Rational::new(num, den)?;
        }
    }
    if let Some(bpm) = obj.get("bpm").and_then(JsonValue::as_f64)
        && bpm.is_finite()
        && bpm > 0.0
    {
        cfg.bpm = bpm;
    }
    if let Some(bo) = obj.get("beatOffset").and_then(JsonValue::as_f64) {
        cfg.beat_offset_sec = bo;
    }
    if let Some(bpb) = obj.get("beatsPerBar").and_then(JsonValue::as_u64) {
        cfg.beats_per_bar = (bpb as u32).max(1);
    }
    if let Some(dur) = obj.get("duration") {
        cfg.duration_sec =
            parse_timecode_value(dur, cfg.fps.as_f64(), cfg.bpm, cfg.beat_offset_sec).max(0.05);
    }
    if let Some(seed) = obj.get("seed").and_then(JsonValue::as_u64) {
        cfg.seed = seed;
    }
    if let Some(audio) = obj.get("audio") {
        cfg.audio = Some(audio.clone());
    }
    if let Some(lyrics) = obj.get("lyrics").and_then(JsonValue::as_str) {
        cfg.lyrics = Some(lyrics.to_owned());
    }
    if let Some(bg) = obj.get("background") {
        cfg.background = parse_color_json(bg, HdrColor::BLACK);
    }

    if let Some(params_schema) = obj.get("parameters").and_then(JsonValue::as_object) {
        for (k, def) in params_schema {
            if let Some(default_val) = def.get("default") {
                cfg.parameters.insert(k.clone(), default_val.clone());
            } else {
                cfg.parameters.insert(k.clone(), def.clone());
            }
        }
    }
    if let Some(overrides) = user_params.as_object() {
        for (k, v) in overrides {
            cfg.parameters.insert(k.clone(), v.clone());
        }
    }

    if let Some(b) = obj.get("budgets").and_then(JsonValue::as_object) {
        if let Some(v) = b.get("previewFrameWarnMs").and_then(JsonValue::as_f64) {
            cfg.budgets.preview_frame_warn_ms = v.max(1.0);
        }
        if let Some(v) = b.get("prepareTimeoutMs").and_then(JsonValue::as_u64) {
            cfg.budgets.prepare_timeout_ms = v.max(100);
        }
        if let Some(v) = b.get("escapeHatchTimeoutMs").and_then(JsonValue::as_u64) {
            cfg.budgets.escape_hatch_timeout_ms = v.max(100);
        }
        if let Some(v) = b.get("vramBudgetMb").and_then(JsonValue::as_u64) {
            cfg.budgets.vram_budget_mb = v.max(64);
        }
    }

    Ok(cfg)
}

/// Parse a `ColorValue` JSON value (`"#RRGGBB"`, `[r,g,b]`, `[r,g,b,a]`, or `{r,g,b,a}`) into `HdrColor`.
pub fn parse_color_json(val: &JsonValue, default: HdrColor) -> HdrColor {
    if let Some(s) = val.as_str() {
        return HdrColor::from_hex(s).unwrap_or(default);
    }
    if let Some(arr) = val.as_array() {
        let r = arr.first().and_then(JsonValue::as_f64).unwrap_or(default.r as f64) as f32;
        let g = arr.get(1).and_then(JsonValue::as_f64).unwrap_or(default.g as f64) as f32;
        let b = arr.get(2).and_then(JsonValue::as_f64).unwrap_or(default.b as f64) as f32;
        let a = arr.get(3).and_then(JsonValue::as_f64).unwrap_or(1.0) as f32;
        return HdrColor::new(r, g, b, a);
    }
    if let Some(obj) = val.as_object() {
        let r = obj.get("r").and_then(JsonValue::as_f64).unwrap_or(default.r as f64) as f32;
        let g = obj.get("g").and_then(JsonValue::as_f64).unwrap_or(default.g as f64) as f32;
        let b = obj.get("b").and_then(JsonValue::as_f64).unwrap_or(default.b as f64) as f32;
        let a = obj.get("a").and_then(JsonValue::as_f64).unwrap_or(1.0) as f32;
        return HdrColor::new(r, g, b, a);
    }
    default
}
