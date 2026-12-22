//! Breakout: clear all 60 bricks with 3 lives.
//!
//! main.scene builds the game from ready-made arcade pieces. This file adds
//! no gravity, the wall of bricks, and what a new game resets.

use noir_core::prelude::*;
use noir_physics::arcade::{Scorer, game_over, play_again, serve, set_count};
use noir_physics::{Body, BodyKind, Collider, Gravity, Shape};

const ROWS: [[u8; 4]; 6] = [
    [0xd9, 0x4f, 0x4f, 255],
    [0xe0, 0x8a, 0x3c, 255],
    [0xe6, 0xc2, 0x3e, 255],
    [0x6c, 0xbf, 0x5a, 255],
    [0x4a, 0x9c, 0xd6, 255],
    [0x8e, 0x6c, 0xd6, 255],
];

fn main() -> std::process::ExitCode {
    noir_cli::GameDef::new()
        .scene(concat!(env!("CARGO_MANIFEST_DIR"), "/main.scene"))
        .system("bricks", bricks)
        .run()
}

/// No gravity, a wall on the first frame, and a new one for each new game.
fn bricks(world: &mut World) {
    world.insert_resource(Gravity([0.0, 0.0]));
    if world.frame() == 0 {
        wall(world);
    }
    if game_over(world) && play_again(world) {
        for (e, s) in world
            .query::<Scorer>()
            .into_iter()
            .map(|(e, s)| (e, s.despawn))
            .collect::<Vec<_>>()
        {
            if s {
                world.despawn(e);
            }
        }
        wall(world);
        set_count(world, "score", 0.0);
        set_count(world, "lives", 3.0);
        serve(world, 150.0, 60.0, -130.0);
        if let Some(p) = find(world, "paddle").and_then(|e| world.get_mut::<Position>(e)) {
            p.x = 160.0;
        }
    }
}

/// 6 rows of 10 bricks.
fn wall(world: &mut World) {
    for (row, color) in ROWS.iter().enumerate() {
        for col in 0..10 {
            let e = world.spawn();
            let (w, h) = (28.0, 8.0);
            world.insert(
                e,
                Position {
                    x: 25.0 + col as f32 * 30.0,
                    y: 40.0 + row as f32 * 10.0,
                },
            );
            world.insert(
                e,
                Sprite {
                    w,
                    h,
                    color: *color,
                },
            );
            world.insert(
                e,
                Body {
                    kind: BodyKind::Fixed,
                    fixed_rotation: false,
                },
            );
            world.insert(
                e,
                Collider {
                    shape: Shape::Box { w, h },
                    restitution: 0.0,
                    friction: 0.0,
                    density: 1.0,
                    sensor: false,
                },
            );
            world.insert(
                e,
                Scorer {
                    counter: "score".into(),
                    despawn: true,
                    ..Default::default()
                },
            );
        }
    }
}
