//! What a game keeps from one run to the next, such as a best score.
//!
//! The world holds everything that was saved, as [`Store`]. A host puts it there before the first
//! frame, and writes it to a file when it has changed. Nothing here reads or writes files, so a
//! run with the same `Store` at the start always goes the same way.

use std::collections::{BTreeMap, HashSet};

use noir_core::board::Board;
use noir_core::components::Name;
use noir_core::fields::{FieldData, Schema};
use noir_core::levels::SceneFiles;
use noir_core::scene::{Registry, quote, tokenize};
use noir_core::ui::Field;
use noir_core::{Entity, World};

use crate::arcade::{Counter, set_count};

noir_core::scene_component! {
    /// Keeps the thing's own components from one run of the game to the next, and also the value
    /// of its `Counter`, the cells of its `Board`, the text of its `Field`, its `Volumes`
    /// and its `Screen`. The engine's other components start as the scene says.
    #[derive(Copy)]
    pub struct Saved {}
}

/// First line of a file with saved things.
pub const HEADER: &str = "noir-saved 1";

type Fields = Vec<(String, String)>;

/// Everything that is saved: each thing's id, its components and their fields.
#[derive(Debug, Default, Clone)]
pub struct Store {
    things: BTreeMap<String, BTreeMap<String, Fields>>,
    /// The entities that have what was saved for them. Only those are saved again.
    ready: HashSet<Entity>,
    /// Goes up with each change, so a host knows when to write.
    pub changes: u64,
}

impl Store {
    /// Reads lines as [`Store::lines`] gives them. It skips empty ones and the [`HEADER`].
    pub fn read<'a>(lines: impl IntoIterator<Item = &'a str>) -> Result<Store, String> {
        let mut store = Store::default();
        for line in lines {
            let line = line.trim();
            if line.is_empty() || line == HEADER {
                continue;
            }
            let wrong = || format!("expected `ID COMPONENT field=value`, found `{line}`.");
            let words = tokenize(line)?;
            let [id, component, fields @ ..] = &words[..] else {
                return Err(wrong());
            };
            let pair = |w: &String| {
                let (k, v) = w.split_once('=')?;
                Some((k.to_string(), v.to_string()))
            };
            let fields: Option<Fields> = fields.iter().map(pair).collect();
            let thing = store.things.entry(id.clone()).or_default();
            thing.insert(component.clone(), fields.ok_or_else(wrong)?);
        }
        Ok(store)
    }

    /// Everything as lines of text, one for each component.
    pub fn lines(&self) -> Vec<String> {
        let mut out = Vec::new();
        for (id, components) in &self.things {
            for (component, fields) in components {
                let mut line = format!("{} {component}", quote(id));
                for (name, value) in fields {
                    line += &format!(" {name}={}", quote(value));
                }
                out.push(line);
            }
        }
        out
    }

    /// The whole file.
    pub fn text(&self) -> String {
        format!("{HEADER}\n{}\n", self.lines().join("\n"))
    }
}

/// The fields of a component that are saved: all of a game's own, and those that play changes of the
/// engine's.
fn names(schema: Option<&Schema>, component: &str) -> Vec<&'static str> {
    match (schema, component) {
        (Some(s), _) => s.iter().map(|(n, _)| *n).collect(),
        // Cells only make sense on a board that is as wide.
        (None, "Board") => vec!["cells", "cols"],
        (None, "Counter") => vec!["value"],
        (None, "Field") => vec!["text"],
        (None, "Screen") => vec!["full"],
        (None, "Volumes") => vec!["all", "music", "sounds"],
        _ => vec![],
    }
}

/// Whether a board still has the shape that its cells were saved for. Before v0.0.307 a file
/// didn't say how wide that was, so there only their number tells.
fn fits(board: &Board, fields: &Fields) -> bool {
    let of = |name: &str| fields.iter().find(|(n, _)| n == name).map(|(_, v)| v);
    let cells = of("cells").map_or(0, |c| c.split_whitespace().count());
    let cols = of("cols").map(|c| c.parse() == Ok(board.cols));
    cells == board.cells.len() && cols.unwrap_or(true)
}

/// What a thing would save now.
fn state(world: &World, registry: &Registry, e: Entity) -> BTreeMap<String, Fields> {
    let mut out = BTreeMap::new();
    let schemas = registry.game_schemas();
    let schemas = schemas.into_iter().map(|(n, s)| (n, Some(s)));
    for (name, schema) in schemas.chain([
        ("Board", None),
        ("Counter", None),
        ("Field", None),
        ("Screen", None),
        ("Volumes", None),
    ]) {
        let Some(component) = registry.by_name(name).filter(|c| c.has(world, e)) else {
            continue;
        };
        let names = names(schema.as_ref(), name);
        let field = |n: &str| match component.get(world, e, n)? {
            // Another thing has another number in the next run.
            FieldData::Target(_) => None,
            FieldData::Number(v) if !v.is_finite() => None,
            value => Some((n.to_string(), value.text())),
        };
        out.insert(name.into(), names.into_iter().filter_map(field).collect());
    }
    out
}

/// System: gives each new thing with a [`Saved`] what was saved for it. Runs before the rules, in
/// the first frame that a thing is there.
pub fn load(world: &mut World) {
    let all = world.entities_with::<Saved>();
    if all.is_empty() {
        return;
    }
    let mut store = world.remove_resource::<Store>().unwrap_or_default();
    let registry = world.resource::<SceneFiles>().map(SceneFiles::registry);
    for e in all {
        if !store.ready.insert(e) {
            continue;
        }
        let id = world.get::<Name>(e).map(|n| n.0.clone());
        let (Some(id), Some(registry)) = (id, &registry) else {
            continue;
        };
        let own = registry.game_schemas();
        for (name, fields) in store.things.get(&id).into_iter().flatten() {
            let schema = own.iter().find(|(n, _)| *n == name.as_str()).map(|s| &s.1);
            // Anything else in the file isn't from the game.
            let names = names(schema, name);
            let board = world.get::<Board>(e).filter(|_| name == "Board");
            if board.is_some_and(|b| !fits(b, fields)) {
                continue;
            }
            let component = registry.by_name(name).filter(|c| c.has(world, e));
            // A newer version of the game may not have it any more, or have another type of value.
            let Some(component) = component else { continue };
            for (field, text) in fields.iter().filter(|(f, _)| names.contains(&f.as_str())) {
                let now = component.get(world, e, field);
                // Never written, so the file is damaged there.
                let endless = text.parse::<f64>().is_ok_and(|n| !n.is_finite());
                if endless && !matches!(now, Some(FieldData::Text(_))) {
                    continue;
                }
                if let Some(value) = now.and_then(|now| now.parse_like(text)) {
                    let _ = component.set(world, e, field, &value);
                }
            }
            if name == "Field"
                && let Some(f) = world.get_mut::<Field>(e)
            {
                let typed = f.text.chars().filter(|c| !c.is_control());
                f.text = typed.take(f.most as usize).collect();
            }
            if name == "Counter"
                && let Some(value) = world.get::<Counter>(e).map(|c| c.value)
            {
                set_count(world, &id, value);
            }
        }
    }
    world.insert_resource(store);
}

/// System: notes what the things with a [`Saved`] have now. Runs at the end of a frame.
pub fn save(world: &mut World) {
    let all = world.entities_with::<Saved>();
    if all.is_empty() {
        return;
    }
    let Some(registry) = world.resource::<SceneFiles>().map(SceneFiles::registry) else {
        return;
    };
    let mut store = world.remove_resource::<Store>().unwrap_or_default();
    store.ready.retain(|e| world.is_alive(*e));
    for e in all.into_iter().filter(|e| store.ready.contains(e)) {
        let Some(id) = world.get::<Name>(e).map(|n| n.0.clone()) else {
            continue;
        };
        let now = state(world, &registry, e);
        if store.things.get(&id) != Some(&now) {
            store.things.insert(id, now);
            store.changes += 1;
        }
    }
    world.insert_resource(store);
}

/// Finds a thing in a scene whose [`Saved`] can't work.
pub fn check(world: &World, registry: &Registry) -> Result<(), String> {
    for (e, _) in world.query::<Saved>() {
        if state(world, registry, e).is_empty() {
            let name = world.get::<Name>(e);
            let name = name.map_or(String::new(), |n| format!("[{}]: ", n.0));
            return Err(format!(
                "{name}`Saved` has nothing to save here. Give the thing a component of your own, a `Board`, a `Counter`, a `Field`, `Volumes` or a `Screen`."
            ));
        }
    }
    Ok(())
}

/// Everything saved as one line, for a saved game.
pub(crate) fn save_state(world: &World) -> Option<String> {
    let lines = world.resource::<Store>()?.lines();
    (!lines.is_empty()).then(|| crate::hex(lines.join("\n").as_bytes()))
}

pub(crate) fn load_state(world: &mut World, data: &str) -> Result<(), String> {
    let text = String::from_utf8(crate::unhex(data)?).map_err(|e| e.to_string())?;
    world.insert_resource(Store::read(text.lines())?);
    Ok(())
}
