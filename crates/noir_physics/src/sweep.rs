//! Fast kinematic bodies push what lies in their way, even when one frame takes them past it.

/// How much of its thickness a body may cross in one frame before the way there counts too. Slower
/// ones meet everything anyway.
const FAST: f32 = 0.25;

macro_rules! sweeps {
    ($name:ident, $rapier:ident, $thinnest:expr) => {
        pub(crate) mod $name {
            use $rapier::prelude::*;

            /// Makes the bodies `all` look as far ahead as they move in this step of `dt` seconds.
            pub(crate) fn look_ahead(
                w: &mut PhysicsWorld,
                all: impl Iterator<Item = RigidBodyHandle>,
                dt: f32,
            ) {
                for h in all {
                    let rb = &w.bodies[h];
                    if !rb.is_kinematic() {
                        continue;
                    }
                    let way = if rb.body_type() == RigidBodyType::KinematicVelocityBased {
                        rb.linvel() * dt
                    } else {
                        rb.next_position().translation - rb.translation()
                    }
                    .length();
                    let thickness = |c: &ColliderHandle| {
                        let size = w.colliders[*c].shape().compute_local_aabb().extents();
                        $thinnest(size)
                    };
                    let thin = rb
                        .colliders()
                        .iter()
                        .map(thickness)
                        .fold(f32::MAX, f32::min);
                    let ahead = if way > thin * super::FAST { way } else { 0.0 };
                    if rb.soft_ccd_prediction() != ahead {
                        w.bodies[h].set_soft_ccd_prediction(ahead);
                    }
                }
            }
        }
    };
}

sweeps!(flat, rapier2d, |v: Vector| v.x.min(v.y));
sweeps!(deep, rapier3d, |v: Vector| v.x.min(v.y).min(v.z));
