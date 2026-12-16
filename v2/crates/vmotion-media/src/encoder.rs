//! Pipelined hardware video encoder supporting:
//! 1. Zero-allocation GPU-packed BT.709 `NV12` pass-through (`Nv12FrameSink`, zero CPU color conversion!)
//! 2. `RGBA8` fallback (`FrameSink`) accelerated by Layer 0 C++20 AVX2 BT.709 `RGBA8 -> NV12`.

use crate::error::MediaError;
use crossbeam_channel::{Receiver, Sender, bounded};
use serde::{Deserialize, Serialize};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread::JoinHandle;
use vmotion_core::{FrameSink, Nv12FrameSink, Rational, RenderedFrame, RenderedNv12Frame};
use vmotion_native_cpp::rgba8_to_nv12_bt709;

/// Preferred video codec selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum VideoCodec {
    /// Automatic hardware-first H.264 (`h264_nvenc` -> `h264_qsv` -> `h264_amf` -> `libx264`).
    #[default]
    AutoH264,
    /// Hardware-first HEVC / H.265 (`hevc_nvenc` -> `libx265`).
    AutoHevc,
    /// Hardware-first AV1 (`av1_nvenc` -> `libsvtav1`).
    AutoAv1,
    /// Explicit software H.264 (`libx264`).
    SoftwareX264,
}

/// Hardware encoder speed vs compression efficiency tier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum EncodeSpeed {
    /// Fastest hardware throughput (`NVENC -preset p1`, zero lookahead, ideal for rapid AI iteration).
    Fast,
    /// Balanced speed and compression (`NVENC -preset p4`).
    #[default]
    Balanced,
    /// Maximum archival quality (`NVENC -preset p6 -tune hq`).
    Quality,
}

/// Configuration for `HardwareVideoEncoder`.
#[derive(Debug, Clone)]
pub struct VideoEncodeConfig {
    /// Output MP4/MKV path.
    pub output_path: PathBuf,
    /// Frame width in pixels (must be even for NV12 4:2:0).
    pub width: u32,
    /// Frame height in pixels (must be even for NV12 4:2:0).
    pub height: u32,
    /// Exact frame rate.
    pub fps: Rational,
    /// Desired codec family.
    pub codec: VideoCodec,
    /// Encoder speed/quality tier.
    pub speed: EncodeSpeed,
    /// Target bitrate in kbps (e.g. `20_000` for crisp 1080p60).
    pub bitrate_kbps: u32,
    /// Optional synchronized WAV/audio track muxed directly into the output container.
    pub audio_path: Option<PathBuf>,
}

/// Summary returned after encoding completes.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EncodeReport {
    /// Output file path.
    pub output_path: String,
    /// Resolved FFmpeg encoder name (e.g. `h264_nvenc` or `libx264`).
    pub encoder_name: String,
    /// Whether hardware acceleration was used.
    pub hardware: bool,
    /// Total frames written.
    pub frames_encoded: u64,
    /// Output file size in bytes.
    pub file_bytes: u64,
}

/// Probe locally available FFmpeg video encoders once.
pub fn probe_available_encoders() -> Vec<String> {
    let out = Command::new(ffmpeg_bin())
        .args(["-hide_banner", "-encoders"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output();
    let Ok(out) = out else {
        return Vec::new();
    };
    let text = String::from_utf8_lossy(&out.stdout);
    let mut found = Vec::new();
    for name in [
        "h264_nvenc",
        "hevc_nvenc",
        "av1_nvenc",
        "h264_qsv",
        "hevc_qsv",
        "h264_amf",
        "hevc_amf",
        "h264_videotoolbox",
        "libx264",
        "libx265",
    ] {
        if text.contains(name) {
            found.push(name.to_owned());
        }
    }
    found
}

fn select_encoder(codec: VideoCodec) -> (String, bool) {
    let available = probe_available_encoders();
    let candidates: &[(&str, bool)] = match codec {
        VideoCodec::AutoH264 => &[
            ("h264_nvenc", true),
            ("h264_qsv", true),
            ("h264_amf", true),
            ("h264_videotoolbox", true),
            ("libx264", false),
        ],
        VideoCodec::AutoHevc => &[
            ("hevc_nvenc", true),
            ("hevc_qsv", true),
            ("hevc_amf", true),
            ("libx265", false),
        ],
        VideoCodec::AutoAv1 => &[("av1_nvenc", true), ("libx264", false)],
        VideoCodec::SoftwareX264 => &[("libx264", false)],
    };
    for &(name, hw) in candidates {
        if available.iter().any(|a| a == name) {
            return (name.to_owned(), hw);
        }
    }
    ("libx264".to_owned(), false)
}

fn ffmpeg_bin() -> String {
    std::env::var("VMOTION_FFMPEG").unwrap_or_else(|_| "ffmpeg".to_owned())
}

enum EncodePayload {
    Rgba8(RenderedFrame),
    Nv12(RenderedNv12Frame),
}

/// Pipelined hardware video encoder running on a dedicated background thread with a recycled
/// NV12 buffer pool (ZERO per-frame host heap allocations when paired with GPU NV12 compute!).
pub struct HardwareVideoEncoder {
    tx: Option<Sender<EncodePayload>>,
    recycle_rx: Receiver<Vec<u8>>,
    worker: Option<JoinHandle<Result<EncodeReport, MediaError>>>,
    encoder_name: String,
    hardware: bool,
}

impl HardwareVideoEncoder {
    /// Spawn the pipelined encoder worker thread and pre-warm 6 recycled NV12 host buffers.
    pub fn start(config: VideoEncodeConfig) -> Result<Self, MediaError> {
        if config.width == 0
            || config.height == 0
            || (config.width & 1) != 0
            || (config.height & 1) != 0
        {
            return Err(MediaError::InvalidParam(format!(
                "video dimensions must be non-zero even numbers, got {}x{}",
                config.width, config.height
            )));
        }
        if let Some(parent) = config.output_path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }

        let (encoder_name, hardware) = select_encoder(config.codec);
        let encoder_clone = encoder_name.clone();
        let (tx, rx) = bounded::<EncodePayload>(6);
        let (recycle_tx, recycle_rx) = bounded::<Vec<u8>>(8);

        // Pre-warm 6 NV12 buffers so zero OS VirtualAlloc page faults occur during streaming!
        let nv12_len = ((config.width as usize) * (config.height as usize) * 3) / 2;
        for _ in 0..6 {
            let _ = recycle_tx.try_send(vec![0u8; nv12_len]);
        }

        let worker = std::thread::Builder::new()
            .name("vmotion-nvenc-worker".into())
            .spawn(move || run_encode_worker(config, encoder_clone, hardware, rx, recycle_tx))?;

        Ok(Self {
            tx: Some(tx),
            recycle_rx,
            worker: Some(worker),
            encoder_name,
            hardware,
        })
    }

    /// Borrow the recycled NV12 `Vec<u8>` buffer channel for zero-allocation GPU readback.
    #[inline]
    pub fn recycle_receiver(&self) -> &Receiver<Vec<u8>> {
        &self.recycle_rx
    }

    /// Selected encoder name (e.g. `h264_nvenc`).
    #[inline]
    pub fn encoder_name(&self) -> &str {
        &self.encoder_name
    }

    /// Whether hardware encoding is active.
    #[inline]
    pub fn is_hardware(&self) -> bool {
        self.hardware
    }

    /// Close frame channel, wait for encoder flush, and return the `EncodeReport`.
    pub fn finish_with_report(mut self) -> Result<EncodeReport, MediaError> {
        self.tx.take();
        let handle = self
            .worker
            .take()
            .ok_or_else(|| MediaError::Encoder("encoder already finished".into()))?;
        handle
            .join()
            .map_err(|_| MediaError::Encoder("encoder worker thread panicked".into()))?
    }
}

impl FrameSink for HardwareVideoEncoder {
    type Error = MediaError;

    fn push_frame(&mut self, frame: RenderedFrame) -> Result<(), Self::Error> {
        let tx = self
            .tx
            .as_ref()
            .ok_or_else(|| MediaError::Encoder("encoder already closed".into()))?;
        tx.send(EncodePayload::Rgba8(frame))
            .map_err(|_| MediaError::Encoder("encoder worker exited unexpectedly".into()))
    }

    fn finish(self: Box<Self>) -> Result<(), Self::Error> {
        let _report = self.finish_with_report()?;
        Ok(())
    }
}

impl Nv12FrameSink for HardwareVideoEncoder {
    type Error = MediaError;

    fn push_nv12(&mut self, frame: RenderedNv12Frame) -> Result<(), Self::Error> {
        let tx = self
            .tx
            .as_ref()
            .ok_or_else(|| MediaError::Encoder("encoder already closed".into()))?;
        tx.send(EncodePayload::Nv12(frame))
            .map_err(|_| MediaError::Encoder("encoder worker exited unexpectedly".into()))
    }
}

impl Drop for HardwareVideoEncoder {
    fn drop(&mut self) {
        self.tx.take();
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

fn run_encode_worker(
    config: VideoEncodeConfig,
    encoder_name: String,
    hardware: bool,
    rx: Receiver<EncodePayload>,
    recycle_tx: Sender<Vec<u8>>,
) -> Result<EncodeReport, MediaError> {
    let fps_arg = format!("{}/{}", config.fps.num, config.fps.den);
    let size_arg = format!("{}x{}", config.width, config.height);

    let mut cmd = Command::new(ffmpeg_bin());
    cmd.args([
        "-hide_banner",
        "-loglevel",
        "error",
        "-y",
        "-f",
        "rawvideo",
        "-pix_fmt",
        "nv12",
        "-s",
        &size_arg,
        "-r",
        &fps_arg,
        "-color_primaries",
        "bt709",
        "-color_trc",
        "bt709",
        "-colorspace",
        "bt709",
        "-color_range",
        "tv",
        "-i",
        "pipe:0",
    ]);

    if let Some(audio) = &config.audio_path {
        cmd.arg("-i").arg(audio);
    }

    cmd.args(["-c:v", &encoder_name]);
    if encoder_name.ends_with("_nvenc") {
        let br = format!("{}k", config.bitrate_kbps.max(2_000));
        let max_br = format!("{}k", (config.bitrate_kbps * 3 / 2).max(4_000));
        let preset = match config.speed {
            EncodeSpeed::Fast => "p1",
            EncodeSpeed::Balanced => "p4",
            EncodeSpeed::Quality => "p6",
        };
        cmd.args([
            "-preset", preset, "-rc", "vbr", "-cq", "19", "-b:v", &br, "-maxrate", &max_br,
            "-bufsize", &max_br, "-pix_fmt", "nv12",
        ]);
        if config.speed == EncodeSpeed::Quality {
            cmd.args(["-tune", "hq"]);
        } else if config.speed == EncodeSpeed::Fast {
            cmd.args(["-zerolatency", "1", "-bf", "0"]);
        }
    } else if encoder_name == "libx264" {
        let preset = match config.speed {
            EncodeSpeed::Fast => "ultrafast",
            EncodeSpeed::Balanced => "fast",
            EncodeSpeed::Quality => "medium",
        };
        cmd.args(["-preset", preset, "-crf", "17", "-pix_fmt", "yuv420p"]);
    } else {
        let br = format!("{}k", config.bitrate_kbps.max(2_000));
        cmd.args(["-b:v", &br, "-pix_fmt", "yuv420p"]);
    }

    if config.audio_path.is_some() {
        cmd.args(["-c:a", "aac", "-b:a", "192k", "-shortest"]);
    }

    cmd.args([
        "-movflags",
        "+faststart",
        "-color_primaries",
        "bt709",
        "-color_trc",
        "bt709",
        "-colorspace",
        "bt709",
    ]);
    cmd.arg(&config.output_path);

    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| MediaError::Encoder(format!("failed to spawn ffmpeg: {e}")))?;

    let stdin = child
        .stdin
        .take()
        .ok_or_else(|| MediaError::Encoder("failed to capture ffmpeg stdin".into()))?;
    let mut writer = BufWriter::with_capacity(4 * 1024 * 1024, stdin);

    let y_bytes = (config.width as usize) * (config.height as usize);
    let expected_nv12 = y_bytes + y_bytes / 2;
    let mut scratch_nv12 = Vec::new();
    let mut frames_encoded = 0u64;

    for payload in rx {
        match payload {
            EncodePayload::Nv12(frame) => {
                if frame.width != config.width
                    || frame.height != config.height
                    || frame.nv12.len() != expected_nv12
                {
                    return Err(MediaError::InvalidParam(format!(
                        "NV12 frame {} size mismatch",
                        frame.frame
                    )));
                }
                writer.write_all(&frame.nv12)?;
                // Return buffer to pool for zero-allocation reuse!
                let _ = recycle_tx.try_send(frame.nv12);
            }
            EncodePayload::Rgba8(frame) => {
                if frame.width != config.width || frame.height != config.height {
                    return Err(MediaError::InvalidParam(format!(
                        "frame {} dimensions {}x{} do not match encoder {}x{}",
                        frame.frame, frame.width, frame.height, config.width, config.height
                    )));
                }
                if scratch_nv12.len() != expected_nv12 {
                    scratch_nv12.resize(expected_nv12, 0);
                }
                let (y_plane, uv_plane) = scratch_nv12.split_at_mut(y_bytes);
                rgba8_to_nv12_bt709(
                    &frame.rgba8,
                    frame.width,
                    frame.height,
                    frame.width * 4,
                    y_plane,
                    uv_plane,
                    false,
                )?;
                writer.write_all(&scratch_nv12)?;
            }
        }
        frames_encoded += 1;
    }

    writer.flush()?;
    drop(writer);

    let output = child.wait_with_output()?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(MediaError::Encoder(format!(
            "{encoder_name} exited with {}: {}",
            output.status,
            stderr.trim()
        )));
    }

    let file_bytes = std::fs::metadata(&config.output_path)
        .map(|m| m.len())
        .unwrap_or(0);

    Ok(EncodeReport {
        output_path: display_path(&config.output_path),
        encoder_name,
        hardware,
        frames_encoded,
        file_bytes,
    })
}

fn display_path(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}
