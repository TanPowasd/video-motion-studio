//! Typed media encoding and image output errors.

use thiserror::Error;
use vmotion_native_cpp::NativeError;

/// Errors returned by `vmotion-media`.
#[derive(Debug, Error)]
pub enum MediaError {
    /// Filesystem or pipe I/O error.
    #[error("media I/O error: {0}")]
    Io(#[from] std::io::Error),
    /// PNG encoding error.
    #[error("PNG encoding error: {0}")]
    Png(String),
    /// Native C++20 AVX2 color conversion error.
    #[error(transparent)]
    Native(#[from] NativeError),
    /// Encoder process failed or exited non-zero.
    #[error("video encoder error: {0}")]
    Encoder(String),
    /// Invalid export parameter.
    #[error("invalid media parameter: {0}")]
    InvalidParam(String),
}
