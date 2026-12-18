//! Deterministic Layer 3 runtime (`PreparedProject`) implementing `vmotion_core::SceneProducer`
//! directly from any validated `.vmotion.json` `ProjectSpec`.

use crate::domain_runtime::{
    NleEvalOutputs, PreparedModel3DLayer, PreparedNleLayer, evaluate_model3d_layer,
    evaluate_nle_layer, prepare_model3d_layers, prepare_music_track, prepare_nle_layers,
};
use crate::error::ProjectError;
use crate::schema::{
    LayerItemSpec, LayerKindSpec, MatteGroup2DSpec, MathCurve2DSpec, MeshGeneratorSpec,
    Path2DSpec, ProjectSpec, RasterMaterialSpec, RasterRepeater3DSpec, Repeater2DSpec,
    RtMaterialSpec, Shape2DSpec, Vector2DShapeSpec,
};
use crate::validate::{resolve_asset_path, validate_project};
use glam::{EulerRot, Mat4, Vec2, Vec3};
use std::collections::HashMap;
use std::f32::consts::PI;
use std::path::Path;
use vmotion_assets::{
    FontFamily, TextAlign, TextEngine, TextStyle, TypographyOptions,
    generate_cyber_teal_orange_lut, generate_studio_hdri, load_cube_lut_file, load_gltf_file,
    load_hdri_file, load_image_file,
};
use vmotion_audio::{
    AudioClip, AudioMixer, AudioTimeline, AudioTrack, BeatPeak, LyricsTrack, MixLoudnessReport,
};
use vmotion_core::{
    ActiveEditSlice, AudioGpuFrame, BackdropGlassRect2D, BeatClock, BlendMode, BloomSettings,
    Camera3D, CustomShaderPass, DeterministicRng, DrawStream, Easing, EditClip, EditTimeline,
    EvalContext, FilledMesh2D, FrameClock, FramePlan, GradeSettings, HdrColor, ImageAsset,
    ImageQuad2D, Lut3D, MathCurve2D, MatteGroup2D, MeshBatch3D, MeshInstance3D, MeshMaterial3D,
    NleClipEffect, Path2D, PvStylizeSettings, RadialGlow2D, RasterScene3D, Rational,
    RayTraceScene, Repeater2D, RoundedRect2D, RtAreaLight, RtAtmosphere, RtCompositeMode,
    RtDenoiseMode, RtEnvironment, RtHdriMap, RtInstance, RtMaterial, RtMesh, SceneLight3D,
    SceneProducer, Shape2D, Shape2DKind, SpeedRamp, SpringCameraRig, TransitionSpec,
    WaterReflectionSettings, WireEdge3D,
};
use vmotion_media::VideoClipDecoder;
use vmotion_music::MusicTriggerTrack;

struct MontageRuntime {
    layer_id: String,
    video_ids: Vec<String>,
    timeline: EditTimeline,
    beat_zoom: f32,
}

/// Fully prepared, asset-loaded, deterministic project runtime ready for live preview, PNG snapshots,
/// or multi-threaded GPU NV12 + NVENC video export.
pub struct PreparedProject {
    /// Original project specification.
    pub spec: ProjectSpec,
    /// Exact rational frame rate.
    pub fps: Rational,
    /// Total timeline frame count.
    pub total_frames: u64,
    /// Mastered stereo audio track (ready for `.wav` muxing or live playback).
    pub audio_track: AudioTrack,
    /// Multi-track loudness mastering report.
    pub loudness: MixLoudnessReport,
    /// Per-frame 2048-pt FFT spectrum & beat-clock audio telemetry.
    pub audio_timeline: AudioTimeline,
    /// Parsed `.lrc`/`.srt` lyrics track.
    pub lyrics: LyricsTrack,
    /// Detected audio beat peaks (exposed to CLI/MCP diagnostics).
    pub beat_peaks: Vec<BeatPeak>,
    /// Optional frame-accurate channel trigger track produced by `vmotion-music` (`music_song` / `music_file`).
    pub music_triggers: Option<MusicTriggerTrack>,

    // Cached runtime assets
    meshes: HashMap<u64, RtMesh>,
    images: HashMap<String, (u64, ImageAsset)>,
    luts: HashMap<String, Lut3D>,
    hdris: HashMap<String, RtHdriMap>,
    videos: HashMap<String, (u64, VideoClipDecoder)>,
    montages: HashMap<String, MontageRuntime>,
    models_3d: HashMap<String, PreparedModel3DLayer>,
    nle_layers: HashMap<String, PreparedNleLayer>,
    text_engine: TextEngine,
}

impl PreparedProject {
    /// Validate, load all referenced assets/media, mix audio, analyze FFT/beats, and prepare `PreparedProject`.
    pub fn prepare(
        spec: ProjectSpec,
        base_dir: impl AsRef<Path>,
        override_size: Option<(u32, u32)>,
    ) -> Result<Self, ProjectError> {
        let base_dir = base_dir.as_ref();
        let mut spec = spec;
        if let Some((w, h)) = override_size {
            spec.width = w;
            spec.height = h;
        }
        let val = validate_project(&spec, base_dir);
        if !val.valid {
            let msg = val
                .diagnostics
                .iter()
                .map(|d| format!("[{}] {}: {}", d.code, d.path, d.message))
                .collect::<Vec<_>>()
                .join("; ");
            return Err(ProjectError::Validation(msg));
        }

        let fps = Rational::new(spec.fps_num, spec.fps_den)?;
        let total_frames = (spec.duration_sec * fps.as_f64()).round().max(1.0) as u64;

        // 1. Multi-track audio mixing (external clips + vmotion-music + vmotion-nle audio) & loudness mastering
        let mut mixer = AudioMixer::new(48_000);
        mixer.voiceover_duck_db = spec.audio.voiceover_duck_db;
        mixer.target_lufs = spec.audio.target_lufs;
        let mut added_audio = false;

        let (music_triggers, added_music) =
            prepare_music_track(&spec, base_dir, fps, &mut mixer)?;
        added_audio |= added_music;

        let (nle_layers, added_nle_audio) = prepare_nle_layers(&spec, base_dir, &mut mixer)?;
        added_audio |= added_nle_audio;

        for clip in &spec.audio.clips {
            let p = resolve_asset_path(base_dir, &clip.path);
            let track = AudioTrack::from_file(&p)?;
            let mut ac = AudioClip::new(track, clip.timeline_start_sec)
                .with_gain_db(clip.gain_db)
                .with_fades(clip.fade_in_sec, clip.fade_out_sec);
            ac.source_in_sec = clip.source_in_sec.max(0.0);
            ac.duration_sec = clip.duration_sec;
            if clip.is_voiceover {
                ac = ac.as_voiceover();
            }
            mixer.add_clip(ac);
            added_audio = true;
        }
        if !added_audio && spec.audio.synth_cyber_pv {
            let synth = AudioTrack::synthesize_cyber_pv(spec.duration_sec, spec.audio.bpm, 48_000);
            mixer.add_clip(AudioClip::new(synth, 0.0).with_fades(0.03, 0.15));
        }
        let (audio_track, loudness) = mixer.mix_down(spec.duration_sec);
        let beat_clock = BeatClock::new(spec.audio.bpm, spec.audio.beat_offset_sec, 4)?;
        let audio_timeline =
            AudioTimeline::analyze(&audio_track, fps, total_frames, Some(beat_clock));
        let beat_peaks = audio_timeline.detect_beat_peaks(0.55, 0.28);

        // 2. Lyrics (.lrc / .srt)
        let lyrics = if let Some(lf) = &spec.audio.lyrics_file {
            let p = resolve_asset_path(base_dir, lf);
            let txt = std::fs::read_to_string(&p)?;
            if p.extension().and_then(|e| e.to_str()) == Some("srt") {
                LyricsTrack::parse_srt(&txt)
            } else {
                LyricsTrack::parse_lrc(&txt, spec.duration_sec)
            }
        } else if let Some(lrc) = &spec.audio.lyrics_lrc {
            LyricsTrack::parse_lrc(lrc, spec.duration_sec)
        } else {
            LyricsTrack::default()
        };

        // 3. Load fonts
        let text_engine = TextEngine::new();
        for font_rel in &spec.assets.fonts {
            let p = resolve_asset_path(base_dir, font_rel);
            if p.is_file() {
                text_engine.load_font_file(&p)?;
            }
        }

        // 4. Load external images, LUTs, HDRIs, glTF models & build procedural meshes
        let mut images = HashMap::new();
        for (idx, (id, raw)) in spec.assets.images.iter().enumerate() {
            let p = resolve_asset_path(base_dir, raw);
            let num_id = 30_000 + idx as u64;
            let asset = load_image_file(&p, num_id)?;
            images.insert(id.clone(), (num_id, asset));
        }

        let mut luts = HashMap::new();
        for (idx, (id, raw)) in spec.assets.luts.iter().enumerate() {
            let lut_id = 40_000 + idx as u64;
            let lut = if raw == "builtin:cyber_teal_orange" {
                generate_cyber_teal_orange_lut(lut_id, 17, 1.0)
            } else {
                let p = resolve_asset_path(base_dir, raw);
                load_cube_lut_file(&p, lut_id, 1.0)?
            };
            luts.insert(id.clone(), lut);
        }

        let mut hdris = HashMap::new();
        for (idx, (id, raw)) in spec.assets.hdris.iter().enumerate() {
            let hid = 50_000 + idx as u64;
            let hdri = if raw == "builtin:studio" {
                generate_studio_hdri(hid, 512, 256, 1.0)
            } else {
                let p = resolve_asset_path(base_dir, raw);
                load_hdri_file(&p, hid, 1.0)?
            };
            hdris.insert(id.clone(), hdri);
        }

        let mut loaded_gltfs = HashMap::new();
        for (idx, (id, raw)) in spec.assets.models.iter().enumerate() {
            let p = resolve_asset_path(base_dir, raw);
            let scene = load_gltf_file(&p, 60_000 + (idx as u64) * 100)?;
            loaded_gltfs.insert(id.clone(), scene);
        }

        let mut meshes = HashMap::new();
        for m in &spec.meshes {
            let mesh = build_mesh(m.id, &m.generator, &loaded_gltfs)?;
            meshes.insert(m.id, mesh);
        }

        // Compile AI-native 3D models (`vmotion-model3d`) once during preparation.
        let models_3d = prepare_model3d_layers(&spec, base_dir)?;

        // 5. Open external MP4/MOV video clip decoders + pre-build NLE timelines
        let mut videos = HashMap::new();
        for (idx, (id, raw)) in spec.assets.videos.iter().enumerate() {
            let p = resolve_asset_path(base_dir, raw);
            let dec = VideoClipDecoder::open(&p, Some((spec.width, spec.height)))?;
            videos.insert(id.clone(), (20_000 + idx as u64, dec));
        }

        let mut montages = HashMap::new();
        for layer in &spec.tracks {
            if let LayerKindSpec::VideoMontage {
                auto_beat_cut,
                clips,
                beat_zoom,
            } = &layer.kind
            {
                let (video_ids, timeline) = if let Some(abc) = auto_beat_cut {
                    let peaks = audio_timeline.detect_beat_peaks(abc.min_gap_sec, abc.threshold);
                    let beat_times: Vec<f64> = peaks.iter().map(|p| p.seconds).collect();
                    let durs: Vec<f64> = abc
                        .video_ids
                        .iter()
                        .map(|vid| {
                            videos
                                .get(vid)
                                .map(|(_, d)| d.metadata().duration_sec)
                                .unwrap_or(6.0)
                        })
                        .collect();
                    let tl = EditTimeline::from_beat_cuts(
                        &beat_times,
                        spec.duration_sec,
                        abc.video_ids.len(),
                        &durs,
                        abc.transition_duration,
                    );
                    (abc.video_ids.clone(), tl)
                } else {
                    let mut v_ids = Vec::new();
                    let mut edit_clips = Vec::with_capacity(clips.len());
                    for (ci, c) in clips.iter().enumerate() {
                        let src_idx = if let Some(pos) = v_ids.iter().position(|x| x == &c.video_id)
                        {
                            pos
                        } else {
                            v_ids.push(c.video_id.clone());
                            v_ids.len() - 1
                        };
                        let speed = if c.speed_knots.is_empty() {
                            SpeedRamp::constant(1.0)
                        } else {
                            SpeedRamp::from_knots(
                                c.speed_knots.iter().map(|k| (k[0], k[1])).collect(),
                            )
                        };
                        edit_clips.push(EditClip {
                            id: format!("clip-{ci:02}"),
                            source_index: src_idx,
                            timeline_start: c.timeline_start,
                            timeline_duration: c.timeline_duration,
                            source_in: c.source_in,
                            speed,
                            transition_in: c
                                .transition_in
                                .map(|kind| (kind, c.transition_duration)),
                            label: format!("CUT #{:02}", ci + 1),
                        });
                    }
                    (v_ids, EditTimeline { clips: edit_clips })
                };
                montages.insert(
                    layer.id.clone(),
                    MontageRuntime {
                        layer_id: layer.id.clone(),
                        video_ids,
                        timeline,
                        beat_zoom: *beat_zoom,
                    },
                );
            }
        }

        Ok(Self {
            spec,
            fps,
            total_frames,
            audio_track,
            loudness,
            audio_timeline,
            lyrics,
            beat_peaks,
            music_triggers,
            meshes,
            images,
            luts,
            hdris,
            videos,
            montages,
            models_3d,
            nle_layers,
            text_engine,
        })
    }

    /// Construct the deterministic base `FrameClock` for this project.
    pub fn base_clock(&self) -> Result<FrameClock, ProjectError> {
        Ok(FrameClock::new(
            0,
            self.total_frames,
            self.fps,
            self.spec.width,
            self.spec.height,
            self.spec.seed,
        )?)
    }

    /// Evaluate a single frame by index cleanly.
    pub fn eval_frame(&self, clock: FrameClock) -> FramePlan {
        let audio = self.audio_timeline.frame_at(clock.frame);
        let lyric = self.lyrics.at_seconds(clock.seconds());
        self.evaluate(&EvalContext {
            clock,
            audio,
            lyric,
        })
    }
}

fn is_active(layer: &LayerItemSpec, t_sec: f64, total_dur: f64) -> Option<(f64, f32)> {
    if !layer.enabled {
        return None;
    }
    let end = if layer.end_sec > layer.start_sec {
        layer.end_sec
    } else {
        total_dur
    };
    if t_sec < layer.start_sec || t_sec >= end {
        return None;
    }
    let local = (t_sec - layer.start_sec).max(0.0);
    let dur = (end - layer.start_sec).max(1e-6);
    Some((local, (local / dur).clamp(0.0, 1.0) as f32))
}

fn push_wire_box(
    out: &mut Vec<WireEdge3D>,
    xform: Mat4,
    half: Vec3,
    width_px: f32,
    color: HdrColor,
) {
    let corners = [
        Vec3::new(-half.x, -half.y, -half.z),
        Vec3::new(half.x, -half.y, -half.z),
        Vec3::new(half.x, half.y, -half.z),
        Vec3::new(-half.x, half.y, -half.z),
        Vec3::new(-half.x, -half.y, half.z),
        Vec3::new(half.x, -half.y, half.z),
        Vec3::new(half.x, half.y, half.z),
        Vec3::new(-half.x, half.y, half.z),
    ];
    let world: [Vec3; 8] = std::array::from_fn(|i| xform.transform_point3(corners[i]));
    for (a, b) in [
        (0, 1),
        (1, 2),
        (2, 3),
        (3, 0),
        (4, 5),
        (5, 6),
        (6, 7),
        (7, 4),
        (0, 4),
        (1, 5),
        (2, 6),
        (3, 7),
    ] {
        out.push(WireEdge3D::new(world[a], world[b], width_px, 0.7, color));
    }
}

impl SceneProducer for PreparedProject {
    fn prepare(&mut self, _duration_frames: u64, _width: u32, _height: u32) {}

    fn evaluate(&self, ctx: &EvalContext<'_>) -> FramePlan {
        let w = ctx.clock.width as f32;
        let h = ctx.clock.height as f32;
        let sx = w / 1920.0;
        let sy = h / 1080.0;
        let ui = sy.clamp(0.4, 2.5);
        let t_sec = ctx.clock.seconds();
        let total_dur = self.spec.duration_sec.max(0.05);
        let audio = ctx.audio;
        let beat = audio.summary[3];

        let mut camera = Camera3D::default();
        let mut clear_color = HdrColor::new(0.006, 0.008, 0.014, 1.0);
        let mut cmd = DrawStream::with_byte_capacity(32 * 1024);
        let mut images: Vec<ImageAsset> = Vec::new();
        let mut image_quads: Vec<ImageQuad2D> = Vec::new();
        let mut glass_panels: Vec<BackdropGlassRect2D> = Vec::new();
        let mut transition: Option<TransitionSpec> = None;
        let mut glyph_bitmaps = Vec::new();
        let mut text_glyphs = Vec::new();
        let mut shapes_2d: Vec<Shape2D> = Vec::new();
        let mut filled_meshes_2d: Vec<FilledMesh2D> = Vec::new();
        let mut matte_groups_2d: Vec<MatteGroup2D> = Vec::new();
        let mut raster_3d: Option<RasterScene3D> = None;
        let mut ray_trace: Option<RayTraceScene> = None;
        let mut nle_effects: Vec<NleClipEffect> = Vec::new();
        let mut custom_shaders: Vec<CustomShaderPass> = Vec::new();
        let mut pv_stylize = PvStylizeSettings::default();
        let mut bloom = BloomSettings {
            enabled: true,
            threshold: 1.35,
            soft_knee: 0.42,
            intensity: 0.30,
            mip_levels: 4,
        };
        let mut grade = GradeSettings {
            exposure: 1.0,
            tonemap: 2,
            scanlines: 0.0,
            chromatic_aberration_px: 0.25,
            vignette: 0.16,
            ..Default::default()
        };

        // Pass 1: Resolve active Camera & PostFx first so 3D->2D projections have the final camera!
        for layer in &self.spec.tracks {
            let Some((lt, _lp)) = is_active(layer, t_sec, total_dur) else {
                continue;
            };
            match &layer.kind {
                LayerKindSpec::Camera {
                    eye,
                    target,
                    fov_y_deg,
                    roll_rad,
                    dof_aperture,
                    spring_shake,
                } => {
                    let mut eye_v = eye.eval(lt, audio);
                    let target_v = target.eval(lt, audio);
                    let mut roll = roll_rad.eval(lt, audio);
                    if *spring_shake > 1e-4 {
                        let rig = SpringCameraRig::default();
                        let imp = rig.impulse_value(lt as f32).abs();
                        let (so, sr) =
                            rig.sample_shake(t_sec as f32, (beat * 0.5 + imp * 0.8) * spring_shake);
                        eye_v += so;
                        roll += sr;
                    }
                    let mut cam = Camera3D {
                        eye: eye_v,
                        target: target_v,
                        fov_y_deg: fov_y_deg.eval(lt, audio).clamp(15.0, 120.0),
                        ..Default::default()
                    }
                    .with_roll(roll);
                    let ap = dof_aperture.eval(lt, audio);
                    if ap > 1e-4 {
                        cam = cam.with_autofocus_dof(ap);
                    }
                    camera = cam;
                }
                LayerKindSpec::PostFx {
                    clear_color: cc,
                    pv_stylize: st,
                    bloom_intensity,
                    bloom_threshold,
                    exposure,
                    vignette,
                    chromatic_aberration_px,
                    scanlines,
                    color_3way,
                    lut_id,
                    lut_strength,
                } => {
                    if let Some(c) = cc {
                        clear_color = c.to_hdr();
                    }
                    if let Some(s) = st {
                        pv_stylize = *s;
                    }
                    if let Some(bi) = bloom_intensity {
                        bloom.intensity = bi.eval(lt, audio).max(0.0);
                    }
                    if let Some(bt) = bloom_threshold {
                        bloom.threshold = *bt;
                    }
                    if let Some(ex) = exposure {
                        grade.exposure = ex.eval(lt, audio).max(0.05);
                    }
                    if let Some(v) = vignette {
                        grade.vignette = *v;
                    }
                    if let Some(ca) = chromatic_aberration_px {
                        grade.chromatic_aberration_px = ca.eval(lt, audio).max(0.0);
                    }
                    if let Some(sc) = scanlines {
                        grade.scanlines = *sc;
                    }
                    if let Some(c3) = color_3way {
                        grade.color_3way = *c3;
                    }
                    if let Some(lid) = lut_id
                        && let Some(mut lut) = self.luts.get(lid).cloned()
                    {
                        lut.strength = lut_strength.clamp(0.0, 1.0);
                        grade.lut_3d = Some(lut);
                    }
                }
                _ => {}
            }
        }

        // Pass 2: Evaluate all visual, 3D, montage, glass, vector, text, and custom WGSL layers in order
        let mut active_montage_timeline: Option<&EditTimeline> = None;

        for layer in &self.spec.tracks {
            let Some((lt, lp)) = is_active(layer, t_sec, total_dur) else {
                continue;
            };
            match &layer.kind {
                LayerKindSpec::VideoMontage { .. } => {
                    if let Some(mr) = self.montages.get(&layer.id) {
                        active_montage_timeline = Some(&mr.timeline);
                        let _ = &mr.layer_id;
                        if let Some(slice) = mr.timeline.resolve_at(t_sec) {
                            match slice {
                                ActiveEditSlice::Single {
                                    clip,
                                    source_time_sec,
                                    clip_progress,
                                } => {
                                    if let Some(vid) = mr.video_ids.get(clip.source_index)
                                        && let Some((img_id, dec)) = self.videos.get(vid)
                                        && let Ok(asset) =
                                            dec.decode_at_seconds(*img_id, source_time_sec)
                                    {
                                        images.push(asset);
                                        let punch = (1.0
                                            - Easing::EaseOutExpo
                                                .sample((clip_progress * 4.5).min(1.0)))
                                            * mr.beat_zoom;
                                        let zoom = 1.0 + punch + beat * 0.015;
                                        let qw = w * zoom;
                                        let qh = h * zoom;
                                        image_quads.push(
                                            ImageQuad2D::new(
                                                *img_id,
                                                (w - qw) * 0.5,
                                                (h - qh) * 0.5,
                                                qw,
                                                qh,
                                            )
                                            .as_backdrop(),
                                        );
                                    }
                                }
                                ActiveEditSlice::Transition {
                                    from,
                                    from_source_time_sec,
                                    to,
                                    to_source_time_sec,
                                    kind,
                                    progress,
                                } => {
                                    let mut got_a = None;
                                    let mut got_b = None;
                                    if let Some(va) = mr.video_ids.get(from.source_index)
                                        && let Some((id_a, dec_a)) = self.videos.get(va)
                                        && let Ok(a) =
                                            dec_a.decode_at_seconds(*id_a, from_source_time_sec)
                                    {
                                        images.push(a);
                                        got_a = Some(*id_a);
                                    }
                                    if let Some(vb) = mr.video_ids.get(to.source_index)
                                        && let Some((id_b, dec_b)) = self.videos.get(vb)
                                    {
                                        if got_a != Some(*id_b) {
                                            if let Ok(b) =
                                                dec_b.decode_at_seconds(*id_b, to_source_time_sec)
                                            {
                                                images.push(b);
                                                got_b = Some(*id_b);
                                            }
                                        } else {
                                            got_b = got_a;
                                        }
                                    }
                                    if let (Some(a), Some(b)) = (got_a, got_b) {
                                        transition = Some(TransitionSpec {
                                            kind,
                                            progress: Easing::EaseInOutCubic.sample(progress),
                                            intensity: 1.25 + beat * 0.3,
                                            angle_rad: 0.38,
                                            from_image_id: a,
                                            to_image_id: b,
                                        });
                                    } else if let Some(a) = got_a {
                                        image_quads.push(
                                            ImageQuad2D::new(a, 0.0, 0.0, w, h).as_backdrop(),
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
                LayerKindSpec::Raster3D {
                    materials,
                    instances,
                    lights,
                    ambient_sky,
                    ambient_ground,
                    fog_density,
                    fog_color,
                    fog_start,
                } => {
                    let scene = raster_3d.get_or_insert_with(RasterScene3D::default);
                    let mat_base = scene.materials.len() as u32;
                    for m in materials {
                        scene.materials.push(convert_raster_material(m));
                    }
                    if !lights.is_empty() {
                        scene.lights = lights
                            .iter()
                            .map(|l| {
                                if l.is_point {
                                    SceneLight3D::point(
                                        Vec3::from(l.vector),
                                        l.color.to_hdr(),
                                        l.intensity,
                                    )
                                } else {
                                    SceneLight3D::directional(
                                        Vec3::from(l.vector),
                                        l.color.to_hdr(),
                                        l.intensity,
                                    )
                                }
                            })
                            .collect();
                    }
                    if let Some(sky) = ambient_sky {
                        scene.ambient_sky = *sky;
                    }
                    if let Some(gnd) = ambient_ground {
                        scene.ambient_ground = *gnd;
                    }
                    if *fog_density > 0.0 {
                        scene.fog_density = *fog_density;
                        scene.fog_color = *fog_color;
                        scene.fog_start = *fog_start;
                    }

                    let mut by_mesh: std::collections::BTreeMap<u64, Vec<MeshInstance3D>> =
                        std::collections::BTreeMap::new();
                    let mut wire_edges = Vec::new();
                    let tag_style = TextStyle {
                        font_size: 16.0 * ui,
                        line_height: 20.0 * ui,
                        family: FontFamily::Monospace,
                        weight: 700,
                        align: TextAlign::Left,
                        color: HdrColor::new(0.02, 0.02, 0.025, 1.0),
                        shadow: None,
                        glow: None,
                        blend: BlendMode::Alpha,
                    };

                    for inst in instances {
                        let Some(mesh) = self.meshes.get(&inst.mesh_id) else {
                            continue;
                        };
                        if !scene.meshes.iter().any(|m| m.id == mesh.id) {
                            scene.meshes.push(mesh.clone());
                        }
                        let pos = inst.position.eval(lt, audio);
                        let rot = inst.rotation.eval(lt, audio);
                        let scl = inst.scale.eval(lt, audio);
                        let xform = Mat4::from_translation(pos)
                            * Mat4::from_euler(EulerRot::YXZ, rot.y, rot.x, rot.z)
                            * Mat4::from_scale(scl);

                        let mut mi = MeshInstance3D::new(xform, mat_base + inst.material_index);
                        if inst.matte_breakout {
                            mi = mi.as_matte_breakout();
                        }
                        by_mesh.entry(inst.mesh_id).or_default().push(mi);

                        if let Some(wc) = &inst.wireframe_box {
                            push_wire_box(
                                &mut wire_edges,
                                Mat4::from_translation(pos)
                                    * Mat4::from_euler(EulerRot::YXZ, rot.y, rot.x, rot.z),
                                scl * 0.56,
                                1.5 * ui,
                                wc.to_hdr(),
                            );
                        }
                        if let Some(tag) = &inst.anchor_tag
                            && let Some(proj) = camera.project_to_screen(
                                pos + Vec3::new(scl.x * 0.52, scl.y * 0.45, 0.0),
                                w,
                                h,
                            )
                            && proj.visible
                        {
                            let p = proj.screen_pos;
                            let crimson = HdrColor::new(0.76, 0.01, 0.02, 1.0);
                            cmd.bracket_box(
                                p.x - 16.0 * ui,
                                p.y - 16.0 * ui,
                                32.0 * ui,
                                32.0 * ui,
                                8.0 * ui,
                                1.6 * ui,
                                crimson,
                                BlendMode::Alpha,
                            );
                            cmd.crosshair(
                                p,
                                5.0 * ui,
                                1.3 * ui,
                                HdrColor::new(0.02, 0.02, 0.025, 1.0),
                                BlendMode::Alpha,
                            );
                            let lp_pt = p + Vec2::new(42.0 * ui, -24.0 * ui);
                            cmd.dashed_line(
                                p + Vec2::new(16.0 * ui, -8.0 * ui),
                                lp_pt,
                                6.0 * ui,
                                4.0 * ui,
                                1.2 * ui,
                                HdrColor::new(0.05, 0.05, 0.06, 0.8),
                                BlendMode::Alpha,
                            );
                            cmd.rounded_rect(RoundedRect2D {
                                x: lp_pt.x,
                                y: lp_pt.y - 11.0 * ui,
                                width: (22.0 + tag.len() as f32 * 11.0) * ui,
                                height: 24.0 * ui,
                                radii: [0.0; 4],
                                fill: [0.96, 0.96, 0.95, 0.9],
                                stroke: crimson.to_array(),
                                stroke_width: 1.4 * ui,
                                feather_px: 0.6,
                                blend: BlendMode::Alpha as u32,
                                _pad: 0,
                            });
                            self.text_engine.layout_text(
                                tag,
                                lp_pt.x + 8.0 * ui,
                                lp_pt.y - 9.0 * ui,
                                160.0 * ui,
                                22.0 * ui,
                                &tag_style,
                                &mut glyph_bitmaps,
                                &mut text_glyphs,
                            );
                        }
                    }

                    for (mesh_id, insts) in by_mesh {
                        scene.batches.push(MeshBatch3D {
                            mesh_id,
                            mesh_version: 1,
                            instances: insts,
                        });
                    }
                    if !wire_edges.is_empty() {
                        cmd.wireframe_3d(&wire_edges, BlendMode::Alpha);
                    }
                }
                LayerKindSpec::RasterRepeater3D(rp3) => {
                    eval_raster_repeater_3d(
                        rp3,
                        lt,
                        audio,
                        ui,
                        &self.meshes,
                        &mut raster_3d,
                        &mut cmd,
                    );
                }
                LayerKindSpec::RayTrace3D {
                    spp,
                    max_bounces,
                    denoise,
                    hdri_id,
                    volumetric_density,
                    materials,
                    instances,
                } => {
                    let mut rt_meshes = Vec::new();
                    let mut rt_insts = Vec::with_capacity(instances.len());
                    for inst in instances {
                        if let Some(m) = self.meshes.get(&inst.mesh_id) {
                            if !rt_meshes.iter().any(|x: &RtMesh| x.id == m.id) {
                                rt_meshes.push(m.clone());
                            }
                            let pos = inst.position.eval(lt, audio);
                            let rot = inst.rotation.eval(lt, audio);
                            let scl = inst.scale.eval(lt, audio);
                            let xf = Mat4::from_translation(pos)
                                * Mat4::from_euler(EulerRot::YXZ, rot.y, rot.x, rot.z)
                                * Mat4::from_scale(scl);
                            rt_insts.push(RtInstance::new(inst.mesh_id, xf, inst.material_index));
                        }
                    }
                    let rt_mats: Vec<RtMaterial> =
                        materials.iter().map(convert_rt_material).collect();
                    let den = match denoise.as_str() {
                        "off" | "none" => RtDenoiseMode::Off,
                        "atrous" => RtDenoiseMode::ATrous {
                            passes: 4,
                            phi_color: 1.45,
                            phi_normal: 64.0,
                            phi_depth: 1.1,
                        },
                        _ => RtDenoiseMode::Svgf {
                            temporal_alpha: 0.14,
                            passes: 4,
                            phi_color: 1.45,
                            phi_normal: 64.0,
                            phi_depth: 1.1,
                        },
                    };
                    let env = RtEnvironment {
                        hdri: hdri_id.as_ref().and_then(|id| self.hdris.get(id).cloned()),
                        atmosphere: RtAtmosphere {
                            enabled: *volumetric_density > 1e-4,
                            density: *volumetric_density,
                            anisotropy: 0.65,
                            steps: 14,
                            ..Default::default()
                        },
                        area_lights: vec![RtAreaLight::new(
                            Vec3::new(-2.5, 3.2, 2.4),
                            0.55,
                            HdrColor::WHITE,
                            14.0,
                        )],
                        ..Default::default()
                    };
                    ray_trace = Some(RayTraceScene {
                        spp: (*spp).clamp(1, 256),
                        max_bounces: (*max_bounces).clamp(2, 12),
                        render_scale: 1.0,
                        composite: RtCompositeMode::Backdrop,
                        denoise: den,
                        meshes: rt_meshes,
                        materials: rt_mats,
                        instances: rt_insts,
                        env,
                    });
                }
                LayerKindSpec::GlassPanel {
                    cx,
                    cy,
                    track_world_pos,
                    width,
                    height,
                    corner_radius,
                    rotation_rad,
                    blur_radius_px,
                    refraction_px,
                    tint,
                    border_color,
                    border_width,
                } => {
                    let (px, py) = if let Some(wp) = track_world_pos {
                        if let Some(proj) = camera.project_to_screen(wp.eval(lt, audio), w, h) {
                            (proj.screen_pos.x, proj.screen_pos.y)
                        } else {
                            continue;
                        }
                    } else {
                        let rx = cx.eval(lt, audio);
                        let ry = cy.eval(lt, audio);
                        (
                            if rx <= 1.0 { rx * w } else { rx * sx },
                            if ry <= 1.0 { ry * h } else { ry * sy },
                        )
                    };
                    glass_panels.push(BackdropGlassRect2D {
                        cx: px,
                        cy: py,
                        width: width.eval(lt, audio) * ui,
                        height: height.eval(lt, audio) * ui,
                        corner_radius: corner_radius * ui,
                        rotation_rad: rotation_rad.eval(lt, audio),
                        blur_radius_px: blur_radius_px * ui,
                        refraction_px: refraction_px * ui,
                        tint: tint.to_hdr(),
                        border_color: border_color.to_hdr(),
                        border_width: border_width * ui,
                    });
                }
                LayerKindSpec::Vector2D { shape } => match shape {
                    Vector2DShapeSpec::RoundedRect {
                        x,
                        y,
                        width,
                        height,
                        radius,
                        fill,
                        stroke,
                        stroke_width,
                        blend,
                    } => {
                        cmd.rounded_rect(RoundedRect2D {
                            x: x.eval(lt, audio) * sx,
                            y: y.eval(lt, audio) * sy,
                            width: width.eval(lt, audio) * sx,
                            height: height.eval(lt, audio) * sy,
                            radii: [radius * ui; 4],
                            fill: fill.to_hdr().to_array(),
                            stroke: stroke.as_ref().map(|s| s.to_hdr().to_array()).unwrap_or([0.0; 4]),
                            stroke_width: stroke_width * ui,
                            feather_px: 0.75,
                            blend: *blend as u32,
                            _pad: 0,
                        });
                    }
                    Vector2DShapeSpec::RadialGlow {
                        cx,
                        cy,
                        inner_radius,
                        outer_radius,
                        falloff_power,
                        color,
                    } => {
                        cmd.radial_glow(RadialGlow2D {
                            cx: cx.eval(lt, audio) * sx,
                            cy: cy.eval(lt, audio) * sy,
                            inner_radius: inner_radius.eval(lt, audio) * ui,
                            outer_radius: outer_radius.eval(lt, audio) * ui,
                            falloff_power: *falloff_power,
                            blend: BlendMode::Additive as u32,
                            _pad0: 0.0,
                            _pad1: 0.0,
                            color: color.to_hdr().to_array(),
                        });
                    }
                    Vector2DShapeSpec::Grid {
                        x,
                        y,
                        width,
                        height,
                        cols,
                        rows,
                        color,
                    } => {
                        cmd.grid_lines(
                            x * sx,
                            y * sy,
                            width * sx,
                            height * sy,
                            *cols,
                            *rows,
                            1.0 * ui,
                            color.to_hdr(),
                            BlendMode::Alpha,
                        );
                    }
                    Vector2DShapeSpec::Crosshair {
                        cx,
                        cy,
                        arm_len,
                        color,
                    } => {
                        cmd.crosshair(
                            Vec2::new(cx.eval(lt, audio) * sx, cy.eval(lt, audio) * sy),
                            arm_len * ui,
                            1.6 * ui,
                            color.to_hdr(),
                            BlendMode::Alpha,
                        );
                    }
                    Vector2DShapeSpec::BracketBox {
                        x,
                        y,
                        width,
                        height,
                        arm,
                        color,
                    } => {
                        cmd.bracket_box(
                            x.eval(lt, audio) * sx,
                            y.eval(lt, audio) * sy,
                            width.eval(lt, audio) * sx,
                            height.eval(lt, audio) * sy,
                            arm * ui,
                            1.6 * ui,
                            color.to_hdr(),
                            BlendMode::Alpha,
                        );
                    }
                    Vector2DShapeSpec::AudioWaveform {
                        x,
                        y,
                        width,
                        amplitude,
                        thickness,
                        start_color,
                        end_color,
                    } => {
                        let n = 96usize;
                        let mut pts = Vec::with_capacity(n);
                        for i in 0..n {
                            let u = i as f32 / (n - 1) as f32;
                            let wf = audio.waveform[(i * 5).min(511)];
                            let env_w = (u * PI).sin().max(0.0).powf(0.6);
                            pts.push(Vec2::new(
                                x * sx + u * width * sx,
                                y * sy + wf * amplitude * ui * env_w,
                            ));
                        }
                        cmd.polyline(
                            &pts,
                            thickness * ui,
                            1.2 * ui,
                            start_color.to_hdr(),
                            end_color.to_hdr(),
                            BlendMode::Additive,
                            false,
                        );
                    }
                    Vector2DShapeSpec::TimelineBar {
                        x,
                        y,
                        width,
                        height,
                        accent,
                    } => {
                        let bx = x * sx;
                        let by = y * sy;
                        let bw = width * sx;
                        let bh = height * sy;
                        cmd.rounded_rect(RoundedRect2D {
                            x: bx,
                            y: by,
                            width: bw,
                            height: bh,
                            radii: [6.0 * ui; 4],
                            fill: [0.012, 0.016, 0.024, 0.80],
                            stroke: [0.35, 0.42, 0.55, 0.5],
                            stroke_width: 1.0 * ui,
                            feather_px: 0.8,
                            blend: BlendMode::Alpha as u32,
                            _pad: 0,
                        });
                        if let Some(tl) = active_montage_timeline {
                            let palette = [
                                [0.14, 0.76, 0.96, 0.75],
                                [0.85, 0.08, 0.22, 0.75],
                                [0.22, 0.90, 0.65, 0.75],
                                [0.96, 0.68, 0.20, 0.75],
                            ];
                            for clip in &tl.clips {
                                let cx0 = bx
                                    + (clip.timeline_start as f32 / total_dur as f32) * bw
                                    + 2.0 * ui;
                                let cw = ((clip.timeline_duration as f32 / total_dur as f32) * bw
                                    - 4.0 * ui)
                                    .max(4.0 * ui);
                                cmd.rounded_rect(RoundedRect2D {
                                    x: cx0,
                                    y: by + 4.0 * ui,
                                    width: cw,
                                    height: (bh - 8.0 * ui).max(4.0),
                                    radii: [3.0 * ui; 4],
                                    fill: palette[clip.source_index % palette.len()],
                                    stroke: [0.0; 4],
                                    stroke_width: 0.0,
                                    feather_px: 0.6,
                                    blend: BlendMode::Alpha as u32,
                                    _pad: 0,
                                });
                            }
                        }
                        let ph = bx + (t_sec / total_dur).clamp(0.0, 1.0) as f32 * bw;
                        cmd.rounded_rect(RoundedRect2D {
                            x: ph - 2.0 * ui,
                            y: by - 3.0 * ui,
                            width: 4.0 * ui,
                            height: bh + 6.0 * ui,
                            radii: [2.0 * ui; 4],
                            fill: accent.to_hdr().to_array(),
                            stroke: [0.0; 4],
                            stroke_width: 0.0,
                            feather_px: 0.6,
                            blend: BlendMode::Additive as u32,
                            _pad: 0,
                        });
                    }
                    Vector2DShapeSpec::PrintCropFrame {
                        margin_x,
                        margin_y,
                        paper_color,
                        ink_color,
                        swatches,
                    } => {
                        let mx = margin_x * sx;
                        let my = margin_y * sy;
                        let paper = paper_color.to_hdr().to_array();
                        let ink = ink_color.to_hdr();
                        let mk_bar = |x: f32, y: f32, bw: f32, bh: f32| RoundedRect2D {
                            x,
                            y,
                            width: bw,
                            height: bh,
                            radii: [0.0; 4],
                            fill: paper,
                            stroke: [0.0; 4],
                            stroke_width: 0.0,
                            feather_px: 0.25,
                            blend: BlendMode::Alpha as u32,
                            _pad: 0,
                        };
                        // 4 outer archival paper mat borders
                        cmd.rounded_rect(mk_bar(0.0, 0.0, w, my));
                        cmd.rounded_rect(mk_bar(0.0, h - my, w, my));
                        cmd.rounded_rect(mk_bar(0.0, my, mx, (h - 2.0 * my).max(1.0)));
                        cmd.rounded_rect(mk_bar(w - mx, my, mx, (h - 2.0 * my).max(1.0)));

                        // Inner hairline viewport border + 4 L-shaped print crop marks
                        let iw = (w - 2.0 * mx).max(1.0);
                        let ih = (h - 2.0 * my).max(1.0);
                        cmd.rounded_rect(RoundedRect2D {
                            x: mx,
                            y: my,
                            width: iw,
                            height: ih,
                            radii: [0.0; 4],
                            fill: [0.0; 4],
                            stroke: ink.with_alpha(0.32).to_array(),
                            stroke_width: 1.2 * ui,
                            feather_px: 0.5,
                            blend: BlendMode::Alpha as u32,
                            _pad: 0,
                        });
                        let crop_len = 22.0 * ui;
                        let crop_gap = 10.0 * ui;
                        for &(cx_c, cy_c, dx, dy) in &[
                            (mx, my, -1.0f32, -1.0f32),
                            (w - mx, my, 1.0, -1.0),
                            (mx, h - my, -1.0, 1.0),
                            (w - mx, h - my, 1.0, 1.0),
                        ] {
                            cmd.polyline(
                                &[
                                    Vec2::new(cx_c + dx * crop_gap, cy_c),
                                    Vec2::new(cx_c + dx * (crop_gap + crop_len), cy_c),
                                ],
                                1.4 * ui,
                                0.5,
                                ink,
                                ink,
                                BlendMode::Alpha,
                                false,
                            );
                            cmd.polyline(
                                &[
                                    Vec2::new(cx_c, cy_c + dy * crop_gap),
                                    Vec2::new(cx_c, cy_c + dy * (crop_gap + crop_len)),
                                ],
                                1.4 * ui,
                                0.5,
                                ink,
                                ink,
                                BlendMode::Alpha,
                                false,
                            );
                        }
                        // Top, bottom, left, right circular registration marks (`⊕`)
                        for &(rx, ry) in &[
                            (w * 0.5, my * 0.5),
                            (w * 0.5, h - my * 0.5),
                            (mx * 0.5, h * 0.5),
                            (w - mx * 0.5, h * 0.5),
                        ] {
                            shapes_2d.push(Shape2D::ring(
                                rx,
                                ry,
                                9.5 * ui,
                                1.4 * ui,
                                0,
                                ink.with_alpha(0.75),
                            ));
                            cmd.crosshair(
                                Vec2::new(rx, ry),
                                15.0 * ui,
                                1.2 * ui,
                                ink.with_alpha(0.75),
                                BlendMode::Alpha,
                            );
                        }
                        // Bottom-left color swatches + stepped density ramp!
                        let sw_y = h - my * 0.5 - 7.0 * ui;
                        let sw_sz = 14.0 * ui;
                        let mut cursor_x = mx;
                        for sw in swatches.iter().take(8) {
                            cmd.rounded_rect(RoundedRect2D {
                                x: cursor_x,
                                y: sw_y,
                                width: sw_sz,
                                height: sw_sz,
                                radii: [0.0; 4],
                                fill: sw.to_hdr().to_array(),
                                stroke: ink.with_alpha(0.35).to_array(),
                                stroke_width: 0.9 * ui,
                                feather_px: 0.4,
                                blend: BlendMode::Alpha as u32,
                                _pad: 0,
                            });
                            cursor_x += sw_sz + 5.0 * ui;
                        }
                        cursor_x += 12.0 * ui;
                        for step in 0..8 {
                            let shade = 0.08 + (step as f32 / 7.0) * 0.78;
                            cmd.rounded_rect(RoundedRect2D {
                                x: cursor_x + step as f32 * (sw_sz + 2.0 * ui),
                                y: sw_y + 2.0 * ui,
                                width: sw_sz,
                                height: sw_sz - 4.0 * ui,
                                radii: [0.0; 4],
                                fill: [shade, shade, shade * 1.03, 1.0],
                                stroke: [0.0; 4],
                                stroke_width: 0.0,
                                feather_px: 0.3,
                                blend: BlendMode::Alpha as u32,
                                _pad: 0,
                            });
                        }
                    }
                    Vector2DShapeSpec::RulerTicks {
                        x,
                        y,
                        length,
                        ticks,
                        major_every,
                        tick_size,
                        vertical,
                        color,
                    } => {
                        let col = color.to_hdr();
                        let n = (*ticks).clamp(2, 200);
                        let maj = (*major_every).max(1);
                        let ox = x * sx;
                        let oy = y * sy;
                        let len = if *vertical { length * sy } else { length * sx };
                        let ts = tick_size * ui;
                        // Spine rule
                        let spine_end = if *vertical {
                            Vec2::new(ox, oy + len)
                        } else {
                            Vec2::new(ox + len, oy)
                        };
                        cmd.polyline(
                            &[Vec2::new(ox, oy), spine_end],
                            1.1 * ui,
                            0.5,
                            col.with_alpha(col.a * 0.65),
                            col.with_alpha(col.a * 0.65),
                            BlendMode::Alpha,
                            false,
                        );
                        for i in 0..=n {
                            let u = i as f32 / n as f32;
                            let is_maj = i % maj == 0;
                            let tl = if is_maj { ts } else { ts * 0.45 };
                            let tw = if is_maj { 1.6 * ui } else { 1.0 * ui };
                            let (a, b) = if *vertical {
                                let py = oy + u * len;
                                (Vec2::new(ox, py), Vec2::new(ox + tl, py))
                            } else {
                                let px = ox + u * len;
                                (Vec2::new(px, oy), Vec2::new(px, oy + tl))
                            };
                            cmd.polyline(&[a, b], tw, 0.5, col, col, BlendMode::Alpha, false);
                        }
                    }
                    Vector2DShapeSpec::RegistrationMark {
                        cx,
                        cy,
                        radius,
                        color,
                    } => {
                        let rx = cx.eval(lt, audio) * sx;
                        let ry = cy.eval(lt, audio) * sy;
                        let r = radius * ui;
                        let col = color.to_hdr();
                        shapes_2d.push(Shape2D::ring(rx, ry, r, 1.5 * ui, 0, col));
                        cmd.crosshair(Vec2::new(rx, ry), r * 1.55, 1.3 * ui, col, BlendMode::Alpha);
                    }
                    Vector2DShapeSpec::Barcode {
                        x,
                        y,
                        width,
                        height,
                        seed,
                        color,
                    } => {
                        let bx = x.eval(lt, audio) * sx;
                        let by = y.eval(lt, audio) * sy;
                        let bw = width * sx;
                        let bh = height * sy;
                        let col = color.to_hdr();
                        let bars = 26u32;
                        let slot = bw / bars as f32;
                        let mut st = (*seed).wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
                        for i in 0..bars {
                            st = st.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                            let bits = (st >> 24) & 0xFF;
                            if i == 0 || i == bars - 1 || bits % 3 != 0 {
                                let frac = if i == 0 || i == bars - 1 {
                                    0.72
                                } else if bits & 1 == 0 {
                                    0.65
                                } else {
                                    0.34
                                };
                                let bar_w = (slot * frac).max(1.2);
                                shapes_2d.push(Shape2D::rounded_rect(
                                    bx + i as f32 * slot + bar_w * 0.5,
                                    by + bh * 0.5,
                                    bar_w,
                                    bh,
                                    0.0,
                                    col,
                                ));
                            }
                        }
                    }
                },
                LayerKindSpec::Shape2D(sp) => {
                    shapes_2d.push(eval_shape_2d(sp, lt, audio, sx, sy, ui));
                }
                LayerKindSpec::Repeater2D(rp) => {
                    eval_repeater_2d(rp, lt, audio, sx, sy, ui, &mut shapes_2d);
                }
                LayerKindSpec::Path2D(pp) => {
                    eval_path_2d(
                        pp,
                        lt,
                        audio,
                        sx,
                        sy,
                        ui,
                        &mut filled_meshes_2d,
                        &mut cmd,
                    );
                }
                LayerKindSpec::MathCurve2D(mc) => {
                    eval_math_curve_2d(mc, lt, audio, sx, sy, ui, &mut cmd, &mut shapes_2d);
                }
                LayerKindSpec::MatteGroup2D(mg) => {
                    eval_matte_group_2d(
                        mg,
                        lt,
                        audio,
                        sx,
                        sy,
                        ui,
                        &self.images,
                        &self.text_engine,
                        &mut images,
                        &mut glyph_bitmaps,
                        &mut matte_groups_2d,
                    );
                }
                LayerKindSpec::Image2D {
                    image_id,
                    x,
                    y,
                    width,
                    height,
                    radius,
                    tint,
                    layer: sort_layer,
                    blend,
                } => {
                    if let Some((num_id, asset)) = self.images.get(image_id) {
                        if !images.iter().any(|im| im.id == *num_id) {
                            images.push(asset.clone());
                        }
                        let mut quad = ImageQuad2D::new(
                            *num_id,
                            x.eval(lt, audio) * sx,
                            y.eval(lt, audio) * sy,
                            width.eval(lt, audio) * sx,
                            height.eval(lt, audio) * sy,
                        )
                        .with_radius(radius * ui)
                        .with_tint(tint.to_hdr())
                        .with_layer(*sort_layer);
                        quad.blend = *blend;
                        image_quads.push(quad);
                    }
                }
                LayerKindSpec::Text2D {
                    text,
                    x,
                    y,
                    width,
                    height,
                    font_size,
                    family,
                    weight,
                    align,
                    mode,
                    color,
                    accent_color,
                    inner_fill,
                    progress,
                    blend,
                    typo,
                } => {
                    let (resolved, auto_prog) = resolve_text_tokens(
                        text,
                        ctx,
                        self.spec.audio.bpm,
                        total_dur,
                        lp,
                    );
                    if resolved.is_empty() {
                        continue;
                    }
                    let tx = x.eval(lt, audio) * sx;
                    let ty = y.eval(lt, audio) * sy;
                    let tw = width * sx;
                    let th = height * sy;
                    let fs = font_size * ui;
                    let fam = self.text_engine.resolve_editorial_family(family);
                    let al = match align.as_str() {
                        "center" => TextAlign::Center,
                        "right" => TextAlign::Right,
                        _ => TextAlign::Left,
                    };
                    let prog = progress
                        .as_ref()
                        .map(|p| p.eval(lt, audio))
                        .unwrap_or(auto_prog);
                    let acc = accent_color
                        .as_ref()
                        .map(|c| c.to_hdr())
                        .unwrap_or(HdrColor::new(0.82, 0.02, 0.04, 1.0));
                    let main_col = color.to_hdr();
                    let style = TextStyle {
                        font_size: fs,
                        line_height: fs * 1.18,
                        family: fam,
                        weight: *weight,
                        align: al,
                        color: main_col,
                        shadow: if typo.shadow {
                            Some((2.0 * ui, 2.5 * ui, HdrColor::new(0.0, 0.0, 0.0, 0.68)))
                        } else {
                            None
                        },
                        glow: if typo.glow_radius > 0.05 {
                            Some((main_col.emission(1.1), typo.glow_radius * ui))
                        } else {
                            None
                        },
                        blend: *blend,
                    };

                    let rot = typo.rotation_rad.eval(lt, audio);
                    let skew = typo.skew_x.eval(lt, audio);
                    let letter_sp = typo.letter_spacing.eval(lt, audio) * ui;
                    let base_opts = TypographyOptions {
                        italic: typo.italic,
                        letter_spacing_px: letter_sp,
                        vertical: typo.vertical,
                        rotation_rad: rot,
                        skew_x: skew,
                        ..Default::default()
                    };

                    let mut measured_bounds = None;
                    match mode.as_str() {
                        "redaction_wipe" => {
                            self.text_engine.layout_redaction_text(
                                &resolved,
                                tx,
                                ty,
                                tw,
                                th,
                                &style,
                                prog,
                                acc,
                                &mut cmd,
                                &mut glyph_bitmaps,
                                &mut text_glyphs,
                            );
                        }
                        "karaoke" => {
                            let mut k_style = style;
                            k_style.shadow =
                                Some((2.0 * ui, 2.5 * ui, HdrColor::new(0.0, 0.0, 0.0, 0.88)));
                            k_style.glow = Some((acc.emission(0.9), 2.2 * ui));
                            self.text_engine.layout_karaoke_text(
                                &resolved,
                                tx,
                                ty,
                                tw,
                                th,
                                &k_style,
                                prog,
                                acc,
                                (8.0 + beat * 6.0) * ui,
                                &mut glyph_bitmaps,
                                &mut text_glyphs,
                            );
                        }
                        "outlined" => {
                            let mut opts = base_opts;
                            opts.outline_px = if typo.outline_px > 0.05 {
                                typo.outline_px * ui
                            } else {
                                2.2 * ui
                            };
                            opts.outline_color = Some(acc);
                            opts.inner_fill = inner_fill.as_ref().map(|c| c.to_hdr());
                            measured_bounds = self.text_engine.layout_editorial_text(
                                &resolved,
                                tx,
                                ty,
                                tw,
                                th,
                                &style,
                                &opts,
                                &mut glyph_bitmaps,
                                &mut text_glyphs,
                            );
                        }
                        "stagger_reveal" => {
                            let mut opts = base_opts;
                            opts.stagger_progress = Some(prog);
                            opts.slide_px = if typo.slide_px.abs() > 0.01 {
                                typo.slide_px * ui
                            } else {
                                22.0 * ui
                            };
                            opts.tracking_spread_px = typo.tracking_spread * ui;
                            if typo.outline_px > 0.05 {
                                opts.outline_px = typo.outline_px * ui;
                                opts.outline_color = Some(acc);
                                opts.inner_fill = inner_fill.as_ref().map(|c| c.to_hdr());
                            }
                            measured_bounds = self.text_engine.layout_editorial_text(
                                &resolved,
                                tx,
                                ty,
                                tw,
                                th,
                                &style,
                                &opts,
                                &mut glyph_bitmaps,
                                &mut text_glyphs,
                            );
                        }
                        "cipher_reveal" => {
                            let mut opts = base_opts;
                            opts.cipher_progress = Some(prog);
                            opts.cipher_seed = (ctx.clock.frame / 2).wrapping_add(ctx.clock.seed);
                            measured_bounds = self.text_engine.layout_editorial_text(
                                &resolved,
                                tx,
                                ty,
                                tw,
                                th,
                                &style,
                                &opts,
                                &mut glyph_bitmaps,
                                &mut text_glyphs,
                            );
                        }
                        _ => {
                            let mut opts = base_opts;
                            if typo.outline_px > 0.05 {
                                opts.outline_px = typo.outline_px * ui;
                                opts.outline_color = Some(acc);
                                opts.inner_fill = inner_fill.as_ref().map(|c| c.to_hdr());
                            }
                            measured_bounds = self.text_engine.layout_editorial_text(
                                &resolved,
                                tx,
                                ty,
                                tw,
                                th,
                                &style,
                                &opts,
                                &mut glyph_bitmaps,
                                &mut text_glyphs,
                            );
                        }
                    }

                    // Emit exact-measured typographic decorations (`underline`, `overline`, `strike`,
                    // `flanking`, `box`, or rotated archival `stamp` double-border!)
                    let effective_rule = if mode == "stamp" {
                        Some("stamp")
                    } else {
                        typo.rule_style.as_deref()
                    };
                    if let (Some(b), Some(rule)) = (measured_bounds, effective_rule) {
                        let rule_col = accent_color
                            .as_ref()
                            .map(|c| c.to_hdr())
                            .unwrap_or(main_col);
                        let (bcx, bcy) = b.center();
                        let bw = b.width();
                        let bh = b.height();
                        match rule {
                            "underline" => {
                                let y_line = b.max_y + 12.0 * ui;
                                cmd.polyline(
                                    &[Vec2::new(b.min_x, y_line), Vec2::new(b.max_x, y_line)],
                                    1.6 * ui,
                                    0.5,
                                    rule_col,
                                    rule_col,
                                    BlendMode::Alpha,
                                    false,
                                );
                            }
                            "overline" => {
                                let y_line = b.min_y - 16.0 * ui;
                                cmd.polyline(
                                    &[Vec2::new(b.min_x, y_line), Vec2::new(b.max_x, y_line)],
                                    1.6 * ui,
                                    0.5,
                                    rule_col,
                                    rule_col,
                                    BlendMode::Alpha,
                                    false,
                                );
                            }
                            "strike" => {
                                cmd.polyline(
                                    &[
                                        Vec2::new(b.min_x - 8.0 * ui, bcy),
                                        Vec2::new(b.max_x + 8.0 * ui, bcy),
                                    ],
                                    2.0 * ui,
                                    0.5,
                                    rule_col,
                                    rule_col,
                                    BlendMode::Alpha,
                                    false,
                                );
                            }
                            "flanking" => {
                                let gap = 18.0 * ui;
                                let wing = 68.0 * ui;
                                cmd.polyline(
                                    &[
                                        Vec2::new(b.min_x - gap - wing, bcy),
                                        Vec2::new(b.min_x - gap, bcy),
                                    ],
                                    1.4 * ui,
                                    0.5,
                                    rule_col,
                                    rule_col,
                                    BlendMode::Alpha,
                                    false,
                                );
                                cmd.polyline(
                                    &[
                                        Vec2::new(b.max_x + gap, bcy),
                                        Vec2::new(b.max_x + gap + wing, bcy),
                                    ],
                                    1.4 * ui,
                                    0.5,
                                    rule_col,
                                    rule_col,
                                    BlendMode::Alpha,
                                    false,
                                );
                            }
                            "box" => {
                                shapes_2d.push(
                                    Shape2D::rounded_rect(
                                        bcx,
                                        bcy,
                                        bw + 28.0 * ui,
                                        bh + 18.0 * ui,
                                        2.0 * ui,
                                        HdrColor::new(0.0, 0.0, 0.0, 0.0),
                                    )
                                    .with_rotation(rot)
                                    .with_skew(skew)
                                    .with_stroke(1.8 * ui, rule_col),
                                );
                            }
                            "stamp" => {
                                // Iconic archival double-framed tilted stamp (`HABITABLE`, `RECHECK 04/17`)
                                shapes_2d.push(
                                    Shape2D::rounded_rect(
                                        bcx,
                                        bcy,
                                        bw + 36.0 * ui,
                                        bh + 24.0 * ui,
                                        3.0 * ui,
                                        HdrColor::new(0.0, 0.0, 0.0, 0.0),
                                    )
                                    .with_rotation(rot)
                                    .with_skew(skew)
                                    .with_stroke(2.4 * ui, rule_col),
                                );
                                shapes_2d.push(
                                    Shape2D::rounded_rect(
                                        bcx,
                                        bcy,
                                        bw + 24.0 * ui,
                                        bh + 14.0 * ui,
                                        1.5 * ui,
                                        HdrColor::new(0.0, 0.0, 0.0, 0.0),
                                    )
                                    .with_rotation(rot)
                                    .with_skew(skew)
                                    .with_stroke(1.0 * ui, rule_col.with_alpha(rule_col.a * 0.72)),
                                );
                            }
                            _ => {}
                        }
                    }
                }
                LayerKindSpec::Model3D {
                    clip,
                    time_offset_sec,
                    position,
                    rotation,
                    scale,
                    lights,
                    ambient_sky,
                    ambient_ground,
                    fog_density,
                    fog_color,
                    fog_start,
                    ..
                } => {
                    if let Some(prepared) = self.models_3d.get(&layer.id) {
                        evaluate_model3d_layer(
                            prepared,
                            clip.as_deref(),
                            lt + *time_offset_sec,
                            position.eval(lt, audio),
                            rotation.eval(lt, audio),
                            scale.eval(lt, audio),
                            lights,
                            *ambient_sky,
                            *ambient_ground,
                            *fog_density,
                            fog_color,
                            *fog_start,
                            &mut raster_3d,
                        );
                    }
                }
                LayerKindSpec::NleSequence {
                    time_offset_sec, ..
                } => {
                    if let Some(prepared) = self.nle_layers.get(&layer.id) {
                        let mut outputs = NleEvalOutputs {
                            images: &mut images,
                            image_quads: &mut image_quads,
                            transition: &mut transition,
                            nle_effects: &mut nle_effects,
                            custom_shaders: &mut custom_shaders,
                            grade: &mut grade,
                            glyph_bitmaps: &mut glyph_bitmaps,
                            text_glyphs: &mut text_glyphs,
                        };
                        evaluate_nle_layer(
                            prepared,
                            lt + *time_offset_sec,
                            w,
                            h,
                            sx,
                            sy,
                            ui,
                            audio,
                            &self.luts,
                            &self.text_engine,
                            &mut outputs,
                        );
                    }
                }
                LayerKindSpec::CustomWgsl {
                    shader_id,
                    wgsl_source,
                    uniforms,
                } => {
                    let mut u = [[0.0f32; 4]; 16];
                    for (i, row) in uniforms.iter().take(16).enumerate() {
                        u[i] = [
                            row[0].eval(lt, audio),
                            row[1].eval(lt, audio),
                            row[2].eval(lt, audio),
                            row[3].eval(lt, audio),
                        ];
                    }
                    custom_shaders.push(CustomShaderPass {
                        id: shader_id.clone(),
                        wgsl_source: wgsl_source.clone(),
                        uniforms: u,
                    });
                }
                LayerKindSpec::Camera { .. } | LayerKindSpec::PostFx { .. } => {}
            }
        }

        FramePlan {
            camera,
            clear_color,
            sub_scenes: Vec::new(),
            main_commands: cmd,
            images,
            image_quads,
            glass_panels,
            transition,
            glyph_bitmaps,
            text_glyphs,
            shapes_2d,
            filled_meshes_2d,
            matte_groups_2d,
            raster_3d,
            ray_trace,
            nle_effects,
            custom_shaders,
            pv_stylize,
            bloom,
            water: WaterReflectionSettings {
                enabled: false,
                ..Default::default()
            },
            grade,
            ..Default::default()
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn eval_raster_repeater_3d(
    rp3: &RasterRepeater3DSpec,
    lt: f64,
    audio: &AudioGpuFrame,
    ui: f32,
    meshes: &HashMap<u64, RtMesh>,
    raster_3d: &mut Option<RasterScene3D>,
    cmd: &mut DrawStream,
) {
    let Some(mesh) = meshes.get(&rp3.mesh_id) else {
        return;
    };
    let scene = raster_3d.get_or_insert_with(RasterScene3D::default);
    if !scene.meshes.iter().any(|m| m.id == mesh.id) {
        scene.meshes.push(mesh.clone());
    }
    let primary_mat = scene.materials.len() as u32;
    scene.materials.push(convert_raster_material(&rp3.material));
    let accent_mat = if let Some(am) = &rp3.accent_material {
        let idx = scene.materials.len() as u32;
        scene.materials.push(convert_raster_material(am));
        idx
    } else {
        primary_mat
    };
    if !rp3.lights.is_empty() {
        scene.lights = rp3
            .lights
            .iter()
            .map(|l| {
                if l.is_point {
                    SceneLight3D::point(Vec3::from(l.vector), l.color.to_hdr(), l.intensity)
                } else {
                    SceneLight3D::directional(Vec3::from(l.vector), l.color.to_hdr(), l.intensity)
                }
            })
            .collect();
    }
    if let Some(sky) = rp3.ambient_sky {
        scene.ambient_sky = sky;
    }
    if let Some(gnd) = rp3.ambient_ground {
        scene.ambient_ground = gnd;
    }

    let center = rp3.center.eval(lt, audio);
    let rad = rp3.radius.eval(lt, audio);
    let sec = rp3.secondary.eval(lt, audio);
    let ang = rp3.angle_rad.eval(lt, audio);
    let scl = rp3.item_scale.eval(lt, audio);
    let every = rp3.accent_every.max(1);
    let mut insts = Vec::new();
    let mut wire_edges = Vec::new();

    match rp3.mode.as_str() {
        "burst" => {
            let n = rp3.count.clamp(1, 256);
            let mut rng = DeterministicRng::from_seed(rp3.seed ^ 0xB057_CAFE);
            let golden = std::f32::consts::PI * (3.0 - 5.0_f32.sqrt());
            for i in 0..n {
                let y = 1.0 - (i as f32 + 0.5) / (n as f32) * 2.0;
                let r_xy = (1.0 - y * y).max(0.0).sqrt();
                let theta = golden * i as f32 + (rng.next_f32() - 0.5) * 0.35;
                let dir = Vec3::new(theta.cos() * r_xy, y, theta.sin() * r_xy).normalize_or_zero();
                let dist = sec + rad * (0.45 + rng.next_f32() * 0.85);
                let pos = center + dir * dist;
                let spin = ang * (0.6 + rng.next_f32() * 1.4);
                let s_mul = 0.55 + rng.next_f32() * 0.9;
                let is_acc = i.is_multiple_of(every);
                let xf = Mat4::from_translation(pos)
                    * Mat4::from_euler(EulerRot::YXZ, spin + theta, spin * 0.7, spin * 0.4)
                    * Mat4::from_scale(scl * s_mul);
                let mut mi = MeshInstance3D::new(xf, if is_acc { accent_mat } else { primary_mat });
                if rp3.matte_breakout {
                    mi = mi.as_matte_breakout();
                }
                insts.push(mi);
                if is_acc && let Some(wc) = &rp3.accent_wireframe_box {
                    push_wire_box(
                        &mut wire_edges,
                        Mat4::from_translation(pos)
                            * Mat4::from_euler(EulerRot::YXZ, spin + theta, spin * 0.7, spin * 0.4),
                        scl * s_mul * 0.62,
                        1.4 * ui,
                        wc.to_hdr(),
                    );
                }
            }
        }
        "grid" => {
            let cols = rp3.cols.clamp(1, 24);
            let rows = rp3.rows.clamp(1, 24);
            let sp_x = if rad.abs() <= 1e-3 { 1.2 } else { rad };
            let sp_z = if sec.abs() <= 1e-3 { sp_x } else { sec };
            let ox = center.x - (cols - 1) as f32 * sp_x * 0.5;
            let oz = center.z - (rows - 1) as f32 * sp_z * 0.5;
            let mut idx = 0u32;
            for r in 0..rows {
                for c in 0..cols {
                    let px = ox + c as f32 * sp_x;
                    let pz = oz + r as f32 * sp_z;
                    let wave = ((c as f32 * 0.55 + r as f32 * 0.45 + ang).sin()) * 0.42;
                    let pos = Vec3::new(px, center.y + wave, pz);
                    let is_acc = idx.is_multiple_of(every);
                    let h_scl = Vec3::new(scl.x, (scl.y * (1.0 + wave * 0.45)).max(0.15), scl.z);
                    let xf = Mat4::from_translation(pos)
                        * Mat4::from_rotation_y(wave * 0.35)
                        * Mat4::from_scale(h_scl);
                    let mut mi =
                        MeshInstance3D::new(xf, if is_acc { accent_mat } else { primary_mat });
                    if rp3.matte_breakout {
                        mi = mi.as_matte_breakout();
                    }
                    insts.push(mi);
                    idx += 1;
                }
            }
        }
        "spiral" => {
            let n = rp3.count.clamp(1, 256);
            let rise = if sec.abs() <= 1e-3 { 5.0 } else { sec };
            for i in 0..n {
                let u = i as f32 / (n - 1).max(1) as f32;
                let a = ang + u * std::f32::consts::TAU * 2.0;
                let pos = Vec3::new(
                    center.x + a.cos() * rad,
                    center.y + (u - 0.5) * rise,
                    center.z + a.sin() * rad,
                );
                let is_acc = i.is_multiple_of(every);
                let xf = Mat4::from_translation(pos)
                    * Mat4::from_rotation_y(-a)
                    * Mat4::from_rotation_z(0.22)
                    * Mat4::from_scale(scl);
                let mut mi = MeshInstance3D::new(xf, if is_acc { accent_mat } else { primary_mat });
                if rp3.matte_breakout {
                    mi = mi.as_matte_breakout();
                }
                insts.push(mi);
            }
        }
        _ => {
            // "radial": 3D architectural orbital ring
            let n = rp3.count.clamp(1, 256);
            for i in 0..n {
                let u = i as f32 / n as f32;
                let a = ang + u * std::f32::consts::TAU;
                let y_wave = (a * 2.0 + ang).sin() * sec;
                let pos = Vec3::new(
                    center.x + a.cos() * rad,
                    center.y + y_wave,
                    center.z + a.sin() * rad,
                );
                let is_acc = i.is_multiple_of(every);
                let xf = Mat4::from_translation(pos)
                    * Mat4::from_rotation_y(-a)
                    * Mat4::from_rotation_x(0.25 * (a * 3.0).cos())
                    * Mat4::from_scale(scl);
                let mut mi = MeshInstance3D::new(xf, if is_acc { accent_mat } else { primary_mat });
                if rp3.matte_breakout {
                    mi = mi.as_matte_breakout();
                }
                insts.push(mi);
                if is_acc && let Some(wc) = &rp3.accent_wireframe_box {
                    push_wire_box(
                        &mut wire_edges,
                        Mat4::from_translation(pos) * Mat4::from_rotation_y(-a),
                        scl * 0.62,
                        1.4 * ui,
                        wc.to_hdr(),
                    );
                }
            }
        }
    }

    if !insts.is_empty() {
        scene.batches.push(MeshBatch3D {
            mesh_id: rp3.mesh_id,
            mesh_version: 1,
            instances: insts,
        });
    }
    if !wire_edges.is_empty() {
        cmd.wireframe_3d(&wire_edges, BlendMode::Alpha);
    }
}

fn eval_shape_2d(
    sp: &Shape2DSpec,
    lt: f64,
    audio: &AudioGpuFrame,
    sx: f32,
    sy: f32,
    ui: f32,
) -> Shape2D {
    let cx = sp.cx.eval(lt, audio) * sx;
    let cy = sp.cy.eval(lt, audio) * sy;
    let raw_w = sp.width.eval(lt, audio).max(1.0);
    let raw_h = {
        let h_val = sp.height.eval(lt, audio);
        if h_val <= 0.01 { raw_w } else { h_val }
    };
    let is_rect = matches!(sp.shape.as_str(), "rounded_rect" | "rect" | "box");
    let hw = if is_rect { raw_w * 0.5 * sx } else { raw_w * 0.5 * ui };
    let hh = if is_rect { raw_h * 0.5 * sy } else { raw_h * 0.5 * ui };

    let mut p0 = sp.param0.eval(lt, audio);
    let mut p1 = sp.param1.eval(lt, audio);
    let mut p2 = sp.param2.eval(lt, audio);

    let kind = match sp.shape.as_str() {
        "circle" | "ellipse" | "dot" => Shape2DKind::Circle,
        "ring" | "dashed_ring" => {
            p0 = if p0 <= 0.01 { 4.0 * ui } else { p0 * ui };
            if p2 <= 0.01 {
                p2 = 0.55;
            }
            Shape2DKind::Ring
        }
        "arc" | "gauge" => {
            p0 = if p0 <= 0.01 { 6.0 * ui } else { p0 * ui };
            Shape2DKind::Arc
        }
        "polygon" | "ngon" => {
            if p0 < 3.0 {
                p0 = 6.0;
            }
            Shape2DKind::Polygon
        }
        "swiss_sparkle" | "sparkle" => {
            if p0 < 3.0 {
                p0 = 4.0;
            }
            if p1 <= 0.01 {
                p1 = 0.20;
            }
            Shape2DKind::Star
        }
        "star" => {
            if p0 < 3.0 {
                p0 = 5.0;
            }
            if p1 <= 0.01 {
                p1 = 0.42;
            }
            Shape2DKind::Star
        }
        "cross" | "plus" => {
            if p0 <= 0.01 {
                p0 = 0.24;
            }
            Shape2DKind::Cross
        }
        "capsule" | "pill" => Shape2DKind::Capsule,
        "chevron" | "arrow" => {
            if p0 <= 0.01 {
                p0 = 0.28;
            }
            Shape2DKind::Chevron
        }
        _ => Shape2DKind::RoundedRect,
    };

    let fill_s = sp.fill_start.to_hdr();
    let mut s = Shape2D::new(kind, cx, cy, hw, hh, fill_s)
        .with_rotation(sp.rotation_rad.eval(lt, audio))
        .with_skew(sp.skew_x.eval(lt, audio))
        .with_corner_radius(sp.corner_radius.eval(lt, audio) * ui)
        .with_blend(sp.blend);
    s.params[0] = p0;
    s.params[1] = p1;
    s.params[2] = p2;

    if let Some(end_c) = &sp.fill_end {
        let end_h = end_c.to_hdr();
        match sp.gradient_mode.as_deref() {
            Some("radial") => s = s.with_radial_gradient(fill_s, end_h),
            Some("solid") => {}
            _ => s = s.with_linear_gradient(fill_s, end_h, sp.gradient_angle_rad.eval(lt, audio)),
        }
    }
    let sw = sp.stroke_width.eval(lt, audio);
    if sw > 0.01 {
        let sc = sp
            .stroke_color
            .as_ref()
            .map(|c| c.to_hdr())
            .unwrap_or(HdrColor::WHITE);
        s = s.with_stroke(sw * ui, sc);
    }
    if let Some([rx, ry, rw, rh]) = sp.clip_rect {
        s = s.with_clip_rect(rx * sx, ry * sy, rw * sx, rh * sy);
    }
    s
}

fn eval_repeater_2d(
    rp: &Repeater2DSpec,
    lt: f64,
    audio: &AudioGpuFrame,
    sx: f32,
    sy: f32,
    ui: f32,
    out: &mut Vec<Shape2D>,
) {
    let tpl = eval_shape_2d(&rp.template, lt, audio, sx, sy, ui);
    let end_c = rp.end_color.as_ref().map(|c| c.to_hdr());
    let items = match rp.mode.as_str() {
        "radial" | "orbit" => Repeater2D::radial(
            tpl,
            rp.count,
            Vec2::new(rp.center_x.eval(lt, audio) * sx, rp.center_y.eval(lt, audio) * sy),
            rp.radius.eval(lt, audio) * ui,
            rp.start_angle_rad.eval(lt, audio),
            rp.sweep_angle_rad.eval(lt, audio),
            rp.align_tangent,
            end_c,
        ),
        "grid" | "matrix" => Repeater2D::grid(
            tpl,
            Vec2::new(rp.center_x.eval(lt, audio) * sx, rp.center_y.eval(lt, audio) * sy),
            rp.cols,
            rp.rows,
            rp.delta_x.eval(lt, audio) * sx,
            rp.delta_y.eval(lt, audio) * sy,
            rp.delta_rot.eval(lt, audio),
            end_c,
        ),
        _ => Repeater2D::linear(
            tpl,
            rp.count,
            Vec2::new(rp.delta_x.eval(lt, audio) * sx, rp.delta_y.eval(lt, audio) * sy),
            rp.delta_rot.eval(lt, audio),
            rp.scale_step.eval(lt, audio),
            end_c,
        ),
    };
    out.extend(items);
}

#[allow(clippy::too_many_arguments)]
fn eval_path_2d(
    pp: &Path2DSpec,
    lt: f64,
    audio: &AudioGpuFrame,
    sx: f32,
    sy: f32,
    ui: f32,
    filled_out: &mut Vec<FilledMesh2D>,
    cmd: &mut DrawStream,
) {
    let base = Path2D::from_svg_d(&pp.svg_d);
    let offset = Vec2::new(pp.offset_x.eval(lt, audio) * sx, pp.offset_y.eval(lt, audio) * sy);
    let rot = pp.rotation_rad.eval(lt, audio);
    let scl = Vec2::new(pp.scale_x.eval(lt, audio) * ui, pp.scale_y.eval(lt, audio) * ui);
    let xformed = base.transformed(offset, rot, scl);

    if let Some(fs) = &pp.fill_start {
        let start_c = fs.to_hdr();
        let end_c = pp.fill_end.as_ref().map(|c| c.to_hdr()).unwrap_or(start_c);
        let mesh = xformed.to_filled_mesh(
            start_c,
            end_c,
            pp.gradient_angle_rad.eval(lt, audio),
            pp.blend,
            0.75 * ui,
        );
        if !mesh.indices.is_empty() {
            filled_out.push(mesh);
        }
    }

    let sw = pp.stroke_width.eval(lt, audio);
    if sw > 0.05 {
        let s_start = pp
            .stroke_start
            .as_ref()
            .map(|c| c.to_hdr())
            .unwrap_or(HdrColor::WHITE);
        let s_end = pp
            .stroke_end
            .as_ref()
            .map(|c| c.to_hdr())
            .unwrap_or(s_start);
        xformed.emit_trimmed_stroke(
            cmd,
            sw * ui,
            0.85 * ui,
            s_start,
            s_end,
            pp.blend,
            pp.trim_start.eval(lt, audio),
            pp.trim_end.eval(lt, audio),
            pp.trim_offset.eval(lt, audio),
            0.75 * ui,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn eval_math_curve_2d(
    mc: &MathCurve2DSpec,
    lt: f64,
    audio: &AudioGpuFrame,
    sx: f32,
    sy: f32,
    ui: f32,
    cmd: &mut DrawStream,
    shapes_out: &mut Vec<Shape2D>,
) {
    let cx = mc.cx.eval(lt, audio) * sx;
    let cy = mc.cy.eval(lt, audio) * sy;
    let sz_x = mc.size_x.eval(lt, audio);
    let sz_y = mc.size_y.eval(lt, audio);
    let p0 = mc.param0.eval(lt, audio);
    let p1 = mc.param1.eval(lt, audio);
    let phase = mc.phase_rad.eval(lt, audio);
    let samples = (mc.samples as usize).clamp(16, 512);

    let (pts, closed) = match mc.curve.as_str() {
        "lissajous" => (
            MathCurve2D::lissajous(
                Vec2::new(cx, cy),
                sz_x * ui,
                if sz_y.abs() <= 0.01 { sz_x * ui } else { sz_y * ui },
                p0.max(0.5),
                p1.max(0.5),
                phase,
                samples,
            ),
            true,
        ),
        "rose" | "rose_curve" => (
            MathCurve2D::rose_curve(Vec2::new(cx, cy), sz_x * ui, p0.max(1.0), phase, samples),
            true,
        ),
        "heart" | "heart_curve" => (
            MathCurve2D::heart_curve(Vec2::new(cx, cy), sz_x * ui, samples),
            true,
        ),
        "spiral" => (
            MathCurve2D::spiral(
                Vec2::new(cx, cy),
                sz_y * ui,
                sz_x * ui,
                p0.max(0.25),
                phase,
                samples,
            ),
            false,
        ),
        _ => (
            MathCurve2D::sine_wave(
                Vec2::new(cx, cy),
                sz_x * sx,
                if sz_y.abs() <= 0.01 { 60.0 * ui } else { sz_y * ui },
                p0.max(0.25),
                phase,
                samples,
            ),
            false,
        ),
    };

    if pts.len() < 2 {
        return;
    }

    let t0 = mc.trim_start.eval(lt, audio);
    let t1 = mc.trim_end.eval(lt, audio);
    let t_off = mc.trim_offset.eval(lt, audio);
    let s_col = mc.start_color.to_hdr();
    let e_col = mc.end_color.as_ref().map(|c| c.to_hdr()).unwrap_or(s_col);
    let width = mc.width_px.eval(lt, audio).max(0.5) * ui;

    let leading_pt = MathCurve2D::emit_trimmed_polyline(
        &pts,
        closed,
        cmd,
        width,
        0.85 * ui,
        s_col,
        e_col,
        mc.blend,
        t0,
        t1,
        t_off,
    );

    if mc.show_tangent_dot
        && let Some(tip) = leading_pt
    {
        let dc = mc.dot_color.as_ref().map(|c| c.to_hdr()).unwrap_or(e_col);
        shapes_out.push(
            Shape2D::circle(tip.x, tip.y, (width * 2.2).max(5.5 * ui), dc)
                .with_stroke(1.6 * ui, HdrColor::WHITE),
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn eval_matte_group_2d(
    mg: &MatteGroup2DSpec,
    lt: f64,
    audio: &AudioGpuFrame,
    sx: f32,
    sy: f32,
    ui: f32,
    image_registry: &HashMap<String, (u64, ImageAsset)>,
    text_engine: &TextEngine,
    images_out: &mut Vec<ImageAsset>,
    glyph_bitmaps: &mut Vec<vmotion_core::GlyphBitmap>,
    matte_groups_out: &mut Vec<MatteGroup2D>,
) {
    let mut group = MatteGroup2D {
        invert: mg.invert,
        ..Default::default()
    };
    for sp in &mg.matte_shapes {
        group
            .matte_shapes
            .push(eval_shape_2d(sp, lt, audio, sx, sy, ui));
    }
    for mt in &mg.matte_texts {
        if mt.text.is_empty() {
            continue;
        }
        let fs = mt.font_size * ui;
        let fam = text_engine.resolve_editorial_family(&mt.family);
        let al = match mt.align.as_str() {
            "left" => TextAlign::Left,
            "right" => TextAlign::Right,
            _ => TextAlign::Center,
        };
        let style = TextStyle {
            font_size: fs,
            line_height: fs * 1.08,
            family: fam,
            weight: mt.weight,
            align: al,
            color: HdrColor::WHITE,
            shadow: None,
            glow: None,
            blend: BlendMode::Alpha,
        };
        let opts = TypographyOptions {
            italic: mt.italic,
            letter_spacing_px: mt.letter_spacing.eval(lt, audio) * ui,
            vertical: mt.vertical,
            rotation_rad: mt.rotation_rad.eval(lt, audio),
            skew_x: mt.skew_x.eval(lt, audio),
            ..Default::default()
        };
        let _ = text_engine.layout_editorial_text(
            &mt.text,
            mt.x.eval(lt, audio) * sx,
            mt.y.eval(lt, audio) * sy,
            mt.width * sx,
            mt.height * sy,
            &style,
            &opts,
            glyph_bitmaps,
            &mut group.matte_glyphs,
        );
    }
    for sp in &mg.content_shapes {
        group
            .content_shapes
            .push(eval_shape_2d(sp, lt, audio, sx, sy, ui));
    }
    for rp in &mg.content_repeaters {
        eval_repeater_2d(rp, lt, audio, sx, sy, ui, &mut group.content_shapes);
    }
    if let Some(img_id) = &mg.content_image_id
        && let Some((num_id, asset)) = image_registry.get(img_id)
    {
        if !images_out.iter().any(|im| im.id == *num_id) {
            images_out.push(asset.clone());
        }
        let [rx, ry, rw, rh] = mg.content_image_rect.unwrap_or([0.0, 0.0, 1920.0, 1080.0]);
        group.content_images.push(ImageQuad2D::new(
            *num_id,
            rx * sx,
            ry * sy,
            rw * sx,
            rh * sy,
        ));
    }
    matte_groups_out.push(group);
}

fn resolve_text_tokens(
    raw: &str,
    ctx: &EvalContext<'_>,
    bpm: f64,
    total_dur: f64,
    shot_prog: f32,
) -> (String, f32) {
    if raw == "$LYRIC" {
        if let Some(l) = ctx.lyric.as_ref() {
            return (l.text.clone(), l.progress);
        }
        return (String::new(), 0.0);
    }
    let t = ctx.clock.seconds();
    let tc = format!(
        "{:02}:{:05.2} / {:02}:{:05.2}",
        (t as u32) / 60,
        t % 60.0,
        (total_dur as u32) / 60,
        total_dur % 60.0
    );
    let out = raw
        .replace("$TIMECODE", &tc)
        .replace("$FRAME", &format!("{:04}", ctx.clock.frame))
        .replace("$BPM", &format!("{bpm:.0}"));
    (out, shot_prog)
}

fn convert_raster_material(m: &RasterMaterialSpec) -> MeshMaterial3D {
    let base = m.base_color.to_hdr();
    let mut out = MeshMaterial3D {
        base_color: base.to_array(),
        emissive: [base.r, base.g, base.b, m.emissive_strength.max(0.0)],
        roughness: m.roughness.clamp(0.04, 1.0),
        metallic: m.metallic.clamp(0.0, 1.0),
        rim_strength: m.rim_strength,
        shading: m.shading,
        wireframe_overlay: 0.0,
        wireframe_color: [0.04, 0.04, 0.05],
    };
    if m.wireframe_overlay > 0.001 {
        out = out.with_wireframe(m.wireframe_overlay, m.wireframe_color.to_hdr());
    }
    out
}

fn convert_rt_material(m: &RtMaterialSpec) -> RtMaterial {
    let col = m.color.to_hdr();
    match m.preset.as_str() {
        "metal" => RtMaterial::metal(col, m.roughness),
        "glass" => RtMaterial::glass(col, m.ior, m.roughness),
        "prism_glass" => RtMaterial::prism_glass(col, m.ior, m.strength.clamp(0.0, 0.12)),
        "diamond" => RtMaterial::diamond(col),
        "frosted_glass" => RtMaterial::frosted_glass(col, m.ior, m.roughness),
        "emissive" => RtMaterial::emissive(col, m.strength, None),
        _ => RtMaterial::diffuse(col, m.roughness),
    }
}

fn build_mesh(
    id: u64,
    mesh_gen: &MeshGeneratorSpec,
    gltfs: &HashMap<String, vmotion_assets::LoadedGltfScene>,
) -> Result<RtMesh, ProjectError> {
    Ok(match mesh_gen {
        MeshGeneratorSpec::DisplacedCraterTerrain {
            size_x,
            size_z,
            grid_n,
            height_scale,
            crater_radius,
            crater_depth,
            seed,
        } => RtMesh::displaced_crater_terrain(
            id,
            *size_x,
            *size_z,
            *grid_n,
            *height_scale,
            *crater_radius,
            *crater_depth,
            *seed,
        ),
        MeshGeneratorSpec::BeveledMonolith { half, bevel } => {
            RtMesh::beveled_monolith(id, Vec3::from(*half), *bevel)
        }
        MeshGeneratorSpec::ContainmentCanister {
            radius,
            height,
            segs,
        } => RtMesh::containment_canister(id, *radius, *height, *segs),
        MeshGeneratorSpec::SplinePianoRibbon {
            key_count,
            radius,
            arc_rad,
            rise_y,
        } => RtMesh::spline_piano_ribbon(id, *key_count, *radius, *arc_rad, *rise_y),
        MeshGeneratorSpec::PlaneXz { size_x, size_z } => RtMesh::plane_xz(id, *size_x, *size_z),
        MeshGeneratorSpec::Box { half } => RtMesh::box_mesh(id, Vec3::from(*half)),
        MeshGeneratorSpec::UvSphere {
            radius,
            rings,
            segs,
        } => RtMesh::uv_sphere(id, *radius, *rings, *segs),
        MeshGeneratorSpec::Torus {
            major,
            minor,
            major_segs,
            minor_segs,
        } => RtMesh::torus(id, *major, *minor, *major_segs, *minor_segs),
        MeshGeneratorSpec::CrystalOctahedron { radius, height } => {
            RtMesh::crystal_octahedron(id, *radius, *height)
        }
        MeshGeneratorSpec::GothicArch {
            span,
            pier_height,
            apex_height,
            thickness,
            depth,
            segs,
        } => RtMesh::gothic_arch(
            id,
            *span,
            *pier_height,
            *apex_height,
            *thickness,
            *depth,
            *segs,
        ),
        MeshGeneratorSpec::TriangularPrism { radius, height } => {
            RtMesh::triangular_prism(id, *radius, *height)
        }
        MeshGeneratorSpec::CutDiamond { radius, facets } => {
            RtMesh::cut_diamond(id, *radius, *facets)
        }
        MeshGeneratorSpec::GlassChalice { scale, segs } => RtMesh::glass_chalice(id, *scale, *segs),
        MeshGeneratorSpec::GlassLens {
            radius,
            thickness,
            segs,
        } => RtMesh::glass_lens(id, *radius, *thickness, *segs),
        MeshGeneratorSpec::GeodesicIcosahedron {
            radius,
            subdivisions,
        } => RtMesh::geodesic_icosahedron(id, *radius, *subdivisions),
        MeshGeneratorSpec::GyroAstrolabe {
            outer_radius,
            ring_thickness,
            rings,
        } => RtMesh::gyro_astrolabe(id, *outer_radius, *ring_thickness, *rings),
        MeshGeneratorSpec::SteppedMonolith { half, steps } => {
            RtMesh::stepped_monolith(id, Vec3::from(*half), *steps)
        }
        MeshGeneratorSpec::GltfRef {
            model_id,
            mesh_index,
        } => {
            let loaded = gltfs.get(model_id).ok_or_else(|| {
                ProjectError::Validation(format!("missing glTF model `{model_id}`"))
            })?;
            let mut m = loaded
                .meshes
                .get(*mesh_index)
                .or_else(|| loaded.meshes.first())
                .cloned()
                .ok_or_else(|| {
                    ProjectError::Validation(format!("glTF `{model_id}` contains no meshes"))
                })?;
            m.id = id;
            m
        }
    })
}
