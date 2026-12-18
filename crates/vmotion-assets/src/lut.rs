//! Standard Adobe `.cube` 3D LUT parser and procedural filmic 3D LUT generators.
//!
//! Outputs `vmotion_core::Lut3D` (`R-fastest, G-middle, B-slowest`) ready for hardware trilinear
//! `TextureDimension::D3` sampling inside BOTH preview grading and GPU NV12 export!

use crate::error::AssetError;
use std::path::Path;
use vmotion_core::Lut3D;

/// Load a standard Adobe `.cube` 3D LUT file from disk.
pub fn load_cube_lut_file(
    path: impl AsRef<Path>,
    id: u64,
    strength: f32,
) -> Result<Lut3D, AssetError> {
    let text = std::fs::read_to_string(path.as_ref())?;
    load_cube_lut_str(&text, id, strength)
}

/// Parse a standard Adobe `.cube` 3D LUT string (`LUT_3D_SIZE N`, optional `DOMAIN_MIN/MAX`).
pub fn load_cube_lut_str(text: &str, id: u64, strength: f32) -> Result<Lut3D, AssetError> {
    let mut size: Option<u32> = None;
    let mut rgba32f = Vec::new();

    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(rest) = line.strip_prefix("LUT_3D_SIZE") {
            let n: u32 = rest
                .trim()
                .parse()
                .map_err(|_| AssetError::Image(format!("invalid LUT_3D_SIZE: {line}")))?;
            if !(2..=65).contains(&n) {
                return Err(AssetError::Image(format!(
                    "LUT_3D_SIZE {n} out of supported range [2, 65]"
                )));
            }
            size = Some(n);
            rgba32f.reserve((n as usize).pow(3) * 4);
            continue;
        }
        if line.starts_with("TITLE")
            || line.starts_with("DOMAIN_MIN")
            || line.starts_with("DOMAIN_MAX")
            || line.starts_with("LUT_1D_SIZE")
        {
            continue;
        }

        let mut parts = line.split_whitespace();
        let (Some(rs), Some(gs), Some(bs)) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        let r: f32 = rs
            .parse()
            .map_err(|_| AssetError::Image(format!("invalid LUT float `{rs}`")))?;
        let g: f32 = gs
            .parse()
            .map_err(|_| AssetError::Image(format!("invalid LUT float `{gs}`")))?;
        let b: f32 = bs
            .parse()
            .map_err(|_| AssetError::Image(format!("invalid LUT float `{bs}`")))?;
        rgba32f.extend_from_slice(&[r.clamp(0.0, 4.0), g.clamp(0.0, 4.0), b.clamp(0.0, 4.0), 1.0]);
    }

    let size = size.ok_or_else(|| AssetError::Image("missing LUT_3D_SIZE header".into()))?;
    let expected = (size as usize).pow(3) * 4;
    if rgba32f.len() != expected {
        return Err(AssetError::Image(format!(
            "LUT_3D_SIZE {size} expects {} entries, found {}",
            expected / 4,
            rgba32f.len() / 4
        )));
    }

    Ok(Lut3D {
        id,
        version: 1,
        size,
        rgba32f,
        strength: strength.clamp(0.0, 1.0),
    })
}

/// Generate a procedural cinematic Teal-Orange / Cyber-PV 3D LUT (`size = 17` or `33`)
/// with deep sapphire-teal shadows, crisp midtone contrast, and warm golden-rose highlights.
pub fn generate_cyber_teal_orange_lut(id: u64, size: u32, strength: f32) -> Lut3D {
    let n = size.clamp(4, 33);
    let mut rgba32f = Vec::with_capacity((n as usize).pow(3) * 4);
    let inv = 1.0 / (n - 1) as f32;

    for bi in 0..n {
        let b = bi as f32 * inv;
        for gi in 0..n {
            let g = gi as f32 * inv;
            for ri in 0..n {
                let r = ri as f32 * inv;
                let lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;

                // Subtle cinema S-curve contrast
                let sc = |v: f32| {
                    let s = v * v * (3.0 - 2.0 * v);
                    v * 0.72 + s * 0.28
                };
                let mut ro = sc(r);
                let mut go = sc(g);
                let mut bo = sc(b);

                // Split toning: cool cyan-teal shadows + warm amber-gold highlights
                let shadow_w = (1.0 - lum).powi(2) * 0.12;
                let high_w = lum.powi(2) * 0.11;
                ro = ro - shadow_w * 0.55 + high_w * 0.95;
                go = go + shadow_w * 0.28 + high_w * 0.35;
                bo = bo + shadow_w * 0.90 - high_w * 0.45;

                // Crisp saturation boost (+10%)
                let l2 = 0.2126 * ro + 0.7152 * go + 0.0722 * bo;
                ro = (l2 + (ro - l2) * 1.10).clamp(0.0, 1.0);
                go = (l2 + (go - l2) * 1.10).clamp(0.0, 1.0);
                bo = (l2 + (bo - l2) * 1.10).clamp(0.0, 1.0);

                rgba32f.extend_from_slice(&[ro, go, bo, 1.0]);
            }
        }
    }

    Lut3D {
        id,
        version: 1,
        size: n,
        rgba32f,
        strength: strength.clamp(0.0, 1.0),
    }
}
