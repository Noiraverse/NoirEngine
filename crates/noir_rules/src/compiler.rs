//! Has Noira's own compiler turn a game's rules into a library.
//!
//! This is only on when the environment variable `NOIRA_COMPILER` is the path
//! of that compiler, or `download` for the version that NoirEngine gets by
//! itself. Otherwise the `noira` crate runs the rules.

use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};

use noir_core::fields::FieldData;
use noira::SceneEntity;

use crate::Declared;

/// The compiler to use, if someone asked for it.
pub(crate) fn path() -> Result<Option<PathBuf>, String> {
    match std::env::var_os("NOIRA_COMPILER") {
        Some(path) if path == "download" => crate::download::compiler().map(Some),
        Some(path) if !path.is_empty() => Ok(Some(path.into())),
        _ => Ok(None),
    }
}

/// What a library is made from.
#[derive(Clone, PartialEq)]
pub(crate) struct Parts {
    /// What messages call the file with the rules.
    pub(crate) file: String,
    pub(crate) source: String,
    /// The engine's components, as Noira declares its own.
    pub(crate) engine: String,
    /// What is in the scene next to the rules, and in the game's others.
    pub(crate) scene: String,
    pub(crate) others: String,
}

/// The entities as a scene with only their ids and components. The checker
/// doesn't need the values, because the engine has them. Others can have the
/// same ids, so they are numbered when `ids` is false.
pub(crate) fn scene(entities: &[SceneEntity], ids: bool) -> String {
    let mut out = String::from("noir-scene 1\n");
    for (i, entity) in entities.iter().enumerate() {
        match ids {
            true => writeln!(out, "[{}]", entity.id),
            false => writeln!(out, "[other{i}]"),
        }
        .expect("a string");
        for component in &entity.components {
            writeln!(out, "{}", component.name).expect("a string");
        }
    }
    out
}

/// The app's own folder on Android, which has no other place for temporary
/// files that an app may use.
static FOLDER: OnceLock<PathBuf> = OnceLock::new();

/// Has libraries go into `folder` instead of the system's temporary one.
pub(crate) fn set_folder(folder: PathBuf) {
    let _ = FOLDER.set(folder);
}

/// Where a library can go. Each gets a folder of its own, because the same
/// file can't be opened twice with memory of its own, and Windows doesn't let
/// anyone write to one that is in use.
fn new_file() -> Result<PathBuf, String> {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let number = COUNT.fetch_add(1, Ordering::Relaxed);
    let temporary = FOLDER.get().cloned().unwrap_or_else(std::env::temp_dir);
    let folder = temporary.join(format!("noir-rules-{}-{number}", std::process::id()));
    std::fs::create_dir_all(&folder)
        .map_err(|e| format!("cannot write `{}`: {e}.", folder.display()))?;
    Ok(folder.join(format!("rules{}", std::env::consts::DLL_SUFFIX)))
}

/// Writes a finished library where it can be opened.
pub(crate) fn unpack(bytes: &[u8]) -> Result<PathBuf, String> {
    let library = new_file()?;
    let wrong = |e: std::io::Error| format!("cannot write `{}`: {e}.", library.display());
    std::fs::write(&library, bytes).map_err(wrong)?;
    // Newer versions of Android only open what nobody can change.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let read = std::fs::Permissions::from_mode(0o500);
        std::fs::set_permissions(&library, read).map_err(wrong)?;
    }
    Ok(library)
}

/// The texts in the rules. A rule can work out which action it asks for, and
/// that is always one of these.
pub(crate) fn texts(source: &str) -> Vec<String> {
    let texts = source.split('"').skip(1).step_by(2);
    texts.map(String::from).collect()
}

/// Builds the library in a folder of its own.
pub(crate) fn build(compiler: &Path, parts: &Parts) -> Result<PathBuf, String> {
    // A game is often loaded twice in a row from the same files.
    static LAST: Mutex<Option<(PathBuf, Parts, Vec<u8>)>> = Mutex::new(None);
    let library = new_file()?;
    let folder = library.parent().expect("it has one").to_path_buf();
    let wrong = |e: std::io::Error| format!("cannot write `{}`: {e}.", folder.display());
    let known = LAST.lock().ok().and_then(|last| {
        let (by, from, bytes) = last.as_ref()?;
        (by == compiler && from == parts).then(|| bytes.clone())
    });
    if let Some(bytes) = known {
        std::fs::write(&library, bytes).map_err(wrong)?;
        return Ok(library);
    }
    let made = make(compiler, parts, &folder, &library, None).and_then(|()| {
        let bytes = std::fs::read(&library).map_err(wrong)?;
        if let Ok(mut last) = LAST.lock() {
            *last = Some((compiler.to_path_buf(), parts.clone(), bytes));
        }
        Ok(library)
    });
    if made.is_err() {
        let _ = std::fs::remove_dir_all(&folder);
    }
    made
}

/// The components that the rules in `source`, the text of `file`, declare.
/// Nothing if this compiler is from before 0.1.11 and can't say.
pub(crate) fn declared(
    compiler: &Path,
    file: &str,
    source: &str,
) -> Result<Option<Vec<Declared>>, String> {
    // Loading a game asks several times.
    type Last = (PathBuf, String, String, Option<String>);
    static LAST: Mutex<Option<Last>> = Mutex::new(None);
    let known = LAST.lock().ok().and_then(|last| {
        let (by, of, from, said) = last.as_ref()?;
        (by == compiler && of == file && from == source).then(|| said.clone())
    });
    let said = match known {
        Some(said) => said,
        None => {
            let library = new_file()?;
            let folder = library.parent().expect("it has one");
            let said = ask_declared(compiler, folder, file, source);
            let _ = std::fs::remove_dir_all(folder);
            let said = said?;
            if let Ok(mut last) = LAST.lock() {
                *last = Some((compiler.into(), file.into(), source.into(), said.clone()));
            }
            said
        }
    };
    Ok(said.map(|said| read_declared(&said)))
}

fn ask_declared(
    compiler: &Path,
    folder: &Path,
    file: &str,
    source: &str,
) -> Result<Option<String>, String> {
    std::fs::write(folder.join(file), source)
        .map_err(|e| format!("cannot write `{}`: {e}.", folder.join(file).display()))?;
    let done = Command::new(compiler)
        .current_dir(folder)
        .args(["components", file])
        .output()
        .map_err(|e| cannot_run(compiler, &e))?;
    match done.status.code() {
        Some(0) => Ok(Some(String::from_utf8_lossy(&done.stdout).into_owned())),
        // It shows how to use it, because it doesn't know the word.
        Some(2) => Ok(None),
        _ => Err(String::from_utf8_lossy(&done.stderr).trim().to_string()),
    }
}

/// Reads what `noira components` prints.
fn read_declared(said: &str) -> Vec<Declared> {
    let mut out: Vec<Declared> = vec![];
    for line in said.lines() {
        if let Some(name) = line.strip_prefix("component ") {
            out.push((name.into(), vec![]));
            continue;
        }
        let mut words = line.splitn(4, ' ').skip(1);
        let (Some(name), Some(kind), Some((_, fields))) =
            (words.next(), words.next(), out.last_mut())
        else {
            continue;
        };
        let value = words.next().unwrap_or("");
        let bits = || value.parse::<u32>().unwrap_or(0);
        let default = match kind {
            "number" => FieldData::Number(f32::from_bits(bits())),
            "whole" => FieldData::Whole(bits()),
            "bool" => FieldData::Bool(value == "true"),
            "text" => FieldData::Text(value.into()),
            "color" => FieldData::Color(bits().to_be_bytes()),
            _ => FieldData::Target(None),
        };
        fields.push((name.into(), default));
    }
    out
}

fn cannot_run(compiler: &Path, e: &std::io::Error) -> String {
    format!("cannot run Noira's compiler `{}`: {e}.", compiler.display())
}

/// Builds the library for another system, as `noira build --for` calls it.
pub(crate) fn build_for(compiler: &Path, parts: &Parts, system: &str) -> Result<Vec<u8>, String> {
    let library = new_file()?;
    let folder = library.parent().expect("it has one");
    let made = make(compiler, parts, folder, &library, Some(system)).and_then(|()| {
        std::fs::read(&library).map_err(|e| format!("cannot read `{}`: {e}.", library.display()))
    });
    let _ = std::fs::remove_dir_all(folder);
    made
}

/// `system` is another system than this one to build for.
fn make(
    compiler: &Path,
    parts: &Parts,
    folder: &Path,
    library: &Path,
    system: Option<&str>,
) -> Result<(), String> {
    let files = [
        (parts.file.as_str(), &parts.source),
        ("main.scene", &parts.scene),
        ("engine.txt", &parts.engine),
        ("others.scene", &parts.others),
    ];
    for (name, text) in files {
        std::fs::write(folder.join(name), text)
            .map_err(|e| format!("cannot write `{}`: {e}.", folder.join(name).display()))?;
    }
    let done = Command::new(compiler)
        .current_dir(folder)
        .args(["build", &parts.file, "--library"])
        .args(system.iter().flat_map(|s| ["--for", s]))
        .args(["--engine", "engine.txt", "--scenes", "others.scene"])
        .arg("--out")
        .arg(library)
        .output()
        .map_err(|e| cannot_run(compiler, &e))?;
    match done.status.success() {
        true => Ok(()),
        false => Err(String::from_utf8_lossy(&done.stderr).trim().to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_game_declares_is_read() {
        let said = "component Rock\nfield speed number 1069547520\nfield hp whole 3\nfield name text Big rock: # 1\nfield none text \nfield on bool true\nfield tint color 4286578943\nfield aim target\ncomponent Empty\n";
        let declared = read_declared(said);
        let texts: Vec<_> = declared[0]
            .1
            .iter()
            .map(|(name, value)| format!("{name}={}", value.text()))
            .collect();
        assert_eq!(
            texts.join(","),
            "speed=1.5,hp=3,name=Big rock: # 1,none=,on=true,tint=#ff8000,aim="
        );
        assert_eq!(declared[1], ("Empty".to_string(), vec![]));
    }
}
