//! Shared rational time formatting/parsing, file-URI helpers, and transition name mapping
//! for FCPXML v1.10 and OpenTimelineIO interchange.

use crate::error::NleError;
use vmotion_core::TransitionKind;

/// Map `TransitionKind` to canonical interchange name.
pub(crate) fn transition_kind_to_str(kind: TransitionKind) -> &'static str {
    match kind {
        TransitionKind::CrossDissolve => "CrossDissolve",
        TransitionKind::HdrFlash => "HdrFlash",
        TransitionKind::WhipPan => "WhipPan",
        TransitionKind::ZoomPunch => "ZoomPunch",
        TransitionKind::GlitchSplit => "GlitchSplit",
        TransitionKind::DiagonalWipe => "DiagonalWipe",
    }
}

/// Parse canonical interchange name back into `TransitionKind`.
pub(crate) fn str_to_transition_kind(s: &str) -> TransitionKind {
    match s {
        "HdrFlash" => TransitionKind::HdrFlash,
        "WhipPan" => TransitionKind::WhipPan,
        "ZoomPunch" => TransitionKind::ZoomPunch,
        "GlitchSplit" => TransitionKind::GlitchSplit,
        "DiagonalWipe" => TransitionKind::DiagonalWipe,
        _ => TransitionKind::CrossDissolve,
    }
}

fn gcd_u64(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        let r = a % b;
        a = b;
        b = r;
    }
    a.max(1)
}

/// Format an exact reduced rational integer ratio as an FCPXML time string (`"1001/24000s"`).
pub(crate) fn format_rational_raw(num: i64, den: i64) -> String {
    if num == 0 {
        return "0s".to_owned();
    }
    let g = gcd_u64(num.unsigned_abs(), den.unsigned_abs()) as i64;
    let rn = num / g;
    let rd = den / g;
    if rd == 1 {
        format!("{rn}s")
    } else {
        format!("{rn}/{rd}s")
    }
}

/// Format seconds as exact FCPXML rational time (`"<num>/<den>s"`), snapping cleanly to frame ticks
/// when aligned and falling back to microsecond rational precision otherwise.
pub(crate) fn format_fcpxml_time(sec: f64, fps_num: u32, fps_den: u32) -> String {
    if !sec.is_finite() || sec.abs() < 1e-9 {
        return "0s".to_owned();
    }
    let frames = sec * f64::from(fps_num.max(1)) / f64::from(fps_den.max(1));
    if (frames - frames.round()).abs() < 1e-4 {
        let num = (frames.round() as i64).saturating_mul(i64::from(fps_den.max(1)));
        let den = i64::from(fps_num.max(1));
        format_rational_raw(num, den)
    } else {
        let num = (sec * 1_000_000.0).round() as i64;
        format_rational_raw(num, 1_000_000)
    }
}

/// Parse an FCPXML rational time string (`"120/60s"`, `"1001/24000s"`, `"0s"`, `"-15/60s"`) to seconds.
pub(crate) fn parse_fcpxml_time(raw: &str) -> Result<f64, NleError> {
    let s = raw.trim().trim_end_matches('s');
    if let Some((a, b)) = s.split_once('/') {
        let num: f64 = a
            .trim()
            .parse()
            .map_err(|_| NleError::Interchange(format!("invalid FCPXML time '{raw}'")))?;
        let den: f64 = b
            .trim()
            .parse()
            .map_err(|_| NleError::Interchange(format!("invalid FCPXML time '{raw}'")))?;
        if den.abs() < 1e-12 {
            return Err(NleError::Interchange(format!(
                "zero denominator in FCPXML time '{raw}'"
            )));
        }
        Ok(num / den)
    } else {
        s.parse::<f64>()
            .map_err(|_| NleError::Interchange(format!("invalid FCPXML time '{raw}'")))
    }
}

/// Parse an FCPXML `frameDuration` attribute (e.g. `"1001/24000s"`) into `(fps_num, fps_den)`.
pub(crate) fn parse_fcpxml_frame_duration(raw: &str) -> (u32, u32) {
    let s = raw.trim().trim_end_matches('s');
    if let Some((a, b)) = s.split_once('/')
        && let (Ok(fd_num), Ok(fd_den)) = (a.trim().parse::<u32>(), b.trim().parse::<u32>())
        && fd_num > 0
        && fd_den > 0
    {
        return (fd_den, fd_num);
    }
    if let Ok(sec) = s.parse::<f64>()
        && sec > 1e-6
    {
        return ((1.0 / sec).round().max(1.0) as u32, 1);
    }
    (60, 1)
}

/// Encode a local or relative filesystem path as a lossless FCPXML `file://` URI.
pub(crate) fn path_to_file_uri(path: &str) -> String {
    if path.starts_with("file://") || path.starts_with("http://") || path.starts_with("https://") {
        return path.to_owned();
    }
    let norm = path.replace('\\', "/").replace(' ', "%20");
    if norm.starts_with('/') {
        format!("file://{norm}")
    } else if norm.len() >= 2 && norm.as_bytes()[1] == b':' {
        format!("file:///{norm}")
    } else {
        format!("file://./{norm}")
    }
}

/// Decode an FCPXML `file://` URI back into a clean filesystem path.
pub(crate) fn file_uri_to_path(uri: &str) -> String {
    let decoded = uri.replace("%20", " ");
    if let Some(rel) = decoded.strip_prefix("file://./") {
        rel.to_owned()
    } else if let Some(rest) = decoded.strip_prefix("file:///") {
        if rest.len() >= 2 && rest.as_bytes()[1] == b':' {
            rest.to_owned()
        } else {
            format!("/{rest}")
        }
    } else if let Some(rest) = decoded.strip_prefix("file://") {
        rest.to_owned()
    } else {
        decoded
    }
}
