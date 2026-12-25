//! Plays a NoirEngine game in a browser or on Android.
//!
//! The simulation is the same fixed 60 Hz loop as `noir run`, so a scene
//! reaches the same state hashes here as on the desktop. In the browser it
//! draws with WebGPU, or WebGL2 where WebGPU is missing.
//!
//! Input: a scene's `bind` keys, and the touch controls made from them. The sample takes keys R, S and D, or a tap
//! on the left, middle or right third of the screen, for its `reverse`,
//! `spawn` and `despawn`.
//!
//! `noir export --web` and `--android` build a game's own code into the
//! player: the game's `main.rs` is compiled with this crate standing in for
//! `noir_cli`, so its `GameDef` lands in [`GameDef`] here.

#![deny(missing_docs)]
// The desktop build only runs the tests; `noir run` is the desktop player.
#![cfg_attr(
    not(any(target_arch = "wasm32", target_os = "android")),
    allow(dead_code)
)]

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, OnceLock};

use noir_audio::{Mixer, Output};
use noir_core::files;
use noir_core::levels::SceneFiles;
use noir_core::touch::{self, Act, Phase, Touches};
use noir_core::{Schedule, World, rules, sample, scene};
use noir_physics::saved::Store;
use noir_render::{Frame, Gpu, Renderer, sample_frame, wgpu};
#[cfg(target_arch = "wasm32")]
pub use wasm_bindgen;
use web_time::{Duration, Instant};
pub use winit;
use winit::application::ApplicationHandler;
use winit::event::{ElementState, TouchPhase, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Window, WindowId};

const STEP: Duration = Duration::from_nanos(1_000_000_000 / 60);
/// Longest stretch of real time simulated after a stall.
const MAX_CATCH_UP: Duration = Duration::from_millis(250);

/// A game's own components and systems, as its `main.rs` gives them to
/// `noir_cli::GameDef` on the desktop.
#[derive(Default)]
pub struct GameDef {
    systems: Vec<(&'static str, noir_core::System)>,
    late_systems: Vec<(&'static str, noir_core::System)>,
    components: Vec<fn(&mut scene::Registry)>,
}

static GAME: OnceLock<GameDef> = OnceLock::new();

/// Gives the player the files in the game's folder: levels, images, fonts,
/// models and sounds. `noir export` calls it before the player starts, since
/// a page or an APK has no game folder (TEST-4).
pub fn set_files(files: &'static [files::BuiltIn]) {
    files::build_in(files);
}

/// The text of a `.scene` or `.txt` file from the game's folder, by its
/// path there (`levels/two.scene`), as an export built it in. Game code
/// uses it to pick levels and prefabs while it runs.
pub fn read_file(path: &str) -> Result<String, String> {
    find_file(files::built_in(), path)
}

/// The frame whose state hash the player logs.
const HASH_FRAME: u64 = 120;

fn find_file(files: &[(&str, &[u8])], name: &str) -> Result<String, String> {
    scene::inside_folder(name)?;
    let bytes = files::find(files, std::path::Path::new(name))
        .ok_or_else(|| format!("`{name}` isn't in the export. Keep it in the game's folder."))?;
    String::from_utf8(bytes.to_vec()).map_err(|_| format!("`{name}` isn't UTF-8 text."))
}

/// The game's sound. Requests go to the mixer; a device plays it once one is open.
struct Sound {
    mixer: Arc<Mutex<Mixer>>,
    out: Option<Output>,
    /// How much of the world's sound log has been handed over.
    sent: usize,
    /// What has gone wrong so far, to log each thing once.
    told: BTreeSet<String>,
}

impl Sound {
    /// The built-in sounds and those in `files`' `sounds/` folder.
    fn new(files: &[(&str, &[u8])]) -> Self {
        let mut mixer = Mixer::new();
        let mut told = BTreeSet::new();
        for (path, bytes) in files {
            let file = path.strip_prefix("sounds/").filter(|f| !f.contains('/'));
            if file.is_some()
                && let Err(e) = mixer.load_file(std::path::Path::new(path), bytes)
            {
                log(&e);
                told.insert(e);
            }
        }
        Sound {
            mixer: Arc::new(Mutex::new(mixer)),
            out: None,
            sent: 0,
            told,
        }
    }

    fn tell(&mut self, e: String) {
        if !self.told.contains(&e) {
            log(&e);
            self.told.insert(e);
        }
    }

    /// Opens the sound device, or wakes one the browser is holding back.
    fn wake(&mut self) {
        match &self.out {
            Some(out) => out.wake(),
            None => match Output::share(self.mixer.clone()) {
                Ok(out) => self.out = Some(out),
                Err(e) => self.tell(e),
            },
        }
    }

    /// Hands the mixer what the game asked for since the last call. With no
    /// device yet, effects are dropped, or they would all play at once later.
    /// Music waits.
    fn play(&mut self, world: &World) {
        let asked = noir_core::audio::log(world);
        let new = asked.get(self.sent..).unwrap_or(&[]);
        self.sent = asked.len();
        let mut failed = Vec::new();
        if let Ok(mut mixer) = self.mixer.lock() {
            for s in new {
                if self.out.is_some() || s.bus == noir_core::audio::Bus::Music {
                    failed.extend(mixer.play(s).err());
                }
            }
            mixer.follow(&noir_core::audio::wanted(world));
        }
        for e in failed {
            self.tell(e);
        }
    }
}

impl GameDef {
    /// A game with no additions yet.
    pub fn new() -> Self {
        Self::default()
    }
    /// The player gets its scene from the page or the APK, so this is ignored.
    pub fn scene(self, _: impl AsRef<str>) -> Self {
        self
    }
    /// A system that runs every frame before movement and physics.
    pub fn system(mut self, name: &'static str, system: noir_core::System) -> Self {
        self.systems.push((name, system));
        self
    }
    /// A system that runs after physics.
    pub fn late_system(mut self, name: &'static str, system: noir_core::System) -> Self {
        self.late_systems.push((name, system));
        self
    }
    /// A component scene files may use.
    pub fn component<T: scene::SceneComponent>(mut self) -> Self {
        self.components.push(|r: &mut scene::Registry| {
            r.register::<T>();
        });
        self
    }
    /// Keeps the game's additions for the scene the player loads next.
    pub fn run(self) -> std::process::ExitCode {
        let _ = GAME.set(self);
        std::process::ExitCode::SUCCESS
    }
}

/// What runs: the built-in sample, or a scene file's text.
pub struct Game {
    /// The entities and components.
    pub world: World,
    schedule: Schedule,
    /// A scene's view size and clear color; `None` for the sample.
    scene: Option<([f32; 2], [u8; 4])>,
    /// A scene's `bind` lines: each action and its key labels.
    binds: Vec<(String, Vec<String>)>,
    pending: Vec<String>,
    /// Tapped keys, by their labels, which are let go a step after their press.
    keys_up_next: Vec<String>,
    /// The keys and buttons that are down, and what each one started.
    down: noir_core::input::KeysDown,
    /// Keys down now, to tell a lone release from a normal one.
    held: Vec<KeyCode>,
    /// Keys that are down and went to a field.
    typing: Vec<KeyCode>,
    /// The window's title, from the scene's `window` line.
    title: String,
    /// The fingers on the screen.
    touches: Touches,
    /// The mouse's last pixel and the size of the screen then.
    mouse: Option<([f32; 2], [f32; 2])>,
    /// The last `pointer:` action that was queued.
    pointed: String,
    /// The changes to what the game keeps that are written already, and when that was.
    saved: (u64, Option<Instant>),
}

impl Game {
    /// The built-in sample scene, made with `seed`.
    pub fn sample(seed: u64) -> Self {
        Game {
            world: sample::world(seed),
            schedule: sample::schedule(),
            scene: None,
            binds: Vec::new(),
            pending: Vec::new(),
            keys_up_next: Vec::new(),
            down: Default::default(),
            held: Vec::new(),
            typing: Vec::new(),
            title: scene::WindowSettings::default().title,
            touches: Touches::default(),
            mouse: None,
            pointed: String::new(),
            saved: (0, None),
        }
    }

    /// A game from a scene file's text, made with `seed`, plus the game's
    /// own components and systems when its code is built in.
    pub fn scene(text: &str, seed: u64) -> Result<Self, String> {
        Self::scene_with(text, seed, files::built_in())
    }

    /// Like [`Game::scene`], with `files` for its includes and tilemaps.
    fn scene_with(text: &str, seed: u64, files: &'static [files::BuiltIn]) -> Result<Self, String> {
        let def = GAME.get_or_init(GameDef::default);
        let main = text.to_string();
        let read = move |name: &str| {
            // A level can lead back to it, and it may not be among the files.
            find_file(files, name).or_else(|e| match name {
                "main.scene" => Ok(main.clone()),
                _ => Err(e),
            })
        };
        let registry = registry()?;
        let mut s =
            scene::load_with(text, &registry, seed, &read).map_err(|e| format!("scene {e}"))?;
        noir_core::tilemap::read_files_with(&mut s.world, &read)
            .map_err(|e| format!("scene {e}"))?;
        // Menu keys for every scene, as on the desktop.
        for (action, keys) in noir_core::ui::DEFAULT_BINDS {
            if !s.binds.iter().any(|(a, _)| a == action) {
                s.binds
                    .push((action.into(), keys.iter().map(|k| k.to_string()).collect()));
            }
        }
        let mut touches = Touches::default();
        // A phone has no keys, so its controls show from the start. Elsewhere they wait for a touch.
        touches.seen = cfg!(target_os = "android");
        let actions = s.binds.iter().map(|(a, _)| a.clone()).collect();
        s.world
            .insert_resource(SceneFiles::new(registry, read).actions(actions));
        if let Some(text) = read_saved(&s.window.title) {
            match Store::read(text.lines()) {
                Ok(store) => s.world.insert_resource(store),
                Err(e) => log(&format!("what was saved can't be read: {e}")),
            }
        }
        // If this fails, the first frame tries again and shows why.
        let _ = rules::open(&mut s.world);
        Ok(Game {
            world: s.world,
            schedule: schedule(def),
            scene: Some((s.view, s.clear)),
            binds: s.binds,
            pending: Vec::new(),
            keys_up_next: Vec::new(),
            down: Default::default(),
            held: Vec::new(),
            typing: Vec::new(),
            title: s.window.title,
            touches,
            mouse: None,
            pointed: String::new(),
            saved: (0, None),
        })
    }

    /// Runs one fixed step with the queued actions.
    pub fn step(&mut self) {
        // Rules that made a mistake stay stopped, with the message on screen.
        if rules::error(&self.world).is_some() {
            return;
        }
        self.point();
        self.world.set_actions(std::mem::take(&mut self.pending));
        self.schedule.run_frame(&mut self.world);
        if let Some(e) = rules::error(&self.world) {
            log(e);
        }
        self.world.set_actions(Vec::new());
        for label in std::mem::take(&mut self.keys_up_next) {
            self.button(&label, false, false);
        }
        // Once, for checking that this build plays like a native one. Hashing
        // a big world takes a good part of a frame, so doing it often stutters.
        if self.world.frame() == HASH_FRAME {
            log(&format!(
                "frame {} hash {:016x}",
                self.world.frame(),
                self.world.state_hash()
            ));
        }
    }

    /// Writes what the game keeps for its next run when that changed, once a second at most.
    /// With `leaving`, it writes at once, because the player may not come back.
    fn keep_saved(&mut self, now: Instant, leaving: bool) {
        let Some(store) = self.world.resource::<Store>() else {
            return;
        };
        let soon = |t: Instant| now - t < Duration::from_secs(1);
        if store.changes != self.saved.0 && (leaving || !self.saved.1.is_some_and(soon)) {
            self.saved = (store.changes, Some(now));
            write_saved(&self.title, &store.text());
        }
    }

    /// A key with `text` on it went down or up. Returns whether a field with the focus took it, as
    /// on the desktop.
    fn type_key(&mut self, code: KeyCode, text: Option<&str>, down: bool) -> bool {
        if !down {
            let at = self.typing.iter().position(|k| *k == code);
            return at.map(|i| self.typing.remove(i)).is_some();
        }
        let back = code == KeyCode::Backspace;
        let text = if back { Some("\u{8}") } else { text };
        let action = text.and_then(noir_core::ui::type_action);
        let Some(action) = action.filter(|_| noir_core::ui::is_typing(&self.world)) else {
            return false;
        };
        if !self.typing.contains(&code) {
            self.typing.push(code);
        }
        self.pending.push(action);
        true
    }

    /// A key went down or up: queues the actions a scene binds to it. A
    /// release with no press before it is a tap: Android's keyboard app
    /// takes the press of letter and digit keys and passes on only the
    /// release, so the press is queued now and the release a step later.
    fn key(&mut self, code: KeyCode, down: bool) {
        let tap = !down && !self.held.contains(&code);
        self.held.retain(|k| *k != code);
        if down {
            self.held.push(code);
        }
        if let Some(label) = key_label(code) {
            self.button(&label, down, tap);
        }
    }

    /// A key or mouse button, by its `bind` label, went down or up, or was
    /// tapped: queues the actions the scene binds to it.
    fn button(&mut self, label: &str, down: bool, tap: bool) {
        let has = |keys: &[String]| keys.iter().any(|k| k == label);
        let bound = self.binds.iter().filter(|(_, keys)| has(keys));
        let bound: Vec<String> = bound.map(|(action, _)| action.clone()).collect();
        let touched = |a: &str| self.touches.holds(a);
        self.pending.extend(if down || tap {
            self.down.press(label, &bound, touched)
        } else {
            self.down.release(label, &bound, touched)
        });
        if tap {
            self.keys_up_next.push(label.into());
        }
    }

    /// The mouse is at pixel `at` on a `size` screen. Only the last move
    /// before a step counts, as on the desktop.
    fn pointer(&mut self, at: [f32; 2], size: [f32; 2]) {
        self.mouse = Some((at, size));
        self.pending.retain(|a| !a.starts_with("pointer:"));
        self.pointed.clear();
        self.point();
    }

    /// Queues the mouse's place in the world if that is a new one. It is before each step, too,
    /// because the camera may have moved.
    fn point(&mut self) {
        let (Some((view, _)), Some((at, size))) = (self.scene, self.mouse) else {
            return;
        };
        let now = noir_render::pointer_action(&self.world, view, size, at);
        if now != self.pointed {
            self.pending.push(now.clone());
            self.pointed = now;
        }
    }

    /// Finger `id` came down, slid or lifted at pixel `at` of a `size` screen.
    fn touch(&mut self, id: u64, phase: Phase, at: [f32; 2], size: [f32; 2]) {
        let controls = touch::controls(&self.world, &self.binds, size);
        for act in self.touches.touch(&controls, id, phase, at) {
            match act {
                // A key holds it too, so nothing starts or stops.
                Act::Action(a) if self.down.holds(a.trim_end_matches(":up")) => {}
                Act::Action(a) => self.pending.push(a),
                Act::Pointer(at) => self.pointer(at, size),
                Act::Click(down) => self.button("MouseLeft", down, false),
            }
        }
    }

    /// The game asked to quit.
    fn quit(&self) -> bool {
        self.world.resource::<noir_core::input::Quit>().is_some()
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
            Some((view, clear)) => {
                let dir = std::path::Path::new(".");
                let mut f = noir_render::scene_frame_fit(&self.world, view, clear, dir, aspect);
                if self.touches.seen {
                    let size = [width, height].map(|v| v.max(1) as f32);
                    let controls = touch::controls(&self.world, &self.binds, size);
                    noir_render::draw_touch_controls(&mut f, &controls, &self.touches, size);
                }
                if let Some(e) = rules::error(&self.world) {
                    noir_render::draw_notice(&mut f, e);
                }
                f
            }
        }
    }
}

/// Everything that a scene can use: the engine's components, the game's own
/// and those that its rules declare.
fn registry() -> Result<scene::Registry, String> {
    let def = GAME.get_or_init(GameDef::default);
    let mut registry = scene::Registry::new();
    noir_physics::register(&mut registry);
    for add in &def.components {
        add(&mut registry);
    }
    rules::declare(&mut registry)?;
    Ok(registry)
}

#[doc(hidden)]
pub use noir_rules::{Built, BuiltIn};

/// Runs one part of a frame of rules that `noir export` built into this game.
#[doc(hidden)]
pub fn play_built(built: &Built, world: &mut World, event: usize) -> Result<(), String> {
    noir_rules::play_built(built, registry, world, event)
}

/// What a scene runs each frame, with the game's systems and its rules.
fn schedule(def: &GameDef) -> Schedule {
    let (mut systems, mut late) = (def.systems.clone(), def.late_systems.clone());
    if rules::compiled().is_none() {
        return noir_physics::scene_schedule_with(&systems, &late);
    }
    systems.push(("rules", rules::tick));
    late.push(("rules_late", rules::late));
    noir_physics::scene_schedule_starting(&[("rules_start", rules::start)], &systems, &late)
}

/// The `bind` label of a key: `A`, `7`, `Space`, `Left`, `Shift`.
fn key_label(code: KeyCode) -> Option<String> {
    let name = format!("{code:?}");
    let label = match name.as_str() {
        "ShiftLeft" | "ShiftRight" => "Shift",
        "ControlLeft" | "ControlRight" => "Ctrl",
        "AltLeft" | "AltRight" => "Alt",
        "NumpadEnter" => "Enter",
        "NumpadDecimal" => "Delete",
        "Space" | "Enter" | "Tab" | "Backspace" | "Delete" | "Escape" | "F1" | "F2" | "F3"
        | "F4" | "F5" | "F6" | "F7" | "F8" | "F9" | "F10" | "F11" | "F12" => name.as_str(),
        n => n
            .strip_prefix("Key")
            .or_else(|| n.strip_prefix("Digit"))
            .or_else(|| n.strip_prefix("Arrow"))?,
    };
    Some(label.to_string())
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

/// The folder where Android lets the game keep files.
#[cfg(target_os = "android")]
static KEEP_IN: OnceLock<std::path::PathBuf> = OnceLock::new();

/// Where the browser keeps what this game saves. All games of a site share its storage, and the
/// title alone doesn't tell those apart that never got one.
#[cfg(target_arch = "wasm32")]
fn saved_key(title: &str) -> Option<String> {
    let page = web_sys::window()?.location().pathname().ok()?;
    let folder = page.rsplit_once('/').map_or("", |(folder, _)| folder);
    Some(format!("noirengine {folder}/ {title}"))
}

/// What this game kept from earlier runs: in the browser's storage, or in the app's own folder
/// on Android.
#[allow(unused_variables)] // elsewhere there is no such place
fn read_saved(title: &str) -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    return web_sys::window()?
        .local_storage()
        .ok()??
        .get_item(&saved_key(title)?)
        .ok()?;
    #[cfg(target_os = "android")]
    return std::fs::read_to_string(KEEP_IN.get()?.join("saved.txt")).ok();
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    None
}

/// Keeps it for the next run. A browser that allows no storage just doesn't.
#[allow(unused_variables)]
fn write_saved(title: &str, text: &str) {
    #[cfg(target_arch = "wasm32")]
    if let Some(Ok(Some(storage))) = web_sys::window().map(|w| w.local_storage())
        && let Some(key) = saved_key(title)
    {
        let _ = storage.set_item(&key, text);
    }
    #[cfg(target_os = "android")]
    if let Some(folder) = KEEP_IN.get() {
        let new = folder.join("saved.new");
        if let Err(e) = std::fs::write(&new, text)
            .and_then(|()| std::fs::rename(&new, folder.join("saved.txt")))
        {
            log(&format!("cannot save: {e}"));
        }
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
    let mut renderer = Renderer::new(&gpu.device, &gpu.queue, srgb);
    renderer.hurry(&gpu, Some(std::path::Path::new(".")));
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
    sound: Sound,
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
        self.game.keep_saved(now, false);
        self.sound.play(&self.game.world);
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
        self.game.pending.push(action.to_string());
    }
}

impl ApplicationHandler<Result<Gfx, String>> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.gfx.is_some() {
            return;
        }
        let attrs = Window::default_attributes().with_title(&self.game.title);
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
        self.game.keep_saved(Instant::now(), true);
        self.gfx = None;
        self.sound.out = None;
    }

    fn exiting(&mut self, _: &ActiveEventLoop) {
        self.game.keep_saved(Instant::now(), true);
    }

    fn user_event(&mut self, _: &ActiveEventLoop, gfx: Result<Gfx, String>) {
        match gfx {
            Ok(gfx) => {
                // A browser wants a click first; anything else can start now.
                #[cfg(not(target_arch = "wasm32"))]
                self.sound.wake();
                gfx.window.request_redraw();
                self.gfx = Some(gfx);
                self.last = Instant::now();
            }
            Err(e) => log(&e),
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        // Browsers count a key or a button going down as a sign from the
        // player, but a finger only when it lifts.
        let sign = match &event {
            WindowEvent::KeyboardInput { event, .. } => event.state == ElementState::Pressed,
            WindowEvent::MouseInput { state, .. } => *state == ElementState::Pressed,
            WindowEvent::Touch(t) => t.phase == TouchPhase::Ended,
            _ => false,
        };
        if sign {
            self.sound.wake();
        }
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            // A browser says no more than this before it closes a tab.
            WindowEvent::Focused(false) | WindowEvent::Occluded(true) => {
                self.game.keep_saved(Instant::now(), true);
            }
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
            // Back leaves the game, as in other Android apps.
            #[cfg(target_os = "android")]
            WindowEvent::KeyboardInput { event, .. }
                if event.logical_key
                    == winit::keyboard::Key::Named(winit::keyboard::NamedKey::BrowserBack) =>
            {
                if event.state == ElementState::Released {
                    event_loop.exit();
                }
            }
            // Letters go to a field that has the focus, also while a key repeats.
            WindowEvent::KeyboardInput {
                ref event,
                is_synthetic: false,
                ..
            } if matches!(event.physical_key, PhysicalKey::Code(code)
                if self.game.scene.is_some()
                    && self.game.type_key(code, event.text.as_deref(), event.state == ElementState::Pressed)) =>
                {}
            // A key down as the window gains focus is a made-up press; skip it.
            WindowEvent::KeyboardInput {
                event,
                is_synthetic,
                ..
            } if !event.repeat && !(is_synthetic && event.state == ElementState::Pressed) => {
                let PhysicalKey::Code(code) = event.physical_key else {
                    return;
                };
                if self.game.scene.is_some() {
                    self.game.key(code, event.state == ElementState::Pressed);
                } else if event.state == ElementState::Pressed
                    && let Some(a) = key_action(code)
                {
                    self.queue(a);
                }
            }
            // The mouse, as on the desktop (PLAYBACK-10).
            WindowEvent::MouseInput { state, button, .. } if self.game.scene.is_some() => {
                let label = match button {
                    winit::event::MouseButton::Left => "MouseLeft",
                    winit::event::MouseButton::Right => "MouseRight",
                    winit::event::MouseButton::Middle => "MouseMiddle",
                    _ => return,
                };
                self.game
                    .button(label, state == ElementState::Pressed, false);
            }
            WindowEvent::CursorMoved { position, .. } => {
                if let Some(gfx) = &self.gfx {
                    let size = [gfx.config.width as f32, gfx.config.height as f32];
                    self.game
                        .pointer([position.x as f32, position.y as f32], size);
                }
            }
            WindowEvent::Touch(t) if self.game.scene.is_some() => {
                if let Some(gfx) = &self.gfx {
                    let phase = match t.phase {
                        TouchPhase::Started => Phase::Start,
                        TouchPhase::Moved => Phase::Move,
                        TouchPhase::Ended | TouchPhase::Cancelled => Phase::End,
                    };
                    let size = [gfx.config.width as f32, gfx.config.height as f32];
                    let at = [t.location.x as f32, t.location.y as f32];
                    self.game.touch(t.id, phase, at, size);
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
                if self.game.quit() {
                    return event_loop.exit();
                }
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
        sound: Sound::new(files::built_in()),
        game,
        last: Instant::now(),
        behind: Duration::ZERO,
    }
}

/// Gives a ready-made player a game: the `main.rules` and `main.files` that
/// `noir export` writes next to the page. Call it before [`play`].
#[cfg(all(target_arch = "wasm32", feature = "entry"))]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn bring(rules: Vec<u8>, files: Vec<u8>) -> Result<(), String> {
    let files: &'static [u8] = files.leak();
    let files = noir_rules::unpack_files(files).ok_or_else(|| {
        let name = noir_rules::FILES;
        format!("`{name}` is damaged or from another version of NoirEngine.")
    })?;
    set_files(files.leak());
    noir_rules::play_packed(rules, registry)
}

/// Starts the player in the page. `scene` is a scene file's text; without
/// one it plays the built-in sample.
#[cfg(all(target_arch = "wasm32", feature = "entry"))]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn play(scene: Option<String>, seed: u64) -> Result<(), String> {
    start_web(scene, seed)
}

/// What the page's `play` does; an exported game's own `play` calls it
/// after its `main` has filled in [`GameDef`].
#[cfg(target_arch = "wasm32")]
pub fn start_web(scene: Option<String>, seed: u64) -> Result<(), String> {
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

/// Android entry point. It plays `main.scene` from the APK's assets, or the
/// built-in sample without one.
#[cfg(all(target_os = "android", feature = "entry"))]
#[unsafe(no_mangle)]
fn android_main(android: winit::platform::android::activity::AndroidApp) {
    start_android(android)
}

/// What `android_main` does; an exported game's own `android_main` calls it
/// after its `main` has filled in [`GameDef`].
#[cfg(target_os = "android")]
pub fn start_android(android: winit::platform::android::activity::AndroidApp) {
    use std::io::Read;
    use winit::platform::android::EventLoopBuilderExtAndroid;
    use winit::platform::android::activity::WindowManagerFlags;
    // Full screen so the status bar doesn't cover the HUD, and the screen
    // stays on while a game plays with no touches.
    android.set_window_flags(
        WindowManagerFlags::FULLSCREEN | WindowManagerFlags::KEEP_SCREEN_ON,
        WindowManagerFlags::empty(),
    );
    if let Some(folder) = android.internal_data_path() {
        let _ = KEEP_IN.set(folder);
    }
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
    let event_loop = match EventLoop::with_user_event()
        .with_android_app(android)
        .build()
    {
        Ok(l) => l,
        // winit makes one event loop per process, and Android may start the
        // activity again in a process whose game has ended. Ending the process
        // lets the next launch start clean, where a panic was a crash.
        Err(e) => {
            log(&format!("cannot start again in this process: {e}"));
            std::process::exit(0);
        }
    };
    let mut app = app(&event_loop, game);
    if let Err(e) = event_loop.run_app(&mut app) {
        log(&format!("the event loop failed: {e}"));
    }
    std::process::exit(0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mouse_and_quit_reach_a_scene() {
        let text = "noir-scene 1\nview 320 180\nbind fire MouseLeft\n";
        let mut g = Game::scene_with(text, 1, &[]).unwrap();
        g.button("MouseLeft", true, false);
        g.pointer([160.0, 90.0], [320.0, 180.0]);
        // MouseLeft is also the menus' click.
        assert_eq!(g.pending[..2], ["fire", "ui_click"]);
        assert!(g.pending[2].starts_with("pointer:"), "{:?}", g.pending);
        assert!(!g.quit());
        g.world.insert_resource(noir_core::input::Quit);
        assert!(g.quit());
    }

    /// An action with two keys goes on until the last of them is let go, also after a tap.
    #[test]
    fn two_keys_hold_one_action() {
        let text = "noir-scene 1\nbind right D Right\n";
        let mut g = Game::scene_with(text, 1, &[]).unwrap();
        let mut play = |keys: &[(KeyCode, bool)]| {
            for (key, down) in keys {
                g.key(*key, *down);
            }
            g.pending.retain(|a| !a.starts_with("ui_"));
            let did = g.pending.clone();
            g.step();
            did
        };
        let (d, right) = (KeyCode::KeyD, KeyCode::ArrowRight);
        assert_eq!(play(&[(d, true), (right, true), (d, false)]), ["right"]);
        // A release without a press is a tap.
        assert!(play(&[(d, false)]).is_empty());
        assert!(play(&[]).is_empty());
        assert_eq!(play(&[(right, false)]), ["right:up"]);
        assert_eq!(play(&[(d, false)]), ["right"]);
        assert_eq!(play(&[]), ["right:up"]);
    }

    #[test]
    fn a_mouse_that_rests_goes_with_the_camera() {
        let text = "noir-scene 1\nview 320 180\n[cam]\nCamera2d x=160 y=90\n[aim]\nPointer\n";
        let mut g = Game::scene_with(text, 1, &[]).unwrap();
        let at = |g: &Game| {
            let e = scene::find(&g.world, "aim").unwrap();
            let p = g.world.get::<noir_core::aim::Pointer>(e).unwrap();
            [p.x, p.y]
        };
        g.pointer([100.0, 50.0], [320.0, 180.0]);
        g.step();
        assert_eq!(at(&g), [100.0, 50.0]);
        let cam = scene::find(&g.world, "cam").unwrap();
        g.world
            .get_mut::<noir_core::components::Camera2d>(cam)
            .unwrap()
            .x = 200.0;
        g.step();
        assert_eq!(at(&g), [140.0, 50.0]);
        assert!(g.pending.is_empty());
        g.point();
        assert!(g.pending.is_empty(), "it is there already");
    }

    #[test]
    fn sounds_wait_for_a_device_but_music_is_kept() {
        let wav = {
            // 16-bit mono, 4 samples.
            let mut b = b"RIFF\x2c\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0".to_vec();
            b.extend(44100u32.to_le_bytes());
            b.extend(88200u32.to_le_bytes());
            b.extend(b"\x02\0\x10\0data\x08\0\0\0\0\x10\0\x20\0\x10\0\0");
            b
        };
        let mut s = Sound::new(&[
            ("sounds/theme.wav", &wav),
            ("sounds/old/skip.wav", &wav),
            ("theme2.wav", &wav),
            ("sounds/bad.wav", b"nope"),
        ]);
        assert_eq!(s.told.len(), 1, "only the bad file: {:?}", s.told);
        let has = |s: &Sound, n: &str| s.mixer.lock().unwrap().has(n);
        assert!(has(&s, "theme") && has(&s, "coin") && !has(&s, "skip") && !has(&s, "theme2"));
        let mut w = World::new(0);
        noir_core::audio::play(&mut w, "coin", 1.0, 0.0);
        noir_core::audio::play_music(&mut w, "theme", 1.0);
        noir_core::audio::play_music(&mut w, "gone", 1.0);
        s.play(&w);
        s.play(&w);
        assert_eq!(s.mixer.lock().unwrap().playing(), 1);
        assert_eq!(s.told.len(), 2, "the missing track is told once");
    }

    #[test]
    fn a_lone_key_release_is_a_tap() {
        let mut g = Game::scene_with("noir-scene 1\nbind jump J\n", 1, &[]).unwrap();
        g.key(KeyCode::KeyJ, false);
        assert_eq!(g.pending, ["jump"]);
        g.step();
        assert_eq!(g.pending, ["jump:up"]);
        g.step();
        g.key(KeyCode::KeyJ, true);
        g.key(KeyCode::KeyJ, false);
        assert_eq!(g.pending, ["jump", "jump:up"]);
    }

    #[test]
    fn scenes_use_the_files_built_in() {
        // TEST-4: includes and tilemaps gave a black page on the web.
        const FILES: &[files::BuiltIn] = &[
            ("enemy.scene", b"noir-scene 1\n[enemy]\nPosition x=5\n"),
            ("levels/one.txt", b"##\n.#\n"),
        ];
        let text =
            "noir-scene 1\n[a]\ninclude enemy.scene\n[map]\nTilemap file=levels/one.txt solid=#\n";
        let g = Game::scene_with(text, 1, FILES).unwrap();
        let a = scene::find(&g.world, "a").unwrap();
        assert_eq!(
            g.world.get::<noir_core::components::Position>(a).unwrap().x,
            5.0
        );
        let map = scene::find(&g.world, "map").unwrap();
        let t = g.world.get::<noir_core::tilemap::Tilemap>(map).unwrap();
        assert_eq!(t.rows.len(), 2);
        let err = Game::scene_with(text, 1, &FILES[..1]).err().unwrap();
        assert!(err.contains("levels/one.txt"), "{err}");
    }

    #[test]
    fn fingers_play_and_levels_come_from_the_export() {
        const FILES: &[files::BuiltIn] = &[
            (
                "levels/two.scene",
                b"noir-scene 1\n[map]\nPosition\nTilemap file=two.txt solid=#\n",
            ),
            ("levels/two.txt", b"##\n"),
        ];
        let text = "noir-scene 1\nbind left A\nbind right D\nbind jump Space\n[a]\nPosition\n";
        let mut g = Game::scene_with(text, 1, FILES).unwrap();
        let screen = [800.0, 400.0];
        let controls = touch::controls(&g.world, &g.binds, screen);
        let jump = controls.last().unwrap().center;
        g.touch(1, Phase::Start, jump, screen);
        g.touch(1, Phase::End, jump, screen);
        assert_eq!(g.pending, ["jump", "jump:up"]);
        noir_core::levels::change_scene(&mut g.world, "levels/two.scene").unwrap();
        g.step();
        assert!(scene::find(&g.world, "a").is_none());
        assert!(noir_core::tilemap::solid(&g.world, 4.0, 4.0, 2.0, 2.0));
        assert!(noir_core::levels::change_scene(&mut g.world, "levels/three.scene").is_err());
    }

    #[test]
    fn key_labels_match_bind_names() {
        let label = |c| key_label(c);
        assert_eq!(label(KeyCode::KeyA).as_deref(), Some("A"));
        assert_eq!(label(KeyCode::Digit7).as_deref(), Some("7"));
        assert_eq!(label(KeyCode::ArrowLeft).as_deref(), Some("Left"));
        assert_eq!(label(KeyCode::ShiftRight).as_deref(), Some("Shift"));
        assert_eq!(label(KeyCode::Space).as_deref(), Some("Space"));
        assert_eq!(label(KeyCode::F1).as_deref(), Some("F1"));
        assert_eq!(label(KeyCode::F13), None);
    }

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
