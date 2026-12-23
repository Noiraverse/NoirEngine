//! How fast a game's time goes, for a pause and for slow motion.
//!
//! Every frame still runs, and a game's own code with it. What changes is how much time the
//! engine's systems let pass in it.

use crate::fields::{Schema, schema};
use crate::scene::{Fields, SceneComponent};
use crate::{Component, Entity, FIXED_DT, World};

/// The speed of everything that the engine moves. 0 is a pause, 0.5 slow motion. Only the first
/// `Time` counts.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Time {
    /// 1 is the normal speed.
    pub speed: f32,
    /// What is left of a tick, for what counts whole ones.
    part: f32,
}

/// Faster than this, bodies start to pass through each other.
const FASTEST: f32 = 4.0;

impl Component for Time {
    const NAME: &'static str = "Time";
}

impl SceneComponent for Time {
    fn schema() -> Schema {
        schema("speed=1")
    }
    fn from_fields(f: &mut Fields) -> Result<Self, String> {
        let speed = f.f32("speed", Some(1.0))?;
        if !(0.0..=FASTEST).contains(&speed) {
            return Err(format!(
                "`speed` goes from 0, a pause, to {FASTEST}, and 1 is normal. Got {speed}."
            ));
        }
        let part = f.f32("part", Some(0.0))?;
        Ok(Time { speed, part })
    }
    fn to_fields(&self) -> Vec<(&'static str, String)> {
        let mut v = vec![("speed", self.speed.to_string())];
        if self.part != 0.0 {
            v.push(("part", self.part.to_string()));
        }
        v
    }
}

crate::scene_component! {
    /// Keeps the thing going at the normal speed, also in a pause: its `Tween`, `Timer`,
    /// `Animation`, `Emitter` and `Velocity`. A `Body` can't have it.
    #[derive(Copy)]
    pub struct Always {}
}

/// The game is over: a resource that is there from `stop` until the player asks for another round
/// or another level starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Over {
    /// Whether the scene can ask for another round. Timers and bodies then stand still
    /// until it does. Otherwise nothing would start them again.
    pub waits: bool,
}

/// Whether timers and bodies stand still because the game is over.
pub fn waits(world: &World) -> bool {
    world.resource::<Over>().is_some_and(|o| o.waits)
}

/// For save games.
pub(crate) fn save_over(world: &World) -> Option<String> {
    world
        .resource::<Over>()
        .map(|o| u8::from(o.waits).to_string())
}

/// Reads what [`save_over`] wrote.
pub(crate) fn load_over(world: &mut World, data: &str) -> Result<(), String> {
    world.insert_resource(Over { waits: data == "1" });
    Ok(())
}

/// How much time passes in one frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pace {
    /// In seconds. 0 in a pause.
    pub dt: f32,
    /// In whole ticks, for what counts those.
    pub ticks: u32,
}

const NORMAL: Pace = Pace {
    dt: FIXED_DT,
    ticks: 1,
};

/// System: works out this frame's [`Pace`]. Runs right after a game's own code.
pub fn time(world: &mut World) {
    let Some(&e) = world.entities_with::<Time>().first() else {
        world.remove_resource::<Pace>();
        return;
    };
    let t = world.get_mut::<Time>(e).expect("listed");
    let speed = if t.speed.is_finite() {
        t.speed.clamp(0.0, FASTEST)
    } else {
        1.0
    };
    let sum = t.part + speed;
    let ticks = sum as u32;
    t.part = sum - ticks as f32;
    world.insert_resource(Pace {
        dt: FIXED_DT * speed,
        ticks,
    });
}

/// How much time passes in this frame.
pub fn pace(world: &World) -> Pace {
    world.resource::<Pace>().copied().unwrap_or(NORMAL)
}

/// The same for one thing, which may have an [`Always`].
pub fn pace_of(world: &World, e: Entity) -> Pace {
    match world.get::<Always>(e) {
        Some(_) => NORMAL,
        None => pace(world),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::from_pairs;

    #[test]
    fn half_speed_is_half_the_ticks() {
        let mut w = World::new(0);
        time(&mut w);
        assert_eq!(pace(&w), NORMAL);
        let e = w.spawn();
        for (speed, ticks) in [(1.0, 600), (0.0, 0), (0.5, 300), (0.25, 150), (3.0, 1800)] {
            let t = from_pairs::<Time>(vec![("speed".into(), format!("{speed}"))]).unwrap();
            w.insert(e, t);
            let mut sum = 0;
            for _ in 0..600 {
                time(&mut w);
                assert_eq!(pace(&w).dt, FIXED_DT * speed);
                sum += pace(&w).ticks;
            }
            assert_eq!(sum, ticks, "{speed}");
        }
        for wrong in ["-1", "50"] {
            let m = from_pairs::<Time>(vec![("speed".into(), wrong.into())]).unwrap_err();
            assert!(m.contains("from 0, a pause, to 4"), "{m}");
        }
    }
}
