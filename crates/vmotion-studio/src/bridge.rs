//! Stateful Studio host bridge coordinating `vmotion-service`, `cpal` Audio-Master playback,
//! zero-copy `wgpu` viewport rendering, `< 50ms` hot-reload watching, and `studio-ui` IPC events.

use crate::assets::{SharedViewportFrame, new_shared_viewport_frame};
use crate::ipc_handlers::dispatch_ipc_request;
use crate::ipc_types::{
    DiagnosticsStateUi, EditInspectorState, HostEvent, InboxRequestUi, IpcRequest, IpcResponse,
    StudioStateUi, TransportState, VideoScopesUi, ViewportFrameReadyUi, WorkspaceMode,
};
use crate::starter_project::default_startup_project;
use crate::state_builder::{
    build_forge3d_state, build_hot_reload_error, build_inbox_request_ui,
    build_motion_nodes_and_overrides, build_music_state, build_project_meta,
    build_timeline_and_edit_inspector, build_transport_state, build_video_scopes_ui,
};
use crate::viewport::ViewportEngine;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};
use vmotion_audio::{AudioTrack, RealtimeAudioPlayer};
use vmotion_core::FramePlan;
use vmotion_gpu::GpuPreference;
use vmotion_nle::compute_frame_scopes;
use vmotion_runtime::EvaluatedNodeMeta;
use vmotion_service::{
    DEFAULT_HOT_RELOAD_DEBOUNCE_MS, JournalStatus, ProjectKind, ReloadOutcome, TrustManager,
    UnifiedProjectService,
};

/// Authoritative Rust host backing `vmotion-studio` (interactive desktop and headless tests).
pub struct StudioBridge {
    /// Unified Layer 3 service owning the open project session, hot-reload watcher, and shared GPU renderer.
    pub(crate) service: UnifiedProjectService,
    /// Real-time `cpal` Audio-Master player driving synchronized playback.
    pub(crate) audio_player: RealtimeAudioPlayer,
    /// Zero-copy `wgpu` Swapchain viewport controller.
    pub(crate) viewport: ViewportEngine,
    /// Active Studio top-bar workspace tab.
    pub(crate) workspace: WorkspaceMode,
    /// Currently selected timeline clip ID.
    pub(crate) selected_clip_id: Option<String>,
    /// Currently selected motion node ID.
    pub(crate) selected_motion_node_id: Option<String>,
    /// Active Music workspace pattern ID.
    pub(crate) music_active_pattern_id: Option<String>,
    /// Selected Music workspace channel ID.
    pub(crate) music_selected_channel_id: Option<String>,
    /// Music step-sequencer column count (`16` or `32`).
    pub(crate) music_step_count: u32,
    /// Selected 3D Forge node ID.
    pub(crate) forge3d_selected_node_id: Option<String>,
    /// Selected 3D Forge animation clip ID.
    pub(crate) forge3d_active_animation_id: Option<String>,
    /// Most recent `.glb` export path in 3D Forge.
    pub(crate) forge3d_last_glb_path: Option<String>,
    /// Fallback edit inspector state for non-NLE projects.
    pub(crate) fallback_inspector: EditInspectorState,
    /// Most recently computed AI-readable video scopes.
    pub(crate) last_scopes: VideoScopesUi,
    /// Current hot-reload and visual audit diagnostics.
    pub(crate) diagnostics: DiagnosticsStateUi,
    /// Cached evaluated node metadata for the currently displayed frame.
    pub(crate) last_eval_nodes: Vec<EvaluatedNodeMeta>,
    /// Last frame index presented to the Swapchain (avoid redundant renders when paused & clean).
    pub(crate) last_presented_frame: Option<u64>,
    /// Dirty flag forcing an immediate GPU viewport redraw.
    pub(crate) frame_dirty: bool,
    /// When `true`, uses headless monotonic audio clock & skips blocking native OS file dialogs.
    pub(crate) headless_mode: bool,
    /// Outgoing Host → UI events waiting to be flushed into WebView2.
    pub(crate) outgoing_events: Vec<HostEvent>,
    /// Channel sender cloned into background export worker threads.
    pub(crate) async_event_tx: Sender<HostEvent>,
    /// Channel receiver drained on every Studio tick.
    pub(crate) async_event_rx: Receiver<HostEvent>,
    /// Throttle anchor for ~30Hz `transport_tick` emission while playing.
    last_transport_emit: Instant,
    /// Throttle anchor for ~4Hz `perf_frame` telemetry emission.
    last_perf_emit: Instant,
    /// Throttle anchor for ~2Hz external Canvas Inbox directory polling.
    last_inbox_poll: Instant,
    /// Serialized snapshot of last inbox list for change detection.
    last_inbox_digest: String,
    /// Count of real IPC requests handled from WebView2 or automated self-test.
    ipc_requests_handled: u64,
    /// Latest live GPU RGBA8 frame packet served to WebView2 over `vmotion://localhost/viewport-frame`.
    shared_frame: SharedViewportFrame,
}

impl StudioBridge {
    /// Open `project_path` (or materialize the built-in starter project if `None`) and build a live `StudioBridge`.
    pub fn open(
        project_path: Option<&Path>,
        trust_manager: Option<TrustManager>,
        headless_mode: bool,
    ) -> Result<Self, String> {
        let is_builtin_starter = project_path.is_none();
        let entry = match project_path {
            Some(p) => p.to_path_buf(),
            None => default_startup_project()?,
        };
        let tm = trust_manager.unwrap_or_default();
        if is_builtin_starter
            && let Some(starter_dir) = entry.parent()
        {
            let _ = tm.trust_workspace(starter_dir);
        }
        let mut service = UnifiedProjectService::with_config(tm, GpuPreference::HighPerformance);
        service
            .open_with_watch(&entry, None, Some(DEFAULT_HOT_RELOAD_DEBOUNCE_MS))
            .map_err(|e| format!("failed to open project '{}': {e}", entry.display()))?;

        let (initial_track, initial_workspace) = match service.session() {
            Some(sess) => (
                sess.active().audio_track().clone(),
                infer_workspace_for_session(sess),
            ),
            None => (
                AudioTrack {
                    sample_rate: 48_000,
                    channels: 2,
                    samples: vec![0.0; 48_000 * 2],
                },
                WorkspaceMode::Motion,
            ),
        };

        let audio_player = build_audio_player(initial_track, headless_mode);
        audio_player.set_looping(true);
        let (async_event_tx, async_event_rx) = mpsc::channel();
        let now = Instant::now();

        let mut bridge = Self {
            service,
            audio_player,
            viewport: ViewportEngine::new(),
            workspace: initial_workspace,
            selected_clip_id: None,
            selected_motion_node_id: None,
            music_active_pattern_id: None,
            music_selected_channel_id: None,
            music_step_count: 16,
            forge3d_selected_node_id: None,
            forge3d_active_animation_id: None,
            forge3d_last_glb_path: None,
            fallback_inspector: EditInspectorState::default(),
            last_scopes: VideoScopesUi::default(),
            diagnostics: DiagnosticsStateUi::default(),
            last_eval_nodes: Vec::new(),
            last_presented_frame: None,
            frame_dirty: true,
            headless_mode,
            outgoing_events: Vec::new(),
            async_event_tx,
            async_event_rx,
            last_transport_emit: now,
            last_perf_emit: now,
            last_inbox_poll: now,
            last_inbox_digest: String::new(),
            ipc_requests_handled: 0,
            shared_frame: new_shared_viewport_frame(),
        };

        bridge.refresh_frame_eval_cache();
        bridge.last_inbox_digest = bridge.compute_inbox_digest();
        Ok(bridge)
    }

    /// Borrow the underlying [`UnifiedProjectService`].
    #[inline]
    pub fn service(&self) -> &UnifiedProjectService {
        &self.service
    }

    /// Mutably borrow the underlying [`UnifiedProjectService`].
    #[inline]
    pub fn service_mut(&mut self) -> &mut UnifiedProjectService {
        &mut self.service
    }

    /// Borrow the zero-copy [`ViewportEngine`].
    #[inline]
    pub fn viewport(&self) -> &ViewportEngine {
        &self.viewport
    }

    /// Mutably borrow the zero-copy [`ViewportEngine`].
    #[inline]
    pub fn viewport_mut(&mut self) -> &mut ViewportEngine {
        &mut self.viewport
    }

    /// Clone the thread-safe handle to the latest rendered live GPU frame for `wry` custom-protocol serving.
    #[inline]
    pub fn shared_frame(&self) -> SharedViewportFrame {
        self.shared_frame.clone()
    }

    /// Borrow the active [`RealtimeAudioPlayer`].
    #[inline]
    pub fn audio_player(&self) -> &RealtimeAudioPlayer {
        &self.audio_player
    }

    /// Number of JSON-RPC IPC requests processed so far.
    #[inline]
    pub fn ipc_requests_handled(&self) -> u64 {
        self.ipc_requests_handled
    }

    /// Mark the viewport dirty so the next loop tick renders an updated frame.
    #[inline]
    pub fn mark_dirty(&mut self) {
        self.frame_dirty = true;
    }

    /// Queue a [`HostEvent`] to be pushed to the embedded WebView.
    pub fn push_event(&mut self, event: HostEvent) {
        self.outgoing_events.push(event);
    }

    /// Drain all queued [`HostEvent`]s (including background export worker events).
    pub fn drain_events(&mut self) -> Vec<HostEvent> {
        while let Ok(ev) = self.async_event_rx.try_recv() {
            self.outgoing_events.push(ev);
        }
        std::mem::take(&mut self.outgoing_events)
    }

    /// Parse and handle a raw JSON IPC message from `window.ipc.postMessage(...)`.
    pub fn handle_raw_ipc(&mut self, raw_json: &str) -> IpcResponse {
        match serde_json::from_str::<IpcRequest>(raw_json) {
            Ok(req) => self.handle_ipc_request(req),
            Err(err) => {
                let resp = IpcResponse {
                    id: 0,
                    ok: false,
                    result: None,
                    error: Some(format!("Malformed IPC JSON: {err}")),
                };
                self.push_event(HostEvent::RpcResponse(resp.clone()));
                resp
            }
        }
    }

    /// Execute a parsed [`IpcRequest`], emitting `HostEvent::RpcResponse` plus any state/stream events.
    pub fn handle_ipc_request(&mut self, req: IpcRequest) -> IpcResponse {
        self.ipc_requests_handled = self.ipc_requests_handled.saturating_add(1);
        let req_id = req.id;
        let resp = match dispatch_ipc_request(self, &req.method, &req.params) {
            Ok(result) => IpcResponse {
                id: req_id,
                ok: true,
                result: Some(result),
                error: None,
            },
            Err(err) => IpcResponse {
                id: req_id,
                ok: false,
                result: None,
                error: Some(err),
            },
        };
        self.push_event(HostEvent::RpcResponse(resp.clone()));
        resp
    }

    /// Switch the open project to `path`, restarting the `<= 50ms` hot-reload watcher and audio player.
    pub fn open_project_path(&mut self, path: &Path) -> Result<StudioStateUi, String> {
        self.service
            .open_with_watch(path, None, Some(DEFAULT_HOT_RELOAD_DEBOUNCE_MS))
            .map_err(|e| format!("failed to open '{}': {e}", path.display()))?;
        if let Some(sess) = self.service.session() {
            self.workspace = infer_workspace_for_session(sess);
        }
        self.selected_clip_id = None;
        self.selected_motion_node_id = None;
        self.music_active_pattern_id = None;
        self.music_selected_channel_id = None;
        self.forge3d_selected_node_id = None;
        self.forge3d_active_animation_id = None;
        self.diagnostics.hot_reload_error = None;
        self.viewport.reset_orbit();
        self.viewport.set_selected_bbox(None);
        self.rebuild_audio_player(false);
        self.refresh_frame_eval_cache();
        self.last_inbox_digest = self.compute_inbox_digest();
        self.frame_dirty = true;
        let snapshot = self.build_studio_state()?;
        self.push_event(HostEvent::StateSnapshot(Box::new(snapshot.clone())));
        Ok(snapshot)
    }

    /// Rebuild `RealtimeAudioPlayer` from the active project's mastered PCM track.
    pub fn rebuild_audio_player(&mut self, preserve_position: bool) {
        let was_playing = self.audio_player.is_playing();
        let was_looping = self.audio_player.is_looping();
        let prev_vol = self.audio_player.volume();
        let prev_muted = self.audio_player.is_muted();
        let prev_sec = self.audio_player.current_seconds();

        let track = self
            .service
            .session()
            .map(|s| s.active().audio_track().clone())
            .unwrap_or_else(|| AudioTrack {
                sample_rate: 48_000,
                channels: 2,
                samples: vec![0.0; 48_000 * 2],
            });

        let next = build_audio_player(track, self.headless_mode);
        next.set_looping(was_looping);
        next.set_volume(prev_vol);
        next.set_muted(prev_muted);
        if preserve_position {
            next.seek(prev_sec);
            next.set_playing(was_playing);
        }
        self.audio_player = next;
    }

    /// Current 0-based timeline frame index derived from `AudioMasterClock`.
    pub fn current_frame_index(&self) -> u64 {
        let Some(sess) = self.service.session() else {
            return 0;
        };
        let active = sess.active();
        let fps = active.fps().as_f64().max(1.0);
        let total = active.total_frames().max(1);
        let sec = self
            .audio_player
            .current_seconds()
            .clamp(0.0, active.duration_sec().max(0.0));
        ((sec * fps).round() as u64).min(total.saturating_sub(1))
    }

    /// Build the authoritative [`TransportState`] snapshot.
    pub fn build_transport_snapshot(&self) -> Result<TransportState, String> {
        let sess = self
            .service
            .session()
            .ok_or_else(|| "no project is currently open".to_owned())?;
        let journal = self
            .service
            .journal_status(sess.project_dir())
            .unwrap_or_else(|_| empty_journal_status());
        let clock = self.audio_player.clock();
        Ok(build_transport_state(sess, &clock, &self.viewport, &journal))
    }

    /// Build the complete [`StudioStateUi`] hydration payload matching `studio-ui/src/ipc/types.ts`.
    pub fn build_studio_state(&mut self) -> Result<StudioStateUi, String> {
        let sess = self
            .service
            .session()
            .ok_or_else(|| "no project is currently open".to_owned())?;
        let project_dir = sess.project_dir().to_path_buf();
        let project = build_project_meta(sess);
        let journal = self
            .service
            .journal_status(&project_dir)
            .unwrap_or_else(|_| empty_journal_status());
        let audio_clock = self.audio_player.clock();
        let transport = build_transport_state(sess, &audio_clock, &self.viewport, &journal);
        let trust = self.service.trust_state(&project_dir);

        let (timeline, edit_inspector) = build_timeline_and_edit_inspector(
            sess,
            None,
            self.selected_clip_id.as_deref(),
            transport.seconds,
            self.last_scopes.clone(),
            Some(&self.fallback_inspector),
        );
        self.selected_clip_id = timeline.selected_clip_id.clone();

        let (motion_nodes, overrides) =
            build_motion_nodes_and_overrides(sess, &self.last_eval_nodes);
        if self.selected_motion_node_id.is_none() {
            self.selected_motion_node_id = motion_nodes.first().map(|n| n.id.clone());
        }

        let music = build_music_state(
            sess,
            self.music_active_pattern_id.as_deref(),
            self.music_selected_channel_id.as_deref(),
            self.music_step_count,
        );
        self.music_active_pattern_id = Some(music.active_pattern_id.clone());
        self.music_selected_channel_id = Some(music.selected_channel_id.clone());

        let forge3d = build_forge3d_state(
            sess,
            self.forge3d_selected_node_id.as_deref(),
            self.forge3d_active_animation_id.as_deref(),
            self.forge3d_last_glb_path.as_deref(),
        );
        self.forge3d_selected_node_id = Some(forge3d.selected_node_id.clone());
        self.forge3d_active_animation_id = Some(forge3d.active_animation_id.clone());

        let inbox = self.list_inbox_ui();
        let perf = self.viewport.frame_profile_ui(None);

        let mut diagnostics = self.diagnostics.clone();
        if let Some(err) = sess.last_reload_error() {
            diagnostics.hot_reload_error = Some(build_hot_reload_error(err));
        }

        Ok(StudioStateUi {
            project,
            workspace: self.workspace,
            transport,
            trust,
            timeline,
            edit_inspector,
            motion_nodes,
            selected_motion_node_id: self.selected_motion_node_id.clone(),
            overrides,
            music,
            forge3d,
            perf,
            inbox,
            diagnostics,
        })
    }

    /// List all persisted Canvas Inbox requests formatted for `studio-ui`.
    pub fn list_inbox_ui(&self) -> Vec<InboxRequestUi> {
        let Some(sess) = self.service.session() else {
            return Vec::new();
        };
        let mut items = self
            .service
            .inbox_list(sess.project_dir(), None)
            .unwrap_or_default();
        items.sort_by_key(|a| std::cmp::Reverse(a.created_at_ms));
        items.iter().map(build_inbox_request_ui).collect()
    }

    /// Re-evaluate the current frame metadata (`last_eval_nodes`) and sync GPU selection bbox.
    pub fn refresh_frame_eval_cache(&mut self) {
        let frame_idx = self.current_frame_index();
        let Some(sess) = self.service.session() else {
            return;
        };
        let Ok(base) = sess.active().base_clock() else {
            return;
        };
        let clock = base.at_frame(frame_idx);
        if let Ok(nodes) = sess.active().inspect_nodes(clock) {
            self.last_eval_nodes = nodes;
            self.sync_selected_node_bbox();
        }
    }

    /// Sync the GPU selection box overlay with `selected_motion_node_id`.
    pub fn sync_selected_node_bbox(&mut self) {
        let bbox = self.selected_motion_node_id.as_deref().and_then(|id| {
            self.last_eval_nodes
                .iter()
                .find(|n| n.id == id)
                .map(|n| n.bbox)
        });
        self.viewport.set_selected_bbox(bbox);
    }

    /// Poll `<= 50ms` hot-reload, external Canvas Inbox updates, background exports, and present the
    /// current frame zero-copy to the attached `wgpu::Surface` (when dirty or playing).
    pub fn tick_and_render(&mut self) -> Result<bool, String> {
        // 1. Drain background export events.
        while let Ok(ev) = self.async_event_rx.try_recv() {
            self.outgoing_events.push(ev);
        }

        // 2. Non-blocking <=50ms filesystem hot-reload polling.
        if let Some(outcome) = self.service.poll_hot_reload() {
            match outcome {
                ReloadOutcome::Reloaded { elapsed_ms } => {
                    self.diagnostics.hot_reload_error = None;
                    self.rebuild_audio_player(true);
                    self.refresh_frame_eval_cache();
                    self.frame_dirty = true;
                    self.push_event(HostEvent::HotReloadError(None));
                    if let Ok(snap) = self.build_studio_state() {
                        self.push_event(HostEvent::StateSnapshot(Box::new(snap)));
                    }
                    self.push_event(HostEvent::toast(
                        "info",
                        format!("Hot-reloaded project in {elapsed_ms}ms"),
                    ));
                }
                ReloadOutcome::PreservedLastGood { diagnostic } => {
                    let ui_err = build_hot_reload_error(&diagnostic);
                    self.diagnostics.hot_reload_error = Some(ui_err.clone());
                    self.push_event(HostEvent::HotReloadError(Some(ui_err)));
                }
            }
        }

        // 3. Poll Canvas Inbox directory every ~500ms for external MCP agent updates.
        if self.last_inbox_poll.elapsed() >= Duration::from_millis(500) {
            self.last_inbox_poll = Instant::now();
            let digest = self.compute_inbox_digest();
            if digest != self.last_inbox_digest {
                self.last_inbox_digest = digest;
                let list = self.list_inbox_ui();
                self.push_event(HostEvent::InboxUpdated(list));
            }
        }

        // 4. Determine whether a fresh GPU frame presentation is needed.
        let frame_idx = self.current_frame_index();
        let is_playing = self.audio_player.is_playing();
        let should_present = self.viewport.is_presentation_active()
            && (self.frame_dirty || is_playing || self.last_presented_frame != Some(frame_idx));

        let mut presented = false;
        if should_present {
            let eval_result: Result<(vmotion_core::FrameClock, vmotion_core::AudioGpuFrame, FramePlan, Vec<EvaluatedNodeMeta>), String> =
                (|| {
                    let sess = self
                        .service
                        .session_mut()
                        .ok_or_else(|| "no open project session".to_owned())?;
                    let base = sess
                        .active()
                        .base_clock()
                        .map_err(|e| format!("base_clock error: {e}"))?;
                    let clock = base.at_frame(frame_idx);
                    let audio = *sess.active().audio_timeline().frame_at(frame_idx);
                    let (plan, nodes) = sess
                        .eval_frame(clock)
                        .map_err(|e| format!("eval_frame error: {e}"))?;
                    Ok((clock, audio, plan, nodes))
                })();

            if let Ok((clock, audio, mut plan, nodes)) = eval_result {
                self.last_eval_nodes = nodes;
                self.sync_selected_node_bbox();
                let gpu = self
                    .service
                    .renderer()
                    .map_err(|e| format!("GPU renderer error: {e}"))?;
                if self.viewport.has_surface() {
                    if let Some(_profile) = self.viewport.present_frame(gpu, clock, &audio, &mut plan)? {
                        presented = true;
                        self.last_presented_frame = Some(frame_idx);
                        self.frame_dirty = false;
                    }
                } else {
                    let shared = self.shared_frame.clone();
                    let (seq, width, height) = self
                        .viewport
                        .present_to_shared_frame(gpu, clock, &audio, &mut plan, &shared)?;
                    self.push_event(HostEvent::ViewportFrameReady(ViewportFrameReadyUi {
                        seq,
                        width,
                        height,
                    }));
                    presented = true;
                    self.last_presented_frame = Some(frame_idx);
                    self.frame_dirty = false;
                }
            }
        }

        // 5. Emit throttled `transport_tick` (~30Hz during playback).
        if is_playing
            && self.last_transport_emit.elapsed() >= Duration::from_millis(33)
            && let Ok(t) = self.build_transport_snapshot()
        {
            self.last_transport_emit = Instant::now();
            self.push_event(HostEvent::TransportTick(t));
        }

        // 6. Emit throttled `perf_frame` (~4Hz when presenting).
        if presented && self.last_perf_emit.elapsed() >= Duration::from_millis(250) {
            self.last_perf_emit = Instant::now();
            let perf = self.viewport.frame_profile_ui(None);
            self.push_event(HostEvent::PerfFrame(perf));
        }

        Ok(presented)
    }

    /// Render the current frame to sRGB `RGBA8`, update video scopes, and optionally write a PNG.
    pub fn capture_current_frame_rgba8(
        &mut self,
        output_png: Option<&Path>,
    ) -> Result<(u32, u32, Vec<u8>), String> {
        let frame_idx = self.current_frame_index();
        let (clock, audio, mut plan) = {
            let sess = self
                .service
                .session_mut()
                .ok_or_else(|| "no project is currently open".to_owned())?;
            let base = sess.active().base_clock().map_err(|e| e.to_string())?;
            let clock = base.at_frame(frame_idx);
            let audio = *sess.active().audio_timeline().frame_at(frame_idx);
            let (plan, nodes) = sess.eval_frame(clock).map_err(|e| e.to_string())?;
            self.last_eval_nodes = nodes;
            (clock, audio, plan)
        };
        let gpu = self
            .service
            .renderer()
            .map_err(|e| format!("GPU renderer error: {e}"))?;
        let rendered = self
            .viewport
            .render_rgba8_frame(gpu, clock, &audio, &mut plan)?;
        let scopes = compute_frame_scopes(rendered.width, rendered.height, &rendered.rgba8);
        self.last_scopes = build_video_scopes_ui(&scopes);
        self.push_event(HostEvent::ScopesUpdate(self.last_scopes.clone()));

        if let Some(path) = output_png {
            if let Some(parent) = path.parent()
                && !parent.as_os_str().is_empty()
            {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("failed to create screenshot directory: {e}"))?;
            }
            vmotion_media::write_png(path, rendered.width, rendered.height, &rendered.rgba8)
                .map_err(|e| format!("failed to write screenshot PNG: {e}"))?;
        }
        Ok((rendered.width, rendered.height, rendered.rgba8))
    }

    /// Resolve the active project entry path and root directory.
    pub fn active_paths(&self) -> Result<(PathBuf, PathBuf), String> {
        let sess = self
            .service
            .session()
            .ok_or_else(|| "no project is currently open".to_owned())?;
        Ok((
            sess.entry_path().to_path_buf(),
            sess.project_dir().to_path_buf(),
        ))
    }

    fn compute_inbox_digest(&self) -> String {
        let list = self.list_inbox_ui();
        serde_json::to_string(&list).unwrap_or_default()
    }
}

fn build_audio_player(track: AudioTrack, headless_mode: bool) -> RealtimeAudioPlayer {
    if headless_mode {
        RealtimeAudioPlayer::new_headless(track)
    } else {
        RealtimeAudioPlayer::new(track)
    }
}

fn infer_workspace_for_session(session: &vmotion_service::ProjectSession) -> WorkspaceMode {
    match session.active().kind() {
        ProjectKind::Nle => WorkspaceMode::Edit,
        ProjectKind::Music => WorkspaceMode::Music,
        ProjectKind::Model3d => WorkspaceMode::Forge3d,
        ProjectKind::Tsx => WorkspaceMode::Motion,
        ProjectKind::VmotionJson => {
            if session.active().resolve_nle_sequence().ok().flatten().is_some() {
                WorkspaceMode::Edit
            } else if session.active().resolve_model3d_spec().ok().flatten().is_some() {
                WorkspaceMode::Forge3d
            } else if session.active().resolve_music_song().ok().flatten().is_some() {
                WorkspaceMode::Music
            } else {
                WorkspaceMode::Motion
            }
        }
    }
}

fn empty_journal_status() -> JournalStatus {
    JournalStatus {
        can_undo: false,
        can_redo: false,
        undo_depth: 0,
        redo_depth: 0,
        undo_label: None,
        redo_label: None,
        agent_on_hold: false,
        hold_reason: None,
    }
}
