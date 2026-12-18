//! Exact rational frame clock, beat clock, and domain-separated deterministic PRNG.

use crate::error::CoreError;
use serde::{Deserialize, Serialize};

/// Exact rational frame rate (e.g. `60/1`, `24000/1001`) preventing cumulative float drift.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Rational {
    /// Frames per `den` seconds.
    pub num: u32,
    /// Denominator (seconds).
    pub den: u32,
}

impl Rational {
    /// Common 24 fps cinema timebase.
    pub const FPS_24: Self = Self { num: 24, den: 1 };
    /// Common 30 fps timebase.
    pub const FPS_30: Self = Self { num: 30, den: 1 };
    /// Common 60 fps timebase.
    pub const FPS_60: Self = Self { num: 60, den: 1 };
    /// NTSC 23.976 fps (`24000/1001`).
    pub const FPS_23_976: Self = Self { num: 24000, den: 1001 };
    /// NTSC 59.94 fps (`60000/1001`).
    pub const FPS_59_94: Self = Self { num: 60000, den: 1001 };

    /// Construct a validated rational rate.
    pub fn new(num: u32, den: u32) -> Result<Self, CoreError> {
        if num == 0 || den == 0 {
            return Err(CoreError::InvalidRational { num, den });
        }
        let g = gcd(num, den);
        Ok(Self {
            num: num / g,
            den: den / g,
        })
    }

    /// Floating-point frames per second.
    #[inline]
    pub fn as_f64(self) -> f64 {
        f64::from(self.num) / f64::from(self.den)
    }

    /// Exact timestamp in seconds for a given zero-based frame index.
    #[inline]
    pub fn frame_to_seconds(self, frame: u64) -> f64 {
        (frame as f64) * f64::from(self.den) / f64::from(self.num)
    }

    /// Nearest frame index for a timestamp in seconds.
    #[inline]
    pub fn seconds_to_frame(self, seconds: f64) -> u64 {
        if !seconds.is_finite() || seconds <= 0.0 {
            return 0;
        }
        ((seconds * f64::from(self.num)) / f64::from(self.den)).round() as u64
    }
}

const fn gcd(mut a: u32, mut b: u32) -> u32 {
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a
}

/// Immutable per-frame clock passed to every producer and GPU pass (random-seek safe).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct FrameClock {
    /// Zero-based frame index.
    pub frame: u64,
    /// Total timeline duration in frames.
    pub duration_frames: u64,
    /// Exact frame rate.
    pub fps: Rational,
    /// Target frame width in pixels.
    pub width: u32,
    /// Target frame height in pixels.
    pub height: u32,
    /// Project-level deterministic seed.
    pub seed: u64,
}

impl FrameClock {
    /// Construct a validated frame clock at `frame`.
    pub fn new(
        frame: u64,
        duration_frames: u64,
        fps: Rational,
        width: u32,
        height: u32,
        seed: u64,
    ) -> Result<Self, CoreError> {
        if width == 0 || height == 0 || width > 16384 || height > 16384 {
            return Err(CoreError::InvalidDimensions { width, height });
        }
        Ok(Self {
            frame,
            duration_frames: duration_frames.max(1),
            fps,
            width,
            height,
            seed,
        })
    }

    /// Current playback time in seconds derived solely from `frame` and `fps`.
    #[inline]
    pub fn seconds(&self) -> f64 {
        self.fps.frame_to_seconds(self.frame)
    }

    /// Normalized timeline progress in `[0, 1]`.
    #[inline]
    pub fn progress(&self) -> f64 {
        if self.duration_frames <= 1 {
            return 0.0;
        }
        (self.frame as f64 / (self.duration_frames - 1) as f64).clamp(0.0, 1.0)
    }

    /// Aspect ratio `width / height`.
    #[inline]
    pub fn aspect(&self) -> f32 {
        self.width as f32 / self.height as f32
    }

    /// Create a copy shifted to another frame index.
    #[inline]
    pub fn at_frame(&self, frame: u64) -> Self {
        Self { frame, ..*self }
    }

    /// Derive a domain-separated deterministic RNG seeded by project seed + custom salt.
    #[inline]
    pub fn rng(&self, salt: u64) -> DeterministicRng {
        DeterministicRng::from_seed(self.seed ^ salt.wrapping_mul(0x9E37_79B9_7F4A_7C15))
    }
}

/// Musical beat grid derived purely from elapsed seconds (exact seek, zero drift).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BeatClock {
    /// Tempo in beats per minute.
    pub bpm: f64,
    /// Offset of beat 0 in seconds.
    pub offset_seconds: f64,
    /// Beats per musical bar (typically 4).
    pub beats_per_bar: u32,
}

impl BeatClock {
    /// Create a validated beat clock.
    pub fn new(bpm: f64, offset_seconds: f64, beats_per_bar: u32) -> Result<Self, CoreError> {
        if !bpm.is_finite() || bpm <= 0.0 || bpm > 1000.0 {
            return Err(CoreError::InvalidBpm);
        }
        Ok(Self {
            bpm,
            offset_seconds,
            beats_per_bar: beats_per_bar.max(1),
        })
    }

    /// Continuous beat position at `seconds`.
    #[inline]
    pub fn beat(&self, seconds: f64) -> f64 {
        ((seconds - self.offset_seconds) * self.bpm / 60.0).max(0.0)
    }

    /// Integer beat index.
    #[inline]
    pub fn beat_index(&self, seconds: f64) -> u64 {
        self.beat(seconds).floor() as u64
    }

    /// Fractional phase within current beat in `[0, 1)`.
    #[inline]
    pub fn phase(&self, seconds: f64) -> f64 {
        self.beat(seconds).fract()
    }

    /// Exponential beat pulse (`1.0` at beat onset, decays with `decay_rate`).
    #[inline]
    pub fn pulse(&self, seconds: f64, decay_rate: f64) -> f32 {
        let p = self.phase(seconds);
        (-p * decay_rate.max(0.1)).exp() as f32
    }

    /// Zero-based musical bar index.
    #[inline]
    pub fn bar(&self, seconds: f64) -> u64 {
        self.beat_index(seconds) / u64::from(self.beats_per_bar)
    }
}

/// Fast deterministic SplitMix64 PRNG safe for parallel and random-seek rendering.
#[derive(Debug, Clone, Copy)]
pub struct DeterministicRng {
    state: u64,
}

impl DeterministicRng {
    /// Seed a new deterministic generator.
    #[inline]
    pub const fn from_seed(seed: u64) -> Self {
        Self { state: seed }
    }

    /// Next `u64` value.
    #[inline]
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform `f32` in `[0.0, 1.0)`.
    #[inline]
    pub fn next_f32(&mut self) -> f32 {
        ((self.next_u64() >> 40) as f32) * (1.0 / ((1u32 << 24) as f32))
    }

    /// Uniform `f32` in `[min, max)`.
    #[inline]
    pub fn range_f32(&mut self, min: f32, max: f32) -> f32 {
        min + (max - min) * self.next_f32()
    }

    /// Fork an independent deterministic substream for a named index/domain.
    #[inline]
    pub fn fork(&self, domain: u64) -> Self {
        let mut tmp = Self::from_seed(self.state ^ domain.wrapping_mul(0xD6E8_FEB8_6659_FD93));
        let mixed = tmp.next_u64();
        Self::from_seed(mixed)
    }
}

/// Smoothstep interpolation helper clamped to `[0, 1]`.
#[inline]
pub fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    if (edge1 - edge0).abs() < 1e-7 {
        return if x >= edge1 { 1.0 } else { 0.0 };
    }
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
