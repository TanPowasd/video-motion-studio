//! Integration tests for bidirectional MIDI roundtrip, WAV sampler, FM4/Drum/FX engines,
//! and SoundFont `.sf2` error handling + real `rustysynth` synthesis.

use std::collections::BTreeMap;
use std::path::PathBuf;
use vmotion_audio::AudioTrack;
use vmotion_core::Rational;
use vmotion_music::*;

fn temp_test_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir()
        .join("vmotion_music_tests")
        .join(format!("{name}_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    dir
}

#[test]
fn bidirectional_midi_roundtrip_preserves_bpm_tracks_notes_pitches_and_beats() {
    let starter = starter_cyber_electronic_song();
    let midi_bytes = export_midi_bytes(&starter).expect("export midi bytes");
    assert!(midi_bytes.starts_with(b"MThd"), "valid SMF header");

    let reimported = import_midi_bytes(&midi_bytes).expect("import midi bytes");
    assert!(
        (reimported.bpm - starter.bpm).abs() < 0.01,
        "BPM mismatch: expected {}, got {}",
        starter.bpm,
        reimported.bpm
    );
    assert_eq!(reimported.channels.len(), starter.channels.len());

    let orig_ids: Vec<&str> = starter.channels.iter().map(|c| c.id.as_str()).collect();
    let imp_ids: Vec<&str> = reimported.channels.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(orig_ids, imp_ids);

    // Export re-imported song back to MIDI and compare exact per-track note events
    let re_exported = export_midi_bytes(&reimported).expect("re-export midi");
    let smf1 = midly::Smf::parse(&midi_bytes).expect("parse smf1");
    let smf2 = midly::Smf::parse(&re_exported).expect("parse smf2");
    assert_eq!(smf1.tracks.len(), smf2.tracks.len());

    let extract_notes = |smf: &midly::Smf<'_>| -> Vec<Vec<(u8, u64)>> {
        smf.tracks
            .iter()
            .skip(1)
            .map(|tr| {
                let mut tick = 0u64;
                let mut out = Vec::new();
                for ev in tr {
                    tick += u64::from(ev.delta.as_int());
                    if let midly::TrackEventKind::Midi {
                        message: midly::MidiMessage::NoteOn { key, vel },
                        ..
                    } = ev.kind
                        && vel.as_int() > 0
                    {
                        out.push((key.as_int(), tick));
                    }
                }
                out
            })
            .collect()
    };

    let notes1 = extract_notes(&smf1);
    let notes2 = extract_notes(&smf2);
    assert_eq!(notes1.len(), 6);
    for (idx, (t1, t2)) in notes1.iter().zip(notes2.iter()).enumerate() {
        assert!(!t1.is_empty(), "track {idx} should contain notes");
        assert_eq!(t1, t2, "track {idx} note pitch/tick roundtrip mismatch");
    }

    // Verify file I/O roundtrip + direct audio rendering of imported MIDI
    let dir = temp_test_dir("midi_rt");
    let mid_path = dir.join("starter.mid");
    export_midi(&starter, &mid_path).expect("export midi file");
    let from_file = import_midi(&mid_path).expect("import midi file");
    let rendered = render_song_with_fps(&from_file, &dir, 24_000, Rational::FPS_30)
        .expect("render imported midi");
    let peak = rendered
        .master
        .samples
        .iter()
        .map(|s| s.abs())
        .fold(0.0f32, f32::max);
    assert!(peak > 0.1, "imported MIDI must synthesize audible audio");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn wav_sampler_all_drum_voices_fm_algorithms_and_fx_units() {
    let dir = temp_test_dir("sampler_fx");
    let wav_path = dir.join("tone_440.wav");
    let sr = 48_000u32;
    let frames = 12_000usize;
    let mut samples = Vec::with_capacity(frames * 2);
    for i in 0..frames {
        let s = (std::f32::consts::TAU * 440.0 * (i as f32 / sr as f32)).sin() * 0.7;
        samples.push(s);
        samples.push(s);
    }
    let src_track = AudioTrack {
        sample_rate: sr,
        channels: 2,
        samples,
    };
    src_track.write_wav_16bit(&wav_path).expect("write wav");

    let mut sampler = WavSampler::load(
        &SamplerSpec {
            wav_path: "tone_440.wav".into(),
            root_note: NotePitch::Name("A4".into()),
            pitch_semitones: 0.0,
            loop_start_sample: Some(1000),
            loop_end_sample: Some(8000),
            adsr: Some(AdsrSpec::default()),
            zones: Vec::new(),
        },
        &dir,
        sr,
    )
    .expect("load wav sampler");
    sampler.note_on(72, 0.9, 0.0);
    let mut energy = 0.0f32;
    for i in 0..20_000 {
        if i == 14_000 {
            sampler.note_off(72);
        }
        let (l, r) = sampler.next_sample();
        assert!(l.is_finite() && r.is_finite());
        energy += l * l + r * r;
    }
    assert!(energy > 10.0, "looped sampler must sustain cleanly");

    assert!(matches!(
        WavSampler::load(
            &SamplerSpec {
                wav_path: "does_not_exist.wav".into(),
                root_note: NotePitch::Midi(60),
                pitch_semitones: 0.0,
                loop_start_sample: None,
                loop_end_sample: None,
                adsr: None,
                zones: Vec::new(),
            },
            &dir,
            sr,
        ),
        Err(MusicError::SamplerLoad { .. })
    ));

    for voice in [
        DrumVoiceKind::Kick,
        DrumVoiceKind::Snare,
        DrumVoiceKind::Clap,
        DrumVoiceKind::ClosedHat,
        DrumVoiceKind::OpenHat,
        DrumVoiceKind::Rim,
        DrumVoiceKind::Tom,
    ] {
        let mut drum = DrumSynth::new(
            DrumSynthSpec {
                voice,
                tune_hz: None,
                decay_sec: None,
                punch: 0.8,
                tone: 0.6,
                drive: 0.2,
            },
            sr,
            42,
        );
        drum.trigger(0.95, 0.0);
        let mut e = 0.0f32;
        for _ in 0..4800 {
            let (l, r) = drum.next_sample();
            assert!(l.is_finite() && r.is_finite());
            e += l * l + r * r;
        }
        assert!(e > 1e-2, "drum voice {voice:?} was silent");
    }

    for alg in 1..=6u8 {
        let mut fm = Fm4Synth::new(
            Fm4SynthSpec {
                algorithm: alg,
                operators: [
                    FmOperatorSpec {
                        ratio: 1.0,
                        level: 1.0,
                        ..Default::default()
                    },
                    FmOperatorSpec {
                        ratio: 2.0,
                        level: 1.5,
                        feedback: 0.2,
                        ..Default::default()
                    },
                    FmOperatorSpec {
                        ratio: 3.0,
                        level: 1.0,
                        ..Default::default()
                    },
                    FmOperatorSpec {
                        ratio: 0.5,
                        level: 0.8,
                        feedback: 0.25,
                        ..Default::default()
                    },
                ],
                glide_sec: 0.02,
            },
            sr,
        );
        fm.note_on(60, 0.9, 0.0, false, Some(67), 0.1);
        let mut e = 0.0f32;
        for _ in 0..4800 {
            let (l, r) = fm.next_sample();
            assert!(l.is_finite() && r.is_finite());
            e += l * l + r * r;
        }
        assert!(e > 1e-2, "FM4 algorithm {alg} was silent");
    }

    let mut fx_buf = vec![0.0f32; 4096 * 2];
    for i in 0..4096 {
        let v = (std::f32::consts::TAU * 220.0 * (i as f32 / sr as f32)).sin() * 0.5;
        fx_buf[i * 2] = v;
        fx_buf[i * 2 + 1] = v * 0.8;
    }
    let sc = BTreeMap::new();
    for unit in [
        MixerFxUnitSpec::Flanger {
            rate_hz: 0.5,
            depth_ms: 2.5,
            feedback: 0.4,
            mix: 0.5,
        },
        MixerFxUnitSpec::Phaser {
            rate_hz: 0.7,
            stages: 4,
            feedback: 0.3,
            mix: 0.5,
        },
        MixerFxUnitSpec::Bitcrusher {
            bits: 8.0,
            downsample: 4,
            mix: 0.4,
        },
        MixerFxUnitSpec::Saturation {
            mode: SaturationMode::HardClip,
            drive: 2.5,
            mix: 0.5,
        },
        MixerFxUnitSpec::StereoWidth { width: 1.4 },
    ] {
        mixer_fx::apply_fx_unit(&mut fx_buf, &unit, &sc, 128.0, sr, None);
    }
    assert!(fx_buf.iter().all(|s| s.is_finite()));
    assert!(fx_buf.iter().any(|s| s.abs() > 0.05));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn soundfont_error_handling_and_real_synthetic_sf2_synthesis() {
    let dir = temp_test_dir("sf2_test");

    let missing = SoundFontSynth::load(
        &SoundFontSpec {
            sf2_path: "nonexistent.sf2".into(),
            bank: 0,
            preset: 0,
        },
        &dir,
        48_000,
    );
    assert!(matches!(missing, Err(MusicError::SoundFontLoad { .. })));

    let corrupt_path = dir.join("corrupt.sf2");
    std::fs::write(&corrupt_path, b"NOT_A_VALID_RIFF_SF2").expect("write corrupt");
    let corrupt = SoundFontSynth::load(
        &SoundFontSpec {
            sf2_path: "corrupt.sf2".into(),
            bank: 0,
            preset: 0,
        },
        &dir,
        48_000,
    );
    assert!(matches!(corrupt, Err(MusicError::SoundFontLoad { .. })));

    // Valid minimal synthetic SoundFont2 (.sf2) synthesizes deterministic audio via rustysynth
    let sf2_bytes = build_minimal_sine_sf2();
    let sf2_path = dir.join("mini_sine.sf2");
    std::fs::write(&sf2_path, sf2_bytes).expect("write minimal sf2");

    let mut patterns = BTreeMap::new();
    patterns.insert(
        "sf_pat".into(),
        MusicPatternSpec {
            id: Some("sf_pat".into()),
            length_beats: 2.0,
            steps_per_beat: 4,
            notes: vec![PianoRollNoteSpec {
                channel_id: "sf_piano".into(),
                pitch: NotePitch::Name("C4".into()),
                start_beat: 0.0,
                duration_beats: 1.5,
                velocity: 0.9,
                slide: false,
                slide_to: None,
                pan: 0.0,
                micro_timing_ms: 0.0,
            }],
            chords: Vec::new(),
            drum_steps: BTreeMap::new(),
            humanize: None,
        },
    );
    let song = MusicSongSpec {
        version: 1,
        title: "SF2 Synth Test".into(),
        bpm: 120.0,
        tempo_map: Vec::new(),
        time_signature: [4, 4],
        scale_lock: None,
        seed: 77,
        sample_rate: 48_000,
        channels: vec![MusicChannelSpec {
            id: "sf_piano".into(),
            name: Some("Mini Sine SF2".into()),
            instrument: MusicInstrumentSpec::Soundfont(SoundFontSpec {
                sf2_path: "mini_sine.sf2".into(),
                bank: 0,
                preset: 0,
            }),
            bus: "master".into(),
            gain_db: 0.0,
            pan: 0.0,
            muted: false,
            solo: false,
        }],
        patterns,
        playlist: vec![MusicPlaylistItemSpec {
            pattern_id: "sf_pat".into(),
            start_beat: 0.0,
            repeats: 1,
            transpose_semitones: 0,
            gain_db: 0.0,
            muted: false,
        }],
        automation: Vec::new(),
        mixer: MusicMixerSpec::default(),
    };

    let r1 = render_song(&song, &dir, 48_000).expect("render sf2 #1");
    let r2 = render_song(&song, &dir, 48_000).expect("render sf2 #2");
    assert_eq!(r1.master.samples, r2.master.samples, "SF2 must be deterministic");
    let peak = r1
        .master
        .samples
        .iter()
        .map(|s| s.abs())
        .fold(0.0f32, f32::max);
    assert!(peak > 0.1, "SF2 synth must produce audible signal, peak={peak}");

    let _ = std::fs::remove_dir_all(&dir);
}

/// Construct a spec-compliant minimal RIFF `sfbk` SoundFont 2 file containing a looped
/// 440 Hz sine sample mapped to Bank 0 / Preset 0 so `rustysynth` renders real audio.
fn build_minimal_sine_sf2() -> Vec<u8> {
    fn chunk(id: &[u8; 4], payload: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(8 + payload.len() + 1);
        out.extend_from_slice(id);
        out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        out.extend_from_slice(payload);
        if !payload.len().is_multiple_of(2) {
            out.push(0);
        }
        out
    }
    fn list(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut payload = Vec::with_capacity(4 + body.len());
        payload.extend_from_slice(kind);
        payload.extend_from_slice(body);
        chunk(b"LIST", &payload)
    }
    fn fixed20(s: &str) -> [u8; 20] {
        let mut buf = [0u8; 20];
        let b = s.as_bytes();
        let n = b.len().min(19);
        buf[..n].copy_from_slice(&b[..n]);
        buf
    }

    let mut info_body = Vec::new();
    info_body.extend_from_slice(&chunk(b"ifil", &[2, 0, 1, 0]));
    info_body.extend_from_slice(&chunk(b"isng", b"EMU8000\0"));
    info_body.extend_from_slice(&chunk(b"INAM", b"VmotionMini\0"));
    let info_list = list(b"INFO", &info_body);

    let sample_len: u32 = 1000;
    let total_samples: usize = sample_len as usize + 64;
    let mut smpl_bytes = Vec::with_capacity(total_samples * 2);
    for i in 0..sample_len as usize {
        let s = ((std::f32::consts::TAU * 440.0 * (i as f32 / 44_100.0)).sin() * 24_000.0) as i16;
        smpl_bytes.extend_from_slice(&s.to_le_bytes());
    }
    smpl_bytes.resize(total_samples * 2, 0);
    let sdta_list = list(b"sdta", &chunk(b"smpl", &smpl_bytes));

    let mut phdr = Vec::new();
    phdr.extend_from_slice(&fixed20("MiniSine"));
    phdr.extend_from_slice(&0u16.to_le_bytes());
    phdr.extend_from_slice(&0u16.to_le_bytes());
    phdr.extend_from_slice(&0u16.to_le_bytes());
    phdr.extend_from_slice(&[0u8; 12]);
    phdr.extend_from_slice(&fixed20("EOP"));
    phdr.extend_from_slice(&0u16.to_le_bytes());
    phdr.extend_from_slice(&0u16.to_le_bytes());
    phdr.extend_from_slice(&1u16.to_le_bytes());
    phdr.extend_from_slice(&[0u8; 12]);

    let mut pbag = Vec::new();
    pbag.extend_from_slice(&0u16.to_le_bytes());
    pbag.extend_from_slice(&0u16.to_le_bytes());
    pbag.extend_from_slice(&1u16.to_le_bytes());
    pbag.extend_from_slice(&0u16.to_le_bytes());

    let pmod = vec![0u8; 10];
    let mut pgen = Vec::new();
    pgen.extend_from_slice(&41u16.to_le_bytes()); // INSTRUMENT
    pgen.extend_from_slice(&0u16.to_le_bytes());
    pgen.extend_from_slice(&0u32.to_le_bytes());

    let mut inst = Vec::new();
    inst.extend_from_slice(&fixed20("SineInst"));
    inst.extend_from_slice(&0u16.to_le_bytes());
    inst.extend_from_slice(&fixed20("EOI"));
    inst.extend_from_slice(&1u16.to_le_bytes());

    let mut ibag = Vec::new();
    ibag.extend_from_slice(&0u16.to_le_bytes());
    ibag.extend_from_slice(&0u16.to_le_bytes());
    ibag.extend_from_slice(&2u16.to_le_bytes());
    ibag.extend_from_slice(&0u16.to_le_bytes());

    let imod = vec![0u8; 10];
    let mut igen = Vec::new();
    igen.extend_from_slice(&54u16.to_le_bytes()); // SAMPLE_MODES = 1 (loop)
    igen.extend_from_slice(&1u16.to_le_bytes());
    igen.extend_from_slice(&53u16.to_le_bytes()); // SAMPLE_ID = 0
    igen.extend_from_slice(&0u16.to_le_bytes());
    igen.extend_from_slice(&0u32.to_le_bytes());

    let mut shdr = Vec::new();
    shdr.extend_from_slice(&fixed20("Sine440"));
    shdr.extend_from_slice(&0u32.to_le_bytes());
    shdr.extend_from_slice(&sample_len.to_le_bytes());
    shdr.extend_from_slice(&0u32.to_le_bytes());
    shdr.extend_from_slice(&100u32.to_le_bytes());
    shdr.extend_from_slice(&44_100u32.to_le_bytes());
    shdr.push(69); // A4
    shdr.push(0);
    shdr.extend_from_slice(&0u16.to_le_bytes());
    shdr.extend_from_slice(&1u16.to_le_bytes());
    shdr.extend_from_slice(&fixed20("EOS"));
    shdr.extend_from_slice(&[0u8; 26]);

    let mut pdta_body = Vec::new();
    pdta_body.extend_from_slice(&chunk(b"phdr", &phdr));
    pdta_body.extend_from_slice(&chunk(b"pbag", &pbag));
    pdta_body.extend_from_slice(&chunk(b"pmod", &pmod));
    pdta_body.extend_from_slice(&chunk(b"pgen", &pgen));
    pdta_body.extend_from_slice(&chunk(b"inst", &inst));
    pdta_body.extend_from_slice(&chunk(b"ibag", &ibag));
    pdta_body.extend_from_slice(&chunk(b"imod", &imod));
    pdta_body.extend_from_slice(&chunk(b"igen", &igen));
    pdta_body.extend_from_slice(&chunk(b"shdr", &shdr));
    let pdta_list = list(b"pdta", &pdta_body);

    let mut riff_body = Vec::new();
    riff_body.extend_from_slice(b"sfbk");
    riff_body.extend_from_slice(&info_list);
    riff_body.extend_from_slice(&sdta_list);
    riff_body.extend_from_slice(&pdta_list);
    chunk(b"RIFF", &riff_body)
}
