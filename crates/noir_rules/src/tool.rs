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
        [$(($name, include_str!(concat!("../rules/", $name)))),+]
    };
}

/// Its own files. Those it shares with the compiler come from the compiler.
const FILES: [(&str, &str); 20] = files![
    "game_check.na",
    "game_commands.na",
    "game_components.na",
    "game_files.na",
    "game_lex.na",
    "game_library.na",
    "game_live.na",
    "game_parse.na",
    "game_plan.na",
    "game_rows.na",
    "game_runtime.na",
    "game_scene.na",
    "game_slots.na",
    "game_speed.na",
    "game_touch.na",
    "game_tree.na",
    "game_whole.na",
    "game_wide.na",
    "game_write.na",
    "main.na",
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

fn build_in(compiler: &Path, place: &Path) -> Result<PathBuf, String> {
    let wrong = |e: std::io::Error| format!("cannot write `{}`: {e}.", place.display());
    // One that was left behind would be in the way.
    let _ = std::fs::remove_dir_all(place);
    std::fs::create_dir_all(place).map_err(wrong)?;
    run(compiler, place, &["shared", "files"])?;
    let files = place.join("files");
    for (name, text) in FILES {
        std::fs::write(files.join(name), text).map_err(wrong)?;
    }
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
    use super::FILES;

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
}
