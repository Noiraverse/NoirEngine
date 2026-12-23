//! Runs a game's rules, written in Noira, on NoirEngine's world.
//!
//! A game folder with a [`FILE`] next to its scene plays by it. The world
//! holds all of the game's state, components the file declares included, so
//! drawing, physics, saves and replays work as they do for a Rust game.
//!
//! 1. [`declare`] adds the file's own components to the registry.
//! 2. The scene loads with that registry.
//! 3. [`install`] checks the rules against the loaded scene.
//! 4. The schedule runs [`start`], [`tick`] and [`late`].

// A browser can't run a compiler, so it only plays rules that are built in.
#[cfg(not(target_arch = "wasm32"))]
mod compiler;
#[cfg(not(target_arch = "wasm32"))]
mod download;
mod library;
#[cfg(not(target_arch = "wasm32"))]
mod live;
#[cfg(not(target_arch = "wasm32"))]
mod module;
mod packed;
#[cfg(not(target_arch = "wasm32"))]
mod reload;
#[cfg(not(target_arch = "wasm32"))]
mod source;
mod system;
#[cfg(not(target_arch = "wasm32"))]
mod tool;

use std::path::{Path, PathBuf};
#[cfg(not(target_arch = "wasm32"))]
use std::sync::atomic::{AtomicBool, Ordering};

use noir_core::World;
use noir_core::scene::Registry;

#[cfg(not(target_arch = "wasm32"))]
pub use download::same_noira;
#[cfg(not(target_arch = "wasm32"))]
pub use live::*;
pub use packed::{FILES, PACKED, pack_files, play_packed, unpack_files};
#[cfg(not(target_arch = "wasm32"))]
pub use source::Source;

/// The name a game's rules usually have, next to its `main.scene`.
pub const FILE: &str = "main.na";

/// When a part of the rules runs.
#[derive(Clone, Copy)]
enum Event {
    Start,
    Tick,
    Late,
}

/// The names they can have. The first one there is what the game plays by.
pub fn names() -> impl Iterator<Item = String> {
    ["na", "noi", "noira"]
        .map(|e| format!("main.{e}"))
        .into_iter()
}

/// The files with rules in the game folder `dir`. The game plays by the
/// first, and passes over any others.
pub fn find(dir: &Path) -> Vec<PathBuf> {
    names()
        .map(|f| dir.join(f))
        .filter(|f| f.is_file())
        .collect()
}

/// Noira's own compiler, which is downloaded if it isn't there yet.
#[cfg(not(target_arch = "wasm32"))]
pub fn noira() -> Result<PathBuf, String> {
    compiler::path()
}

/// Makes sure that `path` is the file with this SHA-256, and downloads it from
/// `url` if not.
#[cfg(not(target_arch = "wasm32"))]
pub fn download(path: &Path, sha: &str, url: &str) -> Result<(), String> {
    download::file(path, sha, url)
}

/// What to tell someone who plays or exports `path`, a game folder or a file
/// in one, if its Noira file is a program that runs once and not a game.
pub fn not_a_game(path: &Path) -> Option<String> {
    let dir = match path.is_dir() {
        true => path,
        false => path.parent()?,
    };
    let rules = find(dir).into_iter().next();
    let file = [Some(path.to_path_buf()), rules]
        .into_iter()
        .flatten()
        .find(|f| std::fs::read_to_string(f).is_ok_and(|text| is_program(&text)))?;
    Some(format!(
        "`{0}` is a program and not a game, because it has `fn main()`. Build it with `noira build {0}`.",
        file.display()
    ))
}

fn is_program(source: &str) -> bool {
    source.lines().any(|line| line.starts_with("fn main("))
}

/// Rules that `noir export` built into a game as a library.
pub struct Built {
    /// The file they're from, for its mistakes.
    pub file: &'static str,
    /// The texts in them.
    pub texts: &'static [&'static str],
    /// The library itself.
    pub library: BuiltIn,
}

/// Where a game has the library with its rules.
pub enum BuiltIn {
    /// In the game itself, all of its bytes.
    Inside(&'static [u8]),
    /// In a file that the system finds by this name. Android installs it with
    /// the game, where no app can change it.
    #[cfg(not(target_arch = "wasm32"))]
    Installed(&'static str),
}

/// The library of a world in an exported game.
struct Opened {
    library: library::Library,
    /// Given back after the library has closed.
    #[cfg(not(target_arch = "wasm32"))]
    _turn: Option<Turn>,
}

/// The right to open the installed library. The system opens a file only
/// once, so a second world would play with the memory of the first.
#[cfg(not(target_arch = "wasm32"))]
struct Turn;
#[cfg(not(target_arch = "wasm32"))]
static TAKEN: AtomicBool = AtomicBool::new(false);
#[cfg(not(target_arch = "wasm32"))]
impl Turn {
    fn take() -> Result<Turn, String> {
        match TAKEN.swap(true, Ordering::AcqRel) {
            false => Ok(Turn),
            true => {
                Err("another world of this game still plays by its rules, and only one can.".into())
            }
        }
    }
}
#[cfg(not(target_arch = "wasm32"))]
impl Drop for Turn {
    fn drop(&mut self) {
        TAKEN.store(false, Ordering::Release);
    }
}

/// Runs event 0, 1 or 2 of an exported game: start, tick or late. Another
/// number only opens the library, which each world does once. `registry` has
/// everything the game's scenes use.
pub fn play_built(
    built: &Built,
    registry: impl FnOnce() -> Result<Registry, String>,
    world: &mut World,
    event: usize,
) -> Result<(), String> {
    let mut opened = match world.remove_resource::<Opened>() {
        Some(opened) => opened,
        None => {
            #[cfg(not(target_arch = "wasm32"))]
            let (place, turn) = &mut match built.library {
                BuiltIn::Inside(bytes) => (compiler::unpack(bytes)?, None),
                BuiltIn::Installed(name) => (PathBuf::from(name), Some(Turn::take()?)),
            };
            #[cfg(target_arch = "wasm32")]
            let BuiltIn::Inside(place) = built.library;
            let texts: Vec<_> = built.texts.iter().map(|t| t.to_string()).collect();
            let registry = registry()?;
            let library =
                library::Library::open(place, built.file, &texts, &registry, world, true)?;
            Opened {
                library,
                #[cfg(not(target_arch = "wasm32"))]
                _turn: turn.take(),
            }
        }
    };
    let done = match [Event::Start, Event::Tick, Event::Late].get(event) {
        Some(event) => opened.library.run(world, *event),
        None => Ok(()),
    };
    world.insert_resource(opened);
    done
}
