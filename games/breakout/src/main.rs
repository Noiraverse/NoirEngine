//! Breakout: clear all 60 bricks with 3 lives.
//!
//! main.scene builds the game from ready-made arcade pieces. This file adds
//! no gravity and the wall of bricks.

use noir_core::prelude::*;
use noir_physics::arcade::Scorer;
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

/// On the first frame: no gravity, and 6 rows of 10 bricks.
fn bricks(world: &mut World) {
    world.insert_resource(Gravity([0.0, 0.0]));
    if world.frame() != 0 {
        return;
    }
    for (row, color) in ROWS.iter().enumerate() {
        for col in 0..10 {
            let e = world.spawn();
            let (w, h) = (28.0, 8.0);
            world.insert(
                e,
                Position {
                    x: 25.0 + col as f32 * 30.0,
                    y: 30.0 + row as f32 * 10.0,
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
