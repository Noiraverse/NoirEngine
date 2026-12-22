//! Loop: a kart racer. Drive three laps of a square track, passing its four
//! gates in order. The track is data in main.scene: `Gate` entities with an
//! `order`, the last of which is the finish line. Off the road (more than
//! `ROAD` from the centerline square) the kart slows to a crawl, and past
//! `EDGE` it goes back to the last gate it passed.

use noir_core::prelude::*;
use noir_core::space::{Orbit, Transform};
use noir_physics::arcade::{count, play_again, set_count};

scene_component! {
    /// The player's kart. Speeds in units per second, `steer` in degrees per second.
    struct Kart { top: f32 = 12.0, grass: f32 = 4.0, accel: f32 = 10.0, steer: f32 = 140.0,
                  speed: f32 = 0.0, next: u32 = 0, laps: u32 = 0, done: bool = false }
}
scene_component! { struct Gate { order: u32 = 0 } }

const LAPS: u32 = 3;
/// Where a race starts: x, z and yaw.
const START: (f32, f32, f32) = (-6.0, 16.0, -90.0);
/// Half the side of the centerline square, and half the road's width.
const TRACK: f32 = 16.0;
const ROAD: f32 = 2.0;
/// How close to a gate's center counts as passing it.
const GATE: f32 = 3.0;
/// How far from the middle the kart may stray before it is put back.
const EDGE: f32 = 30.0;

fn main() -> std::process::ExitCode {
    noir_cli::GameDef::new()
        .scene(concat!(env!("CARGO_MANIFEST_DIR"), "/main.scene"))
        .component::<Kart>()
        .component::<Gate>()
        .system("drive", drive)
        .run()
}

fn drive(world: &mut World) {
    let Some(me) = find(world, "kart") else {
        return;
    };
    let (Some(mut k), Some(&(mut t))) =
        (world.get::<Kart>(me).cloned(), world.get::<Transform>(me))
    else {
        return;
    };
    let mut gates: Vec<(u32, Transform)> = world
        .query::<Gate>()
        .into_iter()
        .filter_map(|(e, g)| Some((g.order, *world.get::<Transform>(e)?)))
        .collect();
    gates.sort_by_key(|g| g.0);
    if k.done && play_again(world) {
        (k.done, k.laps, k.next, k.speed) = (false, 0, 0, 0.0);
        (t.x, t.z, t.yaw) = START;
        set_count(world, "laps", 0.0);
        set_text(world, "banner", "");
    }
    let input = world.resource::<Input>().cloned().unwrap_or_default();
    let axis = |a: &str, b: &str| input.held(a) as i32 as f32 - input.held(b) as i32 as f32;
    let (gas, turn) = if k.done {
        (0.0, 0.0)
    } else {
        (axis("gas", "brake"), axis("left", "right"))
    };
    let dt = 1.0 / 60.0;

    // Ring distance from the centerline square: 0 on it, ROAD at the road's edge.
    let off = (t.x.abs().max(t.z.abs()) - TRACK).abs();
    let top = if off > ROAD { k.grass } else { k.top };
    k.speed += gas * k.accel * dt;
    k.speed -= k.speed * 0.6 * dt; // rolling drag
    k.speed = k.speed.clamp(-top / 2.0, top);
    // Steering bites in as the kart gets going, and flips in reverse.
    t.yaw += turn * k.steer * dt * (k.speed / 4.0).clamp(-1.0, 1.0);
    let yaw = t.yaw.to_radians();
    t.x -= math::sin(yaw) * k.speed * dt;
    t.z -= math::cos(yaw) * k.speed * dt;
    // Far off the track: back to the last gate, facing along the road.
    let last = (k.next as usize + gates.len()).wrapping_sub(1) % gates.len().max(1);
    if t.x.abs().max(t.z.abs()) > EDGE
        && let Some((_, g)) = gates.get(last)
    {
        (t.x, t.z, k.speed) = (g.x, g.z, 0.0);
        t.yaw = math::atan2(-g.z, g.x).to_degrees();
        play(world, "hit", 0.4, 0.0);
    }

    if let Some((_, g)) = gates.iter().find(|g| g.0 == k.next)
        && !k.done
        && math::hypot(g.x - t.x, g.z - t.z) < GATE
    {
        k.next = (k.next + 1) % gates.len() as u32;
        if k.next == 0 {
            k.laps += 1;
            count(world, "laps", 1.0);
            play(world, "coin", 0.6, 0.0);
            if k.laps == LAPS {
                k.done = true;
                set_text(world, "banner", "FINISH");
            }
        }
    }
    // The chase camera sits behind the kart.
    if let Some(o) = find(world, "camera").and_then(|c| world.get_mut::<Orbit>(c)) {
        o.yaw = t.yaw;
    }
    world.insert(me, t);
    world.insert(me, k);
}
