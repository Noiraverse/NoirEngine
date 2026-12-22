//! Deterministic 2D physics for NoirEngine, on Rapier with its
//! `enhanced-determinism` feature.
//!
//! Give an entity a [`Body`], a [`Collider`] and a `Position`, and add
//! [`step`] to the schedule. Each frame, [`step`]:
//! 1. creates Rapier bodies for new entities and removes them for despawned
//!    ones,
//! 2. pushes `Position`/`Velocity` changes made by game code (a teleport, a
//!    kicked ball) into Rapier,
//! 3. steps the world by one fixed 1/60 s step,
//! 4. writes `Position`, `Velocity` and [`Angle`] back for moving bodies, and
//!    this frame's contacts into the [`Contacts`] resource.
//!
//! The state dump and hash see bodies only through those components.

#![deny(missing_docs)]

pub mod arcade;
pub mod joints;
pub mod query;
pub mod space3d;

use std::collections::BTreeMap;
use std::sync::Mutex;

use noir_core::components::{Position, Velocity};
use noir_core::scene::{Fields, Registry, SceneComponent};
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

/// Rotation of a dynamic body in radians, written by [`step`].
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

/// Gravity for [`step`]; insert it as a resource to change it.
#[derive(Debug, Clone, Copy)]
pub struct Gravity(pub [f32; 2]);

struct Tracked {
    body: RigidBodyHandle,
    /// What `step` last wrote, so a change by game code is noticed.
    pos: Position,
    vel: Velocity,
}

/// Rapier's state, kept as a world resource between frames.
struct Physics {
    world: PhysicsWorld,
    // BTreeMap: iteration in entity order keeps creation order deterministic.
    tracked: BTreeMap<Entity, Tracked>,
    /// The Rapier joint made for each entity's [`joints::Joint`].
    joints: BTreeMap<Entity, ImpulseJointHandle>,
}

fn key(e: Entity) -> u128 {
    u128::from(e.index()) | (u128::from(e.generation()) << 32)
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

/// The physics system. Add it to the schedule once, after game logic.
pub fn step(world: &mut World) {
    let mut p = world.remove_resource::<Physics>().unwrap_or_else(|| {
        let mut w = PhysicsWorld::new();
        w.integration_parameters.dt = FIXED_DT;
        // Units here are about pixels: most objects are ~10 across, not ~1.
        w.integration_parameters.length_unit = 10.0;
        Physics {
            world: w,
            tracked: BTreeMap::new(),
            joints: BTreeMap::new(),
        }
    });
    let g = world.resource::<Gravity>().map_or(DEFAULT_GRAVITY, |g| g.0);
    p.world.gravity = Vector::new(g[0], g[1]);

    // Removed: despawned entities, or ones that lost their Body.
    let gone: Vec<Entity> = p
        .tracked
        .keys()
        .copied()
        .filter(|e| !world.is_alive(*e) || world.get::<Body>(*e).is_none())
        .collect();
    for e in gone {
        let t = p.tracked.remove(&e).expect("listed above");
        p.world.remove_body(t.body);
    }

    for e in world.entities_with::<Body>() {
        let (Some(&body), Some(&col), Some(&pos)) = (
            world.get::<Body>(e),
            world.get::<Collider>(e),
            world.get::<Position>(e),
        ) else {
            continue;
        };
        let vel = world
            .get::<Velocity>(e)
            .copied()
            .unwrap_or(Velocity { x: 0.0, y: 0.0 });
        match p.tracked.get_mut(&e) {
            None => {
                let mut rb = match body.kind {
                    BodyKind::Dynamic => RigidBodyBuilder::dynamic(),
                    BodyKind::Fixed => RigidBodyBuilder::fixed(),
                    BodyKind::Kinematic => RigidBodyBuilder::kinematic_velocity_based(),
                }
                .translation(Vector::new(pos.x, pos.y))
                .linvel(Vector::new(vel.x, vel.y))
                .user_data(key(e));
                if body.fixed_rotation {
                    rb = rb.lock_rotations();
                }
                let rb = rb.build();
                let shape = match col.shape {
                    Shape::Box { w, h } => ColliderBuilder::cuboid(w / 2.0, h / 2.0),
                    Shape::Ball { r } => ColliderBuilder::ball(r),
                };
                let c = shape
                    .restitution(col.restitution)
                    .friction(col.friction)
                    .density(col.density)
                    .sensor(col.sensor)
                    .active_events(ActiveEvents::COLLISION_EVENTS)
                    .user_data(key(e))
                    .build();
                let (handle, _) = p.world.insert(rb, c);
                p.tracked.insert(
                    e,
                    Tracked {
                        body: handle,
                        pos,
                        vel,
                    },
                );
            }
            Some(t) => {
                let rb = &mut p.world.bodies[t.body];
                if pos != t.pos {
                    rb.set_translation(Vector::new(pos.x, pos.y), true);
                }
                if vel != t.vel {
                    rb.set_linvel(Vector::new(vel.x, vel.y), true);
                }
            }
        }
    }

    joints::sync(&mut p, world);
    let events = Collect::default();
    p.world.step_with_events(&(), &events);

    for (e, t) in p.tracked.iter_mut() {
        let rb = &p.world.bodies[t.body];
        if rb.is_fixed() {
            continue;
        }
        let (tr, lv) = (rb.translation(), rb.linvel());
        t.pos = Position { x: tr.x, y: tr.y };
        t.vel = Velocity { x: lv.x, y: lv.y };
        world.insert(*e, t.pos);
        if world.get::<Velocity>(*e).is_some() || rb.is_dynamic() {
            world.insert(*e, t.vel);
        }
        if rb.is_dynamic() && !rb.is_rotation_locked() {
            world.insert(*e, Angle(rb.rotation().angle()));
        }
    }

    let by_key: BTreeMap<u128, Entity> = p.tracked.keys().map(|e| (key(*e), *e)).collect();
    let contacts = events
        .0
        .into_inner()
        .expect("not poisoned")
        .into_iter()
        .filter_map(|(a, b, started, sensor)| {
            Some(Contact {
                a: *by_key.get(&a)?,
                b: *by_key.get(&b)?,
                started,
                sensor,
            })
        })
        .collect();
    world.insert_resource(Contacts(contacts));
    world.insert_resource(p);
}

/// Like `noir_core::scene::motion`, for entities without a [`Body`]; bodies
/// are moved by [`step`].
pub fn motion(world: &mut World) {
    let bodies = world.entities_with::<Body>(); // sorted
    world.join_mut::<Velocity, Position>(|e, v, p| {
        if bodies.binary_search(&e).is_err() {
            p.x += v.x * FIXED_DT;
            p.y += v.y * FIXED_DT;
        }
    });
}

/// Adds `Body`, `Collider`, `HitSound` and the [`arcade`] pieces to a scene registry.
pub fn register(r: &mut Registry) -> &mut Registry {
    r.register::<Body>()
        .register::<Collider>()
        .register::<HitSound>()
        .register::<space3d::Collider3d>()
        .register::<joints::Joint>()
        .register_state("physics", save_state, load_state)
        .register_state("physics3d", space3d::save_state, space3d::load_state);
    arcade::register(r)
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

impl SceneComponent for Collider {
    fn from_fields(f: &mut Fields) -> Result<Self, String> {
        let shape = match f.text("shape", Some("box"))?.as_str() {
            "box" => Shape::Box {
                w: f.f32("w", None)?,
                h: f.f32("h", None)?,
            },
            "ball" => Shape::Ball {
                r: f.f32("r", None)?,
            },
            s => return Err(format!("`shape` must be box or ball, got `{s}`.")),
        };
        Ok(Collider {
            shape,
            restitution: f.f32("restitution", Some(0.0))?,
            friction: f.f32("friction", Some(0.5))?,
            density: f.f32("density", Some(1.0))?,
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
/// frame, panned by where the entity is in a 320-wide view.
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
    for e in hits {
        if let Some(h) = world.get::<HitSound>(e).cloned() {
            // shortcut: assumes the default 320-unit-wide view; pass the scene's view in when cameras land.
            let pan = world.get::<Position>(e).map_or(0.0, |p| p.x / 160.0 - 1.0);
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
    let mut s = noir_core::Schedule::new();
    s.add_system("input", noir_core::input::update);
    s.add_system("steer", noir_core::input::steer);
    s.add_system("ui", noir_core::ui::update);
    for (name, f) in systems {
        s.add_system(name, *f);
    }
    s.add_system("clamp", arcade::clamp);
    s.add_system("motion", motion);
    s.add_system("physics", step);
    s.add_system("physics3d", space3d::step);
    s.add_system("hit_sounds", hit_sounds);
    s.add_system("bounce", arcade::bounce);
    s.add_system("animate", noir_core::components::animate);
    s.add_system("particles", noir_core::particles::update);
    s.add_system("cameras", noir_core::space::cameras);
    s.add_system("follow", noir_core::components::follow);
    s.add_system("skeletons", noir_core::space::skeletons);
    for (name, f) in late {
        s.add_system(name, *f);
    }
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

#[cfg(test)]
mod tests {
    use super::*;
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
        assert_eq!(format!("{:016x}", w.state_hash()), "9042a8078c204caa");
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
    let snap = SnapshotRef {
        world: &p.world,
        tracked: p
            .tracked
            .iter()
            .map(|(e, t)| (e.index(), t.body, [t.pos.x, t.pos.y, t.vel.x, t.vel.y]))
            .collect(),
        joints: p.joints.iter().map(|(e, h)| (e.index(), *h)).collect(),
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
    let snap: Snapshot =
        bincode::deserialize(&bytes).map_err(|e| format!("the data doesn't decode ({e})."))?;
    let live = world.entities();
    let entity = |i: u32| {
        live.iter()
            .copied()
            .find(|e| e.index() == i)
            .ok_or(format!("no entity {i} for a saved body."))
    };
    let mut tracked = BTreeMap::new();
    for (i, body, [x, y, vx, vy]) in snap.tracked {
        let t = Tracked {
            body,
            pos: Position { x, y },
            vel: Velocity { x: vx, y: vy },
        };
        tracked.insert(entity(i)?, t);
    }
    let mut joints = BTreeMap::new();
    for (i, h) in snap.joints {
        joints.insert(entity(i)?, h);
    }
    world.insert_resource(Physics {
        world: snap.world,
        tracked,
        joints,
    });
    Ok(())
}
