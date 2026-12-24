//! Shadows of the 2D lights. For each light, how far it gets in every direction until something
//! with a [`Shadow`] is in the way, which the shader looks up for each pixel.

use noir_core::World;
use noir_core::components::{Angle, Position, Shadow, Sprite};
use noir_core::tilemap::Tilemap;
use std::f32::consts::{PI, TAU};
use std::sync::LazyLock;

/// Into how many directions each light is cut.
pub(crate) const STEPS: usize = 1024;

/// What a ray meets first: where it goes in, where it comes out again, how far the light gets into
/// it, and which straight side it hit. Between two rays that hit the same side, the shader knows
/// exactly where the side is.
pub(crate) type Hit = [f32; 4];

/// Farther than any light reaches.
const NOTHING: Hit = [1e9, 1e9, 1.0, 0.0];

/// Numbers of the sides of tiles start here, above those of all other things.
const TILE_SIDES: usize = 1 << 22;

struct Shape {
    at: [f32; 2],
    half: [f32; 2],
    /// Sine and cosine of how far it is turned.
    turn: (f32, f32),
    round: bool,
    depth: f32,
}

/// Everything that casts a shadow.
#[derive(Default)]
pub(crate) struct Casters<'w> {
    shapes: Vec<Shape>,
    maps: Vec<(Position, &'w Tilemap, f32)>,
    /// One entry for each time a ray goes through something, kept to use its memory again.
    spans: Vec<(usize, Hit)>,
}

impl<'w> Casters<'w> {
    /// The things with a [`Shadow`], or `None` without any.
    pub fn of(world: &'w World) -> Option<Self> {
        let mut c = Casters::default();
        for (e, s) in world.query::<Shadow>() {
            let Some(at) = world.get::<Position>(e) else {
                continue;
            };
            let depth = s.depth.max(0.001);
            if let Some(t) = world.get::<Tilemap>(e) {
                c.maps.push((*at, t, depth));
            }
            if let Some(b) = world.get::<Sprite>(e) {
                let mut half = [b.w.abs() / 2.0, b.h.abs() / 2.0];
                if s.round {
                    half = [half[0].min(half[1]); 2];
                }
                c.shapes.push(Shape {
                    at: [at.x, at.y],
                    half,
                    turn: world.get::<Angle>(e).map_or(0.0, |a| a.0).sin_cos(),
                    round: s.round,
                    depth,
                });
            }
        }
        (!c.shapes.is_empty() || !c.maps.is_empty()).then_some(c)
    }

    /// Adds what a light at `from` meets within `radius` to `out`, one [`Hit`] for each direction.
    pub fn look(&mut self, from: [f32; 2], radius: f32, out: &mut Vec<Hit>) {
        self.spans.clear();
        for (k, s) in self.shapes.iter().enumerate() {
            s.cross(from, radius, 1 + k * 4, &mut self.spans);
        }
        for (k, (at, map, depth)) in self.maps.iter().enumerate() {
            let first = TILE_SIDES + k % 32 * (1 << 18);
            tiles(
                map,
                [at.x, at.y],
                *depth,
                from,
                radius,
                first,
                &mut self.spans,
            );
        }
        let start = out.len();
        out.resize(start + STEPS, NOTHING);
        let out = &mut out[start..];
        for (i, hit) in &self.spans {
            if hit[0] < out[*i][0] {
                out[*i] = *hit;
            }
        }
        // Things without a gap between them are one. The light only gets a little into them, so it
        // doesn't matter that this finds the end of just a few in a row.
        for _ in 0..3 {
            for (i, [near, far, ..]) in &self.spans {
                let hit = &mut out[*i];
                if *near <= hit[1] + 0.01 {
                    hit[1] = hit[1].max(*far);
                }
            }
        }
    }
}

/// The direction of ray `i`. The shader turns a direction into the same `i`.
fn direction(i: usize) -> [f32; 2] {
    static ALL: LazyLock<Vec<[f32; 2]>> = LazyLock::new(|| {
        let angle = |i: usize| (i as f32 + 0.5) / STEPS as f32 * TAU - PI;
        let along = |i| angle(i).sin_cos();
        (0..STEPS).map(along).map(|(sin, cos)| [cos, sin]).collect()
    });
    ALL[i]
}

impl Shape {
    fn cross(&self, from: [f32; 2], radius: f32, side: usize, out: &mut Vec<(usize, Hit)>) {
        let to = [self.at[0] - from[0], self.at[1] - from[1]];
        let away = to[0].hypot(to[1]);
        let size = match self.round {
            true => self.half[0],
            false => self.half[0].hypot(self.half[1]),
        };
        // Also false for a place or size that isn't a number.
        let near = away - size < radius && size > 0.0;
        if !near {
            return;
        }
        let turned = |v: [f32; 2]| {
            let (sin, cos) = self.turn;
            [v[0] * cos + v[1] * sin, v[1] * cos - v[0] * sin]
        };
        let origin = turned(to).map(|v| -v);
        // A lamp shines out of what it is in, such as a lantern or whoever carries it.
        let inside = match self.round {
            true => away <= size,
            false => origin[0].abs() <= self.half[0] && origin[1].abs() <= self.half[1],
        };
        if inside {
            return;
        }
        let (first, count) = if away <= size {
            (0, STEPS)
        } else {
            let step = |angle: f32| (angle + PI) / TAU * STEPS as f32 - 0.5;
            let wide = (size / away).asin();
            let middle = to[1].atan2(to[0]);
            let first = step(middle - wide).floor();
            let last = step(middle + wide).ceil();
            let count = (last - first) as usize + 1;
            (
                (first as isize).rem_euclid(STEPS as isize) as usize,
                count.min(STEPS),
            )
        };
        for i in first..first + count {
            let i = i % STEPS;
            let along = direction(i);
            let hit = match self.round {
                true => {
                    let middle = to[0] * along[0] + to[1] * along[1];
                    let beside = to[0] * along[1] - to[1] * along[0];
                    let half = (size * size - beside * beside).max(0.0).sqrt();
                    (half > 0.0 && middle > 0.0).then_some((middle - half, middle + half, 0))
                }
                false => through_box(origin, turned(along), self.half),
            };
            if let Some((near, far, face)) = hit {
                out.push((i, [near, far, self.depth, (side + face) as f32]));
            }
        }
    }
}

/// Where a ray goes into a box around 0, 0 and out of it, and the side it goes in by.
fn through_box(origin: [f32; 2], along: [f32; 2], half: [f32; 2]) -> Option<(f32, f32, usize)> {
    let (mut near, mut far, mut face) = (0.0f32, f32::INFINITY, 0);
    for axis in 0..2 {
        if along[axis].abs() < 1e-7 {
            if origin[axis].abs() > half[axis] {
                return None;
            }
            continue;
        }
        let a = (-half[axis] - origin[axis]) / along[axis];
        let b = (half[axis] - origin[axis]) / along[axis];
        if a.min(b) > near {
            near = a.min(b);
            face = axis * 2 + usize::from(b < a);
        }
        far = far.min(a.max(b));
    }
    (near < far && near > 0.0).then_some((near, far, face))
}

/// Follows each ray over a map from tile to tile, up to the first solid ones.
fn tiles(
    map: &Tilemap,
    at: [f32; 2],
    depth: f32,
    from: [f32; 2],
    radius: f32,
    first: usize,
    out: &mut Vec<(usize, Hit)>,
) {
    let wide = map.rows.iter().map(Vec::len).max().unwrap_or(0) as f32;
    let high = map.rows.len() as f32;
    // In tiles, from the map's corner.
    let origin = [0, 1].map(|k| (from[k] - at[k]) / map.tile);
    let half = [wide / 2.0, high / 2.0];
    let reach = radius / map.tile;
    let near = |k: usize| (origin[k] - half[k]).abs() < half[k] + reach;
    if !(near(0) && near(1)) || map.solid.is_empty() {
        return;
    }
    // Which tiles near the light are solid.
    let low = [0, 1].map(|k| (origin[k] - reach).floor().max(0.0) as usize);
    let high = [0, 1].map(|k| (origin[k] + reach).ceil().clamp(0.0, 2.0 * half[k]) as usize);
    let across = high[0].saturating_sub(low[0]);
    let mut near = vec![false; across * high[1].saturating_sub(low[1])];
    for (row, near) in map.rows[low[1].min(high[1])..high[1]]
        .iter()
        .zip(near.chunks_mut(across.max(1)))
    {
        for (c, near) in row.iter().skip(low[0]).zip(near) {
            *near = map.solid.contains(*c);
        }
    }
    if !near.contains(&true) {
        return;
    }
    let solid = |cell: [i64; 2]| {
        let [x, y] = [0, 1].map(|k| (cell[k] - low[k] as i64) as usize);
        // A cell above the map is a huge number here, which `y * across` can't hold.
        x < across && y < near.len() && near.get(y * across + x).is_some_and(|s| *s)
    };
    let home = origin.map(|o| o.floor() as i64);
    for i in 0..STEPS {
        let along = direction(i);
        // From where the ray reaches the map to where it leaves it.
        let (mut t, mut end) = (0.0f32, reach);
        let mut axis = 0;
        for k in 0..2 {
            let size = 2.0 * half[k];
            if along[k].abs() < 1e-7 {
                if origin[k] < 0.0 || origin[k] > size {
                    end = -1.0;
                }
                continue;
            }
            let (a, b) = (-origin[k] / along[k], (size - origin[k]) / along[k]);
            if a.min(b) > t {
                t = a.min(b);
                axis = k;
            }
            end = end.min(a.max(b));
        }
        if t >= end {
            continue;
        }
        let mut cell = [0, 1].map(|k| {
            let v = origin[k] + along[k] * t;
            // On the map's edge, the tile is the one that the ray goes into.
            if t > 0.0 && k == axis {
                v.round() as i64 - i64::from(along[k] < 0.0)
            } else {
                v.floor() as i64
            }
        });
        let step = along.map(f32::signum);
        // How far the ray goes for each tile across, at most about a million times as far.
        let slow = along.map(|v| 1.0 / (v.abs().max(1e-6) * v.signum()));
        // The next line that it crosses each way, and how far that is.
        let mut line = [0, 1].map(|k| cell[k] as f32 + step[k].max(0.0));
        let mut next = [0, 1].map(|k| ((line[k] - origin[k]) * slow[k]).max(t));
        let mut hit: Option<(f32, usize)> = None;
        while t < end {
            // The light's own tile doesn't stop it, so a lamp can hang in a wall.
            let stops = solid(cell) && cell != home;
            match hit {
                None if stops => {
                    let tile = cell[axis].max(0) as usize & 0xffff;
                    hit = Some((t, first + axis * 0x10000 + tile));
                }
                Some(_) if !stops => break,
                _ => {}
            }
            // On to the nearer of the next two lines.
            axis = usize::from(next[1] < next[0]);
            t = next[axis];
            line[axis] += step[axis];
            next[axis] = (line[axis] - origin[axis]) * slow[axis];
            cell[axis] += step[axis] as i64;
        }
        if let Some((near, side)) = hit {
            // Solid up to the end of the light or the map: nothing behind it is lit.
            let far = if t >= end && end >= reach {
                1e9
            } else {
                t * map.tile
            };
            out.push((i, [near * map.tile, far, depth, side as f32]));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use noir_core::Rng;
    use noir_core::scene::{Registry, load};

    /// Walks along each ray in small steps and compares where it first meets something solid.
    #[test]
    fn rays_end_where_things_begin() {
        let mut rng = Rng::new(3);
        let mut between = |low: f32, high: f32| {
            low + (high - low) * (rng.next_u32() >> 8) as f32 / (1 << 24) as f32
        };
        let mut met = 0;
        for round in 0..12 {
            let mut scene = String::from(
                "noir-scene 1\n[map]\nPosition x=-13 y=7\nTilemap file=m.txt tile=6 solid=\"#\" legend=\"##ffffff\"\nShadow\n",
            );
            // Each with its middle, half size, turn, and whether it's round.
            let mut things = Vec::new();
            for i in 0..4 {
                let (x, y) = (between(-80.0, 80.0), between(-80.0, 80.0));
                let (w, h) = (between(4.0, 40.0), between(4.0, 40.0));
                let (deg, round) = (between(0.0, 360.0), i == 3);
                scene += &format!(
                    "[t{i}]\nPosition x={x} y={y}\nAngle deg={deg}\nSprite w={w} h={h}\nShadow round={round}\n"
                );
                let half = if round {
                    [w.min(h) / 2.0; 2]
                } else {
                    [w / 2.0, h / 2.0]
                };
                things.push(([x, y], half, deg.to_radians(), round));
            }
            let rows: Vec<Vec<char>> = (0..9)
                .map(|_| {
                    (0..11)
                        .map(|_| if between(0.0, 1.0) < 0.15 { '#' } else { '.' })
                        .collect()
                })
                .collect();
            let mut s = load(&scene, &Registry::new(), 0).unwrap();
            let map = s.world.entities_with::<Tilemap>()[0];
            s.world.get_mut::<Tilemap>(map).unwrap().rows = rows.clone();
            let from = [between(-60.0, 60.0), between(-60.0, 60.0)];
            let tile = |p: [f32; 2]| {
                let c = [(p[0] + 13.0) / 6.0, (p[1] - 7.0) / 6.0].map(|v| v.floor() as i64);
                let row = rows.get(usize::try_from(c[1]).ok()?)?;
                (*row.get(usize::try_from(c[0]).ok()?)? == '#').then_some(c)
            };
            let holds = |(at, half, turn, round): &([f32; 2], [f32; 2], f32, bool), p: [f32; 2]| {
                let d = [p[0] - at[0], p[1] - at[1]];
                if *round {
                    return d[0].hypot(d[1]) < half[0];
                }
                let (sin, cos) = turn.sin_cos();
                (d[0] * cos + d[1] * sin).abs() < half[0]
                    && (d[1] * cos - d[0] * sin).abs() < half[1]
            };
            let others: Vec<_> = things.iter().filter(|t| !holds(t, from)).collect();
            let solid = |p: [f32; 2]| {
                tile(p).is_some_and(|c| Some(c) != tile(from)) || others.iter().any(|t| holds(t, p))
            };
            let mut hits = Vec::new();
            Casters::of(&s.world).unwrap().look(from, 100.0, &mut hits);
            assert_eq!(hits.len(), STEPS);
            for (i, hit) in hits.iter().enumerate().step_by(7) {
                // The steps below are too coarse for a corner that is only grazed.
                if hit[1] - hit[0] < 0.06 {
                    continue;
                }
                let along = direction(i);
                let at = |t: f32| [from[0] + along[0] * t, from[1] + along[1] * t];
                let walk = (0..4000).map(|k| k as f32 * 0.025);
                let mut inside = walk.filter(|t| solid(at(*t)));
                match inside.next() {
                    None => {}
                    Some(t) => {
                        met += 1;
                        assert!(
                            hit[0] <= t + 0.03 && t <= hit[0] + 0.06,
                            "{round} {i}: {t} {hit:?}"
                        );
                        // It ends where no other thing goes on. Of a map, only the first tiles count.
                        let behind = at(hit[1] + 0.03);
                        let goes_on = others.iter().any(|t| holds(t, behind));
                        assert!(!goes_on, "{round} {i}: {hit:?}");
                    }
                }
                // And nothing is made up.
                if hit[0] < 99.0 {
                    assert!(solid(at(hit[0] + 0.05)), "{round} {i}: {hit:?}");
                }
            }
        }
        assert!(met > 400, "{met}");
    }

    #[test]
    fn odd_numbers_cast_nothing() {
        let mut s = load(
            "noir-scene 1\n[a]\nPosition\nSprite w=8 h=8\nShadow\n[b]\nPosition x=30\nSprite w=8 h=8\nShadow round=true depth=0\n",
            &Registry::new(),
            0,
        )
        .unwrap();
        let mut hits = Vec::new();
        for (x, w) in [
            (f32::NAN, 8.0),
            (1.0, f32::NAN),
            (f32::INFINITY, 8.0),
            (20.0, 0.0),
            (20.0, f32::INFINITY),
        ] {
            for e in s.world.entities_with::<Shadow>() {
                s.world.get_mut::<Position>(e).unwrap().x = x;
                s.world.get_mut::<Sprite>(e).unwrap().w = w;
            }
            for from in [[0.0, 0.0], [f32::NAN, 0.0], [1e30, 0.0]] {
                for radius in [50.0, 0.0, -1.0, f32::NAN, f32::INFINITY] {
                    Casters::of(&s.world).unwrap().look(from, radius, &mut hits);
                }
            }
        }
        assert_eq!(hits.len(), 5 * 3 * 5 * STEPS);
    }

    #[test]
    #[ignore = "prints times"]
    fn how_long_shadows_take() {
        let mut scene = String::from(
            "noir-scene 1\n[map]\nPosition\nTilemap file=m.txt tile=8 solid=\"#\"\nShadow\n",
        );
        for i in 0..1000 {
            let (x, y) = (i * 37 % 640, i * 91 % 360);
            scene += &format!("[t{i}]\nPosition x={x} y={y}\nSprite w=8 h=8\nShadow\n");
        }
        let mut s = load(&scene, &Registry::new(), 0).unwrap();
        let map = s.world.entities_with::<Tilemap>()[0];
        for things in [1000, 100, 0] {
            for (what, every) in [("few walls", 97), ("no walls", usize::MAX)] {
                let row = |r: usize| {
                    (0..80).map(move |c| if (r * 80 + c) % every == 1 { '#' } else { '.' })
                };
                s.world.get_mut::<Tilemap>(map).unwrap().rows =
                    (0..45).map(|r| row(r).collect()).collect();
                let mut casters = Casters::of(&s.world).unwrap();
                casters.shapes.truncate(things);
                let start = std::time::Instant::now();
                let mut out = Vec::new();
                for i in 0..160 {
                    out.clear();
                    casters.look([i as f32 * 4.0, i as f32 * 2.0], 150.0, &mut out);
                }
                println!(
                    "{things} things, {what}: {:?} for 16 lights",
                    start.elapsed() / 10
                );
            }
        }
    }
}
