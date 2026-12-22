//! Ring: an FPS arena. Clear a wave of six bots with a hitscan blaster
//! before they wear you down. Walking and turning are the engine's
//! `FirstPerson`; this file adds shooting, the bots and the win and loss.
//! Every `Bot` in main.scene is part of the wave.

use noir_core::prelude::*;
use noir_core::space::{Camera3d, FirstPerson, Transform};
use noir_physics::arcade::{Counter, count};

scene_component! {
    /// A bot. It walks straight at the player at `speed` units a second.
    struct Bot { speed: f32 = 1.5 }
}

/// Frames between shots, and between hits from a bot that has reached you.
const COOLDOWN: u64 = 15;
const BITE: u64 = 60;
/// How close a shot must pass a bot's center to hit, and a bite's reach.
const HIT: f32 = 0.7;
const REACH: f32 = 1.2;
/// Half the arena's inside width.
const ARENA: f32 = 13.5;

fn main() -> std::process::ExitCode {
    noir_cli::GameDef::new()
        .scene(concat!(env!("CARGO_MANIFEST_DIR"), "/main.scene"))
        .component::<Bot>()
        .system("fight", fight)
        .run()
}

fn fight(world: &mut World) {
    let (Some(cam_e), Some(hp_e), Some(left_e)) = (
        find(world, "camera"),
        find(world, "health"),
        find(world, "left"),
    ) else {
        return;
    };
    let hp = world.get::<Counter>(hp_e).unwrap().value;
    let left = world.get::<Counter>(left_e).unwrap().value;
    if hp <= 0.0 || left <= 0.0 {
        // Over: freeze the player where they stand.
        if let Some(f) = world.get_mut::<FirstPerson>(cam_e) {
            (f.speed, f.turn) = (0.0, 0.0);
        }
        return;
    }
    let cam = world.get_mut::<Camera3d>(cam_e).unwrap();
    // Keep the player inside the walls; the target moves with them.
    let (cx, cz) = (cam.x.clamp(-ARENA, ARENA), cam.z.clamp(-ARENA, ARENA));
    (cam.tx, cam.tz) = (cam.tx + cx - cam.x, cam.tz + cz - cam.z);
    (cam.x, cam.z) = (cx, cz);
    let yaw = world.get::<FirstPerson>(cam_e).unwrap().yaw.to_radians();
    let (fx, fz) = (-math::sin(yaw), -math::cos(yaw));
    let frame = world.frame();

    let fire = world.resource::<Input>().unwrap().held("fire");
    let mut shot = None;
    if fire && frame.is_multiple_of(COOLDOWN) {
        play(world, "shoot", 0.3, 0.0);
        // The nearest bot whose center passes within HIT of the line of fire.
        shot = world
            .entities_with::<Bot>()
            .into_iter()
            .filter_map(|b| {
                let t = world.get::<Transform>(b).unwrap();
                let (dx, dz) = (t.x - cx, t.z - cz);
                let along = dx * fx + dz * fz;
                let off = (dx * fz - dz * fx).abs();
                (along > 0.0 && off < HIT).then_some((along, b))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, b)| b);
    }
    if let Some(b) = shot {
        world.despawn(b);
        play(world, "hit", 0.5, 0.0);
        if count(world, "left", -1.0) == Some(0.0) {
            set_text(world, "banner", "WAVE CLEAR");
        }
    }
    for b in world.entities_with::<Bot>() {
        let speed = world.get::<Bot>(b).unwrap().speed;
        let t = world.get_mut::<Transform>(b).unwrap();
        let (dx, dz) = (cx - t.x, cz - t.z);
        let d = math::hypot(dx, dz);
        if d > REACH {
            t.x += dx / d * speed / 60.0;
            t.z += dz / d * speed / 60.0;
            t.yaw = math::atan2(dx, dz).to_degrees() + 180.0;
        } else if frame.is_multiple_of(BITE) {
            play(world, "hurt", 0.5, 0.0);
            if count(world, "health", -1.0) == Some(0.0) {
                set_text(world, "banner", "GAME OVER");
            }
        }
    }
}
