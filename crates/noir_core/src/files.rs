//! Reads a game's files, from its folder or from inside the program.
//!
//! On the desktop a game is a folder and this reads the disk. A web page or
//! an Android app has no such folder, so `noir export` builds the files into
//! the player, which hands them to [`build_in`]. Everything that loads an
//! image, font, model or sound goes through [`read`] and works in both.

use std::io;
use std::path::{Component, Path};
use std::sync::OnceLock;
use std::time::SystemTime;

/// A file inside the program: its path in the game's folder, with `/`
/// between folders, and its bytes.
pub type BuiltIn = (&'static str, &'static [u8]);

static FILES: OnceLock<&'static [BuiltIn]> = OnceLock::new();

/// Makes [`read`] use `files` instead of the disk from now on. Only the
/// first call counts.
pub fn build_in(files: &'static [BuiltIn]) {
    let _ = FILES.set(files);
}

/// The files given to [`build_in`]; empty when the game plays from a folder.
pub fn built_in() -> &'static [BuiltIn] {
    FILES.get().copied().unwrap_or(&[])
}

/// A file's bytes. With built-in files, `path` is relative to the game's folder.
pub fn read(path: &Path) -> io::Result<Vec<u8>> {
    match FILES.get() {
        Some(files) => find(files, path).map(<[u8]>::to_vec).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "it isn't in the export. Keep it in the game's folder",
            )
        }),
        None => std::fs::read(path),
    }
}

/// When a file was last saved, to notice edits. `None` for a built-in or
/// missing one.
pub fn modified(path: &Path) -> Option<SystemTime> {
    match FILES.get() {
        Some(_) => None,
        None => std::fs::metadata(path).and_then(|m| m.modified()).ok(),
    }
}

/// The file at `path` in `files`. `./a.png` and `x/../a.png` both mean `a.png`.
pub fn find<'a>(files: &[(&str, &'a [u8])], path: &Path) -> Option<&'a [u8]> {
    let mut parts: Vec<&str> = Vec::new();
    for c in path.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => drop(parts.pop()?),
            Component::Normal(p) => parts.push(p.to_str()?),
            Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    let name = parts.join("/");
    files.iter().find(|(n, _)| *n == name).map(|(_, b)| *b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_files_are_found_by_any_spelling_of_their_path() {
        let files: [(&str, &[u8]); 2] = [("a.png", b"1"), ("models/b.bin", b"2")];
        let get = |p: &str| find(&files, Path::new(p));
        assert_eq!(get("a.png"), Some(&b"1"[..]));
        assert_eq!(get("./models/b.bin"), Some(&b"2"[..]));
        assert_eq!(get("models/../a.png"), Some(&b"1"[..]));
        for bad in ["../a.png", "/a.png", "b.bin", "models"] {
            assert_eq!(get(bad), None, "{bad}");
        }
    }
}
