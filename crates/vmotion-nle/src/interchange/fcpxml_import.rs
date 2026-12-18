//! Final Cut Pro XML (FCPXML v1.9 / v1.10) importer using `quick-xml`.

use crate::error::NleError;
use crate::interchange::fcpxml_time::{
    file_uri_to_path, parse_fcpxml_frame_duration, parse_fcpxml_time, str_to_transition_kind,
};
use crate::model::{
    AudioTrackSpec, ClipTransition, MediaKind, MediaPoolItem, NleAudioClip, NleSequenceSpec,
    NleVideoClip, TimelineMarker, VideoTrackSpec,
};
use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};
use std::collections::{BTreeMap, HashMap};

#[derive(Debug, Clone)]
struct ParsedAsset {
    media_id: String,
    path: String,
    duration_sec: Option<f64>,
    has_video: bool,
    has_audio: bool,
}

#[derive(Debug, Clone)]
struct ActiveElement {
    tag: String,
    lane: Option<i32>,
    timeline_start: f64,
    source_in: f64,
    duration: f64,
    ref_id: String,
    name: String,
    audio_role: String,
    gain_db: f32,
    meta: HashMap<String, String>,
    pending_transition: Option<ClipTransition>,
}

/// Import an FCPXML (v1.9 / v1.10) XML document into an `NleSequenceSpec`.
pub fn import_fcpxml(xml: &str) -> Result<NleSequenceSpec, NleError> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);

    let mut seq = NleSequenceSpec::default();
    let mut assets: HashMap<String, ParsedAsset> = HashMap::new();
    let mut video_lanes: BTreeMap<i32, VideoTrackSpec> = BTreeMap::new();
    let mut audio_lanes: BTreeMap<i32, AudioTrackSpec> = BTreeMap::new();

    let mut in_spine = false;
    let mut spine_stack: Vec<ActiveElement> = Vec::new();
    let mut pending_spine_transition: Option<ClipTransition> = None;
    let mut active_transition_meta: Option<(f64, String, HashMap<String, String>)> = None;
    let mut saw_fcpxml = false;
    let mut clip_counter = 0usize;
    let mut marker_counter = 0usize;

    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                let tag = qname_to_string(e.name().as_ref());
                let attrs = collect_attrs(&e)?;
                handle_open_element(
                    &tag,
                    &attrs,
                    false,
                    &mut saw_fcpxml,
                    &mut seq,
                    &mut assets,
                    &mut in_spine,
                    &mut spine_stack,
                    &mut pending_spine_transition,
                    &mut active_transition_meta,
                    &mut video_lanes,
                    &mut audio_lanes,
                    &mut clip_counter,
                    &mut marker_counter,
                )?;
            }
            Ok(Event::Empty(e)) => {
                let tag = qname_to_string(e.name().as_ref());
                let attrs = collect_attrs(&e)?;
                handle_open_element(
                    &tag,
                    &attrs,
                    true,
                    &mut saw_fcpxml,
                    &mut seq,
                    &mut assets,
                    &mut in_spine,
                    &mut spine_stack,
                    &mut pending_spine_transition,
                    &mut active_transition_meta,
                    &mut video_lanes,
                    &mut audio_lanes,
                    &mut clip_counter,
                    &mut marker_counter,
                )?;
            }
            Ok(Event::End(e)) => {
                let tag = qname_to_string(e.name().as_ref());
                if tag == "spine" {
                    in_spine = false;
                } else if tag == "transition" {
                    if let Some((dur, name, meta)) = active_transition_meta.take() {
                        pending_spine_transition =
                            Some(build_imported_transition(dur, &name, &meta));
                    }
                } else if (tag == "asset-clip" || tag == "gap" || tag == "clip")
                    && let Some(elem) = spine_stack.pop()
                {
                    finalize_fcpxml_clip(
                        elem,
                        &assets,
                        &mut video_lanes,
                        &mut audio_lanes,
                        &mut clip_counter,
                    );
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(NleError::Xml(e.to_string())),
            _ => {}
        }
    }

    if !saw_fcpxml {
        return Err(NleError::Interchange(
            "input XML does not contain an <fcpxml> root element".to_owned(),
        ));
    }

    for asset in assets.values() {
        let kind = if asset.has_video {
            MediaKind::Video
        } else {
            MediaKind::Audio
        };
        let mut item = if kind == MediaKind::Video {
            MediaPoolItem::video(asset.media_id.clone(), asset.path.clone(), asset.duration_sec)
        } else {
            MediaPoolItem::audio(asset.media_id.clone(), asset.path.clone(), asset.duration_sec)
        };
        item.has_audio = asset.has_audio;
        seq.media_pool.insert(asset.media_id.clone(), item);
    }

    for (_, mut vt) in video_lanes {
        vt.clips
            .sort_by(|a, b| a.timeline_start.total_cmp(&b.timeline_start));
        seq.video_tracks.push(vt);
    }
    let mut audio_ordered: Vec<(i32, AudioTrackSpec)> = audio_lanes.into_iter().collect();
    audio_ordered.sort_by_key(|a| std::cmp::Reverse(a.0));
    for (_, mut at) in audio_ordered {
        at.clips
            .sort_by(|a, b| a.timeline_start.total_cmp(&b.timeline_start));
        seq.audio_tracks.push(at);
    }

    seq.markers.sort_by(|a, b| a.time_sec.total_cmp(&b.time_sec));
    Ok(seq)
}

#[inline]
fn qname_to_string(name: &str) -> String {
    name.to_owned()
}

#[allow(clippy::too_many_arguments)]
fn handle_open_element(
    tag: &str,
    attrs: &HashMap<String, String>,
    is_empty: bool,
    saw_fcpxml: &mut bool,
    seq: &mut NleSequenceSpec,
    assets: &mut HashMap<String, ParsedAsset>,
    in_spine: &mut bool,
    spine_stack: &mut Vec<ActiveElement>,
    pending_spine_transition: &mut Option<ClipTransition>,
    active_transition_meta: &mut Option<(f64, String, HashMap<String, String>)>,
    video_lanes: &mut BTreeMap<i32, VideoTrackSpec>,
    audio_lanes: &mut BTreeMap<i32, AudioTrackSpec>,
    clip_counter: &mut usize,
    marker_counter: &mut usize,
) -> Result<(), NleError> {
    match tag {
        "fcpxml" => *saw_fcpxml = true,
        "format" => {
            if let Some(w) = attrs.get("width").and_then(|s| s.parse::<u32>().ok()) {
                seq.width = w.max(2);
            }
            if let Some(h) = attrs.get("height").and_then(|s| s.parse::<u32>().ok()) {
                seq.height = h.max(2);
            }
            if let Some(fd) = attrs.get("frameDuration") {
                let (num, den) = parse_fcpxml_frame_duration(fd);
                seq.fps_num = num;
                seq.fps_den = den;
            }
        }
        "asset" => {
            if let Some(id) = attrs.get("id") {
                let name = attrs
                    .get("name")
                    .cloned()
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| id.clone());
                let path = attrs
                    .get("src")
                    .map(|s| file_uri_to_path(s))
                    .unwrap_or_else(|| name.clone());
                let duration_sec = attrs.get("duration").and_then(|s| parse_fcpxml_time(s).ok());
                let has_video = attrs.get("hasVideo").map(|s| s != "0").unwrap_or(true);
                let has_audio = attrs.get("hasAudio").map(|s| s != "0").unwrap_or(false);
                assets.insert(
                    id.clone(),
                    ParsedAsset {
                        media_id: name,
                        path,
                        duration_sec,
                        has_video,
                        has_audio,
                    },
                );
            }
        }
        "project" => {
            if let Some(name) = attrs.get("name")
                && !name.is_empty()
            {
                seq.title = name.clone();
            }
        }
        "spine" => {
            if !is_empty {
                *in_spine = true;
            }
        }
        "transition" if *in_spine => {
            let dur = attrs
                .get("duration")
                .and_then(|s| parse_fcpxml_time(s).ok())
                .unwrap_or(0.5);
            let name = attrs
                .get("name")
                .cloned()
                .unwrap_or_else(|| "CrossDissolve".to_owned());
            if is_empty {
                *pending_spine_transition =
                    Some(build_imported_transition(dur, &name, &HashMap::new()));
            } else {
                *active_transition_meta = Some((dur, name, HashMap::new()));
            }
        }
        "asset-clip" | "gap" | "clip" if *in_spine => {
            let lane = attrs.get("lane").and_then(|s| s.parse::<i32>().ok());
            let raw_offset = attrs
                .get("offset")
                .and_then(|s| parse_fcpxml_time(s).ok())
                .unwrap_or(0.0);
            let source_in = attrs
                .get("start")
                .and_then(|s| parse_fcpxml_time(s).ok())
                .unwrap_or(0.0);
            let duration = attrs
                .get("duration")
                .and_then(|s| parse_fcpxml_time(s).ok())
                .unwrap_or(0.0);

            let timeline_start = if let Some(parent) = spine_stack.last() {
                (parent.timeline_start + (raw_offset - parent.source_in)).max(0.0)
            } else {
                raw_offset.max(0.0)
            };

            let pending_tr = if spine_stack.is_empty() && tag != "gap" {
                pending_spine_transition.take()
            } else {
                None
            };

            let elem = ActiveElement {
                tag: tag.to_owned(),
                lane,
                timeline_start,
                source_in: source_in.max(0.0),
                duration: duration.max(0.0),
                ref_id: attrs.get("ref").cloned().unwrap_or_default(),
                name: attrs.get("name").cloned().unwrap_or_default(),
                audio_role: attrs.get("audioRole").cloned().unwrap_or_default(),
                gain_db: 0.0,
                meta: HashMap::new(),
                pending_transition: pending_tr,
            };

            if is_empty {
                finalize_fcpxml_clip(elem, assets, video_lanes, audio_lanes, clip_counter);
            } else {
                spine_stack.push(elem);
            }
        }
        "adjust-volume" => {
            if let Some(top) = spine_stack.last_mut()
                && let Some(amt) = attrs.get("amount")
                && let Ok(db) = amt.trim_end_matches("dB").trim().parse::<f32>()
            {
                top.gain_db = db;
            }
        }
        "md" => {
            if let (Some(k), Some(v)) = (attrs.get("key"), attrs.get("value")) {
                if let Some((_, _, meta)) = active_transition_meta.as_mut() {
                    meta.insert(k.clone(), v.clone());
                } else if let Some(top) = spine_stack.last_mut() {
                    top.meta.insert(k.clone(), v.clone());
                }
            }
        }
        "marker" | "chapter-marker" => {
            let raw_start = attrs
                .get("start")
                .and_then(|s| parse_fcpxml_time(s).ok())
                .unwrap_or(0.0);
            let duration_sec = attrs
                .get("duration")
                .and_then(|s| parse_fcpxml_time(s).ok())
                .unwrap_or(0.0);
            let time_sec = if let Some(parent) = spine_stack.last() {
                (parent.timeline_start + (raw_start - parent.source_in)).max(0.0)
            } else {
                raw_start.max(0.0)
            };
            let name = attrs
                .get("value")
                .cloned()
                .unwrap_or_else(|| "Marker".to_owned());
            let comment = attrs.get("note").cloned().unwrap_or_default();
            *marker_counter += 1;
            seq.markers.push(TimelineMarker {
                id: format!("m_{}", *marker_counter),
                time_sec,
                duration_sec: duration_sec.max(0.0),
                name,
                color: "#22d3ee".to_owned(),
                comment,
            });
        }
        _ => {}
    }
    Ok(())
}

fn finalize_fcpxml_clip(
    elem: ActiveElement,
    assets: &HashMap<String, ParsedAsset>,
    video_lanes: &mut BTreeMap<i32, VideoTrackSpec>,
    audio_lanes: &mut BTreeMap<i32, AudioTrackSpec>,
    clip_counter: &mut usize,
) {
    if elem.tag == "gap" || elem.duration <= 0.0 {
        return;
    }
    *clip_counter += 1;

    let media_id = assets
        .get(&elem.ref_id)
        .map(|a| a.media_id.clone())
        .unwrap_or_else(|| elem.ref_id.clone());
    let lane = elem.lane.unwrap_or(0);
    let asset_is_audio_only = assets
        .get(&elem.ref_id)
        .map(|a| !a.has_video && a.has_audio)
        .unwrap_or(false);
    let is_audio = lane < 0 || !elem.audio_role.is_empty() || asset_is_audio_only;

    if is_audio {
        let audio_lane = if lane < 0 { lane } else { -1 };
        let track_num = (-audio_lane) as usize;
        let track_id = elem
            .meta
            .get("vmotion.trackId")
            .cloned()
            .unwrap_or_else(|| format!("A{track_num}"));
        let track = audio_lanes
            .entry(audio_lane)
            .or_insert_with(|| AudioTrackSpec::new(track_id.clone(), format!("Audio {track_num}")));
        let clip_id = elem
            .meta
            .get("vmotion.clipId")
            .cloned()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("a_clip_{}", *clip_counter));
        let mut clip = NleAudioClip::new(clip_id, media_id, elem.timeline_start, elem.duration);
        clip.source_in = elem.source_in;
        clip.gain_db = elem.gain_db;
        clip.pan = elem
            .meta
            .get("vmotion.pan")
            .and_then(|s| s.parse().ok())
            .unwrap_or(0.0);
        clip.fade_in = elem
            .meta
            .get("vmotion.fadeIn")
            .and_then(|s| s.parse().ok())
            .unwrap_or(0.0);
        clip.fade_out = elem
            .meta
            .get("vmotion.fadeOut")
            .and_then(|s| s.parse().ok())
            .unwrap_or(0.0);
        clip.is_voiceover = elem
            .meta
            .get("vmotion.isVoiceover")
            .map(|s| s == "1")
            .unwrap_or_else(|| elem.audio_role == "dialogue");
        clip.linked_video_clip_id = elem
            .meta
            .get("vmotion.linkedVideoId")
            .cloned()
            .filter(|s| !s.is_empty());
        if !elem.name.is_empty() {
            clip.label = elem.name;
        }
        track.clips.push(clip);
    } else {
        let track_num = (lane + 1) as usize;
        let track_id = elem
            .meta
            .get("vmotion.trackId")
            .cloned()
            .unwrap_or_else(|| format!("V{track_num}"));
        let track = video_lanes
            .entry(lane)
            .or_insert_with(|| VideoTrackSpec::new(track_id.clone(), format!("Video {track_num}")));
        let clip_id = elem
            .meta
            .get("vmotion.clipId")
            .cloned()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("v_clip_{}", *clip_counter));
        let mut clip = NleVideoClip::new(clip_id, media_id, elem.timeline_start, elem.duration);
        clip.source_in = elem.source_in;
        clip.transition_in = elem.pending_transition;
        clip.linked_audio_clip_id = elem
            .meta
            .get("vmotion.linkedAudioId")
            .cloned()
            .filter(|s| !s.is_empty());
        if !elem.name.is_empty() {
            clip.label = elem.name;
        }
        track.clips.push(clip);
    }
}

fn collect_attrs(e: &BytesStart<'_>) -> Result<HashMap<String, String>, NleError> {
    let mut map = HashMap::new();
    for attr in e.attributes() {
        let attr = attr.map_err(|err| NleError::Xml(err.to_string()))?;
        let key = qname_to_string(attr.key.as_ref());
        let val = attr
            .normalized_value(quick_xml::XmlVersion::Implicit1_0)
            .map_err(|err| NleError::Xml(err.to_string()))?
            .into_owned();
        map.insert(key, val);
    }
    Ok(map)
}

fn build_imported_transition(
    duration: f64,
    name: &str,
    meta: &HashMap<String, String>,
) -> ClipTransition {
    let kind_s = meta
        .get("vmotion.transitionKind")
        .map(String::as_str)
        .unwrap_or(name);
    let kind = str_to_transition_kind(kind_s);
    let intensity = meta
        .get("vmotion.transitionIntensity")
        .and_then(|s| s.parse().ok())
        .unwrap_or(1.0);
    let angle_rad = meta
        .get("vmotion.transitionAngle")
        .and_then(|s| s.parse().ok())
        .unwrap_or(0.0);
    ClipTransition {
        kind,
        duration_sec: duration.max(0.01),
        intensity,
        angle_rad,
    }
}
