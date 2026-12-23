//! Gets the one version of Noira's own compiler that this NoirEngine uses.
//!
//! It is downloaded once, from Noira's releases, and kept where Noi keeps its
//! own downloads. Recorded games depend on what the compiler makes, so the file has
//! to be exactly the one that NoirEngine was tested with.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

use sha2::{Digest, Sha256};

/// The version, and the SHA-256 of its file for each system. It is written
/// like the first lines of a `noi.txt`, the file of the package manager Noi.
const NOIRA: &str = include_str!("../noira.txt");

/// Where the compiler is on this computer, after downloading it if it isn't
/// there yet.
pub(crate) fn compiler() -> Result<PathBuf, String> {
    let version = named(NOIRA).expect("noira.txt names one");
    let system = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => "windows",
        ("linux", "x86_64") => "linux",
        ("linux", "aarch64") => "linux-arm",
        ("macos", "aarch64") => "mac",
        ("macos", "x86_64") => {
            return Err(
                "NoirEngine no longer supports Macs with an Intel processor. The last version \
                 for them is 0.0.212."
                    .into(),
            );
        }
        (os, arch) => {
            return Err(format!(
                "there is no Noira {version} for {os} on {arch}, so this computer can't build the game's rules."
            ));
        }
    };
    // Noira has no file for the systems that are paused.
    let mut lines = NOIRA.lines().map(|l| l.trim().split_once(' '));
    let Some((_, sha)) = lines.find_map(|l| l.filter(|(name, _)| *name == system)) else {
        return Err(format!(
            "there is no Noira {version} for {system}, because only Windows and Linux on x64 \
             are supported for now. To try anyway, set the environment variable NOIRA_COMPILER to the path of one \
             that you built."
        ));
    };
    let file = match system {
        "windows" => "noira.exe".into(),
        "linux" => "noira".into(),
        _ => format!("noira-{system}"),
    };
    let release =
        format!("https://github.com/Noiraverse/Noira/releases/download/compiler-v{version}");
    let folder = kept().ok_or("cannot find your own folder to keep Noira's compiler in.")?;
    let path = folder.join(format!(
        "noira-{version}-{sha}{}",
        std::env::consts::EXE_SUFFIX
    ));
    // Reading all of it takes a millisecond or more, and a start asks several times.
    static CHECKED: Mutex<Option<PathBuf>> = Mutex::new(None);
    let mut checked = CHECKED.lock().unwrap_or_else(|e| e.into_inner());
    if checked.as_ref() == Some(&path) && path.is_file() {
        return Ok(path);
    }
    get(&path, sha, |to| download(&format!("{release}/{file}"), to)).map_err(|e| {
        format!(
            "cannot get Noira {version}, which builds the game's rules: {e} NoirEngine downloads \
             it once, so check your internet connection and try again. Or download it yourself \
             from {release}/{file} and set the environment variable NOIRA_COMPILER to where it is."
        )
    })?;
    *checked = Some(path.clone());
    Ok(path)
}

/// Makes sure that `path` is the file with this SHA-256, and downloads it from
/// `url` if not.
pub(crate) fn file(path: &Path, sha: &str, url: &str) -> Result<(), String> {
    get(path, sha, |to| download(url, to))
}

/// The folder where Noi keeps every Noira it downloads, by version and
/// SHA-256. Sharing it means that a computer gets each one only once.
pub(crate) fn kept() -> Option<PathBuf> {
    let (variable, name) = match cfg!(windows) {
        true => ("LOCALAPPDATA", "noi"),
        false => ("HOME", ".noi"),
    };
    let folder = PathBuf::from(std::env::var_os(variable)?);
    folder.is_absolute().then(|| folder.join(name))
}

/// The version that a `noi.txt` names in its first line about Noira.
fn named(text: &str) -> Option<&str> {
    let mut lines = text.lines().map(str::trim);
    let version = lines.find_map(|l| l.strip_prefix("noira "))?.trim();
    let whole = |n: &str| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit());
    (version.split('.').count() == 3 && version.split('.').all(whole)).then_some(version)
}

/// Checks that the `noi.txt` in a game's folder, if it has one, names the
/// Noira that this NoirEngine plays with. Someone who chose a compiler with
/// `NOIRA_COMPILER` gets that one.
pub fn same_noira(folder: &Path) -> Result<(), String> {
    let chosen = std::env::var_os("NOIRA_COMPILER");
    if chosen.is_some_and(|c| !c.is_empty() && c != "download") {
        return Ok(());
    }
    let file = folder.join("noi.txt");
    match std::fs::read_to_string(&file) {
        Ok(text) => is_ours(&text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("cannot read `{}`: {e}.", file.display())),
    }
}

fn is_ours(text: &str) -> Result<(), String> {
    let ours = named(NOIRA).expect("noira.txt names one");
    match named(text) {
        Some(version) if version == ours => Ok(()),
        Some(version) => Err(format!(
            "noi.txt names Noira {version}, but this NoirEngine plays games with Noira {ours}. \
             Use a NoirEngine that has Noira {version}, or change noi.txt to Noira {ours}."
        )),
        None => Err(format!(
            "noi.txt has to name a Noira in a line such as `noira {ours}`."
        )),
    }
}

/// Makes sure that `path` is the file with this SHA-256, and has `fetch`
/// write it if not. Another `noir` can do the same at the same time.
fn get(
    path: &Path,
    sha: &str,
    fetch: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<(), String> {
    // Two threads would write to the same `part`.
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let right = |path: &Path| std::fs::read(path).is_ok_and(|bytes| hash(&bytes) == sha);
    if right(path) {
        return Ok(());
    }
    let folder = path.parent().expect("it has one");
    let wrong = |e: std::io::Error| format!("cannot write `{}`: {e}.", folder.display());
    std::fs::create_dir_all(folder).map_err(wrong)?;
    // It only gets its name once it is whole.
    let part = folder.join(format!("part-{}", std::process::id()));
    let done = fetch(&part).and_then(|()| {
        if !right(&part) {
            return Err("the file isn't the one that NoirEngine was made for.".into());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let all = std::fs::Permissions::from_mode(0o755);
            std::fs::set_permissions(&part, all).map_err(wrong)?;
        }
        match std::fs::rename(&part, path) {
            // Windows doesn't replace a program that another `noir` runs already.
            Err(_) if right(path) => Ok(()),
            done => done.map_err(wrong),
        }
    });
    let _ = std::fs::remove_file(&part);
    done
}

fn hash(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Downloads `url` with curl, which Windows and macOS have, and most Linux systems.
fn download(url: &str, to: &Path) -> Result<(), String> {
    let done = Command::new("curl")
        .args(["--fail", "--silent", "--show-error", "--location"])
        .args(["--proto", "=https", "--retry", "2"])
        .args(["--connect-timeout", "10", "--max-time", "120", "--output"])
        .arg(to)
        .arg(url)
        .output()
        .map_err(|e| format!("cannot run `curl`: {e}."))?;
    match done.status.success() {
        true => Ok(()),
        false => {
            let text = String::from_utf8_lossy(&done.stderr);
            Err(format!("{}.", text.trim().trim_end_matches('.')))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_noi_txt_has_to_name_the_same_noira() {
        assert_eq!(is_ours(NOIRA), Ok(()));
        let ours = named(NOIRA).unwrap();
        let more = format!("# My game\r\n\r\nnoira {ours}\r\n  windows 0c4a\r\nkind game\r\n");
        assert_eq!(is_ours(&more), Ok(()));
        let e = is_ours("noira 0.0.7\n").unwrap_err();
        assert!(e.contains("Noira 0.0.7") && e.contains(ours), "{e}");
        for wrong in ["", "noira", "noira 1.2", "noira 1.2.x", "# noira 0.1.24"] {
            assert!(
                is_ours(wrong).unwrap_err().contains("has to name"),
                "{wrong}"
            );
        }
    }

    #[test]
    fn noira_txt_has_a_file_for_windows_and_linux() {
        let hashes: Vec<_> = NOIRA
            .lines()
            .skip(1)
            .map(|l| l.trim().split_once(' '))
            .collect();
        let names: Vec<_> = hashes.iter().map(|l| l.unwrap().0).collect();
        assert_eq!(names, ["windows", "linux"]);
        for (_, sha) in hashes.into_iter().flatten() {
            assert!(sha.len() == 64 && sha.bytes().all(|b| b.is_ascii_hexdigit()));
        }
    }

    #[test]
    fn a_download_is_kept_only_if_it_is_the_right_file() {
        let folder = std::env::temp_dir().join(format!("noir-download-{}", std::process::id()));
        let path = folder.join("noira");
        let sha = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        let write = |text: &'static str| {
            move |to: &Path| std::fs::write(to, text).map_err(|e| e.to_string())
        };

        assert!(get(&path, sha, |_| Err("no internet.".into())).is_err());
        assert!(get(&path, sha, write("abd")).is_err());
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);

        assert_eq!(get(&path, sha, write("abc")), Ok(()));
        // It's there now, so nothing is downloaded.
        assert_eq!(get(&path, sha, |_| panic!("again")), Ok(()));

        // Someone changed it.
        std::fs::write(&path, "abd").unwrap();
        assert_eq!(get(&path, sha, write("abc")), Ok(()));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "abc");
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn threads_that_start_together_download_once() {
        let folder = std::env::temp_dir().join(format!("noir-threads-{}", std::process::id()));
        let path = folder.join("noira");
        let sha = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        let count = std::sync::atomic::AtomicU32::new(0);
        let fetch = |to: &Path| {
            count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            std::fs::write(to, "a").map_err(|e| e.to_string())?;
            std::thread::sleep(std::time::Duration::from_millis(20));
            std::fs::write(to, "abc").map_err(|e| e.to_string())
        };
        std::thread::scope(|s| {
            for _ in 0..8 {
                s.spawn(|| assert_eq!(get(&path, sha, fetch), Ok(())));
            }
        });
        assert_eq!(count.into_inner(), 1);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
