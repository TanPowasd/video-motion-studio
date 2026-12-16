//! Runtime preparation and deterministic frame evaluation helpers for the Layer 1
//! creative engines integrated into `PreparedProject`:
//! - `vmotion-music` (`MusicSongSpec` / `.mid` synthesis & `MusicTriggerTrack`)
//! - `vmotion-model3d` (`CompiledModel3D` GPU-skinned `RasterScene3D` merging)
//! - `vmotion-nle` (`NleSequenceSpec` media pool preloading, audio compilation, transitions,
//!   video/image layers, `NleClipEffect` passes, adjustment layers, and karaoke subtitles).

use crate::error::ProjectError;
use crate::schema::{ColorSpec, LayerKindSpec, LightSpec, ProjectSpec};
use crate::validate::{
    load_model3d_file, load_music_song_file, load_nle_sequence_file, resolve_asset_path,
};
use glam::{EulerRot, Mat4, Vec3};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use vmotion_assets::{
    TextAlign, TextEngine, TextStyle, TypographyOptions, generate_cyber_teal_orange_lut,
    load_cube_lut_file, load_image_file,
};
use vmotion_audio::{AudioClip, AudioMixer, AudioTrack};
use vmotion_core::{
    AudioGpuFrame, BlendMode, ColorGrade3Way, CustomShaderPass, GlyphBitmap, GradeSettings,
    HdrColor, ImageAsset, ImageQuad2D, Lut3D, NleClipEffect, RasterScene3D, Rational,
    SceneLight3D, TextGlyphInstance, TransitionSpec,
};
use vmotion_media::VideoClipDecoder;
use vmotion_model3d::{CompiledModel3D, compile_model3d, to_raster_scene_3d_with_transform};
use vmotion_music::{MusicTriggerTrack, render_song_with_fps};
use vmotion_nle::{MediaKind, NleSequenceSpec, SubtitleAlign, compile_audio_clips, evaluate_nle_frame};

/// Pre-loaded media cache owned by an active `NleSequence` layer.
pub(crate) struct PreparedNleLayer {
    pub(crate) seq: NleSequenceSpec,
    pub(crate) images: HashMap<String, (u64, ImageAsset)>,
    pub(crate) videos: HashMap<String, (u64, VideoClipDecoder)>,
    pub(crate) luts: HashMap<String, Lut3D>,
}

/// Pre-compiled `Model3D` layer runtime with a deterministic non-colliding mesh ID base.
pub(crate) struct PreparedModel3DLayer {
    pub(crate) mesh_id_base: u64,
    pub(crate) compiled: CompiledModel3D,
}

/// Prepare optional `audio.music_song` or `audio.music_file`, returning `MusicTriggerTrack` and
/// whether a music track was added to `mixer`.
pub(crate) fn prepare_music_track(
    spec: &ProjectSpec,
    base_dir: &Path,
    fps: Rational,
    mixer: &mut AudioMixer,
) -> Result<(Option<MusicTriggerTrack>, bool), ProjectError> {
    let song_opt = if let Some(song) = &spec.audio.music_song {
        Some(song.clone())
    } else if let Some(mf) = &spec.audio.music_file {
        let p = resolve_asset_path(base_dir, mf);
        Some(load_music_song_file(&p)?)
    } else {
        None
    };

    let Some(song) = song_opt else {
        return Ok((None, false));
    };

    let rendered = render_song_with_fps(&song, base_dir, 48_000, fps)?;
    mixer.add_clip(AudioClip::new(rendered.master, 0.0).with_fades(0.005, 0.05));
    Ok((Some(rendered.triggers), true))
}

/// Compile every `LayerKindSpec::Model3D` layer once during `PreparedProject::prepare()`.
pub(crate) fn prepare_model3d_layers(
    spec: &ProjectSpec,
    base_dir: &Path,
) -> Result<HashMap<String, PreparedModel3DLayer>, ProjectError> {
    let mut out = HashMap::new();
    for (idx, layer) in spec.tracks.iter().enumerate() {
        if let LayerKindSpec::Model3D {
            model_id,
            spec: inline_spec,
            ..
        } = &layer.kind
        {
            let resolved_spec = if let Some(inline) = inline_spec {
                (**inline).clone()
            } else if let Some(mid) = model_id {
                let raw = spec.assets.models_3d.get(mid).ok_or_else(|| {
                    ProjectError::Validation(format!(
                        "unknown model_id `{mid}` in assets.models_3d"
                    ))
                })?;
                load_model3d_file(resolve_asset_path(base_dir, raw))?
            } else {
                return Err(ProjectError::Validation(format!(
                    "model_3d layer `{}` requires `model_id` or `spec`",
                    layer.id
                )));
            };

            let compiled = compile_model3d(&resolved_spec)?;
            let mesh_id_base = 100_000 + (idx as u64) * 10_000;
            out.insert(
                layer.id.clone(),
                PreparedModel3DLayer {
                    mesh_id_base,
                    compiled,
                },
            );
        }
    }
    Ok(out)
}

/// Prepare every `LayerKindSpec::NleSequence` layer: load external/inline specs, open video/image/LUT
/// media pool items (including nested compound clips), and mix NLE audio clips into `mixer`.
pub(crate) fn prepare_nle_layers(
    spec: &ProjectSpec,
    base_dir: &Path,
    mixer: &mut AudioMixer,
) -> Result<(HashMap<String, PreparedNleLayer>, bool), ProjectError> {
    let mut out = HashMap::new();
    let mut added_audio = false;
    let mut audio_cache: HashMap<String, AudioTrack> = HashMap::new();
    let mut next_asset_id: u64 = 70_000;

    for layer in &spec.tracks {
        if let LayerKindSpec::NleSequence {
            sequence_id,
            spec: inline_spec,
            time_offset_sec,
        } = &layer.kind
        {
            let seq = if let Some(inline) = inline_spec {
                (**inline).clone()
            } else if let Some(sid) = sequence_id {
                let raw = spec.assets.nle_sequences.get(sid).ok_or_else(|| {
                    ProjectError::Validation(format!(
                        "unknown sequence_id `{sid}` in assets.nle_sequences"
                    ))
                })?;
                load_nle_sequence_file(resolve_asset_path(base_dir, raw))?
            } else {
                return Err(ProjectError::Validation(format!(
                    "nle_sequence layer `{}` requires `sequence_id` or `spec`",
                    layer.id
                )));
            };

            let mut images = HashMap::new();
            let mut videos = HashMap::new();
            let mut luts = HashMap::new();
            preload_nle_media_recursive(
                &seq,
                base_dir,
                (spec.width, spec.height),
                &mut next_asset_id,
                &mut images,
                &mut videos,
                &mut luts,
            )?;

            // Ensure builtin LUT is available if referenced by any clip or adjustment layer.
            if !luts.contains_key("builtin:cyber_teal_orange") {
                next_asset_id += 1;
                luts.insert(
                    "builtin:cyber_teal_orange".to_owned(),
                    generate_cyber_teal_orange_lut(next_asset_id, 17, 1.0),
                );
            }

            // Compile NLE audio tracks into the shared project AudioMixer.
            let compiled_audio = compile_audio_clips(&seq)?;
            for ac in compiled_audio {
                let abs_path = resolve_asset_path(base_dir, &ac.media_path);
                let cache_key = abs_path.to_string_lossy().to_string();
                let base_track = if let Some(existing) = audio_cache.get(&cache_key) {
                    existing.clone()
                } else {
                    let decoded = AudioTrack::from_file(&abs_path)?;
                    audio_cache.insert(cache_key, decoded.clone());
                    decoded
                };
                let panned = apply_stereo_pan(&base_track, ac.pan);
                let placement_start = layer.start_sec + ac.timeline_start_sec - *time_offset_sec;
                let (timeline_start, source_in, duration) = if placement_start < 0.0 {
                    let trim = -placement_start;
                    if trim >= ac.duration_sec {
                        continue;
                    }
                    (0.0, ac.source_in_sec + trim, ac.duration_sec - trim)
                } else {
                    (placement_start, ac.source_in_sec, ac.duration_sec)
                };
                let mut clip = AudioClip::new(panned, timeline_start)
                    .with_gain_db(ac.gain_db)
                    .with_fades(ac.fade_in_sec, ac.fade_out_sec);
                clip.source_in_sec = source_in.max(0.0);
                clip.duration_sec = Some(duration);
                if ac.is_voiceover {
                    clip = clip.as_voiceover();
                }
                mixer.add_clip(clip);
                added_audio = true;
            }

            out.insert(
                layer.id.clone(),
                PreparedNleLayer {
                    seq,
                    images,
                    videos,
                    luts,
                },
            );
        }
    }

    Ok((out, added_audio))
}

fn preload_nle_media_recursive(
    seq: &NleSequenceSpec,
    base_dir: &Path,
    target_size: (u32, u32),
    next_asset_id: &mut u64,
    images: &mut HashMap<String, (u64, ImageAsset)>,
    videos: &mut HashMap<String, (u64, VideoClipDecoder)>,
    luts: &mut HashMap<String, Lut3D>,
) -> Result<(), ProjectError> {
    // Deterministic sorted iteration over media_pool
    let sorted: BTreeMap<&String, &vmotion_nle::MediaPoolItem> = seq.media_pool.iter().collect();
    for item in sorted.values() {
        let playback_path = vmotion_nle::resolve_playback_media_path(item, seq.use_proxies);
        let key = playback_path.to_owned();
        match item.kind {
            MediaKind::Image => {
                if let std::collections::hash_map::Entry::Vacant(e) = images.entry(key) {
                    let abs = resolve_asset_path(base_dir, playback_path);
                    *next_asset_id += 1;
                    let asset = load_image_file(&abs, *next_asset_id)?;
                    e.insert((*next_asset_id, asset));
                }
            }
            MediaKind::Video => {
                if let std::collections::hash_map::Entry::Vacant(e) = videos.entry(key) {
                    let abs = resolve_asset_path(base_dir, playback_path);
                    *next_asset_id += 1;
                    let dec = VideoClipDecoder::open(&abs, Some(target_size))?;
                    e.insert((*next_asset_id, dec));
                }
            }
            MediaKind::Lut => {
                if let std::collections::hash_map::Entry::Vacant(e) = luts.entry(key) {
                    *next_asset_id += 1;
                    let lut = if playback_path == "builtin:cyber_teal_orange" {
                        generate_cyber_teal_orange_lut(*next_asset_id, 17, 1.0)
                    } else {
                        let abs = resolve_asset_path(base_dir, playback_path);
                        load_cube_lut_file(&abs, *next_asset_id, 1.0)?
                    };
                    e.insert(lut);
                }
            }
            MediaKind::Audio => {}
        }
    }

    let mut comp_keys: Vec<&String> = seq.compound_clips.keys().collect();
    comp_keys.sort();
    for ck in comp_keys {
        if let Some(sub) = seq.compound_clips.get(ck) {
            preload_nle_media_recursive(
                sub,
                base_dir,
                target_size,
                next_asset_id,
                images,
                videos,
                luts,
            )?;
        }
    }
    Ok(())
}

/// Evaluate a prepared `LayerKindSpec::Model3D` layer and merge its posed, GPU-skinned
/// meshes, skin data, bone matrices, batches, and lighting cleanly into `raster_3d`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn evaluate_model3d_layer(
    prepared: &PreparedModel3DLayer,
    clip: Option<&str>,
    model_time_sec: f64,
    pos: Vec3,
    rot: Vec3,
    scl: Vec3,
    lights: &[LightSpec],
    ambient_sky: Option<[f32; 3]>,
    ambient_ground: Option<[f32; 3]>,
    fog_density: f32,
    fog_color: &ColorSpec,
    fog_start: f32,
    raster_3d: &mut Option<RasterScene3D>,
) {
    let world_transform = Mat4::from_translation(pos)
        * Mat4::from_euler(EulerRot::YXZ, rot.y, rot.x, rot.z)
        * Mat4::from_scale(scl);

    let sub = to_raster_scene_3d_with_transform(
        &prepared.compiled,
        clip,
        model_time_sec.max(0.0),
        world_transform,
        None,
    );

    let scene = raster_3d.get_or_insert_with(RasterScene3D::default);
    let mat_base = scene.materials.len() as u32;
    let bone_base = scene.bone_matrices.len() as u32;
    let id_base = prepared.mesh_id_base;

    scene.materials.extend(sub.materials);
    scene.bone_matrices.extend(sub.bone_matrices);

    for mut mesh in sub.meshes {
        mesh.id = mesh.id.wrapping_add(id_base);
        if !scene.meshes.iter().any(|m| m.id == mesh.id) {
            scene.meshes.push(mesh);
        }
    }
    for mut skin in sub.skin_meshes {
        skin.mesh_id = skin.mesh_id.wrapping_add(id_base);
        if !scene.skin_meshes.iter().any(|s| s.mesh_id == skin.mesh_id) {
            scene.skin_meshes.push(skin);
        }
    }
    for mut batch in sub.batches {
        batch.mesh_id = batch.mesh_id.wrapping_add(id_base);
        for inst in &mut batch.instances {
            inst.material_index += mat_base;
            if let Some(off) = &mut inst.skin_palette_offset {
                *off += bone_base;
            }
        }
        scene.batches.push(batch);
    }

    if !lights.is_empty() {
        scene.lights = lights
            .iter()
            .map(|l| {
                if l.is_point {
                    SceneLight3D::point(Vec3::from(l.vector), l.color.to_hdr(), l.intensity)
                } else {
                    SceneLight3D::directional(Vec3::from(l.vector), l.color.to_hdr(), l.intensity)
                }
            })
            .collect();
    } else if scene.lights.is_empty() && !sub.lights.is_empty() {
        scene.lights = sub.lights;
    }

    if let Some(sky) = ambient_sky {
        scene.ambient_sky = sky;
    }
    if let Some(gnd) = ambient_ground {
        scene.ambient_ground = gnd;
    }
    if fog_density > 0.0 {
        let fc = fog_color.to_hdr();
        scene.fog_density = fog_density;
        scene.fog_color = [fc.r, fc.g, fc.b];
        scene.fog_start = fog_start;
    }
}

/// Output buffers populated during evaluation of a `LayerKindSpec::NleSequence` layer.
pub(crate) struct NleEvalOutputs<'a> {
    pub(crate) images: &'a mut Vec<ImageAsset>,
    pub(crate) image_quads: &'a mut Vec<ImageQuad2D>,
    pub(crate) transition: &'a mut Option<TransitionSpec>,
    pub(crate) nle_effects: &'a mut Vec<NleClipEffect>,
    pub(crate) custom_shaders: &'a mut Vec<CustomShaderPass>,
    pub(crate) grade: &'a mut GradeSettings,
    pub(crate) glyph_bitmaps: &'a mut Vec<GlyphBitmap>,
    pub(crate) text_glyphs: &'a mut Vec<TextGlyphInstance>,
}

/// Evaluate a prepared `LayerKindSpec::NleSequence` layer at `nle_time_sec`, emitting
/// decoded frames, GPU transitions, `NleClipEffect` passes, adjustment layers, and karaoke subtitles.
#[allow(clippy::too_many_arguments)]
pub(crate) fn evaluate_nle_layer(
    prepared: &PreparedNleLayer,
    nle_time_sec: f64,
    canvas_w: f32,
    canvas_h: f32,
    sx: f32,
    sy: f32,
    ui: f32,
    audio: &AudioGpuFrame,
    project_luts: &HashMap<String, Lut3D>,
    text_engine: &TextEngine,
    out: &mut NleEvalOutputs<'_>,
) {
    let Ok(eval) = evaluate_nle_frame(&prepared.seq, nle_time_sec.max(0.0)) else {
        return;
    };

    // 1. Resolve primary active cut transition (if any)
    let mut transition_covered: Option<(String, String, String)> = None;
    if let Some(tr) = eval.transitions.first() {
        let from_img = tr.from_media_path.as_deref().and_then(|p| {
            resolve_nle_media_frame(prepared, p, tr.from_source_time_sec, 0, out.images)
        });
        let to_img = tr.to_media_path.as_deref().and_then(|p| {
            resolve_nle_media_frame(prepared, p, tr.to_source_time_sec, 1 << 48, out.images)
        });
        if let (Some(a), Some(b)) = (from_img, to_img) {
            *out.transition = Some(TransitionSpec {
                kind: tr.kind,
                progress: tr.progress,
                intensity: tr.intensity,
                angle_rad: tr.angle_rad,
                from_image_id: a,
                to_image_id: b,
            });
            transition_covered = Some((
                tr.track_id.clone(),
                tr.from_clip_id.clone(),
                tr.to_clip_id.clone(),
            ));
        }
    }

    // 2. Video layers bottom-to-top (V1..Vn)
    for (slot_idx, vl) in eval.video_layers.iter().enumerate() {
        if let Some((ref tr_track, ref from_id, ref to_id)) = transition_covered
            && vl.track_id == *tr_track
            && (vl.clip_id == *from_id || vl.clip_id == *to_id)
        {
            continue;
        }
        let Some(media_path) = vl.media_path.as_deref() else {
            continue;
        };
        let slot_salt = ((slot_idx as u64) + 1) << 40;
        let Some(img_id) =
            resolve_nle_media_frame(prepared, media_path, vl.source_time_sec, slot_salt, out.images)
        else {
            continue;
        };

        if vl.grade != ColorGrade3Way::default() && vl.track_index == 0 {
            out.grade.color_3way = blend_grade_3way(out.grade.color_3way, vl.grade, vl.opacity);
        }
        if let Some(lp) = vl.lut_path.as_deref()
            && let Some(mut lut) = resolve_nle_lut(prepared, project_luts, lp)
        {
            lut.strength = (vl.lut_strength * vl.opacity).clamp(0.0, 1.0);
            out.grade.lut_3d = Some(lut);
        }

        if vl.effect.is_active() {
            let mut eff = vl.effect.clone();
            eff.source_image_id = Some(img_id);
            eff.opacity = vl.opacity.clamp(0.0, 1.0);
            out.nle_effects.push(eff);
        } else {
            let tf = vl.transform;
            let qw = canvas_w * tf.scale_x.max(0.01);
            let qh = canvas_h * tf.scale_y.max(0.01);
            let qx = canvas_w * tf.anchor_x - qw * tf.anchor_x + tf.x * sx;
            let qy = canvas_h * tf.anchor_y - qh * tf.anchor_y + tf.y * sy;
            let [cl, ct, cr, cb] = tf.crop_ltrb;
            let u0 = cl.clamp(0.0, 0.99);
            let v0 = ct.clamp(0.0, 0.99);
            let u1 = (1.0 - cr).clamp(u0 + 0.001, 1.0);
            let v1 = (1.0 - cb).clamp(v0 + 0.001, 1.0);

            let mut quad = ImageQuad2D::new(img_id, qx, qy, qw, qh)
                .with_tint(HdrColor::new(1.0, 1.0, 1.0, vl.opacity.clamp(0.0, 1.0)))
                .with_layer(if vl.track_index == 0 {
                    -10
                } else {
                    vl.track_index as i32
                });
            quad.uv_min = [u0, v0];
            quad.uv_max = [u1, v1];
            quad.blend = vl.blend;
            out.image_quads.push(quad);
        }
    }

    // 3. Adjustment layers (`ADJ1..ADJn`)
    for adj in &eval.adjustment_layers {
        if adj.opacity <= 1e-4 {
            continue;
        }
        if adj.grade != ColorGrade3Way::default() {
            out.grade.color_3way = blend_grade_3way(out.grade.color_3way, adj.grade, adj.opacity);
        }
        if let Some(lp) = adj.lut_path.as_deref()
            && let Some(mut lut) = resolve_nle_lut(prepared, project_luts, lp)
        {
            lut.strength = (adj.lut_strength * adj.opacity).clamp(0.0, 1.0);
            out.grade.lut_3d = Some(lut);
        }
        if adj.effect.is_active() {
            let mut eff = adj.effect.clone();
            eff.source_image_id = None;
            eff.opacity = (eff.opacity * adj.opacity).clamp(0.0, 1.0);
            out.nle_effects.push(eff);
        }
        if let Some(wgsl) = &adj.custom_shader_wgsl {
            let mut uniforms = [[0.0f32; 4]; 16];
            for (i, u) in adj.custom_shader_uniforms.iter().take(16).enumerate() {
                uniforms[i] = *u;
            }
            out.custom_shaders.push(CustomShaderPass {
                id: format!("nle_adj_{}_{}", adj.track_id, adj.clip_id),
                wgsl_source: wgsl.clone(),
                uniforms,
            });
        }
    }

    // 4. Subtitle & word-level karaoke tracks (`SUB1..SUBn`)
    let beat = audio.summary[3];
    for sub in &eval.subtitles {
        if sub.text.trim().is_empty() {
            continue;
        }
        let fs = (sub.style.font_size * ui).clamp(10.0, 220.0);
        let fam = text_engine.resolve_editorial_family(&sub.style.family);
        let align = match sub.style.align {
            SubtitleAlign::Left => TextAlign::Left,
            SubtitleAlign::Center => TextAlign::Center,
            SubtitleAlign::Right => TextAlign::Right,
        };
        let c = sub.style.color;
        let a = sub.style.accent_color;
        let oc = sub.style.outline_color;
        let main_col = HdrColor::new(c[0], c[1], c[2], c[3]);
        let accent_col = HdrColor::new(a[0], a[1], a[2], a[3]);
        let outline_col = HdrColor::new(oc[0], oc[1], oc[2], oc[3]);

        let box_x = canvas_w * 0.06;
        let box_w = canvas_w * 0.88;
        let box_h = fs * 2.4;
        let box_y = (canvas_h * sub.style.y_norm - fs * 0.6).clamp(8.0 * ui, (canvas_h - fs).max(8.0));

        let style = TextStyle {
            font_size: fs,
            line_height: fs * 1.2,
            family: fam,
            weight: sub.style.weight,
            align,
            color: main_col,
            shadow: Some((2.0 * ui, 2.5 * ui, HdrColor::new(0.0, 0.0, 0.0, 0.85))),
            glow: if !sub.words.is_empty() {
                Some((accent_col.emission(0.65), 2.0 * ui))
            } else {
                None
            },
            blend: BlendMode::Alpha,
        };

        if !sub.words.is_empty() {
            let karaoke_prog = if let Some(wi) = sub.active_word_index {
                ((wi as f32 + sub.active_word_progress) / sub.words.len() as f32).clamp(0.0, 1.0)
            } else {
                sub.progress
            };
            text_engine.layout_karaoke_text(
                &sub.text,
                box_x,
                box_y,
                box_w,
                box_h,
                &style,
                karaoke_prog,
                accent_col,
                (6.0 + beat * 4.0) * ui,
                out.glyph_bitmaps,
                out.text_glyphs,
            );
        } else {
            let opts = TypographyOptions {
                outline_px: sub.style.outline_px * ui,
                outline_color: if sub.style.outline_px > 0.05 {
                    Some(outline_col)
                } else {
                    None
                },
                ..Default::default()
            };
            text_engine.layout_editorial_text(
                &sub.text,
                box_x,
                box_y,
                box_w,
                box_h,
                &style,
                &opts,
                out.glyph_bitmaps,
                out.text_glyphs,
            );
        }
    }
}

fn resolve_nle_media_frame(
    prepared: &PreparedNleLayer,
    media_path: &str,
    source_time_sec: f64,
    id_salt: u64,
    out_images: &mut Vec<ImageAsset>,
) -> Option<u64> {
    if let Some((base_id, static_img)) = prepared.images.get(media_path) {
        let mut copy = static_img.clone();
        copy.id = base_id.wrapping_add(id_salt);
        let id = copy.id;
        out_images.push(copy);
        return Some(id);
    }
    if let Some((base_id, dec)) = prepared.videos.get(media_path) {
        let img_id = base_id.wrapping_add(id_salt);
        if let Ok(asset) = dec.decode_at_seconds(img_id, source_time_sec) {
            out_images.push(asset);
            return Some(img_id);
        }
    }
    None
}

fn resolve_nle_lut(
    prepared: &PreparedNleLayer,
    project_luts: &HashMap<String, Lut3D>,
    lut_path: &str,
) -> Option<Lut3D> {
    prepared
        .luts
        .get(lut_path)
        .or_else(|| project_luts.get(lut_path))
        .cloned()
}

fn blend_grade_3way(base: ColorGrade3Way, target: ColorGrade3Way, alpha: f32) -> ColorGrade3Way {
    let t = alpha.clamp(0.0, 1.0);
    let lerp = |a: f32, b: f32| a + (b - a) * t;
    ColorGrade3Way {
        lift: [
            lerp(base.lift[0], target.lift[0]),
            lerp(base.lift[1], target.lift[1]),
            lerp(base.lift[2], target.lift[2]),
        ],
        gamma: [
            lerp(base.gamma[0], target.gamma[0]),
            lerp(base.gamma[1], target.gamma[1]),
            lerp(base.gamma[2], target.gamma[2]),
        ],
        gain: [
            lerp(base.gain[0], target.gain[0]),
            lerp(base.gain[1], target.gain[1]),
            lerp(base.gain[2], target.gain[2]),
        ],
        contrast: lerp(base.contrast, target.contrast),
        saturation: lerp(base.saturation, target.saturation),
        temperature: lerp(base.temperature, target.temperature),
        tint: lerp(base.tint, target.tint),
    }
}

fn apply_stereo_pan(track: &AudioTrack, pan: f32) -> AudioTrack {
    if pan.abs() <= 1e-4 && track.channels == 2 {
        return track.clone();
    }
    let ch = usize::from(track.channels.max(1));
    let frames = track.num_frames();
    let angle = (pan.clamp(-1.0, 1.0) + 1.0) * std::f32::consts::FRAC_PI_4;
    let gain_l = angle.cos() * std::f32::consts::SQRT_2;
    let gain_r = angle.sin() * std::f32::consts::SQRT_2;
    let mut out = Vec::with_capacity(frames * 2);
    for f in 0..frames {
        let base = f * ch;
        let l = track.samples[base];
        let r = if ch >= 2 { track.samples[base + 1] } else { l };
        out.push(l * gain_l);
        out.push(r * gain_r);
    }
    AudioTrack {
        sample_rate: track.sample_rate,
        channels: 2,
        samples: out,
    }
}
