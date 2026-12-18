//! Integration tests for Milestone 5 co-editing workflows:
//! stable-ID overrides, `oxc` AST write-back + Unified Diff + disk-backed undo journal,
//! `AGENT_ON_HOLD`, Workspace Trust sandbox, `notify` hot-reload, and GPU Canvas Inbox.

use serde_json::json;
use std::fs::File;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use vmotion_gpu::{GpuPreference, GpuRenderer};
use vmotion_runtime::TrustPolicy;
use vmotion_service::{
    AgentHoldLock, CanvasInbox, CreateInboxInput, EditActor, InboxAnswer, InboxMaskKind,
    InboxQuestion, InboxQuestionOption, InboxStatus, NormPoint, NormRect, OverridesStore,
    ProjectJournal, ProjectSession, ProjectWatcher, ReloadOutcome, ServiceError, TrustManager,
    UnifiedProjectService, WritebackEngine, WritebackStatus, atomic_write_text,
};

static TEST_DIR_SEQ: AtomicU64 = AtomicU64::new(1);

fn make_temp_dir(label: &str) -> PathBuf {
    let seq = TEST_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "vmotion_service_m5_{label}_{}_{seq}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp test dir");
    dir
}

#[test]
fn overrides_oxc_ast_writeback_and_journal_undo_restore_tsx_byte_for_byte() {
    let dir = make_temp_dir("writeback_undo");
    let tsx_path = dir.join("video.tsx");

    let original_tsx = r##"export const config = {
  title: "Writeback Test",
  width: 640,
  height: 360,
  fps: 60,
  duration: 2.0,
};

export default function Video({ clock }: any) {
  return (
    <Video background="#080a12">
      <Text id="hero" x={clock.seconds * 100} y={120} fontSize={32} color="#ffffff">HELLO</Text>
      <Shape2D id="badge" shape="circle" cx={-40} cy={80} width={100} fill="#22d3ee" />
    </Video>
  );
}
"##;
    atomic_write_text(&tsx_path, original_tsx).expect("write video.tsx");

    let mut overrides = OverridesStore::empty(&dir);
    overrides.set("hero", "fontSize", json!(48));
    overrides.set("hero", "color", json!("#ff2244"));
    overrides.set("hero", "text", json!("WORLD"));
    overrides.set("hero", "x", json!(500)); // dynamic expression -> MUST skip!
    overrides.set("badge", "cx", json!(220)); // static negative literal -> MUST apply!
    overrides.save().expect("save overrides.json");

    // 1. Dry-run AST write-back plan
    let plan = WritebackEngine::plan_writeback(&tsx_path, &overrides).expect("plan_writeback");
    assert!(
        plan.unified_diff.contains("--- a/video.tsx")
            && plan.unified_diff.contains("+++ b/video.tsx")
            && plan.unified_diff.contains("@@ "),
        "expected standard unified diff, got:\n{}",
        plan.unified_diff
    );
    assert!(
        plan.unified_diff.contains("fontSize={48}"),
        "expected fontSize literal replacement in diff:\n{}",
        plan.unified_diff
    );
    assert!(
        plan.unified_diff.contains("\"#ff2244\""),
        "expected color literal replacement in diff:\n{}",
        plan.unified_diff
    );
    assert!(
        plan.unified_diff.contains("WORLD"),
        "expected text literal replacement in diff:\n{}",
        plan.unified_diff
    );
    assert!(
        plan.unified_diff.contains("cx={220}"),
        "expected negative numeric literal replacement in diff:\n{}",
        plan.unified_diff
    );

    // Dynamic expression `clock.seconds * 100` must be skipped safely!
    assert!(
        plan.skipped
            .iter()
            .any(|s| s.id == "hero" && s.prop == "x" && s.reason == "dynamic_expression"),
        "expected hero.x skipped as dynamic_expression, got {:?}",
        plan.skipped
    );
    assert!(
        plan.items.iter().any(|it| it.node_id == "hero"
            && it.prop == "x"
            && it.status == WritebackStatus::SkipDynamic),
        "expected SkipDynamic WritebackItem for hero.x"
    );

    // 2. Apply write-back through disk-backed ProjectJournal
    let journal = ProjectJournal::new(&dir);
    let report =
        WritebackEngine::apply_writeback(&tsx_path, &mut overrides, &journal).expect("apply");
    assert_eq!(report.applied, 4);
    assert_eq!(report.skipped, 1);
    assert_eq!(report.remaining_overrides, 1);

    let patched_tsx = std::fs::read_to_string(&tsx_path).expect("read patched tsx");
    assert!(patched_tsx.contains("fontSize={48}"));
    assert!(patched_tsx.contains("color=\"#ff2244\""));
    assert!(patched_tsx.contains(">WORLD</Text>"));
    assert!(patched_tsx.contains("cx={220}"));
    assert!(
        patched_tsx.contains("x={clock.seconds * 100}"),
        "dynamic expression must remain untouched in source"
    );

    // Reload overrides from disk to verify persistence
    let reloaded_ov = OverridesStore::load(&dir).expect("reload overrides");
    assert_eq!(reloaded_ov.total_prop_count(), 1);
    assert_eq!(
        reloaded_ov
            .nodes()
            .get("hero")
            .and_then(|m| m.get("x")),
        Some(&json!(500)),
        "skipped dynamic override must remain safely in overrides.json"
    );

    // 3. Re-instantiate ProjectJournal from disk (simulating restart) and Undo -> byte-for-byte restore!
    let fresh_journal = ProjectJournal::new(&dir);
    assert!(fresh_journal.status().expect("status").can_undo);
    let undo_res = fresh_journal.undo(EditActor::Human).expect("undo");
    assert_eq!(undo_res.undo_depth, 0);
    assert_eq!(undo_res.redo_depth, 1);

    let restored_tsx = std::fs::read_to_string(&tsx_path).expect("read restored tsx");
    assert_eq!(
        restored_tsx, original_tsx,
        "ProjectJournal::undo must restore original video.tsx byte-for-byte"
    );
    let restored_ov = OverridesStore::load(&dir).expect("read restored overrides");
    assert_eq!(
        restored_ov.total_prop_count(),
        5,
        "undo must restore original overrides.json atomically"
    );

    // 4. Redo reapplies cleanly
    let redo_res = fresh_journal.redo(EditActor::Human).expect("redo");
    assert_eq!(redo_res.undo_depth, 1);
    assert_eq!(
        std::fs::read_to_string(&tsx_path).expect("read redone tsx"),
        patched_tsx
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn agent_on_hold_blocks_agent_writes_and_allows_human_writes() {
    let dir = make_temp_dir("agent_hold");
    let tsx_path = dir.join("video.tsx");
    let trust_file = dir.join("trust.json");
    let src = r#"export const config = { width: 320, height: 180, fps: 30, duration: 1.0 };
export default function Video() {
  return <Video><Text id="t1" x={40} y={40} fontSize={28}>HOLD TEST</Text></Video>;
}
"#;
    atomic_write_text(&tsx_path, src).expect("write tsx");

    let hold = AgentHoldLock::new(&dir);
    assert!(!hold.is_on_hold());
    hold.set_hold(true, "Human reviewing color grade")
        .expect("enable hold");
    assert!(hold.is_on_hold());

    let journal = ProjectJournal::new(&dir);
    let agent_write = journal.record_write(EditActor::Agent, "AI tweak", &tsx_path, "// blocked");
    assert!(
        matches!(agent_write, Err(ServiceError::AgentOnHold { .. })),
        "expected AgentOnHold for agent journal write, got {agent_write:?}"
    );

    let mut svc = UnifiedProjectService::with_config(
        TrustManager::with_file(&trust_file),
        GpuPreference::HighPerformance,
    );
    svc.open(&tsx_path, Some((320, 180))).expect("open");

    let agent_ov = svc.set_override(EditActor::Agent, "t1", "fontSize", json!(60));
    assert!(
        matches!(agent_ov, Err(ServiceError::AgentOnHold { .. })),
        "expected AgentOnHold for agent override write, got {agent_ov:?}"
    );

    // Human writes MUST still succeed while AGENT_ON_HOLD is active
    svc.set_override(EditActor::Human, "t1", "fontSize", json!(44))
        .expect("human override must succeed while held");
    let agent_wb = svc.apply_writeback(EditActor::Agent, None);
    assert!(
        matches!(agent_wb, Err(ServiceError::AgentOnHold { .. })),
        "expected AgentOnHold for agent writeback, got {agent_wb:?}"
    );

    // Release hold -> agent writes now succeed cleanly
    svc.set_agent_hold(&dir, false, "").expect("release hold");
    assert!(!svc.is_agent_on_hold(&dir));
    let wb_ok = svc
        .apply_writeback(EditActor::Agent, None)
        .expect("agent writeback succeeds after hold release");
    assert_eq!(wb_ok.applied, 1);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn workspace_trust_blocks_python_layer_and_external_reads_until_trusted() {
    let dir = make_temp_dir("workspace_trust");
    let trust_file = dir.join("isolated_trusted_workspaces.json");
    let proj_dir = dir.join("untrusted_proj");
    std::fs::create_dir_all(&proj_dir).expect("create proj dir");

    let py_script = proj_dir.join("sim.py");
    atomic_write_text(&py_script, "def render_frame(req):\n    return None\n").expect("write sim");

    let tsx_path = proj_dir.join("video.tsx");
    let tsx_src = r##"export const config = { width: 320, height: 180, fps: 30, duration: 1.0 };
export default function Video() {
  return (
    <Video background="#101420">
      <PythonLayer id="py-fx" src="./sim.py" width={64} height={64} />
    </Video>
  );
}
"##;
    atomic_write_text(&tsx_path, tsx_src).expect("write tsx");

    let trust_mgr = TrustManager::with_file(&trust_file);
    assert!(!trust_mgr.is_trusted(&proj_dir));
    assert_eq!(trust_mgr.policy_for(&proj_dir), TrustPolicy::SafePreview);

    // Out-of-tree read must be blocked under SafePreview
    let outside = dir.join("secret_outside.png");
    let ext_check = trust_mgr.check_asset_read_allowed(&proj_dir, &outside);
    assert!(
        matches!(ext_check, Err(ServiceError::UntrustedWorkspace { .. })),
        "expected UntrustedWorkspace for out-of-tree read, got {ext_check:?}"
    );

    // Opening succeeds safely, while evaluating `<PythonLayer>` MUST be blocked under SafePreview
    let mut sess = ProjectSession::open(&tsx_path, trust_mgr.clone(), Some((320, 180)))
        .expect("open untrusted project safely");
    let clock = sess.active().base_clock().expect("clock");
    let eval_res = sess.eval_frame(clock);
    assert!(
        matches!(
            eval_res,
            Err(ServiceError::UntrustedWorkspace { ref feature, .. }) if feature == "PythonLayer"
        ),
        "expected UntrustedWorkspace(PythonLayer) under SafePreview, got {eval_res:?}"
    );

    // Explicitly trust workspace -> persists to JSON & enables trusted policy
    let state = trust_mgr
        .trust_workspace(&proj_dir)
        .expect("trust workspace");
    assert!(state.trusted && state.allow_python_layer && state.allow_web_layer);

    let reloaded_mgr = TrustManager::with_file(&trust_file);
    assert!(reloaded_mgr.is_trusted(&proj_dir));
    assert_eq!(reloaded_mgr.policy_for(&proj_dir), TrustPolicy::Trusted);
    reloaded_mgr
        .check_asset_read_allowed(&proj_dir, &outside)
        .expect("trusted workspace allows external reads");

    // Revoking trust reverts cleanly to SafePreview
    reloaded_mgr
        .revoke_workspace(&proj_dir)
        .expect("revoke trust");
    assert_eq!(reloaded_mgr.policy_for(&proj_dir), TrustPolicy::SafePreview);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn notify_hot_reload_swaps_valid_edit_and_preserves_last_good_on_syntax_error() {
    let dir = make_temp_dir("hot_reload");
    let trust_file = dir.join("trust.json");
    let tsx_path = dir.join("video.tsx");

    let v1 = r##"export const config = { width: 320, height: 180, fps: 30, duration: 1.0 };
export default function Video() {
  return (
    <Video background="#090c14">
      <Text id="banner" x={20} y={40} fontSize={28} color="#22d3ee">INITIAL</Text>
    </Video>
  );
}
"##;
    atomic_write_text(&tsx_path, v1).expect("write v1");

    let mut session = ProjectSession::open(
        &tsx_path,
        TrustManager::with_file(&trust_file),
        Some((320, 180)),
    )
    .expect("open v1");
    let mut watcher = ProjectWatcher::start(&dir, 25).expect("start watcher");

    let clock = session.active().base_clock().expect("clock");
    let (_, nodes_v1) = session.eval_frame(clock).expect("eval v1");
    assert_eq!(
        nodes_v1
            .iter()
            .find(|n| n.id == "banner")
            .and_then(|n| n.props.get("text"))
            .and_then(|v| v.as_str()),
        Some("INITIAL")
    );

    // Small settle delay so initial directory creation events don't race our edit
    std::thread::sleep(Duration::from_millis(80));
    let _ = watcher.poll_reload(&mut session);

    // 1. Valid edit -> hot-reloads live
    let v2 = v1.replace("INITIAL", "LIVE_UPDATED");
    atomic_write_text(&tsx_path, &v2).expect("write v2");
    let outcome_v2 = watcher
        .wait_for_reload(&mut session, Duration::from_secs(3))
        .expect("expected notify reload event for valid edit");
    assert!(
        matches!(outcome_v2, ReloadOutcome::Reloaded { .. }),
        "expected Reloaded outcome, got {outcome_v2:?}"
    );
    assert!(session.last_reload_error().is_none());

    let (plan_v2, nodes_v2) = session.eval_frame(clock).expect("eval v2");
    assert_eq!(
        nodes_v2
            .iter()
            .find(|n| n.id == "banner")
            .and_then(|n| n.props.get("text"))
            .and_then(|v| v.as_str()),
        Some("LIVE_UPDATED")
    );

    // Render v2 baseline on GPU
    let mut gpu = GpuRenderer::new(GpuPreference::HighPerformance).expect("gpu");
    let audio = *session.active().audio_timeline().frame_at(0);
    let good_frame = gpu.render_frame(clock, &audio, &plan_v2).expect("render v2");

    // 2. Deliberate syntax error on line 5 -> preserves last-good frame & surfaces exact line:col!
    let broken = "export const config = { width: 320, height: 180, fps: 30, duration: 1.0 };\n\
export default function Video() {\n\
  return (\n\
    <Video>\n\
      <Text id=\"banner\" x={;;; broken_syntax !} />\n\
    </Video>\n\
  );\n\
}\n";
    atomic_write_text(&tsx_path, broken).expect("write broken tsx");
    let outcome_err = watcher
        .wait_for_reload(&mut session, Duration::from_secs(3))
        .expect("expected notify reload event for syntax error");

    match outcome_err {
        ReloadOutcome::PreservedLastGood { diagnostic } => {
            assert_eq!(diagnostic.line, 5, "expected exact syntax error on line 5: {diagnostic:?}");
            assert!(diagnostic.col >= 1, "expected 1-based col: {diagnostic:?}");
            assert!(!diagnostic.message.is_empty());
        }
        other => panic!("expected PreservedLastGood on syntax error, got {other:?}"),
    }
    assert!(session.last_reload_error().is_some());

    // Last-good frame MUST still evaluate & render bit-identically!
    let (plan_still_good, nodes_still_good) =
        session.eval_frame(clock).expect("last-good project must remain healthy");
    assert_eq!(
        nodes_still_good
            .iter()
            .find(|n| n.id == "banner")
            .and_then(|n| n.props.get("text"))
            .and_then(|v| v.as_str()),
        Some("LIVE_UPDATED")
    );
    let still_good_frame = gpu
        .render_frame(clock, &audio, &plan_still_good)
        .expect("render preserved frame");
    assert_eq!(
        still_good_frame.rgba8, good_frame.rgba8,
        "preserved last-good frame must match healthy v2 pixel-for-pixel"
    );

    // 3. Fix syntax error -> clears diagnostic and swaps cleanly
    let v3 = v1.replace("INITIAL", "RECOVERED");
    atomic_write_text(&tsx_path, &v3).expect("write v3");
    let outcome_v3 = watcher
        .wait_for_reload(&mut session, Duration::from_secs(3))
        .expect("expected notify reload on recovery");
    assert!(matches!(outcome_v3, ReloadOutcome::Reloaded { .. }));
    assert!(session.last_reload_error().is_none());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn gpu_canvas_inbox_full_lifecycle_with_mask_png_and_hit_node_source() {
    let dir = make_temp_dir("canvas_inbox");
    let trust_file = dir.join("trust.json");
    let tsx_path = dir.join("video.tsx");

    let src = r##"export const config = { width: 640, height: 360, fps: 60, duration: 2.0 };
export default function Video() {
  return (
    <Video background="#080a12">
      <Shape2D id="bg-card" shape="rounded_rect" cx={320} cy={180} width={520} height={260} fill="#121826" />
      <Text id="hero-title" x={120} y={100} width={320} height={60} fontSize={36} color="#ffffff">NEON STAGE</Text>
    </Video>
  );
}
"##;
    atomic_write_text(&tsx_path, src).expect("write tsx");

    let mut sess = ProjectSession::open(
        &tsx_path,
        TrustManager::with_file(&trust_file),
        Some((640, 360)),
    )
    .expect("open");
    let clock = sess.active().base_clock().expect("clock").at_frame(15);
    let (plan, nodes) = sess.eval_frame(clock).expect("eval");

    let mut gpu = GpuRenderer::new(GpuPreference::HighPerformance).expect("gpu");
    let audio = *sess.active().audio_timeline().frame_at(15);
    let rendered = gpu.render_frame(clock, &audio, &plan).expect("render");

    // Create inbox request targeting hero-title (around x=120..300, y=100..150 on 640x360)
    let created = CanvasInbox::create_request(
        &dir,
        CreateInboxInput {
            prompt: "Make hero title brighter cyan and slightly larger".into(),
            frame: 15,
            seconds: clock.seconds(),
            beat_index: Some(0.5),
            section_id: Some("intro".into()),
            canvas_width: 640,
            canvas_height: 360,
            mask_kind: InboxMaskKind::Brush,
            box_norm: Some(NormRect {
                x: 115.0 / 640.0,
                y: 95.0 / 360.0,
                w: 220.0 / 640.0,
                h: 65.0 / 360.0,
            }),
            brush_strokes_norm: vec![vec![
                NormPoint {
                    x: 140.0 / 640.0,
                    y: 120.0 / 360.0,
                },
                NormPoint {
                    x: 280.0 / 640.0,
                    y: 125.0 / 360.0,
                },
            ]],
            brush_radius_px: 14.0,
            nodes,
            frame_rgba8: Some(rendered.rgba8),
        },
    )
    .expect("create_request");

    assert_eq!(created.status, InboxStatus::Open);
    assert!(
        !created.hit_nodes.is_empty(),
        "expected at least one hit node"
    );
    let top_hit = &created.hit_nodes[0];
    assert_eq!(
        top_hit.id, "hero-title",
        "tighter hero-title node should rank above bg-card: {:?}",
        created.hit_nodes
    );
    assert_eq!(top_hit.file.as_deref(), Some("video.tsx"));
    assert_eq!(top_hit.line, Some(6), "exact TSX line for hero-title");
    assert!(top_hit.col.is_some_and(|c| c >= 1));

    // Verify mask PNG and frame PNG decode cleanly with non-zero mask alpha
    let mask_abs = dir.join(&created.mask_path);
    assert!(mask_abs.is_file());
    let mask_dec = png::Decoder::new(std::io::BufReader::new(File::open(&mask_abs).expect("open mask")));
    let mut mask_reader = mask_dec.read_info().expect("mask png header");
    let mut mask_buf = vec![0u8; mask_reader.output_buffer_size().expect("mask buf size")];
    let mask_info = mask_reader.next_frame(&mut mask_buf).expect("decode mask");
    assert_eq!((mask_info.width, mask_info.height), (640, 360));
    let opaque_mask_px = mask_buf[..mask_info.buffer_size()]
        .chunks_exact(4)
        .filter(|px| px[3] > 0)
        .count();
    assert!(
        opaque_mask_px > 500,
        "expected rasterized brush mask pixels, got {opaque_mask_px}"
    );

    let frame_rel = created.frame_path.as_deref().expect("frame_path present");
    assert!(dir.join(frame_rel).is_file());

    // Lifecycle: list -> get -> claim -> ask -> answer -> done
    let open_list = CanvasInbox::list_requests(&dir, Some(InboxStatus::Open)).expect("list");
    assert_eq!(open_list.len(), 1);
    assert_eq!(open_list[0].id, created.id);

    let fetched = CanvasInbox::get_request(&dir, &created.id).expect("get");
    assert_eq!(fetched.prompt, created.prompt);

    let claimed = CanvasInbox::claim_request(&dir, &created.id).expect("claim");
    assert_eq!(claimed.status, InboxStatus::Claimed);

    let asked = CanvasInbox::ask_questions(
        &dir,
        &created.id,
        vec![InboxQuestion {
            id: "q1".into(),
            prompt: "Should the cyan glow also trigger HDR bloom?".into(),
            options: vec![
                InboxQuestionOption {
                    id: "yes".into(),
                    label: "Yes, subtle neon bloom".into(),
                },
                InboxQuestionOption {
                    id: "no".into(),
                    label: "No, crisp flat SDR cyan".into(),
                },
            ],
        }],
    )
    .expect("ask");
    assert_eq!(asked.status, InboxStatus::Asking);
    assert_eq!(asked.questions.len(), 1);

    let answered = CanvasInbox::answer_questions(
        &dir,
        &created.id,
        vec![InboxAnswer {
            question_id: "q1".into(),
            answer: "yes".into(),
            answered_at_ms: 0,
        }],
    )
    .expect("answer");
    assert_eq!(answered.status, InboxStatus::Claimed);
    assert_eq!(answered.answers.len(), 1);
    assert_eq!(answered.answers[0].answer, "yes");

    let completed = CanvasInbox::complete_request(
        &dir,
        &created.id,
        "Updated hero-title to HDR cyan #22eeff with fontSize 44 and subtle bloom.",
    )
    .expect("complete");
    assert_eq!(completed.status, InboxStatus::Done);
    assert!(completed.summary.as_deref().is_some_and(|s| s.contains("HDR cyan")));

    let done_list = CanvasInbox::list_requests(&dir, Some(InboxStatus::Done)).expect("list done");
    assert_eq!(done_list.len(), 1);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn tsx_load_and_summary_do_not_evict_frame_zero_glyph_bitmaps() {
    let dir = make_temp_dir("glyph_no_evict");
    let trust_file = dir.join("trust.json");
    let tsx_path = dir.join("video.tsx");

    let src = r##"export const config = { width: 320, height: 180, fps: 30, duration: 1.0 };
export default function Video() {
  return (
    <Video background="#000000">
      <Text id="hero" x={20} y={50} width={280} height={80} fontSize={48} color="#ffffff">VMOTION</Text>
    </Video>
  );
}
"##;
    atomic_write_text(&tsx_path, src).expect("write tsx");

    let mut sess = ProjectSession::open(
        &tsx_path,
        TrustManager::with_file(&trust_file),
        Some((320, 180)),
    )
    .expect("open tsx");
    // Calling summary() before first render must NOT consume glyphs from runtime.text_engine()
    let summary = sess.summary().expect("summary");
    assert!(summary.nodes.iter().any(|n| n.id == "hero"));

    let clock0 = sess.active().base_clock().expect("clock0");
    let (plan, _) = sess.eval_frame(clock0).expect("eval frame 0");
    assert!(
        !plan.text_glyphs.is_empty(),
        "expected shaped text glyphs on frame 0"
    );
    assert!(
        !plan.glyph_bitmaps.is_empty(),
        "frame 0 MUST emit fresh GlyphBitmaps to GPU (probe/summary must not evict them)"
    );

    let mut gpu = GpuRenderer::new(GpuPreference::HighPerformance).expect("gpu");
    let audio = *sess.active().audio_timeline().frame_at(0);
    let rendered = gpu.render_frame(clock0, &audio, &plan).expect("render");
    let lit_pixels = rendered
        .rgba8
        .chunks_exact(4)
        .filter(|px| px[0] > 180 && px[1] > 180 && px[2] > 180)
        .count();
    assert!(
        lit_pixels > 100,
        "rendered white text on black background must have bright glyph pixels, got {lit_pixels}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}
