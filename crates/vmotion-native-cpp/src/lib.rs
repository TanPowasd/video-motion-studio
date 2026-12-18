//! Layer 0: Safe Rust bindings to C++20 SIMD pixel kernels and high-speed GPU ribbon tessellators.
//!
//! All memory ownership stays in Rust; the C++ layer holds zero global mutable state,
//! performs zero heap allocations on hot paths, and communicates over a versioned C11 ABI.

use bytemuck::{Pod, Zeroable};
use thiserror::Error;

/// Expected C ABI version matching `VM_NATIVE_ABI_VERSION` in `vm_native.h`.
pub const ABI_VERSION: u32 = 1;

/// Errors returned by Layer 0 C++20 native kernels.
#[derive(Debug, Error, Clone, Copy, PartialEq, Eq)]
pub enum NativeError {
    /// Null pointer, odd NV12 dimension, out-of-range enum, or invalid slice length.
    #[error("invalid argument passed to native C++ kernel")]
    InvalidArgument,
    /// Caller-provided output buffer is too small for the requested operation.
    #[error("output buffer capacity exceeded")]
    BufferTooSmall,
    /// Frame dimensions exceed the kernel safety limit (16384x16384).
    #[error("frame dimension exceeds kernel limit")]
    DimensionLimit,
    /// Non-finite or negative numeric input (e.g. NaN exposure or <= 0 stroke width).
    #[error("invalid numeric parameter")]
    Numeric,
    /// Unrecognized status code from FFI boundary.
    #[error("unknown native status code: {0}")]
    Unknown(u32),
}

impl NativeError {
    #[inline]
    fn from_status(code: u32) -> Result<(), Self> {
        match code {
            0 => Ok(()),
            1 => Err(Self::InvalidArgument),
            2 => Err(Self::BufferTooSmall),
            3 => Err(Self::DimensionLimit),
            4 => Err(Self::Numeric),
            other => Err(Self::Unknown(other)),
        }
    }
}

/// HDR-to-SDR tone mapping operator for `RGBA16F -> RGBA8` conversion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum ToneMapMode {
    /// Simple linear clamp `[0, 1]` before sRGB OETF.
    LinearClamp = 0,
    /// Simple Reinhard `x / (1 + x)`.
    Reinhard = 1,
    /// Academy Color Encoding System filmic approximation (crisp contrast + highlight roll-off).
    #[default]
    AcesFilmic = 2,
    /// AgX filmic curve with natural bright-color desaturation.
    AgX = 3,
}

/// Stroke endpoint cap style.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum LineCap {
    /// Flat flush cap at endpoints.
    #[default]
    Butt = 0,
    /// Extended cap for rounded fragment shading.
    Round = 1,
    /// Half-width square extension.
    Square = 2,
}

/// Stroke corner join style.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum LineJoin {
    /// Clamped bevel join.
    Bevel = 0,
    /// Miter join clamped by `miter_limit`.
    #[default]
    Miter = 1,
    /// Smooth rounded join.
    Round = 2,
}

/// Runtime CPU SIMD feature report from the C++20 kernel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct CpuCaps {
    /// C ABI version number.
    pub abi_version: u32,
    /// Non-zero when compiled with AVX2 intrinsics and supported by host CPU.
    pub has_avx2: u32,
    /// Non-zero when hardware F16C half-float instructions are active.
    pub has_f16c: u32,
    /// Non-zero when hardware FMA instructions are active.
    pub has_fma: u32,
}

/// 2D point passed to the C++20 tessellator.
#[derive(Debug, Clone, Copy, PartialEq, Default, Pod, Zeroable)]
#[repr(C)]
pub struct Vec2 {
    /// X coordinate in pixels.
    pub x: f32,
    /// Y coordinate in pixels.
    pub y: f32,
}

impl Vec2 {
    /// Construct a 2D point.
    #[inline]
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

/// Linear HDR RGBA color (channels may exceed `1.0` for HDR bloom emission).
#[derive(Debug, Clone, Copy, PartialEq, Default, Pod, Zeroable)]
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
    /// Construct a linear HDR color.
    #[inline]
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    /// Scale RGB emission intensity while preserving alpha.
    #[inline]
    pub const fn with_intensity(self, intensity: f32) -> Self {
        Self {
            r: self.r * intensity,
            g: self.g * intensity,
            b: self.b * intensity,
            a: self.a,
        }
    }
}

/// Analytic anti-aliased GPU ribbon vertex (48 bytes, matches `VmRibbonVertex`).
#[derive(Debug, Clone, Copy, PartialEq, Default, Pod, Zeroable)]
#[repr(C)]
pub struct RibbonVertex {
    /// Position X in pixels.
    pub x: f32,
    /// Position Y in pixels.
    pub y: f32,
    /// Normalized arc-length progress `[0, 1]`.
    pub u: f32,
    /// Signed cross-section distance in multiples of half-width.
    pub edge_dist: f32,
    /// Half stroke width in pixels.
    pub half_px: f32,
    /// Soft AA / glow feather radius in pixels.
    pub feather: f32,
    /// Alignment padding.
    pub _pad0: f32,
    /// Alignment padding.
    pub _pad1: f32,
    /// Linear HDR red.
    pub r: f32,
    /// Linear HDR green.
    pub g: f32,
    /// Linear HDR blue.
    pub b: f32,
    /// Linear alpha.
    pub a: f32,
}

/// Configuration for polyline and cubic Bezier GPU ribbon tessellation.
#[derive(Debug, Clone, Copy, PartialEq)]
#[repr(C)]
pub struct StrokeStyle {
    /// Stroke width in pixels (must be > 0).
    pub width_px: f32,
    /// Anti-aliasing / soft glow feather in pixels.
    pub feather_px: f32,
    /// Maximum miter ratio at sharp corners.
    pub miter_limit: f32,
    /// Curve flattening tolerance in pixels (smaller = smoother).
    pub tolerance_px: f32,
    /// Linear HDR color at stroke start (`u = 0`).
    pub start_color: HdrColor,
    /// Linear HDR color at stroke end (`u = 1`).
    pub end_color: HdrColor,
    /// Endpoint cap mode (`LineCap as u32`).
    pub cap: u32,
    /// Corner join mode (`LineJoin as u32`).
    pub join: u32,
    /// Non-zero to close the loop from last point back to first.
    pub closed: u32,
    /// Alignment padding.
    pub _pad: u32,
}

impl Default for StrokeStyle {
    fn default() -> Self {
        let white = HdrColor::new(1.0, 1.0, 1.0, 1.0);
        Self {
            width_px: 2.0,
            feather_px: 1.0,
            miter_limit: 4.0,
            tolerance_px: 0.35,
            start_color: white,
            end_color: white,
            cap: LineCap::Round as u32,
            join: LineJoin::Miter as u32,
            closed: 0,
            _pad: 0,
        }
    }
}

/// Pixel comparison summary produced by `diff_rgba8`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
#[repr(C)]
pub struct DiffStats {
    /// Maximum absolute per-channel difference `[0, 255]`.
    pub max_channel_diff: u32,
    /// Number of pixels where at least one RGBA channel differs.
    pub differing_pixels: u64,
    /// Mean absolute per-channel difference across all pixels.
    pub mean_abs_diff: f64,
}

#[repr(C)]
struct FfiTessOutput {
    vertices: *mut RibbonVertex,
    vertex_capacity: usize,
    vertex_count: usize,
    indices: *mut u32,
    index_capacity: usize,
    index_count: usize,
}

unsafe extern "C" {
    fn vm_native_cpu_caps() -> CpuCaps;

    fn vm_tonemap_rgba16f_to_rgba8(
        src_rgba16f: *const u16,
        dst_rgba8: *mut u8,
        pixel_count: usize,
        exposure: f32,
        tonemap_mode: u32,
        force_scalar: u32,
    ) -> u32;

    fn vm_rgba8_to_nv12_bt709(
        src_rgba8: *const u8,
        width: u32,
        height: u32,
        src_stride_bytes: u32,
        dst_y: *mut u8,
        dst_uv: *mut u8,
        full_range: u32,
        force_scalar: u32,
    ) -> u32;

    fn vm_diff_rgba8(a: *const u8, b: *const u8, pixel_count: usize, out: *mut DiffStats) -> u32;

    fn vm_tessellate_polyline(
        points: *const Vec2,
        point_count: usize,
        style: *const StrokeStyle,
        out: *mut FfiTessOutput,
    ) -> u32;

    fn vm_tessellate_cubic_bezier(
        control_points: *const Vec2,
        segment_count: usize,
        style: *const StrokeStyle,
        out: *mut FfiTessOutput,
    ) -> u32;

    fn vm_trim_polyline(
        points: *const Vec2,
        point_count: usize,
        closed: u32,
        trim_start: f32,
        trim_end: f32,
        out_points: *mut Vec2,
        out_capacity: usize,
        out_count: *mut usize,
    ) -> u32;

    fn vm_triangulate_polygon(
        points: *const Vec2,
        point_count: usize,
        out_indices: *mut u32,
        out_capacity: usize,
        out_count: *mut usize,
    ) -> u32;
}

/// Query active SIMD capabilities and verify ABI compatibility.
#[inline]
pub fn cpu_caps() -> CpuCaps {
    // SAFETY: Pure read-only CPUID query with no pointer inputs.
    let caps = unsafe { vm_native_cpu_caps() };
    debug_assert_eq!(caps.abi_version, ABI_VERSION, "C++ ABI version mismatch");
    caps
}

/// Convert linear `RGBA16F` pixels (`4 * pixel_count` half-float `u16`s) to sRGB `RGBA8`.
pub fn tonemap_rgba16f_to_rgba8(
    src_rgba16f: &[u16],
    dst_rgba8: &mut [u8],
    exposure: f32,
    mode: ToneMapMode,
) -> Result<(), NativeError> {
    tonemap_rgba16f_to_rgba8_impl(src_rgba16f, dst_rgba8, exposure, mode, false)
}

/// Scalar-forced reference entry point used for SIMD parity testing.
pub fn tonemap_rgba16f_to_rgba8_scalar(
    src_rgba16f: &[u16],
    dst_rgba8: &mut [u8],
    exposure: f32,
    mode: ToneMapMode,
) -> Result<(), NativeError> {
    tonemap_rgba16f_to_rgba8_impl(src_rgba16f, dst_rgba8, exposure, mode, true)
}

fn tonemap_rgba16f_to_rgba8_impl(
    src_rgba16f: &[u16],
    dst_rgba8: &mut [u8],
    exposure: f32,
    mode: ToneMapMode,
    force_scalar: bool,
) -> Result<(), NativeError> {
    if !src_rgba16f.len().is_multiple_of(4) || src_rgba16f.len() != dst_rgba8.len() {
        return Err(NativeError::InvalidArgument);
    }
    let pixel_count = src_rgba16f.len() / 4;
    if pixel_count == 0 {
        return Ok(());
    }
    // SAFETY: Buffer lengths are validated to hold `pixel_count * 4` elements each.
    let status = unsafe {
        vm_tonemap_rgba16f_to_rgba8(
            src_rgba16f.as_ptr(),
            dst_rgba8.as_mut_ptr(),
            pixel_count,
            exposure,
            mode as u32,
            u32::from(force_scalar),
        )
    };
    NativeError::from_status(status)
}

/// Convert `RGBA8` frame to BT.709 `NV12` (`dst_y: w*h`, `dst_uv: w*h/2`) using AVX2 SIMD when available.
pub fn rgba8_to_nv12_bt709(
    src_rgba8: &[u8],
    width: u32,
    height: u32,
    src_stride_bytes: u32,
    dst_y: &mut [u8],
    dst_uv: &mut [u8],
    full_range: bool,
) -> Result<(), NativeError> {
    rgba8_to_nv12_bt709_impl(
        src_rgba8,
        width,
        height,
        src_stride_bytes,
        dst_y,
        dst_uv,
        full_range,
        false,
    )
}

/// Scalar-forced BT.709 `RGBA8 -> NV12` reference entry point for SIMD parity tests.
#[allow(clippy::too_many_arguments)]
pub fn rgba8_to_nv12_bt709_scalar(
    src_rgba8: &[u8],
    width: u32,
    height: u32,
    src_stride_bytes: u32,
    dst_y: &mut [u8],
    dst_uv: &mut [u8],
    full_range: bool,
) -> Result<(), NativeError> {
    rgba8_to_nv12_bt709_impl(
        src_rgba8,
        width,
        height,
        src_stride_bytes,
        dst_y,
        dst_uv,
        full_range,
        true,
    )
}

#[allow(clippy::too_many_arguments)]
fn rgba8_to_nv12_bt709_impl(
    src_rgba8: &[u8],
    width: u32,
    height: u32,
    src_stride_bytes: u32,
    dst_y: &mut [u8],
    dst_uv: &mut [u8],
    full_range: bool,
    force_scalar: bool,
) -> Result<(), NativeError> {
    if width == 0 || height == 0 || (width & 1) != 0 || (height & 1) != 0 {
        return Err(NativeError::InvalidArgument);
    }
    let min_src = (height as usize)
        .checked_mul(src_stride_bytes as usize)
        .ok_or(NativeError::DimensionLimit)?;
    let y_len = (width as usize)
        .checked_mul(height as usize)
        .ok_or(NativeError::DimensionLimit)?;
    let uv_len = y_len / 2;

    if src_stride_bytes < width * 4
        || src_rgba8.len() < min_src
        || dst_y.len() < y_len
        || dst_uv.len() < uv_len
    {
        return Err(NativeError::BufferTooSmall);
    }

    // SAFETY: All source and destination slices have verified capacity for `(width, height)`.
    let status = unsafe {
        vm_rgba8_to_nv12_bt709(
            src_rgba8.as_ptr(),
            width,
            height,
            src_stride_bytes,
            dst_y.as_mut_ptr(),
            dst_uv.as_mut_ptr(),
            u32::from(full_range),
            u32::from(force_scalar),
        )
    };
    NativeError::from_status(status)
}

/// Compute exact per-channel maximum difference between two equal-sized `RGBA8` images.
pub fn diff_rgba8(a: &[u8], b: &[u8]) -> Result<DiffStats, NativeError> {
    if a.len() != b.len() || !a.len().is_multiple_of(4) {
        return Err(NativeError::InvalidArgument);
    }
    let mut stats = DiffStats::default();
    // SAFETY: Both slices have identical validated length `pixel_count * 4`.
    let status = unsafe { vm_diff_rgba8(a.as_ptr(), b.as_ptr(), a.len() / 4, &mut stats) };
    NativeError::from_status(status)?;
    Ok(stats)
}

/// Reusable caller-owned geometry arena fed by the C++20 tessellator with zero heap churn per frame.
#[derive(Debug, Default)]
pub struct RibbonMeshBuffer {
    /// Emitted analytic-AA ribbon vertices.
    pub vertices: Vec<RibbonVertex>,
    /// Emitted triangle indices referencing `vertices`.
    pub indices: Vec<u32>,
}

impl RibbonMeshBuffer {
    /// Create a pre-allocated mesh arena.
    pub fn with_capacity(vertices: usize, indices: usize) -> Self {
        Self {
            vertices: Vec::with_capacity(vertices),
            indices: Vec::with_capacity(indices),
        }
    }

    /// Clear emitted geometry while retaining allocated capacity.
    #[inline]
    pub fn clear(&mut self) {
        self.vertices.clear();
        self.indices.clear();
    }

    /// Tessellate a 2D polyline directly into this buffer, automatically growing capacity if needed.
    pub fn push_polyline(&mut self, points: &[Vec2], style: &StrokeStyle) -> Result<(), NativeError> {
        if points.len() < 2 {
            return Ok(());
        }
        let needed_v = (points.len() + 2) * 2;
        let needed_i = (points.len() + 2) * 6;
        self.vertices.reserve(needed_v);
        self.indices.reserve(needed_i);

        let mut ffi = FfiTessOutput {
            vertices: self.vertices.as_mut_ptr(),
            vertex_capacity: self.vertices.capacity(),
            vertex_count: self.vertices.len(),
            indices: self.indices.as_mut_ptr(),
            index_capacity: self.indices.capacity(),
            index_count: self.indices.len(),
        };

        // SAFETY: `ffi` points into valid spare capacity of `self.vertices` and `self.indices`,
        // and we only advance `.len()` after C++ returns `VM_OK` with counts <= capacity.
        let status = unsafe {
            vm_tessellate_polyline(points.as_ptr(), points.len(), style, &mut ffi)
        };
        NativeError::from_status(status)?;
        assert!(ffi.vertex_count <= self.vertices.capacity());
        assert!(ffi.index_count <= self.indices.capacity());
        // SAFETY: C++ initialized `[old_len..new_len)` of both POD `Vec` buffers.
        unsafe {
            self.vertices.set_len(ffi.vertex_count);
            self.indices.set_len(ffi.index_count);
        }
        Ok(())
    }

    /// Tessellate a chain of cubic Bezier curves (`control_points.len() == 1 + 3 * segments`).
    pub fn push_cubic_bezier(
        &mut self,
        control_points: &[Vec2],
        style: &StrokeStyle,
    ) -> Result<(), NativeError> {
        if control_points.len() < 4 || !(control_points.len() - 1).is_multiple_of(3) {
            return Err(NativeError::InvalidArgument);
        }
        let segments = (control_points.len() - 1) / 3;
        // Grow capacity adaptively if the curve subdivides finely.
        let mut grow_v = segments * 96 + 64;
        let mut grow_i = grow_v * 3;

        for _ in 0..4 {
            self.vertices.reserve(grow_v);
            self.indices.reserve(grow_i);

            let mut ffi = FfiTessOutput {
                vertices: self.vertices.as_mut_ptr(),
                vertex_capacity: self.vertices.capacity(),
                vertex_count: self.vertices.len(),
                indices: self.indices.as_mut_ptr(),
                index_capacity: self.indices.capacity(),
                index_count: self.indices.len(),
            };

            // SAFETY: Valid pointers and capacities; C++ restores counts on `VM_ERR_BUFFER_TOO_SMALL`.
            let status = unsafe {
                vm_tessellate_cubic_bezier(control_points.as_ptr(), segments, style, &mut ffi)
            };
            match NativeError::from_status(status) {
                Ok(()) => {
                    assert!(ffi.vertex_count <= self.vertices.capacity());
                    assert!(ffi.index_count <= self.indices.capacity());
                    // SAFETY: C++ initialized `[old_len..new_len)` of both POD buffers.
                    unsafe {
                        self.vertices.set_len(ffi.vertex_count);
                        self.indices.set_len(ffi.index_count);
                    }
                    return Ok(());
                }
                Err(NativeError::BufferTooSmall) => {
                    grow_v *= 2;
                    grow_i *= 2;
                }
                Err(other) => return Err(other),
            }
        }
        Err(NativeError::BufferTooSmall)
    }
}

/// Arc-length parameterized polyline trim (`trim_start`..`trim_end` in `[0, 1]`) via Layer 0 C++20 kernel.
pub fn trim_polyline(
    points: &[Vec2],
    closed: bool,
    trim_start: f32,
    trim_end: f32,
) -> Result<Vec<Vec2>, NativeError> {
    if points.len() < 2 {
        return Ok(Vec::new());
    }
    let cap = points.len() * 2 + 4;
    let mut out = vec![Vec2::default(); cap];
    let mut count = 0usize;
    // SAFETY: valid input slice & mutable output slice with matching lengths.
    let status = unsafe {
        vm_trim_polyline(
            points.as_ptr(),
            points.len(),
            u32::from(closed),
            trim_start,
            trim_end,
            out.as_mut_ptr(),
            cap,
            &mut count,
        )
    };
    NativeError::from_status(status)?;
    out.truncate(count);
    Ok(out)
}

/// Deterministically triangulate any simple (convex or concave) 2D polygon into GPU triangle indices
/// via Layer 0 C++20 ear-clipping kernel.
pub fn triangulate_polygon(points: &[Vec2]) -> Result<Vec<u32>, NativeError> {
    if points.len() < 3 {
        return Ok(Vec::new());
    }
    let cap = (points.len() - 2) * 3;
    let mut indices = vec![0u32; cap];
    let mut count = 0usize;
    // SAFETY: valid input slice & pre-sized output index slice.
    let status = unsafe {
        vm_triangulate_polygon(
            points.as_ptr(),
            points.len(),
            indices.as_mut_ptr(),
            cap,
            &mut count,
        )
    };
    NativeError::from_status(status)?;
    indices.truncate(count);
    Ok(indices)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f32_to_f16_bits(val: f32) -> u16 {
        let bits = val.to_bits();
        let sign = ((bits >> 16) & 0x8000) as u16;
        let exp = ((bits >> 23) & 0xFF) as i32 - 127;
        let mant = bits & 0x007F_FFFF;
        if exp > 15 {
            return sign | 0x7C00;
        }
        if exp < -14 {
            return sign;
        }
        sign | (((exp + 15) as u16) << 10) | ((mant >> 13) as u16)
    }

    #[test]
    fn reports_valid_abi_and_caps() {
        let caps = cpu_caps();
        assert_eq!(caps.abi_version, ABI_VERSION);
    }

    #[test]
    fn avx2_and_scalar_tonemap_match_within_one_lsb() {
        let pixels = 257usize; // intentionally odd to test AVX2 tail loop
        let mut src = Vec::with_capacity(pixels * 4);
        for i in 0..pixels {
            let t = i as f32 / pixels as f32;
            src.push(f32_to_f16_bits(t * 4.5));
            src.push(f32_to_f16_bits((1.0 - t) * 2.0));
            src.push(f32_to_f16_bits((t * std::f32::consts::PI).sin().abs() * 6.0));
            src.push(f32_to_f16_bits(0.5 + 0.5 * t));
        }

        for mode in [
            ToneMapMode::LinearClamp,
            ToneMapMode::Reinhard,
            ToneMapMode::AcesFilmic,
            ToneMapMode::AgX,
        ] {
            let mut simd_out = vec![0u8; pixels * 4];
            let mut scalar_out = vec![0u8; pixels * 4];
            tonemap_rgba16f_to_rgba8(&src, &mut simd_out, 1.15, mode).unwrap();
            tonemap_rgba16f_to_rgba8_scalar(&src, &mut scalar_out, 1.15, mode).unwrap();
            let diff = diff_rgba8(&simd_out, &scalar_out).unwrap();
            assert!(
                diff.max_channel_diff <= 1,
                "mode={mode:?} max_diff={}",
                diff.max_channel_diff
            );
        }
    }

    #[test]
    fn avx2_and_scalar_nv12_are_bit_exact() {
        let width = 38u32; // exercises both 16-wide AVX2 main loop and 6-wide scalar tail
        let height = 14u32;
        let mut rgba = vec![0u8; (width * height * 4) as usize];
        for (i, b) in rgba.iter_mut().enumerate() {
            *b = ((i * 37 + 13) & 0xFF) as u8;
        }

        for full_range in [false, true] {
            let mut y_simd = vec![0u8; (width * height) as usize];
            let mut uv_simd = vec![0u8; (width * height / 2) as usize];
            let mut y_ref = vec![0u8; (width * height) as usize];
            let mut uv_ref = vec![0u8; (width * height / 2) as usize];

            rgba8_to_nv12_bt709(&rgba, width, height, width * 4, &mut y_simd, &mut uv_simd, full_range)
                .unwrap();
            rgba8_to_nv12_bt709_scalar(
                &rgba,
                width,
                height,
                width * 4,
                &mut y_ref,
                &mut uv_ref,
                full_range,
            )
            .unwrap();

            assert_eq!(y_simd, y_ref, "NV12 Y plane mismatch (full_range={full_range})");
            assert_eq!(uv_simd, uv_ref, "NV12 UV plane mismatch (full_range={full_range})");
        }
    }

    #[test]
    fn tessellates_cubic_bezier_smoothly() {
        let mut mesh = RibbonMeshBuffer::with_capacity(256, 768);
        let controls = [
            Vec2::new(10.0, 200.0),
            Vec2::new(150.0, 20.0),
            Vec2::new(350.0, 380.0),
            Vec2::new(500.0, 200.0),
        ];
        let style = StrokeStyle {
            width_px: 4.0,
            feather_px: 1.5,
            start_color: HdrColor::new(0.2, 2.5, 3.0, 1.0),
            end_color: HdrColor::new(3.0, 0.3, 0.6, 1.0),
            ..StrokeStyle::default()
        };
        mesh.push_cubic_bezier(&controls, &style).unwrap();
        assert!(mesh.vertices.len() >= 16);
        assert!(mesh.indices.len() >= 24);
        assert_eq!(mesh.indices.len() % 3, 0);
        assert!(mesh.indices.iter().all(|&i| (i as usize) < mesh.vertices.len()));
    }

    #[test]
    fn rejects_non_finite_polyline_points() {
        let mut mesh = RibbonMeshBuffer::with_capacity(16, 48);
        let bad = [Vec2::new(0.0, 0.0), Vec2::new(10.0, f32::NAN)];
        let res = mesh.push_polyline(&bad, &StrokeStyle::default());
        assert_eq!(res, Err(NativeError::Numeric));
        assert!(mesh.vertices.is_empty());
    }

    #[test]
    fn trims_polyline_by_exact_arc_length_and_triangulates_concave_star() {
        // 1. Exact arc-length trim of a 200px horizontal line to [0.25, 0.75] -> [50..150]
        let line = [Vec2::new(0.0, 10.0), Vec2::new(100.0, 10.0), Vec2::new(200.0, 10.0)];
        let trimmed = trim_polyline(&line, false, 0.25, 0.75).unwrap();
        assert!(trimmed.len() >= 2);
        assert!((trimmed.first().unwrap().x - 50.0).abs() < 1e-3);
        assert!((trimmed.last().unwrap().x - 150.0).abs() < 1e-3);

        // 2. Concave 4-point Swiss star (8 vertices -> exactly 6 triangles = 18 indices!)
        let mut star = Vec::with_capacity(8);
        for i in 0..8 {
            let a = (i as f32 / 8.0) * std::f32::consts::TAU;
            let r = if i % 2 == 0 { 100.0 } else { 28.0 };
            star.push(Vec2::new(a.cos() * r, a.sin() * r));
        }
        let tris = triangulate_polygon(&star).unwrap();
        assert_eq!(tris.len(), 18);
        assert!(tris.iter().all(|&idx| (idx as usize) < star.len()));

        // 3. High-coordinate 4K regression: 256-sample closed curve at x=3500 must trim cleanly to 1.0
        let high_coord: Vec<Vec2> = (0..256)
            .map(|i| {
                let a = (i as f32 / 256.0) * std::f32::consts::TAU;
                Vec2::new(
                    3500.0 + (3.0 * a).sin() * 220.0,
                    1800.0 + (2.0 * a).sin() * 180.0,
                )
            })
            .collect();
        let full_trim = trim_polyline(&high_coord, true, 0.0, 1.0).unwrap();
        assert!(full_trim.len() >= 250 && full_trim.len() <= 258);
    }
}
