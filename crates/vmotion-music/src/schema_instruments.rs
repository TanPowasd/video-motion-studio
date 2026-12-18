//! Instrument specification types for `MusicChannelSpec`.

use crate::schema::NotePitch;
use serde::{Deserialize, Serialize};

/// Standard ADSR envelope specification (durations in seconds, sustain in `[0.0, 1.0]`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct AdsrSpec {
    /// Attack time in seconds.
    #[serde(default = "default_attack_sec")]
    pub attack_sec: f32,
    /// Decay time in seconds.
    #[serde(default = "default_decay_sec")]
    pub decay_sec: f32,
    /// Sustain level in `[0.0, 1.0]`.
    #[serde(default = "default_sustain")]
    pub sustain: f32,
    /// Release time in seconds.
    #[serde(default = "default_release_sec")]
    pub release_sec: f32,
}

impl Default for AdsrSpec {
    fn default() -> Self {
        Self {
            attack_sec: default_attack_sec(),
            decay_sec: default_decay_sec(),
            sustain: default_sustain(),
            release_sec: default_release_sec(),
        }
    }
}

/// Oscillator waveform for subtractive and wavetable synthesizers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SynthWaveform {
    /// Pure sine wave.
    Sine,
    /// Bandlimited triangle wave.
    Triangle,
    /// PolyBLEP anti-aliased sawtooth wave.
    #[default]
    Saw,
    /// PolyBLEP 50% duty square wave.
    Square,
    /// PolyBLEP 25% pulse wave.
    Pulse,
    /// Deterministic white noise oscillator.
    Noise,
    /// Dense detuned supersaw waveform.
    Supersaw,
    /// Morphing harmonic wavetable oscillator.
    Wavetable,
}

/// Filter topology for the subtractive/wavetable synthesizer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SynthFilterType {
    /// Resonant 4-pole nonlinear Moog-style ladder low-pass filter.
    #[default]
    Ladder4p,
    /// 2-pole/4-pole TPT state-variable low-pass filter.
    SvfLp,
    /// TPT state-variable band-pass filter.
    SvfBp,
    /// TPT state-variable high-pass filter.
    SvfHp,
}

/// Modulation destination for the per-voice LFO.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LfoTarget {
    /// Modulate filter cutoff frequency.
    #[default]
    Cutoff,
    /// Vibrato pitch modulation (semitones).
    Pitch,
    /// Tremolo amplitude modulation.
    Amp,
    /// Stereo auto-pan modulation.
    Pan,
}

/// Configuration for the polyphonic Subtractive / Wavetable synthesizer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SubtractiveSynthSpec {
    /// Primary oscillator waveform.
    #[serde(default)]
    pub osc1_wave: SynthWaveform,
    /// Optional secondary oscillator waveform.
    #[serde(default)]
    pub osc2_wave: Option<SynthWaveform>,
    /// Secondary oscillator pitch offset in semitones.
    #[serde(default)]
    pub osc2_semitones: f32,
    /// Secondary oscillator blend `[0.0, 1.0]`.
    #[serde(default)]
    pub osc2_mix: f32,
    /// Sub-oscillator (-1 octave) blend `[0.0, 1.0]`.
    #[serde(default)]
    pub sub_osc_mix: f32,
    /// Wavetable morph position `[0.0, 1.0]` (used when waveform is `wavetable`).
    #[serde(default = "default_wavetable_pos")]
    pub wavetable_pos: f32,
    /// Unison voice stack count (`1..=7`).
    #[serde(default = "default_unison_voices")]
    pub unison_voices: u8,
    /// Unison detune spread in cents.
    #[serde(default = "default_unison_detune")]
    pub unison_detune_cents: f32,
    /// Stereo width spread across unison voices `[0.0, 1.0]`.
    #[serde(default = "default_stereo_spread")]
    pub stereo_spread: f32,
    /// Filter topology (`ladder_4p`, `svf_lp`, `svf_bp`, `svf_hp`).
    #[serde(default)]
    pub filter_type: SynthFilterType,
    /// Base filter cutoff frequency in Hz.
    #[serde(default = "default_cutoff_hz")]
    pub cutoff_hz: f32,
    /// Filter resonance `[0.0, 0.98]`.
    #[serde(default = "default_resonance")]
    pub resonance: f32,
    /// Filter envelope modulation depth in Hz.
    #[serde(default)]
    pub filter_env_amount_hz: f32,
    /// Amplitude ADSR envelope.
    #[serde(default)]
    pub amp_adsr: AdsrSpec,
    /// Optional filter ADSR envelope.
    #[serde(default)]
    pub filter_adsr: Option<AdsrSpec>,
    /// LFO rate in Hz.
    #[serde(default)]
    pub lfo_rate_hz: f32,
    /// LFO target parameter.
    #[serde(default)]
    pub lfo_target: LfoTarget,
    /// LFO depth (Hz for cutoff, semitones for pitch, `0..1` for amp/pan).
    #[serde(default)]
    pub lfo_depth: f32,
    /// Portamento / glide time in seconds.
    #[serde(default)]
    pub glide_sec: f32,
}

impl Default for SubtractiveSynthSpec {
    fn default() -> Self {
        Self {
            osc1_wave: SynthWaveform::Saw,
            osc2_wave: None,
            osc2_semitones: 0.0,
            osc2_mix: 0.0,
            sub_osc_mix: 0.0,
            wavetable_pos: default_wavetable_pos(),
            unison_voices: default_unison_voices(),
            unison_detune_cents: default_unison_detune(),
            stereo_spread: default_stereo_spread(),
            filter_type: SynthFilterType::Ladder4p,
            cutoff_hz: default_cutoff_hz(),
            resonance: default_resonance(),
            filter_env_amount_hz: 0.0,
            amp_adsr: AdsrSpec::default(),
            filter_adsr: None,
            lfo_rate_hz: 0.0,
            lfo_target: LfoTarget::Cutoff,
            lfo_depth: 0.0,
            glide_sec: 0.0,
        }
    }
}

/// Single FM operator parameters inside `Fm4SynthSpec`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FmOperatorSpec {
    /// Frequency ratio relative to the note fundamental (e.g. `0.5`, `1.0`, `2.0`, `3.5`).
    #[serde(default = "default_one_f32")]
    pub ratio: f32,
    /// Output or modulation index amplitude (`0.0..=8.0`).
    #[serde(default = "default_one_f32")]
    pub level: f32,
    /// Fine detune offset in cents.
    #[serde(default)]
    pub detune_cents: f32,
    /// Self-modulation feedback factor `[0.0, 1.0]`.
    #[serde(default)]
    pub feedback: f32,
    /// Operator amplitude ADSR envelope.
    #[serde(default)]
    pub adsr: AdsrSpec,
}

impl Default for FmOperatorSpec {
    fn default() -> Self {
        Self {
            ratio: 1.0,
            level: 1.0,
            detune_cents: 0.0,
            feedback: 0.0,
            adsr: AdsrSpec::default(),
        }
    }
}

/// 4-Operator FM synthesizer configuration supporting 6 classic routing algorithms.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Fm4SynthSpec {
    /// Classic 4-operator routing algorithm (`1..=6`).
    #[serde(default = "default_fm_algorithm")]
    pub algorithm: u8,
    /// Four operators ordered `[op1 (primary carrier), op2, op3, op4]`.
    pub operators: [FmOperatorSpec; 4],
    /// Portamento / glide time in seconds.
    #[serde(default)]
    pub glide_sec: f32,
}

/// Physical-modeled 808/909 drum synthesizer voices.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DrumVoiceKind {
    /// Pitch-swept 808/909 bass kick drum.
    Kick,
    /// Modal body + filtered snare wire noise.
    Snare,
    /// Multi-burst 808/909 handclap.
    Clap,
    /// Tight metallic 6-oscillator closed hi-hat.
    ClosedHat,
    /// Shimmering metallic open hi-hat.
    OpenHat,
    /// Woody high-Q rimshot click.
    Rim,
    /// Pitched floor/rack tom with pitch envelope.
    Tom,
}

impl DrumVoiceKind {
    /// Standard General MIDI percussion note number for this drum voice.
    pub const fn gm_midi_note(self) -> u8 {
        match self {
            Self::Kick => 36,
            Self::Rim => 37,
            Self::Snare => 38,
            Self::Clap => 39,
            Self::ClosedHat => 42,
            Self::Tom => 45,
            Self::OpenHat => 46,
        }
    }

    /// Infer a `DrumVoiceKind` from a General MIDI percussion note number.
    pub const fn from_gm_midi_note(note: u8) -> Self {
        match note {
            35 | 36 => Self::Kick,
            37 => Self::Rim,
            38 | 40 => Self::Snare,
            39 => Self::Clap,
            42 | 44 => Self::ClosedHat,
            46 => Self::OpenHat,
            41 | 43 | 45 | 47 | 48 | 50 => Self::Tom,
            _ => Self::Kick,
        }
    }
}

/// Physical-modeled 808/909 drum synthesizer specification.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DrumSynthSpec {
    /// Drum voice archetype.
    pub voice: DrumVoiceKind,
    /// Optional fundamental tuning override in Hz.
    #[serde(default)]
    pub tune_hz: Option<f32>,
    /// Optional decay length override in seconds.
    #[serde(default)]
    pub decay_sec: Option<f32>,
    /// Transient punch / pitch-sweep intensity `[0.0, 1.0]`.
    #[serde(default = "default_punch")]
    pub punch: f32,
    /// Spectral brightness / noise balance `[0.0, 1.0]`.
    #[serde(default = "default_half_f32")]
    pub tone: f32,
    /// Soft saturation drive `[0.0, 2.0]`.
    #[serde(default = "default_drive")]
    pub drive: f32,
}

/// Optional pitch/velocity zone inside a multi-sample `SamplerSpec`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SamplerZoneSpec {
    /// Relative or absolute path to `.wav` sample file.
    pub wav_path: String,
    /// Lowest MIDI pitch handled by this zone (`0..=127`).
    #[serde(default)]
    pub min_note: u8,
    /// Highest MIDI pitch handled by this zone (`0..=127`).
    #[serde(default = "default_max_midi")]
    pub max_note: u8,
    /// Minimum normalized velocity `[0.0, 1.0]`.
    #[serde(default)]
    pub min_velocity: f32,
    /// Maximum normalized velocity `[0.0, 1.0]`.
    #[serde(default = "default_one_f32")]
    pub max_velocity: f32,
    /// Native root pitch of the sample.
    #[serde(default = "default_root_note")]
    pub root_note: NotePitch,
    /// Optional sustain loop start frame index.
    #[serde(default)]
    pub loop_start_sample: Option<usize>,
    /// Optional sustain loop end frame index.
    #[serde(default)]
    pub loop_end_sample: Option<usize>,
}

/// `.wav` one-shot or multi-sample pitched sampler configuration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SamplerSpec {
    /// Primary `.wav` sample file path.
    #[serde(default)]
    pub wav_path: String,
    /// Native root pitch of the primary sample (default `60` / `C4`).
    #[serde(default = "default_root_note")]
    pub root_note: NotePitch,
    /// Fine/coarse pitch transpose in semitones.
    #[serde(default)]
    pub pitch_semitones: f32,
    /// Optional sustain loop start sample frame.
    #[serde(default)]
    pub loop_start_sample: Option<usize>,
    /// Optional sustain loop end sample frame.
    #[serde(default)]
    pub loop_end_sample: Option<usize>,
    /// Optional amplitude ADSR envelope (when omitted, plays as natural one-shot).
    #[serde(default)]
    pub adsr: Option<AdsrSpec>,
    /// Optional multi-sample pitch/velocity zones overriding `wav_path`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub zones: Vec<SamplerZoneSpec>,
}

/// `.sf2` SoundFont 2 instrument rendered deterministically via `rustysynth`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SoundFontSpec {
    /// Path to `.sf2` SoundFont bank (resolved relative to project `base_dir`).
    pub sf2_path: String,
    /// MIDI bank number (`0..=128`, default `0`).
    #[serde(default)]
    pub bank: u16,
    /// MIDI preset / program number (`0..=127`).
    #[serde(default)]
    pub preset: u16,
}

/// Pure-Rust deterministic instrument engine variants.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MusicInstrumentSpec {
    /// Polyphonic subtractive synthesizer with unison, dual ADSR, LFO, and Ladder/SVF filter.
    Subtractive(SubtractiveSynthSpec),
    /// Polyphonic wavetable synthesizer sharing the unison/filter/LFO architecture.
    Wavetable(SubtractiveSynthSpec),
    /// 4-Operator FM synthesizer with 6 classic routing algorithms.
    Fm4(Fm4SynthSpec),
    /// Physical-modeled 808/909 drum synthesizer.
    DrumSynth(DrumSynthSpec),
    /// `.wav` one-shot or multi-sample pitched sampler with cubic interpolation and loop points.
    Sampler(SamplerSpec),
    /// `.sf2` SoundFont 2 real instrument synthesizer via `rustysynth`.
    Soundfont(SoundFontSpec),
}

const fn default_attack_sec() -> f32 {
    0.01
}
const fn default_decay_sec() -> f32 {
    0.15
}
const fn default_sustain() -> f32 {
    0.7
}
const fn default_release_sec() -> f32 {
    0.15
}
const fn default_wavetable_pos() -> f32 {
    0.35
}
const fn default_unison_voices() -> u8 {
    1
}
const fn default_unison_detune() -> f32 {
    10.0
}
const fn default_stereo_spread() -> f32 {
    0.6
}
const fn default_cutoff_hz() -> f32 {
    6000.0
}
const fn default_resonance() -> f32 {
    0.15
}
const fn default_one_f32() -> f32 {
    1.0
}
const fn default_half_f32() -> f32 {
    0.5
}
const fn default_fm_algorithm() -> u8 {
    1
}
const fn default_punch() -> f32 {
    0.7
}
const fn default_drive() -> f32 {
    0.15
}
const fn default_max_midi() -> u8 {
    127
}
fn default_root_note() -> NotePitch {
    NotePitch::Midi(60)
}
