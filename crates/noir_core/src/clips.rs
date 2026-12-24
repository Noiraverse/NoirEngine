//! Animations by name: rules say `hero.Clips.play = "run"`, and the right pictures follow.

use crate::components::Image;
use crate::space::{Mesh, Skeleton};
use crate::{Entity, World};

crate::scene_component! {
    /// The animations of a thing by name, and which one plays. With an [`Image`] of several cells,
    /// `list` says which cells each has: `idle=0-3/10 run=4-9/5 jump=10 die=11-14/6!` shows the
    /// cells 0 to 3 for 10 frames each, and so on, and `!` plays it only once. With a model, the
    /// names are those of its glTF animations. They need no list, except for one that plays only
    /// once, which has its length in seconds: `attack=0.8!`.
    ///
    /// A new name in `play` begins at the start. `done` is true once one that plays only once is
    /// over, and it stays on its last picture. `now` is the one that began, and an empty `now` lets
    /// it begin again. `tick` counts its frames.
    pub struct Clips { list: String = "", play: String = "", done: bool = false, now: String = "", tick: u32 = 0 }
}

/// One animation of a [`Clips`] list.
#[derive(Debug, Clone, PartialEq)]
pub struct Clip {
    /// What `play` calls it.
    pub name: String,
    /// The first cell of the sheet, or the length in seconds for a model.
    pub from: f32,
    /// The last cell.
    pub to: u32,
    /// How many frames each cell shows.
    pub every: u32,
    /// It plays once and stays at its end.
    pub once: bool,
}

/// How many frames a cell shows when the list doesn't say.
const EVERY: u32 = 6;

impl Clip {
    fn read(word: &str) -> Option<Clip> {
        let (name, rest) = word.split_once('=')?;
        let (rest, once) = match rest.strip_suffix('!') {
            Some(rest) => (rest, true),
            None => (rest, false),
        };
        let (cells, every) = match rest.split_once('/') {
            Some((cells, every)) => (cells, every.parse().ok().filter(|n| *n > 0)?),
            None => (rest, EVERY),
        };
        let (from, to) = match cells.split_once('-') {
            Some((from, to)) => (from.parse::<u32>().ok()? as f32, to.parse().ok()?),
            None => {
                let from: f32 = cells.parse().ok()?;
                (from, from as u32)
            }
        };
        let good = !name.is_empty() && from.is_finite() && from >= 0.0 && to as f32 >= from.floor();
        good.then(|| Clip {
            name: name.into(),
            from,
            to,
            every,
            once,
        })
    }
}

impl Clips {
    /// The animations in `list`, or which part of it can't be read.
    pub fn read(&self) -> Result<Vec<Clip>, String> {
        let words = self.list.split_whitespace();
        words
            .map(|w| {
                Clip::read(w).ok_or_else(|| {
                    format!("`{w}` in the `list` of `Clips` can't be read. Write a name with its cells, how many frames each shows, and `!` if it plays only once, as in `run=4-9/5` or `die=11-14/6!`. For a model, it is a name with its seconds, as in `attack=0.8!`.")
                })
            })
            .collect()
    }

    /// The part of the list for what plays now.
    fn playing(&self) -> Option<Clip> {
        let mut words = self.list.split_whitespace();
        let name = |w: &&str| w.split_once('=').is_some_and(|(n, _)| n == self.play);
        words.find(name).and_then(Clip::read)
    }

    /// What is wrong with it on a thing with a sheet of `cells`, or with a model if that is `None`.
    pub fn wrong(&self, cells: Option<u32>) -> Option<String> {
        let list = match self.read() {
            Ok(list) => list,
            Err(e) => return Some(e),
        };
        let cells = cells?;
        if let Some(c) = list.iter().find(|c| c.to >= cells || c.from.fract() != 0.0) {
            return Some(format!(
                "`{}` in the `list` of `Clips` goes to cell {}, and the `Image` has {cells}, counted from 0. Its `cols` and `rows` say how many.",
                c.name, c.to
            ));
        }
        self.unknown(&list)
    }

    fn unknown(&self, list: &[Clip]) -> Option<String> {
        let names = || list.iter().map(|c| c.name.as_str());
        (!self.play.is_empty() && !names().any(|n| n == self.play)).then(|| {
            format!(
                "`Clips` should play `{}`, and its `list` has {}.{}",
                self.play,
                match list {
                    [] => "nothing in it".to_string(),
                    _ => names().collect::<Vec<_>>().join(", "),
                },
                crate::scene::did_you_mean(&self.play, names())
            )
        })
    }
}

/// How many cells the picture of a thing has.
fn cells(world: &World, e: Entity) -> Option<u32> {
    let i = world.get::<Image>(e)?;
    Some(i.cols.max(1).saturating_mul(i.rows.max(1)))
}

/// The things whose [`Clips`] have a mistake that shows without playing.
pub fn check(world: &World) -> Result<(), String> {
    for (e, c) in world.query::<Clips>() {
        let sheet = cells(world, e);
        let drawn =
            sheet.is_some() || world.get::<Mesh>(e).is_some() || world.get::<Skeleton>(e).is_some();
        let alone = || Some("`Clips` needs an `Image` or a `Mesh` on the same thing.".to_string());
        if let Some(wrong) = c.wrong(sheet).or_else(|| alone().filter(|_| !drawn)) {
            let id = world
                .get::<crate::components::Name>(e)
                .map_or("", |n| n.0.as_str());
            return Err(format!("[{id}]: {wrong}"));
        }
    }
    Ok(())
}

/// Built-in system: plays every [`Clips`].
pub fn play(world: &mut World) {
    for e in world.entities_with::<Clips>() {
        let pace = crate::time::pace_of(world, e);
        let sheet = cells(world, e);
        let c = world.get::<Clips>(e).expect("listed");
        if c.play.is_empty() {
            continue;
        }
        let began = c.now != c.play;
        let tick = if began {
            0
        } else {
            c.tick.saturating_add(pace.ticks)
        };
        let found = c.playing();
        let once = found.as_ref().is_some_and(|l| l.once);
        let done;
        if sheet.is_some() {
            let Some(clip) = found else {
                let id = world.get::<crate::components::Name>(e);
                let id = id.map_or("a thing", |n| n.0.as_str());
                let why = c.wrong(sheet).unwrap_or_default();
                let why = format!("`{id}`: {why}");
                crate::rules::stop(world, why);
                return;
            };
            let count = clip.to - clip.from as u32 + 1;
            let step = tick / clip.every;
            done = once && step >= count;
            let step = if once {
                step.min(count - 1)
            } else {
                step % count
            };
            let cell = clip.from as u32 + step;
            if let Some(image) = world.get_mut::<Image>(e).filter(|i| i.cell != cell) {
                image.cell = cell;
            }
        } else if world.get::<Skeleton>(e).is_some() || world.get::<Mesh>(e).is_some() {
            let name = c.play.clone();
            let mut s = world.get::<Skeleton>(e).cloned().unwrap_or_default();
            if began {
                (s.clip, s.time, s.looping) = (name, 0.0, !once);
                world.insert(e, s.clone());
            }
            done = once && found.is_some_and(|l| s.time >= l.from);
        } else {
            continue;
        }
        let c = world.get_mut::<Clips>(e).expect("listed");
        if began {
            c.now = c.play.clone();
        }
        (c.tick, c.done) = (tick, done);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheet(play: &str) -> (World, Entity) {
        let mut w = World::new(0);
        let e = w.spawn();
        let list = "idle=0-3/10 run=4-6/2 jump=9 die=7-8/3!".to_string();
        w.insert(
            e,
            Image {
                cols: 5,
                rows: 2,
                ..Image::default()
            },
        );
        w.insert(
            e,
            Clips {
                list,
                play: play.into(),
                ..Clips::default()
            },
        );
        (w, e)
    }
    fn cells_of(w: &mut World, e: Entity, frames: usize) -> Vec<u32> {
        let one = |_| {
            play(w);
            w.get::<Image>(e).unwrap().cell
        };
        (0..frames).map(one).collect()
    }

    #[test]
    fn a_sheet_plays_its_clips_by_name() {
        let (mut w, e) = sheet("run");
        assert_eq!(cells_of(&mut w, e, 8), [4, 4, 5, 5, 6, 6, 4, 4]);
        w.get_mut::<Clips>(e).unwrap().play = "die".into();
        assert_eq!(cells_of(&mut w, e, 6), [7, 7, 7, 8, 8, 8]);
        assert!(!w.get::<Clips>(e).unwrap().done);
        assert_eq!(cells_of(&mut w, e, 2), [8, 8]);
        assert!(w.get::<Clips>(e).unwrap().done);
        // The same one again.
        w.get_mut::<Clips>(e).unwrap().now = String::new();
        assert_eq!(cells_of(&mut w, e, 4), [7, 7, 7, 8]);
        assert!(!w.get::<Clips>(e).unwrap().done);
        w.get_mut::<Clips>(e).unwrap().play = "jump".into();
        assert_eq!(cells_of(&mut w, e, 9), [9; 9]);
    }

    #[test]
    fn a_model_plays_its_clips_by_name() {
        let mut w = World::new(0);
        let e = w.spawn();
        let clips = Clips {
            list: "hit=0.1!".into(),
            play: "walk".into(),
            ..Clips::default()
        };
        w.insert(e, clips);
        assert!(
            check(&w)
                .unwrap_err()
                .contains("needs an `Image` or a `Mesh`")
        );
        w.insert(e, Skeleton::default());
        let step = |w: &mut World| {
            play(w);
            crate::space::skeletons(w);
            let s = w.get::<Skeleton>(e).unwrap();
            (s.clip.clone(), s.looping, (s.time * 60.0).round())
        };
        assert_eq!(step(&mut w), ("walk".into(), true, 1.0));
        assert_eq!(step(&mut w), ("walk".into(), true, 2.0));
        w.get_mut::<Clips>(e).unwrap().play = "hit".into();
        assert_eq!(step(&mut w), ("hit".into(), false, 1.0));
        let over = (0..9).find(|_| {
            step(&mut w);
            w.get::<Clips>(e).unwrap().done
        });
        assert_eq!(over, Some(5));
    }

    #[test]
    fn mistakes_say_what_is_there() {
        let (mut w, e) = sheet("runn");
        let says = |w: &World| check(w).unwrap_err();
        assert!(
            says(&w).contains(
                "play `runn`, and its `list` has idle, run, jump, die. Did you mean `run`?"
            ),
            "{}",
            says(&w)
        );
        play(&mut w);
        assert!(crate::rules::error(&w).unwrap().contains("play `runn`"));
        for (list, wrong) in [
            ("run=4-10", "goes to cell 10, and the `Image` has 10"),
            ("run", "`run` in the `list`"),
            ("run=6-4", "can't be read"),
            ("run=1-2/0", "can't be read"),
            ("run=-1", "can't be read"),
            ("run=nan", "can't be read"),
        ] {
            w.get_mut::<Clips>(e).unwrap().list = list.into();
            assert!(says(&w).contains(wrong), "{}", says(&w));
        }
    }
}
