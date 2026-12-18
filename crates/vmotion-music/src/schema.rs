//! Declarative AI-friendly music song IR (`.vmmusic.json` / inline `<Music>`).
//!
//! Aligns 1:1 with `@vmotion/sdk` (`MusicSongSpec`) while remaining compact and ergonomic
//! for external AI agents and Studio's Music workspace.

pub use crate::schema_instruments::{
    AdsrSpec, DrumSynthSpec, DrumVoiceKind, Fm4SynthSpec, FmOperatorSpec, LfoTarget,
    MusicInstrumentSpec, SamplerSpec, SamplerZoneSpec, SoundFontSpec, SubtractiveSynthSpec,
    SynthFilterType, SynthWaveform,
};
pub use crate::schema_mixer::{
    EqBandSpec, EqBandType, MasterBusSpec, MixerFxUnitSpec, MixerSendSpec, MusicMixerBusSpec,
    MusicMixerSpec, SaturationMode, SidechainRouteSpec,
};
pub use crate::schema_presets::{compact_music_schema_guide, starter_cyber_electronic_song};

use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeMap;

/// Pitch specified as a MIDI note number (`0..=127`, `60 = C4`) or scientific pitch name (`"C4"`, `"F#3"`, `"Bb2"`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum NotePitch {
    /// Raw MIDI note number (`0..=127`).
    Midi(u8),
    /// Scientific pitch notation (e.g. `"C4"`, `"F#3"`, `"Bb2"`).
    Name(String),
}

impl From<u8> for NotePitch {
    fn from(value: u8) -> Self {
        Self::Midi(value.min(127))
    }
}

impl From<&str> for NotePitch {
    fn from(value: &str) -> Self {
        Self::Name(value.to_string())
    }
}

/// Supported musical scale modes for `ScaleLock` quantization.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScaleMode {
    /// Ionian major scale (`0, 2, 4, 5, 7, 9, 11`).
    #[serde(alias = "Major")]
    Major,
    /// Aeolian natural minor scale (`0, 2, 3, 5, 7, 8, 10`).
    #[default]
    #[serde(alias = "Minor")]
    Minor,
    /// Dorian mode (`0, 2, 3, 5, 7, 9, 10`).
    #[serde(alias = "Dorian")]
    Dorian,
    /// Phrygian mode (`0, 1, 3, 5, 7, 8, 10`).
    #[serde(alias = "Phrygian")]
    Phrygian,
    /// Lydian mode (`0, 2, 4, 6, 7, 9, 11`).
    #[serde(alias = "Lydian")]
    Lydian,
    /// Mixolydian mode (`0, 2, 4, 5, 7, 9, 10`).
    #[serde(alias = "Mixolydian")]
    Mixolydian,
    /// Harmonic minor scale (`0, 2, 3, 5, 7, 8, 11`).
    #[serde(alias = "HarmonicMinor")]
    HarmonicMinor,
    /// Minor pentatonic scale (`0, 3, 5, 7, 10`).
    #[serde(alias = "Pentatonic", alias = "pentatonic_minor", alias = "PentatonicMinor")]
    Pentatonic,
    /// Major pentatonic scale (`0, 2, 4, 7, 9`).
    #[serde(alias = "PentatonicMajor")]
    PentatonicMajor,
    /// Japanese Hirajoshi scale (`0, 2, 3, 7, 8`).
    #[serde(alias = "Hirajoshi")]
    Hirajoshi,
}

/// Global scale lock constraining melodic notes and chords to a musical key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScaleLock {
    /// Tonic pitch class (e.g. `"C"`, `"A"`, `"F#"`, `"Bb"`).
    pub root: String,
    /// Scale mode.
    pub mode: ScaleMode,
}

/// Alias matching `@vmotion/sdk` naming.
pub type ScaleLockSpec = ScaleLock;

/// Tempo transition shape between consecutive `TempoEvent` entries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TempoRamp {
    /// Instant tempo change at the specified beat.
    #[default]
    Step,
    /// Smooth linear BPM ramp to the next tempo event.
    Linear,
}

/// Tempo map event at a musical beat position.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TempoEvent {
    /// Beat position where this tempo takes effect.
    pub beat: f64,
    /// Tempo in beats per minute.
    pub bpm: f64,
    /// Transition mode to the following tempo event.
    #[serde(default)]
    pub ramp: TempoRamp,
}

/// Alias matching `@vmotion/sdk` naming.
pub type TempoPointSpec = TempoEvent;

/// Single instrument slot in the FL-style channel rack.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MusicChannelSpec {
    /// Unique stable channel identifier (e.g. `"kick"`, `"bass"`, `"lead"`).
    pub id: String,
    /// Optional human-readable display name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Instrument synthesis engine configuration.
    pub instrument: MusicInstrumentSpec,
    /// Target mixer bus ID (defaults to `"master"`).
    #[serde(default = "default_master_bus")]
    pub bus: String,
    /// Channel trim gain in decibels (`0.0` = unity).
    #[serde(default)]
    pub gain_db: f32,
    /// Stereo pan in `[-1.0, 1.0]` (`-1` hard left, `0` center, `+1` hard right).
    #[serde(default)]
    pub pan: f32,
    /// Mute flag.
    #[serde(default)]
    pub muted: bool,
    /// Solo flag.
    #[serde(default)]
    pub solo: bool,
}

/// Single note event inside a pattern's Piano Roll.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PianoRollNoteSpec {
    /// Target channel ID.
    #[serde(alias = "channel")]
    pub channel_id: String,
    /// Starting pitch (MIDI note or scientific name).
    pub pitch: NotePitch,
    /// Start time in pattern beats.
    pub start_beat: f64,
    /// Duration in pattern beats.
    #[serde(alias = "dur_beats")]
    pub duration_beats: f64,
    /// Normalized note velocity `[0.0, 1.0]`.
    #[serde(default = "default_note_velocity")]
    pub velocity: f32,
    /// When `true`, glides smoothly from the previous active note on this channel.
    #[serde(default)]
    pub slide: bool,
    /// Optional explicit portamento target pitch reached over the note's duration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slide_to: Option<NotePitch>,
    /// Per-note stereo pan offset `[-1.0, 1.0]`.
    #[serde(default)]
    pub pan: f32,
    /// Per-note micro-timing offset in milliseconds.
    #[serde(default)]
    pub micro_timing_ms: f64,
}

/// Arpeggiator playback pattern for `ChordEventSpec`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArpMode {
    /// Play all chord tones simultaneously.
    #[default]
    #[serde(alias = "Chord")]
    Chord,
    /// Ascending arpeggio.
    #[serde(alias = "Up")]
    Up,
    /// Descending arpeggio.
    #[serde(alias = "Down")]
    Down,
    /// Ascending then descending ping-pong arpeggio.
    #[serde(alias = "PingPong")]
    PingPong,
}

/// Declarative chord / arpeggiator macro expanded by `theory`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChordEventSpec {
    /// Target channel ID.
    #[serde(alias = "channel")]
    pub channel_id: String,
    /// Chord symbol (e.g. `"Cmaj9"`, `"Am7"`, `"F#m7b5"`, `"Dsus4"`).
    pub symbol: String,
    /// Base octave for the chord root (default `4` -> C4 = MIDI 60).
    #[serde(default = "default_chord_octave")]
    pub octave: i8,
    /// Start beat inside the pattern.
    pub start_beat: f64,
    /// Total duration in beats.
    #[serde(alias = "dur_beats")]
    pub duration_beats: f64,
    /// Normalized note velocity `[0.0, 1.0]`.
    #[serde(default = "default_chord_velocity")]
    pub velocity: f32,
    /// Playback mode (`chord`, `up`, `down`, `ping_pong`).
    #[serde(default)]
    pub arp_mode: ArpMode,
    /// Step length in beats when `arp_mode != Chord` (default `0.25`, 16th notes).
    #[serde(default = "default_arp_step_beats")]
    pub arp_step_beats: f64,
    /// Octave span for arpeggiation (`1..=4`, default `1`).
    #[serde(default = "default_arp_octaves")]
    pub arp_octaves: u8,
}

/// Detailed step entry inside a drum step sequencer lane.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DrumStepDetail {
    /// Whether this step triggers the drum voice.
    pub active: bool,
    /// Optional normalized velocity `[0.0, 1.0]` (default `0.9`).
    #[serde(default = "default_drum_velocity")]
    pub velocity: f32,
    /// Optional micro-timing shift in milliseconds.
    #[serde(default)]
    pub micro_timing_ms: f64,
}

/// Single step entry inside a step-sequencer drum lane.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum DrumStepEntry {
    /// Boolean trigger (`true` = 0.9 velocity, `false` = rest).
    Flag(bool),
    /// Numeric trigger (`<= 0.0` rest, `> 0.0` active velocity clamped to `1.0`).
    Velocity(f32),
    /// Detailed trigger with explicit velocity and micro-timing offset.
    Detailed(DrumStepDetail),
}

impl DrumStepEntry {
    /// Resolve this step into `(velocity, micro_timing_ms)` if active.
    pub fn resolve(&self) -> Option<(f32, f64)> {
        match self {
            Self::Flag(true) => Some((0.9, 0.0)),
            Self::Flag(false) => None,
            Self::Velocity(v) if *v > 0.0 && v.is_finite() => Some((v.clamp(0.05, 1.0), 0.0)),
            Self::Velocity(_) => None,
            Self::Detailed(d) if d.active => {
                Some((d.velocity.clamp(0.05, 1.0), d.micro_timing_ms))
            }
            Self::Detailed(_) => None,
        }
    }
}

/// Euclidean rhythm specification (`pulses` evenly distributed over `steps`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EuclideanRhythmSpec {
    /// Number of active hit pulses.
    pub pulses: usize,
    /// Total number of steps across the cycle.
    pub steps: usize,
    /// Step rotation offset.
    #[serde(default)]
    pub rotation: usize,
    /// Hit velocity `[0.0, 1.0]`.
    #[serde(default = "default_drum_velocity")]
    pub velocity: f32,
}

/// Drum step-sequencer track authored either explicitly or as a Euclidean rhythm.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum DrumTrackPatternSpec {
    /// Explicit step sequence (length defines subdivision across pattern or `steps_per_beat`).
    Steps(Vec<DrumStepEntry>),
    /// Euclidean rhythm generator wrapper (`{ "euclidean": { ... } }`).
    Euclidean {
        /// Euclidean rhythm parameters.
        euclidean: EuclideanRhythmSpec,
    },
}

/// Deterministic micro-timing and velocity humanization config for a pattern.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HumanizeSpec {
    /// Maximum symmetric timing jitter in milliseconds.
    #[serde(default)]
    pub timing_ms: f64,
    /// Maximum symmetric velocity jitter in `[0.0, 0.5]`.
    #[serde(default)]
    pub velocity_jitter: f32,
    /// Optional local seed override (combined with song seed).
    #[serde(default)]
    pub seed: Option<u64>,
}

/// Reusable FL Studio-style musical Pattern (Piano Roll + Chords + Step Sequencer).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MusicPatternSpec {
    /// Optional inline pattern identifier (used when patterns are passed as a JSON array).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Pattern duration in beats (e.g. `4.0` for 1 bar in 4/4, `8.0` for 2 bars).
    pub length_beats: f64,
    /// Step resolution per beat (default `4` = 16th-note grid).
    #[serde(default = "default_steps_per_beat")]
    pub steps_per_beat: u32,
    /// Piano-roll melodic/percussive note events.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<PianoRollNoteSpec>,
    /// Declarative chord and arpeggio events.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub chords: Vec<ChordEventSpec>,
    /// Step-sequencer drum lanes keyed by drum `channel_id`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub drum_steps: BTreeMap<String, DrumTrackPatternSpec>,
    /// Optional deterministic humanization settings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub humanize: Option<HumanizeSpec>,
}

/// Placement of a Pattern onto the song arrangement Playlist timeline.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MusicPlaylistItemSpec {
    /// ID of the referenced pattern in `MusicSongSpec.patterns`.
    #[serde(alias = "pattern")]
    pub pattern_id: String,
    /// Start beat on the global song timeline.
    pub start_beat: f64,
    /// Number of consecutive back-to-back repeats (default `1`).
    #[serde(default = "default_repeats")]
    pub repeats: u32,
    /// Semitone transpose applied to melodic notes/chords in this placement.
    #[serde(default, alias = "transpose")]
    pub transpose_semitones: i32,
    /// Per-placement gain offset in dB.
    #[serde(default)]
    pub gain_db: f32,
    /// Mute this playlist clip without deleting it.
    #[serde(default, alias = "mute")]
    pub muted: bool,
}

/// Alias matching brief naming (`PlaylistClipSpec`).
pub type PlaylistClipSpec = MusicPlaylistItemSpec;

/// Interpolation curve between automation breakpoints.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutomationEasing {
    /// Step hold until the next point.
    Hold,
    /// Linear ramp.
    #[default]
    Linear,
    /// Smooth cubic ease-in-out.
    EaseInOutCubic,
    /// Fast exponential deceleration.
    EaseOutExpo,
    /// Exponential acceleration.
    EaseInExpo,
    /// Overshoot settle.
    BackOut,
}

impl AutomationEasing {
    /// Evaluate eased interpolation progress for `t in [0.0, 1.0]`.
    pub fn sample(self, t: f32) -> f32 {
        let e = match self {
            Self::Hold => vmotion_core::Easing::Hold,
            Self::Linear => vmotion_core::Easing::Linear,
            Self::EaseInOutCubic => vmotion_core::Easing::EaseInOutCubic,
            Self::EaseOutExpo => vmotion_core::Easing::EaseOutExpo,
            Self::EaseInExpo => vmotion_core::Easing::EaseInExpo,
            Self::BackOut => vmotion_core::Easing::BackOut,
        };
        e.sample(t)
    }
}

/// Single automation breakpoint in beat time.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AutomationPointSpec {
    /// Musical beat position.
    pub beat: f64,
    /// Parameter value at `beat`.
    pub value: f64,
    /// Outgoing easing curve toward the next breakpoint.
    #[serde(default)]
    pub ease: AutomationEasing,
}

/// Smooth parameter automation lane targeting synth or mixer parameters (`"<target>.<param>"`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MusicAutomationLaneSpec {
    /// Target path (e.g. `"lead.cutoff_hz"`, `"lead.resonance"`, `"bass.gain_db"`, `"pad_bus.gain_db"`, `"master.gain_db"`).
    pub target: String,
    /// Ordered breakpoints over song beats.
    pub points: Vec<AutomationPointSpec>,
}

/// Alias matching brief naming (`AutomationLaneSpec`).
pub type AutomationLaneSpec = MusicAutomationLaneSpec;

/// Top-level `.vmmusic.json` AI Music Song IR.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MusicSongSpec {
    /// Schema format version (currently `1`).
    #[serde(default = "default_version")]
    pub version: u32,
    /// Song title.
    #[serde(default = "default_title")]
    pub title: String,
    /// Base tempo in beats per minute.
    #[serde(default = "default_bpm")]
    pub bpm: f64,
    /// Optional beat-indexed tempo changes and ramps.
    #[serde(default, alias = "tempo_events", skip_serializing_if = "Vec::is_empty")]
    pub tempo_map: Vec<TempoEvent>,
    /// Time signature `[numerator, denominator]` (default `[4, 4]`).
    #[serde(default = "default_time_signature")]
    pub time_signature: [u8; 2],
    /// Optional global musical scale lock.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale_lock: Option<ScaleLock>,
    /// Global deterministic synthesis & humanization seed.
    #[serde(default = "default_seed")]
    pub seed: u64,
    /// Default output sample rate in Hz (`48_000`).
    #[serde(default = "default_sample_rate")]
    pub sample_rate: u32,
    /// Instrument channel rack.
    #[serde(default)]
    pub channels: Vec<MusicChannelSpec>,
    /// Reusable musical patterns keyed by pattern ID (also accepts a JSON array with `id`).
    #[serde(default, deserialize_with = "deserialize_patterns_map_or_vec")]
    pub patterns: BTreeMap<String, MusicPatternSpec>,
    /// Arrangement playlist placements.
    #[serde(default)]
    pub playlist: Vec<MusicPlaylistItemSpec>,
    /// Beat-indexed parameter automation lanes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub automation: Vec<MusicAutomationLaneSpec>,
    /// Multi-bus mixer, sidechain ducking, FX rack, and mastering chain.
    #[serde(default)]
    pub mixer: MusicMixerSpec,
}

/// Accepts either canonical map `{ "id": { ... } }` or array `[{ "id": "pat", ... }]`.
fn deserialize_patterns_map_or_vec<'de, D>(
    deserializer: D,
) -> Result<BTreeMap<String, MusicPatternSpec>, D::Error>
where
    D: Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum MapOrVec {
        Map(BTreeMap<String, MusicPatternSpec>),
        Vec(Vec<MusicPatternSpec>),
    }
    match MapOrVec::deserialize(deserializer)? {
        MapOrVec::Map(map) => Ok(map),
        MapOrVec::Vec(list) => {
            let mut out = BTreeMap::new();
            for (idx, pat) in list.into_iter().enumerate() {
                let key = pat
                    .id
                    .clone()
                    .unwrap_or_else(|| format!("pattern_{idx}"));
                out.insert(key, pat);
            }
            Ok(out)
        }
    }
}

const fn default_version() -> u32 {
    1
}
fn default_title() -> String {
    "Untitled Song".into()
}
const fn default_bpm() -> f64 {
    128.0
}
const fn default_time_signature() -> [u8; 2] {
    [4, 4]
}
const fn default_seed() -> u64 {
    1337
}
const fn default_sample_rate() -> u32 {
    48_000
}
fn default_master_bus() -> String {
    "master".into()
}
const fn default_note_velocity() -> f32 {
    0.85
}
const fn default_chord_octave() -> i8 {
    4
}
const fn default_chord_velocity() -> f32 {
    0.8
}
const fn default_arp_step_beats() -> f64 {
    0.25
}
const fn default_arp_octaves() -> u8 {
    1
}
const fn default_drum_velocity() -> f32 {
    0.9
}
const fn default_steps_per_beat() -> u32 {
    4
}
const fn default_repeats() -> u32 {
    1
}
