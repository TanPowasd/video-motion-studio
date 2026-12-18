#![deny(missing_docs)]
//! Layer 1: AI-native multi-track Non-Linear Video Editing engine (`vmotion-nle`).
//!
//! Provides a complete Premiere Pro / DaVinci Resolve-grade multi-track data model (`model`),
//! exact speed-ramp & subtitle timing (`timing`), atomic professional editing primitives (`ops`),
//! deterministic frame & `AudioMixer` evaluation (`eval`), AI-readable video scopes (`scopes`),
//! edit proxy media generation (`proxy`), and bidirectional **FCPXML v1.10** &
//! **OpenTimelineIO (`.otio`)** interchange (`interchange`).

pub mod error;
pub mod eval;
pub mod interchange;
pub mod model;
pub mod ops;
pub mod proxy;
pub mod scopes;
pub mod timing;

/// Workspace version of `vmotion-nle`.
pub const CRATE_VERSION: &str = env!("CARGO_PKG_VERSION");

pub use error::NleError;
pub use eval::{
    CompiledAudioClipSpec, EvaluatedAdjustmentLayer, EvaluatedNleFrame, EvaluatedSubtitleCue,
    EvaluatedTransition, EvaluatedVideoLayer, build_audio_mixer, build_audio_mixer_from_disk,
    compile_audio_clips, evaluate_nle_frame,
};
pub use interchange::{export_fcpxml, export_otio, import_fcpxml, import_otio};
pub use model::{
    AdjustmentClipSpec, AdjustmentTrackSpec, AudioTrackSpec, ClipTransform, ClipTransition,
    CurveKnotsSpec, EvaluatedTransform, MediaKind, MediaPoolItem, NleAudioClip, NleSequenceSpec,
    NleVideoClip, SubtitleAlign, SubtitleCueSpec, SubtitleStyleSpec, SubtitleTrackSpec,
    SubtitleWordSpec, TimelineMarker, VideoTrackSpec, compact_nle_schema_guide,
};
pub use ops::{
    AutoSilenceCutParams, NleEditOp, NleOpReport, apply_auto_silence_cut_with_pcm, apply_nle_op,
    detect_speech_segments,
};
pub use proxy::{
    ProxyReport, default_proxy_path, generate_proxy_video, resolve_existing_playback_media_path,
    resolve_playback_media_path,
};
pub use scopes::{LUMA_HISTOGRAM_BINS, NleFrameScopes, compute_frame_scopes};
pub use timing::{
    AnimValue, SpeedKeyframe, integrate_speed_ramp, shift_speed_ramp, speed_at_ramp,
    split_speed_ramp,
};
