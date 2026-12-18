//! Compact AI schema reference guide and starter cyber-electronic preset song.

use crate::schema::{
    ArpMode, AutomationEasing, AutomationPointSpec, ChordEventSpec, DrumStepEntry,
    DrumTrackPatternSpec, EuclideanRhythmSpec, HumanizeSpec, MusicAutomationLaneSpec,
    MusicChannelSpec, MusicPatternSpec, MusicPlaylistItemSpec, MusicSongSpec, NotePitch,
    PianoRollNoteSpec, ScaleLock, ScaleMode,
};
use crate::schema_instruments::{
    AdsrSpec, DrumSynthSpec, DrumVoiceKind, Fm4SynthSpec, FmOperatorSpec, LfoTarget,
    MusicInstrumentSpec, SubtractiveSynthSpec, SynthFilterType, SynthWaveform,
};
use crate::schema_mixer::{
    EqBandSpec, EqBandType, MasterBusSpec, MixerFxUnitSpec, MixerSendSpec, MusicMixerBusSpec,
    MusicMixerSpec, SaturationMode,
};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// Compact AI schema guide for `schema_reference(topic="music")` (guaranteed `< 2.5 KB`).
pub fn compact_music_schema_guide() -> Value {
    json!({
        "format": ".vmmusic.json (MusicSongSpec v1)",
        "top_level": {
            "title": "string",
            "bpm": "number (default 128)",
            "tempo_map": "[{beat,bpm,ramp:'step'|'linear'}]",
            "time_signature": "[4,4]",
            "scale_lock": "{root:'A',mode:'major|minor|dorian|phrygian|lydian|mixolydian|harmonic_minor|pentatonic|pentatonic_major|hirajoshi'}",
            "seed": "u64 (deterministic)",
            "channels": "[{id,instrument,bus?,gain_db?,pan?,muted?,solo?}]",
            "patterns": "{pattern_id:{length_beats,steps_per_beat?,notes?,chords?,drum_steps?,humanize?}}",
            "playlist": "[{pattern_id,start_beat,repeats?,transpose_semitones?,gain_db?,muted?}]",
            "automation": "[{target:'ch_or_bus.param',points:[{beat,value,ease?}]}]",
            "mixer": "{buses:[{id,gain_db?,pan?,inserts?,sends?}],sidechains?:[{source_channel,target_channel,threshold_db?,ratio?}],master:{target_lufs:-14,limiter_ceiling_dbtp:-1}}"
        },
        "instruments": {
            "subtractive|wavetable": "osc1_wave(sine|triangle|saw|square|pulse|noise|supersaw|wavetable),osc2_wave?,osc2_semitones?,osc2_mix?,sub_osc_mix?,unison_voices(1..7),unison_detune_cents,stereo_spread,filter_type(ladder_4p|svf_lp|svf_bp|svf_hp),cutoff_hz,resonance,filter_env_amount_hz,amp_adsr,filter_adsr?,lfo_rate_hz?,lfo_target?,lfo_depth?,glide_sec?",
            "fm4": "algorithm(1..6),operators:[4x {ratio,level,detune_cents?,feedback?,adsr}],glide_sec?",
            "drum_synth": "voice(kick|snare|clap|closed_hat|open_hat|rim|tom),tune_hz?,decay_sec?,punch?,tone?,drive?",
            "sampler": "wav_path,root_note?,pitch_semitones?,loop_start_sample?,loop_end_sample?,adsr?,zones?",
            "soundfont": "sf2_path,bank?,preset"
        },
        "pattern_events": {
            "note": "{channel_id,pitch:'C4'|60,start_beat,duration_beats,velocity?,slide?,slide_to?,pan?,micro_timing_ms?}",
            "chord": "{channel_id,symbol:'Am9'|'Cmaj9'|'F#m7b5',octave?,start_beat,duration_beats,arp_mode:'chord|up|down|ping_pong',arp_step_beats?}",
            "drum_steps": "{channel_id:[1,0,0.8,...]|{euclidean:{pulses,steps,rotation?,velocity?}}}"
        },
        "mixer_fx": [
            "eq_4band{bands:[{freq_hz,gain_db,q,type}]}",
            "compressor{threshold_db,ratio,attack_ms,release_ms,makeup_db,sidechain_source?}",
            "beat_delay{sync_beats,feedback,ping_pong,high_cut_hz,mix}",
            "fdn_reverb{decay_sec,damping,pre_delay_ms,mix}",
            "chorus|flanger|phaser",
            "saturation{mode,drive,mix}",
            "bitcrusher{bits,downsample,mix}",
            "stereo_width{width}"
        ],
        "outputs": "master AudioTrack (-14 LUFS), per-channel stems WAV, MusicTriggerTrack (kick/snare/hat/notes/sidechain), bidirectional .mid"
    })
}

/// Starter 4-bar cyber-electronic song featuring 808/909 drums, 4-Op FM bass,
/// 5-voice unison wavetable lead with filter automation, and sidechained pad.
pub fn starter_cyber_electronic_song() -> MusicSongSpec {
    let fm_bass_ops = [
        FmOperatorSpec {
            ratio: 1.0,
            level: 1.0,
            detune_cents: 0.0,
            feedback: 0.08,
            adsr: AdsrSpec {
                attack_sec: 0.004,
                decay_sec: 0.18,
                sustain: 0.62,
                release_sec: 0.06,
            },
        },
        FmOperatorSpec {
            ratio: 2.0,
            level: 2.1,
            detune_cents: 3.0,
            feedback: 0.18,
            adsr: AdsrSpec {
                attack_sec: 0.002,
                decay_sec: 0.11,
                sustain: 0.25,
                release_sec: 0.04,
            },
        },
        FmOperatorSpec {
            ratio: 1.0,
            level: 0.9,
            detune_cents: -4.0,
            feedback: 0.0,
            adsr: AdsrSpec {
                attack_sec: 0.005,
                decay_sec: 0.15,
                sustain: 0.35,
                release_sec: 0.05,
            },
        },
        FmOperatorSpec {
            ratio: 0.5,
            level: 0.65,
            detune_cents: 0.0,
            feedback: 0.12,
            adsr: AdsrSpec {
                attack_sec: 0.003,
                decay_sec: 0.22,
                sustain: 0.45,
                release_sec: 0.07,
            },
        },
    ];

    let channels = vec![
        MusicChannelSpec {
            id: "kick".into(),
            name: Some("808/909 Cyber Kick".into()),
            instrument: MusicInstrumentSpec::DrumSynth(DrumSynthSpec {
                voice: DrumVoiceKind::Kick,
                tune_hz: Some(48.0),
                decay_sec: Some(0.32),
                punch: 0.92,
                tone: 0.45,
                drive: 0.25,
            }),
            bus: "drums".into(),
            gain_db: 1.5,
            pan: 0.0,
            muted: false,
            solo: false,
        },
        MusicChannelSpec {
            id: "snare".into(),
            name: Some("909 Snare".into()),
            instrument: MusicInstrumentSpec::DrumSynth(DrumSynthSpec {
                voice: DrumVoiceKind::Snare,
                tune_hz: Some(195.0),
                decay_sec: Some(0.22),
                punch: 0.8,
                tone: 0.68,
                drive: 0.18,
            }),
            bus: "drums".into(),
            gain_db: -1.5,
            pan: 0.0,
            muted: false,
            solo: false,
        },
        MusicChannelSpec {
            id: "hat".into(),
            name: Some("808 Closed Hat".into()),
            instrument: MusicInstrumentSpec::DrumSynth(DrumSynthSpec {
                voice: DrumVoiceKind::ClosedHat,
                tune_hz: Some(1.0),
                decay_sec: Some(0.055),
                punch: 0.6,
                tone: 0.75,
                drive: 0.08,
            }),
            bus: "drums".into(),
            gain_db: -6.0,
            pan: 0.12,
            muted: false,
            solo: false,
        },
        MusicChannelSpec {
            id: "bass".into(),
            name: Some("4-Op FM Cyber Bass".into()),
            instrument: MusicInstrumentSpec::Fm4(Fm4SynthSpec {
                algorithm: 2,
                operators: fm_bass_ops,
                glide_sec: 0.035,
            }),
            bus: "bass_bus".into(),
            gain_db: -1.0,
            pan: 0.0,
            muted: false,
            solo: false,
        },
        MusicChannelSpec {
            id: "lead".into(),
            name: Some("Unison Wavetable Lead".into()),
            instrument: MusicInstrumentSpec::Wavetable(SubtractiveSynthSpec {
                osc1_wave: SynthWaveform::Wavetable,
                osc2_wave: Some(SynthWaveform::Saw),
                osc2_semitones: 12.0,
                osc2_mix: 0.28,
                sub_osc_mix: 0.15,
                wavetable_pos: 0.42,
                unison_voices: 5,
                unison_detune_cents: 16.0,
                stereo_spread: 0.72,
                filter_type: SynthFilterType::Ladder4p,
                cutoff_hz: 1850.0,
                resonance: 0.34,
                filter_env_amount_hz: 2400.0,
                amp_adsr: AdsrSpec {
                    attack_sec: 0.008,
                    decay_sec: 0.18,
                    sustain: 0.58,
                    release_sec: 0.16,
                },
                filter_adsr: Some(AdsrSpec {
                    attack_sec: 0.005,
                    decay_sec: 0.22,
                    sustain: 0.30,
                    release_sec: 0.18,
                }),
                lfo_rate_hz: 5.5,
                lfo_target: LfoTarget::Pitch,
                lfo_depth: 0.08,
                glide_sec: 0.04,
            }),
            bus: "lead_bus".into(),
            gain_db: -3.5,
            pan: 0.0,
            muted: false,
            solo: false,
        },
        MusicChannelSpec {
            id: "pad".into(),
            name: Some("Sidechained Neon Pad".into()),
            instrument: MusicInstrumentSpec::Subtractive(SubtractiveSynthSpec {
                osc1_wave: SynthWaveform::Supersaw,
                osc2_wave: Some(SynthWaveform::Triangle),
                osc2_semitones: 0.0,
                osc2_mix: 0.35,
                sub_osc_mix: 0.12,
                wavetable_pos: 0.2,
                unison_voices: 3,
                unison_detune_cents: 14.0,
                stereo_spread: 0.85,
                filter_type: SynthFilterType::SvfLp,
                cutoff_hz: 2200.0,
                resonance: 0.22,
                filter_env_amount_hz: 600.0,
                amp_adsr: AdsrSpec {
                    attack_sec: 0.08,
                    decay_sec: 0.35,
                    sustain: 0.82,
                    release_sec: 0.35,
                },
                filter_adsr: Some(AdsrSpec {
                    attack_sec: 0.15,
                    decay_sec: 0.5,
                    sustain: 0.55,
                    release_sec: 0.4,
                }),
                lfo_rate_hz: 0.65,
                lfo_target: LfoTarget::Cutoff,
                lfo_depth: 320.0,
                glide_sec: 0.0,
            }),
            bus: "pad_bus".into(),
            gain_db: -4.5,
            pan: 0.0,
            muted: false,
            solo: false,
        },
    ];

    let mut drum_steps = BTreeMap::new();
    drum_steps.insert(
        "kick".into(),
        DrumTrackPatternSpec::Euclidean {
            euclidean: EuclideanRhythmSpec {
                pulses: 4,
                steps: 16,
                rotation: 0,
                velocity: 1.0,
            },
        },
    );
    drum_steps.insert(
        "snare".into(),
        DrumTrackPatternSpec::Steps(
            [
                0.0, 0.0, 0.0, 0.0, 0.92, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.95, 0.0, 0.0, 0.28,
            ]
            .into_iter()
            .map(DrumStepEntry::Velocity)
            .collect(),
        ),
    );
    drum_steps.insert(
        "hat".into(),
        DrumTrackPatternSpec::Steps(
            [
                0.45, 0.25, 0.85, 0.3, 0.45, 0.25, 0.85, 0.35, 0.45, 0.25, 0.88, 0.3, 0.48, 0.28,
                0.9, 0.4,
            ]
            .into_iter()
            .map(DrumStepEntry::Velocity)
            .collect(),
        ),
    );

    let pattern_a = MusicPatternSpec {
        id: Some("cyber_a".into()),
        length_beats: 8.0,
        steps_per_beat: 4,
        notes: vec![
            mk_note("bass", "A1", 0.0, 0.75, 0.95, false),
            mk_note("bass", "A1", 1.0, 0.75, 0.85, false),
            mk_note("bass", "C2", 2.0, 0.75, 0.9, false),
            mk_note("bass", "E2", 3.0, 0.75, 0.88, true),
            mk_note("bass", "F1", 4.0, 0.75, 0.95, false),
            mk_note("bass", "F1", 5.0, 0.75, 0.85, false),
            mk_note("bass", "G1", 6.0, 0.75, 0.9, false),
            mk_note("bass", "G1", 7.0, 0.75, 0.88, true),
            mk_note("lead", "A4", 0.0, 0.5, 0.9, false),
            mk_note("lead", "C5", 0.75, 0.5, 0.86, false),
            mk_note("lead", "E5", 1.5, 0.75, 0.92, false),
            mk_note("lead", "D5", 2.5, 0.5, 0.84, true),
            mk_note("lead", "C5", 3.25, 0.5, 0.82, false),
            mk_note("lead", "A4", 4.0, 0.75, 0.9, false),
            mk_note("lead", "G4", 5.0, 0.5, 0.82, false),
            mk_note("lead", "A4", 5.75, 0.5, 0.88, false),
            mk_note("lead", "B4", 6.5, 0.5, 0.9, true),
            mk_note("lead", "C5", 7.25, 0.5, 0.92, false),
        ],
        chords: vec![
            mk_chord("pad", "Am9", 3, 0.0, 4.0, 0.78),
            mk_chord("pad", "Fmaj7", 3, 4.0, 4.0, 0.76),
        ],
        drum_steps: drum_steps.clone(),
        humanize: Some(HumanizeSpec {
            timing_ms: 3.0,
            velocity_jitter: 0.04,
            seed: Some(2026),
        }),
    };

    let pattern_b = MusicPatternSpec {
        id: Some("cyber_b".into()),
        length_beats: 8.0,
        steps_per_beat: 4,
        notes: vec![
            mk_note("bass", "C2", 0.0, 0.75, 0.95, false),
            mk_note("bass", "C2", 1.0, 0.75, 0.86, false),
            mk_note("bass", "D2", 2.0, 0.75, 0.9, false),
            mk_note("bass", "E2", 3.0, 0.75, 0.9, true),
            mk_note("bass", "E1", 4.0, 0.75, 0.95, false),
            mk_note("bass", "G1", 5.0, 0.75, 0.88, false),
            mk_note("bass", "A1", 6.0, 0.75, 0.9, false),
            mk_note("bass", "G1", 7.0, 0.75, 0.88, true),
            mk_note("lead", "E5", 0.0, 0.75, 0.95, false),
            mk_note("lead", "G5", 1.0, 0.5, 0.92, false),
            mk_note("lead", "E5", 1.75, 0.5, 0.88, false),
            mk_note("lead", "D5", 2.5, 0.75, 0.86, true),
            mk_note("lead", "C5", 3.5, 0.5, 0.84, false),
            mk_note("lead", "B4", 4.0, 0.75, 0.9, false),
            mk_note("lead", "D5", 5.0, 0.5, 0.88, false),
            mk_note("lead", "E5", 5.75, 0.75, 0.94, false),
            mk_note("lead", "A5", 6.75, 1.0, 0.96, true),
        ],
        chords: vec![
            mk_chord("pad", "Cmaj9", 3, 0.0, 4.0, 0.8),
            mk_chord("pad", "Em7", 3, 4.0, 4.0, 0.78),
        ],
        drum_steps,
        humanize: Some(HumanizeSpec {
            timing_ms: 2.5,
            velocity_jitter: 0.04,
            seed: Some(2027),
        }),
    };

    let mut patterns = BTreeMap::new();
    patterns.insert("cyber_a".into(), pattern_a);
    patterns.insert("cyber_b".into(), pattern_b);

    MusicSongSpec {
        version: 1,
        title: "Cyber Electronic Starter".into(),
        bpm: 128.0,
        tempo_map: Vec::new(),
        time_signature: [4, 4],
        scale_lock: Some(ScaleLock {
            root: "A".into(),
            mode: ScaleMode::Minor,
        }),
        seed: 2026,
        sample_rate: 48_000,
        channels,
        patterns,
        playlist: vec![
            MusicPlaylistItemSpec {
                pattern_id: "cyber_a".into(),
                start_beat: 0.0,
                repeats: 1,
                transpose_semitones: 0,
                gain_db: 0.0,
                muted: false,
            },
            MusicPlaylistItemSpec {
                pattern_id: "cyber_b".into(),
                start_beat: 8.0,
                repeats: 1,
                transpose_semitones: 0,
                gain_db: 0.0,
                muted: false,
            },
        ],
        automation: vec![MusicAutomationLaneSpec {
            target: "lead.cutoff_hz".into(),
            points: vec![
                AutomationPointSpec {
                    beat: 0.0,
                    value: 950.0,
                    ease: AutomationEasing::EaseInOutCubic,
                },
                AutomationPointSpec {
                    beat: 8.0,
                    value: 3400.0,
                    ease: AutomationEasing::Linear,
                },
                AutomationPointSpec {
                    beat: 16.0,
                    value: 5200.0,
                    ease: AutomationEasing::Linear,
                },
            ],
        }],
        mixer: starter_mixer(),
    }
}

fn starter_mixer() -> MusicMixerSpec {
    MusicMixerSpec {
        buses: vec![
            MusicMixerBusSpec {
                id: "drums".into(),
                name: Some("Drums Bus".into()),
                gain_db: 0.0,
                pan: 0.0,
                muted: false,
                solo: false,
                inserts: vec![
                    MixerFxUnitSpec::Eq4band {
                        bands: vec![
                            EqBandSpec {
                                freq_hz: 60.0,
                                gain_db: 2.0,
                                q: 0.8,
                                band_type: EqBandType::LowShelf,
                            },
                            EqBandSpec {
                                freq_hz: 9500.0,
                                gain_db: 1.5,
                                q: 0.7,
                                band_type: EqBandType::HighShelf,
                            },
                        ],
                    },
                    MixerFxUnitSpec::Saturation {
                        mode: SaturationMode::Tape,
                        drive: 1.35,
                        mix: 0.35,
                    },
                ],
                sends: vec![MixerSendSpec {
                    target_bus: "reverb_bus".into(),
                    gain_db: -18.0,
                }],
            },
            MusicMixerBusSpec {
                id: "bass_bus".into(),
                name: Some("FM Bass Bus".into()),
                gain_db: 0.0,
                pan: 0.0,
                muted: false,
                solo: false,
                inserts: vec![
                    MixerFxUnitSpec::Eq4band {
                        bands: vec![EqBandSpec {
                            freq_hz: 90.0,
                            gain_db: 1.5,
                            q: 1.0,
                            band_type: EqBandType::Peak,
                        }],
                    },
                    MixerFxUnitSpec::Compressor {
                        threshold_db: -22.0,
                        ratio: 6.0,
                        attack_ms: 2.5,
                        release_ms: 135.0,
                        makeup_db: 1.0,
                        sidechain_source: Some("kick".into()),
                    },
                ],
                sends: Vec::new(),
            },
            MusicMixerBusSpec {
                id: "lead_bus".into(),
                name: Some("Wavetable Lead Bus".into()),
                gain_db: 0.0,
                pan: 0.0,
                muted: false,
                solo: false,
                inserts: vec![MixerFxUnitSpec::Chorus {
                    rate_hz: 0.8,
                    depth_ms: 3.5,
                    mix: 0.25,
                }],
                sends: vec![
                    MixerSendSpec {
                        target_bus: "delay_bus".into(),
                        gain_db: -8.0,
                    },
                    MixerSendSpec {
                        target_bus: "reverb_bus".into(),
                        gain_db: -10.0,
                    },
                ],
            },
            MusicMixerBusSpec {
                id: "pad_bus".into(),
                name: Some("Sidechained Pad Bus".into()),
                gain_db: 0.0,
                pan: 0.0,
                muted: false,
                solo: false,
                inserts: vec![
                    MixerFxUnitSpec::Compressor {
                        threshold_db: -26.0,
                        ratio: 8.0,
                        attack_ms: 2.0,
                        release_ms: 160.0,
                        makeup_db: 0.0,
                        sidechain_source: Some("kick".into()),
                    },
                    MixerFxUnitSpec::StereoWidth { width: 1.35 },
                ],
                sends: vec![MixerSendSpec {
                    target_bus: "reverb_bus".into(),
                    gain_db: -7.5,
                }],
            },
            MusicMixerBusSpec {
                id: "delay_bus".into(),
                name: Some("Ping-Pong Delay Return".into()),
                gain_db: 0.0,
                pan: 0.0,
                muted: false,
                solo: false,
                inserts: vec![MixerFxUnitSpec::BeatDelay {
                    sync_beats: 0.75,
                    feedback: 0.38,
                    ping_pong: true,
                    high_cut_hz: 4800.0,
                    mix: 1.0,
                }],
                sends: Vec::new(),
            },
            MusicMixerBusSpec {
                id: "reverb_bus".into(),
                name: Some("FDN Hall Return".into()),
                gain_db: 0.0,
                pan: 0.0,
                muted: false,
                solo: false,
                inserts: vec![MixerFxUnitSpec::FdnReverb {
                    decay_sec: 2.1,
                    damping: 0.42,
                    pre_delay_ms: 18.0,
                    mix: 1.0,
                }],
                sends: Vec::new(),
            },
        ],
        sidechains: Vec::new(),
        master: MasterBusSpec {
            gain_db: 0.0,
            inserts: Vec::new(),
            limiter_ceiling_dbtp: -1.0,
            target_lufs: Some(-14.0),
        },
    }
}

fn mk_note(
    channel_id: &str,
    pitch: &str,
    start_beat: f64,
    duration_beats: f64,
    velocity: f32,
    slide: bool,
) -> PianoRollNoteSpec {
    PianoRollNoteSpec {
        channel_id: channel_id.into(),
        pitch: NotePitch::Name(pitch.into()),
        start_beat,
        duration_beats,
        velocity,
        slide,
        slide_to: None,
        pan: 0.0,
        micro_timing_ms: 0.0,
    }
}

fn mk_chord(
    channel_id: &str,
    symbol: &str,
    octave: i8,
    start_beat: f64,
    duration_beats: f64,
    velocity: f32,
) -> ChordEventSpec {
    ChordEventSpec {
        channel_id: channel_id.into(),
        symbol: symbol.into(),
        octave,
        start_beat,
        duration_beats,
        velocity,
        arp_mode: ArpMode::Chord,
        arp_step_beats: 0.25,
        arp_octaves: 1,
    }
}
