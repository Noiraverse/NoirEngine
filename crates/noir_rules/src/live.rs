//! Rules that Noira's compiler has just turned into a library, for `noir run`
//! and for exporting a game.

use std::path::{Path, PathBuf};

use noir_core::World;
use noir_core::fields::{FieldData, Schema};
use noir_core::levels::SceneFiles;
use noir_core::scene::{ClearColor, Registry, SceneGravity, ViewSize};

use crate::library::Library;
use crate::reload::{self, Start};
use crate::{Event, FILE, Source, compiler, module, packed};

/// The rules a world plays by.
struct Program {
    library: Library,
    /// The compiler that made it, and what from.
    compiler: PathBuf,
    parts: compiler::Parts,
    registry: Registry,
    start: Start,
    /// A mistake that showed while the game ran. The rules rest until a reload.
    error: Option<String>,
    quit_on_error: bool,
}

/// Adds the components that the rules in `source` declare to `registry`.
pub fn declare(source: &Source, registry: &mut Registry) -> Result<(), String> {
    let declared = compiler::declared(&compiler::path()?, source)?;
    packed::add_declared(source.name(), &declared, registry)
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
            FieldData::Target(_) => format!(" {name}:Body"),
            value => format!(" {name}={}", value.text()),
        };
        let fields: String = schema.iter().map(field).collect();
        format!("component {name}{fields}\n")
    };
    registry.engine_schemas().into_iter().map(line).collect()
}

/// The things in a loaded scene that have an id, everything it includes too,
/// each with the names of its components.
fn things(registry: &Registry, world: &World) -> Vec<compiler::Thing> {
    let thing = |e| {
        let kept = registry.keep(world, e);
        let components = kept.components.into_iter();
        Some(compiler::Thing {
            id: kept.name?.0,
            components: components.map(|(name, _)| name.into()).collect(),
        })
    };
    world.entities().into_iter().filter_map(thing).collect()
}

/// The folder in the game's crate with the libraries that go into an APK, in
/// one more folder for each processor.
pub const ANDROID_LIBRARIES: &str = "libs";

/// What the library is called in an APK. Android only installs `lib*.so`.
pub(crate) const INSTALLED: &str = "libnoir_rules.so";

/// What a game with built-in rules is for.
#[derive(Clone, Copy, PartialEq)]
pub enum BuiltFor {
    /// The system and processor that this runs on.
    ThisComputer,
    /// Phones and the emulator.
    Android,
    /// A page.
    Web,
}

/// The rules that `world` plays by, for building into a game: a Rust module, whose
/// `noira_rules::rules()` is for [`noir_core::rules::set`], and the libraries
/// that it looks for in the game's crate, each with the name of its file.
#[allow(clippy::type_complexity)]
pub fn built(world: &World, to: BuiltFor) -> Result<(String, Vec<(String, Vec<u8>)>), String> {
    let p = world
        .resource::<Program>()
        .ok_or_else(|| format!("this game has no {FILE}."))?;
    let mut files = vec![];
    // The names that Rust has for the processors.
    let systems: &[_] = match to {
        BuiltFor::ThisComputer => {
            let bytes = std::fs::read(p.library.path())
                .map_err(|e| format!("cannot read `{}`: {e}.", p.library.path().display()))?;
            files.push((std::env::consts::ARCH, bytes));
            &[]
        }
        // Phones, and the emulator.
        BuiltFor::Android => &[("aarch64", "linux-arm"), ("x86_64", "linux")],
        BuiltFor::Web => &[("wasm32", "web")],
    };
    for (arch, system) in systems {
        let bytes = compiler::build_for(&p.compiler, &p.parts, system)?;
        files.push((arch, bytes));
    }
    let systems: Vec<_> = files.iter().map(|(arch, _)| *arch).collect();
    let body = module::built(p.parts.source.name(), &systems, to == BuiltFor::Android);
    let files = files.into_iter();
    let files = files.map(|(arch, bytes)| match (to, arch) {
        (BuiltFor::Android, "aarch64") => {
            (format!("{ANDROID_LIBRARIES}/arm64-v8a/{INSTALLED}"), bytes)
        }
        (BuiltFor::Android, _) => (format!("{ANDROID_LIBRARIES}/{arch}/{INSTALLED}"), bytes),
        _ => (module::library_file(arch), bytes),
    });
    Ok((module::wrap(&body, &p.registry), files.collect()))
}

/// The rules that `world` plays by as a [`PACKED`](crate::PACKED) file for
/// this computer or for the web.
pub fn pack(world: &World, to: BuiltFor) -> Result<Vec<u8>, String> {
    let p = world
        .resource::<Program>()
        .ok_or_else(|| format!("this game has no {FILE}."))?;
    let library = match to {
        BuiltFor::Web => compiler::build_for(&p.compiler, &p.parts, "web")?,
        BuiltFor::ThisComputer => std::fs::read(p.library.path())
            .map_err(|e| format!("cannot read `{}`: {e}.", p.library.path().display()))?,
        BuiltFor::Android => unreachable!("an Android game is built with its rules in it"),
    };
    let source = &p.parts.source;
    let declared = compiler::declared(&p.compiler, source)?;
    Ok(packed::pack(source.name(), &declared, &library))
}

fn parts(source: &Source, registry: &Registry, world: &World, others: &[World]) -> compiler::Parts {
    let mut others: Vec<_> = others.iter().flat_map(|w| things(registry, w)).collect();
    let mut scene = things(registry, world);
    // Prefabs are filled in by the time the rules run, and the others have them filled in already.
    for t in scene
        .iter_mut()
        .filter(|t| t.components.iter().any(|c| c == "Prefab"))
    {
        for filled in others.iter().filter(|o| o.id == t.id) {
            for c in &filled.components {
                if !t.components.contains(c) {
                    t.components.push(c.clone());
                }
            }
        }
    }
    leave_out(&mut others, &Default::default());
    leave_out(&mut scene, &source.words());
    compiler::Parts {
        source: source.clone(),
        engine: engine_components(registry),
        scene: compiler::scene(&scene, true),
        others: compiler::scene(&others, false),
    }
}

/// Takes those that say nothing new out of a large scene: rules don't name them, and others have the
/// same components. The library knows each thing by its name, so 100,000 crates would take minutes to
/// build and slow every frame down.
fn leave_out(things: &mut Vec<compiler::Thing>, named: &std::collections::HashSet<&str>) {
    if things.len() <= MANY {
        return;
    }
    let mut seen = std::collections::HashSet::new();
    things.retain(|t| seen.insert(t.components.clone()) || named.contains(&t.id[..]));
}

/// A smaller scene is told whole, for the names in messages.
const MANY: usize = 500;

/// Brings the rules in `source`, which come from the game folder `dir` and
/// [`Source::read_older`], up to date there. It takes the same as [`install`].
/// Gives back what changed, as lines to print. Libraries that programs can use
/// too stay as they are.
pub fn fix(
    dir: &Path,
    source: &Source,
    registry: &Registry,
    world: &World,
    others: &[World],
) -> Result<String, String> {
    let parts = parts(source, registry, world, others);
    let (mut said, files) = compiler::fix(&compiler::path()?, &parts)?;
    for ((name, old), (_, new)) in source.files.iter().zip(files) {
        if name.starts_with("libraries/") && *old == new {
            continue;
        }
        let path = dir.join(name);
        let before = source.renamed.iter().find(|(now, _)| now == name);
        if *old != new || before.is_some() {
            std::fs::write(&path, new)
                .map_err(|e| format!("cannot write `{}`: {e}.", path.display()))?;
        }
        if let Some((_, before)) = before {
            let gone = dir.join(before);
            std::fs::remove_file(&gone)
                .map_err(|e| format!("cannot delete `{}`: {e}.", gone.display()))?;
            said += &format!("{before} is called {name} now.\n");
        }
    }
    Ok(said)
}

/// Checks the rules in `source` against `world`, a scene
/// just loaded with `registry`, and makes it play by them. `others` are worlds
/// of the game's other scenes, its levels and prefabs. The error lists every
/// mistake with its file, line and column.
pub fn install(
    source: &Source,
    registry: Registry,
    world: &mut World,
    others: &[World],
) -> Result<(), String> {
    let parts = parts(source, &registry, world, others);
    let compiler = compiler::path()?;
    let made = compiler::build(&compiler, &parts)?;
    world.insert_resource(Program {
        library: Library::open(&made, source.name(), &registry, world, false)?,
        compiler,
        parts,
        start: Start::of(&registry, world),
        registry,
        error: None,
        quit_on_error: false,
    });
    Ok(())
}

/// How each loop over things in the rules of `world` runs, as lines to print:
/// for eight things at a time, or why not. Empty when there are none.
pub fn speed(world: &World) -> Result<String, String> {
    match world.resource::<Program>() {
        Some(p) => compiler::speed(&p.compiler, &p.parts),
        None => Ok(String::new()),
    }
}

/// Whether `world` plays by rules in Noira.
pub fn installed(world: &World) -> bool {
    world.resource::<Program>().is_some()
}

/// The mistake that stopped the rules, if one did: its place and what it is.
pub fn error(world: &World) -> Option<&str> {
    match world.resource::<Program>() {
        Some(p) if p.error.is_some() => p.error.as_deref(),
        _ => noir_core::rules::error(world),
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
    new.quit_on_error = old.quit_on_error;
    world.insert_resource(new);
    noir_core::rules::go_on(world);
    if let Some(v) = fresh.remove_resource::<SceneFiles>() {
        world.insert_resource(v);
    }
    if let Some(v) = fresh.remove_resource::<ViewSize>() {
        world.insert_resource(v);
    }
    if let Some(v) = fresh.remove_resource::<ClearColor>() {
        world.insert_resource(v);
    }
    if let Some(v) = fresh.remove_resource::<SceneGravity>() {
        world.insert_resource(v);
    }
    Ok(())
}

fn run(world: &mut World, event: Event) {
    // Out of the world while it runs, so the rules can have the rest of it.
    let Some(mut p) = world.remove_resource::<Program>() else {
        return;
    };
    if p.error.is_none()
        && let Err(e) = p.library.run(world, event)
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
