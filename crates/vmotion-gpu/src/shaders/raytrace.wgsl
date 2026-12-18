enable wgpu_ray_query;

// Full Hardware Path Tracer with:
// - Stratified Cranley-Patterson R2 + PCG low-discrepancy sampling
// - Balance-Heuristic Multiple Importance Sampling (MIS) over Emissive Triangle Meshes + Area Lights + Sky
// - Heitz VNDF GGX Microfacet Reflection & Transmission BSDF (crisp clear glass + frosted glass)
// - Spectral Hero-Wavelength Cauchy Chromatic Dispersion (prisms, cut diamonds, lenses -> rainbow refraction!)
// - Beer-Lambert Volume Absorption + Multi-Bounce Internal Reflection (up to 12 bounces)
// - Refractive Colored Glass Shadow Transmittance & Optical Caustics (`trace_shadow_transmittance`)
// - TDR-Safe Multi-Dispatch RGBA32Float Progressive Accumulation (`accum_buf`)

const PI: f32 = 3.14159265359;
const TAU: f32 = 6.28318530718;

struct RtAreaLight {
    pos_radius: vec4<f32>,
    color_intensity: vec4<f32>,
}

struct RtUniforms {
    cam_eye_fov: vec4<f32>,        // xyz = eye, w = tan(fov_y / 2)
    cam_right_aspect: vec4<f32>,   // xyz = right, w = aspect
    cam_up_near: vec4<f32>,        // xyz = up, w = near
    cam_fwd_far: vec4<f32>,        // xyz = forward, w = far
    res_params: vec4<u32>,         // x = width, y = height, z = batch_spp, w = max_bounces
    frame_seed: vec4<u32>,         // x = frame, y = seed, z = area_light_count, w = emissive_tri_count
    accum_params: vec4<u32>,       // x = sample_offset, y = total_spp, z = is_first_batch, w = is_last_batch
    sky_zenith: vec4<f32>,
    sky_horizon: vec4<f32>,
    sky_ground: vec4<f32>,
    sun_dir_radius: vec4<f32>,     // xyz = unit dir toward sun, w = angular_radius_rad
    sun_radiance_clamp: vec4<f32>, // xyz = sun HDR radiance, w = max_radiance_clamp
    time_pad: vec4<f32>,           // x = time_sec, y = total_emissive_area, z = aperture_radius, w = focus_distance
    hdri_params: vec4<f32>,        // x = hdri_intensity (0=off), y = hdri_rot_y, z = fog_density, w = fog_anisotropy
    fog_color_maxd: vec4<f32>,     // xyz = fog scattering color, w = fog max distance
    fog_height_steps: vec4<f32>,   // x = height_falloff, y = base_height, z = steps_f32, w = fog_enabled (>0.5)
    area_lights: array<RtAreaLight, 8>,
}

struct RtVertex {
    px: f32,
    py: f32,
    pz: f32,
    u: f32,
    nx: f32,
    ny: f32,
    nz: f32,
    v: f32,
}

struct RtInstanceMeta {
    normal_col0: vec4<f32>,
    normal_col1: vec4<f32>,
    normal_col2: vec4<f32>,
    offsets: vec4<u32>, // x = vertex_offset, y = index_offset, z = material_index, w = flags
}

struct RtMaterial {
    albedo: vec4<f32>,
    emission: vec4<f32>,
    params0: vec4<f32>, // metallic, roughness, ior, transmission
    params1: vec4<f32>, // checker_scale, audio_band, clearcoat, dispersion
    params2: vec4<f32>, // absorption_density, caustic_boost, thin_walled, reserved
}

struct RtEmissiveTri {
    v0_area: vec4<f32>, // xyz = world v0, w = effective area
    e1_pad: vec4<f32>,  // xyz = world (v1 - v0), w = 0
    e2_pad: vec4<f32>,  // xyz = world (v2 - v0), w = 0
    n_mat: vec4<f32>,   // xyz = unit world normal, w = f32(material_index)
}

struct AudioGpuFrame {
    summary: vec4<f32>,  // rms, peak, onset, beat_pulse
    bands_lo: vec4<f32>, // sub_bass, bass, low_mid, mid
    bands_hi: vec4<f32>, // high_mid, presence, brilliance, beat_phase
    timing: vec4<f32>,   // beat_index, bpm, seconds, reserved
    spectrum: array<f32, 128>,
    waveform: array<f32, 512>,
}

@group(0) @binding(0) var<uniform> u: RtUniforms;
@group(0) @binding(1) var tlas: acceleration_structure;
@group(0) @binding(2) var<storage, read> vertices: array<RtVertex>;
@group(0) @binding(3) var<storage, read> indices: array<u32>;
@group(0) @binding(4) var<storage, read> instances: array<RtInstanceMeta>;
@group(0) @binding(5) var<storage, read> materials: array<RtMaterial>;
@group(0) @binding(6) var<storage, read> emissive_tris: array<RtEmissiveTri>;
@group(0) @binding(7) var<storage, read> audio: AudioGpuFrame;
@group(0) @binding(8) var<storage, read_write> accum_buf: array<vec4<f32>>;
@group(0) @binding(9) var out_radiance: texture_storage_2d<rgba16float, write>;
@group(0) @binding(10) var out_albedo: texture_storage_2d<rgba16float, write>;
@group(0) @binding(11) var out_normal_depth: texture_storage_2d<rgba16float, write>;
@group(0) @binding(12) var hdri_tex: texture_2d<f32>;
@group(0) @binding(13) var hdri_sampler: sampler;

// Deterministic PCG32 + R2 quasirandom sequence (fast convergence + 100% seekable)
fn pcg_next(state: ptr<function, u32>) -> u32 {
    let old = *state;
    *state = old * 747796405u + 2891336453u;
    let word = ((old >> ((old >> 28u) + 4u)) ^ old) * 277803737u;
    return (word >> 22u) ^ word;
}

fn rand_f32(state: ptr<function, u32>) -> f32 {
    return f32(pcg_next(state)) * (1.0 / 4294967296.0);
}

fn r2_sample(index: u32, shift: vec2<f32>) -> vec2<f32> {
    let fi = f32(index + 1u);
    return fract(shift + vec2<f32>(fi * 0.7548776662, fi * 0.5698402910));
}

fn make_onb(n: vec3<f32>) -> mat3x3<f32> {
    let sign = select(-1.0, 1.0, n.z >= 0.0);
    let a = -1.0 / (sign + n.z);
    let b = n.x * n.y * a;
    let t = vec3<f32>(1.0 + sign * n.x * n.x * a, sign * b, -sign * n.x);
    let bt = vec3<f32>(b, sign + n.y * n.y * a, -n.y);
    return mat3x3<f32>(t, bt, n);
}

fn sample_cosine_hemisphere(n: vec3<f32>, xi: vec2<f32>) -> vec3<f32> {
    let r = sqrt(xi.x);
    let phi = TAU * xi.y;
    let local = vec3<f32>(r * cos(phi), r * sin(phi), sqrt(max(0.0, 1.0 - xi.x)));
    return normalize(make_onb(n) * local);
}

fn sample_cone(dir: vec3<f32>, half_angle: f32, xi: vec2<f32>) -> vec3<f32> {
    let cos_max = cos(half_angle);
    let cos_theta = mix(cos_max, 1.0, xi.x);
    let sin_theta = sqrt(max(0.0, 1.0 - cos_theta * cos_theta));
    let phi = TAU * xi.y;
    let local = vec3<f32>(sin_theta * cos(phi), sin_theta * sin(phi), cos_theta);
    return normalize(make_onb(dir) * local);
}

// Heitz (2018) VNDF GGX microfacet half-vector sampler (vastly cleaner frosted glass & glossy metal!)
fn sample_ggx_vndf(n: vec3<f32>, v_world: vec3<f32>, roughness: f32, xi: vec2<f32>) -> vec3<f32> {
    let alpha = max(roughness * roughness, 0.0015);
    let onb = make_onb(n);
    let v_local = vec3<f32>(dot(v_world, onb[0]), dot(v_world, onb[1]), max(dot(v_world, onb[2]), 0.001));

    let vh = normalize(vec3<f32>(alpha * v_local.x, alpha * v_local.y, v_local.z));
    let lensq = vh.x * vh.x + vh.y * vh.y;
    let t1 = select(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(-vh.y, vh.x, 0.0) * inverseSqrt(lensq), lensq > 1e-7);
    let t2 = cross(vh, t1);

    let r = sqrt(xi.x);
    let phi = TAU * xi.y;
    let p1 = r * cos(phi);
    var p2 = r * sin(phi);
    let s = 0.5 * (1.0 + vh.z);
    p2 = (1.0 - s) * sqrt(max(0.0, 1.0 - p1 * p1)) + s * p2;

    let nh = p1 * t1 + p2 * t2 + sqrt(max(0.0, 1.0 - p1 * p1 - p2 * p2)) * vh;
    let h_local = normalize(vec3<f32>(alpha * nh.x, alpha * nh.y, max(0.0, nh.z)));
    return normalize(onb * h_local);
}

fn d_ggx(ndh: f32, a2: f32) -> f32 {
    let denom = ndh * ndh * (a2 - 1.0) + 1.0;
    return a2 / max(PI * denom * denom, 1e-6);
}

fn g1_smith(ndv: f32, a2: f32) -> f32 {
    return (2.0 * ndv) / max(ndv + sqrt(a2 + (1.0 - a2) * ndv * ndv), 1e-5);
}

fn fresnel_schlick_vec(cos_theta: f32, f0: vec3<f32>) -> vec3<f32> {
    let m = clamp(1.0 - cos_theta, 0.0, 1.0);
    let m2 = m * m;
    return f0 + (vec3<f32>(1.0) - f0) * (m2 * m2 * m);
}

fn fresnel_dielectric_exact(cos_i_in: f32, eta_i_over_t: f32) -> f32 {
    let cos_i = clamp(cos_i_in, 0.0, 1.0);
    let sin2_t = eta_i_over_t * eta_i_over_t * max(0.0, 1.0 - cos_i * cos_i);
    if (sin2_t >= 1.0) {
        return 1.0;
    }
    let cos_t = sqrt(max(0.0, 1.0 - sin2_t));
    let rs = (eta_i_over_t * cos_i - cos_t) / max(eta_i_over_t * cos_i + cos_t, 1e-6);
    let rp = (cos_i - eta_i_over_t * cos_t) / max(cos_i + eta_i_over_t * cos_t, 1e-6);
    return clamp(0.5 * (rs * rs + rp * rp), 0.0, 1.0);
}

fn eval_brdf_and_pdf(
    n: vec3<f32>,
    v: vec3<f32>,
    l: vec3<f32>,
    albedo: vec3<f32>,
    metallic: f32,
    roughness: f32,
    clearcoat: f32,
) -> vec4<f32> {
    let ndl = max(dot(n, l), 0.0);
    let ndv = max(dot(n, v), 1e-4);
    if (ndl <= 0.0) {
        return vec4<f32>(0.0);
    }
    let h = normalize(v + l);
    let ndh = max(dot(n, h), 0.0);
    let hdv = max(dot(h, v), 1e-4);

    let r = max(roughness, 0.04);
    let a = r * r;
    let a2 = a * a;
    let f0 = mix(vec3<f32>(0.04), albedo, metallic);
    let f = fresnel_schlick_vec(hdv, f0);
    let d = d_ggx(ndh, a2);
    let g = g1_smith(ndv, a2) * g1_smith(ndl, a2);

    let spec = (d * g * f) / max(4.0 * ndv * ndl, 1e-4);
    let kd = (vec3<f32>(1.0) - f) * (1.0 - metallic);
    let diff = kd * albedo * (1.0 / PI);

    // Optional clearcoat specular lobe
    var coat_spec = vec3<f32>(0.0);
    if (clearcoat > 0.01) {
        let ca2 = 0.0025;
        let cd = d_ggx(ndh, ca2);
        let cg = g1_smith(ndv, ca2) * g1_smith(ndl, ca2);
        let cf = fresnel_dielectric_exact(hdv, 1.0 / 1.5);
        coat_spec = vec3<f32>((cd * cg * cf * clearcoat) / max(4.0 * ndv * ndl, 1e-4));
    }

    let spec_prob = clamp(max(max(f0.x, max(f0.y, f0.z)), max(metallic, clearcoat * 0.5)), 0.1, 0.95);
    let pdf_diff = ndl / PI;
    let pdf_spec = (d * g1_smith(ndv, a2)) / max(4.0 * ndv, 1e-4);
    let pdf = mix(pdf_diff, pdf_spec, spec_prob);

    return vec4<f32>((diff + spec + coat_spec) * ndl, max(pdf, 1e-5));
}

fn eval_mat_emission(mat: RtMaterial) -> vec3<f32> {
    var e = mat.emission.rgb * mat.emission.w;
    let audio_band_f = mat.params1.y;
    if (audio_band_f >= 0.0) {
        let b_idx = min(u32(audio_band_f), 127u);
        let amp = audio.spectrum[b_idx];
        e = mat.emission.rgb * mat.emission.w * (0.48 + amp * 1.55 + audio.summary.w * 0.42);
    }
    return e;
}

fn sample_concentric_disk(xi: vec2<f32>) -> vec2<f32> {
    let u_off = xi * 2.0 - vec2<f32>(1.0);
    if (abs(u_off.x) < 1e-6 && abs(u_off.y) < 1e-6) {
        return vec2<f32>(0.0);
    }
    var r: f32;
    var theta: f32;
    if (abs(u_off.x) > abs(u_off.y)) {
        r = u_off.x;
        theta = (PI * 0.25) * (u_off.y / u_off.x);
    } else {
        r = u_off.y;
        theta = (PI * 0.5) - (PI * 0.25) * (u_off.x / u_off.y);
    }
    return r * vec2<f32>(cos(theta), sin(theta));
}

fn hg_phase(cos_theta: f32, g: f32) -> f32 {
    let g2 = g * g;
    let denom = max(1.0 + g2 - 2.0 * g * cos_theta, 1e-3);
    return (1.0 - g2) / (4.0 * PI * denom * sqrt(denom));
}

fn trace_opaque_occluded(origin: vec3<f32>, dir: vec3<f32>, t_max: f32) -> bool {
    var rq: ray_query;
    rayQueryInitialize(
        &rq,
        tlas,
        RayDesc(
            RAY_FLAG_TERMINATE_ON_FIRST_HIT | RAY_FLAG_FORCE_OPAQUE,
            0x01u,
            0.002,
            t_max,
            origin,
            dir,
        ),
    );
    while (rayQueryProceed(&rq)) {}
    return rayQueryGetCommittedIntersection(&rq).kind != RAY_QUERY_INTERSECTION_NONE;
}

fn eval_volumetric_scattering(
    ray_origin: vec3<f32>,
    ray_dir: vec3<f32>,
    max_hit_t: f32,
    sun_dir: vec3<f32>,
    sun_rad: vec3<f32>,
    light_count: u32,
    rng: ptr<function, u32>,
) -> vec4<f32> {
    let max_d = min(max_hit_t, max(u.fog_color_maxd.w, 1.0));
    let steps = u32(clamp(u.fog_height_steps.z, 4.0, 32.0));
    let dt = max_d / f32(steps);
    let base_density = max(u.hdri_params.z, 0.0);
    let g = clamp(u.hdri_params.w, -0.85, 0.85);
    let scatter_col = u.fog_color_maxd.rgb;
    let h_falloff = max(u.fog_height_steps.x, 0.0);
    let base_h = u.fog_height_steps.y;

    let cos_sun = dot(ray_dir, sun_dir);
    let phase_sun = hg_phase(cos_sun, g);

    var transmittance = 1.0;
    var in_scatter = vec3<f32>(0.0);

    for (var i: u32 = 0u; i < steps; i = i + 1u) {
        let t = (f32(i) + rand_f32(rng)) * dt;
        let p = ray_origin + ray_dir * t;
        let sigma = base_density * exp(-max(p.y - base_h, 0.0) * h_falloff);
        if (sigma < 1e-5) {
            continue;
        }

        // 1. Directional key sun shafts (hardware opaque shadow query carves sharp god rays!)
        var local_light = vec3<f32>(0.0);
        if (!trace_opaque_occluded(p, sun_dir, 80.0)) {
            local_light += sun_rad * phase_sun * 2.8;
        }

        // 2. Stochastic area light volumetric halo scattering
        if (light_count > 0u) {
            let li = pcg_next(rng) % light_count;
            let light = u.area_lights[li];
            let to_l = light.pos_radius.xyz - p;
            let dist2 = dot(to_l, to_l);
            let dist = sqrt(max(dist2, 1e-3));
            let l_dir = to_l / dist;
            if (!trace_opaque_occluded(p, l_dir, max(dist - light.pos_radius.w, 0.01))) {
                let ph = hg_phase(dot(ray_dir, l_dir), g * 0.75);
                let atten = 1.0 / (0.35 + dist2 * 0.25);
                local_light += light.color_intensity.rgb * light.color_intensity.w * ph * atten * f32(light_count);
            }
        }

        // Subtle ambient airglow floor inside participating media
        local_light += u.sky_horizon.rgb * 0.14;

        let step_ext = sigma * dt;
        let step_trans = exp(-step_ext);
        let integ = (1.0 - step_trans) / max(sigma, 1e-5);
        in_scatter += transmittance * scatter_col * sigma * local_light * integ;
        transmittance *= step_trans;
        if (transmittance < 0.02) {
            break;
        }
    }

    return vec4<f32>(in_scatter, transmittance);
}

fn eval_sky(dir: vec3<f32>) -> vec3<f32> {
    if (u.hdri_params.x > 0.0001) {
        let phi = atan2(dir.z, dir.x) + u.hdri_params.y;
        let u_eq = fract(phi * (1.0 / TAU) + 0.5);
        let v_eq = acos(clamp(dir.y, -1.0, 1.0)) * (1.0 / PI);
        return textureSampleLevel(hdri_tex, hdri_sampler, vec2<f32>(u_eq, v_eq), 0.0).rgb * u.hdri_params.x;
    }

    let y = dir.y;
    var col: vec3<f32>;
    if (y >= 0.0) {
        let t = pow(clamp(y, 0.0, 1.0), 0.55);
        col = mix(u.sky_horizon.rgb, u.sky_zenith.rgb, t);
    } else {
        let t = pow(clamp(-y, 0.0, 1.0), 0.65);
        col = mix(u.sky_horizon.rgb * 0.55, u.sky_ground.rgb, t);
    }
    let sun_dot = max(dot(dir, normalize(u.sun_dir_radius.xyz)), 0.0);
    let halo = pow(sun_dot, 42.0) * 0.30 + pow(sun_dot, 512.0) * 2.2;
    col += u.sun_radiance_clamp.rgb * halo * 0.25;
    return col;
}

// Spectral 3-band primaries summing EXACTLY to vec3(3.0, 3.0, 3.0) (unbiased white + vivid prism dispersion!)
fn spectral_channel_weight(ch: u32) -> vec3<f32> {
    if (ch == 0u) {
        return vec3<f32>(2.55, 0.35, 0.10); // Long wavelength (Red-Orange)
    } else if (ch == 1u) {
        return vec3<f32>(0.35, 2.30, 0.35); // Mid wavelength (Green)
    }
    return vec3<f32>(0.10, 0.35, 2.55);     // Short wavelength (Blue-Violet)
}

fn spectral_ior_offset(ch: u32) -> f32 {
    if (ch == 0u) {
        return -1.0; // Red bends less
    } else if (ch == 1u) {
        return 0.0;
    }
    return 1.0;      // Blue bends more (real Cauchy glass physics!)
}

// Two-Stage Hardware Shadow Transmittance + Colored Glass Caustics!
// Stage 1: Single hardware TERMINATE_ON_FIRST_HIT query against OPAQUE mask (0x01) -> instant early-out!
// Stage 2: Walk ONLY transmissive GLASS mask (0x02) boundaries (up to 4 walls) for colored refractive caustics!
fn trace_shadow_transmittance(origin_in: vec3<f32>, dir: vec3<f32>, t_max_in: f32) -> vec3<f32> {
    if (t_max_in <= 0.002) {
        return vec3<f32>(1.0);
    }

    // Fast hardware opaque occlusion check (0x01 = opaque instances only)
    var rq_opaque: ray_query;
    rayQueryInitialize(
        &rq_opaque,
        tlas,
        RayDesc(
            RAY_FLAG_TERMINATE_ON_FIRST_HIT | RAY_FLAG_FORCE_OPAQUE,
            0x01u,
            0.001,
            t_max_in,
            origin_in,
            dir,
        ),
    );
    while (rayQueryProceed(&rq_opaque)) {}
    if (rayQueryGetCommittedIntersection(&rq_opaque).kind != RAY_QUERY_INTERSECTION_NONE) {
        return vec3<f32>(0.0);
    }

    // Unoccluded by opaque blockers -> check ONLY glass mask (0x02) for colored caustic transmission!
    var origin = origin_in;
    var rem_t = t_max_in;
    var trans = vec3<f32>(1.0);

    for (var step: u32 = 0u; step < 4u; step = step + 1u) {
        if (rem_t <= 0.002) {
            break;
        }
        var rq: ray_query;
        rayQueryInitialize(
            &rq,
            tlas,
            RayDesc(RAY_FLAG_FORCE_OPAQUE, 0x02u, 0.001, rem_t, origin, dir),
        );
        while (rayQueryProceed(&rq)) {}
        let hit = rayQueryGetCommittedIntersection(&rq);
        if (hit.kind != RAY_QUERY_INTERSECTION_TRIANGLE) {
            return trans;
        }

        let inst = instances[hit.instance_custom_data];
        let mat = materials[inst.offsets.z];
        let transmission = clamp(mat.params0.w, 0.0, 1.0);

        let tri_base = inst.offsets.y + hit.primitive_index * 3u;
        let v0 = vertices[inst.offsets.x + indices[tri_base + 0u]];
        let v1 = vertices[inst.offsets.x + indices[tri_base + 1u]];
        let v2 = vertices[inst.offsets.x + indices[tri_base + 2u]];
        let b1 = hit.barycentrics.x;
        let b2 = hit.barycentrics.y;
        let b0 = 1.0 - b1 - b2;
        let n_obj = normalize(
            vec3<f32>(v0.nx, v0.ny, v0.nz) * b0 +
            vec3<f32>(v1.nx, v1.ny, v1.nz) * b1 +
            vec3<f32>(v2.nx, v2.ny, v2.nz) * b2,
        );
        let n_w = normalize(
            inst.normal_col0.xyz * n_obj.x +
            inst.normal_col1.xyz * n_obj.y +
            inst.normal_col2.xyz * n_obj.z,
        );
        let cos_a = abs(dot(dir, n_w));
        let ior = max(mat.params0.z, 1.01);
        let rough = clamp(mat.params0.y, 0.0, 0.65);
        let disp = mat.params1.w;
        let abs_dens = max(mat.params2.x, 0.1);
        let caustic_boost = max(mat.params2.y, 0.0);

        let f_refl = fresnel_dielectric_exact(cos_a, 1.0 / ior);
        let tint = pow(clamp(mat.albedo.rgb, vec3<f32>(0.05), vec3<f32>(0.995)), vec3<f32>(0.42 * abs_dens));

        // Optical caustic focusing: concentrated luminous core + slightly darker Fresnel rim shadow!
        let smooth_factor = clamp(1.0 - rough * 2.2, 0.0, 1.0);
        let rim_dark = mix(0.45, 1.0, pow(cos_a, 0.7));
        let focus = rim_dark + caustic_boost * smooth_factor * pow(cos_a, 5.0) * 1.65;

        var disp_tint = vec3<f32>(1.0);
        if (disp > 0.015) {
            let edge_angle = clamp(1.0 - cos_a, 0.0, 1.0);
            let s_shift = clamp(disp * 4.5 * edge_angle, 0.0, 0.72);
            let side = dot(n_w, vec3<f32>(0.707, 0.0, 0.707));
            disp_tint = max(
                vec3<f32>(
                    1.0 + s_shift * side,
                    1.0 + s_shift * (0.35 - abs(side) * 0.5),
                    1.0 - s_shift * side,
                ),
                vec3<f32>(0.22),
            );
        }

        trans *= (1.0 - f_refl) * tint * focus * disp_tint * transmission;
        if (max(trans.x, max(trans.y, trans.z)) < 0.005) {
            return vec3<f32>(0.0);
        }

        origin = origin + dir * (hit.t + 0.0025);
        rem_t -= (hit.t + 0.0025);
    }

    return trans;
}

// Quick 2-bounce specular reflection probe for primary clear glass Fresnel branch (zero Fresnel flip-flop noise!)
fn eval_glass_reflection_branch(origin_in: vec3<f32>, dir_in: vec3<f32>, cam_far: f32) -> vec3<f32> {
    var origin = origin_in;
    var dir = dir_in;
    var tp = vec3<f32>(1.0);
    var rad = vec3<f32>(0.0);

    for (var b: u32 = 0u; b < 2u; b = b + 1u) {
        var rq: ray_query;
        rayQueryInitialize(
            &rq,
            tlas,
            RayDesc(RAY_FLAG_FORCE_OPAQUE, 0xFFu, 0.0015, cam_far, origin, dir),
        );
        while (rayQueryProceed(&rq)) {}
        let hit = rayQueryGetCommittedIntersection(&rq);
        if (hit.kind != RAY_QUERY_INTERSECTION_TRIANGLE) {
            rad += tp * eval_sky(dir);
            break;
        }

        let inst = instances[hit.instance_custom_data];
        let mat = materials[inst.offsets.z];
        let hit_pos = origin + dir * hit.t;
        var em = eval_mat_emission(mat);

        let checker_scale = mat.params1.x;
        if (checker_scale > 0.001) {
            let gx = hit_pos.x * checker_scale;
            let gz = hit_pos.z * checker_scale;
            let fx = abs(fract(gx) - 0.5);
            let fz = abs(fract(gz) - 0.5);
            let line = max(smoothstep(0.475, 0.495, fx), smoothstep(0.475, 0.495, fz));
            let dist_fade = exp(-length(hit_pos.xz) * 0.055);
            let pulse = 0.35 + audio.bands_lo.y * 0.95 + audio.summary.w * 0.6;
            em += vec3<f32>(0.08, 0.85, 1.25) * line * dist_fade * pulse * 0.9;
        }
        rad += tp * em;

        let tri_base = inst.offsets.y + hit.primitive_index * 3u;
        let v0 = vertices[inst.offsets.x + indices[tri_base + 0u]];
        let v1 = vertices[inst.offsets.x + indices[tri_base + 1u]];
        let v2 = vertices[inst.offsets.x + indices[tri_base + 2u]];
        let b1 = hit.barycentrics.x;
        let b2 = hit.barycentrics.y;
        let b0 = 1.0 - b1 - b2;
        let n_obj = normalize(
            vec3<f32>(v0.nx, v0.ny, v0.nz) * b0 +
            vec3<f32>(v1.nx, v1.ny, v1.nz) * b1 +
            vec3<f32>(v2.nx, v2.ny, v2.nz) * b2,
        );
        let n_w = normalize(
            inst.normal_col0.xyz * n_obj.x +
            inst.normal_col1.xyz * n_obj.y +
            inst.normal_col2.xyz * n_obj.z,
        );
        let n_face = select(-n_w, n_w, dot(dir, n_w) < 0.0);

        let metallic = clamp(mat.params0.x, 0.0, 1.0);
        let rough = clamp(mat.params0.y, 0.0, 1.0);
        if (metallic > 0.6 && rough < 0.15 && b == 0u) {
            tp *= mat.albedo.rgb;
            dir = normalize(reflect(dir, n_face));
            origin = hit_pos + n_face * 0.0025;
            continue;
        }

        let ndl = max(dot(n_face, normalize(u.sun_dir_radius.xyz)), 0.0);
        rad += tp * mat.albedo.rgb * (0.14 + 0.55 * ndl) * u.sun_radiance_clamp.rgb * 0.32;
        break;
    }
    return rad;
}

@compute @workgroup_size(8, 8, 1)
fn cs_raytrace(@builtin(global_invocation_id) gid: vec3<u32>) {
    let width = u.res_params.x;
    let height = u.res_params.y;
    if (gid.x >= width || gid.y >= height) {
        return;
    }

    let batch_spp = max(u.res_params.z, 1u);
    let max_bounces = max(u.res_params.w, 1u);
    let light_count = min(u.frame_seed.z, 8u);
    let em_tri_count = u.frame_seed.w;
    let sample_offset = u.accum_params.x;
    let total_spp = max(u.accum_params.y, 1u);
    let is_first_batch = u.accum_params.z != 0u;
    let is_last_batch = u.accum_params.w != 0u;

    let max_clamp = max(u.sun_radiance_clamp.w, 4.0);
    let sun_dir = normalize(u.sun_dir_radius.xyz);
    let sun_rad = u.sun_radiance_clamp.rgb;
    let sun_ang = max(u.sun_dir_radius.w, 0.002);
    let total_em_area = max(u.time_pad.y, 1e-5);

    let eye = u.cam_eye_fov.xyz;
    let tan_half_fov = u.cam_eye_fov.w;
    let cam_right = u.cam_right_aspect.xyz;
    let aspect = u.cam_right_aspect.w;
    let cam_up = u.cam_up_near.xyz;
    let cam_near = max(u.cam_up_near.w, 0.001);
    let cam_fwd = u.cam_fwd_far.xyz;
    let cam_far = max(u.cam_fwd_far.w, 10.0);

    // Per-pixel deterministic Cranley-Patterson shift for R2 low-discrepancy jitter
    var shift_rng = (gid.x * 1973u) ^ (gid.y * 9277u) ^ (u.frame_seed.x * 26699u) ^ (u.frame_seed.y * 1013904223u) ^ 0x9E3779B9u;
    let cp_shift = vec2<f32>(rand_f32(&shift_rng), rand_f32(&shift_rng));

    var batch_radiance = vec3<f32>(0.0);
    var first_albedo = vec3<f32>(1.0);
    var first_normal = vec3<f32>(0.0, 1.0, 0.0);
    var first_depth = 0.0;
    var first_roughness_hint = 1.0;
    var any_hit = 0.0;

    for (var s_local: u32 = 0u; s_local < batch_spp; s_local = s_local + 1u) {
        let s_global = sample_offset + s_local;
        var rng = (gid.x * 374761393u) ^ (gid.y * 668265263u) ^ ((s_global + 1u) * 2246822519u) ^ (u.frame_seed.x * 3266489917u) ^ (u.frame_seed.y * 668265263u);
        _ = pcg_next(&rng);

        var jitter = vec2<f32>(0.5, 0.5);
        if (total_spp > 1u) {
            jitter = r2_sample(s_global, cp_shift);
        }
        let ndc_x = ((f32(gid.x) + jitter.x) / f32(width)) * 2.0 - 1.0;
        let ndc_y = 1.0 - ((f32(gid.y) + jitter.y) / f32(height)) * 2.0;

        var ray_origin = eye;
        var ray_dir = normalize(
            cam_fwd + cam_right * (ndc_x * aspect * tan_half_fov) + cam_up * (ndc_y * tan_half_fov),
        );

        // Physically-based Thin-Lens Depth of Field (circular optical bokeh!)
        let aperture = u.time_pad.z;
        if (aperture > 0.0001) {
            let focus_dist = max(u.time_pad.w, 0.1);
            let focal_point = ray_origin + ray_dir * focus_dist;
            let lens_off = sample_concentric_disk(vec2<f32>(rand_f32(&rng), rand_f32(&rng))) * aperture;
            ray_origin = eye + cam_right * lens_off.x + cam_up * lens_off.y;
            ray_dir = normalize(focal_point - ray_origin);
        }

        let primary_origin = ray_origin;
        let primary_dir = ray_dir;
        var primary_hit_t = cam_far;

        var throughput = vec3<f32>(1.0);
        var sample_rad = vec3<f32>(0.0);
        var spectral_ch: i32 = -1; // -1 = full RGB, 0/1/2 = locked R/G/B Cauchy dispersive wavelength
        var prev_was_delta = true;
        var prev_bsdf_pdf = 1.0;

        for (var bounce: u32 = 0u; bounce <= max_bounces; bounce = bounce + 1u) {
            var rq: ray_query;
            rayQueryInitialize(
                &rq,
                tlas,
                RayDesc(
                    RAY_FLAG_FORCE_OPAQUE,
                    0xFFu,
                    select(0.0012, cam_near, bounce == 0u),
                    cam_far,
                    ray_origin,
                    ray_dir,
                ),
            );
            while (rayQueryProceed(&rq)) {}
            let hit = rayQueryGetCommittedIntersection(&rq);

            if (hit.kind != RAY_QUERY_INTERSECTION_TRIANGLE) {
                sample_rad += throughput * eval_sky(ray_dir);
                if (bounce == 0u && s_global == 0u) {
                    first_albedo = vec3<f32>(1.0);
                    first_normal = -ray_dir;
                    first_depth = 0.0;
                    first_roughness_hint = 0.0;
                    any_hit = 0.0;
                }
                break;
            }

            let inst = instances[hit.instance_custom_data];
            let tri_base = inst.offsets.y + hit.primitive_index * 3u;
            let v0 = vertices[inst.offsets.x + indices[tri_base + 0u]];
            let v1 = vertices[inst.offsets.x + indices[tri_base + 1u]];
            let v2 = vertices[inst.offsets.x + indices[tri_base + 2u]];

            let b1 = hit.barycentrics.x;
            let b2 = hit.barycentrics.y;
            let b0 = 1.0 - b1 - b2;

            let p0 = vec3<f32>(v0.px, v0.py, v0.pz);
            let p1 = vec3<f32>(v1.px, v1.py, v1.pz);
            let p2 = vec3<f32>(v2.px, v2.py, v2.pz);

            let n_obj = normalize(
                vec3<f32>(v0.nx, v0.ny, v0.nz) * b0 +
                vec3<f32>(v1.nx, v1.ny, v1.nz) * b1 +
                vec3<f32>(v2.nx, v2.ny, v2.nz) * b2,
            );
            let geo_n_obj = normalize(cross(p1 - p0, p2 - p0));

            let nm0 = inst.normal_col0.xyz;
            let nm1 = inst.normal_col1.xyz;
            let nm2 = inst.normal_col2.xyz;
            let n_world_raw = normalize(nm0 * n_obj.x + nm1 * n_obj.y + nm2 * n_obj.z);
            let geo_n_raw = normalize(nm0 * geo_n_obj.x + nm1 * geo_n_obj.y + nm2 * geo_n_obj.z);

            let front_face = dot(ray_dir, geo_n_raw) < 0.0;
            let geo_n = select(-geo_n_raw, geo_n_raw, front_face);
            var n = select(-n_world_raw, n_world_raw, front_face);
            if (dot(n, geo_n) < 0.0) {
                n = geo_n;
            }

            let hit_pos = ray_origin + ray_dir * hit.t;
            if (bounce == 0u) {
                primary_hit_t = hit.t;
            }
            let view_dir = -ray_dir;
            let mat = materials[inst.offsets.z];

            var albedo = mat.albedo.rgb;
            var metallic = clamp(mat.params0.x, 0.0, 1.0);
            var roughness = clamp(mat.params0.y, 0.0, 1.0);
            let base_ior = max(mat.params0.z, 1.01);
            let transmission = clamp(mat.params0.w, 0.0, 1.0);
            let checker_scale = mat.params1.x;
            let clearcoat = clamp(mat.params1.z, 0.0, 1.0);
            let dispersion = clamp(mat.params1.w, 0.0, 0.35);
            let abs_density = max(mat.params2.x, 0.0);

            // Procedural reflective architectural floor grid/checker
            var grid_glow = vec3<f32>(0.0);
            if (checker_scale > 0.001) {
                let gx = hit_pos.x * checker_scale;
                let gz = hit_pos.z * checker_scale;
                let checker = (i32(floor(gx)) + i32(floor(gz))) & 1;
                let fx = abs(fract(gx) - 0.5);
                let fz = abs(fract(gz) - 0.5);
                let line = max(smoothstep(0.475, 0.495, fx), smoothstep(0.475, 0.495, fz));
                let dist_fade = exp(-length(hit_pos.xz) * 0.055);
                if (checker == 0) {
                    albedo = albedo * 1.18;
                    roughness = max(roughness * 0.72, 0.025);
                } else {
                    albedo = albedo * 0.62;
                    roughness = min(roughness * 1.55 + 0.04, 0.65);
                }
                let pulse = 0.35 + audio.bands_lo.y * 0.95 + audio.summary.w * 0.6;
                grid_glow = vec3<f32>(0.08, 0.85, 1.25) * line * dist_fade * pulse * 0.9;
            }

            // Emissive contribution with Balance-Heuristic MIS (prevents double-counting with NEE!)
            let mat_em = eval_mat_emission(mat);
            var mis_weight = 1.0;
            if (!prev_was_delta && em_tri_count > 0u && mat.emission.w > 0.01) {
                let cos_l = max(abs(dot(geo_n, -ray_dir)), 1e-4);
                let pdf_light = (hit.t * hit.t) / max(total_em_area * cos_l, 1e-5);
                mis_weight = prev_bsdf_pdf / max(prev_bsdf_pdf + pdf_light, 1e-6);
            }
            sample_rad += throughput * (mat_em * mis_weight + grid_glow);

            // Capture primary G-buffer on first sample of first batch
            if (bounce == 0u && s_global == 0u) {
                first_albedo = select(max(albedo, vec3<f32>(0.03)), vec3<f32>(1.0), transmission > 0.5);
                first_normal = n;
                first_depth = hit.t;
                // Keep zero-roughness chrome mirrors, non-dispersive crystal glass, and emitters crisp;
                // dispersive glass at low SPP gets tight edge-aware chromatic smoothing so RGB wavelengths merge cleanly!
                let is_pure_delta =
                    (transmission > 0.5 && roughness < 0.025 && (dispersion < 0.002 || total_spp >= 8u)) ||
                    (metallic > 0.7 && roughness < 0.03) ||
                    (length(mat_em) > 1.2);
                first_roughness_hint = select(max(roughness, 0.065), 0.0, is_pure_delta);
                any_hit = 1.0;
            }

            // === OPTICAL DIELECTRIC GLASS / CRYSTAL / DIAMOND / PRISM BSDF ===
            if (transmission > 0.5) {
                // Beer-Lambert spectral volume absorption along internal path segments!
                if (!front_face) {
                    let sigma_a = (vec3<f32>(1.0) - clamp(albedo, vec3<f32>(0.02), vec3<f32>(0.996))) * max(abs_density, 0.05);
                    throughput *= exp(-sigma_a * hit.t);
                }

                // Cauchy chromatic dispersion:
                // - Full hero-wavelength RGB sampling for high-SPP cinema renders (`total_spp >= 6`)
                //   AND high-dispersion jewels/prisms (`dispersion >= 0.05`) at any SPP!
                // - Subtle low-variance spectral edge tint on low-dispersion crown glass at `total_spp <= 4`
                //   so real-time wine goblets stay crystal clear with zero RGB salt-and-pepper noise!
                var ior_eff = base_ior;
                if (dispersion > 0.002) {
                    if (total_spp >= 6u || dispersion >= 0.05) {
                        if (spectral_ch < 0) {
                            let ch = (s_global + pcg_next(&rng)) % 3u;
                            spectral_ch = i32(ch);
                            throughput *= spectral_channel_weight(ch);
                        }
                        ior_eff = max(base_ior + dispersion * spectral_ior_offset(u32(spectral_ch)), 1.02);
                    }
                }

                // VNDF microfacet normal (exact delta `n` for smooth crystal, VNDF GGX for frosted glass!)
                var h_vec = n;
                if (roughness > 0.004) {
                    h_vec = sample_ggx_vndf(n, view_dir, roughness, vec2<f32>(rand_f32(&rng), rand_f32(&rng)));
                }

                let eta = select(ior_eff, 1.0 / ior_eff, front_face);
                let cos_i = clamp(dot(view_dir, h_vec), 0.0, 1.0);
                let sin2_t = eta * eta * max(0.0, 1.0 - cos_i * cos_i);
                let tir = sin2_t >= 1.0;
                let fresnel = fresnel_dielectric_exact(cos_i, eta);

                // On primary smooth-glass hit: deterministic Fresnel split eliminates reflection/refraction noise at low SPP!
                if (bounce == 0u && !tir && roughness < 0.03 && total_spp <= 8u) {
                    let refl_dir = normalize(reflect(ray_dir, h_vec));
                    let refl_col = eval_glass_reflection_branch(hit_pos + geo_n * 0.0025, refl_dir, cam_far);
                    sample_rad += throughput * fresnel * refl_col;

                    let cos_t = sqrt(max(0.0, 1.0 - sin2_t));
                    let refr_dir = normalize(eta * ray_dir + (eta * cos_i - cos_t) * h_vec);
                    throughput *= (1.0 - fresnel);
                    ray_dir = refr_dir;
                    ray_origin = hit_pos - geo_n * 0.0022;
                } else {
                    let do_reflect = tir || (rand_f32(&rng) < fresnel);
                    if (do_reflect) {
                        var refl_dir = reflect(ray_dir, h_vec);
                        if (dot(refl_dir, geo_n) <= 0.0) {
                            refl_dir = reflect(ray_dir, geo_n);
                        }
                        ray_dir = normalize(refl_dir);
                        ray_origin = hit_pos + geo_n * 0.0022;
                    } else {
                        let cos_t = sqrt(max(0.0, 1.0 - sin2_t));
                        var refr_dir = eta * ray_dir + (eta * cos_i - cos_t) * h_vec;
                        if (dot(refr_dir, geo_n) >= 0.0) {
                            refr_dir = normalize(eta * ray_dir + (eta * max(dot(view_dir, geo_n), 0.0) - cos_t) * geo_n);
                        }
                        ray_dir = normalize(refr_dir);
                        ray_origin = hit_pos - geo_n * 0.0022;
                    }
                }

                prev_was_delta = roughness < 0.04;
                prev_bsdf_pdf = 1.0;
                continue;
            }

            // === NEXT EVENT ESTIMATION (NEE) WITH 2-MASK GLASS CAUSTICS + STOCHASTIC LIGHT SAMPLING ===
            let shadow_origin = hit_pos + geo_n * 0.0022;
            if (roughness > 0.03 || metallic < 0.88) {
                let is_indirect = bounce > 0u;
                // On indirect bounces, stochastically pick 1 light family (2x weight) -> 3x-5x faster multi-bounce GI!
                let pick_u = rand_f32(&rng);
                let do_sun_and_area = !is_indirect || (em_tri_count == 0u) || (pick_u < 0.5);
                let do_emissive = (em_tri_count > 0u) && (!is_indirect || (pick_u >= 0.5));
                let family_w = select(1.0, 2.0, is_indirect && em_tri_count > 0u);

                if (do_sun_and_area) {
                    // 1. Directional key sun/rim light (soft cone + refractive glass caustic shadows!)
                    let l_sun = sample_cone(sun_dir, sun_ang, vec2<f32>(rand_f32(&rng), rand_f32(&rng)));
                    if (dot(n, l_sun) > 0.0 && dot(geo_n, l_sun) > 0.0) {
                        let shadow_t = trace_shadow_transmittance(shadow_origin, l_sun, cam_far);
                        if (max(shadow_t.x, max(shadow_t.y, shadow_t.z)) > 0.001) {
                            let bp = eval_brdf_and_pdf(n, view_dir, l_sun, albedo, metallic, roughness, clearcoat);
                            sample_rad += throughput * bp.rgb * sun_rad * shadow_t * family_w;
                        }
                    }

                    // 2. Stochastically pick 1 spherical area light (unbiased * light_count weight!)
                    if (light_count > 0u) {
                        let li = pcg_next(&rng) % light_count;
                        let light = u.area_lights[li];
                        let to_center = light.pos_radius.xyz - hit_pos;
                        let dist2 = dot(to_center, to_center);
                        let dist = sqrt(max(dist2, 1e-4));
                        let dir_c = to_center / dist;
                        let rad = light.pos_radius.w;
                        let half_ang = asin(clamp(rad / max(dist, rad + 0.01), 0.0, 0.999));
                        let l_dir = sample_cone(dir_c, half_ang, vec2<f32>(rand_f32(&rng), rand_f32(&rng)));

                        if (dot(n, l_dir) > 0.0 && dot(geo_n, l_dir) > 0.0) {
                            let t_max_shadow = max(dist - rad - 0.005, 0.005);
                            let shadow_t = trace_shadow_transmittance(shadow_origin, l_dir, t_max_shadow);
                            if (max(shadow_t.x, max(shadow_t.y, shadow_t.z)) > 0.001) {
                                let bp = eval_brdf_and_pdf(n, view_dir, l_dir, albedo, metallic, roughness, clearcoat);
                                let atten = 1.0 / (1.0 + dist2 * 0.12);
                                sample_rad += throughput * bp.rgb * light.color_intensity.rgb * light.color_intensity.w * atten * shadow_t * f32(light_count) * family_w;
                            }
                        }
                    }
                }

                // 3. Emissive Triangle Mesh Importance Sampling with Balance-Heuristic MIS!
                if (do_emissive) {
                    let pick_idx = min(pcg_next(&rng) % em_tri_count, em_tri_count - 1u);
                    let tri = emissive_tris[pick_idx];
                    let su = sqrt(rand_f32(&rng));
                    let u_b = 1.0 - su;
                    let v_b = rand_f32(&rng) * su;
                    let light_pos = tri.v0_area.xyz + tri.e1_pad.xyz * u_b + tri.e2_pad.xyz * v_b;
                    let to_l = light_pos - hit_pos;
                    let dist2 = dot(to_l, to_l);
                    let dist = sqrt(max(dist2, 1e-4));
                    let l_dir = to_l / dist;

                    if (dot(n, l_dir) > 0.0 && dot(geo_n, l_dir) > 0.0) {
                        let cos_l = abs(dot(tri.n_mat.xyz, -l_dir));
                        if (cos_l > 0.002) {
                            let shadow_t = trace_shadow_transmittance(shadow_origin, l_dir, max(dist - 0.005, 0.002));
                            if (max(shadow_t.x, max(shadow_t.y, shadow_t.z)) > 0.001) {
                                let bp = eval_brdf_and_pdf(n, view_dir, l_dir, albedo, metallic, roughness, clearcoat);
                                let pdf_light = dist2 / max(total_em_area * cos_l, 1e-5);
                                let w_mis = pdf_light / max(pdf_light + bp.w, 1e-6);
                                let em_mat = materials[u32(tri.n_mat.w)];
                                let em_rad = eval_mat_emission(em_mat);
                                let area_weight = (tri.v0_area.w * f32(em_tri_count)) * cos_l / max(dist2, 1e-4);
                                sample_rad += throughput * bp.rgb * em_rad * area_weight * w_mis * shadow_t * family_w;
                            }
                        }
                    }
                }
            }

            if (bounce == max_bounces) {
                break;
            }

            // === INDIRECT BSDF BOUNCE SAMPLING (VNDF GGX Specular + Clearcoat + Cosine Diffuse GI) ===
            let ndv = max(dot(n, view_dir), 0.001);
            let f0 = mix(vec3<f32>(0.04), albedo, metallic);
            let fres = fresnel_schlick_vec(ndv, f0);
            let spec_prob = clamp(
                max(max(fres.x, max(fres.y, fres.z)), max(metallic, clearcoat * 0.65)),
                0.08,
                0.96,
            );

            let xi = vec2<f32>(rand_f32(&rng), rand_f32(&rng));
            if (rand_f32(&rng) < spec_prob) {
                let coat_rough = select(roughness, min(roughness, 0.04), clearcoat > 0.3 && metallic < 0.5);
                var next_dir: vec3<f32>;
                if (coat_rough < 0.02) {
                    next_dir = reflect(ray_dir, n);
                    prev_was_delta = true;
                    prev_bsdf_pdf = 1.0;
                } else {
                    let h = sample_ggx_vndf(n, view_dir, coat_rough, xi);
                    next_dir = reflect(ray_dir, h);
                    let a = coat_rough * coat_rough;
                    let a2 = a * a;
                    let ndh = max(dot(n, h), 0.001);
                    prev_was_delta = false;
                    prev_bsdf_pdf = max((d_ggx(ndh, a2) * g1_smith(ndv, a2)) / max(4.0 * ndv, 1e-4) * spec_prob, 1e-5);
                }
                if (dot(next_dir, geo_n) <= 0.0) {
                    next_dir = reflect(ray_dir, geo_n);
                }
                let h = normalize(view_dir + next_dir);
                let hdv = max(dot(h, view_dir), 0.001);
                let spec_f = fresnel_schlick_vec(hdv, mix(f0, vec3<f32>(0.06), clearcoat * (1.0 - metallic)));
                throughput *= spec_f / spec_prob;
                ray_dir = normalize(next_dir);
                ray_origin = shadow_origin;
            } else {
                let next_dir = sample_cosine_hemisphere(n, xi);
                if (dot(next_dir, geo_n) <= 0.0) {
                    break;
                }
                let ndl = max(dot(n, next_dir), 1e-4);
                let diff_weight = (vec3<f32>(1.0) - fres) * (1.0 - metallic) * albedo;
                throughput *= diff_weight / max(1.0 - spec_prob, 0.04);
                ray_dir = next_dir;
                ray_origin = shadow_origin;
                prev_was_delta = false;
                prev_bsdf_pdf = max((ndl / PI) * (1.0 - spec_prob), 1e-5);
            }

            // Russian Roulette after bounce 3 (preserves deep glass-inside-glass paths!)
            if (bounce >= 3u) {
                let p_survive = clamp(max(throughput.x, max(throughput.y, throughput.z)), 0.06, 0.96);
                if (rand_f32(&rng) > p_survive) {
                    break;
                }
                throughput /= p_survive;
            }
        }

        // Single-scattering Volumetric Participating Media & God Rays along primary camera ray!
        if (u.fog_height_steps.w > 0.5) {
            let vol = eval_volumetric_scattering(
                primary_origin,
                primary_dir,
                primary_hit_t,
                sun_dir,
                sun_rad,
                light_count,
                &rng,
            );
            sample_rad = sample_rad * vol.w + vol.rgb;
        }

        // Firefly clamp keeps single-sample spikes controlled while preserving HDR caustics
        let lum = dot(sample_rad, vec3<f32>(0.2126, 0.7152, 0.0722));
        if (lum > max_clamp) {
            sample_rad *= max_clamp / lum;
        }
        batch_radiance += max(sample_rad, vec3<f32>(0.0));
    }

    let pix_idx = gid.y * width + gid.x;
    let coord = vec2<i32>(i32(gid.x), i32(gid.y));

    // Write G-buffer once on batch 0 (first sample)
    if (is_first_batch) {
        textureStore(out_albedo, coord, vec4<f32>(first_albedo, any_hit));
        textureStore(out_normal_depth, coord, vec4<f32>(first_normal, first_depth));
    }

    // Fast single-batch path (spp <= 4) bypasses accum_buf read/write overhead completely!
    if (is_first_batch && is_last_batch) {
        let final_rad = batch_radiance / f32(total_spp);
        textureStore(out_radiance, coord, vec4<f32>(final_rad, first_roughness_hint));
    } else {
        var total_rad = batch_radiance;
        var rough_store = first_roughness_hint;
        if (!is_first_batch) {
            let prev = accum_buf[pix_idx];
            total_rad += prev.rgb;
            rough_store = prev.w;
        }
        if (is_last_batch) {
            let final_rad = total_rad / f32(total_spp);
            textureStore(out_radiance, coord, vec4<f32>(final_rad, rough_store));
        } else {
            accum_buf[pix_idx] = vec4<f32>(total_rad, rough_store);
        }
    }
}
