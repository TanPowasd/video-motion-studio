//! Typed asset loading, typography, and layout errors.

use thiserror::Error;

/// Errors produced by `vmotion-assets`.
#[derive(Debug, Error)]
pub enum AssetError {
    /// Underlying filesystem I/O failure.
    #[error("asset I/O error: {0}")]
    Io(#[from] std::io::Error),
    /// glTF 2.0 / `.glb` parse or validation failure.
    #[error("glTF asset error: {0}")]
    Gltf(String),
    /// Image or Radiance `.hdr` decode failure.
    #[error("image/HDRI decode error: {0}")]
    Image(String),
    /// Font loading or text shaping error.
    #[error("typography error: {0}")]
    Text(String),
    /// `taffy` layout solver error.
    #[error("layout solver error: {0}")]
    Layout(String),
}
