//! Typed GPU engine errors.

use thiserror::Error;
use vmotion_core::CoreError;
use vmotion_native_cpp::NativeError;

/// Errors returned by `vmotion-gpu`.
#[derive(Debug, Error)]
pub enum GpuError {
    /// No suitable GPU adapter was found.
    #[error("no suitable GPU adapter found: {0}")]
    NoAdapter(String),
    /// Device creation failed.
    #[error("failed to create GPU device: {0}")]
    DeviceRequest(String),
    /// Custom WGSL shader failed compilation or pipeline validation.
    #[error("WGSL shader error in `{pass}`: {message}")]
    ShaderCompile {
        /// Pass or shader identifier.
        pass: String,
        /// Compiler / validation error message.
        message: String,
    },
    /// Render graph topology or resource validation error.
    #[error("render graph validation error: {0}")]
    GraphValidation(String),
    /// Frame requested hardware ray tracing on an adapter without `EXPERIMENTAL_RAY_QUERY`.
    #[error("hardware ray tracing is not supported on adapter `{adapter}` ({backend}): {reason}")]
    RayTracingUnsupported {
        /// Active adapter name.
        adapter: String,
        /// Active graphics backend.
        backend: String,
        /// Diagnostic detail.
        reason: String,
    },
    /// GPU readback or device polling failure.
    #[error("GPU readback failed: {0}")]
    Readback(String),
    /// Core stream or model validation error.
    #[error(transparent)]
    Core(#[from] CoreError),
    /// Native C++20 tessellation / pixel kernel error.
    #[error(transparent)]
    Native(#[from] NativeError),
}
