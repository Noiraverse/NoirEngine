//! Runner: hold to fly, let go to fall, and dodge the zappers. The run
//! speeds up as it goes; reaching 1000 units shows a banner. A crash ends
//! the run, and flying again starts a new one.

use noir_core::prelude::*;
use noir_physics::arcade::Counter;

scene_component! {
    /// The player. Zappers come every `every` units of travel.
    struct Jet { thrust: f32 = 1500.0, gravity: f32 = 700.0, speed: f32 = 100.0,
                 speed_up: f32 = 0.04, every: f32 = 110.0, travelled: f32 = 0.0,
                 next: f32 = 0.0, dead: bool = false }
}
scene_component! {
    /// An obstacle that scrolls past.
    struct Zapper {}
}

const GOAL: f32 = 1000.0;

fn main() -> std::process::ExitCode {
    noir_cli::GameDef::new()
        .scene(concat!(env!("CARGO_MANIFEST_DIR"), "/main.scene"))
        .component::<Jet>()
        .component::<Zapper>()
        .system("runner", runner)
        .run()
}

fn runner(world: &mut World) {
    let Some(player) = find(world, "player") else {
        return;
    };
    let mut j = world.get::<Jet>(player).cloned().unwrap();
    let input = world.resource::<Input>().unwrap();
    let (flying, started) = (input.held("fly"), input.pressed("fly"));
    if j.dead {
        if started {
            restart(world, player);
        }
        return;
    }
    let mut p = *world.get::<Position>(player).unwrap();
    let mut v = *world.get::<Velocity>(player).unwrap();
    let accel = if flying {
        j.gravity - j.thrust
    } else {
        j.gravity
    };
    v.y = (v.y + accel / 60.0).clamp(-180.0, 220.0);
    // Floor and ceiling stop the player instead of ending the run.
    if (p.y + v.y / 60.0 > 166.0 && v.y > 0.0) || (p.y + v.y / 60.0 < 12.0 && v.y < 0.0) {
        v.y = 0.0;
    }
    world.insert(player, v);
    p.y += v.y / 60.0;

    let speed = j.speed + j.travelled * j.speed_up;
    j.travelled += speed / 60.0;
    if j.travelled >= j.next {
        j.next += j.every;
        spawn_zapper(world, speed);
    }
    set_distance(world, j.travelled.floor());
    if j.travelled >= GOAL {
        set_text(world, "banner", "1000 UNITS");
    }

    let mut hit = false;
    for e in world.entities_with::<Zapper>() {
        let (q, s) = (
            *world.get::<Position>(e).unwrap(),
            *world.get::<Sprite>(e).unwrap(),
        );
        world.insert(e, Velocity { x: -speed, y: 0.0 });
        if q.x < -40.0 {
            world.defer_despawn(e);
        }
        hit |= (q.x - p.x).abs() < (s.w + 8.0) / 2.0 && (q.y - p.y).abs() < (s.h + 12.0) / 2.0;
    }
    if hit {
        j.dead = true;
        for e in world.entities_with::<Velocity>() {
            world.insert(e, Velocity { x: 0.0, y: 0.0 });
        }
        set_text(world, "banner", "CRASHED - FLY TO RETRY");
        play(world, "explosion", 0.6, 0.0);
    }
    world.insert(player, j);
}

/// A zapper at a random height: mostly upright bars, sometimes a flat one.
fn spawn_zapper(world: &mut World, speed: f32) {
    let flat = world.rng.next_f32() < 0.3;
    let (w, h) = if flat {
        (60.0, 6.0)
    } else {
        (6.0, world.rng.range_f32(40.0, 80.0))
    };
    let y = world.rng.range_f32(14.0 + h / 2.0, 166.0 - h / 2.0);
    let e = world.spawn();
    world.insert(e, Position { x: 360.0, y });
    world.insert(e, Velocity { x: -speed, y: 0.0 });
    world.insert(
        e,
        Sprite {
            w,
            h,
            color: [0xf0, 0xe0, 0x50, 255],
        },
    );
    world.insert(e, Zapper {});
}

fn restart(world: &mut World, player: Entity) {
    for e in world.entities_with::<Zapper>() {
        world.despawn(e);
    }
    world.insert(player, Position { x: 60.0, y: 170.0 });
    world.insert(player, Velocity { x: 0.0, y: 0.0 });
    let j = world.get_mut::<Jet>(player).unwrap();
    (j.dead, j.travelled, j.next) = (false, 0.0, 0.0);
    set_distance(world, 0.0);
    set_text(world, "banner", "");
}

fn set_distance(world: &mut World, d: f32) {
    let Some(e) = find(world, "distance") else {
        return;
    };
    let c = world.get_mut::<Counter>(e).unwrap();
    c.value = d;
    let text = format!("{}{}", c.label, d);
    set_text(world, "distance", &text);
}

fn set_text(world: &mut World, id: &str, text: &str) {
    if let Some(e) = find(world, id)
        && let Some(t) = world.get_mut::<Text>(e)
    {
        t.text = text.into();
    }
}
