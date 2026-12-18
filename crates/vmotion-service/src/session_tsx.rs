//! `video.tsx` runtime host helper for [`crate::session`]:
//! loads `TsxProjectRuntime`, discovers embedded `<Music>`, `<Model3D>`, `<NleSequence>`,
//! and `<Audio>` attachments on frame 0 without executing privileged escape hatches prematurely,
//! wires deterministic audio mixing + `MusicTriggerTrack`, and evaluates frames with live
//! [`OverridesStore`] non-destructive overrides.

use crate::error::{ServiceError, ServiceResult};
use crate::overrides::OverridesStore;
use crate::trust::check_path_inside_root;
use glam::{EulerRot, Mat4, Vec3};
use serde_json::Value as JsonValue;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use vmotion_assets::{
    FontFamily, TextAlign, TextEngine, TextStyle, generate_cyber_teal_orange_lut,
    load_cube_lut_file, load_image_file,
};
use vmotion_audio::{
    AudioClip, AudioMixer, AudioTimeline, AudioTrack, BeatPeak, LyricsTrack, MixLoudnessReport,
};
use vmotion_core::{
    BeatClock, BlendMode, ColorGrade3Way, CustomShaderPass, FrameClock, FramePlan, HdrColor,
    ImageAsset, ImageQuad2D, Lut3D, RasterScene3D, Rational, TransitionSpec,
};
use vmotion_media::VideoClipDecoder;
use vmotion_model3d::{
    CompiledModel3D, Model3DSpec, compile_model3d, to_raster_scene_3d_with_transform,
};
use vmotion_music::{MusicSongSpec, MusicTriggerTrack, render_song_with_fps};
use vmotion_nle::{
    MediaKind, NleSequenceSpec, SubtitleAlign, compile_audio_clips, evaluate_nle_frame,
};
use vmotion_project::{
    load_model3d_file, load_music_song_file, load_nle_sequence_file, resolve_asset_path,
};
use vmotion_runtime::{
    EvaluatedNodeMeta, OverridesMap, RuntimeAudioInput, RuntimeError, TrustPolicy,
    TsxProjectRuntime, compile_jsx_to_frame,
};

struct EmbeddedModel3D {
    mesh_id_base: u64,
    spec: Model3DSpec,
    compiled: CompiledModel3D,
    clip: Option<String>,
    time_offset_sec: f64,
    position: Vec3,
    rotation: Vec3,
    scale: Vec3,
}

struct EmbeddedNle {
    seq: NleSequenceSpec,
    time_offset_sec: f64,
    images: HashMap<String, (u64, ImageAsset)>,
    videos: HashMap<String, (u64, VideoClipDecoder)>,
    luts: HashMap<String, Lut3D>,
}

/// Active `video.tsx` runtime with wired audio, `MusicTriggerTrack`, `Model3D`, `NleSequence`,
/// and non-destructive `OverridesMap`.
pub(crate) struct TsxLoadedProject {
    pub(crate) runtime: TsxProjectRuntime,
    pub(crate) entry_path: PathBuf,
    pub(crate) project_dir: PathBuf,
    pub(crate) override_size: Option<(u32, u32)>,
    pub(crate) audio_track: AudioTrack,
    pub(crate) loudness: MixLoudnessReport,
    pub(crate) audio_timeline: AudioTimeline,
    pub(crate) lyrics: LyricsTrack,
    pub(crate) beat_peaks: Vec<BeatPeak>,
    pub(crate) music_song: Option<MusicSongSpec>,
    pub(crate) music_triggers: Option<MusicTriggerTrack>,
    embedded_models: Vec<EmbeddedModel3D>,
    embedded_nles: Vec<EmbeddedNle>,
    overrides_map: OverridesMap,
    text_engine: TextEngine,
}

impl TsxLoadedProject {
    /// Load a `video.tsx` entry file under `trust` policy and wire all discovered domain engines.
    pub(crate) fn load(
        entry_path: &Path,
        trust: TrustPolicy,
        overrides: &OverridesStore,
        override_size: Option<(u32, u32)>,
    ) -> ServiceResult<Self> {
        let project_dir = entry_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf();

        let runtime = TsxProjectRuntime::load_file(entry_path, JsonValue::Null, trust)?;
        let cfg = runtime.config().clone();
        let (width, height) = override_size.unwrap_or((cfg.width, cfg.height));
        let fps = cfg.fps;
        let total_frames = cfg.duration_frames();

        // Run a sandbox-safe JSX discovery pass on frame 0 (does NOT spawn Python/WebView2 yet)
        let probe_clock = FrameClock::new(0, total_frames, fps, width, height, cfg.seed)?;
        let probe_audio = RuntimeAudioInput {
            bpm: cfg.bpm,
            beat_offset_sec: cfg.beat_offset_sec,
            beats_per_bar: cfg.beats_per_bar,
            ..RuntimeAudioInput::default()
        };
        let probe_tree = runtime.js().evaluate_jsx(probe_clock, &probe_audio)?;
        let overrides_map = overrides.to_runtime_overrides();
        // Use a throwaway TextEngine so frame-0 probe never consumes glyphs from runtime.text_engine().
        let probe_text_engine = TextEngine::new();
        let probe_frame = compile_jsx_to_frame(
            &probe_tree,
            runtime.config(),
            &project_dir,
            &probe_text_engine,
            Some(&overrides_map),
        )?;

        // Enforce SafePreview out-of-tree asset read guard for every discovered asset path
        if !trust.is_trusted() {
            for asset in &probe_frame.asset_paths {
                let target = resolve_asset_path(&project_dir, &asset.path);
                check_path_inside_root(&project_dir, &target)?;
            }
        }

        // 1. Audio mixer: <Music>, config.audio, <NleSequence> audio, and <Audio> clips
        let mut mixer = AudioMixer::new(48_000);
        mixer.target_lufs = Some(-14.0);
        let mut added_audio = false;
        let mut music_song: Option<MusicSongSpec> = None;
        let mut music_triggers: Option<MusicTriggerTrack> = None;

        // Wire embedded <Music> specs (first spec provides triggers, all mix into master)
        for m_val in &probe_frame.embedded_music_specs {
            if let Some(song) = parse_embedded_music_spec(&project_dir, trust, m_val)? {
                let rendered = render_song_with_fps(&song, &project_dir, 48_000, fps)?;
                mixer.add_clip(AudioClip::new(rendered.master, 0.0).with_fades(0.005, 0.05));
                if music_song.is_none() {
                    music_song = Some(song);
                    music_triggers = Some(rendered.triggers);
                }
                added_audio = true;
            }
        }

        // Wire `config.audio` string path if provided
        if let Some(audio_cfg) = &cfg.audio
            && let Some(raw_path) = audio_cfg.as_str()
            && !raw_path.is_empty()
        {
            let abs = resolve_guarded_path(&project_dir, raw_path, trust)?;
            if abs.is_file() {
                let lower = raw_path.to_ascii_lowercase();
                if lower.ends_with(".vmmusic.json") || lower.ends_with(".mid") || lower.ends_with(".midi") {
                    let song = load_music_song_file(&abs)?;
                    let rendered = render_song_with_fps(&song, &project_dir, 48_000, fps)?;
                    mixer.add_clip(AudioClip::new(rendered.master, 0.0).with_fades(0.005, 0.05));
                    if music_song.is_none() {
                        music_song = Some(song);
                        music_triggers = Some(rendered.triggers);
                    }
                    added_audio = true;
                } else {
                    let track = AudioTrack::from_file(&abs)?;
                    mixer.add_clip(AudioClip::new(track, 0.0).with_fades(0.01, 0.05));
                    added_audio = true;
                }
            }
        }

        // Wire collected `<Audio>` clips
        for clip in &probe_frame.audio_clips {
            let abs = resolve_guarded_path(&project_dir, &clip.src, trust)?;
            if abs.is_file() {
                let track = AudioTrack::from_file(&abs)?;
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
        }

        // 2. Wire embedded `<Model3D>` specs
        let mut embedded_models = Vec::new();
        for (idx, m_val) in probe_frame.embedded_model3d_specs.iter().enumerate() {
            if let Some(m3d) = prepare_embedded_model3d(&project_dir, trust, idx, m_val)? {
                embedded_models.push(m3d);
            }
        }

        // 3. Wire embedded `<NleSequence>` specs + audio clips
        let mut embedded_nles = Vec::new();
        let mut next_asset_id: u64 = 75_000;
        for nle_val in &probe_frame.embedded_nle_specs {
            if let Some((nle, nle_has_audio)) = prepare_embedded_nle(
                &project_dir,
                trust,
                (width, height),
                &mut next_asset_id,
                &mut mixer,
                nle_val,
            )? {
                added_audio |= nle_has_audio;
                embedded_nles.push(nle);
            }
        }

        let _ = added_audio;
        let (audio_track, loudness) = mixer.mix_down(cfg.duration_sec.max(0.05));
        let beat_clock = BeatClock::new(
            cfg.bpm.max(1.0),
            cfg.beat_offset_sec,
            cfg.beats_per_bar.max(1),
        )?;
        let audio_timeline = AudioTimeline::analyze(&audio_track, fps, total_frames, Some(beat_clock));
        let beat_peaks = audio_timeline.detect_beat_peaks(0.55, 0.28);

        // 4. Parse optional `config.lyrics` (file path or inline LRC/SRT)
        let lyrics = parse_tsx_lyrics(&project_dir, trust, cfg.lyrics.as_deref(), cfg.duration_sec)?;

        Ok(Self {
            runtime,
            entry_path: entry_path.to_path_buf(),
            project_dir,
            override_size,
            audio_track,
            loudness,
            audio_timeline,
            lyrics,
            beat_peaks,
            music_song,
            music_triggers,
            embedded_models,
            embedded_nles,
            overrides_map,
            text_engine: TextEngine::new(),
        })
    }

    pub(crate) fn set_overrides(&mut self, overrides: &OverridesStore) {
        self.overrides_map = overrides.to_runtime_overrides();
    }

    pub(crate) fn dimensions(&self) -> (u32, u32) {
        let cfg = self.runtime.config();
        self.override_size.unwrap_or((cfg.width, cfg.height))
    }

    pub(crate) fn fps(&self) -> Rational {
        self.runtime.config().fps
    }

    pub(crate) fn total_frames(&self) -> u64 {
        self.runtime.config().duration_frames()
    }

    pub(crate) fn duration_sec(&self) -> f64 {
        self.runtime.config().duration_sec
    }

    pub(crate) fn bpm(&self) -> f64 {
        self.runtime.config().bpm
    }

    pub(crate) fn title(&self) -> String {
        self.runtime.config().title.clone().unwrap_or_else(|| {
            self.entry_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("video")
                .to_owned()
        })
    }

    pub(crate) fn base_clock(&self) -> ServiceResult<FrameClock> {
        let cfg = self.runtime.config();
        let (w, h) = self.dimensions();
        Ok(FrameClock::new(0, cfg.duration_frames(), cfg.fps, w, h, cfg.seed)?)
    }

    pub(crate) fn loaded_modules(&self) -> Vec<PathBuf> {
        self.runtime.js().loaded_modules()
    }

    pub(crate) fn primary_model3d_spec(&self) -> Option<&Model3DSpec> {
        self.embedded_models.first().map(|m| &m.spec)
    }

    pub(crate) fn primary_nle_spec(&self) -> Option<&NleSequenceSpec> {
        self.embedded_nles.first().map(|n| &n.seq)
    }

    fn build_runtime_audio(&self, clock: FrameClock) -> RuntimeAudioInput {
        let cfg = self.runtime.config();
        let triggers_json = self
            .music_triggers
            .as_ref()
            .and_then(|mt| mt.frame_at(clock.frame as usize))
            .and_then(|tf| serde_json::to_value(tf).ok());
        RuntimeAudioInput {
            gpu: *self.audio_timeline.frame_at(clock.frame),
            lyric: self.lyrics.at_seconds(clock.seconds()),
            music_triggers: triggers_json,
            bpm: cfg.bpm,
            beat_offset_sec: cfg.beat_offset_sec,
            beats_per_bar: cfg.beats_per_bar,
        }
    }

    pub(crate) fn inspect_nodes(&self, clock: FrameClock) -> ServiceResult<Vec<EvaluatedNodeMeta>> {
        let rt_audio = self.build_runtime_audio(clock);
        let tree = self.runtime.js().evaluate_jsx(clock, &rt_audio)?;
        let scratch_text = TextEngine::new();
        let compiled = compile_jsx_to_frame(&tree, self.runtime.config(), &self.project_dir, &scratch_text, Some(&self.overrides_map))?;
        Ok(compiled.nodes)
    }

    pub(crate) fn eval_frame(&mut self, clock: FrameClock) -> ServiceResult<(FramePlan, Vec<EvaluatedNodeMeta>)> {
        let rt_audio = self.build_runtime_audio(clock);
        let mut compiled = self
            .runtime
            .evaluate_frame(clock, &rt_audio, Some(&self.overrides_map))
            .map_err(map_runtime_err)?;
        for m3d in &self.embedded_models {
            merge_embedded_model3d(m3d, clock.seconds(), &mut compiled.plan.raster_3d);
        }
        for nle in &self.embedded_nles {
            merge_embedded_nle(nle, clock, &self.text_engine, &mut compiled.plan);
        }
        Ok((compiled.plan, compiled.nodes))
    }
}

fn map_runtime_err(err: RuntimeError) -> ServiceError {
    match err {
        RuntimeError::UntrustedSandbox { feature, path } => ServiceError::UntrustedWorkspace {
            feature: feature.to_owned(),
            path,
        },
        other => ServiceError::Runtime(other),
    }
}

fn resolve_guarded_path(
    project_dir: &Path,
    raw: &str,
    trust: TrustPolicy,
) -> ServiceResult<PathBuf> {
    let abs = resolve_asset_path(project_dir, raw);
    if !trust.is_trusted() {
        check_path_inside_root(project_dir, &abs)?;
    }
    Ok(abs)
}

fn parse_tsx_lyrics(
    project_dir: &Path,
    trust: TrustPolicy,
    lyrics_opt: Option<&str>,
    duration_sec: f64,
) -> ServiceResult<LyricsTrack> {
    let Some(raw) = lyrics_opt else {
        return Ok(LyricsTrack::default());
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(LyricsTrack::default());
    }
    if !trimmed.contains('\n') && (trimmed.ends_with(".lrc") || trimmed.ends_with(".srt")) {
        let abs = resolve_guarded_path(project_dir, trimmed, trust)?;
        if abs.is_file() {
            let txt = std::fs::read_to_string(&abs)?;
            return Ok(if trimmed.ends_with(".srt") {
                LyricsTrack::parse_srt(&txt)
            } else {
                LyricsTrack::parse_lrc(&txt, duration_sec)
            });
        }
    }
    if trimmed.contains("-->") {
        Ok(LyricsTrack::parse_srt(trimmed))
    } else {
        Ok(LyricsTrack::parse_lrc(trimmed, duration_sec))
    }
}

fn parse_embedded_music_spec(
    project_dir: &Path,
    trust: TrustPolicy,
    val: &JsonValue,
) -> ServiceResult<Option<MusicSongSpec>> {
    if let Some(src) = val.get("src").and_then(JsonValue::as_str)
        && !src.is_empty()
    {
        let abs = resolve_guarded_path(project_dir, src, trust)?;
        return Ok(Some(load_music_song_file(&abs)?));
    }
    if let Ok(song) = serde_json::from_value::<MusicSongSpec>(val.clone())
        && !song.channels.is_empty()
    {
        return Ok(Some(song));
    }
    Ok(None)
}

fn prepare_embedded_model3d(
    project_dir: &Path,
    trust: TrustPolicy,
    idx: usize,
    val: &JsonValue,
) -> ServiceResult<Option<EmbeddedModel3D>> {
    let spec_opt = if let Some(src) = val.get("src").and_then(JsonValue::as_str)
        && !src.is_empty()
    {
        let abs = resolve_guarded_path(project_dir, src, trust)?;
        Some(load_model3d_file(&abs)?)
    } else {
        serde_json::from_value::<Model3DSpec>(val.clone()).ok()
    };

    let Some(spec) = spec_opt else {
        return Ok(None);
    };
    let compiled = compile_model3d(&spec)?;
    let clip = val
        .get("clip")
        .or_else(|| val.get("animation"))
        .and_then(JsonValue::as_str)
        .map(str::to_owned);
    let time_offset_sec = val
        .get("timeOffsetSec")
        .or_else(|| val.get("time_offset_sec"))
        .and_then(JsonValue::as_f64)
        .unwrap_or(0.0);
    let position = parse_json_vec3(val.get("position"), Vec3::ZERO);
    let rotation = parse_json_vec3(val.get("rotation"), Vec3::ZERO);
    let scale = parse_json_vec3(val.get("scale"), Vec3::ONE);

    Ok(Some(EmbeddedModel3D {
        mesh_id_base: 120_000 + (idx as u64) * 10_000,
        spec,
        compiled,
        clip,
        time_offset_sec,
        position,
        rotation,
        scale,
    }))
}

fn parse_json_vec3(val: Option<&JsonValue>, default: Vec3) -> Vec3 {
    let Some(arr) = val.and_then(JsonValue::as_array) else {
        if let Some(s) = val.and_then(JsonValue::as_f64) {
            return Vec3::splat(s as f32);
        }
        return default;
    };
    if arr.len() >= 3 {
        Vec3::new(
            arr[0].as_f64().unwrap_or(f64::from(default.x)) as f32,
            arr[1].as_f64().unwrap_or(f64::from(default.y)) as f32,
            arr[2].as_f64().unwrap_or(f64::from(default.z)) as f32,
        )
    } else {
        default
    }
}

fn merge_embedded_model3d(
    m3d: &EmbeddedModel3D,
    seconds: f64,
    raster_3d: &mut Option<RasterScene3D>,
) {
    let xform = Mat4::from_translation(m3d.position)
        * Mat4::from_euler(EulerRot::YXZ, m3d.rotation.y, m3d.rotation.x, m3d.rotation.z)
        * Mat4::from_scale(m3d.scale);
    let sub = to_raster_scene_3d_with_transform(
        &m3d.compiled,
        m3d.clip.as_deref(),
        (seconds + m3d.time_offset_sec).max(0.0),
        xform,
        None,
    );
    let scene = raster_3d.get_or_insert_with(RasterScene3D::default);
    let mat_base = scene.materials.len() as u32;
    let bone_base = scene.bone_matrices.len() as u32;
    let id_base = m3d.mesh_id_base;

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
    if scene.lights.is_empty() && !sub.lights.is_empty() {
        scene.lights = sub.lights;
    }
}

fn prepare_embedded_nle(
    project_dir: &Path,
    trust: TrustPolicy,
    target_size: (u32, u32),
    next_asset_id: &mut u64,
    mixer: &mut AudioMixer,
    val: &JsonValue,
) -> ServiceResult<Option<(EmbeddedNle, bool)>> {
    let seq_opt = if let Some(src) = val.get("src").and_then(JsonValue::as_str)
        && !src.is_empty()
    {
        let abs = resolve_guarded_path(project_dir, src, trust)?;
        Some(load_nle_sequence_file(&abs)?)
    } else {
        serde_json::from_value::<NleSequenceSpec>(val.clone()).ok()
    };

    let Some(seq) = seq_opt else {
        return Ok(None);
    };

    let mut images = HashMap::new();
    let mut videos = HashMap::new();
    let mut luts = HashMap::new();

    for item in seq.media_pool.values() {
        let playback = vmotion_nle::resolve_playback_media_path(item, seq.use_proxies);
        let key = playback.to_owned();
        match item.kind {
            MediaKind::Image => {
                if let std::collections::hash_map::Entry::Vacant(e) = images.entry(key) {
                    let abs = resolve_guarded_path(project_dir, playback, trust)?;
                    if abs.is_file() {
                        *next_asset_id += 1;
                        let img = load_image_file(&abs, *next_asset_id)?;
                        e.insert((*next_asset_id, img));
                    }
                }
            }
            MediaKind::Video => {
                if let std::collections::hash_map::Entry::Vacant(e) = videos.entry(key) {
                    let abs = resolve_guarded_path(project_dir, playback, trust)?;
                    if abs.is_file() {
                        *next_asset_id += 1;
                        let dec = VideoClipDecoder::open(&abs, Some(target_size))?;
                        e.insert((*next_asset_id, dec));
                    }
                }
            }
            MediaKind::Lut => {
                if let std::collections::hash_map::Entry::Vacant(e) = luts.entry(key) {
                    *next_asset_id += 1;
                    let lut = if playback == "builtin:cyber_teal_orange" {
                        generate_cyber_teal_orange_lut(*next_asset_id, 17, 1.0)
                    } else {
                        let abs = resolve_guarded_path(project_dir, playback, trust)?;
                        load_cube_lut_file(&abs, *next_asset_id, 1.0)?
                    };
                    e.insert(lut);
                }
            }
            MediaKind::Audio => {}
        }
    }

    let mut added_audio = false;
    let time_offset_sec = val
        .get("timeOffsetSec")
        .or_else(|| val.get("time_offset_sec"))
        .and_then(JsonValue::as_f64)
        .unwrap_or(0.0);

    for ac in compile_audio_clips(&seq)? {
        let abs = resolve_guarded_path(project_dir, &ac.media_path, trust)?;
        if abs.is_file() {
            let track = AudioTrack::from_file(&abs)?;
            let mut clip = AudioClip::new(track, (ac.timeline_start_sec - time_offset_sec).max(0.0))
                .with_gain_db(ac.gain_db)
                .with_fades(ac.fade_in_sec, ac.fade_out_sec);
            clip.source_in_sec = ac.source_in_sec.max(0.0);
            clip.duration_sec = Some(ac.duration_sec);
            if ac.is_voiceover {
                clip = clip.as_voiceover();
            }
            mixer.add_clip(clip);
            added_audio = true;
        }
    }

    Ok(Some((
        EmbeddedNle {
            seq,
            time_offset_sec,
            images,
            videos,
            luts,
        },
        added_audio,
    )))
}

fn merge_embedded_nle(
    nle: &EmbeddedNle,
    clock: FrameClock,
    text_engine: &TextEngine,
    plan: &mut FramePlan,
) {
    let t_sec = (clock.seconds() + nle.time_offset_sec).max(0.0);
    let Ok(eval) = evaluate_nle_frame(&nle.seq, t_sec) else {
        return;
    };
    let canvas_w = clock.width as f32;
    let canvas_h = clock.height as f32;
    let sx = canvas_w / 1920.0;
    let sy = canvas_h / 1080.0;

    if let Some(tr) = eval.transitions.first() {
        let from_id = tr
            .from_media_path
            .as_deref()
            .and_then(|p| resolve_nle_img(nle, p, tr.from_source_time_sec, 0, &mut plan.images));
        let to_id = tr.to_media_path.as_deref().and_then(|p| {
            resolve_nle_img(nle, p, tr.to_source_time_sec, 1 << 48, &mut plan.images)
        });
        if let (Some(a), Some(b)) = (from_id, to_id) {
            plan.transition = Some(TransitionSpec {
                kind: tr.kind,
                progress: tr.progress,
                intensity: tr.intensity,
                angle_rad: tr.angle_rad,
                from_image_id: a,
                to_image_id: b,
            });
        }
    }

    for (idx, vl) in eval.video_layers.iter().enumerate() {
        let Some(mp) = vl.media_path.as_deref() else {
            continue;
        };
        let salt = ((idx as u64) + 1) << 40;
        let Some(img_id) = resolve_nle_img(nle, mp, vl.source_time_sec, salt, &mut plan.images)
        else {
            continue;
        };
        if vl.effect.is_active() {
            let mut eff = vl.effect.clone();
            eff.source_image_id = Some(img_id);
            eff.opacity = vl.opacity.clamp(0.0, 1.0);
            plan.nle_effects.push(eff);
        } else {
            let tf = vl.transform;
            let qw = canvas_w * tf.scale_x.max(0.01);
            let qh = canvas_h * tf.scale_y.max(0.01);
            let qx = canvas_w * tf.anchor_x - qw * tf.anchor_x + tf.x * sx;
            let qy = canvas_h * tf.anchor_y - qh * tf.anchor_y + tf.y * sy;
            let mut quad = ImageQuad2D::new(img_id, qx, qy, qw, qh)
                .with_tint(HdrColor::new(1.0, 1.0, 1.0, vl.opacity.clamp(0.0, 1.0)))
                .with_layer(if vl.track_index == 0 {
                    -10
                } else {
                    vl.track_index as i32
                });
            quad.blend = vl.blend;
            plan.image_quads.push(quad);
        }
    }

    for adj in &eval.adjustment_layers {
        if adj.opacity <= 1e-4 {
            continue;
        }
        if adj.grade != ColorGrade3Way::default() {
            plan.grade.color_3way = adj.grade;
        }
        if let Some(lp) = adj.lut_path.as_deref()
            && let Some(mut lut) = nle.luts.get(lp).cloned()
        {
            lut.strength = (adj.lut_strength * adj.opacity).clamp(0.0, 1.0);
            plan.grade.lut_3d = Some(lut);
        }
        if adj.effect.is_active() {
            let mut eff = adj.effect.clone();
            eff.source_image_id = None;
            eff.opacity = (eff.opacity * adj.opacity).clamp(0.0, 1.0);
            plan.nle_effects.push(eff);
        }
        if let Some(wgsl) = &adj.custom_shader_wgsl {
            let mut uniforms = [[0.0f32; 4]; 16];
            for (i, u) in adj.custom_shader_uniforms.iter().take(16).enumerate() {
                uniforms[i] = *u;
            }
            plan.custom_shaders.push(CustomShaderPass {
                id: format!("tsx_nle_adj_{}_{}", adj.track_id, adj.clip_id),
                wgsl_source: wgsl.clone(),
                uniforms,
            });
        }
    }

    for sub in &eval.subtitles {
        let style = TextStyle {
            font_size: (sub.style.font_size * sy).clamp(12.0, 240.0),
            line_height: (sub.style.font_size * sy * 1.25).clamp(16.0, 300.0),
            family: FontFamily::SansSerif,
            weight: 700,
            align: match sub.style.align {
                SubtitleAlign::Left => TextAlign::Left,
                SubtitleAlign::Center => TextAlign::Center,
                SubtitleAlign::Right => TextAlign::Right,
            },
            color: {
                let c = sub.style.color;
                HdrColor::new(c[0], c[1], c[2], c[3])
            },
            shadow: Some((1.5, 2.0, HdrColor::new(0.0, 0.0, 0.0, 0.8))),
            glow: None,
            blend: BlendMode::Alpha,
        };
        text_engine.layout_text(
            &sub.text,
            canvas_w * 0.1,
            canvas_h * sub.style.y_norm.clamp(0.05, 0.95),
            canvas_w * 0.8,
            canvas_h * 0.16,
            &style,
            &mut plan.glyph_bitmaps,
            &mut plan.text_glyphs,
        );
    }
}

fn resolve_nle_img(
    nle: &EmbeddedNle,
    media_path: &str,
    src_time_sec: f64,
    salt: u64,
    images_out: &mut Vec<ImageAsset>,
) -> Option<u64> {
    if let Some((base_id, img)) = nle.images.get(media_path) {
        let id = base_id.wrapping_add(salt);
        if !images_out.iter().any(|x| x.id == id) {
            let mut copy = img.clone();
            copy.id = id;
            images_out.push(copy);
        }
        return Some(id);
    }
    if let Some((base_id, dec)) = nle.videos.get(media_path) {
        let id = base_id.wrapping_add(salt);
        if let Ok(decoded) = dec.decode_at_seconds(id, src_time_sec.max(0.0)) {
            images_out.retain(|x| x.id != id);
            images_out.push(decoded);
            return Some(id);
        }
    }
    None
}
