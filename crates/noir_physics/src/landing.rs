//! Characters that land on something lighter stay on it.
//!
//! The solver stops a fall in a few rounds. A thing that is caught between a heavier one and the floor
//! needs more of them, and until then it is pressed up again and throws what fell on it back into the
//! air, although nothing there bounces. So after the step, a character that came down on a dynamic
//! body rises no faster than what it stands on.

use crate::ride::STANDING;

/// How fast something has to be thrown up to count, in lengths of a usual thing in a second. Things
/// that lie still tremble a little, and touching those would keep them awake.
const THROWN: f32 = 0.2;

macro_rules! landings {
    ($name:ident, $rapier:ident) => {
        pub(crate) mod $name {
            use $rapier::prelude::*;

            use super::{STANDING, THROWN};
            use crate::ride::$name::{rides, up};

            /// A character and how fast it rises before the step.
            pub(crate) type Fall = (RigidBodyHandle, f32);

            pub(crate) fn start(
                w: &PhysicsWorld,
                all: impl Iterator<Item = RigidBodyHandle>,
            ) -> Vec<Fall> {
                let Some(up) = up(w) else {
                    return Vec::new();
                };
                let character = |h: &RigidBodyHandle| rides(&w.bodies[*h]);
                all.filter(character)
                    .map(|h| (h, w.bodies[h].linvel().dot(up)))
                    .collect()
            }

            /// The highest speed upward of all that `h` stands on, when one of them is dynamic and
            /// nothing there bounces.
            fn ground(w: &PhysicsWorld, h: RigidBodyHandle, up: Vector) -> Option<f32> {
                let (mut fastest, mut dynamic) = (0.0_f32, false);
                for c in w.bodies[h].colliders().iter().copied() {
                    for pair in w.contact_pairs_with(c) {
                        let first = pair.collider1 == c;
                        let way = if first { 1.0 } else { -1.0 };
                        let stands = pair.manifolds().iter().any(|m| {
                            !m.data.solver_contacts.is_empty()
                                && (m.data.normal * way).dot(up) < STANDING
                        });
                        if !stands {
                            continue;
                        }
                        let (me, under) = if first {
                            (pair.collider1, pair.collider2)
                        } else {
                            (pair.collider2, pair.collider1)
                        };
                        let (me, under) = (w.colliders.get(me)?, w.colliders.get(under)?);
                        if me.restitution() > 0.0 || under.restitution() > 0.0 {
                            return None;
                        }
                        let Some(body) = under.parent().and_then(|b| w.bodies.get(b)) else {
                            continue;
                        };
                        dynamic |= body.is_dynamic();
                        fastest = fastest.max(body.linvel().dot(up));
                    }
                }
                dynamic.then_some(fastest)
            }

            /// Takes from each of `falls` what the step threw it up by.
            pub(crate) fn end(w: &mut PhysicsWorld, falls: Vec<Fall>) {
                let Some(up) = up(w) else {
                    return;
                };
                let thrown = THROWN * w.integration_parameters.length_unit;
                for (h, was) in falls {
                    let v = w.bodies[h].linvel();
                    let rises = v.dot(up);
                    // One that jumps off goes on as fast as it did.
                    if rises <= was.max(0.0) + thrown {
                        continue;
                    }
                    if let Some(ground) = ground(w, h, up) {
                        let most = ground.max(was);
                        if rises > most + thrown {
                            w.bodies[h].set_linvel(v + up * (most - rises), false);
                        }
                    }
                }
            }
        }
    };
}

landings!(flat, rapier2d);
landings!(deep, rapier3d);
