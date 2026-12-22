//! Runs a game's rules, written in Noira, on NoirEngine's world.
//!
//! A game folder with one of [`FILES`] next to its scene plays by it. The world
//! holds all of the game's state, components the file declares included, so
//! drawing, physics, saves and replays work as they do for a Rust game.
//!
//! 1. [`declare`] adds the file's own components to the registry.
//! 2. The scene loads with that registry.
//! 3. [`install`] checks the rules against the loaded scene.
//! 4. The schedule runs [`start`], [`tick`] and [`late`].

mod host;
mod module;
mod reload;

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use noir_core::fields::{FieldData, Schema, intern};
use noir_core::levels::SceneFiles;
use noir_core::scene::{ClearColor, Kept, Registry, ViewSize};
use noir_core::{Entity, World};

use host::{Component, Engine};
use noira::{Error, Event, FieldDefault, Rules, SceneComponent, SceneEntity};
use reload::Start;

/// The names a game's rules can have, next to its `main.scene`. The first
/// one there is what the game plays by.
pub const FILES: [&str; 3] = ["main.na", "main.noi", "main.noira"];

/// The rules in the game folder `dir`, if it has any, and the files there
/// that are passed over because of [`FILES`]' order.
pub fn find(dir: &Path) -> (Option<PathBuf>, Vec<&'static str>) {
    let mut there = FILES.into_iter().filter(|f| dir.join(f).is_file());
    let first = there.next().map(|f| dir.join(f));
    (first, there.collect())
}

/// The rules a world plays by.
struct Program {
    rules: Rules,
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
    for c in noira::declared(source).map_err(|e| list(file, &[e]))? {
        let field = |(name, kind)| {
            let default = match kind {
                FieldDefault::Number(n) => FieldData::Number(n),
                FieldDefault::Whole(n) => FieldData::Whole(n),
                FieldDefault::Bool(b) => FieldData::Bool(b),
                FieldDefault::Text(t) => FieldData::Text(t.into()),
                FieldDefault::Color(c) => FieldData::Color(c),
                FieldDefault::Target(_) => FieldData::Target(None),
            };
            (intern(name), default)
        };
        let fields = c
            .fields
            .iter()
            .map(|f| field((f.name.as_str(), f.default.clone())));
        registry
            .declare(&c.name, fields.collect())
            .map_err(|e| format!("{file}: {e}"))?;
    }
    Ok(())
}

/// The engine's components as Noira declares its own, one a line.
fn engine_components(registry: &Registry) -> String {
    let line = |(name, schema): (&str, Schema)| {
        let field = |(name, default): &(&str, FieldData)| match default {
            FieldData::Whole(n) => format!(" {name}:whole={n}"),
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

/// The rules that `world` plays by as a Rust module to build into a game:
/// `noira_rules::rules()` in it is for [`noir_core::rules::set`].
pub fn compile(world: &World) -> Result<String, String> {
    let p = world
        .resource::<Program>()
        .ok_or_else(|| format!("this game has no {}.", FILES[0]))?;
    let body = noira::compile_module(&p.rules).map_err(|e| format!("{}:{e}", p.file))?;
    Ok(module::wrap(&body, &p.registry))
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
    let rules = check(file, source, &registry, world, others)?;
    world.insert_resource(Program {
        rules,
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

fn run(world: &mut World, event: Event) {
    // Out of the world while it runs, so the rules can have the rest of it.
    let Some(mut p) = world.remove_resource::<Program>() else {
        return;
    };
    if p.error.is_none() {
        let mut engine = Engine::new(world, &p.registry, &p.components, &p.names);
        if let Err(e) = p.rules.run(event, &mut engine) {
            engine.undo();
            p.error = Some(format!("{}:{e}", p.file));
            if p.quit_on_error {
                world.insert_resource(noir_core::input::Quit);
            }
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
