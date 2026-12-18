//! Zero-dependency CLI argument and option parsing utilities.

use std::path::{Path, PathBuf};
use vmotion_media::{EncodeSpeed, VideoCodec};
use vmotion_service::InboxStatus;

/// Extract a string flag value supporting both `--flag value` and `--flag=value`.
pub(crate) fn flag_val_any(args: &[String], flags: &[&str]) -> Option<String> {
    let mut i = 0usize;
    while i < args.len() {
        let cur = args[i].as_str();
        for &flag in flags {
            if cur == flag {
                return args.get(i + 1).cloned();
            }
            if let Some(rest) = cur.strip_prefix(flag)
                && let Some(val) = rest.strip_prefix('=')
            {
                return Some(val.to_owned());
            }
        }
        i += 1;
    }
    None
}

/// Extract a single flag's string value (`--flag value` or `--flag=value`).
pub(crate) fn flag_val(args: &[String], flag: &str) -> Option<String> {
    flag_val_any(args, &[flag])
}

/// Return `true` when any of `flags` is present as an exact argument token.
pub(crate) fn has_flag_any(args: &[String], flags: &[&str]) -> bool {
    args.iter().any(|a| flags.contains(&a.as_str()))
}

/// Return `true` when `flag` is present in `args`.
pub(crate) fn has_flag(args: &[String], flag: &str) -> bool {
    has_flag_any(args, &[flag])
}

/// Collect positional arguments from `args`, skipping flags and values consumed by `value_flags`.
pub(crate) fn positional_args(args: &[String], value_flags: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < args.len() {
        let cur = args[i].as_str();
        if cur.starts_with('-') {
            if value_flags.contains(&cur) {
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }
        out.push(args[i].clone());
        i += 1;
    }
    out
}

/// Parse optional `--width` and `--height` flags (both present -> `Some((w, h))`).
pub(crate) fn parse_size(args: &[String]) -> Option<(u32, u32)> {
    let w: u32 = flag_val(args, "--width")?.parse().ok()?;
    let h: u32 = flag_val(args, "--height")?.parse().ok()?;
    Some((w, h))
}

/// Parse optional single width / height flags independently.
pub(crate) fn parse_opt_u32(args: &[String], flag: &str) -> Result<Option<u32>, String> {
    let Some(raw) = flag_val(args, flag) else {
        return Ok(None);
    };
    raw.parse::<u32>()
        .map(Some)
        .map_err(|e| format!("invalid integer for `{flag}` ('{raw}'): {e}"))
}

/// Parse optional `u64` flag.
pub(crate) fn parse_opt_u64(args: &[String], flag: &str) -> Result<Option<u64>, String> {
    let Some(raw) = flag_val(args, flag) else {
        return Ok(None);
    };
    raw.parse::<u64>()
        .map(Some)
        .map_err(|e| format!("invalid integer for `{flag}` ('{raw}'): {e}"))
}

/// Parse optional `f64` flag.
pub(crate) fn parse_opt_f64(args: &[String], flag: &str) -> Result<Option<f64>, String> {
    let Some(raw) = flag_val(args, flag) else {
        return Ok(None);
    };
    raw.parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .map(Some)
        .ok_or_else(|| format!("invalid number for `{flag}` ('{raw}')"))
}

/// Parse bitrate in kbps, accepting plain kbps (`18000`), `18000k`, or megabits (`18M` / `18.5m`).
pub(crate) fn parse_bitrate_kbps(raw: &str) -> Result<u32, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("bitrate must not be empty".to_owned());
    }
    let lower = trimmed.to_ascii_lowercase();
    if let Some(num) = lower.strip_suffix("mbps").or_else(|| lower.strip_suffix('m')) {
        let mbps: f64 = num
            .trim()
            .parse()
            .map_err(|e| format!("invalid bitrate '{raw}': {e}"))?;
        if !mbps.is_finite() || mbps <= 0.0 {
            return Err(format!("bitrate must be positive: '{raw}'"));
        }
        return Ok((mbps * 1000.0).round().clamp(500.0, 500_000.0) as u32);
    }
    let num = lower
        .strip_suffix("kbps")
        .or_else(|| lower.strip_suffix('k'))
        .unwrap_or(&lower);
    let kbps: f64 = num
        .trim()
        .parse()
        .map_err(|e| format!("invalid bitrate '{raw}': {e}"))?;
    if !kbps.is_finite() || kbps <= 0.0 {
        return Err(format!("bitrate must be positive: '{raw}'"));
    }
    Ok(kbps.round().clamp(500.0, 500_000.0) as u32)
}

/// Parse a time range string such as `"0..2"`, `"1.5..6.0"`, `"2.."`, or `"..5"`.
pub(crate) fn parse_time_range(raw: &str) -> Result<(Option<f64>, Option<f64>), String> {
    let trimmed = raw.trim();
    let Some((lhs, rhs)) = trimmed.split_once("..") else {
        return Err(format!(
            "invalid --range '{raw}': expected START..END (e.g. 0..6)"
        ));
    };
    let start = if lhs.trim().is_empty() {
        None
    } else {
        let v: f64 = lhs
            .trim()
            .parse()
            .map_err(|e| format!("invalid range start '{lhs}': {e}"))?;
        if !v.is_finite() || v < 0.0 {
            return Err(format!("range start must be >= 0: '{lhs}'"));
        }
        Some(v)
    };
    let end = if rhs.trim().is_empty() {
        None
    } else {
        let v: f64 = rhs
            .trim()
            .parse()
            .map_err(|e| format!("invalid range end '{rhs}': {e}"))?;
        if !v.is_finite() || v <= 0.0 {
            return Err(format!("range end must be > 0: '{rhs}'"));
        }
        Some(v)
    };
    if let (Some(s), Some(e)) = (start, end)
        && e <= s
    {
        return Err(format!(
            "invalid --range '{raw}': end ({e}) must be greater than start ({s})"
        ));
    }
    Ok((start, end))
}

/// Parse a codec string (`h264`, `hevc`, `av1`, `x264`).
pub(crate) fn parse_codec(raw: &str) -> Result<VideoCodec, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "h264" | "auto" | "auto_h264" | "avc" => Ok(VideoCodec::AutoH264),
        "hevc" | "h265" | "auto_hevc" => Ok(VideoCodec::AutoHevc),
        "av1" | "auto_av1" => Ok(VideoCodec::AutoAv1),
        "x264" | "libx264" | "software_x264" => Ok(VideoCodec::SoftwareX264),
        other => Err(format!(
            "unsupported codec '{other}' (expected h264|hevc|av1|x264)"
        )),
    }
}

/// Parse an encode speed tier (`fast`, `balanced`, `quality`).
pub(crate) fn parse_speed(raw: &str) -> Result<EncodeSpeed, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "fast" => Ok(EncodeSpeed::Fast),
        "balanced" => Ok(EncodeSpeed::Balanced),
        "quality" => Ok(EncodeSpeed::Quality),
        other => Err(format!(
            "unsupported speed '{other}' (expected fast|balanced|quality)"
        )),
    }
}

/// Parse an inbox lifecycle status (`open`, `claimed`, `asking`, `done`).
pub(crate) fn parse_inbox_status(raw: &str) -> Result<InboxStatus, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "open" => Ok(InboxStatus::Open),
        "claimed" => Ok(InboxStatus::Claimed),
        "asking" => Ok(InboxStatus::Asking),
        "done" => Ok(InboxStatus::Done),
        other => Err(format!(
            "unsupported inbox status '{other}' (expected open|claimed|asking|done)"
        )),
    }
}

/// Resolve the owning project directory for a file or directory path.
pub(crate) fn resolve_project_dir(path: &Path) -> PathBuf {
    if path.is_dir() {
        return path.to_path_buf();
    }
    if path.is_file() || path.extension().is_some() {
        return path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf();
    }
    path.to_path_buf()
}
