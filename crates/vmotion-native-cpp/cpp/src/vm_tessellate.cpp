#include "vm_native.h"

#include <algorithm>
#include <array>
#include <cmath>
#include <cstdint>
#include <vector>

namespace {

constexpr float kEps = 1e-6f;
constexpr int kMaxSubdivDepth = 10;
constexpr size_t kMaxFlattenedStackPoints = 4096;

inline VmVec2 sub(VmVec2 a, VmVec2 b) noexcept { return {a.x - b.x, a.y - b.y}; }
inline VmVec2 add(VmVec2 a, VmVec2 b) noexcept { return {a.x + b.x, a.y + b.y}; }
inline VmVec2 scale(VmVec2 a, float s) noexcept { return {a.x * s, a.y * s}; }
inline float dot(VmVec2 a, VmVec2 b) noexcept { return a.x * b.x + a.y * b.y; }
inline float len(VmVec2 a) noexcept { return std::sqrt(a.x * a.x + a.y * a.y); }

inline VmHdrColor lerp_color(VmHdrColor a, VmHdrColor b, float t) noexcept {
    return {
        a.r + (b.r - a.r) * t,
        a.g + (b.g - a.g) * t,
        a.b + (b.b - a.b) * t,
        a.a + (b.a - a.a) * t,
    };
}

inline VmStatus emit_vertex(
    VmTessOutput* out,
    float x,
    float y,
    float u,
    float edge_dist,
    float half_px,
    float feather,
    VmHdrColor c,
    uint32_t& out_idx
) noexcept {
    if (out->vertex_count >= out->vertex_capacity) {
        return VM_ERR_BUFFER_TOO_SMALL;
    }
    out_idx = static_cast<uint32_t>(out->vertex_count);
    VmRibbonVertex& v = out->vertices[out->vertex_count++];
    v.x = x;
    v.y = y;
    v.u = u;
    v.edge_dist = edge_dist;
    v.half_px = half_px;
    v.feather = feather;
    v._pad0 = 0.0f;
    v._pad1 = 0.0f;
    v.r = c.r;
    v.g = c.g;
    v.b = c.b;
    v.a = c.a;
    return VM_OK;
}

inline VmStatus emit_tri(VmTessOutput* out, uint32_t a, uint32_t b, uint32_t c) noexcept {
    if (out->index_count + 3 > out->index_capacity) {
        return VM_ERR_BUFFER_TOO_SMALL;
    }
    out->indices[out->index_count++] = a;
    out->indices[out->index_count++] = b;
    out->indices[out->index_count++] = c;
    return VM_OK;
}

inline VmStatus emit_quad(VmTessOutput* out, uint32_t a, uint32_t b, uint32_t c, uint32_t d) noexcept {
    VmStatus st = emit_tri(out, a, b, c);
    if (st != VM_OK) return st;
    return emit_tri(out, a, c, d);
}

// Non-recursive Wang/adaptive flatness subdivision of a single cubic Bezier curve.
// Appends points (excluding p0, including p3) into `dst` up to `cap`.
inline size_t flatten_cubic_segment(
    VmVec2 p0,
    VmVec2 p1,
    VmVec2 p2,
    VmVec2 p3,
    float tol_sq,
    VmVec2* dst,
    size_t count,
    size_t cap
) noexcept {
    struct Frame {
        VmVec2 p0, p1, p2, p3;
        int depth;
    };
    std::array<Frame, 64> stack{};
    int sp = 0;
    stack[sp++] = {p0, p1, p2, p3, 0};

    while (sp > 0) {
        const Frame f = stack[--sp];
        // Cubic flatness criterion: max squared deviation of control points from chord
        const float ux = 3.0f * f.p1.x - 2.0f * f.p0.x - f.p3.x;
        const float uy = 3.0f * f.p1.y - 2.0f * f.p0.y - f.p3.y;
        const float vx = 3.0f * f.p2.x - 2.0f * f.p3.x - f.p0.x;
        const float vy = 3.0f * f.p2.y - 2.0f * f.p3.y - f.p0.y;
        const float err_sq = std::max(ux * ux, vx * vx) + std::max(uy * uy, vy * vy);

        if (err_sq <= 16.0f * tol_sq || f.depth >= kMaxSubdivDepth || sp + 2 >= static_cast<int>(stack.size())) {
            if (count < cap) {
                dst[count++] = f.p3;
            }
            continue;
        }

        // De Casteljau midpoint split
        const VmVec2 p01 = scale(add(f.p0, f.p1), 0.5f);
        const VmVec2 p12 = scale(add(f.p1, f.p2), 0.5f);
        const VmVec2 p23 = scale(add(f.p2, f.p3), 0.5f);
        const VmVec2 p012 = scale(add(p01, p12), 0.5f);
        const VmVec2 p123 = scale(add(p12, p23), 0.5f);
        const VmVec2 mid = scale(add(p012, p123), 0.5f);

        // Push right half first so left half pops first (preserves point order)
        stack[sp++] = {mid, p123, p23, f.p3, f.depth + 1};
        stack[sp++] = {f.p0, p01, p012, mid, f.depth + 1};
    }
    return count;
}

} // namespace

extern "C" {

VmStatus vm_tessellate_polyline(
    const VmVec2* points,
    size_t point_count,
    const VmStrokeStyle* style,
    VmTessOutput* out
) {
    if (!points || !style || !out) return VM_ERR_INVALID_ARGUMENT;
    if (!out->vertices || !out->indices) return VM_ERR_INVALID_ARGUMENT;
    if (point_count < 2) return VM_OK;
    if (!std::isfinite(style->width_px) || style->width_px <= 0.0f) return VM_ERR_NUMERIC;

    const float half_px = style->width_px * 0.5f;
    const float feather = std::max(style->feather_px, 0.75f);
    // Expand geometry by `half_px + feather` so fragment shader performs exact analytic AA
    // without hard geometric clipping!
    const float geom_half = half_px + feather;
    const float miter_limit = std::max(style->miter_limit, 1.0f);
    const bool closed = style->closed != 0 && point_count >= 3;

    // Precompute total arc length and reject non-finite input coordinates before touching HDR vertices.
    for (size_t i = 0; i < point_count; ++i) {
        if (!std::isfinite(points[i].x) || !std::isfinite(points[i].y)) {
            return VM_ERR_NUMERIC;
        }
    }
    float total_len = 0.0f;
    const size_t seg_total = closed ? point_count : (point_count - 1);
    for (size_t i = 0; i < seg_total; ++i) {
        const VmVec2 a = points[i];
        const VmVec2 b = points[(i + 1) % point_count];
        total_len += len(sub(b, a));
    }
    if (total_len <= kEps) return VM_OK;

    const size_t saved_v = out->vertex_count;
    const size_t saved_i = out->index_count;

    float accum_len = 0.0f;
    uint32_t prev_left = 0;
    uint32_t prev_right = 0;
    bool has_prev = false;

    const size_t vert_steps = closed ? (point_count + 1) : point_count;
    for (size_t step = 0; step < vert_steps; ++step) {
        const size_t idx = step % point_count;
        const VmVec2 curr = points[idx];

        // Find non-degenerate incoming/outgoing unit tangents
        VmVec2 t_in{0.0f, 0.0f};
        VmVec2 t_out{0.0f, 0.0f};
        bool has_in = false;
        bool has_out = false;

        if (step > 0 || closed) {
            const VmVec2 prev_pt = points[(idx + point_count - 1) % point_count];
            const VmVec2 d = sub(curr, prev_pt);
            const float l = len(d);
            if (l > kEps) {
                t_in = scale(d, 1.0f / l);
                has_in = true;
                if (step > 0) accum_len += l;
            }
        }
        if (step + 1 < vert_steps || closed) {
            const VmVec2 next_pt = points[(idx + 1) % point_count];
            const VmVec2 d = sub(next_pt, curr);
            const float l = len(d);
            if (l > kEps) {
                t_out = scale(d, 1.0f / l);
                has_out = true;
            }
        }

        if (!has_in && !has_out) continue;
        if (!has_in) t_in = t_out;
        if (!has_out) t_out = t_in;

        const float u = std::clamp(accum_len / total_len, 0.0f, 1.0f);
        const VmHdrColor col = lerp_color(style->start_color, style->end_color, u);

        // Normals point left of tangent: (-ty, tx)
        const VmVec2 n_in{-t_in.y, t_in.x};
        const VmVec2 n_out{-t_out.y, t_out.x};

        // Compute miter bisector normal
        VmVec2 bisector = add(n_in, n_out);
        const float b_len = len(bisector);
        VmVec2 offset_dir = n_out;
        float offset_scale = geom_half;

        const bool is_corner = has_in && has_out && ((step > 0 && step + 1 < vert_steps) || closed);
        if (is_corner && b_len > 1e-4f) {
            offset_dir = scale(bisector, 1.0f / b_len);
            const float cos_half = std::max(dot(offset_dir, n_out), 0.1f);
            const float miter = 1.0f / cos_half;
            if (style->join == VM_JOIN_MITER && miter <= miter_limit) {
                offset_scale = geom_half * miter;
            } else {
                // Clamp extreme spikes cleanly to bevel-safe radius
                offset_scale = geom_half * std::min(miter, miter_limit);
            }
        }

        const VmVec2 left_pt = add(curr, scale(offset_dir, offset_scale));
        const VmVec2 right_pt = sub(curr, scale(offset_dir, offset_scale));

        // Optional square/round end-cap extension on open endpoints
        VmVec2 cap_shift{0.0f, 0.0f};
        if (!closed && style->cap != VM_CAP_BUTT) {
            if (step == 0) cap_shift = scale(t_out, -geom_half);
            else if (step + 1 == vert_steps) cap_shift = scale(t_in, geom_half);
        }

        const float edge_ratio = geom_half / std::max(half_px, kEps);
        uint32_t v_left = 0;
        uint32_t v_right = 0;
        VmStatus st = emit_vertex(
            out,
            left_pt.x + cap_shift.x,
            left_pt.y + cap_shift.y,
            u,
            -edge_ratio,
            half_px,
            feather,
            col,
            v_left
        );
        if (st != VM_OK) {
            out->vertex_count = saved_v;
            out->index_count = saved_i;
            return st;
        }
        st = emit_vertex(
            out,
            right_pt.x + cap_shift.x,
            right_pt.y + cap_shift.y,
            u,
            edge_ratio,
            half_px,
            feather,
            col,
            v_right
        );
        if (st != VM_OK) {
            out->vertex_count = saved_v;
            out->index_count = saved_i;
            return st;
        }

        if (has_prev) {
            st = emit_quad(out, prev_left, prev_right, v_right, v_left);
            if (st != VM_OK) {
                out->vertex_count = saved_v;
                out->index_count = saved_i;
                return st;
            }
        }
        prev_left = v_left;
        prev_right = v_right;
        has_prev = true;
    }

    return VM_OK;
}

VmStatus vm_tessellate_cubic_bezier(
    const VmVec2* control_points,
    size_t segment_count,
    const VmStrokeStyle* style,
    VmTessOutput* out
) {
    if (!control_points || !style || !out) return VM_ERR_INVALID_ARGUMENT;
    if (segment_count == 0) return VM_OK;

    const float tol = std::max(style->tolerance_px, 0.15f);
    const float tol_sq = tol * tol;

    // Zero-heap-allocation stack buffer covers curves up to 4096 flattened samples (~300+ cubic segments).
    std::array<VmVec2, kMaxFlattenedStackPoints> flattened{};
    size_t count = 0;
    flattened[count++] = control_points[0];

    for (size_t s = 0; s < segment_count; ++s) {
        const size_t base = s * 3;
        count = flatten_cubic_segment(
            control_points[base + 0],
            control_points[base + 1],
            control_points[base + 2],
            control_points[base + 3],
            tol_sq,
            flattened.data(),
            count,
            flattened.size()
        );
    }

    return vm_tessellate_polyline(flattened.data(), count, style, out);
}

VmStatus vm_trim_polyline(
    const VmVec2* points,
    size_t point_count,
    uint32_t closed,
    float trim_start,
    float trim_end,
    VmVec2* out_points,
    size_t out_capacity,
    size_t* out_count
) {
    if (!points || !out_points || !out_count) return VM_ERR_INVALID_ARGUMENT;
    *out_count = 0;
    if (point_count < 2) return VM_OK;
    if (!std::isfinite(trim_start) || !std::isfinite(trim_end)) return VM_ERR_NUMERIC;

    for (size_t i = 0; i < point_count; ++i) {
        if (!std::isfinite(points[i].x) || !std::isfinite(points[i].y)) {
            return VM_ERR_NUMERIC;
        }
    }

    const float s0 = std::clamp(trim_start, 0.0f, 1.0f);
    const float s1 = std::clamp(trim_end, 0.0f, 1.0f);
    if (s1 <= s0 + 1e-6f) return VM_OK;

    const size_t seg_count = closed ? point_count : (point_count - 1);
    float total_len = 0.0f;
    for (size_t i = 0; i < seg_count; ++i) {
        const VmVec2 a = points[i];
        const VmVec2 b = points[(i + 1) % point_count];
        total_len += std::hypot(b.x - a.x, b.y - a.y);
    }
    if (total_len <= 1e-6f) return VM_OK;

    const float target_a = s0 * total_len;
    const float target_b = s1 * total_len;

    size_t written = 0;
    auto push_pt = [&](VmVec2 p) -> VmStatus {
        if (written > 0) {
            const float dx = p.x - out_points[written - 1].x;
            const float dy = p.y - out_points[written - 1].y;
            if (dx * dx + dy * dy < 1e-4f) return VM_OK;
        }
        if (written >= out_capacity) return VM_ERR_BUFFER_TOO_SMALL;
        out_points[written++] = p;
        return VM_OK;
    };

    float acc = 0.0f;
    for (size_t i = 0; i < seg_count; ++i) {
        const VmVec2 a = points[i];
        const VmVec2 b = points[(i + 1) % point_count];
        const float seg_len = std::hypot(b.x - a.x, b.y - a.y);
        const float next_acc = acc + seg_len;

        if (seg_len > 1e-6f && next_acc >= target_a && acc <= target_b) {
            const float lo = std::max(acc, target_a);
            const float hi = std::min(next_acc, target_b);
            if (written == 0) {
                const VmVec2 start_pt = (lo <= acc)
                    ? a
                    : VmVec2{ a.x + (b.x - a.x) * ((lo - acc) / seg_len),
                              a.y + (b.y - a.y) * ((lo - acc) / seg_len) };
                VmStatus st = push_pt(start_pt);
                if (st != VM_OK) return st;
            }
            const VmVec2 end_pt = (hi >= next_acc)
                ? b
                : VmVec2{ a.x + (b.x - a.x) * ((hi - acc) / seg_len),
                          a.y + (b.y - a.y) * ((hi - acc) / seg_len) };
            VmStatus st = push_pt(end_pt);
            if (st != VM_OK) return st;
        }
        acc = next_acc;
        if (acc >= target_b) break;
    }

    *out_count = written;
    return VM_OK;
}

static inline float cross2d(VmVec2 a, VmVec2 b, VmVec2 c) {
    return (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
}

static inline bool point_in_tri_2d(VmVec2 p, VmVec2 a, VmVec2 b, VmVec2 c, float sign) {
    const float c1 = cross2d(a, b, p) * sign;
    const float c2 = cross2d(b, c, p) * sign;
    const float c3 = cross2d(c, a, p) * sign;
    return (c1 >= -1e-5f) && (c2 >= -1e-5f) && (c3 >= -1e-5f);
}

VmStatus vm_triangulate_polygon(
    const VmVec2* points,
    size_t point_count,
    uint32_t* out_indices,
    size_t out_capacity,
    size_t* out_count
) {
    if (!points || !out_indices || !out_count) return VM_ERR_INVALID_ARGUMENT;
    *out_count = 0;
    if (point_count < 3) return VM_OK;

    for (size_t i = 0; i < point_count; ++i) {
        if (!std::isfinite(points[i].x) || !std::isfinite(points[i].y)) {
            return VM_ERR_NUMERIC;
        }
    }

    // Deduplicate closing vertex if equal to start
    size_t n = point_count;
    while (n > 2) {
        const float dx = points[n - 1].x - points[0].x;
        const float dy = points[n - 1].y - points[0].y;
        if (dx * dx + dy * dy < 1e-8f) {
            --n;
        } else {
            break;
        }
    }
    if (n < 3) return VM_OK;
    if (out_capacity < (n - 2) * 3) return VM_ERR_BUFFER_TOO_SMALL;

    // Signed area determines polygon winding (+1 for CCW in Y-up or CW in Y-down)
    double area2 = 0.0;
    for (size_t i = 0; i < n; ++i) {
        const VmVec2 a = points[i];
        const VmVec2 b = points[(i + 1) % n];
        area2 += static_cast<double>(a.x) * static_cast<double>(b.y)
               - static_cast<double>(b.x) * static_cast<double>(a.y);
    }
    const float orient = (area2 >= 0.0) ? 1.0f : -1.0f;

    // Zero-alloc stack ring for typical vector paths (<= 1024 verts), heap fallback for huge silhouettes
    std::array<uint32_t, 1024> stack_ring{};
    std::vector<uint32_t> heap_ring;
    uint32_t* ring = nullptr;
    if (n <= stack_ring.size()) {
        ring = stack_ring.data();
    } else {
        heap_ring.resize(n);
        ring = heap_ring.data();
    }
    for (size_t i = 0; i < n; ++i) {
        ring[i] = static_cast<uint32_t>(i);
    }

    size_t rem = n;
    size_t written = 0;
    size_t guard = rem * rem + 16;

    while (rem > 3 && guard-- > 0) {
        bool ear_found = false;
        for (size_t i = 0; i < rem; ++i) {
            const uint32_t ia = ring[(i + rem - 1) % rem];
            const uint32_t ib = ring[i];
            const uint32_t ic = ring[(i + 1) % rem];
            const VmVec2 a = points[ia];
            const VmVec2 b = points[ib];
            const VmVec2 c = points[ic];

            // Vertex ib must be strictly convex with respect to polygon winding
            if (cross2d(a, b, c) * orient <= 1e-6f) continue;

            bool contains = false;
            for (size_t j = 0; j < rem; ++j) {
                const uint32_t ij = ring[j];
                if (ij == ia || ij == ib || ij == ic) continue;
                if (point_in_tri_2d(points[ij], a, b, c, orient)) {
                    contains = true;
                    break;
                }
            }
            if (contains) continue;

            if (written + 3 > out_capacity) return VM_ERR_BUFFER_TOO_SMALL;
            out_indices[written++] = ia;
            out_indices[written++] = ib;
            out_indices[written++] = ic;

            // Remove ib from active ring
            for (size_t k = i; k + 1 < rem; ++k) {
                ring[k] = ring[k + 1];
            }
            --rem;
            ear_found = true;
            break;
        }

        if (!ear_found) {
            // Degenerate/collinear fallback: clip minimal ear to guarantee termination without infinite loop
            if (written + 3 > out_capacity) return VM_ERR_BUFFER_TOO_SMALL;
            out_indices[written++] = ring[0];
            out_indices[written++] = ring[1];
            out_indices[written++] = ring[2];
            for (size_t k = 1; k + 1 < rem; ++k) {
                ring[k] = ring[k + 1];
            }
            --rem;
        }
    }

    if (rem == 3) {
        if (written + 3 > out_capacity) return VM_ERR_BUFFER_TOO_SMALL;
        out_indices[written++] = ring[0];
        out_indices[written++] = ring[1];
        out_indices[written++] = ring[2];
    }

    *out_count = written;
    return VM_OK;
}

} // extern "C"
