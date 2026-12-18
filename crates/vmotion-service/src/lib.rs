#![deny(missing_docs)]
//! Layer 3: Unified project session service & Human-AI co-editing engine shared across
//! `vmotion-cli` (CLI + Compact 15-tool MCP) and `vmotion-studio`:
//! - Dual-source project loading (`video.tsx`, `.vmotion.json`, `.vmmusic.json`, `.vm3d.json`,
//!   `.otio`, `.fcpxml`, and directory auto-discovery)
//! - Debounced (`<= 50ms`) `notify` hot-reload preserving the last-good frame on syntax/validation errors
//! - Non-destructive stable-ID overrides (`.vmotion/overrides.json`) + `oxc` AST literal write-back
//!   generating real Unified Diffs while safely skipping dynamic expressions
//! - Windows-safe retry atomic writes, disk-backed shared undo/redo journal (`.vmotion/journal.json`),
//!   and `AGENT_ON_HOLD` lock (`.vmotion/hold.lock`)
//! - User-level Workspace Trust (`%LOCALAPPDATA%\Vmotion\trusted_workspaces.json` / `VMOTION_TRUST_FILE`)
//! - GPU Canvas Inbox (`.vmotion/requests/<id>.json`, `<id>-mask.png`, `<id>-frame.png`)
//! - Visual + audio + scope + bit-exact determinism audit, 3-panel diff heatmaps, unified artifact export,
//!   and host `doctor_report`.

pub mod audit;
pub mod doctor;
pub mod error;
pub mod export;
pub mod facade;
pub mod inbox;
pub mod journal;
pub mod overrides;
pub mod probe;
pub mod session;
mod session_tsx;
pub mod session_watcher;
pub mod trust;
pub mod writeback;
mod writeback_ast;

/// Workspace version of `vmotion-service`.
pub const CRATE_VERSION: &str = env!("CARGO_PKG_VERSION");

pub use audit::{
    AuditAnomaly, AuditSeverity, FrameAuditSample, FrameDiffReport, VisualAuditReport,
    audit_project, diff_frames,
};
pub use doctor::{DoctorReport, FontDoctorReport, doctor_report};
pub use error::{ServiceError, ServiceResult};
pub use export::{ExportRequest, ExportResult, ExportTarget, export_artifact};
pub use facade::UnifiedProjectService;
pub use probe::{MediaProbeReport, ProbedBeatPeak, probe_media_file};
pub use inbox::{
    CanvasInbox, CreateInboxInput, HitNodeInfo, InboxAnswer, InboxMaskKind, InboxQuestion,
    InboxQuestionOption, InboxRequest, InboxStatus, NormPoint, NormRect,
};
pub use journal::{
    AgentHoldLock, AgentHoldState, EditActor, FileSnapshot, JournalEntry, JournalStatus,
    MAX_JOURNAL_ENTRIES, ProjectJournal, UndoRedoResult, atomic_write_bytes, atomic_write_text,
    normalize_slash_path, now_epoch_ms,
};
pub use overrides::{OverrideEntryView, OverridesStore};
pub use session::{
    ActiveProject, DEFAULT_HOT_RELOAD_DEBOUNCE_MS, DEFAULT_WAVEFORM_BUCKETS, NodeSummaryItem,
    ProjectContextSummary, ProjectKind, ProjectSession, ProjectWatcher, ReloadDiagnostic,
    ReloadOutcome, classify_entry_kind, compute_waveform_peaks, discover_project_entry,
};
pub use trust::{
    TRUST_FILE_ENV_VAR, TrustManager, WorkspaceTrustRecord, WorkspaceTrustState,
    check_path_inside_root, default_trust_file_path,
};
pub use writeback::{
    SkippedProp, WritebackApplyReport, WritebackEngine, WritebackItem, WritebackPlan,
    WritebackStatus, generate_unified_diff,
};
