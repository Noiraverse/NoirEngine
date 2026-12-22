use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::fmt::{self, Write};

use crate::Rng;
use crate::fields::{Declared, FieldData, Schema};

/// Handle to an entity. The generation makes stale handles to a despawned
/// entity invalid even after its index is reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Entity {
    index: u32,
    generation: u32,
}

impl Entity {
    /// Slot number, reused after the entity is despawned.
    pub fn index(self) -> u32 {
        self.index
    }
    /// The handle with these numbers, whether or not such an entity exists.
    pub fn from_parts(index: u32, generation: u32) -> Self {
        Entity { index, generation }
    }
    /// How many times the slot was reused; tells old handles from new ones.
    pub fn generation(self) -> u32 {
        self.generation
    }
}

impl fmt::Display for Entity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}v{}", self.index, self.generation)
    }
}

/// Data attached to entities. `NAME` labels it in dumps and must be unique.
/// The `Debug` output is what [`World::dump`] prints, so keep it deterministic.
pub trait Component: fmt::Debug + 'static {
    /// The component's name in dumps and scene files.
    const NAME: &'static str;
}

/// Sparse-set storage: `sparse[index]` points into the packed `dense` arrays.
struct Storage<T> {
    sparse: Vec<Option<u32>>,
    entities: Vec<Entity>,
    data: Vec<T>,
}

impl<T> Storage<T> {
    fn new() -> Self {
        Storage {
            sparse: Vec::new(),
            entities: Vec::new(),
            data: Vec::new(),
        }
    }

    fn slot(&self, e: Entity) -> Option<usize> {
        let slot = (*self.sparse.get(e.index as usize)?)? as usize;
        (self.entities[slot] == e).then_some(slot)
    }

    fn insert(&mut self, e: Entity, value: T) {
        if let Some(slot) = self.slot(e) {
            self.data[slot] = value;
            return;
        }
        let i = e.index as usize;
        if self.sparse.len() <= i {
            self.sparse.resize(i + 1, None);
        }
        self.sparse[i] = Some(self.entities.len() as u32);
        self.entities.push(e);
        self.data.push(value);
    }

    fn remove(&mut self, e: Entity) -> Option<T> {
        let slot = self.slot(e)?;
        self.sparse[e.index as usize] = None;
        self.entities.swap_remove(slot);
        let value = self.data.swap_remove(slot);
        if let Some(moved) = self.entities.get(slot) {
            self.sparse[moved.index as usize] = Some(slot as u32);
        }
        Some(value)
    }
}

/// Type-erased storage so the world can despawn and dump without knowing `T`.
trait AnyStorage {
    fn name(&self) -> &'static str;
    fn type_name(&self) -> &'static str;
    fn remove_entity(&mut self, e: Entity);
    fn debug_entity(&self, e: Entity) -> Option<String>;
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;
}

impl AnyStorage for Declared {
    fn name(&self) -> &'static str {
        Declared::name(self)
    }
    fn type_name(&self) -> &'static str {
        Declared::name(self)
    }
    fn remove_entity(&mut self, e: Entity) {
        self.remove(e);
    }
    fn debug_entity(&self, e: Entity) -> Option<String> {
        self.debug(e)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

impl<T: Component> AnyStorage for Storage<T> {
    fn name(&self) -> &'static str {
        T::NAME
    }
    fn type_name(&self) -> &'static str {
        std::any::type_name::<T>()
    }
    fn remove_entity(&mut self, e: Entity) {
        self.remove(e);
    }
    fn debug_entity(&self, e: Entity) -> Option<String> {
        self.slot(e).map(|s| format!("{:?}", self.data[s]))
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// All entities, their components, the frame counter and the seeded RNG.
pub struct World {
    generations: Vec<u32>,
    alive: Vec<bool>,
    free: Vec<u32>,
    storages: HashMap<TypeId, Box<dyn AnyStorage>>,
    frame: u64,
    seed: u64,
    deferred: Vec<Deferred>,
    actions: Vec<String>,
    resources: HashMap<TypeId, Box<dyn Any>>,
    /// Components that a game file describes, in the order they were declared.
    declared: Vec<Declared>,
    /// Deterministic RNG. Systems must draw randomness only from here.
    pub rng: Rng,
}

/// A queued change, applied at the next sync point.
type Deferred = Box<dyn FnOnce(&mut World)>;

impl World {
    /// Creates an empty world whose RNG is seeded with `seed`.
    pub fn new(seed: u64) -> Self {
        World {
            generations: Vec::new(),
            alive: Vec::new(),
            free: Vec::new(),
            storages: HashMap::new(),
            frame: 0,
            seed,
            deferred: Vec::new(),
            actions: Vec::new(),
            resources: HashMap::new(),
            declared: Vec::new(),
            rng: Rng::new(seed),
        }
    }

    /// Queues a change (spawn, despawn, insert, ...) to run at the next sync
    /// point. [`crate::Schedule`] applies the queue after every system, in the
    /// order the changes were queued, so systems never change the entity set
    /// while another system is iterating it.
    pub fn defer(&mut self, change: impl FnOnce(&mut World) + 'static) {
        self.deferred.push(Box::new(change));
    }

    /// Queues a despawn. A stale handle is ignored when the queue is applied.
    pub fn defer_despawn(&mut self, e: Entity) {
        self.defer(move |w| {
            w.despawn(e);
        });
    }

    /// Runs every queued change in queue order. Changes queued while applying
    /// run after the current batch, in the same call.
    pub fn apply_deferred(&mut self) {
        while !self.deferred.is_empty() {
            for change in std::mem::take(&mut self.deferred) {
                change(self);
            }
        }
    }

    /// Input actions for the frame being run, in the order they were given.
    pub fn actions(&self) -> &[String] {
        &self.actions
    }

    /// Sets the input actions for the next frame. Runners call this before
    /// each frame; see [`crate::replay::run`].
    pub fn set_actions(&mut self, actions: Vec<String>) {
        self.actions = actions;
    }

    /// Stores one value of type `T` outside any entity, such as a physics
    /// world or this frame's collision events. Resources are not part of
    /// [`World::dump`]; keep what matters for the game in components.
    pub fn insert_resource<T: 'static>(&mut self, value: T) {
        self.resources.insert(TypeId::of::<T>(), Box::new(value));
    }

    /// The resource of type `T`, if one was inserted.
    pub fn resource<T: 'static>(&self) -> Option<&T> {
        self.resources.get(&TypeId::of::<T>())?.downcast_ref()
    }

    /// The resource of type `T`, mutably.
    pub fn resource_mut<T: 'static>(&mut self) -> Option<&mut T> {
        self.resources.get_mut(&TypeId::of::<T>())?.downcast_mut()
    }

    /// Takes a resource out, so a system can use it alongside `&mut World`
    /// and put it back.
    pub fn remove_resource<T: 'static>(&mut self) -> Option<T> {
        self.resources
            .remove(&TypeId::of::<T>())
            .map(|b| *b.downcast().expect("stored under its own TypeId"))
    }

    /// The seed the world was made with.
    pub fn seed(&self) -> u64 {
        self.seed
    }

    /// Number of frames run so far.
    pub fn frame(&self) -> u64 {
        self.frame
    }

    /// Each entity slot's generation, and the free slots in the order they
    /// will be reused. With [`World::frame`], all a save game needs to
    /// give entities back their exact ids.
    pub fn slots(&self) -> (&[u32], &[u32]) {
        (&self.generations, &self.free)
    }

    /// Puts back what [`World::slots`] and [`World::frame`] gave, on a
    /// world with no entities yet. Returns the live entities, by index.
    pub fn restore_slots(
        &mut self,
        frame: u64,
        generations: Vec<u32>,
        free: Vec<u32>,
    ) -> Result<Vec<Entity>, String> {
        if !self.generations.is_empty() {
            return Err("slots can only be restored on an empty world.".into());
        }
        let mut alive = vec![true; generations.len()];
        for &i in &free {
            match alive.get_mut(i as usize) {
                Some(a) if *a => *a = false,
                _ => return Err(format!("free slot {i} is out of range or listed twice.")),
            }
        }
        let live = (0..generations.len() as u32)
            .filter(|&i| alive[i as usize])
            .map(|index| Entity {
                index,
                generation: generations[index as usize],
            })
            .collect();
        (self.generations, self.alive, self.free, self.frame) = (generations, alive, free, frame);
        Ok(live)
    }

    /// Takes entities' slots back to what [`World::slots`] gave earlier, to
    /// undo spawns and despawns. Take the components off what was spawned
    /// with [`World::strip`] first, then give back what was despawned.
    pub fn rewind_slots(&mut self, generations: Vec<u32>, free: Vec<u32>) {
        self.alive = vec![true; generations.len()];
        for &i in &free {
            self.alive[i as usize] = false;
        }
        (self.generations, self.free) = (generations, free);
    }

    /// Removes all of `e`'s components and leaves the entity.
    pub fn strip(&mut self, e: Entity) {
        for storage in self.storages.values_mut() {
            storage.remove_entity(e);
        }
        for declared in &mut self.declared {
            declared.remove(e);
        }
    }

    pub(crate) fn advance_frame(&mut self) {
        self.frame += 1;
    }

    /// Creates an entity, reusing the most recently freed index if any.
    pub fn spawn(&mut self) -> Entity {
        if let Some(index) = self.free.pop() {
            self.alive[index as usize] = true;
            return Entity {
                index,
                generation: self.generations[index as usize],
            };
        }
        let index = u32::try_from(self.generations.len()).expect("more than u32::MAX entities");
        self.generations.push(0);
        self.alive.push(true);
        Entity {
            index,
            generation: 0,
        }
    }

    /// Removes an entity and all its components. Returns false if it was
    /// already gone (stale handle).
    pub fn despawn(&mut self, e: Entity) -> bool {
        if !self.is_alive(e) {
            return false;
        }
        self.strip(e);
        let i = e.index as usize;
        self.alive[i] = false;
        self.generations[i] = self.generations[i].wrapping_add(1);
        self.free.push(e.index);
        true
    }

    /// Whether `e` still exists.
    pub fn is_alive(&self, e: Entity) -> bool {
        let i = e.index as usize;
        self.alive.get(i).copied().unwrap_or(false) && self.generations[i] == e.generation
    }

    /// Number of live entities.
    pub fn len(&self) -> usize {
        self.alive.iter().filter(|a| **a).count()
    }

    /// Whether the world has no entities.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Live entities, sorted by index.
    pub fn entities(&self) -> Vec<Entity> {
        (0..self.alive.len() as u32)
            .filter(|&i| self.alive[i as usize])
            .map(|i| Entity {
                index: i,
                generation: self.generations[i as usize],
            })
            .collect()
    }

    /// Every component that a game file describes.
    pub fn declared(&self) -> &[Declared] {
        &self.declared
    }

    /// Every component that a game file describes, to change its values. Their
    /// order never changes, so a place in this list can be kept.
    pub fn declared_mut(&mut self) -> &mut [Declared] {
        &mut self.declared
    }

    /// The component that a game file describes as `name`.
    pub fn declared_named(&self, name: &str) -> Option<&Declared> {
        self.declared.iter().find(|d| d.name() == name)
    }

    /// The component that a game file describes as `name`, to change its values.
    pub fn declared_named_mut(&mut self, name: &str) -> Option<&mut Declared> {
        self.declared.iter_mut().find(|d| d.name() == name)
    }

    /// Makes room for a component that a game file describes. Declaring a
    /// name again with other fields drops the values it had.
    pub fn declare(&mut self, name: &'static str, schema: &Schema) {
        match self.declared.iter_mut().find(|d| d.name() == name) {
            Some(d) if d.schema() == schema => {}
            Some(d) => *d = Declared::new(name, schema.clone()),
            None => self.declared.push(Declared::new(name, schema.clone())),
        }
    }

    /// Forgets every declared component and its values.
    pub fn undeclare_all(&mut self) {
        self.declared.clear();
    }

    /// Gives `e` a declared component with these values, one per field.
    ///
    /// # Panics
    /// If `e` is not alive, `name` isn't declared or a value doesn't fit.
    pub fn insert_declared(&mut self, e: Entity, name: &str, values: Vec<FieldData>) {
        assert!(self.is_alive(e), "insert {name} on dead entity {e}");
        self.declared_named_mut(name)
            .unwrap_or_else(|| panic!("`{name}` is not declared"))
            .insert(e, values);
    }

    /// Adds or replaces a component.
    ///
    /// # Panics
    /// If `e` is not alive; inserting on a despawned entity is a logic bug.
    pub fn insert<T: Component>(&mut self, e: Entity, value: T) {
        assert!(self.is_alive(e), "insert {} on dead entity {e}", T::NAME);
        self.storage_mut::<T>().insert(e, value);
    }

    /// Removes and returns a component.
    pub fn remove<T: Component>(&mut self, e: Entity) -> Option<T> {
        self.storages
            .get_mut(&TypeId::of::<T>())?
            .as_any_mut()
            .downcast_mut::<Storage<T>>()?
            .remove(e)
    }

    /// `e`'s component of type `T`, if it has one.
    pub fn get<T: Component>(&self, e: Entity) -> Option<&T> {
        let s = self.storage::<T>()?;
        s.slot(e).map(|slot| &s.data[slot])
    }

    /// `e`'s component of type `T`, mutably.
    pub fn get_mut<T: Component>(&mut self, e: Entity) -> Option<&mut T> {
        let s = self
            .storages
            .get_mut(&TypeId::of::<T>())?
            .as_any_mut()
            .downcast_mut::<Storage<T>>()?;
        s.slot(e).map(|slot| &mut s.data[slot])
    }

    /// Every `(entity, component)` pair of type `T`, sorted by entity.
    pub fn query<T: Component>(&self) -> Vec<(Entity, &T)> {
        let Some(s) = self.storage::<T>() else {
            return Vec::new();
        };
        let mut out: Vec<_> = s.entities.iter().copied().zip(&s.data).collect();
        out.sort_by_key(|(e, _)| *e);
        out
    }

    /// Entities that have a `T`, sorted. Collect first, then mutate freely.
    pub fn entities_with<T: Component>(&self) -> Vec<Entity> {
        self.query::<T>().into_iter().map(|(e, _)| e).collect()
    }

    /// Calls `f` for every entity with an `A`, with its `B` if it has one.
    /// Storage order, not entity order, like [`World::join_mut`]; read-only,
    /// so it suits building a frame from many entities.
    pub fn join<'w, A: Component, B: Component>(
        &'w self,
        mut f: impl FnMut(Entity, &'w A, Option<&'w B>),
    ) {
        let Some(a) = self.storage::<A>() else {
            return;
        };
        let b = self.storage::<B>();
        for (e, va) in a.entities.iter().zip(&a.data) {
            f(*e, va, b.and_then(|b| b.slot(*e).map(|slot| &b.data[slot])));
        }
    }

    /// Calls `f` for every entity that has both an `A` and a `B`, with `B`
    /// mutable. Runs straight over the packed arrays, so it's the fast path
    /// for per-entity updates. The visit order is storage order, not entity
    /// order: use it only when each entity's update doesn't read another's.
    pub fn join_mut<A: Component, B: Component>(&mut self, mut f: impl FnMut(Entity, &A, &mut B)) {
        assert_ne!(
            TypeId::of::<A>(),
            TypeId::of::<B>(),
            "join_mut needs two different components"
        );
        // Take B's storage out of the map so A can be borrowed alongside it.
        let Some(mut boxed) = self.storages.remove(&TypeId::of::<B>()) else {
            return;
        };
        let b = boxed
            .as_any_mut()
            .downcast_mut::<Storage<B>>()
            .expect("storage type matches its TypeId");
        if let Some(a) = self.storage::<A>() {
            for (e, va) in a.entities.iter().zip(&a.data) {
                if let Some(slot) = b.slot(*e) {
                    f(*e, va, &mut b.data[slot]);
                }
            }
        }
        self.storages.insert(TypeId::of::<B>(), boxed);
    }

    /// Stable, sorted plain-text view of the whole state.
    ///
    /// Entities are sorted by index, components by `NAME`. Equal states give
    /// byte-identical dumps.
    pub fn dump(&self) -> String {
        let mut out = String::new();
        self.write_dump(&mut out);
        out
    }

    fn write_dump(&self, out: &mut impl Write) {
        let mut storages: Vec<&dyn AnyStorage> = self.storages.values().map(|s| &**s).collect();
        storages.extend(self.declared.iter().map(|d| d as &dyn AnyStorage));
        // The full type name breaks a tie between two components with one NAME (CORE-2).
        storages.sort_by_key(|s| (s.name(), s.type_name()));
        let _ = writeln!(out, "frame {}", self.frame);
        let _ = writeln!(out, "seed {}", self.seed);
        // Two runs that drew different random numbers aren't the same state (CORE-7).
        let [state, inc] = self.rng.state();
        let _ = writeln!(out, "rng {state:016x} {inc:016x}");
        for e in self.entities() {
            let _ = writeln!(out, "entity {e}");
            for s in &storages {
                if let Some(text) = s.debug_entity(e) {
                    let _ = writeln!(out, "  {} {text}", s.name());
                }
            }
        }
    }

    /// 64-bit FNV-1a hash of [`World::dump`].
    pub fn state_hash(&self) -> u64 {
        // Hashes the dump as it is written, without building the whole string.
        struct Fnv(u64);
        impl Write for Fnv {
            fn write_str(&mut self, s: &str) -> std::fmt::Result {
                for b in s.bytes() {
                    self.0 = (self.0 ^ b as u64).wrapping_mul(0x0000_0100_0000_01b3);
                }
                Ok(())
            }
        }
        let mut h = Fnv(0xcbf2_9ce4_8422_2325);
        self.write_dump(&mut h);
        h.0
    }

    fn storage<T: Component>(&self) -> Option<&Storage<T>> {
        self.storages
            .get(&TypeId::of::<T>())?
            .as_any()
            .downcast_ref::<Storage<T>>()
    }

    fn storage_mut<T: Component>(&mut self) -> &mut Storage<T> {
        self.storages
            .entry(TypeId::of::<T>())
            .or_insert_with(|| Box::new(Storage::<T>::new()))
            .as_any_mut()
            .downcast_mut::<Storage<T>>()
            .expect("storage type matches its TypeId")
    }
}
