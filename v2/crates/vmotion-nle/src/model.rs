//! Complete Premiere Pro / DaVinci Resolve Multi-Track Non-Linear Video Editor (NLE) data model.
//!
//! Includes `NleSequenceSpec` with unlimited video tracks (`V1..Vn`), audio tracks (`A1..An`),
//! adjustment layers, subtitle/karaoke tracks, nested compound clips, markers, keyframed transforms,
//! exact integral speed ramps, DaVinci grading/curves/HSL/chroma-key/vector-mask effects,
//! and a compact AI schema guide (`< 2.5 KB`).

mod types;

pub use types::{
    AdjustmentClipSpec, AdjustmentTrackSpec, ClipTransform, ClipTransition, CurveKnotsSpec,
    EvaluatedTransform, MediaKind, MediaPoolItem, SubtitleAlign, SubtitleCueSpec,
    SubtitleStyleSpec, SubtitleTrackSpec, SubtitleWordSpec, TimelineMarker,
};

use crate::error::NleError;
use crate::timing::{SpeedKeyframe, integrate_speed_ramp};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use types::{default_one_f32, default_true};
use vmotion_core::{BlendMode, ColorGrade3Way, NleClipEffect, Rational};

fn default_width() -> u32 {
    1920
}

fn default_height() -> u32 {
    1080
}

fn default_fps_num() -> u32 {
    60
}

fn default_fps_den() -> u32 {
    1
}

fn default_master_bus() -> String {
    "master".to_owned()
}

fn default_voiceover_duck_db() -> f32 {
    -7.0
}

/// Single video (or compound) clip placed on a `VideoTrackSpec`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NleVideoClip {
    /// Stable clip identifier unique within the sequence.
    pub id: String,
    /// Reference to `media_pool` key (mutually exclusive with `compound_id`).
    #[serde(default)]
    pub media_id: Option<String>,
    /// Reference to `compound_clips` key for nested sub-sequences.
    #[serde(default)]
    pub compound_id: Option<String>,
    /// Timeline start timestamp in seconds.
    pub timeline_start: f64,
    /// Timeline duration in seconds.
    pub duration: f64,
    /// Trim-in offset inside the source media or compound sequence in seconds.
    #[serde(default)]
    pub source_in: f64,
    /// Optional velocity speed-ramp keyframes (empty = constant `1.0x`).
    #[serde(default)]
    pub speed_ramp: Vec<SpeedKeyframe>,
    /// Keyframed 2D spatial transform, crop, and opacity.
    #[serde(default)]
    pub transform: ClipTransform,
    /// GPU NLE clip composite effects (Chroma Key, Vector Mask, Curves, HSL Qualifier).
    #[serde(default)]
    pub effect: NleClipEffect,
    /// Optional curve control points auto-compiled into `effect.curves` on evaluation.
    #[serde(default)]
    pub curve_knots: Option<CurveKnotsSpec>,
    /// DaVinci 3-way color grade (lift/gamma/gain + contrast/saturation/temp/tint).
    #[serde(default)]
    pub grade: ColorGrade3Way,
    /// Optional 3D `.cube` LUT ID in `media_pool` (or `"builtin:..."`).
    #[serde(default)]
    pub lut_id: Option<String>,
    /// 3D LUT blend strength `[0.0, 1.0]`.
    #[serde(default = "default_one_f32")]
    pub lut_strength: f32,
    /// Optional incoming transition centered around `timeline_start`.
    #[serde(default)]
    pub transition_in: Option<ClipTransition>,
    /// Optional outgoing transition centered around `timeline_end()`.
    #[serde(default)]
    pub transition_out: Option<ClipTransition>,
    /// Linked counterpart `NleAudioClip::id` for A/V sync & J-Cut / L-Cut workflows.
    #[serde(default)]
    pub linked_audio_clip_id: Option<String>,
    /// Compositing blend mode on this clip.
    #[serde(default)]
    pub blend: BlendMode,
    /// Whether this clip is active during playback/export.
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Human-readable clip label.
    #[serde(default)]
    pub label: String,
}

impl NleVideoClip {
    /// Construct a standard video clip referencing a `media_pool` item.
    pub fn new(
        id: impl Into<String>,
        media_id: impl Into<String>,
        timeline_start: f64,
        duration: f64,
    ) -> Self {
        let id_str = id.into();
        Self {
            label: id_str.clone(),
            id: id_str,
            media_id: Some(media_id.into()),
            compound_id: None,
            timeline_start: timeline_start.max(0.0),
            duration: duration.max(0.0),
            source_in: 0.0,
            speed_ramp: Vec::new(),
            transform: ClipTransform::default(),
            effect: NleClipEffect::default(),
            curve_knots: None,
            grade: ColorGrade3Way::default(),
            lut_id: None,
            lut_strength: 1.0,
            transition_in: None,
            transition_out: None,
            linked_audio_clip_id: None,
            blend: BlendMode::Alpha,
            enabled: true,
        }
    }

    /// Construct a video clip referencing a nested compound clip in `compound_clips`.
    pub fn from_compound(
        id: impl Into<String>,
        compound_id: impl Into<String>,
        timeline_start: f64,
        duration: f64,
    ) -> Self {
        let id_str = id.into();
        Self {
            label: id_str.clone(),
            id: id_str,
            media_id: None,
            compound_id: Some(compound_id.into()),
            timeline_start: timeline_start.max(0.0),
            duration: duration.max(0.0),
            source_in: 0.0,
            speed_ramp: Vec::new(),
            transform: ClipTransform::default(),
            effect: NleClipEffect::default(),
            curve_knots: None,
            grade: ColorGrade3Way::default(),
            lut_id: None,
            lut_strength: 1.0,
            transition_in: None,
            transition_out: None,
            linked_audio_clip_id: None,
            blend: BlendMode::Alpha,
            enabled: true,
        }
    }

    /// Timeline end timestamp in seconds (`timeline_start + duration`).
    #[inline]
    pub fn timeline_end(&self) -> f64 {
        self.timeline_start + self.duration
    }

    /// Compute the exact source timestamp for a given sequence `time_sec` using the speed-ramp integral.
    #[inline]
    pub fn source_time_at(&self, time_sec: f64) -> f64 {
        let local = (time_sec - self.timeline_start).max(0.0);
        self.source_in + integrate_speed_ramp(&self.speed_ramp, local)
    }

    /// Total source media duration consumed across this clip's timeline `duration`.
    #[inline]
    pub fn consumed_source_duration(&self) -> f64 {
        integrate_speed_ramp(&self.speed_ramp, self.duration)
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

/// Single audio clip placed on an `AudioTrackSpec`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NleAudioClip {
    /// Stable clip identifier unique within the sequence.
    pub id: String,
    /// Reference to `media_pool` key.
    pub media_id: String,
    /// Timeline start timestamp in seconds.
    pub timeline_start: f64,
    /// Timeline duration in seconds.
    pub duration: f64,
    /// Trim-in offset inside the source media file in seconds.
    #[serde(default)]
    pub source_in: f64,
    /// Clip gain in dB (`0.0` unity).
    #[serde(default)]
    pub gain_db: f32,
    /// Stereo pan (`-1.0` hard left .. `0.0` center .. `+1.0` hard right).
    #[serde(default)]
    pub pan: f32,
    /// Linear fade-in duration in seconds.
    #[serde(default)]
    pub fade_in: f64,
    /// Linear fade-out duration in seconds.
    #[serde(default)]
    pub fade_out: f64,
    /// Mark as foreground dialogue/voiceover (triggers automatic BGM ducking in `AudioMixer`).
    #[serde(default)]
    pub is_voiceover: bool,
    /// Linked counterpart `NleVideoClip::id` for A/V sync & J-Cut / L-Cut workflows.
    #[serde(default)]
    pub linked_video_clip_id: Option<String>,
    /// Whether this individual clip is muted.
    #[serde(default)]
    pub muted: bool,
    /// Whether this clip is active during playback/export.
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Human-readable clip label.
    #[serde(default)]
    pub label: String,
}

impl NleAudioClip {
    /// Construct a standard audio clip referencing a `media_pool` item.
    pub fn new(
        id: impl Into<String>,
        media_id: impl Into<String>,
        timeline_start: f64,
        duration: f64,
    ) -> Self {
        let id_str = id.into();
        Self {
            label: id_str.clone(),
            id: id_str,
            media_id: media_id.into(),
            timeline_start: timeline_start.max(0.0),
            duration: duration.max(0.0),
            source_in: 0.0,
            gain_db: 0.0,
            pan: 0.0,
            fade_in: 0.0,
            fade_out: 0.0,
            is_voiceover: false,
            linked_video_clip_id: None,
            muted: false,
            enabled: true,
        }
    }

    /// Timeline end timestamp in seconds (`timeline_start + duration`).
    #[inline]
    pub fn timeline_end(&self) -> f64 {
        self.timeline_start + self.duration
    }

    /// Source media timestamp corresponding to sequence `time_sec`.
    #[inline]
    pub fn source_time_at(&self, time_sec: f64) -> f64 {
        self.source_in + (time_sec - self.timeline_start).max(0.0)
    }
}

/// Multi-track video layer (`V1..Vn`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VideoTrackSpec {
    /// Stable track identifier (e.g. `"V1"`, `"V2"`).
    pub id: String,
    /// Display name.
    #[serde(default)]
    pub name: String,
    /// Track visibility toggle (`true` = visible).
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Edit lock toggle (`true` prevents atomic edits).
    #[serde(default)]
    pub locked: bool,
    /// Solo toggle (when any video track is soloed, only soloed enabled tracks render).
    #[serde(default)]
    pub solo: bool,
    /// Master track opacity `[0.0, 1.0]`.
    #[serde(default = "default_one_f32")]
    pub opacity: f32,
    /// Track compositing blend mode.
    #[serde(default)]
    pub blend: BlendMode,
    /// Ordered video clips on this track.
    #[serde(default)]
    pub clips: Vec<NleVideoClip>,
}

impl VideoTrackSpec {
    /// Create an empty enabled video track.
    pub fn new(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            enabled: true,
            locked: false,
            solo: false,
            opacity: 1.0,
            blend: BlendMode::Alpha,
            clips: Vec::new(),
        }
    }
}

/// Multi-track audio lane (`A1..An`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioTrackSpec {
    /// Stable track identifier (e.g. `"A1"`, `"A2"`).
    pub id: String,
    /// Display name.
    #[serde(default)]
    pub name: String,
    /// Mute toggle.
    #[serde(default)]
    pub mute: bool,
    /// Solo toggle.
    #[serde(default)]
    pub solo: bool,
    /// Edit lock toggle.
    #[serde(default)]
    pub locked: bool,
    /// Track fader gain in dB (`0.0` unity).
    #[serde(default)]
    pub gain_db: f32,
    /// Track stereo pan (`-1.0..+1.0`).
    #[serde(default)]
    pub pan: f32,
    /// Target mixer bus name (default `"master"`).
    #[serde(default = "default_master_bus")]
    pub bus: String,
    /// Ordered audio clips on this track.
    #[serde(default)]
    pub clips: Vec<NleAudioClip>,
}

impl AudioTrackSpec {
    /// Create an empty unmuted audio track routed to `"master"`.
    pub fn new(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            mute: false,
            solo: false,
            locked: false,
            gain_db: 0.0,
            pan: 0.0,
            bus: "master".to_owned(),
            clips: Vec::new(),
        }
    }
}

/// Top-level Premiere Pro / DaVinci Resolve Multi-Track NLE Sequence specification.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NleSequenceSpec {
    /// Human-readable sequence title.
    #[serde(default)]
    pub title: String,
    /// Output frame width in pixels (default `1920`).
    #[serde(default = "default_width")]
    pub width: u32,
    /// Output frame height in pixels (default `1080`).
    #[serde(default = "default_height")]
    pub height: u32,
    /// Exact rational frame-rate numerator (e.g. `60` or `24000`).
    #[serde(default = "default_fps_num")]
    pub fps_num: u32,
    /// Exact rational frame-rate denominator (e.g. `1` or `1001`).
    #[serde(default = "default_fps_den")]
    pub fps_den: u32,
    /// Registered source media pool (video / audio / image / LUT items).
    #[serde(default)]
    pub media_pool: HashMap<String, MediaPoolItem>,
    /// Multi-track video layers (`V1..Vn`, bottom-to-top compositing order).
    #[serde(default)]
    pub video_tracks: Vec<VideoTrackSpec>,
    /// Multi-track audio lanes (`A1..An`).
    #[serde(default)]
    pub audio_tracks: Vec<AudioTrackSpec>,
    /// Adjustment layers applying grading/LUT/curves/HSL/shader to all lower video tracks.
    #[serde(default)]
    pub adjustment_tracks: Vec<AdjustmentTrackSpec>,
    /// Subtitle and word-level karaoke tracks.
    #[serde(default)]
    pub subtitle_tracks: Vec<SubtitleTrackSpec>,
    /// Reusable nested sub-sequences (`compound_id -> NleSequenceSpec`).
    #[serde(default)]
    pub compound_clips: HashMap<String, NleSequenceSpec>,
    /// Timeline markers and chapter points.
    #[serde(default)]
    pub markers: Vec<TimelineMarker>,
    /// Optional sequence musical tempo in BPM.
    #[serde(default)]
    pub bpm: Option<f64>,
    /// Optional target integrated loudness in LUFS for `AudioMixer` (e.g. `Some(-14.0)`).
    #[serde(default)]
    pub target_lufs: Option<f32>,
    /// Automatic BGM ducking attenuation in dB when voiceover clips play.
    #[serde(default = "default_voiceover_duck_db")]
    pub voiceover_duck_db: f32,
    /// When `true`, evaluation resolves proxy media paths where available.
    #[serde(default)]
    pub use_proxies: bool,
}

impl Default for NleSequenceSpec {
    fn default() -> Self {
        Self::new("Untitled Sequence", 1920, 1080, 60, 1)
    }
}

impl NleSequenceSpec {
    /// Create a new empty sequence with given resolution and rational frame rate.
    pub fn new(
        title: impl Into<String>,
        width: u32,
        height: u32,
        fps_num: u32,
        fps_den: u32,
    ) -> Self {
        Self {
            title: title.into(),
            width: width.max(2),
            height: height.max(2),
            fps_num: fps_num.max(1),
            fps_den: fps_den.max(1),
            media_pool: HashMap::new(),
            video_tracks: Vec::new(),
            audio_tracks: Vec::new(),
            adjustment_tracks: Vec::new(),
            subtitle_tracks: Vec::new(),
            compound_clips: HashMap::new(),
            markers: Vec::new(),
            bpm: None,
            target_lufs: Some(-14.0),
            voiceover_duck_db: -7.0,
            use_proxies: false,
        }
    }

    /// Return the sequence frame rate as a `vmotion_core::Rational` (safe fallback `60/1`).
    #[inline]
    pub fn fps(&self) -> Rational {
        Rational::new(self.fps_num, self.fps_den).unwrap_or(Rational::FPS_60)
    }

    /// Return the sequence frame rate as floating-point frames per second.
    #[inline]
    pub fn fps_f64(&self) -> f64 {
        let den = f64::from(self.fps_den.max(1));
        f64::from(self.fps_num.max(1)) / den
    }

    /// Compute the total timeline duration across all video, audio, adjustment, and subtitle tracks.
    pub fn duration_sec(&self) -> f64 {
        let mut max_end = 0.0f64;
        for t in &self.video_tracks {
            for c in &t.clips {
                max_end = max_end.max(c.timeline_end());
            }
        }
        for t in &self.audio_tracks {
            for c in &t.clips {
                max_end = max_end.max(c.timeline_end());
            }
        }
        for t in &self.adjustment_tracks {
            for c in &t.clips {
                max_end = max_end.max(c.timeline_end());
            }
        }
        for t in &self.subtitle_tracks {
            for c in &t.cues {
                max_end = max_end.max(c.end_sec);
            }
        }
        max_end
    }

    /// Validate sequence invariants (dimensions, frame rate, non-negative timings, and acyclic compound clips).
    pub fn validate(&self) -> Result<(), NleError> {
        if self.width == 0 || self.height == 0 {
            return Err(NleError::InvalidEdit(
                "sequence width and height must be positive".to_owned(),
            ));
        }
        if self.fps_num == 0 || self.fps_den == 0 {
            return Err(NleError::InvalidEdit(
                "sequence fps_num and fps_den must be positive".to_owned(),
            ));
        }
        for t in &self.video_tracks {
            for c in &t.clips {
                if !c.timeline_start.is_finite()
                    || c.timeline_start < 0.0
                    || !c.duration.is_finite()
                    || c.duration < 0.0
                    || !c.source_in.is_finite()
                    || c.source_in < 0.0
                {
                    return Err(NleError::InvalidTime {
                        time: c.timeline_start,
                        reason: format!("video clip '{}' has invalid negative/NaN timing", c.id),
                    });
                }
                if let Some(cid) = &c.compound_id
                    && !self.compound_clips.contains_key(cid)
                {
                    return Err(NleError::CompoundClipNotFound(cid.clone()));
                }
            }
        }
        for t in &self.audio_tracks {
            for c in &t.clips {
                if !c.timeline_start.is_finite()
                    || c.timeline_start < 0.0
                    || !c.duration.is_finite()
                    || c.duration < 0.0
                    || !c.source_in.is_finite()
                    || c.source_in < 0.0
                {
                    return Err(NleError::InvalidTime {
                        time: c.timeline_start,
                        reason: format!("audio clip '{}' has invalid negative/NaN timing", c.id),
                    });
                }
            }
        }
        let mut visiting = HashSet::new();
        self.check_compound_cycles(&mut visiting)?;
        Ok(())
    }

    fn check_compound_cycles(&self, visiting: &mut HashSet<String>) -> Result<(), NleError> {
        let mut keys: Vec<&String> = self.compound_clips.keys().collect();
        keys.sort();
        for key in keys {
            if !visiting.insert(key.clone()) {
                return Err(NleError::CircularCompoundClip(key.clone()));
            }
            if let Some(sub) = self.compound_clips.get(key) {
                for vt in &sub.video_tracks {
                    for clip in &vt.clips {
                        if let Some(cid) = &clip.compound_id {
                            if visiting.contains(cid) {
                                return Err(NleError::CircularCompoundClip(cid.clone()));
                            }
                            if let Some(nested) =
                                sub.compound_clips.get(cid).or_else(|| self.compound_clips.get(cid))
                            {
                                visiting.insert(cid.clone());
                                nested.check_compound_cycles(visiting)?;
                                visiting.remove(cid);
                            }
                        }
                    }
                }
                sub.check_compound_cycles(visiting)?;
            }
            visiting.remove(key);
        }
        Ok(())
    }
}

/// Compact AI-friendly JSON schema reference for `NleSequenceSpec`, atomic `NleEditOp`s,
/// scopes, and interchange (`< 2.5 KB` serialized JSON for minimal MCP context cost).
pub fn compact_nle_schema_guide() -> serde_json::Value {
    serde_json::json!({
        "schema": "vmotion.nle.v1",
        "sequence": {
            "fields": ["title", "width", "height", "fps_num", "fps_den", "media_pool", "video_tracks", "audio_tracks", "adjustment_tracks", "subtitle_tracks", "compound_clips", "markers", "bpm", "target_lufs", "voiceover_duck_db", "use_proxies"],
            "media_pool_item": { "id": "str", "kind": "video|audio|image|lut", "path": "str", "proxy_path?": "str", "duration_sec?": "f64" },
            "video_clip": { "id": "str", "media_id?|compound_id?": "str", "timeline_start": "f64", "duration": "f64", "source_in": "f64", "speed_ramp": "[{local_time_sec,speed,easing}]", "transform": "{x,y,scale_x,scale_y,rotation_rad,crop_ltrb,opacity}", "effect": "{chroma_key,mask,curves,hsl_qualifier,opacity}", "grade": "ColorGrade3Way", "lut_id?": "str", "transition_in?|transition_out?": "{kind,duration_sec}", "linked_audio_clip_id?": "str" },
            "audio_clip": { "id": "str", "media_id": "str", "timeline_start": "f64", "duration": "f64", "source_in": "f64", "gain_db": "f32", "pan": "-1..1", "fade_in": "f64", "fade_out": "f64", "is_voiceover": "bool", "linked_video_clip_id?": "str" }
        },
        "ops": {
            "razor_cut": ["track_id", "time_sec"],
            "ripple_delete": ["track_id", "clip_id"],
            "ripple_trim": ["track_id", "clip_id", "delta_start", "delta_end"],
            "roll_edit": ["track_id", "cut_time_sec", "delta_sec"],
            "slip_edit": ["track_id", "clip_id", "delta_source_sec"],
            "slide_edit": ["track_id", "clip_id", "delta_timeline_sec"],
            "split_av_jl_cut": ["video_clip_id", "audio_head_delta_sec", "audio_tail_delta_sec"],
            "nest_compound_clip": ["name", "track_id", "clip_ids"],
            "auto_silence_cut": ["audio_track_id", "clip_id", "threshold_db", "min_silence_sec", "padding_sec", "ripple_video_track_id?"],
            "auto_beat_assembly": ["video_track_id", "media_ids", "beat_times_sec", "transition?"],
            "upsert_marker": ["id", "time_sec", "duration_sec", "name", "color", "comment"],
            "set_clip_grade": ["track_id", "clip_id", "grade", "lut_id?", "lut_strength?"],
            "set_clip_chroma_key": ["track_id", "clip_id", "chroma_key"],
            "set_clip_mask": ["track_id", "clip_id", "mask"],
            "set_clip_speed_ramp": ["track_id", "clip_id", "speed_ramp"]
        },
        "scopes": "compute_frame_scopes(w,h,rgba8) -> 64-bin luma histogram, RGB parade, clip ratios, saturation, skin-tone vector, diagnostic hints",
        "interchange": ["fcpxml (v1.10 bidirectional)", "otio (OpenTimelineIO Timeline.1 JSON bidirectional)"]
    })
}
