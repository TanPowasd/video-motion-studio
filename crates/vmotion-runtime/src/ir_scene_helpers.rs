//! 3D camera/mesh/material/light, PostFX, shader uniform, and NLE effect parsers for [`crate::ir_compile`].

use crate::ir_helpers::{
    deterministic_u64_id, parse_vec3, parse_vec4, prop_bool, prop_f32, prop_f32_any, prop_str,
    prop_u32,
};
use crate::js_engine::parse_color_json;
use glam::{EulerRot, Mat4, Vec3};
use serde_json::{Map, Value as JsonValue};
use std::path::Path;
use vmotion_assets::{generate_cyber_teal_orange_lut, load_cube_lut_file};
use vmotion_core::{
    BloomSettings, Camera3D, ChromaKeySettings, ColorGrade3Way, CurveLut256, CustomShaderPass,
    GradeSettings, HdrColor, HslQualifierSettings, MeshMaterial3D, MeshShadingMode, NleClipEffect,
    PvStylizeSettings, RtMesh, SceneLight3D, VectorMaskSettings, VectorMaskShape,
    WaterReflectionSettings,
};

/// Parse a column-major 4x4 `Mat4` JSON `[[f32; 4]; 4]` if supplied.
pub fn parse_mat4(val: Option<&JsonValue>) -> Option<Mat4> {
    let cols = val?.as_array()?;
    if cols.len() != 4 {
        return None;
    }
    let mut arr = [[0.0f32; 4]; 4];
    for (ci, c) in cols.iter().enumerate() {
        let row = c.as_array()?;
        if row.len() != 4 {
            return None;
        }
        for (ri, v) in row.iter().enumerate() {
            arr[ci][ri] = v.as_f64()? as f32;
        }
    }
    Some(Mat4::from_cols_array_2d(&arr))
}

/// Build a `Mat4` from optional `model` matrix or `position` / `rotation` / `scale` props.
pub fn build_transform_3d(props: &Map<String, JsonValue>) -> Mat4 {
    if let Some(m) = parse_mat4(props.get("model")) {
        return m;
    }
    let pos = parse_vec3(props.get("position"), Vec3::ZERO);
    let rot = parse_vec3(props.get("rotation"), Vec3::ZERO);
    let scl = parse_vec3(props.get("scale"), Vec3::ONE);
    Mat4::from_translation(pos)
        * Mat4::from_euler(EulerRot::YXZ, rot.y, rot.x, rot.z)
        * Mat4::from_scale(scl)
}

/// Parse `Camera3DSpec` JSON object into `vmotion_core::Camera3D`.
pub fn parse_camera_3d(val: &JsonValue) -> Camera3D {
    let mut cam = Camera3D::default();
    let Some(obj) = val.as_object() else {
        return cam;
    };
    cam.eye = parse_vec3(obj.get("eye"), cam.eye);
    cam.target = parse_vec3(obj.get("target"), cam.target);
    cam.up = parse_vec3(obj.get("up"), cam.up);
    cam.fov_y_deg = prop_f32_any(obj, &["fovYDeg", "fov_y_deg"], cam.fov_y_deg).clamp(10.0, 140.0);
    cam.near = prop_f32(obj, "near", cam.near).max(1e-4);
    cam.far = prop_f32(obj, "far", cam.far).max(cam.near + 1.0);
    let roll = prop_f32_any(obj, &["rollRad", "roll_rad"], 0.0);
    if roll.abs() > 1e-6 {
        cam = cam.with_roll(roll);
    }
    let dof = prop_f32_any(obj, &["dofAperture", "dof_aperture"], 0.0);
    if dof > 1e-4 {
        let focus = prop_f32_any(obj, &["focusDistance", "focus_distance"], 0.0);
        if focus > 0.0 {
            cam = cam.with_dof(dof, focus);
        } else {
            cam = cam.with_autofocus_dof(dof);
        }
    }
    cam
}

/// Build a procedural `RtMesh` from a `MeshGeneratorSpec` JSON object.
pub fn build_procedural_mesh(mesh_id: u64, spec: &Map<String, JsonValue>) -> RtMesh {
    let kind = prop_str(spec, "kind").unwrap_or("box");
    match kind {
        "uv_sphere" => RtMesh::uv_sphere(mesh_id, prop_f32(spec, "radius", 1.0), prop_u32(spec, "rings", 16), prop_u32(spec, "segs", 24)),
        "torus" => RtMesh::torus(mesh_id, prop_f32(spec, "major", 1.2), prop_f32(spec, "minor", 0.3), prop_u32(spec, "major_segs", 24), prop_u32(spec, "minor_segs", 16)),
        "plane_xz" => RtMesh::plane_xz(mesh_id, prop_f32(spec, "size_x", 4.0), prop_f32(spec, "size_z", 4.0)),
        "beveled_monolith" => RtMesh::beveled_monolith(mesh_id, parse_vec3(spec.get("half"), Vec3::splat(0.6)), prop_f32(spec, "bevel", 0.08)),
        "containment_canister" => RtMesh::containment_canister(mesh_id, prop_f32(spec, "radius", 0.45), prop_f32(spec, "height", 1.8), prop_u32(spec, "segs", 24)),
        "displaced_crater_terrain" => RtMesh::displaced_crater_terrain(
            mesh_id,
            prop_f32(spec, "size_x", 6.0),
            prop_f32(spec, "size_z", 6.0),
            prop_u32(spec, "grid_n", 24),
            prop_f32(spec, "height_scale", 0.8),
            prop_f32(spec, "crater_radius", 1.2),
            prop_f32(spec, "crater_depth", 0.6),
            prop_u32(spec, "seed", 42),
        ),
        "spline_piano_ribbon" => RtMesh::spline_piano_ribbon(mesh_id, prop_u32(spec, "key_count", 24), prop_f32(spec, "radius", 3.0), prop_f32(spec, "arc_rad", 2.4), prop_f32(spec, "rise_y", 1.2)),
        "crystal_octahedron" => RtMesh::crystal_octahedron(mesh_id, prop_f32(spec, "radius", 1.0), prop_f32(spec, "height", 1.6)),
        "gothic_arch" => RtMesh::gothic_arch(mesh_id, prop_f32(spec, "span", 2.0), prop_f32(spec, "pier_height", 2.5), prop_f32(spec, "apex_height", 2.0), prop_f32(spec, "thickness", 0.25), prop_f32(spec, "depth", 0.3), prop_u32(spec, "segs", 12)),
        "triangular_prism" => RtMesh::triangular_prism(mesh_id, prop_f32(spec, "radius", 1.0), prop_f32(spec, "height", 0.8)),
        "cut_diamond" => RtMesh::cut_diamond(mesh_id, prop_f32(spec, "radius", 1.0), prop_u32(spec, "facets", 16)),
        "glass_chalice" => RtMesh::glass_chalice(mesh_id, prop_f32(spec, "scale", 1.0), prop_u32(spec, "segs", 24)),
        "glass_lens" => RtMesh::glass_lens(mesh_id, prop_f32(spec, "radius", 1.0), prop_f32(spec, "thickness", 0.4), prop_u32(spec, "segs", 24)),
        _ => RtMesh::box_mesh(mesh_id, parse_vec3(spec.get("half"), Vec3::splat(0.5))),
    }
}

/// Parse `RasterMaterialSpec` JSON into `vmotion_core::MeshMaterial3D`.
pub fn parse_raster_material(val: Option<&JsonValue>) -> MeshMaterial3D {
    let Some(obj) = val.and_then(JsonValue::as_object) else {
        return MeshMaterial3D::default();
    };
    let mut mat = MeshMaterial3D::default();
    if let Some(bc) = obj.get("base_color").or_else(|| obj.get("baseColor")) {
        mat.base_color = parse_color_json(bc, HdrColor::WHITE).to_array();
    }
    mat.roughness = prop_f32(obj, "roughness", mat.roughness).clamp(0.04, 1.0);
    mat.metallic = prop_f32(obj, "metallic", mat.metallic).clamp(0.0, 1.0);
    mat.rim_strength = prop_f32_any(obj, &["rim_strength", "rimStrength"], mat.rim_strength);
    let em_str = prop_f32_any(obj, &["emissive_strength", "emissiveStrength"], 0.0);
    if em_str > 0.0 {
        mat.emissive = [mat.base_color[0], mat.base_color[1], mat.base_color[2], em_str];
    }
    if let Some(sh) = prop_str(obj, "shading") {
        mat.shading = match sh {
            "ClayMatte" | "clay" => MeshShadingMode::ClayMatte,
            "CelToon" | "cel" => MeshShadingMode::CelToon,
            "UnlitEmissive" | "emissive" => MeshShadingMode::UnlitEmissive,
            "TechBlueprint" | "blueprint" => MeshShadingMode::TechBlueprint,
            _ => MeshShadingMode::Pbr,
        };
    }
    mat.wireframe_overlay = prop_f32_any(obj, &["wireframe_overlay", "wireframeOverlay"], 0.0);
    if let Some(wc) = obj.get("wireframe_color").or_else(|| obj.get("wireframeColor")) {
        let c = parse_color_json(wc, HdrColor::BLACK);
        mat.wireframe_color = [c.r, c.g, c.b];
    }
    mat
}

/// Parse `LightSpec` JSON array into `Vec<SceneLight3D>`.
pub fn parse_lights(val: Option<&JsonValue>) -> Vec<SceneLight3D> {
    let Some(arr) = val.and_then(JsonValue::as_array) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let obj = item.as_object()?;
            let vec = parse_vec3(obj.get("vector"), Vec3::new(0.5, 0.8, 0.6));
            let color = obj
                .get("color")
                .map(|c| parse_color_json(c, HdrColor::WHITE))
                .unwrap_or(HdrColor::WHITE);
            let intensity = prop_f32(obj, "intensity", 2.0);
            let is_point = prop_bool(obj, "is_point", false) || prop_bool(obj, "isPoint", false);
            Some(if is_point {
                SceneLight3D::point(vec, color, intensity)
            } else {
                SceneLight3D::directional(vec, color, intensity)
            })
        })
        .collect()
}

/// Apply `<PostFX>` props and `passes` array onto `FramePlan` post-processing settings.
#[allow(clippy::too_many_arguments)]
pub fn apply_postfx_props(
    props: &Map<String, JsonValue>,
    project_dir: &Path,
    clear_color: &mut HdrColor,
    bloom: &mut BloomSettings,
    water: &mut WaterReflectionSettings,
    pv_stylize: &mut PvStylizeSettings,
    grade: &mut GradeSettings,
    custom_shaders: &mut Vec<CustomShaderPass>,
) {
    if let Some(cc) = props.get("clearColor").or_else(|| props.get("clear_color")) {
        *clear_color = parse_color_json(cc, *clear_color);
    }
    if let Some(b) = props.get("bloom").and_then(JsonValue::as_object) {
        apply_bloom_obj(b, bloom);
    }
    if let Some(w) = props.get("water").and_then(JsonValue::as_object) {
        apply_water_obj(w, water);
    }
    if let Some(ps) = props.get("pvStylize").and_then(JsonValue::as_object) {
        apply_pv_stylize_obj(ps, pv_stylize);
    }
    if let Some(c3) = props.get("color3Way").and_then(JsonValue::as_object) {
        apply_color3way_obj(c3, &mut grade.color_3way);
    }
    if let Some(ex) = props.get("exposure").and_then(JsonValue::as_f64) {
        grade.exposure = (ex as f32).max(0.05);
    }
    if let Some(vig) = props.get("vignette").and_then(JsonValue::as_f64) {
        grade.vignette = (vig as f32).clamp(0.0, 1.0);
    }
    if let Some(sc) = props.get("scanlines").and_then(JsonValue::as_f64) {
        grade.scanlines = (sc as f32).clamp(0.0, 1.0);
    }
    if let Some(ca) = props
        .get("chromaticAberrationPx")
        .or_else(|| props.get("chromatic_aberration_px"))
        .and_then(JsonValue::as_f64)
    {
        grade.chromatic_aberration_px = (ca as f32).max(0.0);
    }
    if let Some(lut_src) = prop_str(props, "lut") {
        let strength = prop_f32_any(props, &["lutStrength", "lut_strength"], 1.0);
        apply_lut_src(lut_src, strength, project_dir, grade);
    }

    if let Some(passes) = props.get("passes").and_then(JsonValue::as_array) {
        for (idx, pass) in passes.iter().enumerate() {
            let Some(obj) = pass.as_object() else {
                continue;
            };
            match prop_str(obj, "kind").unwrap_or("") {
                "hdr_bloom" => apply_bloom_obj(obj, bloom),
                "water_reflection" => apply_water_obj(obj, water),
                "crt_scanlines" => {
                    if let Some(op) = obj.get("opacity").and_then(JsonValue::as_f64) {
                        grade.scanlines = (op as f32).clamp(0.0, 1.0);
                    }
                    if let Some(ca) = obj.get("chromaticAberrationPx").and_then(JsonValue::as_f64) {
                        grade.chromatic_aberration_px = (ca as f32).max(0.0);
                    }
                    if let Some(v) = obj.get("vignette").and_then(JsonValue::as_f64) {
                        grade.vignette = (v as f32).clamp(0.0, 1.0);
                    }
                }
                "pv_stylize" => apply_pv_stylize_obj(obj, pv_stylize),
                "color_3way" => apply_color3way_obj(obj, &mut grade.color_3way),
                "lut_3d" => {
                    if let Some(src) = prop_str(obj, "src") {
                        apply_lut_src(src, prop_f32(obj, "strength", 1.0), project_dir, grade);
                    }
                }
                "custom_wgsl" => {
                    if let Some(wgsl) = prop_str(obj, "wgsl") {
                        let id = prop_str(obj, "id")
                            .map(str::to_owned)
                            .unwrap_or_else(|| format!("postfx-wgsl-{idx}"));
                        custom_shaders.push(CustomShaderPass {
                            id,
                            wgsl_source: wgsl.to_owned(),
                            uniforms: parse_shader_uniforms(obj.get("uniforms")),
                        });
                    }
                }
                _ => {}
            }
        }
    }
}

fn apply_bloom_obj(obj: &Map<String, JsonValue>, bloom: &mut BloomSettings) {
    bloom.enabled = prop_bool(obj, "enabled", true);
    bloom.threshold = prop_f32(obj, "threshold", bloom.threshold);
    bloom.soft_knee = prop_f32_any(obj, &["softKnee", "soft_knee"], bloom.soft_knee);
    bloom.intensity = prop_f32(obj, "intensity", bloom.intensity).max(0.0);
    bloom.mip_levels = prop_u32(
        obj,
        if obj.contains_key("mipLevels") { "mipLevels" } else { "mip_levels" },
        bloom.mip_levels,
    )
    .clamp(1, 5);
}

fn apply_water_obj(obj: &Map<String, JsonValue>, water: &mut WaterReflectionSettings) {
    water.enabled = prop_bool(obj, "enabled", true);
    water.horizon_y = prop_f32_any(obj, &["horizon", "horizonY", "horizon_y"], water.horizon_y);
    water.ripple_strength = prop_f32_any(obj, &["rippleStrength", "ripple_strength"], water.ripple_strength);
    water.ripple_frequency = prop_f32_any(obj, &["rippleFrequency", "ripple_frequency"], water.ripple_frequency);
    water.reflectivity = prop_f32(obj, "reflectivity", water.reflectivity);
}

fn apply_pv_stylize_obj(obj: &Map<String, JsonValue>, ps: &mut PvStylizeSettings) {
    ps.quadtree_strength = prop_f32(obj, "quadtree_strength", ps.quadtree_strength);
    ps.quadtree_max_block_px = prop_f32(obj, "quadtree_max_block_px", ps.quadtree_max_block_px);
    ps.quadtree_edge_threshold = prop_f32(obj, "quadtree_edge_threshold", ps.quadtree_edge_threshold);
    ps.quadtree_grid_opacity = prop_f32(obj, "quadtree_grid_opacity", ps.quadtree_grid_opacity);
    ps.halftone_strength = prop_f32(obj, "halftone_strength", ps.halftone_strength);
    ps.halftone_cell_px = prop_f32(obj, "halftone_cell_px", ps.halftone_cell_px);
    ps.halftone_angle_rad = prop_f32(obj, "halftone_angle_rad", ps.halftone_angle_rad);
    ps.radial_blur_strength = prop_f32(obj, "radial_blur_strength", ps.radial_blur_strength);
    ps.film_grain = prop_f32(obj, "film_grain", ps.film_grain);
    ps.halation_strength = prop_f32(obj, "halation_strength", ps.halation_strength);
}

fn apply_color3way_obj(obj: &Map<String, JsonValue>, c3: &mut ColorGrade3Way) {
    if obj.contains_key("lift") {
        c3.lift = parse_vec3(obj.get("lift"), Vec3::from(c3.lift)).to_array();
    }
    if obj.contains_key("gamma") {
        c3.gamma = parse_vec3(obj.get("gamma"), Vec3::from(c3.gamma)).to_array();
    }
    if obj.contains_key("gain") {
        c3.gain = parse_vec3(obj.get("gain"), Vec3::from(c3.gain)).to_array();
    }
    c3.contrast = prop_f32(obj, "contrast", c3.contrast);
    c3.saturation = prop_f32(obj, "saturation", c3.saturation);
    c3.temperature = prop_f32(obj, "temperature", c3.temperature);
    c3.tint = prop_f32(obj, "tint", c3.tint);
}

fn apply_lut_src(src: &str, strength: f32, project_dir: &Path, grade: &mut GradeSettings) {
    let lut_id = deterministic_u64_id("lut", src);
    let s = strength.clamp(0.0, 1.0);
    if src == "builtin:cyber_teal_orange" {
        grade.lut_3d = Some(generate_cyber_teal_orange_lut(lut_id, 17, s));
    } else {
        let path = project_dir.join(src);
        if let Ok(lut) = load_cube_lut_file(&path, lut_id, s) {
            grade.lut_3d = Some(lut);
        }
    }
}

/// Pack shader uniforms (array of Vec4s or named map of scalars/vectors) into `[[f32; 4]; 16]`.
pub fn parse_shader_uniforms(val: Option<&JsonValue>) -> [[f32; 4]; 16] {
    let mut out = [[0.0f32; 4]; 16];
    let Some(v) = val else {
        return out;
    };
    if let Some(arr) = v.as_array() {
        for (i, slot) in arr.iter().take(16).enumerate() {
            out[i] = parse_vec4(Some(slot), [0.0; 4]);
        }
    } else if let Some(obj) = v.as_object() {
        let mut keys: Vec<&String> = obj.keys().collect();
        keys.sort();
        for (i, k) in keys.into_iter().take(16).enumerate() {
            if let Some(entry) = obj.get(k) {
                if let Some(num) = entry.as_f64() {
                    out[i][0] = num as f32;
                } else {
                    out[i] = parse_vec4(Some(entry), [0.0; 4]);
                }
            }
        }
    }
    out
}

/// Parse `<VideoClip>` NLE keying / masking / grading props into an optional `NleClipEffect`.
pub fn parse_nle_clip_effect(props: &Map<String, JsonValue>) -> Option<NleClipEffect> {
    let mut effect = NleClipEffect {
        opacity: prop_f32(props, "opacity", 1.0).clamp(0.0, 1.0),
        ..Default::default()
    };

    if let Some(ck) = props.get("chromaKey").or_else(|| props.get("chroma_key")).and_then(JsonValue::as_object) {
        let kc = ck
            .get("key_color")
            .or_else(|| ck.get("keyColor"))
            .map(|v| parse_color_json(v, HdrColor::new(0.0, 0.8, 0.15, 1.0)))
            .unwrap_or(HdrColor::new(0.0, 0.8, 0.15, 1.0));
        effect.chroma_key = ChromaKeySettings {
            enabled: prop_bool(ck, "enabled", true),
            key_color: [kc.r, kc.g, kc.b],
            similarity: prop_f32(ck, "similarity", 0.32),
            smoothness: prop_f32(ck, "smoothness", 0.10),
            spill_suppress: prop_f32_any(ck, &["spill_suppress", "spillSuppress"], 0.55),
            edge_shrink: prop_f32_any(ck, &["edge_choke", "edge_shrink"], 0.0),
        };
    }

    if let Some(mk) = props.get("mask").and_then(JsonValue::as_object)
        && prop_bool(mk, "enabled", true)
    {
        let shape = match prop_str(mk, "shape").unwrap_or("rect") {
            "ellipse" => VectorMaskShape::Ellipse,
            "rect" | "polygon" => VectorMaskShape::Rect,
            _ => VectorMaskShape::None,
        };
        let center = parse_vec4(mk.get("center"), [0.5, 0.5, 0.0, 0.0]);
        let size = parse_vec4(mk.get("size"), [0.8, 0.8, 0.0, 0.0]);
        effect.mask = VectorMaskSettings {
            shape,
            center: [center[0], center[1]],
            size: [size[0], size[1]],
            corner_radius: prop_f32_any(mk, &["corner_radius", "cornerRadius"], 0.0),
            rotation_rad: prop_f32_any(mk, &["rotation_rad", "rotationRad"], 0.0),
            feather: prop_f32(mk, "feather", 0.02),
            invert: prop_bool(mk, "invert", false),
        };
    }

    if let Some(gr) = props.get("grade").and_then(JsonValue::as_object) {
        if let Some(curves) = gr.get("curves").and_then(JsonValue::as_object) {
            let sample = |k: &str| -> [f32; 256] {
                let knots: Vec<(f32, f32)> = curves
                    .get(k)
                    .and_then(JsonValue::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|p| {
                                let pair = p.as_array()?;
                                Some((pair.first()?.as_f64()? as f32, pair.get(1)?.as_f64()? as f32))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                CurveLut256::sample_knots(&knots)
            };
            effect.curves = CurveLut256 {
                enabled: true,
                luma: sample("luma"),
                red: sample("red"),
                green: sample("green"),
                blue: sample("blue"),
            };
        }
        if let Some(hsl) = gr
            .get("hsl_qualifier")
            .or_else(|| gr.get("hslQualifier"))
            .and_then(JsonValue::as_object)
        {
            effect.hsl_qualifier = HslQualifierSettings {
                enabled: prop_bool(hsl, "enabled", true),
                hue_center: (prop_f32_any(hsl, &["hue_center_deg", "hueCenterDeg"], 0.0) / 360.0).rem_euclid(1.0),
                hue_width: (prop_f32_any(hsl, &["hue_width_deg", "hueWidthDeg"], 30.0) / 360.0).clamp(0.0, 0.5),
                softness: (prop_f32_any(hsl, &["hue_softness_deg", "hueSoftnessDeg"], 15.0) / 360.0).clamp(0.0, 0.3),
                hue_shift: prop_f32_any(hsl, &["shift_hue_deg", "shiftHueDeg"], 0.0) / 360.0,
                sat_scale: prop_f32_any(hsl, &["scale_saturation", "scaleSaturation"], 1.0),
                luma_offset: prop_f32_any(hsl, &["scale_luma", "scaleLuma"], 1.0) - 1.0,
                ..Default::default()
            };
        }
    }

    effect.is_active().then_some(effect)
}
