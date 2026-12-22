//! Plays a NoirEngine game in a browser or on Android.
//!
//! The simulation is the same fixed 60 Hz loop as `noir run`, so a scene
//! reaches the same state hashes here as on the desktop. In the browser it
//! draws with WebGPU, or WebGL2 where WebGPU is missing.
//!
//! Input: keys R, S and D, or a tap on the left, middle or right third of
//! the screen, which queue the sample's `reverse`, `spawn` and `despawn`.

#![deny(missing_docs)]
// The desktop build only runs the tests; `noir run` is the desktop player.
#![cfg_attr(
    not(any(target_arch = "wasm32", target_os = "android")),
    allow(dead_code)
)]

use std::sync::Arc;

use noir_core::{Schedule, World, sample, scene};
use noir_render::{Frame, Gpu, Renderer, sample_frame, wgpu};
use web_time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, TouchPhase, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Window, WindowId};

const STEP: Duration = Duration::from_nanos(1_000_000_000 / 60);
/// Longest stretch of real time simulated after a stall.
const MAX_CATCH_UP: Duration = Duration::from_millis(250);

/// What runs: the built-in sample, or a scene file's text.
pub struct Game {
    /// The entities and components.
    pub world: World,
    schedule: Schedule,
    /// A scene's view size and clear color; `None` for the sample.
    scene: Option<([f32; 2], [u8; 4])>,
    pending: Vec<String>,
}

impl Game {
    /// The built-in sample scene, made with `seed`.
    pub fn sample(seed: u64) -> Self {
        Game {
            world: sample::world(seed),
            schedule: sample::schedule(),
            scene: None,
            pending: Vec::new(),
        }
    }

    /// A game from a scene file's text, made with `seed`.
    pub fn scene(text: &str, seed: u64) -> Result<Self, String> {
        let mut registry = scene::Registry::new();
        noir_physics::register(&mut registry);
        let s = scene::load(text, &registry, seed).map_err(|e| format!("scene {e}"))?;
        Ok(Game {
            world: s.world,
            schedule: noir_physics::scene_schedule(),
            scene: Some((s.view, s.clear)),
            pending: Vec::new(),
        })
    }

    /// Runs one fixed step with the queued actions.
    pub fn step(&mut self) {
        self.world.set_actions(std::mem::take(&mut self.pending));
        self.schedule.run_frame(&mut self.world);
        self.world.set_actions(Vec::new());
        if self.world.frame().is_multiple_of(60) {
            log(&format!(
                "frame {} hash {:016x}",
                self.world.frame(),
                self.world.state_hash()
            ));
        }
    }

    /// The frame to draw, widened so it fills a `width`x`height` screen
    /// without stretching.
    fn frame(&self, width: u32, height: u32) -> Frame {
        let aspect = width.max(1) as f32 / height.max(1) as f32;
        match self.scene {
            None => {
                let mut f = sample_frame(&self.world);
                f.camera.view_size = noir_render::fit(f.camera.view_size, aspect);
                f
            }
            Some((view, clear)) => noir_render::scene_frame_fit(
                &self.world,
                view,
                clear,
                std::path::Path::new("."),
                aspect,
            ),
        }
    }
}

/// The sample action for a key.
fn key_action(code: KeyCode) -> Option<&'static str> {
    match code {
        KeyCode::KeyR => Some("reverse"),
        KeyCode::KeyS => Some("spawn"),
        KeyCode::KeyD => Some("despawn"),
        _ => None,
    }
}

/// The sample action for a tap at `x` on a screen `width` pixels wide.
fn tap_action(x: f64, width: u32) -> &'static str {
    match (3.0 * x / f64::from(width.max(1))) as u32 {
        0 => "reverse",
        1 => "spawn",
        _ => "despawn",
    }
}

fn log(line: &str) {
    #[cfg(target_arch = "wasm32")]
    web_sys::console::log_1(&line.into());
    // Android drops stderr, so lines go to logcat under the tag `noir`.
    #[cfg(target_os = "android")]
    if let Ok(text) = std::ffi::CString::new(line) {
        // SAFETY: both strings are valid and NUL-terminated for the call.
        unsafe {
            ndk_sys::__android_log_write(
                ndk_sys::android_LogPriority::ANDROID_LOG_INFO.0 as i32,
                c"noir".as_ptr(),
                text.as_ptr(),
            );
        }
    }
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    eprintln!("{line}");
}

struct Gfx {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    gpu: Gpu,
    config: wgpu::SurfaceConfiguration,
    renderer: Renderer,
}

async fn open(window: Arc<Window>) -> Result<Gfx, String> {
    let desc = wgpu::InstanceDescriptor::new_without_display_handle_from_env();
    let instance = wgpu::util::new_instance_with_webgpu_detection(desc).await;
    let surface = instance
        .create_surface(window.clone())
        .map_err(|e| format!("cannot draw into the window: {e}"))?;
    let gpu = Gpu::request(instance, Some(&surface))
        .await
        .map_err(|e| e.to_string())?;
    log(&format!("drawing with {}", gpu.adapter_name()));
    let size = window.inner_size();
    let mut config = surface
        .get_default_config(&gpu.adapter, size.width.max(1), size.height.max(1))
        .ok_or("the GPU can't draw into this window")?;
    // Android and WebGPU canvases often default to a non-sRGB format, which
    // washes the colors out; draw through an sRGB view of it instead.
    let srgb = config.format.add_srgb_suffix();
    if srgb != config.format {
        config.view_formats.push(srgb);
    }
    surface.configure(&gpu.device, &config);
    let renderer = Renderer::new(&gpu.device, &gpu.queue, srgb);
    Ok(Gfx {
        window,
        surface,
        gpu,
        config,
        renderer,
    })
}

struct App {
    proxy: EventLoopProxy<Result<Gfx, String>>,
    gfx: Option<Gfx>,
    game: Game,
    last: Instant,
    behind: Duration,
}

impl App {
    fn tick(&mut self) {
        let now = Instant::now();
        self.behind = (self.behind + (now - self.last)).min(MAX_CATCH_UP);
        self.last = now;
        while self.behind >= STEP {
            self.behind -= STEP;
            self.game.step();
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
            _ => return,
        };
        let view = texture.texture.create_view(&wgpu::TextureViewDescriptor {
            format: Some(gfx.config.format.add_srgb_suffix()),
            ..Default::default()
        });
        let mut encoder = gfx.gpu.device.create_command_encoder(&Default::default());
        let frame = self.game.frame(gfx.config.width, gfx.config.height);
        gfx.renderer
            .draw(&gfx.gpu.device, &gfx.gpu.queue, &mut encoder, &view, &frame);
        gfx.gpu.queue.submit([encoder.finish()]);
        gfx.window.pre_present_notify();
        gfx.gpu.queue.present(texture);
    }

    fn queue(&mut self, action: &str) {
        // Scenes have no actions yet, so taps and keys only drive the sample.
        if self.game.scene.is_none() {
            self.game.pending.push(action.to_string());
        }
    }
}

impl ApplicationHandler<Result<Gfx, String>> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.gfx.is_some() {
            return;
        }
        let attrs = Window::default_attributes().with_title("NoirEngine");
        #[cfg(target_arch = "wasm32")]
        let attrs = winit::platform::web::WindowAttributesExtWebSys::with_append(attrs, true);
        let window = match event_loop.create_window(attrs) {
            Ok(w) => Arc::new(w),
            Err(e) => return log(&format!("cannot create a window: {e}")),
        };
        let proxy = self.proxy.clone();
        // The browser can't block on the GPU, so the surface arrives as an event.
        #[cfg(target_arch = "wasm32")]
        wasm_bindgen_futures::spawn_local(async move {
            let _ = proxy.send_event(open(window).await);
        });
        #[cfg(not(target_arch = "wasm32"))]
        let _ = proxy.send_event(pollster::block_on(open(window)));
    }

    // Android takes the surface away when the app goes to the background.
    fn suspended(&mut self, _: &ActiveEventLoop) {
        self.gfx = None;
    }

    fn user_event(&mut self, _: &ActiveEventLoop, gfx: Result<Gfx, String>) {
        match gfx {
            Ok(gfx) => {
                gfx.window.request_redraw();
                self.gfx = Some(gfx);
                self.last = Instant::now();
            }
            Err(e) => log(&e),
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
                if let PhysicalKey::Code(code) = event.physical_key
                    && let Some(a) = key_action(code)
                {
                    self.queue(a);
                }
            }
            WindowEvent::Touch(t) if t.phase == TouchPhase::Started => {
                if let Some(gfx) = &self.gfx {
                    let a = tap_action(t.location.x, gfx.config.width);
                    self.queue(a);
                }
            }
            WindowEvent::RedrawRequested => {
                self.tick();
                self.redraw();
                if let Some(gfx) = &self.gfx {
                    gfx.window.request_redraw();
                }
            }
            _ => {}
        }
    }
}

fn app(event_loop: &EventLoop<Result<Gfx, String>>, game: Game) -> App {
    App {
        proxy: event_loop.create_proxy(),
        gfx: None,
        game,
        last: Instant::now(),
        behind: Duration::ZERO,
    }
}

/// Starts the player in the page. `scene` is a scene file's text; without
/// one it plays the built-in sample.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn play(scene: Option<String>, seed: u64) -> Result<(), String> {
    use winit::platform::web::EventLoopExtWebSys;
    std::panic::set_hook(Box::new(|p| {
        web_sys::console::error_1(&p.to_string().into())
    }));
    let game = match scene {
        Some(text) => Game::scene(&text, seed)?,
        None => Game::sample(seed),
    };
    let event_loop = EventLoop::with_user_event()
        .build()
        .map_err(|e| e.to_string())?;
    let app = app(&event_loop, game);
    event_loop.spawn_app(app);
    Ok(())
}

/// Android entry point. It plays `main.scene` from the APK's assets, which
/// `noir export --android` puts there, or the built-in sample without one.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(android: winit::platform::android::activity::AndroidApp) {
    use std::io::Read;
    use winit::platform::android::EventLoopBuilderExtAndroid;
    let mut text = String::new();
    let scene = android
        .asset_manager()
        .open(c"main.scene")
        .and_then(|mut a| a.read_to_string(&mut text).ok())
        .map(|_| text);
    let game = match scene {
        Some(text) => Game::scene(&text, 42).unwrap_or_else(|e| {
            log(&format!("main.scene: {e}"));
            Game::sample(42)
        }),
        None => Game::sample(42),
    };
    let event_loop = EventLoop::with_user_event()
        .with_android_app(android)
        .build()
        .expect("Android always has an event loop");
    let mut app = app(&event_loop, game);
    if let Err(e) = event_loop.run_app(&mut app) {
        log(&format!("the event loop failed: {e}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn taps_split_the_screen_in_thirds() {
        assert_eq!(tap_action(0.0, 900), "reverse");
        assert_eq!(tap_action(450.0, 900), "spawn");
        assert_eq!(tap_action(899.0, 900), "despawn");
        assert_eq!(tap_action(5.0, 0), "despawn");
    }

    #[test]
    fn steps_match_the_headless_sample() {
        let mut g = Game::sample(42);
        for _ in 0..300 {
            g.step();
        }
        assert_eq!(g.world.state_hash(), sample::run(42, 300).state_hash());
    }
}
