//! What passes through what: [`Group`]s of things that ignore each other, and platforms to jump
//! up through.

use std::collections::{BTreeMap, BTreeSet};

use noir_core::components::Name;
use noir_core::tilemap::Tilemap;
use noir_core::{Entity, World};
use rapier2d::prelude::*;

use crate::space3d::Collider3d;
use crate::{Body, Collider, Tracked, keyed};

noir_core::scene_component! {
    /// Puts its thing in the group `name`, and lets it pass through every thing whose group is
    /// one of `ignores`, a list with spaces. It's enough if one of the two ignores the other.
    pub struct Group { name: String = "", ignores: String = "" }
}

noir_core::scene_component! {
    /// Makes a platform, or the solid tiles of a tilemap, hold only what comes from above.
    /// Everything else passes through.
    #[derive(Copy)]
    pub struct OneWay {}
}

/// Every [`Group`] and [`OneWay`] at one step, ready to look up.
#[derive(Default, PartialEq)]
pub(crate) struct Passing {
    groups: BTreeMap<Entity, (String, Vec<String>)>,
    pub(crate) one_way: BTreeSet<Entity>,
}

/// The names in a list with spaces or commas.
fn words(list: &str) -> impl Iterator<Item = &str> {
    list.split([' ', ',']).filter(|w| !w.is_empty())
}

impl Passing {
    pub(crate) fn of(world: &World) -> Passing {
        if !world.knows::<Group>() && !world.knows::<OneWay>() {
            return Passing::default();
        }
        let groups = world.query::<Group>().into_iter().map(|(e, g)| {
            let ignores = words(&g.ignores).map(String::from).collect();
            (e, (g.name.trim().to_string(), ignores))
        });
        Passing {
            groups: groups.collect(),
            one_way: world.entities_with::<OneWay>().into_iter().collect(),
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.groups.is_empty() && self.one_way.is_empty()
    }

    /// Whether contacts of this thing have to be asked about at all.
    pub(crate) fn asks(&self, e: Entity) -> bool {
        self.groups.get(&e).is_some_and(|(_, i)| !i.is_empty())
    }

    /// Whether one of the two ignores the other.
    pub(crate) fn apart(&self, a: u128, b: u128) -> bool {
        let of = |data| self.groups.get(&keyed(data)?);
        let (Some(a), Some(b)) = (of(a), of(b)) else {
            return false;
        };
        a.1.contains(&b.0) || b.1.contains(&a.0)
    }

    /// The things that differ from how they were before.
    pub(crate) fn changed(&self, before: &Passing) -> BTreeSet<Entity> {
        let all = self.groups.keys().chain(before.groups.keys());
        let groups = all.filter(|e| self.groups.get(e) != before.groups.get(e));
        let ways = self.one_way.symmetric_difference(&before.one_way);
        groups.chain(ways).copied().collect()
    }
}

/// What a thing's contacts did with a one-way platform until now, kept with each contact.
const HOLDS: u32 = 1;
const PASSES: u32 = 2;

/// Drops a contact with a one-way platform unless the other thing came from above. Returns
/// whether nothing is left to look at.
pub(crate) fn one_way(c: &mut ContactModificationContext, passing: &Passing, dt: f32) -> bool {
    let is_one = |h: ColliderHandle| {
        keyed(c.colliders[h].user_data).is_some_and(|e| passing.one_way.contains(&e))
    };
    // From the first to the second is down when the second is the platform.
    let (first, second) = (is_one(c.collider1), is_one(c.collider2));
    if !first && !second {
        return false;
    }
    let speed = |b: Option<RigidBodyHandle>| b.map_or(0.0, |b| c.bodies[b].linvel().y);
    let toward = speed(c.rigid_body1) - speed(c.rigid_body2);
    let (toward, sign) = if second {
        (toward, 1.0)
    } else {
        (-toward, -1.0)
    };
    let turns = |b: Option<RigidBodyHandle>| {
        b.is_none_or(|b| !c.bodies[b].is_dynamic() || !c.bodies[b].is_rotation_locked())
    };
    // Only a character that can't turn needs a look at its corners, too.
    let done = turns(c.rigid_body1) && turns(c.rigid_body2);
    let Some(m) = c.rigid_mut() else { return true };
    let above = m.normal.y * sign > 0.7;
    if *m.user_data == 0 && !m.solver_contacts.is_empty() {
        // Something that lands is at most as deep in the platform as it fell in this step.
        let most = 0.5 + toward.max(0.0) * dt;
        let deep = m.solver_contacts.iter().any(|p| -p.dist > most);
        *m.user_data = match above && toward > -1.0 && !deep {
            true => HOLDS,
            false => PASSES,
        };
    }
    if *m.user_data == PASSES {
        // It's out again once nothing overlaps, and then it can land.
        if above && m.solver_contacts.iter().all(|p| p.dist > 0.0) {
            *m.user_data = 0;
        }
        m.solver_contacts.clear();
        return true;
    }
    if m.solver_contacts.is_empty() || !above {
        *m.user_data = 0;
        m.solver_contacts.clear();
        return true;
    }
    done
}

/// The hooks a thing's colliders need because of its [`Group`] and [`OneWay`].
pub(crate) fn hooks(passing: &Passing, e: Entity) -> ActiveHooks {
    let mut hooks = ActiveHooks::empty();
    if passing.asks(e) {
        hooks |= ActiveHooks::FILTER_CONTACT_PAIRS | ActiveHooks::FILTER_INTERSECTION_PAIR;
    }
    if passing.one_way.contains(&e) {
        hooks |= ActiveHooks::MODIFY_SOLVER_CONTACTS;
    }
    hooks
}

/// Gives colliders the hooks they need now, and wakes what a change could move. `before` is
/// `None` right after a load, when everything is as it was saved.
pub(crate) fn sync(
    w: &mut PhysicsWorld,
    tracked: &crate::BySlot<Tracked>,
    passing: &Passing,
    before: Option<&Passing>,
    base: impl Fn(&Tracked) -> ActiveHooks,
) {
    let changed = before.map_or(BTreeSet::new(), |b| passing.changed(b));
    for (e, t) in tracked.iter() {
        let wanted = base(t) | hooks(passing, e);
        for c in w.bodies[t.body].colliders().to_vec() {
            if w.colliders[c].active_hooks() != wanted {
                w.colliders[c].set_active_hooks(wanted);
            }
        }
        if changed.contains(&e) {
            match w.bodies[t.body].is_dynamic() {
                true => w.wake_up(t.body, true),
                // Whatever rests on it may have to fall.
                false => w.wake_up_all(true),
            }
        }
    }
}

/// Finds a [`Group`] or [`OneWay`] in a scene that can't work.
pub fn check(world: &World) -> Result<(), String> {
    let flat = |e| world.get::<Collider>(e).is_some() || world.get::<Tilemap>(e).is_some();
    let deep = |e| world.get::<Collider3d>(e).is_some();
    let body = |e| world.get::<Body>(e).is_some();
    let groups = world.query::<Group>().into_iter().filter_map(|(e, g)| {
        let m = match () {
            _ if !body(e) || !flat(e) && !deep(e) => {
                "`Group` needs a `Body` and a `Collider` too, because it's about what bumps into what."
            }
            _ if words(&g.name).count() > 1 => {
                "a thing is in one `Group`, so its `name` is a single word."
            }
            _ => return None,
        };
        Some((e, m))
    });
    let ways = world.entities_with::<OneWay>().into_iter().filter_map(|e| {
        let m = match () {
            _ if deep(e) => "`OneWay` works in 2D only.",
            _ if !body(e) || !flat(e) => {
                "`OneWay` needs a `Body` and a `Collider` too, or a `Tilemap` in place of the `Collider`."
            }
            _ => return None,
        };
        Some((e, m))
    });
    match groups.chain(ways).next() {
        None => Ok(()),
        Some((e, m)) => {
            let name = world.get::<Name>(e);
            let name = name.map_or(String::new(), |n| format!("[{}]: ", n.0));
            Err(format!("{name}{m}"))
        }
    }
}
