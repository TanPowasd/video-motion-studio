//! Deterministic NLE frame evaluator (`evaluate_nle_frame`) and audio mixer compiler.
//!
//! Resolves active `V1..Vn` video layers (including nested compound clips and exact speed-ramp
//! source-time integrals), active cut transitions, adjustment layers, word-level subtitle/karaoke
//! cues, active markers, and compiles audio tracks into `vmotion_audio::AudioMixer` inputs.

use crate::error::NleError;
use crate::model::{
    EvaluatedTransform, NleSequenceSpec, NleVideoClip, SubtitleStyleSpec, SubtitleWordSpec,
    TimelineMarker, VideoTrackSpec,
};
use crate::proxy::resolve_playback_media_path;
use crate::timing::{integrate_speed_ramp, speed_at_ramp};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use vmotion_audio::{AudioClip, AudioMixer, AudioTrack};
use vmotion_core::{BlendMode, ColorGrade3Way, NleClipEffect, TransitionKind};

const MAX_COMPOUND_DEPTH: usize = 16;

/// Resolved active video clip layer at a single sequence timestamp.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvaluatedVideoLayer {
    /// Owning video track ID.
    pub track_id: String,
    /// Track stacking order index (`0` = bottom `V1`, higher = foreground).
    pub track_index: usize,
    /// Clip identifier.
    pub clip_id: String,
    /// Referenced `media_pool` ID, if backed by direct media.
    pub media_id: Option<String>,
    /// Resolved playback media path (honoring `seq.use_proxies`).
    pub media_path: Option<String>,
    /// Chain of compound clip IDs if resolved from a nested sub-sequence.
    pub compound_path: Vec<String>,
    /// Exact source-media timestamp in seconds computed via the speed-ramp integral.
    pub source_time_sec: f64,
    /// Instantaneous playback rate at this frame (`1.0` normal).
    pub instantaneous_speed: f64,
    /// Normalized clip progress `[0.0, 1.0]`.
    pub clip_progress: f32,
    /// Evaluated spatial transform, crop, and opacity.
    pub transform: EvaluatedTransform,
    /// Final compositing opacity (`track.opacity * transform.opacity * effect.opacity * parent`).
    pub opacity: f32,
    /// Resolved compositing blend mode.
    pub blend: BlendMode,
    /// GPU NLE effect descriptor (Chroma Key, Vector Mask, compiled 256-pt Curves, HSL Qualifier).
    pub effect: NleClipEffect,
    /// DaVinci 3-way color grade.
    pub grade: ColorGrade3Way,
    /// Optional 3D LUT ID.
    pub lut_id: Option<String>,
    /// Optional resolved 3D LUT path (or `"builtin:..."`).
    pub lut_path: Option<String>,
    /// 3D LUT blend strength `[0.0, 1.0]`.
    pub lut_strength: f32,
}

/// Active GPU cut transition blending an outgoing clip into an incoming clip.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvaluatedTransition {
    /// Video track ID where the transition occurs.
    pub track_id: String,
    /// GPU transition shader style.
    pub kind: TransitionKind,
    /// Normalized transition progress in `[0.0, 1.0]`.
    pub progress: f32,
    /// Transition effect intensity.
    pub intensity: f32,
    /// Transition direction angle in radians.
    pub angle_rad: f32,
    /// Outgoing clip ID.
    pub from_clip_id: String,
    /// Outgoing clip resolved playback path.
    pub from_media_path: Option<String>,
    /// Outgoing clip exact source timestamp in seconds.
    pub from_source_time_sec: f64,
    /// Incoming clip ID.
    pub to_clip_id: String,
    /// Incoming clip resolved playback path.
    pub to_media_path: Option<String>,
    /// Incoming clip exact source timestamp in seconds.
    pub to_source_time_sec: f64,
}

/// Active adjustment layer applying grading/LUT/curves/HSL/custom shader to all lower video tracks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvaluatedAdjustmentLayer {
    /// Owning adjustment track ID.
    pub track_id: String,
    /// Adjustment clip ID.
    pub clip_id: String,
    /// Effective opacity (`track.opacity * clip.opacity`).
    pub opacity: f32,
    /// DaVinci 3-way color grade.
    pub grade: ColorGrade3Way,
    /// Optional 3D LUT ID.
    pub lut_id: Option<String>,
    /// Optional resolved 3D LUT path.
    pub lut_path: Option<String>,
    /// 3D LUT strength `[0.0, 1.0]`.
    pub lut_strength: f32,
    /// Compiled GPU NLE effect settings (Curves, HSL Qualifier, Mask, Chroma Key).
    pub effect: NleClipEffect,
    /// Optional custom WGSL shader source.
    pub custom_shader_wgsl: Option<String>,
    /// Optional custom WGSL uniform `vec4<f32>` array.
    pub custom_shader_uniforms: Vec<[f32; 4]>,
}

/// Active subtitle or word-level karaoke cue at a sequence timestamp.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvaluatedSubtitleCue {
    /// Owning subtitle track ID.
    pub track_id: String,
    /// Cue identifier.
    pub cue_id: String,
    /// Full subtitle text.
    pub text: String,
    /// Normalized progress across this cue `[0.0, 1.0]`.
    pub progress: f32,
    /// Currently spoken karaoke word, if word-level timing is present.
    pub active_word: Option<String>,
    /// Index of the active karaoke word inside `words`.
    pub active_word_index: Option<usize>,
    /// Normalized progress within the active karaoke word `[0.0, 1.0]`.
    pub active_word_progress: f32,
    /// Full word-level timestamps on this cue.
    pub words: Vec<SubtitleWordSpec>,
    /// Resolved typography style.
    pub style: SubtitleStyleSpec,
}

/// Complete deterministic snapshot of an `NleSequenceSpec` evaluated at `time_sec`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvaluatedNleFrame {
    /// Sequence timestamp evaluated in seconds.
    pub time_sec: f64,
    /// Exact sequence frame index derived from `seq.fps()`.
    pub frame_index: u64,
    /// Active bottom-to-top video layers (with compound clips expanded).
    pub video_layers: Vec<EvaluatedVideoLayer>,
    /// Active cut transitions between adjacent clips.
    pub transitions: Vec<EvaluatedTransition>,
    /// Active adjustment layers applying over all lower video layers.
    pub adjustment_layers: Vec<EvaluatedAdjustmentLayer>,
    /// Active subtitle / karaoke cues.
    pub subtitles: Vec<EvaluatedSubtitleCue>,
    /// Markers active at `time_sec`.
    pub active_markers: Vec<TimelineMarker>,
}

/// Compiled audio clip placement ready to be loaded into `vmotion_audio::AudioMixer`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompiledAudioClipSpec {
    /// Source audio track ID.
    pub track_id: String,
    /// Source audio clip ID.
    pub clip_id: String,
    /// Media pool key.
    pub media_id: String,
    /// Resolved playback file path.
    pub media_path: String,
    /// Target mixer bus name.
    pub bus: String,
    /// Output timeline start in seconds.
    pub timeline_start_sec: f64,
    /// Source-media trim-in offset in seconds.
    pub source_in_sec: f64,
    /// Clip duration in seconds.
    pub duration_sec: f64,
    /// Combined track + clip gain in dB.
    pub gain_db: f32,
    /// Combined stereo pan clamped to `[-1.0, 1.0]`.
    pub pan: f32,
    /// Linear fade-in duration in seconds.
    pub fade_in_sec: f64,
    /// Linear fade-out duration in seconds.
    pub fade_out_sec: f64,
    /// Whether this clip triggers automatic voiceover ducking.
    pub is_voiceover: bool,
}

/// Deterministically evaluate an `NleSequenceSpec` at arbitrary random-seek `time_sec`.
pub fn evaluate_nle_frame(
    seq: &NleSequenceSpec,
    time_sec: f64,
) -> Result<EvaluatedNleFrame, NleError> {
    if !time_sec.is_finite() || time_sec < 0.0 {
        return Err(NleError::InvalidTime {
            time: time_sec,
            reason: "evaluation timestamp must be finite and non-negative".to_owned(),
        });
    }

    let fps = seq.fps();
    let frame_index = fps.seconds_to_frame(time_sec);
    let mut video_layers = Vec::new();
    let mut transitions = Vec::new();
    let mut adjustment_layers = Vec::new();
    let mut subtitles = Vec::new();

    let mut visited = HashSet::new();
    let mut compound_path = Vec::new();
    evaluate_sequence_recursive(
        seq,
        time_sec,
        1.0,
        0,
        &mut visited,
        &mut compound_path,
        &mut video_layers,
        &mut transitions,
        &mut adjustment_layers,
        &mut subtitles,
    )?;

    let frame_dur = 1.0 / seq.fps_f64().max(1.0);
    let active_markers: Vec<TimelineMarker> = seq
        .markers
        .iter()
        .filter(|m| {
            let span = m.duration_sec.max(frame_dur);
            time_sec >= m.time_sec - 1e-6 && time_sec < m.time_sec + span - 1e-9
        })
        .cloned()
        .collect();

    Ok(EvaluatedNleFrame {
        time_sec,
        frame_index,
        video_layers,
        transitions,
        adjustment_layers,
        subtitles,
        active_markers,
    })
}

#[allow(clippy::too_many_arguments)]
fn evaluate_sequence_recursive(
    seq: &NleSequenceSpec,
    time_sec: f64,
    parent_opacity: f32,
    depth: usize,
    visited: &mut HashSet<String>,
    compound_path: &mut Vec<String>,
    video_layers: &mut Vec<EvaluatedVideoLayer>,
    transitions: &mut Vec<EvaluatedTransition>,
    adjustment_layers: &mut Vec<EvaluatedAdjustmentLayer>,
    subtitles: &mut Vec<EvaluatedSubtitleCue>,
) -> Result<(), NleError> {
    if depth > MAX_COMPOUND_DEPTH {
        return Err(NleError::CircularCompoundClip(
            compound_path.last().cloned().unwrap_or_else(|| "root".to_owned()),
        ));
    }

    let any_video_solo = seq.video_tracks.iter().any(|t| t.solo);
    for (track_index, track) in seq.video_tracks.iter().enumerate() {
        if !track.enabled || (any_video_solo && !track.solo) {
            continue;
        }
        evaluate_video_track(
            seq,
            track,
            track_index,
            time_sec,
            parent_opacity,
            depth,
            visited,
            compound_path,
            video_layers,
            transitions,
            adjustment_layers,
            subtitles,
        )?;
    }

    for adj_track in &seq.adjustment_tracks {
        if !adj_track.enabled {
            continue;
        }
        for clip in &adj_track.clips {
            if !clip.enabled {
                continue;
            }
            if time_sec >= clip.timeline_start && time_sec < clip.timeline_end() {
                let lut_path = resolve_lut_path(seq, clip.lut_id.as_deref());
                adjustment_layers.push(EvaluatedAdjustmentLayer {
                    track_id: adj_track.id.clone(),
                    clip_id: clip.id.clone(),
                    opacity: (adj_track.opacity * clip.opacity * parent_opacity).clamp(0.0, 1.0),
                    grade: clip.grade,
                    lut_id: clip.lut_id.clone(),
                    lut_path,
                    lut_strength: clip.lut_strength.clamp(0.0, 1.0),
                    effect: clip.resolved_effect(),
                    custom_shader_wgsl: clip.custom_shader_wgsl.clone(),
                    custom_shader_uniforms: clip.custom_shader_uniforms.clone(),
                });
            }
        }
    }

    for sub_track in &seq.subtitle_tracks {
        if !sub_track.enabled {
            continue;
        }
        for cue in &sub_track.cues {
            if time_sec >= cue.start_sec && time_sec < cue.end_sec {
                let span = (cue.end_sec - cue.start_sec).max(1e-4);
                let progress = ((time_sec - cue.start_sec) / span).clamp(0.0, 1.0) as f32;
                let (active_word, active_word_index, active_word_progress) =
                    resolve_active_word(&cue.words, time_sec);
                subtitles.push(EvaluatedSubtitleCue {
                    track_id: sub_track.id.clone(),
                    cue_id: cue.id.clone(),
                    text: cue.text.clone(),
                    progress,
                    active_word,
                    active_word_index,
                    active_word_progress,
                    words: cue.words.clone(),
                    style: cue
                        .style
                        .clone()
                        .unwrap_or_else(|| sub_track.default_style.clone()),
                });
            }
        }
    }

    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn evaluate_video_track(
    seq: &NleSequenceSpec,
    track: &VideoTrackSpec,
    track_index: usize,
    time_sec: f64,
    parent_opacity: f32,
    depth: usize,
    visited: &mut HashSet<String>,
    compound_path: &mut Vec<String>,
    video_layers: &mut Vec<EvaluatedVideoLayer>,
    transitions: &mut Vec<EvaluatedTransition>,
    adjustment_layers: &mut Vec<EvaluatedAdjustmentLayer>,
    subtitles: &mut Vec<EvaluatedSubtitleCue>,
) -> Result<(), NleError> {
    let mut clips: Vec<&NleVideoClip> = track.clips.iter().filter(|c| c.enabled).collect();
    clips.sort_by(|a, b| a.timeline_start.total_cmp(&b.timeline_start));

    // Resolve active cut transitions between adjacent clips on this track.
    for pair in clips.windows(2) {
        let prev = pair[0];
        let next = pair[1];
        if (next.timeline_start - prev.timeline_end()).abs() > 0.05 {
            continue;
        }
        let tr = next.transition_in.or(prev.transition_out);
        if let Some(tr) = tr {
            let half = (tr.duration_sec * 0.5).max(0.005);
            let cut = next.timeline_start;
            if time_sec >= cut - half && time_sec < cut + half {
                let progress = ((time_sec - (cut - half)) / (2.0 * half)).clamp(0.0, 1.0) as f32;
                let from_src = prev.source_time_at(time_sec);
                let to_src = if time_sec >= next.timeline_start {
                    next.source_time_at(time_sec)
                } else {
                    (next.source_in + (time_sec - next.timeline_start)).max(0.0)
                };
                transitions.push(EvaluatedTransition {
                    track_id: track.id.clone(),
                    kind: tr.kind,
                    progress,
                    intensity: tr.intensity,
                    angle_rad: tr.angle_rad,
                    from_clip_id: prev.id.clone(),
                    from_media_path: resolve_clip_media_path(seq, prev),
                    from_source_time_sec: from_src,
                    to_clip_id: next.id.clone(),
                    to_media_path: resolve_clip_media_path(seq, next),
                    to_source_time_sec: to_src,
                });
            }
        }
    }

    // Resolve active clip(s) spanning `time_sec`.
    for clip in clips {
        if time_sec < clip.timeline_start || time_sec >= clip.timeline_end() {
            continue;
        }
        let local_t = (time_sec - clip.timeline_start).max(0.0);
        let source_time = clip.source_in + integrate_speed_ramp(&clip.speed_ramp, local_t);
        let inst_speed = speed_at_ramp(&clip.speed_ramp, local_t);
        let clip_progress = (local_t / clip.duration.max(1e-6)).clamp(0.0, 1.0) as f32;
        let eval_tf = clip.transform.evaluate(local_t);
        let eff = clip.resolved_effect();
        let combined_opacity =
            (parent_opacity * track.opacity * eval_tf.opacity * eff.opacity).clamp(0.0, 1.0);

        if let Some(cid) = &clip.compound_id {
            let sub = seq
                .compound_clips
                .get(cid)
                .ok_or_else(|| NleError::CompoundClipNotFound(cid.clone()))?;
            if !visited.insert(cid.clone()) {
                return Err(NleError::CircularCompoundClip(cid.clone()));
            }
            compound_path.push(cid.clone());
            evaluate_sequence_recursive(
                sub,
                source_time,
                combined_opacity,
                depth + 1,
                visited,
                compound_path,
                video_layers,
                transitions,
                adjustment_layers,
                subtitles,
            )?;
            compound_path.pop();
            visited.remove(cid);
            continue;
        }

        let blend = if clip.blend != BlendMode::Alpha {
            clip.blend
        } else {
            track.blend
        };

        video_layers.push(EvaluatedVideoLayer {
            track_id: track.id.clone(),
            track_index,
            clip_id: clip.id.clone(),
            media_id: clip.media_id.clone(),
            media_path: resolve_clip_media_path(seq, clip),
            compound_path: compound_path.clone(),
            source_time_sec: source_time,
            instantaneous_speed: inst_speed,
            clip_progress,
            transform: eval_tf,
            opacity: combined_opacity,
            blend,
            effect: eff,
            grade: clip.grade,
            lut_id: clip.lut_id.clone(),
            lut_path: resolve_lut_path(seq, clip.lut_id.as_deref()),
            lut_strength: clip.lut_strength.clamp(0.0, 1.0),
        });
    }

    Ok(())
}

fn resolve_clip_media_path(seq: &NleSequenceSpec, clip: &NleVideoClip) -> Option<String> {
    let mid = clip.media_id.as_deref()?;
    seq.media_pool
        .get(mid)
        .map(|item| resolve_playback_media_path(item, seq.use_proxies).to_owned())
}

fn resolve_lut_path(seq: &NleSequenceSpec, lut_id: Option<&str>) -> Option<String> {
    let lid = lut_id?;
    if lid.starts_with("builtin:") {
        return Some(lid.to_owned());
    }
    seq.media_pool.get(lid).map(|item| item.path.clone())
}

fn resolve_active_word(
    words: &[SubtitleWordSpec],
    time_sec: f64,
) -> (Option<String>, Option<usize>, f32) {
    for (idx, w) in words.iter().enumerate() {
        if time_sec >= w.start_sec && time_sec < w.end_sec {
            let span = (w.end_sec - w.start_sec).max(1e-4);
            let prog = ((time_sec - w.start_sec) / span).clamp(0.0, 1.0) as f32;
            return (Some(w.text.clone()), Some(idx), prog);
        }
    }
    (None, None, 0.0)
}

/// Compile all active audio clips (respecting track mute/solo and expanding compound clip audio)
/// into deterministic `CompiledAudioClipSpec` entries sorted by `timeline_start_sec`.
pub fn compile_audio_clips(seq: &NleSequenceSpec) -> Result<Vec<CompiledAudioClipSpec>, NleError> {
    let mut out = Vec::new();
    let mut visited = HashSet::new();
    collect_audio_recursive(seq, 0.0, 0.0, f64::INFINITY, 0.0, 0, &mut visited, &mut out)?;
    out.sort_by(|a, b| {
        a.timeline_start_sec
            .total_cmp(&b.timeline_start_sec)
            .then_with(|| a.track_id.cmp(&b.track_id))
            .then_with(|| a.clip_id.cmp(&b.clip_id))
    });
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
fn collect_audio_recursive(
    seq: &NleSequenceSpec,
    parent_timeline_offset: f64,
    window_start: f64,
    window_end: f64,
    parent_gain_db: f32,
    depth: usize,
    visited: &mut HashSet<String>,
    out: &mut Vec<CompiledAudioClipSpec>,
) -> Result<(), NleError> {
    if depth > MAX_COMPOUND_DEPTH {
        return Err(NleError::CircularCompoundClip("audio_compound".to_owned()));
    }

    let any_audio_solo = seq.audio_tracks.iter().any(|t| t.solo);
    for track in &seq.audio_tracks {
        if track.mute || (any_audio_solo && !track.solo) {
            continue;
        }
        for clip in &track.clips {
            if !clip.enabled || clip.muted || clip.duration <= 0.0 {
                continue;
            }
            let c_start = clip.timeline_start.max(window_start);
            let c_end = clip.timeline_end().min(window_end);
            if c_end <= c_start + 1e-6 {
                continue;
            }
            let trim_head = c_start - clip.timeline_start;
            let media_path = seq
                .media_pool
                .get(&clip.media_id)
                .map(|m| m.path.clone())
                .unwrap_or_else(|| clip.media_id.clone());

            out.push(CompiledAudioClipSpec {
                track_id: track.id.clone(),
                clip_id: clip.id.clone(),
                media_id: clip.media_id.clone(),
                media_path,
                bus: track.bus.clone(),
                timeline_start_sec: parent_timeline_offset + (c_start - window_start),
                source_in_sec: clip.source_in + trim_head,
                duration_sec: c_end - c_start,
                gain_db: parent_gain_db + track.gain_db + clip.gain_db,
                pan: (track.pan + clip.pan).clamp(-1.0, 1.0),
                fade_in_sec: clip.fade_in,
                fade_out_sec: clip.fade_out,
                is_voiceover: clip.is_voiceover,
            });
        }
    }

    // Also include audio nested inside active compound video clips.
    let any_video_solo = seq.video_tracks.iter().any(|t| t.solo);
    for vt in &seq.video_tracks {
        if !vt.enabled || (any_video_solo && !vt.solo) {
            continue;
        }
        for clip in &vt.clips {
            if !clip.enabled {
                continue;
            }
            let Some(cid) = &clip.compound_id else {
                continue;
            };
            let sub = seq
                .compound_clips
                .get(cid)
                .ok_or_else(|| NleError::CompoundClipNotFound(cid.clone()))?;
            if !visited.insert(cid.clone()) {
                return Err(NleError::CircularCompoundClip(cid.clone()));
            }
            let sub_start = clip.source_in;
            let sub_end = clip.source_in + clip.duration;
            collect_audio_recursive(
                sub,
                parent_timeline_offset + clip.timeline_start,
                sub_start,
                sub_end,
                parent_gain_db,
                depth + 1,
                visited,
                out,
            )?;
            visited.remove(cid);
        }
    }

    Ok(())
}

/// Compile `seq`'s audio tracks into a ready-to-mix `vmotion_audio::AudioMixer` using
/// pre-decoded `AudioTrack` buffers keyed by `media_id` (or `media_path`).
pub fn build_audio_mixer(
    seq: &NleSequenceSpec,
    sample_rate: u32,
    loaded_tracks: &HashMap<String, AudioTrack>,
) -> Result<AudioMixer, NleError> {
    let compiled = compile_audio_clips(seq)?;
    let mut mixer = AudioMixer::new(sample_rate);
    mixer.target_lufs = seq.target_lufs;
    mixer.voiceover_duck_db = seq.voiceover_duck_db;

    for spec in compiled {
        let base_track = loaded_tracks
            .get(&spec.media_id)
            .or_else(|| loaded_tracks.get(&spec.media_path))
            .ok_or_else(|| NleError::MediaNotFound(spec.media_id.clone()))?;
        let panned = apply_stereo_pan(base_track, spec.pan);
        let mut clip = AudioClip::new(panned, spec.timeline_start_sec)
            .with_gain_db(spec.gain_db)
            .with_fades(spec.fade_in_sec, spec.fade_out_sec);
        clip.source_in_sec = spec.source_in_sec;
        clip.duration_sec = Some(spec.duration_sec);
        if spec.is_voiceover {
            clip = clip.as_voiceover();
        }
        mixer.add_clip(clip);
    }

    Ok(mixer)
}

/// Decode all referenced audio clips from disk via `vmotion_audio::AudioTrack::from_file`
/// and compile them into a ready-to-mix `vmotion_audio::AudioMixer`.
pub fn build_audio_mixer_from_disk(
    seq: &NleSequenceSpec,
    sample_rate: u32,
) -> Result<AudioMixer, NleError> {
    let compiled = compile_audio_clips(seq)?;
    let mut cache: HashMap<String, AudioTrack> = HashMap::new();
    for spec in &compiled {
        if !cache.contains_key(&spec.media_id) {
            let decoded = AudioTrack::from_file(&spec.media_path)?;
            cache.insert(spec.media_id.clone(), decoded);
        }
    }
    build_audio_mixer(seq, sample_rate, &cache)
}

/// Apply equal-power stereo panning (`-1.0` left .. `0.0` center .. `+1.0` right) to an `AudioTrack`.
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
