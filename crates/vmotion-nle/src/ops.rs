//! Atomic AI & Studio Professional NLE Edit Operations (`apply_nle_op`).
//!
//! All edit operations validate constraints before mutating sequence state, respect track locks,
//! preserve exact speed-ramp source integrals across cuts/trims, and produce structured `NleOpReport`s.

mod advanced_ops;
mod auto_edit;
mod timeline_ops;

pub use auto_edit::{
    AutoSilenceCutParams, apply_auto_silence_cut_with_pcm, detect_speech_segments,
};

use crate::error::NleError;
use crate::model::{ClipTransition, CurveKnotsSpec, NleSequenceSpec, TimelineMarker};
use crate::timing::SpeedKeyframe;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use vmotion_core::{ChromaKeySettings, ColorGrade3Way, HslQualifierSettings, VectorMaskSettings};

pub(crate) const EPS: f64 = 1e-5;
pub(crate) const MIN_CLIP_DUR: f64 = 1e-3;
pub(crate) const ROLL_TOL: f64 = 5e-3;

/// Structured report returned after applying any atomic `NleEditOp`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NleOpReport {
    /// Human/AI-readable summary of the mutation performed.
    pub summary: String,
    /// Newly created clip, compound clip, or marker identifiers.
    pub created_ids: Vec<String>,
    /// Existing clip or marker identifiers modified by this operation.
    pub modified_ids: Vec<String>,
    /// Clip or marker identifiers removed by this operation.
    pub removed_ids: Vec<String>,
    /// Resulting total sequence duration in seconds after applying the edit.
    pub sequence_duration_sec: f64,
}

/// Atomic Premiere Pro / DaVinci Resolve editing primitives accepted by `apply_nle_op`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum NleEditOp {
    /// Split the clip spanning `time_sec` on `track_id`, updating `source_in` via the exact speed-ramp integral.
    RazorCut {
        /// Target track ID (`V1`, `A1`, `ADJ1`, ...).
        track_id: String,
        /// Sequence timeline timestamp in seconds where the cut occurs.
        time_sec: f64,
    },
    /// Remove `clip_id` on `track_id` and shift subsequent clips (and linked A/V tracks) earlier to close the gap.
    RippleDelete {
        /// Target track ID.
        track_id: String,
        /// Clip ID to delete.
        clip_id: String,
    },
    /// Trim a clip's head (`delta_start`) and/or tail (`delta_end`) and ripple all subsequent clips on the track.
    RippleTrim {
        /// Target track ID.
        track_id: String,
        /// Clip ID to trim.
        clip_id: String,
        /// Head trim in seconds (`> 0` trims inward, `< 0` extends head into source handle).
        #[serde(default)]
        delta_start: f64,
        /// Tail trim in seconds (`> 0` extends tail outward, `< 0` trims tail inward).
        #[serde(default)]
        delta_end: f64,
    },
    /// Shift the edit boundary at `cut_time_sec` between two adjacent clips by `delta_sec` without altering total duration.
    RollEdit {
        /// Target track ID.
        track_id: String,
        /// Existing cut boundary timestamp in seconds.
        cut_time_sec: f64,
        /// Signed boundary shift in seconds (`> 0` moves cut right, `< 0` moves cut left).
        delta_sec: f64,
    },
    /// Shift `source_in` by `delta_source_sec` while holding timeline position and duration strictly fixed.
    SlipEdit {
        /// Target track ID.
        track_id: String,
        /// Clip ID to slip.
        clip_id: String,
        /// Signed offset added to `source_in` in seconds.
        delta_source_sec: f64,
    },
    /// Slide `clip_id` along the timeline by `delta_timeline_sec`, trimming adjacent left/right clips to compensate.
    SlideEdit {
        /// Target track ID.
        track_id: String,
        /// Clip ID to slide.
        clip_id: String,
        /// Signed timeline shift in seconds.
        delta_timeline_sec: f64,
    },
    /// Create or adjust a cinema J-Cut (audio lead) / L-Cut (audio lag) relative to a video clip while keeping lip-sync.
    SplitAvJlCut {
        /// Target video clip ID.
        video_clip_id: String,
        /// Signed shift to audio start (`< 0` creates a J-Cut; `> 0` delays audio entry).
        #[serde(default)]
        audio_head_delta_sec: f64,
        /// Signed shift to audio end (`> 0` creates an L-Cut; `< 0` trims audio tail early).
        #[serde(default)]
        audio_tail_delta_sec: f64,
    },
    /// Pack selected clips into a reusable `compound_clips` sub-sequence and replace them with one compound clip.
    NestCompoundClip {
        /// Display name for the new compound clip.
        name: String,
        /// Video track ID containing the selected clips.
        track_id: String,
        /// Clip IDs to nest together.
        clip_ids: Vec<String>,
    },
    /// Analyze real PCM RMS windows of an audio clip, strip silent gaps, and ripple audio + optional linked video track.
    AutoSilenceCut {
        /// Audio track ID containing `clip_id`.
        audio_track_id: String,
        /// Audio clip ID to analyze.
        clip_id: String,
        /// RMS silence threshold in dBFS (e.g. `-38.0`).
        threshold_db: f32,
        /// Minimum contiguous silence duration in seconds to cut.
        min_silence_sec: f64,
        /// Padding retained on each side of kept speech segments in seconds.
        padding_sec: f64,
        /// Optional linked video track ID to split and ripple in lockstep.
        #[serde(default)]
        ripple_video_track_id: Option<String>,
    },
    /// Assemble a beat-synchronized montage on `video_track_id` cycling across `media_ids`.
    AutoBeatAssembly {
        /// Target video track ID.
        video_track_id: String,
        /// Media pool IDs cycled across beat segments.
        media_ids: Vec<String>,
        /// Beat cut timestamps in seconds.
        beat_times_sec: Vec<f64>,
        /// Optional GPU transition applied between beat cuts.
        #[serde(default)]
        transition: Option<ClipTransition>,
    },
    /// Insert or update a timeline marker (matched by `marker.id` when non-empty).
    UpsertMarker {
        /// Marker definition to upsert.
        marker: TimelineMarker,
    },
    /// Update DaVinci 3-way color grade and optional 3D LUT on a video or adjustment clip.
    SetClipGrade {
        /// Target video or adjustment track ID.
        track_id: String,
        /// Target clip ID.
        clip_id: String,
        /// 3-way Lift/Gamma/Gain + contrast/saturation/temp/tint grade.
        grade: ColorGrade3Way,
        /// Optional 3D LUT ID from `media_pool` (or `"builtin:..."`).
        #[serde(default)]
        lut_id: Option<String>,
        /// Optional 3D LUT strength `[0.0, 1.0]`.
        #[serde(default)]
        lut_strength: Option<f32>,
    },
    /// Update GPU Chroma Key + spill suppression settings on a video or adjustment clip.
    SetClipChromaKey {
        /// Target video or adjustment track ID.
        track_id: String,
        /// Target clip ID.
        clip_id: String,
        /// Chroma key parameters.
        chroma_key: ChromaKeySettings,
    },
    /// Update analytic GPU Vector Mask settings on a video or adjustment clip.
    SetClipMask {
        /// Target video or adjustment track ID.
        track_id: String,
        /// Target clip ID.
        clip_id: String,
        /// Vector mask parameters.
        mask: VectorMaskSettings,
    },
    /// Update variable speed-ramp keyframes on a video clip.
    SetClipSpeedRamp {
        /// Target video track ID.
        track_id: String,
        /// Target video clip ID.
        clip_id: String,
        /// Speed ramp velocity keyframes.
        speed_ramp: Vec<SpeedKeyframe>,
    },
    /// Update RGB & Master Luma curve control points (compiled to `CurveLut256`) on a video or adjustment clip.
    SetClipCurves {
        /// Target video or adjustment track ID.
        track_id: String,
        /// Target clip ID.
        clip_id: String,
        /// Curve control points.
        curves: CurveKnotsSpec,
    },
    /// Update secondary DaVinci HSL Qualifier settings on a video or adjustment clip.
    SetClipHslQualifier {
        /// Target video or adjustment track ID.
        track_id: String,
        /// Target clip ID.
        clip_id: String,
        /// HSL qualifier settings.
        hsl_qualifier: HslQualifierSettings,
    },
}

/// Apply an atomic `NleEditOp` to `seq`, validating all constraints and returning a structured `NleOpReport`.
pub fn apply_nle_op(seq: &mut NleSequenceSpec, op: &NleEditOp) -> Result<NleOpReport, NleError> {
    match op {
        NleEditOp::RazorCut { track_id, time_sec } => {
            timeline_ops::apply_razor_cut(seq, track_id, *time_sec)
        }
        NleEditOp::RippleDelete { track_id, clip_id } => {
            timeline_ops::apply_ripple_delete(seq, track_id, clip_id)
        }
        NleEditOp::RippleTrim {
            track_id,
            clip_id,
            delta_start,
            delta_end,
        } => timeline_ops::apply_ripple_trim(seq, track_id, clip_id, *delta_start, *delta_end),
        NleEditOp::RollEdit {
            track_id,
            cut_time_sec,
            delta_sec,
        } => timeline_ops::apply_roll_edit(seq, track_id, *cut_time_sec, *delta_sec),
        NleEditOp::SlipEdit {
            track_id,
            clip_id,
            delta_source_sec,
        } => advanced_ops::apply_slip_edit(seq, track_id, clip_id, *delta_source_sec),
        NleEditOp::SlideEdit {
            track_id,
            clip_id,
            delta_timeline_sec,
        } => advanced_ops::apply_slide_edit(seq, track_id, clip_id, *delta_timeline_sec),
        NleEditOp::SplitAvJlCut {
            video_clip_id,
            audio_head_delta_sec,
            audio_tail_delta_sec,
        } => advanced_ops::apply_split_av_jl_cut(
            seq,
            video_clip_id,
            *audio_head_delta_sec,
            *audio_tail_delta_sec,
        ),
        NleEditOp::NestCompoundClip {
            name,
            track_id,
            clip_ids,
        } => advanced_ops::apply_nest_compound_clip(seq, name, track_id, clip_ids),
        NleEditOp::AutoSilenceCut {
            audio_track_id,
            clip_id,
            threshold_db,
            min_silence_sec,
            padding_sec,
            ripple_video_track_id,
        } => auto_edit::apply_auto_silence_cut_from_disk(
            seq,
            &AutoSilenceCutParams {
                audio_track_id: audio_track_id.clone(),
                clip_id: clip_id.clone(),
                threshold_db: *threshold_db,
                min_silence_sec: *min_silence_sec,
                padding_sec: *padding_sec,
                ripple_video_track_id: ripple_video_track_id.clone(),
            },
        ),
        NleEditOp::AutoBeatAssembly {
            video_track_id,
            media_ids,
            beat_times_sec,
            transition,
        } => auto_edit::apply_auto_beat_assembly(
            seq,
            video_track_id,
            media_ids,
            beat_times_sec,
            *transition,
        ),
        NleEditOp::UpsertMarker { marker } => apply_upsert_marker(seq, marker),
        NleEditOp::SetClipGrade {
            track_id,
            clip_id,
            grade,
            lut_id,
            lut_strength,
        } => apply_set_clip_grade(seq, track_id, clip_id, *grade, lut_id.clone(), *lut_strength),
        NleEditOp::SetClipChromaKey {
            track_id,
            clip_id,
            chroma_key,
        } => apply_set_clip_chroma_key(seq, track_id, clip_id, *chroma_key),
        NleEditOp::SetClipMask {
            track_id,
            clip_id,
            mask,
        } => apply_set_clip_mask(seq, track_id, clip_id, *mask),
        NleEditOp::SetClipSpeedRamp {
            track_id,
            clip_id,
            speed_ramp,
        } => apply_set_clip_speed_ramp(seq, track_id, clip_id, speed_ramp),
        NleEditOp::SetClipCurves {
            track_id,
            clip_id,
            curves,
        } => apply_set_clip_curves(seq, track_id, clip_id, curves),
        NleEditOp::SetClipHslQualifier {
            track_id,
            clip_id,
            hsl_qualifier,
        } => apply_set_clip_hsl(seq, track_id, clip_id, *hsl_qualifier),
    }
}

pub(crate) fn generate_unique_id(existing: &HashSet<String>, base: &str) -> String {
    if !existing.contains(base) {
        return base.to_owned();
    }
    let mut n = 2u32;
    loop {
        let candidate = format!("{base}_{n}");
        if !existing.contains(&candidate) {
            return candidate;
        }
        n += 1;
    }
}

fn apply_upsert_marker(
    seq: &mut NleSequenceSpec,
    marker: &TimelineMarker,
) -> Result<NleOpReport, NleError> {
    if !marker.time_sec.is_finite() || marker.time_sec < 0.0 || !marker.duration_sec.is_finite() || marker.duration_sec < 0.0 {
        return Err(NleError::InvalidTime {
            time: marker.time_sec,
            reason: "marker time_sec and duration_sec must be finite and non-negative".to_owned(),
        });
    }
    let mut item = marker.clone();
    if item.id.is_empty() {
        let existing: HashSet<String> = seq.markers.iter().map(|m| m.id.clone()).collect();
        item.id = generate_unique_id(&existing, &format!("m_{}", seq.markers.len() + 1));
    }
    let mut created = Vec::new();
    let mut modified = Vec::new();
    if let Some(pos) = seq.markers.iter().position(|m| m.id == item.id) {
        seq.markers[pos] = item.clone();
        modified.push(item.id.clone());
    } else {
        created.push(item.id.clone());
        seq.markers.push(item.clone());
    }
    seq.markers.sort_by(|a, b| a.time_sec.total_cmp(&b.time_sec));
    Ok(NleOpReport {
        summary: format!("UpsertMarker '{}' at {:.3}s", item.name, item.time_sec),
        created_ids: created,
        modified_ids: modified,
        removed_ids: Vec::new(),
        sequence_duration_sec: seq.duration_sec(),
    })
}

fn apply_set_clip_grade(
    seq: &mut NleSequenceSpec,
    track_id: &str,
    clip_id: &str,
    grade: ColorGrade3Way,
    lut_id: Option<String>,
    lut_strength: Option<f32>,
) -> Result<NleOpReport, NleError> {
    if let Some(vt) = seq.video_tracks.iter_mut().find(|t| t.id == track_id) {
        if vt.locked {
            return Err(NleError::TrackLocked(track_id.to_owned()));
        }
        let clip = vt
            .clips
            .iter_mut()
            .find(|c| c.id == clip_id)
            .ok_or_else(|| NleError::ClipNotFound(clip_id.to_owned()))?;
        clip.grade = grade;
        clip.lut_id = lut_id;
        if let Some(s) = lut_strength {
            clip.lut_strength = s.clamp(0.0, 1.0);
        }
        return Ok(NleOpReport {
            summary: format!("SetClipGrade updated '{}' on '{}'", clip_id, track_id),
            created_ids: Vec::new(),
            modified_ids: vec![clip_id.to_owned()],
            removed_ids: Vec::new(),
            sequence_duration_sec: seq.duration_sec(),
        });
    }
    if let Some(adj) = seq.adjustment_tracks.iter_mut().find(|t| t.id == track_id) {
        if adj.locked {
            return Err(NleError::TrackLocked(track_id.to_owned()));
        }
        let clip = adj
            .clips
            .iter_mut()
            .find(|c| c.id == clip_id)
            .ok_or_else(|| NleError::ClipNotFound(clip_id.to_owned()))?;
        clip.grade = grade;
        clip.lut_id = lut_id;
        if let Some(s) = lut_strength {
            clip.lut_strength = s.clamp(0.0, 1.0);
        }
        return Ok(NleOpReport {
            summary: format!("SetClipGrade updated adjustment '{}' on '{}'", clip_id, track_id),
            created_ids: Vec::new(),
            modified_ids: vec![clip_id.to_owned()],
            removed_ids: Vec::new(),
            sequence_duration_sec: seq.duration_sec(),
        });
    }
    Err(NleError::TrackNotFound(track_id.to_owned()))
}

fn apply_set_clip_chroma_key(
    seq: &mut NleSequenceSpec,
    track_id: &str,
    clip_id: &str,
    chroma_key: ChromaKeySettings,
) -> Result<NleOpReport, NleError> {
    if let Some(vt) = seq.video_tracks.iter_mut().find(|t| t.id == track_id) {
        if vt.locked {
            return Err(NleError::TrackLocked(track_id.to_owned()));
        }
        let clip = vt
            .clips
            .iter_mut()
            .find(|c| c.id == clip_id)
            .ok_or_else(|| NleError::ClipNotFound(clip_id.to_owned()))?;
        clip.effect.chroma_key = chroma_key;
        return Ok(NleOpReport {
            summary: format!("SetClipChromaKey updated '{}' on '{}'", clip_id, track_id),
            created_ids: Vec::new(),
            modified_ids: vec![clip_id.to_owned()],
            removed_ids: Vec::new(),
            sequence_duration_sec: seq.duration_sec(),
        });
    }
    if let Some(adj) = seq.adjustment_tracks.iter_mut().find(|t| t.id == track_id) {
        if adj.locked {
            return Err(NleError::TrackLocked(track_id.to_owned()));
        }
        let clip = adj
            .clips
            .iter_mut()
            .find(|c| c.id == clip_id)
            .ok_or_else(|| NleError::ClipNotFound(clip_id.to_owned()))?;
        clip.effect.chroma_key = chroma_key;
        return Ok(NleOpReport {
            summary: format!("SetClipChromaKey updated adjustment '{}' on '{}'", clip_id, track_id),
            created_ids: Vec::new(),
            modified_ids: vec![clip_id.to_owned()],
            removed_ids: Vec::new(),
            sequence_duration_sec: seq.duration_sec(),
        });
    }
    Err(NleError::TrackNotFound(track_id.to_owned()))
}

fn apply_set_clip_mask(
    seq: &mut NleSequenceSpec,
    track_id: &str,
    clip_id: &str,
    mask: VectorMaskSettings,
) -> Result<NleOpReport, NleError> {
    if let Some(vt) = seq.video_tracks.iter_mut().find(|t| t.id == track_id) {
        if vt.locked {
            return Err(NleError::TrackLocked(track_id.to_owned()));
        }
        let clip = vt
            .clips
            .iter_mut()
            .find(|c| c.id == clip_id)
            .ok_or_else(|| NleError::ClipNotFound(clip_id.to_owned()))?;
        clip.effect.mask = mask;
        return Ok(NleOpReport {
            summary: format!("SetClipMask updated '{}' on '{}'", clip_id, track_id),
            created_ids: Vec::new(),
            modified_ids: vec![clip_id.to_owned()],
            removed_ids: Vec::new(),
            sequence_duration_sec: seq.duration_sec(),
        });
    }
    if let Some(adj) = seq.adjustment_tracks.iter_mut().find(|t| t.id == track_id) {
        if adj.locked {
            return Err(NleError::TrackLocked(track_id.to_owned()));
        }
        let clip = adj
            .clips
            .iter_mut()
            .find(|c| c.id == clip_id)
            .ok_or_else(|| NleError::ClipNotFound(clip_id.to_owned()))?;
        clip.effect.mask = mask;
        return Ok(NleOpReport {
            summary: format!("SetClipMask updated adjustment '{}' on '{}'", clip_id, track_id),
            created_ids: Vec::new(),
            modified_ids: vec![clip_id.to_owned()],
            removed_ids: Vec::new(),
            sequence_duration_sec: seq.duration_sec(),
        });
    }
    Err(NleError::TrackNotFound(track_id.to_owned()))
}

fn apply_set_clip_speed_ramp(
    seq: &mut NleSequenceSpec,
    track_id: &str,
    clip_id: &str,
    speed_ramp: &[SpeedKeyframe],
) -> Result<NleOpReport, NleError> {
    for k in speed_ramp {
        if !k.local_time_sec.is_finite()
            || k.local_time_sec < 0.0
            || !k.speed.is_finite()
            || k.speed < 0.0
        {
            return Err(NleError::InvalidEdit(
                "speed_ramp keyframes must have finite non-negative time and speed".to_owned(),
            ));
        }
    }
    let vt = seq
        .video_tracks
        .iter_mut()
        .find(|t| t.id == track_id)
        .ok_or_else(|| NleError::TrackNotFound(track_id.to_owned()))?;
    if vt.locked {
        return Err(NleError::TrackLocked(track_id.to_owned()));
    }
    let clip = vt
        .clips
        .iter_mut()
        .find(|c| c.id == clip_id)
        .ok_or_else(|| NleError::ClipNotFound(clip_id.to_owned()))?;
    let mut sorted = speed_ramp.to_vec();
    sorted.sort_by(|a, b| a.local_time_sec.total_cmp(&b.local_time_sec));
    clip.speed_ramp = sorted;
    Ok(NleOpReport {
        summary: format!(
            "SetClipSpeedRamp set {} knots on '{}' ({})",
            speed_ramp.len(),
            clip_id,
            track_id
        ),
        created_ids: Vec::new(),
        modified_ids: vec![clip_id.to_owned()],
        removed_ids: Vec::new(),
        sequence_duration_sec: seq.duration_sec(),
    })
}

fn apply_set_clip_curves(
    seq: &mut NleSequenceSpec,
    track_id: &str,
    clip_id: &str,
    curves: &CurveKnotsSpec,
) -> Result<NleOpReport, NleError> {
    let lut = curves.to_lut256();
    if let Some(vt) = seq.video_tracks.iter_mut().find(|t| t.id == track_id) {
        if vt.locked {
            return Err(NleError::TrackLocked(track_id.to_owned()));
        }
        let clip = vt
            .clips
            .iter_mut()
            .find(|c| c.id == clip_id)
            .ok_or_else(|| NleError::ClipNotFound(clip_id.to_owned()))?;
        clip.curve_knots = Some(curves.clone());
        clip.effect.curves = lut;
        return Ok(NleOpReport {
            summary: format!("SetClipCurves updated '{}' on '{}'", clip_id, track_id),
            created_ids: Vec::new(),
            modified_ids: vec![clip_id.to_owned()],
            removed_ids: Vec::new(),
            sequence_duration_sec: seq.duration_sec(),
        });
    }
    if let Some(adj) = seq.adjustment_tracks.iter_mut().find(|t| t.id == track_id) {
        if adj.locked {
            return Err(NleError::TrackLocked(track_id.to_owned()));
        }
        let clip = adj
            .clips
            .iter_mut()
            .find(|c| c.id == clip_id)
            .ok_or_else(|| NleError::ClipNotFound(clip_id.to_owned()))?;
        clip.curve_knots = Some(curves.clone());
        clip.effect.curves = lut;
        return Ok(NleOpReport {
            summary: format!("SetClipCurves updated adjustment '{}' on '{}'", clip_id, track_id),
            created_ids: Vec::new(),
            modified_ids: vec![clip_id.to_owned()],
            removed_ids: Vec::new(),
            sequence_duration_sec: seq.duration_sec(),
        });
    }
    Err(NleError::TrackNotFound(track_id.to_owned()))
}

fn apply_set_clip_hsl(
    seq: &mut NleSequenceSpec,
    track_id: &str,
    clip_id: &str,
    hsl: HslQualifierSettings,
) -> Result<NleOpReport, NleError> {
    if let Some(vt) = seq.video_tracks.iter_mut().find(|t| t.id == track_id) {
        if vt.locked {
            return Err(NleError::TrackLocked(track_id.to_owned()));
        }
        let clip = vt
            .clips
            .iter_mut()
            .find(|c| c.id == clip_id)
            .ok_or_else(|| NleError::ClipNotFound(clip_id.to_owned()))?;
        clip.effect.hsl_qualifier = hsl;
        return Ok(NleOpReport {
            summary: format!("SetClipHslQualifier updated '{}' on '{}'", clip_id, track_id),
            created_ids: Vec::new(),
            modified_ids: vec![clip_id.to_owned()],
            removed_ids: Vec::new(),
            sequence_duration_sec: seq.duration_sec(),
        });
    }
    if let Some(adj) = seq.adjustment_tracks.iter_mut().find(|t| t.id == track_id) {
        if adj.locked {
            return Err(NleError::TrackLocked(track_id.to_owned()));
        }
        let clip = adj
            .clips
            .iter_mut()
            .find(|c| c.id == clip_id)
            .ok_or_else(|| NleError::ClipNotFound(clip_id.to_owned()))?;
        clip.effect.hsl_qualifier = hsl;
        return Ok(NleOpReport {
            summary: format!("SetClipHslQualifier updated adjustment '{}' on '{}'", clip_id, track_id),
            created_ids: Vec::new(),
            modified_ids: vec![clip_id.to_owned()],
            removed_ids: Vec::new(),
            sequence_duration_sec: seq.duration_sec(),
        });
    }
    Err(NleError::TrackNotFound(track_id.to_owned()))
}
