//! The ordinary version again, still without `unsafe` or whole arrays, but
//! with the faster calls the docs name and a flat grid instead of a `HashMap`.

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
    let mut dead = Vec::new();
    world.view::<Enemy>().for_each(|e, enemy| {
        if enemy.hp <= 0.0 {
            dead.push(e);
        }
    });
    for &e in &dead {
        world.despawn(e);
    }
    if !dead.is_empty() {
        count(world, "score", dead.len() as f32);
    }
    for _ in &dead {
        spawn_enemy(world);
    }
    for _ in 0..spent {
        spawn_shot(world, 60.0);
    }
}

/// Turns every enemy toward the player.
fn walk(world: &mut World) {
    let to = player(world);
    let mut speeds = Vec::new();
    world.join::<Enemy, Position>(|_, enemy, at| {
        let at = at.copied().unwrap_or(to);
        let (dx, dy) = (to.x - at.x, to.y - at.y);
        let far = (dx * dx + dy * dy).sqrt();
        speeds.push(if far > 4.0 {
            Velocity {
                x: dx / far * enemy.speed,
                y: dy / far * enemy.speed,
            }
        } else {
            Velocity { x: 0.0, y: 0.0 }
        });
    });
    let mut speeds = speeds.into_iter();
    world.join_mut::<Enemy, Velocity>(|_, _, v| {
        if let Some(speed) = speeds.next() {
            *v = speed;
        }
    });
}

/// Squares across and down. Things outside count as in the nearest one.
const WIDE: usize = 200;
const HIGH: usize = 113;

fn square(p: &Position) -> (usize, usize) {
    let place = |v: f32, last: usize| ((v / REACH) as usize).min(last);
    (place(p.x, WIDE - 1), place(p.y, HIGH - 1))
}

/// The enemies in each square, kept so that its memory is used again.
#[derive(Default)]
struct Grid(Vec<Vec<(usize, Position)>>);

/// Hurts every enemy near a shot.
fn hit(world: &mut World) {
    let mut grid = world.remove_resource::<Grid>().unwrap_or_default().0;
    grid.resize(WIDE * HIGH, Vec::new());
    grid.iter_mut().for_each(Vec::clear);
    let mut hits = Vec::new();
    world.join::<Enemy, Position>(|_, _, at| {
        if let Some(at) = at {
            let (x, y) = square(at);
            grid[y * WIDE + x].push((hits.len(), *at));
        }
        hits.push(0);
    });
    world.join::<Shot, Position>(|_, _, shot| {
        let Some(shot) = shot else { return };
        let (x, y) = square(shot);
        for y in y.saturating_sub(1)..=(y + 1).min(HIGH - 1) {
            for x in x.saturating_sub(1)..=(x + 1).min(WIDE - 1) {
                for (i, at) in &grid[y * WIDE + x] {
                    let (dx, dy) = (at.x - shot.x, at.y - shot.y);
                    if dx * dx + dy * dy < REACH * REACH {
                        hits[*i] += 1;
                    }
                }
            }
        }
    });
    world.insert_resource(Grid(grid));
    let mut hits = hits.into_iter();
    world.join_mut::<Position, Enemy>(|_, _, enemy| {
        for _ in 0..hits.next().unwrap_or(0) {
            enemy.hp -= 1.0;
        }
    });
}
