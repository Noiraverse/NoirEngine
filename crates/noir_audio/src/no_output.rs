//! Stands in for the sound device in a build without the `device` feature.

use std::sync::{Arc, Mutex};

use crate::Mixer;

/// A sound stream that never opens, since this build has no live sound.
pub struct Output {
    /// The mixer the stream would read from.
    pub mixer: Arc<Mutex<Mixer>>,
    /// Name of the output device.
    pub device: String,
}

impl Output {
    /// Always an error that says why there's no sound.
    pub fn start(mixer: Mixer) -> Result<Output, String> {
        Self::share(Arc::new(Mutex::new(mixer)))
    }

    /// Does nothing.
    pub fn wake(&self) {}

    /// Always an error that says why there's no sound.
    pub fn share(_: Arc<Mutex<Mixer>>) -> Result<Output, String> {
        Err("this build has no live sound. Build noir_cli with its `sound` feature, which is on by default, to hear the game.".into())
    }
}
