//! Replays: input as data, plus state-hash checkpoints.
//!
//! A replay file is plain text that people and agents can write by hand:
//!
//! ```text
//! noir-replay 1
//! seed 42
//! frames 600
//! checkpoint_every 60
//! input 100 reverse
//! checkpoint 60 1f2e3d4c5b6a7980
//! ```
//!
//! - `input F ACTION` applies `ACTION` while frame `F` runs (the first frame is 0).
//!   Several inputs on one frame apply in file order.
//! - `click F ID` presses the menu button with that id in frame `F`.
//! - `wait CONDITION` waits until something is true, written like a goal. The
//!   frames of the lines after it count from that moment. A script with
//!   `click` or `wait` lines comes as [`Replay::steps`], because only playing
//!   the game tells which frames they are on.
//! - `checkpoint F HASH` is the state hash after `F` frames have run.
//!   Checkpoints are optional; a hand-written input script usually has none.
//! - `goal plate.finished` is something that has to be true at the end.
//! - `saved ID COMPONENT field=value` is something the game had kept from the run before.
//! - Blank lines and lines starting with `#` are ignored.

use crate::{Schedule, World};

/// First line of every replay file.
pub const HEADER: &str = "noir-replay 1";

/// Checkpoint spacing used when a file or caller gives none.
pub const DEFAULT_CHECKPOINT_EVERY: u64 = 60;

/// The longest run a replay may ask for, so a bad file can't keep a run going for years (SEC-5).
pub const MAX_FRAMES: u64 = 10_000_000;

/// One line of a script that has `click` or `wait` lines.
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    /// An action, and the frame since the last wait.
    Input(u64, String),
    /// The id of a button to press, and the frame since the last wait.
    Click(u64, String),
    /// What has to be true before the next lines count.
    Wait(String),
}

/// A parsed replay file.
#[derive(Debug, Clone, PartialEq)]
pub struct Replay {
    /// Seed the world was made with.
    pub seed: u64,
    /// Frames the replay covers.
    pub frames: u64,
    /// Frames between state-hash checkpoints.
    pub checkpoint_every: u64,
    /// `(frame, action)`, sorted by frame; same-frame inputs keep file order.
    pub inputs: Vec<(u64, String)>,
    /// All inputs in file order when some are `click` or `wait` lines, and then `inputs` is empty.
    pub steps: Vec<Step>,
    /// `(frame, state hash)`, sorted by frame.
    pub checkpoints: Vec<(u64, u64)>,
    /// What the game had kept from earlier runs, a line for each component.
    pub saved: Vec<String>,
    /// What has to be true at the end, each as rules in Noira would ask.
    pub goals: Vec<String>,
}

impl Replay {
    /// Parses replay text. Errors name the line and say how to fix it.
    pub fn parse(text: &str) -> Result<Replay, String> {
        let mut lines = text
            .lines()
            .enumerate()
            .map(|(i, l)| (i + 1, l.trim()))
            .filter(|(_, l)| !l.is_empty() && !l.starts_with('#'));
        match lines.next() {
            Some((_, HEADER)) => {}
            Some((n, other)) => {
                return Err(format!(
                    "line {n}: expected `{HEADER}` as the first line, found `{other}`."
                ));
            }
            None => return Err(format!("the file is empty. Start it with `{HEADER}`.")),
        }

        let (mut seed, mut frames, mut every) = (None, None, None);
        let mut steps = Vec::new();
        let mut checkpoints = Vec::new();
        let mut saved = Vec::new();
        let mut goals = Vec::new();
        for (n, line) in lines {
            let words: Vec<&str> = line.split_whitespace().collect();
            let num = |i: usize, what: &str| -> Result<u64, String> {
                let w = words
                    .get(i)
                    .ok_or_else(|| format!("line {n}: `{}` needs {what}.", words[0]))?;
                w.parse().map_err(|_| {
                    format!("line {n}: {what} must be a non-negative integer, got `{w}`.")
                })
            };
            let expect_len = |len: usize, usage: &str| -> Result<(), String> {
                if words.len() == len {
                    Ok(())
                } else {
                    Err(format!("line {n}: expected `{usage}`, found `{line}`."))
                }
            };
            match words[0] {
                "seed" => {
                    expect_len(2, "seed N")?;
                    seed = Some(num(1, "a seed")?);
                }
                "frames" => {
                    expect_len(2, "frames N")?;
                    let n_frames = num(1, "a frame count")?;
                    if n_frames > MAX_FRAMES {
                        return Err(format!(
                            "line {n}: frames {n_frames} is too long; a replay has at most {MAX_FRAMES} frames (about 46 hours at 60 fps)."
                        ));
                    }
                    frames = Some(n_frames);
                }
                "checkpoint_every" => {
                    expect_len(2, "checkpoint_every N")?;
                    let n_every = num(1, "a frame count")?;
                    if n_every == 0 {
                        return Err(format!("line {n}: checkpoint_every must be at least 1."));
                    }
                    every = Some(n_every);
                }
                "input" => {
                    expect_len(3, "input FRAME ACTION")?;
                    steps.push(Step::Input(num(1, "a frame number")?, words[2].to_string()));
                }
                "click" => {
                    expect_len(3, "click FRAME BUTTON")?;
                    steps.push(Step::Click(num(1, "a frame number")?, words[2].to_string()));
                }
                "wait" => {
                    let what = line["wait".len()..].trim();
                    if what.is_empty() {
                        return Err(format!(
                            "line {n}: `wait` needs something to wait for, such as `wait count(all Enemy) == 0`."
                        ));
                    }
                    steps.push(Step::Wait(what.to_string()));
                }
                "checkpoint" => {
                    expect_len(3, "checkpoint FRAME HASH")?;
                    let hash = u64::from_str_radix(words[2], 16).map_err(|_| {
                        format!(
                            "line {n}: the hash must be hexadecimal, got `{}`.",
                            words[2]
                        )
                    })?;
                    checkpoints.push((num(1, "a frame number")?, hash));
                }
                "saved" => saved.push(line["saved".len()..].trim().to_string()),
                "goal" => goals.push(line["goal".len()..].trim().to_string()),
                other => {
                    return Err(format!(
                        "line {n}: unknown key `{other}`. Use seed, frames, checkpoint_every, saved, goal, input, click, wait or checkpoint."
                    ));
                }
            }
        }

        let seed = seed.ok_or("missing `seed N` line.")?;
        let frames = frames.ok_or("missing `frames N` line.")?;
        let mut inputs = Vec::new();
        if steps.iter().all(|s| matches!(s, Step::Input(..))) {
            for step in steps.drain(..) {
                if let Step::Input(f, a) = step {
                    inputs.push((f, a));
                }
            }
        }
        if let Some((f, a)) = inputs.iter().find(|(f, _)| *f >= frames) {
            return Err(format!(
                "input `{a}` is on frame {f}, but the run has only {frames} frames (0 to {}).",
                frames.saturating_sub(1)
            ));
        }
        if let Some((f, _)) = checkpoints.iter().find(|(f, _)| *f > frames) {
            return Err(format!(
                "checkpoint at frame {f} is past the end of the run ({frames} frames)."
            ));
        }
        // Only grid frames are hashed, so any other checkpoint would never be checked (CODE-5).
        let every = every.unwrap_or(DEFAULT_CHECKPOINT_EVERY);
        if let Some((f, _)) = checkpoints
            .iter()
            .find(|(f, _)| *f == 0 || !f.is_multiple_of(every))
        {
            return Err(format!(
                "checkpoint at frame {f} is not on the checkpoint grid; with checkpoint_every {every} they go on frames {every}, {}, {} and so on.",
                2 * every,
                3 * every
            ));
        }
        inputs.sort_by_key(|(f, _)| *f); // stable: same-frame inputs keep file order
        checkpoints.sort_by_key(|(f, _)| *f);
        Ok(Replay {
            seed,
            frames,
            checkpoint_every: every,
            inputs,
            steps,
            checkpoints,
            saved,
            goals,
        })
    }

    /// Writes the replay in the text format [`Replay::parse`] reads.
    pub fn to_text(&self) -> String {
        let mut out = format!(
            "{HEADER}\nseed {}\nframes {}\ncheckpoint_every {}\n",
            self.seed, self.frames, self.checkpoint_every
        );
        for line in &self.saved {
            out += &format!("saved {line}\n");
        }
        for line in &self.goals {
            out += &format!("goal {line}\n");
        }
        for (f, a) in &self.inputs {
            out += &format!("input {f} {a}\n");
        }
        for (f, h) in &self.checkpoints {
            out += &format!("checkpoint {f} {h:016x}\n");
        }
        out
    }
}

/// A replay stopped matching its recorded checkpoints.
#[derive(Debug, Clone, PartialEq)]
pub struct Divergence {
    /// First checkpoint frame whose hash differs.
    pub frame: u64,
    /// The hash the replay recorded.
    pub expected: u64,
    /// The hash this run produced.
    pub actual: u64,
    /// Last checkpoint frame that still matched (0 if none).
    pub last_good_frame: u64,
    /// Checkpoints computed before the divergence, including the bad one.
    pub checkpoints: Vec<(u64, u64)>,
}

/// Steps a world one frame at a time, feeding recorded inputs and taking a
/// state hash every `checkpoint_every` frames.
///
/// Headless runs drive it through [`run`]; the windowed player calls
/// [`Runner::step`] once per fixed tick, so both share one code path.
pub struct Runner<'a> {
    inputs: &'a [(u64, String)],
    next_input: usize,
    checkpoint_every: u64,
    expected: &'a [(u64, u64)],
    last_good_frame: u64,
    /// Checkpoints taken so far, as `(frame, hash)`.
    pub taken: Vec<(u64, u64)>,
}

impl<'a> Runner<'a> {
    /// With a `checkpoint_every` of 0 it takes no checkpoints.
    pub fn new(
        inputs: &'a [(u64, String)],
        checkpoint_every: u64,
        expected: &'a [(u64, u64)],
    ) -> Self {
        Runner {
            inputs,
            next_input: 0,
            checkpoint_every,
            expected,
            last_good_frame: 0,
            taken: Vec::new(),
        }
    }

    /// Starts again from frame 0 with no recorded inputs, expected hashes or
    /// checkpoints, for a world that was replaced mid-run, as a reload does.
    pub fn restart(&mut self) {
        self.inputs = &[];
        self.expected = &[];
        self.next_input = 0;
        self.last_good_frame = 0;
        self.taken.clear();
    }

    /// Runs one frame. Recorded inputs for this frame apply first, then
    /// `live` actions (such as key presses) in order.
    ///
    /// Fails at the first checkpoint whose hash differs from `expected`.
    pub fn step(
        &mut self,
        world: &mut World,
        schedule: &Schedule,
        live: Vec<String>,
    ) -> Result<(), Divergence> {
        let frame = world.frame();
        let mut actions = Vec::new();
        while let Some((f, a)) = self
            .inputs
            .get(self.next_input)
            .filter(|(f, _)| *f <= frame)
        {
            if *f == frame {
                actions.push(a.clone());
            }
            self.next_input += 1;
        }
        actions.extend(live);
        world.set_actions(actions);
        schedule.run_frame(world);
        world.set_actions(Vec::new());

        let done = world.frame();
        if self.checkpoint_every == 0 || !done.is_multiple_of(self.checkpoint_every) {
            return Ok(());
        }
        let hash = world.state_hash();
        self.taken.push((done, hash));
        if let Some(&(_, want)) = self.expected.iter().find(|(f, _)| *f == done) {
            if want != hash {
                return Err(Divergence {
                    frame: done,
                    expected: want,
                    actual: hash,
                    last_good_frame: self.last_good_frame,
                    checkpoints: self.taken.clone(),
                });
            }
            self.last_good_frame = done;
        }
        Ok(())
    }
}

/// Runs `frames` fixed steps, feeding `inputs` (sorted by frame) and taking a
/// state hash every `checkpoint_every` frames.
///
/// If `expected` has a checkpoint for a frame, the run stops at the first
/// mismatch. It also stops when the game inserts [`Quit`](crate::input::Quit).
/// Returns the checkpoints taken.
///
pub fn run(
    world: &mut World,
    schedule: &Schedule,
    frames: u64,
    inputs: &[(u64, String)],
    checkpoint_every: u64,
    expected: &[(u64, u64)],
) -> Result<Vec<(u64, u64)>, Divergence> {
    run_observed(
        world,
        schedule,
        frames,
        inputs,
        checkpoint_every,
        expected,
        |_| {},
    )
}

/// Like [`run`], but calls `observe` with the world after every frame, for
/// read-only work such as screenshots. `observe` cannot change the world.
pub fn run_observed(
    world: &mut World,
    schedule: &Schedule,
    frames: u64,
    inputs: &[(u64, String)],
    checkpoint_every: u64,
    expected: &[(u64, u64)],
    mut observe: impl FnMut(&World),
) -> Result<Vec<(u64, u64)>, Divergence> {
    let mut runner = Runner::new(inputs, checkpoint_every, expected);
    for _ in 0..frames {
        // A game that quits is over, as it is in a window (TOOLS-6).
        if world.resource::<crate::input::Quit>().is_some() {
            break;
        }
        runner.step(world, schedule, Vec::new())?;
        observe(world);
    }
    Ok(runner.taken)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_stops_when_the_game_quits() {
        // TOOLS-6: a headless run went on to its last frame after `Quit`.
        fn quit_at_100(world: &mut World) {
            if world.frame() == 100 {
                world.insert_resource(crate::input::Quit);
            }
        }
        let mut schedule = Schedule::new();
        schedule.add_system("quit", quit_at_100);
        let mut world = World::new(1);
        let taken = run(&mut world, &schedule, 300, &[], 60, &[]).unwrap();
        assert_eq!(world.frame(), 101);
        assert_eq!(taken.len(), 1);
    }

    #[test]
    fn a_window_plays_without_checkpoints() {
        let mut runner = Runner::new(&[], 0, &[]);
        let mut world = World::new(1);
        for _ in 0..130 {
            runner
                .step(&mut world, &Schedule::new(), Vec::new())
                .unwrap();
        }
        assert_eq!((world.frame(), runner.taken.len()), (130, 0));
    }
}
