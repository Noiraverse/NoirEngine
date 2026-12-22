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
    grid.hit_all(&at, &mut shots, &mut enemies.data);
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

/// Squares across and down, with an empty border so that a square's neighbors
/// always exist. Things outside count as in the nearest square.
const WIDE: usize = 202;
const HIGH: usize = 115;

/// The enemies by the square they're in: those of square `s` are
/// `starts[s]..starts[s + 1]` in the lists. Squares next to each other in a
/// row are next to each other here, so three of them are one run.
#[derive(Default)]
struct Grid {
    starts: Vec<u32>,
    xs: Vec<f32>,
    ys: Vec<f32>,
    slots: Vec<u32>,
    squares: Vec<u32>,
    /// The slots of what dies this frame: shots, then enemies.
    dead: Vec<usize>,
}

#[inline(always)]
fn square(p: Position) -> usize {
    let place = |v: f32, last: f32| (v * (1.0 / REACH) + 1.0).max(1.0).min(last) as i32;
    (place(p.y, HIGH as f32 - 2.0) * WIDE as i32 + place(p.x, WIDE as f32 - 2.0)) as usize
}

impl Grid {
    fn fill(&mut self, at: &Rows<Position>, has: &[u64]) {
        #[cfg(target_arch = "x86_64")]
        if is_x86_feature_detected!("avx2") {
            #[target_feature(enable = "avx2,bmi1,popcnt")]
            fn wide(grid: &mut Grid, at: &Rows<Position>, has: &[u64]) {
                grid.fill_all(at, has);
            }
            // SAFETY: the processor has AVX2, and every such processor has the others.
            return unsafe { wide(self, at, has) };
        }
        self.fill_all(at, has);
    }

    #[inline(always)]
    fn fill_all(&mut self, at: &Rows<Position>, has: &[u64]) {
        self.starts.clear();
        self.starts.resize(WIDE * HIGH + 1, 0);
        // A square for every row, also those without an enemy: whole blocks are quicker.
        self.squares.resize(has.len() * 64, 0);
        let blocks = self.squares.as_chunks_mut::<64>().0.iter_mut();
        for ((squares, at), &has) in blocks.zip(at.data.as_chunks::<64>().0).zip(has) {
            if has == 0 {
                continue;
            }
            for i in 0..64 {
                squares[i] = square(at[i]) as u32;
            }
            for i in slots(&[has]) {
                self.starts[squares[i] as usize] += 1;
            }
        }
        let mut end = 0;
        for start in &mut self.starts {
            end += *start;
            *start = end;
        }
        // Eight spare places, so that a run can be read eight at a time.
        let len = end as usize + 8;
        self.xs.resize(len, 0.0);
        self.ys.resize(len, 0.0);
        self.slots.resize(len, 0);
        for slot in slots(has) {
            let place = &mut self.starts[self.squares[slot] as usize];
            *place -= 1;
            let i = *place as usize;
            self.xs[i] = at.data[slot].x;
            self.ys[i] = at.data[slot].y;
            self.slots[i] = slot as u32;
        }
    }

    /// Lets every shot hurt what is near it, and lists the spent ones.
    fn hit_all(&mut self, at: &Rows<Position>, shots: &mut Rows<Shot>, enemies: &mut [Enemy]) {
        #[cfg(target_arch = "x86_64")]
        if is_x86_feature_detected!("avx2") {
            #[target_feature(enable = "avx2,bmi1,popcnt")]
            fn wide(
                grid: &mut Grid,
                at: &Rows<Position>,
                shots: &mut Rows<Shot>,
                enemies: &mut [Enemy],
            ) {
                grid.each_shot(at, shots, enemies, |xs, ys, shot| near_wide(xs, ys, shot));
            }
            // SAFETY: the processor has AVX2, and every such processor has the others.
            return unsafe { wide(self, at, shots, enemies) };
        }
        self.each_shot(at, shots, enemies, near);
    }

    #[inline(always)]
    fn each_shot(
        &mut self,
        at: &Rows<Position>,
        shots: &mut Rows<Shot>,
        enemies: &mut [Enemy],
        near: impl Fn(&[f32; 8], &[f32; 8], Position) -> u32,
    ) {
        for slot in slots(&shots.has) {
            let at = at.data[slot];
            let s = square(at);
            for s in [s - WIDE - 1, s - 1, s + WIDE - 1] {
                let (mut from, to) = (self.starts[s] as usize, self.starts[s + 3] as usize);
                while from < to {
                    let xs = self.xs[from..].first_chunk().expect("eight spare places");
                    let ys = self.ys[from..].first_chunk().expect("eight spare places");
                    let mut hits = near(xs, ys, at) & (0xff >> (8 - (to - from).min(8)));
                    while hits != 0 {
                        let slot = self.slots[from + hits.trailing_zeros() as usize];
                        enemies[slot as usize].hp -= 1.0;
                        hits &= hits - 1;
                    }
                    from += 8;
                }
            }
            let shot = &mut shots.data[slot];
            shot.life -= 1.0;
            if shot.life <= 0.0 {
                self.dead.push(slot);
            }
        }
    }
}

/// Which of eight enemies are near `shot`, one bit for each.
fn near(xs: &[f32; 8], ys: &[f32; 8], shot: Position) -> u32 {
    (0..8).fold(0, |bits, i| {
        let (dx, dy) = (xs[i] - shot.x, ys[i] - shot.y);
        bits | u32::from(dx * dx + dy * dy < REACH * REACH) << i
    })
}

/// [`near`] with AVX2.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
#[inline]
fn near_wide(xs: &[f32; 8], ys: &[f32; 8], shot: Position) -> u32 {
    use std::arch::x86_64::*;
    // SAFETY: both hold eight numbers.
    let (xs, ys) = unsafe { (_mm256_loadu_ps(xs.as_ptr()), _mm256_loadu_ps(ys.as_ptr())) };
    let dx = _mm256_sub_ps(xs, _mm256_set1_ps(shot.x));
    let dy = _mm256_sub_ps(ys, _mm256_set1_ps(shot.y));
    let d = _mm256_add_ps(_mm256_mul_ps(dx, dx), _mm256_mul_ps(dy, dy));
    let reach = _mm256_set1_ps(REACH * REACH);
    _mm256_movemask_ps(_mm256_cmp_ps::<_CMP_LT_OQ>(d, reach)) as u32
}

#[test]
fn both_ways_find_the_same() {
    let xs = [0.0, 7.9, 8.0, -7.9, 5.6, 5.7, 100.0, 3.0];
    let ys = [0.0, 0.0, 0.0, 0.0, 5.6, 5.7, 0.0, -7.5];
    let shot = Position { x: 0.0, y: 0.0 };
    assert_eq!(near(&xs, &ys, shot), 0b0001_1011);
    #[cfg(target_arch = "x86_64")]
    if is_x86_feature_detected!("avx2") {
        // SAFETY: the processor has AVX2.
        assert_eq!(unsafe { near_wide(&xs, &ys, shot) }, 0b0001_1011);
    }
}
