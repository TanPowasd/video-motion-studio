//! Error types, workspace trust policy, and source-location diagnostics for `vmotion-runtime`.

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Execution trust level controlling privileged escape hatches (`<PythonLayer>`, `<WebLayer>`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrustPolicy {
    /// Safe sandbox mode: embedded `oxc` + `QuickJS-NG` only; refuses external Python & WebView2 processes.
    #[default]
    SafePreview,
    /// Explicitly trusted workspace: permits `<PythonLayer>` SHM workers and `<WebLayer>` offscreen WebView2.
    Trusted,
}

impl TrustPolicy {
    /// Returns `true` when privileged escape hatches are allowed.
    #[inline]
    pub const fn is_trusted(self) -> bool {
        matches!(self, Self::Trusted)
    }
}

/// Exact 1-based source file location injected onto every JSX element (`__source`) and diagnostic.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SourceLocation {
    /// Normalized file path (forward-slash relative or absolute path).
    pub file: String,
    /// 1-based line number.
    pub line: u32,
    /// 1-based UTF-16 column number.
    pub col: u32,
}

/// Severity level for compile or runtime diagnostics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiagnosticSeverity {
    /// Fatal error preventing compilation or evaluation.
    Error,
    /// Non-fatal warning surfaced to CLI/MCP/Studio.
    Warning,
}

/// Structured compile/lowering diagnostic carrying exact `file:line:col`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompileDiagnostic {
    /// Source file path.
    pub file: String,
    /// 1-based line number.
    pub line: u32,
    /// 1-based column number.
    pub col: u32,
    /// Human-readable error or warning message.
    pub message: String,
    /// Severity (`error` or `warning`).
    pub severity: DiagnosticSeverity,
}

impl std::fmt::Display for CompileDiagnostic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}:{}: {}", self.file, self.line, self.col, self.message)
    }
}

/// Unified error type returned by `vmotion-runtime`.
#[derive(Debug, Error)]
pub enum RuntimeError {
    /// TSX/TS syntax or transform error with structured `file:line:col` diagnostics.
    #[error("compile error in {file}: {}", format_diagnostics(diagnostics))]
    CompileFailed {
        /// File that failed to compile.
        file: String,
        /// Structured diagnostics with exact 1-based line & column numbers.
        diagnostics: Vec<CompileDiagnostic>,
    },

    /// Module resolution failure via `oxc_resolver`.
    #[error("failed to resolve module '{specifier}' from '{from}': {reason}")]
    ResolveFailed {
        /// Original import specifier string.
        specifier: String,
        /// Importing file or directory.
        from: String,
        /// Underlying resolver message.
        reason: String,
    },

    /// JavaScript exception thrown inside embedded `QuickJS-NG`.
    #[error("JS runtime exception: {message}")]
    JsException {
        /// Exception message.
        message: String,
        /// Optional JS stack trace.
        stack: Option<String>,
    },

    /// Invalid or missing `export const config` metadata in `video.tsx`.
    #[error("invalid video config: {0}")]
    InvalidConfig(String),

    /// Malformed binary `<Canvas>` command buffer.
    #[error("invalid canvas draw stream: {0}")]
    InvalidCanvasStream(String),

    /// Failure lowering evaluated JSX nodes into `FramePlan`.
    #[error("IR compile error: {0}")]
    IrCompile(String),

    /// Privileged escape hatch (`<PythonLayer>` or `<WebLayer>`) invoked under `TrustPolicy::SafePreview`.
    #[error("untrusted workspace sandbox blocks {feature} ('{path}'); enable TrustPolicy::Trusted to execute")]
    UntrustedSandbox {
        /// Feature name (`"PythonLayer"` or `"WebLayer"`).
        feature: &'static str,
        /// Target asset or script path.
        path: String,
    },

    /// Python shared-memory worker error.
    #[error("PythonLayer worker error: {0}")]
    PythonWorker(String),

    /// Offscreen WebView2 / `<WebLayer>` error.
    #[error("WebLayer host error: {0}")]
    WebLayer(String),

    /// Configurable execution timeout exceeded.
    #[error("{operation} exceeded timeout of {timeout_ms}ms")]
    Timeout {
        /// Timed-out operation name.
        operation: String,
        /// Configured timeout budget in milliseconds.
        timeout_ms: u64,
    },

    /// Filesystem or process I/O error.
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    /// JSON serialization or deserialization error.
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),

    /// Underlying `vmotion-core` error.
    #[error("core error: {0}")]
    Core(#[from] vmotion_core::CoreError),

    /// Underlying `vmotion-assets` error.
    #[error("asset error: {0}")]
    Asset(#[from] vmotion_assets::AssetError),
}

fn format_diagnostics(diags: &[CompileDiagnostic]) -> String {
    diags
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("; ")
}
