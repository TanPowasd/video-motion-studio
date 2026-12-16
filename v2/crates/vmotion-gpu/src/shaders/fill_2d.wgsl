// Arbitrary Triangulated Filled 2D Vector Path Renderer (`FilledMesh2D` from C++20 ear-clipping)
// Renders concave SVG paths, custom emblems, and multi-subpath polygons into Linear RGBA16F HDR.

struct Globals2D {
    resolution: vec2<f32>,
    inv_resolution: vec2<f32>,
}

struct FillMeshUniform {
    clip_rect: vec4<f32>, // x, y, width, height (width <= 0 = unclipped)
}

@group(0) @binding(0) var<uniform> g: Globals2D;
@group(1) @binding(0) var<uniform> u: FillMeshUniform;

struct VsIn {
    @location(0) pos: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
}

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) screen_px: vec2<f32>,
}

@vertex
fn vs_main(v: VsIn) -> VsOut {
    let ndc = vec2<f32>(
        v.pos.x * g.inv_resolution.x * 2.0 - 1.0,
        1.0 - v.pos.y * g.inv_resolution.y * 2.0,
    );
    var out: VsOut;
    out.pos = vec4<f32>(ndc, 0.0, 1.0);
    out.color = v.color;
    out.screen_px = v.pos;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    if (u.clip_rect.z > 0.0) {
        if (in.screen_px.x < u.clip_rect.x
            || in.screen_px.y < u.clip_rect.y
            || in.screen_px.x > u.clip_rect.x + u.clip_rect.z
            || in.screen_px.y > u.clip_rect.y + u.clip_rect.w)
        {
            discard;
        }
    }
    let a = clamp(in.color.a, 0.0, 1.0);
    if (a <= 0.001) {
        discard;
    }
    return vec4<f32>(in.color.rgb * a, a);
}
