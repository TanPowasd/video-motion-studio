//! Deterministic speed-ramp exact integration, keyframed scalar evaluation,
//! and SRT/ASS subtitle parsing with word-level karaoke support.

use serde::{Deserialize, Serialize};
use vmotion_core::{Easing, Interpolate, Keyframe};

/// Single velocity knot on a clip's speed ramp curve.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SpeedKeyframe {
    /// Clip-local timeline timestamp in seconds (`>= 0.0`).
    pub local_time_sec: f64,
    /// Instantaneous playback rate (`1.0` normal, `0.5` slow-mo, `2.0` fast-forward, `0.0` freeze).
    pub speed: f64,
    /// Outgoing easing curve toward the next speed keyframe (defaults to `Easing::Linear`).
    #[serde(default)]
    pub easing: Easing,
}

impl SpeedKeyframe {
    /// Create a linear speed keyframe at `local_time_sec` with playback rate `speed`.
    #[inline]
    pub fn linear(local_time_sec: f64, speed: f64) -> Self {
        Self {
            local_time_sec: local_time_sec.max(0.0),
            speed: speed.max(0.0),
            easing: Easing::Linear,
        }
    }

    /// Create a speed keyframe with an explicit easing curve.
    #[inline]
    pub fn with_easing(local_time_sec: f64, speed: f64, easing: Easing) -> Self {
        Self {
            local_time_sec: local_time_sec.max(0.0),
            speed: speed.max(0.0),
            easing,
        }
    }
}

fn normalized_speed_knots(keyframes: &[SpeedKeyframe]) -> Vec<SpeedKeyframe> {
    let mut sorted = keyframes.to_vec();
    for k in &mut sorted {
        k.local_time_sec = if k.local_time_sec.is_finite() {
            k.local_time_sec.max(0.0)
        } else {
            0.0
        };
        k.speed = if k.speed.is_finite() {
            k.speed.max(0.0)
        } else {
            1.0
        };
    }
    sorted.sort_by(|a, b| a.local_time_sec.total_cmp(&b.local_time_sec));
    sorted
}

/// Evaluate instantaneous playback speed at `local_t` seconds into a clip.
pub fn speed_at_ramp(keyframes: &[SpeedKeyframe], local_t: f64) -> f64 {
    let t = if local_t.is_finite() {
        local_t.max(0.0)
    } else {
        0.0
    };
    if keyframes.is_empty() {
        return 1.0;
    }
    let sorted = normalized_speed_knots(keyframes);
    if sorted.len() == 1 || t <= sorted[0].local_time_sec {
        return sorted[0].speed;
    }
    let last = sorted.len() - 1;
    if t >= sorted[last].local_time_sec {
        return sorted[last].speed;
    }
    let idx = sorted
        .partition_point(|k| k.local_time_sec <= t)
        .saturating_sub(1);
    let a = sorted[idx];
    let b = sorted[idx + 1];
    let span = (b.local_time_sec - a.local_time_sec).max(1e-12);
    let raw = ((t - a.local_time_sec) / span).clamp(0.0, 1.0) as f32;
    let eased = f64::from(a.easing.sample(raw));
    (a.speed + (b.speed - a.speed) * eased).max(0.0)
}

/// Integrate playback speed from `0.0` to `local_t` seconds to compute exact elapsed source-media seconds.
///
/// - Constant & piecewise-linear segments use exact closed-form trapezoidal integration.
/// - `Hold` segments use exact rectangular integration.
/// - Non-linear eased segments use deterministic 64-panel composite Simpson quadrature
///   (clamping instantaneous rate `>= 0.0` so source time is strictly monotonic).
pub fn integrate_speed_ramp(keyframes: &[SpeedKeyframe], local_t: f64) -> f64 {
    if !local_t.is_finite() || local_t <= 0.0 {
        return 0.0;
    }
    if keyframes.is_empty() {
        return local_t;
    }
    let sorted = normalized_speed_knots(keyframes);
    if sorted.len() == 1 {
        return local_t * sorted[0].speed;
    }

    let mut total = 0.0f64;
    if sorted[0].local_time_sec > 0.0 {
        let lead = local_t.min(sorted[0].local_time_sec);
        total += lead * sorted[0].speed;
        if local_t <= sorted[0].local_time_sec {
            return total;
        }
    }

    for pair in sorted.windows(2) {
        let a = pair[0];
        let b = pair[1];
        if local_t <= a.local_time_sec {
            break;
        }
        let span = b.local_time_sec - a.local_time_sec;
        if span <= 1e-12 {
            continue;
        }
        let seg_end = local_t.min(b.local_time_sec);
        let seg_dt = (seg_end - a.local_time_sec).max(0.0);
        if seg_dt <= 0.0 {
            continue;
        }
        match a.easing {
            Easing::Hold => {
                total += a.speed * seg_dt;
            }
            Easing::Linear => {
                let frac = seg_dt / span;
                let end_speed = a.speed + (b.speed - a.speed) * frac;
                total += 0.5 * (a.speed + end_speed) * seg_dt;
            }
            curve => {
                const PANELS: usize = 64;
                let h = seg_dt / (PANELS as f64);
                let eval = |dt_off: f64| -> f64 {
                    let raw = (dt_off / span).clamp(0.0, 1.0) as f32;
                    let e = f64::from(curve.sample(raw));
                    (a.speed + (b.speed - a.speed) * e).max(0.0)
                };
                let mut sum = eval(0.0) + eval(seg_dt);
                for i in 1..PANELS {
                    let w = if i % 2 == 1 { 4.0 } else { 2.0 };
                    sum += w * eval(h * (i as f64));
                }
                total += sum * (h / 3.0);
            }
        }
    }

    if let Some(last) = sorted.last()
        && local_t > last.local_time_sec
    {
        total += last.speed * (local_t - last.local_time_sec);
    }

    total
}

/// Split a speed ramp cleanly at `split_local_t` into `(left_ramp, right_ramp)` so both halves
/// preserve continuous playback speed and exact source-time mapping across a razor cut.
pub fn split_speed_ramp(
    keyframes: &[SpeedKeyframe],
    split_local_t: f64,
) -> (Vec<SpeedKeyframe>, Vec<SpeedKeyframe>) {
    if keyframes.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let split = split_local_t.max(0.0);
    let sorted = normalized_speed_knots(keyframes);
    let mid_speed = speed_at_ramp(&sorted, split);

    // Find the easing active at `split` so the right half starts with the right segment curve.
    let active_easing = sorted
        .iter()
        .rev()
        .find(|k| k.local_time_sec <= split)
        .map(|k| k.easing)
        .unwrap_or(Easing::Linear);

    let mut left: Vec<SpeedKeyframe> = sorted
        .iter()
        .copied()
        .filter(|k| k.local_time_sec < split - 1e-9)
        .collect();
    left.push(SpeedKeyframe {
        local_time_sec: split,
        speed: mid_speed,
        easing: Easing::Linear,
    });

    let mut right = vec![SpeedKeyframe {
        local_time_sec: 0.0,
        speed: mid_speed,
        easing: active_easing,
    }];
    for k in sorted.iter().copied() {
        if k.local_time_sec > split + 1e-9 {
            right.push(SpeedKeyframe {
                local_time_sec: k.local_time_sec - split,
                speed: k.speed,
                easing: k.easing,
            });
        }
    }
    (left, right)
}

/// Shift a clip's speed ramp after trimming its head by `delta_start` seconds
/// (`> 0` removes leading `delta_start` seconds; `< 0` prepends `-delta_start` seconds).
pub fn shift_speed_ramp(keyframes: &[SpeedKeyframe], delta_start: f64) -> Vec<SpeedKeyframe> {
    if keyframes.is_empty() || delta_start.abs() <= 1e-12 {
        return keyframes.to_vec();
    }
    if delta_start > 0.0 {
        split_speed_ramp(keyframes, delta_start).1
    } else {
        let shift = -delta_start;
        let sorted = normalized_speed_knots(keyframes);
        let init_speed = sorted[0].speed;
        let mut out = vec![SpeedKeyframe::linear(0.0, init_speed)];
        for k in sorted {
            out.push(SpeedKeyframe {
                local_time_sec: k.local_time_sec + shift,
                speed: k.speed,
                easing: k.easing,
            });
        }
        out
    }
}

/// Animatable scalar channel accepting either a bare constant `f32` or a list of timed `Keyframe<f32>` entries.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum AnimValue {
    /// Constant scalar value.
    Const(f32),
    /// Keyframed channel evaluated in clip-local seconds.
    Keys {
        /// Keyframes sorted by timestamp during evaluation.
        keys: Vec<Keyframe<f32>>,
    },
}

impl Default for AnimValue {
    fn default() -> Self {
        Self::Const(0.0)
    }
}

impl AnimValue {
    /// Create a constant channel.
    #[inline]
    pub const fn constant(value: f32) -> Self {
        Self::Const(value)
    }

    /// Create a keyframed channel (automatically sorted stably by time).
    pub fn keyframed(mut keys: Vec<Keyframe<f32>>) -> Self {
        keys.sort_by(|a, b| a.time.total_cmp(&b.time));
        Self::Keys { keys }
    }

    /// Evaluate the scalar channel at clip-local `local_t` seconds.
    pub fn evaluate(&self, local_t: f64) -> f32 {
        match self {
            Self::Const(v) => *v,
            Self::Keys { keys } => {
                if keys.is_empty() {
                    return 0.0;
                }
                let mut sorted = keys.clone();
                sorted.sort_by(|a, b| a.time.total_cmp(&b.time));
                if sorted.len() == 1 || local_t <= sorted[0].time {
                    return sorted[0].value;
                }
                let last = sorted.len() - 1;
                if local_t >= sorted[last].time {
                    return sorted[last].value;
                }
                let idx = sorted
                    .partition_point(|k| k.time <= local_t)
                    .saturating_sub(1);
                let a = sorted[idx];
                let b = sorted[idx + 1];
                let span = (b.time - a.time).max(1e-9);
                let raw = ((local_t - a.time) / span).clamp(0.0, 1.0) as f32;
                let eased = a.easing.sample(raw);
                a.value.lerp_to(b.value, eased)
            }
        }
    }

    /// Return a shifted copy where every keyframe's time is offset by `-offset_sec` (used by razor cut / head trim).
    pub fn shifted(&self, offset_sec: f64) -> Self {
        match self {
            Self::Const(v) => Self::Const(*v),
            Self::Keys { keys } => {
                let shifted_keys = keys
                    .iter()
                    .map(|k| Keyframe {
                        time: k.time - offset_sec,
                        value: k.value,
                        easing: k.easing,
                    })
                    .collect();
                Self::Keys { keys: shifted_keys }
            }
        }
    }
}

/// Parse an ASS timestamp (`H:MM:SS.cs`) into seconds.
pub(crate) fn parse_ass_timestamp(ts: &str) -> Option<f64> {
    let mut parts = ts.trim().split(':');
    let h: f64 = parts.next()?.parse().ok()?;
    let m: f64 = parts.next()?.parse().ok()?;
    let s: f64 = parts.next()?.parse().ok()?;
    if !h.is_finite() || !m.is_finite() || !s.is_finite() {
        return None;
    }
    Some(h * 3600.0 + m * 60.0 + s)
}

/// Parse ASS karaoke tags (`{\k45}word`, `{\kf30}word`, `{\ko25}word`) into plain text + timed word spans.
pub(crate) fn parse_ass_karaoke_text(
    raw: &str,
    cue_start: f64,
    cue_end: f64,
) -> (String, Vec<(f64, f64, String)>) {
    let mut plain = String::new();
    let mut words: Vec<(f64, f64, String)> = Vec::new();
    let mut cursor = cue_start;
    let mut current_dur_sec: Option<f64> = None;
    let mut rest = raw;

    while !rest.is_empty() {
        if let Some(open) = rest.find('{') {
            let text_chunk = &rest[..open];
            push_ass_chunk(
                text_chunk,
                &mut plain,
                &mut words,
                &mut cursor,
                &mut current_dur_sec,
                cue_end,
            );
            let after_open = &rest[open + 1..];
            if let Some(close) = after_open.find('}') {
                let tag_block = &after_open[..close];
                if let Some(k_sec) = extract_ass_k_duration(tag_block) {
                    current_dur_sec = Some(k_sec);
                }
                rest = &after_open[close + 1..];
            } else {
                break;
            }
        } else {
            push_ass_chunk(
                rest,
                &mut plain,
                &mut words,
                &mut cursor,
                &mut current_dur_sec,
                cue_end,
            );
            break;
        }
    }

    let cleaned = plain.replace("\\N", "\n").replace("\\n", "\n");
    (cleaned, words)
}

fn push_ass_chunk(
    chunk: &str,
    plain: &mut String,
    words: &mut Vec<(f64, f64, String)>,
    cursor: &mut f64,
    current_dur_sec: &mut Option<f64>,
    cue_end: f64,
) {
    let clean = chunk.replace("\\N", " ").replace("\\n", " ");
    plain.push_str(&clean);
    if let Some(dur) = current_dur_sec.take() {
        let trimmed = clean.trim();
        let w_end = (*cursor + dur.max(0.01)).min(cue_end.max(*cursor + 0.01));
        if !trimmed.is_empty() {
            words.push((*cursor, w_end, trimmed.to_owned()));
        }
        *cursor = w_end;
    }
}

fn extract_ass_k_duration(tag_block: &str) -> Option<f64> {
    for part in tag_block.split('\\').skip(1) {
        let digits = if let Some(r) = part.strip_prefix("kf") {
            r
        } else if let Some(r) = part.strip_prefix("ko") {
            r
        } else if let Some(r) = part.strip_prefix('K') {
            r
        } else if let Some(r) = part.strip_prefix('k') {
            r
        } else {
            continue;
        };
        let num_str: String = digits.chars().take_while(|c| c.is_ascii_digit()).collect();
        if let Ok(cs) = num_str.parse::<u32>() {
            return Some(f64::from(cs) * 0.01);
        }
    }
    None
}
