//! `noir projects`: opens the project manager, a window with the person's
//! games. It is a program in Noira, in the `manager` folder. The first time,
//! this builds it and gets SDL3, which it draws with.

use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

macro_rules! sources {
    ($($name:literal)*) => { [$(($name, include_str!(concat!("../../../manager/", $name)))),*] };
}

/// What the program is built from, and the license of its letters.
const SOURCES: [(&str, &str); 9] = sources!(
    "noice.na" "pixel.na" "window.na" "manager.na" "desk.na" "projects.na" "letters.txt"
    "letters-license.txt" "art.txt"
);

/// SDL3 as its makers release it. The file has its license in it.
const SDL3: &str = "SDL3-3.4.22-win32-x64.zip";
const SDL3_RELEASE: &str = "https://github.com/libsdl-org/SDL/releases/download/release-3.4.22";
const SDL3_SHA: &str = "274a51d063f1e66dc4a529af80e52e5f9de382be3f045b84f0560d76b277f417";

pub(crate) fn main(args: &[String]) -> ExitCode {
    let done = match args {
        [] => open(),
        _ => Err("`noir projects` takes no options.".into()),
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(2)
        }
    }
}

fn open() -> Result<(), String> {
    if !cfg!(all(windows, target_arch = "x86_64")) {
        return Err(
            "`noir projects` only works on Windows with an x64 processor so far, because Noira \
             can only call SDL3 there."
                .into(),
        );
    }
    let cache = cache()?;
    let compiler = noir_rules::noira()?;
    let mut hasher = DefaultHasher::new();
    (SOURCES, SDL3_SHA, &compiler).hash(&mut hasher);
    let name = format!("projects-{:016x}", hasher.finish());
    let folder = cache.join(&name);
    if !folder.join("projects.exe").exists() {
        eprintln!("Building the project manager. This happens once.");
        // It only gets its name once it is whole.
        let part = cache.join(format!("part-projects-{}", std::process::id()));
        let built = build(&compiler, &part).and_then(|()| match fs::rename(&part, &folder) {
            // Another `noir` was faster.
            Err(_) if folder.join("projects.exe").exists() => Ok(()),
            done => done.map_err(|e| format!("cannot write `{}`: {e}.", folder.display())),
        });
        let _ = fs::remove_dir_all(&part);
        built?;
    }
    keep_own_output();
    let noir = std::env::current_exe().map_err(|e| format!("cannot find `noir` itself: {e}."))?;
    Command::new(folder.join("projects.exe"))
        .args(["", &noir.display().to_string(), &crate::version()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("cannot open the project manager: {e}."))?;
    Ok(())
}

/// NoirEngine's folder for files that it can get again.
fn cache() -> Result<PathBuf, String> {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .map(|p| p.join("NoirEngine"))
        .ok_or("cannot find your cache folder, because LOCALAPPDATA isn't set.".into())
}

/// Keeps the output of this `noir` from the programs it starts. Whoever reads
/// it, such as a script, would otherwise wait until the window is closed.
fn keep_own_output() {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetStdHandle(which: u32) -> *mut std::ffi::c_void;
            fn SetHandleInformation(handle: *mut std::ffi::c_void, mask: u32, flags: u32) -> i32;
        }
        // Input, output and mistakes are -10, -11 and -12, and 1 is for
        // handing a handle on.
        for which in [-10i32, -11, -12] {
            // SAFETY: plain Win32 calls. One without such a handle fails, and
            // that changes nothing.
            unsafe { SetHandleInformation(GetStdHandle(which as u32), 1, 0) };
        }
    }
}

/// Puts the program into `folder`, with SDL3 and the licenses next to it.
fn build(compiler: &Path, folder: &Path) -> Result<(), String> {
    let wrong = |e: std::io::Error| format!("cannot write to `{}`: {e}.", folder.display());
    fs::create_dir_all(folder).map_err(wrong)?;
    for (name, source) in SOURCES {
        fs::write(folder.join(name), source).map_err(wrong)?;
    }
    let url = format!("{SDL3_RELEASE}/{SDL3}");
    let zip = cache()?.join(SDL3);
    noir_rules::download(&zip, SDL3_SHA, &url)
        .map_err(|e| format!("cannot get SDL3 from {url}, which the window needs: {e}"))?;
    // The one of Windows, which can read zip files. Git has another.
    let system = std::env::var_os("SystemRoot").ok_or("Windows doesn't say where it is.")?;
    let tar = PathBuf::from(system).join("System32").join("tar.exe");
    run(Command::new(tar)
        .arg("-xf")
        .arg(zip)
        .arg("-C")
        .arg(folder)
        .args(["SDL3.dll", "LICENSE.txt"]))?;
    fs::rename(folder.join("LICENSE.txt"), folder.join("SDL3-license.txt")).map_err(wrong)?;
    run(Command::new(compiler)
        .arg("build")
        .arg(folder.join("projects.na"))
        .args(["--window", "--out"])
        .arg(folder.join("projects.exe")))
}

/// Runs a program to its end. What it wrote is the mistake when it fails.
fn run(command: &mut Command) -> Result<(), String> {
    let name = command.get_program().to_string_lossy().into_owned();
    let out = command
        .output()
        .map_err(|e| format!("cannot run `{name}`: {e}."))?;
    match out.status.success() {
        true => Ok(()),
        false => Err(format!(
            "`{name}` failed:\n{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )),
    }
}

#[cfg(all(test, windows, target_arch = "x86_64"))]
mod tests {
    use super::*;

    #[test]
    fn the_project_manager_builds_and_passes_its_tests() {
        let folder = std::env::temp_dir().join(format!("noir-projects-{}", std::process::id()));
        let compiler = noir_rules::noira().unwrap();
        build(&compiler, &folder).unwrap();
        for name in ["projects.exe", "SDL3.dll", "SDL3-license.txt"] {
            assert!(folder.join(name).exists(), "{name}");
        }

        // These two aren't part of `noir`. The second one works a hidden
        // window, which a server doesn't have, so it only has to build.
        let manager = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../manager");
        for name in ["tests", "check"] {
            let source = folder.join(format!("{name}.na"));
            fs::copy(manager.join(format!("{name}.na")), &source).unwrap();
            let program = folder.join(format!("{name}.exe"));
            run(Command::new(&compiler)
                .arg("build")
                .arg(source)
                .arg("--out")
                .arg(program))
            .unwrap();
        }
        let list = folder.join("list");
        fs::create_dir(&list).unwrap();
        let list = format!("{}/", list.display()).replace('\\', "/");
        run(Command::new(folder.join("tests.exe")).arg(list)).unwrap();
        fs::remove_dir_all(&folder).unwrap();
    }
}
