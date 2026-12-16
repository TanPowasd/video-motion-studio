//! Extensible engine traits and structured telemetry shared across all layers.

use crate::clock::FrameClock;
use crate::scene::FramePlan;
use bytemuck::{Pod, Zeroable};
use serde::{Deserialize, Serialize};

/// Number of log-spaced FFT spectrum bins exposed to scenes and WGSL shaders.
pub const AUDIO_SPECTRUM_BINS: usize = 128;
/// Number of centered time-domain PCM waveform samples exposed to scenes and WGSL shaders.
pub const AUDIO_WAVEFORM_SAMPLES: usize = 512;

/// GPU-ready audio analysis payload (`#[repr(C)]`, zero-copy upload to WGSL Storage Buffer).
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct AudioGpuFrame {
    /// `[rms, peak, onset, beat_pulse]`
    pub summary: [f32; 4],
    /// `[sub_bass, bass, low_mid, mid]`
    pub bands_lo: [f32; 4],
    /// `[high_mid, presence, brilliance, beat_phase]`
    pub bands_hi: [f32; 4],
    /// `[beat_index_f32, bpm, seconds_f32, reserved]`
    pub timing: [f32; 4],
    /// 128 log-spaced normalized frequency bins in `[0, 1]`.
    pub spectrum: [f32; AUDIO_SPECTRUM_BINS],
    /// 512 centered time-domain PCM samples in `[-1, 1]`.
    pub waveform: [f32; AUDIO_WAVEFORM_SAMPLES],
}

impl Default for AudioGpuFrame {
    fn default() -> Self {
        Self::zeroed()
    }
}

/// Active lyric line snapshot passed to producers on every frame.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ActiveLyric {
    /// Current lyric text.
    pub text: String,
    /// Normalized progress within the current line `[0, 1]`.
    pub progress: f32,
    /// Line index in the lyric track.
    pub index: usize,
    /// Upcoming line text (if any).
    pub next_text: Option<String>,
}

/// Complete read-only context passed to any `SceneProducer`.
#[derive(Debug, Clone)]
pub struct EvalContext<'a> {
    /// Exact deterministic frame clock.
    pub clock: FrameClock,
    /// Per-frame audio analysis (spectrum + waveform + bands + beat).
    pub audio: &'a AudioGpuFrame,
    /// Active lyric line at `clock.seconds()` (if a lyrics track is loaded).
    pub lyric: Option<ActiveLyric>,
}

/// Extensible frame-producer trait.
///
/// Rust procedural scenes, future JS/V8 runtimes, Python shared-memory workers,
/// and WebView2/CEF offscreen renderers all plug into the engine by implementing this trait.
pub trait SceneProducer: Send + Sync {
    /// Optional one-time deterministic pre-simulation / asset preparation hook.
    fn prepare(&mut self, _duration_frames: u64, _width: u32, _height: u32) {}

    /// Evaluate a single frame purely from `ctx` (must support arbitrary random seeking).
    fn evaluate(&self, ctx: &EvalContext<'_>) -> FramePlan;
}

/// Single render-pass microsecond timing record.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PassTiming {
    /// Pass name.
    pub name: String,
    /// Wall-clock microseconds spent executing or submitting this pass.
    pub micros: u64,
}

/// Per-frame profiling telemetry for diagnosing bottlenecks.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct FrameProfile {
    /// Frame index.
    pub frame: u64,
    /// Total CPU + GPU frame wall time in microseconds.
    pub total_micros: u64,
    /// Number of 2D/3D draw commands decoded.
    pub draw_commands: usize,
    /// Number of C++20 tessellated ribbon vertices.
    pub ribbon_vertices: usize,
    /// Number of 3D particles rendered.
    pub particle_count: usize,
    /// Number of 3D wireframe edges rendered.
    pub wireframe_edges: usize,
    /// Breakdown by stage.
    pub passes: Vec<PassTiming>,
}

/// Rendered RGBA8 frame delivered to any `FrameSink`.
#[derive(Debug, Clone)]
pub struct RenderedFrame {
    /// Zero-based frame index.
    pub frame: u64,
    /// Frame width in pixels.
    pub width: u32,
    /// Frame height in pixels.
    pub height: u32,
    /// Tightly packed sRGB RGBA8 pixels (`width * height * 4` bytes).
    pub rgba8: Vec<u8>,
    /// Execution profile for this frame.
    pub profile: FrameProfile,
}

/// Compact GPU-packed BT.709 NV12 frame (`width * height * 3 / 2` bytes) for zero-copy hardware encoding.
#[derive(Debug)]
pub struct RenderedNv12Frame {
    /// Zero-based frame index.
    pub frame: u64,
    /// Frame width in pixels.
    pub width: u32,
    /// Frame height in pixels.
    pub height: u32,
    /// Tightly packed BT.709 NV12 payload (may be recycled via buffer pool).
    pub nv12: Vec<u8>,
    /// Execution profile for this frame.
    pub profile: FrameProfile,
}

/// Extensible output sink trait (hardware video encoder, PNG/contact sheet, determinism verifier, live window).
pub trait FrameSink: Send {
    /// Sink error type.
    type Error: std::error::Error + Send + Sync + 'static;

    /// Consume one rendered frame.
    fn push_frame(&mut self, frame: RenderedFrame) -> Result<(), Self::Error>;

    /// Flush all queued work and finalize output container/files.
    fn finish(self: Box<Self>) -> Result<(), Self::Error>;
}

/// Extensible sink consuming GPU-packed BT.709 NV12 frames with zero CPU color conversion.
pub trait Nv12FrameSink: Send {
    /// Sink error type.
    type Error: std::error::Error + Send + Sync + 'static;

    /// Consume one GPU-packed NV12 frame.
    fn push_nv12(&mut self, frame: RenderedNv12Frame) -> Result<(), Self::Error>;
}
