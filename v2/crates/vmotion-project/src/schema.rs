//! Declarative, AI-friendly `.vmotion.json` Project IR covering BOTH high-aesthetic PV Production
//! (3D Clay/PBR/Toon Raster, Matte-Breakout, DXR 1.1 Path Tracing & Optical Glass, 3D->2D HUD Tracking,
//! Quadtree Mosaic, Halftone, Radial Motion Blur, Frosted Glass Panels, Custom WGSL, Outlined/Redaction/Karaoke Text)
//! AND Non-Linear AI Video Editing (Multi-MP4 Ingest, Automatic Beat-Peak Cutting, Speed Ramps, 6 HDR GPU Transitions,
//! Multi-Track Sidechain Ducked -14 LUFS Audio, and Adobe `.cube` 3D LUTs).

use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use vmotion_core::{
    AudioGpuFrame, BlendMode, ColorGrade3Way, Easing, HdrColor, Keyframe, KeyframeTrack,
    MeshShadingMode, PvStylizeSettings, TransitionKind,
};

/// Current `.vmotion.json` schema version.
pub const PROJECT_SCHEMA_VERSION: u32 = 2;

/// Named easing selector for JSON keyframes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EasingName {
    /// Step hold until next key.
    Hold,
    /// Linear interpolation.
    #[default]
    Linear,
    /// Smooth cubic ease-in-out.
    EaseInOutCubic,
    /// Snappy exponential ease-out (PV impact settle).
    EaseOutExpo,
    /// Exponential ease-in (build-up surge).
    EaseInExpo,
    /// Slight overshoot ease-out.
    BackOut,
}

impl EasingName {
    /// Convert to Layer 1 `vmotion_core::Easing`.
    #[inline]
    pub fn to_core(self) -> Easing {
        match self {
            Self::Hold => Easing::Hold,
            Self::Linear => Easing::Linear,
            Self::EaseInOutCubic => Easing::EaseInOutCubic,
            Self::EaseOutExpo => Easing::EaseOutExpo,
            Self::EaseInExpo => Easing::EaseInExpo,
            Self::BackOut => Easing::BackOut,
        }
    }
}

/// Single scalar keyframe entry inside an `AnimScalar::Keyframes` track.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ScalarKey {
    /// Time in seconds (relative to the owning layer's `start_sec`).
    pub t: f64,
    /// Value at time `t`.
    pub v: f32,
    /// Outgoing easing curve toward the next keyframe.
    #[serde(default)]
    pub ease: EasingName,
}

/// Animatable scalar parameter accepting EITHER:
/// - a plain JSON number (`42.0`),
/// - a keyframe array (`{ "keys": [{ "t": 0.0, "v": 6.0, "ease": "ease_out_expo" }, { "t": 1.2, "v": 4.5 }] }`), or
/// - an audio/time-reactive formula (`{ "base": 1.0, "ramp": 0.5, "sin_amp": 0.2, "sin_freq": 3.0, "beat": 0.35 }`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum AnimScalar {
    /// Constant float value (zero boilerplate).
    Const(f32),
    /// Keyframed curve evaluated in local layer time `local_t`.
    Keyframes {
        /// Keyframe stops.
        keys: Vec<ScalarKey>,
    },
    /// Deterministic audio + time reactive formula evaluated in local layer time `local_t`.
    Reactive {
        /// Constant baseline value.
        #[serde(default)]
        base: f32,
        /// Linear slope per second (`base + ramp * local_t`).
        #[serde(default)]
        ramp: f32,
        /// Sine wave amplitude.
        #[serde(default)]
        sin_amp: f32,
        /// Sine wave frequency in rad/s.
        #[serde(default)]
        sin_freq: f32,
        /// Sine wave phase offset in radians.
        #[serde(default)]
        sin_phase: f32,
        /// Beat-pulse gain (`audio.summary[3] * beat`).
        #[serde(default)]
        beat: f32,
        /// Bass band energy gain (`audio.bands_lo[1] * bass`).
        #[serde(default)]
        bass: f32,
        /// Mid-band energy gain (`audio.bands_lo[2] * mid`).
        #[serde(default)]
        mid: f32,
    },
}

impl Default for AnimScalar {
    fn default() -> Self {
        Self::Const(0.0)
    }
}

impl AnimScalar {
    /// Construct a constant `AnimScalar`.
    #[inline]
    pub const fn constant(v: f32) -> Self {
        Self::Const(v)
    }

    /// Evaluate at layer-local timestamp `local_t` with live audio telemetry.
    pub fn eval(&self, local_t: f64, audio: &AudioGpuFrame) -> f32 {
        match self {
            Self::Const(v) => *v,
            Self::Keyframes { keys } => {
                if keys.is_empty() {
                    return 0.0;
                }
                let track = KeyframeTrack::new(
                    keys.iter()
                        .map(|k| Keyframe {
                            time: k.t,
                            value: k.v,
                            easing: k.ease.to_core(),
                        })
                        .collect(),
                );
                track.evaluate(local_t).unwrap_or(0.0)
            }
            Self::Reactive {
                base,
                ramp,
                sin_amp,
                sin_freq,
                sin_phase,
                beat,
                bass,
                mid,
            } => {
                let lt = local_t as f32;
                let osc = if sin_amp.abs() > 1e-6 {
                    (lt * sin_freq + sin_phase).sin() * sin_amp
                } else {
                    0.0
                };
                base + ramp * lt
                    + osc
                    + audio.summary[3] * beat
                    + audio.bands_lo[1] * bass
                    + audio.bands_lo[2] * mid
            }
        }
    }
}

/// Animatable 3D vector (`[x, y, z]` of constants or `AnimScalar` expressions).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnimVec3(pub [AnimScalar; 3]);

impl Default for AnimVec3 {
    fn default() -> Self {
        Self([
            AnimScalar::Const(0.0),
            AnimScalar::Const(0.0),
            AnimScalar::Const(0.0),
        ])
    }
}

impl AnimVec3 {
    /// Construct a constant 3D vector.
    #[inline]
    pub const fn constant(x: f32, y: f32, z: f32) -> Self {
        Self([
            AnimScalar::Const(x),
            AnimScalar::Const(y),
            AnimScalar::Const(z),
        ])
    }

    /// Evaluate all 3 components at `local_t`.
    #[inline]
    pub fn eval(&self, local_t: f64, audio: &AudioGpuFrame) -> Vec3 {
        Vec3::new(
            self.0[0].eval(local_t, audio),
            self.0[1].eval(local_t, audio),
            self.0[2].eval(local_t, audio),
        )
    }
}

/// Linear RGBA color literal (`[r, g, b, a]` or `#RRGGBB` / `#RRGGBBAA` hex string!).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ColorSpec {
    /// Explicit linear HDR `[r, g, b, a]` (values > 1.0 emit HDR Bloom!).
    Rgba([f32; 4]),
    /// Explicit linear HDR `[r, g, b]` with `alpha = 1.0`.
    Rgb([f32; 3]),
    /// sRGB hex string (`"#D4001A"` or `"#141620CC"`), automatically converted to linear light.
    Hex(String),
}

impl Default for ColorSpec {
    fn default() -> Self {
        Self::Rgba([1.0, 1.0, 1.0, 1.0])
    }
}

impl ColorSpec {
    /// Convert to linear `HdrColor`.
    pub fn to_hdr(&self) -> HdrColor {
        match self {
            Self::Rgba([r, g, b, a]) => HdrColor::new(*r, *g, *b, *a),
            Self::Rgb([r, g, b]) => HdrColor::new(*r, *g, *b, 1.0),
            Self::Hex(s) => HdrColor::from_hex(s).unwrap_or(HdrColor::WHITE),
        }
    }
}

/// Top-level `.vmotion.json` declarative project file.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectSpec {
    /// Schema version (currently `2`).
    #[serde(default = "default_version")]
    pub version: u32,
    /// Project display title.
    #[serde(default = "default_title")]
    pub title: String,
    /// Output width in pixels (must be even, `>= 64`).
    #[serde(default = "default_width")]
    pub width: u32,
    /// Output height in pixels (must be even, `>= 64`).
    #[serde(default = "default_height")]
    pub height: u32,
    /// Exact rational frame rate numerator (e.g. `60` or `24000`).
    #[serde(default = "default_fps_num")]
    pub fps_num: u32,
    /// Exact rational frame rate denominator (e.g. `1` or `1001`).
    #[serde(default = "default_fps_den")]
    pub fps_den: u32,
    /// Total timeline duration in seconds.
    #[serde(default = "default_duration")]
    pub duration_sec: f64,
    /// Global deterministic PRNG seed (`determinism_max_diff == 0`).
    #[serde(default = "default_seed")]
    pub seed: u64,
    /// Soundtrack, multi-track voiceover ducking, loudness mastering & lyrics.
    #[serde(default)]
    pub audio: AudioSpec,
    /// External media & asset registry (videos, images, glTF models, `.cube` LUTs, HDRIs, fonts).
    #[serde(default)]
    pub assets: AssetsSpec,
    /// Reusable 3D procedural or glTF mesh definitions referenced by `Raster3D` and `RayTrace3D`.
    #[serde(default)]
    pub meshes: Vec<MeshAssetSpec>,
    /// Ordered timeline tracks & layers (`VideoMontage`, `Camera`, `Raster3D`, `RayTrace3D`,
    /// `GlassPanel`, `Vector2D`, `Image2D`, `Text2D`, `CustomWgsl`, `PostFx`).
    #[serde(default)]
    pub tracks: Vec<LayerItemSpec>,
}

fn default_version() -> u32 {
    PROJECT_SCHEMA_VERSION
}
fn default_title() -> String {
    "Untitled Vmotion v2 Project".to_owned()
}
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
fn default_duration() -> f64 {
    6.0
}
fn default_seed() -> u64 {
    0x2026_0001
}
fn default_true() -> bool {
    true
}
fn default_one() -> f32 {
    1.0
}

impl Default for ProjectSpec {
    fn default() -> Self {
        Self {
            version: default_version(),
            title: default_title(),
            width: default_width(),
            height: default_height(),
            fps_num: default_fps_num(),
            fps_den: default_fps_den(),
            duration_sec: default_duration(),
            seed: default_seed(),
            audio: AudioSpec::default(),
            assets: AssetsSpec::default(),
            meshes: Vec::new(),
            tracks: Vec::new(),
        }
    }
}

/// Multi-track audio, loudness mastering, beat clock & lyrics specification.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioSpec {
    /// Musical tempo in BPM (drives beat clock & beat-reactive expressions).
    #[serde(default = "default_bpm")]
    pub bpm: f64,
    /// Beat clock start offset in seconds.
    #[serde(default)]
    pub beat_offset_sec: f64,
    /// Built-in procedural cyber-PV synth fallback when `clips` is empty (`true` default).
    #[serde(default = "default_true")]
    pub synth_cyber_pv: bool,
    /// Placed external audio clips (`wav`/`mp3`/`flac`/`ogg`) mixed deterministically.
    #[serde(default)]
    pub clips: Vec<AudioClipSpec>,
    /// Automatic BGM attenuation in dB when any `is_voiceover` clip is active (`-7.0` default).
    #[serde(default = "default_duck_db")]
    pub voiceover_duck_db: f32,
    /// Optional target integrated loudness in LUFS (`Some(-14.0)` default for Bilibili/YouTube).
    #[serde(default = "default_target_lufs")]
    pub target_lufs: Option<f32>,
    /// Optional inline `.lrc` lyrics text.
    #[serde(default)]
    pub lyrics_lrc: Option<String>,
    /// Optional path to external `.lrc` or `.srt` subtitle/lyrics file.
    #[serde(default)]
    pub lyrics_file: Option<String>,
    /// Optional inline AI-native music song (`vmotion-music`) rendered deterministically and mixed
    /// into the soundtrack, exposing per-frame `music_triggers` on `PreparedProject`.
    #[serde(default)]
    pub music_song: Option<vmotion_music::MusicSongSpec>,
    /// Optional path to an external `.vmmusic.json` or Standard MIDI (`.mid`) music file.
    #[serde(default)]
    pub music_file: Option<String>,
}

fn default_bpm() -> f64 {
    132.0
}
fn default_duck_db() -> f32 {
    -7.0
}
fn default_target_lufs() -> Option<f32> {
    Some(-14.0)
}

impl Default for AudioSpec {
    fn default() -> Self {
        Self {
            bpm: default_bpm(),
            beat_offset_sec: 0.0,
            synth_cyber_pv: true,
            clips: Vec::new(),
            voiceover_duck_db: default_duck_db(),
            target_lufs: default_target_lufs(),
            lyrics_lrc: None,
            lyrics_file: None,
            music_song: None,
            music_file: None,
        }
    }
}

/// Placed audio clip on the project audio mixer.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioClipSpec {
    /// Path to `.wav`/`.mp3`/`.flac`/`.ogg` file (relative to project file or absolute).
    pub path: String,
    /// Placement start timestamp in seconds.
    #[serde(default)]
    pub timeline_start_sec: f64,
    /// Trim-in offset into the source audio file in seconds.
    #[serde(default)]
    pub source_in_sec: f64,
    /// Optional explicit output clip duration in seconds.
    #[serde(default)]
    pub duration_sec: Option<f64>,
    /// Clip gain in dB (`0.0` unity).
    #[serde(default)]
    pub gain_db: f32,
    /// Fade-in duration in seconds.
    #[serde(default = "default_fade_in")]
    pub fade_in_sec: f64,
    /// Fade-out duration in seconds.
    #[serde(default = "default_fade_out")]
    pub fade_out_sec: f64,
    /// Mark as foreground voiceover/dialogue to auto-duck background music!
    #[serde(default)]
    pub is_voiceover: bool,
}

fn default_fade_in() -> f64 {
    0.02
}
fn default_fade_out() -> f64 {
    0.05
}

/// Named asset registry resolved relative to the `.vmotion.json` directory.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AssetsSpec {
    /// Video clip ID -> path (`mp4`/`mov`/`mkv`/`webm`).
    #[serde(default)]
    pub videos: BTreeMap<String, String>,
    /// Image asset ID -> path (`png`/`jpg`/`webp`).
    #[serde(default)]
    pub images: BTreeMap<String, String>,
    /// 3D glTF / `.glb` model ID -> path.
    #[serde(default)]
    pub models: BTreeMap<String, String>,
    /// Declarative AI 3D model asset ID -> `.vm3d.json` path (`vmotion-model3d`).
    #[serde(default)]
    pub models_3d: BTreeMap<String, String>,
    /// External NLE sequence ID -> `.otio` / `.fcpxml` / `.json` path (`vmotion-nle`).
    #[serde(default)]
    pub nle_sequences: BTreeMap<String, String>,
    /// 3D LUT ID -> `.cube` file path OR `"builtin:cyber_teal_orange"`.
    #[serde(default)]
    pub luts: BTreeMap<String, String>,
    /// 360° HDRI map ID -> `.hdr` file path OR `"builtin:studio"`.
    #[serde(default)]
    pub hdris: BTreeMap<String, String>,
    /// Optional custom `.ttf`/`.otf` font files loaded into HarfBuzz `TextEngine`.
    #[serde(default)]
    pub fonts: Vec<String>,
}

/// Declarative procedural or glTF 3D mesh asset.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MeshAssetSpec {
    /// Stable integer mesh ID referenced by `Raster3D` and `RayTrace3D` instances.
    pub id: u64,
    /// Mesh generator or glTF asset reference.
    #[serde(flatten)]
    pub generator: MeshGeneratorSpec,
}

/// Supported built-in procedural 3D meshes and external glTF imports.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MeshGeneratorSpec {
    /// Procedural jagged impact-crater geological terrain.
    DisplacedCraterTerrain {
        /// Terrain X width.
        size_x: f32,
        /// Terrain Z depth.
        size_z: f32,
        /// Grid subdivisions per side (`12..160`).
        grid_n: u32,
        /// Vertical noise ridge scale.
        height_scale: f32,
        /// Central crater radius.
        crater_radius: f32,
        /// Crater bowl depression depth.
        crater_depth: f32,
        /// Deterministic noise seed.
        seed: u32,
    },
    /// Hard-surface chamfered brutalist monolith / voxel cube.
    BeveledMonolith {
        /// Half extents `[hx, hy, hz]`.
        half: [f32; 3],
        /// Chamfer bevel width.
        bevel: f32,
    },
    /// Detailed industrial bio-containment canister (`B.C.M` style).
    ContainmentCanister {
        /// Outer radius.
        radius: f32,
        /// Total height.
        height: f32,
        /// Radial lathe segments.
        segs: u32,
    },
    /// Sweeping curved 3D spiral piano-key viaduct (`Testify` style).
    SplinePianoRibbon {
        /// Number of keys.
        key_count: u32,
        /// Spiral arc radius.
        radius: f32,
        /// Arc span in radians.
        arc_rad: f32,
        /// Vertical elevation rise.
        rise_y: f32,
    },
    /// Flat XZ ground plane.
    PlaneXz {
        /// X span.
        size_x: f32,
        /// Z span.
        size_z: f32,
    },
    /// Axis-aligned box.
    Box {
        /// Half extents `[hx, hy, hz]`.
        half: [f32; 3],
    },
    /// Smooth UV sphere.
    UvSphere {
        /// Radius.
        radius: f32,
        /// Latitude rings.
        rings: u32,
        /// Longitude segments.
        segs: u32,
    },
    /// Torus ring.
    Torus {
        /// Major radius.
        major: f32,
        /// Minor tube radius.
        minor: f32,
        /// Major segments.
        major_segs: u32,
        /// Tube segments.
        minor_segs: u32,
    },
    /// Faceted crystal octahedron.
    CrystalOctahedron {
        /// Equatorial radius.
        radius: f32,
        /// Height.
        height: f32,
    },
    /// Pointed Gothic cathedral arch.
    GothicArch {
        /// Span width.
        span: f32,
        /// Pier height.
        pier_height: f32,
        /// Apex height.
        apex_height: f32,
        /// Rib width.
        thickness: f32,
        /// Rib depth.
        depth: f32,
        /// Curve segments per side.
        segs: u32,
    },
    /// Optical dispersive triangular prism.
    TriangularPrism {
        /// Radius.
        radius: f32,
        /// Height.
        height: f32,
    },
    /// Multi-facet brilliant cut diamond.
    CutDiamond {
        /// Girdle radius.
        radius: f32,
        /// Radial facets.
        facets: u32,
    },
    /// Thick-walled optical crystal chalice.
    GlassChalice {
        /// Overall scale.
        scale: f32,
        /// Radial segments.
        segs: u32,
    },
    /// Convex optical magnifying lens.
    GlassLens {
        /// Radius.
        radius: f32,
        /// Center thickness.
        thickness: f32,
        /// Radial segments.
        segs: u32,
    },
    /// Sharp flat-faceted brutalist icosahedron / geodesic polyhedron (`subdivisions: 0..=2`).
    GeodesicIcosahedron {
        /// Outer radius.
        radius: f32,
        /// Subdivision depth (`0` = 20-face icosahedron, `1` = 80-face, `2` = 320-face).
        #[serde(default)]
        subdivisions: u32,
    },
    /// 3D Architectural Gyroscope / Celestial Astrolabe (`rings` interlocking orthogonal rings + struts).
    GyroAstrolabe {
        /// Outer ring radius.
        outer_radius: f32,
        /// Tube thickness.
        ring_thickness: f32,
        /// Number of nested rings (`1..=4`).
        #[serde(default = "default_gyro_rings")]
        rings: u32,
    },
    /// Brutalist tiered architectural monolith / ziggurat sculpture (`steps: 2..=6`).
    SteppedMonolith {
        /// Half extents `[hx, hy, hz]`.
        half: [f32; 3],
        /// Number of stepped architectural tiers (`2..=6`).
        #[serde(default = "default_monolith_steps")]
        steps: u32,
    },
    /// External glTF 2.0 / `.glb` model reference from `assets.models`.
    GltfRef {
        /// Key in `assets.models`.
        model_id: String,
        /// Optional mesh index inside the glTF scene (`0` default).
        #[serde(default)]
        mesh_index: usize,
    },
}

/// Single active timeline track / layer item.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LayerItemSpec {
    /// Stable unique layer/shot ID (used for atomic edits & overrides).
    pub id: String,
    /// Activation start time in seconds.
    #[serde(default)]
    pub start_sec: f64,
    /// Activation end time in seconds (`<= start_sec` means active until project `duration_sec`).
    #[serde(default)]
    pub end_sec: f64,
    /// Toggle layer on/off cleanly without deleting it.
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Layer payload.
    #[serde(flatten)]
    pub kind: LayerKindSpec,
}

/// Composable PV & AI Video-Editing layer variants.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum LayerKindSpec {
    /// Multi-clip NLE video montage track (explicit clips OR automatic audio beat-peak cutting!).
    VideoMontage {
        /// Optional automatic beat-cut montage generator.
        #[serde(default)]
        auto_beat_cut: Option<AutoBeatCutSpec>,
        /// Explicit NLE video clips (used when `auto_beat_cut` is `None`).
        #[serde(default)]
        clips: Vec<EditClipSpec>,
        /// Subtle entry zoom punch intensity on cuts (`0.05` default).
        #[serde(default = "default_cut_zoom")]
        beat_zoom: f32,
    },
    /// 3D Camera choreography (keyframed/reactive eye, target, FOV, Dutch roll, DoF, spring shake).
    Camera {
        /// World-space camera eye.
        eye: AnimVec3,
        /// World-space camera look target.
        #[serde(default)]
        target: AnimVec3,
        /// Vertical field of view in degrees.
        #[serde(default = "default_fov_anim")]
        fov_y_deg: AnimScalar,
        /// Dutch-angle roll in radians.
        #[serde(default)]
        roll_rad: AnimScalar,
        /// Thin-lens bokeh aperture radius (`0.0` sharp pinhole).
        #[serde(default)]
        dof_aperture: AnimScalar,
        /// Deterministic impact spring camera shake strength (`0.0` off .. `1.0`).
        #[serde(default)]
        spring_shake: f32,
    },
    /// High-speed GPU instanced 3D solid mesh rasterization (`ClayMatte`/`Pbr`/`CelToon`/`UnlitEmissive`
    /// /`TechBlueprint` + Matte-Breakout foreground pass + automatic 3D->2D HUD anchor callouts!).
    #[serde(rename = "raster_3d", alias = "raster3_d")]
    Raster3D {
        /// Material table referenced by `instances[*].material_index`.
        materials: Vec<RasterMaterialSpec>,
        /// Instanced 3D objects.
        instances: Vec<RasterInstanceSpec>,
        /// Optional custom lights (defaults to crisp studio key + rim).
        #[serde(default)]
        lights: Vec<LightSpec>,
        /// Optional hemisphere sky ambient RGB.
        #[serde(default)]
        ambient_sky: Option<[f32; 3]>,
        /// Optional hemisphere ground ambient RGB.
        #[serde(default)]
        ambient_ground: Option<[f32; 3]>,
        /// Optional atmospheric distance fog density.
        #[serde(default)]
        fog_density: f32,
        /// Fog color RGB.
        #[serde(default)]
        fog_color: [f32; 3],
        /// Fog start distance.
        #[serde(default = "default_fog_start")]
        fog_start: f32,
    },
    /// Procedural 3D architectural geometry array & voxel burst generator (`radial` / `burst` / `grid` / `spiral`)
    /// rendering with 4x MSAA + 2048² PCF cast shadows!
    #[serde(rename = "raster_repeater_3d")]
    RasterRepeater3D(Box<RasterRepeater3DSpec>),
    /// DXR 1.1 Hardware Ray-Traced / Path-Traced 3D scene (optical glass, dispersion, caustics, HDRI, God Rays).
    #[serde(rename = "ray_trace_3d", alias = "ray_trace3_d")]
    RayTrace3D {
        /// Samples per pixel (`1..256`).
        #[serde(default = "default_spp")]
        spp: u32,
        /// Max light bounces (`2..12`).
        #[serde(default = "default_bounces")]
        max_bounces: u32,
        /// Denoiser mode (`"atrous"`, `"svgf"`, `"off"`).
        #[serde(default = "default_denoise")]
        denoise: String,
        /// Optional HDRI ID from `assets.hdris`.
        #[serde(default)]
        hdri_id: Option<String>,
        /// Enable Henyey-Greenstein volumetric God Rays.
        #[serde(default)]
        volumetric_density: f32,
        /// Ray-trace material palette.
        materials: Vec<RtMaterialSpec>,
        /// Ray-trace object instances.
        instances: Vec<RtInstanceSpec>,
    },
    /// Frosted & refracted glass UI panel / rotated diamond prism sampling the live HDR scene behind it.
    GlassPanel {
        /// Center X in normalized screen coords (`0..1`) or pixels (`> 1.0`).
        cx: AnimScalar,
        /// Center Y in normalized screen coords (`0..1`) or pixels (`> 1.0`).
        cy: AnimScalar,
        /// Optional 3D world-space coordinate to pin this glass panel to via `Camera3D::project_to_screen`!
        #[serde(default)]
        track_world_pos: Option<AnimVec3>,
        /// Width in pixels (at 1080p reference, auto-scaled by `height/1080`).
        width: AnimScalar,
        /// Height in pixels (at 1080p reference).
        height: AnimScalar,
        /// Corner radius in pixels.
        #[serde(default)]
        corner_radius: f32,
        /// Rotation in radians.
        #[serde(default)]
        rotation_rad: AnimScalar,
        /// Frosted blur radius in pixels.
        #[serde(default = "default_blur")]
        blur_radius_px: f32,
        /// Optical edge refraction offset in pixels.
        #[serde(default = "default_refract")]
        refraction_px: f32,
        /// Glass tint color.
        #[serde(default)]
        tint: ColorSpec,
        /// Border color.
        #[serde(default)]
        border_color: ColorSpec,
        /// Border width in pixels.
        #[serde(default = "default_border")]
        border_width: f32,
    },
    /// Precision 2D SDF vector & audio visualization graphics.
    #[serde(rename = "vector_2d", alias = "vector2_d")]
    Vector2D {
        /// Vector shape payload.
        #[serde(flatten)]
        shape: Vector2DShapeSpec,
    },
    /// Infinite-resolution analytic GPU SDF 2D geometric shape (`rounded_rect`, `circle`, `ring`,
    /// `arc`, `polygon`, `star`, `swiss_sparkle`, `cross`, `capsule`, `chevron`) with gradients & strokes.
    #[serde(rename = "shape_2d")]
    Shape2D(Box<Shape2DSpec>),
    /// Procedural 2D geometric shape repeater (`linear` / `radial` / `grid`) cloning a `Shape2DSpec`.
    #[serde(rename = "repeater_2d")]
    Repeater2D(Box<Repeater2DSpec>),
    /// Arbitrary SVG `d` vector path with C++20 concave fill triangulation & arc-length animated Trim Paths!
    #[serde(rename = "path_2d")]
    Path2D(Box<Path2DSpec>),
    /// Parametric mathematical curves (`sine_wave`, `lissajous`, `rose_curve`, `heart_curve`, `spiral`) with Trim Paths.
    #[serde(rename = "math_curve_2d")]
    MathCurve2D(Box<MathCurve2DSpec>),
    /// Sub-pixel anti-aliased 2D Track Matte Group (Alpha Matte, Inverted Matte, Text-as-Mask, Image-in-Shape!).
    #[serde(rename = "matte_group_2d")]
    MatteGroup2D(Box<MatteGroup2DSpec>),
    /// 2D textured rounded image quad (`assets.images`).
    #[serde(rename = "image_2d", alias = "image2_d")]
    Image2D {
        /// Image ID from `assets.images`.
        image_id: String,
        /// Top-left X (pixels at 1080p reference or normalized `0..1` if `normalized = true`).
        x: AnimScalar,
        /// Top-left Y.
        y: AnimScalar,
        /// Width.
        width: AnimScalar,
        /// Height.
        height: AnimScalar,
        /// Corner radius.
        #[serde(default)]
        radius: f32,
        /// Linear tint.
        #[serde(default)]
        tint: ColorSpec,
        /// Sort layer (`< 0` backdrop, `>= 0` overlay).
        #[serde(default)]
        layer: i32,
        /// Blend mode.
        #[serde(default)]
        blend: BlendMode,
    },
    /// HarfBuzz CJK/Latin/Monospace kinetic typography (`Standard` / `Outlined` / `RedactionWipe` / `Karaoke`).
    #[serde(rename = "text_2d", alias = "text2_d")]
    Text2D {
        /// Text string (supports live tokens `"$LYRIC"`, `"$TIMECODE"`, `"$FRAME"`, `"$BPM"`!).
        text: String,
        /// Layout box X (pixels at 1080p reference, scaled cleanly to output resolution).
        x: AnimScalar,
        /// Layout box Y.
        y: AnimScalar,
        /// Layout box width.
        width: f32,
        /// Layout box height.
        height: f32,
        /// Font size at 1080p reference.
        #[serde(default = "default_font_size")]
        font_size: f32,
        /// Font family (`"sans"`, `"mono"`, `"serif"`, or custom family name).
        #[serde(default = "default_sans")]
        family: String,
        /// Font weight (`400`..`900`).
        #[serde(default = "default_weight")]
        weight: u16,
        /// Alignment (`"left"`, `"center"`, `"right"`).
        #[serde(default = "default_align")]
        align: String,
        /// Rendering style (`"standard"`, `"outlined"`, `"redaction_wipe"`, `"karaoke"`).
        #[serde(default = "default_text_mode")]
        mode: String,
        /// Main text color.
        #[serde(default)]
        color: ColorSpec,
        /// Accent/active/outline/bar color (used by `outlined`, `redaction_wipe`, and `karaoke`).
        #[serde(default)]
        accent_color: Option<ColorSpec>,
        /// Optional interior fill for `outlined` mode (`None` = hollow outline).
        #[serde(default)]
        inner_fill: Option<ColorSpec>,
        /// Optional animation progress `[0, 1]` for `redaction_wipe` or `karaoke` (auto-uses shot progress / lyric progress if omitted!).
        #[serde(default)]
        progress: Option<AnimScalar>,
        /// Blend mode (`Alpha`, `Additive`, `Multiply`, `Screen`, `Difference`).
        #[serde(default)]
        blend: BlendMode,
        /// Editorial & kinetic typography controls (flattened directly into JSON: `italic`,
        /// `letter_spacing`, `vertical`, `rotation_rad`, `skew_x`, `rule_style`, `shadow`, `glow`,
        /// `slide_px`, `tracking_spread`, `outline_px`).
        #[serde(flatten, default)]
        typo: EditorialTypoSpec,
    },
    /// AI-native 3D parametric + smooth SDF sculpted & rigged model (`vmotion-model3d`),
    /// compiled once in `PreparedProject::prepare()` and rendered via GPU linear-blend skinning
    /// with 4x MSAA and 2048² PCF soft shadows.
    #[serde(rename = "model_3d")]
    Model3D {
        /// Optional asset key in `assets.models_3d` (`.vm3d.json`).
        #[serde(default)]
        model_id: Option<String>,
        /// Optional inline `Model3DSpec` (takes precedence over `model_id` when set).
        #[serde(default)]
        spec: Option<Box<vmotion_model3d::Model3DSpec>>,
        /// Optional animation clip name (`None` selects first clip or rest pose).
        #[serde(default)]
        clip: Option<String>,
        /// Playback time offset in seconds applied to the animation clip.
        #[serde(default)]
        time_offset_sec: f64,
        /// World position.
        #[serde(default)]
        position: AnimVec3,
        /// Euler XYZ rotation in radians.
        #[serde(default)]
        rotation: AnimVec3,
        /// World scale (`[1, 1, 1]` default).
        #[serde(default = "default_scale_one")]
        scale: AnimVec3,
        /// Optional studio/point lights overriding the model's embedded lights.
        #[serde(default)]
        lights: Vec<LightSpec>,
        /// Optional hemisphere sky ambient RGB.
        #[serde(default)]
        ambient_sky: Option<[f32; 3]>,
        /// Optional hemisphere ground ambient RGB.
        #[serde(default)]
        ambient_ground: Option<[f32; 3]>,
        /// Exponential fog density (`0.0` off).
        #[serde(default)]
        fog_density: f32,
        /// Fog color.
        #[serde(default)]
        fog_color: ColorSpec,
        /// Fog start distance.
        #[serde(default = "default_fog_start")]
        fog_start: f32,
    },
    /// Multi-track PR/DaVinci-grade Non-Linear Video Editing sequence (`vmotion-nle`):
    /// V1..Vn clips, speed ramps, transitions, adjustment layers, GPU Chroma Key / Vector Mask /
    /// 256-pt Curves / HSL Qualifier, word-level karaoke subtitles, and multi-track audio.
    #[serde(rename = "nle_sequence")]
    NleSequence {
        /// Optional asset key in `assets.nle_sequences` (`.otio` / `.fcpxml` / `.json`).
        #[serde(default)]
        sequence_id: Option<String>,
        /// Optional inline `NleSequenceSpec` (takes precedence over `sequence_id` when set).
        #[serde(default)]
        spec: Option<Box<vmotion_nle::NleSequenceSpec>>,
        /// Playback time offset into the NLE sequence in seconds.
        #[serde(default)]
        time_offset_sec: f64,
    },
    /// Raw user/AI-authored WGSL full-screen shader pass consuming live GPU audio spectrum!
    CustomWgsl {
        /// Shader cache identifier.
        shader_id: String,
        /// Complete WGSL fragment shader source (`fn fs_main(in: FsIn) -> @location(0) vec4<f32>`).
        wgsl_source: String,
        /// Up to 16 animated `vec4<f32>` user uniforms (`u.user[i]`).
        #[serde(default)]
        uniforms: Vec<[AnimScalar; 4]>,
    },
    /// Per-shot clear color, PV stylized shaders, Bloom, Water, 3-Way Color Grading & 3D LUT.
    PostFx {
        /// Optional background clear color override.
        #[serde(default)]
        clear_color: Option<ColorSpec>,
        /// Optional PV stylized post-processing settings.
        #[serde(default)]
        pv_stylize: Option<PvStylizeSettings>,
        /// Optional Bloom intensity (`None` keeps previous/default).
        #[serde(default)]
        bloom_intensity: Option<AnimScalar>,
        /// Optional Bloom threshold.
        #[serde(default)]
        bloom_threshold: Option<f32>,
        /// Optional exposure multiplier.
        #[serde(default)]
        exposure: Option<AnimScalar>,
        /// Optional vignette intensity.
        #[serde(default)]
        vignette: Option<f32>,
        /// Optional chromatic aberration in pixels.
        #[serde(default)]
        chromatic_aberration_px: Option<AnimScalar>,
        /// Optional scanlines strength.
        #[serde(default)]
        scanlines: Option<f32>,
        /// Optional DaVinci 3-way color wheels.
        #[serde(default)]
        color_3way: Option<ColorGrade3Way>,
        /// Optional 3D LUT ID from `assets.luts`.
        #[serde(default)]
        lut_id: Option<String>,
        /// 3D LUT blend strength (`0..1`).
        #[serde(default = "default_one")]
        lut_strength: f32,
    },
}

fn default_cut_zoom() -> f32 {
    0.045
}
fn default_fov_anim() -> AnimScalar {
    AnimScalar::Const(45.0)
}
fn default_fog_start() -> f32 {
    4.5
}
fn default_spp() -> u32 {
    2
}
fn default_bounces() -> u32 {
    8
}
fn default_denoise() -> String {
    "svgf".to_owned()
}
fn default_blur() -> f32 {
    8.0
}
fn default_refract() -> f32 {
    10.0
}
fn default_border() -> f32 {
    1.5
}
fn default_font_size() -> f32 {
    42.0
}
fn default_sans() -> String {
    "sans".to_owned()
}
fn default_weight() -> u16 {
    700
}
fn default_align() -> String {
    "left".to_owned()
}
fn default_text_mode() -> String {
    "standard".to_owned()
}

/// Automatic beat-peak montage specification ("一键 AI 节奏卡点剪辑").
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutoBeatCutSpec {
    /// Ordered list of video IDs from `assets.videos` to cycle across beat cuts.
    pub video_ids: Vec<String>,
    /// Minimum spacing between detected beat cuts in seconds (`0.55` default).
    #[serde(default = "default_min_gap")]
    pub min_gap_sec: f64,
    /// Minimum onset/beat energy threshold (`0.28` default).
    #[serde(default = "default_peak_thresh")]
    pub threshold: f32,
    /// Transition overlap duration in seconds (`0.32` default).
    #[serde(default = "default_tr_dur")]
    pub transition_duration: f64,
}

fn default_min_gap() -> f64 {
    0.55
}
fn default_peak_thresh() -> f32 {
    0.28
}
fn default_tr_dur() -> f64 {
    0.32
}

/// Explicit NLE video clip specification.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EditClipSpec {
    /// Video asset ID from `assets.videos`.
    pub video_id: String,
    /// Timeline start timestamp in seconds.
    pub timeline_start: f64,
    /// Timeline clip duration in seconds.
    pub timeline_duration: f64,
    /// Source media trim-in seconds.
    #[serde(default)]
    pub source_in: f64,
    /// Optional velocity speed-ramp knots `[[local_sec, rate], ...]`.
    #[serde(default)]
    pub speed_knots: Vec<[f64; 2]>,
    /// Optional incoming transition kind.
    #[serde(default)]
    pub transition_in: Option<TransitionKind>,
    /// Incoming transition duration in seconds.
    #[serde(default = "default_tr_dur")]
    pub transition_duration: f64,
}

/// Material definition for `Raster3D`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RasterMaterialSpec {
    /// Shading mode (`Pbr`, `ClayMatte`, `CelToon`, `UnlitEmissive`).
    #[serde(default)]
    pub shading: MeshShadingMode,
    /// Base linear color.
    #[serde(default)]
    pub base_color: ColorSpec,
    /// Emissive strength multiplier.
    #[serde(default)]
    pub emissive_strength: f32,
    /// Roughness (`0.05..1.0`).
    #[serde(default = "default_rough")]
    pub roughness: f32,
    /// Metallic (`0.0..1.0`).
    #[serde(default)]
    pub metallic: f32,
    /// Fresnel rim strength.
    #[serde(default = "default_rim")]
    pub rim_strength: f32,
    /// Optional wireframe overlay strength (`0..1`).
    #[serde(default)]
    pub wireframe_overlay: f32,
    /// Wireframe overlay color.
    #[serde(default)]
    pub wireframe_color: ColorSpec,
}

fn default_rough() -> f32 {
    0.45
}
fn default_rim() -> f32 {
    0.35
}

/// Single 3D object placed in `Raster3D` (supports Matte-Breakout + automatic 3D->2D HUD tracking!).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RasterInstanceSpec {
    /// References `meshes[*].id`.
    pub mesh_id: u64,
    /// Index into this layer's `materials`.
    #[serde(default)]
    pub material_index: u32,
    /// World position.
    #[serde(default)]
    pub position: AnimVec3,
    /// Euler XYZ rotation in radians.
    #[serde(default)]
    pub rotation: AnimVec3,
    /// World scale (`[1, 1, 1]` default).
    #[serde(default = "default_scale_one")]
    pub scale: AnimVec3,
    /// Render in the **Matte-Breakout 3D Foreground Pass** over 2D cinema letterbox bars!
    #[serde(default)]
    pub matte_breakout: bool,
    /// Optional 3D wireframe bounding box color around this object.
    #[serde(default)]
    pub wireframe_box: Option<ColorSpec>,
    /// Optional 3D -> 2D projected HUD tag (automatically renders `[+]` bracket, dashed leader line & label!).
    #[serde(default)]
    pub anchor_tag: Option<String>,
}

fn default_scale_one() -> AnimVec3 {
    AnimVec3::constant(1.0, 1.0, 1.0)
}

/// Light definition for `Raster3D`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LightSpec {
    /// Direction toward light (`is_point = false`) or world position (`is_point = true`).
    pub vector: [f32; 3],
    /// Light color.
    #[serde(default)]
    pub color: ColorSpec,
    /// Intensity multiplier.
    #[serde(default = "default_one")]
    pub intensity: f32,
    /// `true` for point light, `false` for directional studio light.
    #[serde(default)]
    pub is_point: bool,
}

/// Ray-trace material spec (`"diffuse"`, `"metal"`, `"glass"`, `"prism_glass"`, `"diamond"`, `"frosted_glass"`, `"emissive"`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RtMaterialSpec {
    /// Material preset name.
    pub preset: String,
    /// Base/albedo/emission color.
    #[serde(default)]
    pub color: ColorSpec,
    /// Roughness (for metal/diffuse/frosted_glass).
    #[serde(default = "default_rt_rough")]
    pub roughness: f32,
    /// Index of refraction (`1.52` glass, `2.42` diamond).
    #[serde(default = "default_ior")]
    pub ior: f32,
    /// Dispersion or emission strength.
    #[serde(default = "default_one")]
    pub strength: f32,
}

fn default_rt_rough() -> f32 {
    0.08
}
fn default_ior() -> f32 {
    1.52
}

/// Ray-trace object instance.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RtInstanceSpec {
    /// References `meshes[*].id`.
    pub mesh_id: u64,
    /// Index into `RayTrace3D::materials`.
    #[serde(default)]
    pub material_index: u32,
    /// World position.
    #[serde(default)]
    pub position: AnimVec3,
    /// Euler XYZ rotation in radians.
    #[serde(default)]
    pub rotation: AnimVec3,
    /// World scale.
    #[serde(default = "default_scale_one")]
    pub scale: AnimVec3,
}

/// Precision 2D vector / audio-viz shapes.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "shape", rename_all = "snake_case")]
pub enum Vector2DShapeSpec {
    /// Rounded or sharp rectangle (letterbox bars, matte strips, HUD cards).
    RoundedRect {
        /// Top-left X (1080p ref px).
        x: AnimScalar,
        /// Top-left Y.
        y: AnimScalar,
        /// Width.
        width: AnimScalar,
        /// Height.
        height: AnimScalar,
        /// Uniform corner radius.
        #[serde(default)]
        radius: f32,
        /// Fill color.
        #[serde(default)]
        fill: ColorSpec,
        /// Optional border stroke color.
        #[serde(default)]
        stroke: Option<ColorSpec>,
        /// Stroke width.
        #[serde(default)]
        stroke_width: f32,
        /// Blend mode.
        #[serde(default)]
        blend: BlendMode,
    },
    /// Analytic radial HDR glow halo.
    RadialGlow {
        /// Center X (1080p ref px).
        cx: AnimScalar,
        /// Center Y.
        cy: AnimScalar,
        /// Inner radius.
        inner_radius: AnimScalar,
        /// Outer radius.
        outer_radius: AnimScalar,
        /// Falloff power.
        #[serde(default = "default_falloff")]
        falloff_power: f32,
        /// Glow color.
        #[serde(default)]
        color: ColorSpec,
    },
    /// Swiss-Tech `cols x rows` hairline architectural grid.
    Grid {
        /// Top-left X.
        x: f32,
        /// Top-left Y.
        y: f32,
        /// Width.
        width: f32,
        /// Height.
        height: f32,
        /// Columns.
        cols: u32,
        /// Rows.
        rows: u32,
        /// Line color.
        #[serde(default)]
        color: ColorSpec,
    },
    /// Precision `+` industrial crosshair mark.
    Crosshair {
        /// Center X.
        cx: AnimScalar,
        /// Center Y.
        cy: AnimScalar,
        /// Arm length.
        arm_len: f32,
        /// Line color.
        #[serde(default)]
        color: ColorSpec,
    },
    /// Four corner targeting brackets `[  ]`.
    BracketBox {
        /// Top-left X.
        x: AnimScalar,
        /// Top-left Y.
        y: AnimScalar,
        /// Width.
        width: AnimScalar,
        /// Height.
        height: AnimScalar,
        /// Corner arm length.
        arm: f32,
        /// Line color.
        #[serde(default)]
        color: ColorSpec,
    },
    /// Live C++20 Bezier audio waveform ribbon.
    AudioWaveform {
        /// Start X.
        x: f32,
        /// Baseline Y.
        y: f32,
        /// Span width.
        width: f32,
        /// Peak amplitude in px.
        amplitude: f32,
        /// Line thickness in px.
        #[serde(default = "default_wave_thick")]
        thickness: f32,
        /// Left gradient color.
        #[serde(default)]
        start_color: ColorSpec,
        /// Right gradient color.
        #[serde(default)]
        end_color: ColorSpec,
    },
    /// Live NLE playhead scrubber bar across the bottom of the frame.
    TimelineBar {
        /// Top-left X.
        x: f32,
        /// Top-left Y.
        y: f32,
        /// Width.
        width: f32,
        /// Height.
        height: f32,
        /// Playhead accent color.
        #[serde(default)]
        accent: ColorSpec,
    },
    /// Archival print-editorial viewfinder mat border: L-crop marks, `⊕` registration marks,
    /// bottom palette color swatches, and density calibration ramp (`大地の閾を探して` style!).
    PrintCropFrame {
        /// Horizontal outer margin width in 1080p ref px (`72` default).
        #[serde(default = "default_margin_x")]
        margin_x: f32,
        /// Vertical outer margin height in 1080p ref px (`58` default).
        #[serde(default = "default_margin_y")]
        margin_y: f32,
        /// Outer mat paper color (`#ECEEF2` archival off-white default).
        #[serde(default = "default_paper_color")]
        paper_color: ColorSpec,
        /// Crop mark & registration crosshair ink color.
        #[serde(default = "default_ink_color")]
        ink_color: ColorSpec,
        /// Optional palette swatch blocks along bottom margin (up to 8 colors).
        #[serde(default)]
        swatches: Vec<ColorSpec>,
    },
    /// Precision horizontal or vertical millimeter/degree measurement ruler with major & minor ticks.
    RulerTicks {
        /// Start X (1080p ref px).
        x: f32,
        /// Start Y (1080p ref px).
        y: f32,
        /// Span length in 1080p ref px.
        length: f32,
        /// Tick count (`4..160`).
        ticks: u32,
        /// Every `major_every` tick is taller (`5` default).
        #[serde(default = "default_major_every")]
        major_every: u32,
        /// Major tick height/width in px (`14` default).
        #[serde(default = "default_tick_size")]
        tick_size: f32,
        /// `true` for vertical ruler, `false` for horizontal ruler.
        #[serde(default)]
        vertical: bool,
        /// Line color.
        #[serde(default)]
        color: ColorSpec,
    },
    /// Print registration target (`⊕` circle + extended crosshairs).
    RegistrationMark {
        /// Center X (1080p ref px).
        cx: AnimScalar,
        /// Center Y (1080p ref px).
        cy: AnimScalar,
        /// Ring radius in px (`12` default).
        #[serde(default = "default_reg_radius")]
        radius: f32,
        /// Line color.
        #[serde(default)]
        color: ColorSpec,
    },
    /// Deterministic archival / industrial Swiss barcode strip (`RECHECK 04/17` / `B.C.M` dossier cards!).
    Barcode {
        /// Top-left X (1080p ref px).
        x: AnimScalar,
        /// Top-left Y (1080p ref px).
        y: AnimScalar,
        /// Total barcode width (1080p ref px).
        width: f32,
        /// Barcode height (1080p ref px).
        height: f32,
        /// Deterministic bar pattern seed.
        #[serde(default = "default_barcode_seed")]
        seed: u32,
        /// Bar ink color.
        #[serde(default)]
        color: ColorSpec,
    },
}

fn default_margin_x() -> f32 {
    72.0
}
fn default_margin_y() -> f32 {
    56.0
}
fn default_paper_color() -> ColorSpec {
    ColorSpec::Hex("#ECEEF2".to_owned())
}
fn default_ink_color() -> ColorSpec {
    ColorSpec::Hex("#222836".to_owned())
}
fn default_major_every() -> u32 {
    5
}
fn default_tick_size() -> f32 {
    14.0
}
fn default_reg_radius() -> f32 {
    12.0
}
fn default_barcode_seed() -> u32 {
    417
}

fn default_falloff() -> f32 {
    2.4
}
fn default_wave_thick() -> f32 {
    2.4
}
fn default_anim_one() -> AnimScalar {
    AnimScalar::Const(1.0)
}
fn default_anim_tau() -> AnimScalar {
    AnimScalar::Const(std::f32::consts::TAU)
}
fn default_repeat_count() -> u32 {
    8
}
fn default_grid_cols() -> u32 {
    6
}
fn default_grid_rows() -> u32 {
    4
}
fn default_curve_samples() -> u32 {
    128
}
fn default_curve_width() -> AnimScalar {
    AnimScalar::Const(3.0)
}
fn default_matte_weight() -> u16 {
    900
}
fn default_center_align() -> String {
    "center".to_owned()
}

/// Declarative infinite-resolution analytic GPU SDF 2D shape (`shape_2d.wgsl`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Shape2DSpec {
    /// Shape primitive: `"rounded_rect"`, `"circle"`, `"ring"`, `"arc"`, `"polygon"`,
    /// `"star"`, `"swiss_sparkle"`, `"cross"`, `"capsule"`, `"chevron"`.
    pub shape: String,
    /// Center X in 1080p reference pixels.
    #[serde(default)]
    pub cx: AnimScalar,
    /// Center Y in 1080p reference pixels.
    #[serde(default)]
    pub cy: AnimScalar,
    /// Width (or diameter for circles/rings/arcs/stars/polygons) in 1080p ref pixels.
    #[serde(default = "default_shape_dim")]
    pub width: AnimScalar,
    /// Height in 1080p ref pixels (`0` defaults to `width`).
    #[serde(default)]
    pub height: AnimScalar,
    /// In-plane rotation in radians.
    #[serde(default)]
    pub rotation_rad: AnimScalar,
    /// Horizontal italic/brutalist skew factor (`-1.5..1.5`).
    #[serde(default)]
    pub skew_x: AnimScalar,
    /// Uniform corner rounding radius in pixels.
    #[serde(default)]
    pub corner_radius: AnimScalar,
    /// Independent contour stroke width in pixels (`0` = no stroke).
    #[serde(default)]
    pub stroke_width: AnimScalar,
    /// Shape-specific parameter 0 (ring/arc thickness px, polygon sides, star points, cross/chevron thickness ratio).
    #[serde(default)]
    pub param0: AnimScalar,
    /// Shape-specific parameter 1 (ring dash_count, arc start_angle_rad, star inner_ratio).
    #[serde(default)]
    pub param1: AnimScalar,
    /// Shape-specific parameter 2 (ring dash_duty 0..1, arc sweep_angle_rad).
    #[serde(default)]
    pub param2: AnimScalar,
    /// Solid or start gradient fill color (alpha `0` = hollow stroke-only outline!).
    #[serde(default)]
    pub fill_start: ColorSpec,
    /// Optional end gradient color (enables 2-stop gradient automatically).
    #[serde(default)]
    pub fill_end: Option<ColorSpec>,
    /// Optional gradient mode (`"solid"`, `"linear"`, `"radial"`).
    #[serde(default)]
    pub gradient_mode: Option<String>,
    /// Linear gradient direction in radians.
    #[serde(default)]
    pub gradient_angle_rad: AnimScalar,
    /// Optional independent border stroke color.
    #[serde(default)]
    pub stroke_color: Option<ColorSpec>,
    /// Optional screen-space clipping rectangle `[x, y, w, h]` in 1080p ref px.
    #[serde(default)]
    pub clip_rect: Option<[f32; 4]>,
    /// Compositing blend mode (`Alpha`, `Additive`, `Multiply`, `Screen`, `Difference`).
    #[serde(default)]
    pub blend: BlendMode,
}

fn default_shape_dim() -> AnimScalar {
    AnimScalar::Const(120.0)
}

/// Declarative procedural 2D shape repeater (`linear`, `radial`, `grid`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Repeater2DSpec {
    /// Layout mode: `"linear"`, `"radial"`, or `"grid"`.
    pub mode: String,
    /// Base `Shape2DSpec` cloned across all repeated instances.
    pub template: Shape2DSpec,
    /// Clone count for `"linear"` and `"radial"` modes (`1..512`).
    #[serde(default = "default_repeat_count")]
    pub count: u32,
    /// Column count for `"grid"` mode (`1..64`).
    #[serde(default = "default_grid_cols")]
    pub cols: u32,
    /// Row count for `"grid"` mode (`1..64`).
    #[serde(default = "default_grid_rows")]
    pub rows: u32,
    /// Center X for `"radial"` / `"grid"` modes (1080p ref px).
    #[serde(default)]
    pub center_x: AnimScalar,
    /// Center Y for `"radial"` / `"grid"` modes (1080p ref px).
    #[serde(default)]
    pub center_y: AnimScalar,
    /// Orbit radius for `"radial"` mode (1080p ref px).
    #[serde(default)]
    pub radius: AnimScalar,
    /// Starting orbit angle in radians (`"radial"`).
    #[serde(default)]
    pub start_angle_rad: AnimScalar,
    /// Sweep angle in radians (`"radial"`, default `TAU`).
    #[serde(default = "default_anim_tau")]
    pub sweep_angle_rad: AnimScalar,
    /// Align each instance tangentially around the radial ring (`"radial"`).
    #[serde(default)]
    pub align_tangent: bool,
    /// Step X delta (`"linear"`) or column spacing (`"grid"`).
    #[serde(default)]
    pub delta_x: AnimScalar,
    /// Step Y delta (`"linear"`) or row spacing (`"grid"`).
    #[serde(default)]
    pub delta_y: AnimScalar,
    /// Progressive rotation per step (`"linear"`) or diagonal phase rotation (`"grid"`).
    #[serde(default)]
    pub delta_rot: AnimScalar,
    /// Progressive scale delta per step (`"linear"`).
    #[serde(default)]
    pub scale_step: AnimScalar,
    /// Optional ending fill color interpolated across all repeated instances.
    #[serde(default)]
    pub end_color: Option<ColorSpec>,
}

/// Declarative arbitrary SVG `d` vector path (`M/L/H/V/Q/C/Z`) with C++20 concave fill & animated Trim Paths.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Path2DSpec {
    /// Standard SVG path data string (`M`, `L`, `H`, `V`, `Q`, `C`, `Z` upper/lower).
    pub svg_d: String,
    /// Translation X in 1080p ref px.
    #[serde(default)]
    pub offset_x: AnimScalar,
    /// Translation Y in 1080p ref px.
    #[serde(default)]
    pub offset_y: AnimScalar,
    /// In-plane rotation in radians.
    #[serde(default)]
    pub rotation_rad: AnimScalar,
    /// Scale X (`1.0` default).
    #[serde(default = "default_anim_one")]
    pub scale_x: AnimScalar,
    /// Scale Y (`1.0` default).
    #[serde(default = "default_anim_one")]
    pub scale_y: AnimScalar,
    /// Optional filled interior start color (triggers C++20 concave ear-clipping triangulation!).
    #[serde(default)]
    pub fill_start: Option<ColorSpec>,
    /// Optional filled interior gradient end color.
    #[serde(default)]
    pub fill_end: Option<ColorSpec>,
    /// Fill gradient direction in radians.
    #[serde(default)]
    pub gradient_angle_rad: AnimScalar,
    /// Optional Trim-Path stroke width in pixels (`0` = no stroke).
    #[serde(default)]
    pub stroke_width: AnimScalar,
    /// Stroke gradient start color.
    #[serde(default)]
    pub stroke_start: Option<ColorSpec>,
    /// Stroke gradient end color.
    #[serde(default)]
    pub stroke_end: Option<ColorSpec>,
    /// Animated Trim Path start `[0..1]` (`0.0` default).
    #[serde(default)]
    pub trim_start: AnimScalar,
    /// Animated Trim Path end `[0..1]` (`1.0` default).
    #[serde(default = "default_anim_one")]
    pub trim_end: AnimScalar,
    /// Animated Trim Path wrap offset (cycles seamlessly around closed paths!).
    #[serde(default)]
    pub trim_offset: AnimScalar,
    /// Blend mode (`Alpha`, `Additive`, `Multiply`, `Screen`, `Difference`).
    #[serde(default)]
    pub blend: BlendMode,
}

/// Declarative parametric mathematical curve (`sine_wave`, `lissajous`, `rose_curve`, `heart_curve`, `spiral`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MathCurve2DSpec {
    /// Curve generator: `"sine_wave"`, `"lissajous"`, `"rose_curve"`, `"heart_curve"`, `"spiral"`.
    pub curve: String,
    /// Origin X (`sine_wave`) or Center X (other curves) in 1080p ref px.
    #[serde(default)]
    pub cx: AnimScalar,
    /// Baseline Y (`sine_wave`) or Center Y (other curves) in 1080p ref px.
    #[serde(default)]
    pub cy: AnimScalar,
    /// Span width (`sine_wave`), radius X (`lissajous`), radius (`rose`/`heart`), or `end_r` (`spiral`).
    #[serde(default = "default_shape_dim")]
    pub size_x: AnimScalar,
    /// Amplitude (`sine_wave`), radius Y (`lissajous`), or `start_r` (`spiral`).
    #[serde(default)]
    pub size_y: AnimScalar,
    /// Parameter 0 (`cycles` for sine, `freq_x` for lissajous, `petals_k` for rose, `turns` for spiral).
    #[serde(default = "default_anim_one")]
    pub param0: AnimScalar,
    /// Parameter 1 (`freq_y` for lissajous).
    #[serde(default = "default_anim_one")]
    pub param1: AnimScalar,
    /// Animated phase / rotation offset in radians.
    #[serde(default)]
    pub phase_rad: AnimScalar,
    /// Tessellation sample count (`16..512`).
    #[serde(default = "default_curve_samples")]
    pub samples: u32,
    /// Stroke width in pixels.
    #[serde(default = "default_curve_width")]
    pub width_px: AnimScalar,
    /// Stroke start color.
    #[serde(default)]
    pub start_color: ColorSpec,
    /// Optional stroke end gradient color.
    #[serde(default)]
    pub end_color: Option<ColorSpec>,
    /// Animated Trim Path start `[0..1]`.
    #[serde(default)]
    pub trim_start: AnimScalar,
    /// Animated Trim Path end `[0..1]`.
    #[serde(default = "default_anim_one")]
    pub trim_end: AnimScalar,
    /// Animated Trim Path wrap offset.
    #[serde(default)]
    pub trim_offset: AnimScalar,
    /// Emit a glowing moving marker dot at the active leading endpoint (`world.execute(me);` look!).
    #[serde(default)]
    pub show_tangent_dot: bool,
    /// Optional marker dot color.
    #[serde(default)]
    pub dot_color: Option<ColorSpec>,
    /// Blend mode (`Alpha` or `Additive`).
    #[serde(default)]
    pub blend: BlendMode,
}

/// Editorial & kinetic typography controls flattened onto `LayerKindSpec::Text2D`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EditorialTypoSpec {
    /// True italic font face (`it was us.`, `Camellia`, `again`).
    #[serde(default)]
    pub italic: bool,
    /// Animated editorial letter-spacing / tracking in 1080p ref px (`E X O P L A N E T A R Y`).
    #[serde(default)]
    pub letter_spacing: AnimScalar,
    /// Stack glyphs vertically top-to-bottom (`大地の閾を探して`, `永遠の`, `十七回`).
    #[serde(default)]
    pub vertical: bool,
    /// Animated GPU group rotation around measured text center in radians (tilted stamps!).
    #[serde(default)]
    pub rotation_rad: AnimScalar,
    /// Animated horizontal italic/brutalist GPU skew factor (`-1.5..1.5`).
    #[serde(default)]
    pub skew_x: AnimScalar,
    /// Optional exact-measured typographic decoration (`"underline"`, `"overline"`, `"strike"`,
    /// `"flanking"`, `"box"`, `"stamp"` double-frame).
    #[serde(default)]
    pub rule_style: Option<String>,
    /// Enable subtle crisp editorial drop shadow.
    #[serde(default)]
    pub shadow: bool,
    /// Optional additive HDR neon glow radius in px (`0` = off, `1.5..3.5` typical).
    #[serde(default)]
    pub glow_radius: f32,
    /// Per-character entry upward slide distance in px for `"stagger_reveal"` (`24` default when 0).
    #[serde(default)]
    pub slide_px: f32,
    /// Per-character dynamic tracking contraction spread in px for `"stagger_reveal"`.
    #[serde(default)]
    pub tracking_spread: f32,
    /// Outline thickness in px for `"outlined"` mode (`2.2` default when 0).
    #[serde(default)]
    pub outline_px: f32,
}

/// Typography mask definition for **Text-as-Mask** inside `MatteGroup2DSpec`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MatteTextSpec {
    /// Text string defining the mask silhouette.
    pub text: String,
    /// Layout box X (1080p ref px).
    #[serde(default)]
    pub x: AnimScalar,
    /// Layout box Y (1080p ref px).
    #[serde(default)]
    pub y: AnimScalar,
    /// Layout box width (1080p ref px).
    pub width: f32,
    /// Layout box height (1080p ref px).
    pub height: f32,
    /// Font size in 1080p ref px.
    #[serde(default = "default_font_size")]
    pub font_size: f32,
    /// Font family (`"sans"`, `"serif"`, `"condensed"`, `"mono"`, `"script"`, or custom name).
    #[serde(default = "default_sans")]
    pub family: String,
    /// Font weight (`100..900`, default `900` ultra-bold).
    #[serde(default = "default_matte_weight")]
    pub weight: u16,
    /// Alignment (`"left"`, `"center"`, `"right"`).
    #[serde(default = "default_center_align")]
    pub align: String,
    /// Optional italic style.
    #[serde(default)]
    pub italic: bool,
    /// Optional wide editorial letter-spacing in 1080p ref px.
    #[serde(default)]
    pub letter_spacing: AnimScalar,
    /// Optional vertical column layout.
    #[serde(default)]
    pub vertical: bool,
    /// Optional rotation in radians.
    #[serde(default)]
    pub rotation_rad: AnimScalar,
    /// Optional brutalist italic skew.
    #[serde(default)]
    pub skew_x: AnimScalar,
}

/// Declarative sub-pixel anti-aliased **2D Track Matte Group** (`MatteGroup2D`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MatteGroup2DSpec {
    /// `false` = Alpha Matte (reveal content inside matte); `true` = Inverted Matte (punch matte hole out of content).
    #[serde(default)]
    pub invert: bool,
    /// Analytic SDF shapes defining the matte silhouette.
    #[serde(default)]
    pub matte_shapes: Vec<Shape2DSpec>,
    /// HarfBuzz text strings defining a **Text-as-Mask** silhouette!
    #[serde(default)]
    pub matte_texts: Vec<MatteTextSpec>,
    /// Analytic SDF shapes rendered inside the masked content layer.
    #[serde(default)]
    pub content_shapes: Vec<Shape2DSpec>,
    /// Procedural shape repeaters rendered inside the masked content layer.
    #[serde(default)]
    pub content_repeaters: Vec<Repeater2DSpec>,
    /// Optional `assets.images` ID rendered inside the masked content layer!
    #[serde(default)]
    pub content_image_id: Option<String>,
    /// Optional content image placement `[x, y, width, height]` in 1080p ref px (defaults to full `1920x1080`).
    #[serde(default)]
    pub content_image_rect: Option<[f32; 4]>,
}

fn default_gyro_rings() -> u32 {
    3
}
fn default_monolith_steps() -> u32 {
    4
}
fn default_accent_every() -> u32 {
    5
}
fn default_r3d_count() -> u32 {
    24
}
fn default_r3d_radius() -> AnimScalar {
    AnimScalar::Const(2.8)
}
fn default_r3d_seed() -> u64 {
    0x3D6E_0001
}

/// Declarative 3D architectural array & radial voxel burst generator (`raster_repeater_3d`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RasterRepeater3DSpec {
    /// Layout mode: `"radial"`, `"burst"`, `"grid"`, or `"spiral"`.
    pub mode: String,
    /// Mesh ID referencing `meshes[*].id`.
    pub mesh_id: u64,
    /// Primary 3D material.
    pub material: RasterMaterialSpec,
    /// Optional secondary accent material applied every `accent_every` instances (e.g. surgical crimson core!).
    #[serde(default)]
    pub accent_material: Option<RasterMaterialSpec>,
    /// Accent cadence (`5` default).
    #[serde(default = "default_accent_every")]
    pub accent_every: u32,
    /// Clone count for `"radial"`, `"burst"`, `"spiral"` (`1..256`).
    #[serde(default = "default_r3d_count")]
    pub count: u32,
    /// Column count for `"grid"` mode (`1..24`).
    #[serde(default = "default_grid_cols")]
    pub cols: u32,
    /// Row count for `"grid"` mode (`1..24`).
    #[serde(default = "default_grid_rows")]
    pub rows: u32,
    /// World center point.
    #[serde(default)]
    pub center: AnimVec3,
    /// Orbit radius (`radial`/`spiral`), outer explosion spread (`burst`), or spacing X (`grid`).
    #[serde(default = "default_r3d_radius")]
    pub radius: AnimScalar,
    /// Vertical wave/rise (`radial`/`spiral`), inner burst offset (`burst`), or spacing Z (`grid`).
    #[serde(default)]
    pub secondary: AnimScalar,
    /// Animated phase / orbit / spin angle in radians.
    #[serde(default)]
    pub angle_rad: AnimScalar,
    /// Base per-instance 3D scale.
    #[serde(default = "default_scale_one")]
    pub item_scale: AnimVec3,
    /// Deterministic PRNG seed for `"burst"` directions & spin.
    #[serde(default = "default_r3d_seed")]
    pub seed: u64,
    /// Optional custom lights override.
    #[serde(default)]
    pub lights: Vec<LightSpec>,
    /// Optional hemisphere sky ambient RGB.
    #[serde(default)]
    pub ambient_sky: Option<[f32; 3]>,
    /// Optional hemisphere ground ambient RGB.
    #[serde(default)]
    pub ambient_ground: Option<[f32; 3]>,
    /// Render in Matte-Breakout 3D foreground pass (`layer > 0`).
    #[serde(default)]
    pub matte_breakout: bool,
    /// Optional 3D wireframe bounding boxes around accented instances!
    #[serde(default)]
    pub accent_wireframe_box: Option<ColorSpec>,
}

/// Compact schema reference returned on demand by `vmotion_schema_reference` to keep AI context minimal.
pub fn compact_schema_guide() -> serde_json::Value {
    serde_json::json!({
        "schema_version": PROJECT_SCHEMA_VERSION,
        "coords_note": "2D coords use 1920x1080 ref px and scale cleanly to any output size (720p..4K).",
        "anim_scalar": "f32 | {keys:[{t,v,ease}]} | {base,ramp,sin_amp,sin_freq,beat,bass,mid}",
        "colors": "'#RRGGBB[AA]' sRGB hex | [r,g,b(,a)] linear HDR (>1.0 triggers Bloom)",
        "mesh_kinds": [
            "displaced_crater_terrain", "beveled_monolith", "stepped_monolith", "geodesic_icosahedron",
            "gyro_astrolabe", "containment_canister", "spline_piano_ribbon", "plane_xz", "box",
            "uv_sphere", "torus", "crystal_octahedron", "gothic_arch", "triangular_prism",
            "cut_diamond", "glass_chalice", "glass_lens", "gltf_ref"
        ],
        "track_types": {
            "shape_2d": "SDF 2D: rounded_rect|circle|ring|arc|polygon|star|swiss_sparkle|cross|capsule|chevron; rot/skew/grad/stroke/blend",
            "repeater_2d": "Clone shape_2d in linear|radial|grid layouts with progressive rot/scale/color",
            "path_2d": "SVG d (M/L/H/V/Q/C/Z): C++20 concave fill + animated Trim Paths stroke",
            "math_curve_2d": "sine_wave|lissajous|rose_curve|heart_curve|spiral + Trim Paths + show_tangent_dot",
            "matte_group_2d": "Alpha/Inverted Track Matte: matte_shapes/matte_texts(Text-as-Mask) clipping content",
            "raster_3d": "4x MSAA + 2048² PCF shadow 3D: Pbr|ClayMatte|CelToon|UnlitEmissive|TechBlueprint, matte_breakout, anchor_tag",
            "raster_repeater_3d": "3D geometry arrays: radial|burst|grid|spiral with accent_material & 3D wireframe boxes",
            "ray_trace_3d": "DXR 1.1 path tracer: spp, max_bounces, denoise(atrous/svgf/off), hdri_id, volumetric_density",
            "video_montage": "Multi-MP4 NLE clips OR auto_beat_cut:{video_ids,min_gap_sec,threshold,transition_duration}",
            "nle_sequence": "PR/DaVinci multi-track NLE (sequence_id|spec): V/A/Adj/Sub tracks, speed ramps, GPU ChromaKey/Mask/Curves/HSL, FCPXML/OTIO",
            "model_3d": "AI 3D parametric+SDF+Rig/IK/Morph (model_id|spec, clip, pos/rot/scale) -> GPU skinned 4xMSAA+PCF",
            "camera": "eye, target, fov_y_deg, roll_rad, dof_aperture, spring_shake",
            "glass_panel": "Frosted/refractive BackdropGlassRect2D, optional track_world_pos",
            "vector_2d": "rounded_rect|radial_glow|grid|crosshair|bracket_box|audio_waveform|timeline_bar|print_crop_frame|ruler_ticks|registration_mark|barcode",
            "image_2d": "image_id, x, y, width, height, radius, tint, layer, blend",
            "text_2d": "family(serif|condensed|script|sans|mono|name), mode(standard|outlined|redaction_wipe|karaoke|stagger_reveal|cipher_reveal|stamp), italic, letter_spacing, vertical, rotation_rad, skew_x, rule_style, blend",
            "custom_wgsl": "Raw fullscreen WGSL shader with live audio spectrum",
            "post_fx": "clear_color, pv_stylize(quadtree/halftone/radial_blur/grain/halation), bloom, color_3way, lut_id"
        },
        "audio_music": "audio.music_song (inline MusicSongSpec) | audio.music_file (.vmmusic.json|.mid) -> PCM + MusicTriggerTrack",
        "topics": ["overview", "tsx", "nle", "music", "model3d"]
    })
}

/// Topic-filtered compact schema reference (`< 3,000 bytes` per topic) for on-demand AI discovery
/// via `vmotion schema --topic <overview|tsx|nle|music|model3d>` and MCP `schema_reference`.
pub fn schema_guide_for_topic(topic: &str) -> serde_json::Value {
    match topic.trim().to_ascii_lowercase().as_str() {
        "nle" | "edit" | "timeline" => vmotion_nle::compact_nle_schema_guide(),
        "music" | "daw" | "audio" => vmotion_music::compact_music_schema_guide(),
        "model3d" | "model_3d" | "3d" | "blender" => vmotion_model3d::compact_model3d_schema_guide(),
        "tsx" | "runtime" | "video.tsx" => serde_json::json!({
            "topic": "tsx",
            "sdk": "@vmotion/sdk (zero-Node embedded oxc + QuickJS-NG)",
            "exports": {
                "config": "{ width, height, fps, duration, bpm?, seed?, audio?, lyrics? }",
                "prepare": "optional prepare(ctx) -> cached deterministically in .vmotion/cache/<sha256>",
                "default": "function Video(clock, audio, prepared) returning JSX tree"
            },
            "clock": "{ frame, totalFrames, seconds, progress, fps, width, height, beat, beatPhase, bar }",
            "audio": "{ spectrum: Float32Array(128), waveform: Float32Array(512), bands, beat, lyrics, musicTriggers }",
            "globals": ["seedRandom(seed)", "ease.*", "lerp", "clamp", "smoothstep", "beat(n)", "timecode('mm:ss.ms')"],
            "components": [
                "Video", "Section", "Audio", "Text", "Shape2D", "Repeater2D", "Path2D", "MathCurve2D",
                "MatteGroup", "Scene3D", "PointCloud", "Wireframe", "Mesh3D", "CardRing", "CardTexture",
                "Canvas", "Shader", "PostFX", "VideoClip", "NleSequence", "Music", "Model3D",
                "PythonLayer", "WebLayer"
            ],
            "canvas_binary": "<Canvas draw={(ctx, clock, audio) => ...} /> supports 100k+ drawPolylines/drawParticles3D/drawWires3D/drawRadialRays via zero-copy ArrayBuffer",
            "escape_hatches": {
                "PythonLayer": "<PythonLayer src='./sim.py' params={...} /> (memmap2 SHM, requires Workspace Trust)",
                "WebLayer": "<WebLayer src='./stage.html' /> (deterministic offscreen WebView2, requires Workspace Trust)"
            }
        }),
        _ => compact_schema_guide(),
    }
}
