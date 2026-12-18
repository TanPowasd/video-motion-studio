//! Integration tests for Milestone 5 dual-source loading, GPU determinism,
//! visual/audio/scope audit, 3-panel frame diffing, unified artifact export, doctor, and media probing.

use serde_json::json;
use std::fs::File;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use vmotion_gpu::{GpuPreference, GpuRenderer};
use vmotion_media::{EncodeSpeed, VideoCodec};
use vmotion_model3d::starter_mecha_bot_model;
use vmotion_music::starter_cyber_electronic_song;
use vmotion_native_cpp::diff_rgba8;
use vmotion_nle::{export_fcpxml, export_otio};
use vmotion_project::{
    LayerKindSpec, save_project_atomic, starter_geometry_2d_pv, starter_model3d_showcase,
    starter_music_pv, starter_nle_edit,
};
use vmotion_service::{
    ExportRequest, ExportTarget, OverridesStore, ProjectKind, ProjectSession, TrustManager,
    UnifiedProjectService, atomic_write_text, audit_project, diff_frames, discover_project_entry,
};

static TEST_DIR_SEQ: AtomicU64 = AtomicU64::new(100);

fn make_temp_dir(label: &str) -> PathBuf {
    let seq = TEST_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "vmotion_service_m5_{label}_{}_{seq}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn dual_source_load_and_gpu_render_determinism_all_formats() {
    let dir = make_temp_dir("dual_source");
    let trust_file = dir.join("trust.json");
    let trust_mgr = TrustManager::with_file(&trust_file);
    let mut gpu = GpuRenderer::new(GpuPreference::HighPerformance).expect("gpu");

    // 1. video.tsx + directory auto-discovery + embedded <Music> + <Model3D>
    let tsx_dir = dir.join("tsx_proj");
    std::fs::create_dir_all(&tsx_dir).expect("tsx dir");
    let song = starter_cyber_electronic_song();
    let song_path = tsx_dir.join("track.vmmusic.json");
    atomic_write_text(
        &song_path,
        &serde_json::to_string_pretty(&song).expect("song json"),
    )
    .expect("write song");
    let model = starter_mecha_bot_model();
    let model_path = tsx_dir.join("bot.vm3d.json");
    atomic_write_text(
        &model_path,
        &serde_json::to_string_pretty(&model).expect("model json"),
    )
    .expect("write model");

    let tsx_path = tsx_dir.join("video.tsx");
    let tsx_src = r##"export const config = {
  title: "Dual Source TSX",
  width: 320,
  height: 180,
  fps: 30,
  duration: 1.5,
  bpm: 128,
};
export default function Video({ clock }: any) {
  return (
    <Video background="#090c16">
      <Music id="bgm" src="./track.vmmusic.json" />
      <Model3D id="mecha" src="./bot.vm3d.json" clip="walk_and_wave" position={[0, -0.5, -3.5]} />
      <Shape2D id="ring" shape="circle" cx={160} cy={90} width={50 + clock.progress * 30} fill="#22d3ee" />
      <Text id="title" x={20} y={16} fontSize={22} color="#ffffff">DUAL SOURCE TSX</Text>
    </Video>
  );
}
"##;
    atomic_write_text(&tsx_path, tsx_src).expect("write video.tsx");

    // Directory auto-discovery must find video.tsx!
    assert_eq!(discover_project_entry(&tsx_dir).expect("discover"), tsx_path);

    let mut tsx_sess =
        ProjectSession::open(&tsx_dir, trust_mgr.clone(), Some((320, 180))).expect("open tsx");
    assert_eq!(tsx_sess.active().kind(), ProjectKind::Tsx);
    assert!(
        tsx_sess
            .active()
            .audio_track()
            .samples
            .iter()
            .any(|&s| s.abs() > 1e-3),
        "embedded <Music> must synthesize non-silent audio track"
    );
    assert!(!tsx_sess.active().waveform_peaks().is_empty());

    let clk = tsx_sess.active().base_clock().expect("clock").at_frame(15);
    let aud = *tsx_sess.active().audio_timeline().frame_at(15);
    let (p1, nodes1) = tsx_sess.eval_frame(clk).expect("eval tsx 1");
    let (p2, _) = tsx_sess.eval_frame(clk).expect("eval tsx 2");
    assert!(p1.raster_3d.is_some(), "embedded <Model3D> must emit RasterScene3D");
    assert!(nodes1.iter().any(|n| n.id == "title"));
    let r1 = gpu.render_frame(clk, &aud, &p1).expect("gpu tsx 1");
    let r2 = gpu.render_frame(clk, &aud, &p2).expect("gpu tsx 2");
    assert_eq!(diff_rgba8(&r1.rgba8, &r2.rgba8).expect("diff").max_channel_diff, 0);
    assert!(r1.rgba8.iter().any(|&v| v > 25), "tsx frame must not be blank");

    // 2. .vmotion.json + non-destructive OverridesStore
    let json_dir = dir.join("json_proj");
    std::fs::create_dir_all(&json_dir).expect("json dir");
    let json_path = json_dir.join("geom.vmotion.json");
    let geom_spec = starter_geometry_2d_pv();
    save_project_atomic(&json_path, &geom_spec).expect("save json");
    let mut ov = OverridesStore::empty(&json_dir);
    if let Some(first_layer) = geom_spec.tracks.first() {
        ov.set(&first_layer.id, "enabled", json!(true));
    }
    ov.save().expect("save json overrides");

    let mut json_sess =
        ProjectSession::open(&json_dir, trust_mgr.clone(), Some((320, 180))).expect("open json");
    assert_eq!(json_sess.active().kind(), ProjectKind::VmotionJson);
    let jclk = json_sess.active().base_clock().expect("jclk").at_frame(30);
    let jaud = *json_sess.active().audio_timeline().frame_at(30);
    let (jp, jnodes) = json_sess.eval_frame(jclk).expect("eval json");
    assert!(!jnodes.is_empty());
    let jr1 = gpu.render_frame(jclk, &jaud, &jp).expect("gpu json 1");
    let jr2 = gpu.render_frame(jclk, &jaud, &jp).expect("gpu json 2");
    assert_eq!(diff_rgba8(&jr1.rgba8, &jr2.rgba8).expect("diff").max_channel_diff, 0);

    // 3. Standalone .vmmusic.json auto-wrapped
    let mut music_sess =
        ProjectSession::open(&song_path, trust_mgr.clone(), Some((320, 180))).expect("open music");
    assert_eq!(music_sess.active().kind(), ProjectKind::Music);
    let mclk = music_sess.active().base_clock().expect("mclk").at_frame(20);
    let maud = *music_sess.active().audio_timeline().frame_at(20);
    let (mp, _) = music_sess.eval_frame(mclk).expect("eval music");
    let mr1 = gpu.render_frame(mclk, &maud, &mp).expect("gpu music 1");
    let mr2 = gpu.render_frame(mclk, &maud, &mp).expect("gpu music 2");
    assert_eq!(diff_rgba8(&mr1.rgba8, &mr2.rgba8).expect("diff").max_channel_diff, 0);
    assert!(mr1.rgba8.iter().any(|&v| v > 20));

    // 4. Standalone .vm3d.json auto-wrapped
    let mut m3d_sess = ProjectSession::open(&model_path, trust_mgr.clone(), Some((320, 180)))
        .expect("open model3d");
    assert_eq!(m3d_sess.active().kind(), ProjectKind::Model3d);
    let bclk = m3d_sess.active().base_clock().expect("bclk").at_frame(20);
    let baud = *m3d_sess.active().audio_timeline().frame_at(20);
    let (bp, _) = m3d_sess.eval_frame(bclk).expect("eval m3d");
    let br1 = gpu.render_frame(bclk, &baud, &bp).expect("gpu m3d 1");
    let br2 = gpu.render_frame(bclk, &baud, &bp).expect("gpu m3d 2");
    assert_eq!(diff_rgba8(&br1.rgba8, &br2.rgba8).expect("diff").max_channel_diff, 0);
    assert!(br1.rgba8.iter().any(|&v| v > 20));

    // 5. Standalone .otio and .fcpxml auto-wrapped
    let nle_proj = starter_nle_edit(&[]);
    let nle_seq = nle_proj
        .tracks
        .iter()
        .find_map(|t| match &t.kind {
            LayerKindSpec::NleSequence { spec: Some(s), .. } => Some((**s).clone()),
            _ => None,
        })
        .expect("inline nle seq");
    let otio_path = dir.join("timeline.otio");
    let fcpxml_path = dir.join("timeline.fcpxml");
    atomic_write_text(&otio_path, &export_otio(&nle_seq).expect("otio")).expect("write otio");
    atomic_write_text(&fcpxml_path, &export_fcpxml(&nle_seq).expect("fcpxml"))
        .expect("write fcpxml");

    let mut otio_sess =
        ProjectSession::open(&otio_path, trust_mgr.clone(), Some((320, 180))).expect("open otio");
    assert_eq!(otio_sess.active().kind(), ProjectKind::Nle);
    let oclk = otio_sess.active().base_clock().expect("oclk").at_frame(10);
    let oaud = *otio_sess.active().audio_timeline().frame_at(10);
    let (op, _) = otio_sess.eval_frame(oclk).expect("eval otio");
    let or1 = gpu.render_frame(oclk, &oaud, &op).expect("gpu otio 1");
    let or2 = gpu.render_frame(oclk, &oaud, &op).expect("gpu otio 2");
    assert_eq!(diff_rgba8(&or1.rgba8, &or2.rgba8).expect("diff").max_channel_diff, 0);

    let fcpxml_sess =
        ProjectSession::open(&fcpxml_path, trust_mgr, Some((320, 180))).expect("open fcpxml");
    assert_eq!(fcpxml_sess.active().kind(), ProjectKind::Nle);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn audit_project_scopes_determinism_zero_and_diff_frames_three_panel_png() {
    let dir = make_temp_dir("audit_diff");
    let trust_file = dir.join("trust.json");
    let trust_mgr = TrustManager::with_file(&trust_file);
    let mut gpu = GpuRenderer::new(GpuPreference::HighPerformance).expect("gpu");

    let proj_a = dir.join("a.tsx");
    let proj_b = dir.join("b.tsx");
    let src_a = r##"export const config = { width: 320, height: 180, fps: 30, duration: 1.0 };
export default function Video() {
  return (
    <Video background="#101828">
      <Shape2D id="box" shape="rounded_rect" cx={160} cy={90} width={160} height={90} fill="#22d3ee" />
      <Text id="oob-txt" x={-60} y={12} width={180} height={36} fontSize={24} color="#ffffff">CLIPPING</Text>
    </Video>
  );
}
"##;
    let src_b = src_a.replace("#22d3ee", "#ff2255");
    atomic_write_text(&proj_a, src_a).expect("write a.tsx");
    atomic_write_text(&proj_b, &src_b).expect("write b.tsx");

    let mut sess_a =
        ProjectSession::open(&proj_a, trust_mgr.clone(), Some((320, 180))).expect("open a");
    let mut sess_b =
        ProjectSession::open(&proj_b, trust_mgr, Some((320, 180))).expect("open b");

    // 1. Visual + Scope + OOB + Determinism audit
    let report = audit_project(&mut sess_a, &mut gpu, 3).expect("audit");
    assert!(report.passed, "determinism must pass: {report:?}");
    assert_eq!(report.determinism_max_diff, 0);
    assert_eq!(report.samples.len(), 3);
    assert_eq!(report.samples[0].scopes.luma_histogram.len(), 64);
    assert!(
        report.anomalies.iter().any(|a| a.code == "node_out_of_bounds"),
        "expected node_out_of_bounds anomaly for x=-60 text, got {:?}",
        report.anomalies
    );

    // 2. 3-panel diff_frames PNG (`Left | Right | 4x Error Heatmap`)
    let diff_png = dir.join("diff_ab.png");
    let diff_rep = diff_frames(&mut sess_a, &mut sess_b, 0.5, &diff_png, &mut gpu).expect("diff");
    assert!(diff_png.is_file());
    assert!(
        diff_rep.max_channel_diff > 100,
        "cyan vs crimson box must have large channel diff: {diff_rep:?}"
    );
    assert!(diff_rep.changed_pixel_pct > 5.0);

    let dec = png::Decoder::new(std::io::BufReader::new(File::open(&diff_png).expect("open png")));
    let reader = dec.read_info().expect("png header");
    let info = reader.info();
    assert_eq!(info.width, 320 * 3 + 8, "3 panels + two 4px dividers");
    assert_eq!(info.height, 180);

    // Identical comparison must report 0 diff
    let zero_png = dir.join("diff_zero.png");
    let mut sess_a2 = ProjectSession::open(&proj_a, TrustManager::with_file(&trust_file), Some((320, 180)))
        .expect("open a2");
    let zero_rep =
        diff_frames(&mut sess_a, &mut sess_a2, 0.5, &zero_png, &mut gpu).expect("zero diff");
    assert_eq!(zero_rep.max_channel_diff, 0);
    assert_eq!(zero_rep.changed_pixels, 0);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn unified_service_exports_all_formats_and_doctor_and_probe() {
    let dir = make_temp_dir("exports_doctor");
    let trust_file = dir.join("trust.json");
    let mut svc = UnifiedProjectService::with_config(
        TrustManager::with_file(&trust_file),
        GpuPreference::HighPerformance,
    );

    // 1. Doctor report
    let doc = svc.doctor();
    assert!(!doc.version.is_empty());
    assert!(doc.gpu.is_some(), "expected detected GPU adapter");
    assert!(!doc.media.usable_encoders.is_empty(), "expected usable FFmpeg encoders");

    // 2. Music PV exports: WAV + MIDI + Stems + Snapshot + ContactSheet + MP4
    let music_path = dir.join("music.vmotion.json");
    let mut music_spec = starter_music_pv();
    music_spec.duration_sec = 0.5;
    save_project_atomic(&music_path, &music_spec).expect("save music json");
    svc.open(&music_path, Some((320, 180))).expect("open music");

    let summary = svc.context_summary().expect("summary");
    assert!(summary.has_music);
    assert_eq!(summary.width, 320);

    let snap_out = dir.join("snap.png");
    let snap_res = svc
        .export(ExportRequest {
            output_path: snap_out.clone(),
            target: ExportTarget::Snapshot {
                time_sec: Some(0.25),
                frame: None,
                width: None,
                height: None,
            },
        })
        .expect("export snapshot");
    assert!(snap_out.is_file() && snap_res.file_bytes > 0);
    assert_eq!(svc.probe_media(&snap_out, false, false).expect("probe png").kind, "image");

    let sheet_out = dir.join("sheet.png");
    let sheet_res = svc
        .export(ExportRequest {
            output_path: sheet_out.clone(),
            target: ExportTarget::ContactSheet {
                count: 4,
                cols: 2,
                tile_width: 160,
                tile_height: 90,
            },
        })
        .expect("export contact sheet");
    assert!(sheet_out.is_file() && sheet_res.frames_rendered == 4);

    let wav_out = dir.join("master.wav");
    svc.export(ExportRequest {
        output_path: wav_out.clone(),
        target: ExportTarget::Wav,
    })
    .expect("export wav");
    assert_eq!(svc.probe_media(&wav_out, false, true).expect("probe wav").kind, "audio");

    let midi_out = dir.join("song.mid");
    svc.export(ExportRequest {
        output_path: midi_out.clone(),
        target: ExportTarget::Midi,
    })
    .expect("export midi");
    assert_eq!(svc.probe_media(&midi_out, false, false).expect("probe mid").kind, "midi");

    let stems_dir = dir.join("stems");
    let stems_res = svc
        .export(ExportRequest {
            output_path: stems_dir.clone(),
            target: ExportTarget::Stems,
        })
        .expect("export stems");
    assert!(!stems_res.extra_outputs.is_empty());

    let mp4_out = dir.join("clip.mp4");
    let mp4_res = svc
        .export(ExportRequest {
            output_path: mp4_out.clone(),
            target: ExportTarget::Mp4 {
                codec: VideoCodec::AutoH264,
                speed: EncodeSpeed::Fast,
                bitrate_kbps: 2_500,
                start_sec: Some(0.0),
                end_sec: Some(0.3),
                width: Some(320),
                height: Some(180),
            },
        })
        .expect("export mp4");
    assert!(mp4_out.is_file() && mp4_res.file_bytes > 0);
    assert_eq!(mp4_res.determinism_max_diff, Some(0));
    let probed_mp4 = svc.probe_media(&mp4_out, false, false).expect("probe mp4");
    assert_eq!(probed_mp4.kind, "video");
    assert_eq!(probed_mp4.video.expect("video meta").width, 320);

    // 3. Model3D exports: GLB + import_to_blender.py
    let m3d_path = dir.join("mecha.vmotion.json");
    save_project_atomic(&m3d_path, &starter_model3d_showcase()).expect("save m3d");
    svc.open(&m3d_path, Some((320, 180))).expect("open m3d");

    let glb_out = dir.join("mecha.glb");
    let glb_res = svc
        .export(ExportRequest {
            output_path: glb_out.clone(),
            target: ExportTarget::Glb {
                generate_blender_py: true,
                render_engine: Some("CYCLES".into()),
            },
        })
        .expect("export glb");
    assert!(glb_out.is_file() && glb_res.file_bytes > 0);
    assert_eq!(glb_res.extra_outputs.len(), 1);
    assert!(dir.join("import_to_blender.py").is_file());
    assert_eq!(svc.probe_media(&glb_out, false, false).expect("probe glb").kind, "gltf");

    // 4. NLE exports: FCPXML + OTIO
    let nle_path = dir.join("edit.vmotion.json");
    save_project_atomic(&nle_path, &starter_nle_edit(&[])).expect("save nle");
    svc.open(&nle_path, Some((320, 180))).expect("open nle");

    let fcp_out = dir.join("out.fcpxml");
    let otio_out = dir.join("out.otio");
    svc.export(ExportRequest {
        output_path: fcp_out.clone(),
        target: ExportTarget::Fcpxml,
    })
    .expect("export fcpxml");
    svc.export(ExportRequest {
        output_path: otio_out.clone(),
        target: ExportTarget::Otio,
    })
    .expect("export otio");
    assert_eq!(svc.probe_media(&fcp_out, false, false).expect("probe fcpxml").kind, "nle");
    assert_eq!(svc.probe_media(&otio_out, false, false).expect("probe otio").kind, "nle");

    let _ = std::fs::remove_dir_all(&dir);
}
