//! Image (`PNG`/`JPEG`/`WebP`) and 360° Radiance `.hdr` (RGBE) HDRI Environment Map loaders,
//! plus a deterministic high-dynamic-range procedural studio softbox HDRI generator.

use crate::error::AssetError;
use glam::Vec3;
use image::ImageReader;
use std::f32::consts::{PI, TAU};
use std::io::Cursor;
use std::path::Path;
use vmotion_core::{ImageAsset, RtHdriMap};

/// Load a `PNG`, `JPEG`, or `WebP` file from disk into a GPU-ready `ImageAsset`.
pub fn load_image_file(path: impl AsRef<Path>, id: u64) -> Result<ImageAsset, AssetError> {
    let bytes = std::fs::read(path.as_ref())?;
    load_image_bytes(&bytes, id)
}

/// Decode a `PNG`, `JPEG`, or `WebP` byte buffer into a GPU-ready `ImageAsset`.
pub fn load_image_bytes(bytes: &[u8], id: u64) -> Result<ImageAsset, AssetError> {
    let img = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| AssetError::Image(e.to_string()))?
        .decode()
        .map_err(|e| AssetError::Image(e.to_string()))?;
    let rgba = img.to_rgba8();
    let (width, height) = rgba.dimensions();
    Ok(ImageAsset {
        id,
        version: 1,
        width,
        height,
        rgba8: rgba.into_raw(),
    })
}

/// Load a 360° equirectangular Radiance `.hdr` (RGBE) environment map from disk.
pub fn load_hdri_file(
    path: impl AsRef<Path>,
    id: u64,
    intensity: f32,
) -> Result<RtHdriMap, AssetError> {
    let bytes = std::fs::read(path.as_ref())?;
    load_hdri_bytes(&bytes, id, intensity)
}

/// Decode a 360° equirectangular Radiance `.hdr` (RGBE) byte buffer into `RtHdriMap`.
pub fn load_hdri_bytes(bytes: &[u8], id: u64, intensity: f32) -> Result<RtHdriMap, AssetError> {
    let img = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| AssetError::Image(e.to_string()))?
        .decode()
        .map_err(|e| AssetError::Image(e.to_string()))?;
    let rgb32 = img.to_rgb32f();
    let (width, height) = rgb32.dimensions();
    let mut rgba32f = Vec::with_capacity((width as usize) * (height as usize) * 4);
    for p in rgb32.pixels() {
        rgba32f.push(p.0[0].max(0.0));
        rgba32f.push(p.0[1].max(0.0));
        rgba32f.push(p.0[2].max(0.0));
        rgba32f.push(1.0);
    }
    Ok(RtHdriMap {
        id,
        version: 1,
        width,
        height,
        rgba32f,
        intensity: intensity.max(0.0),
        rotation_y_rad: 0.0,
    })
}

/// Procedurally synthesize a crisp 360° equirectangular HDRI studio + cyber-cathedral dome.
///
/// Produces rich overhead softboxes, dual cyan/amber rim light strips, and atmospheric horizon
/// gradients so chrome mirrors, diamonds, and optical glass catch studio-grade HDR reflections
/// with zero external `.hdr` file dependencies!
pub fn generate_studio_hdri(id: u64, width: u32, height: u32, intensity: f32) -> RtHdriMap {
    let w = width.max(64);
    let h = height.max(32);
    let mut rgba32f = Vec::with_capacity((w as usize) * (h as usize) * 4);

    let key_dir = Vec3::new(-0.45, 0.72, 0.52).normalize();
    let cyan_dir = Vec3::new(-0.82, 0.35, -0.45).normalize();
    let warm_dir = Vec3::new(0.84, 0.32, 0.43).normalize();

    for y in 0..h {
        let v = (y as f32 + 0.5) / h as f32;
        let theta = v * PI; // 0 = +Y zenith, PI = -Y nadir
        let sin_t = theta.sin();
        let cos_t = theta.cos();

        for x in 0..w {
            let u = (x as f32 + 0.5) / w as f32;
            let phi = (u - 0.5) * TAU;
            let dir = Vec3::new(sin_t * phi.cos(), cos_t, sin_t * phi.sin());

            // Base studio sky dome gradient
            let mut c = if dir.y >= 0.0 {
                let t = dir.y.powf(0.5);
                Vec3::new(0.08, 0.11, 0.18).lerp(Vec3::new(0.015, 0.025, 0.055), t)
            } else {
                let t = (-dir.y).powf(0.6);
                Vec3::new(0.06, 0.07, 0.10).lerp(Vec3::new(0.012, 0.014, 0.02), t)
            };

            // Crisp studio overhead rectangular softbox highlight (looks incredible in curved glass!)
            if dir.y > 0.72 && dir.x.abs() < 0.42 && dir.z.abs() < 0.35 {
                let edge_x = (1.0 - (dir.x.abs() / 0.42).powf(6.0)).max(0.0);
                let edge_z = (1.0 - (dir.z.abs() / 0.35).powf(6.0)).max(0.0);
                c += Vec3::new(4.8, 4.6, 4.3) * edge_x * edge_z;
            }

            // Focused HDR key sun/rim orb
            let d_key = dir.dot(key_dir).max(0.0);
            c += Vec3::new(9.5, 8.8, 7.6) * d_key.powf(180.0);
            c += Vec3::new(0.55, 0.52, 0.48) * d_key.powf(12.0);

            // Cool electric cyan studio strip softbox (left)
            let d_cyan = dir.dot(cyan_dir).max(0.0);
            c += Vec3::new(0.65, 3.6, 5.2) * d_cyan.powf(28.0);

            // Warm amber-rose studio strip softbox (right)
            let d_warm = dir.dot(warm_dir).max(0.0);
            c += Vec3::new(4.8, 1.85, 1.15) * d_warm.powf(26.0);

            // Subtle architectural horizon glow ring
            let horizon = (-((dir.y - 0.03) * 14.0).powi(2)).exp();
            c += Vec3::new(0.18, 0.30, 0.48) * horizon;

            rgba32f.push(c.x);
            rgba32f.push(c.y);
            rgba32f.push(c.z);
            rgba32f.push(1.0);
        }
    }

    RtHdriMap {
        id,
        version: 1,
        width: w,
        height: h,
        rgba32f,
        intensity: intensity.max(0.0),
        rotation_y_rad: 0.0,
    }
}
