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

// ============================================================================
// NLE GPU Composite Effects: Chroma Key, Vector Mask, RGB/Luma Curves, HSL Qualifier
// ============================================================================

/// GPU Chroma Key (green/blue/custom screen keying + edge spill suppression) settings.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ChromaKeySettings {
    /// Enable chroma keying on this clip/pass.
    pub enabled: bool,
    /// Target sRGB key color `[r, g, b]` in `[0.0, 1.0]` (default studio green `[0.0, 0.8, 0.15]`).
    pub key_color: [f32; 3],
    /// Chroma distance cutoff below which pixels become fully transparent (`0.0..1.0`).
    pub similarity: f32,
    /// Soft alpha feather range above `similarity` (`0.0..1.0`).
    pub smoothness: f32,
    /// Key-color spill suppression strength around hair and edges (`0.0..1.0`).
    pub spill_suppress: f32,
    /// Optional matte choke/shrink bias (`-0.25..0.25`).
    #[serde(default)]
    pub edge_shrink: f32,
}

impl Default for ChromaKeySettings {
    fn default() -> Self {
        Self {
            enabled: false,
            key_color: [0.0, 0.8, 0.15],
            similarity: 0.32,
            smoothness: 0.10,
            spill_suppress: 0.55,
            edge_shrink: 0.0,
        }
    }
}

/// Vector mask geometry primitive for `VectorMaskSettings`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[repr(u32)]
pub enum VectorMaskShape {
    /// Mask disabled (full frame passes through).
    #[default]
    None = 0,
    /// Axis-aligned or rotated rounded rectangle mask.
    Rect = 1,
    /// Axis-aligned or rotated ellipse mask.
    Ellipse = 2,
}

/// Keyframeable analytic SDF vector mask (`Rect` / `Ellipse` + feather + invert).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct VectorMaskSettings {
    /// Mask primitive shape (`None`, `Rect`, or `Ellipse`).
    pub shape: VectorMaskShape,
    /// Normalized mask center `[cx, cy]` in `[0.0, 1.0]`.
    pub center: [f32; 2],
    /// Normalized mask full width & height `[w, h]` in `(0.0..2.0]`.
    pub size: [f32; 2],
    /// Normalized corner radius for `VectorMaskShape::Rect`.
    #[serde(default)]
    pub corner_radius: f32,
    /// Mask rotation in radians around `center`.
    #[serde(default)]
    pub rotation_rad: f32,
    /// Soft mask edge feather width in normalized UV units (`0.0..0.5`).
    pub feather: f32,
    /// Invert mask matte (`true` punches a hole inside the shape).
    pub invert: bool,
}

impl Default for VectorMaskSettings {
    fn default() -> Self {
        Self {
            shape: VectorMaskShape::None,
            center: [0.5, 0.5],
            size: [0.8, 0.8],
            corner_radius: 0.0,
            rotation_rad: 0.0,
            feather: 0.02,
            invert: false,
        }
    }
}

mod serde_lut256 {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub(super) fn serialize<S: Serializer>(arr: &[f32; 256], s: S) -> Result<S::Ok, S::Error> {
        arr.as_slice().serialize(s)
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<[f32; 256], D::Error> {
        let v = Vec::<f32>::deserialize(d)?;
        let mut out = [0.0f32; 256];
        for (i, slot) in out.iter_mut().enumerate() {
            *slot = v.get(i).copied().unwrap_or(i as f32 / 255.0);
        }
        Ok(out)
    }
}

/// 256-entry GPU Lookup Table for DaVinci-style Master Luma + independent R/G/B tone curves.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CurveLut256 {
    /// Enable curve LUT evaluation in the NLE composite shader.
    pub enabled: bool,
    /// Master Luma curve mapping `[0..255] -> [0.0..1.0]`.
    #[serde(with = "serde_lut256")]
    pub luma: [f32; 256],
    /// Red channel curve mapping `[0..255] -> [0.0..1.0]`.
    #[serde(with = "serde_lut256")]
    pub red: [f32; 256],
    /// Green channel curve mapping `[0..255] -> [0.0..1.0]`.
    #[serde(with = "serde_lut256")]
    pub green: [f32; 256],
    /// Blue channel curve mapping `[0..255] -> [0.0..1.0]`.
    #[serde(with = "serde_lut256")]
    pub blue: [f32; 256],
}

impl Default for CurveLut256 {
    fn default() -> Self {
        Self::identity(false)
    }
}

impl CurveLut256 {
    /// Construct a linear identity 256-entry curve LUT (`enabled` controls whether the shader applies it).
    pub fn identity(enabled: bool) -> Self {
        let ramp = std::array::from_fn(|i| i as f32 / 255.0);
        Self {
            enabled,
            luma: ramp,
            red: ramp,
            green: ramp,
            blue: ramp,
        }
    }

    /// Construct a `CurveLut256` directly from four 8-bit `[u8; 256]` lookup tables.
    pub fn from_u8_luts(luma: &[u8; 256], r: &[u8; 256], g: &[u8; 256], b: &[u8; 256]) -> Self {
        let to_f32 = |src: &[u8; 256]| std::array::from_fn(|i| f32::from(src[i]) / 255.0);
        Self {
            enabled: true,
            luma: to_f32(luma),
            red: to_f32(r),
            green: to_f32(g),
            blue: to_f32(b),
        }
    }

    /// Sample piecewise-linear / smoothstep control points `[(x, y)]` in `[0, 1]` into a 256-entry table.
    pub fn sample_knots(knots: &[(f32, f32)]) -> [f32; 256] {
        if knots.is_empty() {
            return std::array::from_fn(|i| i as f32 / 255.0);
        }
        let mut sorted = knots.to_vec();
        sorted.sort_by(|a, b| a.0.total_cmp(&b.0));
        std::array::from_fn(|i| {
            let x = i as f32 / 255.0;
            if x <= sorted[0].0 {
                return sorted[0].1.clamp(0.0, 1.0);
            }
            for pair in sorted.windows(2) {
                let (x0, y0) = pair[0];
                let (x1, y1) = pair[1];
                if x <= x1 {
                    let span = (x1 - x0).max(1e-6);
                    let u = ((x - x0) / span).clamp(0.0, 1.0);
                    return (y0 + (y1 - y0) * u).clamp(0.0, 1.0);
                }
            }
            sorted.last().map(|k| k.1.clamp(0.0, 1.0)).unwrap_or(x)
        })
    }
}

/// DaVinci-style secondary HSL color qualifier isolating a hue/saturation/luma range for targeted grading.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct HslQualifierSettings {
    /// Enable secondary HSL qualifier adjustment.
    pub enabled: bool,
    /// Target hue center normalized in `[0.0, 1.0]` (`0.0 = red, 0.333 = green, 0.667 = blue`).
    pub hue_center: f32,
    /// Half-width of qualified hue window in `[0.0, 0.5]`.
    pub hue_width: f32,
    /// Minimum qualified saturation `[0.0, 1.0]`.
    pub sat_min: f32,
    /// Maximum qualified saturation `[0.0, 1.0]`.
    pub sat_max: f32,
    /// Minimum qualified luminance `[0.0, 1.0]`.
    pub luma_min: f32,
    /// Maximum qualified luminance `[0.0, 1.0]`.
    pub luma_max: f32,
    /// Edge roll-off softness across hue/sat/luma boundaries (`0.0..0.3`).
    pub softness: f32,
    /// Hue rotation applied to qualified pixels (`-0.5..0.5`).
    pub hue_shift: f32,
    /// Saturation multiplier applied to qualified pixels (`0.0..2.0`, `1.0` neutral).
    pub sat_scale: f32,
    /// Luminance offset applied to qualified pixels (`-1.0..1.0`, `0.0` neutral).
    pub luma_offset: f32,
    /// Invert qualifier matte (adjust everything *outside* the qualified range).
    pub invert: bool,
}

impl Default for HslQualifierSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            hue_center: 0.0,
            hue_width: 0.12,
            sat_min: 0.15,
            sat_max: 1.0,
            luma_min: 0.05,
            luma_max: 0.95,
            softness: 0.06,
            hue_shift: 0.0,
            sat_scale: 1.0,
            luma_offset: 0.0,
            invert: false,
        }
    }
}

/// Unified GPU NLE composite & grading pass (`nle_composite.wgsl`):
/// Chroma Key + Spill Suppression + Analytic Vector Mask + 256-pt RGB/Luma Curves + HSL Qualifier.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NleClipEffect {
    /// Optional foreground `ImageAsset::id` to key/mask/grade and alpha-composite over the live HDR scene.
    /// When `None`, processes the live HDR scene buffer in-place (Adjustment Layer / full-frame keyer).
    #[serde(default)]
    pub source_image_id: Option<u64>,
    /// Chroma key & spill suppression settings.
    #[serde(default)]
    pub chroma_key: ChromaKeySettings,
    /// Analytic vector mask (`Rect` / `Ellipse` + feather + invert).
    #[serde(default)]
    pub mask: VectorMaskSettings,
    /// 256-entry RGB/Luma curve lookup table.
    #[serde(default)]
    pub curves: CurveLut256,
    /// Secondary HSL color qualifier.
    #[serde(default)]
    pub hsl_qualifier: HslQualifierSettings,
    /// Master clip/pass opacity in `[0.0, 1.0]`.
    pub opacity: f32,
    /// Optional linear backdrop color `[r, g, b, a]` shown behind keyed/masked pixels when running in-place.
    #[serde(default)]
    pub background_color: [f32; 4],
}

impl Default for NleClipEffect {
    fn default() -> Self {
        Self {
            source_image_id: None,
            chroma_key: ChromaKeySettings::default(),
            mask: VectorMaskSettings::default(),
            curves: CurveLut256::default(),
            hsl_qualifier: HslQualifierSettings::default(),
            opacity: 1.0,
            background_color: [0.0, 0.0, 0.0, 0.0],
        }
    }
}

impl NleClipEffect {
    /// Returns `true` when any NLE GPU composite feature is active on this pass.
    #[inline]
    pub fn is_active(&self) -> bool {
        self.source_image_id.is_some()
            || self.chroma_key.enabled
            || self.mask.shape != VectorMaskShape::None
            || self.curves.enabled
            || self.hsl_qualifier.enabled
            || self.opacity < 0.9999
    }
}
