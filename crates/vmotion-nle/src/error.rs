//! Error types for the `vmotion-nle` multi-track Non-Linear Video Editor engine.

use thiserror::Error;

/// Unified error type returned by `vmotion-nle` operations, evaluators, proxy generation,
/// and FCPXML / OpenTimelineIO interchange.
#[derive(Debug, Error)]
pub enum NleError {
    /// Referenced track ID does not exist in the sequence.
    #[error("track not found: '{0}'")]
    TrackNotFound(String),

    /// Referenced clip ID does not exist on the target track or sequence.
    #[error("clip not found: '{0}'")]
    ClipNotFound(String),

    /// Referenced media pool ID does not exist.
    #[error("media pool item not found: '{0}'")]
    MediaNotFound(String),

    /// Referenced compound clip ID does not exist.
    #[error("compound clip not found: '{0}'")]
    CompoundClipNotFound(String),

    /// Target track is locked and cannot be mutated.
    #[error("track '{0}' is locked")]
    TrackLocked(String),

    /// Recursive / circular compound clip reference detected.
    #[error("circular compound clip reference detected involving '{0}'")]
    CircularCompoundClip(String),

    /// Invalid timestamp or time range supplied to an edit or query.
    #[error("invalid time {time:.4}s: {reason}")]
    InvalidTime {
        /// Offending time value in seconds.
        time: f64,
        /// Human-readable reason.
        reason: String,
    },

    /// Edit operation violates timeline or source-media invariants.
    #[error("invalid edit operation: {0}")]
    InvalidEdit(String),

    /// Underlying audio decode or processing error.
    #[error("audio error: {0}")]
    Audio(#[from] vmotion_audio::AudioError),

    /// Underlying media probe or FFmpeg process error.
    #[error("media error: {0}")]
    Media(#[from] vmotion_media::MediaError),

    /// Filesystem I/O error.
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    /// JSON serialization or deserialization error.
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),

    /// XML parsing or writing error during FCPXML interchange.
    #[error("XML error: {0}")]
    Xml(String),

    /// Structural or semantic FCPXML / OTIO interchange error.
    #[error("interchange error: {0}")]
    Interchange(String),
}
