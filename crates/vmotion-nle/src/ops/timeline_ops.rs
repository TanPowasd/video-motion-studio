//! Core NLE timeline editing primitives: `RazorCut`, `RippleDelete`, `RippleTrim`, and `RollEdit`,
//! plus shared source-bounds validators used by `advanced_ops`.

use crate::error::NleError;
use crate::model::NleSequenceSpec;
use crate::ops::{EPS, MIN_CLIP_DUR, NleOpReport, ROLL_TOL, generate_unique_id};
use crate::timing::{
    integrate_speed_ramp, shift_speed_ramp, speed_at_ramp, split_speed_ramp,
};
use std::collections::HashSet;

fn media_duration(seq: &NleSequenceSpec, media_id: Option<&str>) -> Option<f64> {
    media_id
        .and_then(|id| seq.media_pool.get(id))
        .and_then(|m| m.duration_sec)
}

pub(crate) fn validate_video_source_bounds(
    seq: &NleSequenceSpec,
    media_id: Option<&str>,
    source_in: f64,
    consumed_source: f64,
    context: &str,
) -> Result<(), NleError> {
    if source_in < -1e-6 {
        return Err(NleError::InvalidEdit(format!(
            "{context}: source_in ({source_in:.4}s) cannot be negative"
        )));
    }
    if let Some(md) = media_duration(seq, media_id)
        && source_in + consumed_source > md + 1e-4
    {
        return Err(NleError::InvalidEdit(format!(
            "{context}: source range [{:.4}..{:.4}] exceeds media duration {:.4}s",
            source_in,
            source_in + consumed_source,
            md
        )));
    }
    Ok(())
}

pub(crate) fn validate_audio_source_bounds(
    seq: &NleSequenceSpec,
    media_id: &str,
    source_in: f64,
    duration: f64,
    context: &str,
) -> Result<(), NleError> {
    if source_in < -1e-6 {
        return Err(NleError::InvalidEdit(format!(
            "{context}: source_in ({source_in:.4}s) cannot be negative"
        )));
    }
    if let Some(md) = media_duration(seq, Some(media_id))
        && source_in + duration > md + 1e-4
    {
        return Err(NleError::InvalidEdit(format!(
            "{context}: source range [{:.4}..{:.4}] exceeds media duration {:.4}s",
            source_in,
            source_in + duration,
            md
        )));
    }
    Ok(())
}

/// Split a clip spanning `time_sec` on `track_id` (video, audio, or adjustment track),
/// preserving speed-ramp source-time continuity via exact integration.
pub(crate) fn apply_razor_cut(
    seq: &mut NleSequenceSpec,
    track_id: &str,
    time_sec: f64,
) -> Result<NleOpReport, NleError> {
    if !time_sec.is_finite() || time_sec < 0.0 {
        return Err(NleError::InvalidTime {
            time: time_sec,
            reason: "razor cut time must be finite and non-negative".to_owned(),
        });
    }

    if let Some(vt_idx) = seq.video_tracks.iter().position(|t| t.id == track_id) {
        if seq.video_tracks[vt_idx].locked {
            return Err(NleError::TrackLocked(track_id.to_owned()));
        }
        let existing: HashSet<String> = seq
            .video_tracks
            .iter()
            .flat_map(|t| t.clips.iter().map(|c| c.id.clone()))
            .collect();
        let track = &mut seq.video_tracks[vt_idx];
        let clip_idx = track
            .clips
            .iter()
            .position(|c| time_sec > c.timeline_start + EPS && time_sec < c.timeline_end() - EPS)
            .ok_or_else(|| NleError::InvalidTime {
                time: time_sec,
                reason: format!("no video clip spans {time_sec:.4}s on track '{track_id}'"),
            })?;

        let orig = track.clips[clip_idx].clone();
        let left_dur = time_sec - orig.timeline_start;
        let right_dur = orig.duration - left_dur;
        if left_dur < MIN_CLIP_DUR || right_dur < MIN_CLIP_DUR {
            return Err(NleError::InvalidTime {
                time: time_sec,
                reason: "razor cut too close to clip boundary".to_owned(),
            });
        }

        let right_source_in = orig.source_in + integrate_speed_ramp(&orig.speed_ramp, left_dur);
        let (left_ramp, right_ramp) = split_speed_ramp(&orig.speed_ramp, left_dur);
        let right_id = generate_unique_id(&existing, &format!("{}_part2", orig.id));

        let left = &mut track.clips[clip_idx];
        left.duration = left_dur;
        left.speed_ramp = if orig.speed_ramp.is_empty() {
            Vec::new()
        } else {
            left_ramp
        };
        left.transition_out = None;

        let mut right = orig.clone();
        right.id = right_id.clone();
        right.timeline_start = time_sec;
        right.duration = right_dur;
        right.source_in = right_source_in;
        right.speed_ramp = if orig.speed_ramp.is_empty() {
            Vec::new()
        } else {
            right_ramp
        };
        right.transform = orig.transform.shifted(left_dur);
        right.transition_in = None;
        right.linked_audio_clip_id = None;

        track.clips.insert(clip_idx + 1, right);
        track
            .clips
            .sort_by(|a, b| a.timeline_start.total_cmp(&b.timeline_start));

        return Ok(NleOpReport {
            summary: format!(
                "RazorCut split '{}' into '{}' and '{}' at {:.3}s",
                orig.id, orig.id, right_id, time_sec
            ),
            created_ids: vec![right_id],
            modified_ids: vec![orig.id],
            removed_ids: Vec::new(),
            sequence_duration_sec: seq.duration_sec(),
        });
    }

    if let Some(at_idx) = seq.audio_tracks.iter().position(|t| t.id == track_id) {
        if seq.audio_tracks[at_idx].locked {
            return Err(NleError::TrackLocked(track_id.to_owned()));
        }
        let existing: HashSet<String> = seq
            .audio_tracks
            .iter()
            .flat_map(|t| t.clips.iter().map(|c| c.id.clone()))
            .collect();
        let track = &mut seq.audio_tracks[at_idx];
        let clip_idx = track
            .clips
            .iter()
            .position(|c| time_sec > c.timeline_start + EPS && time_sec < c.timeline_end() - EPS)
            .ok_or_else(|| NleError::InvalidTime {
                time: time_sec,
                reason: format!("no audio clip spans {time_sec:.4}s on track '{track_id}'"),
            })?;

        let orig = track.clips[clip_idx].clone();
        let left_dur = time_sec - orig.timeline_start;
        let right_dur = orig.duration - left_dur;
        if left_dur < MIN_CLIP_DUR || right_dur < MIN_CLIP_DUR {
            return Err(NleError::InvalidTime {
                time: time_sec,
                reason: "razor cut too close to audio clip boundary".to_owned(),
            });
        }
        let right_id = generate_unique_id(&existing, &format!("{}_part2", orig.id));

        let left = &mut track.clips[clip_idx];
        left.duration = left_dur;
        left.fade_out = 0.0;

        let mut right = orig.clone();
        right.id = right_id.clone();
        right.timeline_start = time_sec;
        right.duration = right_dur;
        right.source_in = orig.source_in + left_dur;
        right.fade_in = 0.0;
        right.linked_video_clip_id = None;

        track.clips.insert(clip_idx + 1, right);
        track
            .clips
            .sort_by(|a, b| a.timeline_start.total_cmp(&b.timeline_start));

        return Ok(NleOpReport {
            summary: format!(
                "RazorCut split audio '{}' into '{}' and '{}' at {:.3}s",
                orig.id, orig.id, right_id, time_sec
            ),
            created_ids: vec![right_id],
            modified_ids: vec![orig.id],
            removed_ids: Vec::new(),
            sequence_duration_sec: seq.duration_sec(),
        });
    }

    if let Some(adj_idx) = seq.adjustment_tracks.iter().position(|t| t.id == track_id) {
        if seq.adjustment_tracks[adj_idx].locked {
            return Err(NleError::TrackLocked(track_id.to_owned()));
        }
        let existing: HashSet<String> = seq
            .adjustment_tracks
            .iter()
            .flat_map(|t| t.clips.iter().map(|c| c.id.clone()))
            .collect();
        let track = &mut seq.adjustment_tracks[adj_idx];
        let clip_idx = track
            .clips
            .iter()
            .position(|c| time_sec > c.timeline_start + EPS && time_sec < c.timeline_end() - EPS)
            .ok_or_else(|| NleError::InvalidTime {
                time: time_sec,
                reason: format!("no adjustment clip spans {time_sec:.4}s on track '{track_id}'"),
            })?;
        let orig = track.clips[clip_idx].clone();
        let left_dur = time_sec - orig.timeline_start;
        let right_dur = orig.duration - left_dur;
        if left_dur < MIN_CLIP_DUR || right_dur < MIN_CLIP_DUR {
            return Err(NleError::InvalidTime {
                time: time_sec,
                reason: "razor cut too close to adjustment clip boundary".to_owned(),
            });
        }
        let right_id = generate_unique_id(&existing, &format!("{}_part2", orig.id));
        track.clips[clip_idx].duration = left_dur;
        let mut right = orig.clone();
        right.id = right_id.clone();
        right.timeline_start = time_sec;
        right.duration = right_dur;
        track.clips.insert(clip_idx + 1, right);
        track
            .clips
            .sort_by(|a, b| a.timeline_start.total_cmp(&b.timeline_start));
        return Ok(NleOpReport {
            summary: format!("RazorCut split adjustment '{}' at {:.3}s", orig.id, time_sec),
            created_ids: vec![right_id],
            modified_ids: vec![orig.id],
            removed_ids: Vec::new(),
            sequence_duration_sec: seq.duration_sec(),
        });
    }

    Err(NleError::TrackNotFound(track_id.to_owned()))
}

/// Remove `clip_id` on `track_id` and ripple all subsequent clips earlier to close the gap
/// (also rippling a linked counterpart clip on its track if present and unlocked).
pub(crate) fn apply_ripple_delete(
    seq: &mut NleSequenceSpec,
    track_id: &str,
    clip_id: &str,
) -> Result<NleOpReport, NleError> {
    let mut removed_ids = Vec::new();
    let mut modified_ids = Vec::new();

    if let Some(vt_idx) = seq.video_tracks.iter().position(|t| t.id == track_id) {
        if seq.video_tracks[vt_idx].locked {
            return Err(NleError::TrackLocked(track_id.to_owned()));
        }
        let track = &mut seq.video_tracks[vt_idx];
        let pos = track
            .clips
            .iter()
            .position(|c| c.id == clip_id)
            .ok_or_else(|| NleError::ClipNotFound(clip_id.to_owned()))?;
        let removed = track.clips.remove(pos);
        let shift = removed.duration;
        removed_ids.push(removed.id.clone());

        for c in &mut track.clips {
            if c.timeline_start >= removed.timeline_start - EPS {
                c.timeline_start = (c.timeline_start - shift).max(0.0);
                modified_ids.push(c.id.clone());
            }
        }

        if let Some(aid) = &removed.linked_audio_clip_id {
            for at in &mut seq.audio_tracks {
                if at.locked {
                    continue;
                }
                if let Some(apos) = at.clips.iter().position(|c| c.id == *aid) {
                    let arem = at.clips.remove(apos);
                    removed_ids.push(arem.id.clone());
                    for ac in &mut at.clips {
                        if ac.timeline_start >= arem.timeline_start - EPS {
                            ac.timeline_start = (ac.timeline_start - shift).max(0.0);
                            modified_ids.push(ac.id.clone());
                        }
                    }
                    break;
                }
            }
        }

        return Ok(NleOpReport {
            summary: format!("RippleDelete removed '{}' ({:.3}s) on '{}'", clip_id, shift, track_id),
            created_ids: Vec::new(),
            modified_ids,
            removed_ids,
            sequence_duration_sec: seq.duration_sec(),
        });
    }

    if let Some(at_idx) = seq.audio_tracks.iter().position(|t| t.id == track_id) {
        if seq.audio_tracks[at_idx].locked {
            return Err(NleError::TrackLocked(track_id.to_owned()));
        }
        let track = &mut seq.audio_tracks[at_idx];
        let pos = track
            .clips
            .iter()
            .position(|c| c.id == clip_id)
            .ok_or_else(|| NleError::ClipNotFound(clip_id.to_owned()))?;
        let removed = track.clips.remove(pos);
        let shift = removed.duration;
        removed_ids.push(removed.id.clone());

        for c in &mut track.clips {
            if c.timeline_start >= removed.timeline_start - EPS {
                c.timeline_start = (c.timeline_start - shift).max(0.0);
                modified_ids.push(c.id.clone());
            }
        }

        if let Some(vid) = &removed.linked_video_clip_id {
            for vt in &mut seq.video_tracks {
                if vt.locked {
                    continue;
                }
                if let Some(vpos) = vt.clips.iter().position(|c| c.id == *vid) {
                    let vrem = vt.clips.remove(vpos);
                    removed_ids.push(vrem.id.clone());
                    for vc in &mut vt.clips {
                        if vc.timeline_start >= vrem.timeline_start - EPS {
                            vc.timeline_start = (vc.timeline_start - shift).max(0.0);
                            modified_ids.push(vc.id.clone());
                        }
                    }
                    break;
                }
            }
        }

        return Ok(NleOpReport {
            summary: format!(
                "RippleDelete removed audio '{}' ({:.3}s) on '{}'",
                clip_id, shift, track_id
            ),
            created_ids: Vec::new(),
            modified_ids,
            removed_ids,
            sequence_duration_sec: seq.duration_sec(),
        });
    }

    if let Some(adj_idx) = seq.adjustment_tracks.iter().position(|t| t.id == track_id) {
        if seq.adjustment_tracks[adj_idx].locked {
            return Err(NleError::TrackLocked(track_id.to_owned()));
        }
        let track = &mut seq.adjustment_tracks[adj_idx];
        let pos = track
            .clips
            .iter()
            .position(|c| c.id == clip_id)
            .ok_or_else(|| NleError::ClipNotFound(clip_id.to_owned()))?;
        let removed = track.clips.remove(pos);
        let shift = removed.duration;
        removed_ids.push(removed.id.clone());
        for c in &mut track.clips {
            if c.timeline_start >= removed.timeline_start - EPS {
                c.timeline_start = (c.timeline_start - shift).max(0.0);
                modified_ids.push(c.id.clone());
            }
        }
        return Ok(NleOpReport {
            summary: format!("RippleDelete removed adjustment '{}' on '{}'", clip_id, track_id),
            created_ids: Vec::new(),
            modified_ids,
            removed_ids,
            sequence_duration_sec: seq.duration_sec(),
        });
    }

    Err(NleError::TrackNotFound(track_id.to_owned()))
}

/// Trim `clip_id`'s in-point (`delta_start`) and/or out-point (`delta_end`) and ripple downstream clips.
pub(crate) fn apply_ripple_trim(
    seq: &mut NleSequenceSpec,
    track_id: &str,
    clip_id: &str,
    delta_start: f64,
    delta_end: f64,
) -> Result<NleOpReport, NleError> {
    if !delta_start.is_finite() || !delta_end.is_finite() {
        return Err(NleError::InvalidEdit(
            "ripple_trim deltas must be finite".to_owned(),
        ));
    }
    let mut modified_ids = Vec::new();

    if let Some(vt_idx) = seq.video_tracks.iter().position(|t| t.id == track_id) {
        if seq.video_tracks[vt_idx].locked {
            return Err(NleError::TrackLocked(track_id.to_owned()));
        }
        let clip_idx = seq.video_tracks[vt_idx]
            .clips
            .iter()
            .position(|c| c.id == clip_id)
            .ok_or_else(|| NleError::ClipNotFound(clip_id.to_owned()))?;
        let orig = seq.video_tracks[vt_idx].clips[clip_idx].clone();
        let new_dur = orig.duration - delta_start + delta_end;
        if new_dur < MIN_CLIP_DUR {
            return Err(NleError::InvalidEdit(format!(
                "ripple_trim produces non-positive duration ({new_dur:.4}s) for '{clip_id}'"
            )));
        }

        let src_in_delta = if delta_start >= 0.0 {
            integrate_speed_ramp(&orig.speed_ramp, delta_start)
        } else {
            delta_start * speed_at_ramp(&orig.speed_ramp, 0.0)
        };
        let new_source_in = orig.source_in + src_in_delta;
        let new_ramp = shift_speed_ramp(&orig.speed_ramp, delta_start);
        let consumed = integrate_speed_ramp(&new_ramp, new_dur);
        validate_video_source_bounds(
            seq,
            orig.media_id.as_deref(),
            new_source_in,
            consumed,
            "ripple_trim",
        )?;

        let old_end = orig.timeline_end();
        let net_delta = new_dur - orig.duration;

        let track = &mut seq.video_tracks[vt_idx];
        let clip = &mut track.clips[clip_idx];
        clip.source_in = new_source_in.max(0.0);
        clip.duration = new_dur;
        clip.speed_ramp = new_ramp;
        clip.transform = orig.transform.shifted(delta_start);
        modified_ids.push(clip.id.clone());

        for (i, c) in track.clips.iter_mut().enumerate() {
            if i != clip_idx && c.timeline_start >= old_end - EPS {
                c.timeline_start = (c.timeline_start + net_delta).max(0.0);
                modified_ids.push(c.id.clone());
            }
        }
        track
            .clips
            .sort_by(|a, b| a.timeline_start.total_cmp(&b.timeline_start));

        return Ok(NleOpReport {
            summary: format!(
                "RippleTrim adjusted '{}' by net {:+.3}s on '{}'",
                clip_id, net_delta, track_id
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
        let clip_idx = seq.audio_tracks[at_idx]
            .clips
            .iter()
            .position(|c| c.id == clip_id)
            .ok_or_else(|| NleError::ClipNotFound(clip_id.to_owned()))?;
        let orig = seq.audio_tracks[at_idx].clips[clip_idx].clone();
        let new_dur = orig.duration - delta_start + delta_end;
        if new_dur < MIN_CLIP_DUR {
            return Err(NleError::InvalidEdit(format!(
                "ripple_trim produces non-positive duration ({new_dur:.4}s) for audio '{clip_id}'"
            )));
        }
        let new_source_in = orig.source_in + delta_start;
        validate_audio_source_bounds(seq, &orig.media_id, new_source_in, new_dur, "ripple_trim")?;

        let old_end = orig.timeline_end();
        let net_delta = new_dur - orig.duration;

        let track = &mut seq.audio_tracks[at_idx];
        let clip = &mut track.clips[clip_idx];
        clip.source_in = new_source_in.max(0.0);
        clip.duration = new_dur;
        modified_ids.push(clip.id.clone());

        for (i, c) in track.clips.iter_mut().enumerate() {
            if i != clip_idx && c.timeline_start >= old_end - EPS {
                c.timeline_start = (c.timeline_start + net_delta).max(0.0);
                modified_ids.push(c.id.clone());
            }
        }
        track
            .clips
            .sort_by(|a, b| a.timeline_start.total_cmp(&b.timeline_start));

        return Ok(NleOpReport {
            summary: format!(
                "RippleTrim adjusted audio '{}' by net {:+.3}s on '{}'",
                clip_id, net_delta, track_id
            ),
            created_ids: Vec::new(),
            modified_ids,
            removed_ids: Vec::new(),
            sequence_duration_sec: seq.duration_sec(),
        });
    }

    Err(NleError::TrackNotFound(track_id.to_owned()))
}

/// Move the shared edit cut boundary at `cut_time_sec` between two adjacent clips by `delta_sec`
/// without changing total timeline duration or downstream clips.
pub(crate) fn apply_roll_edit(
    seq: &mut NleSequenceSpec,
    track_id: &str,
    cut_time_sec: f64,
    delta_sec: f64,
) -> Result<NleOpReport, NleError> {
    if !cut_time_sec.is_finite() || !delta_sec.is_finite() {
        return Err(NleError::InvalidEdit(
            "roll_edit arguments must be finite".to_owned(),
        ));
    }

    if let Some(vt_idx) = seq.video_tracks.iter().position(|t| t.id == track_id) {
        if seq.video_tracks[vt_idx].locked {
            return Err(NleError::TrackLocked(track_id.to_owned()));
        }
        seq.video_tracks[vt_idx]
            .clips
            .sort_by(|a, b| a.timeline_start.total_cmp(&b.timeline_start));
        let pair_idx = seq.video_tracks[vt_idx]
            .clips
            .windows(2)
            .position(|w| {
                (w[0].timeline_end() - cut_time_sec).abs() <= ROLL_TOL
                    && (w[1].timeline_start - cut_time_sec).abs() <= ROLL_TOL
            })
            .ok_or_else(|| {
                NleError::InvalidEdit(format!(
                    "no adjacent cut boundary found at {cut_time_sec:.4}s on track '{track_id}'"
                ))
            })?;

        let left = seq.video_tracks[vt_idx].clips[pair_idx].clone();
        let right = seq.video_tracks[vt_idx].clips[pair_idx + 1].clone();

        let left_new_dur = left.duration + delta_sec;
        let right_new_dur = right.duration - delta_sec;
        if left_new_dur < MIN_CLIP_DUR || right_new_dur < MIN_CLIP_DUR {
            return Err(NleError::InvalidEdit(
                "roll_edit would shrink an adjacent clip below minimum duration".to_owned(),
            ));
        }

        let left_consumed = integrate_speed_ramp(&left.speed_ramp, left_new_dur);
        validate_video_source_bounds(
            seq,
            left.media_id.as_deref(),
            left.source_in,
            left_consumed,
            "roll_edit left",
        )?;

        let right_src_delta = if delta_sec >= 0.0 {
            integrate_speed_ramp(&right.speed_ramp, delta_sec)
        } else {
            delta_sec * speed_at_ramp(&right.speed_ramp, 0.0)
        };
        let right_new_source_in = right.source_in + right_src_delta;
        let right_new_ramp = shift_speed_ramp(&right.speed_ramp, delta_sec);
        let right_consumed = integrate_speed_ramp(&right_new_ramp, right_new_dur);
        validate_video_source_bounds(
            seq,
            right.media_id.as_deref(),
            right_new_source_in,
            right_consumed,
            "roll_edit right",
        )?;

        let track = &mut seq.video_tracks[vt_idx];
        track.clips[pair_idx].duration = left_new_dur;
        track.clips[pair_idx + 1].timeline_start = left.timeline_start + left_new_dur;
        track.clips[pair_idx + 1].duration = right_new_dur;
        track.clips[pair_idx + 1].source_in = right_new_source_in.max(0.0);
        track.clips[pair_idx + 1].speed_ramp = right_new_ramp;
        track.clips[pair_idx + 1].transform = right.transform.shifted(delta_sec);

        return Ok(NleOpReport {
            summary: format!(
                "RollEdit shifted cut between '{}' and '{}' by {:+.3}s on '{}'",
                left.id, right.id, delta_sec, track_id
            ),
            created_ids: Vec::new(),
            modified_ids: vec![left.id, right.id],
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
        let pair_idx = seq.audio_tracks[at_idx]
            .clips
            .windows(2)
            .position(|w| {
                (w[0].timeline_end() - cut_time_sec).abs() <= ROLL_TOL
                    && (w[1].timeline_start - cut_time_sec).abs() <= ROLL_TOL
            })
            .ok_or_else(|| {
                NleError::InvalidEdit(format!(
                    "no adjacent audio cut boundary found at {cut_time_sec:.4}s on track '{track_id}'"
                ))
            })?;

        let left = seq.audio_tracks[at_idx].clips[pair_idx].clone();
        let right = seq.audio_tracks[at_idx].clips[pair_idx + 1].clone();
        let left_new_dur = left.duration + delta_sec;
        let right_new_dur = right.duration - delta_sec;
        if left_new_dur < MIN_CLIP_DUR || right_new_dur < MIN_CLIP_DUR {
            return Err(NleError::InvalidEdit(
                "roll_edit would shrink an audio clip below minimum duration".to_owned(),
            ));
        }
        validate_audio_source_bounds(
            seq,
            &left.media_id,
            left.source_in,
            left_new_dur,
            "roll_edit left",
        )?;
        let right_new_source_in = right.source_in + delta_sec;
        validate_audio_source_bounds(
            seq,
            &right.media_id,
            right_new_source_in,
            right_new_dur,
            "roll_edit right",
        )?;

        let track = &mut seq.audio_tracks[at_idx];
        track.clips[pair_idx].duration = left_new_dur;
        track.clips[pair_idx + 1].timeline_start = left.timeline_start + left_new_dur;
        track.clips[pair_idx + 1].duration = right_new_dur;
        track.clips[pair_idx + 1].source_in = right_new_source_in.max(0.0);

        return Ok(NleOpReport {
            summary: format!(
                "RollEdit shifted audio cut between '{}' and '{}' by {:+.3}s",
                left.id, right.id, delta_sec
            ),
            created_ids: Vec::new(),
            modified_ids: vec![left.id, right.id],
            removed_ids: Vec::new(),
            sequence_duration_sec: seq.duration_sec(),
        });
    }

    Err(NleError::TrackNotFound(track_id.to_owned()))
}
