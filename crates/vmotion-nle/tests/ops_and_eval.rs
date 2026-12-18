//! Comprehensive tests for `vmotion-nle` atomic edit operations, speed-ramp exact integration,
//! compound clip nesting & evaluation, adjustment layers, SRT/ASS karaoke subtitles, and AudioMixer integration.

use std::collections::HashMap;
use vmotion_audio::AudioTrack;
use vmotion_core::{
    ChromaKeySettings, ColorGrade3Way, Easing, HslQualifierSettings, Keyframe, TransitionKind,
    VectorMaskSettings, VectorMaskShape,
};
use vmotion_nle::{
    AdjustmentClipSpec, AdjustmentTrackSpec, AnimValue, AudioTrackSpec, AutoSilenceCutParams,
    ClipTransition, CurveKnotsSpec, MediaPoolItem, NleAudioClip, NleEditOp, NleError,
    NleSequenceSpec, NleVideoClip, SpeedKeyframe, SubtitleTrackSpec, TimelineMarker,
    VideoTrackSpec, apply_auto_silence_cut_with_pcm, apply_nle_op, build_audio_mixer,
    compact_nle_schema_guide, evaluate_nle_frame, integrate_speed_ramp, speed_at_ramp,
};

fn build_demo_sequence() -> NleSequenceSpec {
    let mut seq = NleSequenceSpec::new("Studio Edit", 1920, 1080, 60, 1);
    seq.media_pool.insert(
        "m1".into(),
        MediaPoolItem::video("m1", "media/cam_a.mp4", Some(20.0)),
    );
    seq.media_pool.insert(
        "m2".into(),
        MediaPoolItem::video("m2", "media/cam_b.mp4", Some(20.0)),
    );
    seq.media_pool.insert(
        "m3".into(),
        MediaPoolItem::video("m3", "media/cam_c.mp4", Some(20.0)),
    );

    let mut v1 = VideoTrackSpec::new("V1", "Video 1");
    let mut c1 = NleVideoClip::new("c1", "m1", 0.0, 4.0);
    c1.source_in = 2.0;
    let mut c2 = NleVideoClip::new("c2", "m2", 4.0, 4.0);
    c2.source_in = 3.0;
    let mut c3 = NleVideoClip::new("c3", "m3", 8.0, 4.0);
    c3.source_in = 1.0;
    v1.clips = vec![c1, c2, c3];
    seq.video_tracks.push(v1);
    seq
}

#[test]
fn compact_schema_guide_stays_under_2500_bytes() {
    let guide = compact_nle_schema_guide();
    let json = serde_json::to_string(&guide).unwrap();
    assert!(
        json.len() < 2500,
        "compact_nle_schema_guide must be < 2.5 KB, got {} bytes",
        json.len()
    );
    assert_eq!(guide["schema"], "vmotion.nle.v1");
}

#[test]
fn speed_ramp_exact_integral_and_razor_cut_continuity() {
    // Linear ramp from 1.0x at t=0 to 3.0x at t=2.0 -> area over [0, 2] = 0.5*(1+3)*2 = 4.0s
    // Area over [0, 1] = 0.5*(1+2)*1 = 1.5s; over [1, 2] = 0.5*(2+3)*1 = 2.5s
    let ramp = vec![SpeedKeyframe::linear(0.0, 1.0), SpeedKeyframe::linear(2.0, 3.0)];
    assert!((integrate_speed_ramp(&ramp, 0.0) - 0.0).abs() < 1e-9);
    assert!((integrate_speed_ramp(&ramp, 1.0) - 1.5).abs() < 1e-9);
    assert!((integrate_speed_ramp(&ramp, 2.0) - 4.0).abs() < 1e-9);
    assert!((speed_at_ramp(&ramp, 1.0) - 2.0).abs() < 1e-9);

    // Non-linear eased speed ramp is strictly monotonic and deterministic
    let eased_ramp = vec![
        SpeedKeyframe::with_easing(0.0, 0.5, Easing::EaseInOutCubic),
        SpeedKeyframe::linear(2.0, 2.5),
    ];
    let i_half = integrate_speed_ramp(&eased_ramp, 1.0);
    let i_full = integrate_speed_ramp(&eased_ramp, 2.0);
    assert!(i_half > 0.5 && i_half < 1.8);
    // Symmetric EaseInOutCubic from 0.5 to 2.5 over 2s has exact mean 1.5 -> integral = 3.0!
    assert!(
        (i_full - 3.0).abs() < 1e-4,
        "expected integral ~3.0 for symmetric cubic ramp, got {i_full}"
    );

    // RazorCut on a speed-ramped clip must preserve EXACT source_time_at across the cut!
    let mut seq = NleSequenceSpec::new("Ramp Cut", 1920, 1080, 60, 1);
    seq.media_pool
        .insert("m1".into(), MediaPoolItem::video("m1", "a.mp4", Some(30.0)));
    let mut v1 = VideoTrackSpec::new("V1", "Video 1");
    let mut clip = NleVideoClip::new("c1", "m1", 1.0, 4.0);
    clip.source_in = 5.0;
    clip.speed_ramp = vec![
        SpeedKeyframe::linear(0.0, 1.0),
        SpeedKeyframe::linear(2.0, 3.0),
        SpeedKeyframe::linear(4.0, 1.0),
    ];
    v1.clips.push(clip);
    seq.video_tracks.push(v1);

    let orig_src_before_cut = seq.video_tracks[0].clips[0].source_time_at(2.5);
    let orig_src_after_cut = seq.video_tracks[0].clips[0].source_time_at(4.0);

    let report = apply_nle_op(
        &mut seq,
        &NleEditOp::RazorCut {
            track_id: "V1".into(),
            time_sec: 3.0,
        },
    )
    .unwrap();
    assert_eq!(report.created_ids.len(), 1);
    assert_eq!(seq.video_tracks[0].clips.len(), 2);

    let left = &seq.video_tracks[0].clips[0];
    let right = &seq.video_tracks[0].clips[1];
    assert!((left.duration - 2.0).abs() < 1e-9);
    assert!((right.timeline_start - 3.0).abs() < 1e-9);
    assert!((right.duration - 2.0).abs() < 1e-9);
    // Exact integral of [0..2] from 1.0 to 3.0 = 4.0 -> right.source_in = 5.0 + 4.0 = 9.0
    assert!((right.source_in - 9.0).abs() < 1e-6);
    assert!((left.source_time_at(2.5) - orig_src_before_cut).abs() < 1e-6);
    assert!((right.source_time_at(4.0) - orig_src_after_cut).abs() < 1e-6);
}

#[test]
fn ripple_delete_ripple_trim_roll_slip_and_slide_edits() {
    // 1. RippleDelete with linked audio track
    let mut seq = build_demo_sequence();
    let mut a1 = AudioTrackSpec::new("A1", "Audio 1");
    let mut ac2 = NleAudioClip::new("a2", "m2", 4.0, 4.0);
    ac2.linked_video_clip_id = Some("c2".into());
    let ac3 = NleAudioClip::new("a3", "m3", 8.0, 4.0);
    a1.clips = vec![ac2, ac3];
    seq.audio_tracks.push(a1);
    seq.video_tracks[0].clips[1].linked_audio_clip_id = Some("a2".into());

    let rep = apply_nle_op(
        &mut seq,
        &NleEditOp::RippleDelete {
            track_id: "V1".into(),
            clip_id: "c2".into(),
        },
    )
    .unwrap();
    assert!(rep.removed_ids.contains(&"c2".to_owned()));
    assert!(rep.removed_ids.contains(&"a2".to_owned()));
    assert_eq!(seq.video_tracks[0].clips.len(), 2);
    assert!((seq.video_tracks[0].clips[1].timeline_start - 4.0).abs() < 1e-6);
    assert_eq!(seq.audio_tracks[0].clips.len(), 1);
    assert!((seq.audio_tracks[0].clips[0].timeline_start - 4.0).abs() < 1e-6);

    // 2. RippleTrim (trim head +1.0s, extend tail +0.5s -> net -0.5s ripple)
    let mut seq = build_demo_sequence();
    apply_nle_op(
        &mut seq,
        &NleEditOp::RippleTrim {
            track_id: "V1".into(),
            clip_id: "c2".into(),
            delta_start: 1.0,
            delta_end: 0.5,
        },
    )
    .unwrap();
    let c2 = &seq.video_tracks[0].clips[1];
    let c3 = &seq.video_tracks[0].clips[2];
    assert!((c2.source_in - 4.0).abs() < 1e-6);
    assert!((c2.duration - 3.5).abs() < 1e-6);
    assert!((c3.timeline_start - 7.5).abs() < 1e-6);
    assert!((seq.duration_sec() - 11.5).abs() < 1e-6);

    // 3. RollEdit at cut boundary 4.0s by +1.25s (total duration invariant!)
    let mut seq = build_demo_sequence();
    let orig_total = seq.duration_sec();
    apply_nle_op(
        &mut seq,
        &NleEditOp::RollEdit {
            track_id: "V1".into(),
            cut_time_sec: 4.0,
            delta_sec: 1.25,
        },
    )
    .unwrap();
    assert!((seq.duration_sec() - orig_total).abs() < 1e-9);
    assert!((seq.video_tracks[0].clips[0].duration - 5.25).abs() < 1e-6);
    assert!((seq.video_tracks[0].clips[1].timeline_start - 5.25).abs() < 1e-6);
    assert!((seq.video_tracks[0].clips[1].duration - 2.75).abs() < 1e-6);
    assert!((seq.video_tracks[0].clips[1].source_in - 4.25).abs() < 1e-6);
    assert!((seq.video_tracks[0].clips[2].timeline_start - 8.0).abs() < 1e-6);

    // 4. SlipEdit shifts source_in while holding timeline position & duration fixed
    apply_nle_op(
        &mut seq,
        &NleEditOp::SlipEdit {
            track_id: "V1".into(),
            clip_id: "c1".into(),
            delta_source_sec: 1.5,
        },
    )
    .unwrap();
    assert!((seq.video_tracks[0].clips[0].source_in - 3.5).abs() < 1e-6);
    assert!((seq.video_tracks[0].clips[0].timeline_start - 0.0).abs() < 1e-6);
    assert!((seq.video_tracks[0].clips[0].duration - 5.25).abs() < 1e-6);

    // 5. SlideEdit slides middle clip c2 right by +0.75s, extending c1 and trimming c3
    let mut seq = build_demo_sequence();
    let orig_total = seq.duration_sec();
    apply_nle_op(
        &mut seq,
        &NleEditOp::SlideEdit {
            track_id: "V1".into(),
            clip_id: "c2".into(),
            delta_timeline_sec: 0.75,
        },
    )
    .unwrap();
    assert!((seq.duration_sec() - orig_total).abs() < 1e-9);
    assert!((seq.video_tracks[0].clips[0].duration - 4.75).abs() < 1e-6);
    assert!((seq.video_tracks[0].clips[1].timeline_start - 4.75).abs() < 1e-6);
    assert!((seq.video_tracks[0].clips[1].duration - 4.0).abs() < 1e-6);
    assert!((seq.video_tracks[0].clips[1].source_in - 3.0).abs() < 1e-6);
    assert!((seq.video_tracks[0].clips[2].timeline_start - 8.75).abs() < 1e-6);
    assert!((seq.video_tracks[0].clips[2].duration - 3.25).abs() < 1e-6);
    assert!((seq.video_tracks[0].clips[2].source_in - 1.75).abs() < 1e-6);
}

#[test]
fn split_av_jl_cut_preserves_lip_sync_for_j_and_l_cuts() {
    let mut seq = build_demo_sequence();
    // Apply simultaneous J-Cut (-1.0s audio lead) and L-Cut (+1.5s audio tail overhang) on c2
    let report = apply_nle_op(
        &mut seq,
        &NleEditOp::SplitAvJlCut {
            video_clip_id: "c2".into(),
            audio_head_delta_sec: -1.0,
            audio_tail_delta_sec: 1.5,
        },
    )
    .unwrap();
    assert_eq!(report.created_ids.len(), 1);
    let v2 = &seq.video_tracks[0].clips[1];
    let a2 = &seq.audio_tracks[0].clips[0];
    assert_eq!(v2.linked_audio_clip_id.as_deref(), Some(a2.id.as_str()));
    assert_eq!(a2.linked_video_clip_id.as_deref(), Some("c2"));
    assert!((a2.timeline_start - 3.0).abs() < 1e-6);
    assert!((a2.duration - 6.5).abs() < 1e-6);
    assert!((a2.source_in - 2.0).abs() < 1e-6);
    // Exact lip-sync invariant at t = 5.25s during overlap:
    assert!((v2.source_time_at(5.25) - a2.source_time_at(5.25)).abs() < 1e-9);
}

#[test]
fn nest_compound_clip_and_evaluate_nested_timeline_and_cycle_guard() {
    let mut seq = build_demo_sequence();
    let rep = apply_nle_op(
        &mut seq,
        &NleEditOp::NestCompoundClip {
            name: "Intro Montage".into(),
            track_id: "V1".into(),
            clip_ids: vec!["c1".into(), "c2".into()],
        },
    )
    .unwrap();
    assert_eq!(seq.video_tracks[0].clips.len(), 2);
    let nested_clip = &seq.video_tracks[0].clips[0];
    let cid = nested_clip.compound_id.clone().expect("expected compound_id");
    assert!(seq.compound_clips.contains_key(&cid));
    assert!((nested_clip.duration - 8.0).abs() < 1e-6);
    assert!(rep.created_ids.contains(&cid));

    // Evaluate at t = 5.5s -> resolves inside compound clip -> hits c2 (local 1.5s, source_in 3.0 -> 4.5s)
    let frame = evaluate_nle_frame(&seq, 5.5).unwrap();
    assert_eq!(frame.video_layers.len(), 1);
    let layer = &frame.video_layers[0];
    assert_eq!(layer.clip_id, "c2");
    assert_eq!(layer.compound_path, vec![cid.clone()]);
    assert!((layer.source_time_sec - 4.5).abs() < 1e-6);

    // Circular compound reference must cleanly return Err(CircularCompoundClip) with zero panic
    seq.compound_clips
        .get_mut(&cid)
        .unwrap()
        .video_tracks[0]
        .clips
        .push(NleVideoClip::from_compound("loop", cid.clone(), 0.0, 2.0));
    assert!(matches!(
        seq.validate(),
        Err(NleError::CircularCompoundClip(_))
    ));
}

#[test]
fn auto_silence_cut_on_real_synthesized_speech_pcm_and_wav_ripples_av() {
    // Synthesize 5.0s mono 48kHz audio:
    //   [0.0..1.0] speech (440Hz @ -6 dBFS)
    //   [1.0..2.0] silence (0.0)
    //   [2.0..3.0] speech (660Hz @ -6 dBFS)
    //   [3.0..4.0] silence (0.0)
    //   [4.0..5.0] speech (520Hz @ -6 dBFS)
    let sr = 48_000u32;
    let total_frames = sr as usize * 5;
    let mut samples = vec![0.0f32; total_frames * 2];
    for i in 0..total_frames {
        let t = i as f64 / f64::from(sr);
        let amp = if t < 1.0 {
            (std::f64::consts::TAU * 440.0 * t).sin() * 0.5
        } else if (2.0..3.0).contains(&t) {
            (std::f64::consts::TAU * 660.0 * t).sin() * 0.5
        } else if t >= 4.0 {
            (std::f64::consts::TAU * 520.0 * t).sin() * 0.5
        } else {
            0.0
        };
        samples[i * 2] = amp as f32;
        samples[i * 2 + 1] = amp as f32;
    }
    let pcm = AudioTrack {
        sample_rate: sr,
        channels: 2,
        samples,
    };

    // Write real WAV file to test end-to-end `apply_nle_op(AutoSilenceCut)` disk decode too!
    let wav_path = std::env::temp_dir().join(format!(
        "vmotion_nle_silence_test_{}.wav",
        std::process::id()
    ));
    pcm.write_wav_16bit(&wav_path).unwrap();

    let build_av_seq = || {
        let mut seq = NleSequenceSpec::new("Podcast Cut", 1920, 1080, 60, 1);
        seq.media_pool.insert(
            "speech".into(),
            MediaPoolItem::audio("speech", wav_path.to_string_lossy(), Some(5.0)),
        );
        seq.media_pool.insert(
            "outro".into(),
            MediaPoolItem::video("outro", "media/outro.mp4", Some(3.0)),
        );
        let mut v1 = VideoTrackSpec::new("V1", "Video 1");
        let mut vc = NleVideoClip::new("v_talk", "speech", 0.0, 5.0);
        vc.linked_audio_clip_id = Some("a_talk".into());
        let v_outro = NleVideoClip::new("v_outro", "outro", 5.0, 2.0);
        v1.clips = vec![vc, v_outro];
        seq.video_tracks.push(v1);

        let mut a1 = AudioTrackSpec::new("A1", "Audio 1");
        let mut ac = NleAudioClip::new("a_talk", "speech", 0.0, 5.0);
        ac.linked_video_clip_id = Some("v_talk".into());
        let a_outro = NleAudioClip::new("a_outro", "outro", 5.0, 2.0);
        a1.clips = vec![ac, a_outro];
        seq.audio_tracks.push(a1);
        seq
    };

    // 1. Test via in-memory PCM helper
    let mut seq_mem = build_av_seq();
    let rep_mem = apply_auto_silence_cut_with_pcm(
        &mut seq_mem,
        &AutoSilenceCutParams {
            audio_track_id: "A1".into(),
            clip_id: "a_talk".into(),
            threshold_db: -35.0,
            min_silence_sec: 0.4,
            padding_sec: 0.05,
            ripple_video_track_id: Some("V1".into()),
        },
        &pcm,
    )
    .unwrap();
    // 3 kept speech segments + 1 outro clip = 4 clips on both A1 and V1!
    assert_eq!(seq_mem.audio_tracks[0].clips.len(), 4);
    assert_eq!(seq_mem.video_tracks[0].clips.len(), 4);
    // Original 7.0s timeline minus ~1.8s silence -> ~5.2s
    assert!(
        rep_mem.sequence_duration_sec > 4.9 && rep_mem.sequence_duration_sec < 5.5,
        "unexpected rippled duration: {}",
        rep_mem.sequence_duration_sec
    );
    // Outro video & audio must stay tightly synced at identical timeline_start!
    let v_out = seq_mem.video_tracks[0].clips.last().unwrap();
    let a_out = seq_mem.audio_tracks[0].clips.last().unwrap();
    assert!((v_out.timeline_start - a_out.timeline_start).abs() < 1e-6);

    // 2. Test via `apply_nle_op(AutoSilenceCut)` loading the real `.wav` from disk!
    let mut seq_disk = build_av_seq();
    let rep_disk = apply_nle_op(
        &mut seq_disk,
        &NleEditOp::AutoSilenceCut {
            audio_track_id: "A1".into(),
            clip_id: "a_talk".into(),
            threshold_db: -35.0,
            min_silence_sec: 0.4,
            padding_sec: 0.05,
            ripple_video_track_id: Some("V1".into()),
        },
    )
    .unwrap();
    assert_eq!(seq_disk.audio_tracks[0].clips.len(), 4);
    assert!((rep_disk.sequence_duration_sec - rep_mem.sequence_duration_sec).abs() < 0.05);

    let _ = std::fs::remove_file(&wav_path);
}

#[test]
fn auto_beat_assembly_and_grading_mask_key_setters_and_eval() {
    let mut seq = build_demo_sequence();
    apply_nle_op(
        &mut seq,
        &NleEditOp::AutoBeatAssembly {
            video_track_id: "V1".into(),
            media_ids: vec!["m1".into(), "m2".into(), "m3".into()],
            beat_times_sec: vec![0.0, 0.5, 1.0, 1.5, 2.0],
            transition: Some(ClipTransition::new(TransitionKind::WhipPan, 0.2)),
        },
    )
    .unwrap();
    assert_eq!(seq.video_tracks[0].clips.len(), 4);
    assert!(seq.video_tracks[0].clips[0].transition_in.is_none());
    assert_eq!(
        seq.video_tracks[0].clips[1].transition_in.unwrap().kind,
        TransitionKind::WhipPan
    );

    let first_id = seq.video_tracks[0].clips[0].id.clone();
    apply_nle_op(
        &mut seq,
        &NleEditOp::SetClipChromaKey {
            track_id: "V1".into(),
            clip_id: first_id.clone(),
            chroma_key: ChromaKeySettings {
                enabled: true,
                ..Default::default()
            },
        },
    )
    .unwrap();
    apply_nle_op(
        &mut seq,
        &NleEditOp::SetClipMask {
            track_id: "V1".into(),
            clip_id: first_id.clone(),
            mask: VectorMaskSettings {
                shape: VectorMaskShape::Ellipse,
                ..Default::default()
            },
        },
    )
    .unwrap();
    apply_nle_op(
        &mut seq,
        &NleEditOp::SetClipGrade {
            track_id: "V1".into(),
            clip_id: first_id.clone(),
            grade: ColorGrade3Way {
                contrast: 1.25,
                saturation: 1.15,
                ..Default::default()
            },
            lut_id: Some("builtin:cyber_teal_orange".into()),
            lut_strength: Some(0.8),
        },
    )
    .unwrap();
    apply_nle_op(
        &mut seq,
        &NleEditOp::SetClipCurves {
            track_id: "V1".into(),
            clip_id: first_id.clone(),
            curves: CurveKnotsSpec {
                luma: vec![[0.0, 0.0], [0.5, 0.62], [1.0, 1.0]],
                ..Default::default()
            },
        },
    )
    .unwrap();
    apply_nle_op(
        &mut seq,
        &NleEditOp::SetClipHslQualifier {
            track_id: "V1".into(),
            clip_id: first_id.clone(),
            hsl_qualifier: HslQualifierSettings {
                enabled: true,
                hue_center: 0.08,
                ..Default::default()
            },
        },
    )
    .unwrap();
    apply_nle_op(
        &mut seq,
        &NleEditOp::SetClipSpeedRamp {
            track_id: "V1".into(),
            clip_id: first_id.clone(),
            speed_ramp: vec![SpeedKeyframe::linear(0.0, 2.0)],
        },
    )
    .unwrap();
    apply_nle_op(
        &mut seq,
        &NleEditOp::UpsertMarker {
            marker: TimelineMarker::point("mk1", 0.5, "Beat 2"),
        },
    )
    .unwrap();

    // Keyframed transform on clip 0
    seq.video_tracks[0].clips[0].transform.x = AnimValue::keyframed(vec![
        Keyframe {
            time: 0.0,
            value: 0.0,
            easing: Easing::Linear,
        },
        Keyframe {
            time: 0.5,
            value: 100.0,
            easing: Easing::Linear,
        },
    ]);

    // Adjustment layer & ASS karaoke subtitle track
    let mut adj = AdjustmentTrackSpec::new("ADJ1", "Master Grade");
    let mut aclip = AdjustmentClipSpec::new("grade_all", 0.0, 2.0);
    aclip.grade.temperature = 0.25;
    aclip.lut_id = Some("builtin:cyber_teal_orange".into());
    adj.clips.push(aclip);
    seq.adjustment_tracks.push(adj);

    let ass = "Dialogue: 0,0:00:00.00,0:00:01.00,Default,,0,0,0,,{\\k50}Hello {\\k50}World";
    seq.subtitle_tracks
        .push(SubtitleTrackSpec::from_ass("SUB1", "Karaoke", ass));

    // Evaluate at t = 0.25s (mid clip 0, word "Hello")
    let f_early = evaluate_nle_frame(&seq, 0.25).unwrap();
    assert_eq!(f_early.video_layers.len(), 1);
    assert!(f_early.video_layers[0].effect.chroma_key.enabled);
    assert!(f_early.video_layers[0].effect.curves.enabled);
    assert!(f_early.video_layers[0].effect.hsl_qualifier.enabled);
    assert!((f_early.video_layers[0].transform.x - 50.0).abs() < 1e-4);
    assert_eq!(f_early.adjustment_layers.len(), 1);
    assert_eq!(f_early.subtitles.len(), 1);
    assert_eq!(f_early.subtitles[0].active_word.as_deref(), Some("Hello"));

    // Evaluate at t = 0.5s (WhipPan transition midpoint + active marker "Beat 2" + word "World")
    let f_cut = evaluate_nle_frame(&seq, 0.5).unwrap();
    assert_eq!(f_cut.transitions.len(), 1);
    assert_eq!(f_cut.transitions[0].kind, TransitionKind::WhipPan);
    assert!((f_cut.transitions[0].progress - 0.5).abs() < 1e-4);
    assert_eq!(f_cut.active_markers.len(), 1);
    assert_eq!(f_cut.active_markers[0].name, "Beat 2");
    assert_eq!(f_cut.subtitles[0].active_word.as_deref(), Some("World"));

    // Audio mixer compilation smoke test
    let mut a_track = AudioTrackSpec::new("A1", "BGM");
    a_track.clips.push(NleAudioClip::new("bgm1", "bgm", 0.0, 2.0));
    seq.audio_tracks.push(a_track);
    seq.media_pool
        .insert("bgm".into(), MediaPoolItem::audio("bgm", "bgm.wav", Some(2.0)));
    let mut loaded = HashMap::new();
    loaded.insert("bgm".into(), AudioTrack::synthesize_cyber_pv(2.0, 128.0, 48_000));
    let mixer = build_audio_mixer(&seq, 48_000, &loaded).unwrap();
    let (mixed, lufs_rep) = mixer.mix_down(2.0);
    assert!(mixed.duration_seconds() >= 1.99);
    assert!(lufs_rep.post_lufs > -25.0);

    // Locked track rejection
    seq.video_tracks[0].locked = true;
    assert!(matches!(
        apply_nle_op(
            &mut seq,
            &NleEditOp::SlipEdit {
                track_id: "V1".into(),
                clip_id: first_id,
                delta_source_sec: 0.1
            }
        ),
        Err(NleError::TrackLocked(_))
    ));
}

#[test]
fn negative_inputs_and_bounds_violations_fail_atomically_without_panicking() {
    let mut seq = build_demo_sequence();
    let snapshot = seq.clone();

    // NaN / negative timestamps
    assert!(apply_nle_op(
        &mut seq,
        &NleEditOp::RazorCut {
            track_id: "V1".into(),
            time_sec: f64::NAN
        }
    )
    .is_err());
    assert!(evaluate_nle_frame(&seq, -1.0).is_err());
    assert!(evaluate_nle_frame(&seq, f64::NAN).is_err());

    // Slip past start (source_in = 2.0, delta = -3.0 -> -1.0)
    assert!(matches!(
        apply_nle_op(
            &mut seq,
            &NleEditOp::SlipEdit {
                track_id: "V1".into(),
                clip_id: "c1".into(),
                delta_source_sec: -3.0
            }
        ),
        Err(NleError::InvalidEdit(_))
    ));

    // Slip past media duration (media duration = 20.0, duration = 4.0 -> max source_in = 16.0)
    assert!(matches!(
        apply_nle_op(
            &mut seq,
            &NleEditOp::SlipEdit {
                track_id: "V1".into(),
                clip_id: "c1".into(),
                delta_source_sec: 15.0
            }
        ),
        Err(NleError::InvalidEdit(_))
    ));

    // Slide that would crush neighbor clip c1
    assert!(matches!(
        apply_nle_op(
            &mut seq,
            &NleEditOp::SlideEdit {
                track_id: "V1".into(),
                clip_id: "c2".into(),
                delta_timeline_sec: -4.0
            }
        ),
        Err(NleError::InvalidEdit(_))
    ));

    // J-Cut moving audio before t=0
    assert!(matches!(
        apply_nle_op(
            &mut seq,
            &NleEditOp::SplitAvJlCut {
                video_clip_id: "c1".into(),
                audio_head_delta_sec: -0.5,
                audio_tail_delta_sec: 0.0
            }
        ),
        Err(NleError::InvalidEdit(_))
    ));

    // Sequence remains 100% untouched after all failed atomic edits!
    assert_eq!(seq, snapshot);
}

#[test]
fn solo_mute_proxy_srt_evaluation_and_json_serde_roundtrip() {
    let mut seq = build_demo_sequence();
    seq.media_pool.get_mut("m1").unwrap().proxy_path = Some("proxies/cam_a_720p.mp4".into());

    // Add V2 overlay and solo V2 -> only V2 evaluates
    let mut v2 = VideoTrackSpec::new("V2", "Overlay");
    v2.solo = true;
    v2.clips.push(NleVideoClip::new("ov", "m1", 0.0, 4.0));
    seq.video_tracks.push(v2);

    // Add SRT subtitle track
    let srt = "1\n00:00:00,500 --> 00:00:02,500\nStudio Subtitle Line\n";
    seq.subtitle_tracks
        .push(SubtitleTrackSpec::from_srt("SUB1", "SRT", srt));

    seq.use_proxies = true;
    let f = evaluate_nle_frame(&seq, 1.5).unwrap();
    assert_eq!(f.video_layers.len(), 1);
    assert_eq!(f.video_layers[0].track_id, "V2");
    assert_eq!(
        f.video_layers[0].media_path.as_deref(),
        Some("proxies/cam_a_720p.mp4")
    );
    assert_eq!(f.subtitles.len(), 1);
    assert_eq!(f.subtitles[0].text, "Studio Subtitle Line");
    assert!((f.subtitles[0].progress - 0.5).abs() < 1e-4);

    // Full serde JSON roundtrip of NleSequenceSpec & NleEditOp
    let json_seq = serde_json::to_string(&seq).unwrap();
    let decoded_seq: NleSequenceSpec = serde_json::from_str(&json_seq).unwrap();
    assert_eq!(decoded_seq, seq);

    let op = NleEditOp::SplitAvJlCut {
        video_clip_id: "c2".into(),
        audio_head_delta_sec: -0.5,
        audio_tail_delta_sec: 0.75,
    };
    let json_op = serde_json::to_string(&op).unwrap();
    let decoded_op: NleEditOp = serde_json::from_str(&json_op).unwrap();
    assert_eq!(decoded_op, op);
}
