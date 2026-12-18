//! OpenTimelineIO (`.otio` JSON) exporter conforming to `Timeline.1`, `Stack.1`, `Track.1`,
//! `Clip.2`, `Gap.1`, `Transition.1`, `Marker.2`, `RationalTime.1`, and `TimeRange.1`.

use crate::error::NleError;
use crate::interchange::fcpxml_time::transition_kind_to_str;
use crate::model::NleSequenceSpec;
use serde_json::{Value, json};

fn rational_time(seconds: f64, rate: f64) -> Value {
    json!({
        "OTIO_SCHEMA": "RationalTime.1",
        "rate": rate,
        "value": seconds * rate
    })
}

fn time_range(start_sec: f64, duration_sec: f64, rate: f64) -> Value {
    json!({
        "OTIO_SCHEMA": "TimeRange.1",
        "start_time": rational_time(start_sec, rate),
        "duration": rational_time(duration_sec, rate)
    })
}

fn otio_marker_color(color: &str) -> &'static str {
    let lower = color.to_ascii_lowercase();
    if lower.contains("red") || lower.starts_with("#f") || lower.starts_with("#e") {
        "RED"
    } else if lower.contains("green") || lower.starts_with("#0f") || lower.starts_with("#22c") {
        "GREEN"
    } else if lower.contains("blue") || lower.starts_with("#3b") || lower.starts_with("#00") {
        "BLUE"
    } else if lower.contains("yellow") || lower.contains("amber") {
        "YELLOW"
    } else if lower.contains("purple") || lower.contains("magenta") {
        "PURPLE"
    } else {
        "CYAN"
    }
}

/// Export an `NleSequenceSpec` into valid OpenTimelineIO (`.otio`) pretty JSON.
pub fn export_otio(seq: &NleSequenceSpec) -> Result<String, NleError> {
    let rate = seq.fps_f64().max(1.0);
    let mut track_children: Vec<Value> = Vec::new();

    for vt in &seq.video_tracks {
        let mut sorted = vt.clips.clone();
        sorted.sort_by(|a, b| a.timeline_start.total_cmp(&b.timeline_start));
        let mut items: Vec<Value> = Vec::new();
        let mut cursor = 0.0f64;

        for clip in &sorted {
            if clip.timeline_start > cursor + 1e-6 {
                items.push(json!({
                    "OTIO_SCHEMA": "Gap.1",
                    "name": "",
                    "source_range": time_range(0.0, clip.timeline_start - cursor, rate),
                    "effects": [],
                    "markers": [],
                    "metadata": {}
                }));
            }
            if let Some(tr) = clip.transition_in {
                let half = (tr.duration_sec * 0.5).max(0.005);
                let kind_name = transition_kind_to_str(tr.kind);
                items.push(json!({
                    "OTIO_SCHEMA": "Transition.1",
                    "name": kind_name,
                    "transition_type": "SMPTE_Dissolve",
                    "in_offset": rational_time(half, rate),
                    "out_offset": rational_time(half, rate),
                    "metadata": {
                        "vmotion": {
                            "kind": kind_name,
                            "intensity": tr.intensity,
                            "angle_rad": tr.angle_rad
                        }
                    }
                }));
            }

            let media_ref = build_media_reference(seq, clip.media_id.as_deref(), rate);
            let mut effects = Vec::new();
            if clip.speed_ramp.len() == 1 && (clip.speed_ramp[0].speed - 1.0).abs() > 1e-4 {
                effects.push(json!({
                    "OTIO_SCHEMA": "LinearTimeWarp.1",
                    "name": "Speed",
                    "effect_name": "LinearTimeWarp",
                    "time_scalar": clip.speed_ramp[0].speed,
                    "metadata": {}
                }));
            }

            items.push(json!({
                "OTIO_SCHEMA": "Clip.2",
                "name": if clip.label.is_empty() { &clip.id } else { &clip.label },
                "source_range": time_range(clip.source_in, clip.duration, rate),
                "media_reference": media_ref,
                "enabled": clip.enabled,
                "effects": effects,
                "markers": [],
                "metadata": {
                    "vmotion": {
                        "clip_id": clip.id,
                        "media_id": clip.media_id,
                        "compound_id": clip.compound_id,
                        "linked_audio_clip_id": clip.linked_audio_clip_id,
                        "speed_ramp": clip.speed_ramp,
                        "blend": clip.blend,
                        "lut_id": clip.lut_id,
                        "lut_strength": clip.lut_strength
                    }
                }
            }));
            cursor = clip.timeline_end().max(cursor);
        }

        track_children.push(json!({
            "OTIO_SCHEMA": "Track.1",
            "name": if vt.name.is_empty() { &vt.id } else { &vt.name },
            "kind": "Video",
            "enabled": vt.enabled,
            "children": items,
            "effects": [],
            "markers": [],
            "metadata": {
                "vmotion": {
                    "track_id": vt.id,
                    "opacity": vt.opacity,
                    "blend": vt.blend,
                    "locked": vt.locked,
                    "solo": vt.solo
                }
            }
        }));
    }

    for at in &seq.audio_tracks {
        let mut sorted = at.clips.clone();
        sorted.sort_by(|a, b| a.timeline_start.total_cmp(&b.timeline_start));
        let mut items: Vec<Value> = Vec::new();
        let mut cursor = 0.0f64;

        for clip in &sorted {
            if clip.timeline_start > cursor + 1e-6 {
                items.push(json!({
                    "OTIO_SCHEMA": "Gap.1",
                    "name": "",
                    "source_range": time_range(0.0, clip.timeline_start - cursor, rate),
                    "effects": [],
                    "markers": [],
                    "metadata": {}
                }));
            }
            let media_ref = build_media_reference(seq, Some(clip.media_id.as_str()), rate);
            items.push(json!({
                "OTIO_SCHEMA": "Clip.2",
                "name": if clip.label.is_empty() { &clip.id } else { &clip.label },
                "source_range": time_range(clip.source_in, clip.duration, rate),
                "media_reference": media_ref,
                "enabled": clip.enabled,
                "effects": [],
                "markers": [],
                "metadata": {
                    "vmotion": {
                        "clip_id": clip.id,
                        "media_id": clip.media_id,
                        "gain_db": clip.gain_db,
                        "pan": clip.pan,
                        "fade_in": clip.fade_in,
                        "fade_out": clip.fade_out,
                        "is_voiceover": clip.is_voiceover,
                        "muted": clip.muted,
                        "linked_video_clip_id": clip.linked_video_clip_id
                    }
                }
            }));
            cursor = clip.timeline_end().max(cursor);
        }

        track_children.push(json!({
            "OTIO_SCHEMA": "Track.1",
            "name": if at.name.is_empty() { &at.id } else { &at.name },
            "kind": "Audio",
            "enabled": !at.mute,
            "children": items,
            "effects": [],
            "markers": [],
            "metadata": {
                "vmotion": {
                    "track_id": at.id,
                    "gain_db": at.gain_db,
                    "pan": at.pan,
                    "bus": at.bus,
                    "mute": at.mute,
                    "solo": at.solo,
                    "locked": at.locked
                }
            }
        }));
    }

    let markers: Vec<Value> = seq
        .markers
        .iter()
        .map(|m| {
            json!({
                "OTIO_SCHEMA": "Marker.2",
                "name": m.name,
                "color": otio_marker_color(&m.color),
                "comment": m.comment,
                "marked_range": time_range(m.time_sec, m.duration_sec, rate),
                "metadata": {
                    "vmotion": {
                        "id": m.id,
                        "color_hex": m.color
                    }
                }
            })
        })
        .collect();

    let timeline = json!({
        "OTIO_SCHEMA": "Timeline.1",
        "name": if seq.title.is_empty() { "Untitled Sequence" } else { &seq.title },
        "global_start_time": rational_time(0.0, rate),
        "metadata": {
            "vmotion": {
                "width": seq.width,
                "height": seq.height,
                "fps_num": seq.fps_num,
                "fps_den": seq.fps_den,
                "bpm": seq.bpm,
                "target_lufs": seq.target_lufs,
                "voiceover_duck_db": seq.voiceover_duck_db,
                "use_proxies": seq.use_proxies
            }
        },
        "tracks": {
            "OTIO_SCHEMA": "Stack.1",
            "name": "tracks",
            "children": track_children,
            "effects": [],
            "markers": markers,
            "metadata": {}
        }
    });

    Ok(serde_json::to_string_pretty(&timeline)?)
}

fn build_media_reference(seq: &NleSequenceSpec, media_id: Option<&str>, rate: f64) -> Value {
    let Some(mid) = media_id else {
        return json!({
            "OTIO_SCHEMA": "MissingReference.1",
            "name": "",
            "metadata": {}
        });
    };
    if let Some(item) = seq.media_pool.get(mid) {
        let avail = item
            .duration_sec
            .map(|d| time_range(0.0, d, rate))
            .unwrap_or(Value::Null);
        json!({
            "OTIO_SCHEMA": "ExternalReference.1",
            "name": mid,
            "target_url": item.path,
            "available_range": avail,
            "metadata": {
                "vmotion": {
                    "media_id": item.id,
                    "kind": item.kind,
                    "proxy_path": item.proxy_path,
                    "has_audio": item.has_audio
                }
            }
        })
    } else {
        json!({
            "OTIO_SCHEMA": "ExternalReference.1",
            "name": mid,
            "target_url": mid,
            "metadata": { "vmotion": { "media_id": mid } }
        })
    }
}
