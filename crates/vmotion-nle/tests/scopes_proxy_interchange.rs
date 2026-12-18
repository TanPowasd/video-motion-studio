//! Tests for `vmotion-nle` video scopes (`compute_frame_scopes`), edit proxy media generation
//! & path resolution, and strict bidirectional FCPXML v1.10 & OpenTimelineIO (`.otio`) roundtrips.

use vmotion_core::{FrameSink, Rational, RenderedFrame, TransitionKind};
use vmotion_media::{EncodeSpeed, HardwareVideoEncoder, VideoCodec, VideoEncodeConfig};
use vmotion_nle::{
    AudioTrackSpec, ClipTransition, LUMA_HISTOGRAM_BINS, MediaPoolItem, NleAudioClip,
    NleSequenceSpec, NleVideoClip, TimelineMarker, VideoTrackSpec, compute_frame_scopes,
    default_proxy_path, export_fcpxml, export_otio, generate_proxy_video, import_fcpxml,
    import_otio, resolve_playback_media_path,
};

fn solid_rgba8(w: u32, h: u32, rgba: [u8; 4]) -> Vec<u8> {
    rgba.repeat((w * h) as usize)
}

#[test]
fn compute_frame_scopes_detects_dark_blownout_neutral_warm_skin_and_greenscreen() {
    let w = 64u32;
    let h = 36u32;

    // 1. Dark / crushed black frame
    let dark = solid_rgba8(w, h, [3, 3, 4, 255]);
    let s_dark = compute_frame_scopes(w, h, &dark);
    assert_eq!(s_dark.luma_histogram.len(), LUMA_HISTOGRAM_BINS);
    assert!(s_dark.black_clip_ratio > 0.99);
    assert!(s_dark.diagnostics.iter().any(|d| d == "underexposed"));
    assert!(s_dark.diagnostics.iter().any(|d| d == "blacks_crushed"));

    // 2. Blown-out highlights frame
    let bright = solid_rgba8(w, h, [254, 255, 253, 255]);
    let s_bright = compute_frame_scopes(w, h, &bright);
    assert!(s_bright.highlight_clip_ratio > 0.99);
    assert!(s_bright.diagnostics.iter().any(|d| d == "highlights_clipped"));
    assert!(s_bright.diagnostics.iter().any(|d| d == "overexposed"));

    // 3. Neutral balanced mid-gray frame (sRGB ~118 => linear ~0.18 => ~0 EV)
    let neutral = solid_rgba8(w, h, [118, 118, 118, 255]);
    let s_neutral = compute_frame_scopes(w, h, &neutral);
    assert!((s_neutral.luma_mean - 118.0 / 255.0).abs() < 0.01);
    assert!(s_neutral.black_clip_ratio < 1e-6);
    assert!(s_neutral.highlight_clip_ratio < 1e-6);
    assert!(s_neutral.exposure_ev_offset.abs() < 0.2);
    assert!(
        (s_neutral.luma_histogram.iter().sum::<f32>() - 1.0).abs() < 1e-4,
        "luma histogram must sum to 1.0"
    );

    // 4. Warm cast frame
    let warm = solid_rgba8(w, h, [190, 130, 80, 255]);
    let s_warm = compute_frame_scopes(w, h, &warm);
    assert!(s_warm.diagnostics.iter().any(|d| d == "warm_cast"));

    // 5. Studio green-screen frame
    let green = solid_rgba8(w, h, [15, 210, 40, 255]);
    let s_green = compute_frame_scopes(w, h, &green);
    assert!(s_green.rgb_means[1] > 0.75);
    assert!(s_green.saturation_mean > 0.8);
    assert!(s_green.diagnostics.iter().any(|d| d == "green_screen_detected"));

    // 6. Natural skin-tone patch (lies close to YIQ I-line)
    let skin = solid_rgba8(w, h, [215, 165, 135, 255]);
    let s_skin = compute_frame_scopes(w, h, &skin);
    assert!(s_skin.skin_tone_pixel_ratio > 0.95);
    assert!(
        s_skin.skin_tone_deviation_deg.is_some_and(|d| d.abs() < 15.0),
        "expected skin tone close to I-line, got {:?}",
        s_skin.skin_tone_deviation_deg
    );

    // 7. Zero/empty frame safety (no panics!)
    let s_empty = compute_frame_scopes(0, 0, &[]);
    assert_eq!(s_empty.pixel_count, 0);
    assert!(s_empty.diagnostics.iter().any(|d| d == "empty_frame"));
}

#[test]
fn proxy_resolution_and_real_ffmpeg_proxy_transcode() {
    let mut item = MediaPoolItem::video("shot1", "master/shot1_4k.mp4", Some(10.0));
    assert_eq!(resolve_playback_media_path(&item, false), "master/shot1_4k.mp4");
    assert_eq!(resolve_playback_media_path(&item, true), "master/shot1_4k.mp4");

    item.proxy_path = Some("proxies/shot1_proxy_720p.mp4".into());
    assert_eq!(resolve_playback_media_path(&item, false), "master/shot1_4k.mp4");
    assert_eq!(resolve_playback_media_path(&item, true), "proxies/shot1_proxy_720p.mp4");

    // Generate a real 640x360 MP4 and transcode to 180p proxy via FFmpeg!
    let tmp = std::env::temp_dir().join(format!("vmotion_nle_proxy_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let src_mp4 = tmp.join("master_360p.mp4");
    let proxy_mp4 = default_proxy_path(&src_mp4, tmp.join("cache"), 180);

    let mut enc = HardwareVideoEncoder::start(VideoEncodeConfig {
        output_path: src_mp4.clone(),
        width: 640,
        height: 360,
        fps: Rational::new(24, 1).unwrap(),
        codec: VideoCodec::AutoH264,
        speed: EncodeSpeed::Fast,
        bitrate_kbps: 2_000,
        audio_path: None,
    })
    .unwrap();
    let frame_buf = solid_rgba8(640, 360, [40, 140, 220, 255]);
    for f in 0..24u64 {
        enc.push_frame(RenderedFrame {
            frame: f,
            width: 640,
            height: 360,
            rgba8: frame_buf.clone(),
            profile: vmotion_core::FrameProfile::default(),
        })
        .unwrap();
    }
    enc.finish_with_report().unwrap();

    let report = generate_proxy_video(&src_mp4, &proxy_mp4, 180).unwrap();
    assert!(proxy_mp4.exists());
    assert_eq!(report.height, 180);
    assert_eq!(report.width, 320);
    assert!(report.file_bytes > 0);
    assert!(report.duration_sec >= 0.8);

    let _ = std::fs::remove_dir_all(&tmp);
}

/// Build a rich multi-track sequence with gaps, J/L cuts, transitions, and markers for roundtrip testing.
fn build_roundtrip_sequence() -> NleSequenceSpec {
    let mut seq = NleSequenceSpec::new("Resolve Roundtrip Master", 1920, 1080, 24000, 1001);
    seq.media_pool.insert(
        "shot_a".into(),
        MediaPoolItem::video("shot_a", "media/shot_a.mp4", Some(15.0)),
    );
    seq.media_pool.insert(
        "shot_b".into(),
        MediaPoolItem::video("shot_b", "media/shot_b.mp4", Some(15.0)),
    );
    seq.media_pool.insert(
        "broll".into(),
        MediaPoolItem::video("broll", "media/broll.mp4", Some(12.0)),
    );
    seq.media_pool.insert(
        "bgm".into(),
        MediaPoolItem::audio("bgm", "media/bgm.wav", Some(30.0)),
    );

    // V1: clip v1 [0.0..3.0], GAP [3.0..4.0], clip v2 [4.0..8.0], clip v3 [8.0..11.0] (with WhipPan transition!)
    let mut v1 = VideoTrackSpec::new("V1", "Video 1");
    let mut c1 = NleVideoClip::new("v1", "shot_a", 0.0, 3.0);
    c1.source_in = 1.0;
    c1.linked_audio_clip_id = Some("a1".into());
    let mut c2 = NleVideoClip::new("v2", "shot_b", 4.0, 4.0);
    c2.source_in = 2.5;
    c2.linked_audio_clip_id = Some("a2".into());
    let mut c3 = NleVideoClip::new("v3", "shot_a", 8.0, 3.0);
    c3.source_in = 5.0;
    c3.transition_in = Some(ClipTransition::new(TransitionKind::WhipPan, 0.5));
    v1.clips = vec![c1, c2, c3];
    seq.video_tracks.push(v1);

    // V2: overlay b-roll spanning across the V1 gap [2.5..5.5]
    let mut v2 = VideoTrackSpec::new("V2", "Overlay");
    let mut ov = NleVideoClip::new("ov1", "broll", 2.5, 3.0);
    ov.source_in = 0.75;
    v2.clips = vec![ov];
    seq.video_tracks.push(v2);

    // A1: a1 [0.0..3.0], AND J/L-cut a2 linked to v2 starting 0.75s EARLY (3.25s) and ending 0.5s LATE (8.5s -> dur 5.25s)!
    let mut a1 = AudioTrackSpec::new("A1", "Dialogue");
    let mut ac1 = NleAudioClip::new("a1", "shot_a", 0.0, 3.0);
    ac1.source_in = 1.0;
    ac1.is_voiceover = true;
    ac1.linked_video_clip_id = Some("v1".into());
    let mut ac2 = NleAudioClip::new("a2", "shot_b", 3.25, 5.25);
    ac2.source_in = 1.75; // lip-sync preserved: 2.5 - 0.75 = 1.75!
    ac2.gain_db = -2.5;
    ac2.is_voiceover = true;
    ac2.linked_video_clip_id = Some("v2".into());
    a1.clips = vec![ac1, ac2];
    seq.audio_tracks.push(a1);

    // A2: continuous music bed [0.5..11.0] (with leading 0.5s gap!)
    let mut a2 = AudioTrackSpec::new("A2", "Music");
    let mut bgm = NleAudioClip::new("bgm1", "bgm", 0.5, 10.5);
    bgm.source_in = 0.25;
    bgm.gain_db = -9.0;
    a2.clips = vec![bgm];
    seq.audio_tracks.push(a2);

    // Markers (including one inside the V1 gap!)
    let mut m1 = TimelineMarker::point("m1", 1.5, "Intro Hook");
    m1.comment = "Check exposure".into();
    let mut m2 = TimelineMarker::point("m2", 3.5, "Gap J-Cut Entry");
    m2.comment = "Audio leads video".into();
    let mut m3 = TimelineMarker::point("m3", 8.0, "WhipPan Cut");
    m3.duration_sec = 0.5;
    seq.markers = vec![m1, m2, m3];

    seq
}

fn assert_sequences_match_within_1ms(orig: &NleSequenceSpec, imported: &NleSequenceSpec, label: &str) {
    assert_eq!(imported.title, orig.title, "{label}: title mismatch");
    assert_eq!(imported.width, orig.width, "{label}: width mismatch");
    assert_eq!(imported.height, orig.height, "{label}: height mismatch");
    assert_eq!(imported.fps_num, orig.fps_num, "{label}: fps_num mismatch");
    assert_eq!(imported.fps_den, orig.fps_den, "{label}: fps_den mismatch");
    assert_eq!(
        imported.video_tracks.len(),
        orig.video_tracks.len(),
        "{label}: video track count mismatch"
    );
    assert_eq!(
        imported.audio_tracks.len(),
        orig.audio_tracks.len(),
        "{label}: audio track count mismatch"
    );

    for (ti, (ot, it)) in orig
        .video_tracks
        .iter()
        .zip(imported.video_tracks.iter())
        .enumerate()
    {
        assert_eq!(
            it.clips.len(),
            ot.clips.len(),
            "{label}: V{} clip count mismatch",
            ti + 1
        );
        for (ci, (oc, ic)) in ot.clips.iter().zip(it.clips.iter()).enumerate() {
            assert!(
                (ic.timeline_start - oc.timeline_start).abs() < 1e-3,
                "{label}: V{} clip {ci} timeline_start {} vs {}",
                ti + 1,
                ic.timeline_start,
                oc.timeline_start
            );
            assert!(
                (ic.duration - oc.duration).abs() < 1e-3,
                "{label}: V{} clip {ci} duration {} vs {}",
                ti + 1,
                ic.duration,
                oc.duration
            );
            assert!(
                (ic.source_in - oc.source_in).abs() < 1e-3,
                "{label}: V{} clip {ci} source_in {} vs {}",
                ti + 1,
                ic.source_in,
                oc.source_in
            );
            assert_eq!(
                ic.transition_in.map(|t| t.kind),
                oc.transition_in.map(|t| t.kind),
                "{label}: V{} clip {ci} transition mismatch",
                ti + 1
            );
        }
    }

    for (ti, (ot, it)) in orig
        .audio_tracks
        .iter()
        .zip(imported.audio_tracks.iter())
        .enumerate()
    {
        assert_eq!(
            it.clips.len(),
            ot.clips.len(),
            "{label}: A{} clip count mismatch",
            ti + 1
        );
        for (ci, (oc, ic)) in ot.clips.iter().zip(it.clips.iter()).enumerate() {
            assert!(
                (ic.timeline_start - oc.timeline_start).abs() < 1e-3,
                "{label}: A{} clip {ci} timeline_start {} vs {}",
                ti + 1,
                ic.timeline_start,
                oc.timeline_start
            );
            assert!(
                (ic.duration - oc.duration).abs() < 1e-3,
                "{label}: A{} clip {ci} duration {} vs {}",
                ti + 1,
                ic.duration,
                oc.duration
            );
            assert!(
                (ic.source_in - oc.source_in).abs() < 1e-3,
                "{label}: A{} clip {ci} source_in {} vs {}",
                ti + 1,
                ic.source_in,
                oc.source_in
            );
            assert_eq!(
                ic.linked_video_clip_id, oc.linked_video_clip_id,
                "{label}: A{} clip {ci} linked_video_clip_id mismatch",
                ti + 1
            );
            assert!(
                (ic.gain_db - oc.gain_db).abs() < 0.05,
                "{label}: A{} clip {ci} gain_db {} vs {}",
                ti + 1,
                ic.gain_db,
                oc.gain_db
            );
        }
    }

    assert_eq!(
        imported.markers.len(),
        orig.markers.len(),
        "{label}: marker count mismatch"
    );
    for (om, im) in orig.markers.iter().zip(imported.markers.iter()) {
        assert_eq!(im.name, om.name, "{label}: marker name mismatch");
        assert_eq!(im.comment, om.comment, "{label}: marker comment mismatch");
        assert!(
            (im.time_sec - om.time_sec).abs() < 1e-3,
            "{label}: marker '{}' time {} vs {}",
            om.name,
            im.time_sec,
            om.time_sec
        );
        assert!(
            (im.duration_sec - om.duration_sec).abs() < 1e-3,
            "{label}: marker '{}' duration {} vs {}",
            om.name,
            im.duration_sec,
            om.duration_sec
        );
    }
}

#[test]
fn fcpxml_v110_strict_roundtrip_preserves_tracks_jl_cuts_gaps_transitions_and_markers() {
    let orig = build_roundtrip_sequence();
    let xml = export_fcpxml(&orig).unwrap();

    // Verify key FCPXML v1.10 structural elements exist
    assert!(xml.contains("version=\"1.10\""));
    assert!(xml.contains("frameDuration=\"1001/24000s\""));
    assert!(xml.contains("<gap "));
    assert!(xml.contains("lane=\"-1\""));
    assert!(xml.contains("lane=\"-2\""));
    assert!(xml.contains("lane=\"1\""));
    assert!(xml.contains("<marker "));
    assert!(xml.contains("<transition "));

    let imported = import_fcpxml(&xml).unwrap();
    assert_sequences_match_within_1ms(&orig, &imported, "FCPXML");

    // Verify invalid XML returns clean Err without panic
    assert!(import_fcpxml("<not-fcpxml/>").is_err());
}

#[test]
fn otio_strict_roundtrip_preserves_tracks_jl_cuts_gaps_transitions_and_markers() {
    let orig = build_roundtrip_sequence();
    let json_str = export_otio(&orig).unwrap();

    // Verify standard OpenTimelineIO schema tags
    let parsed: serde_json::Value = serde_json::from_str(&json_str).unwrap();
    assert_eq!(parsed["OTIO_SCHEMA"], "Timeline.1");
    assert_eq!(parsed["tracks"]["OTIO_SCHEMA"], "Stack.1");
    assert!(json_str.contains("\"Track.1\""));
    assert!(json_str.contains("\"Clip.2\""));
    assert!(json_str.contains("\"Gap.1\""));
    assert!(json_str.contains("\"Transition.1\""));
    assert!(json_str.contains("\"Marker.2\""));
    assert!(json_str.contains("\"RationalTime.1\""));
    assert!(json_str.contains("\"TimeRange.1\""));

    let imported = import_otio(&json_str).unwrap();
    assert_sequences_match_within_1ms(&orig, &imported, "OTIO");

    // Verify invalid OTIO returns clean Err without panic
    assert!(import_otio("{\"OTIO_SCHEMA\": \"Clip.2\"}").is_err());
}
