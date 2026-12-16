//! Vmotion v2 bottom-layer benchmark CLI:
//! Supports BOTH:
//!   - `--scene execute` : 60k-particle + 1200-Bezier + 6 Sub-Scene RTT + Custom WGSL PV benchmark
//!   - `--scene rt`      : Hardware Ray-Traced Cyber-Gothic Crystal Cathedral (`BLAS`/`TLAS` + `ray_query` path tracer + A-Trous denoiser + depth-aware 3D particles)
//!   - `--scene glass`   : Cinema Path-Traced Optical Glass & Caustics Gallery (MIS softboxes, thick crystal chalice, cut diamond, Cauchy prism dispersion, frosted GGX glass, colored caustics)
//!   - `--scene full`    : All-Pillars Showcase (DXR Path Tracing + Optical Glass + glTF .glb + 360° HDRI IBL + Volumetric God Rays + Thin-Lens Bokeh DoF + 3D Particles + taffy HUD + HarfBuzz CJK/Latin HDR Text + Rounded Image)
//!   - `--scene edit`    : Real Multi-MP4 AI Beat-Cut Video Editing & Kinetic PV Montage
//!   - `--scene antibody`: Swiss-Tech / Endfield-Inspired 6-Shot Industrial PV (ClayMatte 3D Displaced Crater, 3D-Tracked HUD, Quadtree Mosaic, Matte-Breakout 3D Canisters, Redaction Wipe Text, Radial Motion Blur, Halftone)
//!
//! Measures BOTH:
//!   1. Pure GPU pipelined rendering throughput (live Swapchain preview ceiling, zero readback)
//!   2. Full end-to-end zero-alloc GPU NV12 Compute + NVENC MP4 + AAC audio mux throughput
//!
//! Also generates contact sheets, hero PNGs, and verifies strict zero-diff determinism.

mod scene_antibody;
mod scene_edit;
mod scene_execute;
mod scene_full;
mod scene_glass;
mod scene_rt;

use scene_antibody::AntibodyIndustrialPvScene;
use scene_edit::AiBeatEditMontageScene;
use scene_execute::ExecutePvScene;
use scene_full::FullEngineShowcaseScene;
use scene_glass::PathTracedGlassGalleryScene;
use scene_rt::RayTracedCathedralScene;
use serde::Serialize;
use std::path::PathBuf;
use std::time::Instant;
use vmotion_audio::{AudioClip, AudioMixer, AudioTimeline, AudioTrack, LyricsTrack};
use vmotion_core::{BeatClock, FrameClock, FrameSink, Rational, SceneProducer};
use vmotion_gpu::{AdapterReport, GpuPreference, GpuRenderer};
use vmotion_media::{
    ContactSheetSink, EncodeReport, EncodeSpeed, HardwareVideoEncoder, VideoCodec,
    VideoEncodeConfig, detect_scene_cuts, write_png,
};
use vmotion_native_cpp::{cpu_caps, diff_rgba8};

#[derive(Serialize)]
struct BenchReport {
    scene: String,
    adapter: AdapterReport,
    cpp_abi_version: u32,
    cpp_avx2: bool,
    cpp_f16c: bool,
    resolution: String,
    fps: f64,
    total_frames: u64,
    rt_spp: Option<u32>,
    rt_bounces: Option<u32>,
    rt_scale: Option<f32>,
    rt_denoise: Option<String>,
    rt_blas_builds: u64,
    glyph_atlas_uploads: u64,
    edit_source_clips: Option<usize>,
    edit_beat_cuts: Option<usize>,
    edit_detected_output_cuts: Option<usize>,
    audio_pre_lufs: Option<f32>,
    audio_post_lufs: Option<f32>,
    audio_true_peak: Option<f32>,
    particle_count: usize,
    hair_strands: usize,
    gpu_preview_wall_seconds: f64,
    gpu_preview_fps: f64,
    end_to_end_wall_seconds: f64,
    end_to_end_fps: f64,
    avg_submit_ms: f64,
    p95_submit_ms: f64,
    avg_ribbon_vertices: usize,
    gpu_pool_allocations: u64,
    determinism_max_diff: u32,
    encode: EncodeReport,
    contact_sheet: String,
}

fn parse_arg<T: std::str::FromStr>(args: &[String], flag: &str, default: T) -> T {
    args.windows(2)
        .find(|w| w[0] == flag)
        .and_then(|w| w[1].parse().ok())
        .unwrap_or(default)
}

enum BenchScene {
    Execute(ExecutePvScene),
    RayTrace(RayTracedCathedralScene),
    Glass(PathTracedGlassGalleryScene),
    Full(Box<FullEngineShowcaseScene>),
    Edit(Box<AiBeatEditMontageScene>),
    Antibody(Box<AntibodyIndustrialPvScene>),
}

impl SceneProducer for BenchScene {
    fn prepare(&mut self, duration_frames: u64, width: u32, height: u32) {
        match self {
            Self::Execute(s) => s.prepare(duration_frames, width, height),
            Self::RayTrace(s) => s.prepare(duration_frames, width, height),
            Self::Glass(s) => s.prepare(duration_frames, width, height),
            Self::Full(s) => s.prepare(duration_frames, width, height),
            Self::Edit(s) => s.prepare(duration_frames, width, height),
            Self::Antibody(s) => s.prepare(duration_frames, width, height),
        }
    }

    fn evaluate(&self, ctx: &vmotion_core::EvalContext<'_>) -> vmotion_core::FramePlan {
        match self {
            Self::Execute(s) => s.evaluate(ctx),
            Self::RayTrace(s) => s.evaluate(ctx),
            Self::Glass(s) => s.evaluate(ctx),
            Self::Full(s) => s.evaluate(ctx),
            Self::Edit(s) => s.evaluate(ctx),
            Self::Antibody(s) => s.evaluate(ctx),
        }
    }
}

/// Synthesize a crisp voiceover/vocal-range harmonic proxy clip so `AudioMixer` exercises
/// real sidechain auto-ducking (-7 dB on BGM during spoken/vocal phrases) and -14 LUFS mastering!
fn synthesize_vocal_phrase(duration_sec: f64, sample_rate: u32, base_hz: f32) -> AudioTrack {
    let frames = (duration_sec * f64::from(sample_rate)).round() as usize;
    let mut samples = Vec::with_capacity(frames * 2);
    for i in 0..frames {
        let t = i as f32 / sample_rate as f32;
        let syllable = (t * 6.5 * std::f32::consts::TAU).sin().abs().powf(0.6);
        let env = (t / 0.04).min(1.0) * ((duration_sec as f32 - t) / 0.06).clamp(0.0, 1.0);
        let vib = (t * 5.2 * std::f32::consts::TAU).sin() * 3.0;
        let f = base_hz + vib;
        let tone = (t * f * std::f32::consts::TAU).sin() * 0.55
            + (t * f * 2.0 * std::f32::consts::TAU).sin() * 0.25
            + (t * f * 3.0 * std::f32::consts::TAU).sin() * 0.12;
        let v = tone * (0.28 + 0.72 * syllable) * env * 0.42;
        samples.push(v);
        samples.push(v);
    }
    AudioTrack {
        sample_rate,
        channels: 2,
        samples,
    }
}

fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let args: Vec<String> = std::env::args().collect();
    let scene_name: String = parse_arg(&args, "--scene", "execute".to_owned());
    let width: u32 = parse_arg(&args, "--width", 1920);
    let height: u32 = parse_arg(&args, "--height", 1080);
    let fps_num: u32 = parse_arg(&args, "--fps", 60);
    let seconds: f64 = parse_arg(&args, "--seconds", 6.0);
    let particles: usize = parse_arg(
        &args,
        "--particles",
        if scene_name == "rt" {
            16_000
        } else if scene_name == "full" {
            12_000
        } else if scene_name == "glass" || scene_name == "edit" || scene_name == "antibody" {
            0
        } else {
            60_000
        },
    );
    let clips_arg: String = parse_arg(&args, "--clips", String::new());
    let hair_strands: usize = parse_arg(&args, "--hair", 1_200);
    let spp: u32 = parse_arg(&args, "--spp", 2);
    let bounces: u32 = parse_arg(
        &args,
        "--bounces",
        if scene_name == "glass" || scene_name == "full" {
            10
        } else {
            6
        },
    );
    let rt_scale: f32 = parse_arg(&args, "--rt-scale", 1.0);
    let denoise_str: String = parse_arg(
        &args,
        "--denoise",
        if scene_name == "glass" || scene_name == "full" {
            "svgf".to_owned()
        } else {
            "atrous".to_owned()
        },
    );
    let denoise = denoise_str != "off" && denoise_str != "false" && denoise_str != "0";
    let still_spp: u32 = parse_arg(&args, "--still-spp", 0);
    let speed_str: String = parse_arg(&args, "--speed", "fast".to_owned());
    let out_dir = PathBuf::from(parse_arg(&args, "--out", "bench-out".to_owned()));

    let speed = match speed_str.as_str() {
        "balanced" => EncodeSpeed::Balanced,
        "quality" => EncodeSpeed::Quality,
        _ => EncodeSpeed::Fast,
    };

    std::fs::create_dir_all(&out_dir)?;

    let fps = Rational::new(fps_num, 1)?;
    let total_frames = (seconds * fps.as_f64()).round() as u64;
    let caps = cpu_caps();

    println!(
        "[vmotion-v2] Scene={} | C++20 ABI v{} | AVX2={} F16C={} FMA={}",
        scene_name,
        caps.abi_version,
        caps.has_avx2 != 0,
        caps.has_f16c != 0,
        caps.has_fma != 0
    );

    // 1. Synthesize / Multi-Track Mix & FFT-analyze synchronized electronic soundtrack
    let audio_t0 = Instant::now();
    let bpm = 132.0;
    let base_bgm = AudioTrack::synthesize_cyber_pv(seconds, bpm, 48_000);
    let (track, loudness_report) = if scene_name == "edit" {
        let mut mixer = AudioMixer::new(48_000);
        mixer.voiceover_duck_db = -7.0;
        mixer.target_lufs = Some(-14.0);
        mixer.add_clip(AudioClip::new(base_bgm, 0.0).with_fades(0.05, 0.25));
        mixer.add_clip(
            AudioClip::new(synthesize_vocal_phrase(1.4, 48_000, 330.0), 0.75)
                .with_gain_db(-1.5)
                .with_fades(0.06, 0.12)
                .as_voiceover(),
        );
        mixer.add_clip(
            AudioClip::new(synthesize_vocal_phrase(1.5, 48_000, 392.0), 3.30)
                .with_gain_db(-1.5)
                .with_fades(0.06, 0.14)
                .as_voiceover(),
        );
        let (mixed, rep) = mixer.mix_down(seconds);
        println!(
            "[vmotion-v2] AudioMixer multi-track mixdown (BGM + 2x ducked VO): pre={:.1} LUFS -> post={:.1} LUFS (gain={:+.1} dB, peak={:.3})",
            rep.pre_lufs, rep.post_lufs, rep.applied_gain_db, rep.true_peak
        );
        (mixed, Some(rep))
    } else {
        (base_bgm, None)
    };
    let wav_path = out_dir.join("soundtrack.wav");
    track.write_wav_16bit(&wav_path)?;
    let beat_clock = BeatClock::new(bpm, 0.0, 4)?;
    let audio_timeline = AudioTimeline::analyze(&track, fps, total_frames, Some(beat_clock));
    let lyrics = if scene_name == "edit" {
        LyricsTrack::parse_lrc(
            "[00:00.15] AI 自动节奏卡点 · 毫秒级音画同步剪辑\n\
             [00:01.65] 变速曲线 SpeedRamp + 六大 HDR GPU 转场\n\
             [00:03.20] 多轨旁白闪避 -14 LUFS · 3D LUT 电影调色\n\
             [00:04.65] VMOTION v2 · NEXT-GEN PV & AI EDITING ENGINE\n",
            seconds,
        )
    } else {
        LyricsTrack::parse_lrc(
            "[00:00.20] Switch on the power line\n\
             [00:01.80] Remember to put on protection\n\
             [00:03.30] Lay down your pieces and let's begin\n\
             [00:04.80] EXECUTION\n",
            seconds,
        )
    };
    println!(
        "[vmotion-v2] Audio synthesized + 2048pt FFT analyzed ({} frames) in {:.1} ms",
        audio_timeline.len(),
        audio_t0.elapsed().as_secs_f64() * 1000.0
    );

    // 2. Initialize GPU renderer & prepare deterministic scene
    let mut renderer = GpuRenderer::new(GpuPreference::HighPerformance)?;
    println!(
        "[vmotion-v2] GPU: {} ({}, {}, RT={})",
        renderer.ctx.report.name,
        renderer.ctx.report.backend,
        renderer.ctx.report.device_type,
        renderer.ctx.report.supports_ray_query
    );

    let is_rt = scene_name == "rt" || scene_name == "glass" || scene_name == "full";
    let is_edit = scene_name == "edit";
    let is_antibody = scene_name == "antibody";
    let mut scene = if is_antibody {
        BenchScene::Antibody(Box::new(AntibodyIndustrialPvScene::new()))
    } else if is_edit {
        let clip_paths: Vec<PathBuf> = if !clips_arg.trim().is_empty() {
            clips_arg
                .split(',')
                .map(|s| PathBuf::from(s.trim()))
                .filter(|p| p.is_file())
                .collect()
        } else {
            AiBeatEditMontageScene::discover_default_clips()
        };
        if clip_paths.is_empty() {
            return Err("no source MP4 clips found for `--scene edit`; pass `--clips a.mp4,b.mp4` or run execute/rt/glass/full first".into());
        }
        let peaks = audio_timeline.detect_beat_peaks(0.58, 0.28);
        let beat_times: Vec<f64> = peaks.iter().map(|p| p.seconds).collect();
        println!(
            "[vmotion-v2] AI Beat-Cut Engine: {} source MP4 clips, {} detected beat peaks",
            clip_paths.len(),
            beat_times.len()
        );
        BenchScene::Edit(Box::new(AiBeatEditMontageScene::new(
            clip_paths, beat_times, seconds,
        )))
    } else if scene_name == "full" {
        BenchScene::Full(Box::new(FullEngineShowcaseScene::new(
            spp,
            bounces,
            rt_scale,
            denoise_str.clone(),
            particles,
        )))
    } else if scene_name == "glass" {
        BenchScene::Glass(PathTracedGlassGalleryScene::new(
            spp,
            bounces,
            rt_scale,
            denoise_str.clone(),
        ))
    } else if scene_name == "rt" {
        BenchScene::RayTrace(RayTracedCathedralScene::new(
            spp, bounces, rt_scale, denoise, particles,
        ))
    } else {
        BenchScene::Execute(ExecutePvScene::new(particles, hair_strands))
    };
    scene.prepare(total_frames, width, height);
    let (edit_source_clips, edit_beat_cuts) = match &scene {
        BenchScene::Edit(s) => {
            println!(
                "[vmotion-v2] Assembled {} beat-synced cuts from sources: {:?}",
                s.cut_count(),
                s.source_names()
            );
            (Some(s.source_names().len()), Some(s.cut_count()))
        }
        _ => (None, None),
    };

    let base_clock = FrameClock::new(0, total_frames, fps, width, height, 0x2026_6300)?;

    // Optional cinema high-SPP unbiased hero render (`--still-spp 32`)
    if still_spp > 0 && is_rt {
        let hero_f = total_frames / 3;
        let clk = base_clock.at_frame(hero_f);
        let audio = *audio_timeline.frame_at(hero_f);
        let mut plan = scene.evaluate(&vmotion_core::EvalContext {
            clock: clk,
            audio: &audio,
            lyric: lyrics.at_seconds(clk.seconds()),
        });
        if let Some(rt) = plan.ray_trace.as_mut() {
            rt.spp = still_spp.clamp(1, 256);
            rt.max_bounces = bounces.clamp(10, 12);
            rt.denoise = vmotion_core::RtDenoiseMode::Off;
        }
        let t_still = Instant::now();
        let still = renderer.render_frame(clk, &audio, &plan)?;
        let ms = t_still.elapsed().as_secs_f64() * 1000.0;
        let path = out_dir.join(format!("hero-unbiased-{still_spp}spp.png"));
        write_png(&path, still.width, still.height, &still.rgba8)?;
        println!(
            "[vmotion-v2] Cinema unbiased {}x{} ({} SPP x {} bounces, denoise=Off) rendered in {:.1} ms -> {}",
            still.width,
            still.height,
            still_spp,
            bounces.clamp(10, 12),
            ms,
            path.display()
        );
    }

    // 3. Render 12-frame visual contact sheet + 2 hero PNGs + strict determinism check
    let sheet_path = out_dir.join("contact-sheet.png");
    let mut sheet = Box::new(ContactSheetSink::new(&sheet_path, 4, 480, 270));
    let sample_count = 12u64;
    for i in 0..sample_count {
        let f = ((i * (total_frames.saturating_sub(1))) / (sample_count - 1).max(1))
            .min(total_frames.saturating_sub(1));
        let clk = base_clock.at_frame(f);
        let audio = *audio_timeline.frame_at(f);
        let lyric = lyrics.at_seconds(clk.seconds());
        let plan = scene.evaluate(&vmotion_core::EvalContext {
            clock: clk,
            audio: &audio,
            lyric,
        });
        if (i == 3 || i == 8) && is_rt && denoise_str == "svgf" {
            // Prime 6 consecutive SVGF temporal frames so hero PNG matches real video steady-state quality
            let warm_start = f.saturating_sub(6);
            for wf in warm_start..f {
                let wclk = base_clock.at_frame(wf);
                let waud = *audio_timeline.frame_at(wf);
                let wplan = scene.evaluate(&vmotion_core::EvalContext {
                    clock: wclk,
                    audio: &waud,
                    lyric: lyrics.at_seconds(wclk.seconds()),
                });
                let _ = renderer.render_frame(wclk, &waud, &wplan)?;
            }
        }
        let rendered = renderer.render_frame(clk, &audio, &plan)?;
        let hero1_idx = if is_antibody { 2 } else { 3 };
        let hero2_idx = if is_antibody || is_edit { 5 } else { 8 };
        if i == hero1_idx {
            write_png(
                out_dir.join("hero-01.png"),
                rendered.width,
                rendered.height,
                &rendered.rgba8,
            )?;
        } else if i == hero2_idx {
            write_png(
                out_dir.join("hero-02.png"),
                rendered.width,
                rendered.height,
                &rendered.rgba8,
            )?;
        } else if is_antibody && i == 9 {
            write_png(
                out_dir.join("hero-03.png"),
                rendered.width,
                rendered.height,
                &rendered.rgba8,
            )?;
        }
        sheet.push_frame(rendered)?;
    }
    sheet.finish()?;

    // Determinism check (exact bit-for-bit parity)
    let check_frame = (total_frames * 2) / 3;
    let check_clk = base_clock.at_frame(check_frame);
    let check_audio = *audio_timeline.frame_at(check_frame);
    let check_plan = scene.evaluate(&vmotion_core::EvalContext {
        clock: check_clk,
        audio: &check_audio,
        lyric: lyrics.at_seconds(check_clk.seconds()),
    });
    let det_a = renderer.render_frame(check_clk, &check_audio, &check_plan)?;
    let det_b = renderer.render_frame(check_clk, &check_audio, &check_plan)?;
    let det_diff = diff_rgba8(&det_a.rgba8, &det_b.rgba8)?;
    assert_eq!(det_diff.max_channel_diff, 0);

    // 4. Benchmark A: Pure GPU Pipelined Render Ceiling (Live Preview Swapchain Speed, No Readback)
    let gpu_t0 = Instant::now();
    let _gpu_profiles = renderer.benchmark_gpu_only_pipelined(
        base_clock,
        0,
        total_frames,
        &scene,
        |f| *audio_timeline.frame_at(f),
        |sec| lyrics.at_seconds(sec),
    )?;
    let gpu_preview_wall = gpu_t0.elapsed().as_secs_f64();
    let gpu_preview_fps = total_frames as f64 / gpu_preview_wall.max(1e-6);
    println!(
        "[vmotion-v2] Pure GPU Render Ceiling ({}x{}): {:.1} FPS ({} frames in {:.3}s)",
        width, height, gpu_preview_fps, total_frames, gpu_preview_wall
    );

    // 5. Benchmark B: Full End-to-End GPU NV12 Compute + Zero-Alloc Ring + NVENC MP4 + Audio Mux!
    let mp4_path = out_dir.join(format!("{scene_name}-bench-{height}p{fps_num}.mp4"));
    let mut encoder = HardwareVideoEncoder::start(VideoEncodeConfig {
        output_path: mp4_path.clone(),
        width,
        height,
        fps,
        codec: VideoCodec::AutoH264,
        speed,
        bitrate_kbps: if width >= 3840 { 45_000 } else { 20_000 },
        audio_path: Some(wav_path),
    })?;
    let recycle_rx = encoder.recycle_receiver().clone();
    println!(
        "[vmotion-v2] Streaming GPU-NV12 {} frames ({}x{} @ {}fps) -> {} ({speed_str}, hw={})...",
        total_frames,
        width,
        height,
        fps_num,
        encoder.encoder_name(),
        encoder.is_hardware()
    );

    let bench_start = Instant::now();
    let profiles = renderer.render_sequence_nv12_pipelined(
        base_clock,
        0,
        total_frames,
        &scene,
        |f| *audio_timeline.frame_at(f),
        |sec| lyrics.at_seconds(sec),
        &mut encoder,
        &recycle_rx,
    )?;
    let encode_report = encoder.finish_with_report()?;
    let end_to_end_wall = bench_start.elapsed().as_secs_f64();
    let end_to_end_fps = total_frames as f64 / end_to_end_wall.max(1e-6);

    let edit_detected_output_cuts = if is_edit {
        let detected = detect_scene_cuts(&mp4_path, 15.0, 0.14)?;
        println!(
            "[vmotion-v2] C++20 Scene-Cut Verification on exported MP4: {} transitions/cuts detected",
            detected.len()
        );
        Some(detected.len())
    } else {
        None
    };

    let mut frame_ms: Vec<f64> = profiles
        .iter()
        .map(|p| p.total_micros as f64 / 1000.0)
        .collect();
    frame_ms.sort_by(|a, b| a.total_cmp(b));
    let avg_submit_ms = frame_ms.iter().sum::<f64>() / frame_ms.len().max(1) as f64;
    let p95_submit_ms = frame_ms
        .get((frame_ms.len() * 95) / 100)
        .copied()
        .unwrap_or(avg_submit_ms);
    let avg_ribbon_vertices = profiles.iter().map(|p| p.ribbon_vertices).sum::<usize>()
        / profiles.len().max(1);

    let report = BenchReport {
        scene: scene_name,
        adapter: renderer.ctx.report.clone(),
        cpp_abi_version: caps.abi_version,
        cpp_avx2: caps.has_avx2 != 0,
        cpp_f16c: caps.has_f16c != 0,
        resolution: format!("{width}x{height}"),
        fps: fps.as_f64(),
        total_frames,
        rt_spp: is_rt.then_some(spp),
        rt_bounces: is_rt.then_some(bounces),
        rt_scale: is_rt.then_some(rt_scale),
        rt_denoise: is_rt.then_some(denoise_str),
        rt_blas_builds: renderer.rt_blas_builds(),
        glyph_atlas_uploads: renderer.glyph_atlas_uploads(),
        edit_source_clips,
        edit_beat_cuts,
        edit_detected_output_cuts,
        audio_pre_lufs: loudness_report.map(|r| (r.pre_lufs * 10.0).round() / 10.0),
        audio_post_lufs: loudness_report.map(|r| (r.post_lufs * 10.0).round() / 10.0),
        audio_true_peak: loudness_report.map(|r| (r.true_peak * 1000.0).round() / 1000.0),
        particle_count: particles,
        hair_strands: if is_rt || is_edit || is_antibody { 0 } else { hair_strands },
        gpu_preview_wall_seconds: (gpu_preview_wall * 1000.0).round() / 1000.0,
        gpu_preview_fps: (gpu_preview_fps * 10.0).round() / 10.0,
        end_to_end_wall_seconds: (end_to_end_wall * 1000.0).round() / 1000.0,
        end_to_end_fps: (end_to_end_fps * 10.0).round() / 10.0,
        avg_submit_ms: (avg_submit_ms * 100.0).round() / 100.0,
        p95_submit_ms: (p95_submit_ms * 100.0).round() / 100.0,
        avg_ribbon_vertices,
        gpu_pool_allocations: renderer.pool_allocations(),
        determinism_max_diff: det_diff.max_channel_diff,
        encode: encode_report,
        contact_sheet: sheet_path.to_string_lossy().replace('\\', "/"),
    };

    let report_json = serde_json::to_string_pretty(&report)?;
    std::fs::write(out_dir.join("benchmark-report.json"), &report_json)?;
    println!("{report_json}");
    Ok(())
}
