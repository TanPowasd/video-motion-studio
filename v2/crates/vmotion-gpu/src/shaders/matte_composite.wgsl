// Sub-pixel Anti-Aliased 2D Track Matte Compositor (`MatteGroup2D`)
// Composites premultiplied `content_tex` modulated by `matte_tex.a` (or `1.0 - matte_tex.a` when inverted)
// cleanly onto the linear HDR canvas (supports After Effects Alpha Matte, Inverted Matte, & Text-as-Mask!).

struct MatteCompositeUniform {
    params: vec4<f32>, // [invert (0 or 1), 0, 0, 0]
}

@group(0) @binding(0) var<uniform> u: MatteCompositeUniform;
@group(0) @binding(1) var content_tex: texture_2d<f32>;
@group(0) @binding(2) var matte_tex: texture_2d<f32>;
@group(0) @binding(3) var lin_sampler: sampler;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs_main(@builtin(vertex_index) vid: u32) -> VsOut {
    let verts = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 3.0, -1.0),
        vec2<f32>(-1.0,  3.0),
    );
    let p = verts[vid];
    var out: VsOut;
    out.pos = vec4<f32>(p, 0.0, 1.0);
    out.uv = vec2<f32>(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5);
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let content = textureSample(content_tex, lin_sampler, in.uv);
    let matte = textureSample(matte_tex, lin_sampler, in.uv);
    let raw_m = clamp(matte.a, 0.0, 1.0);
    let m = select(raw_m, 1.0 - raw_m, u.params.x > 0.5);
    let out_a = content.a * m;
    if (out_a <= 0.001) {
        discard;
    }
    // `content.rgb` is already premultiplied by `content.a`; scaling both preserves exact premul HDR!
    return vec4<f32>(content.rgb * m, out_a);
}
