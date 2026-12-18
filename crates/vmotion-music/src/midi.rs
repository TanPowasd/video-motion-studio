//! Bidirectional Standard MIDI File (`.mid`, SMF Format 1) import & export via `midly`.

use crate::error::MusicError;
use crate::render::expand_song_events;
use crate::schema::{
    AdsrSpec, DrumSynthSpec, DrumVoiceKind, MasterBusSpec, MusicChannelSpec, MusicInstrumentSpec,
    MusicMixerSpec, MusicPatternSpec, MusicPlaylistItemSpec, MusicSongSpec, NotePitch,
    PianoRollNoteSpec, SubtractiveSynthSpec, SynthFilterType, SynthWaveform, TempoEvent, TempoRamp,
};
use midly::num::{u4, u7, u15, u24, u28};
use midly::{Format, Header, MetaMessage, MidiMessage, Smf, Timing, Track, TrackEvent, TrackEventKind};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::Path;

/// Standard MIDI ticks per quarter note (480 divides 16ths, 32nds, and triplets exactly).
pub const MIDI_PPQN: u16 = 480;

/// Export a `MusicSongSpec` into Standard MIDI File (SMF Format 1) bytes.
pub fn export_midi_bytes(spec: &MusicSongSpec) -> Result<Vec<u8>, MusicError> {
    // Expand quantized musical beats (humanize=false) so MIDI notes match the authored grid cleanly
    let expanded = expand_song_events(spec, false)?;

    let mut smf = Smf::new(Header::new(
        Format::Parallel,
        Timing::Metrical(u15::new(MIDI_PPQN)),
    ));

    // Own byte strings so TrackEvent references stay valid until serialization
    let title_bytes = spec.title.as_bytes().to_vec();
    let track_name_storage: Vec<Vec<u8>> = spec
        .channels
        .iter()
        .map(|c| c.id.as_bytes().to_vec())
        .collect();

    // Track 0: Conductor / Tempo / Time Signature track
    let mut conductor_events: Vec<(u64, u8, TrackEventKind<'_>)> = Vec::new();
    conductor_events.push((0, 0, TrackEventKind::Meta(MetaMessage::TrackName(&title_bytes))));

    let num = spec.time_signature[0].max(1);
    let den_pow = match spec.time_signature[1] {
        1 => 0,
        2 => 1,
        4 => 2,
        8 => 3,
        16 => 4,
        _ => 2,
    };
    conductor_events.push((
        0,
        1,
        TrackEventKind::Meta(MetaMessage::TimeSignature(num, den_pow, 24, 8)),
    ));

    let base_us = bpm_to_micros_per_quarter(spec.bpm);
    conductor_events.push((0, 2, TrackEventKind::Meta(MetaMessage::Tempo(u24::new(base_us)))));

    let mut sorted_tempo = spec.tempo_map.clone();
    sorted_tempo.sort_by(|a, b| a.beat.total_cmp(&b.beat));
    for ev in &sorted_tempo {
        let tick = beats_to_ticks(ev.beat);
        let us = bpm_to_micros_per_quarter(ev.bpm);
        conductor_events.push((tick, 2, TrackEventKind::Meta(MetaMessage::Tempo(u24::new(us)))));
    }
    smf.tracks.push(encode_track(conductor_events));

    // One SMF track per declared MusicChannelSpec
    let mut melodic_ch_idx = 0u8;
    for (idx, ch) in spec.channels.iter().enumerate() {
        let is_drum = matches!(ch.instrument, MusicInstrumentSpec::DrumSynth(_));
        let midi_ch = if is_drum {
            9u8
        } else {
            let assigned = if melodic_ch_idx >= 9 {
                (melodic_ch_idx + 1) % 16
            } else {
                melodic_ch_idx
            };
            melodic_ch_idx = (melodic_ch_idx + 1) % 15;
            assigned
        };
        let ch_u4 = u4::new(midi_ch);

        let mut events: Vec<(u64, u8, TrackEventKind<'_>)> = Vec::new();
        events.push((
            0,
            0,
            TrackEventKind::Meta(MetaMessage::TrackName(&track_name_storage[idx])),
        ));

        let program = match &ch.instrument {
            MusicInstrumentSpec::Soundfont(sf) => (sf.preset.min(127)) as u8,
            MusicInstrumentSpec::Fm4(_) => 38,        // GM Synth Bass 1
            MusicInstrumentSpec::Wavetable(_) => 81,  // GM Lead 2 (sawtooth)
            MusicInstrumentSpec::Subtractive(_) => 89, // GM Pad 2 (warm)
            MusicInstrumentSpec::Sampler(_) => 0,
            MusicInstrumentSpec::DrumSynth(_) => 0,
        };
        if !is_drum {
            events.push((
                0,
                1,
                TrackEventKind::Midi {
                    channel: ch_u4,
                    message: MidiMessage::ProgramChange {
                        program: u7::new(program),
                    },
                },
            ));
        }

        if let Some(notes) = expanded.notes_by_channel.get(&ch.id) {
            for n in notes {
                let start_tick = beats_to_ticks(n.start_beat);
                let dur_ticks = beats_to_ticks(n.duration_beats).max(1);
                let end_tick = start_tick + dur_ticks;
                let key = u7::new(n.pitch.min(127));
                let vel = u7::new(((n.velocity.clamp(0.0, 1.0) * 127.0).round() as u8).clamp(1, 127));

                // Priority 2 for NoteOff, 3 for NoteOn so coincident NoteOff precedes NoteOn
                events.push((
                    start_tick,
                    3,
                    TrackEventKind::Midi {
                        channel: ch_u4,
                        message: MidiMessage::NoteOn { key, vel },
                    },
                ));
                events.push((
                    end_tick,
                    2,
                    TrackEventKind::Midi {
                        channel: ch_u4,
                        message: MidiMessage::NoteOff {
                            key,
                            vel: u7::new(0),
                        },
                    },
                ));
            }
        }

        smf.tracks.push(encode_track(events));
    }

    let mut bytes = Vec::new();
    smf.write_std(&mut bytes)
        .map_err(|e| MusicError::Midi(format!("failed to write SMF bytes: {e}")))?;
    Ok(bytes)
}

/// Export a `MusicSongSpec` directly to a `.mid` file on disk.
pub fn export_midi(spec: &MusicSongSpec, path: impl AsRef<Path>) -> Result<(), MusicError> {
    let bytes = export_midi_bytes(spec)?;
    if let Some(parent) = path.as_ref().parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, bytes)?;
    Ok(())
}

/// Import a Standard MIDI File (`.mid`) from raw bytes into a renderable `MusicSongSpec`.
pub fn import_midi_bytes(bytes: &[u8]) -> Result<MusicSongSpec, MusicError> {
    let smf =
        Smf::parse(bytes).map_err(|e| MusicError::Midi(format!("failed to parse MIDI file: {e}")))?;
    let tpq = match smf.header.timing {
        Timing::Metrical(ticks) => f64::from(ticks.as_int().max(1)),
        Timing::Timecode(fps, subframe) => f64::from(fps.as_f32()) * f64::from(subframe.max(1)),
    };

    let mut title = String::from("Imported MIDI");
    let mut time_signature = [4u8, 4u8];
    let mut tempo_events: Vec<(u64, f64)> = Vec::new();

    struct ImportedTrackData {
        name: Option<String>,
        is_percussion: bool,
        program: u8,
        notes: Vec<(u8, f64, f64, f32)>,
    }

    let mut imported_tracks: Vec<ImportedTrackData> = Vec::new();

    for (track_idx, track) in smf.tracks.iter().enumerate() {
        let mut abs_tick = 0u64;
        let mut track_name: Option<String> = None;
        let mut saw_percussion = false;
        let mut program = 0u8;
        let mut open_notes: HashMap<(u8, u8), VecDeque<(u64, u8)>> = HashMap::new();
        let mut finished_notes: Vec<(u8, f64, f64, f32)> = Vec::new();

        for ev in track {
            abs_tick = abs_tick.saturating_add(u64::from(ev.delta.as_int()));
            match ev.kind {
                TrackEventKind::Meta(MetaMessage::TrackName(raw)) => {
                    let s = String::from_utf8_lossy(raw).trim().to_string();
                    if !s.is_empty() {
                        if track_idx == 0 && title == "Imported MIDI" {
                            title = s.clone();
                        }
                        track_name = Some(s);
                    }
                }
                TrackEventKind::Meta(MetaMessage::Tempo(us)) => {
                    let micros = f64::from(us.as_int().max(1));
                    let bpm = (60_000_000.0 / micros).clamp(20.0, 400.0);
                    tempo_events.push((abs_tick, bpm));
                }
                TrackEventKind::Meta(MetaMessage::TimeSignature(num, den_pow, _, _)) => {
                    let den = 1u8.checked_shl(u32::from(den_pow)).unwrap_or(4);
                    time_signature = [num.max(1), den.max(1)];
                }
                TrackEventKind::Midi { channel, message } => {
                    let ch = channel.as_int();
                    if ch == 9 {
                        saw_percussion = true;
                    }
                    match message {
                        MidiMessage::ProgramChange { program: p } => {
                            program = p.as_int();
                        }
                        MidiMessage::NoteOn { key, vel } if vel.as_int() > 0 => {
                            open_notes
                                .entry((ch, key.as_int()))
                                .or_default()
                                .push_back((abs_tick, vel.as_int()));
                        }
                        MidiMessage::NoteOff { key, .. } | MidiMessage::NoteOn { key, .. } => {
                            if let Some(queue) = open_notes.get_mut(&(ch, key.as_int()))
                                && let Some((start_tick, vel7)) = queue.pop_front()
                            {
                                let start_beat = start_tick as f64 / tpq;
                                let dur_beat =
                                    ((abs_tick.saturating_sub(start_tick)).max(1) as f64) / tpq;
                                let velocity = (f32::from(vel7) / 127.0).clamp(0.05, 1.0);
                                finished_notes.push((key.as_int(), start_beat, dur_beat, velocity));
                            }
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }

        // Close any dangling notes cleanly at track end
        for ((_ch, pitch), queue) in open_notes {
            for (start_tick, vel7) in queue {
                let start_beat = start_tick as f64 / tpq;
                let dur_beat = ((abs_tick.saturating_sub(start_tick)).max(1) as f64) / tpq;
                let velocity = (f32::from(vel7) / 127.0).clamp(0.05, 1.0);
                finished_notes.push((pitch, start_beat, dur_beat, velocity));
            }
        }

        if !finished_notes.is_empty() {
            finished_notes.sort_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
            imported_tracks.push(ImportedTrackData {
                name: track_name,
                is_percussion: saw_percussion,
                program,
                notes: finished_notes,
            });
        }
    }

    tempo_events.sort_by_key(|(tick, _)| *tick);
    let base_bpm = tempo_events
        .first()
        .map(|(_, bpm)| *bpm)
        .unwrap_or(120.0);

    let mut tempo_map = Vec::new();
    for &(tick, bpm) in tempo_events.iter().skip(1) {
        let beat = tick as f64 / tpq;
        if beat > 1e-6 {
            tempo_map.push(TempoEvent {
                beat,
                bpm,
                ramp: TempoRamp::Step,
            });
        }
    }

    let mut channels = Vec::with_capacity(imported_tracks.len());
    let mut pattern_notes = Vec::new();
    let mut used_ids: HashMap<String, usize> = HashMap::new();
    let mut max_end_beat = f64::from(time_signature[0]);

    for (i, tr) in imported_tracks.into_iter().enumerate() {
        let base_id = tr
            .name
            .clone()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("track_{}", i + 1));
        let count = used_ids.entry(base_id.clone()).or_insert(0);
        *count += 1;
        let channel_id = if *count == 1 {
            base_id
        } else {
            format!("{base_id}_{count}")
        };

        let instrument = infer_instrument_for_midi_track(&tr.notes, tr.is_percussion, tr.program);

        for (pitch, start_beat, dur_beat, velocity) in tr.notes {
            max_end_beat = max_end_beat.max(start_beat + dur_beat);
            pattern_notes.push(PianoRollNoteSpec {
                channel_id: channel_id.clone(),
                pitch: NotePitch::Midi(pitch),
                start_beat,
                duration_beats: dur_beat,
                velocity,
                slide: false,
                slide_to: None,
                pan: 0.0,
                micro_timing_ms: 0.0,
            });
        }

        channels.push(MusicChannelSpec {
            id: channel_id,
            name: tr.name,
            instrument,
            bus: "master".into(),
            gain_db: 0.0,
            pan: 0.0,
            muted: false,
            solo: false,
        });
    }

    let bar_beats = f64::from(time_signature[0].max(1));
    let length_beats = (max_end_beat / bar_beats).ceil().max(1.0) * bar_beats;

    let mut patterns = BTreeMap::new();
    patterns.insert(
        "imported_main".into(),
        MusicPatternSpec {
            id: Some("imported_main".into()),
            length_beats,
            steps_per_beat: 4,
            notes: pattern_notes,
            chords: Vec::new(),
            drum_steps: BTreeMap::new(),
            humanize: None,
        },
    );

    Ok(MusicSongSpec {
        version: 1,
        title,
        bpm: base_bpm,
        tempo_map,
        time_signature,
        scale_lock: None,
        seed: 2026,
        sample_rate: 48_000,
        channels,
        patterns,
        playlist: vec![MusicPlaylistItemSpec {
            pattern_id: "imported_main".into(),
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
            master: MasterBusSpec::default(),
        },
    })
}

/// Import a Standard MIDI File (`.mid`) from disk into a `MusicSongSpec`.
pub fn import_midi(path: impl AsRef<Path>) -> Result<MusicSongSpec, MusicError> {
    let bytes = std::fs::read(path)?;
    import_midi_bytes(&bytes)
}

fn infer_instrument_for_midi_track(
    notes: &[(u8, f64, f64, f32)],
    is_percussion: bool,
    program: u8,
) -> MusicInstrumentSpec {
    if is_percussion {
        let primary_note = notes.first().map(|n| n.0).unwrap_or(36);
        return MusicInstrumentSpec::DrumSynth(DrumSynthSpec {
            voice: DrumVoiceKind::from_gm_midi_note(primary_note),
            tune_hz: None,
            decay_sec: None,
            punch: 0.8,
            tone: 0.55,
            drive: 0.18,
        });
    }

    let avg_pitch = if notes.is_empty() {
        60.0
    } else {
        notes.iter().map(|n| f32::from(n.0)).sum::<f32>() / notes.len() as f32
    };

    if (32..=39).contains(&program) || avg_pitch < 46.0 {
        MusicInstrumentSpec::Subtractive(SubtractiveSynthSpec {
            osc1_wave: SynthWaveform::Saw,
            osc2_wave: Some(SynthWaveform::Square),
            osc2_semitones: 0.0,
            osc2_mix: 0.35,
            sub_osc_mix: 0.4,
            unison_voices: 1,
            filter_type: SynthFilterType::Ladder4p,
            cutoff_hz: 850.0,
            resonance: 0.25,
            filter_env_amount_hz: 1100.0,
            amp_adsr: AdsrSpec {
                attack_sec: 0.004,
                decay_sec: 0.16,
                sustain: 0.65,
                release_sec: 0.07,
            },
            ..Default::default()
        })
    } else if (88..=95).contains(&program) {
        MusicInstrumentSpec::Subtractive(SubtractiveSynthSpec {
            osc1_wave: SynthWaveform::Supersaw,
            unison_voices: 3,
            unison_detune_cents: 12.0,
            stereo_spread: 0.8,
            filter_type: SynthFilterType::SvfLp,
            cutoff_hz: 2400.0,
            amp_adsr: AdsrSpec {
                attack_sec: 0.06,
                decay_sec: 0.3,
                sustain: 0.8,
                release_sec: 0.28,
            },
            ..Default::default()
        })
    } else {
        MusicInstrumentSpec::Wavetable(SubtractiveSynthSpec {
            osc1_wave: SynthWaveform::Wavetable,
            unison_voices: 3,
            unison_detune_cents: 10.0,
            stereo_spread: 0.65,
            filter_type: SynthFilterType::Ladder4p,
            cutoff_hz: 3600.0,
            resonance: 0.2,
            filter_env_amount_hz: 1400.0,
            ..Default::default()
        })
    }
}

fn encode_track<'a>(mut events: Vec<(u64, u8, TrackEventKind<'a>)>) -> Track<'a> {
    events.sort_by_key(|(tick, prio, _)| (*tick, *prio));
    let mut track = Vec::with_capacity(events.len() + 1);
    let mut prev_tick = 0u64;
    for (tick, _prio, kind) in events {
        let delta = tick.saturating_sub(prev_tick).min(u64::from(u28::max_value().as_int())) as u32;
        prev_tick = tick;
        track.push(TrackEvent {
            delta: u28::new(delta),
            kind,
        });
    }
    track.push(TrackEvent {
        delta: u28::new(0),
        kind: TrackEventKind::Meta(MetaMessage::EndOfTrack),
    });
    track
}

#[inline]
fn beats_to_ticks(beats: f64) -> u64 {
    (beats.max(0.0) * f64::from(MIDI_PPQN)).round() as u64
}

#[inline]
fn bpm_to_micros_per_quarter(bpm: f64) -> u32 {
    let clamped = bpm.clamp(20.0, 400.0);
    ((60_000_000.0 / clamped).round() as u32).clamp(1, 0x00FF_FFFF)
}
