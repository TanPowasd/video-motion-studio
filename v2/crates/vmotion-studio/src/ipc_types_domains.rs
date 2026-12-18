//! Domain-specific UI state types (`Timeline`, `EditInspector`, `Motion`, `Music`, `Forge3D`)
//! matching `v2/studio-ui/src/ipc/types.ts` 1:1.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as JsonValue};
use std::collections::BTreeMap;

/// Stereo audio waveform peak buckets attached to timeline audio clips.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WaveformData {
    /// Left channel peak amplitudes in `[0, 1]`.
    pub left: Vec<f32>,
    /// Right channel peak amplitudes in `[0, 1]`.
    pub right: Vec<f32>,
}

/// Timeline track category.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TrackKind {
    /// Video compositing track (`V1..Vn`).
    Video,
    /// Audio track (`A1..An`).
    Audio,
    /// Color/LUT adjustment layer track (`ADJ1..`).
    Adjustment,
    /// Subtitle / karaoke lyrics track (`SUB1..`).
    Subtitle,
    /// Code-first / motion layer track (`MOT1..`).
    Motion,
}

/// Individual clip item displayed in the bottom `TimelinePanel`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineClip {
    /// Unique clip ID.
    pub id: String,
    /// Owning track ID.
    pub track_id: String,
    /// Human-readable clip label.
    pub label: String,
    /// Timeline start time in seconds.
    pub start_sec: f64,
    /// Timeline duration in seconds.
    pub duration_sec: f64,
    /// Source trim-in offset in seconds.
    pub source_in_sec: f64,
    /// Accent hex color for timeline rendering.
    pub color: String,
    /// Optional flag indicating non-destructive overrides exist.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub has_override: Option<bool>,
    /// Optional incoming transition name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transition_in: Option<String>,
    /// Optional downsampled waveform peaks for audio clips.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waveform: Option<WaveformData>,
}

/// Timeline track header entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimelineTrack {
    /// Stable track ID.
    pub id: String,
    /// Track display label.
    pub name: String,
    /// Track category.
    pub kind: TrackKind,
    /// Mute toggle.
    pub muted: bool,
    /// Solo toggle.
    pub solo: bool,
    /// Edit lock toggle.
    pub locked: bool,
    /// Visibility toggle.
    pub visible: bool,
}

/// Timeline chapter / beat marker entry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineMarker {
    /// Stable marker ID.
    pub id: String,
    /// Marker position in seconds.
    pub time_sec: f64,
    /// Marker label.
    pub label: String,
    /// Marker hex color.
    pub color: String,
}

/// Media pool asset entry shown in the DaVinci Media Pool pane.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaPoolItemUi {
    /// Stable media pool identifier.
    pub id: String,
    /// Display filename.
    pub name: String,
    /// Asset kind (`"video"`, `"audio"`, `"image"`, `"lut"`).
    pub kind: String,
    /// Project-relative path.
    pub path: String,
    /// Duration in seconds (when known).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_sec: Option<f64>,
    /// Pixel width (when known).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    /// Pixel height (when known).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    /// Whether this media carries audio.
    pub has_audio: bool,
}

/// Multi-track timeline state snapshot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineState {
    /// Ordered tracks.
    pub tracks: Vec<TimelineTrack>,
    /// Clips across all tracks.
    pub clips: Vec<TimelineClip>,
    /// Timeline markers.
    pub markers: Vec<TimelineMarker>,
    /// Imported media assets registered in `NleSequenceSpec::media_pool`.
    #[serde(default)]
    pub media_pool: Vec<MediaPoolItemUi>,
    /// Currently selected clip ID.
    pub selected_clip_id: Option<String>,
    /// Work-area in point in seconds.
    pub in_sec: f64,
    /// Work-area out point in seconds.
    pub out_sec: f64,
}

/// Clip spatial transform, crop, and speed multiplier shown in Edit Inspector.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipTransformEffect {
    /// X offset in pixels.
    pub x: f32,
    /// Y offset in pixels.
    pub y: f32,
    /// Uniform scale factor.
    pub scale: f32,
    /// Rotation angle in degrees.
    pub rotation_deg: f32,
    /// Opacity `[0, 1]`.
    pub opacity: f32,
    /// Left crop fraction `[0, 1]`.
    pub crop_left: f32,
    /// Right crop fraction `[0, 1]`.
    pub crop_right: f32,
    /// Top crop fraction `[0, 1]`.
    pub crop_top: f32,
    /// Bottom crop fraction `[0, 1]`.
    pub crop_bottom: f32,
    /// Playback speed multiplier.
    pub speed: f32,
}

impl Default for ClipTransformEffect {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            scale: 1.0,
            rotation_deg: 0.0,
            opacity: 1.0,
            crop_left: 0.0,
            crop_right: 0.0,
            crop_top: 0.0,
            crop_bottom: 0.0,
            speed: 1.0,
        }
    }
}

/// DaVinci-style 3-way color wheel parameters for `studio-ui`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ColorGrade3WayUi {
    /// Shadows RGB offset.
    pub lift: [f32; 3],
    /// Midtones RGB multiplier.
    pub gamma: [f32; 3],
    /// Highlights RGB multiplier.
    pub gain: [f32; 3],
    /// Contrast multiplier.
    pub contrast: f32,
    /// Saturation multiplier.
    pub saturation: f32,
    /// Color temperature shift.
    pub temperature: f32,
    /// Green/magenta tint shift.
    pub tint: f32,
}

impl Default for ColorGrade3WayUi {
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

/// Control knot on an RGB/Luma grading curve.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CurvePointUi {
    /// Input coordinate `[0, 1]`.
    pub x: f32,
    /// Output coordinate `[0, 1]`.
    pub y: f32,
}

/// Master Luma and R/G/B curve knot lists.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CurveChannelsUi {
    /// Master luma knots.
    pub luma: Vec<CurvePointUi>,
    /// Red channel knots.
    pub r: Vec<CurvePointUi>,
    /// Green channel knots.
    pub g: Vec<CurvePointUi>,
    /// Blue channel knots.
    pub b: Vec<CurvePointUi>,
}

impl Default for CurveChannelsUi {
    fn default() -> Self {
        let linear = vec![
            CurvePointUi { x: 0.0, y: 0.0 },
            CurvePointUi { x: 0.5, y: 0.5 },
            CurvePointUi { x: 1.0, y: 1.0 },
        ];
        Self {
            luma: linear.clone(),
            r: linear.clone(),
            g: linear.clone(),
            b: linear,
        }
    }
}

/// GPU Chroma Key state shown in Edit Inspector.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChromaKeyStateUi {
    /// Whether chroma keying is active.
    pub enabled: bool,
    /// Hex key color (e.g. `#00c853`).
    pub key_color: String,
    /// Chroma similarity threshold.
    pub similarity: f32,
    /// Matte edge feathering smoothness.
    pub smoothness: f32,
    /// Green/blue spill suppression strength.
    pub spill_suppress: f32,
}

impl Default for ChromaKeyStateUi {
    fn default() -> Self {
        Self {
            enabled: false,
            key_color: "#00c853".to_owned(),
            similarity: 0.30,
            smoothness: 0.12,
            spill_suppress: 0.50,
        }
    }
}

/// Analytic GPU vector mask state shown in Edit Inspector.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VectorMaskStateUi {
    /// Mask shape (`"none"`, `"rect"`, or `"ellipse"`).
    pub shape: String,
    /// Feathering radius in pixels.
    pub feather_px: f32,
    /// Invert mask alpha.
    pub invert: bool,
    /// Normalized center X `[0, 1]`.
    pub cx: f32,
    /// Normalized center Y `[0, 1]`.
    pub cy: f32,
    /// Normalized half-width `[0, 1]`.
    pub rx: f32,
    /// Normalized half-height `[0, 1]`.
    pub ry: f32,
}

impl Default for VectorMaskStateUi {
    fn default() -> Self {
        Self {
            shape: "none".to_owned(),
            feather_px: 16.0,
            invert: false,
            cx: 0.5,
            cy: 0.5,
            rx: 0.35,
            ry: 0.35,
        }
    }
}

/// Live AI-readable video scopes payload (`scopes_update`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoScopesUi {
    /// Mean BT.709 luma `[0, 1]`.
    pub luma_mean: f32,
    /// Mean red `[0, 1]`.
    pub r_mean: f32,
    /// Mean green `[0, 1]`.
    pub g_mean: f32,
    /// Mean blue `[0, 1]`.
    pub b_mean: f32,
    /// Percentage of crushed black pixels (`0..100`).
    pub black_clip_pct: f32,
    /// Percentage of clipped highlight pixels (`0..100`).
    pub white_clip_pct: f32,
    /// Skin-tone I-line deviation in degrees.
    pub skin_deviation_deg: f32,
    /// 16-bin luma histogram scaled for compact UI bar display.
    pub histogram_luma: Vec<f32>,
}

impl Default for VideoScopesUi {
    fn default() -> Self {
        Self {
            luma_mean: 0.0,
            r_mean: 0.0,
            g_mean: 0.0,
            b_mean: 0.0,
            black_clip_pct: 0.0,
            white_clip_pct: 0.0,
            skin_deviation_deg: 0.0,
            histogram_luma: vec![0.0; 16],
        }
    }
}

/// Single keyframe knot displayed in the After Effects dopesheet & Graph Editor.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyframeUi {
    /// Clip- or layer-local timestamp in seconds.
    pub time_sec: f64,
    /// Scalar channel value at `time_sec`.
    pub value: f32,
    /// Outgoing easing curve (`"linear"`, `"ease_in_out"`, `"ease_out"`, `"ease_in"`, `"back_out"`, `"hold"`).
    pub easing: String,
}

/// Active GPU transition attached to a clip boundary.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipTransitionUi {
    /// Transition shader style (`"cross_dissolve"`, `"hdr_flash"`, `"whip_pan"`, `"zoom_punch"`, `"glitch_split"`, `"diagonal_wipe"`).
    pub kind: String,
    /// Transition duration in seconds.
    pub duration_sec: f64,
}

/// No-code After Effects motion graphics layer (`Text2D`, `Shape2D`, `GlassPanel`) persisted in `project.vmotion.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AeLayerUi {
    /// Stable layer ID.
    pub id: String,
    /// Graphic layer kind (`"text"`, `"shape"`, or `"glass"`).
    pub kind: String,
    /// Human-readable display name.
    pub name: String,
    /// Visibility toggle.
    pub enabled: bool,
    /// Timeline activation start in seconds.
    pub start_sec: f64,
    /// Timeline activation end in seconds.
    pub end_sec: f64,
    /// Evaluated X coordinate (1080p ref px).
    pub x: f32,
    /// Evaluated Y coordinate (1080p ref px).
    pub y: f32,
    /// Evaluated width (1080p ref px).
    pub width: f32,
    /// Evaluated height (1080p ref px).
    pub height: f32,
    /// Evaluated rotation in degrees.
    pub rotation_deg: f32,
    /// Primary sRGB hex color.
    pub color: String,
    /// Secondary/stroke/accent sRGB hex color.
    pub accent_color: String,
    /// Compositing blend mode (`"alpha"`, `"additive"`, `"screen"`, `"multiply"`, `"difference"`).
    pub blend: String,
    /// Text string for `"text"` layers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Font size for `"text"` layers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_size: Option<f32>,
    /// Typography mode (`"standard"`, `"outlined"`, `"redaction_wipe"`, `"karaoke"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text_mode: Option<String>,
    /// HDR text glow radius in pixels.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub glow_radius: Option<f32>,
    /// Analytic shape primitive for `"shape"` layers (`"rounded_rect"`, `"circle"`, `"ring"`, `"star"`, `"polygon"`, `"swiss_sparkle"`, `"cross"`, `"chevron"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shape: Option<String>,
    /// Corner radius in pixels (`"shape"` / `"glass"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub corner_radius: Option<f32>,
    /// Border stroke width in pixels (`"shape"` / `"glass"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke_width: Option<f32>,
    /// Frosted glass blur radius in pixels (`"glass"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blur_radius: Option<f32>,
    /// Keyframed channels (`"x"`, `"y"`, `"rotationDeg"`, `"width"`).
    #[serde(default)]
    pub keyframes: BTreeMap<String, Vec<KeyframeUi>>,
}

/// Composition-level GPU PostFX effect stack (Bloom, Chromatic Aberration, Radial Blur, Halation, Grain, Halftone, Mosaic).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompPostFxUi {
    /// HDR Bloom intensity (`0..2`).
    pub bloom_intensity: f32,
    /// Optical chromatic aberration in pixels (`0..12`).
    pub chromatic_aberration_px: f32,
    /// Edge vignette strength (`0..1`).
    pub vignette: f32,
    /// CRT scanlines strength (`0..1`).
    pub scanlines: f32,
    /// Film grain intensity (`0..0.15`).
    pub film_grain: f32,
    /// Analog warm edge halation (`0..1`).
    pub halation_strength: f32,
    /// Radial zoom/burst motion blur (`0..1`).
    pub radial_blur_strength: f32,
    /// Halftone dot-matrix blend (`0..1`).
    pub halftone_strength: f32,
    /// Adaptive quadtree mosaic blend (`0..1`).
    pub quadtree_strength: f32,
    /// Exposure multiplier (`0.2..2.5`).
    pub exposure: f32,
}

impl Default for CompPostFxUi {
    fn default() -> Self {
        Self {
            bloom_intensity: 0.0,
            chromatic_aberration_px: 0.0,
            vignette: 0.0,
            scanlines: 0.0,
            film_grain: 0.0,
            halation_strength: 0.0,
            radial_blur_strength: 0.0,
            halftone_strength: 0.0,
            quadtree_strength: 0.0,
            exposure: 1.0,
        }
    }
}

/// Complete Edit & AE Compositing inspector state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditInspectorState {
    /// Clip spatial transform and speed.
    pub transform: ClipTransformEffect,
    /// DaVinci 3-way color grade.
    pub grade: ColorGrade3WayUi,
    /// RGB + Luma curves.
    pub curves: CurveChannelsUi,
    /// GPU chroma keyer parameters.
    pub chroma_key: ChromaKeyStateUi,
    /// Analytic vector mask parameters.
    pub vector_mask: VectorMaskStateUi,
    /// Live video scope measurements.
    pub scopes: VideoScopesUi,
    /// Selected clip start timestamp in seconds.
    #[serde(default)]
    pub clip_start_sec: f64,
    /// Selected clip duration in seconds.
    #[serde(default)]
    pub clip_duration_sec: f64,
    /// Selected clip compositing blend mode.
    #[serde(default = "default_blend_alpha")]
    pub blend_mode: String,
    /// Selected clip incoming GPU transition.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transition_in: Option<ClipTransitionUi>,
    /// Selected clip keyframed transform channels (`"x"`, `"y"`, `"scale"`, `"rotationDeg"`, `"opacity"`).
    #[serde(default)]
    pub keyframes: BTreeMap<String, Vec<KeyframeUi>>,
    /// No-code AE motion graphics layers (`Text2D`, `Shape2D`, `GlassPanel`) in the active composition.
    #[serde(default)]
    pub ae_layers: Vec<AeLayerUi>,
    /// Composition-wide GPU PostFX effect stack.
    #[serde(default)]
    pub post_fx: CompPostFxUi,
}

fn default_blend_alpha() -> String {
    "alpha".to_owned()
}

impl Default for EditInspectorState {
    fn default() -> Self {
        Self {
            transform: ClipTransformEffect::default(),
            grade: ColorGrade3WayUi::default(),
            curves: CurveChannelsUi::default(),
            chroma_key: ChromaKeyStateUi::default(),
            vector_mask: VectorMaskStateUi::default(),
            scopes: VideoScopesUi::default(),
            clip_start_sec: 0.0,
            clip_duration_sec: 0.0,
            blend_mode: default_blend_alpha(),
            transition_in: None,
            keyframes: BTreeMap::new(),
            ae_layers: Vec::new(),
            post_fx: CompPostFxUi::default(),
        }
    }
}

/// Retained motion node entry displayed in the Motion workspace tree & inspector.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MotionNodeUi {
    /// Stable node identifier.
    pub id: String,
    /// Human-readable label.
    pub label: String,
    /// Component/layer tag (`"Text"`, `"Shape2D"`, `"Canvas"`, `"PostFX"`, etc.).
    pub kind: String,
    /// Nesting depth in the tree.
    pub depth: u32,
    /// Source filename.
    pub source_file: String,
    /// 1-based source line number.
    pub source_line: u32,
    /// Whether any non-destructive override targets this node.
    pub has_override: bool,
    /// Scalar/string/bool evaluated properties editable in the inspector.
    pub props: Map<String, JsonValue>,
}

/// Non-destructive stable-ID override entry displayed in Motion workspace.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverrideEntryUi {
    /// Target stable node ID.
    pub node_id: String,
    /// Overridden property name.
    pub prop: String,
    /// Active override JSON value.
    pub value: JsonValue,
    /// Optional original source value before override.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub original_value: Option<JsonValue>,
    /// Whether the underlying source attribute is dynamic (kept safely in overrides).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dynamic: Option<bool>,
}

/// Synthesizer engine kind displayed in the FL-style Music channel rack.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SynthEngineKind {
    /// Subtractive synth.
    Subtractive,
    /// Wavetable synth.
    Wavetable,
    /// 4-Operator FM synth.
    Fm4,
    /// Physical 808/909 drum synth.
    Drum,
    /// SoundFont 2 instrument.
    Sf2,
}

/// Single instrument channel row in `MusicWorkspace`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MusicChannelUi {
    /// Stable channel ID.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Synth engine category.
    pub engine: SynthEngineKind,
    /// Accent color hex.
    pub color: String,
    /// 16- or 32-step boolean trigger strip.
    pub steps: Vec<bool>,
    /// Channel mute toggle.
    pub muted: bool,
    /// Channel solo toggle.
    pub solo: bool,
    /// Low-pass filter cutoff frequency in Hz.
    pub cutoff_hz: f32,
    /// Filter resonance `[0, 1]`.
    pub resonance: f32,
    /// Amplitude attack in ms.
    pub attack_ms: f32,
    /// Amplitude release in ms.
    pub release_ms: f32,
    /// Unison stack voice count.
    pub unison: u8,
    /// Unison detune spread `[0, 1]`.
    pub detune: f32,
    /// Reverb send amount `[0, 1]`.
    pub reverb_send: f32,
    /// Delay send amount `[0, 1]`.
    pub delay_send: f32,
    /// Optional SoundFont preset name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sf2_preset: Option<String>,
}

/// Single piano roll note in `MusicWorkspace`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PianoNoteUi {
    /// Deterministic UI note ID.
    pub id: String,
    /// Owning channel ID.
    pub channel_id: String,
    /// MIDI pitch `0..=127`.
    pub pitch: u8,
    /// Start step index.
    pub start_step: u32,
    /// Duration in steps.
    pub duration_steps: u32,
    /// Normalized velocity `[0, 1]`.
    pub velocity: f32,
}

/// Mixer bus strip in `MusicWorkspace`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MixerStripUi {
    /// Stable bus ID.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Gain fader in dB.
    pub gain_db: f32,
    /// Stereo pan `[-1, 1]`.
    pub pan: f32,
    /// Bus mute toggle.
    pub muted: bool,
    /// Bus solo toggle.
    pub solo: bool,
    /// Optional sidechain trigger source ID.
    pub sidechain_source: Option<String>,
    /// Whether sidechain compression is active on this strip.
    pub sidechain_active: bool,
    /// Left channel peak meter `[0, 1]`.
    pub peak_l: f32,
    /// Right channel peak meter `[0, 1]`.
    pub peak_r: f32,
}

/// Pattern summary entry in `MusicWorkspace`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MusicPatternSummaryUi {
    /// Pattern ID.
    pub id: String,
    /// Pattern display name.
    pub name: String,
    /// Pattern bar count.
    pub bars: u32,
}

/// Complete Music workspace state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MusicStateUi {
    /// Song BPM.
    pub bpm: f64,
    /// Scale lock label (e.g. `"C Minor"`).
    pub scale_lock: String,
    /// Active step count (`16` or `32`).
    pub step_count: u32,
    /// Selected pattern ID.
    pub active_pattern_id: String,
    /// Available song patterns.
    pub patterns: Vec<MusicPatternSummaryUi>,
    /// Instrument channels.
    pub channels: Vec<MusicChannelUi>,
    /// Selected channel ID.
    pub selected_channel_id: String,
    /// Active pattern piano-roll notes.
    pub notes: Vec<PianoNoteUi>,
    /// Mixer bus strips.
    pub mixer: Vec<MixerStripUi>,
    /// Integrated loudness in LUFS.
    pub master_lufs: f32,
    /// Master true peak in dBTP.
    pub master_peak_db: f32,
}

/// 3D Forge part/node outline entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Forge3DNodeUi {
    /// Stable node ID.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Geometry operator kind (`extrude`, `lathe`, `loft`, `subd`, `sdf_union`, `sdf_subtract`, `sdf_prim`, `group`).
    pub op_kind: String,
    /// Tree nesting depth.
    pub depth: u32,
    /// Bound material ID.
    pub material_id: String,
}

/// 3D Forge PBR material inspector entry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Forge3DMaterialUi {
    /// Material ID.
    pub id: String,
    /// Material display name.
    pub name: String,
    /// Albedo sRGB hex color.
    pub base_color: String,
    /// Metallic factor `[0, 1]`.
    pub metallic: f32,
    /// Roughness factor `[0.04, 1]`.
    pub roughness: f32,
    /// Emissive intensity multiplier.
    pub emissive: f32,
    /// Optical glass transmission `[0, 1]`.
    pub transmission: f32,
    /// Dielectric index of refraction.
    pub ior: f32,
}

/// Skeleton bone entry in 3D Forge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkeletonJointUi {
    /// Joint ID.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Parent joint ID.
    pub parent: Option<String>,
    /// Optional IK constraint target ID.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ik_target: Option<String>,
}

/// 3D Forge animation clip summary.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Forge3DAnimUi {
    /// Clip ID / name.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Clip duration in seconds.
    pub duration_sec: f64,
    /// Whether this clip synchronizes to musical beats.
    pub beat_sync: bool,
}

/// Complete 3D Forge workspace state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Forge3DStateUi {
    /// Geometry node tree.
    pub nodes: Vec<Forge3DNodeUi>,
    /// Currently selected node ID.
    pub selected_node_id: String,
    /// Editable PBR materials.
    pub materials: Vec<Forge3DMaterialUi>,
    /// Skeleton joints.
    pub skeleton_joints: Vec<SkeletonJointUi>,
    /// Animation clips.
    pub animations: Vec<Forge3DAnimUi>,
    /// Active animation clip ID.
    pub active_animation_id: String,
    /// Total compiled vertex count.
    pub vertex_count: usize,
    /// Total compiled triangle count.
    pub triangle_count: usize,
    /// Most recently exported `.glb` path, if any.
    pub last_glb_path: Option<String>,
}
