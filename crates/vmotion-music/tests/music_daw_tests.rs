//! Integration tests for schema, theory, deterministic synthesis, stems, triggers, and sidechain.

use std::collections::BTreeMap;
use std::path::PathBuf;
use vmotion_music::*;

fn temp_test_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir()
        .join("vmotion_music_tests")
        .join(format!("{name}_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    dir
}

#[test]
fn compact_schema_guide_and_skill_json_deserialize() {
    let guide = compact_music_schema_guide();
    let compact_str = serde_json::to_string(&guide).expect("serialize guide");
    assert!(
        compact_str.len() < 2500,
        "compact_music_schema_guide must be < 2.5 KB, got {} bytes",
        compact_str.len()
    );

    let starter = starter_cyber_electronic_song();
    let json = serde_json::to_string(&starter).expect("serialize starter");
    let decoded: MusicSongSpec = serde_json::from_str(&json).expect("deserialize starter");
    assert_eq!(starter, decoded);

    // Exact example from v2/skills/vmotion/SKILL.md must deserialize cleanly
    let skill_example = r#"{
      "version": 1, "title": "Neon Drive", "bpm": 128,
      "scale_lock": { "root": "A", "mode": "minor" },
      "channels": [
        { "id": "kick", "instrument": { "kind": "drum_synth", "voice": "kick", "punch": 0.9 }, "bus": "drums" },
        { "id": "bass", "instrument": { "kind": "fm4", "algorithm": 2, "operators": [
          { "ratio": 1, "level": 1.0, "adsr": { "attack_sec": 0.005, "decay_sec": 0.18, "sustain": 0.5, "release_sec": 0.08 } },
          { "ratio": 2, "level": 1.6, "adsr": { "attack_sec": 0.002, "decay_sec": 0.12, "sustain": 0.2, "release_sec": 0.05 } },
          { "ratio": 1, "level": 0.4, "adsr": { "attack_sec": 0.01, "decay_sec": 0.2, "sustain": 0.4, "release_sec": 0.08 } },
          { "ratio": 0.5, "level": 0.3, "adsr": { "attack_sec": 0.01, "decay_sec": 0.2, "sustain": 0.4, "release_sec": 0.08 } }
        ] }, "bus": "bass_bus" },
        { "id": "piano", "instrument": { "kind": "soundfont", "sf2_path": "assets/gm.sf2", "preset": 0 }, "bus": "music" }
      ],
      "patterns": {
        "groove": {
          "length_beats": 4,
          "drum_steps": { "kick": { "euclidean": { "pulses": 4, "steps": 16 } } },
          "chords": [{ "channel_id": "piano", "symbol": "Am9", "start_beat": 0, "duration_beats": 4, "arp_mode": "up" }]
        }
      },
      "playlist": [{ "pattern_id": "groove", "start_beat": 0, "repeats": 8 }],
      "mixer": {
        "buses": [
          { "id": "drums" },
          { "id": "bass_bus", "inserts": [{ "kind": "compressor", "threshold_db": -18, "ratio": 4, "sidechain_source": "kick" }] },
          { "id": "music", "inserts": [{ "kind": "fdn_reverb", "decay_sec": 2.0, "mix": 0.25 }] }
        ],
        "master": { "target_lufs": -14.0, "limiter_ceiling_dbtp": -1.0 }
      }
    }"#;
    let parsed: MusicSongSpec =
        serde_json::from_str(skill_example).expect("SKILL.md JSON example must parse");
    assert_eq!(parsed.channels.len(), 3);
    assert!(parsed.patterns.contains_key("groove"));

    // Array-form patterns also deserialize seamlessly
    let array_pat_json = r#"{
      "title": "Array Pats",
      "bpm": 120,
      "channels": [],
      "patterns": [{ "id": "p1", "length_beats": 4 }],
      "playlist": []
    }"#;
    let parsed_arr: MusicSongSpec = serde_json::from_str(array_pat_json).expect("array patterns");
    assert!(parsed_arr.patterns.contains_key("p1"));
}

#[test]
fn theory_chords_scales_arpeggiator_euclidean_and_humanize() {
    assert_eq!(parse_chord_pitches("Cmaj9", 4).unwrap(), vec![60, 64, 67, 71, 74]);
    assert_eq!(parse_chord_pitches("Am7", 4).unwrap(), vec![69, 72, 76, 79]);
    assert_eq!(parse_chord_pitches("F#m7b5", 4).unwrap(), vec![66, 69, 72, 76]);
    assert_eq!(parse_chord_pitches("Dsus4", 4).unwrap(), vec![62, 67, 69]);
    assert_eq!(parse_chord_pitches("Am7/G", 4).unwrap(), vec![67, 69, 72, 76, 79]);
    assert!(parse_chord_pitches("NotAChord999", 4).is_err());

    let c_maj = ScaleLock {
        root: "C".into(),
        mode: ScaleMode::Major,
    };
    assert_eq!(quantize_to_scale(60, &c_maj).unwrap(), 60);
    assert_eq!(quantize_to_scale(61, &c_maj).unwrap(), 60);
    let a_harm = ScaleLock {
        root: "A".into(),
        mode: ScaleMode::HarmonicMinor,
    };
    assert_eq!(quantize_to_scale(68, &a_harm).unwrap(), 68);
    let c_pent = ScaleLock {
        root: "C".into(),
        mode: ScaleMode::Pentatonic,
    };
    assert_eq!(quantize_to_scale(64, &c_pent).unwrap(), 63);
    let d_dorian = ScaleLock {
        root: "D".into(),
        mode: ScaleMode::Dorian,
    };
    assert_eq!(quantize_to_scale(71, &d_dorian).unwrap(), 71);
    let e_phrygian = ScaleLock {
        root: "E".into(),
        mode: ScaleMode::Phrygian,
    };
    assert_eq!(quantize_to_scale(65, &e_phrygian).unwrap(), 65);

    let triad = [60, 64, 67];
    let up = arpeggiate(&triad, 0.0, 1.0, 0.8, ArpMode::Up, 0.25, 1);
    assert_eq!(
        up.iter().map(|n| n.pitch).collect::<Vec<_>>(),
        vec![60, 64, 67, 60]
    );
    let down = arpeggiate(&triad, 0.0, 1.0, 0.8, ArpMode::Down, 0.25, 1);
    assert_eq!(
        down.iter().map(|n| n.pitch).collect::<Vec<_>>(),
        vec![67, 64, 60, 67]
    );
    let pp = arpeggiate(&triad, 0.0, 1.25, 0.8, ArpMode::PingPong, 0.25, 1);
    assert_eq!(
        pp.iter().map(|n| n.pitch).collect::<Vec<_>>(),
        vec![60, 64, 67, 64, 60]
    );
    let chord = arpeggiate(&triad, 0.0, 2.0, 0.8, ArpMode::Chord, 0.25, 1);
    assert_eq!(chord.len(), 3);
    assert!(chord.iter().all(|n| (n.duration_beats - 2.0).abs() < 1e-9));

    let four_floor = euclid(4, 16, 0);
    assert_eq!(four_floor.iter().filter(|&&b| b).count(), 4);
    assert_eq!(
        four_floor,
        vec![
            true, false, false, false, true, false, false, false, true, false, false, false, true,
            false, false, false
        ]
    );
    let tresillo = euclid(3, 8, 0);
    assert_eq!(
        tresillo,
        vec![true, false, false, true, false, false, true, false]
    );
    let rotated = euclid(4, 16, 2);
    assert!(rotated[2] && !rotated[0]);
    assert!(euclid(0, 8, 0).iter().all(|&b| !b));
    assert!(euclid(8, 8, 0).iter().all(|&b| b));
    assert!(euclid(3, 0, 0).is_empty());

    let h1 = humanize_event(42, 7, 0.8, 5.0, 0.08);
    let h2 = humanize_event(42, 7, 0.8, 5.0, 0.08);
    let h3 = humanize_event(99, 7, 0.8, 5.0, 0.08);
    assert_eq!(h1, h2);
    assert_ne!(h1, h3);
    assert!(h1.timing_offset_ms.abs() <= 5.0);
    assert!((h1.velocity - 0.8).abs() <= 0.08 + 1e-5);

    let tm = TempoMap::new(
        120.0,
        &[
            TempoEvent {
                beat: 0.0,
                bpm: 120.0,
                ramp: TempoRamp::Linear,
            },
            TempoEvent {
                beat: 4.0,
                bpm: 240.0,
                ramp: TempoRamp::Step,
            },
        ],
    )
    .unwrap();
    let expected_sec = 2.0 * 2.0f64.ln();
    assert!((tm.beat_to_seconds(4.0) - expected_sec).abs() < 1e-9);
    assert!((tm.beat_to_seconds(8.0) - (expected_sec + 1.0)).abs() < 1e-9);
}

#[test]
fn starter_song_synthesis_is_bit_exact_deterministic_and_aligned_with_triggers() {
    let song = starter_cyber_electronic_song();
    let dir = temp_test_dir("starter_det");

    let run1 = render_song(&song, &dir, 48_000).expect("render starter #1");
    let run2 = render_song(&song, &dir, 48_000).expect("render starter #2");

    assert_eq!(run1.master.samples.len(), run2.master.samples.len());
    for (idx, (&a, &b)) in run1
        .master
        .samples
        .iter()
        .zip(run2.master.samples.iter())
        .enumerate()
    {
        assert_eq!(
            a.to_bits(),
            b.to_bits(),
            "nondeterminism detected at sample {idx}: {a} vs {b}"
        );
    }

    let rms = (run1.master.samples.iter().map(|s| s * s).sum::<f32>()
        / run1.master.samples.len().max(1) as f32)
        .sqrt();
    assert!(rms > 0.08, "expected energetic mixdown, got RMS={rms}");
    assert!(
        (run1.loudness.post_lufs - (-14.0)).abs() < 2.0,
        "expected post_lufs near -14.0, got {}",
        run1.loudness.post_lufs
    );
    assert!(
        run1.loudness.true_peak <= 0.90,
        "limiter ceiling must cap true peak near -1 dBTP (0.891), got {}",
        run1.loudness.true_peak
    );

    assert_eq!(run1.stems.len(), 6);
    for (id, stem) in &run1.stems {
        let stem_rms = (stem.samples.iter().map(|s| s * s).sum::<f32>()
            / stem.samples.len().max(1) as f32)
            .sqrt();
        assert!(stem_rms > 1e-3, "stem '{id}' should not be silent");
    }
    let stem_dir = dir.join("stems");
    let written = run1.write_stems_wav(&stem_dir).expect("write stems wav");
    assert_eq!(written.len(), 6);
    for p in &written {
        let meta = std::fs::metadata(p).expect("stem wav exists");
        assert!(meta.len() > 1000, "stem wav too small: {}", p.display());
    }

    let f0 = run1.triggers.frame_at(0).expect("frame 0");
    assert!(f0.kick > 0.85, "kick gate should fire at beat 0: {}", f0.kick);
    assert_eq!(f0.chord_symbol.as_deref(), Some("Am9"));
    assert_eq!(f0.bass_note, Some(33));
    assert_eq!(f0.lead_note, Some(69));

    let beat1_sec = 60.0 / 128.0;
    let f_beat1 = run1.triggers.at_seconds(beat1_sec).expect("beat 1 frame");
    assert!(
        f_beat1.snare > 0.7 || run1.triggers.at_seconds(beat1_sec + 0.016).unwrap().snare > 0.7,
        "snare gate should fire at beat 1"
    );

    let f_beat4 = run1
        .triggers
        .at_seconds(4.0 * 60.0 / 128.0 + 0.05)
        .expect("beat 4");
    assert_eq!(f_beat4.chord_symbol.as_deref(), Some("Fmaj7"));
    let f_beat8 = run1
        .triggers
        .at_seconds(8.0 * 60.0 / 128.0 + 0.05)
        .expect("beat 8");
    assert_eq!(f_beat8.chord_symbol.as_deref(), Some("Cmaj9"));

    let max_sc = run1
        .triggers
        .frames
        .iter()
        .map(|f| f.sidechain)
        .fold(0.0f32, f32::max);
    assert!(
        max_sc > 0.15,
        "expected strong sidechain ducking trigger envelope, got {max_sc}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn linear_stems_sum_cleanly_to_master() {
    let mut patterns = BTreeMap::new();
    patterns.insert(
        "p".into(),
        MusicPatternSpec {
            id: Some("p".into()),
            length_beats: 4.0,
            steps_per_beat: 4,
            notes: vec![
                PianoRollNoteSpec {
                    channel_id: "lead".into(),
                    pitch: NotePitch::Name("C4".into()),
                    start_beat: 0.0,
                    duration_beats: 2.0,
                    velocity: 0.5,
                    slide: false,
                    slide_to: None,
                    pan: -0.25,
                    micro_timing_ms: 0.0,
                },
                PianoRollNoteSpec {
                    channel_id: "bass".into(),
                    pitch: NotePitch::Name("C2".into()),
                    start_beat: 0.0,
                    duration_beats: 2.0,
                    velocity: 0.5,
                    slide: false,
                    slide_to: None,
                    pan: 0.25,
                    micro_timing_ms: 0.0,
                },
            ],
            chords: Vec::new(),
            drum_steps: BTreeMap::new(),
            humanize: None,
        },
    );

    let song = MusicSongSpec {
        version: 1,
        title: "Linear Stem Check".into(),
        bpm: 120.0,
        tempo_map: Vec::new(),
        time_signature: [4, 4],
        scale_lock: None,
        seed: 7,
        sample_rate: 48_000,
        channels: vec![
            MusicChannelSpec {
                id: "lead".into(),
                name: None,
                instrument: MusicInstrumentSpec::Subtractive(SubtractiveSynthSpec {
                    osc1_wave: SynthWaveform::Sine,
                    cutoff_hz: 12000.0,
                    ..Default::default()
                }),
                bus: "master".into(),
                gain_db: -6.0,
                pan: 0.0,
                muted: false,
                solo: false,
            },
            MusicChannelSpec {
                id: "bass".into(),
                name: None,
                instrument: MusicInstrumentSpec::Subtractive(SubtractiveSynthSpec {
                    osc1_wave: SynthWaveform::Triangle,
                    cutoff_hz: 8000.0,
                    ..Default::default()
                }),
                bus: "master".into(),
                gain_db: -6.0,
                pan: 0.0,
                muted: false,
                solo: false,
            },
        ],
        patterns,
        playlist: vec![MusicPlaylistItemSpec {
            pattern_id: "p".into(),
            start_beat: 0.0,
            repeats: 1,
            transpose_semitones: 0,
            gain_db: 0.0,
            muted: false,
        }],
        automation: Vec::new(),
        mixer: MusicMixerSpec {
            buses: Vec::new(),
            sidechains: Vec::new(),
            master: MasterBusSpec {
                gain_db: 0.0,
                inserts: Vec::new(),
                limiter_ceiling_dbtp: 0.0,
                target_lufs: None,
            },
        },
    };

    let rendered = render_song(&song, ".", 48_000).expect("render linear");
    let lead = &rendered.stems["lead"].samples;
    let bass = &rendered.stems["bass"].samples;
    let mut max_err = 0.0f32;
    for i in 0..rendered.master.samples.len() {
        let sum = lead[i] + bass[i];
        max_err = max_err.max((sum - rendered.master.samples[i]).abs());
    }
    assert!(
        max_err < 1e-5,
        "linear stems must sum identically to master, got max_err={max_err}"
    );
}

#[test]
fn sidechain_ducking_reduces_pad_rms_during_kick_hits() {
    let build_song = |enable_sidechain: bool| -> MusicSongSpec {
        let mut drum_steps = BTreeMap::new();
        drum_steps.insert(
            "kick".into(),
            DrumTrackPatternSpec::Steps(
                [
                    1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
                ]
                .into_iter()
                .map(DrumStepEntry::Velocity)
                .collect(),
            ),
        );
        let mut patterns = BTreeMap::new();
        patterns.insert(
            "sc_pat".into(),
            MusicPatternSpec {
                id: Some("sc_pat".into()),
                length_beats: 4.0,
                steps_per_beat: 4,
                notes: vec![PianoRollNoteSpec {
                    channel_id: "pad".into(),
                    pitch: NotePitch::Name("A3".into()),
                    start_beat: 0.0,
                    duration_beats: 4.0,
                    velocity: 0.9,
                    slide: false,
                    slide_to: None,
                    pan: 0.0,
                    micro_timing_ms: 0.0,
                }],
                chords: Vec::new(),
                drum_steps,
                humanize: None,
            },
        );
        let pad_inserts = if enable_sidechain {
            vec![MixerFxUnitSpec::Compressor {
                threshold_db: -30.0,
                ratio: 10.0,
                attack_ms: 1.5,
                release_ms: 120.0,
                makeup_db: 0.0,
                sidechain_source: Some("kick".into()),
            }]
        } else {
            Vec::new()
        };
        MusicSongSpec {
            version: 1,
            title: "Sidechain Test".into(),
            bpm: 120.0,
            tempo_map: Vec::new(),
            time_signature: [4, 4],
            scale_lock: None,
            seed: 1,
            sample_rate: 48_000,
            channels: vec![
                MusicChannelSpec {
                    id: "kick".into(),
                    name: None,
                    instrument: MusicInstrumentSpec::DrumSynth(DrumSynthSpec {
                        voice: DrumVoiceKind::Kick,
                        tune_hz: Some(50.0),
                        decay_sec: Some(0.25),
                        punch: 0.9,
                        tone: 0.5,
                        drive: 0.2,
                    }),
                    bus: "kick_bus".into(),
                    gain_db: 0.0,
                    pan: 0.0,
                    muted: false,
                    solo: false,
                },
                MusicChannelSpec {
                    id: "pad".into(),
                    name: None,
                    instrument: MusicInstrumentSpec::Subtractive(SubtractiveSynthSpec {
                        osc1_wave: SynthWaveform::Sine,
                        cutoff_hz: 10000.0,
                        amp_adsr: AdsrSpec {
                            attack_sec: 0.002,
                            decay_sec: 0.01,
                            sustain: 1.0,
                            release_sec: 0.05,
                        },
                        ..Default::default()
                    }),
                    bus: "pad_bus".into(),
                    gain_db: -3.0,
                    pan: 0.0,
                    muted: false,
                    solo: false,
                },
            ],
            patterns,
            playlist: vec![MusicPlaylistItemSpec {
                pattern_id: "sc_pat".into(),
                start_beat: 0.0,
                repeats: 1,
                transpose_semitones: 0,
                gain_db: 0.0,
                muted: false,
            }],
            automation: Vec::new(),
            mixer: MusicMixerSpec {
                buses: vec![
                    MusicMixerBusSpec {
                        id: "kick_bus".into(),
                        name: None,
                        gain_db: 0.0,
                        pan: 0.0,
                        muted: true,
                        solo: false,
                        inserts: Vec::new(),
                        sends: Vec::new(),
                    },
                    MusicMixerBusSpec {
                        id: "pad_bus".into(),
                        name: None,
                        gain_db: 0.0,
                        pan: 0.0,
                        muted: false,
                        solo: false,
                        inserts: pad_inserts,
                        sends: Vec::new(),
                    },
                ],
                sidechains: Vec::new(),
                master: MasterBusSpec {
                    gain_db: 0.0,
                    inserts: Vec::new(),
                    limiter_ceiling_dbtp: 0.0,
                    target_lufs: None,
                },
            },
        }
    };

    let dry = render_song(&build_song(false), ".", 48_000).expect("render dry");
    let ducked = render_song(&build_song(true), ".", 48_000).expect("render ducked");

    let window_rms = |samples: &[f32], t0: f64, t1: f64| -> f32 {
        let s0 = (t0 * 48_000.0) as usize;
        let s1 = (t1 * 48_000.0) as usize;
        let slice = &samples[s0 * 2..s1 * 2];
        (slice.iter().map(|v| v * v).sum::<f32>() / slice.len() as f32).sqrt()
    };

    let dry_hit = window_rms(&dry.master.samples, 1.01, 1.09);
    let ducked_hit = window_rms(&ducked.master.samples, 1.01, 1.09);
    let ducked_between = window_rms(&ducked.master.samples, 0.70, 0.90);

    assert!(
        ducked_hit < dry_hit * 0.5,
        "sidechain must reduce pad RMS >50% during kick hit (dry={dry_hit}, ducked={ducked_hit})"
    );
    assert!(
        ducked_between > ducked_hit * 1.6,
        "pad must recover cleanly between kick hits (hit={ducked_hit}, between={ducked_between})"
    );
}

#[test]
fn invalid_inputs_return_structured_errors_without_panicking() {
    let mut bad_bpm = starter_cyber_electronic_song();
    bad_bpm.bpm = 0.0;
    assert!(matches!(
        render_song(&bad_bpm, ".", 48_000),
        Err(MusicError::InvalidSpec(_))
    ));

    let mut bad_sr = starter_cyber_electronic_song();
    bad_sr.sample_rate = 100;
    assert!(matches!(
        render_song(&bad_sr, ".", 100),
        Err(MusicError::InvalidSpec(_))
    ));

    let mut missing_pat = starter_cyber_electronic_song();
    missing_pat.playlist[0].pattern_id = "missing_pat".into();
    assert!(matches!(
        render_song(&missing_pat, ".", 48_000),
        Err(MusicError::UnknownPattern(_))
    ));

    let mut missing_ch = starter_cyber_electronic_song();
    missing_ch.channels.retain(|c| c.id != "bass");
    assert!(matches!(
        render_song(&missing_ch, ".", 48_000),
        Err(MusicError::UnknownChannel(_))
    ));

    assert!(matches!(
        import_midi_bytes(b"NOT_MIDI"),
        Err(MusicError::Midi(_))
    ));
    assert!(matches!(
        parse_pitch_name("Z99"),
        Err(MusicError::InvalidPitch(_))
    ));
}
