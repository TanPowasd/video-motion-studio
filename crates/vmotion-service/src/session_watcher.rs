//! Debounced (`<= 50ms`) `notify` filesystem watcher, entrypoint auto-discovery,
//! standalone domain wrappers (`.vmmusic.json`, `.vm3d.json`, `.otio`, `.fcpxml`),
//! downsampled waveform peaks, and structured reload diagnostic extraction for [`crate::session`].

use crate::error::{ServiceError, ServiceResult};
use crate::journal::normalize_slash_path;
use crate::session::{ProjectKind, ProjectSession, ReloadDiagnostic, ReloadOutcome};
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use parking_lot::Mutex;
use serde_json::{Map, Value as JsonValue};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use vmotion_audio::AudioTrack;
use vmotion_core::{AudioGpuFrame, FrameClock};
use vmotion_model3d::Model3DSpec;
use vmotion_music::MusicSongSpec;
use vmotion_nle::NleSequenceSpec;
use vmotion_project::{
    AnimScalar, LayerKindSpec, ProjectError, ProjectSpec, starter_model3d_showcase,
    starter_music_pv, starter_nle_edit,
};
use vmotion_runtime::{EvaluatedNodeMeta, RuntimeError, SourceLocation};

struct WatcherSharedState {
    dirty: bool,
    last_event_at: Option<Instant>,
    changed_paths: Vec<PathBuf>,
}

/// Debounced (`<= 50ms`) `notify` filesystem watcher driving live hot-reload for a [`ProjectSession`].
pub struct ProjectWatcher {
    _watcher: RecommendedWatcher,
    state: Arc<Mutex<WatcherSharedState>>,
    debounce: Duration,
}

impl ProjectWatcher {
    /// Start watching `project_dir` recursively with `debounce_ms` clamped to `[5, 50]` ms.
    pub fn start(project_dir: impl AsRef<Path>, debounce_ms: u64) -> ServiceResult<Self> {
        let dir = project_dir.as_ref().to_path_buf();
        let debounce = Duration::from_millis(debounce_ms.clamp(5, 50));
        let state = Arc::new(Mutex::new(WatcherSharedState {
            dirty: false,
            last_event_at: None,
            changed_paths: Vec::new(),
        }));
        let state_cb = Arc::clone(&state);

        let mut watcher = notify::recommended_watcher(move |res: notify::Result<Event>| {
            let Ok(event) = res else {
                return;
            };
            if matches!(event.kind, EventKind::Access(_)) {
                return;
            }
            let relevant: Vec<PathBuf> = event
                .paths
                .into_iter()
                .filter(|p| is_watch_relevant_path(p))
                .collect();
            if relevant.is_empty() {
                return;
            }
            let mut guard = state_cb.lock();
            guard.dirty = true;
            guard.last_event_at = Some(Instant::now());
            for p in relevant {
                if !guard.changed_paths.contains(&p) {
                    guard.changed_paths.push(p);
                }
            }
        })
        .map_err(|e| ServiceError::Watcher(e.to_string()))?;

        watcher
            .watch(&dir, RecursiveMode::Recursive)
            .map_err(|e| ServiceError::Watcher(e.to_string()))?;

        Ok(Self {
            _watcher: watcher,
            state,
            debounce,
        })
    }

    /// Non-blocking poll suitable for Studio's 60fps loop or CLI watch loops:
    /// once changes settle past the debounce window (`<= 50ms`), triggers `session.reload_candidate()`.
    pub fn poll_reload(&mut self, session: &mut ProjectSession) -> Option<ReloadOutcome> {
        let changed = {
            let mut guard = self.state.lock();
            if !guard.dirty {
                return None;
            }
            let last = guard.last_event_at?;
            if last.elapsed() < self.debounce {
                return None;
            }
            guard.dirty = false;
            guard.last_event_at = None;
            std::mem::take(&mut guard.changed_paths)
        };

        // Fast-path: if ONLY `.vmotion/overrides.json` changed, hot-swap overrides without recompiling TSX!
        let only_overrides = !changed.is_empty()
            && changed.iter().all(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.eq_ignore_ascii_case("overrides.json"))
            });
        if only_overrides {
            let t0 = Instant::now();
            if session.reload_overrides().is_ok() {
                return Some(ReloadOutcome::Reloaded {
                    elapsed_ms: t0.elapsed().as_millis() as u64,
                });
            }
        }

        Some(session.reload_candidate())
    }

    /// Wait up to `timeout` for a debounced filesystem change and execute `poll_reload`.
    pub fn wait_for_reload(
        &mut self,
        session: &mut ProjectSession,
        timeout: Duration,
    ) -> Option<ReloadOutcome> {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            if let Some(outcome) = self.poll_reload(session) {
                return Some(outcome);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        self.poll_reload(session)
    }
}

fn is_watch_relevant_path(path: &Path) -> bool {
    let norm = normalize_slash_path(path).to_ascii_lowercase();
    !(norm.ends_with(".tmp")
        || norm.contains("/.vmotion/cache")
        || norm.contains("/.vmotion/requests")
        || norm.contains("/.vmotion/journal.json")
        || norm.contains("/.vmotion/hold.lock")
        || norm.contains("/node_modules/")
        || norm.contains("/.git/")
        || norm.contains("/target/"))
}

/// Auto-discover the canonical Vmotion v2 project entry file from a file or directory path.
pub fn discover_project_entry(path: &Path) -> ServiceResult<PathBuf> {
    if path.is_file() {
        return Ok(path.to_path_buf());
    }
    if !path.is_dir() {
        return Err(ServiceError::NotFound(format!(
            "project path does not exist: {}",
            normalize_slash_path(path)
        )));
    }

    let video_tsx = path.join("video.tsx");
    if video_tsx.is_file() {
        return Ok(video_tsx);
    }

    let mut files: Vec<PathBuf> = Vec::new();
    for ent in std::fs::read_dir(path)? {
        let p = ent?.path();
        if p.is_file() {
            files.push(p);
        }
    }
    files.sort();

    // Priority: *.tsx -> *.vmotion.json -> *.vmmusic.json -> *.vm3d.json -> *.otio -> *.fcpxml
    let predicates: &[fn(&str) -> bool] = &[
        |n| n.ends_with(".tsx"),
        |n| n.ends_with(".vmotion.json"),
        |n| n.ends_with(".vmmusic.json"),
        |n| n.ends_with(".vm3d.json"),
        |n| n.ends_with(".otio"),
        |n| n.ends_with(".fcpxml"),
    ];
    for pred in predicates {
        if let Some(found) = files.iter().find(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| pred(&n.to_ascii_lowercase()))
        }) {
            return Ok(found.clone());
        }
    }

    Err(ServiceError::NotFound(format!(
        "no Vmotion project entrypoint found in directory {}",
        normalize_slash_path(path)
    )))
}

/// Classify a project file path into its [`ProjectKind`].
pub fn classify_entry_kind(path: &Path) -> ProjectKind {
    let lower = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if lower.ends_with(".tsx")
        || lower.ends_with(".ts")
        || lower.ends_with(".jsx")
        || lower.ends_with(".mjs")
    {
        ProjectKind::Tsx
    } else if lower.ends_with(".vmmusic.json") || lower.ends_with(".mid") || lower.ends_with(".midi")
    {
        ProjectKind::Music
    } else if lower.ends_with(".vm3d.json") {
        ProjectKind::Model3d
    } else if lower.ends_with(".otio") || lower.ends_with(".fcpxml") || lower.ends_with(".xml") {
        ProjectKind::Nle
    } else {
        ProjectKind::VmotionJson
    }
}

/// Downsample an [`AudioTrack`] into `buckets` `(min, max)` peak pairs for Studio timeline waveforms.
pub fn compute_waveform_peaks(track: &AudioTrack, buckets: usize) -> Vec<(f32, f32)> {
    let buckets = buckets.clamp(1, 4096);
    let mono = track.to_mono();
    if mono.is_empty() {
        return vec![(0.0, 0.0); buckets];
    }
    let len = mono.len();
    let mut out = Vec::with_capacity(buckets);
    for b in 0..buckets {
        let start = (b * len) / buckets;
        let end = (((b + 1) * len) / buckets).max(start + 1).min(len);
        let mut lo = 0.0f32;
        let mut hi = 0.0f32;
        for &s in &mono[start..end] {
            if s < lo {
                lo = s;
            }
            if s > hi {
                hi = s;
            }
        }
        out.push((lo.clamp(-1.0, 1.0), hi.clamp(-1.0, 1.0)));
    }
    out
}

pub(crate) fn wrap_standalone_music(path: &Path, song: MusicSongSpec) -> ProjectSpec {
    let mut spec = starter_music_pv();
    spec.title = if song.title.trim().is_empty() {
        path.file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Music Project")
            .to_owned()
    } else {
        song.title.clone()
    };
    let est_beats: f64 = song
        .playlist
        .iter()
        .map(|p| {
            let pat_len = song
                .patterns
                .get(&p.pattern_id)
                .map(|pt| pt.length_beats)
                .unwrap_or(4.0);
            p.start_beat + pat_len * f64::from(p.repeats.max(1))
        })
        .fold(8.0_f64, f64::max);
    let est_dur = (est_beats * 60.0 / song.bpm.max(40.0)).clamp(1.0, 600.0);
    spec.duration_sec = est_dur;
    spec.audio.bpm = song.bpm;
    spec.audio.synth_cyber_pv = false;
    spec.audio.music_song = Some(song);
    for layer in &mut spec.tracks {
        layer.end_sec = est_dur;
    }
    spec
}

pub(crate) fn wrap_standalone_model3d(path: &Path, model: Model3DSpec) -> ProjectSpec {
    let mut spec = starter_model3d_showcase();
    spec.title = if model.name.trim().is_empty() {
        path.file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Model3D Showcase")
            .to_owned()
    } else {
        model.name.clone()
    };
    let first_clip = model.animations.first().map(|a| a.name.clone());
    let dur = model
        .animations
        .first()
        .map(|a| a.duration_sec)
        .unwrap_or(4.0)
        .clamp(1.0, 120.0);
    spec.duration_sec = dur;
    for layer in &mut spec.tracks {
        layer.end_sec = dur;
        if let LayerKindSpec::Model3D {
            spec: ref mut slot,
            clip: ref mut c,
            ..
        } = layer.kind
        {
            *slot = Some(Box::new(model.clone()));
            *c = first_clip.clone();
        }
    }
    spec
}

pub(crate) fn wrap_standalone_nle(path: &Path, seq: NleSequenceSpec) -> ProjectSpec {
    let mut spec = starter_nle_edit(&[]);
    spec.title = if seq.title.trim().is_empty() {
        path.file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("NLE Sequence")
            .to_owned()
    } else {
        seq.title.clone()
    };
    spec.width = seq.width.max(64) & !1;
    spec.height = seq.height.max(64) & !1;
    spec.fps_num = seq.fps_num.max(1);
    spec.fps_den = seq.fps_den.max(1);
    let dur = seq.duration_sec().clamp(1.0, 3600.0);
    spec.duration_sec = dur;
    if let Some(bpm) = seq.bpm {
        spec.audio.bpm = bpm;
    }
    for layer in &mut spec.tracks {
        layer.end_sec = dur;
        if let LayerKindSpec::NleSequence {
            spec: ref mut slot, ..
        } = layer.kind
        {
            *slot = Some(Box::new(seq.clone()));
        }
    }
    spec
}

pub(crate) fn synthesize_json_node_meta(
    spec: &ProjectSpec,
    entry_path: &Path,
    clock: FrameClock,
    audio: &AudioGpuFrame,
) -> Vec<EvaluatedNodeMeta> {
    let w = clock.width as f32;
    let h = clock.height as f32;
    let sx = w / 1920.0;
    let sy = h / 1080.0;
    let t = clock.seconds();
    let total_dur = spec.duration_sec.max(0.05);
    let file_str = normalize_slash_path(entry_path);

    let mut out = Vec::new();
    for (idx, layer) in spec.tracks.iter().enumerate() {
        if !layer.enabled {
            continue;
        }
        let end = if layer.end_sec > layer.start_sec {
            layer.end_sec
        } else {
            total_dur
        };
        if t < layer.start_sec || t >= end {
            continue;
        }
        let local_t = (t - layer.start_sec).max(0.0);
        let mut props = Map::new();
        props.insert("startSec".into(), JsonValue::from(layer.start_sec));
        props.insert("endSec".into(), JsonValue::from(end));

        let (tag, bbox) = match &layer.kind {
            LayerKindSpec::Text2D {
                text,
                x,
                y,
                width,
                height,
                font_size,
                ..
            } => {
                let px = x.eval(local_t, audio) * sx;
                let py = y.eval(local_t, audio) * sy;
                let pw = width * sx;
                let ph = height * sy;
                props.insert("text".into(), JsonValue::String(text.clone()));
                props.insert("x".into(), JsonValue::from(x.eval(local_t, audio)));
                props.insert("y".into(), JsonValue::from(y.eval(local_t, audio)));
                props.insert("fontSize".into(), JsonValue::from(*font_size));
                ("Text", [px, py, pw, ph])
            }
            LayerKindSpec::Shape2D(s) => {
                let cx = s.cx.eval(local_t, audio) * sx;
                let cy = s.cy.eval(local_t, audio) * sy;
                let sw = s.width.eval(local_t, audio) * sx;
                let sh = match &s.height {
                    AnimScalar::Const(v) if *v <= 0.0 => sw,
                    other => other.eval(local_t, audio) * sy,
                };
                props.insert("shape".into(), JsonValue::String(s.shape.clone()));
                props.insert("x".into(), JsonValue::from(s.cx.eval(local_t, audio)));
                props.insert("y".into(), JsonValue::from(s.cy.eval(local_t, audio)));
                ("Shape2D", [cx - sw * 0.5, cy - sh * 0.5, sw, sh])
            }
            LayerKindSpec::Image2D {
                x, y, width, height, ..
            } => {
                let px = x.eval(local_t, audio) * sx;
                let py = y.eval(local_t, audio) * sy;
                let pw = width.eval(local_t, audio) * sx;
                let ph = height.eval(local_t, audio) * sy;
                ("Image2D", [px, py, pw, ph])
            }
            LayerKindSpec::GlassPanel {
                cx,
                cy,
                width,
                height,
                ..
            } => {
                let px = cx.eval(local_t, audio) * sx;
                let py = cy.eval(local_t, audio) * sy;
                let pw = width.eval(local_t, audio) * sx;
                let ph = height.eval(local_t, audio) * sy;
                ("GlassPanel", [px - pw * 0.5, py - ph * 0.5, pw, ph])
            }
            LayerKindSpec::Model3D { .. } => ("Model3D", [0.0, 0.0, w, h]),
            LayerKindSpec::NleSequence { .. } => ("NleSequence", [0.0, 0.0, w, h]),
            LayerKindSpec::Raster3D { .. } => ("Raster3D", [0.0, 0.0, w, h]),
            LayerKindSpec::RayTrace3D { .. } => ("RayTrace3D", [0.0, 0.0, w, h]),
            LayerKindSpec::PostFx { .. } => ("PostFx", [0.0, 0.0, w, h]),
            LayerKindSpec::Camera { .. } => ("Camera", [0.0; 4]),
            _ => ("Layer", [0.0, 0.0, w, h]),
        };

        out.push(EvaluatedNodeMeta {
            id: layer.id.clone(),
            tag: tag.to_owned(),
            bbox,
            source: Some(SourceLocation {
                file: file_str.clone(),
                line: (idx + 1) as u32,
                col: 1,
            }),
            props,
        });
    }
    out
}

pub(crate) fn extract_reload_diagnostic(entry_path: &Path, err: &ServiceError) -> ReloadDiagnostic {
    let default_file = normalize_slash_path(entry_path);
    match err {
        ServiceError::Runtime(RuntimeError::CompileFailed { file, diagnostics }) => {
            if let Some(first) = diagnostics.first() {
                let snippet = read_source_line(entry_path, &first.file, first.line);
                return ReloadDiagnostic {
                    file: first.file.clone(),
                    line: first.line,
                    col: first.col,
                    message: first.message.clone(),
                    snippet,
                };
            }
            ReloadDiagnostic {
                file: file.clone(),
                line: 1,
                col: 1,
                message: err.to_string(),
                snippet: None,
            }
        }
        ServiceError::Project(ProjectError::Json(je)) => {
            let line = je.line() as u32;
            let col = je.column() as u32;
            ReloadDiagnostic {
                file: default_file.clone(),
                line: line.max(1),
                col: col.max(1),
                message: je.to_string(),
                snippet: read_source_line(entry_path, &default_file, line.max(1)),
            }
        }
        ServiceError::Json(je) => {
            let line = je.line() as u32;
            let col = je.column() as u32;
            ReloadDiagnostic {
                file: default_file.clone(),
                line: line.max(1),
                col: col.max(1),
                message: je.to_string(),
                snippet: read_source_line(entry_path, &default_file, line.max(1)),
            }
        }
        other => ReloadDiagnostic {
            file: default_file,
            line: 1,
            col: 1,
            message: other.to_string(),
            snippet: None,
        },
    }
}

fn read_source_line(entry_path: &Path, file_label: &str, line_1based: u32) -> Option<String> {
    let target = {
        let p = Path::new(file_label);
        if p.is_file() {
            p.to_path_buf()
        } else if let Some(parent) = entry_path.parent() {
            let joined = parent.join(file_label);
            if joined.is_file() {
                joined
            } else {
                entry_path.to_path_buf()
            }
        } else {
            entry_path.to_path_buf()
        }
    };
    let text = std::fs::read_to_string(target).ok()?;
    let idx = line_1based.saturating_sub(1) as usize;
    text.lines().nth(idx).map(|l| l.trim().to_owned())
}
