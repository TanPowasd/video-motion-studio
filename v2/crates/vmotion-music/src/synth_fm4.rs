//! 4-Operator FM Synthesizer supporting 6 classic routing algorithms, ratios, feedback,
//! per-operator ADSR envelopes, and portamento/glide.

use crate::drums_sampler::{AdsrEnvelope, equal_power_pan};
use crate::schema::Fm4SynthSpec;
use crate::synth::{MAX_POLYPHONY, pick_voice_slot};
use crate::theory::midi_to_freq_hz;
use std::f32::consts::TAU;

/// Polyphonic 4-Operator FM synthesizer supporting 6 classic routing algorithms.
#[derive(Debug, Clone)]
pub struct Fm4Synth {
    spec: Fm4SynthSpec,
    sample_rate: f32,
    voices: Vec<Fm4Voice>,
    last_midi: Option<f32>,
    voice_age_counter: u64,
}

#[derive(Debug, Clone)]
struct Fm4Voice {
    active: bool,
    gate: bool,
    age: u64,
    note_midi: u8,
    current_midi: f32,
    target_midi: f32,
    glide_rate: f32,
    velocity: f32,
    pan: f32,
    phases: [f32; 4],
    prev1: [f32; 4],
    prev2: [f32; 4],
    envs: [AdsrEnvelope; 4],
}

impl Fm4Synth {
    /// Construct a deterministic 4-Operator FM synthesizer.
    pub fn new(spec: Fm4SynthSpec, sample_rate: u32) -> Self {
        let sr = (sample_rate.max(8_000)) as f32;
        let default_envs = [
            AdsrEnvelope::new(spec.operators[0].adsr, sr),
            AdsrEnvelope::new(spec.operators[1].adsr, sr),
            AdsrEnvelope::new(spec.operators[2].adsr, sr),
            AdsrEnvelope::new(spec.operators[3].adsr, sr),
        ];
        let voices = (0..MAX_POLYPHONY)
            .map(|_| Fm4Voice {
                active: false,
                gate: false,
                age: 0,
                note_midi: 60,
                current_midi: 60.0,
                target_midi: 60.0,
                glide_rate: 0.0,
                velocity: 0.0,
                pan: 0.0,
                phases: [0.0; 4],
                prev1: [0.0; 4],
                prev2: [0.0; 4],
                envs: default_envs,
            })
            .collect();
        Self {
            spec,
            sample_rate: sr,
            voices,
            last_midi: None,
            voice_age_counter: 0,
        }
    }

    /// Trigger an FM4 note with optional portamento slide.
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
            self.spec.glide_sec.max(0.035)
        } else {
            self.spec.glide_sec
        };
        let glide_rate = if (target_midi - start_midi).abs() > 1e-4 && glide_sec > 1e-4 {
            (target_midi - start_midi) / (glide_sec * self.sample_rate)
        } else {
            0.0
        };
        self.last_midi = Some(target_midi);

        let mut envs = [
            AdsrEnvelope::new(self.spec.operators[0].adsr, self.sample_rate),
            AdsrEnvelope::new(self.spec.operators[1].adsr, self.sample_rate),
            AdsrEnvelope::new(self.spec.operators[2].adsr, self.sample_rate),
            AdsrEnvelope::new(self.spec.operators[3].adsr, self.sample_rate),
        ];
        for e in &mut envs {
            e.trigger();
        }

        self.voices[slot] = Fm4Voice {
            active: true,
            gate: true,
            age: self.voice_age_counter,
            note_midi: midi,
            current_midi: if glide_rate.abs() > 0.0 {
                start_midi
            } else {
                target_midi
            },
            target_midi,
            glide_rate,
            velocity: velocity.clamp(0.05, 1.0),
            pan: pan.clamp(-1.0, 1.0),
            phases: [0.0; 4],
            prev1: [0.0; 4],
            prev2: [0.0; 4],
            envs,
        };
    }

    /// Release voices playing `midi`.
    pub fn note_off(&mut self, midi: u8) {
        for v in &mut self.voices {
            if v.active && v.gate && v.note_midi == midi {
                v.gate = false;
                for e in &mut v.envs {
                    e.release();
                }
            }
        }
    }

    /// Render the next stereo sample `(left, right)`.
    pub fn next_sample(&mut self) -> (f32, f32) {
        let inv_sr = 1.0 / self.sample_rate;
        let alg = self.spec.algorithm.clamp(1, 6);
        let ops = &self.spec.operators;

        let mut out_l = 0.0f32;
        let mut out_r = 0.0f32;

        for v in &mut self.voices {
            if !v.active {
                continue;
            }
            if v.glide_rate != 0.0 {
                let next_m = v.current_midi + v.glide_rate;
                let crossed = (v.glide_rate > 0.0 && next_m >= v.target_midi)
                    || (v.glide_rate < 0.0 && next_m <= v.target_midi);
                if crossed {
                    v.current_midi = v.target_midi;
                    v.glide_rate = 0.0;
                } else {
                    v.current_midi = next_m;
                }
            }

            let base_freq = midi_to_freq_hz(f64::from(v.current_midi)) as f32;
            let mut env_vals = [0.0f32; 4];
            let mut any_active = false;
            for i in 0..4 {
                env_vals[i] = v.envs[i].next_sample();
                if v.envs[i].is_active() {
                    any_active = true;
                }
                let det = 2.0f32.powf(ops[i].detune_cents / 1200.0);
                let freq = base_freq * ops[i].ratio.max(0.05) * det;
                v.phases[i] = (v.phases[i] + freq * inv_sr).fract();
            }
            if !any_active {
                v.active = false;
                continue;
            }

            let eval_op = |idx: usize, pm: f32, v: &mut Fm4Voice| -> f32 {
                let fb = ops[idx].feedback.clamp(0.0, 1.0) * 1.4;
                let self_mod = 0.5 * (v.prev1[idx] + v.prev2[idx]) * fb;
                let s = (v.phases[idx] * TAU + pm + self_mod).sin()
                    * env_vals[idx]
                    * ops[idx].level.clamp(0.0, 8.0);
                v.prev2[idx] = v.prev1[idx];
                v.prev1[idx] = s;
                s
            };

            let mono = match alg {
                1 => {
                    let o4 = eval_op(3, 0.0, v);
                    let o3 = eval_op(2, o4, v);
                    let o2 = eval_op(1, o3, v);
                    eval_op(0, o2, v)
                }
                2 => {
                    let o4 = eval_op(3, 0.0, v);
                    let o3 = eval_op(2, 0.0, v);
                    let o2 = eval_op(1, o4 + o3, v);
                    eval_op(0, o2, v)
                }
                3 => {
                    let o4 = eval_op(3, 0.0, v);
                    let o3 = eval_op(2, o4, v);
                    let o2 = eval_op(1, 0.0, v);
                    eval_op(0, o3 + o2, v)
                }
                4 => {
                    let o4 = eval_op(3, 0.0, v);
                    let o3 = eval_op(2, o4, v);
                    let o2 = eval_op(1, 0.0, v);
                    let o1 = eval_op(0, o2, v);
                    (o1 + o3) * 0.55
                }
                5 => {
                    let o4 = eval_op(3, 0.0, v);
                    let o3 = eval_op(2, o4, v);
                    let o2 = eval_op(1, o4, v);
                    let o1 = eval_op(0, o4, v);
                    (o1 + o2 + o3) * 0.4
                }
                _ => {
                    let o4 = eval_op(3, 0.0, v);
                    let o3 = eval_op(2, 0.0, v);
                    let o2 = eval_op(1, 0.0, v);
                    let o1 = eval_op(0, 0.0, v);
                    (o1 + o2 + o3 + o4) * 0.32
                }
            };

            let (pl, pr) = equal_power_pan(v.pan);
            let gain = v.velocity * 0.55;
            out_l += mono * gain * pl;
            out_r += mono * gain * pr;
        }
        (out_l, out_r)
    }
}
