//! Real Multi-MP4 AI Beat-Cut Video Editing & Kinetic PV Montage Showcase (`--scene edit`):
//!
//! Exercises the entire PV Production + AI Video Editing (NLE) bottom layer on real 1080p60 footage:
//! - Multi-clip frame-accurate MP4 decoding (`VideoClipDecoder`, LRU cache, zero-respawn sequential pipe)
//! - Audio beat-peak detection -> automatic beat-synced `EditTimeline::from_beat_cuts` ("卡点剪辑")
//! - Non-linear velocity `SpeedRamp` curves (`SpeedRamp::pv_beat_ramp`) + easing punch zoom
//! - All 6 linear-HDR GPU transitions (`WhipPan`, `ZoomPunch`, `HdrFlash`, `GlitchSplit`, `DiagonalWipe`, `CrossDissolve`)
//! - Adobe `.cube` 3D LUT (`Rgba16Float` hardware 3D texture) + DaVinci 3-Way Color Grading
//! - Per-character HarfBuzz CJK/English kinetic karaoke subtitles (`TextEngine::layout_karaoke_text`)
//! - `taffy` Flex/Grid NLE editorial HUD + live playhead cut-marker bar + C++20 audio waveform

use glam::Vec2;
use std::f32::consts::PI;
use std::path::{Path, PathBuf};
use taffy::prelude::{AlignItems, JustifyContent, Size, Style, length, percent};
use vmotion_assets::{
    FontFamily, LayoutNode, TextAlign, TextEngine, TextStyle, generate_cyber_teal_orange_lut,
    solve_layout,
};
use vmotion_core::{
    ActiveEditSlice, BlendMode, BloomSettings, Camera3D, ColorGrade3Way, DrawStream, Easing,
    EditTimeline, EvalContext, FramePlan, GradeSettings, HdrColor, ImageQuad2D, Lut3D,
    RoundedRect2D, SceneProducer, TransitionKind, TransitionSpec, WaterReflectionSettings,
};
use vmotion_media::VideoClipDecoder;

struct ClipSource {
    name: String,
    decoder: VideoClipDecoder,
}

/// Real multi-MP4 AI beat-cut montage & kinetic PV scene.
pub(crate) struct AiBeatEditMontageScene {
    clip_paths: Vec<PathBuf>,
    beat_times: Vec<f64>,
    sources: Vec<ClipSource>,
    timeline: EditTimeline,
    lut_3d: Lut3D,
    text_engine: TextEngine,
    total_duration_sec: f64,
    width: u32,
    height: u32,
}

impl AiBeatEditMontageScene {
    /// Discover the 4 real 1080p60 Vmotion v2 MP4 clips on disk (or accept explicit user paths).
    pub(crate) fn discover_default_clips() -> Vec<PathBuf> {
        let candidates = [
            "bench-out/execute-bench-1080p60.mp4",
            "bench-out-rt/rt-bench-1080p60.mp4",
            "bench-out-glass/glass-bench-1080p60.mp4",
            "bench-out-full/full-bench-1080p60.mp4",
            "v2/bench-out/execute-bench-1080p60.mp4",
            "v2/bench-out-rt/rt-bench-1080p60.mp4",
            "v2/bench-out-glass/glass-bench-1080p60.mp4",
            "v2/bench-out-full/full-bench-1080p60.mp4",
        ];
        let mut found = Vec::new();
        for c in candidates {
            let p = Path::new(c);
            if p.is_file() {
                // Avoid duplicates if both relative forms resolve to the same file
                if let Ok(canon) = p.canonicalize()
                    && !found.iter().any(|x: &PathBuf| x == &canon)
                {
                    found.push(canon);
                }
            }
        }
        found
    }

    /// Create a new AI beat-cut montage scene from source MP4 paths and detected beat cut timestamps.
    pub(crate) fn new(clip_paths: Vec<PathBuf>, beat_times: Vec<f64>, total_duration_sec: f64) -> Self {
        Self {
            clip_paths,
            beat_times,
            sources: Vec::new(),
            timeline: EditTimeline::default(),
            lut_3d: generate_cyber_teal_orange_lut(7001, 17, 0.42),
            text_engine: TextEngine::new(),
            total_duration_sec: total_duration_sec.max(1.0),
            width: 1920,
            height: 1080,
        }
    }

    /// Number of assembled NLE cuts on the beat timeline.
    pub(crate) fn cut_count(&self) -> usize {
        self.timeline.clips.len()
    }

    /// Names of loaded source MP4 clips.
    pub(crate) fn source_names(&self) -> Vec<String> {
        self.sources.iter().map(|s| s.name.clone()).collect()
    }
}

fn transition_label(kind: TransitionKind) -> &'static str {
    match kind {
        TransitionKind::CrossDissolve => "CROSS DISSOLVE",
        TransitionKind::HdrFlash => "HDR FLASH CUT",
        TransitionKind::WhipPan => "WHIP PAN BLUR",
        TransitionKind::ZoomPunch => "ZOOM PUNCH",
        TransitionKind::GlitchSplit => "GLITCH RGB SPLIT",
        TransitionKind::DiagonalWipe => "LASER WIPE",
    }
}

impl SceneProducer for AiBeatEditMontageScene {
    fn prepare(&mut self, duration_frames: u64, width: u32, height: u32) {
        self.width = width;
        self.height = height;
        let _ = duration_frames;

        self.sources.clear();
        let mut durations = Vec::new();
        for p in &self.clip_paths {
            if let Ok(dec) = VideoClipDecoder::open(p, Some((width, height))) {
                let dur = dec.metadata().duration_sec.max(1.0);
                let stem = p
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("clip")
                    .to_uppercase();
                durations.push(dur);
                self.sources.push(ClipSource {
                    name: stem,
                    decoder: dec,
                });
            }
        }

        self.timeline = EditTimeline::from_beat_cuts(
            &self.beat_times,
            self.total_duration_sec,
            self.sources.len(),
            &durations,
            0.34,
        );
    }

    fn evaluate(&self, ctx: &EvalContext<'_>) -> FramePlan {
        let w = ctx.clock.width as f32;
        let h = ctx.clock.height as f32;
        let ui_scale = (h / 1080.0).clamp(0.5, 2.2);
        let t_sec = ctx.clock.seconds();
        let beat_pulse = ctx.audio.summary[3];
        let bass = ctx.audio.bands_lo[1];

        let primary = HdrColor::new(0.16, 0.88, 1.0, 1.0);
        let secondary = HdrColor::new(1.0, 0.22, 0.46, 1.0);
        let gold = HdrColor::new(1.0, 0.78, 0.28, 1.0);

        let mut images = Vec::with_capacity(2);
        let mut image_quads = Vec::with_capacity(1);
        let mut transition: Option<TransitionSpec> = None;

        let mut active_cut_label = String::from("NO CLIP");
        let mut active_src_label = String::from("STANDBY");
        let mut active_fx_label = String::from("DIRECT CUT");
        let mut active_speed_label = String::from("1.00x");

        if !self.sources.is_empty()
            && let Some(slice) = self.timeline.resolve_at(t_sec)
        {
            match slice {
                ActiveEditSlice::Single {
                    clip,
                    source_time_sec,
                    clip_progress,
                } => {
                    let src = &self.sources[clip.source_index % self.sources.len()];
                    let img_id = 10_000 + clip.source_index as u64;
                    if let Ok(asset) = src.decoder.decode_at_seconds(img_id, source_time_sec) {
                        images.push(asset);
                        // Classic PV/AMV subtle entry ease-out punch + micro beat zoom
                        let entry_punch =
                            (1.0 - Easing::EaseOutExpo.sample((clip_progress * 4.5).min(1.0)))
                                * 0.055;
                        let zoom = 1.0 + entry_punch + beat_pulse * 0.018;
                        let qw = w * zoom;
                        let qh = h * zoom;
                        let qx = (w - qw) * 0.5;
                        let qy = (h - qh) * 0.5;
                        image_quads.push(ImageQuad2D::new(img_id, qx, qy, qw, qh).as_backdrop());
                    }
                    let local_t = (t_sec - clip.timeline_start).max(0.0);
                    let cur_speed = clip.speed.speed_at(local_t);
                    active_cut_label = clip.label.clone();
                    active_src_label = src.name.clone();
                    active_fx_label = if clip.speed.is_ramped() {
                        "VELOCITY RAMP".to_owned()
                    } else {
                        "BEAT LOCK".to_owned()
                    };
                    active_speed_label = format!("{cur_speed:.2}x");
                }
                ActiveEditSlice::Transition {
                    from,
                    from_source_time_sec,
                    to,
                    to_source_time_sec,
                    kind,
                    progress,
                } => {
                    let src_a = &self.sources[from.source_index % self.sources.len()];
                    let src_b = &self.sources[to.source_index % self.sources.len()];
                    let id_a = 10_000 + from.source_index as u64;
                    let id_b = 10_000 + to.source_index as u64;
                    let mut got_a = false;
                    let mut got_b = false;
                    if let Ok(a) = src_a.decoder.decode_at_seconds(id_a, from_source_time_sec) {
                        images.push(a);
                        got_a = true;
                    }
                    if id_b != id_a {
                        if let Ok(b) = src_b.decoder.decode_at_seconds(id_b, to_source_time_sec) {
                            images.push(b);
                            got_b = true;
                        }
                    } else {
                        got_b = got_a;
                    }
                    if got_a && got_b {
                        transition = Some(TransitionSpec {
                            kind,
                            progress: Easing::EaseInOutCubic.sample(progress),
                            intensity: 1.25 + beat_pulse * 0.35,
                            angle_rad: 0.38,
                            from_image_id: id_a,
                            to_image_id: id_b,
                        });
                    } else if got_a {
                        image_quads.push(ImageQuad2D::new(id_a, 0.0, 0.0, w, h).as_backdrop());
                    }
                    active_cut_label = format!("{} -> {}", from.label, to.label);
                    active_src_label = format!("{} -> {}", src_a.name, src_b.name);
                    active_fx_label = transition_label(kind).to_owned();
                    active_speed_label = format!("{:.0}%", progress * 100.0);
                }
            }
        }

        // Responsive NLE Editorial HUD via `taffy` Flex/Grid layout solver
        let pad = 28.0 * ui_scale;
        let hud_tree = LayoutNode::column(
            "root",
            0.0,
            pad,
            vec![
                LayoutNode::row(
                    "top-bar",
                    16.0 * ui_scale,
                    0.0,
                    vec![
                        LayoutNode::leaf(
                            "cut-badge",
                            Style {
                                size: Size {
                                    width: length(640.0 * ui_scale),
                                    height: length(68.0 * ui_scale),
                                },
                                ..Default::default()
                            },
                        ),
                        LayoutNode::leaf(
                            "top-spacer",
                            Style {
                                flex_grow: 1.0,
                                ..Default::default()
                            },
                        ),
                        LayoutNode::leaf(
                            "master-badge",
                            Style {
                                size: Size {
                                    width: length(340.0 * ui_scale),
                                    height: length(68.0 * ui_scale),
                                },
                                ..Default::default()
                            },
                        ),
                    ],
                )
                .with_style(|s| {
                    s.size.width = percent(1.0);
                    s.size.height = length(74.0 * ui_scale);
                    s.align_items = AlignItems::CENTER;
                }),
                LayoutNode::leaf(
                    "mid-spacer",
                    Style {
                        flex_grow: 1.0,
                        ..Default::default()
                    },
                ),
                LayoutNode::column(
                    "bottom-stage",
                    12.0 * ui_scale,
                    0.0,
                    vec![
                        LayoutNode::leaf(
                            "lyric-box",
                            Style {
                                size: Size {
                                    width: percent(0.78),
                                    height: length(96.0 * ui_scale),
                                },
                                ..Default::default()
                            },
                        ),
                        LayoutNode::leaf(
                            "timeline-bar",
                            Style {
                                size: Size {
                                    width: percent(0.92),
                                    height: length(26.0 * ui_scale),
                                },
                                ..Default::default()
                            },
                        ),
                    ],
                )
                .with_style(|s| {
                    s.size.width = percent(1.0);
                    s.align_items = AlignItems::CENTER;
                    s.justify_content = JustifyContent::END;
                }),
            ],
        )
        .with_style(|s| {
            s.size = Size {
                width: length(w),
                height: length(h),
            };
        });

        let rects = solve_layout(&hud_tree, w, h).unwrap_or_default();
        let cut_r = rects["cut-badge"];
        let master_r = rects["master-badge"];
        let lyric_r = rects["lyric-box"];
        let tl_r = rects["timeline-bar"];

        let mut cmd = DrawStream::with_byte_capacity(16 * 1024);

        // Sleek letterbox vignette framing bars (subtle cinema PV framing)
        let accent = if transition.is_some() {
            secondary
        } else {
            primary
        };

        // Top-left NLE cut & transition telemetry card
        cmd.rounded_rect(RoundedRect2D {
            x: cut_r.x,
            y: cut_r.y,
            width: cut_r.width,
            height: cut_r.height,
            radii: [14.0 * ui_scale; 4],
            fill: HdrColor::new(0.012, 0.016, 0.028, 0.78).to_array(),
            stroke: accent.emission(0.95).with_alpha(0.75).to_array(),
            stroke_width: 1.6 * ui_scale,
            feather_px: 1.0,
            blend: BlendMode::Alpha as u32,
            _pad: 0,
        });

        // Top-right mastering & 3D LUT badge
        cmd.rounded_rect(RoundedRect2D {
            x: master_r.x,
            y: master_r.y,
            width: master_r.width,
            height: master_r.height,
            radii: [14.0 * ui_scale; 4],
            fill: HdrColor::new(0.012, 0.016, 0.028, 0.78).to_array(),
            stroke: gold.emission(0.85).with_alpha(0.7).to_array(),
            stroke_width: 1.5 * ui_scale,
            feather_px: 1.0,
            blend: BlendMode::Alpha as u32,
            _pad: 0,
        });

        // Bottom kinetic karaoke lyric backdrop pill
        cmd.rounded_rect(RoundedRect2D {
            x: lyric_r.x,
            y: lyric_r.y,
            width: lyric_r.width,
            height: lyric_r.height,
            radii: [18.0 * ui_scale; 4],
            fill: HdrColor::new(0.008, 0.012, 0.024, 0.72).to_array(),
            stroke: accent.emission(0.75).with_alpha(0.58).to_array(),
            stroke_width: 1.4 * ui_scale,
            feather_px: 1.0,
            blend: BlendMode::Alpha as u32,
            _pad: 0,
        });

        // Live NLE Multi-Cut Timeline Scrubber Track at the very bottom!
        cmd.rounded_rect(RoundedRect2D {
            x: tl_r.x,
            y: tl_r.y,
            width: tl_r.width,
            height: tl_r.height,
            radii: [8.0 * ui_scale; 4],
            fill: HdrColor::new(0.012, 0.016, 0.026, 0.80).to_array(),
            stroke: HdrColor::new(0.35, 0.45, 0.65, 0.45).to_array(),
            stroke_width: 1.0 * ui_scale,
            feather_px: 1.0,
            blend: BlendMode::Alpha as u32,
            _pad: 0,
        });

        let total_d = self.total_duration_sec.max(0.1) as f32;
        let clip_palette = [
            HdrColor::new(0.14, 0.76, 0.96, 0.72),
            HdrColor::new(0.95, 0.24, 0.48, 0.72),
            HdrColor::new(0.24, 0.92, 0.68, 0.72),
            HdrColor::new(0.98, 0.70, 0.22, 0.72),
        ];
        for clip in &self.timeline.clips {
            let x0 = tl_r.x + (clip.timeline_start as f32 / total_d) * tl_r.width + 2.0 * ui_scale;
            let cw = ((clip.timeline_duration as f32 / total_d) * tl_r.width - 4.0 * ui_scale)
                .max(4.0 * ui_scale);
            let col = clip_palette[clip.source_index % clip_palette.len()];
            cmd.rounded_rect(RoundedRect2D {
                x: x0,
                y: tl_r.y + 4.0 * ui_scale,
                width: cw,
                height: tl_r.height - 8.0 * ui_scale,
                radii: [4.0 * ui_scale; 4],
                fill: col.to_array(),
                stroke: [0.0; 4],
                stroke_width: 0.0,
                feather_px: 0.8,
                blend: BlendMode::Alpha as u32,
                _pad: 0,
            });
        }
        // Bright glowing playhead needle across the NLE timeline bar
        let playhead_x = tl_r.x + (t_sec as f32 / total_d).clamp(0.0, 1.0) * tl_r.width;
        cmd.rounded_rect(RoundedRect2D {
            x: playhead_x - 2.0 * ui_scale,
            y: tl_r.y - 3.0 * ui_scale,
            width: 4.0 * ui_scale,
            height: tl_r.height + 6.0 * ui_scale,
            radii: [2.0 * ui_scale; 4],
            fill: HdrColor::new(2.2, 2.4, 2.6, 1.0).to_array(),
            stroke: [0.0; 4],
            stroke_width: 0.0,
            feather_px: 0.8,
            blend: BlendMode::Additive as u32,
            _pad: 0,
        });

        // C++20 Bezier audio oscilloscope ribbon right above the timeline bar
        let osc_n = 96usize;
        let mut osc_pts = Vec::with_capacity(osc_n);
        for i in 0..osc_n {
            let u = i as f32 / (osc_n - 1) as f32;
            let wf = ctx.audio.waveform[(i * 5).min(511)];
            let env_w = (u * PI).sin().max(0.0).powf(0.6);
            osc_pts.push(Vec2::new(
                lyric_r.x + 28.0 * ui_scale + u * (lyric_r.width - 56.0 * ui_scale),
                lyric_r.y + lyric_r.height - 10.0 * ui_scale + wf * 18.0 * ui_scale * env_w,
            ));
        }
        cmd.polyline(
            &osc_pts,
            2.2 * ui_scale,
            1.2 * ui_scale,
            primary.emission(1.45).with_alpha(0.82),
            secondary.emission(1.45).with_alpha(0.82),
            BlendMode::Additive,
            false,
        );

        // Shape HarfBuzz CJK/English HUD + Per-Character Karaoke Lyrics into GPU Glyph Atlas
        let mut glyph_bitmaps = Vec::new();
        let mut text_glyphs = Vec::new();

        let hud_title_style = TextStyle {
            font_size: 21.0 * ui_scale,
            line_height: 28.0 * ui_scale,
            family: FontFamily::SansSerif,
            weight: 700,
            align: TextAlign::Left,
            color: HdrColor::new(1.18, 1.24, 1.32, 1.0),
            shadow: Some((1.2 * ui_scale, 1.6 * ui_scale, HdrColor::new(0.0, 0.0, 0.0, 0.85))),
            glow: Some((accent.emission(0.55), 1.4 * ui_scale)),
            blend: BlendMode::Alpha,
        };
        let hud_line1 = format!(
            "AI 卡点剪辑 · {}  |  {}",
            active_cut_label, active_fx_label
        );
        self.text_engine.layout_text(
            &hud_line1,
            cut_r.x + 16.0 * ui_scale,
            cut_r.y + 8.0 * ui_scale,
            cut_r.width - 32.0 * ui_scale,
            32.0 * ui_scale,
            &hud_title_style,
            &mut glyph_bitmaps,
            &mut text_glyphs,
        );

        let hud_sub_style = TextStyle {
            font_size: 13.5 * ui_scale,
            line_height: 19.0 * ui_scale,
            family: FontFamily::Monospace,
            weight: 500,
            align: TextAlign::Left,
            color: primary.emission(1.05).with_alpha(0.92),
            shadow: Some((1.0 * ui_scale, 1.2 * ui_scale, HdrColor::new(0.0, 0.0, 0.0, 0.8))),
            glow: None,
            blend: BlendMode::Alpha,
        };
        let hud_line2 = format!("SRC: {}  |  SPEED: {}", active_src_label, active_speed_label);
        self.text_engine.layout_text(
            &hud_line2,
            cut_r.x + 16.0 * ui_scale,
            cut_r.y + 39.0 * ui_scale,
            cut_r.width - 32.0 * ui_scale,
            24.0 * ui_scale,
            &hud_sub_style,
            &mut glyph_bitmaps,
            &mut text_glyphs,
        );

        let master_style = TextStyle {
            font_size: 15.0 * ui_scale,
            line_height: 22.0 * ui_scale,
            family: FontFamily::Monospace,
            weight: 700,
            align: TextAlign::Right,
            color: gold.emission(1.15),
            shadow: Some((1.0 * ui_scale, 1.4 * ui_scale, HdrColor::new(0.0, 0.0, 0.0, 0.85))),
            glow: None,
            blend: BlendMode::Alpha,
        };
        let tc = format!(
            "TC {:02}:{:05.2} / {:02}:{:05.2}\n-14 LUFS · 3D LUT 17³",
            (t_sec as u32) / 60,
            t_sec % 60.0,
            (self.total_duration_sec as u32) / 60,
            self.total_duration_sec % 60.0
        );
        self.text_engine.layout_text(
            &tc,
            master_r.x + 14.0 * ui_scale,
            master_r.y + 11.0 * ui_scale,
            master_r.width - 28.0 * ui_scale,
            52.0 * ui_scale,
            &master_style,
            &mut glyph_bitmaps,
            &mut text_glyphs,
        );

        // Per-character animated PV Karaoke Subtitle Sweep!
        let (lyric_text, lyric_prog): (&str, f32) = match ctx.lyric.as_ref() {
            Some(l) if !l.text.is_empty() => (l.text.as_str(), l.progress),
            _ => (
                "VMOTION v2 · 节奏卡点与全链路 PV 剪辑引擎",
                (t_sec as f32 / total_d).fract(),
            ),
        };
        let karaoke_style = TextStyle {
            font_size: 38.0 * ui_scale,
            line_height: 48.0 * ui_scale,
            family: FontFamily::SansSerif,
            weight: 800,
            align: TextAlign::Center,
            color: HdrColor::new(0.75, 0.82, 0.92, 0.86),
            shadow: Some((2.0 * ui_scale, 3.0 * ui_scale, HdrColor::new(0.0, 0.0, 0.0, 0.92))),
            glow: Some((accent.emission(1.05), 2.4 * ui_scale)),
            blend: BlendMode::Alpha,
        };
        let active_karaoke_col = HdrColor::new(
            1.45 + beat_pulse * 0.45,
            1.75 + beat_pulse * 0.35,
            2.10,
            1.0,
        );
        self.text_engine.layout_karaoke_text(
            lyric_text,
            lyric_r.x + 24.0 * ui_scale,
            lyric_r.y + 18.0 * ui_scale,
            lyric_r.width - 48.0 * ui_scale,
            64.0 * ui_scale,
            &karaoke_style,
            lyric_prog,
            active_karaoke_col,
            (9.0 + bass * 6.0) * ui_scale,
            &mut glyph_bitmaps,
            &mut text_glyphs,
        );

        FramePlan {
            camera: Camera3D::default(),
            clear_color: HdrColor::new(0.006, 0.008, 0.015, 1.0),
            sub_scenes: Vec::new(),
            main_commands: cmd,
            images,
            image_quads,
            transition,
            glyph_bitmaps,
            text_glyphs,
            ray_trace: None,
            custom_shaders: Vec::new(),
            bloom: BloomSettings {
                enabled: true,
                threshold: 1.18,
                soft_knee: 0.45,
                intensity: 0.38 + beat_pulse * 0.14,
                mip_levels: 4,
            },
            water: WaterReflectionSettings {
                enabled: false,
                ..Default::default()
            },
            grade: GradeSettings {
                exposure: 1.02 + beat_pulse * 0.03,
                tonemap: 2, // ACES Filmic
                scanlines: 0.0,
                chromatic_aberration_px: 0.45 + beat_pulse * 1.1,
                vignette: 0.24,
                color_3way: ColorGrade3Way {
                    lift: [-0.005, 0.0, 0.012],
                    gamma: [1.0, 1.01, 1.0],
                    gain: [1.04, 1.01, 0.98],
                    contrast: 1.06,
                    saturation: 1.12 + beat_pulse * 0.06,
                    temperature: 0.04,
                    tint: 0.0,
                },
                lut_3d: Some(self.lut_3d.clone()),
            },
            ..Default::default()
        }
    }
}
