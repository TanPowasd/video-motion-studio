//! Error types for the `vmotion-music` AI-native DAW engine.

use thiserror::Error;

/// Errors returned during music parsing, synthesis, mixing, rendering, or MIDI I/O.
#[derive(Debug, Error)]
pub enum MusicError {
    /// Underlying filesystem I/O error.
    #[error("music I/O error: {0}")]
    Io(#[from] std::io::Error),
    /// JSON serialization or deserialization error.
    #[error("music JSON error: {0}")]
    Json(#[from] serde_json::Error),
    /// Error propagated from `vmotion-audio`.
    #[error("audio subsystem error: {0}")]
    Audio(#[from] vmotion_audio::AudioError),
    /// Invalid or inconsistent song specification.
    #[error("invalid music song spec: {0}")]
    InvalidSpec(String),
    /// Reference to an undeclared instrument channel.
    #[error("unknown music channel '{0}'")]
    UnknownChannel(String),
    /// Reference to an undeclared pattern ID.
    #[error("unknown music pattern '{0}'")]
    UnknownPattern(String),
    /// Reference to an undeclared mixer bus.
    #[error("unknown mixer bus '{0}'")]
    UnknownBus(String),
    /// Unparseable chord symbol.
    #[error("invalid chord symbol '{0}'")]
    InvalidChord(String),
    /// Unparseable pitch name or out-of-range MIDI pitch.
    #[error("invalid pitch '{0}'")]
    InvalidPitch(String),
    /// SoundFont `.sf2` file missing or invalid.
    #[error("failed to load SoundFont '{path}': {reason}")]
    SoundFontLoad {
        /// Path that failed to load.
        path: String,
        /// Underlying failure details.
        reason: String,
    },
    /// `.wav` sampler asset missing or invalid.
    #[error("failed to load sampler asset '{path}': {reason}")]
    SamplerLoad {
        /// Path that failed to load.
        path: String,
        /// Underlying failure details.
        reason: String,
    },
    /// Standard MIDI File (`.mid`) encoding or decoding failure.
    #[error("MIDI error: {0}")]
    Midi(String),
}
