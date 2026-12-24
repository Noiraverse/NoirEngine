//! How a [`World`](crate::World) keeps one kind of component.
//!
//! An entity's slot is its row in every component, so a loop over several
//! components reads the same row of each and always runs lowest slot first.
//! A bit per slot says whether the entity has the component.

use crate::{Component, Entity};

/// The largest component, in bytes, that gets a row for every slot. A single
/// large one on a high slot would reserve that much for every slot below it.
pub const LARGEST_ROW: usize = 64;

/// One component of many entities, by slot. Rules compiled into the game
/// borrow these with [`World::take_rows`](crate::World::take_rows).
#[derive(Debug)]
pub struct Rows<T> {
    /// Bit `slot % 64` of word `slot / 64` is set when the entity in that
    /// slot has the component.
    pub has: Vec<u64>,
    /// 64 rows for each word of `has`. A row without its bit holds a valid
    /// value that means nothing.
    pub data: Vec<T>,
}

impl<T> Default for Rows<T> {
    fn default() -> Self {
        Rows {
            has: Vec::new(),
            data: Vec::new(),
        }
    }
}

impl<T> Rows<T> {
    /// The value of the entity in `slot`, if it has one.
    #[inline]
    pub fn get_mut(&mut self, slot: usize) -> Option<&mut T> {
        has(&self.has, slot).then(|| &mut self.data[slot])
    }
}

/// Something kept for many entities outside the world, such as each one's
/// physics body. Found by slot, and always in entity order. A slot holds one
/// entity's at a time.
#[derive(Debug, Clone)]
pub struct BySlot<T> {
    slots: Vec<Option<(Entity, T)>>,
}

impl<T> Default for BySlot<T> {
    fn default() -> Self {
        BySlot { slots: Vec::new() }
    }
}

impl<T> BySlot<T> {
    /// What is kept for `e`.
    #[inline]
    pub fn get(&self, e: Entity) -> Option<&T> {
        let (owner, value) = self.slots.get(e.index() as usize)?.as_ref()?;
        (*owner == e).then_some(value)
    }

    /// What is kept for `e`, to change it.
    #[inline]
    pub fn get_mut(&mut self, e: Entity) -> Option<&mut T> {
        let (owner, value) = self.slots.get_mut(e.index() as usize)?.as_mut()?;
        (*owner == e).then_some(value)
    }

    /// Keeps `value` for `e`, in place of what its slot had.
    pub fn insert(&mut self, e: Entity, value: T) {
        let slot = e.index() as usize;
        if self.slots.len() <= slot {
            self.slots.resize_with(slot + 1, || None);
        }
        self.slots[slot] = Some((e, value));
    }

    /// Takes out what is kept for `e`.
    pub fn remove(&mut self, e: Entity) -> Option<T> {
        self.get(e)?;
        self.slots[e.index() as usize]
            .take()
            .map(|(_, value)| value)
    }

    /// Every entity with what is kept for it, lowest slot first.
    pub fn iter(&self) -> impl Iterator<Item = (Entity, &T)> {
        self.slots.iter().flatten().map(|(e, v)| (*e, v))
    }

    /// [`BySlot::iter`], to change what is kept.
    pub fn iter_mut(&mut self) -> impl Iterator<Item = (Entity, &mut T)> {
        self.slots.iter_mut().flatten().map(|(e, v)| (*e, v))
    }
}

/// Whether the bit of `slot` is set.
#[inline]
pub fn has(words: &[u64], slot: usize) -> bool {
    words
        .get(slot / 64)
        .is_some_and(|w| w >> (slot % 64) & 1 == 1)
}

/// The slots whose bit is set, lowest first.
pub fn slots(words: &[u64]) -> impl Iterator<Item = usize> + '_ {
    words.iter().enumerate().flat_map(|(i, w)| ones(i, *w))
}

/// The slots that word number `i` stands for, where `word` has a bit.
#[inline]
pub fn ones(i: usize, mut word: u64) -> impl Iterator<Item = usize> {
    std::iter::from_fn(move || {
        (word != 0).then(|| {
            let bit = word.trailing_zeros() as usize;
            word &= word - 1;
            i * 64 + bit
        })
    })
}

/// Calls `f` with each slot of word number `i` that has a bit in `word`.
#[inline]
pub(crate) fn each(i: usize, word: u64, f: impl FnMut(usize)) {
    if word == u64::MAX {
        // Every slot in use, as in most big loops: no bits to look for.
        (i * 64..i * 64 + 64).for_each(f);
    } else {
        ones(i, word).for_each(f);
    }
}

pub(crate) fn count(words: &[u64]) -> usize {
    words.iter().map(|w| w.count_ones() as usize).sum()
}

/// Sets or clears the bit of `slot`. `words` must reach that far.
pub(crate) fn mark(words: &mut [u64], slot: usize, on: bool) {
    let bit = 1 << (slot % 64);
    if on {
        words[slot / 64] |= bit;
    } else {
        words[slot / 64] &= !bit;
    }
}

/// How many rows to have so that `slot` is one of them.
pub(crate) fn rows_for(slot: usize) -> usize {
    (slot / 64 + 1) * 64
}

/// Where a packed component's values are: `data` holds only those in use.
#[derive(Default)]
struct Packed {
    /// The place in `data` of each slot that has the component.
    place: Vec<u32>,
    /// The slot of each value in `data`.
    slot: Vec<u32>,
}

/// Every `T` in a world. Small ones with a [`Component::blank`] have a row
/// per slot. The rest are packed, and found through a table.
pub(crate) struct Storage<T> {
    rows: Rows<T>,
    packed: Option<Packed>,
    /// See [`Storage::stamp`]. 0 since the last change.
    stamp: std::cell::Cell<u64>,
    log: std::cell::RefCell<Log>,
}

/// Which slots had their value changed since the last few stamps. It's empty once something else
/// happened, or too much.
#[derive(Default)]
struct Log {
    /// Each stamp that was given, and how many of `slots` there were then.
    stamps: Vec<(u64, usize)>,
    slots: Vec<u32>,
}

impl Log {
    /// How many slots it keeps. With more, looking at every value is about as fast.
    const SLOTS: usize = 4096;
    const STAMPS: usize = 64;

    fn clear(&mut self) {
        self.stamps.clear();
        self.slots.clear();
    }
}

impl<T: Component> Storage<T> {
    pub(crate) fn new() -> Self {
        let by_slot = size_of::<T>() <= LARGEST_ROW && T::blank().is_some();
        Storage {
            rows: Rows::default(),
            packed: (!by_slot).then(Packed::default),
            stamp: Default::default(),
            log: Default::default(),
        }
    }

    /// A number that stays the same until something may have changed a value here, and that no
    /// other storage ever had. Work done from the values can be kept as long as it's the same.
    pub(crate) fn stamp(&self) -> u64 {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        if self.stamp.get() == 0 {
            let next = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            self.stamp.set(next);
            let mut log = self.log.borrow_mut();
            if log.stamps.len() == Log::STAMPS {
                log.stamps.drain(..Log::STAMPS / 2);
                let gone = log.stamps[0].1;
                log.slots.drain(..gone);
                log.stamps.iter_mut().for_each(|(_, at)| *at -= gone);
            }
            let at = log.slots.len();
            log.stamps.push((next, at));
        }
        self.stamp.get()
    }

    /// The slots whose values may have changed since `stamp` was the [`Storage::stamp`], in order.
    /// `None` when that isn't known anymore, or when some came or went.
    pub(crate) fn changed_since(&self, stamp: u64) -> Option<Vec<u32>> {
        let log = self.log.borrow();
        let (_, at) = log.stamps.iter().find(|(s, _)| *s == stamp)?;
        let mut slots = log.slots[*at..].to_vec();
        slots.sort_unstable();
        slots.dedup();
        Some(slots)
    }

    /// Says that any value may change. All but [`Storage::at_mut`] do it themselves.
    #[inline]
    pub(crate) fn touch(&mut self) {
        *self.stamp.get_mut() = 0;
        self.log.get_mut().clear();
    }

    /// Says that only the value of this slot may change.
    #[inline]
    fn touch_one(&mut self, slot: usize) {
        *self.stamp.get_mut() = 0;
        let log = self.log.get_mut();
        // Without a stamp nobody can ask, so this costs nothing in a loop over everything.
        let Some((_, at)) = log.stamps.last() else {
            return;
        };
        // Each field that is set comes here, so the same slot often comes again.
        if log.slots[*at..].last() == Some(&(slot as u32)) {
            return;
        }
        match log.slots.len() < Log::SLOTS {
            true => log.slots.push(slot as u32),
            false => log.clear(),
        }
    }

    /// The row of a slot whose bit is set.
    #[inline]
    fn row(&self, slot: usize) -> usize {
        match &self.packed {
            None => slot,
            Some(p) => p.place[slot] as usize,
        }
    }

    pub(crate) fn has(&self) -> &[u64] {
        &self.rows.has
    }

    /// All rows, if they are by slot.
    pub(crate) fn rows(&self) -> Option<&[T]> {
        self.packed.is_none().then_some(&self.rows.data)
    }

    /// The value of a slot whose bit is known to be set.
    #[inline]
    pub(crate) fn at(&self, slot: usize) -> &T {
        &self.rows.data[self.row(slot)]
    }

    /// [`Storage::at`], to change it.
    #[inline]
    pub(crate) fn at_mut(&mut self, slot: usize) -> &mut T {
        let row = self.row(slot);
        &mut self.rows.data[row]
    }

    #[inline]
    pub(crate) fn get(&self, slot: usize) -> Option<&T> {
        has(&self.rows.has, slot).then(|| self.at(slot))
    }

    #[inline]
    pub(crate) fn get_mut(&mut self, slot: usize) -> Option<&mut T> {
        self.touch_one(slot);
        has(&self.rows.has, slot).then(|| self.at_mut(slot))
    }

    pub(crate) fn insert(&mut self, slot: usize, value: T) {
        if let Some(old) = self.get_mut(slot) {
            *old = value;
            return;
        }
        self.touch();
        let Rows { has, data } = &mut self.rows;
        if has.len() <= slot / 64 {
            has.resize(slot / 64 + 1, 0);
        }
        mark(has, slot, true);
        match &mut self.packed {
            Some(p) => {
                if p.place.len() <= slot {
                    p.place.resize(rows_for(slot), 0);
                }
                p.place[slot] = data.len() as u32;
                p.slot.push(slot as u32);
                data.push(value);
            }
            None => {
                if data.len() <= slot {
                    data.resize_with(rows_for(slot), blank);
                }
                data[slot] = value;
            }
        }
    }

    pub(crate) fn remove(&mut self, slot: usize) -> Option<T> {
        if !has(&self.rows.has, slot) {
            return None;
        }
        self.touch();
        let row = self.row(slot);
        mark(&mut self.rows.has, slot, false);
        let data = &mut self.rows.data;
        Some(match &mut self.packed {
            None => std::mem::replace(&mut data[slot], blank()),
            Some(p) => {
                p.slot.swap_remove(row);
                if let Some(moved) = p.slot.get(row) {
                    p.place[*moved as usize] = row as u32;
                }
                data.swap_remove(row)
            }
        })
    }

    /// Moves the rows out, leaving none. `None` if `T` has no blank value.
    pub(crate) fn take(&mut self) -> Option<Rows<T>> {
        self.touch();
        if let Some(p) = &mut self.packed {
            // A large component that rules use: give it a row per slot after all.
            T::blank()?;
            let packed = std::mem::take(&mut self.rows.data);
            let slots = std::mem::take(&mut p.slot);
            self.packed = None;
            self.rows.data.resize_with(self.rows.has.len() * 64, blank);
            for (value, slot) in packed.into_iter().zip(slots) {
                self.rows.data[slot as usize] = value;
            }
        }
        Some(std::mem::take(&mut self.rows))
    }

    /// Puts back what [`Storage::take`] gave.
    pub(crate) fn put(&mut self, rows: Rows<T>) {
        assert!(self.packed.is_none(), "{}: not taken", T::NAME);
        assert_eq!(rows.data.len(), rows.has.len() * 64, "{}", T::NAME);
        self.rows = rows;
        self.touch();
    }
}

fn blank<T: Component>() -> T {
    T::blank().expect("checked when the storage was made")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Rng;
    use std::collections::BTreeMap;

    #[derive(Debug, Clone, PartialEq)]
    struct Small(String);
    impl Component for Small {
        const NAME: &'static str = "Small";
        fn blank() -> Option<Self> {
            Some(Small(String::new()))
        }
    }
    #[derive(Debug, Clone, PartialEq)]
    struct Large(String, [u8; LARGEST_ROW]);
    impl Component for Large {
        const NAME: &'static str = "Large";
        fn blank() -> Option<Self> {
            Some(Large(String::new(), [0; LARGEST_ROW]))
        }
    }

    /// Does the same random changes to a storage and to a plain map.
    fn agrees_with_a_map<T: Component + Clone + PartialEq>(make: fn(u32) -> T, packed: bool) {
        let mut s = Storage::<T>::new();
        assert_eq!(s.packed.is_some(), packed);
        let mut map = BTreeMap::new();
        let mut rng = Rng::new(3);
        let (mut stamp, mut before) = (s.stamp(), Vec::new());
        // What everything was at earlier stamps.
        let mut earlier: Vec<(u64, BTreeMap<usize, T>)> = vec![(stamp, map.clone())];
        let mut known = 0;
        for i in 0..5_000 {
            let slot = rng.next_u32() as usize % 300;
            // In half of the time, nothing comes or goes.
            let what = rng.next_u32() % 5;
            match if i / 50 % 2 == 0 { 4 } else { what } {
                0 | 1 => {
                    s.insert(slot, make(i));
                    map.insert(slot, make(i));
                }
                2 | 3 => assert_eq!(s.remove(slot), map.remove(&slot)),
                _ => {
                    if let Some(v) = s.get_mut(slot) {
                        *v = make(i);
                        map.insert(slot, make(i));
                    }
                }
            }
            // The stamp changes with the values, and only then.
            let now: Vec<(usize, T)> = slots(s.has()).map(|i| (i, s.at(i).clone())).collect();
            assert!(s.stamp() != stamp || now == before, "change {i}");
            assert_eq!(s.stamp(), s.stamp());
            (stamp, before) = (s.stamp(), now);
            // Often nobody asks for a while. Whoever does learns of all that is different.
            let (old, then) = &earlier[rng.next_u32() as usize % earlier.len()];
            if let Some(changed) = s.changed_since(*old) {
                known += usize::from(!changed.is_empty());
                assert!(then.keys().eq(map.keys()), "change {i}");
                let differ = map.iter().filter(|(slot, v)| then[slot] != **v);
                assert!(
                    differ
                        .map(|(slot, _)| *slot as u32)
                        .all(|s| changed.contains(&s))
                );
            }
            earlier.push((stamp, map.clone()));
            if earlier.len() > 90 {
                earlier.remove(0);
            }
            assert_eq!(s.get(slot), map.get(&slot));
        }
        assert!(known > 100, "{known}");
        let check = |s: &Storage<T>| {
            assert!(slots(s.has()).eq(map.keys().copied()));
            assert!(slots(s.has()).all(|i| s.get(i) == map.get(&i)));
            assert_eq!(count(s.has()), map.len());
        };
        check(&s);
        let rows = s.take().unwrap();
        assert!(slots(&rows.has).all(|i| rows.data[i] == map[&i]));
        assert_eq!(s.get(*map.keys().next().unwrap()), None);
        s.put(rows);
        check(&s);
    }

    #[test]
    fn small_and_large_components_keep_what_they_are_given() {
        agrees_with_a_map(|i| Small(i.to_string()), false);
        agrees_with_a_map(|i| Large(i.to_string(), [i as u8; LARGEST_ROW]), true);
    }

    #[test]
    fn by_slot_tells_an_old_handle_from_the_slots_next_entity() {
        let mut kept = BySlot::default();
        let (old, new) = (Entity::from_parts(2, 0), Entity::from_parts(2, 1));
        kept.insert(old, "old");
        kept.insert(Entity::from_parts(1, 5), "one");
        assert_eq!((kept.get(old), kept.get(new)), (Some(&"old"), None));
        assert_eq!(kept.remove(new), None);
        assert_eq!(kept.remove(old), Some("old"));
        kept.insert(new, "new");
        assert_eq!(kept.get(old), None);
        let all: Vec<_> = kept.iter().map(|(e, v)| (e.index(), *v)).collect();
        assert_eq!(all, [(1, "one"), (2, "new")]);
    }
}
