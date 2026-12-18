//! Linear-light HDR color math and sRGB conversion utilities.

use crate::error::CoreError;
use bytemuck::{Pod, Zeroable};
use serde::{Deserialize, Serialize};
use vmotion_native_cpp::HdrColor as NativeHdrColor;

/// Linear-light HDR RGBA color (RGB values may exceed `1.0` to drive HDR Bloom).
#[derive(Debug, Clone, Copy, PartialEq, Default, Pod, Zeroable, Serialize, Deserialize)]
#[repr(C)]
pub struct HdrColor {
    /// Linear red channel.
    pub r: f32,
    /// Linear green channel.
    pub g: f32,
    /// Linear blue channel.
    pub b: f32,
    /// Alpha channel in `[0, 1]`.
    pub a: f32,
}

impl HdrColor {
    /// Opaque black.
    pub const BLACK: Self = Self::new(0.0, 0.0, 0.0, 1.0);
    /// Transparent black.
    pub const TRANSPARENT: Self = Self::new(0.0, 0.0, 0.0, 0.0);
    /// Opaque SDR white.
    pub const WHITE: Self = Self::new(1.0, 1.0, 1.0, 1.0);

    /// Construct a linear HDR color directly.
    #[inline]
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    /// Convert sRGB `[0, 1]` channels to exact linear-light RGBA.
    #[inline]
    pub fn from_srgb(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self {
            r: srgb_to_linear(r),
            g: srgb_to_linear(g),
            b: srgb_to_linear(b),
            a: a.clamp(0.0, 1.0),
        }
    }

    /// Parse `#RRGGBB` or `#RRGGBBAA` sRGB hex into linear-light RGBA.
    pub fn from_hex(hex: &str) -> Result<Self, CoreError> {
        let s = hex.strip_prefix('#').unwrap_or(hex);
        let parse_byte = |i: usize| -> Result<f32, CoreError> {
            u8::from_str_radix(&s[i..i + 2], 16)
                .map(|v| f32::from(v) / 255.0)
                .map_err(|_| CoreError::InvalidColor(hex.to_owned()))
        };
        match s.len() {
            6 => Ok(Self::from_srgb(
                parse_byte(0)?,
                parse_byte(2)?,
                parse_byte(4)?,
                1.0,
            )),
            8 => Ok(Self::from_srgb(
                parse_byte(0)?,
                parse_byte(2)?,
                parse_byte(4)?,
                parse_byte(6)?,
            )),
            _ => Err(CoreError::InvalidColor(hex.to_owned())),
        }
    }

    /// Multiply RGB emission for HDR glow while preserving alpha.
    #[inline]
    pub const fn emission(self, gain: f32) -> Self {
        Self {
            r: self.r * gain,
            g: self.g * gain,
            b: self.b * gain,
            a: self.a,
        }
    }

    /// Return a copy with alpha replaced.
    #[inline]
    pub const fn with_alpha(self, a: f32) -> Self {
        Self { a, ..self }
    }

    /// Linearly interpolate between two HDR colors.
    #[inline]
    pub fn lerp(self, other: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        Self {
            r: self.r + (other.r - self.r) * t,
            g: self.g + (other.g - self.g) * t,
            b: self.b + (other.b - self.b) * t,
            a: self.a + (other.a - self.a) * t,
        }
    }

    /// Convert to array `[r, g, b, a]`.
    #[inline]
    pub const fn to_array(self) -> [f32; 4] {
        [self.r, self.g, self.b, self.a]
    }
}

impl From<HdrColor> for NativeHdrColor {
    #[inline]
    fn from(c: HdrColor) -> Self {
        Self::new(c.r, c.g, c.b, c.a)
    }
}

/// IEC 61966-2-1 sRGB EOTF (`sRGB -> linear`).
#[inline]
pub fn srgb_to_linear(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}
