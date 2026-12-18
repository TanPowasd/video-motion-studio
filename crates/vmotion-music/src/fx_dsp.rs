//! Individual stereo DSP insert FX processors used by the multi-bus DAW mixer.

use crate::schema::{EqBandSpec, EqBandType, SaturationMode};
use std::f32::consts::{PI, TAU};

/// Convert decibels to linear amplitude multiplier.
#[inline]
pub fn db_to_linear(db: f32) -> f32 {
    10.0f32.powf(db / 20.0)
}

/// Convert linear amplitude to decibels (floored at `-120.0 dB`).
#[inline]
pub fn linear_to_db(lin: f32) -> f32 {
    if lin <= 1e-6 {
        -120.0
    } else {
        20.0 * lin.log10()
    }
}

/// Stereo Direct Form II Transposed biquad filter (Audio EQ Cookbook).
#[derive(Debug, Clone, Copy)]
struct StereoBiquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1_l: f32,
    z2_l: f32,
    z1_r: f32,
    z2_r: f32,
}

impl StereoBiquad {
    fn from_spec(band: &EqBandSpec, sr: f32) -> Self {
        let fc = band.freq_hz.clamp(20.0, sr * 0.46);
        let q = band.q.clamp(0.15, 18.0);
        let gain_db = band.gain_db.clamp(-24.0, 24.0);
        let w0 = TAU * fc / sr;
        let cos_w0 = w0.cos();
        let sin_w0 = w0.sin();
        let alpha = sin_w0 / (2.0 * q);
        let a_lin = 10.0f32.powf(gain_db / 40.0);

        let (b0, b1, b2, a0, a1, a2) = match band.band_type {
            EqBandType::Peak => (
                1.0 + alpha * a_lin,
                -2.0 * cos_w0,
                1.0 - alpha * a_lin,
                1.0 + alpha / a_lin,
                -2.0 * cos_w0,
                1.0 - alpha / a_lin,
            ),
            EqBandType::LowShelf => {
                let s = 2.0 * a_lin.sqrt() * alpha;
                (
                    a_lin * ((a_lin + 1.0) - (a_lin - 1.0) * cos_w0 + s),
                    2.0 * a_lin * ((a_lin - 1.0) - (a_lin + 1.0) * cos_w0),
                    a_lin * ((a_lin + 1.0) - (a_lin - 1.0) * cos_w0 - s),
                    (a_lin + 1.0) + (a_lin - 1.0) * cos_w0 + s,
                    -2.0 * ((a_lin - 1.0) + (a_lin + 1.0) * cos_w0),
                    (a_lin + 1.0) + (a_lin - 1.0) * cos_w0 - s,
                )
            }
            EqBandType::HighShelf => {
                let s = 2.0 * a_lin.sqrt() * alpha;
                (
                    a_lin * ((a_lin + 1.0) + (a_lin - 1.0) * cos_w0 + s),
                    -2.0 * a_lin * ((a_lin - 1.0) + (a_lin + 1.0) * cos_w0),
                    a_lin * ((a_lin + 1.0) + (a_lin - 1.0) * cos_w0 - s),
                    (a_lin + 1.0) - (a_lin - 1.0) * cos_w0 + s,
                    2.0 * ((a_lin - 1.0) - (a_lin + 1.0) * cos_w0),
                    (a_lin + 1.0) - (a_lin - 1.0) * cos_w0 - s,
                )
            }
            EqBandType::HighPass => (
                (1.0 + cos_w0) * 0.5,
                -(1.0 + cos_w0),
                (1.0 + cos_w0) * 0.5,
                1.0 + alpha,
                -2.0 * cos_w0,
                1.0 - alpha,
            ),
            EqBandType::LowPass => (
                (1.0 - cos_w0) * 0.5,
                1.0 - cos_w0,
                (1.0 - cos_w0) * 0.5,
                1.0 + alpha,
                -2.0 * cos_w0,
                1.0 - alpha,
            ),
        };
        let inv_a0 = 1.0 / a0.max(1e-7);
        Self {
            b0: b0 * inv_a0,
            b1: b1 * inv_a0,
            b2: b2 * inv_a0,
            a1: a1 * inv_a0,
            a2: a2 * inv_a0,
            z1_l: 0.0,
            z2_l: 0.0,
            z1_r: 0.0,
            z2_r: 0.0,
        }
    }

    #[inline]
    fn process_stereo(&mut self, l: f32, r: f32) -> (f32, f32) {
        let yl = self.b0 * l + self.z1_l;
        self.z1_l = self.b1 * l - self.a1 * yl + self.z2_l;
        self.z2_l = self.b2 * l - self.a2 * yl;

        let yr = self.b0 * r + self.z1_r;
        self.z1_r = self.b1 * r - self.a1 * yr + self.z2_r;
        self.z2_r = self.b2 * r - self.a2 * yr;
        (yl, yr)
    }
}

/// Apply an `Eq4band` parametric filter bank in-place on interleaved stereo `buf`.
pub fn process_eq_4band(buf: &mut [f32], bands: &[EqBandSpec], sample_rate: u32) {
    if bands.is_empty() {
        return;
    }
    let sr = sample_rate.max(8_000) as f32;
    let mut filters: Vec<StereoBiquad> = bands
        .iter()
        .take(4)
        .map(|b| StereoBiquad::from_spec(b, sr))
        .collect();

    let frames = buf.len() / 2;
    for i in 0..frames {
        let mut l = buf[i * 2];
        let mut r = buf[i * 2 + 1];
        for f in &mut filters {
            let (nl, nr) = f.process_stereo(l, r);
            l = nl;
            r = nr;
        }
        buf[i * 2] = l;
        buf[i * 2 + 1] = r;
    }
}

/// Apply dynamics compression with optional external sidechain trigger buffer.
#[allow(clippy::too_many_arguments)]
pub fn process_compressor(
    buf: &mut [f32],
    sidechain: Option<&[f32]>,
    threshold_db: f32,
    ratio: f32,
    attack_ms: f32,
    release_ms: f32,
    makeup_db: f32,
    sample_rate: u32,
    mut duck_curve_out: Option<&mut [f32]>,
) {
    let sr = sample_rate.max(8_000) as f32;
    let thresh = threshold_db.clamp(-60.0, 0.0);
    let ratio = ratio.clamp(1.0, 30.0);
    let att_sec = (attack_ms.clamp(0.2, 200.0)) * 0.001;
    let rel_sec = (release_ms.clamp(5.0, 2000.0)) * 0.001;
    let att_coeff = (-1.0 / (att_sec * sr)).exp();
    let rel_coeff = (-1.0 / (rel_sec * sr)).exp();
    let makeup = db_to_linear(makeup_db.clamp(-24.0, 24.0));
    let knee = 4.0f32;
    let half_knee = knee * 0.5;
    let inv_ratio_minus_one = 1.0 / ratio - 1.0;

    let frames = buf.len() / 2;
    let mut env = 0.0f32;

    for i in 0..frames {
        let (det_l, det_r) = match sidechain {
            Some(sc) if i * 2 + 1 < sc.len() => (sc[i * 2], sc[i * 2 + 1]),
            _ => (buf[i * 2], buf[i * 2 + 1]),
        };
        let det = det_l.abs().max(det_r.abs());
        let coeff = if det > env { att_coeff } else { rel_coeff };
        env = env * coeff + det * (1.0 - coeff);

        let env_db = linear_to_db(env);
        let over_db = env_db - thresh;
        let gr_db = if over_db <= -half_knee {
            0.0
        } else if over_db < half_knee {
            let x = over_db + half_knee;
            inv_ratio_minus_one * (x * x) / (2.0 * knee)
        } else {
            inv_ratio_minus_one * over_db
        };

        let gain_red = db_to_linear(gr_db);
        buf[i * 2] *= gain_red * makeup;
        buf[i * 2 + 1] *= gain_red * makeup;

        if let Some(ref mut curve) = duck_curve_out
            && i < curve.len()
        {
            let duck = (1.0 - gain_red).clamp(0.0, 1.0);
            curve[i] = curve[i].max(duck);
        }
    }
}

/// Apply tempo-synced stereo or ping-pong delay in-place on interleaved stereo `buf`.
#[allow(clippy::too_many_arguments)]
pub fn process_beat_delay(
    buf: &mut [f32],
    bpm: f64,
    sync_beats: f32,
    feedback: f32,
    ping_pong: bool,
    high_cut_hz: f32,
    mix: f32,
    sample_rate: u32,
) {
    let sr = sample_rate.max(8_000) as f32;
    let delay_sec = (60.0 / bpm.max(20.0) as f32) * sync_beats.clamp(0.0625, 4.0);
    let delay_samples = ((delay_sec * sr).round() as usize).clamp(1, (sample_rate as usize) * 4);
    let fb = feedback.clamp(0.0, 0.94);
    let wet = mix.clamp(0.0, 1.0);
    let dry = 1.0 - wet;

    let fc = high_cut_hz.clamp(250.0, sr * 0.45);
    let lp_a = 1.0 - (-TAU * fc / sr).exp();

    let mut line_l = vec![0.0f32; delay_samples];
    let mut line_r = vec![0.0f32; delay_samples];
    let mut lp_l = 0.0f32;
    let mut lp_r = 0.0f32;
    let mut idx = 0usize;

    let frames = buf.len() / 2;
    for i in 0..frames {
        let in_l = buf[i * 2];
        let in_r = buf[i * 2 + 1];
        let dl = line_l[idx];
        let dr = line_r[idx];

        lp_l += lp_a * (dl - lp_l);
        lp_r += lp_a * (dr - lp_r);

        if ping_pong {
            let mono_in = (in_l + in_r) * 0.5;
            line_l[idx] = mono_in + lp_r * fb;
            line_r[idx] = lp_l * fb;
        } else {
            line_l[idx] = in_l + lp_l * fb;
            line_r[idx] = in_r + lp_r * fb;
        }

        buf[i * 2] = in_l * dry + lp_l * wet;
        buf[i * 2 + 1] = in_r * dry + lp_r * wet;
        idx = (idx + 1) % delay_samples;
    }
}

/// Apply an 8-channel orthonormal Hadamard Feedback Delay Network (FDN) stereo reverb.
pub fn process_fdn_reverb(
    buf: &mut [f32],
    decay_sec: f32,
    damping: f32,
    pre_delay_ms: f32,
    mix: f32,
    sample_rate: u32,
) {
    let sr = sample_rate.max(8_000) as f32;
    let scale = sr / 48_000.0;
    const BASE_PRIMES: [usize; 8] = [1409, 1627, 1871, 2113, 2389, 2659, 2903, 3187];
    let decay = decay_sec.clamp(0.15, 12.0);
    let damp = damping.clamp(0.0, 0.92);
    let wet = mix.clamp(0.0, 1.0);
    let dry = 1.0 - wet;

    let mut lines: Vec<Vec<f32>> = Vec::with_capacity(8);
    let mut gains = [0.0f32; 8];
    for (i, &p) in BASE_PRIMES.iter().enumerate() {
        let len = ((p as f32 * scale).round() as usize).max(64);
        gains[i] = 10.0f32.powf(-3.0 * (len as f32) / (decay * sr)).min(0.995);
        lines.push(vec![0.0f32; len]);
    }
    let mut pos = [0usize; 8];
    let mut lp = [0.0f32; 8];

    let pre_len = ((pre_delay_ms.clamp(0.0, 120.0) * 0.001 * sr).round() as usize).max(1);
    let mut pre_l = vec![0.0f32; pre_len];
    let mut pre_r = vec![0.0f32; pre_len];
    let mut pre_idx = 0usize;

    let frames = buf.len() / 2;
    let inv_sqrt8 = 1.0 / 8.0f32.sqrt();

    for i in 0..frames {
        let in_l = buf[i * 2];
        let in_r = buf[i * 2 + 1];

        let pd_l = pre_l[pre_idx];
        let pd_r = pre_r[pre_idx];
        pre_l[pre_idx] = in_l;
        pre_r[pre_idx] = in_r;
        pre_idx = (pre_idx + 1) % pre_len;

        let mut x = [0.0f32; 8];
        for k in 0..8 {
            let raw = lines[k][pos[k]];
            lp[k] = raw * (1.0 - damp) + lp[k] * damp;
            x[k] = lp[k] * gains[k];
        }

        let mut h = x;
        for step in [1usize, 2, 4] {
            let mut j = 0;
            while j < 8 {
                for m in 0..step {
                    let a = h[j + m];
                    let b = h[j + m + step];
                    h[j + m] = a + b;
                    h[j + m + step] = a - b;
                }
                j += step * 2;
            }
        }
        for v in &mut h {
            *v *= inv_sqrt8;
        }

        let inj_l = pd_l * 0.35;
        let inj_r = pd_r * 0.35;
        for k in 0..8 {
            let inj = if k % 2 == 0 { inj_l } else { inj_r };
            lines[k][pos[k]] = h[k] + inj;
            pos[k] = (pos[k] + 1) % lines[k].len();
        }

        let rev_l = (x[0] - x[1] + x[2] - x[3] + x[4] - x[5] + x[6] - x[7]) * 0.35;
        let rev_r = (x[0] + x[1] - x[2] - x[3] + x[4] + x[5] - x[6] - x[7]) * 0.35;
        buf[i * 2] = in_l * dry + rev_l * wet;
        buf[i * 2 + 1] = in_r * dry + rev_r * wet;
    }
}

/// Apply stereo chorus or flanger modulation in-place.
pub fn process_modulated_delay(
    buf: &mut [f32],
    rate_hz: f32,
    depth_ms: f32,
    base_ms: f32,
    feedback: f32,
    mix: f32,
    sample_rate: u32,
) {
    let sr = sample_rate.max(8_000) as f32;
    let max_delay_ms = (base_ms + depth_ms + 2.0).clamp(2.0, 50.0);
    let cap = ((max_delay_ms * 0.001 * sr).ceil() as usize).max(16);
    let mut ring_l = vec![0.0f32; cap];
    let mut ring_r = vec![0.0f32; cap];
    let mut write_idx = 0usize;

    let rate = rate_hz.clamp(0.05, 12.0);
    let depth = depth_ms.clamp(0.1, 20.0);
    let fb = feedback.clamp(-0.88, 0.88);
    let wet = mix.clamp(0.0, 1.0);
    let dry = 1.0 - wet;
    let mut phase = 0.0f32;

    let frames = buf.len() / 2;
    for i in 0..frames {
        let in_l = buf[i * 2];
        let in_r = buf[i * 2 + 1];

        let lfo_l = 0.5 + 0.5 * (phase * TAU).sin();
        let lfo_r = 0.5 + 0.5 * (phase * TAU + PI * 0.5).sin();
        phase = (phase + rate / sr).fract();

        let d_l = ((base_ms + lfo_l * depth) * 0.001 * sr).clamp(1.0, (cap - 2) as f32);
        let d_r = ((base_ms + lfo_r * depth) * 0.001 * sr).clamp(1.0, (cap - 2) as f32);

        let tap_l = read_frac_ring(&ring_l, write_idx, d_l);
        let tap_r = read_frac_ring(&ring_r, write_idx, d_r);

        ring_l[write_idx] = in_l + tap_l * fb;
        ring_r[write_idx] = in_r + tap_r * fb;
        write_idx = (write_idx + 1) % cap;

        buf[i * 2] = in_l * dry + tap_l * wet;
        buf[i * 2 + 1] = in_r * dry + tap_r * wet;
    }
}

fn read_frac_ring(ring: &[f32], write_idx: usize, delay: f32) -> f32 {
    let cap = ring.len();
    let d_int = delay.floor() as usize;
    let frac = delay - delay.floor();
    let i0 = (write_idx + cap - d_int) % cap;
    let i1 = (write_idx + cap - d_int - 1) % cap;
    ring[i0] + (ring[i1] - ring[i0]) * frac
}

/// Apply multi-stage all-pass stereo phaser in-place.
pub fn process_phaser(
    buf: &mut [f32],
    rate_hz: f32,
    stages: u8,
    feedback: f32,
    mix: f32,
    sample_rate: u32,
) {
    let sr = sample_rate.max(8_000) as f32;
    let n_stages = usize::from(stages.clamp(2, 8));
    let mut ap_l = vec![0.0f32; n_stages];
    let mut ap_r = vec![0.0f32; n_stages];
    let mut fb_l = 0.0f32;
    let mut fb_r = 0.0f32;
    let fb = feedback.clamp(-0.82, 0.82);
    let wet = mix.clamp(0.0, 1.0);
    let dry = 1.0 - wet;
    let rate = rate_hz.clamp(0.05, 10.0);
    let mut phase = 0.0f32;

    let frames = buf.len() / 2;
    for i in 0..frames {
        let in_l = buf[i * 2];
        let in_r = buf[i * 2 + 1];

        let lfo_l = 0.5 + 0.5 * (phase * TAU).sin();
        let lfo_r = 0.5 + 0.5 * (phase * TAU + PI * 0.5).sin();
        phase = (phase + rate / sr).fract();

        let fc_l = 240.0 * (12.0f32).powf(lfo_l);
        let fc_r = 240.0 * (12.0f32).powf(lfo_r);
        let a_l = ((PI * fc_l / sr).tan() - 1.0) / ((PI * fc_l / sr).tan() + 1.0);
        let a_r = ((PI * fc_r / sr).tan() - 1.0) / ((PI * fc_r / sr).tan() + 1.0);

        let mut xl = in_l + fb_l * fb;
        let mut xr = in_r + fb_r * fb;
        for s in 0..n_stages {
            let yl = a_l * xl + ap_l[s];
            ap_l[s] = xl - a_l * yl;
            xl = yl;

            let yr = a_r * xr + ap_r[s];
            ap_r[s] = xr - a_r * yr;
            xr = yr;
        }
        fb_l = xl;
        fb_r = xr;
        buf[i * 2] = in_l * dry + xl * wet;
        buf[i * 2 + 1] = in_r * dry + xr * wet;
    }
}

/// Apply nonlinear harmonic saturation in-place.
pub fn process_saturation(buf: &mut [f32], mode: SaturationMode, drive: f32, mix: f32) {
    let d = drive.clamp(0.25, 25.0);
    let wet = mix.clamp(0.0, 1.0);
    let dry = 1.0 - wet;
    let norm = d.tanh().max(1e-4);

    for s in buf.iter_mut() {
        let x = *s;
        let shaped = match mode {
            SaturationMode::SoftClip => (x * d).tanh() / norm,
            SaturationMode::HardClip => (x * d).clamp(-1.0, 1.0),
            SaturationMode::Tape => {
                let biased = x * d + 0.08 * (x * x);
                (biased.tanh() - 0.08f32.tanh() * x.abs().min(1.0) * 0.1) / norm
            }
        };
        *s = x * dry + shaped * wet;
    }
}

/// Apply sample-rate decimation and bit-depth quantization in-place.
pub fn process_bitcrusher(buf: &mut [f32], bits: f32, downsample: u32, mix: f32) {
    let levels = 2.0f32.powf(bits.clamp(2.0, 24.0) - 1.0);
    let step = downsample.clamp(1, 64) as usize;
    let wet = mix.clamp(0.0, 1.0);
    let dry = 1.0 - wet;
    let frames = buf.len() / 2;
    let mut held_l = 0.0f32;
    let mut held_r = 0.0f32;

    for i in 0..frames {
        let in_l = buf[i * 2];
        let in_r = buf[i * 2 + 1];
        if i % step == 0 {
            held_l = (in_l * levels).round() / levels;
            held_r = (in_r * levels).round() / levels;
        }
        buf[i * 2] = in_l * dry + held_l * wet;
        buf[i * 2 + 1] = in_r * dry + held_r * wet;
    }
}

/// Apply Mid/Side stereo width adjustment (`0.0` mono, `1.0` unchanged, `2.0` extra wide).
pub fn process_stereo_width(buf: &mut [f32], width: f32) {
    let w = width.clamp(0.0, 2.5);
    let frames = buf.len() / 2;
    for i in 0..frames {
        let l = buf[i * 2];
        let r = buf[i * 2 + 1];
        let mid = 0.5 * (l + r);
        let side = 0.5 * (l - r) * w;
        buf[i * 2] = mid + side;
        buf[i * 2 + 1] = mid - side;
    }
}
