//! Pure Rust sample-accurate polyphonic DSP synthesizers:
//! - Polyphonic Subtractive / Wavetable Synth (dual osc + sub, up to 7-voice unison w/ stereo spread,
//!   dual ADSR, LFO modulation, 4-pole nonlinear Ladder / TPT SVF filter, portamento/glide)
//! - 4-Operator FM Synth (re-exported from `synth_fm4`)
//! - Physical Drum Synth, `.wav` Sampler, and `.sf2` SoundFont (re-exported from `drums_sampler`).

pub use crate::drums_sampler::{AdsrEnvelope, DrumSynth, SoundFontSynth, WavSampler};
pub use crate::synth_fm4::Fm4Synth;

use crate::drums_sampler::equal_power_pan;
use crate::error::MusicError;
use crate::schema::{
    LfoTarget, MusicInstrumentSpec, SubtractiveSynthSpec, SynthFilterType, SynthWaveform,
};
use crate::theory::midi_to_freq_hz;
use std::f32::consts::{PI, TAU};
use std::path::Path;
use vmotion_core::DeterministicRng;

pub(crate) const MAX_POLYPHONY: usize = 16;
const MAX_UNISON: usize = 7;

/// Per-block runtime parameter overrides driven by automation lanes.
#[derive(Debug, Clone, Copy, Default)]
pub struct SynthAutomationState {
    /// Optional filter cutoff override in Hz.
    pub cutoff_hz: Option<f32>,
    /// Optional filter resonance override `[0.0, 0.98]`.
    pub resonance: Option<f32>,
    /// Optional wavetable morph position `[0.0, 1.0]`.
    pub wavetable_pos: Option<f32>,
    /// Optional LFO depth override.
    pub lfo_depth: Option<f32>,
}

/// 4-pole nonlinear resonant ladder low-pass filter.
#[derive(Debug, Clone, Copy, Default)]
struct Ladder4pFilter {
    s1: f32,
    s2: f32,
    s3: f32,
    s4: f32,
}

impl Ladder4pFilter {
    #[inline]
    fn process(&mut self, input: f32, cutoff_hz: f32, resonance: f32, sr: f32) -> f32 {
        let fc = cutoff_hz.clamp(25.0, sr * 0.42);
        let f = (PI * fc / sr).tan().min(1.5);
        let g = f / (1.0 + f);
        let k = resonance.clamp(0.0, 0.96) * 3.8;
        let u = (input - k * self.s4).tanh();

        self.s1 += g * (u - self.s1);
        self.s2 += g * (self.s1 - self.s2);
        self.s3 += g * (self.s2 - self.s3);
        self.s4 += g * (self.s3 - self.s4);
        self.s4
    }
}

/// Cytomic TPT 2-pole State Variable Filter (unconditionally stable under fast modulation).
#[derive(Debug, Clone, Copy, Default)]
struct SvfFilter {
    ic1eq: f32,
    ic2eq: f32,
}

impl SvfFilter {
    #[inline]
    fn process(
        &mut self,
        input: f32,
        cutoff_hz: f32,
        resonance: f32,
        sr: f32,
        mode: SynthFilterType,
    ) -> f32 {
        let fc = cutoff_hz.clamp(25.0, sr * 0.44);
        let g = (PI * fc / sr).tan();
        let k = 2.0 - 1.92 * resonance.clamp(0.0, 0.98);
        let a1 = 1.0 / (1.0 + g * (g + k));
        let a2 = g * a1;
        let a3 = g * a2;
        let v3 = input - self.ic2eq;
        let v1 = a1 * self.ic1eq + a2 * v3;
        let v2 = self.ic2eq + a2 * self.ic1eq + a3 * v3;
        self.ic1eq = 2.0 * v1 - self.ic1eq;
        self.ic2eq = 2.0 * v2 - self.ic2eq;
        match mode {
            SynthFilterType::SvfLp | SynthFilterType::Ladder4p => v2,
            SynthFilterType::SvfBp => v1,
            SynthFilterType::SvfHp => input - k * v1 - v2,
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct StereoVoiceFilter {
    ladder_l: Ladder4pFilter,
    ladder_r: Ladder4pFilter,
    svf_l: SvfFilter,
    svf_r: SvfFilter,
}

impl StereoVoiceFilter {
    #[inline]
    fn process(
        &mut self,
        l: f32,
        r: f32,
        cutoff_hz: f32,
        resonance: f32,
        sr: f32,
        kind: SynthFilterType,
    ) -> (f32, f32) {
        match kind {
            SynthFilterType::Ladder4p => (
                self.ladder_l.process(l, cutoff_hz, resonance, sr),
                self.ladder_r.process(r, cutoff_hz, resonance, sr),
            ),
            other => (
                self.svf_l.process(l, cutoff_hz, resonance, sr, other),
                self.svf_r.process(r, cutoff_hz, resonance, sr, other),
            ),
        }
    }
}

/// Polyphonic Subtractive / Wavetable synthesizer.
#[derive(Debug, Clone)]
pub struct SubtractiveSynth {
    spec: SubtractiveSynthSpec,
    sample_rate: f32,
    voices: Vec<SubVoice>,
    last_midi: Option<f32>,
    voice_age_counter: u64,
    rng: DeterministicRng,
}

#[derive(Debug, Clone)]
struct SubVoice {
    active: bool,
    gate: bool,
    age: u64,
    note_midi: u8,
    current_midi: f32,
    target_midi: f32,
    glide_rate_per_sample: f32,
    velocity: f32,
    pan: f32,
    osc1_phases: [f32; MAX_UNISON],
    osc2_phases: [f32; MAX_UNISON],
    sub_phase: f32,
    lfo_phase: f32,
    amp_env: AdsrEnvelope,
    flt_env: AdsrEnvelope,
    filter: StereoVoiceFilter,
    noise_rng: DeterministicRng,
}

impl SubtractiveSynth {
    /// Construct a new deterministic Subtractive / Wavetable synth.
    pub fn new(
        mut spec: SubtractiveSynthSpec,
        is_wavetable: bool,
        sample_rate: u32,
        seed: u64,
    ) -> Self {
        if is_wavetable && spec.osc1_wave == SynthWaveform::Saw {
            spec.osc1_wave = SynthWaveform::Wavetable;
        }
        let sr = (sample_rate.max(8_000)) as f32;
        let flt_adsr = spec.filter_adsr.unwrap_or(spec.amp_adsr);
        let voices = (0..MAX_POLYPHONY)
            .map(|i| SubVoice {
                active: false,
                gate: false,
                age: 0,
                note_midi: 60,
                current_midi: 60.0,
                target_midi: 60.0,
                glide_rate_per_sample: 0.0,
                velocity: 0.0,
                pan: 0.0,
                osc1_phases: [0.0; MAX_UNISON],
                osc2_phases: [0.0; MAX_UNISON],
                sub_phase: 0.0,
                lfo_phase: 0.0,
                amp_env: AdsrEnvelope::new(spec.amp_adsr, sr),
                flt_env: AdsrEnvelope::new(flt_adsr, sr),
                filter: StereoVoiceFilter::default(),
                noise_rng: DeterministicRng::from_seed(seed).fork(i as u64 + 101),
            })
            .collect();
        Self {
            spec,
            sample_rate: sr,
            voices,
            last_midi: None,
            voice_age_counter: 0,
            rng: DeterministicRng::from_seed(seed ^ 0x50B7_A001),
        }
    }

    /// Trigger a note with optional portamento (`slide`) or explicit `slide_to_midi` ramp.
    pub fn note_on(
        &mut self,
        midi: u8,
        velocity: f32,
        pan: f32,
        slide: bool,
        slide_to_midi: Option<u8>,
        duration_sec: f32,
    ) {
        let slot = pick_voice_slot(&self.voices, |v| v.active, |v| v.gate, |v| v.age);
        self.voice_age_counter += 1;

        let start_midi = if slide {
            self.last_midi.unwrap_or(f32::from(midi))
        } else {
            f32::from(midi)
        };
        let target_midi = slide_to_midi.map(f32::from).unwrap_or(f32::from(midi));
        let glide_sec = if slide_to_midi.is_some() {
            duration_sec.max(0.01)
        } else if slide {
            self.spec.glide_sec.max(0.04)
        } else {
            self.spec.glide_sec
        };
        let glide_rate = if (target_midi - start_midi).abs() > 1e-4 && glide_sec > 1e-4 {
            (target_midi - start_midi) / (glide_sec * self.sample_rate)
        } else {
            0.0
        };
        self.last_midi = Some(target_midi);

        let mut osc1_phases = [0.0f32; MAX_UNISON];
        let mut osc2_phases = [0.0f32; MAX_UNISON];
        let unison = usize::from(self.spec.unison_voices.clamp(1, MAX_UNISON as u8));
        for i in 1..unison {
            osc1_phases[i] = self.rng.next_f32();
            osc2_phases[i] = self.rng.next_f32();
        }

        let flt_adsr = self.spec.filter_adsr.unwrap_or(self.spec.amp_adsr);
        let mut amp_env = AdsrEnvelope::new(self.spec.amp_adsr, self.sample_rate);
        let mut flt_env = AdsrEnvelope::new(flt_adsr, self.sample_rate);
        amp_env.trigger();
        flt_env.trigger();

        let v = &mut self.voices[slot];
        v.active = true;
        v.gate = true;
        v.age = self.voice_age_counter;
        v.note_midi = midi;
        v.current_midi = if glide_rate.abs() > 0.0 {
            start_midi
        } else {
            target_midi
        };
        v.target_midi = target_midi;
        v.glide_rate_per_sample = glide_rate;
        v.velocity = velocity.clamp(0.05, 1.0);
        v.pan = pan.clamp(-1.0, 1.0);
        v.osc1_phases = osc1_phases;
        v.osc2_phases = osc2_phases;
        v.sub_phase = 0.0;
        v.lfo_phase = 0.0;
        v.amp_env = amp_env;
        v.flt_env = flt_env;
        v.filter = StereoVoiceFilter::default();
    }

    /// Release all voices sounding `midi`.
    pub fn note_off(&mut self, midi: u8) {
        for v in &mut self.voices {
            if v.active && v.gate && v.note_midi == midi {
                v.gate = false;
                v.amp_env.release();
                v.flt_env.release();
            }
        }
    }

    /// Render the next stereo sample `(left, right)` using current `auto` overrides.
    pub fn next_sample(&mut self, auto: SynthAutomationState) -> (f32, f32) {
        let sr = self.sample_rate;
        let inv_sr = 1.0 / sr;
        let unison = usize::from(self.spec.unison_voices.clamp(1, MAX_UNISON as u8));
        let unison_norm = 1.0 / (unison as f32).sqrt();
        let detune_cents = self.spec.unison_detune_cents.clamp(0.0, 100.0);
        let spread = self.spec.stereo_spread.clamp(0.0, 1.0);
        let base_cutoff = auto.cutoff_hz.unwrap_or(self.spec.cutoff_hz);
        let resonance = auto.resonance.unwrap_or(self.spec.resonance);
        let wt_pos = auto
            .wavetable_pos
            .unwrap_or(self.spec.wavetable_pos)
            .clamp(0.0, 1.0);
        let lfo_depth = auto.lfo_depth.unwrap_or(self.spec.lfo_depth);
        let lfo_rate = self.spec.lfo_rate_hz.max(0.0);
        let osc2_mix = self.spec.osc2_mix.clamp(0.0, 1.0);
        let sub_mix = self.spec.sub_osc_mix.clamp(0.0, 1.0);
        let osc2_ratio = 2.0f32.powf(self.spec.osc2_semitones / 12.0);

        let mut out_l = 0.0f32;
        let mut out_r = 0.0f32;

        for v in &mut self.voices {
            if !v.active {
                continue;
            }
            let amp = v.amp_env.next_sample();
            if !v.amp_env.is_active() {
                v.active = false;
                continue;
            }
            let flt = v.flt_env.next_sample();

            if v.glide_rate_per_sample != 0.0 {
                let next_m = v.current_midi + v.glide_rate_per_sample;
                let crossed = (v.glide_rate_per_sample > 0.0 && next_m >= v.target_midi)
                    || (v.glide_rate_per_sample < 0.0 && next_m <= v.target_midi);
                if crossed {
                    v.current_midi = v.target_midi;
                    v.glide_rate_per_sample = 0.0;
                } else {
                    v.current_midi = next_m;
                }
            }

            let lfo_val = if lfo_rate > 0.0 && lfo_depth.abs() > 1e-6 {
                v.lfo_phase = (v.lfo_phase + lfo_rate * inv_sr).fract();
                (v.lfo_phase * TAU).sin() * lfo_depth
            } else {
                0.0
            };

            let pitch_mod = if self.spec.lfo_target == LfoTarget::Pitch {
                lfo_val
            } else {
                0.0
            };
            let base_freq = midi_to_freq_hz(f64::from(v.current_midi + pitch_mod)) as f32;

            let mut acc_l = 0.0f32;
            let mut acc_r = 0.0f32;

            for u in 0..unison {
                let norm_pos = if unison == 1 {
                    0.0
                } else {
                    (u as f32 / (unison - 1) as f32) * 2.0 - 1.0
                };
                let detune_ratio = 2.0f32.powf((norm_pos * detune_cents) / 1200.0);
                let f1 = base_freq * detune_ratio;
                let dt1 = (f1 * inv_sr).clamp(1e-6, 0.45);
                v.osc1_phases[u] = (v.osc1_phases[u] + dt1).fract();
                let mut sample = eval_osc(
                    self.spec.osc1_wave,
                    v.osc1_phases[u],
                    dt1,
                    wt_pos,
                    &mut v.noise_rng,
                );

                if let Some(w2) = self.spec.osc2_wave
                    && osc2_mix > 1e-4
                {
                    let f2 = f1 * osc2_ratio;
                    let dt2 = (f2 * inv_sr).clamp(1e-6, 0.45);
                    v.osc2_phases[u] = (v.osc2_phases[u] + dt2).fract();
                    let s2 = eval_osc(w2, v.osc2_phases[u], dt2, wt_pos, &mut v.noise_rng);
                    sample = sample * (1.0 - osc2_mix * 0.5) + s2 * osc2_mix;
                }

                let (ul, ur) = equal_power_pan(norm_pos * spread);
                acc_l += sample * ul;
                acc_r += sample * ur;
            }
            acc_l *= unison_norm;
            acc_r *= unison_norm;

            if sub_mix > 1e-4 {
                let sub_dt = (base_freq * 0.5 * inv_sr).clamp(1e-6, 0.45);
                v.sub_phase = (v.sub_phase + sub_dt).fract();
                let sub = (v.sub_phase * TAU).sin() * sub_mix;
                acc_l += sub;
                acc_r += sub;
            }

            let cutoff_mod = if self.spec.lfo_target == LfoTarget::Cutoff {
                lfo_val
            } else {
                0.0
            };
            let cutoff = base_cutoff + self.spec.filter_env_amount_hz * flt + cutoff_mod;
            let (fl, fr) = v
                .filter
                .process(acc_l, acc_r, cutoff, resonance, sr, self.spec.filter_type);

            let amp_mod = if self.spec.lfo_target == LfoTarget::Amp {
                (1.0 + lfo_val * 0.5).clamp(0.0, 2.0)
            } else {
                1.0
            };
            let pan_mod = if self.spec.lfo_target == LfoTarget::Pan {
                lfo_val
            } else {
                0.0
            };
            let (pl, pr) = equal_power_pan(v.pan + pan_mod);
            let gain = amp * v.velocity * amp_mod * 0.45;
            out_l += fl * gain * pl;
            out_r += fr * gain * pr;
        }

        (out_l, out_r)
    }
}

#[inline]
fn poly_blep(t: f32, dt: f32) -> f32 {
    if t < dt {
        let x = t / dt;
        x + x - x * x - 1.0
    } else if t > 1.0 - dt {
        let x = (t - 1.0) / dt;
        x * x + x + x + 1.0
    } else {
        0.0
    }
}

#[inline]
fn eval_osc(
    wave: SynthWaveform,
    phase: f32,
    dt: f32,
    wt_pos: f32,
    rng: &mut DeterministicRng,
) -> f32 {
    match wave {
        SynthWaveform::Sine => (phase * TAU).sin(),
        SynthWaveform::Triangle => 1.0 - 4.0 * (phase - 0.5).abs(),
        SynthWaveform::Saw => 2.0 * phase - 1.0 - poly_blep(phase, dt),
        SynthWaveform::Square => {
            let raw = if phase < 0.5 { 1.0 } else { -1.0 };
            raw + poly_blep(phase, dt) - poly_blep((phase + 0.5).fract(), dt)
        }
        SynthWaveform::Pulse => {
            let duty = 0.25;
            let raw = if phase < duty { 1.0 } else { -1.0 };
            raw + poly_blep(phase, dt) - poly_blep((phase + (1.0 - duty)).fract(), dt)
        }
        SynthWaveform::Noise => rng.range_f32(-1.0, 1.0),
        SynthWaveform::Supersaw => {
            let s0 = 2.0 * phase - 1.0 - poly_blep(phase, dt);
            let p1 = (phase * 1.006 + 0.17).fract();
            let p2 = (phase * 0.994 + 0.63).fract();
            let s1 = 2.0 * p1 - 1.0 - poly_blep(p1, dt);
            let s2 = 2.0 * p2 - 1.0 - poly_blep(p2, dt);
            s0 * 0.52 + s1 * 0.28 + s2 * 0.28
        }
        SynthWaveform::Wavetable => eval_morph_wavetable(phase, wt_pos),
    }
}

#[inline]
fn eval_morph_wavetable(phase: f32, wt_pos: f32) -> f32 {
    let theta = phase * TAU;
    let f0 = theta.sin() + 0.45 * (2.0 * theta).sin() + 0.22 * (3.0 * theta).sin();
    let f1 = 0.8 * theta.sin() + 0.55 * (3.0 * theta).sin() + 0.35 * (5.0 * theta).sin();
    let f2 = 0.7 * theta.sin()
        + 0.4 * (2.0 * theta).sin()
        + 0.45 * (4.0 * theta).sin()
        + 0.3 * (7.0 * theta).sin();
    let f3 = (theta + 0.9 * (2.0 * theta).sin()).sin() * 0.85 + 0.35 * (6.0 * theta).sin();

    let scaled = wt_pos.clamp(0.0, 1.0) * 3.0;
    let mixed = if scaled < 1.0 {
        f0 + (f1 - f0) * scaled
    } else if scaled < 2.0 {
        f1 + (f2 - f1) * (scaled - 1.0)
    } else {
        f2 + (f3 - f2) * (scaled - 2.0)
    };
    mixed * 0.58
}

pub(crate) fn pick_voice_slot<T>(
    voices: &[T],
    is_active: impl Fn(&T) -> bool,
    is_gate: impl Fn(&T) -> bool,
    age: impl Fn(&T) -> u64,
) -> usize {
    if let Some(idx) = voices.iter().position(|v| !is_active(v)) {
        return idx;
    }
    if let Some((idx, _)) = voices
        .iter()
        .enumerate()
        .filter(|(_, v)| !is_gate(v))
        .min_by_key(|(_, v)| age(v))
    {
        return idx;
    }
    voices
        .iter()
        .enumerate()
        .min_by_key(|(_, v)| age(v))
        .map(|(idx, _)| idx)
        .unwrap_or(0)
}

/// Polymorphic channel synthesis engine wrapping all supported instrument types.
pub enum ChannelSynth {
    /// Subtractive or Wavetable synthesizer.
    Subtractive(SubtractiveSynth),
    /// 4-Operator FM synthesizer.
    Fm4(Fm4Synth),
    /// Physical-modeled 808/909 drum synthesizer.
    Drum(DrumSynth),
    /// `.wav` pitched one-shot / multi-sample sampler.
    Sampler(WavSampler),
    /// `.sf2` SoundFont 2 synthesizer via `rustysynth`.
    Soundfont(Box<SoundFontSynth>),
}

impl ChannelSynth {
    /// Instantiate the runtime DSP engine for a channel's `MusicInstrumentSpec`.
    pub fn from_spec(
        spec: &MusicInstrumentSpec,
        base_dir: &Path,
        sample_rate: u32,
        seed: u64,
    ) -> Result<Self, MusicError> {
        match spec {
            MusicInstrumentSpec::Subtractive(s) => Ok(Self::Subtractive(SubtractiveSynth::new(
                s.clone(),
                false,
                sample_rate,
                seed,
            ))),
            MusicInstrumentSpec::Wavetable(s) => Ok(Self::Subtractive(SubtractiveSynth::new(
                s.clone(),
                true,
                sample_rate,
                seed,
            ))),
            MusicInstrumentSpec::Fm4(f) => Ok(Self::Fm4(Fm4Synth::new(f.clone(), sample_rate))),
            MusicInstrumentSpec::DrumSynth(d) => {
                Ok(Self::Drum(DrumSynth::new(d.clone(), sample_rate, seed)))
            }
            MusicInstrumentSpec::Sampler(s) => {
                Ok(Self::Sampler(WavSampler::load(s, base_dir, sample_rate)?))
            }
            MusicInstrumentSpec::Soundfont(sf) => Ok(Self::Soundfont(Box::new(
                SoundFontSynth::load(sf, base_dir, sample_rate)?,
            ))),
        }
    }

    /// Trigger a note-on event on this channel.
    pub fn note_on(
        &mut self,
        midi: u8,
        velocity: f32,
        pan: f32,
        slide: bool,
        slide_to_midi: Option<u8>,
        duration_sec: f32,
    ) {
        match self {
            Self::Subtractive(s) => {
                s.note_on(midi, velocity, pan, slide, slide_to_midi, duration_sec)
            }
            Self::Fm4(f) => f.note_on(midi, velocity, pan, slide, slide_to_midi, duration_sec),
            Self::Drum(d) => d.trigger(velocity, pan),
            Self::Sampler(s) => s.note_on(midi, velocity, pan),
            Self::Soundfont(sf) => sf.note_on(midi, velocity),
        }
    }

    /// Release a note-off event on this channel.
    pub fn note_off(&mut self, midi: u8) {
        match self {
            Self::Subtractive(s) => s.note_off(midi),
            Self::Fm4(f) => f.note_off(midi),
            Self::Drum(_) => {}
            Self::Sampler(s) => s.note_off(midi),
            Self::Soundfont(sf) => sf.note_off(midi),
        }
    }

    /// Render a contiguous stereo block of length `left.len()` into `left` and `right`.
    pub fn render_block(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        auto: SynthAutomationState,
    ) {
        match self {
            Self::Subtractive(s) => {
                for (l, r) in left.iter_mut().zip(right.iter_mut()) {
                    let (sl, sr) = s.next_sample(auto);
                    *l = sl;
                    *r = sr;
                }
            }
            Self::Fm4(f) => {
                for (l, r) in left.iter_mut().zip(right.iter_mut()) {
                    let (sl, sr) = f.next_sample();
                    *l = sl;
                    *r = sr;
                }
            }
            Self::Drum(d) => {
                for (l, r) in left.iter_mut().zip(right.iter_mut()) {
                    let (sl, sr) = d.next_sample();
                    *l = sl;
                    *r = sr;
                }
            }
            Self::Sampler(s) => {
                for (l, r) in left.iter_mut().zip(right.iter_mut()) {
                    let (sl, sr) = s.next_sample();
                    *l = sl;
                    *r = sr;
                }
            }
            Self::Soundfont(sf) => sf.render_block(left, right),
        }
    }
}
