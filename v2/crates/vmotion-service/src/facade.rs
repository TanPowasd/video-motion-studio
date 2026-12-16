//! High-level stateful [`UnifiedProjectService`] combining lazy GPU initialization,
//! [`TrustManager`], [`ProjectSession`], debounced [`ProjectWatcher`], [`OverridesStore`],
//! [`WritebackEngine`], [`ProjectJournal`] + [`AgentHoldLock`], [`CanvasInbox`],
//! [`audit_project`], [`diff_frames`], [`export_artifact`], [`doctor_report`], and unified media probing.
//!
//! Designed as the single authoritative Layer 3 facade consumed cleanly by BOTH `vmotion-cli`
//! (CLI + Compact 15-tool MCP) and `vmotion-studio` with zero business logic duplication.

use crate::audit::{FrameDiffReport, VisualAuditReport, audit_project, diff_frames};
use crate::doctor::{DoctorReport, doctor_report};
use crate::error::{ServiceError, ServiceResult};
use crate::export::{ExportRequest, ExportResult, export_artifact};
use crate::inbox::{
    CanvasInbox, CreateInboxInput, InboxAnswer, InboxQuestion, InboxRequest, InboxStatus,
};
use crate::journal::{
    AgentHoldLock, AgentHoldState, EditActor, JournalStatus, ProjectJournal, UndoRedoResult,
    normalize_slash_path,
};
pub use crate::probe::{MediaProbeReport, ProbedBeatPeak, probe_media_file};
use crate::session::{
    DEFAULT_HOT_RELOAD_DEBOUNCE_MS, ProjectContextSummary, ProjectSession, ProjectWatcher,
    ReloadOutcome,
};
use crate::trust::{TrustManager, WorkspaceTrustState};
use crate::writeback::{WritebackApplyReport, WritebackEngine, WritebackPlan};
use serde_json::Value as JsonValue;
use std::collections::HashMap;
use std::path::Path;
use vmotion_core::{FrameClock, FramePlan, FrameProfile, RenderedFrame};
use vmotion_gpu::{GpuPreference, GpuRenderer};
use vmotion_project::{
    ProjectPatch, ValidationReport, apply_patches, load_project, validate_project,
};
use vmotion_runtime::{EvaluatedNodeMeta, SourceLocation};

/// Stateful unified Layer 3 service shared by CLI, Compact MCP, and Studio.
pub struct UnifiedProjectService {
    gpu_preference: GpuPreference,
    renderer: Option<GpuRenderer>,
    trust_manager: TrustManager,
    session: Option<ProjectSession>,
    watcher: Option<ProjectWatcher>,
}

impl Default for UnifiedProjectService {
    fn default() -> Self {
        Self::new()
    }
}

impl UnifiedProjectService {
    /// Construct a new `UnifiedProjectService` with lazy GPU initialization and default user [`TrustManager`].
    pub fn new() -> Self {
        Self {
            gpu_preference: GpuPreference::HighPerformance,
            renderer: None,
            trust_manager: TrustManager::new(),
            session: None,
            watcher: None,
        }
    }

    /// Construct a `UnifiedProjectService` with an explicit [`TrustManager`] and [`GpuPreference`].
    pub fn with_config(trust_manager: TrustManager, gpu_preference: GpuPreference) -> Self {
        Self {
            gpu_preference,
            renderer: None,
            trust_manager,
            session: None,
            watcher: None,
        }
    }

    /// Lazily initialize and borrow the shared [`GpuRenderer`].
    pub fn renderer(&mut self) -> ServiceResult<&mut GpuRenderer> {
        if self.renderer.is_none() {
            let gpu = GpuRenderer::new(self.gpu_preference)?;
            self.renderer = Some(gpu);
        }
        self.renderer
            .as_mut()
            .ok_or_else(|| ServiceError::InvalidInput("GPU renderer unavailable".into()))
    }

    /// Borrow the active [`TrustManager`].
    #[inline]
    pub fn trust_manager(&self) -> &TrustManager {
        &self.trust_manager
    }

    /// Borrow the currently open [`ProjectSession`], if any.
    #[inline]
    pub fn session(&self) -> Option<&ProjectSession> {
        self.session.as_ref()
    }

    /// Mutably borrow the currently open [`ProjectSession`], if any.
    #[inline]
    pub fn session_mut(&mut self) -> Option<&mut ProjectSession> {
        self.session.as_mut()
    }

    /// Open any Vmotion v2 project entrypoint (`.tsx`, `.vmotion.json`, `.vmmusic.json`, `.vm3d.json`,
    /// `.otio`, `.fcpxml`, or directory) without starting a file watcher.
    pub fn open(
        &mut self,
        path: impl AsRef<Path>,
        override_size: Option<(u32, u32)>,
    ) -> ServiceResult<&mut ProjectSession> {
        self.watcher = None;
        let session = ProjectSession::open(path, self.trust_manager.clone(), override_size)?;
        self.session = Some(session);
        self.require_session_mut()
    }

    /// Open a project entrypoint and start a debounced (`<= 50ms`) `notify` [`ProjectWatcher`].
    pub fn open_with_watch(
        &mut self,
        path: impl AsRef<Path>,
        override_size: Option<(u32, u32)>,
        debounce_ms: Option<u64>,
    ) -> ServiceResult<&mut ProjectSession> {
        let session = ProjectSession::open(path, self.trust_manager.clone(), override_size)?;
        let watcher = ProjectWatcher::start(
            session.project_dir(),
            debounce_ms.unwrap_or(DEFAULT_HOT_RELOAD_DEBOUNCE_MS),
        )?;
        self.session = Some(session);
        self.watcher = Some(watcher);
        self.require_session_mut()
    }

    /// Non-blocking hot-reload poll (suitable for Studio's event loop).
    pub fn poll_hot_reload(&mut self) -> Option<ReloadOutcome> {
        let (Some(watcher), Some(session)) = (self.watcher.as_mut(), self.session.as_mut()) else {
            return None;
        };
        watcher.poll_reload(session)
    }

    /// Return a compact [`ProjectContextSummary`] for the currently open project.
    pub fn context_summary(&mut self) -> ServiceResult<ProjectContextSummary> {
        self.require_session_mut()?.summary()
    }

    /// Evaluate a single frame on the active project without invoking GPU readback.
    pub fn eval_frame(
        &mut self,
        clock: FrameClock,
    ) -> ServiceResult<(FramePlan, Vec<EvaluatedNodeMeta>)> {
        self.require_session_mut()?.eval_frame(clock)
    }

    /// Evaluate and render a single frame to sRGB `RGBA8` on the shared [`GpuRenderer`].
    pub fn render_frame(&mut self, frame_idx: u64) -> ServiceResult<RenderedFrame> {
        if self.renderer.is_none() {
            let gpu = GpuRenderer::new(self.gpu_preference)?;
            self.renderer = Some(gpu);
        }
        let session = self
            .session
            .as_mut()
            .ok_or_else(|| ServiceError::NotFound("no project is currently open".into()))?;
        let gpu = self
            .renderer
            .as_mut()
            .ok_or_else(|| ServiceError::InvalidInput("GPU renderer unavailable".into()))?;

        let base_clock = session.active().base_clock()?;
        let clamped = frame_idx.min(session.active().total_frames().saturating_sub(1));
        let clock = base_clock.at_frame(clamped);
        let audio = *session.active().audio_timeline().frame_at(clamped);
        let (plan, _) = session.eval_frame(clock)?;
        Ok(gpu.render_frame(clock, &audio, &plan)?)
    }

    /// Render and return the GPU [`FrameProfile`] telemetry for `frame_idx` (`perf_profile` MCP/Studio).
    pub fn profile_frame(&mut self, frame_idx: u64) -> ServiceResult<FrameProfile> {
        Ok(self.render_frame(frame_idx)?.profile)
    }

    /// Set a single stable-ID non-destructive override, persisting via [`ProjectJournal`] (respects `AGENT_ON_HOLD`).
    pub fn set_override(
        &mut self,
        actor: EditActor,
        node_id: impl Into<String>,
        prop: impl Into<String>,
        value: JsonValue,
    ) -> ServiceResult<()> {
        let node_id = node_id.into();
        let prop = prop.into();
        let session = self.require_session_mut()?;
        let journal = ProjectJournal::new(session.project_dir());
        let mut next = session.overrides().clone();
        next.set(node_id.clone(), prop.clone(), value);
        next.save_with_journal(&journal, actor, format!("Override {node_id}.{prop}"))?;
        *session.overrides_mut() = next;
        session.sync_overrides()
    }

    /// Clear a property override (or all overrides for `node_id` when `prop` is `None`), persisting via [`ProjectJournal`].
    pub fn clear_override(
        &mut self,
        actor: EditActor,
        node_id: &str,
        prop: Option<&str>,
    ) -> ServiceResult<bool> {
        let session = self.require_session_mut()?;
        let journal = ProjectJournal::new(session.project_dir());
        let mut next = session.overrides().clone();
        let changed = match prop {
            Some(p) => next.clear_prop(node_id, p),
            None => next.clear_node(node_id),
        };
        if changed {
            let label = match prop {
                Some(p) => format!("Clear override {node_id}.{p}"),
                None => format!("Clear overrides on {node_id}"),
            };
            next.save_with_journal(&journal, actor, label)?;
            *session.overrides_mut() = next;
            session.sync_overrides()?;
        }
        Ok(changed)
    }

    /// Plan `oxc` AST literal write-back for the currently open project without touching disk.
    pub fn plan_writeback(&mut self) -> ServiceResult<WritebackPlan> {
        let session = self.require_session_mut()?;
        let node_sources = collect_session_node_sources(session);
        let entry = session.entry_path().to_path_buf();
        WritebackEngine::plan_writeback_with_sources(&entry, session.overrides(), &node_sources)
    }

    /// Apply planned literal write-backs atomically via [`ProjectJournal`], keeping skipped dynamic overrides intact.
    pub fn apply_writeback(
        &mut self,
        actor: EditActor,
        filter_item_ids: Option<&[String]>,
    ) -> ServiceResult<WritebackApplyReport> {
        let session = self.require_session_mut()?;
        let node_sources = collect_session_node_sources(session);
        let entry = session.entry_path().to_path_buf();
        let journal = ProjectJournal::new(session.project_dir());
        let mut overrides = session.overrides().clone();
        let report = WritebackEngine::apply_writeback_with_options(
            &entry,
            &mut overrides,
            &journal,
            actor,
            filter_item_ids,
            &node_sources,
        )?;
        *session.overrides_mut() = overrides;
        let _ = session.reload_candidate();
        Ok(report)
    }

    /// Atomically apply [`ProjectPatch`] mutations to a `.vmotion.json` file with candidate validation,
    /// `AGENT_ON_HOLD` enforcement, and disk-backed [`ProjectJournal`] undo.
    pub fn apply_project_patches(
        &mut self,
        project_path: impl AsRef<Path>,
        actor: EditActor,
        label: impl Into<String>,
        patches: &[ProjectPatch],
    ) -> ServiceResult<ValidationReport> {
        let project_path = project_path.as_ref();
        let project_dir = project_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let journal = ProjectJournal::new(project_dir);
        journal.hold_lock().ensure_writable(actor)?;

        let current = load_project(project_path)?;
        let (next, report) = apply_patches(&current, patches, project_dir)?;
        let pretty = serde_json::to_string_pretty(&next)?;
        let _ = journal.record_write(actor, label, project_path, &pretty)?;

        // Refresh open session if it points at the modified file
        if let Some(sess) = self.session.as_mut()
            && paths_refer_same(sess.entry_path(), project_path)
        {
            let _ = sess.reload_candidate();
        }
        Ok(report)
    }

    /// Enable or disable `AGENT_ON_HOLD` for `project_dir` (or active session directory).
    pub fn set_agent_hold(
        &self,
        project_dir: impl AsRef<Path>,
        held: bool,
        reason: impl Into<String>,
    ) -> ServiceResult<AgentHoldState> {
        AgentHoldLock::new(project_dir).set_hold(held, reason)
    }

    /// Check whether `AGENT_ON_HOLD` is active for `project_dir`.
    pub fn is_agent_on_hold(&self, project_dir: impl AsRef<Path>) -> bool {
        AgentHoldLock::new(project_dir).is_on_hold()
    }

    /// Return current shared undo/redo and hold status for `project_dir`.
    pub fn journal_status(&self, project_dir: impl AsRef<Path>) -> ServiceResult<JournalStatus> {
        ProjectJournal::new(project_dir).status()
    }

    /// Undo the latest disk-backed journal entry for `project_dir` and reload the active session if open.
    pub fn undo(
        &mut self,
        project_dir: impl AsRef<Path>,
        actor: EditActor,
    ) -> ServiceResult<UndoRedoResult> {
        let project_dir = project_dir.as_ref();
        let res = ProjectJournal::new(project_dir).undo(actor)?;
        if let Some(sess) = self.session.as_mut()
            && paths_refer_same(sess.project_dir(), project_dir)
        {
            let _ = sess.reload_candidate();
        }
        Ok(res)
    }

    /// Redo the latest undone journal entry for `project_dir` and reload the active session if open.
    pub fn redo(
        &mut self,
        project_dir: impl AsRef<Path>,
        actor: EditActor,
    ) -> ServiceResult<UndoRedoResult> {
        let project_dir = project_dir.as_ref();
        let res = ProjectJournal::new(project_dir).redo(actor)?;
        if let Some(sess) = self.session.as_mut()
            && paths_refer_same(sess.project_dir(), project_dir)
        {
            let _ = sess.reload_candidate();
        }
        Ok(res)
    }

    /// Mark `dir` as trusted in the user-level Workspace Trust store.
    pub fn trust_workspace(&mut self, dir: impl AsRef<Path>) -> ServiceResult<WorkspaceTrustState> {
        let st = self.trust_manager.trust_workspace(dir.as_ref())?;
        if let Some(sess) = self.session.as_mut()
            && paths_refer_same(sess.project_dir(), dir.as_ref())
        {
            let _ = sess.reload_candidate();
        }
        Ok(st)
    }

    /// Update fine-grained workspace trust settings for `dir`.
    pub fn set_workspace_trust(
        &mut self,
        dir: impl AsRef<Path>,
        trusted: bool,
        allow_python_layer: bool,
        allow_web_layer: bool,
        reason: Option<String>,
    ) -> ServiceResult<WorkspaceTrustState> {
        let st = self.trust_manager.set_workspace_trust(
            dir.as_ref(),
            trusted,
            allow_python_layer,
            allow_web_layer,
            reason,
        )?;
        if let Some(sess) = self.session.as_mut()
            && paths_refer_same(sess.project_dir(), dir.as_ref())
        {
            let _ = sess.reload_candidate();
        }
        Ok(st)
    }

    /// Revoke workspace trust for `dir`.
    pub fn revoke_workspace(&mut self, dir: impl AsRef<Path>) -> ServiceResult<()> {
        self.trust_manager.revoke_workspace(dir.as_ref())?;
        if let Some(sess) = self.session.as_mut()
            && paths_refer_same(sess.project_dir(), dir.as_ref())
        {
            let _ = sess.reload_candidate();
        }
        Ok(())
    }

    /// Query current [`WorkspaceTrustState`] for `dir`.
    pub fn trust_state(&self, dir: impl AsRef<Path>) -> WorkspaceTrustState {
        self.trust_manager.trust_state_for(dir)
    }

    /// Create a GPU Canvas Inbox request in `project_dir`.
    pub fn inbox_create(
        &self,
        project_dir: impl AsRef<Path>,
        input: CreateInboxInput,
    ) -> ServiceResult<InboxRequest> {
        CanvasInbox::create_request(project_dir, input)
    }

    /// List Canvas Inbox requests in `project_dir`, optionally filtered by status.
    pub fn inbox_list(
        &self,
        project_dir: impl AsRef<Path>,
        status: Option<InboxStatus>,
    ) -> ServiceResult<Vec<InboxRequest>> {
        CanvasInbox::list_requests(project_dir, status)
    }

    /// Fetch a single Canvas Inbox request by `id`.
    pub fn inbox_get(
        &self,
        project_dir: impl AsRef<Path>,
        id: &str,
    ) -> ServiceResult<InboxRequest> {
        CanvasInbox::get_request(project_dir, id)
    }

    /// Claim an open Canvas Inbox request.
    pub fn inbox_claim(
        &self,
        project_dir: impl AsRef<Path>,
        id: &str,
    ) -> ServiceResult<InboxRequest> {
        CanvasInbox::claim_request(project_dir, id)
    }

    /// Post clarifying questions on an inbox request.
    pub fn inbox_ask(
        &self,
        project_dir: impl AsRef<Path>,
        id: &str,
        questions: Vec<InboxQuestion>,
    ) -> ServiceResult<InboxRequest> {
        CanvasInbox::ask_questions(project_dir, id, questions)
    }

    /// Answer clarifying questions on an inbox request.
    pub fn inbox_answer(
        &self,
        project_dir: impl AsRef<Path>,
        id: &str,
        answers: Vec<InboxAnswer>,
    ) -> ServiceResult<InboxRequest> {
        CanvasInbox::answer_questions(project_dir, id, answers)
    }

    /// Complete a Canvas Inbox request with a final summary.
    pub fn inbox_complete(
        &self,
        project_dir: impl AsRef<Path>,
        id: &str,
        summary: impl Into<String>,
    ) -> ServiceResult<InboxRequest> {
        CanvasInbox::complete_request(project_dir, id, summary)
    }

    /// Run visual + audio + scope + midpoint determinism audit on the open project.
    pub fn audit(&mut self, sample_count: usize) -> ServiceResult<VisualAuditReport> {
        if self.renderer.is_none() {
            let gpu = GpuRenderer::new(self.gpu_preference)?;
            self.renderer = Some(gpu);
        }
        let session = self
            .session
            .as_mut()
            .ok_or_else(|| ServiceError::NotFound("no project is currently open".into()))?;
        let gpu = self
            .renderer
            .as_mut()
            .ok_or_else(|| ServiceError::InvalidInput("GPU renderer unavailable".into()))?;
        audit_project(session, gpu, sample_count)
    }

    /// Compare two project paths at `time_sec`, producing a 3-panel side-by-side diff PNG + metrics.
    pub fn diff_project_paths(
        &mut self,
        path_a: impl AsRef<Path>,
        path_b: impl AsRef<Path>,
        time_sec: f64,
        out_png: impl AsRef<Path>,
        override_size: Option<(u32, u32)>,
    ) -> ServiceResult<FrameDiffReport> {
        let mut sess_a =
            ProjectSession::open(path_a, self.trust_manager.clone(), override_size)?;
        let mut sess_b =
            ProjectSession::open(path_b, self.trust_manager.clone(), override_size)?;
        let gpu = self.renderer()?;
        diff_frames(&mut sess_a, &mut sess_b, time_sec, out_png, gpu)
    }

    /// Export any supported artifact (`mp4`, `glb`, `blender_py`, `midi`, `stems`, `wav`, `fcpxml`,
    /// `otio`, `snapshot`, `contact_sheet`) from the open project.
    pub fn export(&mut self, request: ExportRequest) -> ServiceResult<ExportResult> {
        let needs_gpu = matches!(
            request.target,
            crate::export::ExportTarget::Mp4 { .. }
                | crate::export::ExportTarget::Snapshot { .. }
                | crate::export::ExportTarget::ContactSheet { .. }
        );
        if needs_gpu && self.renderer.is_none() {
            let gpu = GpuRenderer::new(self.gpu_preference)?;
            self.renderer = Some(gpu);
        }
        let session = self
            .session
            .as_mut()
            .ok_or_else(|| ServiceError::NotFound("no project is currently open".into()))?;
        export_artifact(session, self.renderer.as_mut(), request)
    }

    /// Validate any Vmotion project file (`.vmotion.json` returns full [`ValidationReport`];
    /// `.tsx` / domain projects run full session compilation & validation).
    pub fn validate_path(&self, path: impl AsRef<Path>) -> ServiceResult<ValidationReport> {
        let entry = crate::session::discover_project_entry(path.as_ref())?;
        let kind = crate::session::classify_entry_kind(&entry);
        if kind == crate::session::ProjectKind::VmotionJson {
            let spec = load_project(&entry)?;
            let dir = entry.parent().unwrap_or_else(|| Path::new("."));
            return Ok(validate_project(&spec, dir));
        }
        // Compile/prepare full candidate for TSX / standalone Music / Model3D / NLE
        let sess = ProjectSession::open(&entry, self.trust_manager.clone(), Some((320, 180)))?;
        let active = sess.active();
        Ok(ValidationReport {
            valid: true,
            total_frames: active.total_frames(),
            active_layers: 1,
            diagnostics: Vec::new(),
        })
    }

    /// Probe host GPU/DXR, FFmpeg/encoders, bundled fonts, Python, and WebView2.
    pub fn doctor(&self) -> DoctorReport {
        doctor_report()
    }

    /// Probe media or creative asset files (video, audio, image, glTF/GLB, MIDI, SF2, Music, Model3D, NLE).
    pub fn probe_media(
        &self,
        media_path: impl AsRef<Path>,
        detect_cuts: bool,
        detect_beats: bool,
    ) -> ServiceResult<MediaProbeReport> {
        probe_media_file(media_path, detect_cuts, detect_beats)
    }

    fn require_session_mut(&mut self) -> ServiceResult<&mut ProjectSession> {
        self.session
            .as_mut()
            .ok_or_else(|| ServiceError::NotFound("no project is currently open".into()))
    }
}

fn collect_session_node_sources(session: &ProjectSession) -> HashMap<String, SourceLocation> {
    let mut map = HashMap::new();
    if let Ok(clock0) = session.active().base_clock()
        && let Ok(nodes) = session.active().inspect_nodes(clock0)
    {
        for node in nodes {
            if let Some(src) = node.source {
                map.insert(node.id, src);
            }
        }
    }
    map
}

fn paths_refer_same(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    if let (Ok(ca), Ok(cb)) = (a.canonicalize(), b.canonicalize()) {
        return ca == cb;
    }
    normalize_slash_path(a).eq_ignore_ascii_case(&normalize_slash_path(b))
}
