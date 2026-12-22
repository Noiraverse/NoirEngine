//! Sound requests. Systems ask for a sound here and the frame loop hands it
//! to the mixer (`noir_audio`). Nothing here makes noise, so a headless run
//! keeps the same log as a windowed one, and tests can check what played.

use crate::World;

/// Which volume control a sound goes through.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bus {
    /// Sound effects: each play is a fresh, overlapping sound.
    Sfx,
    /// Music loops until another track starts.
    Music,
}

impl Bus {
    /// The bus's name in scene and log files: `sfx` or `music`.
    pub fn name(self) -> &'static str {
        match self {
            Bus::Sfx => "sfx",
            Bus::Music => "music",
        }
    }
}

/// One request to play a sound.
#[derive(Debug, Clone, PartialEq)]
pub struct PlaySound {
    /// The frame the sound was asked for.
    pub frame: u64,
    /// The sound's name, its file name without the extension.
    pub sound: String,
    /// 0 is silent, 1 is full volume.
    pub volume: f32,
    /// -1 is hard left, 0 center, 1 hard right.
    pub pan: f32,
    /// The volume control it goes through.
    pub bus: Bus,
}

/// Every sound requested since the world was made, in order. It's a
/// resource, so it isn't part of the state hash.
// shortcut: grows for the whole session (about 50 bytes a sound); trim it
// once games run for hours.
#[derive(Debug, Default)]
pub struct SoundLog(pub Vec<PlaySound>);

fn push(world: &mut World, sound: &str, volume: f32, pan: f32, bus: Bus) {
    let frame = world.frame();
    // `clamp` keeps NaN, which would garble everything playing with this sound.
    let known = |v: f32| if v.is_finite() { v } else { 0.0 };
    let entry = PlaySound {
        frame,
        sound: sound.to_string(),
        volume: known(volume).clamp(0.0, 1.0),
        pan: known(pan).clamp(-1.0, 1.0),
        bus,
    };
    match world.resource_mut::<SoundLog>() {
        Some(log) => log.0.push(entry),
        None => world.insert_resource(SoundLog(vec![entry])),
    }
}

/// Plays a sound effect once.
pub fn play(world: &mut World, sound: &str, volume: f32, pan: f32) {
    push(world, sound, volume, pan, Bus::Sfx);
}

/// Starts a music track, looping, in place of the current one.
pub fn play_music(world: &mut World, sound: &str, volume: f32) {
    push(world, sound, volume, 0.0, Bus::Music);
}

/// Every sound requested so far.
pub fn log(world: &World) -> &[PlaySound] {
    world.resource::<SoundLog>().map_or(&[], |l| &l.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_are_logged_with_their_frame() {
        let mut w = World::new(0);
        assert!(log(&w).is_empty());
        play(&mut w, "blip", 2.0, -3.0);
        w.advance_frame();
        play_music(&mut w, "theme", 0.5);
        let l = log(&w);
        assert_eq!(l.len(), 2);
        assert_eq!((l[0].frame, l[0].volume, l[0].pan), (0, 1.0, -1.0));
        assert_eq!((l[1].frame, l[1].bus), (1, Bus::Music));
        // PLAYBACK-20: a speed divided by a zero maximum is silent, not NaN.
        play(&mut w, "hit", f32::NAN, f32::NAN);
        assert_eq!((log(&w)[2].volume, log(&w)[2].pan), (0.0, 0.0));
    }
}
