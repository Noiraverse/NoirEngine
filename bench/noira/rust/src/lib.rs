//! The benchmark's two games in Rust, once as a careful programmer would write
//! them from the engine's docs ([`plain`]) and once tuned for speed ([`tuned`]).
//! Both do exactly what the `main.noira` next to the scene does, so all three
//! end in the same state.

use noir_core::prelude::*;

pub mod plain;
pub mod tuned;

scene_component! {
    /// Walks toward the player. A shot that comes near takes 1 `hp` a frame.
    pub struct Enemy { speed: f32 = 30.0, hp: f32 = 3.0 }
}
scene_component! {
    /// Disappears after `life` frames.
    pub struct Shot { life: f32 = 60.0 }
}

/// How near a shot has to be to hurt an enemy.
pub const REACH: f32 = 8.0;

/// Starts the game with `system` as its rules. `NAME.scene` is a copy of the
/// Noira game's scene, because a folder with a `main.noira` plays by that.
pub fn play(name: &str, system: fn(&mut World)) -> std::process::ExitCode {
    let scene = format!("{}/{name}.scene", env!("CARGO_MANIFEST_DIR"));
    noir_cli::GameDef::new()
        .scene(scene)
        .component::<Enemy>()
        .component::<Shot>()
        .system("rules", system)
        .run()
}

/// A thing at a random place in a world `w` by `h`.
fn at_random(world: &mut World, w: f32, h: f32) -> Entity {
    let x = world.rng.range_f32(0.0, w);
    let y = world.rng.range_f32(0.0, h);
    let e = world.spawn();
    world.insert(e, Position { x, y });
    e
}

fn square(size: f32, color: [u8; 3]) -> Sprite {
    let [r, g, b] = color;
    Sprite {
        w: size,
        h: size,
        color: [r, g, b, 255],
    }
}

pub fn spawn_enemy(world: &mut World) {
    let e = at_random(world, 1600.0, 900.0);
    let speed = world.rng.range_f32(10.0, 40.0);
    let hp = world.rng.range_f32(20.0, 60.0);
    world.insert(e, Velocity { x: 0.0, y: 0.0 });
    world.insert(e, square(4.0, [0xff, 0x60, 0x60]));
    world.insert(e, Enemy { speed, hp });
}

pub fn spawn_shot(world: &mut World, life: f32) {
    let e = at_random(world, 1600.0, 900.0);
    let x = world.rng.range_f32(-200.0, 200.0);
    let y = world.rng.range_f32(-200.0, 200.0);
    world.insert(e, Velocity { x, y });
    world.insert(e, square(2.0, [0xff, 0xe0, 0x8a]));
    world.insert(e, Shot { life });
}

/// The first frame of the chase.
pub fn start_chase(world: &mut World) {
    for _ in 0..10_000 {
        let e = at_random(world, 320.0, 180.0);
        let speed = world.rng.range_f32(10.0, 40.0);
        world.insert(e, Velocity { x: 0.0, y: 0.0 });
        world.insert(e, square(1.0, [0xff, 0x60, 0x60]));
        world.insert(e, Enemy { speed, hp: 3.0 });
    }
}

/// The first frame of the horde.
pub fn start_horde(world: &mut World) {
    for _ in 0..10_000 {
        spawn_enemy(world);
    }
    for _ in 0..2_500 {
        let life = world.rng.range_f32(1.0, 60.0);
        spawn_shot(world, life);
    }
}

/// Where the player is.
pub fn player(world: &World) -> Position {
    let e = find(world, "player").expect("the scene has a player");
    *world.get::<Position>(e).expect("the player has a Position")
}
