//! Pong, first to 5. The left paddle is yours, the right one is the computer.
//!
//! main.scene builds the whole game from ready-made arcade pieces (Bouncer,
//! Paddle, Scorer, Counter, Clamp). This file adds the two things that are
//! Pong's own: no gravity, and the computer paddle.

use noir_core::prelude::*;
use noir_physics::Gravity;
use noir_physics::arcade::Bouncer;

scene_component! {
    /// A paddle the computer moves toward the ball, no faster than `speed`.
    struct Cpu { speed: f32 = 110.0 }
}

fn main() -> std::process::ExitCode {
    noir_cli::GameDef::new()
        .scene(concat!(env!("CARGO_MANIFEST_DIR"), "/main.scene"))
        .component::<Cpu>()
        .system("cpu", cpu)
        .run()
}

/// Follows the ball while it comes this way, and drifts to the middle
/// otherwise. Runs before Clamp, which keeps it on screen.
fn cpu(world: &mut World) {
    world.insert_resource(Gravity([0.0, 0.0]));
    let ball = world.entities_with::<Bouncer>().first().copied();
    let target = ball.and_then(|b| {
        let (p, v) = (world.get::<Position>(b)?, world.get::<Velocity>(b)?);
        Some(if v.x > 0.0 { p.y } else { 90.0 })
    });
    for e in world.entities_with::<Cpu>() {
        let (Some(t), Some(p)) = (target, world.get::<Position>(e)) else {
            continue;
        };
        let speed = world.get::<Cpu>(e).map_or(0.0, |c| c.speed);
        let dy = t - p.y;
        // A dead zone so it doesn't jitter on the target.
        let vy = if dy.abs() < 2.0 {
            0.0
        } else {
            speed * dy.signum()
        };
        world.insert(e, Velocity { x: 0.0, y: vy });
    }
}
