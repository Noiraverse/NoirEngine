use crate::World;

/// Length of one simulation step in seconds (60 Hz).
pub const FIXED_DT: f32 = 1.0 / 60.0;

/// A system: a function that updates the world once per frame.
pub type System = fn(&mut World);

/// Ordered list of systems. Systems run in the order they were added.
#[derive(Default)]
pub struct Schedule {
    systems: Vec<(&'static str, System)>,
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
        self.systems.push((name, system));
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
        for (_, system) in &self.systems {
            system(world);
            world.apply_deferred();
        }
        world.advance_frame();
    }

    /// Runs `frames` fixed steps.
    pub fn run_frames(&self, world: &mut World, frames: u64) {
        for _ in 0..frames {
            self.run_frame(world);
        }
    }
}
