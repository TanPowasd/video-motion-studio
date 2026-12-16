//! Advanced NLE editing primitives: `SlipEdit`, `SlideEdit`, `SplitAvJlCut` (J-Cut / L-Cut),
//! and `NestCompoundClip`.

use crate::error::NleError;
use crate::model::{
    AudioTrackSpec, NleAudioClip, NleSequenceSpec, NleVideoClip, VideoTrackSpec,
};
use crate::ops::timeline_ops::{validate_audio_source_bounds, validate_video_source_bounds};
use crate::ops::{EPS, MIN_CLIP_DUR, NleOpReport, ROLL_TOL, generate_unique_id};
use crate::timing::{integrate_speed_ramp, shift_speed_ramp, speed_at_ramp};
use std::collections::HashSet;

/// Shift `clip_id`'s `source_in` by `delta_source_sec` while holding timeline position and duration fixed.
pub(crate) fn apply_slip_edit(
    seq: &mut NleSequenceSpec,
    track_id: &str,
    clip_id: &str,
    delta_source_sec: f64,
) -> Result<NleOpReport, NleError> {
    if !delta_source_sec.is_finite() {
        return Err(NleError::InvalidEdit(
            "slip_edit delta must be finite".to_owned(),
        ));
    }

    if let Some(vt_idx) = seq.video_tracks.iter().position(|t| t.id == track_id) {
        if seq.video_tracks[vt_idx].locked {
            return Err(NleError::TrackLocked(track_id.to_owned()));
        }
        let pos = seq.video_tracks[vt_idx]
            .clips
            .iter()
            .position(|c| c.id == clip_id)
            .ok_or_else(|| NleError::ClipNotFound(clip_id.to_owned()))?;
        let clip = seq.video_tracks[vt_idx].clips[pos].clone();
        let new_source_in = clip.source_in + delta_source_sec;
        validate_video_source_bounds(
            seq,
            clip.media_id.as_deref(),
            new_source_in,
            clip.consumed_source_duration(),
            "slip_edit",
        )?;
        seq.video_tracks[vt_idx].clips[pos].source_in = new_source_in.max(0.0);
        return Ok(NleOpReport {
            summary: format!(
                "SlipEdit shifted source_in of '{}' by {:+.3}s",
                clip_id, delta_source_sec
            ),
            created_ids: Vec::new(),
            modified_ids: vec![clip_id.to_owned()],
            removed_ids: Vec::new(),
            sequence_duration_sec: seq.duration_sec(),
        });
    }

    if let Some(at_idx) = seq.audio_tracks.iter().position(|t| t.id == track_id) {
        if seq.audio_tracks[at_idx].locked {
            return Err(NleError::TrackLocked(track_id.to_owned()));
        }
        let pos = seq.audio_tracks[at_idx]
            .clips
            .iter()
            .position(|c| c.id == clip_id)
            .ok_or_else(|| NleError::ClipNotFound(clip_id.to_owned()))?;
        let clip = seq.audio_tracks[at_idx].clips[pos].clone();
        let new_source_in = clip.source_in + delta_source_sec;
        validate_audio_source_bounds(
            seq,
            &clip.media_id,
            new_source_in,
            clip.duration,
            "slip_edit",
        )?;
        seq.audio_tracks[at_idx].clips[pos].source_in = new_source_in.max(0.0);
        return Ok(NleOpReport {
            summary: format!(
                "SlipEdit shifted audio source_in of '{}' by {:+.3}s",
                clip_id, delta_source_sec
            ),
            created_ids: Vec::new(),
            modified_ids: vec![clip_id.to_owned()],
            removed_ids: Vec::new(),
            sequence_duration_sec: seq.duration_sec(),
        });
    }

    Err(NleError::TrackNotFound(track_id.to_owned()))
}

/// Slide `clip_id` along the timeline by `delta_timeline_sec` while keeping its duration and source_in fixed,
/// trimming adjacent left and right clips to compensate so total sequence duration is preserved.
pub(crate) fn apply_slide_edit(
    seq: &mut NleSequenceSpec,
    track_id: &str,
    clip_id: &str,
    delta_timeline_sec: f64,
) -> Result<NleOpReport, NleError> {
    if !delta_timeline_sec.is_finite() {
        return Err(NleError::InvalidEdit(
            "slide_edit delta must be finite".to_owned(),
        ));
    }

    if let Some(vt_idx) = seq.video_tracks.iter().position(|t| t.id == track_id) {
        if seq.video_tracks[vt_idx].locked {
            return Err(NleError::TrackLocked(track_id.to_owned()));
        }
        seq.video_tracks[vt_idx]
            .clips
            .sort_by(|a, b| a.timeline_start.total_cmp(&b.timeline_start));
        let idx = seq.video_tracks[vt_idx]
            .clips
            .iter()
            .position(|c| c.id == clip_id)
            .ok_or_else(|| NleError::ClipNotFound(clip_id.to_owned()))?;

        let cur = seq.video_tracks[vt_idx].clips[idx].clone();
        let new_start = cur.timeline_start + delta_timeline_sec;
        if new_start < -1e-6 {
            return Err(NleError::InvalidEdit(
                "slide_edit would move clip before timeline start 0.0s".to_owned(),
            ));
        }
        let new_end = new_start.max(0.0) + cur.duration;

        let mut left_update: Option<(usize, f64, String)> = None;
        if idx > 0 {
            let prev = &seq.video_tracks[vt_idx].clips[idx - 1];
            let touching = (prev.timeline_end() - cur.timeline_start).abs() <= ROLL_TOL;
            if touching || new_start < prev.timeline_end() - EPS {
                let prev_new_dur = new_start.max(0.0) - prev.timeline_start;
                if prev_new_dur < MIN_CLIP_DUR {
                    return Err(NleError::InvalidEdit(
                        "slide_edit would crush previous neighbor clip".to_owned(),
                    ));
                }
                let consumed = integrate_speed_ramp(&prev.speed_ramp, prev_new_dur);
                validate_video_source_bounds(
                    seq,
                    prev.media_id.as_deref(),
                    prev.source_in,
                    consumed,
                    "slide_edit prev",
                )?;
                left_update = Some((idx - 1, prev_new_dur, prev.id.clone()));
            }
        }

        let mut right_update: Option<(usize, f64, f64, f64, Vec<_>, String)> = None;
        if idx + 1 < seq.video_tracks[vt_idx].clips.len() {
            let next = &seq.video_tracks[vt_idx].clips[idx + 1];
            let touching = (next.timeline_start - cur.timeline_end()).abs() <= ROLL_TOL;
            if touching || new_end > next.timeline_start + EPS {
                let next_shift = new_end - next.timeline_start;
                let next_new_dur = next.duration - next_shift;
                if next_new_dur < MIN_CLIP_DUR {
                    return Err(NleError::InvalidEdit(
                        "slide_edit would crush next neighbor clip".to_owned(),
                    ));
                }
                let src_delta = if next_shift >= 0.0 {
                    integrate_speed_ramp(&next.speed_ramp, next_shift)
                } else {
                    next_shift * speed_at_ramp(&next.speed_ramp, 0.0)
                };
                let next_new_src = next.source_in + src_delta;
                let next_new_ramp = shift_speed_ramp(&next.speed_ramp, next_shift);
                let consumed = integrate_speed_ramp(&next_new_ramp, next_new_dur);
                validate_video_source_bounds(
                    seq,
                    next.media_id.as_deref(),
                    next_new_src,
                    consumed,
                    "slide_edit next",
                )?;
                right_update = Some((
                    idx + 1,
                    new_end,
                    next_new_dur,
                    next_new_src.max(0.0),
                    next_new_ramp,
                    next.id.clone(),
                ));
            }
        }

        let mut modified_ids = vec![cur.id.clone()];
        let track = &mut seq.video_tracks[vt_idx];
        track.clips[idx].timeline_start = new_start.max(0.0);
        if let Some((li, dur, id)) = left_update {
            track.clips[li].duration = dur;
            modified_ids.push(id);
        }
        if let Some((ri, start, dur, src_in, ramp, id)) = right_update {
            let shift = start - track.clips[ri].timeline_start;
            track.clips[ri].timeline_start = start;
            track.clips[ri].duration = dur;
            track.clips[ri].source_in = src_in;
            track.clips[ri].speed_ramp = ramp;
            track.clips[ri].transform = track.clips[ri].transform.shifted(shift);
            modified_ids.push(id);
        }

        return Ok(NleOpReport {
            summary: format!(
                "SlideEdit slid '{}' by {:+.3}s on '{}'",
                clip_id, delta_timeline_sec, track_id
            ),
            created_ids: Vec::new(),
            modified_ids,
            removed_ids: Vec::new(),
            sequence_duration_sec: seq.duration_sec(),
        });
    }

    if let Some(at_idx) = seq.audio_tracks.iter().position(|t| t.id == track_id) {
        if seq.audio_tracks[at_idx].locked {
            return Err(NleError::TrackLocked(track_id.to_owned()));
        }
        seq.audio_tracks[at_idx]
            .clips
            .sort_by(|a, b| a.timeline_start.total_cmp(&b.timeline_start));
        let idx = seq.audio_tracks[at_idx]
            .clips
            .iter()
            .position(|c| c.id == clip_id)
            .ok_or_else(|| NleError::ClipNotFound(clip_id.to_owned()))?;
        let cur = seq.audio_tracks[at_idx].clips[idx].clone();
        let new_start = cur.timeline_start + delta_timeline_sec;
        if new_start < -1e-6 {
            return Err(NleError::InvalidEdit(
                "slide_edit would move audio clip before 0.0s".to_owned(),
            ));
        }
        let new_end = new_start.max(0.0) + cur.duration;

        let mut left_upd: Option<(usize, f64, String)> = None;
        if idx > 0 {
            let prev = &seq.audio_tracks[at_idx].clips[idx - 1];
            let touching = (prev.timeline_end() - cur.timeline_start).abs() <= ROLL_TOL;
            if touching || new_start < prev.timeline_end() - EPS {
                let prev_new_dur = new_start.max(0.0) - prev.timeline_start;
                if prev_new_dur < MIN_CLIP_DUR {
                    return Err(NleError::InvalidEdit(
                        "slide_edit would crush previous audio clip".to_owned(),
                    ));
                }
                validate_audio_source_bounds(
                    seq,
                    &prev.media_id,
                    prev.source_in,
                    prev_new_dur,
                    "slide_edit prev",
                )?;
                left_upd = Some((idx - 1, prev_new_dur, prev.id.clone()));
            }
        }
        let mut right_upd: Option<(usize, f64, f64, f64, String)> = None;
        if idx + 1 < seq.audio_tracks[at_idx].clips.len() {
            let next = &seq.audio_tracks[at_idx].clips[idx + 1];
            let touching = (next.timeline_start - cur.timeline_end()).abs() <= ROLL_TOL;
            if touching || new_end > next.timeline_start + EPS {
                let next_shift = new_end - next.timeline_start;
                let next_new_dur = next.duration - next_shift;
                if next_new_dur < MIN_CLIP_DUR {
                    return Err(NleError::InvalidEdit(
                        "slide_edit would crush next audio clip".to_owned(),
                    ));
                }
                let next_new_src = next.source_in + next_shift;
                validate_audio_source_bounds(
                    seq,
                    &next.media_id,
                    next_new_src,
                    next_new_dur,
                    "slide_edit next",
                )?;
                right_upd = Some((
                    idx + 1,
                    new_end,
                    next_new_dur,
                    next_new_src.max(0.0),
                    next.id.clone(),
                ));
            }
        }

        let mut modified_ids = vec![cur.id.clone()];
        let track = &mut seq.audio_tracks[at_idx];
        track.clips[idx].timeline_start = new_start.max(0.0);
        if let Some((li, dur, id)) = left_upd {
            track.clips[li].duration = dur;
            modified_ids.push(id);
        }
        if let Some((ri, start, dur, src_in, id)) = right_upd {
            track.clips[ri].timeline_start = start;
            track.clips[ri].duration = dur;
            track.clips[ri].source_in = src_in;
            modified_ids.push(id);
        }
        return Ok(NleOpReport {
            summary: format!(
                "SlideEdit slid audio '{}' by {:+.3}s on '{}'",
                clip_id, delta_timeline_sec, track_id
            ),
            created_ids: Vec::new(),
            modified_ids,
            removed_ids: Vec::new(),
            sequence_duration_sec: seq.duration_sec(),
        });
    }

    Err(NleError::TrackNotFound(track_id.to_owned()))
}

/// Create or adjust a cinema J-Cut / L-Cut audio lead/lag relative to a video clip while preserving A/V lip-sync.
pub(crate) fn apply_split_av_jl_cut(
    seq: &mut NleSequenceSpec,
    video_clip_id: &str,
    audio_head_delta_sec: f64,
    audio_tail_delta_sec: f64,
) -> Result<NleOpReport, NleError> {
    if !audio_head_delta_sec.is_finite() || !audio_tail_delta_sec.is_finite() {
        return Err(NleError::InvalidEdit(
            "J/L cut deltas must be finite".to_owned(),
        ));
    }

    let (vt_idx, vc_idx) = seq
        .video_tracks
        .iter()
        .enumerate()
        .find_map(|(ti, t)| {
            t.clips
                .iter()
                .position(|c| c.id == video_clip_id)
                .map(|ci| (ti, ci))
        })
        .ok_or_else(|| NleError::ClipNotFound(video_clip_id.to_owned()))?;
    if seq.video_tracks[vt_idx].locked {
        return Err(NleError::TrackLocked(seq.video_tracks[vt_idx].id.clone()));
    }

    let video_clip = seq.video_tracks[vt_idx].clips[vc_idx].clone();
    let mut created_ids = Vec::new();
    let mut modified_ids = Vec::new();

    let existing_audio_loc = video_clip.linked_audio_clip_id.as_ref().and_then(|aid| {
        seq.audio_tracks.iter().enumerate().find_map(|(ti, t)| {
            t.clips.iter().position(|c| c.id == *aid).map(|ci| (ti, ci))
        })
    });

    if let Some((at_idx, ac_idx)) = existing_audio_loc {
        if seq.audio_tracks[at_idx].locked {
            return Err(NleError::TrackLocked(seq.audio_tracks[at_idx].id.clone()));
        }
        let ac = seq.audio_tracks[at_idx].clips[ac_idx].clone();
        let new_start = ac.timeline_start + audio_head_delta_sec;
        let new_end = ac.timeline_end() + audio_tail_delta_sec;
        let new_dur = new_end - new_start;
        let new_source_in = ac.source_in + audio_head_delta_sec;
        if new_start < -1e-6 {
            return Err(NleError::InvalidEdit(
                "J-Cut head shift moves audio clip before timeline 0.0s".to_owned(),
            ));
        }
        if new_dur < MIN_CLIP_DUR {
            return Err(NleError::InvalidEdit(
                "J/L cut produces non-positive audio duration".to_owned(),
            ));
        }
        validate_audio_source_bounds(
            seq,
            &ac.media_id,
            new_source_in,
            new_dur,
            "split_av_jl_cut",
        )?;

        let target = &mut seq.audio_tracks[at_idx].clips[ac_idx];
        target.timeline_start = new_start.max(0.0);
        target.duration = new_dur;
        target.source_in = new_source_in.max(0.0);
        target.linked_video_clip_id = Some(video_clip.id.clone());
        modified_ids.push(target.id.clone());
        seq.audio_tracks[at_idx]
            .clips
            .sort_by(|a, b| a.timeline_start.total_cmp(&b.timeline_start));
    } else {
        let media_id = video_clip.media_id.clone().ok_or_else(|| {
            NleError::InvalidEdit(format!(
                "video clip '{}' has no media_id or linked audio clip for J/L cut",
                video_clip.id
            ))
        })?;
        let new_start = video_clip.timeline_start + audio_head_delta_sec;
        let new_end = video_clip.timeline_end() + audio_tail_delta_sec;
        let new_dur = new_end - new_start;
        let new_source_in = video_clip.source_in + audio_head_delta_sec;
        if new_start < -1e-6 {
            return Err(NleError::InvalidEdit(
                "J-Cut head shift moves new audio clip before timeline 0.0s".to_owned(),
            ));
        }
        if new_dur < MIN_CLIP_DUR {
            return Err(NleError::InvalidEdit(
                "J/L cut produces non-positive audio duration".to_owned(),
            ));
        }
        validate_audio_source_bounds(seq, &media_id, new_source_in, new_dur, "split_av_jl_cut")?;

        if seq.audio_tracks.is_empty() {
            seq.audio_tracks.push(AudioTrackSpec::new("A1", "Audio 1"));
        }
        let at_idx = seq
            .audio_tracks
            .iter()
            .position(|t| !t.locked)
            .ok_or_else(|| NleError::TrackLocked("all audio tracks".to_owned()))?;
        let existing_ids: HashSet<String> = seq
            .audio_tracks
            .iter()
            .flat_map(|t| t.clips.iter().map(|c| c.id.clone()))
            .collect();
        let audio_id = generate_unique_id(&existing_ids, &format!("{}_audio", video_clip.id));
        let mut new_ac = NleAudioClip::new(audio_id.clone(), media_id, new_start.max(0.0), new_dur);
        new_ac.source_in = new_source_in.max(0.0);
        new_ac.linked_video_clip_id = Some(video_clip.id.clone());

        seq.audio_tracks[at_idx].clips.push(new_ac);
        seq.audio_tracks[at_idx]
            .clips
            .sort_by(|a, b| a.timeline_start.total_cmp(&b.timeline_start));
        seq.video_tracks[vt_idx].clips[vc_idx].linked_audio_clip_id = Some(audio_id.clone());
        created_ids.push(audio_id);
        modified_ids.push(video_clip.id.clone());
    }

    Ok(NleOpReport {
        summary: format!(
            "SplitAvJlCut adjusted audio for '{}' (head {:+.3}s, tail {:+.3}s)",
            video_clip_id, audio_head_delta_sec, audio_tail_delta_sec
        ),
        created_ids,
        modified_ids,
        removed_ids: Vec::new(),
        sequence_duration_sec: seq.duration_sec(),
    })
}

/// Pack selected `clip_ids` from `track_id` into a reusable `compound_clips` sub-sequence
/// and replace them on `track_id` with a single compound `NleVideoClip`.
pub(crate) fn apply_nest_compound_clip(
    seq: &mut NleSequenceSpec,
    name: &str,
    track_id: &str,
    clip_ids: &[String],
) -> Result<NleOpReport, NleError> {
    if clip_ids.is_empty() {
        return Err(NleError::InvalidEdit(
            "nest_compound_clip requires at least one clip_id".to_owned(),
        ));
    }
    let vt_idx = seq
        .video_tracks
        .iter()
        .position(|t| t.id == track_id)
        .ok_or_else(|| NleError::TrackNotFound(track_id.to_owned()))?;
    if seq.video_tracks[vt_idx].locked {
        return Err(NleError::TrackLocked(track_id.to_owned()));
    }

    let wanted: HashSet<&str> = clip_ids.iter().map(String::as_str).collect();
    for cid in &wanted {
        if !seq.video_tracks[vt_idx].clips.iter().any(|c| c.id == *cid) {
            return Err(NleError::ClipNotFound((*cid).to_owned()));
        }
    }

    let mut selected: Vec<NleVideoClip> = seq.video_tracks[vt_idx]
        .clips
        .iter()
        .filter(|c| wanted.contains(c.id.as_str()))
        .cloned()
        .collect();
    selected.sort_by(|a, b| a.timeline_start.total_cmp(&b.timeline_start));

    let min_start = selected
        .iter()
        .map(|c| c.timeline_start)
        .fold(f64::INFINITY, f64::min);
    let max_end = selected
        .iter()
        .map(NleVideoClip::timeline_end)
        .fold(0.0f64, f64::max);
    let nested_dur = (max_end - min_start).max(MIN_CLIP_DUR);

    let mut nested = NleSequenceSpec::new(name, seq.width, seq.height, seq.fps_num, seq.fps_den);
    nested.use_proxies = seq.use_proxies;
    nested.target_lufs = seq.target_lufs;
    nested.voiceover_duck_db = seq.voiceover_duck_db;

    let mut nested_v1 = VideoTrackSpec::new("V1", "Compound Video 1");
    let mut nested_a1 = AudioTrackSpec::new("A1", "Compound Audio 1");
    let mut moved_audio_ids = Vec::new();

    for mut c in selected {
        if let Some(mid) = &c.media_id
            && let Some(item) = seq.media_pool.get(mid)
        {
            nested.media_pool.insert(mid.clone(), item.clone());
        }
        if let Some(lid) = &c.lut_id
            && let Some(item) = seq.media_pool.get(lid)
        {
            nested.media_pool.insert(lid.clone(), item.clone());
        }
        if let Some(sub_cid) = &c.compound_id
            && let Some(sub_seq) = seq.compound_clips.get(sub_cid)
        {
            nested.compound_clips.insert(sub_cid.clone(), sub_seq.clone());
        }
        if let Some(aid) = &c.linked_audio_clip_id {
            for at in &mut seq.audio_tracks {
                if at.locked {
                    continue;
                }
                if let Some(apos) = at.clips.iter().position(|ac| ac.id == *aid)
                    && at.clips[apos].timeline_start >= min_start - EPS
                {
                    let mut ac = at.clips.remove(apos);
                    if let Some(item) = seq.media_pool.get(&ac.media_id) {
                        nested.media_pool.insert(ac.media_id.clone(), item.clone());
                    }
                    ac.timeline_start = (ac.timeline_start - min_start).max(0.0);
                    moved_audio_ids.push(ac.id.clone());
                    nested_a1.clips.push(ac);
                    break;
                }
            }
        }
        c.timeline_start = (c.timeline_start - min_start).max(0.0);
        nested_v1.clips.push(c);
    }

    nested.video_tracks.push(nested_v1);
    if !nested_a1.clips.is_empty() {
        nested_a1
            .clips
            .sort_by(|a, b| a.timeline_start.total_cmp(&b.timeline_start));
        nested.audio_tracks.push(nested_a1);
    }

    let slug: String = name
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() {
                ch.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    let slug = slug.trim_matches('_');
    let base_compound_id = if slug.is_empty() {
        "compound".to_owned()
    } else {
        format!("compound_{slug}")
    };
    let existing_compounds: HashSet<String> = seq.compound_clips.keys().cloned().collect();
    let compound_id = generate_unique_id(&existing_compounds, &base_compound_id);
    seq.compound_clips.insert(compound_id.clone(), nested);

    let existing_vids: HashSet<String> = seq
        .video_tracks
        .iter()
        .flat_map(|t| t.clips.iter().map(|c| c.id.clone()))
        .collect();
    let wrapper_id = generate_unique_id(&existing_vids, &format!("nest_{compound_id}"));
    let mut wrapper =
        NleVideoClip::from_compound(wrapper_id.clone(), compound_id.clone(), min_start, nested_dur);
    wrapper.label = name.to_owned();

    let vtrack = &mut seq.video_tracks[vt_idx];
    vtrack.clips.retain(|c| !wanted.contains(c.id.as_str()));
    vtrack.clips.push(wrapper);
    vtrack
        .clips
        .sort_by(|a, b| a.timeline_start.total_cmp(&b.timeline_start));

    let mut removed_ids: Vec<String> = clip_ids.to_vec();
    removed_ids.extend(moved_audio_ids);

    Ok(NleOpReport {
        summary: format!(
            "NestCompoundClip packed {} clips into '{}' ({:.3}s) on '{}'",
            clip_ids.len(),
            compound_id,
            nested_dur,
            track_id
        ),
        created_ids: vec![wrapper_id, compound_id],
        modified_ids: Vec::new(),
        removed_ids,
        sequence_duration_sec: seq.duration_sec(),
    })
}
