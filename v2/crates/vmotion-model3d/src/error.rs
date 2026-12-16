//! Error types for `vmotion-model3d`.

use thiserror::Error;

/// Unified fallible error type returned across modeling, SDF sculpting, rigging, and GLB export.
#[derive(Debug, Error)]
pub enum Model3DError {
    /// Declarative `Model3DSpec` validation failure.
    #[error("invalid Model3DSpec: {0}")]
    InvalidSpec(String),
    /// Referenced material ID does not exist in `Model3DSpec::materials`.
    #[error("unknown material '{0}'")]
    UnknownMaterial(String),
    /// Referenced node/part ID does not exist in `Model3DSpec::nodes`.
    #[error("unknown node '{0}'")]
    UnknownNode(String),
    /// Referenced bone ID does not exist in `SkeletonSpec::bones`.
    #[error("unknown bone '{0}'")]
    UnknownBone(String),
    /// Skeleton hierarchy contains a cycle or invalid parent reference.
    #[error("invalid skeleton hierarchy: {0}")]
    InvalidSkeleton(String),
    /// Parametric geometry generation failed due to degenerate/empty input.
    #[error("parametric modeling error: {0}")]
    Parametric(String),
    /// SDF evaluation or Surface Nets extraction produced no valid geometry.
    #[error("SDF sculpt error: {0}")]
    SdfSculpt(String),
    /// Rigging, skinning, or animation evaluation failure.
    #[error("rig/animation error: {0}")]
    RigAnim(String),
    /// glTF 2.0 binary (`.glb`) serialization or PNG encoding failure.
    #[error("GLB export error: {0}")]
    GlbExport(String),
    /// Filesystem I/O failure.
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    /// JSON serialization/deserialization error.
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
}

/// Convenient crate-wide result alias.
pub type Model3DResult<T> = Result<T, Model3DError>;
