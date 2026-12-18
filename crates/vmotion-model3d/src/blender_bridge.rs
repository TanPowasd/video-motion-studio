//! One-click Blender 4.x Python studio import bridge (`import_to_blender.py`).
//!
//! Generates a clean, self-contained Blender Python script that imports the `.glb` asset,
//! configures Cycles or EEVEE Next with AgX color management, builds studio lighting and
//! world environment shading, activates the exported camera, and configures timeline playback.

use crate::schema::{BlenderExportOptions, Model3DSpec, sanitize_finite};
use std::fmt::Write as _;

/// Generate a Blender 4.x Python import & studio setup script for `glb_filename` and `spec`.
pub fn generate_blender_import_script(glb_filename: &str, spec: &Model3DSpec) -> String {
    let opts = BlenderExportOptions {
        glb_path: glb_filename.to_owned(),
        render_engine: "CYCLES".to_owned(),
        hdri_path: None,
        fps: 60,
    };
    generate_blender_import_script_with_options(spec, &opts)
}

/// Generate a Blender 4.x Python import script using explicit `BlenderExportOptions`.
pub fn generate_blender_import_script_with_options(
    spec: &Model3DSpec,
    options: &BlenderExportOptions,
) -> String {
    let fps = options.fps.clamp(12, 120);
    let max_dur = spec
        .animations
        .iter()
        .map(|a| a.duration_sec)
        .fold(2.0_f64, f64::max);
    let frame_end = ((max_dur * f64::from(fps)).round() as u32).max(1);
    let engine = match options.render_engine.as_str() {
        "BLENDER_EEVEE_NEXT" | "EEVEE" => "BLENDER_EEVEE_NEXT",
        _ => "CYCLES",
    };

    let glb_escaped = escape_py_str(&options.glb_path);
    let model_name_escaped = escape_py_str(&spec.name);

    let mut py = String::with_capacity(2048);
    let _ = writeln!(py, "\"\"\"Vmotion v2 Blender 4.x Studio Import Script for {model_name_escaped}.\"\"\"");
    let _ = writeln!(py, "import math");
    let _ = writeln!(py, "import os");
    let _ = writeln!(py, "import bpy");
    let _ = writeln!(py, "from mathutils import Vector");
    let _ = writeln!(py);
    let _ = writeln!(py, "def resolve_path(rel_or_abs: str) -> str:");
    let _ = writeln!(py, "    if os.path.isabs(rel_or_abs):");
    let _ = writeln!(py, "        return rel_or_abs");
    let _ = writeln!(py, "    base = os.path.dirname(os.path.abspath(__file__)) if '__file__' in globals() else os.getcwd()");
    let _ = writeln!(py, "    return os.path.normpath(os.path.join(base, rel_or_abs))");
    let _ = writeln!(py);
    let _ = writeln!(py, "def setup_scene():");
    let _ = writeln!(py, "    bpy.ops.wm.read_factory_settings(use_empty=True)");
    let _ = writeln!(py, "    scene = bpy.context.scene");
    let _ = writeln!(py, "    scene.render.engine = '{engine}'");
    let _ = writeln!(py, "    if scene.render.engine == 'CYCLES':");
    let _ = writeln!(py, "        scene.cycles.samples = 64");
    let _ = writeln!(py, "        scene.cycles.use_denoising = True");
    let _ = writeln!(py, "    scene.view_settings.view_transform = 'AgX'");
    let _ = writeln!(py, "    scene.render.fps = {fps}");
    let _ = writeln!(py, "    scene.frame_start = 1");
    let _ = writeln!(py, "    scene.frame_end = {frame_end}");
    let _ = writeln!(py);
    let _ = writeln!(py, "    # Import lossless glTF 2.0 binary (.glb)");
    let _ = writeln!(py, "    glb_path = resolve_path('{glb_escaped}')");
    let _ = writeln!(py, "    bpy.ops.import_scene.gltf(filepath=glb_path)");
    let _ = writeln!(py);
    let _ = writeln!(py, "    # Configure world shader");
    let _ = writeln!(py, "    world = bpy.data.worlds.new('{model_name_escaped}_World')");
    let _ = writeln!(py, "    scene.world = world");
    let _ = writeln!(py, "    world.use_nodes = True");
    let _ = writeln!(py, "    nt = world.node_tree");
    let _ = writeln!(py, "    bg = nt.nodes.get('Background')");
    let _ = writeln!(py, "    if bg is not None:");
    let _ = writeln!(py, "        bg.inputs[0].default_value = (0.04, 0.05, 0.07, 1.0)");
    let _ = writeln!(py, "        bg.inputs[1].default_value = 0.85");
    if let Some(hdri) = &options.hdri_path {
        let hdri_escaped = escape_py_str(hdri);
        let _ = writeln!(py, "        env = nt.nodes.new(type='ShaderNodeTexEnvironment')");
        let _ = writeln!(py, "        env.image = bpy.data.images.load(resolve_path('{hdri_escaped}'))");
        let _ = writeln!(py, "        nt.links.new(env.outputs['Color'], bg.inputs['Color'])");
    }
    let _ = writeln!(py);
    let _ = writeln!(py, "    # Configure studio lights (converted from Vmotion Y-up to Blender Z-up)");

    if spec.lights.is_empty() {
        emit_light_py(&mut py, "Studio_Key", false, [0.55, 0.85, 0.65], [1.0, 0.97, 0.92], 3.0);
        emit_light_py(&mut py, "Studio_Rim", false, [-0.7, 0.4, -0.5], [0.6, 0.85, 1.0], 1.5);
    } else {
        for (i, lt) in spec.lights.iter().enumerate() {
            let c = lt.color.to_hdr();
            emit_light_py(
                &mut py,
                &format!("Vmotion_Light_{i}"),
                lt.is_point,
                lt.vector,
                [c.r.clamp(0.0, 1.0), c.g.clamp(0.0, 1.0), c.b.clamp(0.0, 1.0)],
                sanitize_finite(lt.intensity, 2.0).max(0.0),
            );
        }
    }

    let _ = writeln!(py);
    let _ = writeln!(py, "    # Activate first imported glTF camera (or create default studio camera)");
    let _ = writeln!(py, "    cams = [obj for obj in scene.objects if obj.type == 'CAMERA']");
    let _ = writeln!(py, "    if cams:");
    let _ = writeln!(py, "        scene.camera = cams[0]");
    let _ = writeln!(py, "    else:");
    let _ = writeln!(py, "        cam_data = bpy.data.cameras.new('Vmotion_Camera')");
    let _ = writeln!(py, "        cam_obj = bpy.data.objects.new('Vmotion_Camera', cam_data)");
    let _ = writeln!(py, "        scene.collection.objects.link(cam_obj)");
    let _ = writeln!(py, "        cam_obj.location = (2.2, -3.2, 1.6)");
    let _ = writeln!(py, "        direction = Vector((0.0, 0.0, 1.0)) - cam_obj.location");
    let _ = writeln!(py, "        cam_obj.rotation_euler = direction.to_track_quat('-Z', 'Y').to_euler()");
    let _ = writeln!(py, "        scene.camera = cam_obj");
    let _ = writeln!(py);
    let _ = writeln!(py, "if __name__ == '__main__':");
    let _ = writeln!(py, "    setup_scene()");
    py
}

fn emit_light_py(
    py: &mut String,
    name: &str,
    is_point: bool,
    vec_yup: [f32; 3],
    color: [f32; 3],
    intensity: f32,
) {
    // Vmotion right-handed Y-up (x, y, z) -> Blender right-handed Z-up (x, -z, y)
    let bx = sanitize_finite(vec_yup[0], 0.5);
    let by = -sanitize_finite(vec_yup[2], 0.5);
    let bz = sanitize_finite(vec_yup[1], 0.8);
    let kind = if is_point { "POINT" } else { "SUN" };
    let energy = if is_point {
        intensity * 60.0
    } else {
        intensity * 1.4
    };
    let _ = writeln!(py, "    ld = bpy.data.lights.new(name='{name}', type='{kind}')");
    let _ = writeln!(
        py,
        "    ld.color = ({:.4}, {:.4}, {:.4})",
        color[0], color[1], color[2]
    );
    let _ = writeln!(py, "    ld.energy = {:.3}", energy);
    let _ = writeln!(py, "    lo = bpy.data.objects.new(name='{name}', object_data=ld)");
    let _ = writeln!(py, "    scene.collection.objects.link(lo)");
    if is_point {
        let _ = writeln!(py, "    lo.location = ({bx:.4}, {by:.4}, {bz:.4})");
    } else {
        let _ = writeln!(py, "    lo.location = ({:.4}, {:.4}, {:.4})", bx * 4.0, by * 4.0, bz * 4.0);
        let _ = writeln!(
            py,
            "    lo.rotation_euler = Vector(({:.4}, {:.4}, {:.4})).to_track_quat('-Z', 'Y').to_euler()",
            -bx, -by, -bz
        );
    }
}

fn escape_py_str(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\'', "\\'")
}
