//! Automated AI NLE editing operations: RMS silence detection & ripple removal (`AutoSilenceCut`)
//! and beat-synchronized montage assembly (`AutoBeatAssembly`).

use crate::error::NleError;
use crate::model::{ClipTransition, NleAudioClip, NleSequenceSpec, NleVideoClip};
use crate::ops::{EPS, MIN_CLIP_DUR, NleOpReport, generate_unique_id};
use crate::timing::{integrate_speed_ramp, split_speed_ramp};
use std::collections::HashSet;
use vmotion_audio::AudioTrack;

/// Parameters for `AutoSilenceCut` when invoking with an in-memory `AudioTrack`.
#[derive(Debug, Clone)]
pub struct AutoSilenceCutParams {
    /// Audio track identifier containing `clip_id`.
    pub audio_track_id: String,
    /// Target audio clip ID to analyze and silence-cut.
    pub clip_id: String,
    /// RMS silence threshold in dBFS (e.g. `-38.0`).
    pub threshold_db: f32,
    /// Minimum contiguous silence duration in seconds required to cut (e.g. `0.35`).
    pub min_silence_sec: f64,
    /// Breathing room padding in seconds retained around each speech segment (e.g. `0.06`).
    pub padding_sec: f64,
    /// Optional video track ID whose linked/aligned clip should be identically cut and rippled.
    pub ripple_video_track_id: Option<String>,
}

/// Analyze real PCM RMS windows across `[source_in, source_in + duration]` and return the kept
/// non-silent clip-local intervals `(local_start_sec, local_end_sec)`.
pub fn detect_speech_segments(
    pcm: &AudioTrack,
    source_in: f64,
    duration: f64,
    threshold_db: f32,
    min_silence_sec: f64,
    padding_sec: f64,
) -> Vec<(f64, f64)> {
    let dur = duration.max(0.0);
    if dur <= MIN_CLIP_DUR || pcm.sample_rate == 0 || pcm.num_frames() == 0 {
        return if dur > 0.0 { vec![(0.0, dur)] } else { Vec::new() };
    }

    let mono = pcm.to_mono();
    let sr = f64::from(pcm.sample_rate);
    let win_samples = ((sr * 0.020).round() as usize).max(16);
    let hop_samples = ((sr * 0.010).round() as usize).max(8);
    let hop_sec = hop_samples as f64 / sr;

    let start_sample = (source_in.max(0.0) * sr).round() as usize;
    let total_clip_samples = (dur * sr).round() as usize;
    let end_sample = (start_sample + total_clip_samples).min(mono.len());
    if start_sample >= end_sample {
        return vec![(0.0, dur)];
    }

    let threshold_lin = 10.0f32.powf(threshold_db / 20.0);
    let mut silent_flags = Vec::new();
    let mut pos = start_sample;
    while pos < end_sample {
        let w_end = (pos + win_samples).min(end_sample);
        let len = (w_end - pos).max(1) as f64;
        let mut sum_sq = 0.0f64;
        for &s in &mono[pos..w_end] {
            let v = f64::from(s);
            sum_sq += v * v;
        }
        let rms = (sum_sq / len).sqrt() as f32;
        silent_flags.push(rms < threshold_lin);
        pos += hop_samples;
    }

    let min_sil = min_silence_sec.max(0.02);
    let pad = padding_sec.max(0.0);

    // Collect removable silence ranges in clip-local seconds [0, dur].
    let mut cuts: Vec<(f64, f64)> = Vec::new();
    let mut i = 0usize;
    while i < silent_flags.len() {
        if !silent_flags[i] {
            i += 1;
            continue;
        }
        let run_start = i;
        while i < silent_flags.len() && silent_flags[i] {
            i += 1;
        }
        let run_end = i;
        let raw_start = (run_start as f64) * hop_sec;
        let raw_end = ((run_end as f64) * hop_sec).min(dur);
        if raw_end - raw_start < min_sil {
            continue;
        }
        let is_leading = run_start == 0;
        let is_trailing = run_end == silent_flags.len();
        let cut_start = if is_leading {
            0.0
        } else {
            (raw_start + pad).min(dur)
        };
        let cut_end = if is_trailing {
            dur
        } else {
            (raw_end - pad).max(0.0)
        };
        if cut_end - cut_start > 0.01 {
            cuts.push((cut_start, cut_end));
        }
    }

    if cuts.is_empty() {
        return vec![(0.0, dur)];
    }

    // Invert cut ranges into kept speech ranges.
    let mut kept = Vec::new();
    let mut cursor = 0.0f64;
    for (cs, ce) in cuts {
        if cs > cursor + MIN_CLIP_DUR {
            kept.push((cursor, cs));
        }
        cursor = cursor.max(ce);
    }
    if dur > cursor + MIN_CLIP_DUR {
        kept.push((cursor, dur));
    }
    kept
}

/// Apply `AutoSilenceCut` by decoding the audio clip's source file via `vmotion_audio::AudioTrack::from_file`.
pub(crate) fn apply_auto_silence_cut_from_disk(
    seq: &mut NleSequenceSpec,
    params: &AutoSilenceCutParams,
) -> Result<NleOpReport, NleError> {
    let media_id = {
        let track = seq
            .audio_tracks
            .iter()
            .find(|t| t.id == params.audio_track_id)
            .ok_or_else(|| NleError::TrackNotFound(params.audio_track_id.clone()))?;
        if track.locked {
            return Err(NleError::TrackLocked(track.id.clone()));
        }
        let clip = track
            .clips
            .iter()
            .find(|c| c.id == params.clip_id)
            .ok_or_else(|| NleError::ClipNotFound(params.clip_id.clone()))?;
        clip.media_id.clone()
    };

    let path = seq
        .media_pool
        .get(&media_id)
        .ok_or_else(|| NleError::MediaNotFound(media_id.clone()))?
        .path
        .clone();

    let pcm = AudioTrack::from_file(&path)?;
    apply_auto_silence_cut_with_pcm(seq, params, &pcm)
}

/// Apply `AutoSilenceCut` using a caller-supplied in-memory `AudioTrack` PCM buffer,
/// splitting out silent gaps and rippling both the audio track and an optional linked video track.
pub fn apply_auto_silence_cut_with_pcm(
    seq: &mut NleSequenceSpec,
    params: &AutoSilenceCutParams,
    pcm: &AudioTrack,
) -> Result<NleOpReport, NleError> {
    if !params.threshold_db.is_finite()
        || !params.min_silence_sec.is_finite()
        || params.min_silence_sec <= 0.0
        || !params.padding_sec.is_finite()
        || params.padding_sec < 0.0
    {
        return Err(NleError::InvalidEdit(
            "auto_silence_cut parameters must be finite and valid".to_owned(),
        ));
    }

    let a_track_idx = seq
        .audio_tracks
        .iter()
        .position(|t| t.id == params.audio_track_id)
        .ok_or_else(|| NleError::TrackNotFound(params.audio_track_id.clone()))?;
    if seq.audio_tracks[a_track_idx].locked {
        return Err(NleError::TrackLocked(params.audio_track_id.clone()));
    }

    let a_clip_idx = seq.audio_tracks[a_track_idx]
        .clips
        .iter()
        .position(|c| c.id == params.clip_id)
        .ok_or_else(|| NleError::ClipNotFound(params.clip_id.clone()))?;

    let v_track_idx = if let Some(vtid) = &params.ripple_video_track_id {
        let idx = seq
            .video_tracks
            .iter()
            .position(|t| t.id == *vtid)
            .ok_or_else(|| NleError::TrackNotFound(vtid.clone()))?;
        if seq.video_tracks[idx].locked {
            return Err(NleError::TrackLocked(vtid.clone()));
        }
        Some(idx)
    } else {
        None
    };

    let orig_audio = seq.audio_tracks[a_track_idx].clips[a_clip_idx].clone();
    let kept = detect_speech_segments(
        pcm,
        orig_audio.source_in,
        orig_audio.duration,
        params.threshold_db,
        params.min_silence_sec,
        params.padding_sec,
    );

    // No silence removed -> no-op report.
    if kept.len() == 1
        && kept[0].0 <= EPS
        && (kept[0].1 - orig_audio.duration).abs() <= EPS
    {
        return Ok(NleOpReport {
            summary: format!("No removable silence detected in '{}'", orig_audio.id),
            created_ids: Vec::new(),
            modified_ids: Vec::new(),
            removed_ids: Vec::new(),
            sequence_duration_sec: seq.duration_sec(),
        });
    }

    let existing_audio_ids: HashSet<String> = seq
        .audio_tracks
        .iter()
        .flat_map(|t| t.clips.iter().map(|c| c.id.clone()))
        .collect();
    let mut used_audio_ids = existing_audio_ids;

    let mut new_audio_clips: Vec<NleAudioClip> = Vec::with_capacity(kept.len());
    let mut cursor = orig_audio.timeline_start;
    let mut created_ids = Vec::new();
    let mut modified_ids = Vec::new();
    let mut removed_ids = Vec::new();

    for (seg_idx, &(ls, le)) in kept.iter().enumerate() {
        let seg_dur = (le - ls).max(MIN_CLIP_DUR);
        let id = if seg_idx == 0 {
            orig_audio.id.clone()
        } else {
            let new_id = generate_unique_id(&used_audio_ids, &format!("{}_s{}", orig_audio.id, seg_idx + 1));
            used_audio_ids.insert(new_id.clone());
            created_ids.push(new_id.clone());
            new_id
        };
        let mut c = orig_audio.clone();
        c.id = id;
        c.timeline_start = cursor;
        c.duration = seg_dur;
        c.source_in = orig_audio.source_in + ls;
        c.fade_in = if seg_idx == 0 { orig_audio.fade_in } else { 0.005 };
        c.fade_out = if seg_idx + 1 == kept.len() {
            orig_audio.fade_out
        } else {
            0.005
        };
        c.linked_video_clip_id = None;
        new_audio_clips.push(c);
        cursor += seg_dur;
    }

    let kept_total_dur = cursor - orig_audio.timeline_start;
    let total_removed = (orig_audio.duration - kept_total_dur).max(0.0);
    if kept.is_empty() {
        removed_ids.push(orig_audio.id.clone());
    } else {
        modified_ids.push(orig_audio.id.clone());
    }

    // Replace original audio clip and ripple downstream audio clips.
    {
        let a_track = &mut seq.audio_tracks[a_track_idx];
        a_track.clips.remove(a_clip_idx);
        for c in &mut a_track.clips {
            if c.timeline_start >= orig_audio.timeline_end() - EPS {
                c.timeline_start = (c.timeline_start - total_removed).max(0.0);
                modified_ids.push(c.id.clone());
            }
        }
        a_track.clips.extend(new_audio_clips.clone());
        a_track
            .clips
            .sort_by(|a, b| a.timeline_start.total_cmp(&b.timeline_start));
    }

    // Optionally mirror the silence cuts and ripple on the target video track.
    if let Some(v_idx) = v_track_idx {
        let v_clip_pos = orig_audio
            .linked_video_clip_id
            .as_ref()
            .and_then(|vid| seq.video_tracks[v_idx].clips.iter().position(|c| c.id == *vid))
            .or_else(|| {
                seq.video_tracks[v_idx].clips.iter().position(|c| {
                    (c.timeline_start - orig_audio.timeline_start).abs() <= 0.05
                        && (c.duration - orig_audio.duration).abs() <= 0.05
                })
            });

        if let Some(vc_idx) = v_clip_pos {
            let orig_video = seq.video_tracks[v_idx].clips.remove(vc_idx);
            let mut used_video_ids: HashSet<String> = seq
                .video_tracks
                .iter()
                .flat_map(|t| t.clips.iter().map(|c| c.id.clone()))
                .collect();

            let mut new_video_clips: Vec<NleVideoClip> = Vec::with_capacity(kept.len());
            let mut v_cursor = orig_video.timeline_start;

            for (seg_idx, &(ls, le)) in kept.iter().enumerate() {
                let seg_dur = (le - ls).max(MIN_CLIP_DUR);
                let vid = if seg_idx == 0 {
                    orig_video.id.clone()
                } else {
                    let new_id = generate_unique_id(
                        &used_video_ids,
                        &format!("{}_s{}", orig_video.id, seg_idx + 1),
                    );
                    used_video_ids.insert(new_id.clone());
                    created_ids.push(new_id.clone());
                    new_id
                };
                let mut vc = orig_video.clone();
                vc.id = vid.clone();
                vc.timeline_start = v_cursor;
                vc.duration = seg_dur;
                vc.source_in = orig_video.source_in + integrate_speed_ramp(&orig_video.speed_ramp, ls);
                let (_, right_from_ls) = split_speed_ramp(&orig_video.speed_ramp, ls);
                let (seg_ramp, _) = split_speed_ramp(&right_from_ls, seg_dur);
                vc.speed_ramp = if orig_video.speed_ramp.is_empty() {
                    Vec::new()
                } else {
                    seg_ramp
                };
                vc.transform = orig_video.transform.shifted(ls);
                vc.transition_in = if seg_idx == 0 {
                    orig_video.transition_in
                } else {
                    None
                };
                vc.transition_out = if seg_idx + 1 == kept.len() {
                    orig_video.transition_out
                } else {
                    None
                };

                // Re-link newly split video segment <-> corresponding audio segment.
                if let Some(ac) = new_audio_clips.get(seg_idx) {
                    vc.linked_audio_clip_id = Some(ac.id.clone());
                    if let Some(stored_ac) = seq.audio_tracks[a_track_idx]
                        .clips
                        .iter_mut()
                        .find(|c| c.id == ac.id)
                    {
                        stored_ac.linked_video_clip_id = Some(vid);
                    }
                }
                new_video_clips.push(vc);
                v_cursor += seg_dur;
            }

            if kept.is_empty() {
                removed_ids.push(orig_video.id.clone());
            } else {
                modified_ids.push(orig_video.id.clone());
            }

            let v_track = &mut seq.video_tracks[v_idx];
            for c in &mut v_track.clips {
                if c.timeline_start >= orig_video.timeline_end() - EPS {
                    c.timeline_start = (c.timeline_start - total_removed).max(0.0);
                    modified_ids.push(c.id.clone());
                }
            }
            v_track.clips.extend(new_video_clips);
            v_track
                .clips
                .sort_by(|a, b| a.timeline_start.total_cmp(&b.timeline_start));
        }
    }

    Ok(NleOpReport {
        summary: format!(
            "AutoSilenceCut kept {} speech segments and removed {:.3}s of silence",
            kept.len(),
            total_removed
        ),
        created_ids,
        modified_ids,
        removed_ids,
        sequence_duration_sec: seq.duration_sec(),
    })
}

/// Assemble a beat-synchronized montage across `media_ids` cut cleanly on `beat_times_sec`.
pub(crate) fn apply_auto_beat_assembly(
    seq: &mut NleSequenceSpec,
    video_track_id: &str,
    media_ids: &[String],
    beat_times_sec: &[f64],
    transition: Option<ClipTransition>,
) -> Result<NleOpReport, NleError> {
    if media_ids.is_empty() {
        return Err(NleError::InvalidEdit(
            "auto_beat_assembly requires at least one media_id".to_owned(),
        ));
    }
    for mid in media_ids {
        if !seq.media_pool.contains_key(mid) {
            return Err(NleError::MediaNotFound(mid.clone()));
        }
    }
    let v_idx = seq
        .video_tracks
        .iter()
        .position(|t| t.id == video_track_id)
        .ok_or_else(|| NleError::TrackNotFound(video_track_id.to_owned()))?;
    if seq.video_tracks[v_idx].locked {
        return Err(NleError::TrackLocked(video_track_id.to_owned()));
    }

    let mut clean_beats: Vec<f64> = beat_times_sec
        .iter()
        .copied()
        .filter(|t| t.is_finite() && *t >= 0.0)
        .collect();
    clean_beats.sort_by(f64::total_cmp);

    let mut cuts: Vec<f64> = Vec::new();
    for b in clean_beats {
        if cuts.is_empty() {
            if b > 0.05 {
                cuts.push(0.0);
            }
            cuts.push(b);
        } else if b - *cuts.last().unwrap_or(&0.0) >= 0.05 {
            cuts.push(b);
        }
    }
    if cuts.len() < 2 {
        return Err(NleError::InvalidEdit(
            "auto_beat_assembly requires at least 2 distinct beat timestamps".to_owned(),
        ));
    }

    let removed_ids: Vec<String> = seq.video_tracks[v_idx]
        .clips
        .iter()
        .map(|c| c.id.clone())
        .collect();

    let mut clips = Vec::with_capacity(cuts.len() - 1);
    let mut created_ids = Vec::with_capacity(cuts.len() - 1);

    for i in 0..(cuts.len() - 1) {
        let start = cuts[i];
        let dur = (cuts[i + 1] - start).max(MIN_CLIP_DUR);
        let media_id = &media_ids[i % media_ids.len()];
        let media_dur = seq
            .media_pool
            .get(media_id)
            .and_then(|m| m.duration_sec)
            .unwrap_or(dur.max(6.0));
        let max_in = (media_dur - dur).max(0.0);
        let source_in = if max_in > 0.05 {
            (((i / media_ids.len()) as f64) * 0.85) % max_in
        } else {
            0.0
        };

        let id = format!("{}_beat_{:03}", video_track_id.to_lowercase(), i);
        let mut clip = NleVideoClip::new(id.clone(), media_id.clone(), start, dur);
        clip.source_in = source_in;
        clip.label = format!("BEAT #{:02}", i + 1);
        if i > 0
            && let Some(mut tr) = transition
        {
            tr.duration_sec = tr.duration_sec.min(dur * 0.45).max(0.02);
            clip.transition_in = Some(tr);
        }
        created_ids.push(id);
        clips.push(clip);
    }

    seq.video_tracks[v_idx].clips = clips;

    Ok(NleOpReport {
        summary: format!(
            "AutoBeatAssembly assembled {} beat-synced clips on '{}'",
            created_ids.len(),
            video_track_id
        ),
        created_ids,
        modified_ids: Vec::new(),
        removed_ids,
        sequence_duration_sec: seq.duration_sec(),
    })
}
