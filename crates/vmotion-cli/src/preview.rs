//! Native Real-Time Interactive GPU Preview Window (`vmotion preview <project>`).
//!
//! Powered by:
//! - `vmotion-service` [`UnifiedProjectService`] (`open_with_watch` + `< 50ms` `notify` hot-reload
//!   preserving the last-good frame on syntax or validation errors across `video.tsx`, `.vmotion.json`,
//!   `.vmmusic.json`, `.vm3d.json`, `.otio`, and `.fcpxml`)
//! - `winit 0.30` + `wgpu 31` Swapchain surface presenting directly from `GpuRenderer::render_frame_to_view`
//!   with ZERO CPU readback and aspect-preserving [`ViewportPresentOptions`]
//! - `cpal` [`RealtimeAudioPlayer`] driving an audio-master playback clock (gracefully falling back to
//!   monotonic wall-clock on headless machines).
//!
//! Controls: `Space` play/pause, `M` mute, `Left`/`Right` frame step, `Home`/`0` rewind, `S` PNG snapshot, `Esc` quit.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;
use vmotion_audio::RealtimeAudioPlayer;
use vmotion_gpu::ViewportPresentOptions;
use vmotion_service::{ExportRequest, ExportTarget, ReloadOutcome, UnifiedProjectService};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Window, WindowId};

struct PreviewApp {
    project_path: PathBuf,
    service: UnifiedProjectService,
    audio_player: RealtimeAudioPlayer,
    window: Option<Arc<Window>>,
    surface: Option<wgpu::Surface<'static>>,
    surface_config: Option<wgpu::SurfaceConfiguration>,
    cur_frame: u64,
    fps_window_start: Instant,
    fps_frames: u32,
    measured_fps: f64,
}

impl PreviewApp {
    fn new(project_path: PathBuf) -> Result<Self, Box<dyn std::error::Error>> {
        let mut service = UnifiedProjectService::new();
        let audio_track = {
            let sess = service.open_with_watch(&project_path, None, None)?;
            sess.active().audio_track().clone()
        };
        // Eagerly initialize GPU renderer so the Swapchain surface uses the exact same wgpu Instance/Device.
        let _ = service.renderer()?;

        let audio_player = RealtimeAudioPlayer::new(audio_track);
        audio_player.set_looping(true);
        audio_player.play();

        Ok(Self {
            project_path,
            service,
            audio_player,
            window: None,
            surface: None,
            surface_config: None,
            cur_frame: 0,
            fps_window_start: Instant::now(),
            fps_frames: 0,
            measured_fps: 0.0,
        })
    }

    fn total_frames(&self) -> u64 {
        self.service
            .session()
            .map(|s| s.active().total_frames().max(1))
            .unwrap_or(1)
    }

    fn project_title(&self) -> String {
        self.service
            .session()
            .map(|s| s.active().title())
            .unwrap_or_else(|| "Vmotion Preview".to_owned())
    }

    fn poll_hot_reload(&mut self) {
        let Some(outcome) = self.service.poll_hot_reload() else {
            return;
        };
        match outcome {
            ReloadOutcome::Reloaded { elapsed_ms } => {
                let was_playing = self.audio_player.is_playing();
                let was_muted = self.audio_player.clock().is_muted();
                let cur_sec = self.audio_player.clock().current_seconds();
                if let Some(sess) = self.service.session() {
                    let next_player =
                        RealtimeAudioPlayer::new(sess.active().audio_track().clone());
                    next_player.set_looping(true);
                    next_player.set_muted(was_muted);
                    next_player.seek(cur_sec);
                    if was_playing {
                        next_player.play();
                    }
                    self.audio_player = next_player;
                    let total = sess.active().total_frames().max(1);
                    self.cur_frame = self.cur_frame.min(total - 1);
                }
                eprintln!(
                    "[vmotion-preview] Hot-reloaded {} ({elapsed_ms} ms)",
                    self.project_path.display()
                );
            }
            ReloadOutcome::PreservedLastGood { diagnostic } => {
                eprintln!(
                    "[vmotion-preview] Preserved last-good frame ({}:{}:{}): {}",
                    diagnostic.file, diagnostic.line, diagnostic.col, diagnostic.message
                );
            }
        }
    }

    fn save_instant_snapshot(&mut self) {
        let snap_path = self
            .project_path
            .with_file_name(format!("preview-frame-{:04}.png", self.cur_frame));
        let req = ExportRequest {
            output_path: snap_path.clone(),
            target: ExportTarget::Snapshot {
                time_sec: None,
                frame: Some(self.cur_frame),
                width: None,
                height: None,
            },
        };
        match self.service.export(req) {
            Ok(res) => eprintln!(
                "[vmotion-preview] Saved snapshot -> {} ({} bytes)",
                res.output_path, res.file_bytes
            ),
            Err(err) => eprintln!("[vmotion-preview] Snapshot failed: {err}"),
        }
    }

    fn seek_to_frame(&mut self, frame: u64) {
        let total = self.total_frames();
        let clamped = frame.min(total - 1);
        self.cur_frame = clamped;
        if let Some(sess) = self.service.session() {
            let sec = sess.active().fps().frame_to_seconds(clamped);
            self.audio_player.seek(sec);
        }
    }

    fn render_current_frame(&mut self) {
        self.poll_hot_reload();

        let Some(sess_meta) = self.service.session().map(|s| {
            (
                s.active().base_clock().ok(),
                s.active().fps(),
                s.active().total_frames().max(1),
                s.active().title(),
            )
        }) else {
            return;
        };
        let (Some(base_clock), fps, total_frames, title) = sess_meta else {
            return;
        };

        if self.audio_player.is_playing() {
            let audio_sec = self.audio_player.clock().current_seconds();
            self.cur_frame = fps.seconds_to_frame(audio_sec) % total_frames;
        }

        let clk = base_clock.at_frame(self.cur_frame);
        let Some(audio_frame) = self
            .service
            .session()
            .map(|s| *s.active().audio_timeline().frame_at(self.cur_frame))
        else {
            return;
        };
        let Ok((plan, _)) = self.service.eval_frame(clk) else {
            return;
        };

        let (Some(surface), Some(cfg)) = (self.surface.as_ref(), self.surface_config.as_ref())
        else {
            return;
        };
        let Ok(renderer) = self.service.renderer() else {
            return;
        };

        let frame_tex = match surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(tex)
            | wgpu::CurrentSurfaceTexture::Suboptimal(tex) => tex,
            wgpu::CurrentSurfaceTexture::Lost | wgpu::CurrentSurfaceTexture::Outdated => {
                surface.configure(&renderer.ctx.device, cfg);
                return;
            }
            _ => return,
        };

        let non_srgb_fmt = cfg.format.remove_srgb_suffix();
        let view = frame_tex.texture.create_view(&wgpu::TextureViewDescriptor {
            format: Some(non_srgb_fmt),
            ..Default::default()
        });

        let _ = renderer.render_frame_to_view(
            &view,
            non_srgb_fmt,
            Some(ViewportPresentOptions::full_surface(cfg.width, cfg.height)),
            clk,
            &audio_frame,
            &plan,
        );
        renderer.ctx.queue.present(frame_tex);

        self.fps_frames += 1;
        let dt = self.fps_window_start.elapsed().as_secs_f64();
        if dt >= 0.4 {
            self.measured_fps = f64::from(self.fps_frames) / dt;
            self.fps_frames = 0;
            self.fps_window_start = Instant::now();
            if let Some(win) = &self.window {
                let state = if self.audio_player.is_playing() {
                    "PLAY"
                } else {
                    "PAUSE"
                };
                let mute = if self.audio_player.clock().is_muted() {
                    " [MUTE]"
                } else {
                    ""
                };
                win.set_title(&format!(
                    "Vmotion v2 Preview | {title} | {state}{mute} {:04}/{total_frames} ({:.2}s) | {:.1} FPS | [Space/M/Arrows/S]",
                    self.cur_frame,
                    clk.seconds(),
                    self.measured_fps
                ));
            }
        }
    }
}

impl ApplicationHandler for PreviewApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title(format!("Vmotion v2 Preview | {}", self.project_title()))
            .with_inner_size(LogicalSize::new(1280.0, 720.0));
        let Ok(win) = event_loop.create_window(attrs) else {
            event_loop.exit();
            return;
        };
        let win = Arc::new(win);
        let Ok(renderer) = self.service.renderer() else {
            event_loop.exit();
            return;
        };
        let Ok(surface) = renderer.ctx.instance.create_surface(win.clone()) else {
            event_loop.exit();
            return;
        };
        let caps = surface.get_capabilities(&renderer.ctx.adapter);
        let Some(preferred_fmt) = caps
            .formats
            .iter()
            .copied()
            .find(|f| {
                matches!(
                    f,
                    wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Rgba8Unorm
                )
            })
            .or_else(|| caps.formats.first().copied())
        else {
            event_loop.exit();
            return;
        };
        let Some(&alpha_mode) = caps.alpha_modes.first() else {
            event_loop.exit();
            return;
        };

        let size = win.inner_size();
        let non_srgb = preferred_fmt.remove_srgb_suffix();
        let view_formats = if non_srgb != preferred_fmt {
            vec![non_srgb]
        } else {
            vec![]
        };
        let cfg = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: preferred_fmt,
            color_space: wgpu::SurfaceColorSpace::Auto,
            width: size.width.max(2),
            height: size.height.max(2),
            present_mode: wgpu::PresentMode::AutoVsync,
            desired_maximum_frame_latency: 2,
            alpha_mode,
            view_formats,
        };
        surface.configure(&renderer.ctx.device, &cfg);
        self.window = Some(win);
        self.surface = Some(surface);
        self.surface_config = Some(cfg);
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(new_size) => {
                if new_size.width >= 2
                    && new_size.height >= 2
                    && let (Some(surface), Some(cfg)) =
                        (self.surface.as_ref(), self.surface_config.as_mut())
                    && let Ok(renderer) = self.service.renderer()
                {
                    cfg.width = new_size.width;
                    cfg.height = new_size.height;
                    surface.configure(&renderer.ctx.device, cfg);
                }
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                let total = self.total_frames();
                match event.physical_key {
                    PhysicalKey::Code(KeyCode::Escape) => event_loop.exit(),
                    PhysicalKey::Code(KeyCode::Space) => {
                        let next_play = !self.audio_player.is_playing();
                        self.audio_player.set_playing(next_play);
                    }
                    PhysicalKey::Code(KeyCode::KeyM) => {
                        let next_mute = !self.audio_player.clock().is_muted();
                        self.audio_player.set_muted(next_mute);
                    }
                    PhysicalKey::Code(KeyCode::ArrowRight) => {
                        self.audio_player.pause();
                        self.seek_to_frame((self.cur_frame + 1) % total);
                    }
                    PhysicalKey::Code(KeyCode::ArrowLeft) => {
                        self.audio_player.pause();
                        let prev = if self.cur_frame == 0 {
                            total - 1
                        } else {
                            self.cur_frame - 1
                        };
                        self.seek_to_frame(prev);
                    }
                    PhysicalKey::Code(KeyCode::Home) | PhysicalKey::Code(KeyCode::Digit0) => {
                        self.seek_to_frame(0);
                    }
                    PhysicalKey::Code(KeyCode::KeyS) => self.save_instant_snapshot(),
                    _ => {}
                }
            }
            WindowEvent::RedrawRequested => {
                self.render_current_frame();
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, _event_loop: &ActiveEventLoop) {
        if let Some(win) = &self.window {
            win.request_redraw();
        }
    }
}

/// Launch the interactive native OS preview window for `<project_path>`.
pub(crate) fn run_preview_window(project_path: PathBuf) -> Result<(), Box<dyn std::error::Error>> {
    let event_loop = EventLoop::new()?;
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut app = PreviewApp::new(project_path)?;
    event_loop.run_app(&mut app)?;
    Ok(())
}
