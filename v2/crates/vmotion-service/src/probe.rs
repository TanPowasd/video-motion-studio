//! Unified media and creative-asset probing (`probe_media_file`) supporting video, audio,
//! raster images, glTF/GLB, MIDI, SoundFont2 (`.sf2`), `.vmmusic.json`, `.vm3d.json`, `.otio`,
//! and `.fcpxml`.

use crate::error::{ServiceError, ServiceResult};
use crate::journal::normalize_slash_path;
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use std::path::Path;
use vmotion_audio::{AudioTimeline, AudioTrack};
use vmotion_core::{BeatClock, Rational};
use vmotion_media::{SceneCut, VideoMetadata, detect_scene_cuts, probe_video};
use vmotion_project::{load_model3d_file, load_music_song_file, load_nle_sequence_file};

/// Serializable audio beat peak entry returned by [`probe_media_file`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProbedBeatPeak {
    /// Timestamp in seconds.
    pub seconds: f64,
    /// Relative onset/beat strength.
    pub strength: f32,
}

/// Unified media probe summary supporting video, audio, image, glTF/GLB, MIDI, SF2, `.vmmusic.json`,
/// `.vm3d.json`, `.otio`, and `.fcpxml`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaProbeReport {
    /// Detected media category (`"video"`, `"audio"`, `"image"`, `"gltf"`, `"midi"`, `"soundfont"`, `"music"`, `"model3d"`, `"nle"`).
    pub kind: String,
    /// Normalized file path.
    pub path: String,
    /// File size in bytes.
    pub file_bytes: u64,
    /// Probed video container/stream metadata (for videos).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video: Option<VideoMetadata>,
    /// Detected visual scene cuts (when `detect_cuts` requested).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scene_cuts: Option<Vec<SceneCut>>,
    /// Audio sample rate in Hz (for audio files).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_sample_rate: Option<u32>,
    /// Audio duration in seconds (for audio files).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_duration_sec: Option<f64>,
    /// Detected beat peaks (when `detect_beats` requested on audio).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub beat_peaks: Option<Vec<ProbedBeatPeak>>,
    /// Image dimensions `[width, height]` (for raster images).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_dimensions: Option<[u32; 2]>,
    /// Compact structured metadata for specialized creative formats (MIDI/SF2/glTF/Model3D/NLE).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<JsonValue>,
}

/// Inspect any supported video, audio, image, glTF/GLB, MIDI, SF2, Music, Model3D, or NLE file.
pub fn probe_media_file(
    media_path: impl AsRef<Path>,
    detect_cuts: bool,
    detect_beats: bool,
) -> ServiceResult<MediaProbeReport> {
    let path = media_path.as_ref();
    if !path.is_file() {
        return Err(ServiceError::NotFound(format!(
            "media file not found: {}",
            normalize_slash_path(path)
        )));
    }
    let file_bytes = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let path_str = normalize_slash_path(path);
    let lower_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    if lower_name.ends_with(".vmmusic.json") || matches!(ext.as_str(), "mid" | "midi") {
        let song = load_music_song_file(path)?;
        return Ok(MediaProbeReport {
            kind: if ext == "mid" || ext == "midi" {
                "midi".to_owned()
            } else {
                "music".to_owned()
            },
            path: path_str,
            file_bytes,
            video: None,
            scene_cuts: None,
            audio_sample_rate: None,
            audio_duration_sec: None,
            beat_peaks: None,
            image_dimensions: None,
            details: Some(serde_json::json!({
                "title": song.title,
                "bpm": song.bpm,
                "channels": song.channels.len(),
                "patterns": song.patterns.len(),
                "playlistItems": song.playlist.len(),
            })),
        });
    }

    if lower_name.ends_with(".vm3d.json") {
        let model = load_model3d_file(path)?;
        return Ok(MediaProbeReport {
            kind: "model3d".to_owned(),
            path: path_str,
            file_bytes,
            video: None,
            scene_cuts: None,
            audio_sample_rate: None,
            audio_duration_sec: None,
            beat_peaks: None,
            image_dimensions: None,
            details: Some(serde_json::json!({
                "name": model.name,
                "nodes": model.nodes.len(),
                "materials": model.materials.len(),
                "animations": model.animations.len(),
                "hasSkeleton": model.skeleton.is_some(),
            })),
        });
    }

    if matches!(ext.as_str(), "otio" | "fcpxml" | "xml") {
        let seq = load_nle_sequence_file(path)?;
        return Ok(MediaProbeReport {
            kind: "nle".to_owned(),
            path: path_str,
            file_bytes,
            video: None,
            scene_cuts: None,
            audio_sample_rate: None,
            audio_duration_sec: None,
            beat_peaks: None,
            image_dimensions: None,
            details: Some(serde_json::json!({
                "title": seq.title,
                "width": seq.width,
                "height": seq.height,
                "fps": seq.fps_f64(),
                "durationSec": seq.duration_sec(),
                "videoTracks": seq.video_tracks.len(),
                "audioTracks": seq.audio_tracks.len(),
            })),
        });
    }

    if matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp" | "bmp") {
        let img = vmotion_assets::load_image_file(path, 1)?;
        return Ok(MediaProbeReport {
            kind: "image".to_owned(),
            path: path_str,
            file_bytes,
            video: None,
            scene_cuts: None,
            audio_sample_rate: None,
            audio_duration_sec: None,
            beat_peaks: None,
            image_dimensions: Some([img.width, img.height]),
            details: None,
        });
    }

    if matches!(ext.as_str(), "glb" | "gltf") {
        let loaded = vmotion_assets::load_gltf_file(path, 1)?;
        return Ok(MediaProbeReport {
            kind: "gltf".to_owned(),
            path: path_str,
            file_bytes,
            video: None,
            scene_cuts: None,
            audio_sample_rate: None,
            audio_duration_sec: None,
            beat_peaks: None,
            image_dimensions: None,
            details: Some(serde_json::json!({
                "meshes": loaded.meshes.len(),
                "materials": loaded.materials.len(),
                "instances": loaded.instances.len(),
            })),
        });
    }

    if ext == "sf2" {
        return Ok(MediaProbeReport {
            kind: "soundfont".to_owned(),
            path: path_str,
            file_bytes,
            video: None,
            scene_cuts: None,
            audio_sample_rate: None,
            audio_duration_sec: None,
            beat_peaks: None,
            image_dimensions: None,
            details: Some(serde_json::json!({ "format": "SoundFont 2 (.sf2)" })),
        });
    }

    if matches!(ext.as_str(), "wav" | "mp3" | "flac" | "ogg" | "m4a") {
        let track = AudioTrack::from_file(path)?;
        let dur = track.duration_seconds();
        let peaks = if detect_beats {
            let fps = Rational::FPS_60;
            let total = (dur * 60.0).round().max(1.0) as u64;
            let bc = BeatClock::new(128.0, 0.0, 4).ok();
            let tl = AudioTimeline::analyze(&track, fps, total, bc);
            Some(
                tl.detect_beat_peaks(0.45, 0.25)
                    .into_iter()
                    .map(|p| ProbedBeatPeak {
                        seconds: (p.seconds * 1000.0).round() / 1000.0,
                        strength: (p.strength * 1000.0).round() / 1000.0,
                    })
                    .collect(),
            )
        } else {
            None
        };
        return Ok(MediaProbeReport {
            kind: "audio".to_owned(),
            path: path_str,
            file_bytes,
            video: None,
            scene_cuts: None,
            audio_sample_rate: Some(track.sample_rate),
            audio_duration_sec: Some((dur * 1000.0).round() / 1000.0),
            beat_peaks: peaks,
            image_dimensions: None,
            details: None,
        });
    }

    let meta = probe_video(path)?;
    let cuts = if detect_cuts {
        Some(detect_scene_cuts(path, 12.0, 0.16)?)
    } else {
        None
    };
    Ok(MediaProbeReport {
        kind: "video".to_owned(),
        path: path_str,
        file_bytes,
        video: Some(meta),
        scene_cuts: cuts,
        audio_sample_rate: None,
        audio_duration_sec: None,
        beat_peaks: None,
        image_dimensions: None,
        details: None,
    })
}
