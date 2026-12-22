//! Ring: an FPS arena. Clear a wave of six bots with a hitscan blaster
//! before they wear you down. Walking and turning are the engine's
//! `FirstPerson`; this file adds shooting, the bots and the win and loss.
//! Every `Bot` in main.scene is part of the wave.

use noir_core::prelude::*;
use noir_core::space::{Camera3d, FirstPerson, Transform};
use noir_physics::arcade::{Counter, count, play_again, set_count};

scene_component! {
    /// A bot. It walks straight at the player at `speed` units a second and
    /// starts each round where the scene put it. `bite` counts the frames it
    /// has been in reach; a `down` bot waits under the floor.
    struct Bot { speed: f32 = 1.5, bite: u32 = 0, down: bool = false,
                 placed: bool = false, home_x: f32 = 0.0, home_z: f32 = 0.0 }
}
scene_component! {
    /// On the camera: frames until the blaster can fire again, and the
    /// player's own `walk` and `turn` speeds while the game is over.
    struct Blaster { wait: u32 = 0, walk: f32 = 0.0, turn: f32 = 0.0 }
}

/// Frames between shots, and between hits from a bot that has reached you.
const COOLDOWN: u32 = 15;
const BITE: u32 = 60;
/// A bot's center height when it is up and when it is down.
const UP: f32 = 0.9;
const DOWN: f32 = -10.0;
/// How close a shot must pass a bot's center to hit, and a bite's reach.
const HIT: f32 = 0.7;
const REACH: f32 = 1.2;
/// A bot closer than this keeps biting, so a nudge from the next one
/// doesn't stop it.
const NEAR: f32 = 1.7;
/// How far apart bots keep from each other.
const APART: f32 = 1.2;
/// Half the arena's inside width.
const ARENA: f32 = 13.5;

fn main() -> std::process::ExitCode {
    noir_cli::GameDef::new()
        .scene(concat!(env!("CARGO_MANIFEST_DIR"), "/main.scene"))
        .component::<Bot>()
        .component::<Blaster>()
        .system("fight", fight)
        .run()
}

fn fight(world: &mut World) {
    let Some(cam_e) = find(world, "camera") else {
        return;
    };
    let value = |id| Some(f32::from(world.get::<Counter>(find(world, id)?)?.value));
    let (Some(hp), Some(left)) = (value("health"), value("left")) else {
        return;
    };
    let mut gun = world.get::<Blaster>(cam_e).cloned().unwrap_or_default();
    if hp <= 0.0 || left <= 0.0 {
        // Over: freeze the player where they stand until the next round.
        let again = play_again(world);
        let Some(f) = world.get_mut::<FirstPerson>(cam_e) else {
            return;
        };
        if f.speed != 0.0 || f.turn != 0.0 {
            (gun.walk, gun.turn) = (f.speed, f.turn);
            (f.speed, f.turn) = (0.0, 0.0);
        }
        if again {
            (f.speed, f.turn, f.yaw) = (gun.walk, gun.turn, 0.0);
            gun.wait = COOLDOWN;
            restart(world, cam_e);
        }
        world.insert(cam_e, gun);
        return;
    }
    let yaw = world.get::<FirstPerson>(cam_e).map_or(0.0, |f| f.yaw);
    let Some(cam) = world.get_mut::<Camera3d>(cam_e) else {
        return;
    };
    // Keep the player inside the walls; the target moves with them.
    let (cx, cz) = (cam.x.clamp(-ARENA, ARENA), cam.z.clamp(-ARENA, ARENA));
    (cam.tx, cam.tz) = (cam.tx + cx - cam.x, cam.tz + cz - cam.z);
    (cam.x, cam.z) = (cx, cz);
    let yaw = yaw.to_radians();
    let (fx, fz) = (-math::sin(yaw), -math::cos(yaw));

    let mut bots: Vec<(Entity, Bot, Transform)> = world
        .entities_with::<Bot>()
        .into_iter()
        .filter_map(|e| Some((e, world.get::<Bot>(e)?.clone(), *world.get::<Transform>(e)?)))
        .collect();
    gun.wait = gun.wait.saturating_sub(1);
    let fire = world
        .resource::<Input>()
        .is_some_and(|i| i.held("fire") || i.pressed("fire"));
    if fire && gun.wait == 0 {
        gun.wait = COOLDOWN;
        play(world, "shoot", 0.3, 0.0);
        // The nearest bot whose center passes within HIT of the line of fire.
        let along = |t: &Transform| (t.x - cx) * fx + (t.z - cz) * fz;
        let off = |t: &Transform| ((t.x - cx) * fz - (t.z - cz) * fx).abs();
        let shot = bots
            .iter_mut()
            .filter(|(_, b, t)| !b.down && along(t) > 0.0 && off(t) < HIT)
            .min_by(|a, b| along(&a.2).total_cmp(&along(&b.2)));
        if let Some((_, b, t)) = shot {
            (b.down, t.y) = (true, DOWN);
            play(world, "hit", 0.5, 0.0);
            if count(world, "left", -1.0) <= Some(0.0) {
                set_text(world, "banner", "WAVE CLEAR");
            }
        }
    }
    world.insert(cam_e, gun);

    let spots: Vec<(Entity, f32, f32)> = bots.iter().map(|(e, _, t)| (*e, t.x, t.z)).collect();
    let mut hp = hp;
    for (e, mut b, mut t) in bots {
        if !b.placed {
            (b.placed, b.home_x, b.home_z) = (true, t.x, t.z);
        }
        let (dx, dz) = (cx - t.x, cz - t.z);
        let d = math::hypot(dx, dz);
        if !b.down && d > REACH {
            t.x += dx / d * b.speed / 60.0;
            t.z += dz / d * b.speed / 60.0;
            t.yaw = math::atan2(dx, dz).to_degrees() + 180.0;
        }
        if b.down || d > NEAR {
            b.bite = 0;
        } else if hp > 0.0 {
            b.bite += 1;
            if b.bite >= BITE {
                b.bite = 0;
                play(world, "hit", 0.5, 0.0);
                hp = count(world, "health", -1.0).unwrap_or(0.0);
                if hp <= 0.0 {
                    set_text(world, "banner", "GAME OVER");
                }
            }
        }
        // Step away from bots that are too close, so they never merge.
        for (o, x, z) in &spots {
            let (dx, dz) = (t.x - x, t.z - z);
            let d = math::hypot(dx, dz);
            if *o != e && d > 0.0 && d < APART {
                t.x += dx / d * (APART - d) * 0.1;
                t.z += dz / d * (APART - d) * 0.1;
            }
        }
        world.insert(e, b);
        world.insert(e, t);
    }
}

/// Puts the player and every bot back where they started.
fn restart(world: &mut World, camera: Entity) {
    if let Some(c) = world.get_mut::<Camera3d>(camera) {
        (c.x, c.z) = (0.0, 0.0);
    }
    let bots = world.entities_with::<Bot>();
    for &e in &bots {
        if let (Some(b), Some(t)) = (world.get::<Bot>(e).cloned(), world.get_mut::<Transform>(e)) {
            (t.x, t.y, t.z) = (b.home_x, UP, b.home_z);
            world.insert(
                e,
                Bot {
                    bite: 0,
                    down: false,
                    ..b
                },
            );
        }
    }
    set_count(world, "health", 5.0);
    set_count(world, "left", bots.len() as f32);
    set_text(world, "banner", "");
}
