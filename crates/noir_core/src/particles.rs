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
use std::fmt::{self, Write};

use crate::components::Position;
use crate::scene::{Fields, SceneComponent, color_text};
use crate::{Component, Rng, World};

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
    /// Particles made at once on the first frame it is `on`.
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
    seed: u64,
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
        let seed = f.f32("seed", Some(1.0))? as u64;
        // Where a saved emitter left off; a scene's author never writes these.
        let mut rng = Rng::new(seed);
        if f.has("rng") {
            let state = f.text("rng", None)?;
            let state = state
                .parse()
                .map_err(|_| format!("`rng` must be a whole number, got `{state}`."))?;
            rng = Rng::from_state([state, rng.state()[1]]);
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
            particles: if f.has("live") {
                read_live(&f.text("live", None)?)?
            } else {
                Vec::new()
            },
            seed,
            carry: f.f32("carry", Some(0.0))?.clamp(0.0, 1.0),
            burst_done: f.bool("burst_done", false)?,
            rng,
        })
    }
    fn to_fields(&self) -> Vec<(&'static str, String)> {
        let n = |v: f32| v.to_string();
        // Game code can set more than a scene may ask for.
        let rate = if self.rate.is_nan() { 0.0 } else { self.rate };
        let mut v = vec![
            ("rate", n(rate.clamp(0.0, MAX_RATE))),
            ("burst", self.burst.min(MAX_PARTICLES as u32).to_string()),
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
        ];
        if self.seed != 1 {
            v.push(("seed", self.seed.to_string()));
        }
        if self.rng.state() != Rng::new(self.seed).state() {
            v.push(("rng", self.rng.state()[0].to_string()));
        }
        if self.carry != 0.0 {
            v.push(("carry", n(self.carry)));
        }
        if self.burst_done && self.burst > 0 {
            v.push(("burst_done", "true".into()));
        }
        if !self.particles.is_empty() {
            v.push(("live", write_live(&self.particles)));
        }
        v
    }
}

/// Live particles for a save: 8 hex digits for each number, so none is rounded.
fn write_live(particles: &[Particle]) -> String {
    let mut out = String::with_capacity(particles.len() * 40);
    for p in particles.iter().take(MAX_PARTICLES) {
        for v in [p.x, p.y, p.vx, p.vy, p.age] {
            let _ = write!(out, "{:08x}", v.to_bits());
        }
    }
    out
}

/// Reads what [`write_live`] wrote.
fn read_live(text: &str) -> Result<Vec<Particle>, String> {
    let bad = || "`live` is damaged; only a saved game has it.".to_string();
    let (particles, []) = text.as_bytes().as_chunks::<40>() else {
        return Err(bad());
    };
    if particles.len() > MAX_PARTICLES {
        return Err(bad());
    }
    let number = |hex: &[u8]| {
        let hex = std::str::from_utf8(hex).ok()?;
        Some(f32::from_bits(u32::from_str_radix(hex, 16).ok()?))
    };
    let particle = |p: &[u8; 40]| {
        Some(Particle {
            x: number(&p[..8])?,
            y: number(&p[8..16])?,
            vx: number(&p[16..24])?,
            vy: number(&p[24..32])?,
            age: number(&p[32..])?,
        })
    };
    let read: Option<Vec<_>> = particles.iter().map(particle).collect();
    read.ok_or_else(bad)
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
        let dt = crate::time::pace_of(world, e).dt;
        let em = world.get_mut::<Emitter>(e).unwrap();
        let (life, gravity) = (em.life, em.gravity);
        em.particles.retain_mut(|p| {
            p.age += dt;
            p.vy += gravity * dt;
            p.x += p.vx * dt;
            p.y += p.vy * dt;
            p.age < life
        });
        // Never more than MAX_PARTICLES alive, whatever rate and burst say (CODE-4).
        let room = |em: &Emitter| MAX_PARTICLES.saturating_sub(em.particles.len());
        if em.on && dt > 0.0 && !em.burst_done {
            em.burst_done = true;
            for _ in 0..(em.burst as usize).min(room(em)) {
                em.spawn(at.x, at.y);
            }
        }
        if em.on {
            em.carry += em.rate * dt;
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

    fn emitter(fields: &str) -> crate::scene::Scene {
        let t = format!("noir-scene 1\n[e]\nPosition x=5 y=5\nEmitter {fields}\n");
        load(&t, &Registry::new(), 0).unwrap()
    }
    fn particles(s: &crate::scene::Scene) -> Vec<Particle> {
        s.world.query::<Emitter>()[0].1.particles.clone()
    }

    #[test]
    fn a_saved_emitter_carries_on() {
        // CORE-11 and PLAYBACK-12: the seed was lost and a finished burst fired again.
        let reg = Registry::new();
        let mut a = emitter("rate=45 burst=5 life=0.2 seed=7");
        let fresh = crate::scene::save(&a, &reg);
        assert!(
            fresh.contains("seed=7") && !fresh.contains("burst_done"),
            "{fresh}"
        );
        for _ in 0..61 {
            update(&mut a.world);
        }
        let mut b = load(&crate::scene::save_game(&a, &reg), &reg, 0).unwrap();
        // Live ones are saved too: without them the two worlds had different hashes.
        assert!(!particles(&a).is_empty());
        assert_eq!(a.world.state_hash(), b.world.state_hash());
        for _ in 0..20 {
            assert_eq!(particles(&a), particles(&b));
            update(&mut a.world);
            update(&mut b.world);
        }
        for bad in ["live=12", &format!("live={}", "é".repeat(20))] {
            let t = format!("noir-scene 1\n[e]\nPosition x=5 y=5\nEmitter {bad}\n");
            assert!(load(&t, &reg, 0).is_err(), "{bad} loaded");
        }
    }

    #[test]
    fn an_emitter_that_is_off_keeps_its_burst() {
        // PLAYBACK-13: the burst fired with `on=false`.
        let mut s = emitter("rate=0 burst=50 on=false");
        update(&mut s.world);
        assert!(particles(&s).is_empty());
        let e = crate::scene::find(&s.world, "e").unwrap();
        s.world.get_mut::<Emitter>(e).unwrap().on = true;
        update(&mut s.world);
        assert_eq!(particles(&s).len(), 50);
    }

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
