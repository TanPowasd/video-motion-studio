//! 1:1 Rust serialization types matching `v2/studio-ui/src/ipc/types.ts` and `IPC_PROTOCOL.md`.
//!
//! Covers all 37 JSON-RPC commands and all 9 streaming [`HostEvent`] payloads exchanged with the
//! embedded `wry` WebView2 frontend.

pub use crate::ipc_types_domains::*;

use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;

/// Active top-bar Studio workspace tab (`Edit`, `Motion`, `Music`, `3D Forge`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkspaceMode {
    /// Premiere/DaVinci-style multi-track NLE & color workspace.
    Edit,
    /// Code-first `video.tsx` / retained node motion & Canvas Inbox workspace.
    #[default]
    Motion,
    /// FL-style AI Music DAW workspace.
    Music,
    /// Parametric + SDF 3D modeling, rigging, and Blender `.glb` workspace.
    #[serde(rename = "forge3d")]
    Forge3d,
    /// Clean final-export master screening & delivery overview workspace.
    Overview,
}

/// Interactive preview resolution divider (`1/1`, `1/2`, `1/4`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PreviewScale {
    /// Full project resolution.
    #[default]
    #[serde(rename = "1/1")]
    Full,
    /// Half width and height (`1/2`).
    #[serde(rename = "1/2")]
    Half,
    /// Quarter width and height (`1/4`).
    #[serde(rename = "1/4")]
    Quarter,
}

impl PreviewScale {
    /// Numeric resolution divider (`1`, `2`, or `4`).
    #[inline]
    pub const fn divisor(self) -> u32 {
        match self {
            Self::Full => 1,
            Self::Half => 2,
            Self::Quarter => 4,
        }
    }
}

/// Interactive pointer mode inside `#viewport-slot`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ViewportTool {
    /// Click-to-select retained nodes.
    #[default]
    Select,
    /// Hand pan tool for zoomed viewport canvas.
    Hand,
    /// Rectangular Canvas Inbox marquee selection.
    Box,
    /// Freehand Canvas Inbox brush strokes.
    Brush,
    /// 3D Forge camera orbit/zoom drag.
    Orbit,
}

/// Physical and CSS bounding rectangle of `#viewport-slot` reported by `studio-ui`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewportBounds {
    /// Left X offset in physical pixels relative to the window client area.
    pub x: i32,
    /// Top Y offset in physical pixels relative to the window client area.
    pub y: i32,
    /// Physical pixel width.
    pub width: u32,
    /// Physical pixel height.
    pub height: u32,
    /// Window device pixel ratio (`window.devicePixelRatio`).
    pub dpr: f64,
    /// CSS pixel width.
    pub css_width: u32,
    /// CSS pixel height.
    pub css_height: u32,
}

/// Project summary metadata displayed in `TopBar` and `ExportModal`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectMeta {
    /// Display project name.
    pub name: String,
    /// Normalized project directory path.
    pub path: String,
    /// Entry filename (e.g. `video.tsx`, `project.vmotion.json`).
    pub entry_file: String,
    /// Project authoring kind (`tsx`, `vmotion-json`, `music`, `model3d`, `nle`).
    pub kind: String,
    /// Canvas width in pixels.
    pub width: u32,
    /// Canvas height in pixels.
    pub height: u32,
    /// Playback frame rate (FPS).
    pub fps: f64,
    /// Total duration in seconds.
    pub duration_sec: f64,
}

/// High-frequency transport & shared undo/hold state pushed via `transport_tick`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransportState {
    /// Whether playback is currently running.
    pub playing: bool,
    /// Whether seamless looping is enabled.
    #[serde(rename = "loop")]
    pub looping: bool,
    /// Active 0-based timeline frame index.
    pub frame: u64,
    /// Total timeline frames.
    pub total_frames: u64,
    /// Project FPS.
    pub fps: f64,
    /// Active playhead timestamp in seconds.
    pub seconds: f64,
    /// Musical BPM.
    pub bpm: f64,
    /// Continuous beat index (`seconds * bpm / 60`).
    pub beat: f64,
    /// Active GPU preview resolution divider.
    pub preview_scale: PreviewScale,
    /// Whether `AGENT_ON_HOLD` write lock is active.
    pub agent_on_hold: bool,
    /// Whether shared undo journal has an entry to undo.
    pub can_undo: bool,
    /// Whether shared undo journal has an entry to redo.
    pub can_redo: bool,
    /// Label of the next undo entry, if any.
    pub undo_label: Option<String>,
    /// Label of the next redo entry, if any.
    pub redo_label: Option<String>,
    /// Live stereo left-channel output peak level (`0.0..=1.0`).
    #[serde(default)]
    pub peak_l: f32,
    /// Live stereo right-channel output peak level (`0.0..=1.0`).
    #[serde(default)]
    pub peak_r: f32,
}

/// Single render-pass microsecond timing bar (`FrameProfileStateUi.passes`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PassTimingUi {
    /// GPU/CPU pass label.
    pub name: String,
    /// Duration in microseconds.
    pub micros: u64,
}

/// Real-time GPU performance telemetry pushed via `perf_frame`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FrameProfileStateUi {
    /// Rendered frame index.
    pub frame: u64,
    /// Total frame latency in microseconds.
    pub total_micros: u64,
    /// Rolling achieved FPS.
    pub fps: f64,
    /// Estimated VRAM footprint in MB.
    pub vram_mb: u32,
    /// Render pass / draw call count.
    pub draw_calls: usize,
    /// Decoded draw stream commands.
    pub draw_commands: usize,
    /// Tessellated ribbon vertex count.
    pub ribbon_vertices: usize,
    /// 3D particle count.
    pub particle_count: usize,
    /// 3D wireframe edge count.
    pub wireframe_edges: usize,
    /// Per-pass microsecond breakdown.
    pub passes: Vec<PassTimingUi>,
}

impl Default for FrameProfileStateUi {
    fn default() -> Self {
        Self {
            frame: 0,
            total_micros: 0,
            fps: 60.0,
            vram_mb: 64,
            draw_calls: 0,
            draw_commands: 0,
            ribbon_vertices: 0,
            particle_count: 0,
            wireframe_edges: 0,
            passes: Vec::new(),
        }
    }
}

/// Canvas Inbox option button in UI question dialog.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InboxQuestionOptionUi {
    /// Option ID.
    pub id: String,
    /// Human-readable option text.
    pub label: String,
}

/// Canvas Inbox clarifying question rendered in Studio Inspector.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InboxQuestionUi {
    /// Question ID.
    pub id: String,
    /// Question prompt.
    pub prompt: String,
    /// Quick-pick choices.
    pub options: Vec<InboxQuestionOptionUi>,
}

/// Canvas Inbox request card matching `studio-ui/src/ipc/types.ts`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InboxRequestUi {
    /// Request ID (`req-...`).
    pub id: String,
    /// UI status (`"pending"`, `"claimed"`, `"question"`, `"done"`).
    pub status: String,
    /// Human director prompt.
    pub prompt: String,
    /// Frame index where created.
    pub frame: u64,
    /// Timestamp in seconds.
    pub seconds: f64,
    /// Top hit node ID, if any.
    pub hit_node_id: Option<String>,
    /// Source file:line reference, if available.
    pub source_ref: Option<String>,
    /// Mask kind (`"box"`, `"brush"`, `"point"`).
    pub mask_kind: String,
    /// Active unanswered agent question, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub question: Option<InboxQuestionUi>,
    /// Completion summary or last answer note.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    /// Human-readable relative or formatted creation time.
    pub created_at: String,
}

/// Normalized rectangle payload from `inbox_create`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct NormBoxUi {
    /// Left X in `[0, 1]`.
    pub x: f32,
    /// Top Y in `[0, 1]`.
    pub y: f32,
    /// Width in `[0, 1]`.
    pub w: f32,
    /// Height in `[0, 1]`.
    pub h: f32,
}

/// Normalized 2D point payload from `inbox_create`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct NormPointUi {
    /// X in `[0, 1]`.
    pub x: f32,
    /// Y in `[0, 1]`.
    pub y: f32,
}

/// Payload for `inbox_create`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InboxCreatePayloadUi {
    /// Director instruction text.
    pub prompt: String,
    /// Selection mask kind (`"box"` or `"brush"`).
    #[serde(default = "default_box_kind")]
    pub mask_kind: String,
    /// Normalized box bounds when `mask_kind == "box"`.
    #[serde(default)]
    pub box_norm: Option<NormBoxUi>,
    /// Freehand normalized brush strokes when `mask_kind == "brush"`.
    #[serde(default)]
    pub brush_strokes_norm: Option<Vec<Vec<NormPointUi>>>,
}

fn default_box_kind() -> String {
    "box".to_owned()
}

/// Structured hot-reload error displayed in the viewport banner (while last-good frame stays live).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HotReloadErrorUi {
    /// File containing the syntax/runtime error.
    pub file: String,
    /// 1-based line number.
    pub line: u32,
    /// 1-based column number.
    pub col: u32,
    /// Diagnostic message.
    pub message: String,
    /// Optional offending source line snippet.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snippet: Option<String>,
}

/// Visual/audio audit warning entry displayed in Diagnostics tab.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditWarningUi {
    /// Deterministic warning ID.
    pub id: String,
    /// Severity (`"info"`, `"warn"`, `"error"`).
    pub severity: String,
    /// Machine-readable diagnostic code.
    pub code: String,
    /// Diagnostic explanation.
    pub message: String,
    /// Optional frame index.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frame: Option<u64>,
}

/// Diagnostics tab state.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticsStateUi {
    /// Active hot-reload error, or `null` when healthy.
    pub hot_reload_error: Option<HotReloadErrorUi>,
    /// Audit findings from the latest `run_visual_audit`.
    pub audit_warnings: Vec<AuditWarningUi>,
    /// Latest midpoint determinism drift (`0` = bit-exact).
    pub last_determinism_diff: Option<u32>,
}

/// Individual write-back plan row shown in `WritebackModal`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WritebackItemUi {
    /// Deterministic item ID (`"<nodeId>::<prop>"`).
    pub id: String,
    /// Target node ID.
    pub node_id: String,
    /// Target property name.
    pub prop: String,
    /// Source file path.
    pub file: String,
    /// 1-based line number.
    pub line: u32,
    /// `"apply"` or `"skip_dynamic"`.
    pub status: String,
    /// Optional skip reason.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// Previous expression text.
    pub old_expr: String,
    /// New formatted literal text.
    pub new_literal: String,
}

/// Full `oxc` AST write-back dry-run plan returned to `WritebackModal`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WritebackPlanUi {
    /// Candidate items.
    pub items: Vec<WritebackItemUi>,
    /// Standard Unified Diff preview.
    pub unified_diff: String,
}

/// Export configuration sent by `ExportModal` (`export_start`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportJobConfigUi {
    /// Target domain (`"mp4"`, `"glb"`, `"music"`, `"nle"`).
    pub target: String,
    /// Destination path (relative to project dir or absolute).
    pub output_path: String,
    /// Optional codec selection (`"h264_hw"`, `"hevc_hw"`, `"av1_hw"`, `"libx264"`).
    #[serde(default)]
    pub codec: Option<String>,
    /// Optional speed preset (`"fast"`, `"balanced"`, `"quality"`).
    #[serde(default)]
    pub speed_preset: Option<String>,
    /// Optional width override.
    #[serde(default)]
    pub width: Option<u32>,
    /// Optional height override.
    #[serde(default)]
    pub height: Option<u32>,
    /// Optional FPS override.
    #[serde(default)]
    pub fps: Option<f64>,
    /// Range mode (`"full"` or `"inout"`).
    #[serde(default)]
    pub range_mode: Option<String>,
    /// Optional target loudness in LUFS.
    #[serde(default)]
    pub normalize_lufs: Option<f32>,
    /// Whether to generate `import_to_blender.py` alongside `.glb`.
    #[serde(default)]
    pub include_blender_py: Option<bool>,
    /// Whether to include animations in `.glb`.
    #[serde(default)]
    pub include_animations: Option<bool>,
    /// Whether to export `.mid` alongside master WAV.
    #[serde(default)]
    pub include_midi: Option<bool>,
    /// Whether to export per-channel WAV stems.
    #[serde(default)]
    pub include_stems: Option<bool>,
    /// NLE interchange format (`"fcpxml"` or `"otio"`).
    #[serde(default)]
    pub nle_format: Option<String>,
}

/// Streaming export progress notification (`export_progress`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportProgressEventUi {
    /// Export job ID.
    pub job_id: String,
    /// `"running"`, `"done"`, or `"error"`.
    pub status: String,
    /// Progress fraction in `[0.0, 1.0]`.
    pub progress: f32,
    /// Encoder or target identifier.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encoder_used: Option<String>,
    /// Status message.
    pub message: String,
    /// Final written output path when `status == "done"`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_path: Option<String>,
    /// Bit-exact determinism verification drift (`0` = bit-exact).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub determinism_max_diff: Option<u32>,
}

/// Complete Studio state hydrated via `get_state` and pushed via `state_snapshot`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StudioStateUi {
    /// Active project metadata.
    pub project: ProjectMeta,
    /// Active workspace tab.
    pub workspace: WorkspaceMode,
    /// Transport, clock, and shared undo/hold status.
    pub transport: TransportState,
    /// User-level Workspace Trust state.
    pub trust: vmotion_service::WorkspaceTrustState,
    /// Multi-track timeline state.
    pub timeline: TimelineState,
    /// Edit workspace inspector & video scopes.
    pub edit_inspector: EditInspectorState,
    /// Retained motion nodes for the current frame.
    pub motion_nodes: Vec<MotionNodeUi>,
    /// Currently selected motion node ID.
    pub selected_motion_node_id: Option<String>,
    /// Non-destructive stable-ID overrides.
    pub overrides: Vec<OverrideEntryUi>,
    /// Music workspace state.
    pub music: MusicStateUi,
    /// 3D Forge workspace state.
    pub forge3d: Forge3DStateUi,
    /// Real-time GPU telemetry.
    pub perf: FrameProfileStateUi,
    /// Canvas Inbox requests.
    pub inbox: Vec<InboxRequestUi>,
    /// Hot-reload & audit diagnostics.
    pub diagnostics: DiagnosticsStateUi,
}

/// Incoming JSON-RPC request from `window.ipc.postMessage(...)`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IpcRequest {
    /// Monotonic client call ID.
    pub id: u64,
    /// IPC method name (one of the 37 canonical methods or supported aliases).
    pub method: String,
    /// JSON parameters object.
    #[serde(default)]
    pub params: JsonValue,
}

/// Outgoing JSON-RPC response resolving a pending frontend `ipcBridge.call(...)`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IpcResponse {
    /// Matching request ID.
    pub id: u64,
    /// Whether the RPC succeeded.
    pub ok: bool,
    /// Result payload when `ok == true`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<JsonValue>,
    /// Error message when `ok == false`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Non-blocking workstation notification payload (`toast`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToastPayload {
    /// `"info"`, `"warn"`, or `"error"`.
    pub level: String,
    /// Human-readable message.
    pub message: String,
}

/// Live GPU viewport frame availability notification (`viewport_frame_ready`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewportFrameReadyUi {
    /// Monotonic frame sequence counter (fetch `./viewport-frame?seq=<seq>`).
    pub seq: u64,
    /// Rendered frame width in pixels.
    pub width: u32,
    /// Rendered frame height in pixels.
    pub height: u32,
}

/// Streaming Host → UI events dispatched to `window.__VMOTION_STUDIO_EVENT__(event)`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "payload", rename_all = "snake_case")]
pub enum HostEvent {
    /// Resolves or rejects a pending `ipcBridge.call(...)`.
    RpcResponse(IpcResponse),
    /// Authoritative full state snapshot after structural edits, undo/redo, or hot-reload.
    StateSnapshot(Box<StudioStateUi>),
    /// High-frequency playhead / `AudioMasterClock` tick.
    TransportTick(TransportState),
    /// Latest GPU `FrameProfile` telemetry.
    PerfFrame(FrameProfileStateUi),
    /// Live AI-readable video scopes.
    ScopesUpdate(VideoScopesUi),
    /// Active hot-reload error banner (or `None` to clear).
    HotReloadError(Option<HotReloadErrorUi>),
    /// Live Canvas Inbox list updates.
    InboxUpdated(Vec<InboxRequestUi>),
    /// Background export progress / completion event.
    ExportProgress(ExportProgressEventUi),
    /// Non-blocking toast banner.
    Toast(ToastPayload),
    /// Notifies WebView2 that a new live GPU frame is ready at `vmotion://localhost/viewport-frame`.
    ViewportFrameReady(ViewportFrameReadyUi),
}

impl HostEvent {
    /// Construct a `Toast` event cleanly.
    pub fn toast(level: impl Into<String>, message: impl Into<String>) -> Self {
        Self::Toast(ToastPayload {
            level: level.into(),
            message: message.into(),
        })
    }

    /// Format this event as a safe JavaScript snippet invoking `window.__VMOTION_STUDIO_EVENT__`.
    pub fn to_eval_js(&self) -> Result<String, serde_json::Error> {
        let raw = serde_json::to_string(self)?;
        let safe = raw
            .replace('\u{2028}', "\\u2028")
            .replace('\u{2029}', "\\u2029");
        Ok(format!(
            "if(window.__VMOTION_STUDIO_EVENT__){{window.__VMOTION_STUDIO_EVENT__({safe});}}"
        ))
    }
}
