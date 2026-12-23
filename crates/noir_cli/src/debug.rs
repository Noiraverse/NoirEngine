//! The debug view: outlines of what the physics sees, names, and numbers,
//! drawn over a frame. It reads the world and never changes it.

use std::time::{Duration, Instant};

use noir_core::components::{Anchor, Angle, Name, Position, Sprite as Picture};
use noir_core::space::Transform;
use noir_core::tilemap::Tilemap;
use noir_core::{Entity, Profile, Schedule, World};
use noir_physics::space3d::{Collider3d, Shape3d};
use noir_physics::{Body, BodyKind, Collider, Shape};
use noir_render::{Frame, Sprite, font};

const MOVES: [f32; 4] = [0.1, 1.0, 0.25, 1.0];
const PLACED: [f32; 4] = [0.1, 0.6, 1.0, 1.0];
const FIXED: [f32; 4] = [0.6, 0.65, 0.75, 1.0];
const SENSOR: [f32; 4] = [1.0, 0.75, 0.05, 1.0];
/// Something without a collider.
const PLAIN: [f32; 4] = [0.75, 0.3, 0.9, 1.0];
/// A collider without a `Body`, which nothing can touch.
const DEAD: [f32; 4] = [1.0, 0.1, 0.1, 1.0];

/// Straight lines a circle is drawn with.
const ROUND: usize = 20;
/// How many systems the numbers list.
const SLOWEST: usize = 6;

/// Draws lines and text in screen pixels over a frame.
struct Pen<'a> {
    frame: &'a mut Frame,
    /// The top-left corner of the view, and world units per pixel.
    corner: [f32; 2],
    unit: [f32; 2],
    size: [f32; 2],
    /// The thickness of a line, in pixels.
    thick: f32,
}

impl Pen<'_> {
    fn world(&self, [x, y]: [f32; 2]) -> [f32; 2] {
        [
            self.corner[0] + x * self.unit[0],
            self.corner[1] + y * self.unit[1],
        ]
    }

    /// The pixel over a world point.
    fn pixel(&self, x: f32, y: f32) -> [f32; 2] {
        [
            (x - self.corner[0]) / self.unit[0],
            (y - self.corner[1]) / self.unit[1],
        ]
    }

    fn line(&mut self, a: [f32; 2], b: [f32; 2], color: [f32; 4]) {
        // Lines wholly past one side of the screen don't show.
        let off = |i: usize| a[i].max(b[i]) < 0.0 || a[i].min(b[i]) > self.size[i];
        if off(0) || off(1) || !(a[0] + a[1] + b[0] + b[1]).is_finite() {
            return;
        }
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let long = dx.hypot(dy) + self.thick;
        let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
        let corner = self.world([mid[0] - long / 2.0, mid[1] - self.thick / 2.0]);
        let size = [long * self.unit[0], self.thick * self.unit[1]];
        self.frame.sprites.push(Sprite {
            angle: dy.atan2(dx),
            ..Sprite::rect(corner, size, color)
        });
    }

    fn closed(&mut self, points: &[[f32; 2]], color: [f32; 4]) {
        for (i, p) in points.iter().enumerate() {
            self.line(*p, points[(i + 1) % points.len()], color);
        }
    }

    /// Text with its top-left corner at `at`, `scale` pixels per font pixel.
    fn text(&mut self, text: &str, at: [f32; 2], scale: f32, color: [f32; 4]) {
        let (w, h) = font::measure(text);
        let middle = [
            at[0] + w as f32 * scale / 2.0,
            at[1] + h as f32 * scale / 2.0,
        ];
        let middle = self.world(middle);
        let letters = font::text_sprites(text, middle, scale * self.unit[0], color);
        self.frame.sprites.extend(letters);
    }

    /// A dark box behind text of this many letters and lines.
    fn band(&mut self, at: [f32; 2], letters: usize, lines: usize, scale: f32) {
        let w = (letters as f32 * font::ADVANCE as f32 + 1.0) * scale;
        let h = lines as f32 * LINE * scale;
        let corner = self.world([at[0] - scale, at[1] - scale]);
        let size = [w * self.unit[0], h * self.unit[1]];
        let back = Sprite::rect(corner, size, [0.0, 0.0, 0.0, 0.7]);
        self.frame.sprites.push(back);
    }
}

/// From one line of text to the next, in font pixels.
const LINE: f32 = font::GLYPH_H as f32 + 2.0;

fn color(world: &World, e: Entity, sensor: bool) -> [f32; 4] {
    match world.get::<Body>(e).map(|b| b.kind) {
        None => DEAD,
        Some(_) if sensor => SENSOR,
        Some(BodyKind::Dynamic) => MOVES,
        Some(BodyKind::Kinematic) => PLACED,
        Some(BodyKind::Fixed) => FIXED,
    }
}

/// Draws the debug view over `frame`, which is for a screen `size` pixels
/// big: outlines and names, then `lines` under the frame's own numbers.
pub fn draw(frame: &mut Frame, world: &World, size: [f32; 2], lines: &[String]) {
    let size = size.map(|s| s.max(1.0));
    let camera = frame.camera;
    let small = (size[0] / 640.0).round().max(1.0);
    let mut pen = Pen {
        corner: [0, 1].map(|i| camera.center[i] - camera.view_size[i] / 2.0),
        unit: [0, 1].map(|i| camera.view_size[i] / size[i]),
        size,
        thick: small,
        frame,
    };
    tiles(&mut pen, world);
    // Where each thing's name goes, and its color.
    let mut names: Vec<(Entity, [f32; 2], [f32; 4])> = Vec::new();
    flat(&mut pen, world, &mut names);
    if let Some(m) = pen.frame.scene3d.as_ref().map(|s| s.view_proj) {
        solid(&mut pen, world, &m, &mut names);
    }
    for (e, at, color) in names {
        let Some(Name(name)) = world.get::<Name>(e) else {
            continue;
        };
        let at = [at[0], at[1] - LINE * small];
        pen.band(at, name.chars().count(), 1, small);
        pen.text(name, at, small, color);
    }
    let mut all = vec![format!(
        "FRAME {}  THINGS {}  BODIES {}",
        world.frame(),
        world.len(),
        world.view::<Body>().len()
    )];
    all.extend_from_slice(lines);
    let scale = small.max(2.0);
    let wide = all.iter().map(|l| l.chars().count()).max().unwrap_or(0);
    // At the bottom, because most games have their score at the top.
    let at = [scale, pen.size[1] - (all.len() as f32 * LINE - 1.0) * scale];
    pen.band(at, wide, all.len(), scale);
    for (i, line) in all.iter().enumerate() {
        let at = [at[0], at[1] + i as f32 * LINE * scale];
        pen.text(line, at, scale, [1.0; 4]);
    }
}

/// The edges between solid tiles and the rest.
fn tiles(pen: &mut Pen, world: &World) {
    for (e, map) in world.query::<Tilemap>() {
        let Some(o) = world.get::<Position>(e).filter(|_| map.tile > 0.0) else {
            continue;
        };
        let solid = |r: i64, c: i64| {
            let row = usize::try_from(r).ok().and_then(|r| map.rows.get(r));
            let tile = row.and_then(|row| row.get(usize::try_from(c).ok()?));
            tile.is_some_and(|t| map.solid.contains(*t))
        };
        let end = pen.world(pen.size);
        let start = pen.corner;
        let first = |i: usize, o: f32| (((start[i] - o) / map.tile).floor() as i64).max(0);
        let last = |i: usize, o: f32, n: usize| {
            (((end[i] - o) / map.tile).floor() as i64).min(n as i64 - 1)
        };
        for r in first(1, o.y)..=last(1, o.y, map.rows.len()) {
            for c in first(0, o.x)..=last(0, o.x, map.rows[r as usize].len()) {
                if !solid(r, c) {
                    continue;
                }
                let corner = |r: i64, c: i64| {
                    pen.pixel(o.x + c as f32 * map.tile, o.y + r as f32 * map.tile)
                };
                let (a, b) = (corner(r, c), corner(r, c + 1));
                let (d, f) = (corner(r + 1, c), corner(r + 1, c + 1));
                let edges = [
                    (solid(r - 1, c), a, b),
                    (solid(r + 1, c), d, f),
                    (solid(r, c - 1), a, d),
                    (solid(r, c + 1), b, f),
                ];
                for (_, from, to) in edges.iter().filter(|(inside, ..)| !inside) {
                    pen.line(*from, *to, FIXED);
                }
            }
        }
    }
}

type Names = Vec<(Entity, [f32; 2], [f32; 4])>;

/// Outlines of the 2D colliders, or of the picture of what has none.
fn flat(pen: &mut Pen, world: &World, names: &mut Names) {
    let colliders = world.view::<Collider>();
    let anchors = world.view::<Anchor>();
    let sprites = world.view::<Picture>();
    for (e, p) in world.query::<Position>() {
        // Things pinned to the screen aren't at their Position.
        if anchors.get(e).is_some() || world.get::<Tilemap>(e).is_some() {
            continue;
        }
        let (sin, cos) = world.get::<Angle>(e).map_or(0.0, |a| a.0).sin_cos();
        let at = |x: f32, y: f32| pen.pixel(p.x + x * cos - y * sin, p.y + x * sin + y * cos);
        let Some(c) = colliders.get(e) else {
            // Rules often go by the size of the picture.
            if let Some(s) = sprites.get(e) {
                let (w, h) = (s.w / 2.0, s.h / 2.0);
                let points = [at(-w, -h), at(w, -h), at(w, h), at(-w, h)];
                pen.closed(&points, PLAIN);
                name_over(pen, &points, e, PLAIN, names);
            } else if world.get::<Name>(e).is_some() {
                mark(pen, at(0.0, 0.0), e, names);
            }
            continue;
        };
        let tint = color(world, e, c.sensor);
        let points: Vec<_> = match c.shape {
            Shape::Box { w, h } => {
                let (w, h) = (w / 2.0, h / 2.0);
                vec![at(-w, -h), at(w, -h), at(w, h), at(-w, h)]
            }
            Shape::Ball { r } => circle().map(|(s, c)| at(r * c, r * s)).collect(),
        };
        // A spoke shows how far a ball has turned.
        let spoke = match c.shape {
            Shape::Ball { r } => Some((at(0.0, 0.0), at(r, 0.0))),
            Shape::Box { .. } => None,
        };
        pen.closed(&points, tint);
        if let Some((a, b)) = spoke {
            pen.line(a, b, tint);
        }
        name_over(pen, &points, e, tint, names);
    }
}

fn circle() -> impl Iterator<Item = (f32, f32)> {
    (0..ROUND).map(|i| (i as f32 / ROUND as f32 * std::f32::consts::TAU).sin_cos())
}

/// A small cross, for a thing without a shape.
fn mark(pen: &mut Pen, [x, y]: [f32; 2], e: Entity, names: &mut Names) {
    let r = 3.0 * pen.thick;
    pen.line([x - r, y], [x + r, y], PLAIN);
    pen.line([x, y - r], [x, y + r], PLAIN);
    name_over(pen, &[[x - r, y - r]], e, PLAIN, names);
}

/// Puts the name over the highest of these points, if the shape is on the
/// screen, and keeps it there.
fn name_over(pen: &Pen, points: &[[f32; 2]], e: Entity, tint: [f32; 4], names: &mut Names) {
    let least = |i: usize| points.iter().map(|p| p[i]).fold(f32::INFINITY, f32::min);
    let most = |i: usize| {
        points
            .iter()
            .map(|p| p[i])
            .fold(f32::NEG_INFINITY, f32::max)
    };
    let shown = [0, 1]
        .iter()
        .all(|&i| most(i) >= 0.0 && least(i) <= pen.size[i]);
    let top = points
        .iter()
        .min_by(|a, b| a[1].total_cmp(&b[1]).then(a[0].total_cmp(&b[0])));
    if let Some([x, y]) = top.filter(|_| shown) {
        let room = (LINE + 1.0) * pen.thick;
        names.push((e, [x.max(pen.thick), y.max(room)], tint));
    }
}

/// Outlines of the 3D colliders, seen through the camera of `m`.
fn solid(pen: &mut Pen, world: &World, m: &[[f32; 4]; 4], names: &mut Names) {
    let colliders = world.view::<Collider3d>();
    for (e, t) in world.query::<Transform>() {
        let turn = Turn::of(t);
        let clip = |p: [f32; 3]| {
            let p = turn.apply(p);
            let row = |i: usize| m[0][i] * p[0] + m[1][i] * p[1] + m[2][i] * p[2] + m[3][i];
            [row(0), row(1), row(3)]
        };
        let size = pen.size;
        let pixel =
            |[x, y, w]: [f32; 3]| [(x / w / 2.0 + 0.5) * size[0], (0.5 - y / w / 2.0) * size[1]];
        let Some(c) = colliders.get(e) else {
            let at = clip([0.0; 3]);
            if world.get::<Name>(e).is_some() && at[2] > NEAR {
                mark(pen, pixel(at), e, names);
            }
            continue;
        };
        let tint = color(world, e, c.sensor);
        let mut points = Vec::new();
        for [a, b] in edges(c.shape) {
            let (mut a, mut b) = (clip(a), clip(b));
            // The part behind the camera would show mirrored.
            if a[2] < NEAR && b[2] < NEAR {
                continue;
            }
            if a[2] < NEAR {
                std::mem::swap(&mut a, &mut b);
            }
            if b[2] < NEAR {
                let k = (a[2] - NEAR) / (a[2] - b[2]);
                b = [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * k);
            }
            let (a, b) = (pixel(a), pixel(b));
            pen.line(a, b, tint);
            points.extend([a, b]);
        }
        if !points.is_empty() {
            name_over(pen, &points, e, tint, names);
        }
    }
}

/// Points closer to the camera than this aren't drawn.
const NEAR: f32 = 0.05;

/// The lines that show a 3D shape, around its middle.
fn edges(shape: Shape3d) -> Vec<[[f32; 3]; 2]> {
    let mut out = Vec::new();
    let mut ring = |point: &dyn Fn(f32, f32) -> [f32; 3]| {
        let all: Vec<_> = circle().map(|(s, c)| point(s, c)).collect();
        out.extend((0..ROUND).map(|i| [all[i], all[(i + 1) % ROUND]]));
    };
    match shape {
        Shape3d::Box { w, h, d } => {
            let half = [w / 2.0, h / 2.0, d / 2.0];
            let corner =
                |i: usize| [0, 1, 2].map(|k| if i >> k & 1 == 1 { half[k] } else { -half[k] });
            for i in 0..8 {
                for k in (0..3).filter(|k| i >> k & 1 == 0) {
                    out.push([corner(i), corner(i | 1 << k)]);
                }
            }
        }
        Shape3d::Ball { r } => {
            ring(&|s, c| [r * c, r * s, 0.0]);
            ring(&|s, c| [r * c, 0.0, r * s]);
            ring(&|s, c| [0.0, r * c, r * s]);
        }
        Shape3d::Capsule { r, h } => {
            let half = (h / 2.0 - r).max(0.0);
            let end = |s: f32| half.copysign(s);
            ring(&|s, c| [r * c, half, r * s]);
            ring(&|s, c| [r * c, -half, r * s]);
            // Two outlines from the side: a half circle at each end, joined.
            ring(&|s, c| [r * c, r * s + end(s), 0.0]);
            ring(&|s, c| [0.0, r * s + end(s), r * c]);
        }
    }
    out
}

/// A `Transform`'s turn and place, without its scale: colliders have a size
/// of their own. Yaw about Y, then pitch about X, then roll about Z.
struct Turn {
    at: [f32; 3],
    yaw: (f32, f32),
    pitch: (f32, f32),
    roll: (f32, f32),
}

impl Turn {
    fn of(t: &Transform) -> Turn {
        let part = |deg: f32| deg.to_radians().sin_cos();
        Turn {
            at: [t.x, t.y, t.z],
            yaw: part(t.yaw),
            pitch: part(t.pitch),
            roll: part(t.roll),
        }
    }

    fn apply(&self, [x, y, z]: [f32; 3]) -> [f32; 3] {
        let (s, c) = self.roll;
        let (x, y) = (x * c - y * s, x * s + y * c);
        let (s, c) = self.pitch;
        let (y, z) = (y * c - z * s, y * s + z * c);
        let (s, c) = self.yaw;
        let (x, z) = (x * c + z * s, z * c - x * s);
        [x + self.at[0], y + self.at[1], z + self.at[2]]
    }
}

/// Counts frames and times systems while the debug view is open in a window.
#[derive(Default)]
pub struct Meter {
    /// What it says now: new twice a second, so that it can be read.
    pub lines: Vec<String>,
    /// When this count began and when the last frame was shown.
    since: Option<(Instant, Instant)>,
    frames: u32,
    longest: Duration,
    drawing: Duration,
    /// The system times when this count began.
    before: Profile,
}

impl Meter {
    /// A frame was shown, and took `drawing` to put together.
    pub fn frame(&mut self, now: Instant, drawing: Duration, schedule: &mut Schedule) {
        let Some((began, last)) = self.since else {
            self.start(now, schedule);
            return;
        };
        self.frames += 1;
        self.longest = self.longest.max(now - last);
        self.drawing += drawing;
        self.since = Some((began, now));
        let took = now - began;
        if took < Duration::from_millis(500) {
            return;
        }
        let ms = |d: Duration, n: u64| d.as_secs_f64() * 1000.0 / n.max(1) as f64;
        self.lines = vec![
            format!(
                "{:.0} FPS  LONGEST {:.1} MS",
                f64::from(self.frames) / took.as_secs_f64(),
                ms(self.longest, 1)
            ),
            format!("{:.2} MS DRAWING", ms(self.drawing, self.frames.into())),
        ];
        // The schedule is a new one after some reloads, without times.
        if let Some(p) = schedule.profile() {
            let steps = p.frames.saturating_sub(self.before.frames);
            let mut step = Duration::ZERO;
            let mut systems: Vec<_> = (p.systems.iter())
                .map(|t| {
                    let before = self.before.systems.iter().find(|b| b.name == t.name);
                    let spent = t
                        .total
                        .saturating_sub(before.map_or(Duration::ZERO, |b| b.total));
                    (spent, t.name)
                })
                .inspect(|(spent, _)| step += *spent)
                .filter(|(spent, _)| ms(*spent, steps) >= 0.005)
                .collect();
            systems.sort_by_key(|(spent, _)| std::cmp::Reverse(*spent));
            self.lines.push(format!("{:.2} MS A STEP", ms(step, steps)));
            for (spent, name) in systems.into_iter().take(SLOWEST) {
                let line = format!("  {:.2} {}", ms(spent, steps), name.replace('_', " "));
                self.lines.push(line);
            }
        }
        self.start(now, schedule);
    }

    fn start(&mut self, now: Instant, schedule: &mut Schedule) {
        if schedule.profile().is_none() {
            schedule.measure();
        }
        *self = Meter {
            lines: std::mem::take(&mut self.lines),
            since: Some((now, now)),
            before: schedule.profile().unwrap_or_default(),
            ..Meter::default()
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use noir_core::scene::ViewSize;

    const SIZE: [f32; 2] = [640.0, 360.0];

    /// The debug view's own sprites over a scene with a 640 by 360 view.
    fn drawn(scene: &str) -> Vec<Sprite> {
        let scene = format!("noir-scene 1\nview 640 360\n{scene}");
        let world = noir_core::scene::load(&scene, &crate::full_registry().unwrap(), 1)
            .unwrap()
            .world;
        let view = world.resource::<ViewSize>().map_or(SIZE, |v| v.0);
        let mut frame = noir_render::scene_frame(&world, view, [0, 0, 0, 255]);
        let before = frame.sprites.len();
        let hash = world.state_hash();
        draw(&mut frame, &world, SIZE, &[]);
        assert_eq!(world.state_hash(), hash);
        frame.sprites.split_off(before)
    }

    fn of(sprites: &[Sprite], color: [f32; 4]) -> Vec<Sprite> {
        let lines = sprites.iter().filter(|s| s.texture.is_none());
        lines.filter(|s| s.color == color).copied().collect()
    }

    #[test]
    fn outlines_show_what_the_physics_sees() {
        let all = drawn(
            "[box]\nPosition x=100 y=100\nBody kind=fixed\nCollider shape=box w=40 h=20\n\
             [ball]\nPosition x=300 y=100\nBody\nCollider shape=ball r=10\n\
             [coin]\nPosition x=400 y=100\nBody kind=fixed\nCollider shape=box w=8 h=8 sensor=true\n\
             [far]\nPosition x=4000 y=100\nBody kind=fixed\nCollider shape=box w=8 h=8\n",
        );
        let walls = of(&all, FIXED);
        assert_eq!(walls.len(), 4, "the box, and not the one far away");
        // The top edge: from (80, 90) to (120, 90), a pixel thick.
        assert_eq!((walls[0].pos, walls[0].size), ([79.5, 89.5], [41.0, 1.0]));
        assert_eq!(of(&all, MOVES).len(), ROUND + 1);
        assert_eq!(of(&all, SENSOR).len(), 4);
    }

    #[test]
    fn a_3d_box_is_drawn_where_the_camera_sees_it() {
        let all = drawn(
            "[cam]\nCamera3d x=0 y=0 z=10\n\
             [box]\nTransform\nBody kind=fixed\nCollider3d shape=box w=2 h=2 d=2\n\
             [behind]\nTransform z=30\nBody kind=fixed\nCollider3d shape=box w=2 h=2 d=2\n",
        );
        let walls = of(&all, FIXED);
        assert_eq!(walls.len(), 12);
        let middle = |i: usize| {
            let sum: f32 = walls.iter().map(|s| s.pos[i] + s.size[i] / 2.0).sum();
            sum / 12.0
        };
        assert!((middle(0) - 320.0).abs() < 0.1 && (middle(1) - 180.0).abs() < 0.1);
    }

    #[test]
    fn the_meter_says_what_takes_the_time() {
        let mut schedule = Schedule::new();
        schedule.add_system("slow", |_| std::thread::sleep(Duration::from_millis(2)));
        let mut world = World::new(1);
        let mut m = Meter::default();
        let start = Instant::now();
        for i in 0..=30 {
            m.frame(
                start + Duration::from_millis(20 * i),
                Duration::ZERO,
                &mut schedule,
            );
            schedule.run_frame(&mut world);
        }
        assert_eq!(m.lines[0], "50 FPS  LONGEST 20.0 MS");
        assert!(
            m.lines[3].ends_with(" SLOW") || m.lines[3].ends_with(" slow"),
            "{:?}",
            m.lines
        );
    }
}
