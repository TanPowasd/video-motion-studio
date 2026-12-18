//! Supporting NLE media pool, transform, curve, transition, adjustment layer, subtitle/karaoke,
//! and marker types re-exported by `crate::model`.

use crate::timing::{AnimValue, parse_ass_karaoke_text, parse_ass_timestamp};
use serde::{Deserialize, Serialize};
use vmotion_audio::LyricsTrack;
use vmotion_core::{ColorGrade3Way, CurveLut256, NleClipEffect, TransitionKind};

pub(super) fn default_true() -> bool {
    true
}

pub(super) fn default_one_f32() -> f32 {
    1.0
}

fn default_anchor() -> f32 {
    0.5
}

fn default_one_anim() -> AnimValue {
    AnimValue::Const(1.0)
}

fn default_marker_color() -> String {
    "#22d3ee".to_owned()
}

/// Asset media category stored in `NleSequenceSpec::media_pool`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaKind {
    /// Video container (may also carry audio stream).
    #[default]
    Video,
    /// Standalone audio file (WAV / FLAC / MP3 / OGG).
    Audio,
    /// Still image (PNG / JPEG / WebP / HDR).
    Image,
    /// Adobe 3D `.cube` color LUT.
    Lut,
}

/// Single registered media asset inside the sequence media pool.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MediaPoolItem {
    /// Stable media pool identifier referenced by clips.
    pub id: String,
    /// Asset media kind (`video`, `audio`, `image`, `lut`).
    #[serde(default)]
    pub kind: MediaKind,
    /// Master file path (relative to project or absolute).
    pub path: String,
    /// Optional lightweight edit proxy path (e.g. 720p fast-seek MP4).
    #[serde(default)]
    pub proxy_path: Option<String>,
    /// Optional probed source media duration in seconds.
    #[serde(default)]
    pub duration_sec: Option<f64>,
    /// Optional probed video/image width in pixels.
    #[serde(default)]
    pub width: Option<u32>,
    /// Optional probed video/image height in pixels.
    #[serde(default)]
    pub height: Option<u32>,
    /// Optional probed frame-rate numerator.
    #[serde(default)]
    pub fps_num: Option<u32>,
    /// Optional probed frame-rate denominator.
    #[serde(default)]
    pub fps_den: Option<u32>,
    /// Optional probed audio sample rate in Hz.
    #[serde(default)]
    pub sample_rate: Option<u32>,
    /// Optional probed audio channel count.
    #[serde(default)]
    pub channels: Option<u16>,
    /// Whether this media item contains an audio stream.
    #[serde(default)]
    pub has_audio: bool,
}

impl MediaPoolItem {
    /// Create a video media pool entry.
    pub fn video(id: impl Into<String>, path: impl Into<String>, duration_sec: Option<f64>) -> Self {
        Self {
            id: id.into(),
            kind: MediaKind::Video,
            path: path.into(),
            proxy_path: None,
            duration_sec,
            width: None,
            height: None,
            fps_num: None,
            fps_den: None,
            sample_rate: None,
            channels: None,
            has_audio: true,
        }
    }

    /// Create an audio media pool entry.
    pub fn audio(id: impl Into<String>, path: impl Into<String>, duration_sec: Option<f64>) -> Self {
        Self {
            id: id.into(),
            kind: MediaKind::Audio,
            path: path.into(),
            proxy_path: None,
            duration_sec,
            width: None,
            height: None,
            fps_num: None,
            fps_den: None,
            sample_rate: Some(48_000),
            channels: Some(2),
            has_audio: true,
        }
    }

    /// Create a still image media pool entry.
    pub fn image(id: impl Into<String>, path: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            kind: MediaKind::Image,
            path: path.into(),
            proxy_path: None,
            duration_sec: None,
            width: None,
            height: None,
            fps_num: None,
            fps_den: None,
            sample_rate: None,
            channels: None,
            has_audio: false,
        }
    }

    /// Create a 3D `.cube` LUT media pool entry.
    pub fn lut(id: impl Into<String>, path: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            kind: MediaKind::Lut,
            path: path.into(),
            proxy_path: None,
            duration_sec: None,
            width: None,
            height: None,
            fps_num: None,
            fps_den: None,
            sample_rate: None,
            channels: None,
            has_audio: false,
        }
    }
}

/// Keyframed 2D spatial transform, crop insets, and opacity for a video clip.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClipTransform {
    /// Horizontal translation in pixels (default `0.0`).
    #[serde(default)]
    pub x: AnimValue,
    /// Vertical translation in pixels (default `0.0`).
    #[serde(default)]
    pub y: AnimValue,
    /// Horizontal scale factor (default `1.0`).
    #[serde(default = "default_one_anim")]
    pub scale_x: AnimValue,
    /// Vertical scale factor (default `1.0`).
    #[serde(default = "default_one_anim")]
    pub scale_y: AnimValue,
    /// In-plane rotation in radians (default `0.0`).
    #[serde(default)]
    pub rotation_rad: AnimValue,
    /// Normalized horizontal anchor point in `[0.0, 1.0]` (default `0.5`).
    #[serde(default = "default_anchor")]
    pub anchor_x: f32,
    /// Normalized vertical anchor point in `[0.0, 1.0]` (default `0.5`).
    #[serde(default = "default_anchor")]
    pub anchor_y: f32,
    /// Normalized crop insets `[left, top, right, bottom]` in `[0.0, 1.0]`.
    #[serde(default)]
    pub crop_ltrb: [f32; 4],
    /// Clip opacity in `[0.0, 1.0]` (default `1.0`).
    #[serde(default = "default_one_anim")]
    pub opacity: AnimValue,
}

impl Default for ClipTransform {
    fn default() -> Self {
        Self {
            x: AnimValue::Const(0.0),
            y: AnimValue::Const(0.0),
            scale_x: AnimValue::Const(1.0),
            scale_y: AnimValue::Const(1.0),
            rotation_rad: AnimValue::Const(0.0),
            anchor_x: 0.5,
            anchor_y: 0.5,
            crop_ltrb: [0.0; 4],
            opacity: AnimValue::Const(1.0),
        }
    }
}

impl ClipTransform {
    /// Evaluate all keyframed transform channels at clip-local timestamp `local_t`.
    pub fn evaluate(&self, local_t: f64) -> EvaluatedTransform {
        EvaluatedTransform {
            x: self.x.evaluate(local_t),
            y: self.y.evaluate(local_t),
            scale_x: self.scale_x.evaluate(local_t),
            scale_y: self.scale_y.evaluate(local_t),
            rotation_rad: self.rotation_rad.evaluate(local_t),
            anchor_x: self.anchor_x,
            anchor_y: self.anchor_y,
            crop_ltrb: [
                self.crop_ltrb[0].clamp(0.0, 1.0),
                self.crop_ltrb[1].clamp(0.0, 1.0),
                self.crop_ltrb[2].clamp(0.0, 1.0),
                self.crop_ltrb[3].clamp(0.0, 1.0),
            ],
            opacity: self.opacity.evaluate(local_t).clamp(0.0, 1.0),
        }
    }

    /// Shift all keyframed channels by `-offset_sec` (used when razor-cutting or head-trimming).
    pub fn shifted(&self, offset_sec: f64) -> Self {
        Self {
            x: self.x.shifted(offset_sec),
            y: self.y.shifted(offset_sec),
            scale_x: self.scale_x.shifted(offset_sec),
            scale_y: self.scale_y.shifted(offset_sec),
            rotation_rad: self.rotation_rad.shifted(offset_sec),
            anchor_x: self.anchor_x,
            anchor_y: self.anchor_y,
            crop_ltrb: self.crop_ltrb,
            opacity: self.opacity.shifted(offset_sec),
        }
    }
}

/// Concrete evaluated 2D spatial transform at a single frame timestamp.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct EvaluatedTransform {
    /// Horizontal offset in pixels.
    pub x: f32,
    /// Vertical offset in pixels.
    pub y: f32,
    /// Horizontal scale factor.
    pub scale_x: f32,
    /// Vertical scale factor.
    pub scale_y: f32,
    /// Rotation angle in radians.
    pub rotation_rad: f32,
    /// Normalized horizontal anchor `[0, 1]`.
    pub anchor_x: f32,
    /// Normalized vertical anchor `[0, 1]`.
    pub anchor_y: f32,
    /// Normalized crop insets `[left, top, right, bottom]`.
    pub crop_ltrb: [f32; 4],
    /// Evaluated opacity `[0, 1]`.
    pub opacity: f32,
}

impl Default for EvaluatedTransform {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            scale_x: 1.0,
            scale_y: 1.0,
            rotation_rad: 0.0,
            anchor_x: 0.5,
            anchor_y: 0.5,
            crop_ltrb: [0.0; 4],
            opacity: 1.0,
        }
    }
}

/// Declarative RGB & Master Luma curve control points compiled deterministically to `CurveLut256`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CurveKnotsSpec {
    /// Master luma control points `[[x, y], ...]` in `[0.0, 1.0]`.
    #[serde(default)]
    pub luma: Vec<[f32; 2]>,
    /// Red channel control points `[[x, y], ...]` in `[0.0, 1.0]`.
    #[serde(default)]
    pub red: Vec<[f32; 2]>,
    /// Green channel control points `[[x, y], ...]` in `[0.0, 1.0]`.
    #[serde(default)]
    pub green: Vec<[f32; 2]>,
    /// Blue channel control points `[[x, y], ...]` in `[0.0, 1.0]`.
    #[serde(default)]
    pub blue: Vec<[f32; 2]>,
}

impl CurveKnotsSpec {
    /// Compile control points into a 256-entry GPU `CurveLut256`.
    pub fn to_lut256(&self) -> CurveLut256 {
        let to_tuples = |pts: &[[f32; 2]]| -> Vec<(f32, f32)> {
            pts.iter().map(|p| (p[0], p[1])).collect()
        };
        let any = !self.luma.is_empty()
            || !self.red.is_empty()
            || !self.green.is_empty()
            || !self.blue.is_empty();
        CurveLut256 {
            enabled: any,
            luma: CurveLut256::sample_knots(&to_tuples(&self.luma)),
            red: CurveLut256::sample_knots(&to_tuples(&self.red)),
            green: CurveLut256::sample_knots(&to_tuples(&self.green)),
            blue: CurveLut256::sample_knots(&to_tuples(&self.blue)),
        }
    }
}

/// Incoming or outgoing GPU transition attached to a video clip cut boundary.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ClipTransition {
    /// GPU transition shader kind (`CrossDissolve`, `HdrFlash`, `WhipPan`, `ZoomPunch`, etc.).
    pub kind: TransitionKind,
    /// Transition duration in seconds (`> 0.0`).
    pub duration_sec: f64,
    /// Effect intensity multiplier (`1.0` default).
    #[serde(default = "default_one_f32")]
    pub intensity: f32,
    /// Directional angle in radians (used by `WhipPan` and `DiagonalWipe`).
    #[serde(default)]
    pub angle_rad: f32,
}

impl ClipTransition {
    /// Create a transition with default intensity `1.0` and angle `0.0`.
    pub fn new(kind: TransitionKind, duration_sec: f64) -> Self {
        Self {
            kind,
            duration_sec: duration_sec.max(0.01),
            intensity: 1.0,
            angle_rad: 0.0,
        }
    }
}

/// Single adjustment clip applying grading, LUT, curves, HSL qualifier, or custom WGSL shader
/// uniformly to all lower video tracks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AdjustmentClipSpec {
    /// Stable adjustment clip identifier.
    pub id: String,
    /// Timeline start timestamp in seconds.
    pub timeline_start: f64,
    /// Timeline duration in seconds.
    pub duration: f64,
    /// Whether this adjustment clip is active.
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Blend intensity `[0.0, 1.0]`.
    #[serde(default = "default_one_f32")]
    pub opacity: f32,
    /// DaVinci 3-way color grade.
    #[serde(default)]
    pub grade: ColorGrade3Way,
    /// Optional 3D `.cube` LUT ID in `media_pool` (or `"builtin:..."`).
    #[serde(default)]
    pub lut_id: Option<String>,
    /// 3D LUT strength `[0.0, 1.0]`.
    #[serde(default = "default_one_f32")]
    pub lut_strength: f32,
    /// NLE GPU effect settings (Curves, HSL Qualifier, Mask, Chroma Key).
    #[serde(default)]
    pub effect: NleClipEffect,
    /// Optional curve control points compiled to `CurveLut256`.
    #[serde(default)]
    pub curve_knots: Option<CurveKnotsSpec>,
    /// Optional custom WGSL full-screen shader source applied on top of lower tracks.
    #[serde(default)]
    pub custom_shader_wgsl: Option<String>,
    /// Optional up to 16 `vec4<f32>` uniform slots for `custom_shader_wgsl`.
    #[serde(default)]
    pub custom_shader_uniforms: Vec<[f32; 4]>,
    /// Human-readable adjustment label.
    #[serde(default)]
    pub label: String,
}

impl AdjustmentClipSpec {
    /// Create a neutral adjustment clip spanning `[timeline_start, timeline_start + duration]`.
    pub fn new(id: impl Into<String>, timeline_start: f64, duration: f64) -> Self {
        let id_str = id.into();
        Self {
            label: id_str.clone(),
            id: id_str,
            timeline_start: timeline_start.max(0.0),
            duration: duration.max(0.0),
            enabled: true,
            opacity: 1.0,
            grade: ColorGrade3Way::default(),
            lut_id: None,
            lut_strength: 1.0,
            effect: NleClipEffect::default(),
            curve_knots: None,
            custom_shader_wgsl: None,
            custom_shader_uniforms: Vec::new(),
        }
    }

    /// Timeline end timestamp in seconds.
    #[inline]
    pub fn timeline_end(&self) -> f64 {
        self.timeline_start + self.duration
    }

    /// Resolve `NleClipEffect` with any `curve_knots` compiled into `CurveLut256`.
    pub fn resolved_effect(&self) -> NleClipEffect {
        let mut eff = self.effect.clone();
        if let Some(knots) = &self.curve_knots
            && !eff.curves.enabled
        {
            eff.curves = knots.to_lut256();
        }
        eff
    }
}

/// Adjustment layer track (`ADJ1..ADJn`) applying color/LUT/curves/HSL/shader passes to all lower video tracks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AdjustmentTrackSpec {
    /// Stable track identifier (e.g. `"ADJ1"`).
    pub id: String,
    /// Display name.
    #[serde(default)]
    pub name: String,
    /// Track enable toggle.
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Edit lock toggle.
    #[serde(default)]
    pub locked: bool,
    /// Master track intensity `[0.0, 1.0]`.
    #[serde(default = "default_one_f32")]
    pub opacity: f32,
    /// Adjustment clips on this track.
    #[serde(default)]
    pub clips: Vec<AdjustmentClipSpec>,
}

impl AdjustmentTrackSpec {
    /// Create an empty enabled adjustment track.
    pub fn new(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            enabled: true,
            locked: false,
            opacity: 1.0,
            clips: Vec::new(),
        }
    }
}

/// Horizontal text alignment for subtitle cues.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubtitleAlign {
    /// Left-aligned text.
    Left,
    /// Centered text (default broadcast subtitle style).
    #[default]
    Center,
    /// Right-aligned text.
    Right,
}

/// Typography & styling configuration for subtitle / karaoke tracks and cues.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SubtitleStyleSpec {
    /// Font family name.
    pub family: String,
    /// Font size in pixels at sequence resolution.
    pub font_size: f32,
    /// CSS font weight (`400` normal, `700` bold).
    pub weight: u16,
    /// Primary linear/sRGB RGBA text color.
    pub color: [f32; 4],
    /// Karaoke highlight accent RGBA color.
    pub accent_color: [f32; 4],
    /// Outline stroke RGBA color.
    pub outline_color: [f32; 4],
    /// Outline thickness in pixels.
    pub outline_px: f32,
    /// Normalized vertical anchor (`0.0` top .. `1.0` bottom, default `0.86`).
    pub y_norm: f32,
    /// Horizontal alignment.
    pub align: SubtitleAlign,
}

impl Default for SubtitleStyleSpec {
    fn default() -> Self {
        Self {
            family: "Inter".to_owned(),
            font_size: 46.0,
            weight: 700,
            color: [1.0, 1.0, 1.0, 1.0],
            accent_color: [0.13, 0.83, 0.93, 1.0],
            outline_color: [0.0, 0.0, 0.0, 0.92],
            outline_px: 3.0,
            y_norm: 0.86,
            align: SubtitleAlign::Center,
        }
    }
}

/// Single word-level timed karaoke span inside a `SubtitleCueSpec`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SubtitleWordSpec {
    /// Word start timestamp on the sequence timeline in seconds.
    pub start_sec: f64,
    /// Word end timestamp on the sequence timeline in seconds.
    pub end_sec: f64,
    /// Word text content.
    pub text: String,
}

/// Single timed subtitle or karaoke cue.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SubtitleCueSpec {
    /// Stable cue identifier.
    #[serde(default)]
    pub id: String,
    /// Cue start timestamp in seconds.
    pub start_sec: f64,
    /// Cue end timestamp in seconds.
    pub end_sec: f64,
    /// Full cue text.
    pub text: String,
    /// Optional word-level karaoke timestamps.
    #[serde(default)]
    pub words: Vec<SubtitleWordSpec>,
    /// Optional per-cue typography override.
    #[serde(default)]
    pub style: Option<SubtitleStyleSpec>,
}

/// Subtitle & word-level karaoke track (`SUB1..SUBn`, SRT/ASS compatible).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SubtitleTrackSpec {
    /// Stable track identifier (e.g. `"SUB1"`).
    pub id: String,
    /// Display name.
    #[serde(default)]
    pub name: String,
    /// Visibility toggle.
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Edit lock toggle.
    #[serde(default)]
    pub locked: bool,
    /// Default typography style applied to cues without a per-cue override.
    #[serde(default)]
    pub default_style: SubtitleStyleSpec,
    /// Timed subtitle cues.
    #[serde(default)]
    pub cues: Vec<SubtitleCueSpec>,
}

impl SubtitleTrackSpec {
    /// Create an empty enabled subtitle track.
    pub fn new(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            enabled: true,
            locked: false,
            default_style: SubtitleStyleSpec::default(),
            cues: Vec::new(),
        }
    }

    /// Parse standard `.srt` text into a `SubtitleTrackSpec`.
    pub fn from_srt(id: impl Into<String>, name: impl Into<String>, srt: &str) -> Self {
        let parsed = LyricsTrack::parse_srt(srt);
        let cues = parsed
            .cues()
            .iter()
            .enumerate()
            .map(|(i, c)| SubtitleCueSpec {
                id: format!("srt-{i:04}"),
                start_sec: c.start,
                end_sec: c.end,
                text: c.text.clone(),
                words: Vec::new(),
                style: None,
            })
            .collect();
        Self {
            id: id.into(),
            name: name.into(),
            enabled: true,
            locked: false,
            default_style: SubtitleStyleSpec::default(),
            cues,
        }
    }

    /// Parse SubStation Alpha (`.ass` / `.ssa`) dialogue lines, including `\k`/`\kf`/`\ko` karaoke tags.
    pub fn from_ass(id: impl Into<String>, name: impl Into<String>, ass: &str) -> Self {
        let mut cues = Vec::new();
        for line in ass.lines() {
            let trimmed = line.trim();
            let Some(body) = trimmed.strip_prefix("Dialogue:") else {
                continue;
            };
            let mut fields = body.splitn(10, ',');
            let _layer = fields.next();
            let (Some(start_s), Some(end_s)) = (fields.next(), fields.next()) else {
                continue;
            };
            for _ in 0..6 {
                if fields.next().is_none() {
                    break;
                }
            }
            let Some(raw_text) = fields.next() else {
                continue;
            };
            let (Some(start_sec), Some(end_sec)) =
                (parse_ass_timestamp(start_s), parse_ass_timestamp(end_s))
            else {
                continue;
            };
            let end_sec = end_sec.max(start_sec + 0.05);
            let (text, raw_words) = parse_ass_karaoke_text(raw_text.trim(), start_sec, end_sec);
            let words = raw_words
                .into_iter()
                .map(|(ws, we, wt)| SubtitleWordSpec {
                    start_sec: ws,
                    end_sec: we,
                    text: wt,
                })
                .collect();
            if !text.trim().is_empty() {
                let idx = cues.len();
                cues.push(SubtitleCueSpec {
                    id: format!("ass-{idx:04}"),
                    start_sec,
                    end_sec,
                    text,
                    words,
                    style: None,
                });
            }
        }
        cues.sort_by(|a, b| a.start_sec.total_cmp(&b.start_sec));
        Self {
            id: id.into(),
            name: name.into(),
            enabled: true,
            locked: false,
            default_style: SubtitleStyleSpec::default(),
            cues,
        }
    }
}

/// Timeline marker / chapter point (round-trips through FCPXML 1.10 and OpenTimelineIO).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TimelineMarker {
    /// Stable marker identifier.
    #[serde(default)]
    pub id: String,
    /// Marker start timestamp on the sequence timeline in seconds.
    pub time_sec: f64,
    /// Marker span duration in seconds (`0.0` for point marker).
    #[serde(default)]
    pub duration_sec: f64,
    /// Short marker title / chapter label.
    pub name: String,
    /// Marker color hex or named palette value (e.g. `"#22d3ee"`, `"CYAN"`).
    #[serde(default = "default_marker_color")]
    pub color: String,
    /// Optional detailed note / director comment.
    #[serde(default)]
    pub comment: String,
}

impl TimelineMarker {
    /// Create a point marker at `time_sec`.
    pub fn point(id: impl Into<String>, time_sec: f64, name: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            time_sec: time_sec.max(0.0),
            duration_sec: 0.0,
            name: name.into(),
            color: default_marker_color(),
            comment: String::new(),
        }
    }
}
