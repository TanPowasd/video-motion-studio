//! AI-readable video scope telemetry (`compute_frame_scopes`):
//! 64-bin BT.709 Luma histogram, RGB parade min/mean/max, black-crush & highlight-clip ratios,
//! saturation mean/peak/p95, skin-tone I-line vector balance, and color diagnostic hints.

use serde::{Deserialize, Serialize};

/// Number of luma histogram bins produced by `compute_frame_scopes`.
pub const LUMA_HISTOGRAM_BINS: usize = 64;

/// Structured video scope measurements & colorist diagnostic hints for a single RGBA8 frame.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NleFrameScopes {
    /// Analyzed frame width in pixels.
    pub width: u32,
    /// Analyzed frame height in pixels.
    pub height: u32,
    /// Total valid RGBA pixels sampled.
    pub pixel_count: u64,
    /// 64-bin normalized BT.709 luma distribution (`sum == 1.0` for non-empty frames).
    pub luma_histogram: Vec<f32>,
    /// Mean normalized BT.709 luma `[0.0, 1.0]`.
    pub luma_mean: f32,
    /// Minimum BT.709 luma `[0.0, 1.0]`.
    pub luma_min: f32,
    /// Maximum BT.709 luma `[0.0, 1.0]`.
    pub luma_max: f32,
    /// RGB Parade channel means `[r, g, b]` in `[0.0, 1.0]`.
    pub rgb_means: [f32; 3],
    /// RGB Parade channel minimums `[r, g, b]` in `[0.0, 1.0]`.
    pub rgb_mins: [f32; 3],
    /// RGB Parade channel maximums `[r, g, b]` in `[0.0, 1.0]`.
    pub rgb_maxs: [f32; 3],
    /// Fraction of pixels crushed below IRE 2% (`luma < 0.02`, in `[0.0, 1.0]`).
    pub black_clip_ratio: f32,
    /// Fraction of pixels clipped above IRE 98% (`luma > 0.98`, in `[0.0, 1.0]`).
    pub highlight_clip_ratio: f32,
    /// Mean HSV saturation in `[0.0, 1.0]`.
    pub saturation_mean: f32,
    /// Peak (maximum) HSV saturation in `[0.0, 1.0]`.
    pub saturation_peak: f32,
    /// 95th-percentile HSV saturation in `[0.0, 1.0]`.
    pub saturation_p95: f32,
    /// Fraction of frame pixels falling in the plausible skin-tone vector envelope `[0.0, 1.0]`.
    pub skin_tone_pixel_ratio: f32,
    /// Mean angular deviation in degrees from the NTSC/BT.709 I-line skin-tone vector (`None` if insufficient skin pixels).
    pub skin_tone_deviation_deg: Option<f32>,
    /// Estimated exposure offset in photographic stops relative to balanced mid-gray (`0.18` linear).
    pub exposure_ev_offset: f32,
    /// Human- and AI-readable color diagnostic tags (e.g. `"highlights_clipped"`, `"underexposed"`, `"warm_cast"`, `"green_screen_detected"`, `"balanced"`).
    pub diagnostics: Vec<String>,
}

impl Default for NleFrameScopes {
    fn default() -> Self {
        Self {
            width: 0,
            height: 0,
            pixel_count: 0,
            luma_histogram: vec![0.0; LUMA_HISTOGRAM_BINS],
            luma_mean: 0.0,
            luma_min: 0.0,
            luma_max: 0.0,
            rgb_means: [0.0; 3],
            rgb_mins: [0.0; 3],
            rgb_maxs: [0.0; 3],
            black_clip_ratio: 0.0,
            highlight_clip_ratio: 0.0,
            saturation_mean: 0.0,
            saturation_peak: 0.0,
            saturation_p95: 0.0,
            skin_tone_pixel_ratio: 0.0,
            skin_tone_deviation_deg: None,
            exposure_ev_offset: 0.0,
            diagnostics: vec!["empty_frame".to_owned()],
        }
    }
}

/// Compute deterministic video scopes (64-bin Luma histogram, RGB Parade, clipping ratios,
/// saturation stats, skin-tone vector balance, and diagnostic hints) from an RGBA8 frame buffer.
///
/// Never panics on zero dimensions or truncated byte slices.
pub fn compute_frame_scopes(width: u32, height: u32, rgba8: &[u8]) -> NleFrameScopes {
    let expected_pixels = (width as usize).saturating_mul(height as usize);
    let available_pixels = rgba8.len() / 4;
    let pixel_count = expected_pixels.min(available_pixels);

    if width == 0 || height == 0 || pixel_count == 0 {
        return NleFrameScopes::default();
    }

    let mut luma_bins = [0u64; LUMA_HISTOGRAM_BINS];
    let mut sat_bins = [0u64; 101];

    let mut sum_r = 0.0f64;
    let mut sum_g = 0.0f64;
    let mut sum_b = 0.0f64;
    let mut sum_luma = 0.0f64;
    let mut sum_linear_luma = 0.0f64;
    let mut sum_sat = 0.0f64;

    let mut min_rgb = [1.0f32; 3];
    let mut max_rgb = [0.0f32; 3];
    let mut luma_min = 1.0f32;
    let mut luma_max = 0.0f32;
    let mut sat_peak = 0.0f32;

    let mut black_clips = 0u64;
    let mut highlight_clips = 0u64;
    let mut skin_pixels = 0u64;
    let mut skin_angle_sum_deg = 0.0f64;

    const INV_255: f32 = 1.0 / 255.0;

    for px in rgba8[..pixel_count * 4].chunks_exact(4) {
        let r = f32::from(px[0]) * INV_255;
        let g = f32::from(px[1]) * INV_255;
        let b = f32::from(px[2]) * INV_255;

        sum_r += f64::from(r);
        sum_g += f64::from(g);
        sum_b += f64::from(b);

        min_rgb[0] = min_rgb[0].min(r);
        min_rgb[1] = min_rgb[1].min(g);
        min_rgb[2] = min_rgb[2].min(b);
        max_rgb[0] = max_rgb[0].max(r);
        max_rgb[1] = max_rgb[1].max(g);
        max_rgb[2] = max_rgb[2].max(b);

        // BT.709 luma
        let luma = (0.2126 * r + 0.7152 * g + 0.0722 * b).clamp(0.0, 1.0);
        sum_luma += f64::from(luma);
        sum_linear_luma += f64::from(srgb_to_linear_approx(luma));
        luma_min = luma_min.min(luma);
        luma_max = luma_max.max(luma);

        let bin = ((luma * (LUMA_HISTOGRAM_BINS as f32)).floor() as usize)
            .min(LUMA_HISTOGRAM_BINS - 1);
        luma_bins[bin] += 1;

        if luma < 0.02 {
            black_clips += 1;
        }
        if luma > 0.98 {
            highlight_clips += 1;
        }

        // HSV saturation
        let cmax = r.max(g).max(b);
        let cmin = r.min(g).min(b);
        let sat = if cmax > 1e-6 {
            ((cmax - cmin) / cmax).clamp(0.0, 1.0)
        } else {
            0.0
        };
        sum_sat += f64::from(sat);
        sat_peak = sat_peak.max(sat);
        let sbin = ((sat * 100.0).round() as usize).min(100);
        sat_bins[sbin] += 1;

        // YIQ I/Q skin-tone vector analysis (pure flesh tone lies along +I with Q == 0)
        if (0.15..=0.88).contains(&luma) && (0.10..=0.75).contains(&sat) {
            let i_val = 0.5957 * r - 0.2745 * g - 0.3213 * b;
            let q_val = 0.2115 * r - 0.5226 * g + 0.3111 * b;
            if i_val > 0.03 {
                let deg = q_val.atan2(i_val).to_degrees();
                if deg.abs() <= 35.0 {
                    skin_pixels += 1;
                    skin_angle_sum_deg += f64::from(deg);
                }
            }
        }
    }

    let n = pixel_count as f64;
    let luma_histogram: Vec<f32> = luma_bins.iter().map(|&c| (c as f64 / n) as f32).collect();
    let luma_mean = (sum_luma / n) as f32;
    let linear_mean = (sum_linear_luma / n) as f32;
    let rgb_means = [(sum_r / n) as f32, (sum_g / n) as f32, (sum_b / n) as f32];
    let black_clip_ratio = (black_clips as f64 / n) as f32;
    let highlight_clip_ratio = (highlight_clips as f64 / n) as f32;
    let saturation_mean = (sum_sat / n) as f32;
    let saturation_p95 = percentile_from_sat_bins(&sat_bins, pixel_count as u64, 0.95);
    let skin_tone_pixel_ratio = (skin_pixels as f64 / n) as f32;
    let skin_tone_deviation_deg = if skin_tone_pixel_ratio >= 0.005 && skin_pixels > 0 {
        Some((skin_angle_sum_deg / (skin_pixels as f64)) as f32)
    } else {
        None
    };

    // Exposure offset in stops relative to 18% middle gray
    let exposure_ev_offset = (linear_mean.max(1e-4) / 0.18).log2();

    let diagnostics = build_diagnostics(
        luma_mean,
        rgb_means,
        black_clip_ratio,
        highlight_clip_ratio,
        saturation_mean,
        skin_tone_deviation_deg,
        exposure_ev_offset,
    );

    NleFrameScopes {
        width,
        height,
        pixel_count: pixel_count as u64,
        luma_histogram,
        luma_mean,
        luma_min,
        luma_max,
        rgb_means,
        rgb_mins: min_rgb,
        rgb_maxs: max_rgb,
        black_clip_ratio,
        highlight_clip_ratio,
        saturation_mean,
        saturation_peak: sat_peak,
        saturation_p95,
        skin_tone_pixel_ratio,
        skin_tone_deviation_deg,
        exposure_ev_offset,
        diagnostics,
    }
}

#[inline]
fn srgb_to_linear_approx(c: f32) -> f32 {
    let x = c.clamp(0.0, 1.0);
    if x <= 0.04045 {
        x / 12.92
    } else {
        ((x + 0.055) / 1.055).powf(2.4)
    }
}

fn percentile_from_sat_bins(bins: &[u64; 101], total: u64, q: f64) -> f32 {
    if total == 0 {
        return 0.0;
    }
    let target = ((total as f64) * q).ceil() as u64;
    let mut acc = 0u64;
    for (idx, &count) in bins.iter().enumerate() {
        acc += count;
        if acc >= target {
            return (idx as f32) * 0.01;
        }
    }
    1.0
}

fn build_diagnostics(
    luma_mean: f32,
    rgb_means: [f32; 3],
    black_clip_ratio: f32,
    highlight_clip_ratio: f32,
    saturation_mean: f32,
    skin_tone_deviation_deg: Option<f32>,
    exposure_ev_offset: f32,
) -> Vec<String> {
    let mut hints = Vec::new();
    if highlight_clip_ratio > 0.03 {
        hints.push("highlights_clipped".to_owned());
    }
    if black_clip_ratio > 0.15 {
        hints.push("blacks_crushed".to_owned());
    }
    if luma_mean < 0.22 || exposure_ev_offset < -1.5 {
        hints.push("underexposed".to_owned());
    } else if luma_mean > 0.80 || exposure_ev_offset > 1.5 {
        hints.push("overexposed".to_owned());
    }

    let green_dominance = rgb_means[1] - rgb_means[0].max(rgb_means[2]);
    if green_dominance > 0.28 {
        hints.push("green_screen_detected".to_owned());
        hints.push("green_cast".to_owned());
    } else if green_dominance > 0.12 {
        hints.push("green_cast".to_owned());
    } else {
        let rb_diff = rgb_means[0] - rgb_means[2];
        if rb_diff > 0.12 {
            hints.push("warm_cast".to_owned());
        } else if rb_diff < -0.12 {
            hints.push("cool_cast".to_owned());
        }
    }

    if saturation_mean < 0.08 && luma_mean > 0.08 && luma_mean < 0.92 {
        hints.push("desaturated".to_owned());
    } else if saturation_mean > 0.78 {
        hints.push("oversaturated".to_owned());
    }

    if let Some(dev) = skin_tone_deviation_deg
        && dev.abs() > 12.0
    {
        hints.push("skin_tone_shifted".to_owned());
    }

    if hints.is_empty() {
        hints.push("balanced".to_owned());
    }
    hints
}
