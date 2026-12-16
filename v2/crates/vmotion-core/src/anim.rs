//! Deterministic, random-seekable Keyframe Animation, Easing Curves, and Velocity Speed Ramps.
//!
//! Designed specifically for PV choreography and non-linear video editing (NLE):
//! - Zero allocations during evaluation (`evaluate(seconds)` is pure `O(log N)` binary search).
//! - Exact cubic-Bezier timing curves (`cubic-bezier(x1, y1, x2, y2)` via Newton-Raphson).
//! - Monotonic `SpeedRamp` integrating instantaneous playback rate into exact source-video timestamps
//!   so beat-drop velocity ramps ("twixtor" slow-mo / fast-forward) support arbitrary random seeking!

use crate::color::HdrColor;
use glam::{Vec2, Vec3};
use serde::{Deserialize, Serialize};

/// Interpolation & easing curve between two consecutive keyframes.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub enum Easing {
    /// Step hold (instant cut at next keyframe).
    Hold,
    /// Constant velocity linear interpolation.
    #[default]
    Linear,
    /// Smooth cubic ease-in-out.
    EaseInOutCubic,
    /// Snappy exponential deceleration (iconic PV punch-in / text slide).
    EaseOutExpo,
    /// Explosive exponential acceleration (whip-pan lead-in).
    EaseInExpo,
    /// Slight overshoot settle (kinetic UI & beat pop).
    BackOut,
    /// Exact CSS / After Effects cubic-Bezier curve `(x1, y1, x2, y2)` with `x1, x2 in [0, 1]`.
    CubicBezier(f32, f32, f32, f32),
}

impl Easing {
    /// Evaluate eased progress for normalized input `t in [0, 1]`.
    #[inline]
    pub fn sample(self, t: f32) -> f32 {
        let x = t.clamp(0.0, 1.0);
        match self {
            Self::Hold => {
                if x >= 1.0 {
                    1.0
                } else {
                    0.0
                }
            }
            Self::Linear => x,
            Self::EaseInOutCubic => {
                if x < 0.5 {
                    4.0 * x * x * x
                } else {
                    1.0 - (-2.0 * x + 2.0).powi(3) * 0.5
                }
            }
            Self::EaseOutExpo => {
                if x >= 1.0 {
                    1.0
                } else {
                    1.0 - 2.0f32.powf(-10.0 * x)
                }
            }
            Self::EaseInExpo => {
                if x <= 0.0 {
                    0.0
                } else {
                    2.0f32.powf(10.0 * x - 10.0)
                }
            }
            Self::BackOut => {
                const C1: f32 = 1.70158;
                const C3: f32 = C1 + 1.0;
                1.0 + C3 * (x - 1.0).powi(3) + C1 * (x - 1.0).powi(2)
            }
            Self::CubicBezier(x1, y1, x2, y2) => eval_cubic_bezier(
                x,
                x1.clamp(0.0, 1.0),
                y1,
                x2.clamp(0.0, 1.0),
                y2,
            ),
        }
    }
}

/// Exact Newton-Raphson + bisection solver for 1D cubic-Bezier timing curve `B(u) = (x, y)`.
fn eval_cubic_bezier(x: f32, x1: f32, y1: f32, x2: f32, y2: f32) -> f32 {
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let sample_x = |u: f32| {
        let inv = 1.0 - u;
        3.0 * inv * inv * u * x1 + 3.0 * inv * u * u * x2 + u * u * u
    };
    let deriv_x = |u: f32| {
        let inv = 1.0 - u;
        3.0 * inv * inv * x1 + 6.0 * inv * u * (x2 - x1) + 3.0 * u * u * (1.0 - x2)
    };
    let sample_y = |u: f32| {
        let inv = 1.0 - u;
        3.0 * inv * inv * u * y1 + 3.0 * inv * u * u * y2 + u * u * u
    };

    let mut u = x;
    let mut lo = 0.0f32;
    let mut hi = 1.0f32;
    for _ in 0..8 {
        let err = sample_x(u) - x;
        if err.abs() < 1e-5 {
            break;
        }
        if err < 0.0 {
            lo = u;
        } else {
            hi = u;
        }
        let d = deriv_x(u);
        if d.abs() > 1e-5 {
            let next = u - err / d;
            if next > lo && next < hi {
                u = next;
                continue;
            }
        }
        u = 0.5 * (lo + hi);
    }
    sample_y(u)
}

/// Trait implemented by animatable engine scalar/vector/color types.
pub trait Interpolate: Copy {
    /// Linearly interpolate between `self` (`t = 0`) and `other` (`t = 1`).
    fn lerp_to(self, other: Self, t: f32) -> Self;
}

impl Interpolate for f32 {
    #[inline]
    fn lerp_to(self, other: Self, t: f32) -> Self {
        self + (other - self) * t
    }
}

impl Interpolate for f64 {
    #[inline]
    fn lerp_to(self, other: Self, t: f32) -> Self {
        self + (other - self) * f64::from(t)
    }
}

impl Interpolate for Vec2 {
    #[inline]
    fn lerp_to(self, other: Self, t: f32) -> Self {
        self.lerp(other, t)
    }
}

impl Interpolate for Vec3 {
    #[inline]
    fn lerp_to(self, other: Self, t: f32) -> Self {
        self.lerp(other, t)
    }
}

impl Interpolate for HdrColor {
    #[inline]
    fn lerp_to(self, other: Self, t: f32) -> Self {
        self.lerp(other, t)
    }
}

/// Single timestamped keyframe with outgoing easing curve to the next keyframe.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Keyframe<T> {
    /// Time in seconds.
    pub time: f64,
    /// Value at `time`.
    pub value: T,
    /// Easing curve applied between this keyframe and the next keyframe.
    pub easing: Easing,
}

/// Deterministic, random-seekable keyframe track sorted by `time`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KeyframeTrack<T> {
    keys: Vec<Keyframe<T>>,
}

impl<T: Interpolate> KeyframeTrack<T> {
    /// Build a track from keyframes (automatically sorted stably by timestamp).
    pub fn new(mut keys: Vec<Keyframe<T>>) -> Self {
        keys.sort_by(|a, b| a.time.total_cmp(&b.time));
        Self { keys }
    }

    /// Build a constant single-value track.
    pub fn constant(value: T) -> Self {
        Self {
            keys: vec![Keyframe {
                time: 0.0,
                value,
                easing: Easing::Linear,
            }],
        }
    }

    /// Evaluate the track at arbitrary timestamp `time_sec` (clamped at track ends).
    pub fn evaluate(&self, time_sec: f64) -> Option<T> {
        if self.keys.is_empty() {
            return None;
        }
        if self.keys.len() == 1 || time_sec <= self.keys[0].time {
            return Some(self.keys[0].value);
        }
        let last = self.keys.len() - 1;
        if time_sec >= self.keys[last].time {
            return Some(self.keys[last].value);
        }
        let idx = self
            .keys
            .partition_point(|k| k.time <= time_sec)
            .saturating_sub(1);
        let a = &self.keys[idx];
        let b = &self.keys[idx + 1];
        let span = (b.time - a.time).max(1e-9);
        let raw_t = ((time_sec - a.time) / span).clamp(0.0, 1.0) as f32;
        let eased = a.easing.sample(raw_t);
        Some(a.value.lerp_to(b.value, eased))
    }

    /// Access sorted keyframes.
    #[inline]
    pub fn keyframes(&self) -> &[Keyframe<T>] {
        &self.keys
    }
}

/// Non-linear clip playback velocity curve (speed ramp) mapping local clip time -> source media time.
///
/// Uses exact piecewise-linear speed integration (closed-form trapezoidal rule) so arbitrary random
/// seeking into velocity-ramped PV clips is O(k) and 100% deterministic!
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpeedRamp {
    /// Sorted `(clip_local_seconds, playback_rate)` knots (e.g. `(0.0, 2.5), (0.35, 0.35), (1.0, 1.8)`).
    knots: Vec<(f64, f64)>,
}

impl Default for SpeedRamp {
    fn default() -> Self {
        Self::constant(1.0)
    }
}

impl SpeedRamp {
    /// Constant playback speed (`1.0` normal, `0.5` 2x slow-mo, `2.0` 2x fast-forward).
    pub fn constant(rate: f64) -> Self {
        Self {
            knots: vec![(0.0, rate.max(0.0))],
        }
    }

    /// Construct a velocity ramp from `(local_time_sec, rate)` knots (sorted automatically).
    pub fn from_knots(mut knots: Vec<(f64, f64)>) -> Self {
        if knots.is_empty() {
            return Self::constant(1.0);
        }
        knots.sort_by(|a, b| a.0.total_cmp(&b.0));
        for k in &mut knots {
            k.1 = k.1.max(0.0);
        }
        Self { knots }
    }

    /// Iconic PV beat-drop velocity curve: fast burst entry (`entry_rate`) -> dramatic slow-mo peak (`slow_rate`) -> fast exit!
    pub fn pv_beat_ramp(duration_sec: f64, entry_rate: f64, slow_rate: f64) -> Self {
        let d = duration_sec.max(0.05);
        Self::from_knots(vec![
            (0.0, entry_rate.max(0.05)),
            (d * 0.28, slow_rate.max(0.05)),
            (d * 0.72, slow_rate.max(0.05)),
            (d, entry_rate.max(0.05)),
        ])
    }

    /// Integrate playback rate from `0.0` to `local_time_sec`, returning elapsed source-media seconds.
    pub fn integrate_source_time(&self, local_time_sec: f64) -> f64 {
        let t = local_time_sec.max(0.0);
        if self.knots.is_empty() || t <= 0.0 {
            return 0.0;
        }
        if self.knots.len() == 1 {
            return t * self.knots[0].1;
        }

        let mut total = 0.0;
        let mut prev_t = 0.0;
        let mut prev_r = self.knots[0].1;

        for &(kt, kr) in &self.knots {
            if kt <= prev_t {
                prev_r = kr;
                continue;
            }
            if t <= kt {
                let frac = (t - prev_t) / (kt - prev_t);
                let end_r = prev_r + (kr - prev_r) * frac;
                total += 0.5 * (prev_r + end_r) * (t - prev_t);
                return total;
            }
            total += 0.5 * (prev_r + kr) * (kt - prev_t);
            prev_t = kt;
            prev_r = kr;
        }

        if t > prev_t {
            total += prev_r * (t - prev_t);
        }
        total
    }

    /// Evaluate the instantaneous playback rate (`1.0` = normal) at `local_time_sec`.
    pub fn speed_at(&self, local_time_sec: f64) -> f64 {
        let t = local_time_sec.max(0.0);
        if self.knots.is_empty() {
            return 1.0;
        }
        if self.knots.len() == 1 || t <= self.knots[0].0 {
            return self.knots[0].1;
        }
        let last = self.knots.len() - 1;
        if t >= self.knots[last].0 {
            return self.knots[last].1;
        }
        let idx = self
            .knots
            .partition_point(|k| k.0 <= t)
            .saturating_sub(1);
        let (t0, r0) = self.knots[idx];
        let (t1, r1) = self.knots[idx + 1];
        let span = (t1 - t0).max(1e-9);
        r0 + (r1 - r0) * ((t - t0) / span).clamp(0.0, 1.0)
    }

    /// Returns `true` when this ramp has more than one velocity knot.
    #[inline]
    pub fn is_ramped(&self) -> bool {
        self.knots.len() > 1
    }
}

/// Deterministic, random-seekable spring camera rig for high-impact PV choreography
/// (exponentially damped beat-impact recoil, Dutch roll impulse, and smooth multi-frequency shake).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SpringCameraRig {
    /// Spring oscillation frequency in rad/s (e.g. `18.0..32.0` for snappy beat impacts).
    pub frequency: f32,
    /// Exponential damping ratio (`5.0..14.0`; higher settles faster with less overshoot).
    pub damping: f32,
    /// Rotational Dutch-roll shake amplitude in radians.
    pub roll_amplitude: f32,
    /// Translational impact shake amplitude in world units.
    pub shake_amplitude: f32,
    /// Deterministic seed separating shake tracks across shots.
    pub seed: u32,
}

impl Default for SpringCameraRig {
    fn default() -> Self {
        Self {
            frequency: 24.0,
            damping: 8.5,
            roll_amplitude: 0.035,
            shake_amplitude: 0.06,
            seed: 0xA17D_0001,
        }
    }
}

impl SpringCameraRig {
    /// Evaluate analytic damped spring response at elapsed `dt >= 0.0` seconds after an impact beat (`0..1`).
    #[inline]
    pub fn impulse_value(&self, dt_sec: f32) -> f32 {
        if dt_sec < 0.0 {
            return 0.0;
        }
        (-self.damping * dt_sec).exp() * (self.frequency * dt_sec).cos()
    }

    /// Evaluate smooth deterministic `(offset_3d, roll_rad)` camera shake at `time_sec`,
    /// scaled by `energy` (`0..1`, e.g. `beat_pulse` or shot-entry impulse).
    pub fn sample_shake(&self, time_sec: f32, energy: f32) -> (Vec3, f32) {
        let e = energy.clamp(0.0, 2.0);
        if e <= 1e-4 {
            return (Vec3::ZERO, 0.0);
        }
        let s = (self.seed as f32) * 0.0137;
        let ox = ((time_sec * 17.3 + s).sin() * 0.6 + (time_sec * 31.7 + s * 1.9).cos() * 0.4)
            * self.shake_amplitude
            * e;
        let oy = ((time_sec * 21.1 + s * 2.3).cos() * 0.6 + (time_sec * 37.9 + s * 0.7).sin() * 0.4)
            * self.shake_amplitude
            * e;
        let oz = ((time_sec * 13.7 + s * 3.1).sin()) * self.shake_amplitude * 0.45 * e;
        let roll = ((time_sec * 15.9 + s * 1.4).sin() * 0.7 + (time_sec * 29.3).cos() * 0.3)
            * self.roll_amplitude
            * e;
        (Vec3::new(ox, oy, oz), roll)
    }
}
