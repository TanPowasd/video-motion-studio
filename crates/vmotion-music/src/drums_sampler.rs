//! Physical-modeled 808/909 Drum Synth, `.wav` multi-sample Sampler, and `.sf2` SoundFont engine.

use crate::error::MusicError;
use crate::schema::{AdsrSpec, DrumSynthSpec, DrumVoiceKind, SamplerSpec, SoundFontSpec};
use crate::theory::resolve_pitch;
use std::f32::consts::{PI, TAU};
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use vmotion_audio::AudioTrack;
use vmotion_core::DeterministicRng;

/// Lightweight ADSR envelope generator reused across synth and sampler engines.
#[derive(Debug, Clone, Copy)]
pub struct AdsrEnvelope {
    spec: AdsrSpec,
    stage: EnvStage,
    level: f32,
    sample_rate: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EnvStage {
    Idle,
    Attack,
    Decay,
    Sustain,
    Release,
}

impl AdsrEnvelope {
    /// Construct a new idle ADSR envelope at `sample_rate` Hz.
    pub fn new(spec: AdsrSpec, sample_rate: f32) -> Self {
        Self {
            spec: AdsrSpec {
                attack_sec: spec.attack_sec.clamp(0.0005, 10.0),
                decay_sec: spec.decay_sec.clamp(0.0005, 10.0),
                sustain: spec.sustain.clamp(0.0, 1.0),
                release_sec: spec.release_sec.clamp(0.001, 15.0),
            },
            stage: EnvStage::Idle,
            level: 0.0,
            sample_rate: sample_rate.max(8_000.0),
        }
    }

    /// Trigger the envelope into the attack stage.
    pub fn trigger(&mut self) {
        self.stage = EnvStage::Attack;
    }

    /// Release the envelope smoothly from its current level.
    pub fn release(&mut self) {
        if self.stage != EnvStage::Idle {
            self.stage = EnvStage::Release;
        }
    }

    /// Returns `true` while the envelope has audible energy.
    #[inline]
    pub fn is_active(&self) -> bool {
        self.stage != EnvStage::Idle
    }

    /// Advance by one sample and return the amplitude in `[0.0, 1.0]`.
    #[inline]
    pub fn next_sample(&mut self) -> f32 {
        match self.stage {
            EnvStage::Idle => 0.0,
            EnvStage::Attack => {
                let inc = 1.0 / (self.spec.attack_sec * self.sample_rate).max(1.0);
                self.level += inc;
                if self.level >= 1.0 {
                    self.level = 1.0;
                    self.stage = EnvStage::Decay;
                }
                self.level
            }
            EnvStage::Decay => {
                let coeff = (-4.6 / (self.spec.decay_sec * self.sample_rate).max(1.0)).exp();
                self.level = self.spec.sustain + (self.level - self.spec.sustain) * coeff;
                if (self.level - self.spec.sustain).abs() < 1e-4 {
                    self.level = self.spec.sustain;
                    self.stage = EnvStage::Sustain;
                }
                self.level
            }
            EnvStage::Sustain => self.spec.sustain,
            EnvStage::Release => {
                let coeff = (-6.0 / (self.spec.release_sec * self.sample_rate).max(1.0)).exp();
                self.level *= coeff;
                if self.level < 1e-4 {
                    self.level = 0.0;
                    self.stage = EnvStage::Idle;
                }
                self.level
            }
        }
    }
}

/// Physical-modeled 808/909 polyphonic drum synthesizer.
#[derive(Debug, Clone)]
pub struct DrumSynth {
    spec: DrumSynthSpec,
    sample_rate: f32,
    voices: Vec<DrumVoiceState>,
    rng: DeterministicRng,
}

#[derive(Debug, Clone)]
struct DrumVoiceState {
    active: bool,
    t: f32,
    velocity: f32,
    pan: f32,
    phase1: f32,
    phase2: f32,
    hat_phases: [f32; 6],
    bp_ic1: f32,
    bp_ic2: f32,
    hp_prev_in: f32,
    hp_prev_out: f32,
    noise_rng: DeterministicRng,
}

impl DrumSynth {
    /// Construct a deterministic drum synthesizer for `spec`.
    pub fn new(spec: DrumSynthSpec, sample_rate: u32, seed: u64) -> Self {
        let sr = (sample_rate.max(8_000)) as f32;
        let voices = (0..8)
            .map(|i| DrumVoiceState {
                active: false,
                t: 0.0,
                velocity: 0.0,
                pan: 0.0,
                phase1: 0.0,
                phase2: 0.0,
                hat_phases: [0.0; 6],
                bp_ic1: 0.0,
                bp_ic2: 0.0,
                hp_prev_in: 0.0,
                hp_prev_out: 0.0,
                noise_rng: DeterministicRng::from_seed(seed).fork(i as u64 + 17),
            })
            .collect();
        Self {
            spec,
            sample_rate: sr,
            voices,
            rng: DeterministicRng::from_seed(seed ^ 0xD00D_F00D),
        }
    }

    /// Trigger a drum hit with normalized `velocity` and stereo `pan`.
    pub fn trigger(&mut self, velocity: f32, pan: f32) {
        let slot = self
            .voices
            .iter()
            .position(|v| !v.active)
            .unwrap_or_else(|| {
                self.voices
                    .iter()
                    .enumerate()
                    .max_by(|a, b| a.1.t.total_cmp(&b.1.t))
                    .map(|(idx, _)| idx)
                    .unwrap_or(0)
            });
        let voice_seed = self.rng.next_u64();
        let v = &mut self.voices[slot];
        v.active = true;
        v.t = 0.0;
        v.velocity = velocity.clamp(0.05, 1.0);
        v.pan = pan.clamp(-1.0, 1.0);
        v.phase1 = 0.0;
        v.phase2 = 0.0;
        v.hat_phases = [0.0; 6];
        v.bp_ic1 = 0.0;
        v.bp_ic2 = 0.0;
        v.hp_prev_in = 0.0;
        v.hp_prev_out = 0.0;
        v.noise_rng = DeterministicRng::from_seed(voice_seed);
    }

    /// Render the next stereo sample `(left, right)`.
    pub fn next_sample(&mut self) -> (f32, f32) {
        let dt = 1.0 / self.sample_rate;
        let mut out_l = 0.0f32;
        let mut out_r = 0.0f32;
        let drive = 1.0 + self.spec.drive.clamp(0.0, 2.5) * 2.2;
        let punch = self.spec.punch.clamp(0.0, 1.0);
        let tone = self.spec.tone.clamp(0.0, 1.0);

        for v in &mut self.voices {
            if !v.active {
                continue;
            }
            let sample = match self.spec.voice {
                DrumVoiceKind::Kick => synth_kick(v, &self.spec, dt, punch, tone),
                DrumVoiceKind::Snare => synth_snare(v, &self.spec, dt, self.sample_rate, punch, tone),
                DrumVoiceKind::Clap => synth_clap(v, &self.spec, self.sample_rate, tone),
                DrumVoiceKind::ClosedHat => {
                    synth_hat(v, &self.spec, dt, self.sample_rate, tone, false)
                }
                DrumVoiceKind::OpenHat => synth_hat(v, &self.spec, dt, self.sample_rate, tone, true),
                DrumVoiceKind::Rim => synth_rim(v, &self.spec, dt, tone),
                DrumVoiceKind::Tom => synth_tom(v, &self.spec, dt, punch, tone),
            };
            let driven = (sample * drive).tanh() / drive.sqrt() * v.velocity;
            let (gl, gr) = equal_power_pan(v.pan);
            out_l += driven * gl;
            out_r += driven * gr;
            v.t += dt;
        }
        (out_l, out_r)
    }
}

fn synth_kick(v: &mut DrumVoiceState, spec: &DrumSynthSpec, dt: f32, punch: f32, tone: f32) -> f32 {
    let base_hz = spec.tune_hz.unwrap_or(48.0).clamp(28.0, 120.0);
    let decay = spec.decay_sec.unwrap_or(0.32).clamp(0.08, 1.6);
    if v.t > decay * 2.4 {
        v.active = false;
        return 0.0;
    }
    let pitch_env = (-v.t * (28.0 + punch * 36.0)).exp();
    let freq = base_hz * (1.0 + (2.5 + punch * 3.8) * pitch_env);
    v.phase1 = (v.phase1 + freq * dt).fract();
    let amp_env = (-v.t / decay * 3.2).exp() * (v.t / 0.0012).min(1.0);
    let body = (v.phase1 * TAU).sin();
    let click = (-v.t * 420.0).exp() * (0.25 + tone * 0.45) * (v.phase1 * TAU * 3.0).cos();
    (body * amp_env + click) * 0.95
}

fn synth_snare(
    v: &mut DrumVoiceState,
    spec: &DrumSynthSpec,
    dt: f32,
    sr: f32,
    punch: f32,
    tone: f32,
) -> f32 {
    let base_hz = spec.tune_hz.unwrap_or(185.0).clamp(110.0, 340.0);
    let decay = spec.decay_sec.unwrap_or(0.21).clamp(0.06, 0.9);
    if v.t > decay * 2.5 {
        v.active = false;
        return 0.0;
    }
    let pitch_sweep = 1.0 + 0.65 * punch * (-v.t * 65.0).exp();
    v.phase1 = (v.phase1 + base_hz * pitch_sweep * dt).fract();
    v.phase2 = (v.phase2 + base_hz * 1.72 * dt).fract();
    let body_env = (-v.t / (decay * 0.55) * 3.5).exp();
    let body = ((v.phase1 * TAU).sin() * 0.72 + (v.phase2 * TAU).sin() * 0.28) * body_env;

    let white = v.noise_rng.range_f32(-1.0, 1.0);
    let hp_fc = 1400.0 + tone * 2200.0;
    let rc = 1.0 / (TAU * hp_fc);
    let alpha = rc / (rc + 1.0 / sr);
    let hp = alpha * (v.hp_prev_out + white - v.hp_prev_in);
    v.hp_prev_in = white;
    v.hp_prev_out = hp;

    let noise_env = (-v.t / decay * 3.6).exp();
    let snap = (-v.t * 280.0).exp() * 0.35 * white;
    body * (0.65 - tone * 0.2) + hp * noise_env * (0.45 + tone * 0.55) + snap
}

fn synth_clap(
    v: &mut DrumVoiceState,
    spec: &DrumSynthSpec,
    sr: f32,
    tone: f32,
) -> f32 {
    let decay = spec.decay_sec.unwrap_or(0.24).clamp(0.08, 0.9);
    if v.t > decay * 2.6 {
        v.active = false;
        return 0.0;
    }
    let white = v.noise_rng.range_f32(-1.0, 1.0);
    let fc = (950.0 + tone * 900.0).min(sr * 0.4);
    let g = (PI * fc / sr).tan();
    let k = 0.65;
    let a1 = 1.0 / (1.0 + g * (g + k));
    let a2 = g * a1;
    let a3 = g * a2;
    let v3 = white - v.bp_ic2;
    let v1 = a1 * v.bp_ic1 + a2 * v3;
    let v2 = v.bp_ic2 + a2 * v.bp_ic1 + a3 * v3;
    v.bp_ic1 = 2.0 * v1 - v.bp_ic1;
    v.bp_ic2 = 2.0 * v2 - v.bp_ic2;
    let bp = v1;

    // Classic 4-burst 808/909 handclap envelope
    let burst_times = [0.0f32, 0.0105, 0.021, 0.032];
    let mut env = 0.0f32;
    for (idx, &bt) in burst_times.iter().enumerate() {
        if v.t >= bt {
            let local = v.t - bt;
            let rate = if idx < 3 { 170.0 } else { 3.8 / decay };
            env = env.max((-local * rate).exp() * if idx < 3 { 0.85 } else { 1.0 });
        }
    }
    bp * env * 1.65
}

fn synth_hat(
    v: &mut DrumVoiceState,
    spec: &DrumSynthSpec,
    dt: f32,
    sr: f32,
    tone: f32,
    open: bool,
) -> f32 {
    let decay = spec
        .decay_sec
        .unwrap_or(if open { 0.32 } else { 0.05 })
        .clamp(0.015, 1.2);
    if v.t > decay * 2.8 {
        v.active = false;
        return 0.0;
    }
    // 6 classic inharmonic TR-808 metallic square oscillators
    const BASE_FREQS: [f32; 6] = [205.3, 304.4, 369.6, 522.7, 540.0, 800.0];
    let scale = spec
        .tune_hz
        .map(|hz| if hz > 20.0 { hz / 400.0 } else { hz })
        .unwrap_or(1.0)
        .clamp(0.4, 2.5);
    let mut metal = 0.0f32;
    for (i, &bf) in BASE_FREQS.iter().enumerate() {
        v.hat_phases[i] = (v.hat_phases[i] + bf * scale * dt).fract();
        metal += if v.hat_phases[i] < 0.5 { 1.0 } else { -1.0 };
    }
    let noise = v.noise_rng.range_f32(-1.0, 1.0);
    let raw = (metal / 6.0) * 0.72 + noise * 0.28;

    let hp_fc = (5200.0 + tone * 4200.0).min(sr * 0.42);
    let rc = 1.0 / (TAU * hp_fc);
    let alpha = rc / (rc + 1.0 / sr);
    let hp = alpha * (v.hp_prev_out + raw - v.hp_prev_in);
    v.hp_prev_in = raw;
    v.hp_prev_out = hp;

    let env = (-v.t / decay * 4.5).exp();
    hp * env * 0.75
}

fn synth_rim(v: &mut DrumVoiceState, spec: &DrumSynthSpec, dt: f32, tone: f32) -> f32 {
    let decay = spec.decay_sec.unwrap_or(0.045).clamp(0.01, 0.25);
    if v.t > decay * 2.5 {
        v.active = false;
        return 0.0;
    }
    let base = spec.tune_hz.unwrap_or(460.0).clamp(240.0, 1200.0);
    v.phase1 = (v.phase1 + base * dt).fract();
    v.phase2 = (v.phase2 + (base * (3.2 + tone * 0.8)) * dt).fract();
    let env = (-v.t / decay * 5.0).exp();
    let click = (-v.t * 480.0).exp() * 0.45 * v.noise_rng.range_f32(-1.0, 1.0);
    ((v.phase1 * TAU).sin() * 0.65 + (v.phase2 * TAU).sin() * 0.55) * env + click
}

fn synth_tom(
    v: &mut DrumVoiceState,
    spec: &DrumSynthSpec,
    dt: f32,
    punch: f32,
    tone: f32,
) -> f32 {
    let base = spec.tune_hz.unwrap_or(115.0).clamp(55.0, 320.0);
    let decay = spec.decay_sec.unwrap_or(0.28).clamp(0.07, 1.2);
    if v.t > decay * 2.5 {
        v.active = false;
        return 0.0;
    }
    let freq = base * (1.0 + (0.65 + punch * 0.6) * (-v.t * 24.0).exp());
    v.phase1 = (v.phase1 + freq * dt).fract();
    let env = (-v.t / decay * 3.4).exp();
    let body = (v.phase1 * TAU).sin() + (v.phase1 * TAU * 2.0).sin() * (0.12 * tone);
    body * env * 0.88
}

/// Loaded sample zone for `.wav` one-shot / multi-sample pitched playback.
#[derive(Debug, Clone)]
struct LoadedSampleZone {
    track: AudioTrack,
    min_note: u8,
    max_note: u8,
    min_velocity: f32,
    max_velocity: f32,
    root_midi: u8,
    loop_start: Option<usize>,
    loop_end: Option<usize>,
}

/// Polyphonic `.wav` sampler with cubic Hermite pitch shifting, loop points, and optional ADSR.
#[derive(Debug, Clone)]
pub struct WavSampler {
    zones: Vec<LoadedSampleZone>,
    pitch_semitones: f32,
    adsr: Option<AdsrSpec>,
    sample_rate: f32,
    voices: Vec<SamplerVoice>,
}

#[derive(Debug, Clone)]
struct SamplerVoice {
    active: bool,
    zone_idx: usize,
    note_midi: u8,
    gate: bool,
    velocity: f32,
    pan: f32,
    pos: f64,
    step: f64,
    env: Option<AdsrEnvelope>,
}

impl WavSampler {
    /// Load `.wav` sample asset(s) referenced by `spec` relative to `base_dir`.
    pub fn load(spec: &SamplerSpec, base_dir: &Path, sample_rate: u32) -> Result<Self, MusicError> {
        let mut zones = Vec::new();
        if !spec.zones.is_empty() {
            for z in &spec.zones {
                let path = resolve_asset_path(base_dir, &z.wav_path);
                let track = AudioTrack::from_file(&path).map_err(|e| MusicError::SamplerLoad {
                    path: z.wav_path.clone(),
                    reason: e.to_string(),
                })?;
                if track.num_frames() == 0 {
                    return Err(MusicError::SamplerLoad {
                        path: z.wav_path.clone(),
                        reason: "audio sample contains zero frames".into(),
                    });
                }
                let root_midi = resolve_pitch(&z.root_note)?;
                zones.push(LoadedSampleZone {
                    track,
                    min_note: z.min_note,
                    max_note: z.max_note.max(z.min_note),
                    min_velocity: z.min_velocity.clamp(0.0, 1.0),
                    max_velocity: z.max_velocity.clamp(0.0, 1.0),
                    root_midi,
                    loop_start: z.loop_start_sample,
                    loop_end: z.loop_end_sample,
                });
            }
        } else {
            if spec.wav_path.trim().is_empty() {
                return Err(MusicError::SamplerLoad {
                    path: String::new(),
                    reason: "sampler wav_path is empty".into(),
                });
            }
            let path = resolve_asset_path(base_dir, &spec.wav_path);
            let track = AudioTrack::from_file(&path).map_err(|e| MusicError::SamplerLoad {
                path: spec.wav_path.clone(),
                reason: e.to_string(),
            })?;
            if track.num_frames() == 0 {
                return Err(MusicError::SamplerLoad {
                    path: spec.wav_path.clone(),
                    reason: "audio sample contains zero frames".into(),
                });
            }
            let root_midi = resolve_pitch(&spec.root_note)?;
            zones.push(LoadedSampleZone {
                track,
                min_note: 0,
                max_note: 127,
                min_velocity: 0.0,
                max_velocity: 1.0,
                root_midi,
                loop_start: spec.loop_start_sample,
                loop_end: spec.loop_end_sample,
            });
        }

        Ok(Self {
            zones,
            pitch_semitones: spec.pitch_semitones,
            adsr: spec.adsr,
            sample_rate: (sample_rate.max(8_000)) as f32,
            voices: (0..16)
                .map(|_| SamplerVoice {
                    active: false,
                    zone_idx: 0,
                    note_midi: 60,
                    gate: false,
                    velocity: 0.0,
                    pan: 0.0,
                    pos: 0.0,
                    step: 1.0,
                    env: None,
                })
                .collect(),
        })
    }

    /// Trigger a pitched sample voice.
    pub fn note_on(&mut self, midi: u8, velocity: f32, pan: f32) {
        let vel = velocity.clamp(0.05, 1.0);
        let zone_idx = self
            .zones
            .iter()
            .position(|z| {
                midi >= z.min_note
                    && midi <= z.max_note
                    && vel >= z.min_velocity
                    && vel <= z.max_velocity
            })
            .unwrap_or(0);
        let zone = &self.zones[zone_idx];
        let semitones = f64::from(i32::from(midi) - i32::from(zone.root_midi))
            + f64::from(self.pitch_semitones);
        let pitch_ratio = 2.0f64.powf(semitones / 12.0);
        let sr_ratio = f64::from(zone.track.sample_rate.max(1)) / f64::from(self.sample_rate);
        let step = (pitch_ratio * sr_ratio).clamp(0.01, 16.0);

        let slot = self
            .voices
            .iter()
            .position(|v| !v.active)
            .unwrap_or(0);
        let mut env = self.adsr.map(|a| AdsrEnvelope::new(a, self.sample_rate));
        if let Some(ref mut e) = env {
            e.trigger();
        }
        self.voices[slot] = SamplerVoice {
            active: true,
            zone_idx,
            note_midi: midi,
            gate: true,
            velocity: vel,
            pan: pan.clamp(-1.0, 1.0),
            pos: 0.0,
            step,
            env,
        };
    }

    /// Release all voices playing `midi`.
    pub fn note_off(&mut self, midi: u8) {
        for v in &mut self.voices {
            if v.active && v.note_midi == midi && v.gate {
                v.gate = false;
                if let Some(ref mut e) = v.env {
                    e.release();
                }
            }
        }
    }

    /// Render the next stereo sample `(left, right)`.
    pub fn next_sample(&mut self) -> (f32, f32) {
        let mut out_l = 0.0f32;
        let mut out_r = 0.0f32;
        for v in &mut self.voices {
            if !v.active {
                continue;
            }
            let zone = &self.zones[v.zone_idx];
            let frames = zone.track.num_frames();
            if frames == 0 || v.pos >= frames as f64 {
                v.active = false;
                continue;
            }
            let env_gain = if let Some(ref mut e) = v.env {
                let g = e.next_sample();
                if !e.is_active() {
                    v.active = false;
                    continue;
                }
                g
            } else {
                1.0
            };

            let (sl, sr) = sample_cubic_stereo(&zone.track, v.pos);
            let (gl, gr) = equal_power_pan(v.pan);
            let gain = v.velocity * env_gain;
            out_l += sl * gain * gl;
            out_r += sr * gain * gr;

            v.pos += v.step;
            if v.gate
                && let (Some(ls), Some(le)) = (zone.loop_start, zone.loop_end)
                && le > ls
                && le <= frames
                && v.pos >= le as f64
            {
                let span = (le - ls) as f64;
                v.pos = ls as f64 + (v.pos - ls as f64).rem_euclid(span);
            } else if v.pos >= frames as f64 {
                v.active = false;
            }
        }
        (out_l, out_r)
    }
}

/// 4-point Catmull-Rom cubic Hermite interpolation for stereo/mono `AudioTrack`.
fn sample_cubic_stereo(track: &AudioTrack, pos: f64) -> (f32, f32) {
    let ch = usize::from(track.channels.max(1));
    let frames = track.num_frames();
    if frames == 0 {
        return (0.0, 0.0);
    }
    let idx = pos.floor() as isize;
    let t = (pos - pos.floor()) as f32;

    let read_ch = |frame_i: isize, c: usize| -> f32 {
        let clamped = frame_i.clamp(0, (frames - 1) as isize) as usize;
        track.samples[clamped * ch + (c % ch)]
    };

    let l = catmull_rom(
        read_ch(idx - 1, 0),
        read_ch(idx, 0),
        read_ch(idx + 1, 0),
        read_ch(idx + 2, 0),
        t,
    );
    let r = if ch == 1 {
        l
    } else {
        catmull_rom(
            read_ch(idx - 1, 1),
            read_ch(idx, 1),
            read_ch(idx + 1, 1),
            read_ch(idx + 2, 1),
            t,
        )
    };
    (l, r)
}

#[inline]
fn catmull_rom(y0: f32, y1: f32, y2: f32, y3: f32, t: f32) -> f32 {
    let t2 = t * t;
    let t3 = t2 * t;
    0.5 * ((2.0 * y1)
        + (-y0 + y2) * t
        + (2.0 * y0 - 5.0 * y1 + 4.0 * y2 - y3) * t2
        + (-y0 + 3.0 * y1 - 3.0 * y2 + y3) * t3)
}

/// Deterministic `.sf2` SoundFont 2 synthesizer powered by `rustysynth`.
pub struct SoundFontSynth {
    synth: rustysynth::Synthesizer,
    midi_channel: i32,
}

impl SoundFontSynth {
    /// Load a `.sf2` SoundFont file relative to `base_dir` and select `(bank, preset)`.
    pub fn load(
        spec: &SoundFontSpec,
        base_dir: &Path,
        sample_rate: u32,
    ) -> Result<Self, MusicError> {
        if spec.sf2_path.trim().is_empty() {
            return Err(MusicError::SoundFontLoad {
                path: String::new(),
                reason: "sf2_path is empty".into(),
            });
        }
        let resolved = resolve_asset_path(base_dir, &spec.sf2_path);
        let file = File::open(&resolved).map_err(|e| MusicError::SoundFontLoad {
            path: spec.sf2_path.clone(),
            reason: format!("cannot open '{}': {e}", resolved.display()),
        })?;
        let mut reader = BufReader::new(file);
        let sound_font =
            Arc::new(
                rustysynth::SoundFont::new(&mut reader).map_err(|e| MusicError::SoundFontLoad {
                    path: spec.sf2_path.clone(),
                    reason: format!("invalid SoundFont2 file: {e}"),
                })?,
            );

        let mut settings = rustysynth::SynthesizerSettings::new(sample_rate.max(16_000) as i32);
        settings.enable_reverb_and_chorus = true;
        let mut synth = rustysynth::Synthesizer::new(&sound_font, &settings).map_err(|e| {
            MusicError::SoundFontLoad {
                path: spec.sf2_path.clone(),
                reason: format!("synthesizer init failed: {e}"),
            }
        })?;

        let midi_channel = if spec.bank == 128 { 9 } else { 0 };
        // Bank Select MSB (CC 0) + LSB (CC 32) + Program Change
        synth.process_midi_message(midi_channel, 0xB0, 0, i32::from(spec.bank.min(127)));
        synth.process_midi_message(midi_channel, 0xB0, 32, 0);
        synth.process_midi_message(midi_channel, 0xC0, i32::from(spec.preset.min(127)), 0);

        Ok(Self {
            synth,
            midi_channel,
        })
    }

    /// Send a MIDI Note On event to the SoundFont synthesizer.
    pub fn note_on(&mut self, midi: u8, velocity: f32) {
        let vel7 = (velocity.clamp(0.0, 1.0) * 127.0).round() as i32;
        self.synth
            .note_on(self.midi_channel, i32::from(midi.min(127)), vel7.clamp(1, 127));
    }

    /// Send a MIDI Note Off event to the SoundFont synthesizer.
    pub fn note_off(&mut self, midi: u8) {
        self.synth
            .note_off(self.midi_channel, i32::from(midi.min(127)));
    }

    /// Render `left.len()` samples deterministically into `left` and `right`.
    pub fn render_block(&mut self, left: &mut [f32], right: &mut [f32]) {
        self.synth.render(left, right);
    }
}

/// Resolve an asset path relative to `base_dir` unless already absolute.
pub(crate) fn resolve_asset_path(base_dir: &Path, raw: &str) -> PathBuf {
    let p = Path::new(raw);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        base_dir.join(p)
    }
}

/// Equal-power constant-loudness stereo pan law (`pan in [-1.0, 1.0]`).
#[inline]
pub(crate) fn equal_power_pan(pan: f32) -> (f32, f32) {
    let angle = (pan.clamp(-1.0, 1.0) + 1.0) * 0.25 * PI;
    (angle.cos(), angle.sin())
}
