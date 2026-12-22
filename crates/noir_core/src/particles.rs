//! Particle emitters. An `Emitter` on an entity sprays small square
//! particles from its `Position`:
//!
//! ```text
//! [sparks]
//! Position x=160 y=90
//! Emitter rate=60 life=0.8 speed=50 angle=-90 spread=60 gravity=120 start=#ffd060 end=#ff402000
//! ```
//!
//! Particles live inside the emitter, not as entities, so 100,000 of them
//! stay cheap. Each one fades from `start` to `end` color over its life.

use crate::math;
use std::fmt;

use crate::components::Position;
use crate::scene::{Fields, SceneComponent, color_text};
use crate::{Component, FIXED_DT, Rng, World};

/// One live particle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Particle {
    /// Left to right, in world units.
    pub x: f32,
    /// Top to bottom, in world units.
    pub y: f32,
    /// Rightward speed, units per second.
    pub vx: f32,
    /// Downward speed, units per second.
    pub vy: f32,
    /// Seconds since it was born.
    pub age: f32,
}

#[derive(Clone)]
/// Makes particles at its entity's `Position` and moves them each frame.
pub struct Emitter {
    /// New particles per second.
    pub rate: f32,
    /// Particles made at once on the first frame.
    pub burst: u32,
    /// Seconds each particle lives.
    pub life: f32,
    /// Starting speed, units per second, and how much it varies (0 to 1).
    pub speed: f32,
    /// How much the starting speed varies, 0 to 1.
    pub jitter: f32,
    /// Direction in degrees (0 is right, -90 is up) and the cone around it.
    pub angle: f32,
    /// Width of the cone in degrees.
    pub spread: f32,
    /// Downward pull, units per second squared.
    pub gravity: f32,
    /// Side of each square particle, in world units.
    pub size: f32,
    /// sRGB colors at birth and at death; alpha fades too.
    pub start: [u8; 4],
    /// Color at death.
    pub end: [u8; 4],
    /// Whether it makes new particles; live ones finish either way.
    pub on: bool,
    /// The live particles, oldest first.
    pub particles: Vec<Particle>,
    carry: f32,
    burst_done: bool,
    rng: Rng,
}

impl Component for Emitter {
    const NAME: &'static str = "Emitter";
}

// Only the count of live particles, so state dumps stay short.
impl fmt::Debug for Emitter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Emitter {{ on: {}, particles: {} }}",
            self.on,
            self.particles.len()
        )
    }
}

/// The most particles one emitter keeps alive.
pub const MAX_PARTICLES: usize = 250_000;
/// The highest `rate` a scene file may ask for, in particles a second.
pub const MAX_RATE: f32 = 1_000_000.0;

impl SceneComponent for Emitter {
    fn from_fields(f: &mut Fields) -> Result<Self, String> {
        let rate = f.f32("rate", Some(30.0))?;
        if !(0.0..=MAX_RATE).contains(&rate) {
            return Err(format!(
                "rate={rate} is out of range; use 0 to {MAX_RATE} particles a second."
            ));
        }
        let burst = f.f32("burst", Some(0.0))?;
        if !(0.0..=MAX_PARTICLES as f32).contains(&burst) {
            return Err(format!(
                "burst={burst} is out of range; use 0 to {MAX_PARTICLES}."
            ));
        }
        Ok(Emitter {
            rate,
            burst: burst as u32,
            life: f.f32("life", Some(1.0))?,
            speed: f.f32("speed", Some(40.0))?,
            jitter: f.f32("jitter", Some(0.0))?,
            angle: f.f32("angle", Some(-90.0))?,
            spread: f.f32("spread", Some(360.0))?,
            gravity: f.f32("gravity", Some(0.0))?,
            size: f.f32("size", Some(2.0))?,
            start: f.color("start", Some([255; 4]))?,
            end: f.color("end", Some([255, 255, 255, 0]))?,
            on: f.bool("on", true)?,
            particles: Vec::new(),
            carry: 0.0,
            burst_done: false,
            rng: Rng::new(f.f32("seed", Some(1.0))? as u64),
        })
    }
    fn to_fields(&self) -> Vec<(&'static str, String)> {
        let n = |v: f32| v.to_string();
        vec![
            ("rate", n(self.rate)),
            ("burst", self.burst.to_string()),
            ("life", n(self.life)),
            ("speed", n(self.speed)),
            ("jitter", n(self.jitter)),
            ("angle", n(self.angle)),
            ("spread", n(self.spread)),
            ("gravity", n(self.gravity)),
            ("size", n(self.size)),
            ("start", color_text(self.start)),
            ("end", color_text(self.end)),
            ("on", self.on.to_string()),
        ]
    }
}

impl Emitter {
    /// The particle's sRGB color at its age, blended from `start` to `end`.
    pub fn color(&self, p: &Particle) -> [u8; 4] {
        let t = (p.age / self.life).clamp(0.0, 1.0);
        std::array::from_fn(|i| {
            (f32::from(self.start[i]) + (f32::from(self.end[i]) - f32::from(self.start[i])) * t)
                .round() as u8
        })
    }

    fn spawn(&mut self, x: f32, y: f32) {
        let a = (self.angle + (self.rng.next_f32() - 0.5) * self.spread).to_radians();
        let s = self.speed * (1.0 + (self.rng.next_f32() * 2.0 - 1.0) * self.jitter);
        self.particles.push(Particle {
            x,
            y,
            vx: math::cos(a) * s,
            vy: math::sin(a) * s,
            age: 0.0,
        });
    }
}

/// Built-in system: ages and moves particles, drops dead ones, makes new ones.
pub fn update(world: &mut World) {
    for e in world.entities_with::<Emitter>() {
        let at = world
            .get::<Position>(e)
            .copied()
            .unwrap_or(Position { x: 0.0, y: 0.0 });
        let em = world.get_mut::<Emitter>(e).unwrap();
        let (life, gravity) = (em.life, em.gravity);
        em.particles.retain_mut(|p| {
            p.age += FIXED_DT;
            p.vy += gravity * FIXED_DT;
            p.x += p.vx * FIXED_DT;
            p.y += p.vy * FIXED_DT;
            p.age < life
        });
        // Never more than MAX_PARTICLES alive, whatever rate and burst say (CODE-4).
        let room = |em: &Emitter| MAX_PARTICLES.saturating_sub(em.particles.len());
        if !em.burst_done {
            em.burst_done = true;
            for _ in 0..(em.burst as usize).min(room(em)) {
                em.spawn(at.x, at.y);
            }
        }
        if em.on {
            em.carry += em.rate * FIXED_DT;
            if em.carry >= 1.0 {
                // Spawns the whole part at once; a huge rate used to loop for ever.
                let n = (em.carry as usize).min(room(em));
                em.carry = em.carry.fract();
                for _ in 0..n {
                    em.spawn(at.x, at.y);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::{Registry, load};

    #[test]
    fn huge_rates_and_bursts_are_refused_or_capped() {
        // CODE-4: rate=1e30 looped for ever and a 5,000,000 burst ran out of memory.
        let reg = Registry::new();
        for bad in ["rate=1e30", "rate=-1", "burst=5000000"] {
            let t = format!("noir-scene 1\n[a]\nPosition x=0 y=0\nEmitter {bad}\n");
            assert!(load(&t, &reg, 0).is_err(), "{bad} loaded");
        }
        let t = "noir-scene 1\n[a]\nPosition x=0 y=0\nEmitter rate=10\n";
        let mut s = load(t, &reg, 0).unwrap();
        let e = crate::scene::find(&s.world, "a").unwrap();
        s.world.get_mut::<Emitter>(e).unwrap().rate = 1e30;
        update(&mut s.world);
        update(&mut s.world);
        assert_eq!(
            s.world.get::<Emitter>(e).unwrap().particles.len(),
            MAX_PARTICLES
        );
    }
}
