//! Components and fields picked by name while the game runs, for rules that
//! aren't Rust code, such as a game's `main.na`.
//!
//! A [`Declared`] component is one a game file describes. Its values are
//! kept one column per field, so a loop over one field touches nothing else.

use std::collections::BTreeSet;
use std::fmt::{self, Write as _};
use std::rc::Rc;
use std::sync::Mutex;

use crate::scene::{color_text, parse_color};
use crate::storage::{has, mark, rows_for};
use crate::{Amount, Entity, World};

/// The value of one field.
#[derive(Clone, PartialEq)]
pub enum FieldData {
    /// An `f32`.
    Number(f32),
    /// A number that counts exactly. Rules see it as a plain number.
    Amount(Amount),
    /// A whole number, 0 or more, as the engine's own components have.
    Whole(u32),
    /// A whole number that can be below 0, as a game's file declares.
    Int(i32),
    /// True or false.
    Bool(bool),
    /// Text.
    Text(Rc<str>),
    /// An sRGB color, alpha last.
    Color([u8; 4]),
    /// Another entity, which may be gone by now, or none.
    Target(Option<Entity>),
}

// What a state hash sees: the same text a Rust component's field gives.
impl fmt::Debug for FieldData {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            // "Not a number" has many forms that differ between processors; all print alike.
            FieldData::Number(v) => write!(f, "{v:?}"),
            FieldData::Amount(v) => write!(f, "{v:?}"),
            FieldData::Whole(v) => write!(f, "{v:?}"),
            FieldData::Int(v) => write!(f, "{v:?}"),
            FieldData::Bool(v) => write!(f, "{v:?}"),
            FieldData::Text(v) => write!(f, "{v:?}"),
            FieldData::Color(v) => write!(f, "{v:?}"),
            FieldData::Target(None) => write!(f, "nothing"),
            FieldData::Target(Some(e)) => write!(f, "{e}"),
        }
    }
}

impl FieldData {
    /// The value as a scene file writes it. A target needs a world to look
    /// its name up in, so it's left empty here.
    pub fn text(&self) -> String {
        match self {
            FieldData::Number(v) => v.to_string(),
            FieldData::Amount(v) => v.to_string(),
            FieldData::Whole(v) => v.to_string(),
            FieldData::Int(v) => v.to_string(),
            FieldData::Bool(v) => v.to_string(),
            FieldData::Text(v) => v.to_string(),
            FieldData::Color(v) => color_text(*v),
            FieldData::Target(_) => String::new(),
        }
    }

    /// Reads `text` as the same kind of value as `self`.
    pub fn parse_like(&self, text: &str) -> Option<FieldData> {
        Some(match self {
            FieldData::Number(_) => FieldData::Number(text.parse().ok()?),
            FieldData::Amount(_) => FieldData::Amount(text.parse::<f64>().ok()?.into()),
            FieldData::Whole(_) => FieldData::Whole(text.parse().ok()?),
            FieldData::Int(_) => FieldData::Int(text.parse().ok()?),
            FieldData::Bool(_) => FieldData::Bool(text.parse().ok()?),
            FieldData::Text(_) => FieldData::Text(text.into()),
            FieldData::Color(_) => FieldData::Color(parse_color(text)?),
            FieldData::Target(_) => return None,
        })
    }

    /// The kind of value, for messages.
    pub fn kind(&self) -> &'static str {
        match self {
            FieldData::Number(_) | FieldData::Amount(_) => "a number",
            FieldData::Whole(_) => "a whole number, 0 or more",
            FieldData::Int(_) => "a whole number from -2147483648 to 2147483647",
            FieldData::Bool(_) => "true or false",
            FieldData::Text(_) => "text",
            FieldData::Color(_) => "a color",
            FieldData::Target(_) => "an entity",
        }
    }
}

/// A component's fields in order, each with its default.
pub type Schema = Vec<(&'static str, FieldData)>;

/// Reads a schema written like a scene line: `shape=box w=1 every:whole=90`.
/// A value's form gives its type; `name:whole` is a whole number and
/// `name:text` is text that looks like something else.
///
/// # Panics
///
/// If an entry isn't `name=value`: a schema is part of the program.
pub fn schema(text: &'static str) -> Schema {
    text.split_whitespace()
        .map(|entry| {
            let (name, value) = entry.split_once('=').expect("a schema entry is name=value");
            match name.split_once(':') {
                Some((name, "whole")) => (
                    name,
                    FieldData::Whole(value.parse().expect("a whole number")),
                ),
                Some((name, _)) => (name, FieldData::Text(value.into())),
                None => (name, guess(value)),
            }
        })
        .collect()
}

/// What kind of value `text` looks like.
pub(crate) fn guess(text: &str) -> FieldData {
    if let Ok(b) = text.parse() {
        FieldData::Bool(b)
    } else if let Ok(n) = text.parse() {
        FieldData::Number(n)
    } else if let Some(c) = parse_color(text) {
        FieldData::Color(c)
    } else {
        FieldData::Text(text.into())
    }
}

/// `text` as a `&'static str`. Each different text is kept once and never
/// freed, so use it only for names that come from a game's files.
pub fn intern(text: &str) -> &'static str {
    static NAMES: Mutex<BTreeSet<&'static str>> = Mutex::new(BTreeSet::new());
    let mut names = NAMES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(known) = names.get(text) {
        return known;
    }
    let kept: &'static str = Box::leak(text.into());
    names.insert(kept);
    kept
}

/// One field's values, by entity slot. Rows of entities without the
/// component hold values that mean nothing.
#[derive(Clone)]
#[allow(missing_docs)] // named after the `FieldData` each one holds
pub enum Column {
    Number(Vec<f32>),
    Whole(Vec<u32>),
    Int(Vec<i32>),
    Bool(Vec<bool>),
    Text(Vec<Rc<str>>),
    Color(Vec<[u8; 4]>),
    /// Each entity's [`Entity::id`], or 0 for none.
    Target(Vec<u64>),
}

impl Column {
    fn new(like: &FieldData) -> Column {
        match like {
            // Only Rust components count exactly.
            FieldData::Number(_) | FieldData::Amount(_) => Column::Number(Vec::new()),
            FieldData::Whole(_) => Column::Whole(Vec::new()),
            FieldData::Int(_) => Column::Int(Vec::new()),
            FieldData::Bool(_) => Column::Bool(Vec::new()),
            FieldData::Text(_) => Column::Text(Vec::new()),
            FieldData::Color(_) => Column::Color(Vec::new()),
            FieldData::Target(_) => Column::Target(Vec::new()),
        }
    }

    fn get(&self, row: usize) -> FieldData {
        match self {
            Column::Number(v) => FieldData::Number(v[row]),
            Column::Whole(v) => FieldData::Whole(v[row]),
            Column::Int(v) => FieldData::Int(v[row]),
            Column::Bool(v) => FieldData::Bool(v[row]),
            Column::Text(v) => FieldData::Text(v[row].clone()),
            Column::Color(v) => FieldData::Color(v[row]),
            Column::Target(v) => FieldData::Target(Entity::from_id(v[row])),
        }
    }

    /// Makes room for `rows` rows.
    fn grow(&mut self, rows: usize) {
        match self {
            Column::Number(v) => v.resize(rows, 0.0),
            Column::Whole(v) => v.resize(rows, 0),
            Column::Int(v) => v.resize(rows, 0),
            Column::Bool(v) => v.resize(rows, false),
            Column::Text(v) => v.resize(rows, "".into()),
            Column::Color(v) => v.resize(rows, [0; 4]),
            Column::Target(v) => v.resize(rows, 0),
        }
    }

    /// Writes `row`. False if the value is of another kind.
    fn put(&mut self, row: usize, value: FieldData) -> bool {
        fn put<T>(v: &mut [T], row: usize, value: T) -> bool {
            v[row] = value;
            true
        }
        match (self, value) {
            (Column::Number(v), FieldData::Number(x)) => put(v, row, x),
            (Column::Number(v), FieldData::Amount(x)) => put(v, row, x.into()),
            (Column::Whole(v), FieldData::Whole(x)) => put(v, row, x),
            (Column::Int(v), FieldData::Int(x)) => put(v, row, x),
            (Column::Bool(v), FieldData::Bool(x)) => put(v, row, x),
            (Column::Text(v), FieldData::Text(x)) => put(v, row, x),
            (Column::Color(v), FieldData::Color(x)) => put(v, row, x),
            (Column::Target(v), FieldData::Target(x)) => put(v, row, x.map_or(0, Entity::id)),
            _ => false,
        }
    }
}

/// A component described by a game file, with its values by entity slot.
#[derive(Clone)]
pub struct Declared {
    name: &'static str,
    schema: Schema,
    /// A bit for each slot whose entity has it, as in [`crate::storage::Rows`].
    has: Vec<u64>,
    columns: Vec<Column>,
}

impl Declared {
    /// An empty component with these fields and defaults.
    pub fn new(name: &'static str, schema: Schema) -> Declared {
        Declared {
            name,
            columns: schema.iter().map(|(_, d)| Column::new(d)).collect(),
            schema,
            has: Vec::new(),
        }
    }

    /// The component's name.
    pub fn name(&self) -> &'static str {
        self.name
    }

    /// Its fields and their defaults.
    pub fn schema(&self) -> &Schema {
        &self.schema
    }

    /// A bit for each slot whose entity has it, as in [`crate::storage::Rows`].
    pub fn has(&self) -> &[u64] {
        &self.has
    }

    /// The values of each field, 64 rows for each word of [`Declared::has`].
    pub fn columns(&self) -> &[Column] {
        &self.columns
    }

    /// Moves the values out, without copying them, for rules compiled into
    /// the game. Until [`Declared::put`] no entity has the component.
    pub fn take(&mut self) -> (Vec<u64>, Vec<Column>) {
        let none = self.schema.iter().map(|(_, d)| Column::new(d)).collect();
        (
            std::mem::take(&mut self.has),
            std::mem::replace(&mut self.columns, none),
        )
    }

    /// Puts back what [`Declared::take`] gave, with what the rules changed.
    pub fn put(&mut self, (has, columns): (Vec<u64>, Vec<Column>)) {
        assert_eq!(columns.len(), self.schema.len(), "one column per field");
        (self.has, self.columns) = (has, columns);
    }

    pub(crate) fn get(&self, slot: usize, field: usize) -> Option<FieldData> {
        has(&self.has, slot).then(|| self.columns[field].get(slot))
    }

    pub(crate) fn set(&mut self, slot: usize, field: usize, value: FieldData) -> bool {
        has(&self.has, slot) && self.columns[field].put(slot, value)
    }

    /// Gives the entity in `slot` the component, or replaces its values.
    ///
    /// # Panics
    ///
    /// If `values` doesn't match the schema in number and kinds.
    pub(crate) fn insert(&mut self, slot: usize, values: Vec<FieldData>) {
        assert_eq!(values.len(), self.columns.len(), "one value per field");
        if self.has.len() <= slot / 64 {
            self.has.resize(slot / 64 + 1, 0);
            for column in &mut self.columns {
                column.grow(rows_for(slot));
            }
        }
        mark(&mut self.has, slot, true);
        for (column, value) in self.columns.iter_mut().zip(values) {
            assert!(
                column.put(slot, value),
                "{}: wrong kind of value",
                self.name
            );
        }
    }

    pub(crate) fn remove(&mut self, slot: usize) {
        if has(&self.has, slot) {
            mark(&mut self.has, slot, false);
        }
    }

    /// The component as `derive(Debug)` would print it.
    pub(crate) fn debug_text(&self, slot: usize, out: &mut String) {
        out.push_str(self.name);
        let mut between = " { ";
        for ((name, _), c) in self.schema.iter().zip(&self.columns) {
            let _ = write!(out, "{between}{name}: {:?}", c.get(slot));
            between = ", ";
        }
        if !self.columns.is_empty() {
            out.push_str(" }");
        }
    }
}

/// How a scene or a save writes the entity a target holds: its scene id, or
/// `@slot.generation` when no id leads back to it.
pub(crate) fn target_text(world: &World, target: Option<Entity>) -> String {
    let Some(e) = target else {
        return String::new();
    };
    if let Some(crate::components::Name(id)) = world.get(e)
        && !id.starts_with('@')
        && crate::scene::find(world, id) == Some(e)
    {
        return id.clone();
    }
    format!("@{}.{}", e.index(), e.generation())
}

/// Reads the `@slot.generation` form.
pub(crate) fn read_slot(text: &str) -> Option<Entity> {
    let (index, generation) = text.strip_prefix('@')?.split_once('.')?;
    Some(Entity::from_parts(
        index.parse().ok()?,
        generation.parse().ok()?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::{Registry, find, load, save, save_game};

    fn registry() -> Registry {
        let mut r = Registry::new();
        r.declare(
            "Enemy",
            schema("speed=30 every:whole=90 angry=false tag=a tint=#ff0000"),
        )
        .unwrap();
        r.declare("Hunter", vec![("target", FieldData::Target(None))])
            .unwrap();
        r
    }
    const SCENE: &str = "noir-scene 1
[hunter]
Hunter target=prey
[prey]
Position x=1 y=2
Enemy speed=12.5 angry=true
";

    #[test]
    fn a_whole_field_of_a_game_can_be_below_0() {
        let mut r = Registry::new();
        r.declare("Purse", vec![("coins", FieldData::Int(3))])
            .unwrap();
        let load =
            |text: &str| crate::scene::load(&format!("noir-scene 1\n[a]\nPurse {text}\n"), &r, 0);
        let s = load("coins=-2147483648").unwrap();
        let coins = r
            .by_name("Purse")
            .unwrap()
            .get(&s.world, s.world.entities()[0], "coins");
        assert_eq!(coins, Some(FieldData::Int(i32::MIN)));
        assert!(crate::scene::save(&s, &r).contains("Purse coins=-2147483648"));
        assert!(load("coins=1.5").is_err() && load("coins=2147483648").is_err());
        // Recordings from before games had this kind still play.
        assert_eq!(
            format!("{:?}", FieldData::Int(7)),
            format!("{:?}", FieldData::Whole(7))
        );
    }

    #[test]
    fn a_declared_component_loads_saves_and_prints_like_a_rust_one() {
        let reg = registry();
        let mut s = load(SCENE, &reg, 1).unwrap();
        let prey = find(&s.world, "prey").unwrap();
        let hunter = find(&s.world, "hunter").unwrap();
        let hunters = s.world.declared_place("Hunter").unwrap();
        let target = s.world.declared_value(hunters, hunter, 0);
        assert_eq!(target, Some(FieldData::Target(Some(prey))));
        let dump = s.world.dump();
        let line = "Enemy Enemy { speed: 12.5, every: 90, angry: true, tag: \"a\", tint: [255, 0, 0, 255] }";
        assert!(dump.contains(line), "{dump}");
        assert!(save(&s, &reg).contains("Hunter target=prey"));

        // A target without a name, and one that is gone, survive a save too.
        let unnamed = s.world.spawn();
        for target in [unnamed, prey] {
            let e = s.world.spawn();
            let v = vec![FieldData::Target(Some(target))];
            s.world.insert_declared(e, "Hunter", v);
        }
        s.world.despawn(prey);
        let again = load(&save_game(&s, &reg), &reg, 0).unwrap();
        assert_eq!(again.world.dump(), s.world.dump());
    }

    #[test]
    fn mistakes_in_declared_components_are_explained() {
        let error = |text: &str| load(text, &registry(), 0).err().unwrap().to_string();
        let e = error("noir-scene 1\n[a]\nHunter target=nobody\n");
        assert_eq!(e, "line 3: Hunter: no entity `nobody` in this scene.");
        let e = error("noir-scene 1\n[a]\nEnemy sped=3\n");
        assert_eq!(
            e,
            "line 3: `Enemy` has no field `sped`. Did you mean `speed`?"
        );
        let e = error("noir-scene 1\n[a]\nEnemy every=1.5\n");
        assert!(e.contains("whole number"), "{e}");
        assert!(registry().declare("Position", schema("x=0")).is_err());
    }

    #[test]
    fn rows_stay_with_their_entities() {
        let mut w = World::new(0);
        w.declare("Hp", &schema("now=0"));
        let all: Vec<_> = (0..4).map(|_| w.spawn()).collect();
        for (i, e) in all.iter().enumerate() {
            w.insert_declared(*e, "Hp", vec![FieldData::Number(i as f32)]);
        }
        w.despawn(all[1]);
        let new = w.spawn();
        let hp = |e| w.declared_value(0, e, 0);
        assert_eq!((hp(all[1]), hp(new)), (None, None));
        assert_eq!(hp(all[3]), Some(FieldData::Number(3.0)));
        assert_eq!(w.declared_entities(0), [all[0], all[2], all[3]]);
        // An old handle doesn't read what the slot's next entity has.
        w.insert_declared(new, "Hp", vec![FieldData::Number(9.0)]);
        assert_eq!(w.declared_value(0, all[1], 0), None);
        assert!(!w.set_declared_value(0, all[1], 0, FieldData::Number(1.0)));
    }

    #[test]
    fn every_engine_field_reads_back_what_was_set() {
        let reg = Registry::new();
        for (name, fields) in reg.schemas() {
            let c = reg.by_name(name).unwrap();
            for (field, default) in &fields {
                if name == "Tilemap" && ["file", "layer"].contains(field) {
                    continue;
                }
                let mut w = World::new(0);
                let e = w.spawn();
                // A Tilemap needs its file; the others start from their defaults.
                let start: &[(&str, FieldData)] = match name {
                    "Tilemap" => &[("file", FieldData::Text("a.txt".into()))],
                    _ => &[],
                };
                c.insert(&mut w, e, start)
                    .unwrap_or_else(|m| panic!("{name}: {m}"));
                assert_eq!(
                    c.get(&w, e, field).as_ref(),
                    Some(default),
                    "{name}.{field}"
                );
                let value = match default {
                    FieldData::Number(_) => FieldData::Number(0.5),
                    FieldData::Amount(_) => FieldData::Amount(16_777_217_u32.into()),
                    FieldData::Whole(_) => FieldData::Whole(3),
                    FieldData::Int(_) => FieldData::Int(-3),
                    FieldData::Bool(b) => FieldData::Bool(!b),
                    FieldData::Color(_) => FieldData::Color([1, 2, 3, 4]),
                    FieldData::Text(_) => match (name, *field) {
                        ("Paragraph", "align") => FieldData::Text("right".into()),
                        ("Light", "kind") => FieldData::Text("spot".into()),
                        ("Tween", "ease") => FieldData::Text("bounce".into()),
                        ("Tilemap", "things") => FieldData::Text("o=up.scene".into()),
                        ("Board", "cells") => FieldData::Text("0 1 2".into()),
                        ("Tilemap", "legend") => FieldData::Text("=#010203".into()),
                        _ => FieldData::Text("up".into()),
                    },
                    FieldData::Target(t) => FieldData::Target(*t),
                };
                match c.set(&mut w, e, field, &value) {
                    // Whole counts kept as a plain number.
                    Ok(()) if (name, *field) == ("Emitter", "burst") => {}
                    Ok(()) => assert_eq!(c.get(&w, e, field), Some(value), "{name}.{field}"),
                    Err(m) => panic!("{name}.{field}: {m}"),
                }
            }
        }
    }
}
