//! Windowed player: runs the sample at a fixed 60 Hz and draws it every
//! display refresh. Keys and control-channel requests both go through
//! [`Game`], so a session can be recorded and replayed headless.

use std::net::TcpListener;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use noir_core::touch::Phase;
use noir_render::wgpu;
use noir_render::{Gpu, Renderer};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{DeviceEvent, DeviceId, ElementState, MouseButton, TouchPhase, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{CursorGrabMode, Fullscreen, Icon, Window, WindowId};

use crate::control::{self, Incoming};
use crate::game::{Game, Session};

const STEP: Duration = Duration::from_nanos(1_000_000_000 / 60);
/// Longest stretch of real time simulated after a stall, so a hitch
/// doesn't freeze the window while it catches up.
const MAX_CATCH_UP: Duration = Duration::from_millis(250);

struct Gfx {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    gpu: Gpu,
    config: wgpu::SurfaceConfiguration,
    renderer: Renderer,
    /// With Mailbox, which doesn't wait for the display: the time per frame and the next frame's start.
    pace: Option<(Duration, Instant)>,
}

struct App<'a> {
    gfx: Option<Gfx>,
    /// `None` when there's no sound device; the game runs silent.
    audio: Option<noir_audio::Output>,
    /// Sounds already reported missing, so each is logged once.
    missing: std::collections::HashSet<String>,
    game: Game<'a>,
    error: Option<String>,
    last: Instant,
    behind: Duration,
    /// Gamepads; `None` when the system has no gamepad support.
    #[cfg(feature = "gamepad")]
    pads: Option<gilrs::Gilrs>,
    #[cfg(feature = "gamepad")]
    /// Each stick's last axes, as gilrs reports them (y up).
    sticks: [[f32; 2]; 2],
    /// Each pad's buttons held now, by label.
    #[cfg(feature = "gamepad")]
    pad_held: std::collections::HashMap<gilrs::GamepadId, Vec<&'static str>>,
    /// The mouse's last pixel position, and the world position last queued.
    cursor: Option<[f32; 2]>,
    pointer: Option<String>,
    /// Whether the window takes letters from an input method, for a field with the focus.
    ime: bool,
    /// Whether a person plays. A script or a test never gets the whole screen or the mouse.
    live: bool,
    /// Whether the window has the focus.
    focused: bool,
    /// Whether the mouse is held now, and whether the player took it back until the next click.
    holding: bool,
    freed: bool,
    /// Whether the game fills the screen now.
    full: bool,
    /// `NOIR_LOSE_GPU_AT`: the frame at which to lose the GPU on purpose.
    lose_gpu_at: Option<u64>,
    /// `NOIR_MINIMIZE_AT`: the frame at which to minimize the window for
    /// half a second, then the time to restore it.
    minimize_at: Option<u64>,
    restore_at: Option<Instant>,
    /// Benchmark hook (`NOIR_BENCH_STATS`): gaps between presented frames.
    gaps: Option<Vec<Duration>>,
    /// `NOIR_BENCH_STATS=steps`: every drawn frame plays one fixed step,
    /// however long it took, so that a frame's times are for the same work.
    one_step: bool,
    last_present: Option<Instant>,
    /// Benchmark hook: time spent simulating, gathering sprites, drawing, and submitting.
    split: [Duration; 4],
}

/// A gamepad button's `bind` label.
#[cfg(feature = "gamepad")]
fn pad_label(b: gilrs::Button) -> Option<&'static str> {
    use gilrs::Button::*;
    Some(match b {
        South => "PadA",
        East => "PadB",
        West => "PadX",
        North => "PadY",
        LeftTrigger => "PadLB",
        RightTrigger => "PadRB",
        LeftTrigger2 => "PadLT",
        RightTrigger2 => "PadRT",
        Start => "PadStart",
        Select => "PadSelect",
        DPadUp => "PadUp",
        DPadDown => "PadDown",
        DPadLeft => "PadLeft",
        DPadRight => "PadRight",
        LeftThumb => "PadL3",
        RightThumb => "PadR3",
        _ => return None,
    })
}

/// Whether the libraries that read the keyboard are here. Without one of them, winit ends the
/// program with a message that says nothing about what to install.
#[cfg(target_os = "linux")]
fn has_keyboard() -> Result<(), String> {
    let set = |name| std::env::var_os(name).is_some_and(|v| !v.is_empty());
    let wayland = set("WAYLAND_DISPLAY") || set("WAYLAND_SOCKET");
    let missing = |library, debian| {
        Err(format!(
            "cannot open a window: `{library}` isn't installed. On Debian and Ubuntu, `sudo apt install {debian}` gets it, and on Fedora and Arch the package is `{library}`."
        ))
    };
    if !wayland && !set("DISPLAY") {
        return Ok(()); // winit says that there is no screen.
    }
    if xkbcommon_dl::xkbcommon_option().is_none() {
        return missing("libxkbcommon", "libxkbcommon0");
    }
    if !wayland && xkbcommon_dl::x11::xkbcommon_x11_option().is_none() {
        return missing("libxkbcommon-x11", "libxkbcommon-x11-0");
    }
    Ok(())
}

/// Opens a window and plays until it is closed, an unbound Escape is
/// pressed, the game quits or diverges, or its frame limit is reached.
pub fn play(game: Game<'_>, control: Option<TcpListener>) -> Result<Session, String> {
    #[cfg(target_os = "linux")]
    has_keyboard()?;
    let event_loop = EventLoop::<Incoming>::with_user_event()
        .build()
        .map_err(|e| {
            format!("cannot open a window: {e}. Use `--headless` on machines without a display.")
        })?;
    let control_free = control.is_none();
    if let Some(listener) = control {
        let proxy = event_loop.create_proxy();
        control::serve(listener, move |inc| proxy.send_event(inc).is_ok());
    }
    let audio = game
        .content
        .mixer()
        .and_then(noir_audio::Output::start)
        .map_err(|e| {
            eprintln!(
                "{{\"event\":\"audio_off\",\"reason\":{}}}",
                serde_json::json!(e)
            )
        })
        .ok();
    #[cfg(not(feature = "gamepad"))]
    eprintln!(
        "{}",
        serde_json::json!({"event": "gamepad_off", "reason": "this build has no gamepad support. Build noir_cli with its `gamepad` feature, which is on by default, to use one."})
    );
    let live = control_free && game.is_live() && std::env::var_os("NOIR_BENCH_STATS").is_none();
    let mut app = App {
        gfx: None,
        audio,
        missing: Default::default(),
        game,
        error: None,
        last: Instant::now(),
        behind: Duration::ZERO,
        #[cfg(feature = "gamepad")]
        pads: gilrs::Gilrs::new().ok(),
        #[cfg(feature = "gamepad")]
        sticks: [[0.0; 2]; 2],
        #[cfg(feature = "gamepad")]
        pad_held: Default::default(),
        cursor: None,
        pointer: None,
        ime: false,
        live,
        focused: false,
        holding: false,
        freed: false,
        full: false,
        lose_gpu_at: std::env::var("NOIR_LOSE_GPU_AT")
            .ok()
            .and_then(|v| v.parse().ok()),
        minimize_at: std::env::var("NOIR_MINIMIZE_AT")
            .ok()
            .and_then(|v| v.parse().ok()),
        restore_at: None,
        gaps: std::env::var_os("NOIR_BENCH_STATS").map(|_| Vec::new()),
        one_step: std::env::var_os("NOIR_BENCH_STATS").is_some_and(|v| v == "steps"),
        last_present: None,
        split: Default::default(),
    };
    event_loop
        .run_app(&mut app)
        .map_err(|e| format!("the window's event loop failed: {e}."))?;
    if let Some(gfx) = &mut app.gfx {
        gfx.renderer.rest();
    }
    // Tearing down the GPU device takes about 0.1 s and the process is about to end, which frees it anyway.
    std::mem::forget(app.gfx.take());
    if let Some(mut gaps) = app.gaps.take() {
        // Benchmark hook: frame-time percentiles, the first 60 frames left out as warm-up.
        let gaps = gaps.split_off(60.min(gaps.len()));
        let mut ms: Vec<f64> = gaps.iter().map(|d| d.as_secs_f64() * 1000.0).collect();
        ms.sort_by(f64::total_cmp);
        let at = |q: f64| {
            ms.get(((ms.len() as f64 * q) as usize).min(ms.len().saturating_sub(1)))
                .copied()
                .unwrap_or(0.0)
        };
        println!(
            "{}",
            serde_json::json!({"event": "frame_stats", "frames": ms.len(), "mean_ms": ms.iter().sum::<f64>() / ms.len().max(1) as f64, "p50_ms": at(0.5), "p95_ms": at(0.95), "p99_ms": at(0.99),
                "slowest_ms": at(1.0), "seconds": ms.iter().sum::<f64>() / 1000.0,
                "split_ms": app.split.map(|d| d.as_secs_f64() * 1000.0 / (gaps.len() + 60) as f64)})
        );
    }
    match app.error {
        Some(e) => Err(e),
        None => Ok(app.game.into_session()),
    }
}

/// The window's size in pixels for a benchmark that asks for one.
fn bench_size() -> Option<winit::dpi::PhysicalSize<u32>> {
    let size = std::env::var("NOIR_BENCH_SIZE").ok()?;
    let (w, h) = size.split_once('x')?;
    Some(winit::dpi::PhysicalSize::new(
        w.parse().ok()?,
        h.parse().ok()?,
    ))
}

impl App<'_> {
    /// Fills the screen or goes back to a window when the game's `Screen` says so.
    fn update_screen(&mut self) {
        let screens = self.game.world.query::<noir_core::input::Screen>();
        let Some(full) = screens.first().map(|(_, s)| s.full && self.live) else {
            return;
        };
        if let Some(gfx) = self.gfx.as_ref().filter(|_| full != self.full) {
            gfx.window
                .set_fullscreen(full.then_some(Fullscreen::Borderless(None)));
            self.full = full;
        }
    }

    /// Holds the mouse while the game wants it, and never when another window has the focus.
    fn update_mouse(&mut self) {
        let wants = noir_core::input::holds_mouse(&self.game.world);
        self.freed &= wants;
        let hold = wants && self.live && self.focused && !self.freed;
        let Some(gfx) = self.gfx.as_ref().filter(|_| hold != self.holding) else {
            return;
        };
        self.holding = hold;
        let window = &gfx.window;
        if !hold {
            let _ = window.set_cursor_grab(CursorGrabMode::None);
            window.set_cursor_visible(true);
            return;
        }
        // Some systems can't lock it in place, and then it stays in the window.
        let held = window
            .set_cursor_grab(CursorGrabMode::Locked)
            .or_else(|_| window.set_cursor_grab(CursorGrabMode::Confined));
        match held {
            Ok(()) => window.set_cursor_visible(false),
            Err(e) => eprintln!(
                "{}",
                serde_json::json!({"event": "mouse_not_held", "reason": e.to_string()})
            ),
        }
    }

    /// Gives the mouse back to the player until the next click. Returns whether it was held.
    fn free_mouse(&mut self) -> bool {
        let was = self.holding;
        self.freed |= was;
        self.update_mouse();
        was
    }

    /// Queues the mouse's world position when it changed, from its last
    /// pixel position and the camera now.
    fn update_pointer(&mut self) {
        let (Some(gfx), Some(px)) = (&self.gfx, self.cursor) else {
            return;
        };
        let at = noir_render::pointer_action(
            &self.game.world,
            self.game.content.view(),
            [gfx.config.width as f32, gfx.config.height as f32],
            px,
        );
        if self.pointer.as_ref() != Some(&at) {
            self.pointer = Some(at.clone());
            self.game.point(at);
        }
    }

    #[cfg(feature = "gamepad")]
    /// Turns gamepad events into button labels and stick moves.
    fn poll_pads(&mut self) {
        let Some(pads) = &mut self.pads else { return };
        let mut moved = [false; 2];
        while let Some(ev) = pads.next_event() {
            match ev.event {
                gilrs::EventType::ButtonPressed(b, _) | gilrs::EventType::ButtonReleased(b, _) => {
                    let down = matches!(ev.event, gilrs::EventType::ButtonPressed(..));
                    if let Some(label) = pad_label(b) {
                        let held = self.pad_held.entry(ev.id).or_default();
                        held.retain(|l| *l != label);
                        if down {
                            held.push(label);
                        }
                        self.game.button(label, down);
                    }
                }
                // An unplugged pad lets go of everything (PLAYBACK-2).
                gilrs::EventType::Disconnected => {
                    for label in self.pad_held.remove(&ev.id).unwrap_or_default() {
                        self.game.button(label, false);
                    }
                    self.sticks = [[0.0; 2]; 2];
                    moved = [true; 2];
                }
                gilrs::EventType::AxisChanged(axis, v, _) => {
                    let (s, i) = match axis {
                        gilrs::Axis::LeftStickX => (0, 0),
                        gilrs::Axis::LeftStickY => (0, 1),
                        gilrs::Axis::RightStickX => (1, 0),
                        gilrs::Axis::RightStickY => (1, 1),
                        _ => continue,
                    };
                    self.sticks[s][i] = v;
                    moved[s] = true;
                }
                _ => {}
            }
        }
        for (s, m) in moved.into_iter().enumerate() {
            if m {
                let [x, y] = self.sticks[s];
                // gilrs has y up; the world has y down.
                self.game.stick(s == 0, x, -y);
            }
        }
    }

    /// Runs as many fixed steps as real time calls for.
    fn tick(&mut self) {
        #[cfg(feature = "gamepad")]
        self.poll_pads();
        let now = Instant::now();
        let elapsed = now - self.last;
        self.last = now;
        let typing = noir_core::ui::is_typing(&self.game.world);
        if let Some(gfx) = self.gfx.as_ref().filter(|_| typing != self.ime) {
            gfx.window.set_ime_allowed(typing);
            self.ime = typing;
        }
        match self.game.reload_if_changed() {
            Some(Ok(path)) => eprintln!(
                "{{\"event\":\"reloaded\",\"file\":{}}}",
                serde_json::json!(path)
            ),
            // A half-saved or broken file keeps the old scene running.
            Some(Err(e)) => eprintln!(
                "{{\"event\":\"reload_failed\",\"reason\":{}}}",
                serde_json::json!(e)
            ),
            None => {}
        }
        if let Some(out) = &self.audio
            && let Ok(mut mixer) = out.mixer.lock()
            && let Some(r) = self.game.reload_sounds(&mut mixer)
        {
            match r {
                Ok(n) => eprintln!("{{\"event\":\"sounds_reloaded\",\"count\":{n}}}"),
                Err(e) => eprintln!(
                    "{{\"event\":\"sounds_reload_failed\",\"reason\":{}}}",
                    serde_json::json!(e)
                ),
            }
        }
        if self.game.paused {
            self.behind = Duration::ZERO;
            // Steps taken while paused play their sounds now, not all at
            // once on resume (PLAYBACK-22).
            self.play_sounds();
            return;
        }
        self.behind = match self.one_step {
            true => STEP,
            false => (self.behind + elapsed).min(MAX_CATCH_UP),
        };
        while self.behind >= STEP && !self.game.done() {
            // The camera may have moved under a still mouse (PLAYBACK-3).
            self.update_pointer();
            if !self.game.step() {
                // Waiting for the other computer: try this frame again at the
                // next refresh, and don't rush through the time spent waiting.
                self.behind = STEP;
                break;
            }
            self.behind -= STEP;
        }
        self.update_screen();
        self.update_mouse();
        self.play_sounds();
    }

    fn play_sounds(&mut self) {
        let sounds = self.game.new_sounds();
        let Some(out) = &self.audio else { return };
        let Ok(mut mixer) = out.mixer.lock() else {
            return;
        };
        for s in sounds {
            if let Err(e) = mixer.play(&s)
                && self.missing.insert(s.sound.clone())
            {
                eprintln!(
                    "{{\"event\":\"sound_error\",\"frame\":{},\"reason\":{}}}",
                    s.frame,
                    serde_json::json!(e)
                );
            }
        }
        mixer.follow(&noir_core::audio::wanted(&self.game.world));
    }

    fn redraw(&mut self) {
        // Exam hook: lose the GPU on purpose at this frame, to test recovery.
        if let (Some(gfx), Some(at)) = (&self.gfx, self.lose_gpu_at)
            && self.game.world.frame() >= at
        {
            self.lose_gpu_at = None;
            gfx.gpu.device.destroy();
            let _ = gfx.gpu.device.poll(wgpu::PollType::Poll);
        }
        if let Some(gfx) = self.gfx.take_if(|g| g.gpu.is_lost()) {
            let frame = self.game.world.frame();
            println!("{{\"event\":\"gpu_lost\",\"frame\":{frame}}}");
            match attach(gfx.window, self.vsync(), self.game.content.folder()) {
                Ok(new) => {
                    println!(
                        "{{\"event\":\"gpu_recovered\",\"frame\":{frame},\"adapter\":{}}}",
                        serde_json::json!(new.gpu.adapter_name())
                    );
                    self.gfx = Some(new);
                }
                Err(e) => {
                    self.error = Some(format!("the GPU was lost and no new one opened: {e}"));
                    return;
                }
            }
        }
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
        let t = Instant::now();
        let size = [gfx.config.width, gfx.config.height].map(|v| v.max(1) as f32);
        let mut frame = self.game.frame_for(size);
        if self.game.debug.is_some() {
            self.game.draw_debug(&mut frame, size, true);
        }
        let gathered = t.elapsed();
        self.split[1] += gathered;
        let t = Instant::now();
        gfx.renderer
            .draw(&gfx.gpu.device, &gfx.gpu.queue, &mut encoder, &view, &frame);
        let drawn = t.elapsed();
        self.split[2] += drawn;
        let t = Instant::now();
        gfx.gpu.queue.submit([encoder.finish()]);
        let drawing = gathered + drawn + t.elapsed();
        gfx.window.pre_present_notify();
        gfx.gpu.queue.present(texture);
        self.split[3] += t.elapsed();
        self.game.shown(drawing);
        if let Some(gaps) = &mut self.gaps {
            let now = Instant::now();
            if let Some(last) = self.last_present.replace(now) {
                gaps.push(now - last);
            }
        }
        if let Some((frame, next)) = &mut gfx.pace {
            std::thread::sleep(next.saturating_duration_since(Instant::now()));
            *next = (*next + *frame).max(Instant::now());
        }
    }

    fn open(&mut self, event_loop: &ActiveEventLoop) -> Result<Gfx, String> {
        let set = self.game.content.window();
        let screens = self.game.world.query::<noir_core::input::Screen>();
        let full = screens.first().map_or(set.fullscreen, |(_, s)| s.full);
        // The exam looks at a window that fills the screen, and it asks for that itself.
        self.full = full && (self.live || std::env::var_os("NOIR_WINDOW_INFO").is_some());
        let attrs = Window::default_attributes()
            .with_title(&set.title)
            .with_window_icon(icon())
            // Benchmark runs use the same 640x360 window as the other engines' tests, or the pixels
            // in `NOIR_BENCH_SIZE`, such as 1920x1080.
            .with_inner_size(match self.gaps.is_some().then(bench_size) {
                Some(Some(size)) => winit::dpi::Size::Physical(size),
                Some(None) => LogicalSize::new(640, 360).into(),
                None => LogicalSize::new(set.size[0], set.size[1]).into(),
            })
            .with_fullscreen(self.full.then_some(Fullscreen::Borderless(None)));
        let window = Arc::new(
            event_loop
                .create_window(attrs)
                .map_err(|e| format!("cannot create a window: {e}. Use `--headless` instead."))?,
        );
        let gfx = attach(window, self.vsync(), self.game.content.folder())?;
        if std::env::var_os("NOIR_WINDOW_INFO").is_some() {
            // Exam hook: what the window really opened with.
            let w = &gfx.window;
            let size = w.inner_size().to_logical::<f64>(w.scale_factor());
            println!(
                "{}",
                serde_json::json!({
                    "event": "window",
                    "title": w.title(),
                    "w": size.width.round(),
                    "h": size.height.round(),
                    "fullscreen": w.fullscreen().is_some(),
                    "present": format!("{:?}", gfx.config.present_mode),
                })
            );
        }
        Ok(gfx)
    }

    /// The scene's vsync setting, off while benchmarking.
    fn vsync(&self) -> bool {
        self.gaps.is_none() && self.game.content.window().vsync
    }

    fn exit_if_done(&self, event_loop: &ActiveEventLoop) {
        if self.game.done() {
            event_loop.exit();
        }
    }
}

/// A GPU, surface and renderer for `window`. Without `vsync` it presents
/// as soon as a frame is drawn, where the GPU allows. What is in the game's
/// `folder` gets ready while it plays.
fn attach(window: Arc<Window>, vsync: bool, folder: Option<&Path>) -> Result<Gfx, String> {
    {
        // The fast single backend first; every backend only if it has no GPU (as on CI, where WARP is DX12).
        let (surface, gpu) = gpu_for(&window, noir_render::fast_instance())
            .or_else(|_| gpu_for(&window, noir_render::instance()))?;
        let size = window.inner_size();
        let mut config = surface
            .get_default_config(&gpu.adapter, size.width.max(1), size.height.max(1))
            .ok_or("the GPU adapter can't draw into this window. Update the graphics driver, or set WGPU_BACKEND to another backend.")?;
        // Fifo takes about 0.3 s to set up on Windows (Vulkan, NVIDIA); Mailbox about 0.02 s.
        // Mailbox doesn't wait for the display, so `pace` holds it to the display's rate.
        let modes = surface.get_capabilities(&gpu.adapter).present_modes;
        let mailbox = wgpu::PresentMode::Mailbox;
        let unpaced = [wgpu::PresentMode::Immediate, mailbox]
            .into_iter()
            .find(|m| !vsync && modes.contains(m));
        if let Some(m) = unpaced {
            config.present_mode = m;
        }
        let pace = (unpaced.is_none() && modes.contains(&mailbox)).then(|| {
            config.present_mode = mailbox;
            let hz = window
                .current_monitor()
                .and_then(|m| m.refresh_rate_millihertz())
                .map_or(60.0, |mhz| f64::from(mhz) / 1000.0);
            (Duration::from_secs_f64(1.0 / hz), Instant::now())
        });
        surface.configure(&gpu.device, &config);
        let mut renderer = Renderer::new(&gpu.device, &gpu.queue, config.format);
        renderer.hurry(&gpu, folder);
        Ok(Gfx {
            window,
            surface,
            gpu,
            config,
            renderer,
            pace,
        })
    }
}

/// A surface on `window` and a GPU that can draw into it.
fn gpu_for(
    window: &Arc<Window>,
    instance: wgpu::Instance,
) -> Result<(wgpu::Surface<'static>, Gpu), String> {
    let surface = instance
        .create_surface(window.clone())
        .map_err(|e| format!("cannot draw into the window: {e}. Use `--headless` instead."))?;
    let gpu = Gpu::new(instance, Some(&surface)).map_err(|e| e.to_string())?;
    Ok((surface, gpu))
}

impl ApplicationHandler<Incoming> for App<'_> {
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

    fn user_event(&mut self, event_loop: &ActiveEventLoop, inc: Incoming) {
        let reply = self.game.handle(&inc.line);
        let _ = inc.reply.send(reply.to_string());
        if let Some(gfx) = &self.gfx {
            gfx.window.request_redraw();
        }
        self.exit_if_done(event_loop);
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
            // Letters go to a field that has the focus, also while a key repeats.
            WindowEvent::KeyboardInput {
                ref event,
                is_synthetic: false,
                ..
            } if {
                let code = match event.physical_key {
                    PhysicalKey::Code(code) => Some(code),
                    PhysicalKey::Unidentified(_) => None,
                };
                let down = event.state == ElementState::Pressed;
                self.game.type_key(code, event.text.as_deref(), down)
            } => {}
            WindowEvent::Ime(winit::event::Ime::Commit(text)) => self.game.type_text(&text),
            // A key already down when the window gains focus arrives as a
            // made-up press; only its release counts (PLAYBACK-1).
            WindowEvent::KeyboardInput {
                event,
                is_synthetic,
                ..
            } if !event.repeat && !(is_synthetic && event.state == ElementState::Pressed) => {
                if let PhysicalKey::Code(code) = event.physical_key {
                    let down = event.state == ElementState::Pressed;
                    // Escape always frees the mouse. Without a `bind` for it, that is all it does then.
                    let escape = down && code == KeyCode::Escape;
                    if escape && self.free_mouse() && !self.game.binds_key("Escape") {
                        return;
                    }
                    self.game.key(code, down);
                    self.exit_if_done(event_loop);
                }
            }
            WindowEvent::Focused(focused) => {
                self.focused = focused;
                if !focused {
                    self.game.let_go();
                    self.free_mouse();
                }
            }
            // The click that gives the mouse back to the game does nothing else.
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                ..
            } if self.live && self.freed && noir_core::input::holds_mouse(&self.game.world) => {
                self.freed = false;
                self.update_mouse();
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let label = match button {
                    MouseButton::Left => "MouseLeft",
                    MouseButton::Right => "MouseRight",
                    MouseButton::Middle => "MouseMiddle",
                    _ => return,
                };
                self.game.button(label, state == ElementState::Pressed);
            }
            WindowEvent::CursorMoved { .. } if self.holding => {}
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = Some([position.x as f32, position.y as f32]);
                self.update_pointer();
            }
            WindowEvent::Touch(t) => {
                if let Some(gfx) = &self.gfx {
                    let phase = match t.phase {
                        TouchPhase::Started => Phase::Start,
                        TouchPhase::Moved => Phase::Move,
                        TouchPhase::Ended | TouchPhase::Cancelled => Phase::End,
                    };
                    let size = [gfx.config.width as f32, gfx.config.height as f32];
                    let at = [t.location.x as f32, t.location.y as f32];
                    self.game.touch(t.id, phase, at, size);
                    // The mouse is where the finger was now, not where it last moved itself.
                    self.cursor = None;
                }
            }
            WindowEvent::RedrawRequested => {
                let t = Instant::now();
                self.tick();
                self.split[0] += t.elapsed();
                // Exam hook: minimize for a while; `about_to_wait` restores it.
                if let (Some(gfx), Some(at)) = (&self.gfx, self.minimize_at)
                    && self.game.world.frame() >= at
                {
                    self.minimize_at = None;
                    gfx.window.set_minimized(true);
                    let at = Instant::now() + Duration::from_millis(500);
                    self.restore_at = Some(at);
                    event_loop.set_control_flow(winit::event_loop::ControlFlow::WaitUntil(at));
                    println!(
                        "{{\"event\":\"minimized\",\"frame\":{}}}",
                        self.game.world.frame()
                    );
                }
                self.redraw();
                if self.game.done() || self.error.is_some() {
                    event_loop.exit();
                } else if let Some(gfx) = &self.gfx {
                    gfx.window.request_redraw();
                }
            }
            _ => {}
        }
    }

    fn device_event(&mut self, _: &ActiveEventLoop, _: DeviceId, event: DeviceEvent) {
        if let DeviceEvent::MouseMotion { delta: (x, y) } = event
            && self.holding
        {
            self.game.look(x as f32, y as f32);
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if let (Some(gfx), Some(at)) = (&self.gfx, self.restore_at)
            && Instant::now() >= at
        {
            self.restore_at = None;
            event_loop.set_control_flow(winit::event_loop::ControlFlow::Wait);
            gfx.window.set_minimized(false);
            gfx.window.request_redraw();
            println!(
                "{{\"event\":\"restored\",\"frame\":{}}}",
                self.game.world.frame()
            );
        }
    }
}

/// The NoirEngine mark for the title bar and taskbar; a bad icon is not worth failing over.
fn icon() -> Option<Icon> {
    let (w, h, rgba) = noir_render::decode_png(crate::ICON_PNG).ok()?;
    Icon::from_rgba(rgba, w, h).ok()
}
