//! Timers, and things that move, turn, grow and fade by themselves.
//!
//! Both run right after a game's own code. So what a rule starts gets going in the same frame,
//! and the next `on tick` sees `done`, with the thing already where it should be.

use crate::attach::Parent;
use crate::components::{Angle, Position, Sprite, Text, Velocity};
use crate::fields::{Schema, schema};
use crate::scene::{Fields, SceneComponent};
use crate::space::Transform;
use crate::time::pace_of;
use crate::{Component, Entity, World};

/// Counts to `seconds`. `done` is true for one frame at the end, for the next `on tick`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Timer {
    /// How long it takes.
    pub seconds: f32,
    /// Whether it starts again at the end. If not, it turns itself off.
    pub repeat: bool,
    /// Whether it's counting. Turning it on starts it, or goes on where it was turned off.
    pub on: bool,
    /// The seconds so far. 0 starts it over.
    pub passed: f32,
    /// True for one frame at the end.
    pub done: bool,
}

/// How a [`Tween`] speeds up and slows down.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ease {
    /// The same speed all the way.
    Linear,
    /// Starts slowly.
    In,
    /// Ends slowly.
    Out,
    /// Starts and ends slowly.
    InOut,
    /// Goes a bit too far and comes back.
    Overshoot,
    /// Drops, and bounces at the end.
    Bounce,
}

const EASES: [(&str, Ease); 6] = [
    ("linear", Ease::Linear),
    ("in", Ease::In),
    ("out", Ease::Out),
    ("in_out", Ease::InOut),
    ("overshoot", Ease::Overshoot),
    ("bounce", Ease::Bounce),
];

impl Ease {
    /// How far along a move is, from 0 to 1, when `t` of its time has passed.
    pub fn at(self, t: f32) -> f32 {
        // The ends are exact, so a thing arrives where it should.
        if t <= 0.0 {
            return 0.0;
        }
        if t >= 1.0 {
            return 1.0;
        }
        let left = 1.0 - t;
        match self {
            Ease::Linear => t,
            Ease::In => t * t,
            Ease::Out => 1.0 - left * left,
            Ease::InOut if t < 0.5 => 2.0 * t * t,
            Ease::InOut => 1.0 - 2.0 * left * left,
            Ease::Overshoot => 1.0 - left * left * (2.7 * left - 1.7),
            Ease::Bounce => {
                // Four arcs, each a quarter as high as the one before.
                let arc = |middle: f32, low: f32| {
                    let d = t - middle / 2.75;
                    7.5625 * d * d + low
                };
                match t * 2.75 {
                    x if x < 1.0 => arc(0.0, 0.0),
                    x if x < 2.0 => arc(1.5, 0.75),
                    x if x < 2.5 => arc(2.25, 0.9375),
                    _ => arc(2.625, 0.984375),
                }
            }
        }
    }
}

/// Changes where its thing is, how it's turned, its size and how see-through it is, over
/// `seconds`. All of it counts from how the thing is when the tween starts.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tween {
    /// How far it moves right.
    pub x: f32,
    /// How far it moves down, or up in 3D.
    pub y: f32,
    /// How far it moves along z, in 3D.
    pub z: f32,
    /// How many degrees it turns.
    pub turn: f32,
    /// How many times as large it gets.
    pub grow: f32,
    /// How much of its color stays, from 0, which can't be seen, to 1.
    pub fade: f32,
    /// How long it takes one way.
    pub seconds: f32,
    /// How it speeds up and slows down.
    pub ease: Ease,
    /// Whether it plays from the changed state to how the thing is, such as to slide in.
    pub reverse: bool,
    /// Whether it goes there and back again.
    pub back: bool,
    /// Whether it starts again at the end. If not, it turns itself off.
    pub repeat: bool,
    /// Whether it's playing. Turning it on starts it, or goes on where it was turned off.
    pub on: bool,
    /// The seconds so far. 0 starts it over.
    pub passed: f32,
    /// True for one frame at the end.
    pub done: bool,
    /// How the thing was at the start, while the tween plays.
    from: Option<[f32; STARTS]>,
    /// Whether it moves its thing with `Velocity`, and has to stop it at the end.
    steers: bool,
}

/// x, y, z, turn, width, height, text size, scale, and the alpha of `Sprite` and `Text`.
const STARTS: usize = 10;

impl Component for Timer {
    const NAME: &'static str = "Timer";
}
impl Component for Tween {
    const NAME: &'static str = "Tween";
}

fn seconds(f: &mut Fields) -> Result<f32, String> {
    let v = f.f32("seconds", Some(1.0))?;
    match v > 0.0 {
        true => Ok(v),
        false => Err(format!("`seconds` must be above 0, got {v}.")),
    }
}

impl SceneComponent for Timer {
    fn from_fields(f: &mut Fields) -> Result<Self, String> {
        Ok(Timer {
            seconds: seconds(f)?,
            repeat: f.bool("repeat", false)?,
            on: f.bool("on", true)?,
            passed: f.f32("passed", Some(0.0))?,
            done: f.bool("done", false)?,
        })
    }
    fn to_fields(&self) -> Vec<(&'static str, String)> {
        vec![
            ("seconds", self.seconds.to_string()),
            ("repeat", self.repeat.to_string()),
            ("on", self.on.to_string()),
            ("passed", self.passed.to_string()),
            ("done", self.done.to_string()),
        ]
    }
}

impl SceneComponent for Tween {
    fn schema() -> Schema {
        schema(
            "x=0 y=0 z=0 turn=0 grow=1 fade=1 seconds=1 ease=in_out reverse=false back=false \
             repeat=false on=true passed=0 done=false",
        )
    }
    fn from_fields(f: &mut Fields) -> Result<Self, String> {
        let grow = f.f32("grow", Some(1.0))?;
        if grow < 0.0 {
            return Err(format!(
                "`grow` is how many times as large it gets, from 0 up, got {grow}."
            ));
        }
        let fade = f.f32("fade", Some(1.0))?;
        if !(0.0..=1.0).contains(&fade) {
            return Err(format!("`fade` goes from 0 to 1, got {fade}."));
        }
        let ease = f.text("ease", Some("in_out"))?;
        let Some((_, ease)) = EASES.into_iter().find(|(name, _)| *name == ease) else {
            let names: Vec<_> = EASES.iter().map(|(name, _)| *name).collect();
            return Err(format!(
                "`ease` must be one of {}, got `{ease}`.",
                names.join(", ")
            ));
        };
        let from = match f.text("from", Some(""))?.as_str() {
            "" => None,
            list => {
                let numbers: Result<Vec<f32>, _> = list.split('_').map(str::parse).collect();
                let all = numbers.ok().and_then(|v| v.try_into().ok());
                Some(all.ok_or("the engine fills in `from`, so leave it out.")?)
            }
        };
        Ok(Tween {
            x: f.f32("x", Some(0.0))?,
            y: f.f32("y", Some(0.0))?,
            z: f.f32("z", Some(0.0))?,
            turn: f.f32("turn", Some(0.0))?,
            grow,
            fade,
            seconds: seconds(f)?,
            ease,
            reverse: f.bool("reverse", false)?,
            back: f.bool("back", false)?,
            repeat: f.bool("repeat", false)?,
            on: f.bool("on", true)?,
            passed: f.f32("passed", Some(0.0))?,
            done: f.bool("done", false)?,
            from,
            steers: f.bool("steers", false)?,
        })
    }
    fn to_fields(&self) -> Vec<(&'static str, String)> {
        let ease = EASES.iter().find(|(_, ease)| *ease == self.ease);
        let mut v = vec![
            ("x", self.x.to_string()),
            ("y", self.y.to_string()),
            ("z", self.z.to_string()),
            ("turn", self.turn.to_string()),
            ("grow", self.grow.to_string()),
            ("fade", self.fade.to_string()),
            ("seconds", self.seconds.to_string()),
            ("ease", ease.expect("all are listed").0.to_string()),
            ("reverse", self.reverse.to_string()),
            ("back", self.back.to_string()),
            ("repeat", self.repeat.to_string()),
            ("on", self.on.to_string()),
            ("passed", self.passed.to_string()),
            ("done", self.done.to_string()),
        ];
        if let Some(from) = self.from {
            v.push(("from", from.map(|n| n.to_string()).join("_")));
        }
        if self.steers {
            v.push(("steers", "true".into()));
        }
        v
    }
}

/// Counts one frame of `dt` seconds for something that takes `total`. True at its end.
fn count(dt: f32, passed: &mut f32, on: &mut bool, total: f32, repeat: bool) -> bool {
    *passed += dt;
    // Sums of 1/60 are a bit off, so the frame that is closest counts.
    if *passed < total - dt / 2.0 {
        return false;
    }
    let rest = *passed - total;
    *passed = if repeat && rest < total { rest } else { 0.0 };
    *on = repeat;
    true
}

/// System: counts every [`Timer`]. Once the game is over they wait for the next round, so that
/// nothing more comes in. One with an `Always` goes on.
pub fn timers(world: &mut World) {
    let waits = crate::time::waits(world);
    for e in world.entities_with::<Timer>() {
        let old = *world.get::<Timer>(e).expect("listed");
        let mut t = old;
        let dt = match waits && world.get::<crate::time::Always>(e).is_none() {
            true => 0.0,
            false => pace_of(world, e).dt,
        };
        t.done = t.on && dt > 0.0 && count(dt, &mut t.passed, &mut t.on, t.seconds, t.repeat);
        if t != old {
            *world.get_mut::<Timer>(e).expect("listed") = t;
        }
    }
}

/// System: plays every [`Tween`]. Once the game is over, one that moves by a [`Velocity`], such as
/// a platform, waits for the next round like the bodies. A text can still slide in.
pub fn tweens(world: &mut World) {
    let waits = crate::time::waits(world);
    for e in world.entities_with::<Tween>() {
        let old = *world.get::<Tween>(e).expect("listed");
        let mut t = old;
        t.done = false;
        let platform = (t.x != 0.0 || t.y != 0.0) && world.get::<Velocity>(e).is_some();
        let dt = match waits && platform && world.get::<crate::time::Always>(e).is_none() {
            true => 0.0,
            false => pace_of(world, e).dt,
        };
        if t.on && dt == 0.0 {
            // In a pause.
        } else if t.on {
            let from = *t.from.get_or_insert_with(|| start(world, e));
            let total = if t.back { t.seconds * 2.0 } else { t.seconds };
            let at = t.passed + dt;
            t.done = count(dt, &mut t.passed, &mut t.on, total, t.repeat);
            let way = if t.done { total } else { at } / t.seconds;
            let k = t.ease.at(if t.back && way > 1.0 { 2.0 - way } else { way });
            t.steers = change(world, e, dt, &t, from, if t.reverse { 1.0 - k } else { k });
            if !t.on {
                t.from = None;
            }
        } else if t.steers {
            if let Some(v) = world.get_mut::<Velocity>(e) {
                v.x = if t.x == 0.0 { v.x } else { 0.0 };
                v.y = if t.y == 0.0 { v.y } else { 0.0 };
            }
            t.steers = false;
        }
        if t != old {
            *world.get_mut::<Tween>(e).expect("listed") = t;
        }
    }
}

/// How a thing is now, in the order of [`STARTS`].
fn start(world: &World, e: Entity) -> [f32; STARTS] {
    let mut v = [0.0; STARTS];
    if let Some(p) = world.get::<Parent>(e) {
        let turn = if turns_flat(world, e) { p.deg } else { p.yaw };
        v[..4].copy_from_slice(&[p.x, p.y, p.z, turn]);
    } else if let Some(t) = world.get::<Transform>(e) {
        v[..4].copy_from_slice(&[t.x, t.y, t.z, t.yaw]);
    } else {
        let p = world.get::<Position>(e);
        v[0] = p.map_or(0.0, |p| p.x);
        v[1] = p.map_or(0.0, |p| p.y);
        v[3] = world.get::<Angle>(e).map_or(0.0, |a| a.0.to_degrees());
    }
    if let Some(s) = world.get::<Sprite>(e) {
        (v[4], v[5], v[8]) = (s.w, s.h, f32::from(s.color[3]));
    }
    if let Some(t) = world.get::<Text>(e) {
        (v[6], v[9]) = (t.size, f32::from(t.color[3]));
    }
    v[7] = world.get::<Transform>(e).map_or(1.0, |t| t.scale);
    v
}

fn turns_flat(world: &World, e: Entity) -> bool {
    world.get::<Transform>(e).is_none()
}

/// Puts a thing `k` of the way from its start. It leaves alone what the tween doesn't change, so
/// that rules can. True if the thing has a `Velocity`, which then takes it there. That way a
/// platform carries and pushes others.
fn change(world: &mut World, e: Entity, dt: f32, t: &Tween, from: [f32; STARTS], k: f32) -> bool {
    let mut steers = false;
    let flat = turns_flat(world, e);
    let turn = from[3] + t.turn * k;
    let to = [from[0] + t.x * k, from[1] + t.y * k, from[2] + t.z * k];
    let moves = [t.x != 0.0, t.y != 0.0, t.z != 0.0];
    let set = |place: [&mut f32; 3]| {
        for ((place, to), _) in place.into_iter().zip(to).zip(moves).filter(|(_, m)| *m) {
            *place = to;
        }
    };
    if let Some(p) = world.get_mut::<Parent>(e) {
        set([&mut p.x, &mut p.y, &mut p.z]);
        if t.turn != 0.0 {
            *(if flat { &mut p.deg } else { &mut p.yaw }) = turn;
        }
    } else if let Some(p) = world.get_mut::<Transform>(e) {
        set([&mut p.x, &mut p.y, &mut p.z]);
        if t.turn != 0.0 {
            p.yaw = turn;
        }
    } else {
        if let Some(&at) = world.get::<Position>(e) {
            if let Some(v) = world.get_mut::<Velocity>(e) {
                steers = moves[0] || moves[1];
                if moves[0] {
                    v.x = (to[0] - at.x) / dt;
                }
                if moves[1] {
                    v.y = (to[1] - at.y) / dt;
                }
            } else if let Some(p) = world.get_mut::<Position>(e) {
                set([&mut p.x, &mut p.y, &mut 0.0]);
            }
        }
        if t.turn != 0.0 {
            world.insert(e, Angle(turn.to_radians()));
        }
    }
    let size = 1.0 + (t.grow - 1.0) * k;
    let alpha = |from: f32| (from * (1.0 + (t.fade - 1.0) * k)).round() as u8;
    if let Some(s) = world.get_mut::<Sprite>(e) {
        if t.grow != 1.0 {
            (s.w, s.h) = (from[4] * size, from[5] * size);
        }
        if t.fade != 1.0 {
            s.color[3] = alpha(from[8]);
        }
    }
    if let Some(s) = world.get_mut::<Text>(e) {
        if t.grow != 1.0 {
            s.size = from[6] * size;
        }
        if t.fade != 1.0 {
            s.color[3] = alpha(from[9]);
        }
    }
    if t.grow != 1.0
        && let Some(p) = world.get_mut::<Transform>(e)
    {
        p.scale = from[7] * size;
    }
    steers
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::from_pairs;

    fn made<T: SceneComponent>(line: &str) -> Result<T, String> {
        let pair = |p: &str| p.split_once('=').map(|(a, b)| (a.into(), b.into()));
        from_pairs(line.split_whitespace().map(|p| pair(p).unwrap()).collect())
    }

    #[test]
    fn a_timer_is_done_after_its_seconds() {
        let mut w = World::new(0);
        let once = w.spawn();
        w.insert(once, made::<Timer>("seconds=0.5").unwrap());
        let often = w.spawn();
        w.insert(often, made::<Timer>("seconds=0.1 repeat=true").unwrap());
        let off = w.spawn();
        w.insert(off, made::<Timer>("on=false").unwrap());
        let mut done = [vec![], vec![], vec![]];
        for frame in 1..=3600 {
            timers(&mut w);
            for (e, done) in [once, often, off].into_iter().zip(&mut done) {
                if w.get::<Timer>(e).unwrap().done {
                    done.push(frame);
                }
            }
            if frame == 100 {
                w.get_mut::<Timer>(once).unwrap().on = true;
            }
        }
        assert_eq!(done[0], [30, 130]);
        assert_eq!(done[1], (1..=600).map(|n| n * 6).collect::<Vec<_>>());
        assert!(done[2].is_empty());
        assert!(
            made::<Timer>("seconds=0")
                .unwrap_err()
                .contains("above 0, got 0")
        );
    }

    #[test]
    fn eases_start_at_0_and_end_at_1() {
        for (name, ease) in EASES {
            assert_eq!((ease.at(0.0), ease.at(1.0)), (0.0, 1.0), "{name}");
            // No jumps on the way.
            let steps = (0..1000).map(|i| ease.at(i as f32 / 1000.0));
            let ends = steps.clone().skip(1).chain([1.0]);
            for (a, b) in steps.zip(ends) {
                assert!((a - b).abs() < 0.01, "{name} jumps from {a} to {b}");
            }
        }
        assert!(Ease::Overshoot.at(0.7) > 1.0);
    }

    fn scene(tween: &str) -> (World, Entity) {
        let mut w = World::new(0);
        let e = w.spawn();
        w.insert(e, Position { x: 10.0, y: 20.0 });
        let color = [1, 2, 3, 200];
        w.insert(
            e,
            Sprite {
                w: 8.0,
                h: 4.0,
                color,
            },
        );
        w.insert(e, made::<Tween>(tween).unwrap());
        (w, e)
    }

    fn state(w: &World, e: Entity) -> (f32, f32, f32, u8) {
        let (p, s) = (w.get::<Position>(e).unwrap(), w.get::<Sprite>(e).unwrap());
        (p.x, p.y, s.w, s.color[3])
    }

    #[test]
    fn a_tween_ends_exactly_and_leaves_the_rest_alone() {
        let (mut w, e) = scene("x=30.1 grow=2 fade=0 turn=90 seconds=0.5");
        for _ in 0..29 {
            tweens(&mut w);
            w.get_mut::<Position>(e).unwrap().y += 1.0;
        }
        assert!(!w.get::<Tween>(e).unwrap().done);
        tweens(&mut w);
        assert_eq!(state(&w, e), (10.0 + 30.1, 49.0, 16.0, 0));
        assert_eq!(w.get::<Angle>(e).unwrap().0, 90f32.to_radians());
        let t = *w.get::<Tween>(e).unwrap();
        assert!(t.done && !t.on);
        // Started again, it counts from where the thing is now.
        tweens(&mut w);
        assert!(!w.get::<Tween>(e).unwrap().done);
        w.get_mut::<Tween>(e).unwrap().on = true;
        for _ in 0..30 {
            tweens(&mut w);
        }
        assert_eq!(state(&w, e).0, 10.0 + 30.1 + 30.1);
    }

    #[test]
    fn there_and_back_for_an_hour_ends_where_it_began() {
        let (mut w, e) = scene("x=33.3 y=-7.7 grow=1.3 seconds=0.7 back=true repeat=true");
        let (mut done, mut far) = (0, 0f32);
        for _ in 0..84 * 2571 {
            tweens(&mut w);
            far = far.max(state(&w, e).0);
            if w.get::<Tween>(e).unwrap().done {
                assert_eq!(state(&w, e), (10.0, 20.0, 8.0, 200));
                done += 1;
            }
        }
        assert_eq!((done, far), (2571, 10.0 + 33.3));
    }

    #[test]
    fn reverse_slides_and_fades_in() {
        let (mut w, e) = scene("x=-100 fade=0 seconds=1 ease=out reverse=true");
        tweens(&mut w);
        let first = state(&w, e);
        assert!(first.0 < -80.0 && first.3 < 20, "{first:?}");
        for _ in 0..59 {
            tweens(&mut w);
        }
        assert_eq!(state(&w, e), (10.0, 20.0, 8.0, 200));
    }

    #[test]
    fn a_tween_goes_through_a_save() {
        let (mut w, e) = scene("x=30 y=5 seconds=1 ease=bounce");
        for _ in 0..20 {
            tweens(&mut w);
        }
        let t = *w.get::<Tween>(e).unwrap();
        let pairs = t.to_fields().into_iter().map(|(n, v)| (n.to_string(), v));
        assert_eq!(from_pairs::<Tween>(pairs.collect()).unwrap(), t);
        // A rule that changes a field doesn't disturb it.
        let mut same = t;
        same.set_field("x", &crate::fields::FieldData::Number(30.0))
            .unwrap();
        assert_eq!(same, t);
    }

    #[test]
    fn mistakes_say_what_is_possible() {
        let wrong = |line| made::<Tween>(line).unwrap_err();
        assert!(wrong("ease=slow").contains("linear, in, out, in_out, overshoot, bounce"));
        assert!(wrong("fade=50").contains("0 to 1, got 50"));
        assert!(wrong("grow=-1").contains("from 0 up, got -1"));
        assert!(wrong("from=3").contains("leave it out"));
        assert!(wrong("seconds=-1").contains("above 0"));
    }
}
