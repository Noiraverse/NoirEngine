//! Swarm: a wave of 40 aliens marches side to side and steps down at each
//! edge. Shoot them all before they land; their bombs cost a life. One shot
//! on screen at a time. After the game ends, fire starts a new one.

use noir_core::prelude::*;
use noir_physics::arcade::{clear, count, play_again, set_count, stop};

scene_component! {
    /// The wave's march: direction, speed and how often it bombs.
    struct Swarm { dir: f32 = 1.0, speed: f32 = 12.0, step: f32 = 6.0,
                   bomb_every: u32 = 45, over: bool = false, spawned: bool = false }
}
scene_component! {
    struct Alien { points: f32 = 10.0 }
}
scene_component! {
    /// A shot: the player's goes up, a bomb comes down.
    struct Shot { up: bool = true }
}

const COLORS: [[u8; 4]; 4] = [
    [0xe0, 0x6c, 0x9f, 255],
    [0xe0, 0xa0, 0x50, 255],
    [0x9f, 0xd3, 0x56, 255],
    [0x5a, 0xb8, 0xe0, 255],
];

fn main() -> std::process::ExitCode {
    noir_cli::GameDef::new()
        .scene(concat!(env!("CARGO_MANIFEST_DIR"), "/main.scene"))
        .component::<Swarm>()
        .component::<Alien>()
        .component::<Shot>()
        .system("swarm", swarm)
        .run()
}

fn swarm(world: &mut World) {
    let (Some(sw), Some(ship)) = (find(world, "swarm"), find(world, "ship")) else {
        return;
    };
    let (Some(mut s), Some(&ship_pos)) =
        (world.get::<Swarm>(sw).cloned(), world.get::<Position>(ship))
    else {
        return;
    };
    let fire = world.resource::<Input>().is_some_and(|i| i.pressed("fire"));
    if s.over {
        world.insert(ship, Velocity { x: 0.0, y: 0.0 });
        if play_again(world) {
            // The scene's speed and bombing stay; only the round starts over.
            (s.dir, s.over, s.spawned) = (1.0, false, false);
            clear::<Alien>(world);
            clear::<Shot>(world);
            set_count(world, "score", 0.0);
            set_count(world, "lives", 3.0);
            set_text(world, "banner", "");
            world.insert(sw, s);
        }
        return;
    }
    if !s.spawned {
        spawn_wave(world);
        s.spawned = true;
    }
    let mut aliens = world.entities_with::<Alien>();
    aliens.retain(|&e| world.get::<Position>(e).is_some());
    if aliens.is_empty() {
        end(world, sw, s, "WAVE CLEAR");
        return;
    }

    // March: flip and step down when the wave reaches an edge.
    let xs: Vec<Position> = aliens
        .iter()
        .filter_map(|&e| world.get::<Position>(e).copied())
        .collect();
    let edge = xs
        .iter()
        .any(|p| (s.dir > 0.0 && p.x > 308.0) || (s.dir < 0.0 && p.x < 12.0));
    let speed = s.speed + (40 - aliens.len()) as f32 * 1.5;
    if edge {
        s.dir = -s.dir;
    }
    let (vx, dy) = (s.dir * speed, if edge { s.step } else { 0.0 });
    for &e in &aliens {
        if let Some(p) = world.get_mut::<Position>(e) {
            p.y += dy;
        }
        world.insert(e, Velocity { x: vx, y: 0.0 });
    }

    let shots = world.entities_with::<Shot>();
    if fire && !world.query::<Shot>().iter().any(|(_, s)| s.up) {
        spawn_shot(world, ship_pos.x, ship_pos.y - 6.0, true);
        play(world, "blip", 0.3, 0.0);
    }
    // The lowest alien in a random column drops a bomb.
    if world.frame().is_multiple_of(s.bomb_every as u64) {
        let pick = xs[world.rng.next_u32() as usize % xs.len()].x;
        let low = xs
            .iter()
            .filter(|p| (p.x - pick).abs() < 4.0)
            .map(|p| p.y)
            .fold(0.0, f32::max);
        spawn_shot(world, pick, low + 6.0, false);
    }

    for e in shots {
        let (Some(&q), Some(&Shot { up })) = (world.get::<Position>(e), world.get::<Shot>(e))
        else {
            continue;
        };
        if !(0.0..180.0).contains(&q.y) {
            world.despawn(e);
        } else if up {
            let hit = aliens
                .iter()
                .zip(&xs)
                .find(|(_, p)| (p.x - q.x).abs() < 8.0 && (p.y - q.y).abs() < 6.0);
            if let Some((&a, _)) = hit {
                let points = world.get::<Alien>(a).map_or(0.0, |a| a.points);
                world.despawn(a);
                world.despawn(e);
                count(world, "score", points);
                play(world, "hit", 0.4, 0.0);
            }
        } else if (q.x - ship_pos.x).abs() < 9.0 && (q.y - ship_pos.y).abs() < 5.0 {
            world.despawn(e);
            play(world, "explosion", 0.5, 0.0);
            if count(world, "lives", -1.0) <= Some(0.0) {
                end(world, sw, s.clone(), "GAME OVER");
                return;
            }
        }
    }
    if xs.iter().any(|p| p.y > 160.0) {
        end(world, sw, s, "GAME OVER");
        return;
    }
    world.insert(sw, s);
}

/// Stops everything and shows `text`.
fn end(world: &mut World, sw: Entity, mut s: Swarm, text: &str) {
    s.over = true;
    world.insert(sw, s);
    stop(world, "banner", text);
}

/// Four rows of ten; the top rows are worth more.
fn spawn_wave(world: &mut World) {
    for (row, color) in COLORS.iter().enumerate() {
        for col in 0..10 {
            let e = world.spawn();
            world.insert(
                e,
                Position {
                    x: 40.0 + col as f32 * 22.0,
                    y: 30.0 + row as f32 * 14.0,
                },
            );
            world.insert(e, Velocity { x: 0.0, y: 0.0 });
            world.insert(
                e,
                Sprite {
                    w: 12.0,
                    h: 8.0,
                    color: *color,
                },
            );
            world.insert(
                e,
                Alien {
                    points: (40 - row * 10) as f32,
                },
            );
        }
    }
}

fn spawn_shot(world: &mut World, x: f32, y: f32, up: bool) {
    let e = world.spawn();
    world.insert(e, Position { x, y });
    world.insert(
        e,
        Velocity {
            x: 0.0,
            y: if up { -260.0 } else { 90.0 },
        },
    );
    let color = if up {
        [0xff, 0xff, 0xff, 255]
    } else {
        [0xff, 0x60, 0x60, 255]
    };
    world.insert(
        e,
        Sprite {
            w: 2.0,
            h: 6.0,
            color,
        },
    );
    world.insert(e, Shot { up });
}
