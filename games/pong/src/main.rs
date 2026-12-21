//! Pong, first to 5. The left paddle is yours, the right one is the computer.
//!
//! The scene holds the layout; this file holds the rules: no gravity, the
//! computer paddle, paddles stay on screen, the ball's angle off a paddle,
//! goals and the score.

use noir_core::components::{Position, Text, Velocity};
use noir_core::scene::{Fields, SceneComponent, find};
use noir_core::{Component, Entity, World};
use noir_physics::{Contacts, Gravity};

/// Points to win.
const WIN: u32 = 5;
/// Paddle half height, and how far its center may go from the edges.
const HALF: f32 = 14.0;
const TOP: f32 = 4.0 + HALF;
const BOTTOM: f32 = 176.0 - HALF;

fn main() -> std::process::ExitCode {
    noir_cli::GameDef::new()
        .scene(concat!(env!("CARGO_MANIFEST_DIR"), "/main.scene"))
        .component::<Ball>()
        .component::<Cpu>()
        .component::<Score>()
        .system("paddles", paddles)
        .late_system("rules", rules)
        .run()
}

/// The ball. `speed` grows a little with every paddle hit.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Ball {
    speed: f32,
}

/// A paddle the computer moves toward the ball, no faster than `speed`.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Cpu {
    speed: f32,
}

/// Points for each side. The match ends when one reaches [`WIN`].
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Score {
    left: u32,
    right: u32,
}

impl Component for Ball {
    const NAME: &'static str = "Ball";
}
impl Component for Cpu {
    const NAME: &'static str = "Cpu";
}
impl Component for Score {
    const NAME: &'static str = "Score";
}

impl SceneComponent for Ball {
    fn from_fields(f: &mut Fields) -> Result<Self, String> {
        Ok(Ball {
            speed: f.f32("speed", Some(120.0))?,
        })
    }
    fn to_fields(&self) -> Vec<(&'static str, String)> {
        vec![("speed", self.speed.to_string())]
    }
}

impl SceneComponent for Cpu {
    fn from_fields(f: &mut Fields) -> Result<Self, String> {
        Ok(Cpu {
            speed: f.f32("speed", Some(110.0))?,
        })
    }
    fn to_fields(&self) -> Vec<(&'static str, String)> {
        vec![("speed", self.speed.to_string())]
    }
}

impl SceneComponent for Score {
    fn from_fields(f: &mut Fields) -> Result<Self, String> {
        let n = |f: &mut Fields, k| f.f32(k, Some(0.0)).map(|v| v.max(0.0) as u32);
        Ok(Score {
            left: n(f, "left")?,
            right: n(f, "right")?,
        })
    }
    fn to_fields(&self) -> Vec<(&'static str, String)> {
        vec![
            ("left", self.left.to_string()),
            ("right", self.right.to_string()),
        ]
    }
}

fn ball(world: &World) -> Option<(Entity, Position, Velocity)> {
    let e = *world.entities_with::<Ball>().first()?;
    Some((e, *world.get::<Position>(e)?, *world.get::<Velocity>(e)?))
}

/// Before physics: no gravity, the computer's move, and paddles kept on screen.
fn paddles(world: &mut World) {
    world.insert_resource(Gravity([0.0, 0.0]));
    let target = ball(world).map(|(_, p, v)| if v.x > 0.0 { p.y } else { 90.0 });
    for e in world.entities_with::<Cpu>() {
        let (Some(cpu), Some(p), Some(t)) = (world.get::<Cpu>(e), world.get::<Position>(e), target)
        else {
            continue;
        };
        let dy = t - p.y;
        // Dead zone so it doesn't jitter on the target.
        let vy = if dy.abs() < 2.0 {
            0.0
        } else {
            cpu.speed * dy.signum()
        };
        world.insert(e, Velocity { x: 0.0, y: vy });
    }
    for e in world.entities_with::<noir_core::input::Move>() {
        clamp(world, e);
    }
    for e in world.entities_with::<Cpu>() {
        clamp(world, e);
    }
}

/// Stops a paddle that would leave the screen this frame.
fn clamp(world: &mut World, e: Entity) {
    let (Some(p), Some(v)) = (world.get::<Position>(e), world.get::<Velocity>(e)) else {
        return;
    };
    let next = p.y + v.y / 60.0;
    if next < TOP || next > BOTTOM {
        let y = next.clamp(TOP, BOTTOM);
        world.insert(
            e,
            Velocity {
                x: 0.0,
                y: (y - p.y) * 60.0,
            },
        );
    }
}

/// After physics: paddle hits aim the ball, goals score, and the ball keeps
/// its speed.
fn rules(world: &mut World) {
    let Some((b, pos, vel)) = ball(world) else {
        return;
    };
    let Some(score_e) = world.entities_with::<Score>().first().copied() else {
        return;
    };
    let mut score = *world.get::<Score>(score_e).expect("listed");
    if score.left >= WIN || score.right >= WIN {
        return;
    }
    let mut speed = world.get::<Ball>(b).expect("listed").speed;
    let touched = world
        .resource::<Contacts>()
        .map(|c| c.started_with(b))
        .unwrap_or_default();

    let mut v = [vel.x, vel.y];
    for other in touched {
        if Some(other) == find(world, "left_goal") {
            score.right += 1;
            serve(world, b, &score, 1.0);
            return finish(world, score_e, score, b);
        }
        if Some(other) == find(world, "right_goal") {
            score.left += 1;
            serve(world, b, &score, -1.0);
            return finish(world, score_e, score, b);
        }
        let paddle = world.get::<Position>(other).copied();
        let is_paddle = world.get::<Cpu>(other).is_some()
            || world.get::<noir_core::input::Move>(other).is_some();
        if let (true, Some(pp)) = (is_paddle, paddle) {
            // Where it hit, -1 (top end) to 1 (bottom end), sets the angle.
            let off = ((pos.y - pp.y) / HALF).clamp(-1.0, 1.0);
            let angle = off * 55f32.to_radians();
            let dir = if pp.x < 160.0 { 1.0 } else { -1.0 };
            speed = (speed * 1.06).min(260.0);
            v = [dir * angle.cos(), angle.sin()];
            world.insert(b, Ball { speed });
        }
    }
    // Keep the speed exact: bounces can't speed it up or slow it down.
    let len = (v[0] * v[0] + v[1] * v[1]).sqrt();
    if len > 0.0 {
        world.insert(
            b,
            Velocity {
                x: v[0] / len * speed,
                y: v[1] / len * speed,
            },
        );
    }
}

/// Puts the ball back in the middle, heading toward `dir` (-1 left, 1 right).
fn serve(world: &mut World, b: Entity, score: &Score, dir: f32) {
    // The serve angle changes with the total so rallies differ.
    let y = [0.35, -0.5, 0.2, -0.25, 0.45, -0.4, 0.3, -0.3, 0.5, -0.2]
        [((score.left + score.right) % 10) as usize];
    world.insert(b, Position { x: 160.0, y: 90.0 });
    world.insert(b, Ball { speed: 120.0 });
    let len = (1.0f32 + y * y).sqrt();
    world.insert(
        b,
        Velocity {
            x: dir * 120.0 / len,
            y: y * 120.0 / len,
        },
    );
}

/// Writes the score, and stops the ball when someone has won.
fn finish(world: &mut World, e: Entity, score: Score, b: Entity) {
    world.insert(e, score);
    let text = if score.left >= WIN {
        "YOU WIN".to_string()
    } else if score.right >= WIN {
        "CPU WINS".to_string()
    } else {
        format!("{}   {}", score.left, score.right)
    };
    if let Some(t) = world.get_mut::<Text>(e) {
        t.text = text;
    }
    if score.left >= WIN || score.right >= WIN {
        world.insert(b, Velocity { x: 0.0, y: 0.0 });
        world.insert(b, Position { x: 160.0, y: 90.0 });
    }
}
