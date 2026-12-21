//! Crossing: hop across four lanes of traffic and a river of logs to reach
//! the top. Three frogs home wins; a car, the water or drifting off screen
//! costs a life. After the game ends, any hop starts a new one.

use noir_core::prelude::*;
use noir_physics::arcade::{count, set_count};

scene_component! {
    /// A lane of cars (or logs, with `river`) spaced `gap` apart. The lane's
    /// own Sprite is the look of each one.
    struct Lane { speed: f32 = 30.0, gap: f32 = 100.0, river: bool = false }
}
scene_component! {
    struct Frog { over: bool = false }
}
scene_component! {
    /// One car or log; it wraps around after `span` units.
    struct Mover { span: f32 = 360.0, river: bool = false }
}

const START: Position = Position { x: 160.0, y: 170.0 };
const HOP: f32 = 14.0;

fn main() -> std::process::ExitCode {
    noir_cli::GameDef::new()
        .scene(concat!(env!("CARGO_MANIFEST_DIR"), "/main.scene"))
        .component::<Lane>()
        .component::<Frog>()
        .component::<Mover>()
        .system("crossing", crossing)
        .run()
}

fn crossing(world: &mut World) {
    if world.frame() == 0 {
        spawn_lanes(world);
    }
    let Some(frog) = find(world, "frog") else {
        return;
    };
    let input = world.resource::<Input>().unwrap();
    let hop = [
        ("up", 0.0, -HOP),
        ("down", 0.0, HOP),
        ("left", -HOP, 0.0),
        ("right", HOP, 0.0),
    ]
    .into_iter()
    .find(|(a, ..)| input.pressed(a));
    if world.get::<Frog>(frog).unwrap().over {
        if hop.is_some() {
            world.insert(frog, Frog { over: false });
            set_count(world, "home", 0.0);
            set_count(world, "lives", 3.0);
            set_text(world, "banner", "");
        }
        return;
    }

    // Cars and logs wrap around; the frog hops, and rides whatever log it is on.
    let movers = world.entities_with::<Mover>();
    for &e in &movers {
        let (m, v) = (
            world.get::<Mover>(e).cloned().unwrap(),
            world.get::<Velocity>(e).unwrap().x,
        );
        let p = world.get_mut::<Position>(e).unwrap();
        if v > 0.0 && p.x > 340.0 {
            p.x -= m.span;
        } else if v < 0.0 && p.x < -20.0 {
            p.x += m.span;
        }
    }
    let mut p = *world.get::<Position>(frog).unwrap();
    if let Some((_, dx, dy)) = hop {
        p.x += dx;
        p.y = (p.y + dy).min(START.y);
        play(world, "jump", 0.2, 0.0);
    }
    let mut ride = 0.0;
    let mut dead = !(0.0..=320.0).contains(&p.x);
    let in_river = (50.0..95.0).contains(&p.y);
    let mut on_log = false;
    for &e in &movers {
        let (q, s, m) = (
            *world.get::<Position>(e).unwrap(),
            *world.get::<Sprite>(e).unwrap(),
            world.get::<Mover>(e).cloned().unwrap(),
        );
        if (q.y - p.y).abs() > 4.0 {
            continue;
        }
        let over = (q.x - p.x).abs() < (s.w + 10.0) / 2.0 - if m.river { 6.0 } else { 0.0 };
        if m.river && over {
            on_log = true;
            ride = world.get::<Velocity>(e).unwrap().x;
        }
        dead |= !m.river && over;
    }
    dead |= in_river && !on_log;
    world.insert(frog, Velocity { x: ride, y: 0.0 });
    world.insert(frog, p);

    if dead {
        play(world, "explosion", 0.5, 0.0);
        world.insert(frog, START);
        if count(world, "lives", -1.0) <= Some(0.0) {
            end(world, frog, "GAME OVER");
        }
    } else if p.y <= 44.0 {
        play(world, "coin", 0.5, 0.0);
        world.insert(frog, START);
        if count(world, "home", 1.0) >= Some(3.0) {
            end(world, frog, "YOU WIN");
        }
    }
}

fn end(world: &mut World, frog: Entity, text: &str) {
    world.insert(frog, Frog { over: true });
    world.insert(frog, Velocity { x: 0.0, y: 0.0 });
    set_text(world, "banner", text);
}

/// Fills each lane with cars or logs, evenly spaced across the screen and a
/// little beyond, so the wrap is seamless.
fn spawn_lanes(world: &mut World) {
    for lane in world.entities_with::<Lane>() {
        let l = world.get::<Lane>(lane).cloned().unwrap();
        let (y, look) = (
            world.get::<Position>(lane).unwrap().y,
            *world.get::<Sprite>(lane).unwrap(),
        );
        let n = (360.0 / l.gap).ceil() as usize;
        for i in 0..n {
            let e = world.spawn();
            world.insert(
                e,
                Position {
                    x: -20.0 + i as f32 * l.gap,
                    y,
                },
            );
            world.insert(e, Velocity { x: l.speed, y: 0.0 });
            world.insert(e, look);
            world.insert(
                e,
                Mover {
                    span: n as f32 * l.gap,
                    river: l.river,
                },
            );
        }
    }
}
