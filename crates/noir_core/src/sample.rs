//! Built-in sample: a few boxes bouncing inside fixed bounds.
//!
//! Used by `noir run --headless` and by the determinism tests.

use crate::{Component, FIXED_DT, Schedule, World};

/// Width and height of the play area, in world units.
pub const BOUNDS: (f32, f32) = (320.0, 180.0);
/// Number of entities the sample spawns.
pub const ENTITY_COUNT: usize = 8;
/// Input actions the sample understands:
/// - `reverse`: flips every velocity.
/// - `spawn`: adds one box at a random spot.
/// - `despawn`: removes the box with the lowest entity index.
pub const ACTIONS: [&str; 3] = ["reverse", "spawn", "despawn"];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Position {
    pub x: f32,
    pub y: f32,
}
impl Component for Position {
    const NAME: &'static str = "Position";
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Velocity {
    pub x: f32,
    pub y: f32,
}
impl Component for Velocity {
    const NAME: &'static str = "Velocity";
}

/// Builds the sample world: `ENTITY_COUNT` entities at random positions and
/// velocities, all drawn from the world's seeded RNG.
pub fn world(seed: u64) -> World {
    world_with(seed, ENTITY_COUNT)
}

/// Like [`world`], with `count` boxes. Used by stress tests.
pub fn world_with(seed: u64, count: usize) -> World {
    let mut world = World::new(seed);
    for _ in 0..count {
        spawn_box(&mut world);
    }
    world
}

/// Spawns one box with a random position and velocity from the world's RNG.
fn spawn_box(world: &mut World) {
    let e = world.spawn();
    let pos = Position {
        x: world.rng.range_f32(0.0, BOUNDS.0),
        y: world.rng.range_f32(0.0, BOUNDS.1),
    };
    let vel = Velocity {
        x: world.rng.range_f32(-120.0, 120.0),
        y: world.rng.range_f32(-120.0, 120.0),
    };
    world.insert(e, pos);
    world.insert(e, vel);
}

/// Systems of the sample, in run order.
pub fn schedule() -> Schedule {
    let mut s = Schedule::new();
    s.add_system("actions", apply_actions)
        .add_system("integrate", integrate)
        .add_system("bounce", bounce);
    s
}

/// Runs the sample for `frames` fixed steps and returns the final world.
pub fn run(seed: u64, frames: u64) -> World {
    let mut w = world(seed);
    schedule().run_frames(&mut w, frames);
    w
}

fn apply_actions(world: &mut World) {
    for action in world.actions().to_vec() {
        match action.as_str() {
            "reverse" => {
                for e in world.entities_with::<Velocity>() {
                    let v = world
                        .get_mut::<Velocity>(e)
                        .expect("listed by entities_with");
                    v.x = -v.x;
                    v.y = -v.y;
                }
            }
            "spawn" => world.defer(spawn_box),
            "despawn" => {
                if let Some(&e) = world.entities_with::<Position>().first() {
                    world.defer_despawn(e);
                }
            }
            _ => {} // runners validate actions against ACTIONS before the run
        }
    }
}

fn integrate(world: &mut World) {
    for e in world.entities_with::<Velocity>() {
        let v = *world.get::<Velocity>(e).expect("listed by entities_with");
        if let Some(p) = world.get_mut::<Position>(e) {
            p.x += v.x * FIXED_DT;
            p.y += v.y * FIXED_DT;
        }
    }
}

fn bounce(world: &mut World) {
    for e in world.entities_with::<Position>() {
        let mut p = *world.get::<Position>(e).expect("listed by entities_with");
        let Some(v) = world.get_mut::<Velocity>(e) else {
            continue;
        };
        for (pos, vel, max) in [
            (&mut p.x, &mut v.x, BOUNDS.0),
            (&mut p.y, &mut v.y, BOUNDS.1),
        ] {
            if *pos < 0.0 {
                *pos = -*pos;
                *vel = vel.abs();
            } else if *pos > max {
                *pos = 2.0 * max - *pos;
                *vel = -vel.abs();
            }
        }
        world.insert(e, p);
    }
}
