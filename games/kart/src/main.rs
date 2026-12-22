//! Loop: a kart racer. Drive three laps of a square track, passing its four
//! gates in order. The track is data in main.scene: `Gate` entities with an
//! `order`, the last of which is the finish line. Off the road (more than
//! `ROAD` from the centerline square) the kart slows to a crawl.

use noir_core::prelude::*;
use noir_core::space::{Orbit, Transform};
use noir_physics::arcade::count;

scene_component! {
    /// The player's kart. Speeds in units per second, `steer` in degrees per second.
    struct Kart { top: f32 = 12.0, grass: f32 = 4.0, accel: f32 = 10.0, steer: f32 = 140.0,
                  speed: f32 = 0.0, next: u32 = 0, laps: u32 = 0, done: bool = false }
}
scene_component! { struct Gate { order: u32 = 0 } }

const LAPS: u32 = 3;
/// Half the side of the centerline square, and half the road's width.
const TRACK: f32 = 16.0;
const ROAD: f32 = 2.0;
/// How close to a gate's center counts as passing it.
const GATE: f32 = 3.0;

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
    let mut k = world.get::<Kart>(me).cloned().unwrap();
    let mut t = *world.get::<Transform>(me).unwrap();
    let input = world.resource::<Input>().unwrap();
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
    t.x = (t.x - math::sin(yaw) * k.speed * dt).clamp(-30.0, 30.0);
    t.z = (t.z - math::cos(yaw) * k.speed * dt).clamp(-30.0, 30.0);

    let gate = world
        .entities_with::<Gate>()
        .into_iter()
        .filter(|&g| world.get::<Gate>(g).unwrap().order == k.next)
        .find_map(|g| world.get::<Transform>(g).copied());
    if let Some(g) = gate
        && !k.done
        && math::hypot(g.x - t.x, g.z - t.z) < GATE
    {
        let gates = world.entities_with::<Gate>().len() as u32;
        k.next = (k.next + 1) % gates;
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
    if let Some(o) = world.get_mut::<Orbit>(find(world, "camera").unwrap()) {
        o.yaw = t.yaw;
    }
    world.insert(me, t);
    world.insert(me, k);
}
