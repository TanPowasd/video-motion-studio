#![deny(missing_docs)]
//! Layer 1: AI-native deterministic FL Studio-style music composition engine.
//!
//! Provides:
//! - Declarative `.vmmusic.json` song schema (`MusicSongSpec`) aligned with `@vmotion/sdk`
//! - Music theory toolkit (chord parser, scale lock, arpeggiator, Euclidean rhythms, humanize)
//! - Pure-Rust polyphonic DSP synthesizers (Subtractive/Wavetable w/ 7-voice unison, 4-Op FM,
//!   808/909 physical Drum Synth, `.wav` multi-sample Sampler, and `.sf2` SoundFont via `rustysynth`)
//! - Broadcast multi-bus DAW mixer (4-band parametric EQ, true sidechain ducking compressor,
//!   tempo-synced ping-pong delay, 8-line Hadamard FDN stereo reverb, chorus/flanger/phaser,
//!   saturation/bitcrusher, stereo width, brickwall limiter & EBU R128 `-14 LUFS` normalization)
//! - Deterministic offline renderer outputting Master PCM, per-channel stereo stems, and
//!   frame-accurate `MusicTriggerTrack` telemetry for Vmotion visuals
//! - Bidirectional Standard MIDI File (`.mid` SMF Format 1) import & export via `midly`.

pub mod drums_sampler;
pub mod error;
pub mod fx_dsp;
pub mod midi;
pub mod mixer_fx;
pub mod render;
pub mod schema;
pub mod schema_instruments;
pub mod schema_mixer;
pub mod schema_presets;
pub mod synth;
pub mod synth_fm4;
pub mod theory;
pub mod triggers;

pub use error::MusicError;
pub use midi::{MIDI_PPQN, export_midi, export_midi_bytes, import_midi, import_midi_bytes};
pub use mixer_fx::{MixedSongOutput, db_to_linear, linear_to_db, mix_song_buses};
pub use render::{
    MusicChannelTrigger, MusicTriggerTrack, MusicTriggersFrame, RenderedSong, render_song,
    render_song_with_fps,
};
pub use schema::{
    AdsrSpec, ArpMode, AutomationEasing, AutomationLaneSpec, AutomationPointSpec, ChordEventSpec,
    DrumStepDetail, DrumStepEntry, DrumSynthSpec, DrumTrackPatternSpec, DrumVoiceKind, EqBandSpec,
    EqBandType, EuclideanRhythmSpec, Fm4SynthSpec, FmOperatorSpec, HumanizeSpec, LfoTarget,
    MasterBusSpec, MixerFxUnitSpec, MixerSendSpec, MusicAutomationLaneSpec, MusicChannelSpec,
    MusicInstrumentSpec, MusicMixerBusSpec, MusicMixerSpec, MusicPatternSpec,
    MusicPlaylistItemSpec, MusicSongSpec, NotePitch, PianoRollNoteSpec, PlaylistClipSpec,
    SamplerSpec, SamplerZoneSpec, SaturationMode, ScaleLock, ScaleLockSpec, ScaleMode,
    SidechainRouteSpec, SoundFontSpec, SubtractiveSynthSpec, SynthFilterType, SynthWaveform,
    TempoEvent, TempoPointSpec, TempoRamp, compact_music_schema_guide,
    starter_cyber_electronic_song,
};
pub use synth::{
    AdsrEnvelope, ChannelSynth, DrumSynth, Fm4Synth, SoundFontSynth, SubtractiveSynth,
    SynthAutomationState, WavSampler,
};
pub use theory::{
    ArpeggiatedNote, HumanizeResult, ParsedChord, TempoMap, arpeggiate, euclid, humanize_event,
    midi_to_freq_hz, midi_to_note_name, parse_chord_pitches, parse_chord_symbol, parse_pitch_class,
    parse_pitch_name, quantize_to_scale, resolve_pitch, scale_intervals,
};

/// Workspace version of `vmotion-music`.
pub const CRATE_VERSION: &str = env!("CARGO_PKG_VERSION");
