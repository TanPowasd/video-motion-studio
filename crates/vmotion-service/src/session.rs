//! Unified dual-source project session (`video.tsx`, `.vmotion.json`, `.vmmusic.json`,
//! `.vm3d.json`, `.otio`, `.fcpxml`, or auto-discovered directory) and `< 50ms` debounced
//! `notify` hot-reload preserving the last-good [`ActiveProject`] on syntax or validation errors.

pub use crate::session_watcher::{
    ProjectWatcher, classify_entry_kind, compute_waveform_peaks, discover_project_entry,
};

use crate::error::ServiceResult;
use crate::journal::{AgentHoldLock, ProjectJournal, normalize_slash_path};
use crate::overrides::OverridesStore;
use crate::session_tsx::TsxLoadedProject;
use crate::session_watcher::{
    extract_reload_diagnostic, synthesize_json_node_meta, wrap_standalone_model3d,
    wrap_standalone_music, wrap_standalone_nle,
};
use crate::trust::TrustManager;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Instant;
use vmotion_audio::{AudioTimeline, AudioTrack, BeatPeak, MixLoudnessReport};
use vmotion_core::{FrameClock, FramePlan, Rational};
use vmotion_model3d::Model3DSpec;
use vmotion_music::MusicSongSpec;
use vmotion_nle::NleSequenceSpec;
use vmotion_project::{
    LayerKindSpec, PreparedProject, ProjectSpec, load_model3d_file, load_music_song_file,
    load_nle_sequence_file, load_project,
};
use vmotion_runtime::{EvaluatedNodeMeta, TrustPolicy};

/// Default debounce window for hot-reload watcher (strictly `<= 50ms`).
pub const DEFAULT_HOT_RELOAD_DEBOUNCE_MS: u64 = 30;

/// Default number of downsampled waveform peak buckets exposed for Studio timeline display.
pub const DEFAULT_WAVEFORM_BUCKETS: usize = 512;

/// Authoring source kind of an opened Vmotion v2 project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProjectKind {
    /// Code-first TypeScript/TSX project (`video.tsx` / `*.tsx`).
    Tsx,
    /// Declarative unified `.vmotion.json` project.
    VmotionJson,
    /// Standalone `.vmmusic.json` or `.mid` music composition auto-wrapped for preview.
    Music,
    /// Standalone `.vm3d.json` parametric/SDF rigged 3D model auto-wrapped for preview.
    Model3d,
    /// Standalone `.otio` or `.fcpxml` NLE sequence auto-wrapped for preview.
    Nle,
}

impl ProjectKind {
    /// Canonical lowercase string matching Studio UI `ProjectMeta.kind`.
    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Tsx => "tsx",
            Self::VmotionJson => "vmotion-json",
            Self::Music => "music",
            Self::Model3d => "model3d",
            Self::Nle => "nle",
        }
    }
}

/// Structured hot-reload compile/validation error preserved alongside the last-good frame.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReloadDiagnostic {
    /// Source file where the error occurred.
    pub file: String,
    /// 1-based line number.
    pub line: u32,
    /// 1-based column number.
    pub col: u32,
    /// Human-readable error message.
    pub message: String,
    /// Optional single-line source snippet around `line`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snippet: Option<String>,
}

/// Outcome returned by [`ProjectSession::reload_candidate`] and [`ProjectWatcher::poll_reload`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum ReloadOutcome {
    /// Candidate compiled & validated cleanly and replaced the active project live.
    Reloaded {
        /// Elapsed candidate reload duration in milliseconds.
        elapsed_ms: u64,
    },
    /// Candidate failed compilation or validation; the previous healthy [`ActiveProject`] remains live.
    PreservedLastGood {
        /// Structured diagnostic with exact `file:line:col` for Studio banner & MCP.
        diagnostic: ReloadDiagnostic,
    },
}

/// Compact per-node preview entry included inside [`ProjectContextSummary`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NodeSummaryItem {
    /// Stable node/layer ID.
    pub id: String,
    /// Component or layer tag (`"Text"`, `"Shape2D"`, `"Model3D"`, etc.).
    pub tag: String,
    /// Screen-space bounding box `[x, y, w, h]`.
    pub bbox: [f32; 4],
    /// Optional `file:line` source reference.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_ref: Option<String>,
}

/// Compact JSON summary returned for MCP `project_context` and Studio state hydration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectContextSummary {
    /// Project display title.
    pub title: String,
    /// Entrypoint kind (`tsx`, `vmotion-json`, `music`, `model3d`, `nle`).
    pub kind: ProjectKind,
    /// Normalized project root directory.
    pub project_dir: String,
    /// Normalized entry file path.
    pub entry_file: String,
    /// Canvas width in pixels.
    pub width: u32,
    /// Canvas height in pixels.
    pub height: u32,
    /// Rational FPS floating value.
    pub fps: f64,
    /// Total duration in seconds.
    pub duration_sec: f64,
    /// Total frame count.
    pub total_frames: u64,
    /// Musical BPM.
    pub bpm: f64,
    /// Mastered integrated loudness (LUFS).
    pub audio_post_lufs: f32,
    /// Mastered true peak linear amplitude.
    pub audio_true_peak: f32,
    /// Number of detected beat peaks.
    pub beat_peak_count: usize,
    /// Number of active non-destructive overrides.
    pub override_count: usize,
    /// Active trust policy (`safe_preview` or `trusted`).
    pub trust_policy: TrustPolicy,
    /// Whether `AGENT_ON_HOLD` is currently enabled.
    pub agent_on_hold: bool,
    /// Whether an undo step is currently available in `.vmotion/journal.json`.
    pub can_undo: bool,
    /// Whether a redo step is currently available in `.vmotion/journal.json`.
    pub can_redo: bool,
    /// Whether this project carries a `MusicSongSpec`.
    pub has_music: bool,
    /// Whether this project carries a `Model3DSpec`.
    pub has_model3d: bool,
    /// Whether this project carries an `NleSequenceSpec`.
    pub has_nle: bool,
    /// Compact frame-0 node preview (capped at 48 items for tight MCP context budgets).
    pub nodes: Vec<NodeSummaryItem>,
    /// Active hot-reload error if the last candidate reload failed (last-good frame stays live).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reload_error: Option<ReloadDiagnostic>,
}

struct JsonLoadedProject {
    kind: ProjectKind,
    entry_path: PathBuf,
    project_dir: PathBuf,
    override_size: Option<(u32, u32)>,
    base_spec: ProjectSpec,
    prepared: PreparedProject,
}

enum LoadedBackend {
    Tsx(Box<TsxLoadedProject>),
    Json(Box<JsonLoadedProject>),
}

/// Ready-to-render, dual-source project runtime wrapping `video.tsx`, `.vmotion.json`,
/// or standalone `.vmmusic.json` / `.vm3d.json` / `.otio` / `.fcpxml`.
pub struct ActiveProject {
    backend: LoadedBackend,
    /// Downsampled `(min, max)` waveform peak envelope for Studio timeline rendering.
    pub waveform_peaks: Vec<(f32, f32)>,
}

impl ActiveProject {
    /// Load any Vmotion v2 project entrypoint (file or directory) with explicit `TrustPolicy`
    /// and [`OverridesStore`].
    pub fn load(
        path: impl AsRef<Path>,
        trust: TrustPolicy,
        overrides: &OverridesStore,
        override_size: Option<(u32, u32)>,
    ) -> ServiceResult<Self> {
        let entry_path = discover_project_entry(path.as_ref())?;
        let project_dir = entry_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf();

        let kind = classify_entry_kind(&entry_path);
        let backend = match kind {
            ProjectKind::Tsx => {
                let tsx = TsxLoadedProject::load(&entry_path, trust, overrides, override_size)?;
                LoadedBackend::Tsx(Box::new(tsx))
            }
            ProjectKind::VmotionJson => {
                let base_spec = load_project(&entry_path)?;
                let effective = overrides.apply_to_project_spec(&base_spec);
                let prepared = PreparedProject::prepare(effective, &project_dir, override_size)?;
                LoadedBackend::Json(Box::new(JsonLoadedProject {
                    kind,
                    entry_path,
                    project_dir,
                    override_size,
                    base_spec,
                    prepared,
                }))
            }
            ProjectKind::Music => {
                let song = load_music_song_file(&entry_path)?;
                let base_spec = wrap_standalone_music(&entry_path, song);
                let effective = overrides.apply_to_project_spec(&base_spec);
                let prepared = PreparedProject::prepare(effective, &project_dir, override_size)?;
                LoadedBackend::Json(Box::new(JsonLoadedProject {
                    kind,
                    entry_path,
                    project_dir,
                    override_size,
                    base_spec,
                    prepared,
                }))
            }
            ProjectKind::Model3d => {
                let model = load_model3d_file(&entry_path)?;
                let base_spec = wrap_standalone_model3d(&entry_path, model);
                let effective = overrides.apply_to_project_spec(&base_spec);
                let prepared = PreparedProject::prepare(effective, &project_dir, override_size)?;
                LoadedBackend::Json(Box::new(JsonLoadedProject {
                    kind,
                    entry_path,
                    project_dir,
                    override_size,
                    base_spec,
                    prepared,
                }))
            }
            ProjectKind::Nle => {
                let seq = load_nle_sequence_file(&entry_path)?;
                let base_spec = wrap_standalone_nle(&entry_path, seq);
                let effective = overrides.apply_to_project_spec(&base_spec);
                let prepared = PreparedProject::prepare(effective, &project_dir, override_size)?;
                LoadedBackend::Json(Box::new(JsonLoadedProject {
                    kind,
                    entry_path,
                    project_dir,
                    override_size,
                    base_spec,
                    prepared,
                }))
            }
        };

        let waveform_peaks = match &backend {
            LoadedBackend::Tsx(t) => compute_waveform_peaks(&t.audio_track, DEFAULT_WAVEFORM_BUCKETS),
            LoadedBackend::Json(j) => {
                compute_waveform_peaks(&j.prepared.audio_track, DEFAULT_WAVEFORM_BUCKETS)
            }
        };

        Ok(Self {
            backend,
            waveform_peaks,
        })
    }

    /// Authoring source kind (`tsx`, `vmotion-json`, `music`, `model3d`, `nle`).
    pub fn kind(&self) -> ProjectKind {
        match &self.backend {
            LoadedBackend::Tsx(_) => ProjectKind::Tsx,
            LoadedBackend::Json(j) => j.kind,
        }
    }

    /// Entry file path on disk.
    pub fn entry_path(&self) -> &Path {
        match &self.backend {
            LoadedBackend::Tsx(t) => &t.entry_path,
            LoadedBackend::Json(j) => &j.entry_path,
        }
    }

    /// Root project directory on disk.
    pub fn project_dir(&self) -> &Path {
        match &self.backend {
            LoadedBackend::Tsx(t) => &t.project_dir,
            LoadedBackend::Json(j) => &j.project_dir,
        }
    }

    /// Display title.
    pub fn title(&self) -> String {
        match &self.backend {
            LoadedBackend::Tsx(t) => t.title(),
            LoadedBackend::Json(j) => j.prepared.spec.title.clone(),
        }
    }

    /// Output canvas dimensions `(width, height)`.
    pub fn dimensions(&self) -> (u32, u32) {
        match &self.backend {
            LoadedBackend::Tsx(t) => t.dimensions(),
            LoadedBackend::Json(j) => (j.prepared.spec.width, j.prepared.spec.height),
        }
    }

    /// Exact rational frame rate.
    pub fn fps(&self) -> Rational {
        match &self.backend {
            LoadedBackend::Tsx(t) => t.fps(),
            LoadedBackend::Json(j) => j.prepared.fps,
        }
    }

    /// Total timeline frames.
    pub fn total_frames(&self) -> u64 {
        match &self.backend {
            LoadedBackend::Tsx(t) => t.total_frames(),
            LoadedBackend::Json(j) => j.prepared.total_frames,
        }
    }

    /// Total timeline duration in seconds.
    pub fn duration_sec(&self) -> f64 {
        match &self.backend {
            LoadedBackend::Tsx(t) => t.duration_sec(),
            LoadedBackend::Json(j) => j.prepared.spec.duration_sec,
        }
    }

    /// Musical tempo in BPM.
    pub fn bpm(&self) -> f64 {
        match &self.backend {
            LoadedBackend::Tsx(t) => t.bpm(),
            LoadedBackend::Json(j) => j.prepared.spec.audio.bpm,
        }
    }

    /// Construct the deterministic frame-0 [`FrameClock`].
    pub fn base_clock(&self) -> ServiceResult<FrameClock> {
        match &self.backend {
            LoadedBackend::Tsx(t) => t.base_clock(),
            LoadedBackend::Json(j) => Ok(j.prepared.base_clock()?),
        }
    }

    /// Mastered stereo PCM [`AudioTrack`].
    pub fn audio_track(&self) -> &AudioTrack {
        match &self.backend {
            LoadedBackend::Tsx(t) => &t.audio_track,
            LoadedBackend::Json(j) => &j.prepared.audio_track,
        }
    }

    /// Per-frame FFT spectrum and beat-clock [`AudioTimeline`].
    pub fn audio_timeline(&self) -> &AudioTimeline {
        match &self.backend {
            LoadedBackend::Tsx(t) => &t.audio_timeline,
            LoadedBackend::Json(j) => &j.prepared.audio_timeline,
        }
    }

    /// Master loudness telemetry report (`pre_lufs`, `post_lufs`, `true_peak`).
    pub fn loudness(&self) -> &MixLoudnessReport {
        match &self.backend {
            LoadedBackend::Tsx(t) => &t.loudness,
            LoadedBackend::Json(j) => &j.prepared.loudness,
        }
    }

    /// Detected audio beat peaks.
    pub fn beat_peaks(&self) -> &[BeatPeak] {
        match &self.backend {
            LoadedBackend::Tsx(t) => &t.beat_peaks,
            LoadedBackend::Json(j) => &j.prepared.beat_peaks,
        }
    }

    /// Downsampled `(min, max)` waveform peak envelope for Studio timeline tracks.
    #[inline]
    pub fn waveform_peaks(&self) -> &[(f32, f32)] {
        &self.waveform_peaks
    }

    /// Inspect evaluated node metadata at `clock` without mutating the persistent `TextEngine`
    /// glyph cache or triggering privileged escape hatches.
    pub fn inspect_nodes(&self, clock: FrameClock) -> ServiceResult<Vec<EvaluatedNodeMeta>> {
        match &self.backend {
            LoadedBackend::Tsx(t) => t.inspect_nodes(clock),
            LoadedBackend::Json(j) => {
                let audio = j.prepared.audio_timeline.frame_at(clock.frame);
                Ok(synthesize_json_node_meta(
                    &j.prepared.spec,
                    &j.entry_path,
                    clock,
                    audio,
                ))
            }
        }
    }

    /// Evaluate a single frame deterministically, returning both GPU-ready [`FramePlan`]
    /// and per-node [`EvaluatedNodeMeta`] (for Inspector, Canvas Inbox, and visual audit).
    pub fn eval_frame(
        &mut self,
        clock: FrameClock,
    ) -> ServiceResult<(FramePlan, Vec<EvaluatedNodeMeta>)> {
        match &mut self.backend {
            LoadedBackend::Tsx(t) => t.eval_frame(clock),
            LoadedBackend::Json(j) => {
                let plan = j.prepared.eval_frame(clock);
                let audio = j.prepared.audio_timeline.frame_at(clock.frame);
                let nodes = synthesize_json_node_meta(
                    &j.prepared.spec,
                    &j.entry_path,
                    clock,
                    audio,
                );
                Ok((plan, nodes))
            }
        }
    }

    /// Apply updated non-destructive [`OverridesStore`] to the active project live.
    pub fn apply_overrides(&mut self, overrides: &OverridesStore) -> ServiceResult<()> {
        match &mut self.backend {
            LoadedBackend::Tsx(t) => {
                t.set_overrides(overrides);
                Ok(())
            }
            LoadedBackend::Json(j) => {
                let effective = overrides.apply_to_project_spec(&j.base_spec);
                let prepared =
                    PreparedProject::prepare(effective, &j.project_dir, j.override_size)?;
                self.waveform_peaks =
                    compute_waveform_peaks(&prepared.audio_track, DEFAULT_WAVEFORM_BUCKETS);
                j.prepared = prepared;
                Ok(())
            }
        }
    }

    /// Borrow underlying declarative [`ProjectSpec`] when backed by JSON/wrapped domain project.
    pub fn project_spec(&self) -> Option<&ProjectSpec> {
        match &self.backend {
            LoadedBackend::Json(j) => Some(&j.prepared.spec),
            LoadedBackend::Tsx(_) => None,
        }
    }

    /// Extract the primary [`MusicSongSpec`] (from inline music, external `.vmmusic.json`, or `<Music>`).
    pub fn resolve_music_song(&self) -> ServiceResult<Option<MusicSongSpec>> {
        match &self.backend {
            LoadedBackend::Tsx(t) => Ok(t.music_song.clone()),
            LoadedBackend::Json(j) => {
                if let Some(song) = &j.prepared.spec.audio.music_song {
                    return Ok(Some(song.clone()));
                }
                if let Some(mf) = &j.prepared.spec.audio.music_file {
                    let abs = vmotion_project::resolve_asset_path(&j.project_dir, mf);
                    return Ok(Some(load_music_song_file(&abs)?));
                }
                Ok(None)
            }
        }
    }

    /// Extract the primary [`Model3DSpec`] (from inline layer, external `.vm3d.json`, or `<Model3D>`).
    pub fn resolve_model3d_spec(&self) -> ServiceResult<Option<Model3DSpec>> {
        match &self.backend {
            LoadedBackend::Tsx(t) => Ok(t.primary_model3d_spec().cloned()),
            LoadedBackend::Json(j) => {
                for layer in &j.prepared.spec.tracks {
                    if let LayerKindSpec::Model3D {
                        model_id,
                        spec: inline,
                        ..
                    } = &layer.kind
                    {
                        if let Some(s) = inline {
                            return Ok(Some((**s).clone()));
                        }
                        if let Some(mid) = model_id
                            && let Some(raw) = j.prepared.spec.assets.models_3d.get(mid)
                        {
                            let abs = vmotion_project::resolve_asset_path(&j.project_dir, raw);
                            return Ok(Some(load_model3d_file(&abs)?));
                        }
                    }
                }
                Ok(None)
            }
        }
    }

    /// Extract the primary [`NleSequenceSpec`] (from inline layer, external `.otio`/`.fcpxml`, or `<NleSequence>`).
    pub fn resolve_nle_sequence(&self) -> ServiceResult<Option<NleSequenceSpec>> {
        match &self.backend {
            LoadedBackend::Tsx(t) => Ok(t.primary_nle_spec().cloned()),
            LoadedBackend::Json(j) => {
                for layer in &j.prepared.spec.tracks {
                    if let LayerKindSpec::NleSequence {
                        sequence_id,
                        spec: inline,
                        ..
                    } = &layer.kind
                    {
                        if let Some(s) = inline {
                            return Ok(Some((**s).clone()));
                        }
                        if let Some(sid) = sequence_id
                            && let Some(raw) = j.prepared.spec.assets.nle_sequences.get(sid)
                        {
                            let abs = vmotion_project::resolve_asset_path(&j.project_dir, raw);
                            return Ok(Some(load_nle_sequence_file(&abs)?));
                        }
                    }
                }
                Ok(None)
            }
        }
    }

    /// Return all local files loaded by this project (used to prioritize hot-reload watching).
    pub fn loaded_files(&self) -> Vec<PathBuf> {
        match &self.backend {
            LoadedBackend::Tsx(t) => t.loaded_modules(),
            LoadedBackend::Json(j) => vec![j.entry_path.clone()],
        }
    }

    /// Produce a compact JSON-serializable [`ProjectContextSummary`] for MCP `project_context`
    /// and Studio initial state hydration.
    pub fn summary(
        &mut self,
        trust_policy: TrustPolicy,
        override_count: usize,
        reload_error: Option<ReloadDiagnostic>,
    ) -> ServiceResult<ProjectContextSummary> {
        let project_dir = self.project_dir().to_path_buf();
        let hold_lock = AgentHoldLock::new(&project_dir);
        let journal = ProjectJournal::new(&project_dir);
        let j_status = journal.status().ok();

        let clock0 = self.base_clock()?;
        let nodes_meta = self.inspect_nodes(clock0).unwrap_or_default();
        let nodes = nodes_meta
            .into_iter()
            .take(48)
            .map(|n| NodeSummaryItem {
                id: n.id,
                tag: n.tag,
                bbox: n.bbox,
                source_ref: n.source.map(|s| format!("{}:{}", s.file, s.line)),
            })
            .collect();

        let has_music = self.resolve_music_song().ok().flatten().is_some();
        let has_model3d = self.resolve_model3d_spec().ok().flatten().is_some();
        let has_nle = self.resolve_nle_sequence().ok().flatten().is_some();
        let (width, height) = self.dimensions();

        Ok(ProjectContextSummary {
            title: self.title(),
            kind: self.kind(),
            project_dir: normalize_slash_path(&project_dir),
            entry_file: normalize_slash_path(self.entry_path()),
            width,
            height,
            fps: self.fps().as_f64(),
            duration_sec: self.duration_sec(),
            total_frames: self.total_frames(),
            bpm: self.bpm(),
            audio_post_lufs: self.loudness().post_lufs,
            audio_true_peak: self.loudness().true_peak,
            beat_peak_count: self.beat_peaks().len(),
            override_count,
            trust_policy,
            agent_on_hold: hold_lock.is_on_hold(),
            can_undo: j_status.as_ref().is_some_and(|s| s.can_undo),
            can_redo: j_status.as_ref().is_some_and(|s| s.can_redo),
            has_music,
            has_model3d,
            has_nle,
            nodes,
            reload_error,
        })
    }
}

/// Stateful dual-source project session retaining the last-good [`ActiveProject`] across
/// live edits and hot-reload failures.
pub struct ProjectSession {
    entry_path: PathBuf,
    project_dir: PathBuf,
    trust_manager: TrustManager,
    override_size: Option<(u32, u32)>,
    overrides: OverridesStore,
    active: ActiveProject,
    last_error: Option<ReloadDiagnostic>,
}

impl ProjectSession {
    /// Open any Vmotion v2 project entrypoint (file or directory) using `trust_manager`.
    pub fn open(
        path: impl AsRef<Path>,
        trust_manager: TrustManager,
        override_size: Option<(u32, u32)>,
    ) -> ServiceResult<Self> {
        let entry_path = discover_project_entry(path.as_ref())?;
        let project_dir = entry_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf();
        let trust = trust_manager.policy_for(&project_dir);
        let overrides = OverridesStore::load(&project_dir)?;
        let active = ActiveProject::load(&entry_path, trust, &overrides, override_size)?;
        Ok(Self {
            entry_path,
            project_dir,
            trust_manager,
            override_size,
            overrides,
            active,
            last_error: None,
        })
    }

    /// Borrow the active healthy [`ActiveProject`].
    #[inline]
    pub fn active(&self) -> &ActiveProject {
        &self.active
    }

    /// Mutably borrow the active healthy [`ActiveProject`].
    #[inline]
    pub fn active_mut(&mut self) -> &mut ActiveProject {
        &mut self.active
    }

    /// Entry file path on disk.
    #[inline]
    pub fn entry_path(&self) -> &Path {
        &self.entry_path
    }

    /// Project root directory on disk.
    #[inline]
    pub fn project_dir(&self) -> &Path {
        &self.project_dir
    }

    /// Borrow the loaded [`OverridesStore`].
    #[inline]
    pub fn overrides(&self) -> &OverridesStore {
        &self.overrides
    }

    /// Mutably borrow the loaded [`OverridesStore`].
    #[inline]
    pub fn overrides_mut(&mut self) -> &mut OverridesStore {
        &mut self.overrides
    }

    /// Active [`TrustPolicy`] resolved for this project's directory.
    pub fn trust_policy(&self) -> TrustPolicy {
        self.trust_manager.policy_for(&self.project_dir)
    }

    /// Most recent failed hot-reload diagnostic (if any), while last-good [`ActiveProject`] stays active.
    #[inline]
    pub fn last_reload_error(&self) -> Option<&ReloadDiagnostic> {
        self.last_error.as_ref()
    }

    /// Evaluate frame `clock` on the active healthy project.
    pub fn eval_frame(
        &mut self,
        clock: FrameClock,
    ) -> ServiceResult<(FramePlan, Vec<EvaluatedNodeMeta>)> {
        self.active.eval_frame(clock)
    }

    /// Reload `.vmotion/overrides.json` from disk and apply immediately to the live project.
    pub fn reload_overrides(&mut self) -> ServiceResult<()> {
        self.overrides = OverridesStore::load(&self.project_dir)?;
        self.active.apply_overrides(&self.overrides)
    }

    /// Push the in-memory `OverridesStore` directly onto the active project.
    pub fn sync_overrides(&mut self) -> ServiceResult<()> {
        self.active.apply_overrides(&self.overrides)
    }

    /// Build a compact [`ProjectContextSummary`] for MCP `project_context` and Studio state.
    pub fn summary(&mut self) -> ServiceResult<ProjectContextSummary> {
        let policy = self.trust_policy();
        let ov_count = self.overrides.total_prop_count();
        let err = self.last_error.clone();
        self.active.summary(policy, ov_count, err)
    }

    /// Pre-validate and swap a candidate reload from disk.
    ///
    /// On ANY compile, parse, or validation error, the previous healthy [`ActiveProject`] is
    /// **strictly preserved** and [`Self::last_reload_error`] records exact `file:line:col` details.
    pub fn reload_candidate(&mut self) -> ReloadOutcome {
        let t0 = Instant::now();
        let trust = self.trust_manager.policy_for(&self.project_dir);
        let overrides = OverridesStore::load(&self.project_dir)
            .unwrap_or_else(|_| self.overrides.clone());

        match ActiveProject::load(&self.entry_path, trust, &overrides, self.override_size) {
            Ok(fresh) => {
                self.active = fresh;
                self.overrides = overrides;
                self.last_error = None;
                ReloadOutcome::Reloaded {
                    elapsed_ms: t0.elapsed().as_millis() as u64,
                }
            }
            Err(err) => {
                let diag = extract_reload_diagnostic(&self.entry_path, &err);
                self.last_error = Some(diag.clone());
                ReloadOutcome::PreservedLastGood { diagnostic: diag }
            }
        }
    }
}
