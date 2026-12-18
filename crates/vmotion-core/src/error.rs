//! Typed error definitions for `vmotion-core`.

use thiserror::Error;

/// Errors produced by core model, clock, and binary command stream validation.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum CoreError {
    /// Invalid rational timebase (zero numerator or denominator).
    #[error("invalid rational timebase: {num}/{den}")]
    InvalidRational {
        /// Frame rate numerator.
        num: u32,
        /// Frame rate denominator.
        den: u32,
    },
    /// Invalid frame dimensions.
    #[error("invalid frame dimensions: {width}x{height}")]
    InvalidDimensions {
        /// Width in pixels.
        width: u32,
        /// Height in pixels.
        height: u32,
    },
    /// Invalid BPM value for beat clock.
    #[error("invalid BPM: must be finite and in (0, 1000]")]
    InvalidBpm,
    /// Binary command stream is truncated, misaligned, or contains an unknown opcode.
    #[error("malformed binary draw stream at byte offset {offset}: {reason}")]
    MalformedDrawStream {
        /// Byte offset where decoding failed.
        offset: usize,
        /// Diagnostic description.
        reason: &'static str,
    },
    /// Invalid hex color syntax.
    #[error("invalid hex color string: {0}")]
    InvalidColor(String),
}
