//! Flappy: flap through the gaps between pipes. Hitting a pipe, the ground
//! or the sky ends the run. The first flap starts a run, and the next one
//! after a crash starts again.

use noir_core::prelude::*;
use noir_physics::arcade::Counter;

scene_component! {
    /// The bird. Pipes spawn every `every` frames and slide left at `speed`.
    struct Flap { impulse: f32 = 170.0, gravity: f32 = 600.0, gap: f32 = 60.0,
                  every: u32 = 90, speed: f32 = 70.0, dead: bool = false }
}
scene_component! {
    /// One pipe half. `gap_y` is the gap's center; the top half scores once passed.
    struct Pipe { gap_y: f32 = 90.0, passed: bool = false }
}

fn main() -> std::process::ExitCode {
    noir_cli::GameDef::new()
        .scene(concat!(env!("CARGO_MANIFEST_DIR"), "/main.scene"))
        .component::<Flap>()
        .component::<Pipe>()
        .system("flappy", flappy)
        .run()
}

fn flappy(world: &mut World) {
    let Some(bird) = find(world, "bird") else {
        return;
    };
    let mut f = world.get::<Flap>(bird).cloned().unwrap();
    let flapped = world.resource::<Input>().is_some_and(|i| i.pressed("flap"));
    if f.dead {
        if flapped {
            restart(world, bird);
        }
        return;
    }
    let mut p = *world.get::<Position>(bird).unwrap();
    let mut v = *world.get::<Velocity>(bird).unwrap();
    v.y = if flapped {
        -f.impulse
    } else {
        v.y + f.gravity / 60.0
    };
    world.insert(bird, v);
    set_text(world, "banner", "");

    if world.frame().is_multiple_of(f.every as u64) {
        let gap_y = world.rng.range_f32(40.0, 140.0);
        let top = gap_y - f.gap / 2.0;
        let bottom = gap_y + f.gap / 2.0;
        spawn_pipe(world, top / 2.0, top, gap_y, false, f.speed);
        spawn_pipe(
            world,
            (bottom + 176.0) / 2.0,
            176.0 - bottom,
            gap_y,
            true,
            f.speed,
        );
    }

    p.y += v.y / 60.0;
    let mut hit = p.y < 4.0 || p.y > 172.0;
    for e in world.entities_with::<Pipe>() {
        let (q, s) = (
            *world.get::<Position>(e).unwrap(),
            *world.get::<Sprite>(e).unwrap(),
        );
        if q.x < -20.0 {
            world.defer_despawn(e);
            continue;
        }
        hit |= (q.x - p.x).abs() < (s.w + 10.0) / 2.0 && (q.y - p.y).abs() < (s.h + 8.0) / 2.0;
        if !world.get::<Pipe>(e).unwrap().passed && q.x < p.x {
            world.get_mut::<Pipe>(e).unwrap().passed = true;
            add_score(world, Some(1.0));
            play(world, "coin", 0.4, 0.0);
        }
    }
    if hit {
        f.dead = true;
        world.insert(bird, f);
        for e in world.entities_with::<Velocity>() {
            world.insert(e, Velocity { x: 0.0, y: 0.0 });
        }
        set_text(world, "banner", "GAME OVER - FLAP TO RETRY");
        play(world, "hit", 0.6, 0.0);
    }
}

fn spawn_pipe(world: &mut World, y: f32, h: f32, gap_y: f32, passed: bool, speed: f32) {
    let e = world.spawn();
    world.insert(e, Position { x: 340.0, y });
    world.insert(e, Velocity { x: -speed, y: 0.0 });
    world.insert(
        e,
        Sprite {
            w: 24.0,
            h,
            color: [0x4c, 0xb0, 0x5a, 255],
        },
    );
    world.insert(e, Pipe { gap_y, passed });
}

fn restart(world: &mut World, bird: Entity) {
    for e in world.entities_with::<Pipe>() {
        world.despawn(e);
    }
    world.insert(bird, Position { x: 80.0, y: 90.0 });
    world.insert(bird, Velocity { x: 0.0, y: 0.0 });
    world.get_mut::<Flap>(bird).unwrap().dead = false;
    add_score(world, None);
}

/// Adds `n` to the score, or resets it to 0 with `None`.
fn add_score(world: &mut World, n: Option<f32>) {
    let Some(e) = find(world, "score") else {
        return;
    };
    let c = world.get_mut::<Counter>(e).unwrap();
    c.value = n.map_or(0.0, |n| c.value + n);
    let text = format!("{}{}", c.label, c.value);
    set_text(world, "score", &text);
}

fn set_text(world: &mut World, id: &str, text: &str) {
    if let Some(e) = find(world, id)
        && let Some(t) = world.get_mut::<Text>(e)
    {
        t.text = text.into();
    }
}
