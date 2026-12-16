// Analytic Rounded-Corner 2D Image Quad Pipeline (hardware sRGB -> linear HDR compositing)

struct Globals2D {
    resolution: vec2<f32>,
    inv_resolution: vec2<f32>,
}

struct ImageQuadUniform {
    rect: vec4<f32>,      // x, y, width, height (pixels)
    uv_rect: vec4<f32>,   // u0, v0, u1, v1
    radii: vec4<f32>,     // top_left, top_right, bottom_right, bottom_left (pixels)
    tint: vec4<f32>,      // linear HDR RGBA tint
    clip_rect: vec4<f32>, // x, y, width, height (pixels; width <= 0 = unclipped)
}

@group(0) @binding(0) var<uniform> g: Globals2D;
@group(1) @binding(0) var<uniform> q: ImageQuadUniform;
@group(1) @binding(1) var img_tex: texture_2d<f32>;
@group(1) @binding(2) var img_sampler: sampler;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) local_px: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) screen_px: vec2<f32>,
}

@vertex
fn vs_main(@builtin(vertex_index) vid: u32) -> VsOut {
    let corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 1.0),
    );
    let c = corners[vid];
    let px = q.rect.xy + c * q.rect.zw;
    let ndc = vec2<f32>(
        px.x * g.inv_resolution.x * 2.0 - 1.0,
        1.0 - px.y * g.inv_resolution.y * 2.0,
    );

    var out: VsOut;
    out.pos = vec4<f32>(ndc, 0.0, 1.0);
    out.local_px = c * q.rect.zw;
    out.uv = mix(q.uv_rect.xy, q.uv_rect.zw, c);
    out.screen_px = px;
    return out;
}

fn sd_rounded_box(p: vec2<f32>, b: vec2<f32>, r_corners: vec4<f32>) -> f32 {
    // r_corners = (tl, tr, br, bl)
    let r_right = select(r_corners.y, r_corners.z, p.y > 0.0);
    let r_left = select(r_corners.x, r_corners.w, p.y > 0.0);
    let r = min(select(r_left, r_right, p.x > 0.0), min(b.x, b.y));
    let qv = abs(p) - b + vec2<f32>(r);
    return min(max(qv.x, qv.y), 0.0) + length(max(qv, vec2<f32>(0.0))) - r;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    if (q.clip_rect.z > 0.0) {
        if (in.screen_px.x < q.clip_rect.x
            || in.screen_px.y < q.clip_rect.y
            || in.screen_px.x > q.clip_rect.x + q.clip_rect.z
            || in.screen_px.y > q.clip_rect.y + q.clip_rect.w)
        {
            discard;
        }
    }
    let half_size = q.rect.zw * 0.5;
    let p = in.local_px - half_size;
    let d = sd_rounded_box(p, half_size, q.radii);
    let mask = 1.0 - smoothstep(-0.75, 0.75, d);
    if (mask <= 0.002) {
        discard;
    }

    let texel = textureSample(img_tex, img_sampler, in.uv);
    let a = texel.a * q.tint.a * mask;
    return vec4<f32>(texel.rgb * q.tint.rgb * a, a);
}
