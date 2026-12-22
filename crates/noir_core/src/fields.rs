//! Components and fields picked by name while the game runs, for rules that
//! aren't Rust code, such as a game's `main.noira`.
//!
//! A [`Declared`] component is one a game file describes. Its values are
//! packed one column per field, so a loop over one field touches nothing else.

use std::collections::BTreeSet;
use std::fmt;
use std::rc::Rc;
use std::sync::Mutex;

use crate::scene::{color_text, parse_color};
use crate::{Entity, World};

/// The value of one field.
#[derive(Clone, PartialEq)]
pub enum FieldData {
    /// An `f32`.
    Number(f32),
    /// A whole number, 0 or more.
    Whole(u32),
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
            FieldData::Whole(v) => write!(f, "{v:?}"),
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
            FieldData::Whole(v) => v.to_string(),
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
            FieldData::Whole(_) => FieldData::Whole(text.parse().ok()?),
            FieldData::Bool(_) => FieldData::Bool(text.parse().ok()?),
            FieldData::Text(_) => FieldData::Text(text.into()),
            FieldData::Color(_) => FieldData::Color(parse_color(text)?),
            FieldData::Target(_) => return None,
        })
    }

    /// The kind of value, for messages.
    pub fn kind(&self) -> &'static str {
        match self {
            FieldData::Number(_) => "a number",
            FieldData::Whole(_) => "a whole number, 0 or more",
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

/// One field's values for every entity that has the component.
#[derive(Clone)]
#[allow(missing_docs)] // named after the `FieldData` each one holds
pub enum Column {
    Number(Vec<f32>),
    Whole(Vec<u32>),
    Bool(Vec<bool>),
    Text(Vec<Rc<str>>),
    Color(Vec<[u8; 4]>),
    Target(Vec<Option<Entity>>),
}

macro_rules! each_column {
    ($column:expr, $values:ident => $body:expr) => {
        match $column {
            Column::Number($values) => $body,
            Column::Whole($values) => $body,
            Column::Bool($values) => $body,
            Column::Text($values) => $body,
            Column::Color($values) => $body,
            Column::Target($values) => $body,
        }
    };
}

impl Column {
    fn new(like: &FieldData) -> Column {
        match like {
            FieldData::Number(_) => Column::Number(Vec::new()),
            FieldData::Whole(_) => Column::Whole(Vec::new()),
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
            Column::Bool(v) => FieldData::Bool(v[row]),
            Column::Text(v) => FieldData::Text(v[row].clone()),
            Column::Color(v) => FieldData::Color(v[row]),
            Column::Target(v) => FieldData::Target(v[row]),
        }
    }

    /// Writes `row`, or adds it when it's one past the end. False if the
    /// value is of another kind.
    fn put(&mut self, row: usize, value: FieldData) -> bool {
        fn put<T>(v: &mut Vec<T>, row: usize, value: T) -> bool {
            if row == v.len() {
                v.push(value);
            } else {
                v[row] = value;
            }
            true
        }
        match (self, value) {
            (Column::Number(v), FieldData::Number(x)) => put(v, row, x),
            (Column::Whole(v), FieldData::Whole(x)) => put(v, row, x),
            (Column::Bool(v), FieldData::Bool(x)) => put(v, row, x),
            (Column::Text(v), FieldData::Text(x)) => put(v, row, x),
            (Column::Color(v), FieldData::Color(x)) => put(v, row, x),
            (Column::Target(v), FieldData::Target(x)) => put(v, row, x),
            _ => false,
        }
    }
}

/// A component described by a game file, with its packed values.
#[derive(Clone)]
pub struct Declared {
    name: &'static str,
    schema: Schema,
    /// Where each entity slot's row is.
    rows: Vec<Option<u32>>,
    entities: Vec<Entity>,
    columns: Vec<Column>,
}

impl Declared {
    /// An empty component with these fields and defaults.
    pub fn new(name: &'static str, schema: Schema) -> Declared {
        Declared {
            name,
            columns: schema.iter().map(|(_, d)| Column::new(d)).collect(),
            schema,
            rows: Vec::new(),
            entities: Vec::new(),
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

    /// The entities that have it, in the order of the columns' rows.
    pub fn entities(&self) -> &[Entity] {
        &self.entities
    }

    /// The packed values of each field.
    pub fn columns(&self) -> &[Column] {
        &self.columns
    }

    /// The packed values of each field, to change in place.
    pub fn columns_mut(&mut self) -> &mut [Column] {
        &mut self.columns
    }

    /// `e`'s row in every column.
    pub fn row(&self, e: Entity) -> Option<usize> {
        let row = (*self.rows.get(e.index() as usize)?)? as usize;
        (self.entities[row] == e).then_some(row)
    }

    /// The value of field number `field` on `e`.
    pub fn get(&self, e: Entity, field: usize) -> Option<FieldData> {
        Some(self.columns[field].get(self.row(e)?))
    }

    /// Changes field number `field` on `e`. False if `e` doesn't have the
    /// component or the value is of another kind.
    pub fn set(&mut self, e: Entity, field: usize, value: FieldData) -> bool {
        self.row(e)
            .is_some_and(|row| self.columns[field].put(row, value))
    }

    /// Every value `e` has, in field order.
    pub fn values(&self, e: Entity) -> Option<Vec<FieldData>> {
        let row = self.row(e)?;
        Some(self.columns.iter().map(|c| c.get(row)).collect())
    }

    /// Gives `e` the component, or replaces its values.
    ///
    /// # Panics
    ///
    /// If `values` doesn't match the schema in number and kinds.
    pub(crate) fn insert(&mut self, e: Entity, values: Vec<FieldData>) {
        assert_eq!(values.len(), self.columns.len(), "one value per field");
        let row = self.row(e).unwrap_or_else(|| {
            let i = e.index() as usize;
            if self.rows.len() <= i {
                self.rows.resize(i + 1, None);
            }
            self.rows[i] = Some(self.entities.len() as u32);
            self.entities.push(e);
            self.entities.len() - 1
        });
        for (column, value) in self.columns.iter_mut().zip(values) {
            assert!(column.put(row, value), "{}: wrong kind of value", self.name);
        }
    }

    pub(crate) fn remove(&mut self, e: Entity) {
        let Some(row) = self.row(e) else { return };
        self.rows[e.index() as usize] = None;
        self.entities.swap_remove(row);
        for column in &mut self.columns {
            each_column!(column, v => { v.swap_remove(row); });
        }
        if let Some(moved) = self.entities.get(row) {
            self.rows[moved.index() as usize] = Some(row as u32);
        }
    }

    /// The component as `derive(Debug)` would print it.
    pub(crate) fn debug(&self, e: Entity) -> Option<String> {
        let row = self.row(e)?;
        if self.columns.is_empty() {
            return Some(self.name.into());
        }
        let fields: Vec<String> = self
            .schema
            .iter()
            .zip(&self.columns)
            .map(|((name, _), c)| format!("{name}: {:?}", c.get(row)))
            .collect();
        Some(format!("{} {{ {} }}", self.name, fields.join(", ")))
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
    fn a_declared_component_loads_saves_and_prints_like_a_rust_one() {
        let reg = registry();
        let mut s = load(SCENE, &reg, 1).unwrap();
        let prey = find(&s.world, "prey").unwrap();
        let hunter = find(&s.world, "hunter").unwrap();
        let hunters = s.world.declared_named("Hunter").unwrap();
        assert_eq!(hunters.get(hunter, 0), Some(FieldData::Target(Some(prey))));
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
        assert_eq!(e, "line 3: `Enemy` has no field `sped`.");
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
        let hp = w.declared_named("Hp").unwrap();
        assert_eq!((hp.get(all[1], 0), hp.get(new, 0)), (None, None));
        assert_eq!(hp.get(all[3], 0), Some(FieldData::Number(3.0)));
        assert_eq!(hp.entities().len(), 3);
    }

    #[test]
    fn every_engine_field_reads_back_what_was_set() {
        let reg = Registry::new();
        for (name, fields) in reg.schemas() {
            let c = reg.by_name(name).unwrap();
            for (field, default) in &fields {
                if (name, *field) == ("Tilemap", "file") {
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
                    FieldData::Whole(_) => FieldData::Whole(3),
                    FieldData::Bool(b) => FieldData::Bool(!b),
                    FieldData::Color(_) => FieldData::Color([1, 2, 3, 4]),
                    FieldData::Text(_) => match (name, *field) {
                        ("Light", "kind") => FieldData::Text("spot".into()),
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
