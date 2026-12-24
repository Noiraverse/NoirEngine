//! Characters ride along on what they stand on, whatever their friction is.
//!
//! `friction=0` keeps a hero from hanging on a wall, and then nothing would hold it on a platform
//! that moves sideways. So a dynamic body with `fixed_rotation` that stands on a kinematic one gets
//! the platform's speed on top of its own for the step. Its `Velocity` then says how fast it moves on
//! the platform, so rules that set it to 0 leave the hero where it stands. When it leaves the
//! platform, it takes the platform's speed along.

use noir_core::storage::BySlot;

use crate::{Body, BodyKind};

/// What is left of the speed `own` along a platform's way, after the solver changed the sum of it
/// and the platform's speed `carry` by `change`. Friction and walls first take a character's own
/// speed, then the platform's, and only a push beyond that moves it on the platform.
fn left(own: f32, carry: f32, change: f32) -> f32 {
    let (mut own, mut change) = (own, change);
    if own * change < 0.0 {
        let taken = change.clamp(-own.abs(), own.abs());
        own += taken;
        change -= taken;
    }
    if change < 0.0 {
        change += carry.min(-change);
    }
    own + change
}

/// What a speed is on a platform that moves at `carry`: the part that both have counts once.
fn landed(speed: f32, carry: f32) -> f32 {
    speed - speed.clamp(0.0, carry)
}

/// How straight down the ground has to be: 45 degrees.
pub(crate) const STANDING: f32 = -0.7;

/// How many bodies may lie between a character and the platform.
const PILE: u32 = 4;

/// The characters that could ride: none without a kinematic body to ride on.
pub(crate) fn riders<T, H>(
    bodies: &noir_core::View<Body>,
    tracked: &BySlot<T>,
    handle: impl Fn(&T) -> H,
) -> Vec<H> {
    if !bodies.iter().any(|(_, b)| b.kind == BodyKind::Kinematic) {
        return Vec::new();
    }
    bodies
        .iter()
        .filter(|(_, b)| b.kind == BodyKind::Dynamic && b.fixed_rotation)
        .filter_map(|(e, _)| tracked.get(e).map(&handle))
        .collect()
}

macro_rules! rides {
    ($name:ident, $rapier:ident) => {
        pub(crate) mod $name {
            use $rapier::prelude::*;

            use super::{PILE, STANDING, landed, left};

            /// A character, its own speed, and the speed of what it stands on, if it stands.
            pub(crate) type Ride = (RigidBodyHandle, Vector, Option<Vector>);

            pub(crate) fn up(w: &PhysicsWorld) -> Option<Vector> {
                (-w.gravity).try_normalize()
            }

            /// Dynamic bodies that can't turn are characters.
            pub(crate) fn rides(rb: &RigidBody) -> bool {
                let locked = LockedAxes::ROTATION_LOCKED_Z;
                rb.is_dynamic() && rb.locked_axes().contains(locked)
            }

            /// The sideways speed of what `h` stands on. The slowest counts, so one that stands on
            /// the floor too stays there.
            fn ground(
                w: &PhysicsWorld,
                h: RigidBodyHandle,
                up: Vector,
                next: Option<f32>,
                pile: u32,
            ) -> Option<Vector> {
                let me = &w.bodies[h];
                let mut slowest: Option<Vector> = None;
                for c in me.colliders().iter().copied() {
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
                        let under = if first {
                            pair.collider2
                        } else {
                            pair.collider1
                        };
                        let Some(under) = w.colliders.get(under) else {
                            continue;
                        };
                        let Some((other, body)) =
                            under.parent().and_then(|b| Some((b, w.bodies.get(b)?)))
                        else {
                            continue;
                        };
                        // Ice carries nobody.
                        let holds = under.friction() > 0.0 || rides(body);
                        let v = if !holds {
                            Vector::ZERO
                        } else if body.is_kinematic() {
                            speed(body, me.translation(), next)
                        } else if body.is_dynamic() && pile > 0 {
                            ground(w, other, up, next, pile - 1).unwrap_or(Vector::ZERO)
                        } else {
                            Vector::ZERO
                        };
                        let v = v - up * v.dot(up);
                        let key = |v: &Vector| (v.length_squared(), v.x, v.y);
                        if slowest.is_none_or(|s| key(&v) < key(&s)) {
                            slowest = Some(v);
                        }
                    }
                }
                slowest
            }

            /// Whether a wall is in the way of something that would move at `v`, or something else that
            /// a wall stops. Carrying it on would press them into each other.
            fn blocked(
                w: &PhysicsWorld,
                h: RigidBodyHandle,
                v: Vector,
                next: Option<f32>,
                pile: u32,
            ) -> bool {
                let Some(way) = v.try_normalize() else {
                    return false;
                };
                let me = &w.bodies[h];
                me.colliders().iter().copied().any(|c| {
                    w.contact_pairs_with(c).any(|pair| {
                        let first = pair.collider1 == c;
                        let side = if first { 1.0 } else { -1.0 };
                        let ahead = pair.manifolds().iter().any(|m| {
                            !m.data.solver_contacts.is_empty()
                                && (m.data.normal * side).dot(way) > -STANDING
                        });
                        let other = if first {
                            pair.collider2
                        } else {
                            pair.collider1
                        };
                        let body = w.colliders.get(other).and_then(|c| c.parent());
                        ahead
                            && match body.and_then(|b| Some((b, w.bodies.get(b)?))) {
                                Some((b, body)) if body.is_dynamic() => {
                                    pile > 0 && blocked(w, b, v, next, pile - 1)
                                }
                                Some((_, body)) if body.is_kinematic() => {
                                    speed(body, me.translation(), next).dot(way) < v.length() * 0.99
                                }
                                _ => true,
                            }
                    })
                })
            }

            /// How fast a platform moves at the point `at`: in the step that comes, if `next` says how
            /// long that takes, or in the last one.
            fn speed(platform: &RigidBody, at: Vector, next: Option<f32>) -> Vector {
                let kind = platform.body_type();
                let Some(dt) = next.filter(|_| kind == RigidBodyType::KinematicPositionBased)
                else {
                    return platform.velocity_at_point(at);
                };
                let (now, next) = (platform.position(), platform.next_position());
                (*next * now.inverse() * at - at) / dt
            }

            /// Lets each of `riders` move with what it stands on in the next step.
            pub(crate) fn start(
                w: &mut PhysicsWorld,
                riders: Vec<RigidBodyHandle>,
                dt: f32,
            ) -> Vec<Ride> {
                let Some(up) = up(w) else {
                    return Vec::new();
                };
                let ride = |h: RigidBodyHandle| {
                    let ground = ground(w, h, up, Some(dt), PILE).map(|v| {
                        if blocked(w, h, v, Some(dt), PILE) {
                            Vector::ZERO
                        } else {
                            v
                        }
                    });
                    (h, w.bodies[h].linvel(), ground)
                };
                let rides: Vec<Ride> = riders.into_iter().map(ride).collect();
                for (h, own, carry) in &rides {
                    if let Some(c) = carry.filter(|c| *c != Vector::ZERO) {
                        w.bodies[*h].set_linvel(*own + c, true);
                    }
                }
                rides
            }

            /// Takes the platform's speed off again after the step, from those that still stand.
            pub(crate) fn end(w: &mut PhysicsWorld, rides: Vec<Ride>) {
                let Some(up) = up(w) else {
                    return;
                };
                for (h, own, carry) in rides {
                    // In the air it keeps what it had.
                    let Some(ground) = ground(w, h, up, None, PILE) else {
                        continue;
                    };
                    let by = carry.unwrap_or(ground);
                    let Some(way) = by.try_normalize() else {
                        continue;
                    };
                    let (fast, v) = (by.length(), w.bodies[h].linvel());
                    let (was, now) = (own.dot(way), v.dot(way));
                    let new = match carry {
                        Some(_) => left(was, fast, now - was - fast),
                        None => landed(now, fast),
                    };
                    w.bodies[h].set_linvel(v + way * (new - now), true);
                }
            }
        }
    };
}

rides!(flat, rapier2d);
rides!(deep, rapier3d);
