//! Deterministic 2D physics for NoirEngine, on Rapier with its
//! `enhanced-determinism` feature.
//!
//! Give an entity a [`Body`], a [`Collider`] and a `Position`, and add
//! [`step`] to the schedule. Each frame, [`step`]:
//! 1. creates Rapier bodies for new entities and removes them for despawned
//!    ones,
//! 2. pushes `Position`, `Angle` and `Velocity` changes made by game code (a
//!    teleport, a kicked ball) and edits to `Body` and `Collider` into Rapier,
//! 3. steps the world by one fixed 1/60 s step,
//! 4. writes `Position`, `Velocity` and [`Angle`] back for moving bodies, and
//!    this frame's contacts into the [`Contacts`] resource.
//!
//! The state dump and hash see bodies only through those components.

#![deny(missing_docs)]

pub mod arcade;
pub mod groups;
mod hits;
pub mod joints;
pub mod joints3d;
mod landing;
pub mod nav3d;
pub mod query;
mod ride;
pub mod saved;
pub mod sight;
pub mod space3d;
mod sweep;
pub mod tiles;
pub mod touches;
pub mod tweens;
pub mod walker;

use std::collections::BTreeMap;
use std::sync::Mutex;

use groups::Passing;
use noir_core::components::{Camera2d, Position, Velocity};
use noir_core::fields::FieldData;
use noir_core::scene::{Fields, Registry, SceneComponent};
use noir_core::storage::BySlot;
use noir_core::tilemap::Tilemap;
use noir_core::{Component, Entity, FIXED_DT, World};
use rapier2d::prelude::*;

/// Default gravity: world units per second squared, y down.
pub const DEFAULT_GRAVITY: [f32; 2] = [0.0, 600.0];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
/// How a [`Body`] moves.
pub enum BodyKind {
    /// Moved by forces, gravity and contacts.
    Dynamic,
    /// Never moves: floors and walls.
    Fixed,
    /// Moved only by game code through `Position` and `Velocity`; pushes
    /// dynamic bodies but is never pushed. Paddles, platforms.
    Kinematic,
}

/// Makes an entity a physics body.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Body {
    /// How it moves.
    pub kind: BodyKind,
    /// Keeps the body from rotating.
    pub fixed_rotation: bool,
}
impl Component for Body {
    const NAME: &'static str = "Body";
    fn blank() -> Option<Self> {
        Some(Body {
            kind: BodyKind::Fixed,
            fixed_rotation: false,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
/// The outline of a [`Collider`], centered on the entity.
pub enum Shape {
    /// Width and height.
    Box {
        /// Width.
        w: f32,
        /// Height.
        h: f32,
    },
    /// A circle.
    Ball {
        /// Radius.
        r: f32,
    },
}

/// The body's solid shape, centered on its position.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Collider {
    /// The outline.
    pub shape: Shape,
    /// Bounciness, 0 (none) to 1 (full).
    pub restitution: f32,
    /// Grip against sliding: 0 is ice, 1 and above sticky.
    pub friction: f32,
    /// Mass per unit area.
    pub density: f32,
    /// Reports contacts in [`Contacts`] but doesn't push anything: triggers,
    /// goals, pickups.
    pub sensor: bool,
}
impl Component for Collider {
    const NAME: &'static str = "Collider";
    fn blank() -> Option<Self> {
        Some(Collider::ball(0.0))
    }
}

impl Collider {
    /// A `w` by `h` box with the default material.
    pub fn rect(w: f32, h: f32) -> Self {
        Collider {
            shape: Shape::Box { w, h },
            restitution: 0.0,
            friction: 0.5,
            density: 1.0,
            sensor: false,
        }
    }
    /// A ball of radius `r` with the default material.
    pub fn ball(r: f32) -> Self {
        Collider {
            shape: Shape::Ball { r },
            ..Collider::rect(0.0, 0.0)
        }
    }
}

/// Rotation of a body in radians. [`step`] starts a body at it, follows
/// changes made by game code, and writes it back for bodies that turn.
pub use noir_core::components::Angle;

/// One contact change between two entities.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Contact {
    /// The first entity.
    pub a: Entity,
    /// The second entity.
    pub b: Entity,
    /// True when they started touching this frame, false when they stopped.
    pub started: bool,
    /// One of them is a sensor.
    pub sensor: bool,
}

/// Contact changes from the latest step, in the order Rapier found them.
#[derive(Debug, Default, Clone)]
pub struct Contacts(pub Vec<Contact>);

impl Contacts {
    /// Entities that started touching `e` this frame.
    pub fn started_with(&self, e: Entity) -> Vec<Entity> {
        self.0
            .iter()
            .filter(|c| c.started)
            .filter_map(|c| {
                if c.a == e {
                    Some(c.b)
                } else if c.b == e {
                    Some(c.a)
                } else {
                    None
                }
            })
            .collect()
    }
}

/// Gravity for [`step`]; insert it as a resource to change it. It wins over
/// the scene's `gravity` line.
#[derive(Debug, Clone, Copy)]
pub struct Gravity(pub [f32; 2]);

struct Tracked {
    body: RigidBodyHandle,
    /// What `step` last wrote, so a change by game code is noticed.
    pos: Position,
    vel: Velocity,
    angle: f32,
    /// The components Rapier's body was last matched to; `None` after a load.
    spec: Option<(Body, Option<Collider>)>,
    /// The tiles its shape was last made from, for a [`Tilemap`] without a `Collider`.
    tiles: Option<tiles::Tiles>,
    /// Whether it is such a tilemap.
    map: bool,
}

/// Only characters need [`NoGrazes`]: a box free to turn rolls over a seam.
fn hooks(body: &Body) -> ActiveHooks {
    if body.kind == BodyKind::Dynamic && body.fixed_rotation {
        ActiveHooks::MODIFY_SOLVER_CONTACTS
    } else {
        ActiveHooks::empty()
    }
}

impl BodyKind {
    fn rapier(self) -> RigidBodyType {
        match self {
            BodyKind::Dynamic => RigidBodyType::Dynamic,
            BodyKind::Fixed => RigidBodyType::Fixed,
            BodyKind::Kinematic => RigidBodyType::KinematicVelocityBased,
        }
    }
}

fn collider(e: Entity, body: &Body, col: &Collider) -> rapier2d::prelude::Collider {
    // Rapier skips pairs without a dynamic body unless asked, but a sensor should notice a kinematic player.
    let types = if col.sensor {
        ActiveCollisionTypes::default()
            | ActiveCollisionTypes::KINEMATIC_FIXED
            | ActiveCollisionTypes::KINEMATIC_KINEMATIC
    } else {
        ActiveCollisionTypes::default()
    };
    match col.shape {
        Shape::Box { w, h } => ColliderBuilder::cuboid(w / 2.0, h / 2.0),
        Shape::Ball { r } => ColliderBuilder::ball(r),
    }
    // Of two that touch, the livelier bounce and the smoother side count. So a ball with
    // `restitution=1` needs nothing from the wall, and `friction=0` is enough on the hero.
    .restitution(col.restitution)
    .restitution_combine_rule(CoefficientCombineRule::Max)
    .friction(col.friction)
    .friction_combine_rule(CoefficientCombineRule::Min)
    .density(col.density)
    .sensor(col.sensor)
    .active_collision_types(types)
    .active_hooks(hooks(body))
    .active_events(ActiveEvents::COLLISION_EVENTS)
    .user_data(key(e))
    .build()
}

/// Matches a live Rapier body to edited components, touching only what differs. A tilemap has no
/// `col`: [`tiles::Tiles::fit`] takes care of its colliders.
fn refit(
    w: &mut PhysicsWorld,
    h: RigidBodyHandle,
    e: Entity,
    body: &Body,
    col: Option<&Collider>,
    passing: &Passing,
) {
    let rb = &w.bodies[h];
    let (kind, locked) = (body.kind.rapier(), body.fixed_rotation);
    if rb.body_type() != kind || rb.is_rotation_locked() != locked {
        let rb = &mut w.bodies[h];
        rb.set_body_type(kind, true);
        rb.lock_rotations(locked, true);
    }
    let Some(col) = col else { return };
    let c = w.bodies[h].colliders()[0];
    let (old, new) = (&w.colliders[c], collider(e, body, col));
    let hooks = new.active_hooks() | groups::hooks(passing, e);
    let size = |c: &rapier2d::prelude::Collider| {
        let s = c.shape();
        (
            s.as_cuboid().map(|b| b.half_extents),
            s.as_ball().map(|b| b.radius),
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

/// The contacts that end because `gone` leaves the simulation. Rapier can't
/// name a collider it no longer has, so its own events for these are dropped.
fn ended_by_removal(p: &Physics, gone: &[Entity]) -> Vec<Contact> {
    if gone.is_empty() {
        return Vec::new();
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    for e in gone {
        let Some(t) = p.tracked.get(*e) else { continue };
        for h in p.world.bodies[t.body].colliders().iter().copied() {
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
                let (Some(a), Some(b)) = (who(c1), who(c2)) else {
                    continue;
                };
                if seen.insert((a.min(b), a.max(b))) {
                    out.push(Contact {
                        a,
                        b,
                        started: false,
                        sensor,
                    });
                }
            }
        }
    }
    out
}

/// Rapier's state, kept as a world resource between frames.
struct Physics {
    world: PhysicsWorld,
    /// In entity order, which keeps creation order deterministic.
    tracked: BySlot<Tracked>,
    /// The Rapier joint made for each entity's [`joints::Joint`].
    joints: BTreeMap<Entity, ImpulseJointHandle>,
    /// What passed through what in the last step; `None` right after a load.
    passing: Option<Passing>,
}

fn key(e: Entity) -> u128 {
    u128::from(e.index()) | (u128::from(e.generation()) << 32)
}

/// The entity that [`key`] was given.
pub(crate) fn keyed(data: u128) -> Option<Entity> {
    let e = Entity::from_parts(data as u32, (data >> 32) as u32);
    (key(e) == data).then_some(e)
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
        let (h1, h2) = (event.collider1(), event.collider2());
        let data = |h| cs.get(h).map_or(u128::MAX, |c| c.user_data);
        self.0.lock().expect("not poisoned").push((
            data(h1),
            data(h2),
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

/// How little two boxes may overlap sideways before their contact counts as a
/// graze, in world units.
const GRAZE: f32 = 0.3;

/// Drops a contact that only catches a corner. A box resting on flush tiles sinks
/// a hair into them, so the next tile's side looks like a wall to run into.
struct NoGrazes<'a>(&'a BySlot<Tracked>, &'a Passing, f32);

impl PhysicsHooks for NoGrazes<'_> {
    fn filter_contact_pair(&self, c: &PairFilterContext) -> Option<SolverFlags> {
        self.filter_intersection_pair(c).then(SolverFlags::default)
    }
    fn filter_intersection_pair(&self, c: &PairFilterContext) -> bool {
        let data = |h: ColliderHandle| c.colliders[h].user_data;
        !self.1.apart(data(c.collider1), data(c.collider2))
    }
    fn modify_solver_contacts(&self, c: &mut ContactModificationContext) {
        let tiles = |c: &rapier2d::prelude::Collider| {
            let t = self.0.get(keyed(c.user_data)?)?;
            t.tiles.as_ref()
        };
        // Both, because each may have something to drop.
        let seams = tiles::no_seams(c, tiles);
        if groups::one_way(c, self.1, self.2) || seams {
            return;
        }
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
        if grazes(Vector::new(-n.y, n.x)) {
            m.solver_contacts.clear();
        }
    }
}

fn half_extents(c: &rapier2d::prelude::Collider) -> Option<Vector> {
    c.shape().as_cuboid().map(|b| b.half_extents)
}

/// How fast bodies that overlap are pushed apart, for a gravity of `g`. Stiff contacts need it
/// low, or a pile of balls bursts apart when it lands. More gravity needs more of it, or a tall
/// stack sinks faster than it is pushed up, and falls.
fn push_out(g: f32) -> f32 {
    1.5 * (g / DEFAULT_GRAVITY[1]).max(1.0)
}

/// The physics system. Add it to the schedule once, after game logic.
pub fn step(world: &mut World) {
    let dt = noir_core::time::pace(world).dt;
    if dt == 0.0 || noir_core::time::over(world) {
        // Nothing moves in a pause or after the end, so nothing starts or stops touching.
        world.insert_resource(Contacts::default());
        return;
    }
    let ever = world.knows::<Body>() && (world.knows::<Collider>() || world.knows::<Tilemap>());
    if !ever && world.resource::<Physics>().is_none() {
        world.insert_resource(Contacts::default());
        return;
    }
    let mut p = world.remove_resource::<Physics>().unwrap_or_else(|| {
        let mut w = PhysicsWorld::new();
        w.integration_parameters.dt = FIXED_DT;
        // Units here are about pixels: most objects are ~10 across, not ~1.
        w.integration_parameters.length_unit = 10.0;
        Physics {
            world: w,
            tracked: BySlot::default(),
            joints: BTreeMap::new(),
            passing: Some(Passing::default()),
        }
    });
    let line = world.resource::<noir_core::scene::SceneGravity>();
    let code = world.resource::<Gravity>().map(|g| g.0);
    let g = code.or(line.and_then(|g| g.0)).unwrap_or(DEFAULT_GRAVITY);
    let g = Vector::new(g[0], g[1]);
    let settings = &mut p.world.integration_parameters;
    // A third stiffer than Rapier's own, so stacks sink about half as much. Stiffer still, and
    // pyramids lean. Set in each step, because a game saved by an older version brings its own.
    settings.contact_softness = SpringCoefficients::new(40.0, 10.0);
    settings.static_contact_softness = SpringCoefficients::new(80.0, 10.0);
    settings.normalized_max_corrective_velocity = push_out(g.length());
    if p.world.gravity != g {
        p.world.gravity = g;
        p.world.wake_up_all(true);
    }

    // Removed: despawned entities, or ones that lost a component a body needs.
    let (bodies, colliders) = (world.view::<Body>(), world.view::<Collider>());
    let maps = world.view::<Tilemap>();
    let gone: Vec<Entity> = p
        .tracked
        .iter()
        .filter(|(e, t)| {
            // One that turns from tiles into a collider, or back, starts over.
            let shape = match t.map {
                true => colliders.get(*e).is_none() && maps.get(*e).is_some(),
                false => colliders.get(*e).is_some(),
            };
            bodies.get(*e).is_none() || !shape
        })
        .map(|(e, _)| e)
        .collect();
    let mut contacts = ended_by_removal(&p, &gone);
    for e in gone {
        let t = p.tracked.remove(e).expect("listed above");
        p.world.remove_body(t.body);
    }

    let passing = Passing::of(world);
    let mut tiles_gone = Vec::new();
    let positions = world.view::<Position>();
    let velocities = world.view::<Velocity>();
    let angles = world.view::<Angle>();
    for (e, &body) in bodies.iter() {
        let Some(&pos) = positions.get(e) else {
            continue;
        };
        let map = maps.get(e).filter(|_| colliders.get(e).is_none());
        let (body, col) = match (colliders.get(e), map) {
            (Some(&col), _) => (body, Some(col)),
            (None, Some(_)) => (tiles::body(body), None),
            (None, None) => continue,
        };
        let still = Velocity { x: 0.0, y: 0.0 };
        let vel = velocities.get(e).copied().unwrap_or(still);
        let angle = angles.get(e).map(|a| a.0);
        let Some(t) = p.tracked.get_mut(e) else {
            let angle = angle.unwrap_or(0.0);
            let mut rb = RigidBodyBuilder::new(body.kind.rapier())
                .translation(Vector::new(pos.x, pos.y))
                .rotation(angle)
                .linvel(Vector::new(vel.x, vel.y))
                .user_data(key(e));
            if body.fixed_rotation {
                rb = rb.lock_rotations();
            }
            let tiles = map.map(tiles::Tiles::of);
            let handle = match (col, &tiles) {
                (Some(col), _) => p.world.insert(rb.build(), collider(e, &body, &col)).0,
                (None, tiles) => {
                    let handle = p.world.insert_body(rb.build());
                    if let Some(tiles) = tiles {
                        tiles.fit(&mut p.world, handle, e);
                    }
                    handle
                }
            };
            let t = Tracked {
                body: handle,
                pos,
                vel,
                angle,
                spec: Some((body, col)),
                tiles,
                map: map.is_some(),
            };
            p.tracked.insert(e, t);
            continue;
        };
        if t.spec != Some((body, col)) {
            refit(&mut p.world, t.body, e, &body, col.as_ref(), &passing);
            t.spec = Some((body, col));
        }
        if let Some(map) = map.filter(|m| t.tiles.as_ref().is_none_or(|t| !t.same(m))) {
            let tiles = tiles::Tiles::of(map);
            let ended = tiles.fit(&mut p.world, t.body, e);
            tiles_gone.extend(ended.into_iter().map(|(other, sensor)| (e, other, sensor)));
            t.tiles = Some(tiles);
        }
        if pos != t.pos {
            p.world.bodies[t.body].set_translation(Vector::new(pos.x, pos.y), true);
            t.pos = pos;
        }
        if vel != t.vel {
            p.world.bodies[t.body].set_linvel(Vector::new(vel.x, vel.y), true);
            t.vel = vel;
        }
        if let Some(a) = angle.filter(|a| *a != t.angle) {
            p.world.bodies[t.body].set_rotation(Rotation::new(a), true);
            t.angle = a;
        }
    }

    joints::sync(&mut p, world);
    if !passing.is_empty() || p.passing.as_ref().is_none_or(|b| !b.is_empty()) {
        let base = |t: &Tracked| match (t.map, &t.spec) {
            (true, _) => ActiveHooks::MODIFY_SOLVER_CONTACTS,
            (false, Some((body, _))) => hooks(body),
            (false, None) => ActiveHooks::empty(),
        };
        groups::sync(&mut p.world, &p.tracked, &passing, p.passing.as_ref(), base);
    }
    let events = Collect::default();
    p.world.integration_parameters.dt = dt;
    let before = hits::wanted(world).then(|| hits::flat::start(&p.world));
    sweep::flat::look_ahead(&mut p.world, p.tracked.iter().map(|(_, t)| t.body), dt);
    let riders = ride::riders(&bodies, &p.tracked, |t| t.body);
    let rides = ride::flat::start(&mut p.world, riders, dt);
    let falls = landing::flat::start(&p.world, p.tracked.iter().map(|(_, t)| t.body));
    let swings = joints::swings(&p.world);
    p.world
        .step_with_events(&NoGrazes(&p.tracked, &passing, dt), &events);
    joints::keep_swinging(&mut p.world, swings);
    landing::flat::end(&mut p.world, falls);
    ride::flat::end(&mut p.world, rides);
    p.passing = Some(passing);

    // Out of the world, so each body's rows are found without a lookup.
    let mut positions = world.take_rows::<Position>();
    let mut velocities = world.take_rows::<Velocity>();
    let mut angles = world.take_rows::<Angle>();
    let mut new_velocities = Vec::new();
    let mut new_angles = Vec::new();
    for (e, t) in p.tracked.iter_mut() {
        let slot = e.index() as usize;
        let rb = &p.world.bodies[t.body];
        if rb.is_fixed() {
            continue;
        }
        let (tr, lv) = (rb.translation(), rb.linvel());
        t.pos = Position { x: tr.x, y: tr.y };
        t.vel = Velocity { x: lv.x, y: lv.y };
        if let Some(at) = positions.get_mut(slot) {
            *at = t.pos;
        }
        match velocities.get_mut(slot) {
            Some(v) => *v = t.vel,
            None if rb.is_dynamic() => new_velocities.push((e, t.vel)),
            None => {}
        }
        if rb.is_dynamic() && !rb.is_rotation_locked() {
            t.angle = rb.rotation().angle();
            match angles.get_mut(slot) {
                Some(a) => a.0 = t.angle,
                None => new_angles.push((e, Angle(t.angle))),
            }
        }
    }
    world.put_rows(positions);
    world.put_rows(velocities);
    world.put_rows(angles);
    world.moved();
    for (e, v) in new_velocities {
        world.insert(e, v);
    }
    for (e, a) in new_angles {
        world.insert(e, a);
    }

    let who = |data| keyed(data).filter(|e| p.tracked.get(*e).is_some());
    let changes = events
        .0
        .into_inner()
        .expect("not poisoned")
        .into_iter()
        .filter_map(|(a, b, started, sensor)| {
            Some(Contact {
                a: who(a)?,
                b: who(b)?,
                started,
                sensor,
            })
        });
    let mut parts = Vec::new();
    let is_map = |e| p.tracked.get(e).is_some_and(|t| t.map);
    if p.tracked.iter().any(|(_, t)| t.map) {
        let now = |map, thing| {
            let thing = p.tracked.get(thing).map(|t| t.body);
            thing.map_or(0, |thing| tiles::count(&p.world, map, thing))
        };
        let changes: Vec<Contact> = changes.collect();
        if before.is_some() {
            // A hero at the wall of a map can still fall onto its floor.
            parts = changes.iter().filter(|c| c.started).copied().collect();
        }
        contacts.extend(tiles::whole(changes, &tiles_gone, is_map, now));
    } else {
        contacts.extend(changes);
    }
    if let Some(before) = before {
        let mut hits = hits::Hits::default();
        hits::flat::end(&p, &before, &contacts, 0.0, &mut hits);
        let little = hits::LITTLE * p.world.integration_parameters.length_unit;
        hits::flat::end(&p, &before, &parts, little, &mut hits);
        hits::keep(world, hits, true);
    }
    world.insert_resource(Contacts(contacts));
    world.insert_resource(p);
}

/// Like `noir_core::scene::motion`, for entities without a [`Body`]; bodies
/// are moved by [`step`].
pub fn motion(world: &mut World) {
    let bodies = world.view::<Body>().has().to_vec();
    noir_core::scene::motion_except(world, &bodies);
}

/// Adds `Body`, `Collider`, `HitSound` and the [`arcade`] pieces to a scene registry.
pub fn register(r: &mut Registry) -> &mut Registry {
    r.register::<Body>()
        .register::<Collider>()
        .register::<HitSound>()
        .register::<space3d::Collider3d>()
        .register::<space3d::Velocity3d>()
        .register::<joints::Joint>()
        .register_link::<joints::Joint>(|j| &mut j.to)
        .register::<joints3d::Joint3d>()
        .register_link::<joints3d::Joint3d>(|j| &mut j.to)
        .register::<walker::Walker>()
        .register::<touches::Touches>()
        .register::<sight::Ray>()
        .register::<sight::Sight>()
        .register::<groups::Group>()
        .register::<groups::OneWay>()
        .register_state("physics", save_state, load_state)
        .register_state("contacts", save_contacts, load_contacts)
        .register_state("physics3d", space3d::save_state, space3d::load_state);
    r.register::<saved::Saved>()
        .register_state("saved", saved::save_state, saved::load_state);
    arcade::register(r).engine_ends_here()
}

impl SceneComponent for Body {
    fn from_fields(f: &mut Fields) -> Result<Self, String> {
        let kind = match f.text("kind", Some("dynamic"))?.as_str() {
            "dynamic" => BodyKind::Dynamic,
            "fixed" => BodyKind::Fixed,
            "kinematic" => BodyKind::Kinematic,
            k => {
                return Err(format!(
                    "`kind` must be dynamic, fixed or kinematic, got `{k}`."
                ));
            }
        };
        Ok(Body {
            kind,
            fixed_rotation: f.bool("fixed_rotation", false)?,
        })
    }
    fn to_fields(&self) -> Vec<(&'static str, String)> {
        let kind = match self.kind {
            BodyKind::Dynamic => "dynamic",
            BodyKind::Fixed => "fixed",
            BodyKind::Kinematic => "kinematic",
        };
        vec![
            ("kind", kind.into()),
            ("fixed_rotation", self.fixed_rotation.to_string()),
        ]
    }
}

pub(crate) fn positive(key: &str, v: f32) -> Result<f32, String> {
    if v > 0.0 {
        Ok(v)
    } else {
        Err(format!("`{key}` must be above 0, got `{v}`."))
    }
}

pub(crate) fn not_negative(key: &str, v: f32) -> Result<f32, String> {
    if v >= 0.0 {
        Ok(v)
    } else {
        Err(format!("`{key}` must be 0 or more, got `{v}`."))
    }
}

impl SceneComponent for Collider {
    // Rules give every field, but a shape takes only its own sizes.
    fn from_values(values: &[(&str, FieldData)]) -> Result<Self, String> {
        let shape = values.iter().find(|(n, _)| *n == "shape");
        let shape = shape.map_or_else(|| "box".into(), |(_, v)| v.text());
        let own: &[&str] = match shape.as_str() {
            "ball" => &["r"],
            _ => &["w", "h"],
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
            "shape=box w=1 h=1 r=1 restitution=0 friction=0.5 density=1 sensor=false",
        )
    }
    fn from_fields(f: &mut Fields) -> Result<Self, String> {
        let shape = match f.text("shape", Some("box"))?.as_str() {
            "box" => Shape::Box {
                w: positive("w", f.f32("w", None)?)?,
                h: positive("h", f.f32("h", None)?)?,
            },
            "ball" => Shape::Ball {
                r: positive("r", f.f32("r", None)?)?,
            },
            s => return Err(format!("`shape` must be box or ball, got `{s}`.")),
        };
        Ok(Collider {
            shape,
            restitution: not_negative("restitution", f.f32("restitution", Some(0.0))?)?,
            friction: not_negative("friction", f.f32("friction", Some(0.5))?)?,
            density: positive("density", f.f32("density", Some(1.0))?)?,
            sensor: f.bool("sensor", false)?,
        })
    }
    fn to_fields(&self) -> Vec<(&'static str, String)> {
        let mut v = match self.shape {
            Shape::Box { w, h } => vec![
                ("shape", "box".into()),
                ("w", w.to_string()),
                ("h", h.to_string()),
            ],
            Shape::Ball { r } => vec![("shape", "ball".into()), ("r", r.to_string())],
        };
        v.extend([
            ("restitution", self.restitution.to_string()),
            ("friction", self.friction.to_string()),
            ("density", self.density.to_string()),
            ("sensor", self.sensor.to_string()),
        ]);
        v
    }
}

/// Plays a sound when this entity starts touching something solid.
#[derive(Debug, Clone, PartialEq)]
pub struct HitSound {
    /// Sound name, its file name without the extension.
    pub sound: String,
    /// 0 is silent, 1 is full volume.
    pub volume: f32,
}

impl Component for HitSound {
    const NAME: &'static str = "HitSound";
}

impl SceneComponent for HitSound {
    fn schema() -> noir_core::fields::Schema {
        noir_core::fields::schema("sound= volume=1")
    }
    fn from_fields(f: &mut Fields) -> Result<Self, String> {
        Ok(HitSound {
            sound: f.text("sound", None)?,
            volume: f.f32("volume", Some(1.0))?,
        })
    }
    fn to_fields(&self) -> Vec<(&'static str, String)> {
        vec![
            ("sound", self.sound.clone()),
            ("volume", self.volume.to_string()),
        ]
    }
}

/// Requests each entity's `HitSound` for every new solid contact this
/// frame, panned by where the entity is on the screen.
pub fn hit_sounds(world: &mut World) {
    let Some(contacts) = world.resource::<Contacts>() else {
        return;
    };
    let mut hits: Vec<Entity> = contacts
        .0
        .iter()
        .filter(|c| c.started && !c.sensor)
        .flat_map(|c| [c.a, c.b])
        .collect();
    hits.sort();
    hits.dedup();
    let width = world
        .resource::<noir_core::scene::ViewSize>()
        .map_or(noir_core::scene::DEFAULT_VIEW, |v| v.0)[0];
    let (center, half) = match world.query::<Camera2d>().first() {
        Some((_, c)) => (c.x, width / 2.0 / c.zoom.max(1e-3)),
        None => (width / 2.0, width / 2.0),
    };
    for e in hits {
        if let Some(h) = world.get::<HitSound>(e).cloned() {
            let pan = world
                .get::<Position>(e)
                .map_or(0.0, |p| (p.x - center) / half);
            noir_core::audio::play(world, &h.sound, h.volume, pan);
        }
    }
}

/// Systems a scene file runs, in order: input, steering, scripted motion,
/// physics, then sounds from physics contacts.
pub fn scene_schedule() -> noir_core::Schedule {
    scene_schedule_with(&[], &[])
}

/// [`scene_schedule`] with a game's own systems: `systems` after steering
/// and before motion, `late` at the very end.
pub fn scene_schedule_with(
    systems: &[(&'static str, noir_core::System)],
    late: &[(&'static str, noir_core::System)],
) -> noir_core::Schedule {
    scene_schedule_starting(&[], systems, late)
}

/// [`scene_schedule_with`], with `first` right after input and before
/// steering.
pub fn scene_schedule_starting(
    first: &[(&'static str, noir_core::System)],
    systems: &[(&'static str, noir_core::System)],
    late: &[(&'static str, noir_core::System)],
) -> noir_core::Schedule {
    let mut s = noir_core::Schedule::new();
    use noir_core::attach::Parent;
    use noir_core::components::Animation;
    use noir_core::levels::{Levels, Prefab};
    use noir_core::particles::Emitter;
    use noir_core::space::{FirstPerson, Orbit, Skeleton};
    use noir_core::tween::{Timer, Tween};
    use noir_core::ui::{Button, Field, List, Slider};
    // A game that never has their components skips these systems.
    s.add_system("input", noir_core::input::update);
    s.add_system_if(
        "aim",
        |w| w.knows::<noir_core::aim::Pointer>() || w.knows::<noir_core::aim::Sticks>(),
        noir_core::aim::aim,
    );
    s.add_system_if(
        "begin",
        |w| w.knows::<Levels>() || w.knows::<Prefab>(),
        noir_core::levels::begin,
    );
    s.add_system_if("saved", |w| w.knows::<saved::Saved>(), saved::load);
    for (name, f) in first {
        s.add_system(name, *f);
    }
    if !first.is_empty() {
        s.add_system_if(
            "prefabs_start",
            |w| w.knows::<Prefab>(),
            noir_core::levels::prefabs,
        );
    }
    s.add_system_if(
        "steer",
        |w| w.knows::<noir_core::input::Move>(),
        noir_core::input::steer,
    );
    s.add_system_if(
        "ui",
        |w| w.knows::<Button>() || w.knows::<Slider>() || w.knows::<List>() || w.knows::<Field>(),
        noir_core::ui::update,
    );
    for (name, f) in systems {
        s.add_system(name, *f);
    }
    if !systems.is_empty() {
        s.add_system_if(
            "prefabs_tick",
            |w| w.knows::<Prefab>(),
            noir_core::levels::prefabs,
        );
    }
    s.add_system_if(
        "time",
        |w| w.knows::<noir_core::time::Time>(),
        noir_core::time::time,
    );
    s.add_system_if("timers", |w| w.knows::<Timer>(), noir_core::tween::timers);
    s.add_system_if("tweens", |w| w.knows::<Tween>(), noir_core::tween::tweens);
    s.add_system_if("seek", |w| w.knows::<arcade::Seek>(), arcade::seek);
    s.add_system_if("clamp", |w| w.knows::<arcade::Clamp>(), arcade::clamp);
    s.add_system("motion", motion);
    s.add_system("physics", step);
    s.add_system_if("walk", |w| w.knows::<walker::Walker>(), walker::walk);
    s.add_system("physics3d", space3d::step);
    s.add_system_if(
        "touches",
        |w| w.knows::<touches::Touches>(),
        touches::touches,
    );
    s.add_system_if(
        "sight",
        |w| w.knows::<sight::Ray>() || w.knows::<sight::Sight>(),
        sight::look,
    );
    s.add_system_if("hit_sounds", |w| w.knows::<HitSound>(), hit_sounds);
    s.add_system_if("bounce", |w| w.knows::<arcade::Bouncer>(), arcade::bounce);
    s.add_system_if("attach", |w| w.knows::<Parent>(), noir_core::attach::attach);
    s.add_system_if(
        "clips",
        |w| w.knows::<noir_core::clips::Clips>(),
        noir_core::clips::play,
    );
    s.add_system_if(
        "animate",
        |w| w.knows::<Animation>(),
        noir_core::components::animate,
    );
    s.add_system_if(
        "write_out",
        |w| w.knows::<noir_core::components::Paragraph>(),
        noir_core::components::write_out,
    );
    s.add_system_if(
        "particles",
        |w| w.knows::<Emitter>(),
        noir_core::particles::update,
    );
    s.add_system_if(
        "cameras",
        |w| w.knows::<Orbit>() || w.knows::<FirstPerson>(),
        noir_core::space::cameras,
    );
    s.add_system_if(
        "follow",
        |w| w.knows::<Camera2d>(),
        noir_core::components::follow,
    );
    s.add_system_if(
        "skeletons",
        |w| w.knows::<Skeleton>() || w.knows::<noir_core::clips::Clips>(),
        noir_core::space::skeletons,
    );
    for (name, f) in late {
        s.add_system(name, *f);
    }
    if !late.is_empty() {
        // Again, for a game that moves parents at the very end.
        s.add_system_if(
            "prefabs_late",
            |w| w.knows::<Prefab>(),
            noir_core::levels::prefabs,
        );
        s.add_system_if(
            "attach_late",
            |w| w.knows::<Parent>(),
            noir_core::attach::attach,
        );
    }
    s.add_system("music", noir_core::audio::music);
    s.add_system_if("save", |w| w.knows::<saved::Saved>(), saved::save);
    s.add_system_if("levels", |w| w.knows::<Levels>(), noir_core::levels::levels);
    s.run_always(&["input", "music", "levels"]);
    s
}

/// Builders for the exam's physics scenes, shared by `noir exam` and tests.
pub mod bench {
    use super::*;
    use noir_core::Schedule;

    /// Top of the bench scenes' floor.
    pub const GROUND_Y: f32 = 170.0;

    /// A schedule that runs only the physics step.
    pub fn schedule() -> Schedule {
        let mut s = Schedule::new();
        s.add_system("physics", step);
        s
    }

    fn add(w: &mut World, x: f32, y: f32, body: BodyKind, col: Collider) -> Entity {
        let e = w.spawn();
        w.insert(e, Position { x, y });
        w.insert(
            e,
            Body {
                kind: body,
                fixed_rotation: false,
            },
        );
        w.insert(e, col);
        e
    }

    /// Ground plus walls around a 320x180 view.
    fn room(w: &mut World) {
        add(
            w,
            160.0,
            GROUND_Y + 10.0,
            BodyKind::Fixed,
            Collider::rect(2000.0, 20.0),
        );
        add(w, -10.0, 0.0, BodyKind::Fixed, Collider::rect(20.0, 2000.0));
        add(w, 330.0, 0.0, BodyKind::Fixed, Collider::rect(20.0, 2000.0));
    }

    /// `n` 10x10 boxes stacked on the ground; returns them bottom to top.
    pub fn box_stack(n: usize) -> (World, Vec<Entity>) {
        let mut w = World::new(0);
        room(&mut w);
        let boxes = (0..n)
            .map(|i| {
                add(
                    &mut w,
                    160.0,
                    GROUND_Y - 5.0 - 10.0 * i as f32,
                    BodyKind::Dynamic,
                    Collider::rect(10.0, 10.0),
                )
            })
            .collect();
        (w, boxes)
    }

    /// A pyramid with `rows` rows of 6x6 boxes; returns them, top box last.
    pub fn pyramid(rows: usize) -> (World, Vec<Entity>) {
        let mut w = World::new(0);
        room(&mut w);
        let mut boxes = Vec::new();
        for row in 0..rows {
            let count = rows - row;
            let left = 160.0 - (count as f32 - 1.0) * 3.0;
            for i in 0..count {
                let x = left + i as f32 * 6.0;
                boxes.push(add(
                    &mut w,
                    x,
                    GROUND_Y - 3.0 - 6.0 * row as f32,
                    BodyKind::Dynamic,
                    Collider::rect(6.0, 6.0),
                ));
            }
        }
        (w, boxes)
    }

    /// `n` balls of radius 2 dropped from a grid above a pit 120 wide.
    pub fn ball_pit(n: usize) -> (World, Vec<Entity>) {
        let mut w = World::new(0);
        room(&mut w);
        add(
            &mut w,
            100.0,
            GROUND_Y - 40.0,
            BodyKind::Fixed,
            Collider::rect(4.0, 80.0),
        );
        add(
            &mut w,
            220.0,
            GROUND_Y - 40.0,
            BodyKind::Fixed,
            Collider::rect(4.0, 80.0),
        );
        let balls = (0..n)
            .map(|i| {
                let (col, row) = ((i % 25) as f32, (i / 25) as f32);
                // Odd rows shift by half a ball so the pile doesn't balance in columns.
                let x = 106.0 + col * 4.4 + if row as usize % 2 == 1 { 2.2 } else { 0.0 };
                let mut c = Collider::ball(2.0);
                c.restitution = 0.2;
                add(
                    &mut w,
                    x,
                    GROUND_Y - 100.0 - row * 4.4,
                    BodyKind::Dynamic,
                    c,
                )
            })
            .collect();
        (w, balls)
    }
}

/// The solver's state for a save game: Rapier's world (bodies, contacts
/// and their warm-start impulses), plus which entity owns each body and
/// joint, by entity index.
#[derive(serde::Deserialize)]
struct Snapshot {
    world: PhysicsWorld,
    tracked: Vec<(u32, RigidBodyHandle, [f32; 4])>,
    joints: Vec<(u32, ImpulseJointHandle)>,
}

/// [`Snapshot`] by reference, so saving needn't copy the solver.
#[derive(serde::Serialize)]
struct SnapshotRef<'a> {
    world: &'a PhysicsWorld,
    tracked: Vec<(u32, RigidBodyHandle, [f32; 4])>,
    joints: Vec<(u32, ImpulseJointHandle)>,
}

fn save_state(world: &World) -> Option<String> {
    let p = world.resource::<Physics>()?;
    // An entity despawned since the last step still has its body: `load_state` drops bodies no entry names.
    let snap = SnapshotRef {
        world: &p.world,
        tracked: p
            .tracked
            .iter()
            .filter(|(e, _)| world.is_alive(*e))
            .map(|(e, t)| (e.index(), t.body, [t.pos.x, t.pos.y, t.vel.x, t.vel.y]))
            .collect(),
        joints: p
            .joints
            .iter()
            .filter(|(e, _)| world.is_alive(**e))
            .map(|(e, h)| (e.index(), *h))
            .collect(),
    };
    Some(hex(&bincode::serialize(&snap).ok()?))
}

/// Bytes as lowercase hex, for a save game's one-line `state` entry.
pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The bytes [`hex`] wrote.
pub(crate) fn unhex(data: &str) -> Result<Vec<u8>, String> {
    (0..data.len())
        .step_by(2)
        .map(|i| {
            data.get(i..i + 2)
                .and_then(|h| u8::from_str_radix(h, 16).ok())
        })
        .collect::<Option<Vec<u8>>>()
        .ok_or_else(|| "the data must be hex digits.".to_string())
}

fn load_state(world: &mut World, data: &str) -> Result<(), String> {
    let bytes = unhex(data)?;
    let mut snap: Snapshot =
        bincode::deserialize(&bytes).map_err(|e| format!("the data doesn't decode ({e})."))?;
    let live = world.entities();
    let entity = |i: u32| {
        live.iter()
            .copied()
            .find(|e| e.index() == i)
            .ok_or(format!("no entity {i} for a saved body."))
    };
    let mut tracked = BySlot::default();
    for (i, body, [x, y, vx, vy]) in snap.tracked {
        let e = entity(i)?;
        let rb = snap
            .world
            .bodies
            .get(body)
            .filter(|rb| rb.colliders().len() == 1 || world.get::<Tilemap>(e).is_some())
            .ok_or(format!("entity {i}'s body isn't in the saved solver."))?;
        // The scene writes degrees, which can round: only a real difference is a change by game code.
        let solver = rb.rotation().angle();
        let angle = world.get::<Angle>(e).map_or(solver, |a| a.0);
        let turn = (angle - solver).rem_euclid(std::f32::consts::TAU);
        let same = !(1e-3..=std::f32::consts::TAU - 1e-3).contains(&turn);
        let t = Tracked {
            body,
            pos: Position { x, y },
            vel: Velocity { x: vx, y: vy },
            angle: if same { angle } else { solver },
            spec: None,
            tiles: None,
            map: world.get::<Collider>(e).is_none(),
        };
        tracked.insert(e, t);
    }
    drop_orphans(&mut snap.world, |h| {
        tracked.iter().any(|(_, t): (_, &Tracked)| t.body == h)
    });
    let mut joints = BTreeMap::new();
    for (i, h) in snap.joints {
        joints.insert(entity(i)?, h);
    }
    world.insert_resource(Physics {
        world: snap.world,
        tracked,
        joints,
        passing: None,
    });
    Ok(())
}

/// Removes the bodies `owned` doesn't claim: their entities were despawned
/// between the last step and the save.
fn drop_orphans(w: &mut PhysicsWorld, owned: impl Fn(RigidBodyHandle) -> bool) {
    let gone: Vec<_> = w
        .rigid_bodies()
        .map(|(h, _)| h)
        .filter(|h| !owned(*h))
        .collect();
    for h in gone {
        w.remove_body(h);
    }
}

/// The last step's contacts, for systems that read them before the next one.
/// Each is `a:b:started:sensor`, by entity index.
fn save_contacts(world: &World) -> Option<String> {
    let list: Vec<String> = world
        .resource::<Contacts>()?
        .0
        .iter()
        .filter(|c| world.is_alive(c.a) && world.is_alive(c.b))
        .map(|c| {
            let (a, b) = (c.a.index(), c.b.index());
            format!("{a}:{b}:{}:{}", u8::from(c.started), u8::from(c.sensor))
        })
        .collect();
    (!list.is_empty()).then(|| list.join(","))
}

fn load_contacts(world: &mut World, data: &str) -> Result<(), String> {
    let live = world.entities();
    let one = |s: &str| {
        let n: Vec<u32> = s.split(':').map_while(|n| n.parse().ok()).collect();
        let [a, b, started, sensor] = n[..] else {
            return None;
        };
        let who = |i| live.iter().copied().find(|e| e.index() == i);
        Some(Contact {
            a: who(a)?,
            b: who(b)?,
            started: started == 1,
            sensor: sensor == 1,
        })
    };
    let list = data.split(',').map(one).collect::<Option<_>>();
    world.insert_resource(Contacts(
        list.ok_or("a contact doesn't name two saved entities.")?,
    ));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_can_make_and_change_physics_components() {
        let mut reg = Registry::new();
        register(&mut reg);
        let num = |n: f32| FieldData::Number(n);
        let text = |t: &str| FieldData::Text(t.into());
        let mut w = World::new(0);
        let e = w.spawn();
        // Rules hand over every field, those at their defaults too.
        for (name, shape) in [
            ("Collider", "box"),
            ("Collider", "ball"),
            ("Collider3d", "capsule"),
        ] {
            let schemas = reg.schemas();
            let (_, fields) = schemas.iter().find(|(n, _)| *n == name).unwrap();
            let values: Vec<_> = fields
                .iter()
                .map(|(n, d)| match *n {
                    "shape" => (*n, text(shape)),
                    "h" => (*n, num(4.0)),
                    _ => (*n, d.clone()),
                })
                .collect();
            let c = reg.by_name(name).unwrap();
            c.insert(&mut w, e, &values).unwrap();
            assert_eq!(c.get(&w, e, "shape"), Some(text(shape)));
        }
        let body = reg.by_name("Body").unwrap();
        body.insert(&mut w, e, &[]).unwrap();
        body.set(&mut w, e, "kind", &text("fixed")).unwrap();
        assert_eq!(w.get::<Body>(e).unwrap().kind, BodyKind::Fixed);
        let mistake = body.set(&mut w, e, "kind", &text("heavy")).unwrap_err();
        assert!(mistake.contains("dynamic, fixed or kinematic"), "{mistake}");
        let c = reg.by_name("Collider").unwrap();
        c.insert(&mut w, e, &[("shape", text("ball")), ("r", num(2.0))])
            .unwrap();
        assert!(
            c.set(&mut w, e, "r", &num(-1.0))
                .unwrap_err()
                .contains("above 0")
        );
        assert_eq!(c.get(&w, e, "r"), Some(num(2.0)));
        // Every component the engine has can be described to a rules checker.
        assert!(
            reg.schemas()
                .iter()
                .all(|(n, s)| !s.is_empty() || ["Always", "Keep", "OneWay", "Saved"].contains(n)),
            "{:?}",
            reg.schemas()
                .iter()
                .filter(|(_, s)| s.is_empty())
                .map(|(n, _)| *n)
                .collect::<Vec<_>>()
        );
    }
    use noir_core::scene;

    fn pos(w: &World, e: Entity) -> Position {
        *w.get::<Position>(e).unwrap()
    }

    #[test]
    fn a_box_falls_and_lands_on_the_ground() {
        let (mut w, boxes) = bench::box_stack(1);
        bench::schedule().run_frames(&mut w, 120);
        let p = pos(&w, boxes[0]);
        assert!((p.y - (bench::GROUND_Y - 5.0)).abs() < 0.5, "{p:?}");
    }

    #[test]
    fn same_setup_gives_the_same_hash() {
        let run = || {
            let (mut w, _) = bench::ball_pit(100);
            bench::schedule().run_frames(&mut w, 120);
            w.state_hash()
        };
        assert_eq!(run(), run());
    }

    /// Pinned hash: x86_64 (Windows, Linux), wasm32 and aarch64 Android
    /// must all land on it, or replays stop being portable.
    #[test]
    fn hash_is_the_same_on_every_platform() {
        let (mut w, _) = bench::ball_pit(100);
        bench::schedule().run_frames(&mut w, 600);
        assert_eq!(format!("{:016x}", w.state_hash()), "594bafa2554bf331");
    }

    #[test]
    fn a_ball_landing_plays_its_hit_sound_once() {
        let text = "noir-scene 1\n[floor]\nPosition x=160 y=170\nBody kind=fixed\nCollider w=320 h=10\n\n[ball]\nPosition x=40 y=20\nBody\nCollider shape=ball r=4\nHitSound sound=hit volume=0.5\n";
        let mut reg = Registry::new();
        register(&mut reg);
        let mut s = noir_core::scene::load(text, &reg, 0).unwrap();
        scene_schedule().run_frames(&mut s.world, 120);
        let log = noir_core::audio::log(&s.world);
        assert_eq!(log.len(), 1, "{log:?}");
        assert_eq!(
            (log[0].sound.as_str(), log[0].volume, log[0].pan),
            ("hit", 0.5, -0.75)
        );
        assert!(log[0].frame > 20 && log[0].frame < 60, "{}", log[0].frame);
    }

    #[test]
    fn contacts_and_teleports_reach_the_ecs() {
        let (mut w, boxes) = bench::box_stack(1);
        let s = bench::schedule();
        let mut touched = false;
        for _ in 0..120 {
            s.run_frame(&mut w);
            touched |= !w
                .resource::<Contacts>()
                .unwrap()
                .started_with(boxes[0])
                .is_empty();
        }
        assert!(touched, "the box never reported touching the ground");
        w.insert(boxes[0], Position { x: 50.0, y: 20.0 });
        s.run_frame(&mut w);
        assert!(
            (pos(&w, boxes[0]).x - 50.0).abs() < 0.01,
            "teleport was ignored"
        );
        w.despawn(boxes[0]);
        s.run_frame(&mut w);
    }

    #[test]
    fn scene_files_take_bodies_and_colliders() {
        let mut reg = Registry::new();
        register(&mut reg);
        let text = "noir-scene 1\n[ball]\nPosition x=10 y=10\nBody\nCollider shape=ball r=2 restitution=0.8\n\n[floor]\nPosition x=10 y=100\nBody kind=fixed\nCollider w=100 h=4\n";
        let s = scene::load(text, &reg, 0).unwrap();
        let ball = scene::find(&s.world, "ball").unwrap();
        assert_eq!(
            s.world.get::<Collider>(ball).unwrap().shape,
            Shape::Ball { r: 2.0 }
        );
        assert_eq!(
            scene::save(&scene::load(&scene::save(&s, &reg), &reg, 0).unwrap(), &reg),
            scene::save(&s, &reg)
        );
        let err = scene::load("noir-scene 1\n[a]\nBody kind=floaty\n", &reg, 0)
            .err()
            .unwrap()
            .to_string();
        assert!(err.contains("dynamic, fixed or kinematic"), "{err}");
    }
}
