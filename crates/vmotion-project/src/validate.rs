//! Project validation, atomic JSON persistence, and deterministic patch mutations with undo snapshots.

use crate::error::{DiagnosticSeverity, ProjectError, ValidationDiagnostic, ValidationReport};
use crate::schema::{
    LayerItemSpec, LayerKindSpec, MeshAssetSpec, MeshGeneratorSpec, PROJECT_SCHEMA_VERSION,
    ProjectSpec,
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use vmotion_core::Rational;

/// Atomic edit operations applied cleanly to a `ProjectSpec` (used by CLI & MCP).
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum ProjectPatch {
    /// Update project title, resolution, fps, duration, or seed.
    SetMeta {
        /// Optional new title.
        #[serde(default)]
        title: Option<String>,
        /// Optional new width (even, >= 64).
        #[serde(default)]
        width: Option<u32>,
        /// Optional new height (even, >= 64).
        #[serde(default)]
        height: Option<u32>,
        /// Optional new duration in seconds (> 0).
        #[serde(default)]
        duration_sec: Option<f64>,
        /// Optional new BPM.
        #[serde(default)]
        bpm: Option<f64>,
        /// Optional inline `.lrc` lyrics text.
        #[serde(default)]
        lyrics_lrc: Option<String>,
    },
    /// Insert or replace a mesh by `mesh.id`.
    UpsertMesh {
        /// Mesh specification.
        mesh: MeshAssetSpec,
    },
    /// Insert or replace a timeline track/layer by `layer.id`.
    UpsertLayer {
        /// Layer specification.
        layer: Box<LayerItemSpec>,
    },
    /// Enable/disable or retime an existing layer by `id`.
    UpdateLayerTiming {
        /// Target layer `id`.
        id: String,
        /// Optional new start time.
        #[serde(default)]
        start_sec: Option<f64>,
        /// Optional new end time.
        #[serde(default)]
        end_sec: Option<f64>,
        /// Optional enabled flag.
        #[serde(default)]
        enabled: Option<bool>,
    },
    /// Remove a layer by `id`.
    RemoveLayer {
        /// Target layer `id`.
        id: String,
    },
    /// Register or replace a named video asset path.
    SetVideoAsset {
        /// Asset key.
        id: String,
        /// Path to MP4/MOV/MKV file.
        path: String,
    },
    /// Register or replace a named image asset path.
    SetImageAsset {
        /// Asset key.
        id: String,
        /// Path to PNG/JPEG/WebP file.
        path: String,
    },
    /// Register or replace a named 3D LUT path or `"builtin:cyber_teal_orange"`.
    SetLutAsset {
        /// LUT key.
        id: String,
        /// Path to `.cube` file or `"builtin:cyber_teal_orange"`.
        path: String,
    },
    /// Apply an atomic Premiere/DaVinci NLE editing operation to an `nle_sequence` layer.
    ApplyNleOp {
        /// Target `nle_sequence` layer `id`.
        layer_id: String,
        /// Atomic NLE operation (razor cut, ripple delete/trim, roll/slip/slide, J/L-cut, grade, etc.).
        #[serde(rename = "nle_op")]
        op: vmotion_nle::NleEditOp,
    },
    /// Attach or replace the inline declarative `MusicSongSpec` soundtrack on `audio.music_song`.
    SetMusicSong {
        /// Complete `MusicSongSpec` (`.vmmusic.json`) definition.
        song: vmotion_music::MusicSongSpec,
    },
    /// Register or replace a named AI-native 3D model asset path (`.vm3d.json`).
    SetModel3DAsset {
        /// Asset key in `assets.models_3d`.
        id: String,
        /// Path to `.vm3d.json` file.
        path: String,
    },
}

/// Load a `.vmmusic.json` or `.mid`/`.midi` music file into a `MusicSongSpec`.
pub fn load_music_song_file(path: impl AsRef<Path>) -> Result<vmotion_music::MusicSongSpec, ProjectError> {
    let path = path.as_ref();
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase());
    if matches!(ext.as_deref(), Some("mid" | "midi")) {
        Ok(vmotion_music::import_midi(path)?)
    } else {
        let text = std::fs::read_to_string(path)?;
        let song: vmotion_music::MusicSongSpec = serde_json::from_str(&text)?;
        Ok(song)
    }
}

/// Load an AI-native `.vm3d.json` model specification from disk.
pub fn load_model3d_file(path: impl AsRef<Path>) -> Result<vmotion_model3d::Model3DSpec, ProjectError> {
    let text = std::fs::read_to_string(path.as_ref())?;
    let spec: vmotion_model3d::Model3DSpec = serde_json::from_str(&text)?;
    Ok(spec)
}

/// Load an NLE sequence specification from `.fcpxml`, `.otio`, or `.json`.
pub fn load_nle_sequence_file(path: impl AsRef<Path>) -> Result<vmotion_nle::NleSequenceSpec, ProjectError> {
    let path = path.as_ref();
    let text = std::fs::read_to_string(path)?;
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase());
    match ext.as_deref() {
        Some("fcpxml" | "xml") => Ok(vmotion_nle::import_fcpxml(&text)?),
        Some("otio") => Ok(vmotion_nle::import_otio(&text)?),
        _ => {
            let seq: vmotion_nle::NleSequenceSpec = serde_json::from_str(&text)?;
            Ok(seq)
        }
    }
}

/// Resolve an asset path relative to `base_dir` (or leave absolute/builtin paths intact).
pub fn resolve_asset_path(base_dir: &Path, raw: &str) -> PathBuf {
    let p = Path::new(raw);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        base_dir.join(p)
    }
}

/// Load a `.vmotion.json` project from disk.
pub fn load_project(path: impl AsRef<Path>) -> Result<ProjectSpec, ProjectError> {
    let text = std::fs::read_to_string(path.as_ref())?;
    let spec: ProjectSpec = serde_json::from_str(&text)?;
    Ok(spec)
}

/// Save a `.vmotion.json` project atomically (write `.tmp` then rename to prevent partial writes).
pub fn save_project_atomic(path: impl AsRef<Path>, spec: &ProjectSpec) -> Result<(), ProjectError> {
    let path = path.as_ref();
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(spec)?;
    let tmp = path.with_extension("vmotion.tmp");
    std::fs::write(&tmp, json)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

/// Apply an atomic batch of `ProjectPatch`es to a cloned candidate `ProjectSpec`, validating before returning.
pub fn apply_patches(
    spec: &ProjectSpec,
    patches: &[ProjectPatch],
    base_dir: &Path,
) -> Result<(ProjectSpec, ValidationReport), ProjectError> {
    let mut next = spec.clone();
    for patch in patches {
        match patch {
            ProjectPatch::SetMeta {
                title,
                width,
                height,
                duration_sec,
                bpm,
                lyrics_lrc,
            } => {
                if let Some(t) = title {
                    next.title = t.clone();
                }
                if let Some(w) = width {
                    next.width = *w;
                }
                if let Some(h) = height {
                    next.height = *h;
                }
                if let Some(d) = duration_sec {
                    next.duration_sec = *d;
                }
                if let Some(b) = bpm {
                    next.audio.bpm = *b;
                }
                if let Some(l) = lyrics_lrc {
                    next.audio.lyrics_lrc = Some(l.clone());
                }
            }
            ProjectPatch::UpsertMesh { mesh } => {
                if let Some(existing) = next.meshes.iter_mut().find(|m| m.id == mesh.id) {
                    *existing = mesh.clone();
                } else {
                    next.meshes.push(mesh.clone());
                }
            }
            ProjectPatch::UpsertLayer { layer } => {
                if let Some(existing) = next.tracks.iter_mut().find(|l| l.id == layer.id) {
                    *existing = (**layer).clone();
                } else {
                    next.tracks.push((**layer).clone());
                }
            }
            ProjectPatch::UpdateLayerTiming {
                id,
                start_sec,
                end_sec,
                enabled,
            } => {
                let target = next
                    .tracks
                    .iter_mut()
                    .find(|l| l.id == *id)
                    .ok_or_else(|| {
                        ProjectError::Validation(format!("layer `{id}` does not exist"))
                    })?;
                if let Some(s) = start_sec {
                    target.start_sec = *s;
                }
                if let Some(e) = end_sec {
                    target.end_sec = *e;
                }
                if let Some(en) = enabled {
                    target.enabled = *en;
                }
            }
            ProjectPatch::RemoveLayer { id } => {
                let before = next.tracks.len();
                next.tracks.retain(|l| l.id != *id);
                if next.tracks.len() == before {
                    return Err(ProjectError::Validation(format!(
                        "cannot remove missing layer `{id}`"
                    )));
                }
            }
            ProjectPatch::SetVideoAsset { id, path } => {
                next.assets.videos.insert(id.clone(), path.clone());
            }
            ProjectPatch::SetImageAsset { id, path } => {
                next.assets.images.insert(id.clone(), path.clone());
            }
            ProjectPatch::SetLutAsset { id, path } => {
                next.assets.luts.insert(id.clone(), path.clone());
            }
            ProjectPatch::ApplyNleOp { layer_id, op } => {
                let target = next
                    .tracks
                    .iter_mut()
                    .find(|l| l.id == *layer_id)
                    .ok_or_else(|| {
                        ProjectError::Validation(format!("layer `{layer_id}` does not exist"))
                    })?;
                match &mut target.kind {
                    LayerKindSpec::NleSequence {
                        sequence_id,
                        spec: inline_spec,
                        ..
                    } => {
                        if inline_spec.is_none() {
                            let sid = sequence_id.as_ref().ok_or_else(|| {
                                ProjectError::Validation(format!(
                                    "nle_sequence layer `{layer_id}` has neither `spec` nor `sequence_id`"
                                ))
                            })?;
                            let raw = next.assets.nle_sequences.get(sid).ok_or_else(|| {
                                ProjectError::Validation(format!(
                                    "unknown sequence_id `{sid}` in assets.nle_sequences"
                                ))
                            })?;
                            let loaded = load_nle_sequence_file(resolve_asset_path(base_dir, raw))?;
                            *inline_spec = Some(Box::new(loaded));
                        }
                        if let Some(seq_box) = inline_spec.as_mut() {
                            vmotion_nle::apply_nle_op(seq_box, op)?;
                        }
                    }
                    _ => {
                        return Err(ProjectError::Validation(format!(
                            "layer `{layer_id}` is not an `nle_sequence` layer"
                        )));
                    }
                }
            }
            ProjectPatch::SetMusicSong { song } => {
                if song.bpm.is_finite() && song.bpm > 10.0 && song.bpm < 400.0 {
                    next.audio.bpm = song.bpm;
                }
                next.audio.music_song = Some(song.clone());
            }
            ProjectPatch::SetModel3DAsset { id, path } => {
                next.assets.models_3d.insert(id.clone(), path.clone());
            }
        }
    }

    let report = validate_project(&next, base_dir);
    if !report.valid {
        let errs: Vec<String> = report
            .diagnostics
            .iter()
            .filter(|d| d.severity == DiagnosticSeverity::Error)
            .map(|d| format!("{}: {}", d.path, d.message))
            .collect();
        return Err(ProjectError::Validation(errs.join("; ")));
    }
    Ok((next, report))
}

/// Validate a `ProjectSpec` structurally and verify referenced meshes, materials, and external files.
pub fn validate_project(spec: &ProjectSpec, base_dir: &Path) -> ValidationReport {
    let mut diags = Vec::new();
    if spec.version != PROJECT_SCHEMA_VERSION {
        diags.push(ValidationDiagnostic {
            severity: DiagnosticSeverity::Warning,
            code: "schema_version_mismatch".to_owned(),
            path: "version".into(),
            message: format!(
                "project version is {}, engine expects {PROJECT_SCHEMA_VERSION}",
                spec.version
            ),
        });
    }
    let mut push_err = |code: &str, path: String, message: String| {
        diags.push(ValidationDiagnostic {
            severity: DiagnosticSeverity::Error,
            code: code.to_owned(),
            path,
            message,
        });
    };
    if spec.width < 64 || spec.height < 64 || !spec.width.is_multiple_of(2) || !spec.height.is_multiple_of(2) {
        push_err(
            "invalid_dimensions",
            "width,height".into(),
            format!(
                "dimensions {}x{} must be even integers >= 64x64",
                spec.width, spec.height
            ),
        );
    }
    let fps = match Rational::new(spec.fps_num, spec.fps_den) {
        Ok(r) => r,
        Err(_) => {
            push_err(
                "invalid_fps",
                "fps_num,fps_den".into(),
                format!("invalid rational fps {}/{}", spec.fps_num, spec.fps_den),
            );
            Rational::FPS_60
        }
    };
    if !(spec.duration_sec.is_finite() && spec.duration_sec > 0.0) {
        push_err(
            "invalid_duration",
            "duration_sec".into(),
            format!("duration_sec must be finite and > 0 (got {})", spec.duration_sec),
        );
    }
    if !(spec.audio.bpm.is_finite() && spec.audio.bpm > 10.0 && spec.audio.bpm < 400.0) {
        push_err(
            "invalid_bpm",
            "audio.bpm".into(),
            format!("audio.bpm must be in (10, 400), got {}", spec.audio.bpm),
        );
    }

    // Verify external asset files exist
    for (id, raw) in &spec.assets.videos {
        let p = resolve_asset_path(base_dir, raw);
        if !p.is_file() {
            push_err(
                "missing_video_asset",
                format!("assets.videos.{id}"),
                format!("video file not found: {}", p.display()),
            );
        }
    }
    for (id, raw) in &spec.assets.images {
        let p = resolve_asset_path(base_dir, raw);
        if !p.is_file() {
            push_err(
                "missing_image_asset",
                format!("assets.images.{id}"),
                format!("image file not found: {}", p.display()),
            );
        }
    }
    for (id, raw) in &spec.assets.models {
        let p = resolve_asset_path(base_dir, raw);
        if !p.is_file() {
            push_err(
                "missing_model_asset",
                format!("assets.models.{id}"),
                format!("glTF model file not found: {}", p.display()),
            );
        }
    }
    for (id, raw) in &spec.assets.luts {
        if !raw.starts_with("builtin:") {
            let p = resolve_asset_path(base_dir, raw);
            if !p.is_file() {
                push_err(
                    "missing_lut_asset",
                    format!("assets.luts.{id}"),
                    format!("3D LUT file not found: {}", p.display()),
                );
            }
        }
    }
    for (id, raw) in &spec.assets.hdris {
        if !raw.starts_with("builtin:") {
            let p = resolve_asset_path(base_dir, raw);
            if !p.is_file() {
                push_err(
                    "missing_hdri_asset",
                    format!("assets.hdris.{id}"),
                    format!("HDRI file not found: {}", p.display()),
                );
            }
        }
    }
    for (idx, clip) in spec.audio.clips.iter().enumerate() {
        let p = resolve_asset_path(base_dir, &clip.path);
        if !p.is_file() {
            push_err(
                "missing_audio_clip",
                format!("audio.clips[{idx}].path"),
                format!("audio file not found: {}", p.display()),
            );
        }
    }
    if let Some(mf) = &spec.audio.music_file {
        let p = resolve_asset_path(base_dir, mf);
        if !p.is_file() {
            push_err(
                "missing_music_file",
                "audio.music_file".into(),
                format!("music song/MIDI file not found: {}", p.display()),
            );
        }
    }
    if let Some(song) = &spec.audio.music_song {
        if !(song.bpm.is_finite() && song.bpm > 10.0 && song.bpm < 400.0) {
            push_err(
                "invalid_music_song",
                "audio.music_song.bpm".into(),
                format!("music_song bpm must be in (10, 400), got {}", song.bpm),
            );
        }
        if song.sample_rate < 8_000 {
            push_err(
                "invalid_music_song",
                "audio.music_song.sample_rate".into(),
                format!("music_song sample_rate must be >= 8000 Hz, got {}", song.sample_rate),
            );
        }
    }
    for (id, raw) in &spec.assets.models_3d {
        let p = resolve_asset_path(base_dir, raw);
        if !p.is_file() {
            push_err(
                "missing_model3d_asset",
                format!("assets.models_3d.{id}"),
                format!("Model3D file not found: {}", p.display()),
            );
        }
    }
    for (id, raw) in &spec.assets.nle_sequences {
        let p = resolve_asset_path(base_dir, raw);
        if !p.is_file() {
            push_err(
                "missing_nle_sequence_asset",
                format!("assets.nle_sequences.{id}"),
                format!("NLE sequence file not found: {}", p.display()),
            );
        }
    }

    // Mesh IDs & glTF references
    let mut mesh_ids = HashSet::new();
    for (i, m) in spec.meshes.iter().enumerate() {
        if !mesh_ids.insert(m.id) {
            push_err(
                "duplicate_mesh_id",
                format!("meshes[{i}].id"),
                format!("duplicate mesh id {}", m.id),
            );
        }
        if let MeshGeneratorSpec::GltfRef { model_id, .. } = &m.generator
            && !spec.assets.models.contains_key(model_id)
        {
            push_err(
                "unknown_model_ref",
                format!("meshes[{i}].model_id"),
                format!("unknown model_id `{model_id}` in assets.models"),
            );
        }
    }

    // Track/layer references & unique IDs
    let mut layer_ids = HashSet::new();
    let mut active_layers = 0usize;
    for (idx, layer) in spec.tracks.iter().enumerate() {
        if layer.id.trim().is_empty() {
            push_err(
                "empty_layer_id",
                format!("tracks[{idx}].id"),
                "layer id must not be empty".into(),
            );
        } else if !layer_ids.insert(layer.id.clone()) {
            push_err(
                "duplicate_layer_id",
                format!("tracks[{idx}].id"),
                format!("duplicate layer id `{}`", layer.id),
            );
        }
        if layer.enabled {
            active_layers += 1;
        }
        match &layer.kind {
            LayerKindSpec::VideoMontage {
                auto_beat_cut,
                clips,
                ..
            } => {
                if let Some(abc) = auto_beat_cut {
                    if abc.video_ids.is_empty() {
                        push_err(
                            "empty_beat_cut_videos",
                            format!("tracks[{idx}].auto_beat_cut.video_ids"),
                            "auto_beat_cut requires at least one video_id".into(),
                        );
                    }
                    for vid in &abc.video_ids {
                        if !spec.assets.videos.contains_key(vid) {
                            push_err(
                                "unknown_video_ref",
                                format!("tracks[{idx}].auto_beat_cut.video_ids"),
                                format!("unknown video_id `{vid}`"),
                            );
                        }
                    }
                } else {
                    for (ci, c) in clips.iter().enumerate() {
                        if !spec.assets.videos.contains_key(&c.video_id) {
                            push_err(
                                "unknown_video_ref",
                                format!("tracks[{idx}].clips[{ci}].video_id"),
                                format!("unknown video_id `{}`", c.video_id),
                            );
                        }
                    }
                }
            }
            LayerKindSpec::Raster3D {
                materials,
                instances,
                ..
            } => {
                for (ii, inst) in instances.iter().enumerate() {
                    if !mesh_ids.contains(&inst.mesh_id) {
                        push_err(
                            "unknown_mesh_ref",
                            format!("tracks[{idx}].instances[{ii}].mesh_id"),
                            format!("unknown mesh_id {}", inst.mesh_id),
                        );
                    }
                    if !materials.is_empty() && (inst.material_index as usize) >= materials.len() {
                        push_err(
                            "invalid_material_index",
                            format!("tracks[{idx}].instances[{ii}].material_index"),
                            format!(
                                "material_index {} out of bounds (len={})",
                                inst.material_index,
                                materials.len()
                            ),
                        );
                    }
                }
            }
            LayerKindSpec::RasterRepeater3D(rp3) => {
                if !mesh_ids.contains(&rp3.mesh_id) {
                    push_err(
                        "unknown_mesh_ref",
                        format!("tracks[{idx}].mesh_id"),
                        format!("unknown mesh_id {}", rp3.mesh_id),
                    );
                }
            }
            LayerKindSpec::RayTrace3D {
                materials,
                instances,
                hdri_id,
                ..
            } => {
                if let Some(hid) = hdri_id
                    && !spec.assets.hdris.contains_key(hid)
                {
                    push_err(
                        "unknown_hdri_ref",
                        format!("tracks[{idx}].hdri_id"),
                        format!("unknown hdri_id `{hid}`"),
                    );
                }
                for (ii, inst) in instances.iter().enumerate() {
                    if !mesh_ids.contains(&inst.mesh_id) {
                        push_err(
                            "unknown_mesh_ref",
                            format!("tracks[{idx}].instances[{ii}].mesh_id"),
                            format!("unknown mesh_id {}", inst.mesh_id),
                        );
                    }
                    if !materials.is_empty() && (inst.material_index as usize) >= materials.len() {
                        push_err(
                            "invalid_material_index",
                            format!("tracks[{idx}].instances[{ii}].material_index"),
                            format!(
                                "material_index {} out of bounds (len={})",
                                inst.material_index,
                                materials.len()
                            ),
                        );
                    }
                }
            }
            LayerKindSpec::Image2D { image_id, .. } => {
                if !spec.assets.images.contains_key(image_id) {
                    push_err(
                        "unknown_image_ref",
                        format!("tracks[{idx}].image_id"),
                        format!("unknown image_id `{image_id}`"),
                    );
                }
            }
            LayerKindSpec::Path2D(p) => {
                if p.svg_d.trim().is_empty() {
                    push_err(
                        "empty_svg_path",
                        format!("tracks[{idx}].svg_d"),
                        "path_2d requires a non-empty SVG `d` command string".into(),
                    );
                }
            }
            LayerKindSpec::MatteGroup2D(mg) => {
                if let Some(img_id) = &mg.content_image_id
                    && !spec.assets.images.contains_key(img_id)
                {
                    push_err(
                        "unknown_image_ref",
                        format!("tracks[{idx}].content_image_id"),
                        format!("unknown content_image_id `{img_id}`"),
                    );
                }
            }
            LayerKindSpec::PostFx { lut_id, .. } => {
                if let Some(lid) = lut_id
                    && !spec.assets.luts.contains_key(lid)
                {
                    push_err(
                        "unknown_lut_ref",
                        format!("tracks[{idx}].lut_id"),
                        format!("unknown lut_id `{lid}`"),
                    );
                }
            }
            LayerKindSpec::Model3D {
                model_id,
                spec: inline_spec,
                ..
            } => {
                if inline_spec.is_none() {
                    match model_id {
                        None => push_err(
                            "missing_model3d_source",
                            format!("tracks[{idx}]"),
                            "model_3d layer requires either `model_id` or inline `spec`".into(),
                        ),
                        Some(mid) if !spec.assets.models_3d.contains_key(mid) => push_err(
                            "unknown_model3d_ref",
                            format!("tracks[{idx}].model_id"),
                            format!("unknown model_id `{mid}` in assets.models_3d"),
                        ),
                        Some(_) => {}
                    }
                }
            }
            LayerKindSpec::NleSequence {
                sequence_id,
                spec: inline_spec,
                ..
            } => {
                if let Some(seq) = inline_spec {
                    if let Err(err) = seq.validate() {
                        push_err(
                            "invalid_nle_sequence",
                            format!("tracks[{idx}].spec"),
                            err.to_string(),
                        );
                    }
                    let mut media_keys: Vec<&String> = seq.media_pool.keys().collect();
                    media_keys.sort();
                    for mid in media_keys {
                        let item = &seq.media_pool[mid];
                        if item.path.starts_with("builtin:") {
                            continue;
                        }
                        let p = resolve_asset_path(base_dir, &item.path);
                        if !p.is_file() {
                            push_err(
                                "missing_nle_media_asset",
                                format!("tracks[{idx}].spec.media_pool.{mid}"),
                                format!("NLE media file not found: {}", p.display()),
                            );
                        }
                    }
                } else {
                    match sequence_id {
                        None => push_err(
                            "missing_nle_source",
                            format!("tracks[{idx}]"),
                            "nle_sequence layer requires either `sequence_id` or inline `spec`".into(),
                        ),
                        Some(sid) if !spec.assets.nle_sequences.contains_key(sid) => push_err(
                            "unknown_nle_sequence_ref",
                            format!("tracks[{idx}].sequence_id"),
                            format!("unknown sequence_id `{sid}` in assets.nle_sequences"),
                        ),
                        Some(_) => {}
                    }
                }
            }
            _ => {}
        }
    }

    let valid = !diags
        .iter()
        .any(|d| d.severity == DiagnosticSeverity::Error);
    let total_frames = (spec.duration_sec.max(0.0) * fps.as_f64()).round() as u64;
    ValidationReport {
        valid,
        diagnostics: diags,
        total_frames,
        active_layers,
    }
}
