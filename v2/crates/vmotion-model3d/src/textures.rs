//! Deterministic procedural PBR texture baker outputting sRGB RGBA8 PNG bytes for embedded glTF 2.0 images.

use crate::error::{Model3DError, Model3DResult};
use crate::schema::{
    Color3DSpec, Model3DMaterialSpec, ProceduralTextureKind, ProceduralTextureSpec, sanitize_finite,
};
use vmotion_core::HdrColor;

/// Bake a `ProceduralTextureSpec` into deterministic sRGB RGBA8 PNG bytes.
pub fn bake_procedural_texture_png(
    mat: &Model3DMaterialSpec,
    spec: &ProceduralTextureSpec,
) -> Model3DResult<Vec<u8>> {
    let size = spec.resolution.clamp(16, 512);
    let scale = sanitize_finite(spec.scale, 4.0).abs().max(0.25);
    let col_a = spec
        .color_a
        .as_ref()
        .map(Color3DSpec::to_hdr)
        .unwrap_or_else(|| mat.base_color.to_hdr());
    let col_b = spec.color_b.as_ref().map(Color3DSpec::to_hdr).unwrap_or_else(|| {
        HdrColor::new(
            (col_a.r * 0.55).clamp(0.0, 1.0),
            (col_a.g * 0.55).clamp(0.0, 1.0),
            (col_a.b * 0.55).clamp(0.0, 1.0),
            col_a.a,
        )
    });

    let mut rgba = vec![0u8; (size * size * 4) as usize];
    let inv = 1.0 / size as f32;

    for y in 0..size {
        let v = (y as f32 + 0.5) * inv;
        for x in 0..size {
            let u = (x as f32 + 0.5) * inv;
            let mix = eval_pattern(spec.kind, u, v, scale);
            let c = col_a.lerp(col_b, mix.clamp(0.0, 1.0));
            let off = ((y * size + x) * 4) as usize;
            rgba[off] = linear_to_srgb_u8(c.r);
            rgba[off + 1] = linear_to_srgb_u8(c.g);
            rgba[off + 2] = linear_to_srgb_u8(c.b);
            rgba[off + 3] = (c.a.clamp(0.0, 1.0) * 255.0).round() as u8;
        }
    }

    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, size, size);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Fast);
        let mut writer = encoder
            .write_header()
            .map_err(|e| Model3DError::GlbExport(format!("PNG header error: {e}")))?;
        writer
            .write_image_data(&rgba)
            .map_err(|e| Model3DError::GlbExport(format!("PNG encode error: {e}")))?;
    }
    Ok(out)
}

fn eval_pattern(kind: ProceduralTextureKind, u: f32, v: f32, scale: f32) -> f32 {
    match kind {
        ProceduralTextureKind::Grid => {
            let fx = (u * scale).fract();
            let fy = (v * scale).fract();
            let line_x = (fx < 0.055 || fx > 0.945) as u8;
            let line_y = (fy < 0.055 || fy > 0.945) as u8;
            if (line_x | line_y) != 0 { 1.0 } else { 0.0 }
        }
        ProceduralTextureKind::BrushedMetal => {
            let streak = value_noise_2d(u * scale * 0.7, v * scale * 22.0, 17);
            let fine = value_noise_2d(u * scale * 3.0, v * scale * 48.0, 53);
            (streak * 0.7 + fine * 0.3).clamp(0.0, 1.0)
        }
        ProceduralTextureKind::NoiseBump => {
            let n1 = value_noise_2d(u * scale * 2.0, v * scale * 2.0, 31);
            let n2 = value_noise_2d(u * scale * 4.0, v * scale * 4.0, 71);
            let n3 = value_noise_2d(u * scale * 8.0, v * scale * 8.0, 131);
            (n1 * 0.55 + n2 * 0.30 + n3 * 0.15).clamp(0.0, 1.0)
        }
        ProceduralTextureKind::Stripes => {
            let band = ((u + v) * scale).fract();
            if band < 0.5 { 0.0 } else { 1.0 }
        }
        ProceduralTextureKind::PanelSeams => {
            let gx = (u * scale).floor() as i32;
            let gy = (v * scale).floor() as i32;
            let fx = (u * scale).fract();
            let fy = (v * scale).fract();
            let seam = fx < 0.035 || fx > 0.965 || fy < 0.035 || fy > 0.965;
            if seam {
                return 0.95;
            }
            // Corner rivets
            let rx = (fx - 0.10).abs().min((fx - 0.90).abs());
            let ry = (fy - 0.10).abs().min((fy - 0.90).abs());
            if rx * rx + ry * ry < 0.0012 {
                return 0.80;
            }
            // Subtle per-panel tone variation
            hash2(gx, gy, 211) * 0.22
        }
        ProceduralTextureKind::Checker => {
            let ix = (u * scale).floor() as i32;
            let iy = (v * scale).floor() as i32;
            if ((ix + iy) & 1) == 0 { 0.0 } else { 1.0 }
        }
    }
}

fn hash2(ix: i32, iy: i32, seed: u32) -> f32 {
    let mut n = (ix.wrapping_mul(374_761_393))
        .wrapping_add(iy.wrapping_mul(668_265_263))
        .wrapping_add((seed as i32).wrapping_mul(1_442_695_041)) as u32;
    n = (n ^ (n >> 13)).wrapping_mul(1_274_126_177);
    ((n ^ (n >> 16)) & 0x00ff_ffff) as f32 / 16_777_215.0
}

fn value_noise_2d(x: f32, y: f32, seed: u32) -> f32 {
    let ix = x.floor() as i32;
    let iy = y.floor() as i32;
    let fx = x - ix as f32;
    let fy = y - iy as f32;
    let ux = fx * fx * (3.0 - 2.0 * fx);
    let uy = fy * fy * (3.0 - 2.0 * fy);
    let a = hash2(ix, iy, seed);
    let b = hash2(ix + 1, iy, seed);
    let c = hash2(ix, iy + 1, seed);
    let d = hash2(ix + 1, iy + 1, seed);
    let top = a + (b - a) * ux;
    let bot = c + (d - c) * ux;
    top + (bot - top) * uy
}

#[inline]
fn linear_to_srgb_u8(c: f32) -> u8 {
    let x = c.clamp(0.0, 1.0);
    let s = if x <= 0.003_130_8 {
        x * 12.92
    } else {
        1.055 * x.powf(1.0 / 2.4) - 0.055
    };
    (s.clamp(0.0, 1.0) * 255.0).round() as u8
}
