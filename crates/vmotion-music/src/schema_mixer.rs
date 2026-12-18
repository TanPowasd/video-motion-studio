//! Multi-bus DAW mixer, insert FX, send/return, sidechain, and mastering schema types.

use serde::{Deserialize, Serialize};

/// Filter type for a single parametric EQ band.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EqBandType {
    /// Low-shelving filter.
    LowShelf,
    /// Peaking bell filter.
    #[default]
    Peak,
    /// High-shelving filter.
    HighShelf,
    /// 2-pole high-pass filter.
    HighPass,
    /// 2-pole low-pass filter.
    LowPass,
}

/// Single parametric EQ band inside `MixerFxUnitSpec::Eq4band`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EqBandSpec {
    /// Center or corner frequency in Hz.
    pub freq_hz: f32,
    /// Boost or cut in dB.
    #[serde(default)]
    pub gain_db: f32,
    /// Quality factor `Q` (default `1.0`).
    #[serde(default = "default_one_f32")]
    pub q: f32,
    /// Band filter shape.
    #[serde(default, rename = "type")]
    pub band_type: EqBandType,
}

/// Nonlinear waveshaper saturation flavor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SaturationMode {
    /// Smooth `tanh` soft clipping.
    #[default]
    SoftClip,
    /// Aggressive symmetric hard clipping.
    HardClip,
    /// Warm asymmetric analog tape saturation.
    Tape,
}

/// Insert FX processor available on any mixer bus or master strip.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MixerFxUnitSpec {
    /// Up to 4-band parametric biquad EQ.
    Eq4band {
        /// Parametric filter bands.
        bands: Vec<EqBandSpec>,
    },
    /// Dynamics compressor with optional true external sidechain ducking.
    Compressor {
        /// Threshold in dBFS (e.g. `-18.0`).
        threshold_db: f32,
        /// Compression ratio (`1.0..=20.0`, e.g. `4.0`).
        ratio: f32,
        /// Attack time in milliseconds (default `5.0`).
        #[serde(default = "default_comp_attack_ms")]
        attack_ms: f32,
        /// Release time in milliseconds (default `120.0`).
        #[serde(default = "default_comp_release_ms")]
        release_ms: f32,
        /// Output makeup gain in dB.
        #[serde(default)]
        makeup_db: f32,
        /// Optional trigger channel or bus ID driving true sidechain ducking (e.g. `"kick"`).
        #[serde(default)]
        sidechain_source: Option<String>,
    },
    /// Tempo-synced stereo or ping-pong delay line.
    BeatDelay {
        /// Delay time expressed in musical beats (e.g. `0.5`, `0.75`).
        sync_beats: f32,
        /// Feedback amount `[0.0, 0.95]`.
        feedback: f32,
        /// Cross-coupled stereo ping-pong mode.
        #[serde(default = "default_true")]
        ping_pong: bool,
        /// Low-pass damping cutoff in feedback loop (Hz).
        #[serde(default = "default_delay_high_cut")]
        high_cut_hz: f32,
        /// Wet/dry mix `[0.0, 1.0]`.
        mix: f32,
    },
    /// 8-line orthonormal Hadamard Feedback Delay Network stereo reverb.
    FdnReverb {
        /// Approximate RT60 reverb decay time in seconds.
        decay_sec: f32,
        /// High-frequency damping `[0.0, 0.95]`.
        #[serde(default = "default_reverb_damping")]
        damping: f32,
        /// Pre-delay in milliseconds.
        #[serde(default = "default_pre_delay_ms")]
        pre_delay_ms: f32,
        /// Wet/dry mix `[0.0, 1.0]`.
        mix: f32,
    },
    /// Quadrature LFO stereo chorus.
    Chorus {
        /// Modulation LFO rate in Hz.
        rate_hz: f32,
        /// Modulation delay depth in milliseconds.
        depth_ms: f32,
        /// Wet/dry mix `[0.0, 1.0]`.
        mix: f32,
    },
    /// Short modulated stereo flanger with feedback.
    Flanger {
        /// Modulation LFO rate in Hz.
        rate_hz: f32,
        /// Modulation depth in milliseconds.
        depth_ms: f32,
        /// Feedback factor `[-0.9, 0.9]`.
        #[serde(default = "default_flanger_fb")]
        feedback: f32,
        /// Wet/dry mix `[0.0, 1.0]`.
        mix: f32,
    },
    /// Multi-stage all-pass stereo phaser.
    Phaser {
        /// Sweep LFO rate in Hz.
        rate_hz: f32,
        /// Number of cascaded all-pass stages (`2..=8`).
        #[serde(default = "default_phaser_stages")]
        stages: u8,
        /// Feedback amount `[-0.85, 0.85]`.
        #[serde(default = "default_flanger_fb")]
        feedback: f32,
        /// Wet/dry mix `[0.0, 1.0]`.
        mix: f32,
    },
    /// Harmonic waveshaper saturation.
    Saturation {
        /// Clipping transfer function.
        #[serde(default)]
        mode: SaturationMode,
        /// Input drive multiplier (`1.0..=20.0`).
        drive: f32,
        /// Wet/dry mix `[0.0, 1.0]`.
        #[serde(default = "default_one_f32")]
        mix: f32,
    },
    /// Lo-fi sample-rate and bit-depth reduction.
    Bitcrusher {
        /// Effective bit depth (`2.0..=24.0`).
        bits: f32,
        /// Sample-and-hold decimation factor (`1..=64`).
        downsample: u32,
        /// Wet/dry mix `[0.0, 1.0]`.
        #[serde(default = "default_one_f32")]
        mix: f32,
    },
    /// Mid/Side stereo width imager (`0.0` mono, `1.0` natural, `2.0` wide).
    StereoWidth {
        /// Side channel gain multiplier `[0.0, 2.5]`.
        width: f32,
    },
}

/// Auxiliary post-fader send routing from one mixer bus to another (e.g. reverb/delay return).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MixerSendSpec {
    /// Destination return bus ID.
    pub target_bus: String,
    /// Send level in dB.
    pub gain_db: f32,
}

/// Declarative top-level sidechain routing shorthand (`source_channel -> target_channel`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SidechainRouteSpec {
    /// Trigger channel or bus ID (e.g. `"kick"`).
    pub source_channel: String,
    /// Ducked target channel or bus ID (e.g. `"pad"` or `"pad_bus"`).
    pub target_channel: String,
    /// Detector threshold in dBFS (default `-20.0`).
    #[serde(default = "default_sc_threshold_db")]
    pub threshold_db: f32,
    /// Ducking compression ratio (default `6.0`).
    #[serde(default = "default_sc_ratio")]
    pub ratio: f32,
    /// Attack time in ms (default `3.0`).
    #[serde(default = "default_sc_attack_ms")]
    pub attack_ms: f32,
    /// Release time in ms (default `140.0`).
    #[serde(default = "default_sc_release_ms")]
    pub release_ms: f32,
}

/// Multi-bus mixer channel strip.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MusicMixerBusSpec {
    /// Unique bus identifier (e.g. `"drums"`, `"bass_bus"`, `"reverb_bus"`).
    pub id: String,
    /// Optional display label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Bus output fader gain in dB.
    #[serde(default)]
    pub gain_db: f32,
    /// Bus stereo pan `[-1.0, 1.0]`.
    #[serde(default)]
    pub pan: f32,
    /// Bus mute flag.
    #[serde(default)]
    pub muted: bool,
    /// Bus solo flag.
    #[serde(default)]
    pub solo: bool,
    /// Ordered insert FX chain.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inserts: Vec<MixerFxUnitSpec>,
    /// Post-fader sends to auxiliary return buses.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sends: Vec<MixerSendSpec>,
}

/// Master bus FX, brickwall limiter, and EBU R128 loudness target.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MasterBusSpec {
    /// Master trim gain in dB prior to mastering limiter.
    #[serde(default)]
    pub gain_db: f32,
    /// Optional master insert FX chain.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inserts: Vec<MixerFxUnitSpec>,
    /// Brickwall limiter ceiling in dBTP (default `-1.0`).
    #[serde(default = "default_limiter_ceiling")]
    pub limiter_ceiling_dbtp: f32,
    /// Target integrated EBU R128 loudness in LUFS (`None` disables normalization; default `Some(-14.0)`).
    #[serde(default = "default_target_lufs")]
    pub target_lufs: Option<f32>,
}

impl Default for MasterBusSpec {
    fn default() -> Self {
        Self {
            gain_db: 0.0,
            inserts: Vec::new(),
            limiter_ceiling_dbtp: default_limiter_ceiling(),
            target_lufs: default_target_lufs(),
        }
    }
}

/// Complete multi-bus mixer and mastering chain specification.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct MusicMixerSpec {
    /// Named mixer buses (instrument groups and aux delay/reverb returns).
    #[serde(default)]
    pub buses: Vec<MusicMixerBusSpec>,
    /// Optional explicit sidechain routing shortcuts (`source_channel -> target_channel`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sidechains: Vec<SidechainRouteSpec>,
    /// Master bus settings and loudness target.
    #[serde(default)]
    pub master: MasterBusSpec,
}

const fn default_one_f32() -> f32 {
    1.0
}
const fn default_comp_attack_ms() -> f32 {
    5.0
}
const fn default_comp_release_ms() -> f32 {
    120.0
}
const fn default_true() -> bool {
    true
}
const fn default_delay_high_cut() -> f32 {
    6500.0
}
const fn default_reverb_damping() -> f32 {
    0.35
}
const fn default_pre_delay_ms() -> f32 {
    15.0
}
const fn default_flanger_fb() -> f32 {
    0.35
}
const fn default_phaser_stages() -> u8 {
    4
}
const fn default_sc_threshold_db() -> f32 {
    -20.0
}
const fn default_sc_ratio() -> f32 {
    6.0
}
const fn default_sc_attack_ms() -> f32 {
    3.0
}
const fn default_sc_release_ms() -> f32 {
    140.0
}
const fn default_limiter_ceiling() -> f32 {
    -1.0
}
const fn default_target_lufs() -> Option<f32> {
    Some(-14.0)
}
