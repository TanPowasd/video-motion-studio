//! Non-Linear Video Editing (NLE) Timeline IR, GPU Transition specs, and DaVinci-style 3D LUT / 3-Way Color Grading.

use crate::anim::SpeedRamp;
use serde::{Deserialize, Serialize};

/// Built-in GPU linear-HDR transitions between incoming and outgoing video clips / scenes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[repr(u32)]
pub enum TransitionKind {
    /// Linear-light optical cross-dissolve.
    #[default]
    CrossDissolve = 0,
    /// Iconic PV beat-cut HDR white/exposure flash overexposure dissolve.
    HdrFlash = 1,
    /// High-velocity directional camera whip-pan with multi-tap linear motion blur.
    WhipPan = 2,
    /// Radial zoom-punch impact blur (classic beat-drop cut).
    ZoomPunch = 3,
    /// Cyber RGB channel split + horizontal scan-block glitch slice.
    GlitchSplit = 4,
    /// Sharp glowing diagonal laser-edge wipe.
    DiagonalWipe = 5,
}

/// Declarative GPU transition pass compositing `from_image_id` -> `to_image_id` at `progress in [0, 1]`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TransitionSpec {
    /// Transition shader style.
    pub kind: TransitionKind,
    /// Normalized transition progress in `[0.0, 1.0]`.
    pub progress: f32,
    /// Effect intensity (`0.2..2.5`, e.g. blur length, flash exposure, glitch amplitude).
    pub intensity: f32,
    /// Direction angle in radians (used by `WhipPan` and `DiagonalWipe`).
    pub angle_rad: f32,
    /// Outgoing clip texture id (references `ImageAsset::id`).
    pub from_image_id: u64,
    /// Incoming clip texture id (references `ImageAsset::id`).
    pub to_image_id: u64,
}

/// Parsed 3D Color Lookup Table (`.cube` standard, e.g. `17^3` or `33^3` RGBA16F GPU 3D texture).
#[derive(Debug, Clone)]
pub struct Lut3D {
    /// Stable cache id so the GPU uploads the 3D LUT texture only once across frames.
    pub id: u64,
    /// Bump `version` whenever LUT data changes.
    pub version: u64,
    /// Cube edge dimension `N` (`2..=65`, typically `17` or `33`).
    pub size: u32,
    /// Tightly packed `RGBA` floats (`size * size * size * 4`), ordered R-fastest, then G, then B
    /// (matching standard Adobe `.cube` file order!).
    pub rgba32f: Vec<f32>,
    /// Blend intensity `[0.0, 1.0]` (`1.0` = full LUT).
    pub strength: f32,
}

/// DaVinci-style 3-way color correction + temperature/tint + saturation/contrast applied cleanly
/// inside the final GPU grading & GPU NV12 compute passes.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ColorGrade3Way {
    /// Shadow lift offset `[r, g, b]` (default `[0.0, 0.0, 0.0]`).
    pub lift: [f32; 3],
    /// Midtone gamma multiplier `[r, g, b]` (default `[1.0, 1.0, 1.0]`).
    pub gamma: [f32; 3],
    /// Highlight gain multiplier `[r, g, b]` (default `[1.0, 1.0, 1.0]`).
    pub gain: [f32; 3],
    /// Contrast around mid-gray (`1.0` neutral, `> 1.0` punchier).
    pub contrast: f32,
    /// Color saturation (`1.0` neutral, `0.0` monochrome, `> 1.0` vivid).
    pub saturation: f32,
    /// White-balance temperature shift (`-1.0` cool blue .. `+1.0` warm amber).
    pub temperature: f32,
    /// Green-magenta tint shift (`-1.0` green .. `+1.0` magenta).
    pub tint: f32,
}

impl Default for ColorGrade3Way {
    fn default() -> Self {
        Self {
            lift: [0.0, 0.0, 0.0],
            gamma: [1.0, 1.0, 1.0],
            gain: [1.0, 1.0, 1.0],
            contrast: 1.0,
            saturation: 1.0,
            temperature: 0.0,
            tint: 0.0,
        }
    }
}

/// Non-linear video clip placed on an NLE editing timeline.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EditClip {
    /// Stable clip identifier.
    pub id: String,
    /// Source video asset index or handle.
    pub source_index: usize,
    /// Timeline start time in seconds.
    pub timeline_start: f64,
    /// Clip duration on the output timeline in seconds.
    pub timeline_duration: f64,
    /// Trim-in offset inside the source media file in seconds.
    pub source_in: f64,
    /// Optional velocity speed ramp (`SpeedRamp::constant(1.0)` default).
    pub speed: SpeedRamp,
    /// Optional incoming transition overlapping the previous clip by `transition_duration` seconds.
    pub transition_in: Option<(TransitionKind, f64)>,
    /// Optional display label / lyric caption attached to this cut.
    pub label: String,
}

impl EditClip {
    /// Timeline end time in seconds (`timeline_start + timeline_duration`).
    #[inline]
    pub fn timeline_end(&self) -> f64 {
        self.timeline_start + self.timeline_duration
    }

    /// Compute the exact source-media timestamp for a given output timeline `time_sec`.
    #[inline]
    pub fn source_time_at(&self, time_sec: f64) -> f64 {
        let local = (time_sec - self.timeline_start).max(0.0);
        self.source_in + self.speed.integrate_source_time(local)
    }
}

/// Resolved active clip state at a specific timeline timestamp (either a single cut or an active GPU transition!).
#[derive(Debug, Clone)]
pub enum ActiveEditSlice<'a> {
    /// Single active clip playing cleanly at `source_time_sec`.
    Single {
        /// Active clip reference.
        clip: &'a EditClip,
        /// Exact source-media timestamp in seconds.
        source_time_sec: f64,
        /// Normalized progress within this clip `[0, 1]`.
        clip_progress: f32,
    },
    /// Active overlap transition blending `from` clip into `to` clip!
    Transition {
        /// Outgoing clip reference.
        from: &'a EditClip,
        /// Outgoing clip exact source timestamp in seconds.
        from_source_time_sec: f64,
        /// Incoming clip reference.
        to: &'a EditClip,
        /// Incoming clip exact source timestamp in seconds.
        to_source_time_sec: f64,
        /// Transition kind.
        kind: TransitionKind,
        /// Normalized transition progress `[0, 1]`.
        progress: f32,
    },
}

/// Beat-aligned Non-Linear Editing (NLE) sequence of video clips.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EditTimeline {
    /// Ordered video clips along the main montage track.
    pub clips: Vec<EditClip>,
}

impl EditTimeline {
    /// Auto-assemble a beat-synced montage timeline ("卡点剪辑") from detected beat timestamps,
    /// cycling across `source_count` video clips with alternating PV GPU transitions & speed ramps!
    pub fn from_beat_cuts(
        beat_times: &[f64],
        total_duration: f64,
        source_count: usize,
        source_durations: &[f64],
        transition_duration: f64,
    ) -> Self {
        if source_count == 0 || total_duration <= 0.0 {
            return Self::default();
        }
        let mut cuts: Vec<f64> = vec![0.0];
        for &bt in beat_times {
            if bt > cuts.last().copied().unwrap_or(0.0) + 0.35 && bt < total_duration - 0.35 {
                cuts.push(bt);
            }
        }
        cuts.push(total_duration);

        let transitions = [
            TransitionKind::WhipPan,
            TransitionKind::ZoomPunch,
            TransitionKind::HdrFlash,
            TransitionKind::GlitchSplit,
            TransitionKind::DiagonalWipe,
            TransitionKind::CrossDissolve,
        ];

        let mut clips = Vec::with_capacity(cuts.len().saturating_sub(1));
        for i in 0..cuts.len().saturating_sub(1) {
            let start = cuts[i];
            let dur = (cuts[i + 1] - start).max(0.05);
            let src_idx = i % source_count;
            let src_dur = source_durations.get(src_idx).copied().unwrap_or(6.0).max(0.5);
            // Offset into varied regions of each source clip with a 0.4s NLE pre-roll handle
            let handle = if src_dur > 2.0 { 0.40 } else { 0.0 };
            let span = (src_dur * 0.62 - handle).max(0.1);
            let raw_in = handle + (((i / source_count) as f64 * 1.15) % span);
            let speed = if i % 2 == 1 {
                SpeedRamp::pv_beat_ramp(dur, 1.55, 0.72)
            } else {
                SpeedRamp::constant(1.0)
            };
            let tr = if i == 0 {
                None
            } else {
                let td = transition_duration.min(dur * 0.45).max(0.08);
                Some((transitions[(i - 1) % transitions.len()], td))
            };
            clips.push(EditClip {
                id: format!("cut-{i:02}"),
                source_index: src_idx,
                timeline_start: start,
                timeline_duration: dur,
                source_in: raw_in,
                speed,
                transition_in: tr,
                label: format!("CUT #{:02}", i + 1),
            });
        }
        Self { clips }
    }

    /// Resolve which clip (or active overlap transition) is visible at arbitrary timestamp `time_sec`.
    pub fn resolve_at(&self, time_sec: f64) -> Option<ActiveEditSlice<'_>> {
        if self.clips.is_empty() {
            return None;
        }
        let t = time_sec.max(0.0);
        // Find active clip index
        let mut active_idx = self.clips.len() - 1;
        for (i, c) in self.clips.iter().enumerate() {
            if t < c.timeline_end() {
                active_idx = i;
                break;
            }
        }
        let cur = &self.clips[active_idx];

        // Check if we're inside `cur`'s incoming transition window centered around `cur.timeline_start`
        if active_idx > 0
            && let Some((kind, tr_dur)) = cur.transition_in
        {
            let half = (tr_dur * 0.5).max(0.02);
            if t >= cur.timeline_start && t < cur.timeline_start + half {
                let prev = &self.clips[active_idx - 1];
                let progress = ((t - (cur.timeline_start - half)) / (2.0 * half)).clamp(0.0, 1.0) as f32;
                return Some(ActiveEditSlice::Transition {
                    from: prev,
                    from_source_time_sec: prev.source_time_at(t),
                    to: cur,
                    to_source_time_sec: cur.source_time_at(t),
                    kind,
                    progress,
                });
            }
        }

        // Check if we're entering the NEXT clip's pre-cut transition lead-in half
        if active_idx + 1 < self.clips.len() {
            let next = &self.clips[active_idx + 1];
            if let Some((kind, tr_dur)) = next.transition_in {
                let half = (tr_dur * 0.5).max(0.02);
                if t >= next.timeline_start - half && t < next.timeline_start {
                    let progress =
                        ((t - (next.timeline_start - half)) / (2.0 * half)).clamp(0.0, 1.0) as f32;
                    let pre_roll = (next.source_in + (t - next.timeline_start)).max(0.0);
                    return Some(ActiveEditSlice::Transition {
                        from: cur,
                        from_source_time_sec: cur.source_time_at(t),
                        to: next,
                        to_source_time_sec: pre_roll,
                        kind,
                        progress,
                    });
                }
            }
        }

        let clip_progress =
            ((t - cur.timeline_start) / cur.timeline_duration.max(1e-6)).clamp(0.0, 1.0) as f32;
        Some(ActiveEditSlice::Single {
            clip: cur,
            source_time_sec: cur.source_time_at(t),
            clip_progress,
        })
    }
}

/// Declarative storyboard shot segment for multi-act PVs (e.g. 6–87 discrete camera/mood cuts).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Shot {
    /// Stable shot identifier (e.g. `"shot-03-crater"`).
    pub id: String,
    /// Shot start timestamp on the PV timeline in seconds.
    pub start_sec: f64,
    /// Shot duration in seconds.
    pub duration_sec: f64,
    /// Optional numeric style/act tag for deterministic dispatch.
    pub act_index: u32,
}

/// Resolved active shot at a given timestamp.
#[derive(Debug, Clone, Copy)]
pub struct ActiveShot<'a> {
    /// Shot index in `ShotTimeline::shots`.
    pub index: usize,
    /// Borrowed shot metadata.
    pub shot: &'a Shot,
    /// Local elapsed seconds since `shot.start_sec`.
    pub local_sec: f64,
    /// Normalized local shot progress in `[0.0, 1.0]`.
    pub progress: f32,
}

/// Ordered multi-shot storyboard director for exact random-seekable PV pacing.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ShotTimeline {
    /// Contiguous or timestamped shots.
    pub shots: Vec<Shot>,
}

impl ShotTimeline {
    /// Build a contiguous shot timeline directly from `(id, duration_sec, act_index)` tuples.
    pub fn from_durations(defs: &[(&str, f64, u32)]) -> Self {
        let mut cursor = 0.0;
        let mut shots = Vec::with_capacity(defs.len());
        for &(id, dur, act_index) in defs {
            let d = dur.max(0.01);
            shots.push(Shot {
                id: id.to_owned(),
                start_sec: cursor,
                duration_sec: d,
                act_index,
            });
            cursor += d;
        }
        Self { shots }
    }

    /// Resolve the active shot at arbitrary `time_sec` (clamped cleanly at sequence ends).
    pub fn resolve(&self, time_sec: f64) -> Option<ActiveShot<'_>> {
        if self.shots.is_empty() {
            return None;
        }
        let t = time_sec.max(0.0);
        for (index, shot) in self.shots.iter().enumerate() {
            let end = shot.start_sec + shot.duration_sec;
            if t < end || index + 1 == self.shots.len() {
                let local_sec = (t - shot.start_sec).clamp(0.0, shot.duration_sec);
                let progress = (local_sec / shot.duration_sec.max(1e-6)).clamp(0.0, 1.0) as f32;
                return Some(ActiveShot {
                    index,
                    shot,
                    local_sec,
                    progress,
                });
            }
        }
        None
    }
}
