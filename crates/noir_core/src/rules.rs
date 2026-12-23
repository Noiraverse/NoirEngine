//! A game's rules that were compiled into it.
//!
//! `noir export` turns a game's `main.na` into Rust and calls [`set`]
//! before the game starts. Its scene then plays by these rules, in the same
//! places of a frame where `noir run` runs the file itself.

use std::sync::OnceLock;

use crate::World;
use crate::scene::Registry;

/// What one part of a frame does. The error is a mistake in the rules, with
/// its file and line.
pub type Part = fn(&mut World) -> Result<(), String>;

/// Rules compiled into a game.
pub struct Compiled {
    /// Adds the components the rules declare.
    pub declare: fn(&mut Registry) -> Result<(), String>,
    /// Gets a world that was just loaded ready to play, so the first frame
    /// doesn't have to wait.
    pub open: Part,
    /// Runs in the first frame, after input and before anything moves.
    pub start: Part,
    /// Runs every frame, before motion and physics.
    pub tick: Part,
    /// Runs every frame, after physics.
    pub late: Part,
}

static RULES: OnceLock<Compiled> = OnceLock::new();

/// Makes every scene play by `rules`. Only the first call counts.
pub fn set(rules: Compiled) {
    let _ = RULES.set(rules);
}

/// The rules compiled into this game, if it has any.
pub fn compiled() -> Option<&'static Compiled> {
    RULES.get()
}

/// Adds the components that compiled rules declare, if there are any.
pub fn declare(registry: &mut Registry) -> Result<(), String> {
    compiled().map_or(Ok(()), |r| (r.declare)(registry))
}

/// Gets a world that was just loaded ready to play by compiled rules, if there
/// are any.
pub fn open(world: &mut World) -> Result<(), String> {
    compiled().map_or(Ok(()), |r| (r.open)(world))
}

/// The mistake that stopped a world's compiled rules.
struct Stopped(String);

/// Says to end the game at the first mistake, for a run that nobody watches.
struct QuitOnError;

/// The mistake that stopped the rules, if one did.
pub fn error(world: &World) -> Option<&str> {
    world.resource::<Stopped>().map(|s| s.0.as_str())
}

/// Ends the game at the first mistake instead of showing it.
pub fn quit_on_error(world: &mut World) {
    world.insert_resource(QuitOnError);
}

/// Stops the game with a message on the screen, as a mistake in its rules does.
pub fn stop(world: &mut World, message: String) {
    world.insert_resource(Stopped(message));
    if world.resource::<QuitOnError>().is_some() {
        world.insert_resource(crate::input::Quit);
    }
}

/// Forgets what [`stop`] said, for rules that were just fixed.
pub fn go_on(world: &mut World) {
    world.remove_resource::<Stopped>();
}

fn run(world: &mut World, part: Part) {
    if error(world).is_some() {
        return;
    }
    if let Err(e) = part(world) {
        stop(world, e);
    }
}

/// System: the rules' `start`, in the first frame only.
pub fn start(world: &mut World) {
    if world.frame() == 0
        && let Some(r) = compiled()
    {
        run(world, r.start);
    }
}

/// System: the rules' `tick`.
pub fn tick(world: &mut World) {
    if let Some(r) = compiled() {
        run(world, r.tick);
    }
}

/// System: the rules' `late`.
pub fn late(world: &mut World) {
    if let Some(r) = compiled() {
        run(world, r.late);
    }
}
