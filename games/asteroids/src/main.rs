//! Drift: turn, thrust and shoot to break every rock. Big rocks split into
//! two medium ones, medium into two small; small ones vanish. Everything
//! wraps around the screen edges. A small orange dot shows where the ship
//! points, since sprites don't rotate yet.

use noir_core::prelude::*;
use noir_physics::arcade::{count, set_count, stop};

scene_component! {
    /// The player's ship. `angle` is in radians, 0 pointing up.
    struct Ship { angle: f32 = 0.0, turn: f32 = 4.0, thrust: f32 = 160.0,
                  safe: u32 = 90, over: bool = false, spawned: bool = false }
}
scene_component! {
    struct Rock { size: f32 = 16.0 }
}
scene_component! {
    /// A bullet; it disappears after `life` frames.
    struct Bullet { life: u32 = 50 }
}

const ROCK: [u8; 4] = [0x9a, 0x8f, 0x80, 255];

fn main() -> std::process::ExitCode {
    noir_cli::GameDef::new()
        .scene(concat!(env!("CARGO_MANIFEST_DIR"), "/main.scene"))
        .component::<Ship>()
        .component::<Rock>()
        .component::<Bullet>()
        .system("drift", drift)
        .run()
}

fn drift(world: &mut World) {
    let Some(ship) = find(world, "ship") else {
        return;
    };
    let mut s = world.get::<Ship>(ship).cloned().unwrap();
    let input = world.resource::<Input>().unwrap();
    let turn = input.held("right") as i32 as f32 - input.held("left") as i32 as f32;
    let (thrust, fire) = (input.held("thrust"), input.pressed("fire"));
    if s.over {
        if fire {
            for e in world
                .entities_with::<Rock>()
                .into_iter()
                .chain(world.entities_with::<Bullet>())
            {
                world.despawn(e);
            }
            set_count(world, "score", 0.0);
            set_count(world, "lives", 3.0);
            set_text(world, "banner", "");
            world.insert(ship, Ship::default());
        }
        return;
    }
    if !s.spawned {
        s.spawned = true;
        for i in 0..4 {
            let x = if i % 2 == 0 { 30.0 } else { 290.0 };
            let y = if i < 2 { 30.0 } else { 150.0 };
            spawn_rock(world, x, y, 16.0);
        }
    }

    // Fly: turn, thrust with a little drag, and wrap everything around the edges.
    s.angle += turn * s.turn / 60.0;
    let dir = (math::sin(s.angle), -math::cos(s.angle));
    let mut v = *world.get::<Velocity>(ship).unwrap();
    let push = if thrust { s.thrust / 60.0 } else { 0.0 };
    (v.x, v.y) = ((v.x + dir.0 * push) * 0.99, (v.y + dir.1 * push) * 0.99);
    world.insert(ship, v);
    for e in world.entities_with::<Velocity>() {
        let p = world.get_mut::<Position>(e).unwrap();
        p.x = p.x.rem_euclid(320.0);
        p.y = p.y.rem_euclid(180.0);
    }
    let sp = *world.get::<Position>(ship).unwrap();
    if let Some(nose) = find(world, "nose") {
        world.insert(
            nose,
            Position {
                x: sp.x + dir.0 * 7.0,
                y: sp.y + dir.1 * 7.0,
            },
        );
    }
    if fire && world.entities_with::<Bullet>().len() < 4 {
        let e = world.spawn();
        world.insert(
            e,
            Position {
                x: sp.x + dir.0 * 6.0,
                y: sp.y + dir.1 * 6.0,
            },
        );
        world.insert(
            e,
            Velocity {
                x: v.x + dir.0 * 220.0,
                y: v.y + dir.1 * 220.0,
            },
        );
        world.insert(
            e,
            Sprite {
                w: 2.0,
                h: 2.0,
                color: [0xff, 0xf0, 0x80, 255],
            },
        );
        world.insert(e, Bullet::default());
        play(world, "blip", 0.25, 0.0);
    }

    let rocks = world.entities_with::<Rock>();
    for b in world.entities_with::<Bullet>() {
        let bullet = world.get_mut::<Bullet>(b).unwrap();
        bullet.life = bullet.life.saturating_sub(1);
        if bullet.life == 0 {
            world.despawn(b);
            continue;
        }
        let bp = *world.get::<Position>(b).unwrap();
        let hit = rocks
            .iter()
            .copied()
            .find(|&r| world.is_alive(r) && touching(world, r, bp, 1.0));
        if let Some(r) = hit {
            let (rp, size) = (
                *world.get::<Position>(r).unwrap(),
                world.get::<Rock>(r).unwrap().size,
            );
            world.despawn(r);
            world.despawn(b);
            count(world, "score", (20.0 - size) * 5.0);
            play(world, "hit", 0.4, 0.0);
            if size > 6.0 {
                spawn_rock(world, rp.x, rp.y, size - 5.0);
                spawn_rock(world, rp.x, rp.y, size - 5.0);
            }
        }
    }
    if world.entities_with::<Rock>().is_empty() {
        end(world, ship, s, "FIELD CLEAR");
        return;
    }

    // A crash costs a life; the ship then can't be hit for `safe` frames.
    s.safe = s.safe.saturating_sub(1);
    let crashed = s.safe == 0
        && world
            .entities_with::<Rock>()
            .into_iter()
            .any(|r| touching(world, r, sp, 4.0));
    if crashed {
        play(world, "explosion", 0.6, 0.0);
        world.insert(ship, Position { x: 160.0, y: 90.0 });
        world.insert(ship, Velocity { x: 0.0, y: 0.0 });
        s.safe = 90;
        if count(world, "lives", -1.0) <= Some(0.0) {
            end(world, ship, s, "GAME OVER");
            return;
        }
    }
    world.insert(ship, s);
}

/// Whether something of half-size `r` at `p` overlaps the rock.
fn touching(world: &World, rock: Entity, p: Position, r: f32) -> bool {
    let (q, size) = (
        world.get::<Position>(rock).unwrap(),
        world.get::<Rock>(rock).unwrap().size,
    );
    (q.x - p.x).abs() < size / 2.0 + r && (q.y - p.y).abs() < size / 2.0 + r
}

fn end(world: &mut World, ship: Entity, mut s: Ship, text: &str) {
    s.over = true;
    world.insert(ship, s);
    stop(world, "banner", text);
}

/// A rock of `size` heading off in a random direction; smaller ones are faster.
fn spawn_rock(world: &mut World, x: f32, y: f32, size: f32) {
    let a = world.rng.range_f32(0.0, std::f32::consts::TAU);
    let speed = world.rng.range_f32(15.0, 25.0) * 16.0 / size;
    let e = world.spawn();
    world.insert(e, Position { x, y });
    world.insert(
        e,
        Velocity {
            x: math::cos(a) * speed,
            y: math::sin(a) * speed,
        },
    );
    world.insert(
        e,
        Sprite {
            w: size,
            h: size,
            color: ROCK,
        },
    );
    world.insert(e, Rock { size });
}
