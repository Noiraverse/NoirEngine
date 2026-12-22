//! Pong, first to 5. The left paddle is yours, the right one is the computer.
//!
//! main.scene builds the whole game from ready-made arcade pieces (Bouncer,
//! Paddle, Scorer, Counter, Clamp, Again). This file adds what is Pong's own:
//! no gravity, the computer paddle, and what a new match resets.

use noir_core::prelude::*;
use noir_physics::Gravity;
use noir_physics::arcade::{Bouncer, Counter, game_over, play_again, serve, set_count};

scene_component! {
    /// A paddle the computer moves toward the ball, no faster than `speed`.
    /// It meets each ball `aim` units off its middle, a new amount every
    /// time, so two paddles can't trade the same shot forever.
    struct Cpu { speed: f32 = 110.0, aim: f32 = 0.0, coming: bool = false }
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
    if game_over(world) && play_again(world) {
        set_count(world, "left_score", 0.0);
        set_count(world, "right_score", 0.0);
        serve(world, 120.0, -110.0, 40.0);
        for id in ["left", "right"] {
            if let Some(p) = find(world, id).and_then(|e| world.get_mut::<Position>(e)) {
                p.y = 90.0;
            }
        }
    }
    // The winner goes above the middle, so both final scores stay in place.
    let won = find(world, "left_score")
        .and_then(|e| world.get::<Counter>(e))
        .is_some_and(|c| c.value >= c.end_at);
    let banner = match (game_over(world), won) {
        (false, _) => "",
        (true, true) => "YOU WIN",
        (true, false) => "CPU WINS",
    };
    if let Some(t) = find(world, "banner").and_then(|e| world.get_mut::<Text>(e)) {
        t.text = banner.to_string();
    }
    let ball = world.entities_with::<Bouncer>().first().copied();
    let ball = ball.and_then(|b| {
        let (p, v) = (world.get::<Position>(b)?, world.get::<Velocity>(b)?);
        Some((p.y, v.x > 0.0))
    });
    for e in world.entities_with::<Cpu>() {
        let (Some((y, coming)), Some(&p), Some(mut c)) =
            (ball, world.get::<Position>(e), world.get::<Cpu>(e).cloned())
        else {
            continue;
        };
        if coming && !c.coming {
            c.aim = world.rng.range_f32(-9.0, 9.0);
        }
        c.coming = coming;
        let dy = if coming { y + c.aim } else { 90.0 } - p.y;
        // A dead zone so it doesn't jitter on the target.
        let vy = if dy.abs() < 2.0 {
            0.0
        } else {
            c.speed * dy.signum()
        };
        world.insert(e, c);
        world.insert(e, Velocity { x: 0.0, y: vy });
    }
}
