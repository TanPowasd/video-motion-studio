//! Shared project service operations used identically by BOTH CLI commands and the Stdio MCP Server
//! (ensuring single source of truth, candidate validation, atomic saves, shared undo, and determinism!).

use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Instant;
use vmotion_audio::{AudioTimeline, AudioTrack};
use vmotion_core::{BeatClock, FrameSink, Rational};
use vmotion_gpu::{GpuPreference, GpuRenderer};
use vmotion_media::{
    ContactSheetSink, EncodeReport, EncodeSpeed, HardwareVideoEncoder, SceneCut, VideoCodec,
    VideoEncodeConfig, VideoMetadata, detect_scene_cuts, probe_video, write_png,
};
use vmotion_native_cpp::diff_rgba8;
use vmotion_project::{
    PreparedProject, ProjectPatch, ProjectSpec, ValidationReport, apply_patches, load_project,
    save_project_atomic, starter_ai_beat_edit, starter_antibody_pv, starter_geometry_2d_pv,
    starter_glass_rt_pv, validate_project,
};

/// Serializable audio beat peak timestamp.
#[derive(Debug, Serialize)]
pub(crate) struct BeatPeakOut {
    pub seconds: f64,
    pub strength: f32,
}

/// Result of `probe_media_op`.
#[derive(Debug, Serialize)]
pub(crate) struct ProbeMediaResult {
    pub kind: String,
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub video: Option<VideoMetadata>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scene_cuts: Option<Vec<SceneCut>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio_sample_rate: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio_duration_sec: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub beat_peaks: Option<Vec<BeatPeakOut>>,
}

/// Result of `snapshot_op`.
#[derive(Debug, Serialize)]
pub(crate) struct SnapshotResult {
    pub output_path: String,
    pub width: u32,
    pub height: u32,
    pub frames_rendered: u64,
    pub wall_ms: f64,
    pub adapter: String,
}

/// Result of `render_video_op`.
#[derive(Debug, Serialize)]
pub(crate) struct RenderVideoResult {
    pub output_path: String,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub total_frames: u64,
    pub wall_seconds: f64,
    pub render_fps: f64,
    pub determinism_max_diff: u32,
    pub audio_pre_lufs: f32,
    pub audio_post_lufs: f32,
    pub audio_true_peak: f32,
    pub beat_peak_count: usize,
    pub encode: EncodeReport,
    pub adapter: String,
}

/// Shared session state holding reusable GPU renderer + per-project undo stacks.
pub(crate) struct ProjectService {
    renderer: Option<GpuRenderer>,
    undo_stacks: HashMap<PathBuf, Vec<ProjectSpec>>,
}

impl ProjectService {
    pub(crate) fn new() -> Self {
        Self {
            renderer: None,
            undo_stacks: HashMap::new(),
        }
    }

    fn renderer(&mut self) -> Result<&mut GpuRenderer, String> {
        if self.renderer.is_none() {
            let r = GpuRenderer::new(GpuPreference::HighPerformance).map_err(|e| e.to_string())?;
            self.renderer = Some(r);
        }
        Ok(self.renderer.as_mut().unwrap())
    }

    pub(crate) fn init_project(
        &mut self,
        out_path: &Path,
        template: &str,
        clips: &[String],
    ) -> Result<(PathBuf, ValidationReport), String> {
        let spec = match template {
            "edit" | "montage" | "ai_edit" => starter_ai_beat_edit(clips),
            "glass" | "rt" | "raytrace" => starter_glass_rt_pv(),
            "geometry" | "geom" | "2d" | "typo" => starter_geometry_2d_pv(),
            _ => starter_antibody_pv(),
        };
        save_project_atomic(out_path, &spec).map_err(|e| e.to_string())?;
        let base_dir = out_path.parent().unwrap_or_else(|| Path::new("."));
        let report = validate_project(&spec, base_dir);
        Ok((out_path.to_path_buf(), report))
    }

    pub(crate) fn validate_file(&self, project_path: &Path) -> Result<ValidationReport, String> {
        let spec = load_project(project_path).map_err(|e| e.to_string())?;
        let base_dir = project_path.parent().unwrap_or_else(|| Path::new("."));
        Ok(validate_project(&spec, base_dir))
    }

    pub(crate) fn edit_project(
        &mut self,
        project_path: &Path,
        patches: &[ProjectPatch],
    ) -> Result<ValidationReport, String> {
        let current = load_project(project_path).map_err(|e| e.to_string())?;
        let base_dir = project_path.parent().unwrap_or_else(|| Path::new("."));
        let (next, report) = apply_patches(&current, patches, base_dir).map_err(|e| e.to_string())?;
        save_project_atomic(project_path, &next).map_err(|e| e.to_string())?;
        let key = project_path
            .canonicalize()
            .unwrap_or_else(|_| project_path.to_path_buf());
        let stack = self.undo_stacks.entry(key).or_default();
        if stack.len() >= 32 {
            stack.remove(0);
        }
        stack.push(current);
        Ok(report)
    }

    pub(crate) fn undo_project(&mut self, project_path: &Path) -> Result<usize, String> {
        let key = project_path
            .canonicalize()
            .unwrap_or_else(|_| project_path.to_path_buf());
        let stack = self
            .undo_stacks
            .get_mut(&key)
            .ok_or_else(|| "no undo history recorded for this project".to_owned())?;
        let prev = stack
            .pop()
            .ok_or_else(|| "undo stack is empty for this project".to_owned())?;
        save_project_atomic(project_path, &prev).map_err(|e| e.to_string())?;
        Ok(stack.len())
    }

    pub(crate) fn probe_media(
        &self,
        media_path: &Path,
        detect_cuts: bool,
        detect_beats: bool,
    ) -> Result<ProbeMediaResult, String> {
        if !media_path.is_file() {
            return Err(format!("media file not found: {}", media_path.display()));
        }
        let ext = media_path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let path_str = media_path.to_string_lossy().replace('\\', "/");

        if matches!(ext.as_str(), "wav" | "mp3" | "flac" | "ogg" | "m4a") {
            let track = AudioTrack::from_file(media_path).map_err(|e| e.to_string())?;
            let dur = track.duration_seconds();
            let peaks = if detect_beats {
                let fps = Rational::FPS_60;
                let total = (dur * 60.0).round().max(1.0) as u64;
                let bc = BeatClock::new(128.0, 0.0, 4).ok();
                let tl = AudioTimeline::analyze(&track, fps, total, bc);
                Some(
                    tl.detect_beat_peaks(0.45, 0.25)
                        .into_iter()
                        .map(|p| BeatPeakOut {
                            seconds: (p.seconds * 1000.0).round() / 1000.0,
                            strength: (p.strength * 1000.0).round() / 1000.0,
                        })
                        .collect(),
                )
            } else {
                None
            };
            return Ok(ProbeMediaResult {
                kind: "audio".into(),
                path: path_str,
                video: None,
                scene_cuts: None,
                audio_sample_rate: Some(track.sample_rate),
                audio_duration_sec: Some((dur * 1000.0).round() / 1000.0),
                beat_peaks: peaks,
            });
        }

        let meta = probe_video(media_path).map_err(|e| e.to_string())?;
        let cuts = if detect_cuts {
            Some(detect_scene_cuts(media_path, 12.0, 0.16).map_err(|e| e.to_string())?)
        } else {
            None
        };
        Ok(ProbeMediaResult {
            kind: "video".into(),
            path: path_str,
            video: Some(meta),
            scene_cuts: cuts,
            audio_sample_rate: None,
            audio_duration_sec: None,
            beat_peaks: None,
        })
    }

    pub(crate) fn snapshot(
        &mut self,
        project_path: &Path,
        out_path: &Path,
        time_sec: Option<f64>,
        frame_idx: Option<u64>,
        contact_sheet_frames: Option<u64>,
        override_size: Option<(u32, u32)>,
    ) -> Result<SnapshotResult, String> {
        let t0 = Instant::now();
        let spec = load_project(project_path).map_err(|e| e.to_string())?;
        let base_dir = project_path.parent().unwrap_or_else(|| Path::new("."));
        let prepared =
            PreparedProject::prepare(spec, base_dir, override_size).map_err(|e| e.to_string())?;
        let base_clock = prepared.base_clock().map_err(|e| e.to_string())?;
        let renderer = self.renderer()?;
        let adapter_name = renderer.ctx.report.name.clone();

        if let Some(parent) = out_path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }

        if let Some(n_tiles) = contact_sheet_frames.filter(|&n| n > 1) {
            let n = n_tiles.clamp(2, 24);
            let cols = if n >= 8 { 4 } else { n.min(4) as u32 };
            let mut sheet = Box::new(ContactSheetSink::new(out_path, cols, 480, 270));
            for i in 0..n {
                let f = ((i * prepared.total_frames.saturating_sub(1)) / (n - 1).max(1))
                    .min(prepared.total_frames.saturating_sub(1));
                let clk = base_clock.at_frame(f);
                let audio = *prepared.audio_timeline.frame_at(f);
                let plan = prepared.eval_frame(clk);
                let rendered = renderer
                    .render_frame(clk, &audio, &plan)
                    .map_err(|e| e.to_string())?;
                sheet.push_frame(rendered).map_err(|e| e.to_string())?;
            }
            sheet.finish().map_err(|e| e.to_string())?;
            return Ok(SnapshotResult {
                output_path: out_path.to_string_lossy().replace('\\', "/"),
                width: cols * 480,
                height: (n as u32).div_ceil(cols) * 270,
                frames_rendered: n,
                wall_ms: (t0.elapsed().as_secs_f64() * 10000.0).round() / 10.0,
                adapter: adapter_name,
            });
        }

        let target_f = if let Some(f) = frame_idx {
            f.min(prepared.total_frames.saturating_sub(1))
        } else if let Some(sec) = time_sec {
            prepared
                .fps
                .seconds_to_frame(sec.max(0.0))
                .min(prepared.total_frames.saturating_sub(1))
        } else {
            prepared.total_frames / 3
        };
        let clk = base_clock.at_frame(target_f);
        let audio = *prepared.audio_timeline.frame_at(target_f);
        let plan = prepared.eval_frame(clk);
        let rendered = renderer
            .render_frame(clk, &audio, &plan)
            .map_err(|e| e.to_string())?;
        write_png(out_path, rendered.width, rendered.height, &rendered.rgba8)
            .map_err(|e| e.to_string())?;

        Ok(SnapshotResult {
            output_path: out_path.to_string_lossy().replace('\\', "/"),
            width: rendered.width,
            height: rendered.height,
            frames_rendered: 1,
            wall_ms: (t0.elapsed().as_secs_f64() * 10000.0).round() / 10.0,
            adapter: adapter_name,
        })
    }

    pub(crate) fn render_video(
        &mut self,
        project_path: &Path,
        out_mp4: &Path,
        speed: EncodeSpeed,
        override_size: Option<(u32, u32)>,
    ) -> Result<RenderVideoResult, String> {
        let spec = load_project(project_path).map_err(|e| e.to_string())?;
        let base_dir = project_path.parent().unwrap_or_else(|| Path::new("."));
        let prepared =
            PreparedProject::prepare(spec, base_dir, override_size).map_err(|e| e.to_string())?;
        let base_clock = prepared.base_clock().map_err(|e| e.to_string())?;
        let width = prepared.spec.width;
        let height = prepared.spec.height;
        let total_frames = prepared.total_frames;

        if let Some(parent) = out_mp4.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let wav_path = out_mp4.with_extension("soundtrack.tmp.wav");
        prepared
            .audio_track
            .write_wav_16bit(&wav_path)
            .map_err(|e| e.to_string())?;

        let renderer = self.renderer()?;
        let adapter_name = renderer.ctx.report.name.clone();

        // Bit-exact determinism verification on midpoint frame
        let mid_f = total_frames / 2;
        let mid_clk = base_clock.at_frame(mid_f);
        let mid_aud = *prepared.audio_timeline.frame_at(mid_f);
        let mid_plan = prepared.eval_frame(mid_clk);
        let det_a = renderer
            .render_frame(mid_clk, &mid_aud, &mid_plan)
            .map_err(|e| e.to_string())?;
        let det_b = renderer
            .render_frame(mid_clk, &mid_aud, &mid_plan)
            .map_err(|e| e.to_string())?;
        let det_diff = diff_rgba8(&det_a.rgba8, &det_b.rgba8).map_err(|e| e.to_string())?;

        let mut encoder = HardwareVideoEncoder::start(VideoEncodeConfig {
            output_path: out_mp4.to_path_buf(),
            width,
            height,
            fps: prepared.fps,
            codec: VideoCodec::AutoH264,
            speed,
            bitrate_kbps: if width >= 3840 { 45_000 } else { 20_000 },
            audio_path: Some(wav_path.clone()),
        })
        .map_err(|e| e.to_string())?;
        let recycle_rx = encoder.recycle_receiver().clone();

        let t0 = Instant::now();
        renderer
            .render_sequence_nv12_pipelined(
                base_clock,
                0,
                total_frames,
                &prepared,
                |f| *prepared.audio_timeline.frame_at(f),
                |sec| prepared.lyrics.at_seconds(sec),
                &mut encoder,
                &recycle_rx,
            )
            .map_err(|e| e.to_string())?;
        let encode = encoder.finish_with_report().map_err(|e| e.to_string())?;
        let wall = t0.elapsed().as_secs_f64();
        let _ = std::fs::remove_file(&wav_path);

        Ok(RenderVideoResult {
            output_path: out_mp4.to_string_lossy().replace('\\', "/"),
            width,
            height,
            fps: prepared.fps.as_f64(),
            total_frames,
            wall_seconds: (wall * 1000.0).round() / 1000.0,
            render_fps: ((total_frames as f64 / wall.max(1e-6)) * 10.0).round() / 10.0,
            determinism_max_diff: det_diff.max_channel_diff,
            audio_pre_lufs: (prepared.loudness.pre_lufs * 10.0).round() / 10.0,
            audio_post_lufs: (prepared.loudness.post_lufs * 10.0).round() / 10.0,
            audio_true_peak: (prepared.loudness.true_peak * 1000.0).round() / 1000.0,
            beat_peak_count: prepared.beat_peaks.len(),
            encode,
            adapter: adapter_name,
        })
    }
}
