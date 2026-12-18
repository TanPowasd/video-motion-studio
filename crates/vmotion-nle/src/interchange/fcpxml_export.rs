//! Final Cut Pro XML (FCPXML v1.10) exporter using `quick-xml`.

use crate::error::NleError;
use crate::interchange::fcpxml_time::{
    format_fcpxml_time, format_rational_raw, path_to_file_uri, transition_kind_to_str,
};
use crate::model::{
    ClipTransition, MediaKind, MediaPoolItem, NleAudioClip, NleSequenceSpec, NleVideoClip,
    TimelineMarker,
};
use quick_xml::Writer;
use quick_xml::events::{BytesDecl, BytesEnd, BytesStart, Event};
use std::collections::{BTreeMap, HashMap};
use std::io::Cursor;

#[derive(Debug, Clone)]
enum SpineEntry {
    Gap { timeline_start: f64, duration: f64 },
    Clip { clip: Box<NleVideoClip> },
}

impl SpineEntry {
    fn timeline_start(&self) -> f64 {
        match self {
            Self::Gap { timeline_start, .. } => *timeline_start,
            Self::Clip { clip } => clip.timeline_start,
        }
    }

    fn timeline_end(&self) -> f64 {
        match self {
            Self::Gap {
                timeline_start,
                duration,
            } => timeline_start + duration,
            Self::Clip { clip } => clip.timeline_end(),
        }
    }
}

#[derive(Debug, Clone)]
enum ConnectedItem {
    Video {
        lane: i32,
        track_id: String,
        clip: Box<NleVideoClip>,
    },
    Audio {
        lane: i32,
        track_id: String,
        clip: NleAudioClip,
    },
    Marker(TimelineMarker),
}

/// Export an `NleSequenceSpec` into standards-compliant FCPXML v1.10 XML.
pub fn export_fcpxml(seq: &NleSequenceSpec) -> Result<String, NleError> {
    let mut writer = Writer::new_with_indent(Cursor::new(Vec::new()), b' ', 2);
    writer
        .write_event(Event::Decl(BytesDecl::new("1.0", Some("UTF-8"), None)))
        .map_err(|e| NleError::Xml(e.to_string()))?;

    let mut root = BytesStart::new("fcpxml");
    root.push_attribute(("version", "1.10"));
    writer
        .write_event(Event::Start(root))
        .map_err(|e| NleError::Xml(e.to_string()))?;

    let mut media_map: BTreeMap<String, MediaPoolItem> = BTreeMap::new();
    for (id, item) in &seq.media_pool {
        media_map.insert(id.clone(), item.clone());
    }
    for vt in &seq.video_tracks {
        for c in &vt.clips {
            if let Some(mid) = &c.media_id {
                media_map
                    .entry(mid.clone())
                    .or_insert_with(|| MediaPoolItem::video(mid.clone(), mid.clone(), Some(c.source_in + c.duration)));
            }
        }
    }
    for at in &seq.audio_tracks {
        for c in &at.clips {
            media_map
                .entry(c.media_id.clone())
                .or_insert_with(|| MediaPoolItem::audio(c.media_id.clone(), c.media_id.clone(), Some(c.source_in + c.duration)));
        }
    }

    let fps_num = seq.fps_num.max(1);
    let fps_den = seq.fps_den.max(1);
    let frame_dur_str = format_rational_raw(i64::from(fps_den), i64::from(fps_num));

    writer
        .write_event(Event::Start(BytesStart::new("resources")))
        .map_err(|e| NleError::Xml(e.to_string()))?;

    let mut fmt_el = BytesStart::new("format");
    let fmt_name = format!(
        "FFVideoFormat{}p{}",
        seq.height,
        (seq.fps_f64().round() as u32).max(1)
    );
    let w_str = seq.width.to_string();
    let h_str = seq.height.to_string();
    fmt_el.push_attribute(("id", "r1"));
    fmt_el.push_attribute(("name", fmt_name.as_str()));
    fmt_el.push_attribute(("frameDuration", frame_dur_str.as_str()));
    fmt_el.push_attribute(("width", w_str.as_str()));
    fmt_el.push_attribute(("height", h_str.as_str()));
    writer
        .write_event(Event::Empty(fmt_el))
        .map_err(|e| NleError::Xml(e.to_string()))?;

    let mut media_refs: HashMap<String, String> = HashMap::new();
    for (idx, (mid, item)) in media_map.iter().enumerate() {
        let rid = format!("r{}", idx + 2);
        media_refs.insert(mid.clone(), rid.clone());
        let src_uri = path_to_file_uri(&item.path);
        let dur_sec = item.duration_sec.unwrap_or_else(|| seq.duration_sec().max(1.0));
        let dur_str = format_fcpxml_time(dur_sec, fps_num, fps_den);
        let has_video = if matches!(item.kind, MediaKind::Video | MediaKind::Image) {
            "1"
        } else {
            "0"
        };
        let has_audio = if item.has_audio || item.kind == MediaKind::Audio {
            "1"
        } else {
            "0"
        };

        let mut asset = BytesStart::new("asset");
        asset.push_attribute(("id", rid.as_str()));
        asset.push_attribute(("name", mid.as_str()));
        asset.push_attribute(("src", src_uri.as_str()));
        asset.push_attribute(("start", "0s"));
        asset.push_attribute(("duration", dur_str.as_str()));
        asset.push_attribute(("hasVideo", has_video));
        asset.push_attribute(("hasAudio", has_audio));
        if has_video == "1" {
            asset.push_attribute(("format", "r1"));
        }
        writer
            .write_event(Event::Empty(asset))
            .map_err(|e| NleError::Xml(e.to_string()))?;
    }

    writer
        .write_event(Event::End(BytesEnd::new("resources")))
        .map_err(|e| NleError::Xml(e.to_string()))?;

    writer
        .write_event(Event::Start(BytesStart::new("library")))
        .map_err(|e| NleError::Xml(e.to_string()))?;

    let mut ev_el = BytesStart::new("event");
    ev_el.push_attribute(("name", "Vmotion"));
    writer
        .write_event(Event::Start(ev_el))
        .map_err(|e| NleError::Xml(e.to_string()))?;

    let mut proj_el = BytesStart::new("project");
    let title = if seq.title.is_empty() {
        "Untitled Sequence"
    } else {
        seq.title.as_str()
    };
    proj_el.push_attribute(("name", title));
    writer
        .write_event(Event::Start(proj_el))
        .map_err(|e| NleError::Xml(e.to_string()))?;

    let max_marker_end = seq
        .markers
        .iter()
        .map(|m| m.time_sec + m.duration_sec)
        .fold(0.0f64, f64::max);
    let total_dur = seq
        .duration_sec()
        .max(max_marker_end)
        .max(1.0 / seq.fps_f64().max(1.0));
    let total_dur_str = format_fcpxml_time(total_dur, fps_num, fps_den);

    let mut seq_el = BytesStart::new("sequence");
    seq_el.push_attribute(("format", "r1"));
    seq_el.push_attribute(("duration", total_dur_str.as_str()));
    seq_el.push_attribute(("tcStart", "0s"));
    seq_el.push_attribute(("tcFormat", "NDF"));
    writer
        .write_event(Event::Start(seq_el))
        .map_err(|e| NleError::Xml(e.to_string()))?;

    writer
        .write_event(Event::Start(BytesStart::new("spine")))
        .map_err(|e| NleError::Xml(e.to_string()))?;

    let spine_entries = build_spine_entries(seq, total_dur);
    let mut attached: Vec<Vec<ConnectedItem>> = vec![Vec::new(); spine_entries.len()];

    for (v_idx, vt) in seq.video_tracks.iter().enumerate().skip(1) {
        let lane = v_idx as i32;
        let mut sorted = vt.clips.clone();
        sorted.sort_by(|a, b| a.timeline_start.total_cmp(&b.timeline_start));
        for clip in sorted {
            let host = find_spine_host(&spine_entries, clip.timeline_start);
            attached[host].push(ConnectedItem::Video {
                lane,
                track_id: vt.id.clone(),
                clip: Box::new(clip),
            });
        }
    }

    for (a_idx, at) in seq.audio_tracks.iter().enumerate() {
        let lane = -((a_idx as i32) + 1);
        let mut sorted = at.clips.clone();
        sorted.sort_by(|a, b| a.timeline_start.total_cmp(&b.timeline_start));
        for clip in sorted {
            let host = find_spine_host(&spine_entries, clip.timeline_start);
            attached[host].push(ConnectedItem::Audio {
                lane,
                track_id: at.id.clone(),
                clip,
            });
        }
    }

    for marker in &seq.markers {
        let host = find_spine_host(&spine_entries, marker.time_sec);
        attached[host].push(ConnectedItem::Marker(marker.clone()));
    }

    let v1_track_id = seq
        .video_tracks
        .first()
        .map(|t| t.id.as_str())
        .unwrap_or("V1");

    for (idx, entry) in spine_entries.iter().enumerate() {
        let children = &attached[idx];
        match entry {
            SpineEntry::Gap {
                timeline_start,
                duration,
            } => {
                let off_s = format_fcpxml_time(*timeline_start, fps_num, fps_den);
                let dur_s = format_fcpxml_time(*duration, fps_num, fps_den);
                let mut el = BytesStart::new("gap");
                el.push_attribute(("name", "Gap"));
                el.push_attribute(("offset", off_s.as_str()));
                el.push_attribute(("duration", dur_s.as_str()));
                el.push_attribute(("start", "0s"));
                if children.is_empty() {
                    writer
                        .write_event(Event::Empty(el))
                        .map_err(|e| NleError::Xml(e.to_string()))?;
                } else {
                    writer
                        .write_event(Event::Start(el))
                        .map_err(|e| NleError::Xml(e.to_string()))?;
                    write_connected_items(
                        &mut writer,
                        children,
                        *timeline_start,
                        0.0,
                        fps_num,
                        fps_den,
                        &media_refs,
                    )?;
                    writer
                        .write_event(Event::End(BytesEnd::new("gap")))
                        .map_err(|e| NleError::Xml(e.to_string()))?;
                }
            }
            SpineEntry::Clip { clip } => {
                if let Some(tr) = clip.transition_in {
                    write_transition_el(&mut writer, tr, clip.timeline_start, fps_num, fps_den)?;
                }
                let rid = clip
                    .media_id
                    .as_deref()
                    .and_then(|m| media_refs.get(m))
                    .map(String::as_str)
                    .unwrap_or("r1");
                let off_s = format_fcpxml_time(clip.timeline_start, fps_num, fps_den);
                let start_s = format_fcpxml_time(clip.source_in, fps_num, fps_den);
                let dur_s = format_fcpxml_time(clip.duration, fps_num, fps_den);
                let clip_name = if clip.label.is_empty() {
                    clip.id.as_str()
                } else {
                    clip.label.as_str()
                };

                let mut el = BytesStart::new("asset-clip");
                el.push_attribute(("ref", rid));
                el.push_attribute(("name", clip_name));
                el.push_attribute(("offset", off_s.as_str()));
                el.push_attribute(("duration", dur_s.as_str()));
                el.push_attribute(("start", start_s.as_str()));
                el.push_attribute(("format", "r1"));
                writer
                    .write_event(Event::Start(el))
                    .map_err(|e| NleError::Xml(e.to_string()))?;

                write_clip_metadata(
                    &mut writer,
                    &[
                        ("vmotion.trackId", v1_track_id),
                        ("vmotion.clipId", clip.id.as_str()),
                        (
                            "vmotion.linkedAudioId",
                            clip.linked_audio_clip_id.as_deref().unwrap_or(""),
                        ),
                    ],
                )?;

                write_connected_items(
                    &mut writer,
                    children,
                    clip.timeline_start,
                    clip.source_in,
                    fps_num,
                    fps_den,
                    &media_refs,
                )?;

                writer
                    .write_event(Event::End(BytesEnd::new("asset-clip")))
                    .map_err(|e| NleError::Xml(e.to_string()))?;
            }
        }
    }

    for tag in ["spine", "sequence", "project", "event", "library", "fcpxml"] {
        writer
            .write_event(Event::End(BytesEnd::new(tag)))
            .map_err(|e| NleError::Xml(e.to_string()))?;
    }

    let bytes = writer.into_inner().into_inner();
    String::from_utf8(bytes).map_err(|e| NleError::Xml(e.to_string()))
}

fn build_spine_entries(seq: &NleSequenceSpec, total_dur: f64) -> Vec<SpineEntry> {
    let mut entries = Vec::new();
    let mut cursor = 0.0f64;

    if let Some(v1) = seq.video_tracks.first() {
        let mut clips = v1.clips.clone();
        clips.sort_by(|a, b| a.timeline_start.total_cmp(&b.timeline_start));
        for clip in clips {
            if clip.timeline_start > cursor + 1e-6 {
                entries.push(SpineEntry::Gap {
                    timeline_start: cursor,
                    duration: clip.timeline_start - cursor,
                });
            }
            cursor = clip.timeline_end().max(cursor);
            entries.push(SpineEntry::Clip {
                clip: Box::new(clip),
            });
        }
    }

    if total_dur > cursor + 1e-6 || entries.is_empty() {
        entries.push(SpineEntry::Gap {
            timeline_start: cursor,
            duration: (total_dur - cursor).max(1e-3),
        });
    }
    entries
}

fn find_spine_host(entries: &[SpineEntry], time_sec: f64) -> usize {
    for (idx, e) in entries.iter().enumerate() {
        if time_sec >= e.timeline_start() - 1e-6 && time_sec < e.timeline_end() - 1e-6 {
            return idx;
        }
    }
    entries.len().saturating_sub(1)
}

fn write_transition_el(
    writer: &mut Writer<Cursor<Vec<u8>>>,
    tr: ClipTransition,
    cut_time_sec: f64,
    fps_num: u32,
    fps_den: u32,
) -> Result<(), NleError> {
    let off = (cut_time_sec - tr.duration_sec * 0.5).max(0.0);
    let off_s = format_fcpxml_time(off, fps_num, fps_den);
    let dur_s = format_fcpxml_time(tr.duration_sec, fps_num, fps_den);
    let kind_name = transition_kind_to_str(tr.kind);
    let mut el = BytesStart::new("transition");
    el.push_attribute(("name", kind_name));
    el.push_attribute(("offset", off_s.as_str()));
    el.push_attribute(("duration", dur_s.as_str()));
    writer
        .write_event(Event::Start(el))
        .map_err(|e| NleError::Xml(e.to_string()))?;
    let int_s = format!("{:.4}", tr.intensity);
    let ang_s = format!("{:.4}", tr.angle_rad);
    write_clip_metadata(
        writer,
        &[
            ("vmotion.transitionKind", kind_name),
            ("vmotion.transitionIntensity", int_s.as_str()),
            ("vmotion.transitionAngle", ang_s.as_str()),
        ],
    )?;
    writer
        .write_event(Event::End(BytesEnd::new("transition")))
        .map_err(|e| NleError::Xml(e.to_string()))?;
    Ok(())
}

fn write_connected_items(
    writer: &mut Writer<Cursor<Vec<u8>>>,
    items: &[ConnectedItem],
    parent_timeline_start: f64,
    parent_source_in: f64,
    fps_num: u32,
    fps_den: u32,
    media_refs: &HashMap<String, String>,
) -> Result<(), NleError> {
    for item in items {
        match item {
            ConnectedItem::Video {
                lane,
                track_id,
                clip,
            } => {
                let rid = clip
                    .media_id
                    .as_deref()
                    .and_then(|m| media_refs.get(m))
                    .map(String::as_str)
                    .unwrap_or("r1");
                let local_off = parent_source_in + (clip.timeline_start - parent_timeline_start);
                let lane_s = lane.to_string();
                let off_s = format_fcpxml_time(local_off, fps_num, fps_den);
                let start_s = format_fcpxml_time(clip.source_in, fps_num, fps_den);
                let dur_s = format_fcpxml_time(clip.duration, fps_num, fps_den);
                let name = if clip.label.is_empty() {
                    clip.id.as_str()
                } else {
                    clip.label.as_str()
                };

                let mut el = BytesStart::new("asset-clip");
                el.push_attribute(("ref", rid));
                el.push_attribute(("lane", lane_s.as_str()));
                el.push_attribute(("name", name));
                el.push_attribute(("offset", off_s.as_str()));
                el.push_attribute(("duration", dur_s.as_str()));
                el.push_attribute(("start", start_s.as_str()));
                el.push_attribute(("format", "r1"));
                writer
                    .write_event(Event::Start(el))
                    .map_err(|e| NleError::Xml(e.to_string()))?;
                write_clip_metadata(
                    writer,
                    &[
                        ("vmotion.trackId", track_id.as_str()),
                        ("vmotion.clipId", clip.id.as_str()),
                        (
                            "vmotion.linkedAudioId",
                            clip.linked_audio_clip_id.as_deref().unwrap_or(""),
                        ),
                    ],
                )?;
                writer
                    .write_event(Event::End(BytesEnd::new("asset-clip")))
                    .map_err(|e| NleError::Xml(e.to_string()))?;
            }
            ConnectedItem::Audio {
                lane,
                track_id,
                clip,
            } => {
                let rid = media_refs
                    .get(&clip.media_id)
                    .map(String::as_str)
                    .unwrap_or("r1");
                let local_off = parent_source_in + (clip.timeline_start - parent_timeline_start);
                let lane_s = lane.to_string();
                let off_s = format_fcpxml_time(local_off, fps_num, fps_den);
                let start_s = format_fcpxml_time(clip.source_in, fps_num, fps_den);
                let dur_s = format_fcpxml_time(clip.duration, fps_num, fps_den);
                let role = if clip.is_voiceover {
                    "dialogue"
                } else {
                    "music"
                };
                let name = if clip.label.is_empty() {
                    clip.id.as_str()
                } else {
                    clip.label.as_str()
                };

                let mut el = BytesStart::new("asset-clip");
                el.push_attribute(("ref", rid));
                el.push_attribute(("lane", lane_s.as_str()));
                el.push_attribute(("name", name));
                el.push_attribute(("offset", off_s.as_str()));
                el.push_attribute(("duration", dur_s.as_str()));
                el.push_attribute(("start", start_s.as_str()));
                el.push_attribute(("audioRole", role));
                writer
                    .write_event(Event::Start(el))
                    .map_err(|e| NleError::Xml(e.to_string()))?;

                if clip.gain_db.abs() > 1e-4 {
                    let mut vol = BytesStart::new("adjust-volume");
                    let amt = format!("{:.2}dB", clip.gain_db);
                    vol.push_attribute(("amount", amt.as_str()));
                    writer
                        .write_event(Event::Empty(vol))
                        .map_err(|e| NleError::Xml(e.to_string()))?;
                }

                let pan_s = format!("{:.4}", clip.pan);
                let fi_s = format!("{:.6}", clip.fade_in);
                let fo_s = format!("{:.6}", clip.fade_out);
                let vo_s = if clip.is_voiceover { "1" } else { "0" };
                write_clip_metadata(
                    writer,
                    &[
                        ("vmotion.trackId", track_id.as_str()),
                        ("vmotion.clipId", clip.id.as_str()),
                        (
                            "vmotion.linkedVideoId",
                            clip.linked_video_clip_id.as_deref().unwrap_or(""),
                        ),
                        ("vmotion.pan", pan_s.as_str()),
                        ("vmotion.fadeIn", fi_s.as_str()),
                        ("vmotion.fadeOut", fo_s.as_str()),
                        ("vmotion.isVoiceover", vo_s),
                    ],
                )?;

                writer
                    .write_event(Event::End(BytesEnd::new("asset-clip")))
                    .map_err(|e| NleError::Xml(e.to_string()))?;
            }
            ConnectedItem::Marker(m) => {
                let local_start = parent_source_in + (m.time_sec - parent_timeline_start);
                let start_s = format_fcpxml_time(local_start, fps_num, fps_den);
                let dur_s = format_fcpxml_time(m.duration_sec, fps_num, fps_den);
                let mut el = BytesStart::new("marker");
                el.push_attribute(("start", start_s.as_str()));
                el.push_attribute(("duration", dur_s.as_str()));
                el.push_attribute(("value", m.name.as_str()));
                if !m.comment.is_empty() {
                    el.push_attribute(("note", m.comment.as_str()));
                }
                writer
                    .write_event(Event::Empty(el))
                    .map_err(|e| NleError::Xml(e.to_string()))?;
            }
        }
    }
    Ok(())
}

fn write_clip_metadata(
    writer: &mut Writer<Cursor<Vec<u8>>>,
    pairs: &[(&str, &str)],
) -> Result<(), NleError> {
    let non_empty: Vec<(&str, &str)> = pairs
        .iter()
        .copied()
        .filter(|(_, v)| !v.is_empty())
        .collect();
    if non_empty.is_empty() {
        return Ok(());
    }
    writer
        .write_event(Event::Start(BytesStart::new("metadata")))
        .map_err(|e| NleError::Xml(e.to_string()))?;
    for (k, v) in non_empty {
        let mut md = BytesStart::new("md");
        md.push_attribute(("key", k));
        md.push_attribute(("value", v));
        writer
            .write_event(Event::Empty(md))
            .map_err(|e| NleError::Xml(e.to_string()))?;
    }
    writer
        .write_event(Event::End(BytesEnd::new("metadata")))
        .map_err(|e| NleError::Xml(e.to_string()))?;
    Ok(())
}
