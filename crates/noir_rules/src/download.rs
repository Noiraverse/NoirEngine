//! Gets the one version of Noira's own compiler that this NoirEngine uses.
//!
//! It is downloaded once, from Noira's releases, and kept in the user's cache
//! folder. Recorded games depend on what the compiler makes, so the file has
//! to be exactly the one that NoirEngine was tested with.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

use sha2::{Digest, Sha256};

/// The version, the release that has it, and its file for each system with
/// the SHA-256 of that file.
const VERSION: &str = "0.1.24";
const RELEASE: &str = "https://github.com/kynthesis/Noira/releases/download/compiler-v0.1.24";
const FILES: [(&str, &str, &str); 5] = [
    (
        "windows x86_64",
        "noira.exe",
        "0c4a935241c2b60ca4a776f8c4affdada2a4e30b36f92d6e581e6a84d329c878",
    ),
    (
        "linux x86_64",
        "noira",
        "c65cdebb3ea9be47ebaf680762c7e8d3d137a335e06f08fa555523ee038e836d",
    ),
    (
        "linux aarch64",
        "noira-linux-arm",
        "00ad70a24c3cd031c463c6b8058f267699e1e83f5c1bef6aff5e64f8e0e67c42",
    ),
    (
        "macos aarch64",
        "noira-mac",
        "4d4cd58a16c0f5456f263d72cddacf473a62f9c5efa30b5ddffebfb576dceaa4",
    ),
    (
        "macos x86_64",
        "noira-mac-intel",
        "c714b6fa87fd498a706dab3ae3125490fa91c44d5a4d66644979abdc909d9f4e",
    ),
];

/// Where the compiler is on this computer, after downloading it if it isn't
/// there yet. Nothing if Noira has none for this system.
pub(crate) fn compiler() -> Result<Option<PathBuf>, String> {
    let system = format!("{} {}", std::env::consts::OS, std::env::consts::ARCH);
    let Some((_, file, sha)) = FILES.iter().find(|(name, ..)| *name == system) else {
        return Ok(None);
    };
    let folder = cache().ok_or("cannot find your cache folder to keep Noira's compiler in.")?;
    let path = folder
        .join(format!("noira-{VERSION}"))
        .join(format!("noira{}", std::env::consts::EXE_SUFFIX));
    get(&path, sha, |to| download(&format!("{RELEASE}/{file}"), to)).map_err(|e| {
        format!(
            "cannot get Noira {VERSION}, which builds the game's rules: {e} NoirEngine downloads \
             it once, so check your internet connection and try again. Or download it yourself \
             from {RELEASE}/{file} and set the environment variable NOIRA_COMPILER to where it is."
        )
    })?;
    Ok(Some(path))
}

/// The user's folder for files that a program can get again.
fn cache() -> Option<PathBuf> {
    let folder = |name: &str| {
        let path = PathBuf::from(std::env::var_os(name)?);
        path.is_absolute().then_some(path)
    };
    let cache = if cfg!(windows) {
        folder("LOCALAPPDATA")?
    } else if cfg!(target_os = "macos") {
        folder("HOME")?.join("Library/Caches")
    } else {
        folder("XDG_CACHE_HOME").or_else(|| Some(folder("HOME")?.join(".cache")))?
    };
    Some(cache.join("NoirEngine"))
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
