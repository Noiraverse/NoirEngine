//! A character that walks in 3D: a [`Walker`] on a kinematic body moves by
//! the input actions, slides along walls, climbs steps and slopes, jumps,
//! rides moving platforms and shoves loose bodies.

use noir_core::input::Input;
use noir_core::space::{Camera3d, FirstPerson, Transform};
use noir_core::{Entity, World, math};
use rapier3d::control::{CharacterAutostep, CharacterLength, KinematicCharacterController};
use rapier3d::parry::query::{ShapeCastOptions, contact};
use rapier3d::prelude::*;

use crate::arcade::Seek;
use crate::groups::Passing;
use crate::space3d::{Physics3d, collider, filter, rotation};
use crate::{Body, BodyKind};

noir_core::scene_component! {
    /// Walks a 3D character. The entity also needs `Body kind=kinematic`, a
    /// `Collider3d` (a capsule suits people) and a `Transform`.
    ///
    /// `forward`, `back`, `left` and `right` name the input actions, and
    /// forward is away from the camera. The left stick works too. `go_x` and `go_z` add a direction in
    /// the world, for characters that code walks. `speed` is in meters a
    /// second; `jump` is the speed a jump leaves the ground at, and letting
    /// go early makes a shorter one. `step` is the tallest step it climbs,
    /// in meters, and `slope` the steepest ground, in degrees. It turns to
    /// face where it goes at `turn` degrees a second, 0 for never. `eyes`
    /// above 0 puts the `FirstPerson` camera that far above its center.
    ///
    /// The engine keeps `vy` (its speed up), `air` (frames since it stood on
    /// something) and `wish` (frames a jump press still counts for).
    pub struct Walker { speed: f32 = 4.0, jump: f32 = 6.0, gravity: f32 = 18.0,
                        step: f32 = 0.3, slope: f32 = 45.0, turn: f32 = 720.0, eyes: f32 = 0.0,
                        go_x: f32 = 0.0, go_z: f32 = 0.0,
                        forward: String = "up", back: String = "down",
                        left: String = "left", right: String = "right", leap: String = "jump",
                        vy: f32 = 0.0, air: u32 = 99, wish: u32 = 0 }
}

impl Walker {
    /// Whether it stood on something at the end of its last move.
    pub fn grounded(&self) -> bool {
        self.air == 0
    }
}

/// Frames a jump still works after walking off a ledge, or before landing.
const GRACE: u32 = 6;
/// Fastest fall, in meters a second.
const MAX_FALL: f32 = 40.0;
/// How far it keeps from what it touches.
const GAP: f32 = 0.01;

/// Built-in system: moves every [`Walker`]. It runs just before
/// [`crate::space3d::step`], which carries the move into the solver.
pub fn walk(world: &mut World) {
    let walkers = world.entities_with::<Walker>();
    let dt = noir_core::time::pace(world).dt;
    if walkers.is_empty() || dt == 0.0 || noir_core::time::over(world) {
        return;
    }
    // Before the first step there's no solver to ask what is in the way.
    let Some(mut p) = world.remove_resource::<Physics3d>() else {
        return;
    };
    let input = world.resource::<Input>().cloned().unwrap_or_default();
    let ahead = ahead(world);
    let passing = Passing::of(world);
    for e in walkers {
        walk_one(world, dt, &passing, &mut p, &input, ahead, e);
    }
    world.insert_resource(p);
}

/// The way the first 3D camera looks along the ground, as (x, z).
fn ahead(world: &World) -> (f32, f32) {
    let query = world.query::<Camera3d>();
    let Some((_, c)) = query.first() else {
        return (0.0, -1.0);
    };
    let (x, z) = (c.tx - c.x, c.tz - c.z);
    let long = math::hypot(x, z);
    if long > 1e-3 {
        (x / long, z / long)
    } else {
        (0.0, -1.0)
    }
}

/// How far the moving platform under a standing character takes it this
/// frame, and how many degrees it turns it.
fn carried(
    p: &Physics3d,
    dt: f32,
    others: QueryFilter,
    shape: &dyn Shape,
    pose: &Pose,
) -> (Vector, f32) {
    let still = (Vector::ZERO, 0.0);
    let reach = ShapeCastOptions::with_max_time_of_impact(0.05 + GAP);
    let under = p
        .world
        .cast_shape(pose, Vector::NEG_Y, shape, reach, others);
    let Some(ground) = under
        .and_then(|(h, _)| p.world.colliders[h].parent())
        .map(|b| &p.world.bodies[b])
        .filter(|b| b.is_kinematic())
    else {
        return still;
    };
    let mut by = ground.velocity_at_point(pose.translation) * dt;
    // Going down it follows by snapping: the platform is still in the way now.
    by.y = by.y.max(0.0);
    (by, (ground.angvel().y * dt).to_degrees())
}

/// Whether something solid is in the way of a character's middle. Bodies that it is in already are
/// the ones it leaves, and loose ones are pushed away.
fn passes_through(p: &Physics3d, others: QueryFilter, from: Vector, by: Vector) -> bool {
    let kept = others.predicate;
    let solid = is_solid(p);
    let both = |h: ColliderHandle, c: &Collider| kept.is_none_or(|k| k(h, c)) && solid(h, c);
    let long = by.length();
    let way = Ray::new(from, by.normalize_or_zero());
    let query = looking(p, others.predicate(&both));
    query
        .intersect_ray(way, long, true)
        .any(|(_, _, hit)| hit.time_of_impact > 0.0)
}

fn is_solid(p: &Physics3d) -> impl Fn(ColliderHandle, &Collider) -> bool {
    |_, c| {
        let body = c.parent().map(|b| &p.world.bodies[b]);
        body.is_none_or(|b| !b.is_dynamic())
    }
}

fn looking<'a>(p: &'a Physics3d, others: QueryFilter<'a>) -> QueryPipeline<'a> {
    p.world.broad_phase.as_query_pipeline(
        p.world.narrow_phase.query_dispatcher(),
        &p.world.bodies,
        &p.world.colliders,
        others,
    )
}

/// The way out for a character that overlaps something solid, such as a wall that it started in.
/// It goes to the nearest free place, and is `None` if there is none close by. Its middle never
/// passes through another body: with a lift on its head and the floor under its feet, the way down
/// would end below the floor.
fn way_out(p: &Physics3d, others: QueryFilter, shape: &dyn Shape, pose: &Pose) -> Option<Vector> {
    let kept = others.predicate;
    let solid = is_solid(p);
    let both = |h: ColliderHandle, c: &Collider| kept.is_none_or(|k| k(h, c)) && solid(h, c);
    let query = looking(p, others.predicate(&both));
    let mut to = *pose;
    // Out of one wall can be into the next.
    for _ in 0..8 {
        let deepest = query
            .intersect_shape(to, shape)
            .filter_map(|(h, c)| {
                let hit = contact(c.position(), c.shape(), &to, shape, 0.0).ok()??;
                Some((hit.dist, h.into_raw_parts(), hit.normal1))
            })
            .filter(|(dist, ..)| *dist < -GAP)
            .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let Some((dist, _, normal)) = deepest else {
            return Some(to.translation - pose.translation);
        };
        let by = normal * (GAP - dist);
        if passes_through(p, others, to.translation, by) {
            return None;
        }
        to.translation += by;
    }
    None
}

fn walk_one(
    world: &mut World,
    dt: f32,
    passing: &Passing,
    p: &mut Physics3d,
    input: &Input,
    ahead: (f32, f32),
    e: Entity,
) {
    let (Some(mut w), Some(&body), Some(&col), Some(&at)) = (
        world.get::<Walker>(e).cloned(),
        world.get::<Body>(e),
        world.get::<crate::space3d::Collider3d>(e),
        world.get::<Transform>(e),
    ) else {
        return;
    };
    if body.kind != BodyKind::Kinematic || p.tracked.get(e).is_none() {
        return;
    }
    // Whoever seeks something isn't the player.
    let led = world.get::<Seek>(e).is_some();
    let on = |a: &str| !led && !a.is_empty() && input.held(a);
    // As in `steer`: keys win, and with none held the left stick walks it.
    let axis = |neg: &str, pos: &str, stick: f32| match f32::from(on(pos)) - f32::from(on(neg)) {
        0.0 if !(neg.is_empty() && pos.is_empty()) => stick,
        keys => keys,
    };
    let [sx, sy] = if led { [0.0; 2] } else { input.left_stick };
    let (fwd, side) = (axis(&w.back, &w.forward, -sy), axis(&w.left, &w.right, sx));
    // Right of (x, z) is (-z, x).
    let mut dx = ahead.0 * fwd - ahead.1 * side + w.go_x;
    let mut dz = ahead.1 * fwd + ahead.0 * side + w.go_z;
    // A diagonal is no faster than a straight line.
    let long = math::hypot(dx, dz).max(1.0);
    (dx, dz) = (dx / long, dz / long);

    w.wish = if !led && !w.leap.is_empty() && input.pressed(&w.leap) {
        GRACE
    } else {
        w.wish.saturating_sub(1)
    };
    // Standing, it has no fall to press into the ground, which would make the
    // sweep below stall now and then. Snapping keeps its feet down instead.
    if w.air > 0 {
        w.vy = (w.vy - w.gravity * dt).max(-MAX_FALL);
    }
    let mut rising = w.vy > 0.0;
    if w.wish > 0 && w.air <= GRACE && !rising {
        (w.vy, w.wish, w.air, rising) = (w.jump, 0, GRACE + 1, true);
    } else if rising && !w.leap.is_empty() && !on(&w.leap) {
        w.vy = w.vy.min(w.jump * 0.4);
    }

    let me = collider(e, &body, &col);
    let step = w.step.max(0.0);
    let slope = w.slope.clamp(0.0, 89.0).to_radians();
    let control = KinematicCharacterController {
        offset: CharacterLength::Absolute(GAP),
        autostep: (step > 0.0 && !rising).then_some(CharacterAutostep {
            max_height: CharacterLength::Absolute(step),
            min_width: CharacterLength::Absolute(0.1),
            include_dynamic_bodies: true,
        }),
        max_slope_climb_angle: slope,
        min_slope_slide_angle: slope,
        // Keeps its feet down going down steps and slopes, but not when it jumps.
        snap_to_ground: (!rising && w.air == 0)
            .then_some(CharacterLength::Absolute(step.max(0.05))),
        ..KinematicCharacterController::default()
    };
    let mine = crate::key(e);
    let meets = |_: ColliderHandle, c: &Collider| !passing.apart(mine, c.user_data);
    let others = filter(p, Some(e)).predicate(&meets);
    let mut pose = Pose::from_parts(Vector::new(at.x, at.y, at.z), rotation(&at));
    let free = way_out(p, others, me.shape(), &pose);
    let out = free.unwrap_or(Vector::ZERO);
    pose.translation += out;
    let (carry, spin) = if w.air == 0 && !rising {
        carried(p, dt, others, me.shape(), &pose)
    } else {
        (Vector::ZERO, 0.0)
    };
    let want = Vector::new(dx * w.speed, w.vy, dz * w.speed) * dt + carry;
    let mut hits = Vec::new();
    // Handing it no bodies turns off Rapier's own carrying by moving platforms,
    // which only works while the character presses into one.
    let none = RigidBodySet::new();
    let query = p.world.broad_phase.as_query_pipeline(
        p.world.narrow_phase.query_dispatcher(),
        &none,
        &p.world.colliders,
        others,
    );
    let mut moved = control.move_shape(dt, &query, me.shape(), &pose, want, |h| hits.push(h));
    // Pressed between two bodies, Rapier puts it behind the next wall.
    if free.is_none() && passes_through(p, others, pose.translation, moved.translation) {
        moved.translation = Vector::ZERO;
    }
    let tracked = p.tracked.get(e).expect("checked at the top").body;
    let world3d = &mut p.world;
    let skip = QueryFilter::default()
        .exclude_sensors()
        .exclude_rigid_body(tracked)
        .predicate(&meets);
    let mut query = world3d.broad_phase.as_query_pipeline_mut(
        world3d.narrow_phase.query_dispatcher(),
        &mut world3d.bodies,
        &mut world3d.colliders,
        skip,
    );
    control.solve_character_collision_impulses(dt, &mut query, me.shape(), me.mass(), &hits);

    if moved.grounded && !rising {
        (w.vy, w.air) = (0.0, 0);
    } else {
        w.air = w.air.saturating_add(1).min(99);
        // A bumped head stops the jump.
        if rising && moved.translation.y < want.y * 0.5 {
            w.vy = 0.0;
        }
    }
    let mut yaw = at.yaw + spin;
    if w.turn > 0.0 && (dx, dz) != (0.0, 0.0) {
        // glTF models look along +Z.
        let off = (math::atan2(dx, dz).to_degrees() - yaw + 180.0).rem_euclid(360.0) - 180.0;
        let most = w.turn * dt;
        yaw += off.clamp(-most, most);
        yaw = (yaw + 180.0).rem_euclid(360.0) - 180.0;
    }
    let to = Transform {
        x: at.x + out.x + moved.translation.x,
        y: at.y + out.y + moved.translation.y,
        z: at.z + out.z + moved.translation.z,
        yaw,
        ..at
    };
    world.insert(e, to);
    if w.eyes > 0.0
        && let Some(&cam) = world.entities_with::<FirstPerson>().first()
        && let Some(c) = world.get_mut::<Camera3d>(cam)
    {
        (c.x, c.y, c.z) = (to.x, to.y + w.eyes, to.z);
    }
    world.insert(e, w);
}
