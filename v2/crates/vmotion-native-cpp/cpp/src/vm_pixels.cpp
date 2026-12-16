#include "vm_native.h"

#include <algorithm>
#include <cmath>
#include <cstdint>
#include <cstring>

#if defined(_MSC_VER)
#include <intrin.h>
#endif

#if defined(VM_ENABLE_AVX2) && (defined(__AVX2__) || defined(_MSC_VER))
#include <immintrin.h>
#define VM_HAS_AVX2_INTRINSICS 1
#else
#define VM_HAS_AVX2_INTRINSICS 0
#endif

namespace {

constexpr uint32_t kMaxDimension = 16384;

inline bool detect_avx2_runtime(bool& has_f16c, bool& has_fma) noexcept {
    has_f16c = false;
    has_fma = false;
#if defined(_MSC_VER) && (defined(_M_X64) || defined(_M_IX86))
    int info[4] = {0, 0, 0, 0};
    __cpuid(info, 0);
    if (info[0] < 7) return false;
    __cpuid(info, 1);
    const bool osxsave = (info[2] & (1 << 27)) != 0;
    const bool avx = (info[2] & (1 << 28)) != 0;
    has_f16c = (info[2] & (1 << 29)) != 0;
    has_fma = (info[2] & (1 << 12)) != 0;
    if (!osxsave || !avx) return false;
    const unsigned long long xcr0 = _xgetbv(0);
    if ((xcr0 & 0x6ull) != 0x6ull) return false;
    __cpuidex(info, 7, 0);
    return (info[1] & (1 << 5)) != 0;
#elif defined(__GNUC__) && (defined(__x86_64__) || defined(__i386__))
    __builtin_cpu_init();
    has_f16c = __builtin_cpu_supports("f16c");
    has_fma = __builtin_cpu_supports("fma");
    return __builtin_cpu_supports("avx2");
#else
    return false;
#endif
}

inline float half_to_float_scalar(uint16_t h) noexcept {
    const uint32_t sign = static_cast<uint32_t>(h & 0x8000u) << 16;
    const uint32_t exp = (h >> 10) & 0x1Fu;
    const uint32_t mant = h & 0x03FFu;
    uint32_t bits = 0;

    if (exp == 0) {
        if (mant == 0) {
            bits = sign;
        } else {
            // Subnormal half-float -> normalized float32
            uint32_t m = mant;
            int32_t e = -14;
            while ((m & 0x0400u) == 0) {
                m <<= 1;
                --e;
            }
            m &= 0x03FFu;
            bits = sign | (static_cast<uint32_t>(e + 127) << 23) | (m << 13);
        }
    } else if (exp == 31) {
        // Inf / NaN -> clamp cleanly downstream
        bits = sign | 0x7F800000u | (mant << 13);
    } else {
        bits = sign | ((exp + 112u) << 23) | (mant << 13);
    }

    float out = 0.0f;
    std::memcpy(&out, &bits, sizeof(out));
    return out;
}

inline float clamp01(float v) noexcept {
    if (!(v > 0.0f)) return 0.0f; // handles NaN and <= 0
    return v > 1.0f ? 1.0f : v;
}

inline float linear_to_srgb_scalar(float x) noexcept {
    x = clamp01(x);
    if (x <= 0.0031308f) {
        return x * 12.92f;
    }
    return 1.055f * std::pow(x, 1.0f / 2.4f) - 0.055f;
}

inline void tonemap_rgb_scalar(float& r, float& g, float& b, uint32_t mode) noexcept {
    r = (r > 0.0f && std::isfinite(r)) ? r : 0.0f;
    g = (g > 0.0f && std::isfinite(g)) ? g : 0.0f;
    b = (b > 0.0f && std::isfinite(b)) ? b : 0.0f;

    switch (mode) {
        case VM_TONEMAP_LINEAR_CLAMP:
            r = clamp01(r);
            g = clamp01(g);
            b = clamp01(b);
            break;
        case VM_TONEMAP_REINHARD:
            r = r / (1.0f + r);
            g = g / (1.0f + g);
            b = b / (1.0f + b);
            break;
        case VM_TONEMAP_ACES_FILMIC: {
            constexpr float a = 2.51f;
            constexpr float b_c = 0.03f;
            constexpr float c = 2.43f;
            constexpr float d = 0.59f;
            constexpr float e = 0.14f;
            r = clamp01((r * (a * r + b_c)) / (r * (c * r + d) + e));
            g = clamp01((g * (a * g + b_c)) / (g * (c * g + d) + e));
            b = clamp01((b * (a * b + b_c)) / (b * (c * b + d) + e));
            break;
        }
        case VM_TONEMAP_AGX: {
            // Compact AgX inset + sigmoid approximation with clean highlight desaturation.
            const float ir = 0.84247906f * r + 0.07843360f * g + 0.07922375f * b;
            const float ig = 0.04232824f * r + 0.87846864f * g + 0.07916613f * b;
            const float ib = 0.04237565f * r + 0.07843360f * g + 0.87914297f * b;
            auto curve = [](float v) noexcept -> float {
                v = std::max(v, 1e-6f);
                const float lv = std::clamp((std::log2(v) + 12.47393f) / 16.5f, 0.0f, 1.0f);
                const float x2 = lv * lv;
                const float x4 = x2 * x2;
                return clamp01(
                    15.5f * x4 * x2 - 40.14f * x4 * lv + 31.96f * x4
                    - 6.868f * x2 * lv + 0.4298f * x2 + 0.1191f * lv - 0.00232f
                );
            };
            const float cr = curve(ir);
            const float cg = curve(ig);
            const float cb = curve(ib);
            // AgX outset matrix
            r = clamp01(1.19687900f * cr - 0.09802088f * cg - 0.09902974f * cb);
            g = clamp01(-0.05289685f * cr + 1.15190313f * cg - 0.09896118f * cb);
            b = clamp01(-0.05297163f * cr - 0.09804345f * cg + 1.15107367f * cb);
            break;
        }
        default:
            r = clamp01(r);
            g = clamp01(g);
            b = clamp01(b);
            break;
    }
}

inline uint8_t float01_to_u8(float x) noexcept {
    const float scaled = clamp01(x) * 255.0f + 0.5f;
    return static_cast<uint8_t>(scaled >= 255.0f ? 255 : (scaled <= 0.0f ? 0 : static_cast<int>(scaled)));
}

#if VM_HAS_AVX2_INTRINSICS
// Fast accurate linear->sRGB LUT for AVX2 path (4096 entries -> <= 0.15 LSB max error vs pow).
struct SrgbLut {
    uint8_t table[4097];
    SrgbLut() noexcept {
        for (int i = 0; i <= 4096; ++i) {
            const float x = static_cast<float>(i) / 4096.0f;
            table[i] = float01_to_u8(linear_to_srgb_scalar(x));
        }
    }
};

inline const SrgbLut& srgb_lut() noexcept {
    static const SrgbLut kLut;
    return kLut;
}

inline void tonemap_rgba16f_avx2(
    const uint16_t* src,
    uint8_t* dst,
    size_t pixel_count,
    float exposure,
    uint32_t mode
) noexcept {
    const __m256 v_exp = _mm256_set1_ps(exposure);
    const __m256 v_zero = _mm256_setzero_ps();
    const __m256 v_one = _mm256_set1_ps(1.0f);
    const __m256 v_lut_scale = _mm256_set1_ps(4096.0f);
    const __m256 v_half = _mm256_set1_ps(0.5f);
    const __m256 v_255 = _mm256_set1_ps(255.0f);
    const uint8_t* lut = srgb_lut().table;

    // For AgX we fall back to exact scalar per pixel (matrix + log2), while Linear/Reinhard/ACES run 2 pixels (8 halfs) at a time in AVX2.
    if (mode == VM_TONEMAP_AGX) {
        for (size_t i = 0; i < pixel_count; ++i) {
            const uint16_t* p = src + i * 4;
            float r = half_to_float_scalar(p[0]) * exposure;
            float g = half_to_float_scalar(p[1]) * exposure;
            float b = half_to_float_scalar(p[2]) * exposure;
            const float a = half_to_float_scalar(p[3]);
            tonemap_rgb_scalar(r, g, b, mode);
            dst[i * 4 + 0] = float01_to_u8(linear_to_srgb_scalar(r));
            dst[i * 4 + 1] = float01_to_u8(linear_to_srgb_scalar(g));
            dst[i * 4 + 2] = float01_to_u8(linear_to_srgb_scalar(b));
            dst[i * 4 + 3] = float01_to_u8(a);
        }
        return;
    }

    const __m256 v_a = _mm256_set1_ps(2.51f);
    const __m256 v_b = _mm256_set1_ps(0.03f);
    const __m256 v_c = _mm256_set1_ps(2.43f);
    const __m256 v_d = _mm256_set1_ps(0.59f);
    const __m256 v_e = _mm256_set1_ps(0.14f);

    size_t i = 0;
    alignas(32) int32_t idx_buf[8];
    alignas(32) int32_t alpha_buf[8];

    for (; i + 2 <= pixel_count; i += 2) {
        // Load 2 RGBA16F pixels = 8 uint16_t = 128 bits -> convert via F16C to 8 float32
        const __m128i h8 = _mm_loadu_si128(reinterpret_cast<const __m128i*>(src + i * 4));
        __m256 f8 = _mm256_cvtph_ps(h8);

        // Save raw alpha lanes (indices 3 and 7) before exposure/tonemapping
        __m256 alpha_clamped = _mm256_min_ps(_mm256_max_ps(f8, v_zero), v_one);
        __m256i alpha_u8 = _mm256_cvttps_epi32(_mm256_add_ps(_mm256_mul_ps(alpha_clamped, v_255), v_half));
        _mm256_store_si256(reinterpret_cast<__m256i*>(alpha_buf), alpha_u8);

        // Sanitize NaN/negative + apply exposure
        __m256 finite_mask = _mm256_cmp_ps(f8, f8, _CMP_EQ_OQ);
        f8 = _mm256_and_ps(f8, finite_mask);
        f8 = _mm256_max_ps(_mm256_mul_ps(f8, v_exp), v_zero);

        if (mode == VM_TONEMAP_REINHARD) {
            f8 = _mm256_div_ps(f8, _mm256_add_ps(v_one, f8));
        } else if (mode == VM_TONEMAP_ACES_FILMIC) {
            const __m256 num = _mm256_mul_ps(f8, _mm256_add_ps(_mm256_mul_ps(v_a, f8), v_b));
            const __m256 den = _mm256_add_ps(_mm256_mul_ps(f8, _mm256_add_ps(_mm256_mul_ps(v_c, f8), v_d)), v_e);
            f8 = _mm256_div_ps(num, den);
        }
        f8 = _mm256_min_ps(_mm256_max_ps(f8, v_zero), v_one);

        const __m256i lut_idx = _mm256_cvttps_epi32(_mm256_add_ps(_mm256_mul_ps(f8, v_lut_scale), v_half));
        _mm256_store_si256(reinterpret_cast<__m256i*>(idx_buf), lut_idx);

        uint8_t* out = dst + i * 4;
        out[0] = lut[idx_buf[0]];
        out[1] = lut[idx_buf[1]];
        out[2] = lut[idx_buf[2]];
        out[3] = static_cast<uint8_t>(alpha_buf[3]);
        out[4] = lut[idx_buf[4]];
        out[5] = lut[idx_buf[5]];
        out[6] = lut[idx_buf[6]];
        out[7] = static_cast<uint8_t>(alpha_buf[7]);
    }

    for (; i < pixel_count; ++i) {
        const uint16_t* p = src + i * 4;
        float r = half_to_float_scalar(p[0]) * exposure;
        float g = half_to_float_scalar(p[1]) * exposure;
        float b = half_to_float_scalar(p[2]) * exposure;
        const float a = half_to_float_scalar(p[3]);
        tonemap_rgb_scalar(r, g, b, mode);
        dst[i * 4 + 0] = float01_to_u8(linear_to_srgb_scalar(r));
        dst[i * 4 + 1] = float01_to_u8(linear_to_srgb_scalar(g));
        dst[i * 4 + 2] = float01_to_u8(linear_to_srgb_scalar(b));
        dst[i * 4 + 3] = float01_to_u8(a);
    }
}
#endif

inline uint8_t clamp_u8_int(int32_t v) noexcept {
    return static_cast<uint8_t>(v < 0 ? 0 : (v > 255 ? 255 : v));
}

// Fixed-point BT.709 coefficients (8-bit fractional precision, scaled by 256).
// Limited range (TV, standard for H.264/HEVC/AV1 NVENC): Y in [16, 235], UV in [16, 240]
//   Y = (( 47*R + 157*G +  16*B + 128) >> 8) + 16
//   U = ((-26*R -  87*G + 112*B + 128) >> 8) + 128
//   V = ((112*R - 102*G -  10*B + 128) >> 8) + 128
// Full range (PC):
//   Y = (( 54*R + 183*G +  18*B + 128) >> 8)
//   U = ((-29*R -  99*G + 128*B + 128) >> 8) + 128
//   V = ((128*R - 116*G -  12*B + 128) >> 8) + 128
inline void rgba8_to_nv12_scalar(
    const uint8_t* src,
    uint32_t width,
    uint32_t height,
    uint32_t stride,
    uint8_t* dst_y,
    uint8_t* dst_uv,
    bool full_range
) noexcept {
    const int32_t yr = full_range ? 54 : 47;
    const int32_t yg = full_range ? 183 : 157;
    const int32_t yb = full_range ? 18 : 16;
    const int32_t y_off = full_range ? 0 : 16;

    const int32_t ur = full_range ? -29 : -26;
    const int32_t ug = full_range ? -99 : -87;
    const int32_t ub = full_range ? 128 : 112;

    const int32_t vr = full_range ? 128 : 112;
    const int32_t vg = full_range ? -116 : -102;
    const int32_t vb = full_range ? -12 : -10;

    for (uint32_t y = 0; y < height; y += 2) {
        const uint8_t* row0 = src + static_cast<size_t>(y) * stride;
        const uint8_t* row1 = src + static_cast<size_t>(y + 1) * stride;
        uint8_t* y0_out = dst_y + static_cast<size_t>(y) * width;
        uint8_t* y1_out = dst_y + static_cast<size_t>(y + 1) * width;
        uint8_t* uv_out = dst_uv + static_cast<size_t>(y / 2) * width;

        for (uint32_t x = 0; x < width; x += 2) {
            const uint8_t* p00 = row0 + static_cast<size_t>(x) * 4;
            const uint8_t* p01 = p00 + 4;
            const uint8_t* p10 = row1 + static_cast<size_t>(x) * 4;
            const uint8_t* p11 = p10 + 4;

            y0_out[x + 0] = clamp_u8_int(((yr * p00[0] + yg * p00[1] + yb * p00[2] + 128) >> 8) + y_off);
            y0_out[x + 1] = clamp_u8_int(((yr * p01[0] + yg * p01[1] + yb * p01[2] + 128) >> 8) + y_off);
            y1_out[x + 0] = clamp_u8_int(((yr * p10[0] + yg * p10[1] + yb * p10[2] + 128) >> 8) + y_off);
            y1_out[x + 1] = clamp_u8_int(((yr * p11[0] + yg * p11[1] + yb * p11[2] + 128) >> 8) + y_off);

            // 2x2 box-averaged RGB for clean 4:2:0 chroma subsampling
            const int32_t r = (p00[0] + p01[0] + p10[0] + p11[0] + 2) >> 2;
            const int32_t g = (p00[1] + p01[1] + p10[1] + p11[1] + 2) >> 2;
            const int32_t b = (p00[2] + p01[2] + p10[2] + p11[2] + 2) >> 2;

            uv_out[x + 0] = clamp_u8_int(((ur * r + ug * g + ub * b + 128) >> 8) + 128);
            uv_out[x + 1] = clamp_u8_int(((vr * r + vg * g + vb * b + 128) >> 8) + 128);
        }
    }
}

#if VM_HAS_AVX2_INTRINSICS
inline void rgba8_to_nv12_avx2(
    const uint8_t* src,
    uint32_t width,
    uint32_t height,
    uint32_t stride,
    uint8_t* dst_y,
    uint8_t* dst_uv,
    bool full_range
) noexcept {
    const int16_t yr = full_range ? 54 : 47;
    const int16_t yg = full_range ? 183 : 157;
    const int16_t yb = full_range ? 18 : 16;
    const int16_t y_off = full_range ? 0 : 16;

    const int16_t ur = full_range ? -29 : -26;
    const int16_t ug = full_range ? -99 : -87;
    const int16_t ub = full_range ? 128 : 112;

    const int16_t vr = full_range ? 128 : 112;
    const int16_t vg = full_range ? -116 : -102;
    const int16_t vb = full_range ? -12 : -10;

    const __m256i v_yr = _mm256_set1_epi16(yr);
    const __m256i v_yg = _mm256_set1_epi16(yg);
    const __m256i v_yb = _mm256_set1_epi16(yb);
    const __m256i v_yoff = _mm256_set1_epi16(y_off);
    const __m256i v_128 = _mm256_set1_epi16(128);
    const __m256i v_mask_ff = _mm256_set1_epi32(0xFF);

    const __m256i v_ur = _mm256_set1_epi16(ur);
    const __m256i v_ug = _mm256_set1_epi16(ug);
    const __m256i v_ub = _mm256_set1_epi16(ub);
    const __m256i v_vr = _mm256_set1_epi16(vr);
    const __m256i v_vg = _mm256_set1_epi16(vg);
    const __m256i v_vb = _mm256_set1_epi16(vb);

    auto load_rgb16 = [&](const uint8_t* ptr, __m256i& r16, __m256i& g16, __m256i& b16) noexcept {
        // Load 16 RGBA pixels = 64 bytes -> split into 2 x 8 pixels (32 bytes each)
        const __m256i px0 = _mm256_loadu_si256(reinterpret_cast<const __m256i*>(ptr));
        const __m256i px1 = _mm256_loadu_si256(reinterpret_cast<const __m256i*>(ptr + 32));

        const __m256i r0 = _mm256_and_si256(px0, v_mask_ff);
        const __m256i r1 = _mm256_and_si256(px1, v_mask_ff);
        const __m256i g0 = _mm256_and_si256(_mm256_srli_epi32(px0, 8), v_mask_ff);
        const __m256i g1 = _mm256_and_si256(_mm256_srli_epi32(px1, 8), v_mask_ff);
        const __m256i b0 = _mm256_and_si256(_mm256_srli_epi32(px0, 16), v_mask_ff);
        const __m256i b1 = _mm256_and_si256(_mm256_srli_epi32(px1, 16), v_mask_ff);

        // Pack 32-bit lanes to 16-bit and fix cross-lane order so lanes 0..15 match pixels 0..15
        r16 = _mm256_permute4x64_epi64(_mm256_packus_epi32(r0, r1), _MM_SHUFFLE(3, 1, 2, 0));
        g16 = _mm256_permute4x64_epi64(_mm256_packus_epi32(g0, g1), _MM_SHUFFLE(3, 1, 2, 0));
        b16 = _mm256_permute4x64_epi64(_mm256_packus_epi32(b0, b1), _MM_SHUFFLE(3, 1, 2, 0));
    };

    auto compute_y16 = [&](__m256i r16, __m256i g16, __m256i b16) noexcept -> __m128i {
        // Max unsigned sum is (54+183+18)*255 + 128 = 65153 <= 65535 (fits cleanly in uint16_t).
        // Must use logical unsigned right shift `srli_epi16`, NOT arithmetic `srai_epi16`!
        __m256i sum = _mm256_add_epi16(
            _mm256_add_epi16(_mm256_mullo_epi16(r16, v_yr), _mm256_mullo_epi16(g16, v_yg)),
            _mm256_add_epi16(_mm256_mullo_epi16(b16, v_yb), v_128)
        );
        sum = _mm256_add_epi16(_mm256_srli_epi16(sum, 8), v_yoff);
        const __m128i lo = _mm256_castsi256_si128(sum);
        const __m128i hi = _mm256_extracti128_si256(sum, 1);
        return _mm_packus_epi16(lo, hi);
    };

    const __m256i v_ur32 = _mm256_set1_epi32(ur);
    const __m256i v_ug32 = _mm256_set1_epi32(ug);
    const __m256i v_ub32 = _mm256_set1_epi32(ub);
    const __m256i v_vr32 = _mm256_set1_epi32(vr);
    const __m256i v_vg32 = _mm256_set1_epi32(vg);
    const __m256i v_vb32 = _mm256_set1_epi32(vb);
    const __m256i v_128_32 = _mm256_set1_epi32(128);
    const __m256i v_two32 = _mm256_set1_epi32(2);
    const __m256i v_ones16 = _mm256_set1_epi16(1);
    (void)v_ur; (void)v_ug; (void)v_ub; (void)v_vr; (void)v_vg; (void)v_vb;

    for (uint32_t y = 0; y < height; y += 2) {
        const uint8_t* row0 = src + static_cast<size_t>(y) * stride;
        const uint8_t* row1 = src + static_cast<size_t>(y + 1) * stride;
        uint8_t* y0_out = dst_y + static_cast<size_t>(y) * width;
        uint8_t* y1_out = dst_y + static_cast<size_t>(y + 1) * width;
        uint8_t* uv_out = dst_uv + static_cast<size_t>(y / 2) * width;

        uint32_t x = 0;
        for (; x + 16 <= width; x += 16) {
            __m256i r0, g0, b0, r1, g1, b1;
            load_rgb16(row0 + static_cast<size_t>(x) * 4, r0, g0, b0);
            load_rgb16(row1 + static_cast<size_t>(x) * 4, r1, g1, b1);

            _mm_storeu_si128(reinterpret_cast<__m128i*>(y0_out + x), compute_y16(r0, g0, b0));
            _mm_storeu_si128(reinterpret_cast<__m128i*>(y1_out + x), compute_y16(r1, g1, b1));

            // 2x2 average into 8 x int32_t (exact match to scalar `(p00+p01+p10+p11+2)>>2`, zero overflow)
            auto avg2x2_32 = [&](__m256i a, __m256i b) noexcept -> __m256i {
                const __m256i vsum = _mm256_add_epi16(a, b);
                const __m256i quad = _mm256_madd_epi16(vsum, v_ones16);
                return _mm256_srai_epi32(_mm256_add_epi32(quad, v_two32), 2);
            };

            const __m256i r32 = avg2x2_32(r0, r1);
            const __m256i g32 = avg2x2_32(g0, g1);
            const __m256i b32 = avg2x2_32(b0, b1);

            __m256i u32 = _mm256_add_epi32(
                _mm256_add_epi32(_mm256_mullo_epi32(r32, v_ur32), _mm256_mullo_epi32(g32, v_ug32)),
                _mm256_add_epi32(_mm256_mullo_epi32(b32, v_ub32), v_128_32)
            );
            u32 = _mm256_add_epi32(_mm256_srai_epi32(u32, 8), v_128_32);

            __m256i v32 = _mm256_add_epi32(
                _mm256_add_epi32(_mm256_mullo_epi32(r32, v_vr32), _mm256_mullo_epi32(g32, v_vg32)),
                _mm256_add_epi32(_mm256_mullo_epi32(b32, v_vb32), v_128_32)
            );
            v32 = _mm256_add_epi32(_mm256_srai_epi32(v32, 8), v_128_32);

            // Pack 8 U (int32) and 8 V (int32) -> uint8 interleaved [u0,v0, ..., u7,v7]
            const __m128i u16 = _mm_packus_epi32(_mm256_castsi256_si128(u32), _mm256_extracti128_si256(u32, 1));
            const __m128i v16 = _mm_packus_epi32(_mm256_castsi256_si128(v32), _mm256_extracti128_si256(v32, 1));
            const __m128i uv_u8 = _mm_packus_epi16(u16, v16);
            const __m128i interleaved = _mm_unpacklo_epi8(uv_u8, _mm_srli_si128(uv_u8, 8));
            _mm_storeu_si128(reinterpret_cast<__m128i*>(uv_out + x), interleaved);
        }

        // Tail columns (width not divisible by 16)
        for (; x < width; x += 2) {
            const uint8_t* p00 = row0 + static_cast<size_t>(x) * 4;
            const uint8_t* p01 = p00 + 4;
            const uint8_t* p10 = row1 + static_cast<size_t>(x) * 4;
            const uint8_t* p11 = p10 + 4;

            y0_out[x + 0] = clamp_u8_int(((yr * p00[0] + yg * p00[1] + yb * p00[2] + 128) >> 8) + y_off);
            y0_out[x + 1] = clamp_u8_int(((yr * p01[0] + yg * p01[1] + yb * p01[2] + 128) >> 8) + y_off);
            y1_out[x + 0] = clamp_u8_int(((yr * p10[0] + yg * p10[1] + yb * p10[2] + 128) >> 8) + y_off);
            y1_out[x + 1] = clamp_u8_int(((yr * p11[0] + yg * p11[1] + yb * p11[2] + 128) >> 8) + y_off);

            const int32_t r = (p00[0] + p01[0] + p10[0] + p11[0] + 2) >> 2;
            const int32_t g = (p00[1] + p01[1] + p10[1] + p11[1] + 2) >> 2;
            const int32_t b = (p00[2] + p01[2] + p10[2] + p11[2] + 2) >> 2;

            uv_out[x + 0] = clamp_u8_int(((ur * r + ug * g + ub * b + 128) >> 8) + 128);
            uv_out[x + 1] = clamp_u8_int(((vr * r + vg * g + vb * b + 128) >> 8) + 128);
        }
    }
}
#endif

} // namespace

extern "C" {

VmCpuCaps vm_native_cpu_caps(void) {
    bool has_f16c = false;
    bool has_fma = false;
    const bool has_avx2 = detect_avx2_runtime(has_f16c, has_fma);
    VmCpuCaps caps{};
    caps.abi_version = VM_NATIVE_ABI_VERSION;
    caps.has_avx2 = (VM_HAS_AVX2_INTRINSICS && has_avx2) ? 1u : 0u;
    caps.has_f16c = (VM_HAS_AVX2_INTRINSICS && has_f16c) ? 1u : 0u;
    caps.has_fma = (VM_HAS_AVX2_INTRINSICS && has_fma) ? 1u : 0u;
    return caps;
}

VmStatus vm_tonemap_rgba16f_to_rgba8(
    const uint16_t* src_rgba16f,
    uint8_t* dst_rgba8,
    size_t pixel_count,
    float exposure,
    uint32_t tonemap_mode,
    uint32_t force_scalar
) {
    if (!src_rgba16f || !dst_rgba8) return VM_ERR_INVALID_ARGUMENT;
    if (!std::isfinite(exposure) || exposure < 0.0f) return VM_ERR_NUMERIC;
    if (tonemap_mode > VM_TONEMAP_AGX) return VM_ERR_INVALID_ARGUMENT;
    if (pixel_count == 0) return VM_OK;

#if VM_HAS_AVX2_INTRINSICS
    const VmCpuCaps caps = vm_native_cpu_caps();
    if (!force_scalar && caps.has_avx2 && caps.has_f16c) {
        tonemap_rgba16f_avx2(src_rgba16f, dst_rgba8, pixel_count, exposure, tonemap_mode);
        return VM_OK;
    }
#else
    (void)force_scalar;
#endif

    for (size_t i = 0; i < pixel_count; ++i) {
        const uint16_t* p = src_rgba16f + i * 4;
        float r = half_to_float_scalar(p[0]) * exposure;
        float g = half_to_float_scalar(p[1]) * exposure;
        float b = half_to_float_scalar(p[2]) * exposure;
        const float a = half_to_float_scalar(p[3]);
        tonemap_rgb_scalar(r, g, b, tonemap_mode);
        dst_rgba8[i * 4 + 0] = float01_to_u8(linear_to_srgb_scalar(r));
        dst_rgba8[i * 4 + 1] = float01_to_u8(linear_to_srgb_scalar(g));
        dst_rgba8[i * 4 + 2] = float01_to_u8(linear_to_srgb_scalar(b));
        dst_rgba8[i * 4 + 3] = float01_to_u8(a);
    }
    return VM_OK;
}

VmStatus vm_rgba8_to_nv12_bt709(
    const uint8_t* src_rgba8,
    uint32_t width,
    uint32_t height,
    uint32_t src_stride_bytes,
    uint8_t* dst_y,
    uint8_t* dst_uv,
    uint32_t full_range,
    uint32_t force_scalar
) {
    if (!src_rgba8 || !dst_y || !dst_uv) return VM_ERR_INVALID_ARGUMENT;
    if (width == 0 || height == 0 || (width & 1u) != 0 || (height & 1u) != 0) {
        return VM_ERR_INVALID_ARGUMENT;
    }
    if (width > kMaxDimension || height > kMaxDimension) return VM_ERR_DIMENSION_LIMIT;
    if (src_stride_bytes < width * 4u) return VM_ERR_INVALID_ARGUMENT;

#if VM_HAS_AVX2_INTRINSICS
    const VmCpuCaps caps = vm_native_cpu_caps();
    if (!force_scalar && caps.has_avx2) {
        rgba8_to_nv12_avx2(src_rgba8, width, height, src_stride_bytes, dst_y, dst_uv, full_range != 0);
        return VM_OK;
    }
#else
    (void)force_scalar;
#endif

    rgba8_to_nv12_scalar(src_rgba8, width, height, src_stride_bytes, dst_y, dst_uv, full_range != 0);
    return VM_OK;
}

VmStatus vm_diff_rgba8(
    const uint8_t* a,
    const uint8_t* b,
    size_t pixel_count,
    VmDiffStats* out_stats
) {
    if (!a || !b || !out_stats) return VM_ERR_INVALID_ARGUMENT;
    uint32_t max_diff = 0;
    uint64_t diff_pixels = 0;
    uint64_t total_abs = 0;

    for (size_t i = 0; i < pixel_count; ++i) {
        const size_t base = i * 4;
        uint32_t pixel_max = 0;
        for (size_t c = 0; c < 4; ++c) {
            const int32_t d = static_cast<int32_t>(a[base + c]) - static_cast<int32_t>(b[base + c]);
            const uint32_t ad = static_cast<uint32_t>(d < 0 ? -d : d);
            total_abs += ad;
            if (ad > pixel_max) pixel_max = ad;
        }
        if (pixel_max > 0) ++diff_pixels;
        if (pixel_max > max_diff) max_diff = pixel_max;
    }

    out_stats->max_channel_diff = max_diff;
    out_stats->differing_pixels = diff_pixels;
    out_stats->mean_abs_diff = pixel_count > 0
        ? static_cast<double>(total_abs) / static_cast<double>(pixel_count * 4)
        : 0.0;
    return VM_OK;
}

} // extern "C"
