// Instanced Linear-HDR GPU Glyph Atlas Text Renderer
// Renders thousands of CJK / Latin / Monospace glyphs in ONE draw call directly into RGBA16F HDR
// (linear HDR emission > 1.0 feeds Kawase HDR Bloom automatically!).

struct Globals2D {
    resolution: vec2<f32>,
    inv_resolution: vec2<f32>,
}

struct GpuGlyphInstance {
    rect: vec4<f32>,      // x, y, width, height (pixels)
    uv_rect: vec4<f32>,   // u0, v0, u1, v1 (atlas UVs)
    color: vec4<f32>,     // linear HDR RGBA
    clip_rect: vec4<f32>, // x, y, width, height (pixels; width <= 0 = unclipped)
    xform: vec4<f32>,     // rotation_rad, skew_x, pivot_x, pivot_y
}

@group(0) @binding(0) var<uniform> g: Globals2D;
@group(1) @binding(0) var<storage, read> glyphs: array<GpuGlyphInstance>;
@group(1) @binding(1) var atlas_tex: texture_2d<f32>;
@group(1) @binding(2) var atlas_sampler: sampler;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) screen_px: vec2<f32>,
    @location(3) clip_rect: vec4<f32>,
}

@vertex
fn vs_main(@builtin(vertex_index) vid: u32, @builtin(instance_index) iid: u32) -> VsOut {
    let corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 1.0),
    );
    let c = corners[vid];
    let inst = glyphs[iid];

    var px = inst.rect.xy + c * inst.rect.zw;
    if (abs(inst.xform.x) > 1e-4 || abs(inst.xform.y) > 1e-4) {
        let piv = inst.xform.zw;
        let loc = px - piv;
        let sk = vec2<f32>(loc.x + inst.xform.y * loc.y, loc.y);
        let ca = cos(inst.xform.x);
        let sa = sin(inst.xform.x);
        px = piv + vec2<f32>(sk.x * ca - sk.y * sa, sk.x * sa + sk.y * ca);
    }
    let ndc = vec2<f32>(
        px.x * g.inv_resolution.x * 2.0 - 1.0,
        1.0 - px.y * g.inv_resolution.y * 2.0,
    );

    var out: VsOut;
    out.pos = vec4<f32>(ndc, 0.0, 1.0);
    out.uv = mix(inst.uv_rect.xy, inst.uv_rect.zw, c);
    out.color = inst.color;
    out.screen_px = px;
    out.clip_rect = inst.clip_rect;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    if (in.clip_rect.z > 0.0) {
        if (in.screen_px.x < in.clip_rect.x
            || in.screen_px.y < in.clip_rect.y
            || in.screen_px.x > in.clip_rect.x + in.clip_rect.z
            || in.screen_px.y > in.clip_rect.y + in.clip_rect.w)
        {
            discard;
        }
    }
    let cov = textureSample(atlas_tex, atlas_sampler, in.uv).r;
    let a = cov * in.color.a;
    if (a <= 0.002) {
        discard;
    }
    // Premultiplied linear HDR output
    return vec4<f32>(in.color.rgb * a, a);
}
