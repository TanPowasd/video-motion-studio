//! Lightweight edit proxy video generation via `vmotion-media` FFmpeg (with `CREATE_NO_WINDOW`)
//! and deterministic master/proxy playback path resolution.

use crate::error::NleError;
use crate::model::MediaPoolItem;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use vmotion_media::{probe_video, resolve_ffmpeg_path};

/// Windows `CREATE_NO_WINDOW` process creation flag preventing console window flashes.
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Metadata report produced after generating an edit proxy video file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProxyReport {
    /// Original master video path.
    pub source_path: String,
    /// Generated proxy video path.
    pub proxy_path: String,
    /// Resulting proxy video width in pixels.
    pub width: u32,
    /// Resulting proxy video height in pixels.
    pub height: u32,
    /// Probed proxy duration in seconds.
    pub duration_sec: f64,
    /// Output proxy file size in bytes.
    pub file_bytes: u64,
}

/// Resolve the active playback path for a `MediaPoolItem`.
///
/// When `use_proxies` is `true` and `item.proxy_path` is a non-empty string, returns the proxy
/// path for instant timeline scrubbing; otherwise returns the master `item.path`.
#[inline]
pub fn resolve_playback_media_path(item: &MediaPoolItem, use_proxies: bool) -> &str {
    if use_proxies
        && let Some(proxy) = item.proxy_path.as_deref()
        && !proxy.is_empty()
    {
        return proxy;
    }
    &item.path
}

/// Resolve the playback path while verifying that a configured proxy file actually exists on disk,
/// gracefully falling back to the master path when the proxy is missing.
#[inline]
pub fn resolve_existing_playback_media_path(item: &MediaPoolItem, use_proxies: bool) -> &str {
    if use_proxies
        && let Some(proxy) = item.proxy_path.as_deref()
        && !proxy.is_empty()
        && Path::new(proxy).exists()
    {
        return proxy;
    }
    &item.path
}

/// Compute a deterministic proxy output path inside `cache_dir` for `src_path` at `max_height`.
pub fn default_proxy_path(
    src_path: impl AsRef<Path>,
    cache_dir: impl AsRef<Path>,
    max_height: u32,
) -> PathBuf {
    let stem = src_path
        .as_ref()
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("clip");
    let h = max_height.max(64);
    cache_dir.as_ref().join(format!("{stem}_proxy_{h}p.mp4"))
}

/// Generate a fast-scrubbing low-latency edit proxy video at most `max_height` pixels tall
/// using `vmotion-media`'s resolved FFmpeg binary (`CREATE_NO_WINDOW`, short GOP `-g 15`,
/// even-width aspect-preserving scale, `libx264 -preset ultrafast`).
pub fn generate_proxy_video(
    src_path: impl AsRef<Path>,
    proxy_path: impl AsRef<Path>,
    max_height: u32,
) -> Result<ProxyReport, NleError> {
    let src = src_path.as_ref();
    let dst = proxy_path.as_ref();

    if !src.exists() {
        return Err(NleError::Io(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("source video not found: {}", src.display()),
        )));
    }
    let target_h = max_height.clamp(64, 4320) & !1;
    if let Some(parent) = dst.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }

    let ffmpeg = resolve_ffmpeg_path();
    let scale_filter = format!("scale=-2:'min(ih,{target_h})'");

    let mut cmd = Command::new(&ffmpeg);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let output = cmd
        .args([
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-i",
        ])
        .arg(src)
        .args([
            "-vf",
            &scale_filter,
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-crf",
            "24",
            "-g",
            "15",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-b:a",
            "128k",
            "-movflags",
            "+faststart",
        ])
        .arg(dst)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(NleError::Media(vmotion_media::MediaError::Encoder(
            format!("proxy transcode failed: {}", stderr.trim()),
        )));
    }

    let file_bytes = std::fs::metadata(dst)?.len();
    let probed = probe_video(dst)?;

    Ok(ProxyReport {
        source_path: src.to_string_lossy().into_owned(),
        proxy_path: dst.to_string_lossy().into_owned(),
        width: probed.width,
        height: probed.height,
        duration_sec: probed.duration_sec,
        file_bytes,
    })
}
