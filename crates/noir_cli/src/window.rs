//! Windowed player: runs the sample at a fixed 60 Hz and draws it every
//! display refresh. Keys become input actions, so a session can be recorded.
//!
//! The simulation steps through the same [`Runner`] as headless runs, so a
//! recording made here replays headless with identical hashes.

use std::sync::Arc;
use std::time::{Duration, Instant};

use noir_core::replay::{Divergence, Runner};
use noir_core::{Schedule, World, sample};
use noir_render::wgpu;
use noir_render::{Gpu, Renderer};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Window, WindowId};

const STEP: Duration = Duration::from_nanos(1_000_000_000 / 60);
/// Longest stretch of real time simulated after a stall, so a hitch
/// doesn't freeze the window while it catches up.
const MAX_CATCH_UP: Duration = Duration::from_millis(250);

/// What a windowed session produced.
pub struct Session {
    pub world: World,
    pub checkpoints: Vec<(u64, u64)>,
    /// Key presses as `(frame, action)`, in the order they applied.
    pub live_inputs: Vec<(u64, String)>,
    pub divergence: Option<Divergence>,
}

struct Gfx {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    gpu: Gpu,
    config: wgpu::SurfaceConfiguration,
    renderer: Renderer,
}

struct App<'a> {
    gfx: Option<Gfx>,
    world: World,
    schedule: Schedule,
    runner: Runner<'a>,
    limit: Option<u64>,
    pending: Vec<String>,
    live_inputs: Vec<(u64, String)>,
    divergence: Option<Divergence>,
    error: Option<String>,
    last: Instant,
    behind: Duration,
}

/// Opens a window and plays until it is closed, Escape is pressed, `limit`
/// frames have run, or a checkpoint in `expected` doesn't match.
pub fn play(
    seed: u64,
    limit: Option<u64>,
    inputs: &[(u64, String)],
    checkpoint_every: u64,
    expected: &[(u64, u64)],
) -> Result<Session, String> {
    let event_loop = EventLoop::new().map_err(|e| {
        format!("cannot open a window: {e}. Use `--headless` on machines without a display.")
    })?;
    let mut app = App {
        gfx: None,
        world: sample::world(seed),
        schedule: sample::schedule(),
        runner: Runner::new(inputs, checkpoint_every, expected),
        limit,
        pending: Vec::new(),
        live_inputs: Vec::new(),
        divergence: None,
        error: None,
        last: Instant::now(),
        behind: Duration::ZERO,
    };
    event_loop
        .run_app(&mut app)
        .map_err(|e| format!("the window's event loop failed: {e}."))?;
    if let Some(e) = app.error {
        return Err(e);
    }
    Ok(Session {
        world: app.world,
        checkpoints: app.runner.taken,
        live_inputs: app.live_inputs,
        divergence: app.divergence,
    })
}

impl App<'_> {
    fn done(&self) -> bool {
        self.limit.is_some_and(|n| self.world.frame() >= n)
    }

    /// Runs as many fixed steps as real time calls for.
    fn tick(&mut self) {
        let now = Instant::now();
        self.behind = (self.behind + (now - self.last)).min(MAX_CATCH_UP);
        self.last = now;
        while self.behind >= STEP && !self.done() {
            self.behind -= STEP;
            let live = std::mem::take(&mut self.pending);
            let frame = self.world.frame();
            self.live_inputs
                .extend(live.iter().map(|a| (frame, a.clone())));
            if let Err(d) = self.runner.step(&mut self.world, &self.schedule, live) {
                self.divergence = Some(d);
                return;
            }
        }
    }

    fn redraw(&mut self) {
        let Some(gfx) = &mut self.gfx else { return };
        let texture = match gfx.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t)
            | wgpu::CurrentSurfaceTexture::Suboptimal(t) => t,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                gfx.surface.configure(&gfx.gpu.device, &gfx.config);
                return;
            }
            // Minimized or slow to hand out a frame: try again next refresh.
            _ => return,
        };
        let view = texture.texture.create_view(&Default::default());
        let mut encoder = gfx.gpu.device.create_command_encoder(&Default::default());
        let frame = noir_render::sample_frame(&self.world);
        gfx.renderer
            .draw(&gfx.gpu.device, &gfx.gpu.queue, &mut encoder, &view, &frame);
        gfx.gpu.queue.submit([encoder.finish()]);
        gfx.window.pre_present_notify();
        gfx.gpu.queue.present(texture);
    }

    fn open(&mut self, event_loop: &ActiveEventLoop) -> Result<Gfx, String> {
        let attrs = Window::default_attributes()
            .with_title("NoirEngine")
            .with_inner_size(LogicalSize::new(960.0, 540.0));
        let window = Arc::new(
            event_loop
                .create_window(attrs)
                .map_err(|e| format!("cannot create a window: {e}. Use `--headless` instead."))?,
        );
        let instance = noir_render::instance();
        let surface = instance
            .create_surface(window.clone())
            .map_err(|e| format!("cannot draw into the window: {e}. Use `--headless` instead."))?;
        let gpu = Gpu::new(instance, Some(&surface)).map_err(|e| e.to_string())?;
        let size = window.inner_size();
        let config = surface
            .get_default_config(&gpu.adapter, size.width.max(1), size.height.max(1))
            .ok_or("the GPU adapter can't draw into this window. Update the graphics driver, or set WGPU_BACKEND to another backend.")?;
        surface.configure(&gpu.device, &config);
        let renderer = Renderer::new(&gpu.device, &gpu.queue, config.format);
        Ok(Gfx {
            window,
            surface,
            gpu,
            config,
            renderer,
        })
    }
}

impl ApplicationHandler for App<'_> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.gfx.is_some() {
            return;
        }
        match self.open(event_loop) {
            Ok(gfx) => {
                gfx.window.request_redraw();
                self.gfx = Some(gfx);
                self.last = Instant::now();
            }
            Err(e) => {
                self.error = Some(e);
                event_loop.exit();
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if let Some(gfx) = &mut self.gfx
                    && size.width > 0
                    && size.height > 0
                {
                    gfx.config.width = size.width;
                    gfx.config.height = size.height;
                    gfx.surface.configure(&gfx.gpu.device, &gfx.config);
                }
            }
            WindowEvent::KeyboardInput { event, .. }
                if event.state == ElementState::Pressed && !event.repeat =>
            {
                let PhysicalKey::Code(code) = event.physical_key else {
                    return;
                };
                match code {
                    KeyCode::Escape => event_loop.exit(),
                    KeyCode::KeyR => self.pending.push("reverse".into()),
                    KeyCode::KeyS => self.pending.push("spawn".into()),
                    KeyCode::KeyD => self.pending.push("despawn".into()),
                    _ => {}
                }
            }
            WindowEvent::RedrawRequested => {
                self.tick();
                self.redraw();
                if self.divergence.is_some() || self.done() {
                    event_loop.exit();
                } else if let Some(gfx) = &self.gfx {
                    gfx.window.request_redraw();
                }
            }
            _ => {}
        }
    }
}
