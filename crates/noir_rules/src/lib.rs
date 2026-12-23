//! Runs a game's rules, written in Noira, on NoirEngine's world.
//!
//! A game folder with a [`FILE`] next to its scene plays by it. The world
//! holds all of the game's state, components the file declares included, so
//! drawing, physics, saves and replays work as they do for a Rust game.
//!
//! 1. [`declare`] adds the file's own components to the registry.
//! 2. The scene loads with that registry.
//! 3. [`install`] checks the rules against the loaded scene.
//! 4. The schedule runs [`start`], [`tick`] and [`late`].

// A browser can't run a compiler, and gets its rules compiled.
#[cfg(not(target_arch = "wasm32"))]
mod compiler;
#[cfg(not(target_arch = "wasm32"))]
mod download;
#[cfg(not(target_arch = "wasm32"))]
pub use download::same_noira;
mod host;
mod library;
mod module;
mod reload;
mod system;

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
#[cfg(not(target_arch = "wasm32"))]
use std::sync::atomic::{AtomicBool, Ordering};

use noir_core::fields::{FieldData, Schema, intern};
use noir_core::levels::SceneFiles;
use noir_core::scene::{ClearColor, Kept, Registry, ViewSize};
use noir_core::{Entity, World};

use host::{Component, Engine};
use noira::{Error, Event, FieldDefault, Rules, SceneComponent, SceneEntity};
use reload::Start;

/// The name a game's rules usually have, next to its `main.scene`.
pub const FILE: &str = "main.na";

/// The names they can have. The first one there is what the game plays by.
pub fn names() -> impl Iterator<Item = String> {
    noira::EXTENSIONS.iter().map(|e| format!("main.{e}"))
}

/// The files with rules in the game folder `dir`. The game plays by the
/// first, and passes over any others.
pub fn find(dir: &Path) -> Vec<PathBuf> {
    noira::find_files(&dir.join("main"))
}

/// What to tell someone who plays or exports `path`, a game folder or a file
/// in one, if its Noira file is a program that runs once and not a game.
pub fn not_a_game(path: &Path) -> Option<String> {
    let dir = match path.is_dir() {
        true => path,
        false => path.parent()?,
    };
    let rules = find(dir).into_iter().next();
    let file = [Some(path.to_path_buf()), rules]
        .into_iter()
        .flatten()
        .find(|f| std::fs::read_to_string(f).is_ok_and(|text| noira::is_program(&text)))?;
    Some(format!(
        "`{0}` is a program and not a game, because it has `fn main()`. Build it with `noira build {0}`.",
        file.display()
    ))
}

/// The rules a world plays by.
struct Program {
    /// What the `noira` crate makes of them. Newer rules can be a mistake to
    /// it, which only matters if it has to run or export them.
    rules: Result<Rules, String>,
    /// The same rules from Noira's own compiler, which then run instead, that
    /// compiler and what it made them from.
    #[cfg(not(target_arch = "wasm32"))]
    library: Option<(library::Library, PathBuf, compiler::Parts)>,
    /// The name of the file they're from, for its mistakes.
    file: String,
    registry: Registry,
    components: Vec<Component>,
    names: RefCell<HashMap<String, Entity>>,
    start: Start,
    /// A mistake that showed while the game ran. The rules rest until a reload.
    error: Option<String>,
    quit_on_error: bool,
}

fn list(file: &str, errors: &[Error]) -> String {
    let lines: Vec<String> = errors.iter().map(|e| format!("{file}:{e}")).collect();
    lines.join("\n")
}

/// Adds the components that the rules in `source`, the text of `file`,
/// declare to `registry`.
pub fn declare(file: &str, source: &str, registry: &mut Registry) -> Result<(), String> {
    #[cfg(not(target_arch = "wasm32"))]
    let declared = match compiler::path()? {
        Some(path) => compiler::declared(&path, file, source)?,
        None => None,
    };
    #[cfg(target_arch = "wasm32")]
    let declared = None;
    let declared = match declared {
        Some(declared) => declared,
        None => declared_by_crate(file, source)?,
    };
    for (name, fields) in declared {
        let fields = fields.into_iter();
        let fields = fields.map(|(name, default)| (intern(&name), default));
        registry
            .declare(&name, fields.collect())
            .map_err(|e| format!("{file}: {e}"))?;
    }
    Ok(())
}

/// A component's name, and each of its fields with what it starts as.
type Declared = (String, Vec<(String, FieldData)>);

/// The components that a game declares, as the `noira` crate reads them.
fn declared_by_crate(file: &str, source: &str) -> Result<Vec<Declared>, String> {
    let default = |kind| match kind {
        FieldDefault::Number(n) => FieldData::Number(n),
        FieldDefault::Whole(n) => FieldData::Int(n.min(i32::MAX as u32) as i32),
        FieldDefault::Bool(b) => FieldData::Bool(b),
        FieldDefault::Text(t) => FieldData::Text(t.into()),
        FieldDefault::Color(c) => FieldData::Color(c),
        FieldDefault::Target(_) => FieldData::Target(None),
    };
    let declared = noira::declared(source).map_err(|e| list(file, &[e]))?;
    let component = |c: noira::Component| {
        let fields = c.fields.into_iter();
        (
            c.name,
            fields.map(|f| (f.name, default(f.default))).collect(),
        )
    };
    Ok(declared.into_iter().map(component).collect())
}

/// The engine's components as Noira declares its own, one a line.
fn engine_components(registry: &Registry) -> String {
    let line = |(name, schema): (&str, Schema)| {
        let field = |(name, default): &(&str, FieldData)| match default {
            FieldData::Whole(n) => format!(" {name}:whole={n}"),
            FieldData::Int(n) => format!(" {name}:whole={n}"),
            FieldData::Text(t) => {
                let text = t.replace('\\', "\\\\").replace('"', "\\\"");
                format!(" {name}=\"{text}\"")
            }
            value => format!(" {name}={}", value.text()),
        };
        let fields: String = schema.iter().map(field).collect();
        format!("component {name}{fields}\n")
    };
    registry.engine_schemas().into_iter().map(line).collect()
}

/// The entities of a loaded scene, with everything they include, as Noira's
/// checker reads them. Those without an id are left out.
fn entities(registry: &Registry, world: &World) -> Vec<SceneEntity> {
    let entity = |e| {
        let Kept { name, components } = registry.keep(world, e);
        let component = |(name, fields): (&str, noir_core::scene::FieldTexts)| SceneComponent {
            name: name.into(),
            line: 0,
            fields: fields.into_iter().map(|(k, v)| (k.into(), v)).collect(),
        };
        Some(SceneEntity {
            id: name?.0,
            line: 0,
            components: components.into_iter().map(component).collect(),
        })
    };
    world.entities().into_iter().filter_map(entity).collect()
}

fn check(
    file: &str,
    source: &str,
    registry: &Registry,
    world: &World,
    others: &[World],
) -> Result<Rules, String> {
    let scene = entities(registry, world);
    let others: Vec<_> = others.iter().flat_map(|w| entities(registry, w)).collect();
    let engine = engine_components(registry);
    noira::check_with(source, &scene, &others, &engine).map_err(|e| list(file, &e))
}

/// The rules as a library, made by the compiler at `path`.
#[cfg(not(target_arch = "wasm32"))]
fn compile_library(
    path: &Path,
    file: &str,
    source: &str,
    registry: &Registry,
    world: &World,
    others: &[World],
) -> Result<(library::Library, PathBuf, compiler::Parts), String> {
    let others: Vec<_> = others.iter().flat_map(|w| entities(registry, w)).collect();
    let parts = compiler::Parts {
        file: file.into(),
        source: source.into(),
        engine: format!("noira 1\n{}", engine_components(registry)),
        scene: compiler::scene(&entities(registry, world), true),
        others: compiler::scene(&others, false),
    };
    let made = compiler::build(path, &parts)?;
    let texts = compiler::texts(source);
    let library = library::Library::open(&made, file, &texts, registry, world, false)?;
    Ok((library, path.into(), parts))
}

/// Rules that `noir export` built into a game as a library.
pub struct Built {
    /// The file they're from, for its mistakes.
    pub file: &'static str,
    /// The texts in them.
    pub texts: &'static [&'static str],
    /// The library itself.
    pub library: BuiltIn,
}

/// Where a game has the library with its rules.
pub enum BuiltIn {
    /// In the game itself, all of its bytes.
    Inside(&'static [u8]),
    /// In a file that the system finds by this name. Android installs it with
    /// the game, where no app can change it.
    #[cfg(not(target_arch = "wasm32"))]
    Installed(&'static str),
}

/// The library of a world in an exported game.
struct Opened {
    library: library::Library,
    /// Given back after the library has closed.
    #[cfg(not(target_arch = "wasm32"))]
    _turn: Option<Turn>,
}

/// The right to open the installed library. The system opens a file only
/// once, so a second world would play with the memory of the first.
#[cfg(not(target_arch = "wasm32"))]
struct Turn;
#[cfg(not(target_arch = "wasm32"))]
static TAKEN: AtomicBool = AtomicBool::new(false);
#[cfg(not(target_arch = "wasm32"))]
impl Turn {
    fn take() -> Result<Turn, String> {
        match TAKEN.swap(true, Ordering::AcqRel) {
            false => Ok(Turn),
            true => {
                Err("another world of this game still plays by its rules, and only one can.".into())
            }
        }
    }
}
#[cfg(not(target_arch = "wasm32"))]
impl Drop for Turn {
    fn drop(&mut self) {
        TAKEN.store(false, Ordering::Release);
    }
}

/// Runs event 0, 1 or 2 of an exported game: start, tick or late. Each world
/// opens the library once. `registry` has everything the game's scenes use.
pub fn play_built(
    built: &Built,
    registry: impl FnOnce() -> Result<Registry, String>,
    world: &mut World,
    event: usize,
) -> Result<(), String> {
    let mut opened = match world.remove_resource::<Opened>() {
        Some(opened) => opened,
        None => {
            #[cfg(not(target_arch = "wasm32"))]
            let (place, turn) = &mut match built.library {
                BuiltIn::Inside(bytes) => (compiler::unpack(bytes)?, None),
                BuiltIn::Installed(name) => (PathBuf::from(name), Some(Turn::take()?)),
            };
            #[cfg(target_arch = "wasm32")]
            let BuiltIn::Inside(place) = built.library;
            let texts: Vec<_> = built.texts.iter().map(|t| t.to_string()).collect();
            let registry = registry()?;
            let library =
                library::Library::open(place, built.file, &texts, &registry, world, true)?;
            Opened {
                library,
                #[cfg(not(target_arch = "wasm32"))]
                _turn: turn.take(),
            }
        }
    };
    let event = [Event::Start, Event::Tick, Event::Late][event];
    let done = opened.library.run(world, event);
    world.insert_resource(opened);
    done
}

/// The folder in the game's crate with the libraries that go into an APK, in
/// one more folder for each processor.
#[cfg(not(target_arch = "wasm32"))]
pub const ANDROID_LIBRARIES: &str = "libs";

/// What the library is called in an APK. Android only installs `lib*.so`.
#[cfg(not(target_arch = "wasm32"))]
const INSTALLED: &str = "libnoir_rules.so";

/// What a game with built-in rules is for.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Copy, PartialEq)]
pub enum BuiltFor {
    /// The system and processor that this runs on.
    ThisComputer,
    /// Phones and the emulator.
    Android,
    /// A page.
    Web,
}

/// The rules that `world` plays by, for building into a game: a Rust module as
/// [`compile`] gives, and the libraries that it looks for in the game's crate,
/// each with the name of its file. Nothing if Noira's own compiler doesn't run
/// the rules, or is too old to make good ones for Android or the web.
#[cfg(not(target_arch = "wasm32"))]
#[allow(clippy::type_complexity)]
pub fn built(
    world: &World,
    to: BuiltFor,
) -> Result<Option<(String, Vec<(String, Vec<u8>)>)>, String> {
    let Some(p) = world.resource::<Program>() else {
        return Ok(None);
    };
    let Some((library, compiler, parts)) = &p.library else {
        return Ok(None);
    };
    // Before 0.1.20, rules in a page could skip things.
    if to == BuiltFor::Web && library.made_by() < [0, 1, 20] {
        return Ok(None);
    }
    let mut files = vec![];
    // The names that Rust has for the processors.
    let systems: &[_] = match to {
        BuiltFor::ThisComputer => {
            let bytes = std::fs::read(library.path())
                .map_err(|e| format!("cannot read `{}`: {e}.", library.path().display()))?;
            files.push((std::env::consts::ARCH, bytes));
            &[]
        }
        // Phones, and the emulator.
        BuiltFor::Android => &[("aarch64", "linux-arm"), ("x86_64", "linux")],
        BuiltFor::Web => &[("wasm32", "web")],
    };
    for (arch, system) in systems {
        let bytes = compiler::build_for(compiler, parts, system)?;
        // Before 0.1.7 they had no section headers, which Android wants.
        if to == BuiltFor::Android && bytes[60..62] == [0, 0] {
            return Ok(None);
        }
        files.push((arch, bytes));
    }
    let systems: Vec<_> = files.iter().map(|(arch, _)| *arch).collect();
    let texts = compiler::texts(&parts.source);
    let body = module::built(&p.file, &texts, &systems, to == BuiltFor::Android);
    let files = files.into_iter();
    let files = files.map(|(arch, bytes)| match (to, arch) {
        (BuiltFor::Android, "aarch64") => {
            (format!("{ANDROID_LIBRARIES}/arm64-v8a/{INSTALLED}"), bytes)
        }
        (BuiltFor::Android, _) => (format!("{ANDROID_LIBRARIES}/{arch}/{INSTALLED}"), bytes),
        _ => (module::library_file(arch), bytes),
    });
    Ok(Some((
        module::wrap(&body, &p.registry, false),
        files.collect(),
    )))
}

/// The rules that `world` plays by as a Rust module to build into a game:
/// `noira_rules::rules()` in it is for [`noir_core::rules::set`].
pub fn compile(world: &World) -> Result<String, String> {
    let p = world
        .resource::<Program>()
        .ok_or_else(|| format!("this game has no {}.", FILE))?;
    let rules = p.rules.as_ref().map_err(|e| {
        format!(
            "{e}\nThe rules have no mistakes for Noira's own compiler. But this export goes through Rust, which doesn't know everything that is new in Noira."
        )
    })?;
    let body = noira::compile_module(rules, &p.file).map_err(|e| format!("{}:{e}", p.file))?;
    Ok(module::wrap(&body, &p.registry, true))
}

/// Checks the rules in `source`, the text of `file`, against `world`, a scene just loaded with
/// `registry`, and makes it play by them. `others` are worlds of the game's
/// other scenes, its levels and prefabs. The error lists every mistake with
/// its file, line and column.
pub fn install(
    file: &str,
    source: &str,
    registry: Registry,
    world: &mut World,
    others: &[World],
) -> Result<(), String> {
    #[cfg(not(target_arch = "wasm32"))]
    let library = match compiler::path()? {
        Some(path) => Some(compile_library(
            &path, file, source, &registry, world, others,
        )?),
        None => None,
    };
    let rules = check(file, source, &registry, world, others);
    #[cfg(not(target_arch = "wasm32"))]
    let runs = library.is_none();
    #[cfg(target_arch = "wasm32")]
    let runs = true;
    if runs && let Err(e) = rules {
        return Err(e);
    }
    world.insert_resource(Program {
        rules,
        #[cfg(not(target_arch = "wasm32"))]
        library,
        file: file.into(),
        components: host::components(&registry, world),
        start: Start::of(&registry, world),
        registry,
        names: RefCell::default(),
        error: None,
        quit_on_error: false,
    });
    Ok(())
}

/// Whether `world` plays by rules in Noira.
pub fn installed(world: &World) -> bool {
    world.resource::<Program>().is_some()
}

/// The mistake that stopped the rules, if one did: its place and what it is.
pub fn error(world: &World) -> Option<&str> {
    match world.resource::<Program>() {
        Some(p) => p.error.as_deref(),
        None => noir_core::rules::error(world),
    }
}

/// Ends the game at the first mistake, for a run that nobody watches.
/// Otherwise it waits for a fixed file.
pub fn quit_on_error(world: &mut World) {
    if let Some(p) = world.resource_mut::<Program>() {
        p.quit_on_error = true;
    }
    noir_core::rules::quit_on_error(world);
}

/// Moves a running game to `fresh`, the same game just loaded from its
/// changed files. What play has changed stays. After an error, `world` is
/// no longer usable.
pub fn carry_on(world: &mut World, mut fresh: World) -> Result<(), String> {
    let (Some(old), Some(mut new)) = (
        world.remove_resource::<Program>(),
        fresh.remove_resource::<Program>(),
    ) else {
        return Err("only a game with rules in Noira can go on after an edit.".into());
    };
    reload::carry_on(
        world,
        (&old.registry, &old.start),
        (&new.registry, &new.start),
    )?;
    new.components = host::components(&new.registry, world);
    new.quit_on_error = old.quit_on_error;
    world.insert_resource(new);
    if let Some(v) = fresh.remove_resource::<SceneFiles>() {
        world.insert_resource(v);
    }
    if let Some(v) = fresh.remove_resource::<ViewSize>() {
        world.insert_resource(v);
    }
    if let Some(v) = fresh.remove_resource::<ClearColor>() {
        world.insert_resource(v);
    }
    Ok(())
}

/// Runs one event. After a mistake, the world is as it was before.
fn play(p: &mut Program, world: &mut World, event: Event) -> Result<(), String> {
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(library) = &mut p.library {
        return library.0.run(world, event);
    }
    let rules = p.rules.as_mut().map_err(|e| e.clone())?;
    let mut engine = Engine::new(world, &p.registry, &p.components, &p.names);
    rules.run(event, &mut engine).map_err(|e| {
        engine.undo();
        format!("{}:{e}", p.file)
    })
}

fn run(world: &mut World, event: Event) {
    // Out of the world while it runs, so the rules can have the rest of it.
    let Some(mut p) = world.remove_resource::<Program>() else {
        return;
    };
    if p.error.is_none()
        && let Err(e) = play(&mut p, world, event)
    {
        p.error = Some(e);
        if p.quit_on_error {
            world.insert_resource(noir_core::input::Quit);
        }
    }
    world.insert_resource(p);
}

/// System: `on start`, in the first frame only. It comes after input and
/// before anything moves.
pub fn start(world: &mut World) {
    if world.frame() == 0 {
        run(world, Event::Start);
    }
}

/// System: `on tick`, before motion and physics.
pub fn tick(world: &mut World) {
    run(world, Event::Tick);
}

/// System: `on late`, after physics.
pub fn late(world: &mut World) {
    run(world, Event::Late);
}
