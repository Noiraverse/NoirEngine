//! NoirEngine core: a small deterministic entity-component-system.
//!
//! - [`World`] owns entities and their components.
//! - [`Schedule`] runs systems in a fixed order on a fixed 60 Hz timestep.
//! - [`Rng`] is a seeded PCG32 generator, so runs are reproducible.
//! - [`World::defer`] queues spawns and despawns; the schedule applies them
//!   after each system.
//! - [`replay`] feeds per-frame input from text and checks state-hash checkpoints.
//! - [`scene`] loads and saves plain-text scene files with stable entity ids.
//! - [`levels`] switches scenes and spawns prefabs while a game runs, and
//!   [`attach`] fixes entities to each other.
//! - [`World::dump`] and [`World::state_hash`] give a stable text view and hash
//!   of the whole state, for tests, diffs and headless runs.
//!
//! ```
//! use noir_core::{Component, Schedule, World};
//!
//! #[derive(Debug, Clone, Copy)]
//! struct Counter(u32);
//! impl Component for Counter {
//!     const NAME: &'static str = "Counter";
//! }
//!
//! let mut world = World::new(1);
//! let e = world.spawn();
//! world.insert(e, Counter(0));
//!
//! let mut schedule = Schedule::new();
//! schedule.add_system("count", |w: &mut World| {
//!     for e in w.entities_with::<Counter>() {
//!         w.get_mut::<Counter>(e).unwrap().0 += 1;
//!     }
//! });
//! schedule.run_frames(&mut world, 3);
//! assert_eq!(world.get::<Counter>(e).unwrap().0, 3);
//! ```

#![deny(missing_docs)]

pub mod aim;
mod amount;
pub mod attach;
pub mod audio;
pub mod board;
pub mod clips;
pub mod components;
pub mod files;
pub mod input;
pub mod levels;
pub mod math;
pub mod nav;
pub mod particles;
pub mod replay;
mod rng;
pub mod rules;
pub mod sample;
pub mod scene;
mod schedule;
pub mod space;
pub mod storage;
pub mod tiled;
pub mod tilemap;
pub mod time;
pub mod touch;
pub mod tween;
pub mod ui;
mod world;
mod xml;

pub mod fields;

/// The math functions behind [`math`], for code that `noir export` generates.
#[doc(hidden)]
pub use libm;

pub use amount::Amount;
pub use rng::Rng;
pub use schedule::{FIXED_DT, Profile, Schedule, System, Timing};
pub use world::{Component, Entity, Slots, View, World};

/// Everything a game crate usually needs: `use noir_core::prelude::*;`.
pub mod prelude {
    pub use crate::audio::{play, play_music};
    pub use crate::components::{Angle, Animation, Image, Name, Position, Sprite, Text, Velocity};
    pub use crate::input::{Input, Move};
    pub use crate::levels::{change_scene, spawn_prefab, spawn_prefab_3d};
    pub use crate::math;
    pub use crate::scene::{find, set_text};
    pub use crate::{Component, Entity, FIXED_DT, World, scene_component};
}
