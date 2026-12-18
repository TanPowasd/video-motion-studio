//! Frame-accurate visual trigger track (`MusicTriggerTrack`) streaming note pulses,
//! active MIDI pitches, drum gates, and sidechain ducking envelopes into Vmotion visuals.

use crate::render::ExpandedSong;
use crate::schema::{DrumVoiceKind, MusicInstrumentSpec, MusicSongSpec};
use crate::theory::midi_to_freq_hz;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use vmotion_core::Rational;

/// Per-channel trigger telemetry at a single video frame (matches `@vmotion/sdk`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MusicChannelTrigger {
    /// Channel identifier (`MusicChannelSpec.id`).
    pub channel_id: String,
    /// Instantaneous note-on trigger impulse in `[0.0, 1.0]`.
    pub gate: f32,
    /// Velocity of the most recent triggered note in `[0.0, 1.0]`.
    pub velocity: f32,
    /// Sorted active MIDI note numbers currently sounding on this channel.
    pub active_notes: Vec<u8>,
    /// Active fundamental frequency in Hz (`0.0` when silent).
    pub pitch_hz: f32,
    /// Smoothed channel RMS amplitude envelope in `[0.0, 1.0]`.
    pub envelope: f32,
    /// Active sidechain ducking attenuation in `[0.0, 1.0]`.
    pub sidechain_duck: f32,
}

/// Cross-modal trigger snapshot synchronizing music notes, drums, and sidechain with visuals.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MusicTriggersFrame {
    /// Per-channel telemetry keyed by `MusicChannelSpec.id`.
    pub channels: BTreeMap<String, MusicChannelTrigger>,
    /// Convenience kick drum gate `[0.0, 1.0]`.
    pub kick: f32,
    /// Convenience snare / clap gate `[0.0, 1.0]`.
    pub snare: f32,
    /// Convenience hi-hat gate `[0.0, 1.0]`.
    pub hat: f32,
    /// Most recent active bass MIDI note, if any.
    pub bass_note: Option<u8>,
    /// Most recent active lead MIDI note, if any.
    pub lead_note: Option<u8>,
    /// Active chord symbol (e.g. `"Am9"`), if authored via chord events.
    pub chord_symbol: Option<String>,
    /// Peak sidechain ducking envelope across ducked buses `[0.0, 1.0]`.
    pub sidechain: f32,
}

/// Frame-indexed track of `MusicTriggersFrame` synchronized to a rational video frame rate.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MusicTriggerTrack {
    /// Video frame rate timebase (e.g. `60/1`).
    pub fps: Rational,
    /// Per-frame trigger snapshots covering the full rendered song duration.
    pub frames: Vec<MusicTriggersFrame>,
}

impl MusicTriggerTrack {
    /// Total number of video frames covered by this trigger track.
    #[inline]
    pub fn len(&self) -> usize {
        self.frames.len()
    }

    /// Returns `true` when the trigger track contains zero frames.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    /// Fetch the trigger snapshot at exact zero-based video frame `frame`.
    #[inline]
    pub fn frame_at(&self, frame: usize) -> Option<&MusicTriggersFrame> {
        self.frames.get(frame)
    }

    /// Fetch the trigger snapshot nearest to timestamp `seconds`.
    #[inline]
    pub fn at_seconds(&self, seconds: f64) -> Option<&MusicTriggersFrame> {
        let idx = self.fps.seconds_to_frame(seconds) as usize;
        self.frames.get(idx).or_else(|| self.frames.last())
    }
}

pub(crate) fn build_trigger_track(
    spec: &MusicSongSpec,
    expanded: &ExpandedSong,
    stems: &BTreeMap<String, Vec<f32>>,
    sidechain_envelopes: &BTreeMap<String, Vec<f32>>,
    sample_rate: u32,
    duration_seconds: f64,
    fps: Rational,
) -> MusicTriggerTrack {
    let total_video_frames = ((duration_seconds * fps.as_f64()).ceil() as usize).max(1);
    let mut frames = Vec::with_capacity(total_video_frames);
    let frame_dur = 1.0 / fps.as_f64();

    let mut prev_gates: BTreeMap<String, f32> = spec
        .channels
        .iter()
        .map(|c| (c.id.clone(), 0.0f32))
        .collect();
    let mut prev_vels: BTreeMap<String, f32> = spec
        .channels
        .iter()
        .map(|c| (c.id.clone(), 0.0f32))
        .collect();

    for vf in 0..total_video_frames {
        let t0 = fps.frame_to_seconds(vf as u64);
        let t1 = t0 + frame_dur;
        let s0 = (t0 * f64::from(sample_rate)).floor() as usize;
        let s1 = ((t1 * f64::from(sample_rate)).ceil() as usize).max(s0 + 1);

        let mut ch_triggers = BTreeMap::new();
        let mut kick_gate = 0.0f32;
        let mut snare_gate = 0.0f32;
        let mut hat_gate = 0.0f32;
        let mut bass_note: Option<u8> = None;
        let mut lead_note: Option<u8> = None;
        let mut max_sidechain = 0.0f32;

        for ch in &spec.channels {
            let notes = expanded
                .notes_by_channel
                .get(&ch.id)
                .map(Vec::as_slice)
                .unwrap_or(&[]);

            let mut triggered_vel: Option<f32> = None;
            let mut active_notes = Vec::new();
            for n in notes {
                if n.start_sec >= t0 && n.start_sec < t1 {
                    triggered_vel = Some(triggered_vel.map_or(n.velocity, |v| v.max(n.velocity)));
                }
                if n.start_sec <= t1
                    && (n.start_sec + n.duration_sec) >= t0
                    && !active_notes.contains(&n.pitch)
                {
                    active_notes.push(n.pitch);
                }
            }
            active_notes.sort_unstable();

            let prev_g = prev_gates.get(&ch.id).copied().unwrap_or(0.0);
            let gate = if let Some(vel) = triggered_vel {
                prev_vels.insert(ch.id.clone(), vel);
                vel.clamp(0.0, 1.0)
            } else {
                (prev_g * 0.72).max(0.0)
            };
            prev_gates.insert(ch.id.clone(), gate);
            let velocity = prev_vels.get(&ch.id).copied().unwrap_or(0.0);

            let pitch_hz = active_notes
                .last()
                .map(|&m| midi_to_freq_hz(f64::from(m)) as f32)
                .unwrap_or(0.0);

            let envelope = stems
                .get(&ch.id)
                .map(|pcm| frame_rms_stereo(pcm, s0, s1))
                .unwrap_or(0.0);

            let sidechain_duck = sidechain_envelopes
                .get(&ch.id)
                .or_else(|| sidechain_envelopes.get(&ch.bus))
                .map(|sc| frame_max_slice(sc, s0, s1))
                .unwrap_or(0.0);
            max_sidechain = max_sidechain.max(sidechain_duck);

            let id_lower = ch.id.to_ascii_lowercase();
            match &ch.instrument {
                MusicInstrumentSpec::DrumSynth(d) => match d.voice {
                    DrumVoiceKind::Kick => kick_gate = kick_gate.max(gate),
                    DrumVoiceKind::Snare | DrumVoiceKind::Clap | DrumVoiceKind::Rim => {
                        snare_gate = snare_gate.max(gate);
                    }
                    DrumVoiceKind::ClosedHat | DrumVoiceKind::OpenHat => {
                        hat_gate = hat_gate.max(gate);
                    }
                    DrumVoiceKind::Tom => {}
                },
                _ => {
                    if id_lower.contains("bass") && let Some(&p) = active_notes.first() {
                        bass_note = Some(p);
                    } else if (id_lower.contains("lead") || id_lower.contains("melody"))
                        && let Some(&p) = active_notes.last()
                    {
                        lead_note = Some(p);
                    }
                }
            }

            ch_triggers.insert(
                ch.id.clone(),
                MusicChannelTrigger {
                    channel_id: ch.id.clone(),
                    gate,
                    velocity,
                    active_notes,
                    pitch_hz,
                    envelope,
                    sidechain_duck,
                },
            );
        }

        let chord_symbol = expanded
            .chord_spans
            .iter()
            .rev()
            .find(|cs| cs.start_sec <= t1 && cs.end_sec >= t0)
            .map(|cs| cs.symbol.clone());

        frames.push(MusicTriggersFrame {
            channels: ch_triggers,
            kick: kick_gate,
            snare: snare_gate,
            hat: hat_gate,
            bass_note,
            lead_note,
            chord_symbol,
            sidechain: max_sidechain,
        });
    }

    MusicTriggerTrack { fps, frames }
}

fn frame_rms_stereo(pcm: &[f32], s0: usize, s1: usize) -> f32 {
    let total = pcm.len() / 2;
    if total == 0 || s0 >= total {
        return 0.0;
    }
    let end = s1.min(total);
    let len = (end - s0).max(1) as f32;
    let mut sum_sq = 0.0f32;
    for i in s0..end {
        let l = pcm[i * 2];
        let r = pcm[i * 2 + 1];
        sum_sq += 0.5 * (l * l + r * r);
    }
    (sum_sq / len).sqrt().clamp(0.0, 1.0)
}

fn frame_max_slice(buf: &[f32], s0: usize, s1: usize) -> f32 {
    if buf.is_empty() || s0 >= buf.len() {
        return 0.0;
    }
    let end = s1.min(buf.len());
    buf[s0..end]
        .iter()
        .copied()
        .fold(0.0f32, f32::max)
        .clamp(0.0, 1.0)
}
