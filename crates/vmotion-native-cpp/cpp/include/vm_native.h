#ifndef VMOTION_NATIVE_H
#define VMOTION_NATIVE_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/** Versioned C ABI contract for Layer 0 C++20 kernels. */
#define VM_NATIVE_ABI_VERSION 1u

typedef enum VmStatus {
    VM_OK = 0,
    VM_ERR_INVALID_ARGUMENT = 1,
    VM_ERR_BUFFER_TOO_SMALL = 2,
    VM_ERR_DIMENSION_LIMIT = 3,
    VM_ERR_NUMERIC = 4,
} VmStatus;

typedef enum VmToneMap {
    VM_TONEMAP_LINEAR_CLAMP = 0,
    VM_TONEMAP_REINHARD = 1,
    VM_TONEMAP_ACES_FILMIC = 2,
    VM_TONEMAP_AGX = 3,
} VmToneMap;

typedef enum VmLineCap {
    VM_CAP_BUTT = 0,
    VM_CAP_ROUND = 1,
    VM_CAP_SQUARE = 2,
} VmLineCap;

typedef enum VmLineJoin {
    VM_JOIN_BEVEL = 0,
    VM_JOIN_MITER = 1,
    VM_JOIN_ROUND = 2,
} VmLineJoin;

/** Runtime hardware capability bitmask reported by Layer 0. */
typedef struct VmCpuCaps {
    uint32_t abi_version;
    uint32_t has_avx2;
    uint32_t has_f16c;
    uint32_t has_fma;
} VmCpuCaps;

/**
 * Analytic anti-aliased 2D GPU vertex emitted by the C++20 Bezier/ribbon tessellator.
 * Layout matches Rust `RibbonVertex` (`#[repr(C)]`, 48 bytes, 16-byte aligned).
 */
typedef struct VmRibbonVertex {
    float x;
    float y;
    float u;         /* Normalized arc-length progress [0, 1] along stroke */
    float edge_dist; /* Signed distance across half-width [-1, +1] for analytic AA */
    float half_px;   /* Half stroke width in pixels for exact AA feathering */
    float feather;   /* Extra soft glow / feather radius in pixels */
    float _pad0;
    float _pad1;
    float r;         /* Linear HDR red (may exceed 1.0 for bloom) */
    float g;         /* Linear HDR green */
    float b;         /* Linear HDR blue */
    float a;         /* Linear alpha [0, 1] */
} VmRibbonVertex;

typedef struct VmVec2 {
    float x;
    float y;
} VmVec2;

typedef struct VmHdrColor {
    float r;
    float g;
    float b;
    float a;
} VmHdrColor;

typedef struct VmStrokeStyle {
    float width_px;
    float feather_px;
    float miter_limit;
    float tolerance_px;
    VmHdrColor start_color;
    VmHdrColor end_color;
    uint32_t cap;
    uint32_t join;
    uint32_t closed;
    uint32_t _pad;
} VmStrokeStyle;

typedef struct VmTessOutput {
    VmRibbonVertex* vertices;
    size_t vertex_capacity;
    size_t vertex_count;
    uint32_t* indices;
    size_t index_capacity;
    size_t index_count;
} VmTessOutput;

typedef struct VmDiffStats {
    uint32_t max_channel_diff;
    uint64_t differing_pixels;
    double mean_abs_diff;
} VmDiffStats;

/** Query Layer 0 ABI version and active SIMD capabilities. */
VmCpuCaps vm_native_cpu_caps(void);

/**
 * Convert linear RGBA16F (IEEE-754 binary16, 4x uint16 per pixel) to sRGB RGBA8
 * with selectable HDR tone mapping and exposure multiplier.
 * Setting `force_scalar != 0` runs the exact scalar reference implementation.
 */
VmStatus vm_tonemap_rgba16f_to_rgba8(
    const uint16_t* src_rgba16f,
    uint8_t* dst_rgba8,
    size_t pixel_count,
    float exposure,
    uint32_t tonemap_mode,
    uint32_t force_scalar
);

/**
 * Convert sRGB RGBA8 (width x height, even dimensions) to BT.709 NV12
 * (Y plane: width*height, interleaved UV plane: width*height/2) for hardware NVENC/QSV/AMF.
 * Setting `force_scalar != 0` runs the exact scalar reference implementation.
 */
VmStatus vm_rgba8_to_nv12_bt709(
    const uint8_t* src_rgba8,
    uint32_t width,
    uint32_t height,
    uint32_t src_stride_bytes,
    uint8_t* dst_y,
    uint8_t* dst_uv,
    uint32_t full_range,
    uint32_t force_scalar
);

/**
 * Compute exact per-channel maximum absolute difference and differing pixel count
 * between two RGBA8 buffers for deterministic regression verification.
 */
VmStatus vm_diff_rgba8(
    const uint8_t* a,
    const uint8_t* b,
    size_t pixel_count,
    VmDiffStats* out_stats
);

/**
 * Tessellate a 2D polyline into analytic-AA GPU ribbon triangles.
 * Appends to `out->vertex_count` / `out->index_count` without heap allocation.
 */
VmStatus vm_tessellate_polyline(
    const VmVec2* points,
    size_t point_count,
    const VmStrokeStyle* style,
    VmTessOutput* out
);

/**
 * Adaptively flatten a sequence of cubic Bezier curves into a smooth polyline and
 * tessellate into analytic-AA GPU ribbon triangles.
 * `control_points` contains `1 + 3 * segment_count` points: [p0, c1, c2, p1, c3, c4, p2, ...].
 */
VmStatus vm_tessellate_cubic_bezier(
    const VmVec2* control_points,
    size_t segment_count,
    const VmStrokeStyle* style,
    VmTessOutput* out
);

/**
 * Arc-length parameterized polyline trim (`trim_start`..`trim_end` in `[0, 1]`),
 * interpolating exact start/end cut points for smooth After Effects Trim Paths animation.
 */
VmStatus vm_trim_polyline(
    const VmVec2* points,
    size_t point_count,
    uint32_t closed,
    float trim_start,
    float trim_end,
    VmVec2* out_points,
    size_t out_capacity,
    size_t* out_count
);

/**
 * Deterministic ear-clipping triangulator for arbitrary simple (convex or concave) 2D polygons.
 * Emits `3 * (point_count - 2)` vertex indices referencing `points` into `out_indices`.
 */
VmStatus vm_triangulate_polygon(
    const VmVec2* points,
    size_t point_count,
    uint32_t* out_indices,
    size_t out_capacity,
    size_t* out_count
);

#ifdef __cplusplus
}
#endif

#endif /* VMOTION_NATIVE_H */
