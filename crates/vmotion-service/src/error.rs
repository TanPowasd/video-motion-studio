//! Unified error types for Layer 3 `vmotion-service`.

use thiserror::Error;

/// Convenience result alias for `vmotion-service` operations.
pub type ServiceResult<T> = Result<T, ServiceError>;

/// Unified error type returned by `vmotion-service` operations across CLI, MCP, and Studio.
#[derive(Debug, Error)]
pub enum ServiceError {
    /// Filesystem I/O failure.
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    /// JSON serialization or deserialization failure.
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),

    /// Layer 0 C++20 SIMD/pixel kernel error.
    #[error("native error: {0}")]
    Native(#[from] vmotion_native_cpp::NativeError),

    /// Layer 1 core clock/stream/IR error.
    #[error("core error: {0}")]
    Core(#[from] vmotion_core::CoreError),

    /// Layer 1 audio decode/mix/export error.
    #[error("audio error: {0}")]
    Audio(#[from] vmotion_audio::AudioError),

    /// Layer 1 asset loader error.
    #[error("asset error: {0}")]
    Asset(#[from] vmotion_assets::AssetError),

    /// Layer 1 music engine error.
    #[error("music error: {0}")]
    Music(#[from] vmotion_music::MusicError),

    /// Layer 1 3D modeling/export error.
    #[error("model3d error: {0}")]
    Model3D(#[from] vmotion_model3d::Model3DError),

    /// Layer 1 NLE engine/interchange error.
    #[error("nle error: {0}")]
    Nle(#[from] vmotion_nle::NleError),

    /// Layer 1 GPU rendering error.
    #[error("gpu error: {0}")]
    Gpu(#[from] vmotion_gpu::GpuError),

    /// Layer 1 media encoder/decoder error.
    #[error("media error: {0}")]
    Media(#[from] vmotion_media::MediaError),

    /// Layer 2 declarative project validation/loading error.
    #[error("project error: {0}")]
    Project(#[from] vmotion_project::ProjectError),

    /// Layer 2 embedded `video.tsx` runtime error.
    #[error("runtime error: {0}")]
    Runtime(#[from] vmotion_runtime::RuntimeError),

    /// External AI agent writes are currently paused (`AGENT_ON_HOLD` active).
    #[error("AGENT_ON_HOLD active: external agent writes are paused ({reason})")]
    AgentOnHold {
        /// Human-provided hold reason.
        reason: String,
    },

    /// Privileged feature or out-of-tree read blocked by `TrustPolicy::SafePreview`.
    #[error("untrusted workspace blocked {feature} for '{path}'; trust workspace to enable")]
    UntrustedWorkspace {
        /// Blocked capability name (e.g. `"PythonLayer"`, `"WebLayer"`, `"external_asset_read"`).
        feature: String,
        /// Target file or directory path.
        path: String,
    },

    /// Requested project, node, or inbox item was not found.
    #[error("not found: {0}")]
    NotFound(String),

    /// Invalid caller input or unsupported format/operation.
    #[error("invalid input: {0}")]
    InvalidInput(String),

    /// AST write-back planning or application error.
    #[error("writeback error: {0}")]
    Writeback(String),

    /// File watcher initialization or event error.
    #[error("watcher error: {0}")]
    Watcher(String),

    /// PNG encoding/decoding failure (e.g. Canvas Inbox mask or frame output).
    #[error("png error: {0}")]
    Png(String),
}
