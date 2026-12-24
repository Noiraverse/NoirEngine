//! Finding a way in 3D, for a [`Walker`] with a [`Seek`](crate::arcade::Seek).
//!
//! There is no map to prepare. The ground is cut into cells a third as wide as the walker, and a
//! search works out where it can stand in a cell when it gets there: on top of a `Body kind=fixed`
//! that isn't too steep, with enough room. The cells are kept until something fixed changes, which
//! only saves time: the way is the same without them.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};
use std::hash::{BuildHasherDefault, Hasher};

use noir_core::space::Transform;
use noir_core::{Entity, World, math};
use rapier3d::parry::query::{Ray, intersection_test};
use rapier3d::parry::shape::Capsule;
use rapier3d::prelude::*;

use crate::space3d::{Collider3d, Shape3d, rotation};
use crate::walker::Walker;
use crate::{Body, BodyKind};

/// Steps cost this along a row or column of cells, and this diagonally.
const STRAIGHT: u32 = 10;
const DIAGONAL: u32 = 14;
/// A search ends after so many cells, and gives the way to the nearest of them.
const MOST: usize = 40_000;
/// After so many, it looks whether the target is on a small place of its own, such as a ledge that
/// nothing leads to.
const DOUBT: usize = 4_000;
/// Solid things are found by squares of the ground this wide, in meters.
const SQUARE: f32 = 4.0;
/// A thing over more squares than this counts as being everywhere.
const WIDE: f32 = 400.0;

/// The size of a walker, and what it can climb.
#[derive(Clone, Copy, PartialEq)]
struct Size {
    /// Half its width, its height, its tallest step, and its steepest slope in radians.
    r: f32,
    h: f32,
    step: f32,
    slope: f32,
}

impl Size {
    fn of(world: &World, e: Entity) -> Option<Self> {
        let w = world.get::<Walker>(e)?;
        let (r, h) = extent(world.get::<Collider3d>(e)?);
        let size = Size {
            r,
            h: h.max(2.0 * r),
            step: w.step.max(0.0),
            slope: w.slope.clamp(0.0, 89.0).to_radians(),
        };
        (r > 0.0 && size.h.is_finite() && size.step.is_finite()).then_some(size)
    }

    /// How wide a cell is: small enough for gaps that are little wider than the walker. A thin wall between two cells is in the way in one of them at least.
    fn cell(&self) -> f32 {
        (self.r / 1.5).clamp(0.1, 1.0)
    }
}

/// Half the width and the height of a collider.
fn extent(c: &Collider3d) -> (f32, f32) {
    match c.shape {
        Shape3d::Box { w, h, d } => (w.max(d) / 2.0, h),
        Shape3d::Ball { r } => (r, 2.0 * r),
        Shape3d::Capsule { r, h } => (r, h),
    }
}

/// Where the lowest point of an entity is.
fn feet(world: &World, e: Entity) -> Option<[f32; 3]> {
    let at = world.get::<Transform>(e)?;
    let half = world
        .get::<Collider3d>(e)
        .map_or(0.0, |c| extent(c).1 / 2.0);
    let feet = [at.x, at.y - half, at.z];
    feet.iter().all(|v| v.abs() < 1e6).then_some(feet)
}

/// Something to stand on in a cell.
#[derive(Clone, Copy)]
struct Floor {
    y: f32,
    /// How much it rises for each meter along x and z.
    rise: [f32; 2],
}

impl Floor {
    fn tilt(&self) -> f32 {
        (self.rise[0] * self.rise[0] + self.rise[1] * self.rise[1]).sqrt()
    }
}

/// A cell and which of its floors, counted from the highest.
type Spot = ([i32; 2], u32);

/// Cells are looked up often, so their hash is one step.
#[derive(Default)]
struct Quick(u64);
impl Hasher for Quick {
    fn write(&mut self, bytes: &[u8]) {
        for b in bytes {
            self.write_u32(u32::from(*b));
        }
    }
    fn write_u32(&mut self, n: u32) {
        let n = (self.0 ^ u64::from(n)).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        self.0 = n ^ n >> 29;
    }
    fn write_i32(&mut self, n: i32) {
        self.write_u32(n as u32);
    }
    fn write_usize(&mut self, n: usize) {
        self.write_u32(n as u32);
    }
    fn finish(&self) -> u64 {
        self.0
    }
}
type Table<K, V> = HashMap<K, V, BuildHasherDefault<Quick>>;

struct Solid {
    pose: Pose,
    shape: SharedShape,
    aabb: Aabb,
}

/// The floors of each cell that was looked at, from the lowest up.
type Cells = Table<[i32; 2], Vec<Floor>>;

/// Everything fixed, and the cells that searches have worked out so far.
#[derive(Default)]
struct Ground {
    /// Of what is fixed, to notice changes.
    mark: u64,
    solids: Vec<Solid>,
    squares: Table<[i32; 2], Vec<u32>>,
    everywhere: Vec<u32>,
    cells: Vec<(Size, Cells)>,
}

fn fixed(world: &World) -> impl Iterator<Item = (&Transform, &Collider3d)> {
    let bodies = world.query::<Body>().into_iter();
    bodies.filter_map(|(e, b)| {
        let c = world.get::<Collider3d>(e)?;
        let t = world.get::<Transform>(e)?;
        (b.kind == BodyKind::Fixed && !c.sensor).then_some((t, c))
    })
}

fn sizes(c: &Collider3d) -> [f32; 4] {
    match c.shape {
        Shape3d::Box { w, h, d } => [0.0, w, h, d],
        Shape3d::Ball { r } => [1.0, r, 0.0, 0.0],
        Shape3d::Capsule { r, h } => [2.0, r, h, 0.0],
    }
}

impl Ground {
    /// Reads what is fixed again if any of it changed.
    fn refresh(&mut self, world: &World) {
        let mut mark = 0xcbf2_9ce4_8422_2325_u64;
        for (t, c) in fixed(world) {
            let [kind, a, b, d] = sizes(c);
            for v in [t.x, t.y, t.z, t.yaw, t.pitch, t.roll, kind, a, b, d] {
                mark = (mark ^ u64::from(v.to_bits())).wrapping_mul(0x0000_0100_0000_01b3);
                mark ^= mark >> 32;
            }
        }
        if mark == self.mark {
            return;
        }
        *self = Ground {
            mark,
            ..Default::default()
        };
        for (t, c) in fixed(world) {
            let shape = match c.shape {
                Shape3d::Box { w, h, d } => SharedShape::cuboid(w / 2.0, h / 2.0, d / 2.0),
                Shape3d::Ball { r } => SharedShape::ball(r),
                Shape3d::Capsule { r, h } => SharedShape::capsule_y((h / 2.0 - r).max(0.0), r),
            };
            let pose = Pose::from_parts(Vector::new(t.x, t.y, t.z), rotation(t));
            let aabb = shape.compute_aabb(&pose);
            let all = [aabb.mins, aabb.maxs].map(|v| v.to_array());
            if !all.iter().flatten().all(|v| v.is_finite()) {
                continue;
            }
            let i = self.solids.len() as u32;
            let [low, high] = all.map(|v| [v[0], v[2]].map(|v| (v / SQUARE).floor()));
            if (high[0] - low[0] + 1.0) * (high[1] - low[1] + 1.0) > WIDE {
                self.everywhere.push(i);
            } else {
                for x in low[0] as i32..=high[0] as i32 {
                    for z in low[1] as i32..=high[1] as i32 {
                        self.squares.entry([x, z]).or_default().push(i);
                    }
                }
            }
            self.solids.push(Solid { pose, shape, aabb });
        }
    }

    /// What is within `r` of a place on the ground.
    fn near(&self, x: f32, z: f32, r: f32) -> Vec<&Solid> {
        let mut found: Vec<u32> = self.everywhere.clone();
        let square = |v: f32| (v / SQUARE).floor() as i32;
        for sx in square(x - r)..=square(x + r) {
            for sz in square(z - r)..=square(z + r) {
                found.extend(self.squares.get(&[sx, sz]).into_iter().flatten());
            }
        }
        found.sort_unstable();
        found.dedup();
        let solids = found.into_iter().map(|i| &self.solids[i as usize]);
        let over = |s: &&Solid| {
            let (low, high) = (s.aabb.mins, s.aabb.maxs);
            x + r > low.x && x - r < high.x && z + r > low.z && z - r < high.z
        };
        solids.filter(over).collect()
    }

    /// Where a walker can stand at a place, the highest first.
    fn floors_at(&self, size: &Size, x: f32, z: f32) -> Vec<Floor> {
        let near = self.near(x, z, size.r);
        let mut tops: Vec<Floor> = Vec::new();
        for s in &near {
            // From above, so that it meets the top.
            let from = s.aabb.maxs.y + 1.0;
            let down = Ray::new(Vector::new(x, from, z), Vector::NEG_Y);
            let deep = from - s.aabb.mins.y + 1.0;
            if let Some(hit) = s.shape.cast_ray_and_get_normal(&s.pose, &down, deep, true) {
                let up = hit.normal.y.max(1e-3);
                tops.push(Floor {
                    y: from - hit.time_of_impact,
                    rise: [-hit.normal.x / up, -hit.normal.z / up],
                });
            }
        }
        tops.sort_by(|a, b| b.y.total_cmp(&a.y));
        let steepest = math::sin(size.slope) / math::cos(size.slope) + 0.01;
        let mut above = f32::INFINITY;
        let mut floors = Vec::new();
        for f in tops {
            // Just under another top, it's inside of something.
            let covered = above - f.y <= size.step;
            above = f.y;
            if covered || f.tilt() > steepest || !self.fits(&near, size, x, z, f) {
                continue;
            }
            floors.push(f);
        }
        floors
    }

    /// Whether there is room to stand. What is lower than a step isn't in the way.
    fn fits(&self, near: &[&Solid], size: &Size, x: f32, z: f32, floor: Floor) -> bool {
        // On a slope, the round end of a walker touches the ground beside its lowest point.
        let raise = size.r * ((1.0 + floor.tilt() * floor.tilt()).sqrt() - 1.0);
        let low = floor.y + raise + size.step.min(size.h * 0.5).max(0.02);
        let high = floor.y + raise + size.h;
        let r = (size.r - 0.01).min((high - low) / 2.0).max(0.01);
        let me = Capsule::new(
            Vector::new(0.0, low + r, 0.0),
            Vector::new(0.0, high - r, 0.0),
            r,
        );
        let pose = Pose::from_translation(Vector::new(x, 0.0, z));
        !near.iter().any(|s| {
            s.aabb.maxs.y > low
                && s.aabb.mins.y < high
                && intersection_test(&pose, &me, &s.pose, &*s.shape).is_ok_and(|i| i.intersecting)
        })
    }
}

/// A search over the ground for one walker.
struct Search<'g> {
    ground: &'g Ground,
    size: Size,
    cell: f32,
    cells: Table<[i32; 2], Vec<Floor>>,
}

impl Search<'_> {
    fn floors(&mut self, at: [i32; 2]) -> &[Floor] {
        let (ground, size, cell) = (self.ground, &self.size, self.cell);
        self.cells.entry(at).or_insert_with(|| {
            let [x, z] = at.map(|v| (v as f32 + 0.5) * cell);
            ground.floors_at(size, x, z)
        })
    }

    fn cell_of(&self, x: f32, z: f32) -> [i32; 2] {
        [x, z].map(|v| (v / self.cell).floor() as i32)
    }

    fn place(&mut self, (at, k): Spot) -> [f32; 3] {
        let y = self.floors(at)[k as usize].y;
        let [x, z] = at.map(|v| (v as f32 + 0.5) * self.cell);
        [x, y, z]
    }

    /// The floor that a step from a floor in cell `at` to cell `to` leads to.
    fn step(&mut self, (at, from): ([i32; 2], Floor), to: [i32; 2]) -> Option<(u32, Floor)> {
        let far = [0, 1].map(|k| (to[k] - at[k]) as f32 * self.cell);
        let most = self.size.step + 0.01;
        // What is left to climb when both are on the same slope is 0.
        let climb = |f: &Floor| {
            let slope = |g: &Floor| g.rise[0] * far[0] + g.rise[1] * far[1];
            let up = f.y - from.y;
            (up - slope(f)).abs().min((up - slope(&from)).abs())
        };
        let floors = self.floors(to).iter().enumerate();
        let (_, k, floor) = floors
            .map(|(k, f)| (climb(f), k as u32, *f))
            .filter(|(climb, ..)| *climb <= most)
            .min_by(|(a, ..), (b, ..)| a.total_cmp(b))?;
        if (floor.y - from.y).abs() > most && !self.rises(at, from.y, far, floor.y) {
            return None;
        }
        Some((k, floor))
    }

    /// Whether the ground between two cells goes from one height to another without a ledge, such
    /// as the side of a ramp.
    fn rises(&self, at: [i32; 2], mut y: f32, far: [f32; 2], end: f32) -> bool {
        let most = self.size.step + 0.01;
        let parts = ((end - y).abs() / most * 2.0).ceil().clamp(2.0, 64.0);
        let from = at.map(|v| (v as f32 + 0.5) * self.cell);
        for i in 1..parts as u32 {
            let t = i as f32 / parts;
            let (x, z) = (from[0] + far[0] * t, from[1] + far[1] * t);
            let floors = self.ground.floors_at(&self.size, x, z);
            let near = floors.iter().map(|f| f.y).min_by(|a, b| {
                let away = |v: &f32| (v - y).abs();
                away(a).total_cmp(&away(b))
            });
            match near {
                Some(next) if (next - y).abs() <= most => y = next,
                _ => return false,
            }
        }
        (end - y).abs() <= most
    }

    /// The nearest place to stand around `feet`, and not far above them. The cell that they are in
    /// comes first.
    fn stand(&mut self, feet: [f32; 3]) -> Option<Spot> {
        let [cx, cz] = self.cell_of(feet[0], feet[2]);
        let (above, cell) = (self.size.step + 0.1, self.cell);
        let mut best: Option<((bool, f32), Spot)> = None;
        for (dx, dz) in (-2..=2).flat_map(|x| (-2..=2).map(move |z| (x, z))) {
            let at = [cx + dx, cz + dz];
            let [x, z] = at.map(|v| (v as f32 + 0.5) * self.cell);
            for (k, f) in self.floors(at).iter().enumerate() {
                let down = feet[1] - f.y;
                if down < -above - f.tilt() * 2.0 * cell {
                    continue;
                }
                let away = (x - feet[0]).powi(2) + (z - feet[2]).powi(2) + down * down;
                let away = ((dx, dz) != (0, 0), away);
                if best.is_none_or(|(b, _)| away < b) {
                    best = Some((away, (at, k as u32)));
                }
            }
        }
        best.map(|(_, spot)| spot)
    }

    /// Whether it can walk straight from one spot to another.
    fn straight(&mut self, from: [f32; 3], start: Spot, to: [f32; 3], goal: Spot) -> bool {
        let (dx, dz) = (to[0] - from[0], to[2] - from[2]);
        let long = (dx * dx + dz * dz).sqrt();
        let steps = (long / (self.cell * 0.5)).ceil().max(1.0);
        if steps > 4096.0 {
            return false;
        }
        let (mut at, mut k) = start;
        let mut floor = self.floors(at)[k as usize];
        for i in 1..=steps as u32 {
            let t = i as f32 / steps;
            let next = self.cell_of(from[0] + dx * t, from[2] + dz * t);
            if next == at {
                continue;
            }
            // Between two cells at a corner, both others have to be free.
            if next[0] != at[0] && next[1] != at[1] {
                for side in [[next[0], at[1]], [at[0], next[1]]] {
                    if self.step((at, floor), side).is_none() {
                        return false;
                    }
                }
            }
            match self.step((at, floor), next) {
                Some(found) => (k, floor) = found,
                None => return false,
            }
            at = next;
        }
        at == goal.0 && k == goal.1
    }

    /// Whether there are only a few places to go from `goal`, and `start` isn't one of them.
    fn apart(&mut self, goal: Spot, start: Spot) -> bool {
        let mut seen: Table<Spot, ()> = Table::default();
        let mut next = vec![goal];
        while let Some((at, k)) = next.pop() {
            if (at, k) == start || seen.len() > DOUBT / 2 {
                return false;
            }
            if seen.insert((at, k), ()).is_some() {
                continue;
            }
            let floor = self.floors(at)[k as usize];
            for (dx, dz) in [(0, -1), (-1, 0), (1, 0), (0, 1)] {
                let to = [at[0] + dx, at[1] + dz];
                if let Some((k, _)) = self.step((at, floor), to) {
                    next.push((to, k));
                }
            }
        }
        true
    }

    /// The spots from `start` to `goal`, or to the nearest one that it can get to.
    fn find(&mut self, start: Spot, goal: Spot) -> (Vec<Spot>, bool) {
        let left = |s: &Spot| {
            let (dx, dz) = (s.0[0].abs_diff(goal.0[0]), s.0[1].abs_diff(goal.0[1]));
            STRAIGHT * dx.max(dz) + (DIAGONAL - STRAIGHT) * dx.min(dz)
        };
        let mut came: Table<Spot, (u32, Spot)> = Table::default();
        came.insert(start, (0, start));
        // Ties go to the one nearer the goal, then to the lower cell, so every run agrees.
        let mut queue = BinaryHeap::from([Reverse((left(&start), left(&start), start))]);
        let mut nearest = (left(&start), start);
        let mut looked = 0;
        while let Some(Reverse((total, togo, spot))) = queue.pop() {
            let cost = came[&spot].0;
            if total - togo > cost {
                continue; // a cheaper way here was already taken
            }
            nearest = nearest.min((togo, spot));
            looked += 1;
            if spot == goal || looked > MOST || (looked == DOUBT && self.apart(goal, start)) {
                break;
            }
            let (at, k) = spot;
            let floor = self.floors(at)[k as usize];
            let mut sides = [false; 4];
            for (i, (dx, dz)) in [(0, -1), (-1, 0), (1, 0), (0, 1)].into_iter().enumerate() {
                let to = [at[0] + dx, at[1] + dz];
                if let Some((k, _)) = self.step((at, floor), to) {
                    sides[i] = true;
                    let better = (cost + STRAIGHT, spot);
                    offer(&mut came, &mut queue, (to, k), better, left);
                }
            }
            for (dx, dz, a, b) in [(-1, -1, 0, 1), (1, -1, 0, 2), (-1, 1, 3, 1), (1, 1, 3, 2)] {
                let to = [at[0] + dx, at[1] + dz];
                if sides[a]
                    && sides[b]
                    && let Some((k, _)) = self.step((at, floor), to)
                {
                    let better = (cost + DIAGONAL, spot);
                    offer(&mut came, &mut queue, (to, k), better, left);
                }
            }
        }
        let end = if came.contains_key(&goal) && nearest.1 == goal {
            goal
        } else {
            nearest.1
        };
        let mut spots = vec![end];
        while spots[spots.len() - 1] != start {
            spots.push(came[&spots[spots.len() - 1]].1);
        }
        spots.reverse();
        (spots, end == goal)
    }
}

type Queue = BinaryHeap<Reverse<(u32, u32, Spot)>>;

/// Notes a way to `to`, if it's the cheapest so far.
fn offer(
    came: &mut Table<Spot, (u32, Spot)>,
    queue: &mut Queue,
    to: Spot,
    better: (u32, Spot),
    left: impl Fn(&Spot) -> u32,
) {
    if came.get(&to).is_none_or(|old| better.0 < old.0) {
        came.insert(to, better);
        queue.push(Reverse((better.0 + left(&to), left(&to), to)));
    }
}

/// A way over the ground.
#[derive(Debug, Clone, PartialEq)]
pub struct Way {
    /// The points on the ground to walk to in turn, straight from one to the next.
    pub points: Vec<[f32; 3]>,
    /// Whether it leads to the target. If not, it ends as near as the walker can get.
    pub whole: bool,
}

/// The way for the [`Walker`] `e` to the entity `target`, over everything with a `Body kind=fixed`:
/// around walls, and up and down steps and slopes that the walker can climb. It doesn't jump, and
/// other bodies aren't in its way. `None` when one of the two isn't over any ground.
///
/// It always gives the same way for the same scene.
pub fn way(world: &mut World, e: Entity, target: Entity) -> Option<Way> {
    let size = Size::of(world, e)?;
    let (from, to) = (feet(world, e)?, feet(world, target)?);
    let mut ground = world.remove_resource::<Ground>().unwrap_or_default();
    ground.refresh(world);
    let kept = ground.cells.iter().position(|(s, _)| *s == size);
    let cells = kept.map_or_else(Table::default, |i| ground.cells.swap_remove(i).1);
    let mut search = Search {
        ground: &ground,
        size,
        cell: size.cell(),
        cells,
    };
    let way = search.way(from, to);
    let mut cells = search.cells;
    // shortcut: a million cells are about 80 MB. A search of its own needs a fraction of that.
    if cells.len() > 1_000_000 {
        cells.clear();
    }
    // Few kinds of walkers are about at once.
    if ground.cells.len() >= 8 {
        ground.cells.remove(0);
    }
    ground.cells.push((size, cells));
    world.insert_resource(ground);
    way
}

impl Search<'_> {
    fn way(&mut self, from: [f32; 3], to: [f32; 3]) -> Option<Way> {
        let (start, goal) = (self.stand(from)?, self.stand(to)?);
        if self.straight(from, start, to, goal) {
            return Some(Way {
                points: vec![to],
                whole: true,
            });
        }
        let (spots, whole) = self.find(start, goal);
        let mut places: Vec<([f32; 3], Spot)> = Vec::with_capacity(spots.len() + 1);
        for s in &spots {
            places.push((self.place(*s), *s));
        }
        if whole
            && goal.0 == self.cell_of(to[0], to[2])
            && let Some(last) = places.last_mut()
        {
            (last.0[0], last.0[2]) = (to[0], to[2]);
        }
        // Walk straight to the farthest place that it can, then on from there.
        let mut points = Vec::new();
        let (mut at, mut i) = ((from, start), 0);
        while i < places.len() {
            let mut far = i;
            // Twice as far each time while it works, then the rest one by one.
            let mut leap = 1;
            while leap > 0 {
                let next = far + leap;
                if next < places.len() && self.straight(at.0, at.1, places[next].0, places[next].1)
                {
                    far = next;
                    leap *= 2;
                } else {
                    leap /= 2;
                }
            }
            at = places[far];
            points.push(at.0);
            i = far + 1;
        }
        Some(Way { points, whole })
    }
}
