//! Error and structured validation diagnostic types for `vmotion-project`.

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Severity of a project validation diagnostic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DiagnosticSeverity {
    /// Blocks rendering until resolved.
    Error,
    /// Non-fatal advisory diagnostic.
    Warning,
}

/// Structured machine-readable diagnostic emitted during project validation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValidationDiagnostic {
    /// Error or warning severity.
    pub severity: DiagnosticSeverity,
    /// Stable diagnostic code (e.g. `"missing_asset"`, `"invalid_dimensions"`).
    pub code: String,
    /// JSON-like path inside the project (e.g. `"tracks[2].mesh_id"`).
    pub path: String,
    /// Human- and agent-readable remediation message.
    pub message: String,
}

/// Summary report returned by `validate_project`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ValidationReport {
    /// `true` when zero `Error`-level diagnostics exist.
    pub valid: bool,
    /// All collected diagnostics.
    pub diagnostics: Vec<ValidationDiagnostic>,
    /// Computed frame count (`duration_sec * fps`).
    pub total_frames: u64,
    /// Number of enabled timeline tracks/layers.
    pub active_layers: usize,
}

/// Errors produced when loading, saving, validating, or preparing a `.vmotion.json` project.
#[derive(Debug, Error)]
pub enum ProjectError {
    /// Filesystem I/O failure.
    #[error("project I/O error: {0}")]
    Io(#[from] std::io::Error),
    /// JSON parse/serialization failure.
    #[error("project JSON error: {0}")]
    Json(#[from] serde_json::Error),
    /// Core engine validation failure.
    #[error("core error: {0}")]
    Core(#[from] vmotion_core::CoreError),
    /// Asset load failure.
    #[error("asset error: {0}")]
    Asset(#[from] vmotion_assets::AssetError),
    /// Audio load/mix failure.
    #[error("audio error: {0}")]
    Audio(#[from] vmotion_audio::AudioError),
    /// Media decode/probe failure.
    #[error("media error: {0}")]
    Media(#[from] vmotion_media::MediaError),
    /// AI music composition/synthesis failure.
    #[error("music error: {0}")]
    Music(#[from] vmotion_music::MusicError),
    /// AI 3D modeling/rigging failure.
    #[error("model3d error: {0}")]
    Model3D(#[from] vmotion_model3d::Model3DError),
    /// Non-linear editing sequence error.
    #[error("nle error: {0}")]
    Nle(#[from] vmotion_nle::NleError),
    /// Project schema/semantic validation error.
    #[error("project validation failed: {0}")]
    Validation(String),
}
