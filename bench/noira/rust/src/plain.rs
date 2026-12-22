//! The games as the engine's docs teach it: list the entities, then read and
//! change their components one by one.

use std::collections::HashMap;

use noir_core::prelude::*;
use noir_physics::arcade::count;

use crate::{Enemy, REACH, Shot, player, spawn_enemy, spawn_shot, start_chase, start_horde};

pub fn chase(world: &mut World) {
    if world.frame() == 0 {
        start_chase(world);
    }
    walk(world);
}

pub fn horde(world: &mut World) {
    if world.frame() == 0 {
        start_horde(world);
    }
    walk(world);
    hit(world);

    let mut spent = 0;
    for e in world.entities_with::<Shot>() {
        let Some(shot) = world.get_mut::<Shot>(e) else {
            continue;
        };
        shot.life -= 1.0;
        if shot.life <= 0.0 {
            world.despawn(e);
            spent += 1;
        }
    }
    let mut kills = 0;
    for e in world.entities_with::<Enemy>() {
        if world.get::<Enemy>(e).is_some_and(|enemy| enemy.hp <= 0.0) {
            world.despawn(e);
            kills += 1;
        }
    }
    if kills > 0 {
        count(world, "score", kills as f32);
    }
    for _ in 0..kills {
        spawn_enemy(world);
    }
    for _ in 0..spent {
        spawn_shot(world, 60.0);
    }
}

/// Turns every enemy toward the player.
fn walk(world: &mut World) {
    let to = player(world);
    for e in world.entities_with::<Enemy>() {
        let (Some(enemy), Some(at)) = (world.get::<Enemy>(e), world.get::<Position>(e)) else {
            continue;
        };
        let (dx, dy) = (to.x - at.x, to.y - at.y);
        let far = (dx * dx + dy * dy).sqrt();
        let v = if far > 4.0 {
            Velocity {
                x: dx / far * enemy.speed,
                y: dy / far * enemy.speed,
            }
        } else {
            Velocity { x: 0.0, y: 0.0 }
        };
        world.insert(e, v);
    }
}

/// Hurts every enemy near a shot. Enemies go in a grid first, so each shot
/// only looks at the squares around it.
fn hit(world: &mut World) {
    let square = |p: &Position| ((p.x / REACH).floor() as i32, (p.y / REACH).floor() as i32);
    let mut grid: HashMap<(i32, i32), Vec<(Entity, Position)>> = HashMap::new();
    for e in world.entities_with::<Enemy>() {
        if let Some(p) = world.get::<Position>(e) {
            grid.entry(square(p)).or_default().push((e, *p));
        }
    }
    for e in world.entities_with::<Shot>() {
        let Some(&shot) = world.get::<Position>(e) else {
            continue;
        };
        let (x, y) = square(&shot);
        for near in (x - 1..=x + 1).flat_map(|x| (y - 1..=y + 1).map(move |y| (x, y))) {
            for (enemy, at) in grid.get(&near).into_iter().flatten() {
                let (dx, dy) = (at.x - shot.x, at.y - shot.y);
                if dx * dx + dy * dy < REACH * REACH
                    && let Some(enemy) = world.get_mut::<Enemy>(*enemy)
                {
                    enemy.hp -= 1.0;
                }
            }
        }
    }
}
