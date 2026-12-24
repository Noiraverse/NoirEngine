//! Has Noira's own compiler turn a game's rules into a library.
//!
//! NoirEngine downloads the version it was tested with. The environment
//! variable `NOIRA_COMPILER` can be the path of another one.

use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

use crate::Source;

/// Something in a scene: its id and the names of its components.
pub(crate) struct Thing {
    pub(crate) id: String,
    pub(crate) components: Vec<String>,
}

/// The compiler to use.
pub(crate) fn path() -> Result<PathBuf, String> {
    match std::env::var_os("NOIRA_COMPILER") {
        Some(path) if !path.is_empty() && path != "download" => Ok(path.into()),
        _ => crate::download::compiler(),
    }
}

/// What a library is made from.
#[derive(Clone, PartialEq)]
pub(crate) struct Parts {
    pub(crate) source: Source,
    /// The engine's components, as Noira declares its own.
    pub(crate) engine: String,
    /// What is in the scene next to the rules, and in the game's others.
    pub(crate) scene: String,
    pub(crate) others: String,
}

/// The things as a scene with only their ids and components. The checker
/// doesn't need the values, because the engine has them. Things in
/// several other scenes can have the same id, so when `ids` is false, all but the first of them get a
/// number.
pub(crate) fn scene(things: &[Thing], ids: bool) -> String {
    let mut out = String::from("noir-scene 1\n");
    let mut seen = std::collections::HashSet::new();
    for (i, thing) in things.iter().enumerate() {
        match ids || seen.insert(thing.id.clone()) {
            true => writeln!(out, "[{}]", thing.id),
            false => {
                let id = format!("other{i}");
                seen.insert(id.clone());
                writeln!(out, "[{id}]")
            }
        }
        .expect("a string");
        for component in &thing.components {
            writeln!(out, "{component}").expect("a string");
        }
    }
    out
}

/// Where a library can go. Each gets a folder of its own, because the same
/// file can't be opened twice with memory of its own, and Windows doesn't let
/// anyone write to one that is in use.
fn new_file() -> Result<PathBuf, String> {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let number = COUNT.fetch_add(1, Ordering::Relaxed);
    let folder = std::env::temp_dir().join(format!("noir-rules-{}-{number}", std::process::id()));
    std::fs::create_dir_all(&folder)
        .map_err(|e| format!("cannot write `{}`: {e}.", folder.display()))?;
    Ok(folder.join(format!("rules{}", std::env::consts::DLL_SUFFIX)))
}

/// Writes a finished library where it can be opened.
pub(crate) fn unpack(bytes: &[u8]) -> Result<PathBuf, String> {
    let library = new_file()?;
    let wrong = |e: std::io::Error| format!("cannot write `{}`: {e}.", library.display());
    std::fs::write(&library, bytes).map_err(wrong)?;
    // Nobody has to change it.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let read = std::fs::Permissions::from_mode(0o500);
        std::fs::set_permissions(&library, read).map_err(wrong)?;
    }
    Ok(library)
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

/// The components that the rules in `source` declare, as `noira components`
/// prints them.
pub(crate) fn declared(compiler: &Path, source: &Source) -> Result<String, String> {
    // Loading a game asks several times.
    type Last = (PathBuf, Source, String);
    static LAST: Mutex<Option<Last>> = Mutex::new(None);
    let known = LAST.lock().ok().and_then(|last| {
        let (by, from, said) = last.as_ref()?;
        (by == compiler && from == source).then(|| said.clone())
    });
    match known {
        Some(said) => Ok(said),
        None => {
            let library = new_file()?;
            let folder = library.parent().expect("it has one");
            let said = ask_declared(compiler, folder, source);
            let _ = std::fs::remove_dir_all(folder);
            let said = said?;
            if let Ok(mut last) = LAST.lock() {
                *last = Some((compiler.into(), source.clone(), said.clone()));
            }
            Ok(said)
        }
    }
}

fn ask_declared(compiler: &Path, folder: &Path, source: &Source) -> Result<String, String> {
    source.write(folder)?;
    let done = Command::new(crate::tool::reader(compiler)?)
        .env("NOIRA", compiler)
        .current_dir(folder)
        .args(["components", source.name()])
        .args(source.older.then_some("--older"))
        .output()
        .map_err(|e| cannot_run(compiler, &e))?;
    match done.status.code() {
        Some(0) => Ok(String::from_utf8_lossy(&done.stdout).into_owned()),
        // It shows how to use it, because it doesn't know the word.
        Some(2) => Err(format!(
            "Noira's compiler `{}` is too old for this NoirEngine.",
            compiler.display()
        )),
        _ => Err(String::from_utf8_lossy(&done.stderr).trim().to_string()),
    }
}

pub(crate) fn cannot_run(compiler: &Path, e: &std::io::Error) -> String {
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

/// How each loop over things runs, as lines to print.
pub(crate) fn speed(compiler: &Path, parts: &Parts) -> Result<String, String> {
    let library = new_file()?;
    let folder = library.parent().expect("it has one");
    let said = write(parts, folder).and_then(|()| {
        let mut asked = Command::new(crate::tool::reader(compiler)?);
        asked
            .env("NOIRA", compiler)
            .args(["speed", parts.source.name()]);
        ask(asked.current_dir(folder).args(ENGINE), compiler)
    });
    let _ = std::fs::remove_dir_all(folder);
    said
}

/// Brings the rules up to date. Gives back what changed, as lines to print,
/// and the files as they are then.
#[allow(clippy::type_complexity)]
pub(crate) fn fix(
    compiler: &Path,
    parts: &Parts,
) -> Result<(String, Vec<(String, String)>), String> {
    let library = new_file()?;
    let folder = library.parent().expect("it has one");
    let done = write(parts, folder).and_then(|()| {
        let mut asked = Command::new(crate::tool::reader(compiler)?);
        asked
            .env("NOIRA", compiler)
            .args(["fix", parts.source.name()]);
        let said = ask(asked.current_dir(folder).args(ENGINE), compiler)?;
        let read = |(name, _): &(String, String)| {
            let text = std::fs::read_to_string(folder.join(name))
                .map_err(|e| format!("cannot read `{}`: {e}.", folder.join(name).display()))?;
            Ok((name.clone(), text))
        };
        let files: Result<_, String> = parts.source.files.iter().map(read).collect();
        Ok((said, files?))
    });
    let _ = std::fs::remove_dir_all(folder);
    done
}

/// The files that [`write`] makes next to the rules, as options.
const ENGINE: [&str; 4] = ["--engine", "engine.txt", "--scenes", "others.scene"];

/// Writes everything that a library is made from into `folder`.
fn write(parts: &Parts, folder: &Path) -> Result<(), String> {
    parts.source.write(folder)?;
    let files = [
        ("main.scene", &parts.scene),
        ("engine.txt", &parts.engine),
        ("others.scene", &parts.others),
    ];
    for (name, text) in files {
        std::fs::write(folder.join(name), text)
            .map_err(|e| format!("cannot write `{}`: {e}.", folder.join(name).display()))?;
    }
    Ok(())
}

/// What `command` prints, or the mistakes that it found.
fn ask(command: &mut Command, compiler: &Path) -> Result<String, String> {
    let done = command.output().map_err(|e| cannot_run(compiler, &e))?;
    match done.status.success() {
        true => Ok(String::from_utf8_lossy(&done.stdout).into_owned()),
        false => Err(String::from_utf8_lossy(&done.stderr).trim().to_string()),
    }
}

/// `system` is another system than this one to build for.
fn make(
    compiler: &Path,
    parts: &Parts,
    folder: &Path,
    library: &Path,
    system: Option<&str>,
) -> Result<(), String> {
    write(parts, folder)?;
    let mut build = Command::new(crate::tool::reader(compiler)?);
    build
        .env("NOIRA", compiler)
        .current_dir(folder)
        .args(["build", parts.source.name(), "--library"])
        .args(system.iter().flat_map(|s| ["--for", s]))
        .args(ENGINE)
        .arg("--out")
        .arg(library);
    ask(&mut build, compiler).map(|_| ())
}
