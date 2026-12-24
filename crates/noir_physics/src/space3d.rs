//! Deterministic 3D physics on Rapier 3D, for entities with a [`Body`], a
//! [`Collider3d`] and a [`Transform`]. Y is up and units are meters.
//!
//! Each frame, [`step`] creates and removes Rapier bodies to match the
//! entities, pushes a `Transform` that game code moved into Rapier, steps
//! by 1/60 s, and writes position and rotation back to `Transform` for
//! bodies that move. `scale` is not read: size comes from the collider.
//!
//! [`Velocity3d`] and [`push`] set bodies moving, [`raycast`] and
//! [`ballcast`] ask what is where, and the frame's touches join the 2D ones
//! in [`Contacts`].

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::Mutex;

use noir_core::fields::FieldData;
use noir_core::scene::{Fields, SceneComponent};
use noir_core::space::Transform;
use noir_core::storage::BySlot;
use noir_core::{Component, Entity, FIXED_DT, World};
use rapier3d::glamx::EulerRot;
use rapier3d::parry::query::ShapeCastOptions;
use rapier3d::prelude::*;

use crate::groups::Passing;
use crate::{Body, BodyKind, Contact, Contacts, key, keyed, not_negative, positive};

/// Earth gravity, in meters per second squared, pointing down.
pub const GRAVITY: [f32; 3] = [0.0, -9.81, 0.0];

#[derive(Debug, Clone, Copy, PartialEq)]
/// The outline of a [`Collider3d`], centered on the entity.
pub enum Shape3d {
    /// Width (x), height (y) and depth (z).
    Box {
        /// Width.
        w: f32,
        /// Height.
        h: f32,
        /// Depth.
        d: f32,
    },
    /// A sphere.
    Ball {
        /// Radius.
        r: f32,
    },
    /// An upright cylinder with round ends, the usual shape for a person.
    Capsule {
        /// Radius.
        r: f32,
        /// Whole height, ends included; at least twice `r`.
        h: f32,
    },
}

/// A 3D body's solid shape, centered on its `Transform`.
#[derive(Clone, Copy, PartialEq)]
pub struct Collider3d {
    /// The outline.
    pub shape: Shape3d,
    /// Bounciness, 0 (none) to 1 (full).
    pub restitution: f32,
    /// Grip against sliding: 0 is ice, 1 and above sticky.
    pub friction: f32,
    /// Mass per unit volume.
    pub density: f32,
    /// Reports contacts in [`Contacts`] but doesn't push anything: triggers,
    /// goals, pickups.
    pub sensor: bool,
}
impl Component for Collider3d {
    const NAME: &'static str = "Collider3d";
}
// Leaves `sensor` out of dumps while it's false, so state hashes from before it existed still match.
impl fmt::Debug for Collider3d {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut d = f.debug_struct("Collider3d");
        d.field("shape", &self.shape)
            .field("restitution", &self.restitution)
            .field("friction", &self.friction)
            .field("density", &self.density);
        if self.sensor {
            d.field("sensor", &self.sensor);
        }
        d.finish()
    }
}

noir_core::scene_component! {
    /// How fast a 3D body moves, in meters per second. On a dynamic body,
    /// setting it sets the body moving and [`step`] writes the new speed back
    /// every frame. A kinematic body moves by it. Optional: a body without
    /// one falls and bounces just the same.
    #[derive(Copy)]
    pub struct Velocity3d { x: f32 = 0.0, y: f32 = 0.0, z: f32 = 0.0 }
}

pub(crate) struct Tracked {
    pub(crate) body: RigidBodyHandle,
    /// What `step` last wrote, so a move by game code is noticed.
    at: Transform,
    /// The velocity `step` last wrote, for an entity with a [`Velocity3d`].
    vel: Option<Velocity3d>,
    /// The components Rapier's body was last matched to; `None` after a load.
    spec: Option<(Body, Collider3d)>,
}

fn kind(k: BodyKind) -> RigidBodyType {
    match k {
        BodyKind::Dynamic => RigidBodyType::Dynamic,
        BodyKind::Fixed => RigidBodyType::Fixed,
        BodyKind::Kinematic => RigidBodyType::KinematicPositionBased,
    }
}

pub(crate) fn collider(e: Entity, body: &Body, col: &Collider3d) -> Collider {
    // Rapier skips pairs without a dynamic body unless asked, but a sensor should notice a kinematic player.
    let types = if col.sensor {
        ActiveCollisionTypes::default()
            | ActiveCollisionTypes::KINEMATIC_FIXED
            | ActiveCollisionTypes::KINEMATIC_KINEMATIC
    } else {
        ActiveCollisionTypes::default()
    };
    match col.shape {
        Shape3d::Box { w, h, d } => ColliderBuilder::cuboid(w / 2.0, h / 2.0, d / 2.0),
        Shape3d::Ball { r } => ColliderBuilder::ball(r),
        Shape3d::Capsule { r, h } => ColliderBuilder::capsule_y((h / 2.0 - r).max(0.0), r),
    }
    // As in 2D: the higher bounce and the lower friction of the two count.
    .restitution(col.restitution)
    .restitution_combine_rule(CoefficientCombineRule::Max)
    .friction(col.friction)
    .friction_combine_rule(CoefficientCombineRule::Min)
    .density(col.density)
    .active_hooks(if body.kind == BodyKind::Dynamic && body.fixed_rotation {
        ActiveHooks::MODIFY_SOLVER_CONTACTS
    } else {
        ActiveHooks::empty()
    })
    .sensor(col.sensor)
    .active_collision_types(types)
    .active_events(ActiveEvents::COLLISION_EVENTS)
    .user_data(key(e))
    .build()
}

/// The hooks of a thing with a [`Group`](crate::groups::Group) that ignores others.
const ASK: ActiveHooks =
    ActiveHooks::FILTER_CONTACT_PAIRS.union(ActiveHooks::FILTER_INTERSECTION_PAIR);

/// Matches a live Rapier body to edited components, touching only what differs.
fn refit(
    w: &mut PhysicsWorld,
    h: RigidBodyHandle,
    e: Entity,
    body: &Body,
    col: &Collider3d,
    passing: &Passing,
) {
    let rb = &w.bodies[h];
    let (kind, locked) = (kind(body.kind), body.fixed_rotation);
    if rb.body_type() != kind || rb.is_rotation_locked() != [locked; 3] {
        let rb = &mut w.bodies[h];
        rb.set_body_type(kind, true);
        rb.lock_rotations(locked, true);
    }
    let c = w.bodies[h].colliders()[0];
    let (old, new) = (&w.colliders[c], collider(e, body, col));
    let mut hooks = new.active_hooks();
    hooks.set(ASK, passing.asks(e));
    let size = |c: &Collider| {
        let s = c.shape();
        (
            s.as_cuboid().map(|b| b.half_extents),
            s.as_ball().map(|b| b.radius),
            s.as_capsule().map(|c| (c.segment.b, c.radius)),
        )
    };
    let (shape, density) = (size(old) != size(&new), old.density() != new.density());
    if !shape
        && !density
        && old.restitution() == new.restitution()
        && old.friction() == new.friction()
        && old.is_sensor() == new.is_sensor()
        && old.active_hooks() == hooks
    {
        return;
    }
    let old = &mut w.colliders[c];
    if shape {
        old.set_shape(new.shared_shape().clone());
    }
    if density {
        old.set_density(new.density());
    }
    old.set_restitution(new.restitution());
    old.set_friction(new.friction());
    old.set_sensor(new.is_sensor());
    old.set_active_hooks(hooks);
    old.set_active_collision_types(new.active_collision_types());
    w.wake_up(h, true);
}

pub(crate) struct Physics3d {
    pub(crate) world: PhysicsWorld,
    pub(crate) tracked: BySlot<Tracked>,
    /// The Rapier joint made for each entity's [`Joint3d`](crate::joints3d::Joint3d).
    pub(crate) joints: BTreeMap<Entity, ImpulseJointHandle>,
    /// What passed through what in the last step; `None` right after a load.
    pub(crate) passing: Option<Passing>,
}

pub(crate) fn rotation(t: &Transform) -> Rotation {
    Rotation::from_euler(
        EulerRot::YXZ,
        t.yaw.to_radians(),
        t.pitch.to_radians(),
        t.roll.to_radians(),
    )
}

/// How little two boxes may overlap sideways before their contact counts as a
/// graze, in world units.
const GRAZE: f32 = 0.03;

/// Drops a contact that only catches a corner. A box resting on flush tiles sinks
/// a hair into them, so the next tile's side looks like a wall to run into.
struct NoGrazes<'a>(&'a Passing);

impl PhysicsHooks for NoGrazes<'_> {
    fn filter_contact_pair(&self, c: &PairFilterContext) -> Option<SolverFlags> {
        self.filter_intersection_pair(c).then(SolverFlags::default)
    }
    fn filter_intersection_pair(&self, c: &PairFilterContext) -> bool {
        let data = |h: ColliderHandle| c.colliders[h].user_data;
        !self.0.apart(data(c.collider1), data(c.collider2))
    }
    fn modify_solver_contacts(&self, c: &mut ContactModificationContext) {
        let (a, b) = (&c.colliders[c.collider1], &c.colliders[c.collider2]);
        let (Some(ha), Some(hb)) = (half_extents(a), half_extents(b)) else {
            return;
        };
        let apart = b.translation() - a.translation();
        let (ra, rb) = (a.rotation(), b.rotation());
        let Some(m) = c.rigid_mut() else {
            return;
        };
        let n = *m.normal;
        let grazes = |t: Vector| {
            let reach = |r: Rotation, h: Vector| (r.inverse() * t).abs().dot(h);
            reach(ra, ha) + reach(rb, hb) - apart.dot(t).abs() < GRAZE
        };
        let t = n.any_orthonormal_vector();
        if grazes(t) || grazes(n.cross(t)) {
            m.solver_contacts.clear();
        }
    }
}

fn half_extents(c: &Collider) -> Option<Vector> {
    c.shape().as_cuboid().map(|b| b.half_extents)
}

#[derive(Default)]
struct Collect(Mutex<Vec<(u128, u128, bool, bool)>>);

impl EventHandler for Collect {
    fn handle_collision_event(
        &self,
        _: &RigidBodySet,
        cs: &ColliderSet,
        event: CollisionEvent,
        _: Option<&ContactPair>,
    ) {
        let data = |h| cs.get(h).map_or(u128::MAX, |c| c.user_data);
        self.0.lock().expect("not poisoned").push((
            data(event.collider1()),
            data(event.collider2()),
            event.started(),
            event.sensor(),
        ));
    }
    fn handle_contact_force_event(
        &self,
        _: Real,
        _: &RigidBodySet,
        _: &ColliderSet,
        _: &ContactPair,
        _: Real,
    ) {
    }
    fn handle_soft_body_tear_event(&self, _: &SoftBodySet, _: &SoftBodyTearEvent) {}
}

/// The contacts that end because `gone` leaves the simulation, which Rapier
/// can't report: by then it no longer has the colliders.
fn ended_by_removal(p: &Physics3d, gone: &[Entity]) -> Vec<Contact> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for e in gone {
        let Some(t) = p.tracked.get(*e) else { continue };
        let h = p.world.bodies[t.body].colliders()[0];
        let solid = p
            .world
            .contact_pairs_with(h)
            .filter(|c| c.has_any_active_contact())
            .map(|c| (c.collider1, c.collider2, false));
        let sensed = p
            .world
            .intersection_pairs_with(h)
            .filter(|(.., touching)| *touching)
            .map(|(a, _, b, _, _)| (a, b, true));
        for (c1, c2, sensor) in solid.chain(sensed) {
            let who = |c: ColliderHandle| {
                keyed(p.world.colliders[c].user_data).filter(|e| p.tracked.get(*e).is_some())
            };
            if let (Some(a), Some(b)) = (who(c1), who(c2))
                && seen.insert((a.min(b), a.max(b)))
            {
                out.push(Contact {
                    a,
                    b,
                    started: false,
                    sensor,
                });
            }
        }
    }
    out
}

/// Takes the speed from every 3D body and [`crate::walker::Walker`].
pub fn halt(world: &mut World) {
    for e in world.entities_with::<Velocity3d>() {
        world.insert(e, Velocity3d::default());
    }
    for e in world.entities_with::<crate::walker::Walker>() {
        if let Some(w) = world.get_mut::<crate::walker::Walker>(e) {
            (w.vy, w.wish) = (0.0, 0);
        }
    }
    if let Some(p) = world.resource_mut::<Physics3d>() {
        for (_, b) in p.world.bodies.iter_mut().filter(|(_, b)| b.is_dynamic()) {
            b.set_linvel(Vector::ZERO, false);
            b.set_angvel(Vector::ZERO, false);
        }
    }
}

/// The 3D physics system. Run it after [`crate::step`], whose [`Contacts`]
/// it adds to.
pub fn step(world: &mut World) {
    let dt = noir_core::time::pace(world).dt;
    if dt == 0.0 || noir_core::time::over(world) {
        return;
    }
    let ever = world.knows::<Body>() && world.knows::<Collider3d>();
    if !ever && world.resource::<Physics3d>().is_none() {
        return;
    }
    let mut p = world.remove_resource::<Physics3d>().unwrap_or_else(|| {
        let mut w = PhysicsWorld::new();
        w.integration_parameters.dt = FIXED_DT;
        w.gravity = Vector::from(GRAVITY);
        Physics3d {
            world: w,
            tracked: BySlot::default(),
            joints: BTreeMap::new(),
            passing: Some(Passing::default()),
        }
    });
    let passing = Passing::of(world);
    let (bodies, colliders) = (world.view::<Body>(), world.view::<Collider3d>());
    let gone: Vec<Entity> = p
        .tracked
        .iter()
        .map(|(e, _)| e)
        .filter(|e| bodies.get(*e).is_none() || colliders.get(*e).is_none())
        .collect();
    let mut contacts = if gone.is_empty() {
        Vec::new()
    } else {
        ended_by_removal(&p, &gone)
    };
    for e in gone {
        let t = p.tracked.remove(e).expect("listed above");
        p.world.remove_body(t.body);
    }
    let places = world.view::<Transform>();
    let velocities = world.view::<Velocity3d>();
    for (e, &col) in colliders.iter() {
        let Some(&body) = bodies.get(e) else {
            continue;
        };
        let at = places.get(e).copied().unwrap_or_default();
        let pose = Pose::from_parts(Vector::new(at.x, at.y, at.z), rotation(&at));
        let vel = velocities.get(e).copied();
        let speed = vel.map(|v| Vector::new(v.x, v.y, v.z));
        let Some(t) = p.tracked.get_mut(e) else {
            let mut rb = RigidBodyBuilder::new(kind(body.kind)).pose(pose);
            if body.fixed_rotation {
                rb = rb.lock_rotations();
            }
            if let Some(v) = speed.filter(|_| body.kind == BodyKind::Dynamic) {
                rb = rb.linvel(v);
            }
            let (handle, _) = p.world.insert(rb.build(), collider(e, &body, &col));
            let t = Tracked {
                body: handle,
                at,
                vel,
                spec: Some((body, col)),
            };
            p.tracked.insert(e, t);
            continue;
        };
        if t.spec != Some((body, col)) {
            refit(&mut p.world, t.body, e, &body, &col, &passing);
            t.spec = Some((body, col));
        }
        if at != t.at {
            let rb = &mut p.world.bodies[t.body];
            if rb.is_kinematic() {
                rb.set_next_kinematic_position(pose);
            } else {
                rb.set_position(pose, true);
            }
            t.at = at;
        }
        let rb = &mut p.world.bodies[t.body];
        if let Some(v) = speed.filter(|_| rb.is_dynamic() && vel != t.vel) {
            rb.set_linvel(v, true);
        }
        if let Some(v) = speed.filter(|v| rb.is_kinematic() && *v != Vector::ZERO) {
            rb.set_next_kinematic_position(Pose::from_parts(
                pose.translation + v * dt,
                pose.rotation,
            ));
        }
        t.vel = vel;
    }
    crate::joints3d::sync(&mut p, world);
    if !passing.is_empty() || p.passing.as_ref().is_none_or(|b| !b.is_empty()) {
        let changed = p.passing.as_ref().map(|b| passing.changed(b));
        for (e, t) in p.tracked.iter() {
            for c in p.world.bodies[t.body].colliders().to_vec() {
                let mut wanted = p.world.colliders[c].active_hooks();
                wanted.set(ASK, passing.asks(e));
                if p.world.colliders[c].active_hooks() != wanted {
                    p.world.colliders[c].set_active_hooks(wanted);
                }
            }
            if changed.as_ref().is_some_and(|c| c.contains(&e)) {
                p.world.wake_up_all(true);
            }
        }
    }
    let events = Collect::default();
    p.world.integration_parameters.dt = dt;
    let before = crate::hits::wanted(world).then(|| crate::hits::deep::start(&p.world));
    let all = p.tracked.iter().map(|(_, t)| t.body);
    crate::sweep::deep::look_ahead(&mut p.world, all, dt);
    let riders = crate::ride::riders(&bodies, &p.tracked, |t| t.body);
    let rides = crate::ride::deep::start(&mut p.world, riders, dt);
    let all = p.tracked.iter().map(|(_, t)| t.body);
    let falls = crate::landing::deep::start(&p.world, all);
    let swings = crate::joints3d::swings(&p.world);
    p.world.step_with_events(&NoGrazes(&passing), &events);
    crate::joints3d::keep_swinging(&mut p.world, swings);
    crate::landing::deep::end(&mut p.world, falls);
    crate::ride::deep::end(&mut p.world, rides);
    p.passing = Some(passing);
    // Out of the world, so each body's rows are found without a lookup.
    let mut places = world.take_rows::<Transform>();
    let mut velocities = world.take_rows::<Velocity3d>();
    let mut new_places = Vec::new();
    for (e, t) in p.tracked.iter_mut() {
        let slot = e.index() as usize;
        let rb = &p.world.bodies[t.body];
        if rb.is_fixed() {
            continue;
        }
        let (pos, rot) = (rb.translation(), rb.rotation());
        let (yaw, pitch, roll) = rot.to_euler(EulerRot::YXZ);
        t.at = Transform {
            x: pos.x,
            y: pos.y,
            z: pos.z,
            yaw: yaw.to_degrees(),
            pitch: pitch.to_degrees(),
            roll: roll.to_degrees(),
            scale: t.at.scale,
        };
        match places.get_mut(slot) {
            Some(at) => *at = t.at,
            None => new_places.push((e, t.at)),
        }
        if t.vel.is_some() && rb.is_dynamic() {
            let [x, y, z] = rb.linvel().to_array();
            let v = Velocity3d { x, y, z };
            t.vel = Some(v);
            if let Some(now) = velocities.get_mut(slot) {
                *now = v;
            }
        }
    }
    world.put_rows(places);
    world.put_rows(velocities);
    for (e, at) in new_places {
        world.insert(e, at);
    }
    let who = |data| keyed(data).filter(|e| p.tracked.get(*e).is_some());
    let changes = events.0.into_inner().expect("not poisoned");
    contacts.extend(changes.into_iter().filter_map(|(a, b, started, sensor)| {
        Some(Contact {
            a: who(a)?,
            b: who(b)?,
            started,
            sensor,
        })
    }));
    if let Some(before) = before {
        let mut hits = crate::hits::Hits::default();
        crate::hits::deep::end(&p, &before, &contacts, 0.0, &mut hits);
        crate::hits::keep(world, hits, world.resource::<crate::Physics>().is_none());
    }
    // The 2D step starts the list afresh each frame; without it, do that here.
    let mut all = world.remove_resource::<Contacts>().unwrap_or_default();
    if world.resource::<crate::Physics>().is_none() {
        all.0.clear();
    }
    all.0.extend(contacts);
    world.insert_resource(all);
    world.insert_resource(p);
}

/// Kicks a dynamic body: adds `impulse` (kilogram meters per second) to its
/// motion at once, so a heavier body gains less speed. Call it every frame
/// with a small impulse for a steady force. Returns false, and does nothing,
/// if `e` isn't a dynamic 3D body.
pub fn push(world: &mut World, e: Entity, impulse: [f32; 3]) -> bool {
    let (Some(body), Some(col)) = (world.get::<Body>(e).copied(), world.get::<Collider3d>(e))
    else {
        return false;
    };
    if body.kind != BodyKind::Dynamic {
        return false;
    }
    let mass = collider(e, &body, col).mass();
    let by = Vector::from(impulse);
    if let Some(p) = world.resource_mut::<Physics3d>()
        && let Some(t) = p.tracked.get(e)
    {
        p.world.bodies[t.body].apply_impulse(by, true);
    }
    // A body made this frame isn't in Rapier yet, and starts with its `Velocity3d`.
    let made = world
        .resource::<Physics3d>()
        .is_some_and(|p| p.tracked.get(e).is_some());
    if !made {
        let v = world.get::<Velocity3d>(e).copied().unwrap_or_default();
        let dv = by / mass;
        world.insert(
            e,
            Velocity3d {
                x: v.x + dv.x,
                y: v.y + dv.y,
                z: v.z + dv.z,
            },
        );
    }
    true
}

/// How fast a 3D body is moving, in meters per second, with or without a
/// [`Velocity3d`]. `None` before its first [`step`].
pub fn velocity(world: &World, e: Entity) -> Option<[f32; 3]> {
    let p = world.resource::<Physics3d>()?;
    Some(p.world.bodies[p.tracked.get(e)?.body].linvel().to_array())
}

/// The nearest collider a 3D cast reaches.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hit3d {
    /// The entity whose collider was hit.
    pub entity: Entity,
    /// Where the cast touches the collider's surface.
    pub point: [f32; 3],
    /// The surface's outward normal there.
    pub normal: [f32; 3],
    /// How far along the cast, in meters.
    pub distance: f32,
}

/// The first collider a ray from `from` along `dir` hits within `max`
/// meters, as things stood after the last [`step`]. Sensors and the entity
/// `skip`, such as the one that shoots, don't count. A ray starting inside a
/// collider hits it at distance 0.
pub fn raycast(
    world: &World,
    from: [f32; 3],
    dir: [f32; 3],
    max: f32,
    skip: Option<Entity>,
) -> Option<Hit3d> {
    let p = world.resource::<Physics3d>()?;
    let (o, d) = (Vector::from(from), Vector::from(dir).try_normalize()?);
    let (h, i) = p
        .world
        .cast_ray_and_get_normal(&Ray::new(o, d), max, true, filter(p, skip))?;
    Some(Hit3d {
        entity: owner(p, h)?,
        point: (o + d * i.time_of_impact).to_array(),
        normal: i.normal.to_array(),
        distance: i.time_of_impact,
    })
}

/// [`raycast`] with a ball of radius `r` swept along the ray, for things
/// with a width. `distance` is how far the ball's center moved.
pub fn ballcast(
    world: &World,
    from: [f32; 3],
    r: f32,
    dir: [f32; 3],
    max: f32,
    skip: Option<Entity>,
) -> Option<Hit3d> {
    let p = world.resource::<Physics3d>()?;
    let (o, d) = (Vector::from(from), Vector::from(dir).try_normalize()?);
    let (h, i) = p.world.cast_shape(
        &Pose::from_translation(o),
        d,
        &rapier3d::parry::shape::Ball::new(r),
        ShapeCastOptions::with_max_time_of_impact(max),
        filter(p, skip),
    )?;
    Some(Hit3d {
        entity: owner(p, h)?,
        point: i.witness1.to_array(),
        normal: i.normal1.to_array(),
        distance: i.time_of_impact,
    })
}

pub(crate) fn filter(p: &Physics3d, skip: Option<Entity>) -> QueryFilter<'static> {
    let f = QueryFilter::default().exclude_sensors();
    match skip.and_then(|e| p.tracked.get(e)) {
        Some(t) => f.exclude_rigid_body(t.body),
        None => f,
    }
}

fn owner(p: &Physics3d, h: ColliderHandle) -> Option<Entity> {
    let data = p.world.colliders.get(h)?.user_data;
    keyed(data).filter(|e| p.tracked.get(*e).is_some())
}

/// The 3D solver's state for a save game: Rapier's world, so moving
/// bodies keep their velocity and contacts their warm start, plus which
/// entity owns each body (by entity index) and the `Transform` last
/// written to it.
#[derive(serde::Deserialize)]
struct Snapshot {
    world: PhysicsWorld,
    tracked: Vec<(u32, RigidBodyHandle, [f32; 7])>,
}

/// [`Snapshot`] by reference, so saving needn't copy the solver.
#[derive(serde::Serialize)]
struct SnapshotRef<'a> {
    world: &'a PhysicsWorld,
    tracked: Vec<(u32, RigidBodyHandle, [f32; 7])>,
}

pub(crate) fn save_state(world: &World) -> Option<String> {
    let p = world.resource::<Physics3d>()?;
    let snap = SnapshotRef {
        world: &p.world,
        tracked: p
            .tracked
            .iter()
            .filter(|(e, _)| world.is_alive(*e))
            .map(|(e, t)| {
                let a = t.at;
                (
                    e.index(),
                    t.body,
                    [a.x, a.y, a.z, a.yaw, a.pitch, a.roll, a.scale],
                )
            })
            .collect(),
    };
    Some(crate::hex(&bincode::serialize(&snap).ok()?))
}

pub(crate) fn load_state(world: &mut World, data: &str) -> Result<(), String> {
    let mut snap: Snapshot = bincode::deserialize(&crate::unhex(data)?)
        .map_err(|e| format!("the data doesn't decode ({e})."))?;
    let live = world.entities();
    let mut tracked = BySlot::default();
    for (i, body, [x, y, z, yaw, pitch, roll, scale]) in snap.tracked {
        let e = live
            .iter()
            .copied()
            .find(|e| e.index() == i)
            .ok_or(format!("no entity {i} for a saved body."))?;
        if snap
            .world
            .bodies
            .get(body)
            .is_none_or(|rb| rb.colliders().len() != 1)
        {
            return Err(format!("entity {i}'s body isn't in the saved solver."));
        }
        let at = Transform {
            x,
            y,
            z,
            yaw,
            pitch,
            roll,
            scale,
        };
        tracked.insert(
            e,
            Tracked {
                body,
                at,
                vel: world.get::<Velocity3d>(e).copied(),
                spec: None,
            },
        );
    }
    // Bodies whose entity was despawned between the last step and the save.
    let orphans: Vec<_> = snap
        .world
        .rigid_bodies()
        .map(|(h, _)| h)
        .filter(|h| tracked.iter().all(|(_, t): (_, &Tracked)| t.body != *h))
        .collect();
    for h in orphans {
        snap.world.remove_body(h);
    }
    let joints = crate::joints3d::find_joints(&snap.world, |i| {
        live.iter().copied().find(|e| e.index() == i)
    });
    world.insert_resource(Physics3d {
        world: snap.world,
        tracked,
        joints,
        passing: None,
    });
    Ok(())
}

impl SceneComponent for Collider3d {
    // Rules give every field, but a shape takes only its own sizes.
    fn from_values(values: &[(&str, FieldData)]) -> Result<Self, String> {
        let shape = values.iter().find(|(n, _)| *n == "shape");
        let shape = shape.map_or_else(|| "box".into(), |(_, v)| v.text());
        let own: &[&str] = match shape.as_str() {
            "ball" => &["r"],
            "capsule" => &["r", "h"],
            _ => &["w", "h", "d"],
        };
        let sizes = ["w", "h", "d", "r"];
        let pairs = values
            .iter()
            .filter(|(n, _)| own.contains(n) || !sizes.contains(n))
            .map(|(n, v)| (n.to_string(), v.text()))
            .collect();
        noir_core::scene::from_pairs(pairs)
    }
    fn schema() -> noir_core::fields::Schema {
        noir_core::fields::schema(
            "shape=box w=1 h=1 d=1 r=0.5 restitution=0 friction=0.5 density=1 sensor=false",
        )
    }
    fn from_fields(f: &mut Fields) -> Result<Self, String> {
        let shape = match f.text("shape", Some("box"))?.as_str() {
            "box" => Shape3d::Box {
                w: positive("w", f.f32("w", Some(1.0))?)?,
                h: positive("h", f.f32("h", Some(1.0))?)?,
                d: positive("d", f.f32("d", Some(1.0))?)?,
            },
            "ball" => Shape3d::Ball {
                r: positive("r", f.f32("r", Some(0.5))?)?,
            },
            "capsule" => {
                let r = positive("r", f.f32("r", Some(0.3))?)?;
                let h = positive("h", f.f32("h", Some(1.8))?)?;
                if h < 2.0 * r {
                    return Err(format!(
                        "a capsule's `h` must be at least twice its `r`, got h={h} and r={r}."
                    ));
                }
                Shape3d::Capsule { r, h }
            }
            s => return Err(format!("`shape` must be box, ball or capsule, got `{s}`.")),
        };
        Ok(Collider3d {
            shape,
            restitution: not_negative("restitution", f.f32("restitution", Some(0.0))?)?,
            friction: not_negative("friction", f.f32("friction", Some(0.5))?)?,
            density: positive("density", f.f32("density", Some(1.0))?)?,
            sensor: f.bool("sensor", false)?,
        })
    }
    fn to_fields(&self) -> Vec<(&'static str, String)> {
        let mut v = match self.shape {
            Shape3d::Box { w, h, d } => vec![
                ("shape", "box".into()),
                ("w", w.to_string()),
                ("h", h.to_string()),
                ("d", d.to_string()),
            ],
            Shape3d::Ball { r } => vec![("shape", "ball".into()), ("r", r.to_string())],
            Shape3d::Capsule { r, h } => vec![
                ("shape", "capsule".into()),
                ("r", r.to_string()),
                ("h", h.to_string()),
            ],
        };
        v.extend([
            ("restitution", self.restitution.to_string()),
            ("friction", self.friction.to_string()),
            ("density", self.density.to_string()),
        ]);
        if self.sensor {
            v.push(("sensor", "true".into()));
        }
        v
    }
}

/// Scenes for tests and the exam, built in code.
pub mod bench {
    use super::*;

    fn add(w: &mut World, at: [f32; 3], kind: BodyKind, col: Collider3d) -> Entity {
        let e = w.spawn();
        w.insert(
            e,
            Body {
                kind,
                fixed_rotation: false,
            },
        );
        w.insert(e, col);
        w.insert(
            e,
            Transform {
                x: at[0],
                y: at[1],
                z: at[2],
                ..Transform::default()
            },
        );
        e
    }

    fn solid(shape: Shape3d) -> Collider3d {
        Collider3d {
            shape,
            restitution: 0.0,
            friction: 0.5,
            density: 1.0,
            sensor: false,
        }
    }

    /// A 40x1x40 floor with its top at y = 0.
    fn floor(w: &mut World) {
        add(
            w,
            [0.0, -0.5, 0.0],
            BodyKind::Fixed,
            solid(Shape3d::Box {
                w: 40.0,
                h: 1.0,
                d: 40.0,
            }),
        );
    }

    /// `n` 1 m cubes stacked on the floor; returns them bottom to top.
    pub fn box_stack(n: usize) -> (World, Vec<Entity>) {
        let mut w = World::new(0);
        floor(&mut w);
        let cube = solid(Shape3d::Box {
            w: 1.0,
            h: 1.0,
            d: 1.0,
        });
        let boxes = (0..n)
            .map(|i| add(&mut w, [0.0, 0.5 + i as f32, 0.0], BodyKind::Dynamic, cube))
            .collect();
        (w, boxes)
    }

    /// `n` balls of radius 0.2 dropped from a grid into a 4x4 m pit with 2 m walls.
    pub fn ball_pit(n: usize) -> (World, Vec<Entity>) {
        let mut w = World::new(0);
        floor(&mut w);
        for (x, z, wide) in [
            (-2.1, 0.0, false),
            (2.1, 0.0, false),
            (0.0, -2.1, true),
            (0.0, 2.1, true),
        ] {
            let (bw, bd) = if wide { (4.4, 0.2) } else { (0.2, 4.4) };
            add(
                &mut w,
                [x, 1.0, z],
                BodyKind::Fixed,
                solid(Shape3d::Box {
                    w: bw,
                    h: 2.0,
                    d: bd,
                }),
            );
        }
        let mut ball = solid(Shape3d::Ball { r: 0.2 });
        ball.restitution = 0.2;
        let balls = (0..n)
            .map(|i| {
                let (col, row, layer) = ((i % 8) as f32, ((i / 8) % 8) as f32, (i / 64) as f32);
                // Odd layers shift by half a ball so the pile doesn't balance in columns.
                let shift = if layer as usize % 2 == 1 { 0.22 } else { 0.0 };
                let at = [
                    -1.6 + col * 0.45 + shift,
                    3.0 + layer * 0.45,
                    -1.6 + row * 0.45 + shift,
                ];
                add(&mut w, at, BodyKind::Dynamic, ball)
            })
            .collect();
        (w, balls)
    }

    /// A schedule that runs only the 3D physics step.
    pub fn schedule() -> noir_core::Schedule {
        let mut s = noir_core::Schedule::new();
        s.add_system("physics3d", step);
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cube_lands_on_the_floor() {
        let (mut w, boxes) = bench::box_stack(1);
        w.insert(
            boxes[0],
            Transform {
                y: 3.0,
                yaw: 30.0,
                ..Transform::default()
            },
        );
        bench::schedule().run_frames(&mut w, 180);
        let t = w.get::<Transform>(boxes[0]).unwrap();
        assert!((t.y - 0.5).abs() < 0.02, "{t:?}");
        assert!(
            (t.yaw - 30.0).abs() < 0.5,
            "rotation survives the round trip: {t:?}"
        );
    }

    #[test]
    fn a_save_game_keeps_motion() {
        let mut r = noir_core::scene::Registry::new();
        crate::register(&mut r);
        let sched = crate::scene_schedule();
        let text = "noir-scene 1\n[floor]\nTransform y=-0.5\nBody kind=fixed\nCollider3d w=40 h=1 d=40\n\
                    [fall]\nTransform y=50\nBody\nCollider3d\n\
                    [tumble]\nTransform x=3 y=3 yaw=20 pitch=30 roll=10\nBody\nCollider3d\n";
        let mut a = noir_core::scene::load(text, &r, 1).unwrap();
        sched.run_frames(&mut a.world, 20);
        let saved = noir_core::scene::save_game(&a, &r);
        assert!(saved.contains("state physics3d "), "{saved}");
        let mut b = noir_core::scene::load(&saved, &r, 0).unwrap();
        for f in 1..=300 {
            sched.run_frames(&mut a.world, 1);
            sched.run_frames(&mut b.world, 1);
            assert_eq!(
                a.world.state_hash(),
                b.world.state_hash(),
                "frame {f} after load"
            );
        }
    }

    fn scene(text: &str) -> noir_core::scene::Scene {
        let mut r = noir_core::scene::Registry::new();
        crate::register(&mut r);
        noir_core::scene::load(&format!("noir-scene 1\n{text}"), &r, 0).unwrap()
    }

    const FLOOR: &str =
        "[floor]\nTransform y=-0.5\nBody kind=fixed\nCollider3d w=40 h=1 d=40 friction=0\n";

    #[test]
    fn pushes_and_velocities_move_bodies() {
        let mut s = scene(&format!(
            "{FLOOR}[light]\nTransform y=0.5\nBody\nCollider3d friction=0\n\
             [heavy]\nTransform y=0.5 z=5\nBody\nCollider3d friction=0 density=4\n\
             [thrown]\nTransform y=9 z=9\nBody\nCollider3d\nVelocity3d x=3\n\
             [lift]\nTransform z=-9\nBody kind=kinematic\nCollider3d\nVelocity3d y=2\n"
        ));
        let (sched, w) = (crate::scene_schedule(), &mut s.world);
        let id = |w: &World, n: &str| noir_core::scene::find(w, n).unwrap();
        let (light, heavy) = (id(w, "light"), id(w, "heavy"));
        // One is pushed before its first step, one after.
        assert!(push(w, light, [4.0, 0.0, 0.0]));
        sched.run_frame(w);
        assert!(push(w, heavy, [4.0, 0.0, 0.0]));
        let floor = id(w, "floor");
        assert!(!push(w, floor, [1.0; 3]), "a fixed body can't be pushed");
        sched.run_frames(w, 59);
        let speed = |w: &World, e| velocity(w, e).unwrap()[0];
        assert!((speed(w, light) - 4.0).abs() < 0.05, "{}", speed(w, light));
        assert!((speed(w, heavy) - 1.0).abs() < 0.05, "{}", speed(w, heavy));
        let at = |w: &World, n: &str| *w.get::<Transform>(id(w, n)).unwrap();
        assert!(
            (at(w, "thrown").x - 3.0).abs() < 0.05,
            "{:?}",
            at(w, "thrown")
        );
        assert!((at(w, "lift").y - 2.0).abs() < 0.05, "{:?}", at(w, "lift"));
        let falling = *w.get::<Velocity3d>(id(w, "thrown")).unwrap();
        assert!((falling.y + 9.81).abs() < 0.2, "{falling:?}");
    }

    #[test]
    fn casts_find_the_nearest_solid_thing() {
        let mut s = scene(&format!(
            "{FLOOR}[box]\nTransform x=5 y=1\nBody kind=fixed\nCollider3d w=2 h=2 d=2\n\
             [zone]\nTransform x=2 y=1\nBody kind=fixed\nCollider3d sensor=true\n"
        ));
        let w = &mut s.world;
        let id = |w: &World, n: &str| noir_core::scene::find(w, n).unwrap();
        crate::scene_schedule().run_frame(w);
        let hit = raycast(w, [0.0, 1.0, 0.0], [9.0, 0.0, 0.0], 50.0, None).unwrap();
        assert_eq!(hit.entity, id(w, "box"));
        assert!((hit.distance - 4.0).abs() < 1e-4 && (hit.point[0] - 4.0).abs() < 1e-4);
        assert!((hit.normal[0] + 1.0).abs() < 1e-4, "{hit:?}");
        let wide = ballcast(w, [0.0, 1.0, 0.0], 0.5, [1.0, 0.0, 0.0], 50.0, None).unwrap();
        assert!((wide.distance - 3.5).abs() < 1e-2, "{wide:?}");
        let skip = Some(id(w, "box"));
        assert_eq!(
            raycast(w, [0.0, 1.0, 0.0], [1.0, 0.0, 0.0], 50.0, skip),
            None
        );
        assert_eq!(
            raycast(w, [0.0, 1.0, 0.0], [1.0, 0.0, 0.0], 3.0, None),
            None
        );
        assert_eq!(raycast(w, [0.0, 1.0, 0.0], [0.0; 3], 3.0, None), None);
    }

    #[test]
    fn contacts_start_and_end() {
        let mut s = scene(&format!(
            "{FLOOR}[ball]\nTransform y=3\nBody\nCollider3d shape=ball\n\
             [gate]\nTransform y=2\nBody kind=fixed\nCollider3d h=0.2 sensor=true\n"
        ));
        let (sched, w) = (crate::scene_schedule(), &mut s.world);
        let id = |w: &World, n: &str| noir_core::scene::find(w, n).unwrap();
        let (ball, gate, floor) = (id(w, "ball"), id(w, "gate"), id(w, "floor"));
        let mut seen = Vec::new();
        let mut watch = |w: &World| {
            for c in &w.resource::<Contacts>().unwrap().0 {
                let other = if c.a == ball { c.b } else { c.a };
                seen.push((other, c.started, c.sensor));
            }
        };
        for _ in 0..120 {
            sched.run_frame(w);
            watch(w);
        }
        w.despawn(ball);
        sched.run_frame(w);
        watch(w);
        assert_eq!(
            seen,
            [
                (gate, true, true),
                (gate, false, true),
                (floor, true, false),
                (floor, false, false)
            ]
        );
    }

    #[test]
    fn scenes_load_colliders() {
        let mut r = noir_core::scene::Registry::new();
        crate::register(&mut r);
        let s = noir_core::scene::load("noir-scene 1\n[a]\nCollider3d shape=ball r=2\n", &r, 0)
            .unwrap();
        let e = noir_core::scene::find(&s.world, "a").unwrap();
        assert_eq!(
            s.world.get::<Collider3d>(e).unwrap().shape,
            Shape3d::Ball { r: 2.0 }
        );
        assert!(
            noir_core::scene::load("noir-scene 1\n[a]\nCollider3d shape=cone\n", &r, 0).is_err()
        );
    }
}
