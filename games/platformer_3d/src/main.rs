//! Block Hop: a 3D platformer. Hop across floating blocks to the gold one.
//! The level is data in main.scene: every `Block` is a solid cube of side
//! `scale`, and landing on the `Goal` block wins. Falling sends you back to
//! the start. Jumps forgive a late press (coyote time) and an early one
//! (jump buffer), as in the 2D platformer.

use noir_core::prelude::*;
use noir_core::space::{Orbit, Transform};
use noir_physics::arcade::{count, play_again, set_count};

scene_component! {
    /// The player. Speeds are in units per second; the ball is `scale` across.
    struct Hopper { run: f32 = 4.5, jump: f32 = 7.0, gravity: f32 = 20.0,
                    vy: f32 = 0.0, grounded: u32 = 0, buffered: u32 = 0, won: bool = false }
}
scene_component! { struct Block {} }
scene_component! { struct Goal {} }

/// Where a fall puts you back.
const START: [f32; 3] = [0.0, 0.3, 0.0];
/// Frames a jump still works after leaving a ledge, or before landing.
const GRACE: u32 = 6;

fn main() -> std::process::ExitCode {
    noir_cli::GameDef::new()
        .scene(concat!(env!("CARGO_MANIFEST_DIR"), "/main.scene"))
        .component::<Hopper>()
        .component::<Block>()
        .component::<Goal>()
        .system("hop", hop)
        .run()
}

fn hop(world: &mut World) {
    let Some(me) = find(world, "player") else {
        return;
    };
    let (Some(mut h), Some(&t)) = (world.get::<Hopper>(me).cloned(), world.get::<Transform>(me))
    else {
        return;
    };
    if h.won {
        if play_again(world) {
            (h.won, h.vy) = (false, 0.0);
            world.insert(me, h);
            let [x, y, z] = START;
            world.insert(me, Transform { x, y, z, ..t });
            set_count(world, "falls", 0.0);
            set_text(world, "banner", "");
        }
        return;
    }
    let input = world.resource::<Input>().cloned().unwrap_or_default();
    let axis = |a: &str, b: &str| input.held(a) as i32 as f32 - input.held(b) as i32 as f32;
    // Up is away from the camera, whichever way it is turned, and a diagonal
    // is no faster than a straight line.
    let (side, back) = (axis("right", "left"), axis("down", "up"));
    let long = math::hypot(side, back).max(1.0);
    let yaw = world
        .query::<Orbit>()
        .first()
        .map_or(0.0, |(_, o)| o.yaw.to_radians());
    let (sin, cos) = (math::sin(yaw), math::cos(yaw));
    let dx = (side * cos + back * sin) / long;
    let dz = (back * cos - side * sin) / long;
    h.buffered = if input.pressed("jump") {
        GRACE
    } else {
        h.buffered.saturating_sub(1)
    };
    let hold = input.held("jump");

    h.vy = (h.vy - h.gravity / 60.0).max(-30.0);
    if h.buffered > 0 && h.grounded > 0 {
        (h.vy, h.buffered, h.grounded) = (h.jump, 0, 0);
        play(world, "jump", 0.3, 0.0);
    }
    if !hold && h.vy > 3.0 {
        h.vy = 3.0; // a short tap makes a short hop
    }

    // Move one axis at a time and push back out of any block.
    let r = t.scale / 2.0;
    let blocks = cubes::<Block>(world);
    let mut p = [t.x, t.y, t.z];
    let step = [dx * h.run / 60.0, h.vy / 60.0, dz * h.run / 60.0];
    h.grounded = h.grounded.saturating_sub(1);
    for axis in [0, 2, 1] {
        p[axis] += step[axis];
        for b in &blocks {
            if overlap(p, r, b) {
                let half = b.1 / 2.0 + r;
                p[axis] = if p[axis] < b.0[axis] {
                    b.0[axis] - half
                } else {
                    b.0[axis] + half
                };
                if axis == 1 {
                    if h.vy < 0.0 {
                        h.grounded = GRACE;
                    }
                    h.vy = 0.0;
                }
            }
        }
    }

    if p[1] < -12.0 {
        play(world, "hit", 0.5, 0.0);
        count(world, "falls", 1.0);
        (p, h.vy) = (START, 0.0);
    } else if h.grounded == GRACE
        && cubes::<Goal>(world)
            .iter()
            .any(|b| (p[1] - r - (b.0[1] + b.1 / 2.0)).abs() < 0.01 && on_top(p, b))
    {
        play(world, "coin", 0.6, 0.0);
        h.won = true;
        set_text(world, "banner", "YOU MADE IT");
    }
    world.insert(
        me,
        Transform {
            x: p[0],
            y: p[1],
            z: p[2],
            ..t
        },
    );
    world.insert(me, h);
}

/// Center and side of every cube tagged `T`.
fn cubes<T: Component>(world: &World) -> Vec<([f32; 3], f32)> {
    world
        .entities_with::<T>()
        .into_iter()
        .filter_map(|e| {
            let t = world.get::<Transform>(e)?;
            Some(([t.x, t.y, t.z], t.scale))
        })
        .collect()
}

/// Whether a box of half-size `r` at `p` overlaps cube `b`. 0.01 of slack
/// so resting exactly on a block doesn't count.
fn overlap(p: [f32; 3], r: f32, b: &([f32; 3], f32)) -> bool {
    (0..3).all(|i| (p[i] - b.0[i]).abs() < b.1 / 2.0 + r - 0.01)
}

/// Whether `p` is over cube `b`'s top face.
fn on_top(p: [f32; 3], b: &([f32; 3], f32)) -> bool {
    (p[0] - b.0[0]).abs() < b.1 / 2.0 && (p[2] - b.0[2]).abs() < b.1 / 2.0
}
