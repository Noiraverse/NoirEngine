//! Sound requests. Systems ask for a sound here and the frame loop hands it
//! to the mixer (`noir_audio`). Nothing here makes noise, so a headless run
//! keeps the same log as a windowed one, and tests can check what played.

use crate::fields::{Schema, schema};
use crate::scene::{Fields, SceneComponent};
use crate::{Component, World};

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
    /// How fast it plays, and so how high it sounds: 1 is as recorded, 2 twice as fast.
    pub pitch: f32,
    /// The volume control it goes through.
    pub bus: Bus,
    /// A [`Music`] asked for it. Mixers follow [`wanted`] for those, so this one is only for
    /// logs. An empty `sound` means that the music ends.
    pub held: bool,
}

/// The music that plays now, for as long as this says so. A change of `sound` fades the old track
/// out and the new one in, and an empty one ends the music. Only the first `Music` counts.
#[derive(Debug, Clone, PartialEq)]
pub struct Music {
    /// The sound's name, or empty for silence.
    pub sound: String,
    /// 0 is silent, 1 is full volume.
    pub volume: f32,
    /// How many seconds it takes from silent to full volume, or back.
    pub fade: f32,
}

/// The volume controls: `all` for everything, and one each for music and for sound effects. A
/// settings menu changes these.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Volumes {
    /// Everything, 0 to 1.
    pub all: f32,
    /// Music, 0 to 1.
    pub music: f32,
    /// Sound effects, 0 to 1.
    pub sounds: f32,
}

impl Component for Music {
    const NAME: &'static str = "Music";
}
impl Component for Volumes {
    const NAME: &'static str = "Volumes";
}

/// Reads a volume. A bit too much is what a fade in steps ends with, and more is a percentage.
fn volume(f: &mut Fields, key: &str) -> Result<f32, String> {
    let v = f.f32(key, Some(1.0))?;
    if v > 1.5 {
        return Err(format!("`{key}` goes from 0 to 1, got {v}."));
    }
    Ok(v)
}

impl SceneComponent for Music {
    fn schema() -> Schema {
        schema("sound= volume=1 fade=1")
    }
    fn from_fields(f: &mut Fields) -> Result<Self, String> {
        let fade = f.f32("fade", Some(1.0))?;
        if fade < 0.0 {
            return Err(format!("`fade` is how many seconds it takes, got {fade}."));
        }
        Ok(Music {
            sound: f.text("sound", Some(""))?,
            volume: volume(f, "volume")?,
            fade,
        })
    }
    fn to_fields(&self) -> Vec<(&'static str, String)> {
        vec![
            ("sound", self.sound.clone()),
            ("volume", self.volume.to_string()),
            ("fade", self.fade.to_string()),
        ]
    }
}

impl SceneComponent for Volumes {
    fn from_fields(f: &mut Fields) -> Result<Self, String> {
        Ok(Volumes {
            all: volume(f, "all")?,
            music: volume(f, "music")?,
            sounds: volume(f, "sounds")?,
        })
    }
    fn to_fields(&self) -> Vec<(&'static str, String)> {
        vec![
            ("all", self.all.to_string()),
            ("music", self.music.to_string()),
            ("sounds", self.sounds.to_string()),
        ]
    }
}

/// What a mixer should be doing now, from the world's [`Music`] and [`Volumes`]. `None` where the
/// world has no such component.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Wanted {
    /// The track.
    pub music: Option<Music>,
    /// The volume controls, each 0 to 1.
    pub volumes: Option<Volumes>,
}

/// What this world wants to hear. A host gives it to its mixer every frame.
pub fn wanted(world: &World) -> Wanted {
    let first = |v: Vec<crate::Entity>| v.first().copied();
    let music = first(world.entities_with::<Music>()).and_then(|e| world.get::<Music>(e));
    let volumes = first(world.entities_with::<Volumes>()).and_then(|e| world.get::<Volumes>(e));
    let known = |v: f32| {
        if v.is_finite() {
            v.clamp(0.0, 1.0)
        } else {
            0.0
        }
    };
    Wanted {
        music: music.map(|m| Music {
            volume: known(m.volume),
            ..m.clone()
        }),
        volumes: volumes.map(|v| Volumes {
            all: known(v.all),
            music: known(v.music),
            sounds: known(v.sounds),
        }),
    }
}

/// The track that was logged last.
struct Logged(String);

/// System: logs each change of a [`Music`]'s sound, at the end of a frame.
pub fn music(world: &mut World) {
    let now = wanted(world).music;
    let before = world
        .resource::<Logged>()
        .map_or(String::new(), |l| l.0.clone());
    let (sound, volume) = now.map_or((String::new(), 0.0), |m| (m.sound, m.volume));
    if sound != before {
        push(world, &sound, volume, 0.0, Bus::Music);
        if let Some(last) = world
            .resource_mut::<SoundLog>()
            .and_then(|l| l.0.last_mut())
        {
            last.held = true;
        }
        world.insert_resource(Logged(sound));
    }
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
        pitch: 1.0,
        bus,
        held: false,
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

/// [`play`], faster and higher with a `pitch` above 1, or slower and lower below it. It stays
/// between 0.1 and 10.
pub fn play_pitched(world: &mut World, sound: &str, volume: f32, pan: f32, pitch: f32) {
    play(world, sound, volume, pan);
    let last = world.resource_mut::<SoundLog>();
    if let Some(last) = last.and_then(|l| l.0.last_mut()) {
        last.pitch = if pitch.is_finite() {
            pitch.clamp(0.1, 10.0)
        } else {
            1.0
        };
    }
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
    fn music_is_what_its_component_says() {
        let mut w = World::new(0);
        assert_eq!(wanted(&w), Wanted::default());
        let e = w.spawn();
        let track = |sound: &str, volume| {
            crate::scene::from_pairs::<Music>(vec![
                ("sound".into(), sound.into()),
                ("volume".into(), format!("{volume}")),
            ])
        };
        for (sound, volume) in [
            ("", 1.0),
            ("calm", 0.5),
            ("calm", 0.2),
            ("boss", 1.0),
            ("", 1.0),
        ] {
            w.insert(e, track(sound, volume).unwrap());
            music(&mut w);
            music(&mut w);
        }
        let l = log(&w).iter().map(|s| (s.sound.as_str(), s.volume, s.held));
        assert_eq!(
            l.collect::<Vec<_>>(),
            [("calm", 0.5, true), ("boss", 1.0, true), ("", 1.0, true)]
        );
        w.insert(e, track("calm", -0.1).unwrap());
        assert_eq!(wanted(&w).music.unwrap().volume, 0.0);
        assert!(track("calm", 80.0).unwrap_err().contains("0 to 1"));
    }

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
        play_pitched(&mut w, "blip", 1.0, 0.0, 1.5);
        play_pitched(&mut w, "blip", 1.0, 0.0, f32::NAN);
        play_pitched(&mut w, "blip", 1.0, 0.0, -2.0);
        let pitches: Vec<f32> = log(&w).iter().map(|s| s.pitch).collect();
        assert_eq!(pitches, [1.0, 1.0, 1.5, 1.0, 0.1]);
        // PLAYBACK-20: a speed divided by a zero maximum is silent, not NaN.
        play(&mut w, "hit", f32::NAN, f32::NAN);
        assert_eq!((log(&w)[5].volume, log(&w)[5].pan), (0.0, 0.0));
    }
}
