//! Comprehensive integration tests for `oxc` TSX transpilation, `oxc_resolver`,
//! `QuickJS-NG` multi-section `video.tsx`, `prepare()` SHA-256 disk cache, `<Audio>` collection,
//! `<CardRing>`/`<CardTexture>` `SubScenePlan` lowering, Overrides, and 50,000-particle +
//! 1,500-hair-polyline binary `<Canvas>` determinism.

use serde_json::json;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;
use vmotion_assets::TextEngine;
use vmotion_core::{
    ActiveLyric, AudioGpuFrame, DeterministicRng, DrawCommand, FrameClock, Rational,
};
use vmotion_runtime::{
    JsRuntime, ModuleResolver, OverridesMap, ResolvedModule, RuntimeAudioInput, RuntimeError,
    TrustPolicy, TsxProjectRuntime, compile_jsx_to_frame, transpile_source,
};

static TEST_DIR_SEQ: AtomicU64 = AtomicU64::new(1);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(prefix: &str) -> Self {
        let id = TEST_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "vmotion_rt_{prefix}_{}_{}",
            std::process::id(),
            id
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }

    fn write(&self, rel: &str, content: &str) -> PathBuf {
        let full = self.path.join(rel);
        if let Some(parent) = full.parent() {
            std::fs::create_dir_all(parent).expect("create parent dirs");
        }
        std::fs::write(&full, content).expect("write temp file");
        full
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

#[test]
fn oxc_transpile_injects_source_line_col_and_global_factories() {
    let tsx = r#"import { Video, Text } from "@vmotion/sdk";
export function Demo(x: number) {
  return (
    <Video id="root">
      <>
        <Text id="headline" x={x}>Hello</Text>
        <Text id="sub" y={80}>World</Text>
      </>
    </Video>
  );
}
"#;
    let out = transpile_source(tsx, Path::new("scenes/demo.tsx")).expect("transpile ok");
    assert!(out.has_jsx);
    assert!(
        out.code.contains("__vmotion_jsx(") || out.code.contains("__vmotion_jsxs("),
        "transpiled code must call __vmotion_jsx / __vmotion_jsxs:\n{}",
        out.code
    );
    assert!(
        out.code.contains("__vmotion_Fragment"),
        "transpiled code must lower fragments to __vmotion_Fragment:\n{}",
        out.code
    );
    assert!(
        !out.code.contains("__vmotion_internal_jsx__"),
        "synthetic jsx import must be stripped:\n{}",
        out.code
    );
    assert!(
        out.code.contains("__source"),
        "transpiled code must inject __source object:\n{}",
        out.code
    );

    let video_tag = out
        .jsx_tags
        .iter()
        .find(|t| t.tag_name == "Video")
        .expect("Video tag recorded");
    assert_eq!(video_tag.id_literal.as_deref(), Some("root"));
    assert_eq!(video_tag.location.file, "scenes/demo.tsx");
    assert_eq!(video_tag.location.line, 4);
    assert_eq!(video_tag.location.col, 5);

    let headline = out
        .jsx_tags
        .iter()
        .find(|t| t.id_literal.as_deref() == Some("headline"))
        .expect("headline tag recorded");
    assert_eq!(headline.location.line, 6);
    assert_eq!(headline.location.col, 9);
}

#[test]
fn oxc_syntax_error_reports_exact_file_line_col() {
    let broken_tsx = "\n\nexport const ok = 1;\nexport const broken: number = (1 + ;\n";
    let err = transpile_source(broken_tsx, Path::new("src/video.tsx"))
        .expect_err("broken syntax must fail");
    match err {
        RuntimeError::CompileFailed { file, diagnostics } => {
            assert_eq!(file, "src/video.tsx");
            assert!(!diagnostics.is_empty());
            assert_eq!(
                diagnostics[0].line, 4,
                "expected syntax error on line 4, got {:?}",
                diagnostics
            );
            assert!(diagnostics[0].col >= 1);
            assert!(!diagnostics[0].message.is_empty());
        }
        other => panic!("expected CompileFailed, got {other:?}"),
    }
}

#[test]
fn oxc_resolver_handles_relative_ts_wgsl_json_and_node_modules() {
    let dir = TempDir::new("resolve");
    dir.write(
        "helpers/math.ts",
        "export const GOLDEN: number = 1.61803398875;\nexport function twice(x: number): number { return x * 2; }\n",
    );
    dir.write(
        "shaders/glow.wgsl",
        "@fragment fn fs_main() -> @location(0) vec4<f32> { return vec4<f32>(1.0); }\n",
    );
    dir.write("data/palette.json", r##"{"accent": "#22d3ee"}"##);
    dir.write(
        "node_modules/tiny-math/package.json",
        r#"{"name":"tiny-math","version":"1.0.0","type":"module","main":"index.js","exports":{"." : "./index.js"}}"#,
    );
    dir.write(
        "node_modules/tiny-math/index.js",
        "export function triple(n) { return n * 3; }\n",
    );
    let entry = dir.write(
        "video.tsx",
        r#"
import { GOLDEN, twice } from "./helpers/math";
import shaderSrc from "./shaders/glow.wgsl";
import palette from "./data/palette.json";
import { triple } from "tiny-math";

export const config = { width: 1280, height: 720, fps: 60, duration: 2.0, seed: 7 };

export default function Video(clock: any) {
  const val = triple(twice(5));
  return (
    <Video id="v-root">
      <Text id="calc" x={20} y={20} color={palette.accent}>
        {`G=${GOLDEN.toFixed(3)} V=${val} F=${clock.frame}`}
      </Text>
      <Shader id="custom-glow" wgsl={shaderSrc} />
    </Video>
  );
}
"#,
    );

    let resolver = ModuleResolver::new(dir.path());
    assert!(matches!(
        resolver.resolve(&entry, "@vmotion/sdk").unwrap(),
        ResolvedModule::Virtual(_)
    ));
    assert!(matches!(
        resolver.resolve(&entry, "./helpers/math").unwrap(),
        ResolvedModule::File(p) if p.ends_with("math.ts")
    ));
    assert!(matches!(
        resolver.resolve(&entry, "tiny-math").unwrap(),
        ResolvedModule::File(p) if p.ends_with("index.js")
    ));

    let rt = JsRuntime::load_file(&entry, json!({})).expect("load video.tsx with imports");
    let clock = rt.base_clock().unwrap().at_frame(12);
    let tree = rt
        .evaluate_jsx(clock, &RuntimeAudioInput::default())
        .expect("eval frame");
    let compiled = compile_jsx_to_frame(
        &tree,
        rt.config(),
        rt.project_dir(),
        &TextEngine::new(),
        None,
    )
    .expect("compile IR");

    let text_meta = compiled
        .nodes
        .iter()
        .find(|n| n.id == "calc")
        .expect("calc text node");
    assert_eq!(
        text_meta.props.get("text").and_then(|v| v.as_str()),
        Some("G=1.618 V=30 F=12")
    );
    assert_eq!(compiled.plan.custom_shaders.len(), 1);
    assert!(compiled.plan.custom_shaders[0].wgsl_source.contains("fs_main"));
}

#[test]
fn quickjs_multisection_video_prepare_cache_hit_miss_audio_cardring_and_overrides() {
    let dir = TempDir::new("multisection");
    let video_src = r##"
import {
  Video, Section, Audio, Text, Scene3D, CardRing, CardTexture,
  Canvas, PostFX, Music, Model3D, NleSequence,
  hdrBloom, waterReflection, crtScanlines, ease, beat, timecode
} from "@vmotion/sdk";

export const config = {
  title: "world-execute-mini",
  width: 1280,
  height: 720,
  fps: 60,
  duration: "00:10.0",
  bpm: 128,
  seed: 1337,
  parameters: {
    accent: { type: "color", default: "#22d3ee" },
    ringRadius: { type: "number", default: 4.2 }
  }
};

export function prepare(ctx: any) {
  const rng = ctx.rng("sim");
  const pts = new Float32Array(24);
  for (let i = 0; i < pts.length; i++) {
    pts[i] = rng.range(-1, 1);
  }
  const sampled = ctx.sampleSvgPath("M 0 0 L 100 0 L 100 100 Z", 16);
  return {
    computedBy: "prepare-sim",
    pts,
    sampledLen: sampled.length,
    beat4Sec: beat(4),
    tcSec: timecode("00:02.5")
  };
}

export default function App(clock: any, audio: any, prepared: any) {
  const pulse = ease.outExpo(clock.progress);
  return (
    <Video id="main-video" background="#04060d">
      <Section id="act-1" start={0} duration={5.0}>
        <Audio id="sfx-intro" src="assets/sfx/spark.wav" at={1.25} gain={0.8} />
        <PostFX passes={[hdrBloom({ threshold: 1.0, intensity: 1.4 }), waterReflection({ horizon: 0.72 }), crtScanlines({ opacity: 0.12 })]}>
          <Text id="hero-title" x={80} y={60} fontSize={48} color={audio.lyrics ? "#ff2a55" : "#22d3ee"}>
            {`ACT1 ${prepared.computedBy} B=${prepared.beat4Sec.toFixed(3)} P=${pulse.toFixed(2)}`}
          </Text>
          <Scene3D id="stage-3d" camera={{ eye: [0, 1.5, 8], target: [0, 0, 0], fovYDeg: 45 }}>
            <CardRing id="memory-ring" radius={4.2} rotationY={clock.seconds * 0.5}>
              {[0, 1, 2].map((i) => (
                <CardTexture key={i} id={`card-${i}`} width={320} height={180} clearColor="#09111f">
                  <Canvas draw={(ctx: any) => {
                    ctx.clear("#09111f");
                    ctx.circle(160, 90, 40 + i * 10, "#22d3ee");
                  }} />
                </CardTexture>
              ))}
            </CardRing>
          </Scene3D>
        </PostFX>
      </Section>

      <Section id="act-2" start="00:05.0" duration={5.0}>
        <Audio id="sfx-outro" src="assets/sfx/shutdown.wav" at={1.5} gain={0.9} />
        <Text id="outro-title" x={100} y={200}>GOODBYE</Text>
      </Section>

      <Music id="bgm-song" src="music/theme.vmmusic.json" />
      <Model3D id="mecha-rig" src="models/mecha.vm3d.json" animation="walk" />
      <NleSequence id="broll-edit" src="edit/montage.otio" />
    </Video>
  );
}
"##;

    let entry = dir.write("video.tsx", video_src);

    // 1st load: prepare() cache MISS -> runs prepare() and persists `.vmotion/cache/<hash>.json` + `.bin`
    let rt1 = JsRuntime::load_file(&entry, json!({})).expect("1st load");
    assert!(!rt1.prepare_cache_hit(), "1st load must be a prepare() cache miss");
    let key1 = rt1.prepare_cache_key().expect("cache key present").to_owned();
    let cache_dir = dir.path().join(".vmotion").join("cache");
    assert!(cache_dir.join(format!("{key1}.json")).is_file());
    assert!(cache_dir.join(format!("{key1}.bin")).is_file());

    // 2nd load with identical source & params: prepare() cache HIT (loads TypedArrays from .bin!)
    let rt2 = JsRuntime::load_file(&entry, json!({})).expect("2nd load");
    assert!(rt2.prepare_cache_hit(), "2nd load must hit prepare() disk cache");
    assert_eq!(rt2.prepare_cache_key(), Some(key1.as_str()));

    // 3rd load with changed param: cache key changes -> cache MISS
    let rt3 = JsRuntime::load_file(&entry, json!({ "ringRadius": 5.5 })).expect("3rd load");
    assert!(!rt3.prepare_cache_hit(), "changed param must invalidate cache");
    assert_ne!(rt3.prepare_cache_key(), Some(key1.as_str()));

    // Evaluate Act 1 at t = 2.0s (frame 120) with active lyric + audio FFT
    let mut audio = RuntimeAudioInput {
        gpu: AudioGpuFrame::default(),
        lyric: Some(ActiveLyric {
            text: "Switch on the power line".to_owned(),
            progress: 0.5,
            index: 0,
            next_text: None,
        }),
        music_triggers: Some(json!({ "kick": 1.0, "snare": 0.0, "hat": 0.5, "channels": {}, "bassNote": 36, "leadNote": 60, "sidechain": 0.8 })),
        bpm: 128.0,
        beat_offset_sec: 0.0,
        beats_per_bar: 4,
    };
    audio.gpu.spectrum[0] = 0.9;
    audio.gpu.waveform[0] = 0.5;

    let clock_act1 = rt2.base_clock().unwrap().at_frame(120);
    let tree1 = rt2.evaluate_jsx(clock_act1, &audio).expect("eval act1");
    let text_engine = TextEngine::new();

    // Compile WITHOUT overrides
    let compiled = compile_jsx_to_frame(&tree1, rt2.config(), rt2.project_dir(), &text_engine, None)
        .expect("compile act1");

    // Verify <Audio> clips collected from BOTH active Act 1 (at 1.25s) AND inactive Act 2 (at 5.0 + 1.5 = 6.5s)!
    assert_eq!(compiled.audio_clips.len(), 2, "must collect audio clips across all sections");
    let intro_clip = compiled.audio_clips.iter().find(|c| c.node_id == "sfx-intro").unwrap();
    let outro_clip = compiled.audio_clips.iter().find(|c| c.node_id == "sfx-outro").unwrap();
    assert!((intro_clip.timeline_start_sec - 1.25).abs() < 1e-6);
    assert!((outro_clip.timeline_start_sec - 6.5).abs() < 1e-6);

    // Verify <CardRing> + 3 <CardTexture> children generated 3 SubScenePlans + 3 SubSceneCard3D commands!
    assert_eq!(compiled.plan.sub_scenes.len(), 3);
    assert_eq!(compiled.plan.sub_scenes[0].width, 320);
    assert_eq!(compiled.plan.sub_scenes[0].height, 180);
    let card_cmds = compiled
        .plan
        .main_commands
        .iter()
        .filter(|c| matches!(c, Ok(DrawCommand::SubSceneCard3D(_))))
        .count();
    assert_eq!(card_cmds, 3, "expected 3 SubSceneCard3D draw commands");

    // Verify PostFX passes lowered cleanly
    assert!(compiled.plan.bloom.enabled);
    assert!((compiled.plan.bloom.intensity - 1.4).abs() < 1e-5);
    assert!(compiled.plan.water.enabled);
    assert!((compiled.plan.water.horizon_y - 0.72).abs() < 1e-5);
    assert!((compiled.plan.grade.scanlines - 0.12).abs() < 1e-5);

    // Verify declarative domain attachments & automatic asset discovery
    assert_eq!(compiled.embedded_music_specs.len(), 1);
    assert_eq!(compiled.embedded_model3d_specs.len(), 1);
    assert_eq!(compiled.embedded_nle_specs.len(), 1);
    assert!(compiled.asset_paths.iter().any(|a| a.path == "assets/sfx/spark.wav"));
    assert!(compiled.asset_paths.iter().any(|a| a.path == "music/theme.vmmusic.json"));
    assert!(compiled.asset_paths.iter().any(|a| a.path == "models/mecha.vm3d.json"));
    assert!(compiled.asset_paths.iter().any(|a| a.path == "edit/montage.otio"));

    // Verify __source injection survived into EvaluatedNodeMeta
    let hero_meta = compiled.nodes.iter().find(|n| n.id == "hero-title").unwrap();
    let hero_src = hero_meta.source.as_ref().expect("hero-title __source present");
    assert_eq!(hero_src.file, "video.tsx");
    assert!(hero_src.line > 20);
    assert_eq!(hero_meta.props.get("x").and_then(|v| v.as_f64()), Some(80.0));

    // Compile WITH deterministic OverridesMap (modifying hero-title without editing video.tsx!)
    let mut overrides: OverridesMap = HashMap::new();
    overrides.insert(
        "hero-title".to_owned(),
        json!({ "x": 240.0, "text": "OVERRIDDEN_TITLE" }),
    );
    let compiled_ov = compile_jsx_to_frame(
        &tree1,
        rt2.config(),
        rt2.project_dir(),
        &text_engine,
        Some(&overrides),
    )
    .expect("compile with overrides");
    let hero_ov = compiled_ov.nodes.iter().find(|n| n.id == "hero-title").unwrap();
    assert_eq!(hero_ov.props.get("x").and_then(|v| v.as_f64()), Some(240.0));
    assert_eq!(
        hero_ov.props.get("text").and_then(|v| v.as_str()),
        Some("OVERRIDDEN_TITLE")
    );
}

#[test]
fn canvas_binary_stream_50k_particles_and_1500_hair_polylines_deterministic() {
    let dir = TempDir::new("canvas_stress");
    let src = r##"
export const config = {
  width: 1920,
  height: 1080,
  fps: 60,
  duration: 2.0,
  seed: 2026
};

export function prepare(ctx: any) {
  const rng = ctx.rng("hair-and-stars");

  // 50,000 3D particles (stride 8: x, y, z, size, r, g, b, a)
  const particleCount = 50000;
  const particles = new Float32Array(particleCount * 8);
  for (let i = 0; i < particleCount; i++) {
    const o = i * 8;
    particles[o] = rng.range(-5, 5);
    particles[o + 1] = rng.range(-3, 3);
    particles[o + 2] = rng.range(-5, 5);
    particles[o + 3] = 0.04;
    particles[o + 4] = 0.2;
    particles[o + 5] = 1.6;
    particles[o + 6] = 2.4;
    particles[o + 7] = 1.0;
  }

  // 1,500 hair polylines x 8 points each = 12,000 points
  const strands = 1500;
  const ptsPerStrand = 8;
  const hair = new Float32Array(strands * ptsPerStrand * 2);
  for (let s = 0; s < strands; s++) {
    const x0 = 400 + (s / strands) * 1120;
    const y0 = 200;
    for (let k = 0; k < ptsPerStrand; k++) {
      const idx = (s * ptsPerStrand + k) * 2;
      hair[idx] = x0 + Math.sin(s * 0.1 + k * 0.4) * 18;
      hair[idx + 1] = y0 + k * 42;
    }
  }

  // 64 3D wireframe edges (stride 12)
  const wires = new Float32Array(64 * 12);
  for (let w = 0; w < 64; w++) {
    const o = w * 12;
    wires[o] = -1; wires[o + 1] = w * 0.05; wires[o + 2] = 0; wires[o + 3] = 1.5;
    wires[o + 4] = 1;  wires[o + 5] = w * 0.05; wires[o + 6] = 0; wires[o + 7] = 0.8;
    wires[o + 8] = 1;  wires[o + 9] = 0.2;      wires[o + 10] = 0.5; wires[o + 11] = 1.0;
  }

  return { particles, hair, wires, ptsPerStrand };
}

export default function StressScene(clock: any, audio: any, prepared: any) {
  return (
    <Canvas id="stress-canvas" draw={(ctx: any) => {
      ctx.clear("#05070e");
      ctx.setBlendMode("Additive");
      ctx.glow(960, 540, 20, 420, "#22d3ee", 2.4);
      ctx.rect(40, 40, 200, 80, "#0f172a");
      ctx.roundedRect(60, 140, 180, 60, [8, 8, 8, 8], "#1e293b", "#22d3ee", 2);
      ctx.circle(960, 540, 64, "#ffffff");
      ctx.beginPath();
      ctx.moveTo(100, 500);
      ctx.lineTo(240, 500);
      ctx.cubicTo(260, 520, 260, 620, 170, 640);
      ctx.closePath();
      ctx.fillStyle = "#e11d48";
      ctx.fill();
      ctx.strokeStyle = "#ffffff";
      ctx.stroke();
      ctx.drawRadialRays(960, 540, 72, { innerRadius: 80, outerRadius: 480, weights: audio.spectrum });
      ctx.drawPolylines(prepared.hair, { pointsPerLine: prepared.ptsPerStrand, width: 1.2, color: "#38bdf8", endColor: "#a855f7" });
      ctx.drawParticles3D(prepared.particles, { stride: 8, blend: "Additive" });
      ctx.drawWires3D(prepared.wires, { stride: 12, blend: "Additive" });
    }} />
  );
}
"##;

    let mut rt = TsxProjectRuntime::load_source(
        dir.path(),
        "video.tsx",
        src,
        json!({}),
        TrustPolicy::SafePreview,
    )
    .expect("load stress scene");

    let clock = FrameClock::new(30, 120, Rational::FPS_60, 1920, 1080, 2026).unwrap();
    let audio = RuntimeAudioInput::default();

    let t0 = Instant::now();
    let frame_a = rt.evaluate_frame(clock, &audio, None).expect("eval frame A");
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let frame_b = rt.evaluate_frame(clock, &audio, None).expect("eval frame B");

    assert_eq!(frame_a.canvas_stats.particle_count, 50_000);
    assert_eq!(frame_a.canvas_stats.wire_edge_count, 64);
    assert!(
        frame_a.canvas_stats.polyline_count >= 1500 + 72,
        "expected >= 1572 polylines, got {}",
        frame_a.canvas_stats.polyline_count
    );
    assert!(frame_a.canvas_stats.shape_count >= 1, "expected circle Shape2D");
    assert!(
        frame_a.canvas_stats.filled_mesh_count >= 1,
        "expected triangulated path FilledMesh2D"
    );
    assert!(
        elapsed_ms < 2000.0,
        "50k particles + 1.5k hair polylines took too long: {elapsed_ms:.2}ms"
    );

    // Byte-exact determinism across independent evaluations!
    assert_eq!(
        frame_a.plan.main_commands.as_bytes(),
        frame_b.plan.main_commands.as_bytes(),
        "DrawStream bytes must be bit-exact deterministic"
    );
    assert_eq!(frame_a.plan.shapes_2d, frame_b.plan.shapes_2d);
    assert_eq!(
        frame_a.plan.filled_meshes_2d.len(),
        frame_b.plan.filled_meshes_2d.len()
    );
}

#[test]
fn sdk_globals_splitmix64_matches_core_and_all_easings_are_finite() {
    let dir = TempDir::new("globals");
    let mut rust_rng = DeterministicRng::from_seed(42);
    let expected_first = rust_rng.next_f32();
    let expected_second = rust_rng.next_f32();

    let src = r#"
export const config = { width: 640, height: 360, fps: 60, duration: 1.0, bpm: 120, seed: 42 };
export default function Check() {
  const rng = seedRandom(42);
  const r0 = rng();
  const r1 = rng.next();
  const curves = [
    ease.linear(0.5), ease.inQuad(0.5), ease.outQuad(0.5), ease.inOutQuad(0.5),
    ease.inCubic(0.5), ease.outCubic(0.5), ease.inOutCubic(0.5),
    ease.inExpo(0.5), ease.outExpo(0.5), ease.inOutExpo(0.5),
    ease.inBack(0.5), ease.outBack(0.5), ease.inOutBack(0.5),
    ease.inElastic(0.5), ease.outElastic(0.5), ease.inOutElastic(0.5),
    ease.inBounce(0.5), ease.outBounce(0.5), ease.inOutBounce(0.5),
    ease.spring(0.25, { from: 0, to: 100 }),
    ease.remap(5, [0, 10], [100, 200], { easing: "outCubic" }),
    lerp(10, 20, 0.25), clamp(50, 0, 10), smoothstep(0, 1, 0.5),
    beat(4), timecode("01:02.5")
  ];
  return (
    <Text id="out" x={r0} y={r1}>
      {curves.every((n) => Number.isFinite(n)) ? `OK:${beat(4)}:${timecode("01:02.5")}` : "NAN"}
    </Text>
  );
}
"#;
    let rt = JsRuntime::load_source(dir.path(), "video.tsx", src, json!({})).expect("load globals");
    let tree = rt
        .evaluate_jsx(rt.base_clock().unwrap(), &RuntimeAudioInput::default())
        .expect("eval");
    let compiled = compile_jsx_to_frame(&tree, rt.config(), rt.project_dir(), &TextEngine::new(), None)
        .expect("compile");

    let node = compiled.nodes.iter().find(|n| n.id == "out").unwrap();
    let js_r0 = node.props.get("x").and_then(|v| v.as_f64()).unwrap() as f32;
    let js_r1 = node.props.get("y").and_then(|v| v.as_f64()).unwrap() as f32;
    assert!(
        (js_r0 - expected_first).abs() < 1e-6 && (js_r1 - expected_second).abs() < 1e-6,
        "JS SplitMix64 ({js_r0}, {js_r1}) must match vmotion_core::DeterministicRng ({expected_first}, {expected_second})"
    );
    assert_eq!(
        node.props.get("text").and_then(|v| v.as_str()),
        Some("OK:2:62.5")
    );
}
