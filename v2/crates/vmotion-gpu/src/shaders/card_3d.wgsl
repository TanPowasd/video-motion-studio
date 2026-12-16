// 3D Perspective Sub-Scene Card shader (Render-to-Texture 3D Carousel / Memory Cards).

struct CameraUniforms {
    view_proj: mat4x4<f32>,
    resolution: vec2<f32>,
    inv_resolution: vec2<f32>,
    focal_px: f32,
    _pad0: f32,
    _pad1: f32,
    _pad2: f32,
};

struct CardUniforms {
    model: mat4x4<f32>,
    params: vec4<f32>,       // opacity, border_width, corner_radius, pad
    border_color: vec4<f32>, // linear HDR border glow
};

@group(0) @binding(0) var<uniform> cam: CameraUniforms;
@group(1) @binding(0) var<uniform> card: CardUniforms;
@group(1) @binding(1) var card_tex: texture_2d<f32>;
@group(1) @binding(2) var card_sampler: sampler;

struct Out {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vid: u32) -> Out {
    var pos = array<vec2<f32>, 6>(
        vec2<f32>(-0.5,  0.5), vec2<f32>( 0.5,  0.5), vec2<f32>( 0.5, -0.5),
        vec2<f32>(-0.5,  0.5), vec2<f32>( 0.5, -0.5), vec2<f32>(-0.5, -0.5)
    );
    var uvs = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0)
    );
    var out: Out;
    let world = card.model * vec4<f32>(pos[vid], 0.0, 1.0);
    out.clip_pos = cam.view_proj * world;
    out.uv = uvs[vid];
    return out;
}

fn sd_box_uv(p: vec2<f32>, b: vec2<f32>, r: f32) -> f32 {
    let q = abs(p) - b + vec2<f32>(r);
    return min(max(q.x, q.y), 0.0) + length(max(q, vec2<f32>(0.0))) - r;
}

@fragment
fn fs_main(in: Out) -> @location(0) vec4<f32> {
    let centered = in.uv - vec2<f32>(0.5);
    let r = clamp(card.params.z, 0.0, 0.25);
    let d = sd_box_uv(centered, vec2<f32>(0.5), r);
    let aa = 0.008;
    let mask = 1.0 - smoothstep(-aa, aa, d);
    if (mask <= 0.001) {
        discard;
    }

    let sample_col = textureSample(card_tex, card_sampler, in.uv);
    // Subtle dark glass backing so cards read cleanly against bright backgrounds
    let base_rgb = sample_col.rgb + vec3<f32>(0.008, 0.012, 0.022) * (1.0 - sample_col.a);

    let bw = card.params.y;
    let border_mask = select(0.0, 1.0 - smoothstep(0.0, aa * 1.5, abs(d + bw * 0.5) - bw * 0.5), bw > 0.0005);
    let final_rgb = mix(base_rgb, card.border_color.rgb, border_mask * card.border_color.a);
    let alpha = card.params.x * mask;
    return vec4<f32>(final_rgb * alpha, alpha);
}
