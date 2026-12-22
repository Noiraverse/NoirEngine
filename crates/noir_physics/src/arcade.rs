//! Ready-made pieces for arcade games, usable straight from scene files:
//! a ball that keeps its speed and aims off paddles, things that score or
//! break when the ball hits them, on-screen counters that can end the game,
//! and limits that keep paddles on screen.
//!
//! ```text
//! [ball]
//! Bouncer speed=120 grow=1.06 max=260 home_x=160 home_y=90
//! [left_goal]
//! Scorer counter=right_score reset=true serve_x=-1 serve_y=0.3
//! [brick_1]
//! Scorer counter=score despawn=true
//! [right_score]
//! Counter value=0 end_at=5 end_text="CPU WINS"
//! [left]
//! Paddle
//! Clamp min_y=18 max_y=162
//! ```

use noir_core::components::{Position, Text, Velocity};
use noir_core::input::Input;
use noir_core::math;
use noir_core::scene::{Registry, find};
use noir_core::{Component, Entity, World, scene_component};

use crate::{Body, BodyKind, Collider, Contacts, Shape};

scene_component! {
    /// A ball that keeps exactly `speed`. A [`Paddle`] hit aims it by where
    /// it landed and multiplies its speed by `grow`, up to `max`. A
    /// [`Scorer`] with `reset` sends it back to (`home_x`, `home_y`). It
    /// always rises or falls by at least `steep` degrees, so a ball between
    /// two side walls can't get stuck going back and forth.
    pub struct Bouncer {
        speed: f32 = 120.0,
        grow: f32 = 1.0,
        max: f32 = 400.0,
        home_x: f32 = 0.0,
        home_y: f32 = 0.0,
        steep: f32 = 0.0,
    }
}

scene_component! {
    /// Sends a [`Bouncer`] back out at up to `angle` degrees from straight,
    /// more the further from its middle the ball hits. A paddle wider than
    /// tall sends it up or down; a taller one sends it left or right.
    pub struct Paddle { angle: f32 = 55.0 }
}

scene_component! {
    /// When a [`Bouncer`] touches this entity: adds `add` to the [`Counter`]
    /// named `counter`, removes this entity if `despawn`, and if `reset`
    /// puts the ball home heading (`serve_x`, `serve_y`).
    pub struct Scorer {
        counter: String = "",
        add: f32 = 1.0,
        despawn: bool = false,
        reset: bool = false,
        serve_x: f32 = 1.0,
        serve_y: f32 = 0.0,
    }
}

scene_component! {
    /// A number shown as `label` and `value` in the entity's `Text`. When
    /// `value` reaches `end_at` the text becomes `end_text` and every
    /// [`Bouncer`] stops: the game is over. A change that would step past
    /// `end_at`, up or down, stops on it.
    pub struct Counter {
        value: f32 = 0.0,
        label: String = "",
        end_at: f32 = -1.0,
        end_text: String = "",
    }
}

scene_component! {
    /// Offers another round once a game is over: [`play_again`] shows `text`
    /// in the entity's `Text` after `wait` frames, then waits for `action`
    /// (or any of several, separated by spaces). The wait keeps a key pressed
    /// in the last moment of play from skipping the end screen. `ticks`
    /// counts it; a scene that starts on its title screen sets it to `wait`.
    pub struct Again {
        action: String = "fire",
        text: String = "PLAY AGAIN?",
        wait: u32 = 45,
        ticks: u32 = 0,
    }
}

scene_component! {
    /// Keeps a moving entity's center inside these limits by cutting its
    /// velocity. Leave a limit out to let it go anywhere on that side.
    pub struct Clamp {
        min_x: f32 = f32::MIN,
        max_x: f32 = f32::MAX,
        min_y: f32 = f32::MIN,
        max_y: f32 = f32::MAX,
    }
}

/// Adds the arcade components to a scene registry.
pub fn register(r: &mut Registry) -> &mut Registry {
    r.register::<Bouncer>()
        .register::<Paddle>()
        .register::<Scorer>()
        .register::<Counter>()
        .register::<Again>()
        .register::<Clamp>()
}

/// Before physics: [`Clamp`] limits.
pub fn clamp(world: &mut World) {
    for e in world.entities_with::<Clamp>() {
        let (Some(c), Some(p), Some(v)) = (
            world.get::<Clamp>(e),
            world.get::<Position>(e),
            world.get::<Velocity>(e),
        ) else {
            continue;
        };
        let dt = noir_core::FIXED_DT;
        // Not `f32::clamp`, which panics when the limits are the wrong way round.
        let x = (p.x + v.x * dt).max(c.min_x).min(c.max_x);
        let y = (p.y + v.y * dt).max(c.min_y).min(c.max_y);
        let v = Velocity {
            x: (x - p.x) / dt,
            y: (y - p.y) / dt,
        };
        world.insert(e, v);
    }
}

/// After physics: paddle aim, scorers, counters and constant ball speed.
pub fn bounce(world: &mut World) {
    if game_over(world) {
        return stop_bouncers(world);
    }
    for b in world.entities_with::<Bouncer>() {
        let (Some(bouncer), Some(&pos), Some(&vel)) = (
            world.get::<Bouncer>(b).cloned(),
            world.get::<Position>(b),
            world.get::<Velocity>(b),
        ) else {
            continue;
        };
        let mut speed = bouncer.speed;
        let mut dir = [vel.x, vel.y];
        let touched = world
            .resource::<Contacts>()
            .map(|c| c.started_with(b))
            .unwrap_or_default();
        for other in touched {
            if let Some(p) = world.get::<Paddle>(other).cloned()
                && let Some(d) = aim(world, other, &p, pos)
            {
                dir = off_the_wall(world, b, pos, d);
                speed = (speed * bouncer.grow).min(bouncer.max);
            }
            if let Some(s) = world.get::<Scorer>(other).cloned() {
                score(world, &s);
                if s.despawn {
                    world.defer_despawn(other);
                }
                if s.reset {
                    world.insert(
                        b,
                        Position {
                            x: bouncer.home_x,
                            y: bouncer.home_y,
                        },
                    );
                    dir = [s.serve_x, s.serve_y];
                }
            }
        }
        if game_over(world) {
            speed = 0.0;
            world.insert(
                b,
                Position {
                    x: bouncer.home_x,
                    y: bouncer.home_y,
                },
            );
        }
        let bouncer_steep = bouncer.steep.clamp(0.0, 90.0);
        world.insert(b, Bouncer { speed, ..bouncer });
        let len = (dir[0] * dir[0] + dir[1] * dir[1]).sqrt();
        let least = len * math::sin(bouncer_steep.to_radians());
        if dir[1].abs() < least {
            dir[1] = if dir[1] < 0.0 { -least } else { least };
            let across = (len * len - least * least).max(0.0).sqrt();
            dir[0] = if dir[0] < 0.0 { -across } else { across };
        }
        let v = if len > 0.0 {
            Velocity {
                x: dir[0] / len * speed,
                y: dir[1] / len * speed,
            }
        } else {
            Velocity { x: 0.0, y: 0.0 }
        };
        world.insert(b, v);
    }
    if game_over(world) {
        stop_bouncers(world);
    }
}

/// Whether any [`Counter`] has reached its `end_at`.
pub fn game_over(world: &World) -> bool {
    world
        .entities_with::<Counter>()
        .iter()
        .any(|e| ended(world, *e))
}

fn stop_bouncers(world: &mut World) {
    for b in world.entities_with::<Bouncer>() {
        if let Some(v) = world.get_mut::<Velocity>(b) {
            *v = Velocity { x: 0.0, y: 0.0 };
        }
    }
}

/// The direction a paddle sends the ball, from where it hit.
fn aim(world: &World, paddle: Entity, p: &Paddle, ball: Position) -> Option<[f32; 2]> {
    let pp = world.get::<Position>(paddle)?;
    let (w, h) = match world.get::<Collider>(paddle)?.shape {
        Shape::Box { w, h } => (w, h),
        Shape::Ball { r } => (2.0 * r, 2.0 * r),
    };
    let max = p.angle.to_radians();
    Some(if w >= h {
        let off = ((ball.x - pp.x) / (w / 2.0)).clamp(-1.0, 1.0);
        let up = if ball.y < pp.y { -1.0 } else { 1.0 };
        [math::sin(off * max), up * math::cos(off * max)]
    } else {
        let off = ((ball.y - pp.y) / (h / 2.0)).clamp(-1.0, 1.0);
        let right = if ball.x < pp.x { -1.0 } else { 1.0 };
        [right * math::cos(off * max), math::sin(off * max)]
    })
}

/// `dir`, turned around on an axis where a wall is in the way. A paddle can
/// aim a ball into the wall it already touches; that contact doesn't start
/// again, so the wall would take the sideways speed instead of returning it,
/// and the ball would climb and fall along the wall for good.
fn off_the_wall(world: &World, ball: Entity, at: Position, mut dir: [f32; 2]) -> [f32; 2] {
    let Some(&Collider {
        shape: Shape::Ball { r },
        ..
    }) = world.get::<Collider>(ball)
    else {
        return dir;
    };
    for (e, c) in world.query::<Collider>() {
        let (Shape::Box { w, h }, Some(q), Some(body)) =
            (c.shape, world.get::<Position>(e), world.get::<Body>(e))
        else {
            continue;
        };
        if c.sensor || body.kind != BodyKind::Fixed {
            continue;
        }
        let (dx, dy) = (q.x - at.x, q.y - at.y);
        // Within a unit of the wall's face, and beside it, not past its end.
        if dy.abs() < h / 2.0 && dx.abs() < w / 2.0 + r + 1.0 && dx * dir[0] > 0.0 {
            dir[0] = -dir[0];
        }
        if dx.abs() < w / 2.0 && dy.abs() < h / 2.0 + r + 1.0 && dy * dir[1] > 0.0 {
            dir[1] = -dir[1];
        }
    }
    dir
}

fn score(world: &mut World, s: &Scorer) {
    count(world, &s.counter, s.add);
}

/// Adds `n` to the [`Counter`] with scene id `id`, updates its text, and
/// returns the new value (`None` if there is no such counter). The value
/// stops at `end_at` rather than passing it.
pub fn count(world: &mut World, id: &str, n: f32) -> Option<f32> {
    let v = world.get::<Counter>(find(world, id)?)?.value + n;
    set_count(world, id, v)
}

/// Game over: stops everything that moves and shows `text` on the entity
/// with scene id `banner`.
pub fn stop(world: &mut World, banner: &str, text: &str) {
    for e in world.entities_with::<Velocity>() {
        world.insert(e, Velocity { x: 0.0, y: 0.0 });
    }
    noir_core::scene::set_text(world, banner, text);
}

/// Call it every frame while the game is over. Returns true on the frame the
/// player asks for another round, through the scene's [`Again`]. The game
/// then puts everything back itself.
pub fn play_again(world: &mut World) -> bool {
    let Some(e) = world.entities_with::<Again>().first().copied() else {
        return false;
    };
    let Some(mut a) = world.get::<Again>(e).cloned() else {
        return false;
    };
    let ready = a.ticks >= a.wait;
    let asked = ready
        && world
            .resource::<Input>()
            .is_some_and(|i| a.action.split_whitespace().any(|name| i.pressed(name)));
    a.ticks = if asked { 0 } else { (a.ticks + 1).min(a.wait) };
    let text = if a.ticks >= a.wait { &a.text } else { "" };
    if let Some(t) = world.get_mut::<Text>(e) {
        t.text = text.to_string();
    }
    world.insert(e, a);
    asked
}

/// Removes every entity that has a `T`, such as last round's enemies.
pub fn clear<T: Component>(world: &mut World) {
    for e in world.entities_with::<T>() {
        world.despawn(e);
    }
}

/// Starts every [`Bouncer`] from its home at `speed`, heading (`x`, `y`).
pub fn serve(world: &mut World, speed: f32, x: f32, y: f32) {
    for b in world.entities_with::<Bouncer>() {
        let Some(ball) = world.get_mut::<Bouncer>(b) else {
            continue;
        };
        ball.speed = speed;
        let home = Position {
            x: ball.home_x,
            y: ball.home_y,
        };
        world.insert(b, home);
        world.insert(b, Velocity { x, y });
    }
}

/// Sets the [`Counter`] with scene id `id` to `value` and updates its text.
pub fn set_count(world: &mut World, id: &str, value: f32) -> Option<f32> {
    let e = find(world, id)?;
    let mut c = world.get::<Counter>(e).cloned()?;
    let passed =
        (c.value < c.end_at && value > c.end_at) || (c.value > c.end_at && value < c.end_at);
    c.value = if c.end_at >= 0.0 && passed {
        c.end_at
    } else {
        value
    };
    let value = c.value;
    let text = if c.end_at >= 0.0 && c.value == c.end_at {
        c.end_text.clone()
    } else {
        format!("{}{}", c.label, c.value)
    };
    if let Some(t) = world.get_mut::<Text>(e) {
        t.text = text;
    }
    world.insert(e, c);
    Some(value)
}

fn ended(world: &World, e: Entity) -> bool {
    world
        .get::<Counter>(e)
        .is_some_and(|c| c.end_at >= 0.0 && c.value == c.end_at)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Gravity;

    fn scene(text: &str) -> World {
        let mut r = Registry::new();
        crate::register(&mut r);
        noir_core::scene::load(text, &r, 0).unwrap().world
    }

    #[test]
    fn a_brick_breaks_scores_and_the_ball_keeps_its_speed() {
        let mut w = scene(
            "noir-scene 1\n[ball]\nPosition x=0 y=0\nVelocity y=-100\nBody fixed_rotation=true\nCollider shape=ball r=3 restitution=1 friction=0\nBouncer speed=100\n\n[brick]\nPosition x=0 y=-40\nBody kind=fixed\nCollider w=20 h=8\nScorer counter=score despawn=true\n\n[score]\nText text=0\nCounter end_at=1 end_text=CLEARED\n",
        );
        w.insert_resource(Gravity([0.0, 0.0]));
        crate::scene_schedule().run_frames(&mut w, 40);
        assert!(find(&w, "brick").is_none(), "the brick broke");
        let score = find(&w, "score").unwrap();
        assert_eq!(w.get::<Counter>(score).unwrap().value, 1.0);
        assert_eq!(w.get::<Text>(score).unwrap().text, "CLEARED");
        let ball = find(&w, "ball").unwrap();
        let v = w.get::<Velocity>(ball).unwrap();
        assert_eq!(
            (v.x, v.y),
            (0.0, 0.0),
            "the game is over, so the ball stopped"
        );
    }

    #[test]
    fn a_steep_ball_never_flies_flat() {
        let mut w = scene(
            "noir-scene 1\n[ball]\nPosition\nVelocity x=-100 y=-1\nBody fixed_rotation=true\nCollider shape=ball r=3\nBouncer speed=100 steep=30\n",
        );
        w.insert_resource(Gravity([0.0, 0.0]));
        crate::scene_schedule().run_frames(&mut w, 2);
        let v = *w.get::<Velocity>(find(&w, "ball").unwrap()).unwrap();
        assert!((v.y + 50.0).abs() < 0.01 && v.x < -86.0, "{v:?}");
    }

    #[test]
    fn a_ball_aimed_into_the_wall_it_touches_comes_back() {
        let mut w = scene(
            "noir-scene 1\n[ball]\nPosition x=93.0002 y=-60\nVelocity y=100\nBody fixed_rotation=true\nCollider shape=ball r=3 restitution=1 friction=0\nBouncer speed=100\n\n[wall]\nPosition x=98 y=-100\nBody kind=fixed\nCollider w=4 h=400 friction=0\n\n[pad]\nPosition x=75 y=0\nBody kind=kinematic\nCollider w=40 h=6\nPaddle angle=60\n",
        );
        w.insert_resource(Gravity([0.0, 0.0]));
        crate::scene_schedule().run_frames(&mut w, 45);
        let v = *w.get::<Velocity>(find(&w, "ball").unwrap()).unwrap();
        assert!(v.y < 0.0 && v.x < -20.0, "{v:?}");
    }

    #[test]
    fn play_again_waits_then_takes_any_of_its_actions() {
        let mut w = scene(
            "noir-scene 1\n[again]\nText text=\"\"\nAgain action=\"up down\" text=GO wait=3\n",
        );
        let press = |w: &mut World, name: &str| {
            w.set_actions(vec![name.to_string(), format!("{name}:up")]);
            noir_core::input::update(w);
        };
        press(&mut w, "down");
        for _ in 0..3 {
            assert!(!play_again(&mut w), "too early");
        }
        let e = find(&w, "again").unwrap();
        assert_eq!(w.get::<Text>(e).unwrap().text, "GO");
        press(&mut w, "left");
        assert!(!play_again(&mut w), "not one of its actions");
        press(&mut w, "down");
        assert!(play_again(&mut w));
        assert_eq!(w.get::<Text>(e).unwrap().text, "");
        assert!(!play_again(&mut w), "the wait starts over");
    }

    #[test]
    fn a_wide_paddle_sends_the_ball_up_angled_by_where_it_hit() {
        let mut w =
            scene("noir-scene 1\n[pad]\nPosition x=0 y=0\nCollider w=40 h=6\nPaddle angle=60\n");
        let pad = find(&w, "pad").unwrap();
        let p = w.get::<Paddle>(pad).unwrap().clone();
        let mid = aim(&w, pad, &p, Position { x: 0.0, y: -5.0 }).unwrap();
        assert!(mid[0].abs() < 1e-6 && mid[1] < 0.0, "{mid:?}");
        let edge = aim(&w, pad, &p, Position { x: 20.0, y: -5.0 }).unwrap();
        assert!(edge[0] > 0.8 && edge[1] < 0.0, "{edge:?}");
        w.despawn(pad);
    }
}
