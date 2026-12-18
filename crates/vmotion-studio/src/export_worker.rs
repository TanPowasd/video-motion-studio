//! Non-blocking background export worker streaming [`HostEvent::ExportProgress`] without
//! stalling the interactive `winit` + `wgpu` UI loop.

use crate::ipc_types::{ExportJobConfigUi, ExportProgressEventUi, HostEvent};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use vmotion_gpu::GpuPreference;
use vmotion_media::{EncodeSpeed, VideoCodec};
use vmotion_service::{
    ExportRequest, ExportTarget, TrustManager, UnifiedProjectService, normalize_slash_path,
};

static EXPORT_JOB_SEQ: AtomicU64 = AtomicU64::new(1);

/// Spawn an asynchronous background export job and return its deterministic `job_id`.
///
/// Progress and completion/error states are pushed to `event_tx` as [`HostEvent::ExportProgress`]
/// plus a final [`HostEvent::Toast`].
pub fn spawn_export_job(
    entry_path: PathBuf,
    project_dir: PathBuf,
    trust_manager: TrustManager,
    config: ExportJobConfigUi,
    event_tx: Sender<HostEvent>,
) -> String {
    let seq = EXPORT_JOB_SEQ.fetch_add(1, Ordering::Relaxed);
    let job_id = format!("exp-{seq:04}");
    let job_id_bg = job_id.clone();

    let _ = event_tx.send(HostEvent::ExportProgress(ExportProgressEventUi {
        job_id: job_id.clone(),
        status: "running".to_owned(),
        progress: 0.08,
        encoder_used: Some(config.target.to_ascii_uppercase()),
        message: format!("Preparing {} export…", config.target),
        output_path: None,
        determinism_max_diff: None,
    }));

    std::thread::spawn(move || {
        run_export_worker(
            job_id_bg,
            entry_path,
            project_dir,
            trust_manager,
            config,
            event_tx,
        );
    });

    job_id
}

fn run_export_worker(
    job_id: String,
    entry_path: PathBuf,
    project_dir: PathBuf,
    trust_manager: TrustManager,
    config: ExportJobConfigUi,
    tx: Sender<HostEvent>,
) {
    let mut service =
        UnifiedProjectService::with_config(trust_manager, GpuPreference::HighPerformance);
    if let Err(err) = service.open(&entry_path, None) {
        send_export_error(&tx, &job_id, format!("Failed to open project for export: {err}"));
        return;
    }

    let out_path = resolve_output_path(&project_dir, &config.output_path);
    let _ = tx.send(HostEvent::ExportProgress(ExportProgressEventUi {
        job_id: job_id.clone(),
        status: "running".to_owned(),
        progress: 0.30,
        encoder_used: Some(config.target.to_ascii_uppercase()),
        message: format!("Exporting to {}…", normalize_slash_path(&out_path)),
        output_path: None,
        determinism_max_diff: None,
    }));

    let result = match config.target.to_ascii_lowercase().as_str() {
        "mp4" => {
            let codec = match config.codec.as_deref() {
                Some("hevc_hw") => VideoCodec::AutoHevc,
                Some("av1_hw") => VideoCodec::AutoAv1,
                Some("libx264") => VideoCodec::SoftwareX264,
                _ => VideoCodec::AutoH264,
            };
            let speed = match config.speed_preset.as_deref() {
                Some("fast") => EncodeSpeed::Fast,
                Some("quality") => EncodeSpeed::Quality,
                _ => EncodeSpeed::Balanced,
            };
            service.export(ExportRequest {
                output_path: out_path.clone(),
                target: ExportTarget::Mp4 {
                    codec,
                    speed,
                    bitrate_kbps: 18_000,
                    start_sec: None,
                    end_sec: None,
                    width: config.width,
                    height: config.height,
                },
            })
        }
        "glb" => service.export(ExportRequest {
            output_path: out_path.clone(),
            target: ExportTarget::Glb {
                generate_blender_py: config.include_blender_py.unwrap_or(true),
                render_engine: Some("CYCLES".to_owned()),
            },
        }),
        "music" => {
            let wav_res = service.export(ExportRequest {
                output_path: out_path.clone(),
                target: ExportTarget::Wav,
            });
            if wav_res.is_ok() {
                if config.include_midi.unwrap_or(true) {
                    let midi_path = out_path.with_extension("mid");
                    let _ = service.export(ExportRequest {
                        output_path: midi_path,
                        target: ExportTarget::Midi,
                    });
                }
                if config.include_stems.unwrap_or(false) {
                    let stems_dir = out_path
                        .parent()
                        .unwrap_or(&project_dir)
                        .join("stems");
                    let _ = service.export(ExportRequest {
                        output_path: stems_dir,
                        target: ExportTarget::Stems,
                    });
                }
            }
            wav_res
        }
        "nle" => {
            let target = match config.nle_format.as_deref() {
                Some("otio") => ExportTarget::Otio,
                _ => ExportTarget::Fcpxml,
            };
            service.export(ExportRequest {
                output_path: out_path.clone(),
                target,
            })
        }
        "snapshot" | "png" => service.export(ExportRequest {
            output_path: out_path.clone(),
            target: ExportTarget::Snapshot {
                time_sec: None,
                frame: Some(0),
                width: config.width,
                height: config.height,
            },
        }),
        other => {
            send_export_error(&tx, &job_id, format!("Unsupported export target '{other}'"));
            return;
        }
    };

    match result {
        Ok(res) => {
            let encoder_label = res
                .encoder_used
                .clone()
                .unwrap_or_else(|| res.kind.to_ascii_uppercase());
            let _ = tx.send(HostEvent::ExportProgress(ExportProgressEventUi {
                job_id,
                status: "done".to_owned(),
                progress: 1.0,
                encoder_used: Some(encoder_label),
                message: format!(
                    "Exported {} ({:.1} KB in {:.2}s)",
                    res.output_path,
                    (res.file_bytes as f64) / 1024.0,
                    res.wall_seconds
                ),
                output_path: Some(res.output_path.clone()),
                determinism_max_diff: res.determinism_max_diff,
            }));
            let _ = tx.send(HostEvent::toast(
                "info",
                format!("Export complete: {}", res.output_path),
            ));
        }
        Err(err) => {
            send_export_error(&tx, &job_id, format!("Export failed: {err}"));
        }
    }
}

fn send_export_error(tx: &Sender<HostEvent>, job_id: &str, message: String) {
    let _ = tx.send(HostEvent::ExportProgress(ExportProgressEventUi {
        job_id: job_id.to_owned(),
        status: "error".to_owned(),
        progress: 0.0,
        encoder_used: None,
        message: message.clone(),
        output_path: None,
        determinism_max_diff: None,
    }));
    let _ = tx.send(HostEvent::toast("error", message));
}

fn resolve_output_path(project_dir: &Path, raw: &str) -> PathBuf {
    let p = Path::new(raw);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        project_dir.join(p)
    }
}
