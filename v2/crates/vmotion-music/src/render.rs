//! Deterministic offline song renderer producing Master PCM, per-channel stereo stems,
//! EBU R128 loudness report, and frame-accurate `MusicTriggerTrack` telemetry for Vmotion visuals.

pub use crate::triggers::{MusicChannelTrigger, MusicTriggerTrack, MusicTriggersFrame};

use crate::drums_sampler::equal_power_pan;
use crate::error::MusicError;
use crate::mixer_fx::{db_to_linear, mix_song_buses};
use crate::schema::{
    AutomationPointSpec, DrumTrackPatternSpec, MixerFxUnitSpec, MusicAutomationLaneSpec,
    MusicChannelSpec, MusicInstrumentSpec, MusicSongSpec, ScaleLock,
};
use crate::synth::{ChannelSynth, SynthAutomationState};
use crate::theory::{
    TempoMap, arpeggiate, euclid, humanize_event, parse_chord_pitches, quantize_to_scale,
    resolve_pitch,
};
use crate::triggers::build_trigger_track;
use rayon::prelude::*;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use vmotion_audio::{AudioTrack, MixLoudnessReport};
use vmotion_core::Rational;

const AUTOMATION_BLOCK_SIZE: usize = 64;

/// Single flattened musical note scheduled on the global song timeline.
#[derive(Debug, Clone)]
pub(crate) struct ScheduledNote {
    pub pitch: u8,
    pub start_beat: f64,
    pub duration_beats: f64,
    pub start_sec: f64,
    pub duration_sec: f64,
    pub velocity: f32,
    pub pan: f32,
    pub slide: bool,
    pub slide_to: Option<u8>,
}

/// Active chord symbol span on the global song timeline (for visual telemetry).
#[derive(Debug, Clone)]
pub(crate) struct ChordSpan {
    pub symbol: String,
    pub start_sec: f64,
    pub end_sec: f64,
}

/// Flattened song event schedule shared between `render` and `midi`.
#[derive(Debug, Clone)]
pub(crate) struct ExpandedSong {
    pub tempo_map: TempoMap,
    pub total_beats: f64,
    pub notes_by_channel: BTreeMap<String, Vec<ScheduledNote>>,
    pub chord_spans: Vec<ChordSpan>,
}

/// Complete deterministic output produced by `render_song`.
#[derive(Debug, Clone)]
pub struct RenderedSong {
    /// Mastered stereo PCM audio track.
    pub master: AudioTrack,
    /// EBU R128 loudness and true-peak mastering telemetry.
    pub loudness: MixLoudnessReport,
    /// Per-channel pre-master stereo stems keyed by `MusicChannelSpec.id`.
    pub stems: HashMap<String, AudioTrack>,
    /// Frame-accurate note, drum-gate, and sidechain triggers for Vmotion visuals.
    pub triggers: MusicTriggerTrack,
    /// Rendered audio duration in seconds.
    pub duration_seconds: f64,
}

impl RenderedSong {
    /// Write the mastered stereo track to a 16-bit PCM WAV file.
    pub fn write_master_wav(&self, path: impl AsRef<Path>) -> Result<(), MusicError> {
        self.master.write_wav_16bit(path)?;
        Ok(())
    }

    /// Export every per-channel stereo stem as `<dir>/<channel_id>.wav` in deterministic key order.
    pub fn write_stems_wav(&self, dir: impl AsRef<Path>) -> Result<Vec<PathBuf>, MusicError> {
        let dir = dir.as_ref();
        std::fs::create_dir_all(dir)?;
        let mut keys: Vec<&String> = self.stems.keys().collect();
        keys.sort();
        let mut written = Vec::with_capacity(keys.len());
        for key in keys {
            if let Some(track) = self.stems.get(key) {
                let safe_name: String = key
                    .chars()
                    .map(|c| {
                        if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                            c
                        } else {
                            '_'
                        }
                    })
                    .collect();
                let out_path = dir.join(format!("{safe_name}.wav"));
                track.write_wav_16bit(&out_path)?;
                written.push(out_path);
            }
        }
        Ok(written)
    }
}

/// Render a `MusicSongSpec` deterministically at `sample_rate` Hz (60 fps visual triggers).
pub fn render_song(
    spec: &MusicSongSpec,
    base_dir: impl AsRef<Path>,
    sample_rate: u32,
) -> Result<RenderedSong, MusicError> {
    render_song_with_fps(spec, base_dir, sample_rate, Rational::FPS_60)
}

/// Render a `MusicSongSpec` deterministically with an explicit video trigger `trigger_fps`.
pub fn render_song_with_fps(
    spec: &MusicSongSpec,
    base_dir: impl AsRef<Path>,
    sample_rate: u32,
    trigger_fps: Rational,
) -> Result<RenderedSong, MusicError> {
    let sr = if sample_rate == 0 {
        spec.sample_rate
    } else {
        sample_rate
    };
    if !(8_000..=384_000).contains(&sr) {
        return Err(MusicError::InvalidSpec(format!(
            "sample_rate must be in 8000..=384000, got {sr}"
        )));
    }
    let base_dir = base_dir.as_ref();
    let expanded = expand_song_events(spec, true)?;

    let musical_end_sec = expanded.tempo_map.beat_to_seconds(expanded.total_beats);
    let has_tail_fx = spec.mixer.buses.iter().any(|b| {
        b.inserts.iter().any(|fx| {
            matches!(
                fx,
                MixerFxUnitSpec::FdnReverb { .. } | MixerFxUnitSpec::BeatDelay { .. }
            )
        })
    });
    let tail_sec = if has_tail_fx { 0.45 } else { 0.15 };
    let duration_seconds = (musical_end_sec + tail_sec).max(0.25);
    let total_frames = (duration_seconds * f64::from(sr)).ceil() as usize;

    let compiled_auto = compile_automation(&spec.automation, &expanded.tempo_map);

    let rendered_channels: Result<Vec<(String, Vec<f32>)>, MusicError> = spec
        .channels
        .par_iter()
        .enumerate()
        .map(|(ch_idx, ch)| {
            let notes = expanded
                .notes_by_channel
                .get(&ch.id)
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            let ch_seed = spec
                .seed
                .wrapping_add((ch_idx as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15));
            let pcm = render_single_channel(
                ch,
                notes,
                &compiled_auto,
                base_dir,
                sr,
                total_frames,
                ch_seed,
            )?;
            Ok((ch.id.clone(), pcm))
        })
        .collect();
    let rendered_channels = rendered_channels?;

    let mut ordered_stems: BTreeMap<String, Vec<f32>> = BTreeMap::new();
    for (id, buf) in rendered_channels {
        ordered_stems.insert(id, buf);
    }

    let mut bus_gain_auto: BTreeMap<String, Vec<f32>> = BTreeMap::new();
    for (target, lane) in &compiled_auto {
        if let Some(bus_id) = target.strip_suffix(".gain_db")
            && (bus_id == "master" || spec.mixer.buses.iter().any(|b| b.id == bus_id))
        {
            let mut curve = Vec::with_capacity(total_frames);
            for i in 0..total_frames {
                let sec = i as f64 / f64::from(sr);
                curve.push(lane.evaluate_at_sec(sec) as f32);
            }
            bus_gain_auto.insert(bus_id.to_string(), curve);
        }
    }

    let mixed = mix_song_buses(spec, &ordered_stems, &bus_gain_auto, sr, total_frames);
    let triggers = build_trigger_track(
        spec,
        &expanded,
        &ordered_stems,
        &mixed.sidechain_envelopes,
        sr,
        duration_seconds,
        trigger_fps,
    );

    let mut stems = HashMap::with_capacity(ordered_stems.len());
    for (id, samples) in ordered_stems {
        stems.insert(
            id,
            AudioTrack {
                sample_rate: sr,
                channels: 2,
                samples,
            },
        );
    }

    Ok(RenderedSong {
        master: mixed.master,
        loudness: mixed.loudness,
        stems,
        triggers,
        duration_seconds,
    })
}

/// Validate a `MusicSongSpec` and expand patterns/playlist/chords/drums into scheduled notes.
pub(crate) fn expand_song_events(
    spec: &MusicSongSpec,
    apply_humanize: bool,
) -> Result<ExpandedSong, MusicError> {
    let tempo_map = TempoMap::new(spec.bpm, &spec.tempo_map)?;

    let mut channel_map: HashMap<&str, &MusicChannelSpec> = HashMap::new();
    for ch in &spec.channels {
        if ch.id.trim().is_empty() {
            return Err(MusicError::InvalidSpec("channel id cannot be empty".into()));
        }
        if channel_map.insert(ch.id.as_str(), ch).is_some() {
            return Err(MusicError::InvalidSpec(format!(
                "duplicate channel id '{}'",
                ch.id
            )));
        }
    }

    let mut seen_buses = HashSet::new();
    for b in &spec.mixer.buses {
        if !seen_buses.insert(b.id.as_str()) {
            return Err(MusicError::InvalidSpec(format!(
                "duplicate mixer bus id '{}'",
                b.id
            )));
        }
    }

    let mut notes_by_channel: BTreeMap<String, Vec<ScheduledNote>> = spec
        .channels
        .iter()
        .map(|c| (c.id.clone(), Vec::new()))
        .collect();
    let mut chord_spans: Vec<ChordSpan> = Vec::new();
    let mut total_beats = 0.0f64;
    let mut global_event_idx = 0u64;

    for item in &spec.playlist {
        if item.muted {
            continue;
        }
        let pat = spec
            .patterns
            .get(&item.pattern_id)
            .ok_or_else(|| MusicError::UnknownPattern(item.pattern_id.clone()))?;
        if !pat.length_beats.is_finite() || pat.length_beats <= 0.0 {
            return Err(MusicError::InvalidSpec(format!(
                "pattern '{}' must have length_beats > 0",
                item.pattern_id
            )));
        }
        let repeats = item.repeats.max(1);
        let item_gain = db_to_linear(item.gain_db);
        let hum_seed = pat
            .humanize
            .as_ref()
            .and_then(|h| h.seed)
            .unwrap_or(spec.seed);

        for rep in 0..repeats {
            let base_beat = item.start_beat + f64::from(rep) * pat.length_beats;
            total_beats = total_beats.max(base_beat + pat.length_beats);

            for n in &pat.notes {
                let ch = channel_map
                    .get(n.channel_id.as_str())
                    .copied()
                    .ok_or_else(|| MusicError::UnknownChannel(n.channel_id.clone()))?;
                let raw_pitch = resolve_pitch(&n.pitch)?;
                let is_drum = matches!(ch.instrument, MusicInstrumentSpec::DrumSynth(_));
                let pitched = apply_transpose_and_scale(
                    raw_pitch,
                    item.transpose_semitones,
                    is_drum,
                    spec.scale_lock.as_ref(),
                )?;
                let slide_to = match &n.slide_to {
                    Some(st) => Some(apply_transpose_and_scale(
                        resolve_pitch(st)?,
                        item.transpose_semitones,
                        is_drum,
                        spec.scale_lock.as_ref(),
                    )?),
                    None => None,
                };

                let (hum_ms, hum_vel) = if apply_humanize && let Some(ref h) = pat.humanize {
                    let hr = humanize_event(
                        hum_seed,
                        global_event_idx,
                        n.velocity,
                        h.timing_ms,
                        h.velocity_jitter,
                    );
                    (hr.timing_offset_ms, hr.velocity)
                } else {
                    (0.0, n.velocity)
                };
                global_event_idx += 1;

                let start_beat = (base_beat + n.start_beat).max(0.0);
                let dur_beats = n.duration_beats.max(1.0 / 64.0);
                let raw_start_sec = tempo_map.beat_to_seconds(start_beat);
                let raw_end_sec = tempo_map.beat_to_seconds(start_beat + dur_beats);
                let start_sec = (raw_start_sec + (n.micro_timing_ms + hum_ms) * 0.001).max(0.0);
                let dur_sec = (raw_end_sec - raw_start_sec).max(0.01);

                notes_by_channel
                    .entry(n.channel_id.clone())
                    .or_default()
                    .push(ScheduledNote {
                        pitch: pitched,
                        start_beat,
                        duration_beats: dur_beats,
                        start_sec,
                        duration_sec: dur_sec,
                        velocity: (hum_vel * item_gain).clamp(0.05, 1.0),
                        pan: n.pan.clamp(-1.0, 1.0),
                        slide: n.slide,
                        slide_to,
                    });
            }

            for c in &pat.chords {
                let ch = channel_map
                    .get(c.channel_id.as_str())
                    .copied()
                    .ok_or_else(|| MusicError::UnknownChannel(c.channel_id.clone()))?;
                let is_drum = matches!(ch.instrument, MusicInstrumentSpec::DrumSynth(_));
                let chord_pitches = parse_chord_pitches(&c.symbol, c.octave)?;
                let mut adj_pitches = Vec::with_capacity(chord_pitches.len());
                for p in chord_pitches {
                    adj_pitches.push(apply_transpose_and_scale(
                        p,
                        item.transpose_semitones,
                        is_drum,
                        spec.scale_lock.as_ref(),
                    )?);
                }

                let span_start_beat = (base_beat + c.start_beat).max(0.0);
                let span_end_beat = span_start_beat + c.duration_beats.max(1.0 / 32.0);
                chord_spans.push(ChordSpan {
                    symbol: c.symbol.clone(),
                    start_sec: tempo_map.beat_to_seconds(span_start_beat),
                    end_sec: tempo_map.beat_to_seconds(span_end_beat),
                });

                let expanded_arp = arpeggiate(
                    &adj_pitches,
                    span_start_beat,
                    c.duration_beats.max(1.0 / 32.0),
                    c.velocity,
                    c.arp_mode,
                    c.arp_step_beats,
                    c.arp_octaves,
                );
                for an in expanded_arp {
                    let (hum_ms, hum_vel) = if apply_humanize && let Some(ref h) = pat.humanize {
                        let hr = humanize_event(
                            hum_seed,
                            global_event_idx,
                            an.velocity,
                            h.timing_ms,
                            h.velocity_jitter,
                        );
                        (hr.timing_offset_ms, hr.velocity)
                    } else {
                        (0.0, an.velocity)
                    };
                    global_event_idx += 1;

                    let s_sec = tempo_map.beat_to_seconds(an.start_beat);
                    let e_sec = tempo_map.beat_to_seconds(an.start_beat + an.duration_beats);
                    notes_by_channel
                        .entry(c.channel_id.clone())
                        .or_default()
                        .push(ScheduledNote {
                            pitch: an.pitch,
                            start_beat: an.start_beat,
                            duration_beats: an.duration_beats,
                            start_sec: (s_sec + hum_ms * 0.001).max(0.0),
                            duration_sec: (e_sec - s_sec).max(0.01),
                            velocity: (hum_vel * item_gain).clamp(0.05, 1.0),
                            pan: 0.0,
                            slide: false,
                            slide_to: None,
                        });
                }
            }

            let spb = pat.steps_per_beat.max(1) as f64;
            let step_beats = 1.0 / spb;
            let total_grid_steps = (pat.length_beats * spb).round().max(1.0) as usize;

            for (ch_id, lane) in &pat.drum_steps {
                let ch = channel_map
                    .get(ch_id.as_str())
                    .copied()
                    .ok_or_else(|| MusicError::UnknownChannel(ch_id.clone()))?;
                let default_pitch = match &ch.instrument {
                    MusicInstrumentSpec::DrumSynth(d) => d.voice.gm_midi_note(),
                    _ => 60,
                };

                let step_hits: Vec<Option<(f32, f64)>> = match lane {
                    DrumTrackPatternSpec::Steps(entries) => {
                        entries.iter().map(|e| e.resolve()).collect()
                    }
                    DrumTrackPatternSpec::Euclidean { euclidean } => {
                        euclid(euclidean.pulses, euclidean.steps, euclidean.rotation)
                            .into_iter()
                            .map(|on| {
                                if on {
                                    Some((euclidean.velocity.clamp(0.05, 1.0), 0.0))
                                } else {
                                    None
                                }
                            })
                            .collect()
                    }
                };
                if step_hits.is_empty() {
                    continue;
                }

                for step_i in 0..total_grid_steps {
                    let Some((vel, micro_ms)) = step_hits[step_i % step_hits.len()] else {
                        continue;
                    };
                    let (hum_ms, hum_vel) = if apply_humanize && let Some(ref h) = pat.humanize {
                        let hr = humanize_event(
                            hum_seed,
                            global_event_idx,
                            vel,
                            h.timing_ms,
                            h.velocity_jitter,
                        );
                        (hr.timing_offset_ms, hr.velocity)
                    } else {
                        (0.0, vel)
                    };
                    global_event_idx += 1;

                    let start_beat = base_beat + (step_i as f64) * step_beats;
                    let dur_beats = step_beats * 0.85;
                    let s_sec = tempo_map.beat_to_seconds(start_beat);
                    let e_sec = tempo_map.beat_to_seconds(start_beat + dur_beats);
                    notes_by_channel
                        .entry(ch_id.clone())
                        .or_default()
                        .push(ScheduledNote {
                            pitch: default_pitch,
                            start_beat,
                            duration_beats: dur_beats,
                            start_sec: (s_sec + (micro_ms + hum_ms) * 0.001).max(0.0),
                            duration_sec: (e_sec - s_sec).max(0.01),
                            velocity: (hum_vel * item_gain).clamp(0.05, 1.0),
                            pan: 0.0,
                            slide: false,
                            slide_to: None,
                        });
                }
            }
        }
    }

    if total_beats <= 0.0 {
        total_beats = f64::from(spec.time_signature[0].max(1));
    }
    for list in notes_by_channel.values_mut() {
        list.sort_by(|a, b| {
            a.start_beat
                .total_cmp(&b.start_beat)
                .then_with(|| a.pitch.cmp(&b.pitch))
        });
    }
    chord_spans.sort_by(|a, b| a.start_sec.total_cmp(&b.start_sec));

    Ok(ExpandedSong {
        tempo_map,
        total_beats,
        notes_by_channel,
        chord_spans,
    })
}

fn apply_transpose_and_scale(
    pitch: u8,
    transpose: i32,
    is_drum: bool,
    scale_lock: Option<&ScaleLock>,
) -> Result<u8, MusicError> {
    if is_drum {
        return Ok(pitch.min(127));
    }
    let shifted = (i32::from(pitch) + transpose).clamp(0, 127) as u8;
    if let Some(lock) = scale_lock {
        quantize_to_scale(shifted, lock)
    } else {
        Ok(shifted)
    }
}

#[derive(Debug, Clone)]
struct CompiledAutomationLane {
    points_sec: Vec<(f64, f64, crate::schema::AutomationEasing)>,
}

impl CompiledAutomationLane {
    fn evaluate_at_sec(&self, sec: f64) -> f64 {
        if self.points_sec.is_empty() {
            return 0.0;
        }
        if self.points_sec.len() == 1 || sec <= self.points_sec[0].0 {
            return self.points_sec[0].1;
        }
        let last = self.points_sec.len() - 1;
        if sec >= self.points_sec[last].0 {
            return self.points_sec[last].1;
        }
        let idx = self
            .points_sec
            .partition_point(|p| p.0 <= sec)
            .saturating_sub(1);
        let (t0, v0, ease) = self.points_sec[idx];
        let (t1, v1, _) = self.points_sec[idx + 1];
        let span = (t1 - t0).max(1e-9);
        let raw_t = ((sec - t0) / span).clamp(0.0, 1.0) as f32;
        v0 + (v1 - v0) * f64::from(ease.sample(raw_t))
    }
}

fn compile_automation(
    lanes: &[MusicAutomationLaneSpec],
    tempo_map: &TempoMap,
) -> BTreeMap<String, CompiledAutomationLane> {
    let mut out = BTreeMap::new();
    for lane in lanes {
        if lane.points.is_empty() {
            continue;
        }
        let mut pts: Vec<&AutomationPointSpec> = lane.points.iter().collect();
        pts.sort_by(|a, b| a.beat.total_cmp(&b.beat));
        let points_sec = pts
            .into_iter()
            .map(|p| (tempo_map.beat_to_seconds(p.beat.max(0.0)), p.value, p.ease))
            .collect();
        out.insert(lane.target.clone(), CompiledAutomationLane { points_sec });
    }
    out
}

#[derive(Debug, Clone)]
struct SampleEvent {
    sample: usize,
    is_on: bool,
    pitch: u8,
    velocity: f32,
    pan: f32,
    slide: bool,
    slide_to: Option<u8>,
    duration_sec: f32,
}

fn render_single_channel(
    ch: &MusicChannelSpec,
    notes: &[ScheduledNote],
    auto_map: &BTreeMap<String, CompiledAutomationLane>,
    base_dir: &Path,
    sample_rate: u32,
    total_frames: usize,
    seed: u64,
) -> Result<Vec<f32>, MusicError> {
    let mut synth = ChannelSynth::from_spec(&ch.instrument, base_dir, sample_rate, seed)?;

    let mut events = Vec::with_capacity(notes.len() * 2);
    for n in notes {
        let on_s = ((n.start_sec * f64::from(sample_rate)).round() as usize).min(total_frames);
        let off_s = (((n.start_sec + n.duration_sec) * f64::from(sample_rate)).round() as usize)
            .min(total_frames);
        events.push(SampleEvent {
            sample: on_s,
            is_on: true,
            pitch: n.pitch,
            velocity: n.velocity,
            pan: n.pan,
            slide: n.slide,
            slide_to: n.slide_to,
            duration_sec: n.duration_sec as f32,
        });
        events.push(SampleEvent {
            sample: off_s.max(on_s + 1).min(total_frames),
            is_on: false,
            pitch: n.pitch,
            velocity: 0.0,
            pan: 0.0,
            slide: false,
            slide_to: None,
            duration_sec: 0.0,
        });
    }
    events.sort_by_key(|e| (e.sample, e.is_on));

    let cutoff_lane = auto_map.get(&format!("{}.cutoff_hz", ch.id));
    let res_lane = auto_map.get(&format!("{}.resonance", ch.id));
    let wt_lane = auto_map.get(&format!("{}.wavetable_pos", ch.id));
    let lfo_lane = auto_map.get(&format!("{}.lfo_depth", ch.id));
    let gain_lane = auto_map.get(&format!("{}.gain_db", ch.id));
    let pan_lane = auto_map.get(&format!("{}.pan", ch.id));

    let mut out = vec![0.0f32; total_frames * 2];
    let mut left_blk = vec![0.0f32; AUTOMATION_BLOCK_SIZE];
    let mut right_blk = vec![0.0f32; AUTOMATION_BLOCK_SIZE];

    let mut ev_cursor = 0usize;
    let mut pos = 0usize;
    let base_gain = db_to_linear(ch.gain_db);
    let base_pan = ch.pan.clamp(-1.0, 1.0);

    while pos < total_frames {
        while ev_cursor < events.len() && events[ev_cursor].sample <= pos {
            let ev = &events[ev_cursor];
            if ev.is_on {
                synth.note_on(
                    ev.pitch,
                    ev.velocity,
                    ev.pan,
                    ev.slide,
                    ev.slide_to,
                    ev.duration_sec,
                );
            } else {
                synth.note_off(ev.pitch);
            }
            ev_cursor += 1;
        }

        let next_ev = events
            .get(ev_cursor)
            .map(|e| e.sample)
            .unwrap_or(total_frames);
        let chunk = (next_ev - pos)
            .min(AUTOMATION_BLOCK_SIZE)
            .min(total_frames - pos)
            .max(1);

        let sec = pos as f64 / f64::from(sample_rate);
        let auto = SynthAutomationState {
            cutoff_hz: cutoff_lane.map(|l| l.evaluate_at_sec(sec) as f32),
            resonance: res_lane.map(|l| l.evaluate_at_sec(sec) as f32),
            wavetable_pos: wt_lane.map(|l| l.evaluate_at_sec(sec) as f32),
            lfo_depth: lfo_lane.map(|l| l.evaluate_at_sec(sec) as f32),
        };

        let l_slice = &mut left_blk[..chunk];
        let r_slice = &mut right_blk[..chunk];
        l_slice.fill(0.0);
        r_slice.fill(0.0);
        synth.render_block(l_slice, r_slice, auto);

        let ch_gain = gain_lane
            .map(|l| db_to_linear(l.evaluate_at_sec(sec) as f32))
            .unwrap_or(base_gain);
        let ch_pan = pan_lane
            .map(|l| (l.evaluate_at_sec(sec) as f32).clamp(-1.0, 1.0))
            .unwrap_or(base_pan);
        let (pl, pr) = equal_power_pan(ch_pan);
        let gl = ch_gain * pl * std::f32::consts::SQRT_2;
        let gr = ch_gain * pr * std::f32::consts::SQRT_2;

        for i in 0..chunk {
            let l = l_slice[i] * gl;
            let r = r_slice[i] * gr;
            out[(pos + i) * 2] = if l.is_finite() { l } else { 0.0 };
            out[(pos + i) * 2 + 1] = if r.is_finite() { r } else { 0.0 };
        }
        pos += chunk;
    }

    Ok(out)
}
