//! Recordings written by hand with `click` and `wait` lines. Playing the game once turns them into inputs with a frame each,
//! so that everything after this sees a plain replay.

use std::path::Path;

use noir_core::World;
use noir_core::replay::{Replay, Step};
use noir_core::ui;
use noir_physics::saved::Store;

use crate::{game, goals::Goal};

/// Why a script can't go on, with the exit code: 2 for a mistake in it and 1 when the game didn't do what it says.
#[derive(Debug)]
pub struct Failed(pub u8, pub String);

impl From<String> for Failed {
    fn from(why: String) -> Failed {
        Failed(2, why)
    }
}

/// Gives each step of `rec` its frame. Frames after a `wait` count from the moment when it was over.
pub fn settle(rec: &mut Replay, scene: Option<&Path>) -> Result<(), Failed> {
    if rec.steps.is_empty() {
        return Ok(());
    }
    let scene = scene
        .ok_or_else(|| "`click` and `wait` need a game: name it with `--scene`.".to_string())?;
    let (content, mut world) = game::read_scene(scene, rec.seed)?;
    world.insert_resource(Store::read(rec.saved.iter().map(String::as_str))?);
    noir_rules::quit_on_error(&mut world);
    let registry = game::registry_of(&world);
    let schedule = content.schedule();
    let steps = std::mem::take(&mut rec.steps);
    let waits = |s: &Step| matches!(s, Step::Wait(_));

    // Mistakes come before the game plays.
    for step in &steps {
        match step {
            Step::Input(_, a) if !content.accepts(a) => {
                return Err(format!("The game has no action `{a}`.").into());
            }
            Step::Wait(goal) => goal_of(goal)?
                .check_names(&registry)
                .map_err(|e| named(&e, goal))?,
            _ => {}
        }
    }

    let mut from = 0;
    for part in steps.split_inclusive(waits) {
        let mut acts: Vec<(u64, String)> = Vec::new();
        for step in part {
            match step {
                Step::Input(f, a) => acts.push((from + f, a.clone())),
                Step::Click(f, id) => acts.push((from + f, format!("{}{id}", ui::CLICK))),
                Step::Wait(_) => {}
            }
        }
        acts.sort_by_key(|(f, _)| *f);
        let frame = |world: &mut World, actions: Vec<String>| {
            world.set_actions(actions);
            schedule.run_frame(world);
            world.set_actions(Vec::new());
            match noir_rules::error(world) {
                Some(e) => Err(Failed(1, e.to_string())),
                None => Ok::<_, Failed>(()),
            }
        };
        let mut next = 0;
        while let Some((at, action)) = acts.get(next).cloned() {
            if at >= rec.frames {
                let after = if from > 0 {
                    format!(", {} after the `wait`", at - from)
                } else {
                    String::new()
                };
                return Err(format!(
                    "`{action}` is on frame {at}{after}, but `frames {}` ends the game before that. Raise it.",
                    rec.frames
                ).into());
            }
            while world.frame() < at {
                frame(&mut world, Vec::new())?;
            }
            let mut now = Vec::new();
            while let Some((_, a)) = acts.get(next).filter(|(f, _)| *f == at) {
                if let Some(id) = a.strip_prefix(ui::CLICK) {
                    ui::button_named(&world, id)
                        .map_err(|e| Failed(1, format!("`click {id}` on frame {at}: {e}")))?;
                }
                now.push(a.clone());
                next += 1;
            }
            frame(&mut world, now)?;
        }
        rec.inputs.append(&mut acts);
        if let Some(Step::Wait(text)) = part.last() {
            let goal = goal_of(text)?;
            while let Err(why) = goal.reached(&world, &registry) {
                if world.frame() >= rec.frames {
                    let why = named(&why, text).replace("wasn't reached", "never ended");
                    let why = format!("{why} The game had {} frames for it.", rec.frames);
                    return Err(Failed(1, why));
                }
                frame(&mut world, Vec::new())?;
            }
            from = world.frame();
        }
    }
    Ok(())
}

fn goal_of(text: &str) -> Result<Goal, String> {
    Goal::parse(text).map_err(|e| named(&e, text))
}

/// A wait is written like a goal, but it isn't one.
fn named(message: &str, text: &str) -> String {
    message.replacen(&format!("The goal `{text}`"), &format!("`wait {text}`"), 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Plays a script to its end in a game with a timer and a menu.
    fn play(name: &str, lines: &str) -> Result<Vec<(u64, String)>, (u8, String)> {
        let dir = std::env::temp_dir().join(format!("noir-script-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let scene = "noir-scene 1\nbind jump W\n[door]\nTimer seconds=0.5\n[score]\nText text=0\nCounter\n\
             [open]\nPosition x=50 y=50\nButton text=OPEN off=true\n[other]\nPosition x=50 y=80\nButton hidden=true\n";
        let rules = "on tick\n  if door.done\n    open.off = false\n  if open.pressed\n    add(score, 1)\n  \
             if pressed(\"jump\")\n    add(score, 10)\n";
        std::fs::write(dir.join("main.scene"), scene).unwrap();
        std::fs::write(dir.join("main.na"), rules).unwrap();
        let text = format!("noir-replay 1\nseed 0\nframes 100\n{lines}\n");
        let mut rec = Replay::parse(&text).unwrap();
        let done = settle(&mut rec, Some(&dir)).map_err(|e| (e.0, e.1));
        std::fs::remove_dir_all(dir).unwrap();
        done.map(|()| rec.inputs)
    }

    #[test]
    fn frames_after_a_wait_count_from_then() {
        let inputs = play(
            "frames",
            "input 9 jump\ninput 3 jump\nwait score.value == 20\nwait open.off == false\nclick 0 open\ninput 5 jump\nwait score.value == 31\ninput 1 jump",
        );
        let mut inputs = inputs.unwrap();
        let opened = inputs[2].0;
        assert!((29..=32).contains(&opened), "half a second: {opened}");
        for (f, _) in &mut inputs[2..] {
            *f -= opened;
        }
        let want = [
            (3, "jump"),
            (9, "jump"),
            (0, "click:open"),
            (5, "jump"),
            (7, "jump"),
        ];
        assert_eq!(inputs, want.map(|(f, a)| (f, a.to_string())));
    }

    #[test]
    fn mistakes_say_what_to_do() {
        for (lines, code, says) in [
            (
                "wait score.value == 5",
                1,
                "`wait score.value == 5` never ended: it is `0`. The game had 100 frames for it.",
            ),
            (
                "wait score.valeu == 5",
                2,
                "`wait score.valeu == 5`: no component has a field `valeu`.",
            ),
            (
                "wait score.value = 5",
                2,
                "`wait score.value = 5` needs `==` to compare",
            ),
            (
                "click 3 open",
                1,
                "`click open` on frame 3: the button `open` is turned off.",
            ),
            (
                "click 3 other",
                1,
                "`click other` on frame 3: the button `other` is hidden.",
            ),
            (
                "click 3 score",
                1,
                "`click score` on frame 3: `score` has no `Button`.",
            ),
            (
                "click 3 exit",
                1,
                "`click exit` on frame 3: there is no `exit`.",
            ),
            (
                "wait open.off\ninput 3 fly",
                2,
                "The game has no action `fly`.",
            ),
            (
                "wait open.off == false\ninput 90 jump",
                2,
                "90 after the `wait`, but `frames 100` ends the game before that.",
            ),
        ] {
            let (is, why) = play("mistakes", lines).unwrap_err();
            assert!(why.contains(says), "{lines}: {why}");
            assert_eq!(is, code, "{lines}");
        }
    }
}
