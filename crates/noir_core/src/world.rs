use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::fmt::{self, Write};

use crate::Rng;
use crate::components::Position;
use crate::fields::{Declared, FieldData, Schema};
use crate::storage::{Rows, Storage, count, each, has, slots};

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
    /// The handle as one number: the generation in the high half and the
    /// slot plus 1 in the low half, so it's never 0.
    #[inline]
    pub fn id(self) -> u64 {
        u64::from(self.generation) << 32 | (u64::from(self.index) + 1)
    }
    /// The handle that [`Entity::id`] gave, or `None` for a free slot or 0.
    #[inline]
    pub fn from_id(id: u64) -> Option<Self> {
        let index = (id as u32).checked_sub(1)?;
        Some(Entity {
            index,
            generation: (id >> 32) as u32,
        })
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

    /// Any value, to fill the rows of entities that don't have the component.
    /// With one, loops over many entities run faster. `scene_component!`
    /// writes it for you.
    fn blank() -> Option<Self>
    where
        Self: Sized,
    {
        None
    }
}

/// Type-erased storage so the world can despawn and dump without knowing `T`.
trait AnyStorage {
    fn name(&self) -> &'static str;
    fn type_name(&self) -> &'static str;
    fn clear(&mut self, slot: usize);
    /// Writes the component as `{:?}` does, if the entity in this slot has one.
    fn debug(&self, slot: usize, before: &str, out: &mut String);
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
    fn clear(&mut self, slot: usize) {
        self.remove(slot);
    }
    fn debug(&self, slot: usize, before: &str, out: &mut String) {
        if crate::storage::has(self.has(), slot) {
            out.push_str(before);
            self.debug_text(slot, out);
            out.push('\n');
        }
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
    fn clear(&mut self, slot: usize) {
        self.remove(slot);
    }
    fn debug(&self, slot: usize, before: &str, out: &mut String) {
        if let Some(v) = self.get(slot) {
            out.push_str(before);
            let _ = writeln!(out, "{v:?}");
        }
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// Hashes a [`TypeId`] by taking its bits as they are, since they're already
/// a hash. The default hasher was most of the cost of [`World::get`].
#[derive(Default)]
struct TypeHasher(u64);

type ByType = std::hash::BuildHasherDefault<TypeHasher>;

impl std::hash::Hasher for TypeHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for b in bytes {
            self.0 = self.0.rotate_left(8) ^ u64::from(*b);
        }
    }
    fn write_u64(&mut self, bits: u64) {
        self.0 = bits;
    }
}

/// Every `T` in a world, from [`World::view`]: [`World::get`] for a loop over
/// many entities, without finding the component's storage each time.
pub struct View<'w, T> {
    ids: &'w [u64],
    storage: Option<&'w Storage<T>>,
}

impl<'w, T: Component> View<'w, T> {
    /// The entity's `T`, if it has one.
    pub fn get(&self, e: Entity) -> Option<&'w T> {
        let slot = slot_of(self.ids, e)?;
        self.storage?.get(slot)
    }

    /// Every entity that has a `T`, with it, lowest slot first.
    pub fn iter(&self) -> impl Iterator<Item = (Entity, &'w T)> + use<'w, T> {
        let ids = self.ids;
        self.storage.into_iter().flat_map(move |s| {
            slots(s.has()).filter_map(move |i| Some((Entity::from_id(ids[i])?, s.at(i))))
        })
    }

    /// Calls `f` with everything [`View::iter`] gives. Faster in big loops.
    #[inline]
    pub fn for_each(&self, mut f: impl FnMut(Entity, &'w T)) {
        let Some(s) = self.storage else { return };
        for (i, word) in s.has().iter().enumerate() {
            each(i, *word, |slot| {
                if let Some(e) = Entity::from_id(self.ids[slot]) {
                    f(e, s.at(slot));
                }
            });
        }
    }

    /// The entity in `slot`, if there is one.
    pub fn entity(&self, slot: usize) -> Option<Entity> {
        Entity::from_id(*self.ids.get(slot)?)
    }

    /// Every value, at the row of its slot, when `T` has a row per slot (see
    /// [`Rows`]). `None` when no entity has had one yet, and for components
    /// that are stored packed. Read only the rows that [`View::has`] marks.
    pub fn rows(&self) -> Option<&'w [T]> {
        self.storage?.rows()
    }

    /// How many entities have a `T`.
    pub fn len(&self) -> usize {
        self.storage.map_or(0, |s| count(s.has()))
    }

    /// A bit for each slot whose entity has a `T`, as in [`Rows`].
    pub fn has(&self) -> &'w [u64] {
        self.storage.map_or(&[], |s| s.has())
    }

    /// Whether no entity has a `T`.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// The slot of `e`, if it's alive.
#[inline]
fn slot_of(ids: &[u64], e: Entity) -> Option<usize> {
    let slot = e.index as usize;
    (*ids.get(slot)? == e.id()).then_some(slot)
}

/// Entity ids, taken out of a [`World`] so that rules compiled into the game
/// can spawn and destroy without calling it.
#[derive(Debug, Default)]
pub struct Slots {
    /// One per slot: [`Entity::id`], or with 0 in the low half for a free
    /// slot, whose high half is the generation its next entity gets.
    pub ids: Vec<u64>,
    /// The free slots. The last one is used first.
    pub free: Vec<u32>,
}

impl Slots {
    fn new(generations: Vec<u32>, free: Vec<u32>) -> Result<Slots, String> {
        let mut ids: Vec<u64> = (0..)
            .zip(generations)
            .map(|(index, generation)| Entity { index, generation }.id())
            .collect();
        for &i in &free {
            match ids.get_mut(i as usize) {
                Some(id) if *id as u32 != 0 => *id &= !0xffff_ffff,
                _ => return Err(format!("free slot {i} is out of range or listed twice.")),
            }
        }
        Ok(Slots { ids, free })
    }
}

/// All entities, their components, the frame counter and the seeded RNG.
pub struct World {
    slots: Slots,
    /// Goes up whenever a `Position` may have changed.
    moves: u64,
    storages: HashMap<TypeId, Box<dyn AnyStorage>, ByType>,
    frame: u64,
    seed: u64,
    deferred: Vec<Deferred>,
    actions: Vec<String>,
    resources: HashMap<TypeId, Box<dyn Any>, ByType>,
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
            slots: Slots::default(),
            moves: 0,
            storages: HashMap::default(),
            frame: 0,
            seed,
            deferred: Vec::new(),
            actions: Vec::new(),
            resources: HashMap::default(),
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
    pub fn slots(&self) -> (Vec<u32>, &[u32]) {
        let generations = self.slots.ids.iter().map(|id| (id >> 32) as u32);
        (generations.collect(), &self.slots.free)
    }

    /// Puts back what [`World::slots`] and [`World::frame`] gave, on a
    /// world with no entities yet. Returns the live entities, by index.
    pub fn restore_slots(
        &mut self,
        frame: u64,
        generations: Vec<u32>,
        free: Vec<u32>,
    ) -> Result<Vec<Entity>, String> {
        if !self.slots.ids.is_empty() {
            return Err("slots can only be restored on an empty world.".into());
        }
        self.slots = Slots::new(generations, free)?;
        self.frame = frame;
        Ok(self.entities())
    }

    /// Takes entities' slots back to what [`World::slots`] gave earlier, to
    /// undo spawns and despawns. Take the components off what was spawned
    /// with [`World::strip`] first, then give back what was despawned.
    pub fn rewind_slots(&mut self, generations: Vec<u32>, free: Vec<u32>) {
        self.slots = Slots::new(generations, free).expect("slots that a world gave");
    }

    /// Removes all of `e`'s components and leaves the entity.
    pub fn strip(&mut self, e: Entity) {
        if let Some(slot) = slot_of(&self.slots.ids, e) {
            self.clear(slot);
        }
    }

    fn clear(&mut self, slot: usize) {
        for storage in self.storages.values_mut() {
            storage.clear(slot);
        }
        for declared in &mut self.declared {
            declared.remove(slot);
        }
        self.moves += 1;
    }

    /// Goes up whenever a [`Position`] may have changed: one was added,
    /// removed or borrowed to change. Something built from positions is out
    /// of date once this differs.
    pub fn moves(&self) -> u64 {
        self.moves
    }

    /// Says that positions changed, for code that changes them in taken rows.
    pub fn moved(&mut self) {
        self.moves += 1;
    }

    /// Moves the entity ids out, for rules compiled into the game. Until
    /// [`World::put_slots`] the world has no entities.
    pub fn take_slots(&mut self) -> Slots {
        std::mem::take(&mut self.slots)
    }

    /// Puts back the ids that [`World::take_slots`] gave. `destroyed` holds
    /// the ids of the entities the rules destroyed, in order. They lose the
    /// components that the rules didn't take, so call this before
    /// [`World::put_rows`].
    pub fn put_slots(&mut self, slots: Slots, destroyed: &[u64]) {
        self.slots = slots;
        for e in destroyed.iter().filter_map(|id| Entity::from_id(*id)) {
            self.clear(e.index as usize);
        }
    }

    /// Moves every `T` out, without copying them, for rules compiled into the
    /// game. Until [`World::put_rows`] no entity has a `T`.
    ///
    /// # Panics
    /// If `T` has no [`Component::blank`].
    pub fn take_rows<T: Component>(&mut self) -> Rows<T> {
        self.storage_mut::<T>()
            .take()
            .unwrap_or_else(|| panic!("{} needs a `blank` for rules to use it", T::NAME))
    }

    /// Puts back what [`World::take_rows`] gave, with what the rules changed.
    pub fn put_rows<T: Component>(&mut self, rows: Rows<T>) {
        self.storage_mut::<T>().put(rows);
    }

    pub(crate) fn advance_frame(&mut self) {
        self.frame += 1;
    }

    /// Makes new entities take the lowest free indices first.
    pub(crate) fn free_slots_in_order(&mut self) {
        self.slots.free.sort_unstable_by(|a, b| b.cmp(a));
    }

    /// Creates an entity, reusing the most recently freed index if any.
    pub fn spawn(&mut self) -> Entity {
        let Slots { ids, free } = &mut self.slots;
        let slot = free.pop().map_or(ids.len(), |i| i as usize);
        if slot == ids.len() {
            ids.push(0);
        }
        let e = Entity {
            index: u32::try_from(slot)
                .ok()
                .filter(|i| *i < u32::MAX)
                .expect("more than u32::MAX entities"),
            generation: (ids[slot] >> 32) as u32,
        };
        ids[slot] = e.id();
        e
    }

    /// Removes an entity and all its components. Returns false if it was
    /// already gone (stale handle).
    pub fn despawn(&mut self, e: Entity) -> bool {
        let Some(slot) = slot_of(&self.slots.ids, e) else {
            return false;
        };
        self.clear(slot);
        self.slots.ids[slot] = u64::from(e.generation.wrapping_add(1)) << 32;
        self.slots.free.push(e.index);
        true
    }

    /// Whether `e` still exists.
    pub fn is_alive(&self, e: Entity) -> bool {
        slot_of(&self.slots.ids, e).is_some()
    }

    /// Number of live entities.
    pub fn len(&self) -> usize {
        self.slots.ids.len() - self.slots.free.len()
    }

    /// Whether the world has no entities.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Live entities, sorted by index.
    pub fn entities(&self) -> Vec<Entity> {
        let ids = self.slots.ids.iter();
        ids.filter_map(|id| Entity::from_id(*id)).collect()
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

    /// The number of the component that a game file describes as `name`.
    pub fn declared_place(&self, name: &str) -> Option<usize> {
        self.declared.iter().position(|d| d.name() == name)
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
        let slot = slot_of(&self.slots.ids, e)
            .unwrap_or_else(|| panic!("insert {name} on dead entity {e}"));
        self.declared_named_mut(name)
            .unwrap_or_else(|| panic!("`{name}` is not declared"))
            .insert(slot, values);
    }

    /// Whether `e` has declared component number `declared`.
    pub fn has_declared(&self, declared: usize, e: Entity) -> bool {
        slot_of(&self.slots.ids, e).is_some_and(|slot| has(self.declared[declared].has(), slot))
    }

    /// `e`'s value of field number `field` of declared component number
    /// `declared`, if it has one.
    pub fn declared_value(&self, declared: usize, e: Entity, field: usize) -> Option<FieldData> {
        self.declared[declared].get(slot_of(&self.slots.ids, e)?, field)
    }

    /// Changes what [`World::declared_value`] gives. False if `e` doesn't
    /// have the component or the value is of another kind.
    pub fn set_declared_value(
        &mut self,
        declared: usize,
        e: Entity,
        field: usize,
        value: FieldData,
    ) -> bool {
        slot_of(&self.slots.ids, e)
            .is_some_and(|slot| self.declared[declared].set(slot, field, value))
    }

    /// The entities that have declared component number `declared`, sorted.
    pub fn declared_entities(&self, declared: usize) -> Vec<Entity> {
        slots(self.declared[declared].has())
            .filter_map(|i| Entity::from_id(self.slots.ids[i]))
            .collect()
    }

    /// Takes a declared component off `e`.
    pub fn remove_declared(&mut self, declared: usize, e: Entity) {
        if let Some(slot) = slot_of(&self.slots.ids, e) {
            self.declared[declared].remove(slot);
        }
    }

    /// Adds or replaces a component.
    ///
    /// # Panics
    /// If `e` is not alive; inserting on a despawned entity is a logic bug.
    pub fn insert<T: Component>(&mut self, e: Entity, value: T) {
        let slot = slot_of(&self.slots.ids, e)
            .unwrap_or_else(|| panic!("insert {} on dead entity {e}", T::NAME));
        self.note_move::<T>();
        self.storage_mut::<T>().insert(slot, value);
    }

    /// Removes and returns a component.
    pub fn remove<T: Component>(&mut self, e: Entity) -> Option<T> {
        let slot = slot_of(&self.slots.ids, e)?;
        self.note_move::<T>();
        self.storage_if_any::<T>()?.remove(slot)
    }

    /// `e`'s component of type `T`, if it has one.
    pub fn get<T: Component>(&self, e: Entity) -> Option<&T> {
        self.storage::<T>()?.get(slot_of(&self.slots.ids, e)?)
    }

    /// `e`'s component of type `T`, mutably.
    pub fn get_mut<T: Component>(&mut self, e: Entity) -> Option<&mut T> {
        let slot = slot_of(&self.slots.ids, e)?;
        self.note_move::<T>();
        self.storage_if_any::<T>()?.get_mut(slot)
    }

    /// Every `(entity, component)` pair of type `T`, sorted by entity.
    pub fn query<T: Component>(&self) -> Vec<(Entity, &T)> {
        let view = self.view();
        let mut out = Vec::with_capacity(view.len());
        view.for_each(|e, v| out.push((e, v)));
        out
    }

    /// Whether anything ever had a `T` in this world. It costs almost nothing to ask, so a
    /// system can leave at once in a game that doesn't use its component.
    pub fn knows<T: Component>(&self) -> bool {
        self.storages.contains_key(&TypeId::of::<T>())
    }

    /// Entities that have a `T`, sorted. Collect first, then mutate freely.
    pub fn entities_with<T: Component>(&self) -> Vec<Entity> {
        let view = self.view::<T>();
        let mut out = Vec::with_capacity(view.len());
        view.for_each(|e, _| out.push(e));
        out
    }

    /// Every `T`, for looking up many entities' in a loop.
    pub fn view<T: Component>(&self) -> View<'_, T> {
        View {
            ids: &self.slots.ids,
            storage: self.storage(),
        }
    }

    /// A number that stays the same until some `T` of this world may have changed, was added or
    /// was removed. No other world ever has the same one, so what was worked out from every `T`
    /// can be kept with it.
    pub fn stamp<T: Component>(&self) -> u64 {
        self.storage::<T>().map_or(0, Storage::stamp)
    }

    /// The slots ([`Entity::index`]) of each `T` that may have changed since [`World::stamp`] gave
    /// `stamp`, lowest first. `None` when nobody knows: some `T` was added or removed, very many
    /// changed, or it's too long ago. Then every `T` has to be looked at.
    pub fn changed_since<T: Component>(&self, stamp: u64) -> Option<Vec<u32>> {
        self.storage::<T>()?.changed_since(stamp)
    }

    /// Calls `f` for every entity with an `A`, with its `B` if it has one.
    /// Lowest slot first.
    pub fn join<'w, A: Component, B: Component>(
        &'w self,
        mut f: impl FnMut(Entity, &'w A, Option<&'w B>),
    ) {
        let b = self.storage::<B>();
        self.view::<A>()
            .for_each(|e, va| f(e, va, b.and_then(|b| b.get(e.index as usize))));
    }

    /// Calls `f` for every entity that has both an `A` and a `B`, with `B`
    /// mutable, lowest slot first. Runs straight over the rows, so it's the
    /// fast path for per-entity updates.
    pub fn join_mut<A: Component, B: Component>(&mut self, mut f: impl FnMut(Entity, &A, &mut B)) {
        assert_ne!(
            TypeId::of::<A>(),
            TypeId::of::<B>(),
            "join_mut needs two different components"
        );
        self.note_move::<B>();
        // Take B's storage out of the map so A can be borrowed alongside it.
        let Some(mut boxed) = self.storages.remove(&TypeId::of::<B>()) else {
            return;
        };
        let b = boxed
            .as_any_mut()
            .downcast_mut::<Storage<B>>()
            .expect("storage type matches its TypeId");
        b.touch();
        if let Some(a) = self.storage::<A>() {
            for i in 0..a.has().len().min(b.has().len()) {
                each(i, a.has()[i] & b.has()[i], |slot| {
                    if let Some(e) = Entity::from_id(self.slots.ids[slot]) {
                        f(e, a.at(slot), b.at_mut(slot));
                    }
                });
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
        self.write_dump(&mut out, |_| {});
        out
    }

    /// Adds the dump to `out`, and calls `take` with that after each thing, so that it can empty it.
    fn write_dump(&self, out: &mut String, mut take: impl FnMut(&mut String)) {
        let mut storages: Vec<&dyn AnyStorage> = self.storages.values().map(|s| &**s).collect();
        storages.extend(self.declared.iter().map(|d| d as &dyn AnyStorage));
        // The full type name breaks a tie between two components with one NAME (CORE-2).
        storages.sort_by_key(|s| (s.name(), s.type_name()));
        let _ = writeln!(out, "frame {}", self.frame);
        let _ = writeln!(out, "seed {}", self.seed);
        // Two runs that drew different random numbers aren't the same state (CORE-7).
        let [state, inc] = self.rng.state();
        let _ = writeln!(out, "rng {state:016x} {inc:016x}");
        let named: Vec<(String, &dyn AnyStorage)> = storages
            .into_iter()
            .map(|s| (format!("  {} ", s.name()), s))
            .collect();
        for e in self.entities() {
            let _ = writeln!(out, "entity {e}");
            for (before, s) in &named {
                s.debug(e.index as usize, before, out);
            }
            take(out);
        }
    }

    /// 64-bit FNV-1a hash of [`World::dump`].
    pub fn state_hash(&self) -> u64 {
        fn fnv(hash: u64, text: &str) -> u64 {
            text.bytes().fold(hash, |h, b| {
                (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
            })
        }
        const START: u64 = 0xcbf2_9ce4_8422_2325;
        let mut text = String::new();
        // Hashing takes nearly as long as writing, so with many things another thread does it.
        // Few aren't worth a thread, and a browser has none.
        if self.len() < 2_000 || cfg!(target_family = "wasm") {
            let mut hash = START;
            self.write_dump(&mut text, |part| {
                hash = fnv(hash, part);
                part.clear();
            });
            return fnv(hash, &text);
        }
        std::thread::scope(|s| {
            let (give, take) = std::sync::mpsc::sync_channel::<String>(4);
            let hash = s.spawn(move || take.iter().fold(START, |h, part| fnv(h, &part)));
            self.write_dump(&mut text, |part| {
                if part.len() > 1 << 16 {
                    let next = String::with_capacity(part.capacity());
                    let _ = give.send(std::mem::replace(part, next));
                }
            });
            let _ = give.send(text);
            drop(give);
            hash.join().expect("hashing can't fail")
        })
    }

    #[inline]
    fn note_move<T: Component>(&mut self) {
        if TypeId::of::<T>() == TypeId::of::<Position>() {
            self.moves += 1;
        }
    }

    fn storage_if_any<T: Component>(&mut self) -> Option<&mut Storage<T>> {
        self.storages
            .get_mut(&TypeId::of::<T>())?
            .as_any_mut()
            .downcast_mut()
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
