//! Finding a way around walls, on the grid of a [`Tilemap`].
//!
//! [`path`] gives the corners to walk through, and [`clear`] says whether a
//! straight line is free. Both work with the tiles their map calls `solid`,
//! as they are now, so a dug wall or a closed door counts at once.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use crate::World;
use crate::components::Position;
use crate::tilemap::{Maps, Tilemap};

/// Steps cost this along a row or column.
const STRAIGHT: u32 = 10;
/// And this diagonally: 10 times the square root of 2, near enough.
const DIAGONAL: u32 = 14;

/// Whether a box of `size` can slide straight from `from` to `to` without
/// touching a solid tile. With a size of 0 it's a line of sight.
pub fn clear(world: &World, from: [f32; 2], to: [f32; 2], size: [f32; 2]) -> bool {
    clear_in(&Maps::of(world), from, to, size)
}

fn clear_in(maps: &Maps, from: [f32; 2], to: [f32; 2], [w, h]: [f32; 2]) -> bool {
    let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
    // Close enough together that no tile's corner fits between two boxes unseen by much.
    let step = maps.smallest_tile() / 16.0;
    let n = (dx.abs().max(dy.abs()) / step).ceil().max(1.0) as u32;
    (0..=n).all(|i| {
        let t = i as f32 / n as f32;
        !maps.solid([from[0] + dx * t, from[1] + dy * t, w, h])
    })
}

/// The shortest way for a box of `size` from `from` to `to` around solid
/// tiles: the points to walk to in turn, straight from one to the next,
/// ending at `to`. `None` if there is no way, or `from` isn't on a tilemap.
///
/// It moves in eight directions from tile to tile, never cuts a corner, and
/// always gives the same path for the same map.
pub fn path(world: &World, from: [f32; 2], to: [f32; 2], size: [f32; 2]) -> Option<Vec<[f32; 2]>> {
    let maps = Maps::of(world);
    if maps.solid([to[0], to[1], size[0], size[1]]) {
        return None;
    }
    if clear_in(&maps, from, to, size) {
        return Some(vec![to]);
    }
    let (origin, map) = maps.under(from)?;
    let (cols, rows) = (
        map.rows.iter().map(Vec::len).max().unwrap_or(0) as i64,
        map.rows.len() as i64,
    );
    let cell = |p: [f32; 2]| {
        let c = ((p[0] - origin.x) / map.tile).floor() as i64;
        let r = ((p[1] - origin.y) / map.tile).floor() as i64;
        ((0..cols).contains(&c) && (0..rows).contains(&r)).then_some((r * cols + c) as usize)
    };
    let (start, goal) = (cell(from)?, cell(to)?);
    let center = |i: usize| {
        let (r, c) = (i as i64 / cols, i as i64 % cols);
        [
            origin.x + (c as f32 + 0.5) * map.tile,
            origin.y + (r as f32 + 0.5) * map.tile,
        ]
    };
    let cells = search(start, goal, (cols, rows), |i| {
        let [x, y] = center(i);
        // The two ends hold already, even off-center against a wall.
        i == start || i == goal || !maps.solid([x, y, size[0], size[1]])
    })?;
    // Walk straight to the farthest point in sight, then on from there.
    let mut points: Vec<[f32; 2]> = cells.iter().map(|&i| center(i)).collect();
    points.push(to);
    let (mut out, mut at, mut i) = (Vec::new(), from, 0);
    while i < points.len() {
        let mut far = i;
        while far + 1 < points.len() && clear_in(&maps, at, points[far + 1], size) {
            far += 1;
        }
        at = points[far];
        out.push(at);
        i = far + 1;
    }
    Some(out)
}

/// A* over a grid; the cells from `start` to `goal`, both included.
fn search(
    start: usize,
    goal: usize,
    (cols, rows): (i64, i64),
    open: impl Fn(usize) -> bool,
) -> Option<Vec<usize>> {
    let at = |i: usize| (i as i64 % cols, i as i64 / cols);
    let left = |i: usize| {
        let ((x, y), (gx, gy)) = (at(i), at(goal));
        let (dx, dy) = (x.abs_diff(gx) as u32, y.abs_diff(gy) as u32);
        STRAIGHT * dx.max(dy) + (DIAGONAL - STRAIGHT) * dx.min(dy)
    };
    let n = (cols * rows) as usize;
    let mut cost = vec![u32::MAX; n];
    let mut came = vec![usize::MAX; n];
    // Ties go to the cell nearer the goal, then to the lower index, so every run agrees.
    let mut queue = BinaryHeap::from([Reverse((left(start), left(start), start))]);
    cost[start] = 0;
    while let Some(Reverse((total, togo, i))) = queue.pop() {
        if i == goal {
            let mut cells = vec![goal];
            while cells[cells.len() - 1] != start {
                cells.push(came[cells[cells.len() - 1]]);
            }
            cells.reverse();
            return Some(cells);
        }
        if total - togo > cost[i] {
            continue; // a cheaper way here was already taken
        }
        let (x, y) = at(i);
        let step = |dx: i64, dy: i64| {
            let (x, y) = (x + dx, y + dy);
            let inside = (0..cols).contains(&x) && (0..rows).contains(&y);
            inside
                .then_some((y * cols + x) as usize)
                .filter(|&j| open(j))
        };
        for (dx, dy) in [
            (0, -1),
            (-1, 0),
            (1, 0),
            (0, 1),
            (-1, -1),
            (1, -1),
            (-1, 1),
            (1, 1),
        ] {
            let diagonal = dx != 0 && dy != 0;
            let Some(j) = step(dx, dy) else { continue };
            if diagonal && (step(dx, 0).is_none() || step(0, dy).is_none()) {
                continue;
            }
            let c = cost[i] + if diagonal { DIAGONAL } else { STRAIGHT };
            if c < cost[j] {
                (cost[j], came[j]) = (c, i);
                queue.push(Reverse((c + left(j), left(j), j)));
            }
        }
    }
    None
}

impl<'w> Maps<'w> {
    /// The first map that `p` is on.
    fn under(&self, p: [f32; 2]) -> Option<(Position, &'w Tilemap)> {
        self.0.iter().copied().find(|(o, t)| {
            let wide = t.rows.iter().map(Vec::len).max().unwrap_or(0);
            let (x, y) = ((p[0] - o.x) / t.tile, (p[1] - o.y) / t.tile);
            x >= 0.0 && y >= 0.0 && x < wide as f32 && y < t.rows.len() as f32
        })
    }

    fn smallest_tile(&self) -> f32 {
        self.0
            .iter()
            .map(|(_, t)| t.tile)
            .fold(f32::INFINITY, f32::min)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world(rows: &str) -> World {
        let mut w = World::new(0);
        let e = w.spawn();
        w.insert(e, Position { x: 100.0, y: 0.0 });
        let mut t = Tilemap {
            tile: 10.0,
            solid: "#".into(),
            ..Default::default()
        };
        t.fill(rows);
        w.insert(e, t);
        w
    }

    fn at(c: usize, r: usize) -> [f32; 2] {
        [105.0 + 10.0 * c as f32, 5.0 + 10.0 * r as f32]
    }

    #[test]
    fn walks_around_a_wall() {
        let w = world(".....\n.###.\n...#.\n.###.\n.....\n");
        let size = [8.0, 8.0];
        let p = path(&w, at(2, 2), at(4, 2), size).unwrap();
        let mut from = at(2, 2);
        for &to in &p {
            assert!(clear(&w, from, to, size), "{from:?} to {to:?} in {p:?}");
            from = to;
        }
        assert_eq!(from, at(4, 2));
        // Up and down are equally far; it always picks the same one.
        assert_eq!(p, path(&w, at(2, 2), at(4, 2), size).unwrap());
        // In plain sight, it's one straight walk.
        assert_eq!(path(&w, at(0, 0), at(4, 0), size).unwrap(), [at(4, 0)]);
    }

    #[test]
    fn says_when_there_is_no_way() {
        let w = world("..#..\n..#..\n..#..\n");
        let size = [4.0, 4.0];
        assert_eq!(path(&w, at(0, 0), at(4, 0), size), None);
        assert_eq!(path(&w, at(0, 0), at(2, 0), size), None, "into a wall");
        assert_eq!(
            path(&w, [0.0, 0.0], at(4, 0), [0.0; 2]),
            None,
            "off the map"
        );
        // A diagonal gap is too tight, and a gap one tile wide stops a wider box.
        let w = world(".#\n#.\n");
        assert_eq!(path(&w, at(0, 0), at(1, 1), size), None);
        let w = world("...\n#.#\n...\n");
        assert!(path(&w, at(0, 0), at(0, 2), size).is_some());
        assert_eq!(path(&w, [110.0, 5.0], [110.0, 25.0], [14.0, 8.0]), None);
        // With no tilemap, nothing is in the way.
        let empty = World::new(0);
        assert_eq!(path(&empty, [0.0; 2], [9.0; 2], size), Some(vec![[9.0; 2]]));
    }

    #[test]
    fn paths_are_as_short_as_a_full_search_finds() {
        // Random maps against Dijkstra done the slow way: relax until nothing changes.
        let mut rng = crate::Rng::new(5);
        for _ in 0..200 {
            let open: Vec<bool> = (0..64).map(|_| rng.next_f32() > 0.35).collect();
            let free = |i: usize| i == 0 || i == 63 || open[i];
            let mut best = vec![u32::MAX; 64];
            best[0] = 0;
            loop {
                let before = best.clone();
                for i in (0..64).filter(|&i| before[i] != u32::MAX) {
                    let (x, y) = (i as i64 % 8, i as i64 / 8);
                    for (dx, dy) in (-1..=1).flat_map(|a| (-1..=1).map(move |b| (a, b))) {
                        let to = |dx: i64, dy: i64| {
                            let (x, y) = (x + dx, y + dy);
                            ((0..8).contains(&x) && (0..8).contains(&y))
                                .then_some((y * 8 + x) as usize)
                                .filter(|&j| free(j))
                        };
                        if let (Some(j), Some(_), Some(_)) = (to(dx, dy), to(dx, 0), to(0, dy)) {
                            let c = if dx != 0 && dy != 0 {
                                DIAGONAL
                            } else {
                                STRAIGHT
                            };
                            best[j] = best[j].min(before[i] + c);
                        }
                    }
                }
                if best == before {
                    break;
                }
            }
            let found = search(0, 63, (8, 8), free);
            let cost = found.map_or(u32::MAX, |p| {
                p.windows(2)
                    .map(|s| {
                        let d = s[0].abs_diff(s[1]);
                        if d == 1 || d == 8 { STRAIGHT } else { DIAGONAL }
                    })
                    .sum()
            });
            assert_eq!(cost, best[63]);
        }
    }
}
