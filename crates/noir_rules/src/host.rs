//! NoirEngine's world as Noira's rules see it.

use std::cell::RefCell;
use std::collections::HashMap;

use noir_core::components::Name;
use noir_core::fields::{FieldData, Schema};
use noir_core::input::Input;
use noir_core::scene::{ByName, Kept, Registry, find};
use noir_core::{Entity, World};
use noira::{Host, Value};

/// A component in the order Noira counts them.
pub(crate) struct Component {
    name: &'static str,
    schema: Schema,
    how: How,
}

enum How {
    /// A Rust type.
    Rust(ByName),
    /// A component the game file describes: its place in [`World::declared`].
    Declared(usize),
}

/// Looks up the components called `names`, in that order. `world` must have
/// been loaded with `registry`.
pub(crate) fn components(registry: &Registry, world: &World) -> Vec<Component> {
    let schemas = registry.schemas().into_iter();
    let place = |name| world.declared().iter().position(|d| d.name() == name);
    schemas
        .map(|(name, schema)| Component {
            how: match place(name) {
                Some(i) => How::Declared(i),
                None => How::Rust(registry.by_name(name).expect("just listed")),
            },
            name,
            schema,
        })
        .collect()
}

/// What an event has changed, to put it back if the event fails.
enum Change {
    Set(Entity, usize, usize, FieldData),
    Spawned(Entity),
    Destroyed(Entity, Kept),
}

/// Lets rules read and change `world` for one event.
pub(crate) struct Engine<'a> {
    pub(crate) world: &'a mut World,
    pub(crate) registry: &'a Registry,
    pub(crate) components: &'a [Component],
    /// Where each id was found last. An entity can go and another take its
    /// name, so it's checked each time.
    pub(crate) names: &'a RefCell<HashMap<String, Entity>>,
    changes: Vec<Change>,
    /// The slots before the first spawn or despawn.
    slots: Option<(Vec<u32>, Vec<u32>)>,
    random: [u64; 2],
}

impl<'a> Engine<'a> {
    pub(crate) fn new(
        world: &'a mut World,
        registry: &'a Registry,
        components: &'a [Component],
        names: &'a RefCell<HashMap<String, Entity>>,
    ) -> Self {
        Engine {
            random: world.rng.state(),
            world,
            registry,
            components,
            names,
            changes: Vec::new(),
            slots: None,
        }
    }

    /// Takes back everything the event did, so the game can go on once its
    /// rules are fixed.
    pub(crate) fn undo(mut self) {
        self.world.rng = noir_core::Rng::from_state(self.random);
        let changes = std::mem::take(&mut self.changes);
        if let Some((generations, free)) = self.slots.take() {
            for change in &changes {
                if let Change::Spawned(e) = change {
                    self.world.strip(*e);
                }
            }
            self.world.rewind_slots(generations, free);
        }
        for change in changes.into_iter().rev() {
            match change {
                Change::Set(e, component, field, old) => {
                    // One that was spawned by the event is gone again.
                    if self.world.is_alive(e) {
                        self.write(e, component, field, &old)
                            .expect("the value was there before");
                    }
                }
                Change::Destroyed(e, kept) => {
                    if self.world.is_alive(e) {
                        self.registry.restore(self.world, e, kept);
                    }
                }
                Change::Spawned(_) => {}
            }
        }
    }

    fn read(&self, e: Entity, component: usize, field: usize) -> Option<FieldData> {
        let c = &self.components[component];
        match &c.how {
            How::Declared(i) => self.world.declared_value(*i, e, field),
            How::Rust(t) => t.get(self.world, e, c.schema[field].0),
        }
    }

    fn write(
        &mut self,
        e: Entity,
        component: usize,
        field: usize,
        value: &FieldData,
    ) -> Result<(), String> {
        let c = &self.components[component];
        match &c.how {
            How::Declared(i) => {
                if self.world.set_declared_value(*i, e, field, value.clone()) {
                    Ok(())
                } else {
                    Err(format!("it has no `{}`.", c.name))
                }
            }
            How::Rust(t) => t.set(self.world, e, c.schema[field].0, value),
        }
    }

    /// Sets a field and remembers what it was.
    fn change(
        &mut self,
        thing: u64,
        component: usize,
        field: usize,
        new: &FieldData,
    ) -> Result<(), String> {
        let old = entity(thing).and_then(|e| Some((e, self.read(e, component, field)?)));
        let Some((e, old)) = old else {
            return Err(format!("it has no `{}`.", self.components[component].name));
        };
        self.write(e, component, field, new)?;
        self.changes.push(Change::Set(e, component, field, old));
        Ok(())
    }

    fn note_slots(&mut self) {
        if self.slots.is_none() {
            let (generations, free) = self.world.slots();
            self.slots = Some((generations, free.to_vec()));
        }
    }

    /// `value` as field number `field` holds it.
    fn fit(&self, component: usize, field: usize, value: Value) -> Result<FieldData, String> {
        let (name, default) = &self.components[component].schema[field];
        Ok(match (default, value) {
            // Noira has one kind of number and checks whole ones itself.
            (FieldData::Whole(_) | FieldData::Int(_), Value::Number(n)) => {
                if n < 0.0 || n.fract() != 0.0 || !n.is_finite() {
                    // To the crate, both kinds are the same.
                    let kind = FieldData::Whole(0).kind();
                    return Err(format!("`{name}` must be {kind}, got {n}."));
                }
                match default {
                    FieldData::Int(_) => FieldData::Int(n as i32),
                    _ => FieldData::Whole(n as u32),
                }
            }
            (FieldData::Number(_), Value::Number(n)) => FieldData::Number(n),
            (FieldData::Amount(_), Value::Number(n)) => FieldData::Amount(n.into()),
            (FieldData::Bool(_), Value::Bool(b)) => FieldData::Bool(b),
            (FieldData::Text(_), Value::Text(t)) => FieldData::Text(t),
            (FieldData::Color(_), Value::Color(c)) => FieldData::Color(c),
            (FieldData::Target(_), Value::Thing(t)) => FieldData::Target(entity(t)),
            _ => return Err(format!("`{name}` must be {}.", default.kind())),
        })
    }
}

/// An entity as rules carry it. 0 is no entity.
pub(crate) fn thing(e: Entity) -> u64 {
    e.id()
}

pub(crate) fn entity(thing: u64) -> Option<Entity> {
    Entity::from_id(thing)
}

fn value(data: FieldData) -> Value {
    match data {
        FieldData::Number(n) => Value::Number(n),
        FieldData::Amount(n) => Value::Number(n.into()),
        FieldData::Whole(n) => Value::Number(n as f32),
        FieldData::Int(n) => Value::Number(n as f32),
        FieldData::Bool(b) => Value::Bool(b),
        FieldData::Text(t) => Value::Text(t),
        FieldData::Color(c) => Value::Color(c),
        FieldData::Target(t) => Value::Thing(t.map_or(0, thing)),
    }
}

impl Host for Engine<'_> {
    fn get(&self, thing: u64, component: usize, field: usize) -> Option<Value> {
        self.read(entity(thing)?, component, field).map(value)
    }

    fn set(
        &mut self,
        thing: u64,
        component: usize,
        field: usize,
        value: Value,
    ) -> Result<(), String> {
        let new = self.fit(component, field, value)?;
        self.change(thing, component, field, &new)
    }

    fn get_amount(&self, thing: u64, component: usize, field: usize) -> Option<f64> {
        match self.read(entity(thing)?, component, field)? {
            FieldData::Amount(n) => Some(n.into()),
            FieldData::Number(n) => Some(n.into()),
            _ => None,
        }
    }

    fn set_amount(
        &mut self,
        thing: u64,
        component: usize,
        field: usize,
        value: f64,
    ) -> Result<(), String> {
        self.change(thing, component, field, &FieldData::Amount(value.into()))
    }

    fn alive(&self, thing: u64) -> bool {
        entity(thing).is_some_and(|e| self.world.is_alive(e))
    }

    fn all(&self, component: usize) -> Vec<u64> {
        // Lowest slot first is part of the language, and how both give them.
        let all = match &self.components[component].how {
            How::Declared(i) => self.world.declared_entities(*i),
            How::Rust(t) => t.entities(self.world),
        };
        all.into_iter().map(thing).collect()
    }

    fn spawn(&mut self, parts: Vec<(usize, Vec<Value>)>) -> Result<(), String> {
        self.note_slots();
        let e = self.world.spawn();
        self.changes.push(Change::Spawned(e));
        for (component, values) in parts {
            let mut fields = Vec::with_capacity(values.len());
            for (field, v) in values.into_iter().enumerate() {
                let name = self.components[component].schema[field].0;
                fields.push((name, self.fit(component, field, v)?));
            }
            let c = &self.components[component];
            match &c.how {
                How::Declared(_) => {
                    let values = fields.into_iter().map(|(_, v)| v).collect();
                    self.world.insert_declared(e, c.name, values);
                }
                How::Rust(t) => t
                    .insert(self.world, e, &fields)
                    .map_err(|m| format!("{}: {m}", c.name))?,
            }
        }
        Ok(())
    }

    fn destroy(&mut self, thing: u64) {
        if let Some(e) = entity(thing).filter(|e| self.world.is_alive(*e)) {
            self.note_slots();
            let kept = self.registry.keep(self.world, e);
            self.changes.push(Change::Destroyed(e, kept));
            // At once, so the next spawn takes this slot. That's part of the language.
            self.world.despawn(e);
        }
    }

    fn named(&self, id: &str) -> u64 {
        let is = |e: &Entity| self.world.get::<Name>(*e).is_some_and(|n| n.0 == id);
        if let Some(e) = self.names.borrow().get(id).copied().filter(is) {
            return thing(e);
        }
        let Some(e) = find(self.world, id) else {
            return 0;
        };
        self.names.borrow_mut().insert(id.to_string(), e);
        thing(e)
    }

    fn held(&self, action: &str) -> bool {
        self.world
            .resource::<Input>()
            .is_some_and(|i| i.held(action))
    }

    fn pressed(&self, action: &str) -> bool {
        self.world
            .resource::<Input>()
            .is_some_and(|i| i.pressed(action))
    }

    fn frame(&self) -> u32 {
        self.world.frame() as u32
    }

    fn random(&mut self, low: f32, high: f32) -> f32 {
        self.world.rng.range_f32(low, high)
    }

    fn pick(&mut self, count: usize) -> usize {
        self.world.rng.next_u32() as usize % count
    }

    fn play(&mut self, sound: &str, volume: f32) {
        noir_core::audio::play(self.world, sound, volume, 0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use noir_core::fields::schema;
    use noir_core::scene::load;

    const SCENE: &str = "noir-scene 1
[hero]
Position x=1 y=2
Sprite w=4 h=4
Hp now=3
[ghost]
Hunter target=hero
Collider shape=ball r=2
";

    fn game() -> (Registry, World) {
        let mut r = Registry::new();
        noir_physics::register(&mut r);
        r.declare("Hp", schema("now=5 lives:whole=2")).unwrap();
        r.declare("Hunter", vec![("target", FieldData::Target(None))])
            .unwrap();
        let world = load(SCENE, &r, 7).unwrap().world;
        (r, world)
    }

    fn at(components: &[Component], name: &str) -> usize {
        components.iter().position(|c| c.name == name).unwrap()
    }

    #[test]
    fn rules_read_change_spawn_and_destroy() {
        let (reg, mut w) = game();
        let parts = components(&reg, &w);
        let names = RefCell::default();
        let [hp, hunter, position, collider] =
            ["Hp", "Hunter", "Position", "Collider"].map(|n| at(&parts, n));
        let mut h = Engine::new(&mut w, &reg, &parts, &names);
        let (hero, ghost) = (h.named("hero"), h.named("ghost"));
        assert_eq!(h.get(ghost, hunter, 0), Some(Value::Thing(hero)));
        assert_eq!(h.get(hero, hp, 1), Some(Value::Number(2.0)));
        assert_eq!((h.get(ghost, hp, 0), h.named("nobody")), (None, 0));

        h.set(hero, position, 0, Value::Number(9.0)).unwrap();
        assert_eq!(h.get(hero, position, 0), Some(Value::Number(9.0)));
        let e = h.set(hero, hp, 1, Value::Number(1.5)).unwrap_err();
        assert!(e.contains("whole number"), "{e}");
        let r = parts[collider]
            .schema
            .iter()
            .position(|(n, _)| *n == "r")
            .unwrap();
        assert!(h.set(ghost, collider, r, Value::Number(-1.0)).is_err());

        // A destroyed thing's slot goes to the next spawn, with a new number.
        h.destroy(hero);
        assert!(!h.alive(hero) && h.get(hero, hp, 0).is_none());
        h.spawn(vec![(hp, vec![Value::Number(1.0), Value::Number(0.0)])])
            .unwrap();
        let new = h.all(hp)[0];
        assert_eq!((new as u32, new >> 32), (hero as u32, 1));
        assert_eq!(h.named("hero"), 0);
    }

    #[test]
    fn a_failed_event_leaves_no_trace() {
        let (reg, mut w) = game();
        let parts = components(&reg, &w);
        let names = RefCell::default();
        let [hp, position] = ["Hp", "Position"].map(|n| at(&parts, n));
        let (before, slots) = (w.dump(), format!("{:?}", w.slots()));
        let mut h = Engine::new(&mut w, &reg, &parts, &names);
        let (hero, ghost) = (h.named("hero"), h.named("ghost"));
        h.random(0.0, 1.0);
        h.set(hero, hp, 0, Value::Number(1.0)).unwrap();
        h.destroy(ghost);
        h.destroy(hero);
        for _ in 0..3 {
            h.spawn(vec![(
                position,
                vec![Value::Number(1.0), Value::Number(0.0)],
            )])
            .unwrap();
        }
        let new = h.all(position)[0];
        h.set(new, position, 0, Value::Number(4.0)).unwrap();
        h.destroy(new);
        h.undo();
        assert_eq!(w.dump(), before);
        assert_eq!(format!("{:?}", w.slots()), slots);
    }
}
