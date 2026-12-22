//! Climb: a one-screen platformer. Run and jump up the platforms to the flag.
//! The level is data in main.scene: `Solid` boxes stop you, `Spike` boxes
//! send you back to the start, touching the `Goal` wins. Jumps forgive a
//! late press (coyote time) and an early one (jump buffer).

use noir_core::prelude::*;
use noir_physics::arcade::{count, play_again, set_count};

scene_component! {
    /// The player. Speeds are in units per second.
    struct Hero { run: f32 = 90.0, jump: f32 = 230.0, gravity: f32 = 620.0,
                  vx: f32 = 0.0, vy: f32 = 0.0, grounded: u32 = 0, buffered: u32 = 0,
                  won: bool = false }
}
scene_component! { struct Solid {} }
scene_component! { struct Spike {} }
scene_component! { struct Goal {} }

const START: Position = Position { x: 20.0, y: 160.0 };
/// Frames a jump still works after leaving a ledge, or before landing.
const GRACE: u32 = 6;

fn main() -> std::process::ExitCode {
    noir_cli::GameDef::new()
        .scene(concat!(env!("CARGO_MANIFEST_DIR"), "/main.scene"))
        .component::<Hero>()
        .component::<Solid>()
        .component::<Spike>()
        .component::<Goal>()
        .system("climb", climb)
        .run()
}

fn climb(world: &mut World) {
    let Some(me) = find(world, "player") else {
        return;
    };
    let (Some(mut h), Some(&(mut p)), Some(&size)) = (
        world.get::<Hero>(me).cloned(),
        world.get::<Position>(me),
        world.get::<Sprite>(me),
    ) else {
        return;
    };
    if h.won {
        if play_again(world) {
            (h.won, h.vx, h.vy) = (false, 0.0, 0.0);
            world.insert(me, h);
            world.insert(me, START);
            set_count(world, "deaths", 0.0);
            set_text(world, "banner", "");
        }
        return;
    }
    let input = world.resource::<Input>().cloned().unwrap_or_default();
    let dir = input.held("right") as i32 as f32 - input.held("left") as i32 as f32;
    h.buffered = if input.pressed("jump") {
        GRACE
    } else {
        h.buffered.saturating_sub(1)
    };
    let hold = input.held("jump");

    h.vx = dir * h.run;
    h.vy = (h.vy + h.gravity / 60.0).min(400.0);
    if h.buffered > 0 && h.grounded > 0 {
        (h.vy, h.buffered, h.grounded) = (-h.jump, 0, 0);
        play(world, "jump", 0.3, 0.0);
    }
    if !hold && h.vy < -80.0 {
        h.vy = -80.0; // a short tap makes a short hop
    }

    // Move one axis at a time and push back out of any solid box.
    let solids = boxes::<Solid>(world);
    p.x = (p.x + h.vx / 60.0).clamp(size.w / 2.0, 320.0 - size.w / 2.0);
    for b in &solids {
        if overlap(p, size, b) {
            p.x = if p.x < b.0.x {
                b.0.x - (b.1.w + size.w) / 2.0
            } else {
                b.0.x + (b.1.w + size.w) / 2.0
            };
        }
    }
    p.y += h.vy / 60.0;
    h.grounded = h.grounded.saturating_sub(1);
    for b in &solids {
        if overlap(p, size, b) {
            if h.vy > 0.0 {
                p.y = b.0.y - (b.1.h + size.h) / 2.0;
                h.grounded = GRACE;
            } else {
                p.y = b.0.y + (b.1.h + size.h) / 2.0;
            }
            h.vy = 0.0;
        }
    }

    let hurt = p.y > 190.0 || boxes::<Spike>(world).iter().any(|b| overlap(p, size, b));
    if hurt {
        play(world, "hit", 0.5, 0.0);
        count(world, "deaths", 1.0);
        (p, h.vx, h.vy) = (START, 0.0, 0.0);
    } else if boxes::<Goal>(world).iter().any(|b| overlap(p, size, b)) {
        play(world, "coin", 0.6, 0.0);
        h.won = true;
        set_text(world, "banner", "YOU MADE IT");
    }
    world.insert(me, p);
    world.insert(me, h);
}

/// Position and size of every entity tagged `T`.
fn boxes<T: Component>(world: &World) -> Vec<(Position, Sprite)> {
    world
        .entities_with::<T>()
        .into_iter()
        .filter_map(|e| Some((*world.get::<Position>(e)?, *world.get::<Sprite>(e)?)))
        .collect()
}

fn overlap(p: Position, s: Sprite, b: &(Position, Sprite)) -> bool {
    // 0.01 of slack so a box resting exactly on another does not count.
    (p.x - b.0.x).abs() < (s.w + b.1.w) / 2.0 - 0.01
        && (p.y - b.0.y).abs() < (s.h + b.1.h) / 2.0 - 0.01
}
