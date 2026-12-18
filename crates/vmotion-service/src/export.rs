//! Unified artifact exporter (`mp4`, `glb` + `blender_py`, `midi`, `stems`, `wav`, `fcpxml`,
//! `otio`, `snapshot`, `contact_sheet`).

pub use crate::doctor::{DoctorReport, FontDoctorReport, doctor_report};

use crate::error::{ServiceError, ServiceResult};
use crate::journal::{atomic_write_text, normalize_slash_path};
use crate::session::ProjectSession;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Instant;
use vmotion_audio::AudioTrack;
use vmotion_core::{FrameSink, Nv12FrameSink};
use vmotion_gpu::GpuRenderer;
use vmotion_media::{
    ContactSheetSink, EncodeSpeed, HardwareVideoEncoder, VideoCodec, VideoEncodeConfig, write_png,
};
use vmotion_model3d::{
    BlenderExportOptions, compile_model3d, export_glb,
    generate_blender_import_script_with_options,
};
use vmotion_music::{export_midi, render_song};
use vmotion_native_cpp::diff_rgba8;
use vmotion_nle::{export_fcpxml, export_otio};

/// Export target specification consumed by [`export_artifact`].
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "format", rename_all = "snake_case")]
pub enum ExportTarget {
    /// Hardware-accelerated (with automatic software fallback) MP4 video + synchronized AAC audio.
    Mp4 {
        /// Codec family (`AutoH264`, `AutoHevc`, `AutoAv1`, `SoftwareX264`).
        #[serde(default)]
        codec: VideoCodec,
        /// Speed/quality preset (`Fast`, `Balanced`, `Quality`).
        #[serde(default)]
        speed: EncodeSpeed,
        /// Target video bitrate in kbps (`18_000` default).
        #[serde(default = "default_bitrate")]
        bitrate_kbps: u32,
        /// Optional range start timestamp in seconds.
        #[serde(default)]
        start_sec: Option<f64>,
        /// Optional range end timestamp in seconds.
        #[serde(default)]
        end_sec: Option<f64>,
        /// Optional output width override (forced even, >= 64).
        #[serde(default)]
        width: Option<u32>,
        /// Optional output height override (forced even, >= 64).
        #[serde(default)]
        height: Option<u32>,
    },
    /// Lossless glTF 2.0 binary (`.glb`) for Blender, optionally generating `import_to_blender.py`.
    Glb {
        /// When `true`, writes a sibling `import_to_blender.py` scene setup script next to the `.glb`.
        #[serde(default)]
        generate_blender_py: bool,
        /// Blender render engine (`"CYCLES"` or `"EEVEE"`).
        #[serde(default)]
        render_engine: Option<String>,
    },
    /// Standalone Blender 4.x Python import script referencing `glb_filename`.
    BlenderPy {
        /// Relative or absolute `.glb` path embedded in the generated `.py` script.
        glb_filename: String,
        /// Blender render engine (`"CYCLES"` or `"EEVEE"`).
        #[serde(default)]
        render_engine: Option<String>,
    },
    /// Standard MIDI File (`.mid`, SMF Format 1) exported from `vmotion-music`.
    Midi,
    /// Per-channel stereo WAV stems written into `output_path` directory (`<channel_id>.wav`).
    Stems,
    /// Mastered 16-bit stereo WAV soundtrack.
    Wav,
    /// Final Cut Pro XML v1.10 (`.fcpxml`) interchange file.
    Fcpxml,
    /// OpenTimelineIO (`.otio` JSON) interchange file.
    Otio,
    /// Single high-resolution RGBA8 PNG frame capture.
    Snapshot {
        /// Optional timestamp in seconds (ignored when `frame` is set).
        #[serde(default)]
        time_sec: Option<f64>,
        /// Optional exact 0-based frame index.
        #[serde(default)]
        frame: Option<u64>,
        /// Optional width override.
        #[serde(default)]
        width: Option<u32>,
        /// Optional height override.
        #[serde(default)]
        height: Option<u32>,
    },
    /// Multi-frame visual inspection contact-sheet PNG grid.
    ContactSheet {
        /// Number of frames sampled across the timeline (`2..=24`).
        #[serde(default = "default_sheet_count")]
        count: u32,
        /// Grid column count (`1..=8`).
        #[serde(default = "default_sheet_cols")]
        cols: u32,
        /// Tile width in pixels (`480` default).
        #[serde(default = "default_tile_w")]
        tile_width: u32,
        /// Tile height in pixels (`270` default).
        #[serde(default = "default_tile_h")]
        tile_height: u32,
    },
}

fn default_bitrate() -> u32 {
    18_000
}
fn default_sheet_count() -> u32 {
    8
}
fn default_sheet_cols() -> u32 {
    4
}
fn default_tile_w() -> u32 {
    480
}
fn default_tile_h() -> u32 {
    270
}

/// Unified export request passed to [`export_artifact`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportRequest {
    /// Target file path (or target directory path when `target == ExportTarget::Stems`).
    pub output_path: PathBuf,
    /// Export format and options.
    pub target: ExportTarget,
}

/// Structured result returned by [`export_artifact`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportResult {
    /// Export format label (`"mp4"`, `"glb"`, `"blender_py"`, `"midi"`, `"stems"`, `"wav"`, `"fcpxml"`, `"otio"`, `"snapshot"`, `"contact_sheet"`).
    pub kind: String,
    /// Primary normalized output path.
    pub output_path: String,
    /// Any additional sibling or stem files generated (e.g. `import_to_blender.py` or `<stem>.wav`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extra_outputs: Vec<String>,
    /// Total written file size in bytes.
    pub file_bytes: u64,
    /// Wall-clock duration in seconds.
    pub wall_seconds: f64,
    /// Number of GPU frames rendered (0 for non-video exports).
    pub frames_rendered: u64,
    /// Achieved end-to-end frames per second (0.0 for non-video exports).
    pub render_fps: f64,
    /// Optional midpoint bit-exact determinism verification drift (`0` = bit-exact).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub determinism_max_diff: Option<u32>,
    /// Resolved FFmpeg encoder name (for MP4 exports).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encoder_used: Option<String>,
    /// Whether hardware video encoding was active (for MP4 exports).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hardware_encoded: Option<bool>,
    /// Active GPU adapter name when GPU rendering was used.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adapter: Option<String>,
}

/// Execute any supported Vmotion v2 export through one unified dispatcher.
pub fn export_artifact(
    session: &mut ProjectSession,
    renderer: Option<&mut GpuRenderer>,
    req: ExportRequest,
) -> ServiceResult<ExportResult> {
    let t0 = Instant::now();
    match req.target {
        ExportTarget::Mp4 {
            codec,
            speed,
            bitrate_kbps,
            start_sec,
            end_sec,
            width,
            height,
        } => {
            let gpu = renderer.ok_or_else(|| {
                ServiceError::InvalidInput("MP4 export requires an initialized GpuRenderer".into())
            })?;
            export_mp4(
                session,
                gpu,
                &req.output_path,
                codec,
                speed,
                bitrate_kbps,
                start_sec,
                end_sec,
                width,
                height,
                t0,
            )
        }
        ExportTarget::Glb {
            generate_blender_py,
            render_engine,
        } => {
            let spec = session.active().resolve_model3d_spec()?.ok_or_else(|| {
                ServiceError::NotFound(
                    "active project contains no Model3D specification to export as .glb".into(),
                )
            })?;
            let compiled = compile_model3d(&spec)?;
            let bytes = export_glb(&compiled, &req.output_path)? as u64;
            let mut extra_outputs = Vec::new();
            if generate_blender_py {
                let glb_name = req
                    .output_path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("model.glb")
                    .to_owned();
                let py_path = req
                    .output_path
                    .parent()
                    .filter(|p| !p.as_os_str().is_empty())
                    .unwrap_or_else(|| Path::new("."))
                    .join("import_to_blender.py");
                let opts = BlenderExportOptions {
                    glb_path: glb_name,
                    render_engine: render_engine.unwrap_or_else(|| "CYCLES".to_owned()),
                    hdri_path: None,
                    fps: session.active().fps().as_f64().round().clamp(12.0, 120.0) as u32,
                };
                let py_code = generate_blender_import_script_with_options(&spec, &opts);
                atomic_write_text(&py_path, &py_code)?;
                extra_outputs.push(normalize_slash_path(&py_path));
            }
            Ok(ExportResult {
                kind: "glb".to_owned(),
                output_path: normalize_slash_path(&req.output_path),
                extra_outputs,
                file_bytes: bytes,
                wall_seconds: t0.elapsed().as_secs_f64(),
                frames_rendered: 0,
                render_fps: 0.0,
                determinism_max_diff: None,
                encoder_used: None,
                hardware_encoded: None,
                adapter: None,
            })
        }
        ExportTarget::BlenderPy {
            glb_filename,
            render_engine,
        } => {
            let spec = session.active().resolve_model3d_spec()?.ok_or_else(|| {
                ServiceError::NotFound(
                    "active project contains no Model3D specification for Blender script".into(),
                )
            })?;
            let opts = BlenderExportOptions {
                glb_path: glb_filename,
                render_engine: render_engine.unwrap_or_else(|| "CYCLES".to_owned()),
                hdri_path: None,
                fps: session.active().fps().as_f64().round().clamp(12.0, 120.0) as u32,
            };
            let py_code = generate_blender_import_script_with_options(&spec, &opts);
            atomic_write_text(&req.output_path, &py_code)?;
            Ok(ExportResult {
                kind: "blender_py".to_owned(),
                output_path: normalize_slash_path(&req.output_path),
                extra_outputs: Vec::new(),
                file_bytes: py_code.len() as u64,
                wall_seconds: t0.elapsed().as_secs_f64(),
                frames_rendered: 0,
                render_fps: 0.0,
                determinism_max_diff: None,
                encoder_used: None,
                hardware_encoded: None,
                adapter: None,
            })
        }
        ExportTarget::Midi => {
            let song = session.active().resolve_music_song()?.ok_or_else(|| {
                ServiceError::NotFound(
                    "active project contains no MusicSongSpec to export as .mid".into(),
                )
            })?;
            export_midi(&song, &req.output_path)?;
            let bytes = std::fs::metadata(&req.output_path).map(|m| m.len()).unwrap_or(0);
            Ok(ExportResult {
                kind: "midi".to_owned(),
                output_path: normalize_slash_path(&req.output_path),
                extra_outputs: Vec::new(),
                file_bytes: bytes,
                wall_seconds: t0.elapsed().as_secs_f64(),
                frames_rendered: 0,
                render_fps: 0.0,
                determinism_max_diff: None,
                encoder_used: None,
                hardware_encoded: None,
                adapter: None,
            })
        }
        ExportTarget::Stems => {
            let song = session.active().resolve_music_song()?.ok_or_else(|| {
                ServiceError::NotFound(
                    "active project contains no MusicSongSpec to export audio stems".into(),
                )
            })?;
            let rendered = render_song(&song, session.project_dir(), 48_000)?;
            let stem_paths = rendered.write_stems_wav(&req.output_path)?;
            let mut total_bytes = 0u64;
            let extra_outputs: Vec<String> = stem_paths
                .iter()
                .map(|p| {
                    total_bytes += std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
                    normalize_slash_path(p)
                })
                .collect();
            Ok(ExportResult {
                kind: "stems".to_owned(),
                output_path: normalize_slash_path(&req.output_path),
                extra_outputs,
                file_bytes: total_bytes,
                wall_seconds: t0.elapsed().as_secs_f64(),
                frames_rendered: 0,
                render_fps: 0.0,
                determinism_max_diff: None,
                encoder_used: None,
                hardware_encoded: None,
                adapter: None,
            })
        }
        ExportTarget::Wav => {
            if let Some(parent) = req.output_path.parent()
                && !parent.as_os_str().is_empty()
            {
                std::fs::create_dir_all(parent)?;
            }
            session.active().audio_track().write_wav_16bit(&req.output_path)?;
            let bytes = std::fs::metadata(&req.output_path).map(|m| m.len()).unwrap_or(0);
            Ok(ExportResult {
                kind: "wav".to_owned(),
                output_path: normalize_slash_path(&req.output_path),
                extra_outputs: Vec::new(),
                file_bytes: bytes,
                wall_seconds: t0.elapsed().as_secs_f64(),
                frames_rendered: 0,
                render_fps: 0.0,
                determinism_max_diff: None,
                encoder_used: None,
                hardware_encoded: None,
                adapter: None,
            })
        }
        ExportTarget::Fcpxml => {
            let seq = session.active().resolve_nle_sequence()?.ok_or_else(|| {
                ServiceError::NotFound(
                    "active project contains no NleSequenceSpec to export as .fcpxml".into(),
                )
            })?;
            let xml = export_fcpxml(&seq)?;
            atomic_write_text(&req.output_path, &xml)?;
            Ok(ExportResult {
                kind: "fcpxml".to_owned(),
                output_path: normalize_slash_path(&req.output_path),
                extra_outputs: Vec::new(),
                file_bytes: xml.len() as u64,
                wall_seconds: t0.elapsed().as_secs_f64(),
                frames_rendered: 0,
                render_fps: 0.0,
                determinism_max_diff: None,
                encoder_used: None,
                hardware_encoded: None,
                adapter: None,
            })
        }
        ExportTarget::Otio => {
            let seq = session.active().resolve_nle_sequence()?.ok_or_else(|| {
                ServiceError::NotFound(
                    "active project contains no NleSequenceSpec to export as .otio".into(),
                )
            })?;
            let otio = export_otio(&seq)?;
            atomic_write_text(&req.output_path, &otio)?;
            Ok(ExportResult {
                kind: "otio".to_owned(),
                output_path: normalize_slash_path(&req.output_path),
                extra_outputs: Vec::new(),
                file_bytes: otio.len() as u64,
                wall_seconds: t0.elapsed().as_secs_f64(),
                frames_rendered: 0,
                render_fps: 0.0,
                determinism_max_diff: None,
                encoder_used: None,
                hardware_encoded: None,
                adapter: None,
            })
        }
        ExportTarget::Snapshot {
            time_sec,
            frame,
            width,
            height,
        } => {
            let gpu = renderer.ok_or_else(|| {
                ServiceError::InvalidInput("snapshot export requires an initialized GpuRenderer".into())
            })?;
            let mut base_clock = session.active().base_clock()?;
            if let (Some(w), Some(h)) = (width, height) {
                base_clock.width = w.max(64) & !1;
                base_clock.height = h.max(64) & !1;
            }
            let total = session.active().total_frames().max(1);
            let target_frame = if let Some(f) = frame {
                f.min(total - 1)
            } else if let Some(ts) = time_sec {
                base_clock.fps.seconds_to_frame(ts.max(0.0)).min(total - 1)
            } else {
                total / 2
            };
            let clock = base_clock.at_frame(target_frame);
            let audio = *session.active().audio_timeline().frame_at(target_frame);
            let (plan, _) = session.eval_frame(clock)?;
            let rendered = gpu.render_frame(clock, &audio, &plan)?;
            write_png(&req.output_path, rendered.width, rendered.height, &rendered.rgba8)?;
            let bytes = std::fs::metadata(&req.output_path).map(|m| m.len()).unwrap_or(0);
            let wall = t0.elapsed().as_secs_f64();
            Ok(ExportResult {
                kind: "snapshot".to_owned(),
                output_path: normalize_slash_path(&req.output_path),
                extra_outputs: Vec::new(),
                file_bytes: bytes,
                wall_seconds: wall,
                frames_rendered: 1,
                render_fps: if wall > 1e-6 { 1.0 / wall } else { 0.0 },
                determinism_max_diff: None,
                encoder_used: None,
                hardware_encoded: None,
                adapter: Some(gpu.ctx.report.name.clone()),
            })
        }
        ExportTarget::ContactSheet {
            count,
            cols,
            tile_width,
            tile_height,
        } => {
            let gpu = renderer.ok_or_else(|| {
                ServiceError::InvalidInput(
                    "contact_sheet export requires an initialized GpuRenderer".into(),
                )
            })?;
            let base_clock = session.active().base_clock()?;
            let total = session.active().total_frames().max(1);
            let n = u64::from(count.clamp(2, 24)).min(total);
            let mut sheet = Box::new(ContactSheetSink::new(
                &req.output_path,
                cols.clamp(1, 8),
                tile_width.clamp(64, 1920),
                tile_height.clamp(64, 1080),
            ));
            for i in 0..n {
                let f = if n <= 1 {
                    0
                } else {
                    (i * total.saturating_sub(1)) / (n - 1)
                };
                let clock = base_clock.at_frame(f);
                let audio = *session.active().audio_timeline().frame_at(f);
                let (plan, _) = session.eval_frame(clock)?;
                let rendered = gpu.render_frame(clock, &audio, &plan)?;
                sheet.push_frame(rendered)?;
            }
            sheet.finish()?;
            let bytes = std::fs::metadata(&req.output_path).map(|m| m.len()).unwrap_or(0);
            let wall = t0.elapsed().as_secs_f64();
            Ok(ExportResult {
                kind: "contact_sheet".to_owned(),
                output_path: normalize_slash_path(&req.output_path),
                extra_outputs: Vec::new(),
                file_bytes: bytes,
                wall_seconds: wall,
                frames_rendered: n,
                render_fps: if wall > 1e-6 { n as f64 / wall } else { 0.0 },
                determinism_max_diff: None,
                encoder_used: None,
                hardware_encoded: None,
                adapter: Some(gpu.ctx.report.name.clone()),
            })
        }
    }
}

struct TempFileCleanup(PathBuf);
impl Drop for TempFileCleanup {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[allow(clippy::too_many_arguments)]
fn export_mp4(
    session: &mut ProjectSession,
    gpu: &mut GpuRenderer,
    output_path: &Path,
    codec: VideoCodec,
    speed: EncodeSpeed,
    bitrate_kbps: u32,
    start_sec: Option<f64>,
    end_sec: Option<f64>,
    width: Option<u32>,
    height: Option<u32>,
    t0: Instant,
) -> ServiceResult<ExportResult> {
    let mut base_clock = session.active().base_clock()?;
    if let Some(w) = width {
        base_clock.width = w.max(64) & !1;
    }
    if let Some(h) = height {
        base_clock.height = h.max(64) & !1;
    }
    let total = session.active().total_frames().max(1);
    let start_frame = start_sec
        .map(|s| base_clock.fps.seconds_to_frame(s.max(0.0)))
        .unwrap_or(0)
        .min(total.saturating_sub(1));
    let end_frame_excl = end_sec
        .map(|e| base_clock.fps.seconds_to_frame(e.max(0.0)).max(start_frame + 1))
        .unwrap_or(total)
        .min(total);
    let frames_to_render = end_frame_excl.saturating_sub(start_frame).max(1);

    // Slice & write temporary 16-bit WAV audio if signal is present
    let _audio_guard: Option<TempFileCleanup>;
    let audio_path = {
        let track = session.active().audio_track();
        let has_signal = track.samples.iter().any(|&s| s.abs() > 1e-5);
        if has_signal {
            let start_s = base_clock.fps.frame_to_seconds(start_frame);
            let dur_s = base_clock.fps.frame_to_seconds(frames_to_render);
            let sliced = slice_audio_track(track, start_s, dur_s);
            let tmp_wav = output_path.with_extension(format!("{}.tmp.wav", std::process::id()));
            if let Some(parent) = tmp_wav.parent()
                && !parent.as_os_str().is_empty()
            {
                std::fs::create_dir_all(parent)?;
            }
            sliced.write_wav_16bit(&tmp_wav)?;
            _audio_guard = Some(TempFileCleanup(tmp_wav.clone()));
            Some(tmp_wav)
        } else {
            _audio_guard = None;
            None
        }
    };

    let mut enc = HardwareVideoEncoder::start(VideoEncodeConfig {
        output_path: output_path.to_path_buf(),
        width: base_clock.width,
        height: base_clock.height,
        fps: base_clock.fps,
        codec,
        speed,
        bitrate_kbps: bitrate_kbps.max(500),
        audio_path,
    })?;

    for f in start_frame..end_frame_excl {
        let clock = base_clock.at_frame(f);
        let audio = *session.active().audio_timeline().frame_at(f);
        let (plan, _) = session.eval_frame(clock)?;
        let nv12 = gpu.render_frame_nv12(clock, &audio, &plan)?;
        enc.push_nv12(nv12)?;
    }

    let report = enc.finish_with_report()?;

    // Midpoint determinism check
    let mid_f = start_frame + frames_to_render / 2;
    let mid_clock = base_clock.at_frame(mid_f);
    let mid_audio = *session.active().audio_timeline().frame_at(mid_f);
    let (plan_a, _) = session.eval_frame(mid_clock)?;
    let (plan_b, _) = session.eval_frame(mid_clock)?;
    let ra = gpu.render_frame(mid_clock, &mid_audio, &plan_a)?;
    let rb = gpu.render_frame(mid_clock, &mid_audio, &plan_b)?;
    let det_diff = diff_rgba8(&ra.rgba8, &rb.rgba8)?.max_channel_diff;

    let wall = t0.elapsed().as_secs_f64();
    Ok(ExportResult {
        kind: "mp4".to_owned(),
        output_path: report.output_path,
        extra_outputs: Vec::new(),
        file_bytes: report.file_bytes,
        wall_seconds: wall,
        frames_rendered: report.frames_encoded,
        render_fps: if wall > 1e-6 {
            report.frames_encoded as f64 / wall
        } else {
            0.0
        },
        determinism_max_diff: Some(det_diff),
        encoder_used: Some(report.encoder_name),
        hardware_encoded: Some(report.hardware),
        adapter: Some(gpu.ctx.report.name.clone()),
    })
}

fn slice_audio_track(track: &AudioTrack, start_sec: f64, duration_sec: f64) -> AudioTrack {
    let ch = usize::from(track.channels.max(1));
    let sr = f64::from(track.sample_rate.max(1));
    let start_frame = (start_sec.max(0.0) * sr).round() as usize;
    let count_frames = (duration_sec.max(0.05) * sr).round() as usize;
    let total_frames = track.num_frames();
    let mut out = vec![0.0f32; count_frames.saturating_mul(ch)];
    if start_frame < total_frames {
        let copy_frames = count_frames.min(total_frames - start_frame);
        let src_start = start_frame * ch;
        let copy_len = copy_frames * ch;
        if src_start + copy_len <= track.samples.len() {
            out[..copy_len].copy_from_slice(&track.samples[src_start..src_start + copy_len]);
        }
    }
    AudioTrack {
        sample_rate: track.sample_rate,
        channels: track.channels,
        samples: out,
    }
}
