//! Deterministic 3D physics on Rapier 3D, for entities with a [`Body`], a
//! [`Collider3d`] and a [`Transform`]. Y is up and units are meters.
//!
//! Each frame, [`step`] creates and removes Rapier bodies to match the
//! entities, pushes a `Transform` that game code moved into Rapier, steps
//! by 1/60 s, and writes position and rotation back to `Transform` for
//! bodies that move. `scale` is not read: size comes from the collider.

use std::collections::BTreeMap;

use noir_core::scene::{Fields, SceneComponent};
use noir_core::space::Transform;
use noir_core::{Component, Entity, FIXED_DT, World};
use rapier3d::glamx::EulerRot;
use rapier3d::prelude::*;

use crate::{Body, BodyKind, not_negative, positive};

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
}

/// A 3D body's solid shape, centered on its `Transform`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Collider3d {
    /// The outline.
    pub shape: Shape3d,
    /// Bounciness, 0 (none) to 1 (full).
    pub restitution: f32,
    /// Grip against sliding: 0 is ice, 1 and above sticky.
    pub friction: f32,
    /// Mass per unit volume.
    pub density: f32,
}
impl Component for Collider3d {
    const NAME: &'static str = "Collider3d";
}

struct Tracked {
    body: RigidBodyHandle,
    /// What `step` last wrote, so a move by game code is noticed.
    at: Transform,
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

fn collider(body: &Body, col: &Collider3d) -> Collider {
    match col.shape {
        Shape3d::Box { w, h, d } => ColliderBuilder::cuboid(w / 2.0, h / 2.0, d / 2.0),
        Shape3d::Ball { r } => ColliderBuilder::ball(r),
    }
    .restitution(col.restitution)
    .friction(col.friction)
    .density(col.density)
    .active_hooks(if body.kind == BodyKind::Dynamic && body.fixed_rotation {
        ActiveHooks::MODIFY_SOLVER_CONTACTS
    } else {
        ActiveHooks::empty()
    })
    .build()
}

/// Matches a live Rapier body to edited components, touching only what differs.
fn refit(w: &mut PhysicsWorld, h: RigidBodyHandle, body: &Body, col: &Collider3d) {
    let rb = &w.bodies[h];
    let (kind, locked) = (kind(body.kind), body.fixed_rotation);
    if rb.body_type() != kind || rb.is_rotation_locked() != [locked; 3] {
        let rb = &mut w.bodies[h];
        rb.set_body_type(kind, true);
        rb.lock_rotations(locked, true);
    }
    let c = w.bodies[h].colliders()[0];
    let (old, new) = (&w.colliders[c], collider(body, col));
    let size = |c: &Collider| {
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
        && old.active_hooks() == new.active_hooks()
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
    old.set_active_hooks(new.active_hooks());
    w.wake_up(h, true);
}

struct Physics3d {
    world: PhysicsWorld,
    tracked: BTreeMap<Entity, Tracked>,
}

fn rotation(t: &Transform) -> Rotation {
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
struct NoGrazes;

impl PhysicsHooks for NoGrazes {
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

/// The 3D physics system.
pub fn step(world: &mut World) {
    let mut p = world.remove_resource::<Physics3d>().unwrap_or_else(|| {
        let mut w = PhysicsWorld::new();
        w.integration_parameters.dt = FIXED_DT;
        w.gravity = Vector::from(GRAVITY);
        Physics3d {
            world: w,
            tracked: BTreeMap::new(),
        }
    });
    let gone: Vec<Entity> = p
        .tracked
        .keys()
        .copied()
        .filter(|e| {
            !world.is_alive(*e)
                || world.get::<Collider3d>(*e).is_none()
                || world.get::<Body>(*e).is_none()
        })
        .collect();
    for e in gone {
        let t = p.tracked.remove(&e).expect("listed above");
        p.world.remove_body(t.body);
    }
    for e in world.entities_with::<Collider3d>() {
        let (Some(&body), Some(&col)) = (world.get::<Body>(e), world.get::<Collider3d>(e)) else {
            continue;
        };
        let at = world.get::<Transform>(e).copied().unwrap_or_default();
        let pose = Pose::from_parts(Vector::new(at.x, at.y, at.z), rotation(&at));
        let Some(t) = p.tracked.get_mut(&e) else {
            let mut rb = RigidBodyBuilder::new(kind(body.kind)).pose(pose);
            if body.fixed_rotation {
                rb = rb.lock_rotations();
            }
            let (handle, _) = p.world.insert(rb.build(), collider(&body, &col));
            let t = Tracked {
                body: handle,
                at,
                spec: Some((body, col)),
            };
            p.tracked.insert(e, t);
            continue;
        };
        if t.spec != Some((body, col)) {
            refit(&mut p.world, t.body, &body, &col);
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
    }
    p.world.step_with_events(&NoGrazes, &());
    for (e, t) in p.tracked.iter_mut() {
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
        world.insert(*e, t.at);
    }
    world.insert_resource(p);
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
            .filter(|(e, _)| world.is_alive(**e))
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
    let mut tracked = BTreeMap::new();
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
                spec: None,
            },
        );
    }
    // Bodies whose entity was despawned between the last step and the save.
    let orphans: Vec<_> = snap
        .world
        .rigid_bodies()
        .map(|(h, _)| h)
        .filter(|h| tracked.values().all(|t| t.body != *h))
        .collect();
    for h in orphans {
        snap.world.remove_body(h);
    }
    world.insert_resource(Physics3d {
        world: snap.world,
        tracked,
    });
    Ok(())
}

impl SceneComponent for Collider3d {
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
            s => return Err(format!("`shape` must be box or ball, got `{s}`.")),
        };
        Ok(Collider3d {
            shape,
            restitution: not_negative("restitution", f.f32("restitution", Some(0.0))?)?,
            friction: not_negative("friction", f.f32("friction", Some(0.5))?)?,
            density: positive("density", f.f32("density", Some(1.0))?)?,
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
        };
        v.extend([
            ("restitution", self.restitution.to_string()),
            ("friction", self.friction.to_string()),
            ("density", self.density.to_string()),
        ]);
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
