//! The four rules and the game in Rust. Usage: bench <rule> <plain|tuned>. See ../README.md for what every version must do.
use std::arch::x86_64::*;
use std::time::Instant;

const DT: f32 = 1.0 / 60.0;
const PX: f32 = 1536.0;
const PY: f32 = 764.0;
const ENEMIES: usize = 10_000;
const SHOTS: usize = 1_000;

struct Dice {
    sx: i32,
    sy: i32,
}
impl Dice {
    fn new() -> Dice {
        Dice { sx: 1, sy: 1 }
    }
    fn roll(&mut self) {
        self.sx = (self.sx * 1229 + 1) % 4096;
        self.sy = (self.sy * 1013 + 7) % 2039;
    }
    fn place(&mut self) -> (f32, f32) {
        self.roll();
        (self.sx as f32 * 0.75, self.sy as f32 * 0.75)
    }
    fn target(&mut self) -> usize {
        self.roll();
        (self.sx * 625 / 256) as usize
    }
}

#[derive(Default)]
struct Sum {
    hash: u32,
    total: f64,
}
impl Sum {
    fn add(&mut self, values: &[f32]) {
        let mut h = 2_166_136_261u32;
        for v in values {
            h = (h ^ v.to_bits()).wrapping_mul(16_777_619);
            self.total += f64::from(*v);
        }
        self.hash = self.hash.wrapping_add(h);
    }
}

fn median(frames: usize, mut frame: impl FnMut()) -> f64 {
    let mut times = vec![];
    for i in 0..frames {
        let start = Instant::now();
        frame();
        let t = start.elapsed().as_secs_f64() * 1000.0;
        if i >= frames / 2 {
            times.push(t);
        }
    }
    times.sort_by(f64::total_cmp);
    times[times.len() / 2]
}

// Plain: a list of structs with everything an enemy has, and the rule as a loop.

struct Enemy {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    speed: f32,
    hp: f32,
    target: usize,
}
struct Shot {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    damage: f32,
    life: i32,
}
fn enemies(dice: &mut Dice) -> Vec<Enemy> {
    let mut enemy = || {
        let (x, y) = dice.place();
        Enemy { x, y, vx: 0.0, vy: 0.0, speed: 30.0, hp: 100.0, target: 0 }
    };
    (0..ENEMIES).map(|_| enemy()).collect()
}
fn move_enemies(enemies: &mut [Enemy]) {
    for e in enemies {
        e.x += e.vx * DT;
        e.y += e.vy * DT;
    }
}
fn move_shots(shots: &mut [Shot]) {
    for s in shots {
        s.x += s.vx * DT;
        s.y += s.vy * DT;
    }
}
fn walk(e: &mut Enemy, tx: f32, ty: f32) {
    let (dx, dy) = (tx - e.x, ty - e.y);
    let far = (dx * dx + dy * dy).sqrt();
    if far > 4.0 {
        e.vx = dx / far * e.speed;
        e.vy = dy / far * e.speed;
    } else {
        e.vx = 0.0;
        e.vy = 0.0;
    }
}

fn chase_plain(frames: usize, sum: &mut Sum) -> f64 {
    let mut list = enemies(&mut Dice::new());
    let t = median(frames, || {
        for e in &mut list {
            walk(e, PX, PY);
        }
        move_enemies(&mut list);
    });
    list.iter().for_each(|e| sum.add(&[e.x, e.y, e.vx, e.vy]));
    t
}
fn follow_plain(frames: usize, sum: &mut Sum) -> f64 {
    let mut dice = Dice::new();
    let mut list = enemies(&mut dice);
    list.iter_mut().for_each(|e| e.target = dice.target());
    let t = median(frames, || {
        for i in 0..list.len() {
            let target = &list[list[i].target];
            let (x, y) = (target.x, target.y);
            walk(&mut list[i], x, y);
        }
        move_enemies(&mut list);
    });
    list.iter().for_each(|e| sum.add(&[e.x, e.y, e.vx, e.vy]));
    t
}
fn hits_plain(frames: usize, sum: &mut Sum) -> f64 {
    let mut dice = Dice::new();
    let mut list = enemies(&mut dice);
    list.iter_mut().for_each(|e| e.vy = 15.0);
    let mut shot = || {
        let (x, y) = dice.place();
        Shot { x, y, vx: 60.0, vy: 0.0, damage: 1.0, life: 0 }
    };
    let mut shots: Vec<Shot> = (0..SHOTS).map(|_| shot()).collect();
    let t = median(frames, || {
        for s in &shots {
            for e in &mut list {
                let (dx, dy) = (e.x - s.x, e.y - s.y);
                if dx * dx + dy * dy < 64.0 {
                    e.hp -= s.damage;
                }
            }
        }
        move_enemies(&mut list);
        move_shots(&mut shots);
    });
    list.iter().for_each(|e| sum.add(&[e.x, e.y, e.hp]));
    t
}
fn spray_plain(frames: usize, sum: &mut Sum) -> f64 {
    let mut dice = Dice::new();
    let mut shots: Vec<Shot> = vec![];
    let t = median(frames, || {
        for _ in 0..100 {
            dice.roll();
            let (vx, vy) = ((dice.sx - 2048) as f32 * 0.125, (dice.sy - 1019) as f32 * 0.25);
            shots.push(Shot { x: PX, y: PY, vx, vy, damage: 1.0, life: 64 + dice.sx / 64 });
        }
        shots.retain_mut(|s| {
            s.life -= 1;
            s.life > 0
        });
        move_shots(&mut shots);
    });
    shots.iter().for_each(|s| sum.add(&[s.x, s.y, s.vx, s.vy]));
    t
}

// Tuned: one list per field, four at a time with SSE2, a grid for the hits, and dead shots swapped with the last one.

fn load(column: &[f32], i: usize) -> __m128 {
    let four: &[f32; 4] = column[i..i + 4].try_into().unwrap();
    unsafe { _mm_loadu_ps(four.as_ptr()) }
}
fn store(column: &mut [f32], i: usize, value: __m128) {
    let four: &mut [f32; 4] = (&mut column[i..i + 4]).try_into().unwrap();
    unsafe { _mm_storeu_ps(four.as_mut_ptr(), value) }
}

#[derive(Default)]
struct Columns {
    x: Vec<f32>,
    y: Vec<f32>,
    vx: Vec<f32>,
    vy: Vec<f32>,
}
impl Columns {
    fn push(&mut self, x: f32, y: f32, vx: f32, vy: f32) {
        self.x.push(x);
        self.y.push(y);
        self.vx.push(vx);
        self.vy.push(vy);
    }
    fn enemies(dice: &mut Dice, vy: f32) -> Columns {
        let mut c = Columns::default();
        for _ in 0..ENEMIES {
            let (x, y) = dice.place();
            c.push(x, y, 0.0, vy);
        }
        c
    }
    fn go(&mut self) {
        for (at, v) in [(&mut self.x, &self.vx), (&mut self.y, &self.vy)] {
            let fours = at.len() / 4 * 4;
            for i in (0..fours).step_by(4) {
                let moved = unsafe { _mm_add_ps(load(at, i), _mm_mul_ps(load(v, i), _mm_set1_ps(DT))) };
                store(at, i, moved);
            }
            for i in fours..at.len() {
                at[i] += v[i] * DT;
            }
        }
    }
    // ENEMIES is a multiple of four, so there are no leftovers.
    #[inline(always)]
    fn walk4(&mut self, speed: &[f32], i: usize, tx: __m128, ty: __m128) {
        unsafe {
            let (dx, dy) = (_mm_sub_ps(tx, load(&self.x, i)), _mm_sub_ps(ty, load(&self.y, i)));
            let far = _mm_sqrt_ps(_mm_add_ps(_mm_mul_ps(dx, dx), _mm_mul_ps(dy, dy)));
            let (moves, speed) = (_mm_cmpgt_ps(far, _mm_set1_ps(4.0)), load(speed, i));
            store(&mut self.vx, i, _mm_and_ps(moves, _mm_mul_ps(_mm_div_ps(dx, far), speed)));
            store(&mut self.vy, i, _mm_and_ps(moves, _mm_mul_ps(_mm_div_ps(dy, far), speed)));
        }
    }
    fn sum(&self, sum: &mut Sum) {
        (0..self.x.len()).for_each(|i| sum.add(&[self.x[i], self.y[i], self.vx[i], self.vy[i]]));
    }
}

fn chase_tuned(frames: usize, sum: &mut Sum) -> f64 {
    let mut c = Columns::enemies(&mut Dice::new(), 0.0);
    let speed = vec![30.0; ENEMIES];
    let t = median(frames, || {
        let (px, py) = unsafe { (_mm_set1_ps(PX), _mm_set1_ps(PY)) };
        for i in (0..ENEMIES).step_by(4) {
            c.walk4(&speed, i, px, py);
        }
        c.go();
    });
    c.sum(sum);
    t
}
fn follow_tuned(frames: usize, sum: &mut Sum) -> f64 {
    let mut dice = Dice::new();
    let mut c = Columns::enemies(&mut dice, 0.0);
    let speed = vec![30.0; ENEMIES];
    let target: Vec<u32> = (0..ENEMIES).map(|_| dice.target() as u32).collect();
    let t = median(frames, || {
        for (i, at) in target.chunks_exact(4).enumerate() {
            let four = |column: &[f32]| unsafe {
                let [a, b, c, d] = [at[0], at[1], at[2], at[3]].map(|t| column[t as usize]);
                _mm_setr_ps(a, b, c, d)
            };
            let (x, y) = (four(&c.x), four(&c.y));
            c.walk4(&speed, i * 4, x, y);
        }
        c.go();
    });
    c.sum(sum);
    t
}
fn hits_tuned(frames: usize, sum: &mut Sum) -> f64 {
    const W: usize = 100;
    const H: usize = 50;
    const SIDE: f32 = 1.0 / 32.0;
    let mut dice = Dice::new();
    let mut c = Columns::enemies(&mut dice, 15.0);
    let mut hp = vec![100.0f32; ENEMIES];
    let mut s = Columns::default();
    for _ in 0..SHOTS {
        let (x, y) = dice.place();
        s.push(x, y, 60.0, 0.0);
    }
    let damage = vec![1.0f32; SHOTS];
    let (mut start, mut items, mut cell) = (vec![0u32; W * H + 1], vec![0u32; ENEMIES], vec![0u32; ENEMIES]);
    let t = median(frames, || {
        start.fill(0);
        for i in 0..ENEMIES {
            // By way of i32, because x86 has no instruction to make a u32 of a float.
            let at = (c.y[i] * SIDE) as i32 * W as i32 + (c.x[i] * SIDE) as i32;
            cell[i] = at as u32;
            start[at as usize] += 1;
        }
        let mut n = 0;
        for first in &mut start {
            n += *first;
            *first = n;
        }
        for i in (0..ENEMIES).rev() {
            let first = &mut start[cell[i] as usize];
            *first -= 1;
            items[*first as usize] = i as u32;
        }
        let range = |at: f32, end: usize| {
            let (from, to) = (((at - 8.0) * SIDE) as i32, ((at + 8.0) * SIDE) as i32);
            (from.max(0) as usize, (to as usize).min(end - 1))
        };
        for k in 0..SHOTS {
            let (x, y) = (s.x[k], s.y[k]);
            let ((left, right), (top, bottom)) = (range(x, W), range(y, H));
            for row in top..=bottom {
                for &i in &items[start[row * W + left] as usize..start[row * W + right + 1] as usize] {
                    let i = i as usize;
                    let (dx, dy) = (c.x[i] - x, c.y[i] - y);
                    if dx * dx + dy * dy < 64.0 {
                        hp[i] -= damage[k];
                    }
                }
            }
        }
        c.go();
        s.go();
    });
    (0..ENEMIES).for_each(|i| sum.add(&[c.x[i], c.y[i], hp[i]]));
    t
}
fn spray_tuned(frames: usize, sum: &mut Sum) -> f64 {
    let mut dice = Dice::new();
    let mut c = Columns::default();
    let mut life: Vec<i32> = vec![];
    let t = median(frames, || {
        for _ in 0..100 {
            dice.roll();
            c.push(PX, PY, (dice.sx - 2048) as f32 * 0.125, (dice.sy - 1019) as f32 * 0.25);
            life.push(64 + dice.sx / 64);
        }
        let mut i = 0;
        while i < life.len() {
            life[i] -= 1;
            if life[i] > 0 {
                i += 1;
                continue;
            }
            // The last one comes here and takes its turn next.
            c.remove(i);
            life.swap_remove(i);
        }
        c.go();
    });
    c.sum(sum);
    t
}

// The whole game: 10,000 enemies hunt a player who fires 100 shots a frame. See `game` in the README.

const W: usize = 96;
const H: usize = 48;
const SIDE: f32 = 1.0 / 32.0;

struct Hero {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
}
impl Hero {
    fn new() -> Hero {
        Hero { x: PX, y: PY, vx: 90.0, vy: 60.0 }
    }
    fn turn(&mut self) {
        if self.x > 2400.0 {
            self.vx = -90.0;
        }
        if self.x < 600.0 {
            self.vx = 90.0;
        }
        if self.y > 1100.0 {
            self.vy = -60.0;
        }
        if self.y < 400.0 {
            self.vy = 60.0;
        }
    }
    fn go(&mut self) {
        self.x += self.vx * DT;
        self.y += self.vy * DT;
    }
}
/// The cells of the grid, along one side, that something within reach can be in. None when it's off the map.
fn cells(at: f32, within: f32, end: usize) -> std::ops::Range<usize> {
    let (from, to) = (((at - within) * SIDE) as i32, ((at + within) * SIDE) as i32 + 1);
    from.max(0) as usize..to.clamp(0, end as i32) as usize
}
fn spark(i: i32) -> (f32, f32) {
    ((i / 2) as f32 * 40.0 - 60.0, (i % 2) as f32 * 100.0 - 50.0)
}

fn game_plain(frames: usize, sum: &mut Sum) -> f64 {
    let (mut dice, mut hero) = (Dice::new(), Hero::new());
    let (mut missing, mut score, mut hurt) = (ENEMIES, 0, 0);
    let (mut enemies, mut shots, mut sparks): (Vec<Enemy>, Vec<Shot>, Vec<Shot>) = (vec![], vec![], vec![]);
    let mut grid = vec![vec![]; W * H];
    let t = median(frames, || {
        for _ in 0..missing {
            let (x, y) = dice.place();
            enemies.push(Enemy { x, y, vx: 0.0, vy: 0.0, speed: 60.0, hp: 3.0, target: 0 });
        }
        missing = 0;
        hero.turn();
        grid.iter_mut().for_each(Vec::clear);
        for (i, e) in enemies.iter().enumerate() {
            grid[(e.y * SIDE) as usize * W + (e.x * SIDE) as usize].push(i);
        }
        for i in 0..enemies.len() {
            let (x, y) = (enemies[i].x, enemies[i].y);
            let mut crowd = 0;
            for row in cells(y, 16.0, H) {
                for column in cells(x, 16.0, W) {
                    for &other in &grid[row * W + column] {
                        let (dx, dy) = (enemies[other].x - x, enemies[other].y - y);
                        if dx * dx + dy * dy < 256.0 {
                            crowd += 1;
                        }
                    }
                }
            }
            let e = &mut enemies[i];
            let (dx, dy) = (hero.x - x, hero.y - y);
            let far = (dx * dx + dy * dy).sqrt();
            let speed = e.speed / crowd as f32;
            (e.vx, e.vy) = if far > 4.0 { (dx / far * speed, dy / far * speed) } else { (0.0, 0.0) };
        }
        for _ in 0..100 {
            dice.roll();
            let (vx, vy) = ((dice.sx - 2048) as f32 * 0.125, (dice.sy - 1019) as f32 * 0.25);
            shots.push(Shot { x: hero.x, y: hero.y, vx, vy, damage: 1.0, life: 64 + dice.sx / 64 });
        }
        shots.retain_mut(|s| {
            let mut hit = false;
            for row in cells(s.y, 8.0, H) {
                for column in cells(s.x, 8.0, W) {
                    for &i in &grid[row * W + column] {
                        let e = &mut enemies[i];
                        let (dx, dy) = (e.x - s.x, e.y - s.y);
                        if dx * dx + dy * dy < 64.0 {
                            e.hp -= s.damage;
                            hit = true;
                        }
                    }
                }
            }
            s.life -= 1;
            !hit && s.life > 0
        });
        enemies.retain(|e| {
            let (dx, dy) = (hero.x - e.x, hero.y - e.y);
            let dead = e.hp <= 0.0;
            if dead {
                score += 1;
                for i in 0..8 {
                    let (vx, vy) = spark(i);
                    sparks.push(Shot { x: e.x, y: e.y, vx, vy, damage: 0.0, life: 30 });
                }
            } else if dx * dx + dy * dy < 144.0 {
                hurt += 1;
            } else {
                return true;
            }
            missing += 1;
            false
        });
        sparks.retain_mut(|s| {
            s.life -= 1;
            s.life > 0
        });
        hero.go();
        move_enemies(&mut enemies);
        move_shots(&mut shots);
        move_shots(&mut sparks);
    });
    enemies.iter().for_each(|e| sum.add(&[e.x, e.y, e.vx, e.vy, e.hp]));
    shots.iter().chain(&sparks).for_each(|s| sum.add(&[s.x, s.y, s.vx, s.vy]));
    sum.add(&[score as f32, hurt as f32]);
    t
}

// Squares a little larger than the farthest search, with empty ones around them. So the enemies within 16 are always in
// 3 by 3 squares, and those within 8 in 2 by 2.
const PER: f32 = 1.0 / 16.016;
const ACROSS: usize = 3072 / 16 + 5;
const DOWN: usize = 1536 / 16 + 5;

/// The enemies, kept in the order of the squares they are in, so that a search reads them from one stretch of memory.
struct Sorted {
    /// Where each square's enemies start, one further along: square s starts at first[s - 1].
    first: Vec<u32>,
    square: Vec<u32>,
    /// x, y and hp, and the ones from before they were sorted. All have room to read past the end. The speed isn't
    /// stored, because it is always 60.
    now: [Vec<f32>; 3],
    old: [Vec<f32>; 3],
    vx: Vec<f32>,
    vy: Vec<f32>,
}
impl Sorted {
    fn new() -> Sorted {
        let room = || vec![0.0f32; ENEMIES + 16];
        Sorted {
            first: vec![0; ACROSS * DOWN],
            square: vec![0; ENEMIES],
            now: std::array::from_fn(|_| room()),
            old: std::array::from_fn(|_| room()),
            vx: room(),
            vy: room(),
        }
    }
    fn sort(&mut self) {
        std::mem::swap(&mut self.now, &mut self.old);
        self.first.fill(0);
        let [xs, ys, hps] = self.old.each_ref().map(|column| &column[..ENEMIES]);
        for i in (0..ENEMIES).step_by(4) {
            let four = squares(load(xs, i), load(ys, i), 0.0, 1);
            self.square[i..i + 4].copy_from_slice(&four);
            four.iter().for_each(|at| self.first[*at as usize] += 1);
        }
        let mut n = 0;
        for first in &mut self.first {
            n += std::mem::replace(first, n);
        }
        let [x, y, hp] = self.now.each_mut().map(|column| &mut column[..ENEMIES]);
        for i in 0..ENEMIES {
            let first = &mut self.first[self.square[i] as usize];
            let at = *first as usize;
            *first += 1;
            (x[at], y[at], hp[at]) = (xs[i], ys[i], hps[i]);
        }
    }
    /// Calls `found` with a place and a bit for each of the four from there on that are within reach.
    #[inline(always)]
    fn near<const SPAN: usize>(
        first: &[u32],
        xs: &[f32],
        ys: &[f32],
        at: (f32, f32),
        within: f32,
        square: u32,
        mut found: impl FnMut(usize, u32),
    ) {
        for line in 0..SPAN {
            // `squares` only gives squares on the map, and `sort` leaves room for this after the last enemy.
            unsafe {
                let starts = first.as_ptr().add(square as usize + line * ACROSS - 1);
                let (mut from, to) = (*starts as usize, *starts.add(SPAN) as usize);
                // The first four are looked at without asking whether there are any, because a wrong guess of the
                // processor costs more.
                loop {
                    let dx = _mm_sub_ps(_mm_loadu_ps(xs.as_ptr().add(from)), _mm_set1_ps(at.0));
                    let dy = _mm_sub_ps(_mm_loadu_ps(ys.as_ptr().add(from)), _mm_set1_ps(at.1));
                    let far = _mm_add_ps(_mm_mul_ps(dx, dx), _mm_mul_ps(dy, dy));
                    let bits = _mm_movemask_ps(_mm_cmplt_ps(far, _mm_set1_ps(within * within))) as u32;
                    found(from, bits & !(!0u64 << (to - from).min(32)) as u32);
                    from += 4;
                    if from >= to {
                        break;
                    }
                }
            }
        }
    }
}
/// The first of the squares to search for four places, or their own squares when `reach` is 0 and `span` 1.
fn squares(x: __m128, y: __m128, reach: f32, span: usize) -> [u32; 4] {
    let mut four = [0; 4];
    unsafe {
        let square = |v, end: usize| {
            let at = _mm_add_ps(_mm_mul_ps(v, _mm_set1_ps(PER)), _mm_set1_ps(2.0 - reach * PER));
            _mm_cvttps_epi32(_mm_min_ps(_mm_max_ps(at, _mm_set1_ps(1.0)), _mm_set1_ps((end - span) as f32)))
        };
        let line = _mm_madd_epi16(square(y, DOWN), _mm_set1_epi32(ACROSS as i32));
        _mm_storeu_si128(four.as_mut_ptr().cast(), _mm_add_epi32(line, square(x, ACROSS)));
    }
    four
}
/// Things that fly in a line until their time is up.
#[derive(Default)]
struct Flying {
    c: Columns,
    life: Vec<i32>,
    dead: Vec<usize>,
}
impl Flying {
    fn push(&mut self, x: f32, y: f32, (vx, vy): (f32, f32), life: i32) {
        self.c.push(x, y, vx, vy);
        self.life.push(life);
    }
    /// Takes one off every life and removes those that have none left.
    fn age(&mut self) {
        for (at, four) in self.life.chunks_mut(4).enumerate() {
            let mut bits = 0;
            for (k, life) in four.iter_mut().enumerate() {
                *life -= 1;
                bits |= u32::from(*life <= 0) << k;
            }
            while bits != 0 {
                self.dead.push(at * 4 + bits.trailing_zeros() as usize);
                bits &= bits - 1;
            }
        }
        while let Some(i) = self.dead.pop() {
            self.c.remove(i);
            self.life.swap_remove(i);
        }
    }
}
impl Columns {
    fn remove(&mut self, i: usize) {
        self.x.swap_remove(i);
        self.y.swap_remove(i);
        self.vx.swap_remove(i);
        self.vy.swap_remove(i);
    }
}

fn game_tuned(frames: usize, sum: &mut Sum) -> f64 {
    let (mut dice, mut hero) = (Dice::new(), Hero::new());
    let (mut missing, mut score, mut hurt) = (ENEMIES, 0, 0);
    let mut e = Sorted::new();
    let mut dead = vec![];
    let (mut shots, mut sparks) = (Flying::default(), Flying::default());
    let t = median(frames, || {
        for i in ENEMIES - missing..ENEMIES {
            let (x, y) = dice.place();
            for (column, value) in e.now.iter_mut().zip([x, y, 3.0]) {
                column[i] = value;
            }
        }
        hero.turn();
        e.sort();
        let [x, y, hp] = &mut e.now;
        let (px, py) = unsafe { (_mm_set1_ps(hero.x), _mm_set1_ps(hero.y)) };
        for i in (0..ENEMIES).step_by(4) {
            let square = squares(load(x, i), load(y, i), 16.002, 3);
            let mut crowds = [0.0; 4];
            for k in 0..4 {
                let mut crowd = 0;
                // How many of four bits are set, from a table, because not every processor has an instruction for it.
                let count = |_, bits| crowd += (0x4332_3221_3221_2110u64 >> (bits * 4)) as i32 & 7;
                Sorted::near::<3>(&e.first, x, y, (x[i + k], y[i + k]), 16.0, square[k], count);
                crowds[k] = crowd as f32;
            }
            unsafe {
                let (dx, dy) = (_mm_sub_ps(px, load(x, i)), _mm_sub_ps(py, load(y, i)));
                let far = _mm_sqrt_ps(_mm_add_ps(_mm_mul_ps(dx, dx), _mm_mul_ps(dy, dy)));
                let pace = _mm_div_ps(_mm_set1_ps(60.0), load(&crowds, 0));
                let moves = _mm_cmpgt_ps(far, _mm_set1_ps(4.0));
                let v = |d| _mm_and_ps(moves, _mm_mul_ps(_mm_div_ps(d, far), pace));
                _mm_storeu_ps(e.vx[i..i + 4].as_mut_ptr(), v(dx));
                _mm_storeu_ps(e.vy[i..i + 4].as_mut_ptr(), v(dy));
            }
        }
        for _ in 0..100 {
            dice.roll();
            let v = ((dice.sx - 2048) as f32 * 0.125, (dice.sy - 1019) as f32 * 0.25);
            shots.push(hero.x, hero.y, v, 64 + dice.sx / 64);
        }
        for i in (0..shots.life.len()).step_by(4) {
            let four = |column: &[f32]| match column[i..].first_chunk::<4>() {
                Some(four) => load(four, 0),
                None => load(&std::array::from_fn::<f32, 4, _>(|k| column.get(i + k).copied().unwrap_or(0.0)), 0),
            };
            let square = squares(four(&shots.c.x), four(&shots.c.y), 8.001, 2);
            for (k, life) in shots.life[i..].iter_mut().take(4).enumerate() {
                let at = (shots.c.x[i + k], shots.c.y[i + k]);
                Sorted::near::<2>(&e.first, x, y, at, 8.0, square[k], |at, mut bits| {
                    while bits != 0 {
                        hp[at + bits.trailing_zeros() as usize] -= 1.0;
                        // A shot that hits is in its last frame.
                        *life = 1;
                        bits &= bits - 1;
                    }
                });
            }
        }
        shots.age();
        for i in (0..ENEMIES).step_by(4) {
            let mut bits = unsafe {
                let (dx, dy) = (_mm_sub_ps(px, load(x, i)), _mm_sub_ps(py, load(y, i)));
                let far = _mm_add_ps(_mm_mul_ps(dx, dx), _mm_mul_ps(dy, dy));
                let shot = _mm_cmple_ps(load(hp, i), _mm_setzero_ps());
                _mm_movemask_ps(_mm_or_ps(shot, _mm_cmplt_ps(far, _mm_set1_ps(144.0)))) as u32
            };
            while bits != 0 {
                dead.push(i + bits.trailing_zeros() as usize);
                bits &= bits - 1;
            }
        }
        missing = dead.len();
        // From the end, so that the enemy that takes the place of a dead one is alive.
        for (gone, i) in dead.drain(..).rev().enumerate() {
            if hp[i] <= 0.0 {
                score += 1;
                (0..8).for_each(|k| sparks.push(x[i], y[i], spark(k), 30));
            } else {
                hurt += 1;
            }
            for column in [&mut *x, &mut *y, &mut *hp, &mut e.vx, &mut e.vy] {
                column[i] = column[ENEMIES - 1 - gone];
            }
        }
        sparks.age();
        hero.go();
        for (at, v) in [(x, &e.vx), (y, &e.vy)] {
            at[..ENEMIES - missing].iter_mut().zip(v).for_each(|(at, v)| *at += v * DT);
        }
        shots.c.go();
        sparks.c.go();
    });
    let [x, y, hp] = &e.now;
    (0..ENEMIES - missing).for_each(|i| sum.add(&[x[i], y[i], e.vx[i], e.vy[i], hp[i]]));
    shots.c.sum(sum);
    sparks.c.sum(sum);
    sum.add(&[score as f32, hurt as f32]);
    t
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut sum = Sum::default();
    let (run, frames): (fn(usize, &mut Sum) -> f64, usize) = match (args[1].as_str(), args[2].as_str()) {
        ("chase", "plain") => (chase_plain, 600),
        ("chase", "tuned") => (chase_tuned, 600),
        ("follow", "plain") => (follow_plain, 600),
        ("follow", "tuned") => (follow_tuned, 600),
        ("hits", "plain") => (hits_plain, 120),
        ("hits", "tuned") => (hits_tuned, 120),
        ("spray", "plain") => (spray_plain, 600),
        ("spray", "tuned") => (spray_tuned, 600),
        ("game", "plain") => (game_plain, 600),
        ("game", "tuned") => (game_tuned, 600),
        _ => std::process::exit(2),
    };
    let t = run(frames, &mut sum);
    println!("{t:.6} {:08x} {:.3}", sum.hash, sum.total);
}
