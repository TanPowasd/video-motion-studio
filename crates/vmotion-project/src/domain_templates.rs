//! Starter `.vmotion.json` templates showcasing the three v2 Layer 1 creative engines:
//! 1. `starter_music_pv()` — inline FL-style `MusicSongSpec` (`vmotion-music`) + beat-synced HUD/waveform PV
//! 2. `starter_model3d_showcase()` — inline skinned `Model3DSpec` (`starter_mecha_bot_model()`) on GPU 4x MSAA + PCF
//! 3. `starter_nle_edit(clips)` — inline Premiere/DaVinci `NleSequenceSpec` (`vmotion-nle`) with V1 cuts,
//!    speed ramp, GPU curves/3-way adjustment layer, word-level karaoke subtitles, and markers.

use crate::schema::{
    AnimScalar, AnimVec3, AssetsSpec, AudioSpec, ColorSpec, EasingName, EditorialTypoSpec,
    LayerItemSpec, LayerKindSpec, LightSpec, PROJECT_SCHEMA_VERSION, ProjectSpec, ScalarKey,
    Vector2DShapeSpec,
};
use vmotion_core::{BlendMode, ColorGrade3Way, PvStylizeSettings, TransitionKind};
use vmotion_model3d::starter_mecha_bot_model;
use vmotion_music::starter_cyber_electronic_song;
use vmotion_nle::{
    AdjustmentClipSpec, AdjustmentTrackSpec, ClipTransition, CurveKnotsSpec, MediaPoolItem,
    NleSequenceSpec, NleVideoClip, SpeedKeyframe, SubtitleCueSpec, SubtitleTrackSpec,
    SubtitleWordSpec, TimelineMarker, VideoTrackSpec,
};

/// Generate a beat-synced music PV powered by an inline `vmotion-music` `MusicSongSpec`
/// (808/909 drums, 4-Op FM bass, unison wavetable lead, sidechain ducked pad, `-14 LUFS` master).
pub fn starter_music_pv() -> ProjectSpec {
    let song = starter_cyber_electronic_song();
    let bpm = song.bpm;
    let cyan = ColorSpec::Rgba([0.10, 0.88, 1.05, 1.0]);
    let magenta = ColorSpec::Rgba([1.05, 0.14, 0.56, 1.0]);
    let white = ColorSpec::Rgba([0.96, 0.97, 1.0, 1.0]);

    ProjectSpec {
        version: PROJECT_SCHEMA_VERSION,
        title: "VMOTION v2 // Cyber Electronic Music PV".to_owned(),
        width: 1920,
        height: 1080,
        fps_num: 60,
        fps_den: 1,
        duration_sec: 4.0,
        seed: 0x051C_2026,
        audio: AudioSpec {
            bpm,
            synth_cyber_pv: false,
            music_song: Some(song),
            ..Default::default()
        },
        assets: AssetsSpec::default(),
        meshes: Vec::new(),
        tracks: vec![
            LayerItemSpec {
                id: "music-post".into(),
                start_sec: 0.0,
                end_sec: 4.0,
                enabled: true,
                kind: LayerKindSpec::PostFx {
                    clear_color: Some(ColorSpec::Rgba([0.008, 0.010, 0.020, 1.0])),
                    pv_stylize: Some(PvStylizeSettings {
                        film_grain: 0.014,
                        halation_strength: 0.24,
                        ..Default::default()
                    }),
                    bloom_intensity: Some(AnimScalar::Reactive {
                        base: 0.28,
                        ramp: 0.0,
                        sin_amp: 0.0,
                        sin_freq: 0.0,
                        sin_phase: 0.0,
                        beat: 0.22,
                        bass: 0.10,
                        mid: 0.0,
                    }),
                    bloom_threshold: Some(1.15),
                    exposure: None,
                    vignette: Some(0.18),
                    chromatic_aberration_px: Some(AnimScalar::Reactive {
                        base: 0.35,
                        ramp: 0.0,
                        sin_amp: 0.0,
                        sin_freq: 0.0,
                        sin_phase: 0.0,
                        beat: 1.4,
                        bass: 0.0,
                        mid: 0.0,
                    }),
                    scanlines: Some(0.03),
                    color_3way: None,
                    lut_id: None,
                    lut_strength: 1.0,
                },
            },
            LayerItemSpec {
                id: "music-grid".into(),
                start_sec: 0.0,
                end_sec: 4.0,
                enabled: true,
                kind: LayerKindSpec::Vector2D {
                    shape: Vector2DShapeSpec::Grid {
                        x: 80.0,
                        y: 72.0,
                        width: 1760.0,
                        height: 936.0,
                        cols: 8,
                        rows: 4,
                        color: ColorSpec::Rgba([0.16, 0.28, 0.42, 0.32]),
                    },
                },
            },
            LayerItemSpec {
                id: "music-glow".into(),
                start_sec: 0.0,
                end_sec: 4.0,
                enabled: true,
                kind: LayerKindSpec::Vector2D {
                    shape: Vector2DShapeSpec::RadialGlow {
                        cx: AnimScalar::Const(960.0),
                        cy: AnimScalar::Const(540.0),
                        inner_radius: AnimScalar::Const(30.0),
                        outer_radius: AnimScalar::Reactive {
                            base: 320.0,
                            ramp: 0.0,
                            sin_amp: 25.0,
                            sin_freq: 2.4,
                            sin_phase: 0.0,
                            beat: 180.0,
                            bass: 90.0,
                            mid: 0.0,
                        },
                        falloff_power: 2.2,
                        color: ColorSpec::Rgba([0.12, 0.68, 0.96, 0.65]),
                    },
                },
            },
            LayerItemSpec {
                id: "music-wave".into(),
                start_sec: 0.0,
                end_sec: 4.0,
                enabled: true,
                kind: LayerKindSpec::Vector2D {
                    shape: Vector2DShapeSpec::AudioWaveform {
                        x: 140.0,
                        y: 560.0,
                        width: 1640.0,
                        amplitude: 160.0,
                        thickness: 3.4,
                        start_color: cyan.clone(),
                        end_color: magenta.clone(),
                    },
                },
            },
            LayerItemSpec {
                id: "music-title".into(),
                start_sec: 0.0,
                end_sec: 4.0,
                enabled: true,
                kind: LayerKindSpec::Text2D {
                    text: "VMOTION // SYNTH DAW PV".into(),
                    x: AnimScalar::Const(160.0),
                    y: AnimScalar::Const(150.0),
                    width: 1600.0,
                    height: 110.0,
                    font_size: 72.0,
                    family: "sans".into(),
                    weight: 900,
                    align: "center".into(),
                    mode: "redaction_wipe".into(),
                    color: white.clone(),
                    accent_color: Some(cyan.clone()),
                    inner_fill: None,
                    progress: Some(AnimScalar::Keyframes {
                        keys: vec![
                            ScalarKey {
                                t: 0.0,
                                v: 0.0,
                                ease: EasingName::EaseOutExpo,
                            },
                            ScalarKey {
                                t: 0.75,
                                v: 1.0,
                                ease: EasingName::Linear,
                            },
                        ],
                    }),
                    blend: BlendMode::Alpha,
                    typo: EditorialTypoSpec::default(),
                },
            },
            LayerItemSpec {
                id: "music-hud-tc".into(),
                start_sec: 0.0,
                end_sec: 4.0,
                enabled: true,
                kind: LayerKindSpec::Text2D {
                    text: "BPM $BPM // TC $TIMECODE".into(),
                    x: AnimScalar::Const(160.0),
                    y: AnimScalar::Const(900.0),
                    width: 900.0,
                    height: 44.0,
                    font_size: 26.0,
                    family: "mono".into(),
                    weight: 700,
                    align: "left".into(),
                    mode: "standard".into(),
                    color: white,
                    accent_color: Some(magenta),
                    inner_fill: None,
                    progress: None,
                    blend: BlendMode::Alpha,
                    typo: EditorialTypoSpec::default(),
                },
            },
            LayerItemSpec {
                id: "music-timeline".into(),
                start_sec: 0.0,
                end_sec: 4.0,
                enabled: true,
                kind: LayerKindSpec::Vector2D {
                    shape: Vector2DShapeSpec::TimelineBar {
                        x: 140.0,
                        y: 966.0,
                        width: 1640.0,
                        height: 22.0,
                        accent: cyan,
                    },
                },
            },
        ],
    }
}

/// Generate a 3D showcase project featuring the rigged, GPU-skinned `starter_mecha_bot_model()`
/// (`"walk_and_wave"` animation clip, orbiting studio camera, 3-point lighting, and HUD overlay).
pub fn starter_model3d_showcase() -> ProjectSpec {
    let model = starter_mecha_bot_model();
    let white = ColorSpec::Rgba([0.96, 0.96, 0.98, 1.0]);
    let crimson = ColorSpec::Rgba([0.92, 0.08, 0.16, 1.0]);

    ProjectSpec {
        version: PROJECT_SCHEMA_VERSION,
        title: "VMOTION v2 // Rigged Model3D Showcase".to_owned(),
        width: 1920,
        height: 1080,
        fps_num: 60,
        fps_den: 1,
        duration_sec: 4.0,
        seed: 0x3D00_2026,
        audio: AudioSpec {
            bpm: 120.0,
            synth_cyber_pv: true,
            ..Default::default()
        },
        assets: AssetsSpec::default(),
        meshes: Vec::new(),
        tracks: vec![
            LayerItemSpec {
                id: "m3d-post".into(),
                start_sec: 0.0,
                end_sec: 4.0,
                enabled: true,
                kind: LayerKindSpec::PostFx {
                    clear_color: Some(ColorSpec::Rgba([0.014, 0.018, 0.028, 1.0])),
                    pv_stylize: Some(PvStylizeSettings {
                        film_grain: 0.012,
                        halation_strength: 0.20,
                        ..Default::default()
                    }),
                    bloom_intensity: Some(AnimScalar::Const(0.24)),
                    bloom_threshold: Some(1.25),
                    exposure: Some(AnimScalar::Const(1.08)),
                    vignette: Some(0.16),
                    chromatic_aberration_px: Some(AnimScalar::Const(0.2)),
                    scanlines: Some(0.0),
                    color_3way: None,
                    lut_id: None,
                    lut_strength: 1.0,
                },
            },
            LayerItemSpec {
                id: "m3d-cam".into(),
                start_sec: 0.0,
                end_sec: 4.0,
                enabled: true,
                kind: LayerKindSpec::Camera {
                    eye: AnimVec3([
                        AnimScalar::Reactive {
                            base: 0.0,
                            ramp: 0.0,
                            sin_amp: 2.2,
                            sin_freq: 0.75,
                            sin_phase: 0.4,
                            beat: 0.0,
                            bass: 0.0,
                            mid: 0.0,
                        },
                        AnimScalar::Const(1.55),
                        AnimScalar::Const(3.85),
                    ]),
                    target: AnimVec3::constant(0.0, 1.05, 0.0),
                    fov_y_deg: AnimScalar::Const(38.0),
                    roll_rad: AnimScalar::Const(0.0),
                    dof_aperture: AnimScalar::Const(0.0),
                    spring_shake: 0.0,
                },
            },
            LayerItemSpec {
                id: "m3d-hero".into(),
                start_sec: 0.0,
                end_sec: 4.0,
                enabled: true,
                kind: LayerKindSpec::Model3D {
                    model_id: None,
                    spec: Some(Box::new(model)),
                    clip: Some("walk_and_wave".into()),
                    time_offset_sec: 0.0,
                    position: AnimVec3::constant(0.0, 0.0, 0.0),
                    rotation: AnimVec3([
                        AnimScalar::Const(0.0),
                        AnimScalar::Reactive {
                            base: -0.25,
                            ramp: 0.25,
                            sin_amp: 0.0,
                            sin_freq: 0.0,
                            sin_phase: 0.0,
                            beat: 0.0,
                            bass: 0.0,
                            mid: 0.0,
                        },
                        AnimScalar::Const(0.0),
                    ]),
                    scale: AnimVec3::constant(1.0, 1.0, 1.0),
                    lights: vec![
                        LightSpec {
                            vector: [0.65, 0.90, 0.72],
                            color: white.clone(),
                            intensity: 2.4,
                            is_point: false,
                        },
                        LightSpec {
                            vector: [-1.8, 1.4, 1.6],
                            color: crimson.clone(),
                            intensity: 3.2,
                            is_point: true,
                        },
                    ],
                    ambient_sky: Some([0.28, 0.34, 0.44]),
                    ambient_ground: Some([0.08, 0.09, 0.12]),
                    fog_density: 0.04,
                    fog_color: ColorSpec::Rgba([0.014, 0.018, 0.028, 1.0]),
                    fog_start: 6.5,
                },
            },
            LayerItemSpec {
                id: "m3d-hud-title".into(),
                start_sec: 0.0,
                end_sec: 4.0,
                enabled: true,
                kind: LayerKindSpec::Text2D {
                    text: "UNIT-01 // GPU SKINNED MODEL3D".into(),
                    x: AnimScalar::Const(96.0),
                    y: AnimScalar::Const(78.0),
                    width: 1100.0,
                    height: 60.0,
                    font_size: 40.0,
                    family: "mono".into(),
                    weight: 800,
                    align: "left".into(),
                    mode: "standard".into(),
                    color: white,
                    accent_color: Some(crimson),
                    inner_fill: None,
                    progress: None,
                    blend: BlendMode::Alpha,
                    typo: EditorialTypoSpec::default(),
                },
            },
        ],
    }
}

/// Generate a Premiere/DaVinci-style multi-track NLE editing project (`LayerKindSpec::NleSequence`)
/// with media pool registration, V1 sequential clips + cross-dissolve + speed ramp, an `ADJ1`
/// GPU Curve/3-Way color adjustment layer, word-level karaoke subtitles, and chapter markers.
pub fn starter_nle_edit(clips: &[String]) -> ProjectSpec {
    let duration_sec = 4.0;
    let mut seq = NleSequenceSpec::new("VMOTION v2 // NLE Sequence", 1920, 1080, 60, 1);
    seq.bpm = Some(128.0);

    let mut v1 = VideoTrackSpec::new("V1", "Main Video");
    if !clips.is_empty() {
        let slice_dur = duration_sec / clips.len() as f64;
        for (idx, raw_path) in clips.iter().enumerate() {
            let media_id = format!("media_{idx:02}");
            let lower = raw_path.to_ascii_lowercase();
            let item = if lower.ends_with(".png")
                || lower.ends_with(".jpg")
                || lower.ends_with(".jpeg")
                || lower.ends_with(".webp")
                || lower.ends_with(".bmp")
            {
                MediaPoolItem::image(media_id.clone(), raw_path.clone())
            } else {
                let mut v = MediaPoolItem::video(media_id.clone(), raw_path.clone(), Some(slice_dur));
                v.has_audio = false;
                v
            };
            seq.media_pool.insert(media_id.clone(), item);

            let mut clip = NleVideoClip::new(
                format!("clip_{idx:02}"),
                media_id,
                idx as f64 * slice_dur,
                slice_dur,
            );
            if idx == 0 && !lower.ends_with(".png") && !lower.ends_with(".jpg") {
                clip.speed_ramp = vec![
                    SpeedKeyframe::linear(0.0, 1.0),
                    SpeedKeyframe::linear(slice_dur * 0.5, 1.35),
                    SpeedKeyframe::linear(slice_dur, 1.0),
                ];
            }
            if idx > 0 {
                clip.transition_in = Some(ClipTransition::new(
                    TransitionKind::CrossDissolve,
                    (slice_dur * 0.25).clamp(0.12, 0.45),
                ));
            }
            v1.clips.push(clip);
        }
    }
    seq.video_tracks.push(v1);

    // Adjustment layer with DaVinci 3-Way + gentle filmic S-curve LUT
    let mut adj_track = AdjustmentTrackSpec::new("ADJ1", "Filmic Look");
    let mut adj_clip = AdjustmentClipSpec::new("adj_grade_01", 0.0, duration_sec);
    adj_clip.grade = ColorGrade3Way {
        contrast: 1.06,
        saturation: 1.08,
        temperature: 0.04,
        ..Default::default()
    };
    adj_clip.curve_knots = Some(CurveKnotsSpec {
        luma: vec![[0.0, 0.0], [0.25, 0.21], [0.75, 0.79], [1.0, 1.0]],
        red: Vec::new(),
        green: Vec::new(),
        blue: Vec::new(),
    });
    adj_track.clips.push(adj_clip);
    seq.adjustment_tracks.push(adj_track);

    // Word-level karaoke subtitle track
    let mut sub_track = SubtitleTrackSpec::new("SUB1", "Karaoke Subtitles");
    sub_track.cues.push(SubtitleCueSpec {
        id: "cue_01".into(),
        start_sec: 0.2,
        end_sec: 2.0,
        text: "VMOTION MULTI-TRACK NLE".into(),
        words: vec![
            SubtitleWordSpec {
                start_sec: 0.2,
                end_sec: 0.8,
                text: "VMOTION".into(),
            },
            SubtitleWordSpec {
                start_sec: 0.8,
                end_sec: 1.4,
                text: "MULTI-TRACK".into(),
            },
            SubtitleWordSpec {
                start_sec: 1.4,
                end_sec: 2.0,
                text: "NLE".into(),
            },
        ],
        style: None,
    });
    sub_track.cues.push(SubtitleCueSpec {
        id: "cue_02".into(),
        start_sec: 2.1,
        end_sec: 3.8,
        text: "GPU CURVES · KEYER · FCPXML".into(),
        words: vec![
            SubtitleWordSpec {
                start_sec: 2.1,
                end_sec: 2.7,
                text: "GPU CURVES".into(),
            },
            SubtitleWordSpec {
                start_sec: 2.7,
                end_sec: 3.2,
                text: "KEYER".into(),
            },
            SubtitleWordSpec {
                start_sec: 3.2,
                end_sec: 3.8,
                text: "FCPXML".into(),
            },
        ],
        style: None,
    });
    seq.subtitle_tracks.push(sub_track);

    seq.markers.push(TimelineMarker::point("m_intro", 0.0, "Intro"));
    seq.markers.push(TimelineMarker::point("m_mid", 2.0, "Look Shift"));

    ProjectSpec {
        version: PROJECT_SCHEMA_VERSION,
        title: "VMOTION v2 // Multi-Track NLE Edit".to_owned(),
        width: 1920,
        height: 1080,
        fps_num: 60,
        fps_den: 1,
        duration_sec,
        seed: 0x0E1E_2026,
        audio: AudioSpec {
            bpm: 128.0,
            synth_cyber_pv: true,
            ..Default::default()
        },
        assets: AssetsSpec::default(),
        meshes: Vec::new(),
        tracks: vec![
            LayerItemSpec {
                id: "nle-post".into(),
                start_sec: 0.0,
                end_sec: duration_sec,
                enabled: true,
                kind: LayerKindSpec::PostFx {
                    clear_color: Some(ColorSpec::Rgba([0.015, 0.020, 0.032, 1.0])),
                    pv_stylize: None,
                    bloom_intensity: Some(AnimScalar::Const(0.16)),
                    bloom_threshold: Some(1.35),
                    exposure: None,
                    vignette: Some(0.14),
                    chromatic_aberration_px: Some(AnimScalar::Const(0.0)),
                    scanlines: Some(0.0),
                    color_3way: None,
                    lut_id: None,
                    lut_strength: 1.0,
                },
            },
            LayerItemSpec {
                id: "nle-main".into(),
                start_sec: 0.0,
                end_sec: duration_sec,
                enabled: true,
                kind: LayerKindSpec::NleSequence {
                    sequence_id: None,
                    spec: Some(Box::new(seq)),
                    time_offset_sec: 0.0,
                },
            },
        ],
    }
}
