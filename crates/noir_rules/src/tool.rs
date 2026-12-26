//! `noirengine`, the framework for games, which is written in Noira.
//!
//! It checks a game's rules and turns them into the text of a Noira program,
//! and Noira's compiler builds that. Its files are in `rules/`, and `noir`
//! carries them. The first time it needs them, it has the compiler build a
//! program of them, which it keeps next to the compiler.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

use sha2::{Digest, Sha256};

macro_rules! files {
    ($($name:literal),+ $(,)?) => {
        [$(($name, include_bytes!(concat!("../rules/", $name)) as &[u8])),+]
    };
}

/// Its own files. Those it shares with the compiler come from the compiler.
const FILES: [(&str, &[u8]); 58] = files![
    "game_alone.na",
    "game_attach.na",
    "game_check.na",
    "game_commands.na",
    "game_components.na",
    "game_engine.na",
    "game_figures.na",
    "game_files.na",
    "game_fix.na",
    "game_ground.na",
    "game_joints.na",
    "game_letters.na",
    "game_levels.na",
    "game_lex.na",
    "game_library.na",
    "game_lights.na",
    "game_live.na",
    "game_parse.na",
    "game_physics.na",
    "game_plan.na",
    "game_rows.na",
    "game_runtime.na",
    "game_scene.na",
    "game_slots.na",
    "game_solids.na",
    "game_space.na",
    "game_sparks.na",
    "game_speed.na",
    "game_tiled.na",
    "game_touch.na",
    "game_tree.na",
    "game_types.na",
    "game_ui.na",
    "game_values.na",
    "game_walker.na",
    "game_whole.na",
    "game_wide.na",
    "game_window.na",
    "game_write.na",
    "lights-ps.spv",
    "lights-vs.spv",
    "lights.hlsl",
    "main.na",
    "space-blur_x.spv",
    "space-blur_y.spv",
    "space-bright.spv",
    "space-cut.spv",
    "space-far.spv",
    "space-far_cut.spv",
    "space-far_figure.spv",
    "space-figure.spv",
    "space-figure_lit.spv",
    "space-lit.spv",
    "space-shape.spv",
    "space-shown.spv",
    "space-sky.spv",
    "space-whole.spv",
    "space.hlsl",
];

/// A program for `compiler` that reads games. It is built if it isn't there
/// yet, or was built from other files or with another compiler.
pub(crate) fn reader(compiler: &Path) -> Result<PathBuf, String> {
    // Two threads would build the same one.
    static LAST: Mutex<Option<(PathBuf, PathBuf)>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((by, reader)) = last.as_ref()
        && by == compiler
        && reader.is_file()
    {
        return Ok(reader.clone());
    }
    let mut hash = Sha256::new();
    let bytes = std::fs::read(compiler).map_err(|e| {
        format!(
            "cannot read Noira's compiler `{}`: {e}.",
            compiler.display()
        )
    })?;
    hash.update(Sha256::digest(bytes));
    for (name, text) in FILES {
        hash.update(name);
        hash.update(Sha256::digest(text));
    }
    let hash: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    let folder =
        crate::download::kept().ok_or("cannot find your own folder to keep a program in.")?;
    let path = folder.join(format!("noir-rules-{hash}{}", std::env::consts::EXE_SUFFIX));
    if !path.is_file() {
        build(compiler, &folder, &path)?;
    }
    *last = Some((compiler.into(), path.clone()));
    Ok(path)
}

/// Another `noir` can do the same at the same time, so it only gets its name
/// once it is whole.
fn build(compiler: &Path, folder: &Path, path: &Path) -> Result<(), String> {
    let place = folder.join(format!("part-rules-{}", std::process::id()));
    let made =
        build_in(compiler, &place).and_then(|program| match std::fs::rename(program, path) {
            Err(_) if path.is_file() => Ok(()),
            done => done.map_err(|e| format!("cannot write `{}`: {e}.", path.display())),
        });
    let _ = std::fs::remove_dir_all(&place);
    made
}

/// Puts its own files and the compiler's into a new folder in `place`.
fn write_files(compiler: &Path, place: &Path) -> Result<PathBuf, String> {
    let wrong = |e: std::io::Error| format!("cannot write `{}`: {e}.", place.display());
    std::fs::create_dir_all(place).map_err(wrong)?;
    run(compiler, place, &["shared", "files"])?;
    let files = place.join("files");
    for (name, text) in FILES {
        std::fs::write(files.join(name), text).map_err(wrong)?;
    }
    Ok(files)
}

fn build_in(compiler: &Path, place: &Path) -> Result<PathBuf, String> {
    // One that was left behind would be in the way.
    let _ = std::fs::remove_dir_all(place);
    let files = write_files(compiler, place)?;
    let name = format!("reader{}", std::env::consts::EXE_SUFFIX);
    run(compiler, &files, &["build", "main.na", "--out", &name])?;
    Ok(files.join(name))
}

fn run(compiler: &Path, place: &Path, words: &[&str]) -> Result<(), String> {
    let done = Command::new(compiler)
        .current_dir(place)
        .args(words)
        .output()
        .map_err(|e| crate::compiler::cannot_run(compiler, &e))?;
    match done.status.success() {
        true => Ok(()),
        // It shows how to use it, because it doesn't know the word.
        false if done.status.code() == Some(2) && words[0] == "shared" => Err(format!(
            "Noira's compiler `{}` is too old for this NoirEngine.",
            compiler.display()
        )),
        false => Err(format!(
            "cannot build the part of NoirEngine that reads games: {}",
            String::from_utf8_lossy(&done.stderr).trim()
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_file_in_rules_is_carried() {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/rules");
        let files = std::fs::read_dir(folder).unwrap();
        let mut there: Vec<_> = files
            .map(|f| f.unwrap().file_name().into_string().unwrap())
            .collect();
        there.sort();
        assert_eq!(there, FILES.map(|(name, _)| name));
    }

    #[test]
    fn the_docs_name_every_function() {
        let docs = include_str!("../../../docs/noira.md");
        let (_, check) = FILES.iter().find(|f| f.0 == "game_check.na").unwrap();
        let check = std::str::from_utf8(check).unwrap();
        let list = check.split("fn game_builtins()").nth(1).unwrap();
        let list = list.split("return out").next().unwrap();
        let names: Vec<_> = list
            .split('"')
            .skip(1)
            .step_by(2)
            .map(|f| f.split(':').next().unwrap())
            .collect();
        assert!(names.len() > 30, "{names:?}");
        for name in names {
            assert!(docs.contains(&format!("`{name}(")), "`{name}` is missing");
        }
    }

    /// The tests in `tests/noirengine`, and random games. A new Noira has to
    /// pass them, because people's recordings depend on what games do.
    ///
    /// With `NOIRA_SOURCE`, the folder of Noira's repository in the version
    /// that is used, it also plays the random games with a Noira that has no
    /// fast loops. `NOIR_RANDOM_GAMES` is how many each of the four seeds gets.
    #[test]
    fn games_do_the_same_as_before() {
        // Each seed's last line with 25 games. Noira 0.2.5, 0.2.22, 0.3.0 and 0.3.8 gave the same with and without their fast loops.
        const KNOWN: [&str; 4] = [
            "seed 1, 25 games, 8 stopped, 63 refused, -1608801943031796957",
            "seed 2, 25 games, 9 stopped, 60 refused, -6594150433262247737",
            "seed 3, 25 games, 4 stopped, 66 refused, -8762026652787926447",
            "seed 4, 25 games, 4 stopped, 73 refused, -3647675911548999064",
        ];
        let tests = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/noirengine"));
        let place = std::env::temp_dir().join(format!("noirengine-tests-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&place);
        let compiler = crate::compiler::path().unwrap();
        let reader = reader(&compiler).unwrap();
        let files = write_files(&compiler, &place).unwrap();
        std::fs::copy(tests.join("games.na"), files.join("games.na")).unwrap();
        let games = place.join("games.exe");
        let build = |folder: &Path, file: &str, out: &Path| {
            run(
                &compiler,
                folder,
                &["build", file, "--out", out.to_str().unwrap()],
            )
            .unwrap();
        };
        build(&files, "games.na", &games);
        let (all, random) = (place.join("all.exe"), place.join("random.exe"));
        build(tests, "all.na", &all);
        build(tests, "random.na", &random);

        // Paths with `/`, because the programs take them apart.
        let text = |path: &Path| path.to_str().unwrap().replace('\\', "/");
        let start = |program: &Path, compiler: &Path, words: &[&str]| {
            let done = Command::new(program)
                .current_dir(tests)
                .env("NOIRA", compiler)
                .env("READER", &reader)
                .env("FILES", text(&files))
                .args(words)
                .output()
                .unwrap();
            let said = [done.stdout, done.stderr].concat();
            (
                done.status.success(),
                String::from_utf8_lossy(&said).into_owned(),
            )
        };
        let plain = std::env::var_os("NOIRA_SOURCE").map(|source| {
            let folder = place.join("plain");
            let source = text(Path::new(&source));
            let words = ["plain", &text(&compiler), &source, &text(&folder)];
            let (right, said) = start(&random, &compiler, &words);
            assert!(right, "{said}");
            folder.join("noira.exe")
        });
        let count = std::env::var("NOIR_RANDOM_GAMES").unwrap_or("25".into());

        let mut wrong = String::new();
        std::thread::scope(|scope| {
            let mut running = Vec::new();
            for part in [
                "mistakes",
                "fix",
                "scenes",
                "playing",
                "replays",
                "libraries",
                "examples",
                "random_games",
                "broken",
                "runtime",
                "plan",
                "library",
            ] {
                let folder = text(&place.join(part));
                let (all, games, compiler) = (&all, text(&games), &compiler);
                running.push(scope.spawn(move || start(all, compiler, &[&games, &folder, part])));
            }
            for (seed, known) in KNOWN.iter().enumerate() {
                let (seed, count) = ((seed + 1).to_string(), &count);
                let folder = text(&place.join(format!("random-{seed}")));
                let (random, games, plain) = (&random, text(&games), &plain);
                let compiler = &compiler;
                running.push(scope.spawn(move || {
                    let (right, said) = start(random, compiler, &[&games, &folder, count, &seed]);
                    let last = said.lines().last().unwrap_or_default();
                    if !right || count == "25" && last != *known {
                        return (false, format!("random games in {folder}: {last}"));
                    }
                    let Some(plain) = plain else {
                        return (true, said);
                    };
                    let slow = format!("{folder}-plain");
                    let (_, other) = start(random, plain, &[&games, &slow, count, &seed]);
                    let differs = said.lines().zip(other.lines()).find(|(a, b)| a != b);
                    match differs {
                        None if said == other => (true, said),
                        _ => (false, format!("{folder} and {slow} differ: {differs:?}")),
                    }
                }));
            }
            for thread in running {
                let (right, said) = thread.join().unwrap();
                if !right {
                    wrong += &said;
                    wrong.push('\n');
                }
            }
        });
        assert!(wrong.is_empty(), "{wrong}\nSee {}", place.display());
        let _ = std::fs::remove_dir_all(&place);
    }
}
