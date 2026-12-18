//! OpenTimelineIO (`.otio` JSON) importer handling `Timeline.1`, `Stack.1`, `Track.1`,
//! `Clip.2`, `Gap.1`, `Transition.1`, `Marker.2`, `RationalTime.1`, `TimeRange.1`,
//! `ExternalReference.1`, `MissingReference.1`, and `LinearTimeWarp.1`.

use crate::error::NleError;
use crate::interchange::fcpxml_time::str_to_transition_kind;
use crate::model::{
    AudioTrackSpec, ClipTransition, MediaKind, MediaPoolItem, NleAudioClip, NleSequenceSpec,
    NleVideoClip, TimelineMarker, VideoTrackSpec,
};
use crate::timing::SpeedKeyframe;
use serde_json::Value;
use vmotion_core::BlendMode;

/// Import an OpenTimelineIO (`.otio` JSON) timeline into an `NleSequenceSpec`.
pub fn import_otio(json_str: &str) -> Result<NleSequenceSpec, NleError> {
    let root: Value = serde_json::from_str(json_str)?;
    let schema = root
        .get("OTIO_SCHEMA")
        .and_then(Value::as_str)
        .unwrap_or("");
    if !schema.starts_with("Timeline.") {
        return Err(NleError::Interchange(format!(
            "expected OTIO Timeline.1 root schema, got '{schema}'"
        )));
    }

    let title = root
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("Untitled Sequence")
        .to_owned();

    let vm_meta = root.get("metadata").and_then(|m| m.get("vmotion"));
    let width = vm_meta
        .and_then(|v| v.get("width"))
        .and_then(Value::as_u64)
        .unwrap_or(1920) as u32;
    let height = vm_meta
        .and_then(|v| v.get("height"))
        .and_then(Value::as_u64)
        .unwrap_or(1080) as u32;

    let global_rate = root
        .get("global_start_time")
        .and_then(|rt| rt.get("rate"))
        .and_then(Value::as_f64)
        .filter(|r| r.is_finite() && *r > 0.0)
        .unwrap_or(60.0);

    let (fps_num, fps_den) = match (
        vm_meta.and_then(|v| v.get("fps_num")).and_then(Value::as_u64),
        vm_meta.and_then(|v| v.get("fps_den")).and_then(Value::as_u64),
    ) {
        (Some(n), Some(d)) if n > 0 && d > 0 => (n as u32, d as u32),
        _ => infer_rational_fps(global_rate),
    };

    let mut seq = NleSequenceSpec::new(title, width, height, fps_num, fps_den);
    if let Some(vm) = vm_meta {
        seq.bpm = vm.get("bpm").and_then(Value::as_f64);
        if let Some(lufs) = vm.get("target_lufs") {
            seq.target_lufs = lufs.as_f64().map(|v| v as f32);
        }
        if let Some(duck) = vm.get("voiceover_duck_db").and_then(Value::as_f64) {
            seq.voiceover_duck_db = duck as f32;
        }
        if let Some(p) = vm.get("use_proxies").and_then(Value::as_bool) {
            seq.use_proxies = p;
        }
    }

    let Some(stack) = root.get("tracks") else {
        return Ok(seq);
    };

    let mut marker_counter = 0usize;
    let mut clip_counter = 0usize;

    if let Some(markers) = stack.get("markers").and_then(Value::as_array) {
        for m in markers {
            if let Some(parsed) = parse_otio_marker(m, 0.0, &mut marker_counter) {
                seq.markers.push(parsed);
            }
        }
    }

    if let Some(tracks) = stack.get("children").and_then(Value::as_array) {
        for track in tracks {
            let t_schema = track
                .get("OTIO_SCHEMA")
                .and_then(Value::as_str)
                .unwrap_or("");
            if !t_schema.starts_with("Track.") {
                continue;
            }
            let kind = track.get("kind").and_then(Value::as_str).unwrap_or("Video");
            if let Some(t_markers) = track.get("markers").and_then(Value::as_array) {
                for m in t_markers {
                    if let Some(parsed) = parse_otio_marker(m, 0.0, &mut marker_counter) {
                        seq.markers.push(parsed);
                    }
                }
            }

            if kind.eq_ignore_ascii_case("Audio") {
                import_audio_track(&mut seq, track, &mut clip_counter, &mut marker_counter);
            } else {
                import_video_track(&mut seq, track, &mut clip_counter, &mut marker_counter);
            }
        }
    }

    seq.markers.sort_by(|a, b| a.time_sec.total_cmp(&b.time_sec));
    Ok(seq)
}

fn import_audio_track(
    seq: &mut NleSequenceSpec,
    track: &Value,
    clip_counter: &mut usize,
    marker_counter: &mut usize,
) {
    let t_name = track.get("name").and_then(Value::as_str).unwrap_or("");
    let t_enabled = track
        .get("enabled")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let t_vm = track.get("metadata").and_then(|m| m.get("vmotion"));
    let default_id = format!("A{}", seq.audio_tracks.len() + 1);
    let track_id = t_vm
        .and_then(|v| v.get("track_id"))
        .and_then(Value::as_str)
        .map(ToOwned::to_owned)
        .unwrap_or(default_id);
    let mut at = AudioTrackSpec::new(
        track_id.clone(),
        if t_name.is_empty() { &track_id } else { t_name },
    );
    at.mute = t_vm
        .and_then(|v| v.get("mute"))
        .and_then(Value::as_bool)
        .unwrap_or(!t_enabled);
    at.solo = t_vm
        .and_then(|v| v.get("solo"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    at.locked = t_vm
        .and_then(|v| v.get("locked"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    at.gain_db = t_vm
        .and_then(|v| v.get("gain_db"))
        .and_then(Value::as_f64)
        .unwrap_or(0.0) as f32;
    at.pan = t_vm
        .and_then(|v| v.get("pan"))
        .and_then(Value::as_f64)
        .unwrap_or(0.0) as f32;
    if let Some(bus) = t_vm.and_then(|v| v.get("bus")).and_then(Value::as_str) {
        at.bus = bus.to_owned();
    }

    let mut cursor = 0.0f64;
    if let Some(children) = track.get("children").and_then(Value::as_array) {
        for child in children {
            let c_schema = child
                .get("OTIO_SCHEMA")
                .and_then(Value::as_str)
                .unwrap_or("");
            if c_schema.starts_with("Gap.") {
                cursor += parse_range_duration(child.get("source_range")).unwrap_or(0.0);
            } else if c_schema.starts_with("Clip.") {
                *clip_counter += 1;
                let (src_in, dur) = parse_source_range(child.get("source_range"));
                let media_id = register_otio_media(
                    seq,
                    child.get("media_reference"),
                    MediaKind::Audio,
                    *clip_counter,
                );
                let c_vm = child.get("metadata").and_then(|m| m.get("vmotion"));
                let clip_id = c_vm
                    .and_then(|v| v.get("clip_id"))
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned)
                    .unwrap_or_else(|| format!("a_clip_{}", *clip_counter));
                let mut ac = NleAudioClip::new(clip_id, media_id, cursor, dur);
                ac.source_in = src_in;
                ac.enabled = child
                    .get("enabled")
                    .and_then(Value::as_bool)
                    .unwrap_or(true);
                if let Some(name) = child.get("name").and_then(Value::as_str)
                    && !name.is_empty()
                {
                    ac.label = name.to_owned();
                }
                if let Some(vm) = c_vm {
                    ac.gain_db = vm.get("gain_db").and_then(Value::as_f64).unwrap_or(0.0) as f32;
                    ac.pan = vm.get("pan").and_then(Value::as_f64).unwrap_or(0.0) as f32;
                    ac.fade_in = vm.get("fade_in").and_then(Value::as_f64).unwrap_or(0.0);
                    ac.fade_out = vm.get("fade_out").and_then(Value::as_f64).unwrap_or(0.0);
                    ac.is_voiceover = vm
                        .get("is_voiceover")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    ac.muted = vm.get("muted").and_then(Value::as_bool).unwrap_or(false);
                    ac.linked_video_clip_id = vm
                        .get("linked_video_clip_id")
                        .and_then(Value::as_str)
                        .map(ToOwned::to_owned);
                }
                if let Some(c_markers) = child.get("markers").and_then(Value::as_array) {
                    for m in c_markers {
                        if let Some(parsed) =
                            parse_otio_marker(m, cursor - src_in, marker_counter)
                        {
                            seq.markers.push(parsed);
                        }
                    }
                }
                at.clips.push(ac);
                cursor += dur;
            }
        }
    }
    seq.audio_tracks.push(at);
}

fn import_video_track(
    seq: &mut NleSequenceSpec,
    track: &Value,
    clip_counter: &mut usize,
    marker_counter: &mut usize,
) {
    let t_name = track.get("name").and_then(Value::as_str).unwrap_or("");
    let t_enabled = track
        .get("enabled")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let t_vm = track.get("metadata").and_then(|m| m.get("vmotion"));
    let default_id = format!("V{}", seq.video_tracks.len() + 1);
    let track_id = t_vm
        .and_then(|v| v.get("track_id"))
        .and_then(Value::as_str)
        .map(ToOwned::to_owned)
        .unwrap_or(default_id);
    let mut vt = VideoTrackSpec::new(
        track_id.clone(),
        if t_name.is_empty() { &track_id } else { t_name },
    );
    vt.enabled = t_enabled;
    vt.opacity = t_vm
        .and_then(|v| v.get("opacity"))
        .and_then(Value::as_f64)
        .unwrap_or(1.0) as f32;
    vt.locked = t_vm
        .and_then(|v| v.get("locked"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    vt.solo = t_vm
        .and_then(|v| v.get("solo"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if let Some(b_val) = t_vm.and_then(|v| v.get("blend"))
        && let Ok(blend) = serde_json::from_value::<BlendMode>(b_val.clone())
    {
        vt.blend = blend;
    }

    let mut cursor = 0.0f64;
    let mut pending_tr: Option<ClipTransition> = None;

    if let Some(children) = track.get("children").and_then(Value::as_array) {
        for child in children {
            let c_schema = child
                .get("OTIO_SCHEMA")
                .and_then(Value::as_str)
                .unwrap_or("");
            if c_schema.starts_with("Gap.") {
                cursor += parse_range_duration(child.get("source_range")).unwrap_or(0.0);
                pending_tr = None;
            } else if c_schema.starts_with("Transition.") {
                let in_off = parse_rational_time(child.get("in_offset")).unwrap_or(0.25);
                let out_off = parse_rational_time(child.get("out_offset")).unwrap_or(0.25);
                let tr_vm = child.get("metadata").and_then(|m| m.get("vmotion"));
                let kind_str = tr_vm
                    .and_then(|v| v.get("kind"))
                    .and_then(Value::as_str)
                    .or_else(|| child.get("name").and_then(Value::as_str))
                    .unwrap_or("CrossDissolve");
                pending_tr = Some(ClipTransition {
                    kind: str_to_transition_kind(kind_str),
                    duration_sec: (in_off + out_off).max(0.01),
                    intensity: tr_vm
                        .and_then(|v| v.get("intensity"))
                        .and_then(Value::as_f64)
                        .unwrap_or(1.0) as f32,
                    angle_rad: tr_vm
                        .and_then(|v| v.get("angle_rad"))
                        .and_then(Value::as_f64)
                        .unwrap_or(0.0) as f32,
                });
            } else if c_schema.starts_with("Clip.") {
                *clip_counter += 1;
                let (src_in, dur) = parse_source_range(child.get("source_range"));
                let c_vm = child.get("metadata").and_then(|m| m.get("vmotion"));
                let clip_id = c_vm
                    .and_then(|v| v.get("clip_id"))
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned)
                    .unwrap_or_else(|| format!("v_clip_{}", *clip_counter));
                let compound_id = c_vm
                    .and_then(|v| v.get("compound_id"))
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned);

                let mut vc = if let Some(cid) = compound_id {
                    NleVideoClip::from_compound(clip_id, cid, cursor, dur)
                } else {
                    let media_id = register_otio_media(
                        seq,
                        child.get("media_reference"),
                        MediaKind::Video,
                        *clip_counter,
                    );
                    NleVideoClip::new(clip_id, media_id, cursor, dur)
                };
                vc.source_in = src_in;
                vc.transition_in = pending_tr.take();
                vc.enabled = child
                    .get("enabled")
                    .and_then(Value::as_bool)
                    .unwrap_or(true);
                if let Some(name) = child.get("name").and_then(Value::as_str)
                    && !name.is_empty()
                {
                    vc.label = name.to_owned();
                }
                if let Some(vm) = c_vm {
                    vc.linked_audio_clip_id = vm
                        .get("linked_audio_clip_id")
                        .and_then(Value::as_str)
                        .map(ToOwned::to_owned);
                    if let Some(ramp_v) = vm.get("speed_ramp")
                        && let Ok(ramp) = serde_json::from_value::<Vec<SpeedKeyframe>>(ramp_v.clone())
                    {
                        vc.speed_ramp = ramp;
                    }
                    if let Some(b_v) = vm.get("blend")
                        && let Ok(b) = serde_json::from_value::<BlendMode>(b_v.clone())
                    {
                        vc.blend = b;
                    }
                    vc.lut_id = vm
                        .get("lut_id")
                        .and_then(Value::as_str)
                        .map(ToOwned::to_owned);
                    if let Some(ls) = vm.get("lut_strength").and_then(Value::as_f64) {
                        vc.lut_strength = ls as f32;
                    }
                }
                if vc.speed_ramp.is_empty()
                    && let Some(effects) = child.get("effects").and_then(Value::as_array)
                {
                    for eff in effects {
                        if eff
                            .get("OTIO_SCHEMA")
                            .and_then(Value::as_str)
                            .is_some_and(|s| s.starts_with("LinearTimeWarp."))
                            && let Some(scalar) = eff.get("time_scalar").and_then(Value::as_f64)
                        {
                            vc.speed_ramp = vec![SpeedKeyframe::linear(0.0, scalar.max(0.0))];
                        }
                    }
                }
                if let Some(c_markers) = child.get("markers").and_then(Value::as_array) {
                    for m in c_markers {
                        if let Some(parsed) =
                            parse_otio_marker(m, cursor - src_in, marker_counter)
                        {
                            seq.markers.push(parsed);
                        }
                    }
                }
                vt.clips.push(vc);
                cursor += dur;
            }
        }
    }
    seq.video_tracks.push(vt);
}

fn parse_rational_time(val: Option<&Value>) -> Option<f64> {
    let obj = val?;
    let value = obj.get("value").and_then(Value::as_f64)?;
    let rate = obj.get("rate").and_then(Value::as_f64)?;
    if !value.is_finite() || !rate.is_finite() || rate <= 0.0 {
        return None;
    }
    Some(value / rate)
}

fn parse_range_duration(val: Option<&Value>) -> Option<f64> {
    let obj = val?;
    parse_rational_time(obj.get("duration")).map(|d| d.max(0.0))
}

fn parse_source_range(val: Option<&Value>) -> (f64, f64) {
    let Some(obj) = val else {
        return (0.0, 0.0);
    };
    let start = parse_rational_time(obj.get("start_time"))
        .unwrap_or(0.0)
        .max(0.0);
    let dur = parse_rational_time(obj.get("duration"))
        .unwrap_or(0.0)
        .max(0.0);
    (start, dur)
}

fn parse_otio_marker(
    val: &Value,
    time_offset: f64,
    counter: &mut usize,
) -> Option<TimelineMarker> {
    let (raw_start, dur) = parse_source_range(val.get("marked_range"));
    let vm = val.get("metadata").and_then(|m| m.get("vmotion"));
    *counter += 1;
    let id = vm
        .and_then(|v| v.get("id"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| format!("m_{}", *counter));
    let color = vm
        .and_then(|v| v.get("color_hex"))
        .and_then(Value::as_str)
        .or_else(|| val.get("color").and_then(Value::as_str))
        .unwrap_or("#22d3ee")
        .to_owned();
    let name = val
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("Marker")
        .to_owned();
    let comment = val
        .get("comment")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    Some(TimelineMarker {
        id,
        time_sec: (raw_start + time_offset).max(0.0),
        duration_sec: dur,
        name,
        color,
        comment,
    })
}

fn register_otio_media(
    seq: &mut NleSequenceSpec,
    media_ref: Option<&Value>,
    default_kind: MediaKind,
    counter: usize,
) -> String {
    let Some(mref) = media_ref else {
        return format!("media_{counter}");
    };
    let vm = mref.get("metadata").and_then(|m| m.get("vmotion"));
    let path = mref
        .get("target_url")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let media_id = vm
        .and_then(|v| v.get("media_id"))
        .and_then(Value::as_str)
        .or_else(|| mref.get("name").and_then(Value::as_str))
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| {
            if !path.is_empty() {
                path.clone()
            } else {
                format!("media_{counter}")
            }
        });
    let avail_dur = parse_range_duration(mref.get("available_range"));
    let kind = vm
        .and_then(|v| v.get("kind"))
        .and_then(|k| serde_json::from_value::<MediaKind>(k.clone()).ok())
        .unwrap_or(default_kind);
    let proxy_path = vm
        .and_then(|v| v.get("proxy_path"))
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);
    let has_audio = vm
        .and_then(|v| v.get("has_audio"))
        .and_then(Value::as_bool)
        .unwrap_or(kind != MediaKind::Image && kind != MediaKind::Lut);

    seq.media_pool.entry(media_id.clone()).or_insert_with(|| {
        let mut item = match kind {
            MediaKind::Audio => MediaPoolItem::audio(media_id.clone(), path.clone(), avail_dur),
            MediaKind::Image => MediaPoolItem::image(media_id.clone(), path.clone()),
            MediaKind::Lut => MediaPoolItem::lut(media_id.clone(), path.clone()),
            MediaKind::Video => MediaPoolItem::video(media_id.clone(), path.clone(), avail_dur),
        };
        item.proxy_path = proxy_path;
        item.has_audio = has_audio;
        item
    });
    media_id
}

fn infer_rational_fps(rate: f64) -> (u32, u32) {
    if (rate - 23.976).abs() < 0.01 {
        (24000, 1001)
    } else if (rate - 29.97).abs() < 0.01 {
        (30000, 1001)
    } else if (rate - 59.94).abs() < 0.02 {
        (60000, 1001)
    } else {
        (rate.round().max(1.0) as u32, 1)
    }
}
