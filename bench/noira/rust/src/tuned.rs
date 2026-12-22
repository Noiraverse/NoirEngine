//! The same games tuned for speed. The loops borrow whole component arrays
//! from the engine, work on 64 entities at a time so that the compiler can use
//! SIMD (AVX2 where the processor has it), and keep the grid in flat lists.

use noir_core::prelude::*;
use noir_core::storage::Rows;
use noir_physics::arcade::count;

use crate::{Enemy, REACH, Shot, player, spawn_enemy, spawn_shot, start_chase, start_horde};

pub fn chase(world: &mut World) {
    if world.frame() == 0 {
        start_chase(world);
    }
    let to = player(world);
    let at = world.take_rows::<Position>();
    let enemies = world.take_rows::<Enemy>();
    let mut speeds = world.take_rows::<Velocity>();
    walk(to, &at, &enemies, &mut speeds);
    world.put_rows(speeds);
    world.put_rows(enemies);
    world.put_rows(at);
}

pub fn horde(world: &mut World) {
    if world.frame() == 0 {
        start_horde(world);
        world.insert_resource(Grid::default());
    }
    let to = player(world);
    let mut grid = world.remove_resource::<Grid>().unwrap_or_default();
    let at = world.take_rows::<Position>();
    let mut enemies = world.take_rows::<Enemy>();
    let mut shots = world.take_rows::<Shot>();
    let mut speeds = world.take_rows::<Velocity>();
    walk(to, &at, &enemies, &mut speeds);

    grid.fill(&at, &enemies.has);
    grid.dead.clear();
    for slot in slots(&shots.has) {
        grid.hit(at.data[slot], &mut enemies.data);
        let shot = &mut shots.data[slot];
        shot.life -= 1.0;
        if shot.life <= 0.0 {
            grid.dead.push(slot);
        }
    }
    let spent = grid.dead.len();
    for slot in slots(&enemies.has) {
        if enemies.data[slot].hp <= 0.0 {
            grid.dead.push(slot);
        }
    }
    world.put_rows(speeds);
    world.put_rows(shots);
    world.put_rows(enemies);
    world.put_rows(at);

    let ids = world.take_slots();
    let dead: Vec<_> = grid
        .dead
        .iter()
        .filter_map(|&slot| Entity::from_id(ids.ids[slot]))
        .collect();
    world.put_slots(ids, &[]);
    for e in dead {
        world.despawn(e);
    }
    let kills = grid.dead.len() - spent;
    if kills > 0 {
        count(world, "score", kills as f32);
    }
    for _ in 0..kills {
        spawn_enemy(world);
    }
    for _ in 0..spent {
        spawn_shot(world, 60.0);
    }
    world.insert_resource(grid);
}

/// The slots whose bit is set, lowest first.
fn slots(has: &[u64]) -> impl Iterator<Item = usize> + '_ {
    has.iter().enumerate().flat_map(|(i, &word)| {
        let mut left = word;
        std::iter::from_fn(move || {
            (left != 0).then(|| {
                let slot = i * 64 + left.trailing_zeros() as usize;
                left &= left - 1;
                slot
            })
        })
    })
}

/// Turns every enemy toward `to`.
fn walk(to: Position, at: &Rows<Position>, enemies: &Rows<Enemy>, v: &mut Rows<Velocity>) {
    #[cfg(target_arch = "x86_64")]
    if is_x86_feature_detected!("avx2") {
        #[target_feature(enable = "avx2")]
        fn wide(to: Position, at: &Rows<Position>, enemies: &Rows<Enemy>, v: &mut Rows<Velocity>) {
            walk_all(to, at, enemies, v);
        }
        // SAFETY: the processor has AVX2.
        return unsafe { wide(to, at, enemies, v) };
    }
    walk_all(to, at, enemies, v);
}

#[inline(always)]
fn walk_all(to: Position, at: &Rows<Position>, enemies: &Rows<Enemy>, v: &mut Rows<Velocity>) {
    let blocks = v.data.as_chunks_mut::<64>().0.iter_mut();
    let blocks = blocks.zip(at.data.as_chunks::<64>().0);
    let blocks = blocks.zip(enemies.data.as_chunks::<64>().0);
    for (((v, at), enemies), &has) in blocks.zip(&enemies.has) {
        if has == 0 {
            continue;
        }
        // Each number in its own list, which is what SIMD wants.
        let (mut dx, mut dy, mut speed) = ([0.0f32; 64], [0.0f32; 64], [0.0f32; 64]);
        for i in 0..64 {
            dx[i] = to.x - at[i].x;
            dy[i] = to.y - at[i].y;
            speed[i] = enemies[i].speed;
        }
        let (mut vx, mut vy) = ([0.0f32; 64], [0.0f32; 64]);
        for i in 0..64 {
            let far = (dx[i] * dx[i] + dy[i] * dy[i]).sqrt();
            let (x, y) = (dx[i] / far * speed[i], dy[i] / far * speed[i]);
            vx[i] = if far > 4.0 { x } else { 0.0 };
            vy[i] = if far > 4.0 { y } else { 0.0 };
        }
        if has == u64::MAX {
            for i in 0..64 {
                v[i] = Velocity { x: vx[i], y: vy[i] };
            }
        } else {
            for i in slots(&[has]) {
                v[i] = Velocity { x: vx[i], y: vy[i] };
            }
        }
    }
}

/// Squares along each side of the grid. Places outside wrap around it.
const SIDE: usize = 256;

/// The enemies by the square they're in: those of square `s` are
/// `items[starts[s]..starts[s + 1]]`.
#[derive(Default)]
struct Grid {
    starts: Vec<u32>,
    /// Where each enemy is, and its slot.
    items: Vec<(f32, f32, u32)>,
    squares: Vec<u16>,
    /// The slots of what dies this frame: shots, then enemies.
    dead: Vec<usize>,
}

fn square(x: f32, y: f32) -> (usize, usize) {
    let place = |v: f32| (v / REACH).floor() as i32 as usize % SIDE;
    (place(x), place(y))
}

impl Grid {
    fn fill(&mut self, at: &Rows<Position>, has: &[u64]) {
        self.starts.clear();
        self.starts.resize(SIDE * SIDE + 1, 0);
        self.squares.clear();
        for slot in slots(has) {
            let (x, y) = square(at.data[slot].x, at.data[slot].y);
            let s = y * SIDE + x;
            self.squares.push(s as u16);
            self.starts[s] += 1;
        }
        let mut end = 0;
        for start in &mut self.starts {
            end += *start;
            *start = end;
        }
        self.items.resize(self.squares.len(), (0.0, 0.0, 0));
        for (slot, &s) in slots(has).zip(&self.squares) {
            let place = &mut self.starts[usize::from(s)];
            *place -= 1;
            let p = at.data[slot];
            self.items[*place as usize] = (p.x, p.y, slot as u32);
        }
    }

    /// Hurts every enemy near `shot`.
    fn hit(&self, shot: Position, enemies: &mut [Enemy]) {
        let (x, y) = square(shot.x, shot.y);
        for y in [y + SIDE - 1, y, y + 1] {
            for x in [x + SIDE - 1, x, x + 1] {
                let s = y % SIDE * SIDE + x % SIDE;
                let (from, to) = (self.starts[s] as usize, self.starts[s + 1] as usize);
                for &(ex, ey, slot) in &self.items[from..to] {
                    let (dx, dy) = (ex - shot.x, ey - shot.y);
                    if dx * dx + dy * dy < REACH * REACH {
                        enemies[slot as usize].hp -= 1.0;
                    }
                }
            }
        }
    }
}
