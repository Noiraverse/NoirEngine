use std::cell::RefCell;
use std::time::{Duration, Instant};

use crate::World;

/// Length of one simulation step in seconds (60 Hz).
pub const FIXED_DT: f32 = 1.0 / 60.0;

/// A system: a function that updates the world once per frame.
pub type System = fn(&mut World);

/// How long one system took, over the frames measured.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Timing {
    /// The system's name.
    pub name: &'static str,
    /// Its time in all frames together.
    pub total: Duration,
    /// Its longest frame.
    pub worst: Duration,
    /// Which frame that was.
    pub worst_frame: u64,
}

/// What [`Schedule::measure`] has gathered.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Profile {
    /// Frames measured.
    pub frames: u64,
    /// Every system, in run order.
    pub systems: Vec<Timing>,
}

/// Ordered list of systems. Systems run in the order they were added.
#[derive(Default)]
pub struct Schedule {
    systems: Vec<(&'static str, System)>,
    profile: Option<RefCell<Profile>>,
}

impl Schedule {
    /// An empty schedule.
    pub fn new() -> Self {
        Self::default()
    }

    /// Appends a system. Names are for diagnostics and must be unique.
    ///
    /// # Panics
    /// If a system with the same name was already added.
    pub fn add_system(&mut self, name: &'static str, system: System) -> &mut Self {
        assert!(
            self.systems.iter().all(|(n, _)| *n != name),
            "system `{name}` is already in the schedule; give each system a unique name"
        );
        // Times are kept by position, so a new system starts them over.
        self.systems.push((name, system));
        if self.profile.is_some() {
            self.measure();
        }
        self
    }

    /// Names of the systems, in run order.
    pub fn system_names(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.systems.iter().map(|(n, _)| *n)
    }

    /// Runs every system once, then advances the world's frame counter.
    ///
    /// The end of each system is a sync point: changes the system queued with
    /// [`World::defer`] are applied before the next system starts.
    pub fn run_frame(&self, world: &mut World) {
        let frame = world.frame();
        for (i, (_, system)) in self.systems.iter().enumerate() {
            // The web has no `Instant`, so the clock is only read when asked for.
            let start = self.profile.as_ref().map(|_| Instant::now());
            system(world);
            world.apply_deferred();
            if let (Some(p), Some(start)) = (&self.profile, start) {
                let took = start.elapsed();
                let t = &mut p.borrow_mut().systems[i];
                t.total += took;
                if took > t.worst {
                    (t.worst, t.worst_frame) = (took, frame);
                }
            }
        }
        if let Some(p) = &self.profile {
            p.borrow_mut().frames += 1;
        }
        world.advance_frame();
    }

    /// Starts timing every system from the next frame on, from zero. Timing
    /// reads the clock and never touches the world, so runs stay the same.
    pub fn measure(&mut self) {
        let timing = |(name, _): &(&'static str, System)| Timing {
            name,
            total: Duration::ZERO,
            worst: Duration::ZERO,
            worst_frame: 0,
        };
        self.profile = Some(RefCell::new(Profile {
            frames: 0,
            systems: self.systems.iter().map(timing).collect(),
        }));
    }

    /// The times since [`Schedule::measure`]; `None` if it wasn't called.
    pub fn profile(&self) -> Option<Profile> {
        self.profile.as_ref().map(|p| p.borrow().clone())
    }

    /// Runs `frames` fixed steps.
    pub fn run_frames(&self, world: &mut World, frames: u64) {
        for _ in 0..frames {
            self.run_frame(world);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measuring_times_each_system_and_changes_nothing() {
        fn slow(w: &mut World) {
            if w.frame() == 2 {
                std::thread::sleep(Duration::from_millis(20));
            }
            let e = w.spawn();
            let x = w.rng.next_f32();
            w.insert(e, crate::components::Position { x, y: 0.0 });
        }
        fn quick(_: &mut World) {}
        let run = |measure: bool| {
            let mut s = Schedule::new();
            s.add_system("slow", slow);
            if measure {
                s.measure();
            }
            s.add_system("quick", quick);
            let mut w = World::new(7);
            s.run_frames(&mut w, 5);
            (w.state_hash(), s.profile())
        };
        let (hash, none) = run(false);
        let (same, p) = run(true);
        assert_eq!((hash, none), (same, None));
        let p = p.unwrap();
        assert_eq!(p.frames, 5);
        let [slow, quick] = &p.systems[..] else {
            panic!("{p:?}")
        };
        assert_eq!((slow.name, slow.worst_frame), ("slow", 2));
        assert!(slow.worst >= Duration::from_millis(20) && slow.total >= slow.worst);
        assert_eq!(quick.name, "quick");
        assert!(quick.total < slow.total);
    }
}
