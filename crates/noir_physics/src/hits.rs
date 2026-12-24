//! How fast things came together when they began to touch, for `Touches.hit`.
//!
//! The solver stops things in the same step in which they touch, so their speeds afterwards say
//! nothing. These are the speeds from before the step.

use std::collections::BTreeMap;

use noir_core::{Entity, World};

use crate::Contact;
use crate::touches::Touches;

/// For both ends of each touch that began in the last step, the hardest hit it took.
#[derive(Debug, Default, Clone)]
pub(crate) struct Hits(BTreeMap<Entity, f32>);

impl Hits {
    pub(crate) fn of(&self, e: Entity) -> f32 {
        self.0.get(&e).copied().unwrap_or(0.0)
    }

    pub(crate) fn add(&mut self, e: Entity, speed: f32) {
        let most = self.0.entry(e).or_default();
        *most = most.max(speed);
    }
}

/// How fast something has to come to the next part of a map that it touches already, in lengths of
/// a usual thing in a second. One that only walks there doesn't hit it.
pub(crate) const LITTLE: f32 = 0.2;

/// Whether some thing wants to know.
pub(crate) fn wanted(world: &World) -> bool {
    world.knows::<Touches>() && !world.entities_with::<Touches>().is_empty()
}

macro_rules! hits {
    ($name:ident, $rapier:ident, $physics:ty) => {
        pub(crate) mod $name {
            use $rapier::prelude::*;

            use super::{Contact, Hits};

            /// How each moving body moves, and the middle it turns around. Those that aren't here lie
            /// still.
            pub(crate) struct Speeds(Vec<Option<(RigidBodyVelocity<Real>, Vector)>>);

            fn slot(h: RigidBodyHandle) -> usize {
                h.into_raw_parts().0 as usize
            }

            pub(crate) fn start(w: &PhysicsWorld) -> Speeds {
                let mut all = Vec::new();
                for (h, b) in w.bodies.iter() {
                    if b.is_dynamic() && !b.is_sleeping() {
                        if all.len() <= slot(h) {
                            all.resize(slot(h) + 1, None);
                        }
                        all[slot(h)] = Some((*b.vels(), b.center_of_mass()));
                    }
                }
                Speeds(all)
            }

            /// Adds the touches in `new` to `hits`, except those not faster than `least`.
            pub(crate) fn end(
                p: &$physics,
                before: &Speeds,
                new: &[Contact],
                least: f32,
                hits: &mut Hits,
            ) {
                let w = &p.world;
                // The solver leaves what is moved by hand as fast as it is, and only knows in the
                // step how fast that is.
                let speed =
                    |h: RigidBodyHandle, at: Vector| match before.0.get(slot(h)).copied().flatten()
                    {
                        Some((v, middle)) => v.velocity_at_point(at, middle),
                        None if w.bodies[h].is_dynamic() => Vector::ZERO,
                        None => w.bodies[h].velocity_at_point(at),
                    };
                for c in new.iter().filter(|c| c.started) {
                    let (Some(a), Some(b)) = (p.tracked.get(c.a), p.tracked.get(c.b)) else {
                        continue;
                    };
                    let (mut a, mut b) = (a.body, b.body);
                    let parts = |h: RigidBodyHandle| w.bodies[h].colliders().len();
                    if parts(a) > parts(b) {
                        // A map has very many, and what lands on it has one.
                        (a, b) = (b, a);
                    }
                    let mut hardest = 0.0_f32;
                    if c.sensor {
                        // It has no side, so this is how fast they go past each other.
                        let middle = |h: RigidBodyHandle| w.bodies[h].center_of_mass();
                        hardest = (speed(a, middle(a)) - speed(b, middle(b))).length();
                    }
                    for one in w.bodies[a].colliders().iter().copied() {
                        for pair in w.contact_pairs_with(one) {
                            let first = pair.collider1 == one;
                            let other = if first {
                                pair.collider2
                            } else {
                                pair.collider1
                            };
                            let parent = |h| w.colliders.get(h).and_then(|c| c.parent());
                            if parent(other) != Some(b) {
                                continue;
                            }
                            let way = if first { 1.0 } else { -1.0 };
                            let Some(at) = w.colliders.get(pair.collider1) else {
                                continue;
                            };
                            for m in pair.manifolds() {
                                if m.data.solver_contacts.is_empty() {
                                    continue;
                                }
                                let at = *at.position();
                                let at = m.subshape_pos1().map_or(at, |p| at * *p);
                                for point in &m.points {
                                    let place = at * point.local_p1;
                                    let along = speed(a, place) - speed(b, place);
                                    hardest = hardest.max(along.dot(m.data.normal) * way);
                                }
                            }
                        }
                    }
                    if hardest > least {
                        hits.add(c.a, hardest);
                        hits.add(c.b, hardest);
                    }
                }
            }
        }
    };
}

hits!(flat, rapier2d, crate::Physics);
hits!(deep, rapier3d, crate::space3d::Physics3d);

/// Puts `hits` where [`crate::touches::touches`] finds them. The 2D step begins a new list.
pub(crate) fn keep(world: &mut World, hits: Hits, begins: bool) {
    if begins {
        world.insert_resource(hits);
        return;
    }
    let mut all = world.remove_resource::<Hits>().unwrap_or_default();
    for (e, speed) in hits.0 {
        all.add(e, speed);
    }
    world.insert_resource(all);
}
