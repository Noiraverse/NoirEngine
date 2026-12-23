//! `noir projects`: opens the project manager, a window with the person's
//! games. It is a program in Noira, in the `manager` folder. The first time,
//! this builds it and gets SDL3, which it draws with.

use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

use crate::cache;

macro_rules! sources {
    ($($name:literal)*) => { [$(($name, include_str!(concat!("../../../manager/", $name)))),*] };
}

/// What the program is built from, and the license of its letters.
const SOURCES: [(&str, &str); 10] = sources!(
    "manager.na" "desk.na" "projects.na" "art.txt" "libraries/noice/noice.na"
    "libraries/noice/pixel.na" "libraries/noice/window.na" "libraries/noice/tools.na"
    "libraries/noice/letters.txt" "libraries/noice/letters-license.txt"
);

/// SDL3 as its makers release it, and the SHA-256 of that file. They have none
/// for Linux, where it comes from the system.
const SDL3: Option<(&str, &str)> = if cfg!(windows) {
    Some((
        "SDL3-3.4.22-win32-x64.zip",
        "274a51d063f1e66dc4a529af80e52e5f9de382be3f045b84f0560d76b277f417",
    ))
} else if cfg!(target_os = "macos") {
    Some((
        "SDL3-3.4.22.dmg",
        "9f5e89a9280b25ed82fc74f647d56fc75e5aac10da3e79851db43c9725365231",
    ))
} else {
    None
};
const SDL3_RELEASE: &str = "https://github.com/libsdl-org/SDL/releases/download/release-3.4.22";

/// The program's file.
const PROGRAM: &str = if cfg!(windows) {
    "projects.exe"
} else {
    "projects"
};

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
    if cfg!(all(windows, not(target_arch = "x86_64"))) {
        return Err("on Windows, `noir projects` only works with an x64 processor so far.".into());
    }
    let cache = cache()?;
    let compiler = noir_rules::noira()?;
    let mut hasher = DefaultHasher::new();
    (SOURCES, SDL3, &compiler).hash(&mut hasher);
    let name = format!("projects-{:016x}", hasher.finish());
    let folder = cache.join(&name);
    let program = folder.join(PROGRAM);
    if !program.exists() {
        eprintln!("Building the project manager. This happens once.");
        // It only gets its name once it is whole.
        let part = cache.join(format!("part-projects-{}", std::process::id()));
        let built = build(&compiler, &part).and_then(|()| match fs::rename(&part, &folder) {
            // Another `noir` was faster.
            Err(_) if program.exists() => Ok(()),
            done => done.map_err(|e| format!("cannot write `{}`: {e}.", folder.display())),
        });
        let _ = fs::remove_dir_all(&part);
        built?;
    }
    if SDL3.is_none() {
        run(Command::new(&program).arg("--can-start")).map_err(|e| {
            format!(
                "the project manager needs SDL 3.4 or later from your system. On Ubuntu 26.04, \
                 `sudo apt install libsdl3-0` installs it.\n{e}"
            )
        })?;
    }
    keep_own_output();
    let noir = std::env::current_exe().map_err(|e| format!("cannot find `noir` itself: {e}."))?;
    let mut command = Command::new(program);
    // Closing the terminal doesn't close the window.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    command
        .args(["", &noir.display().to_string(), &crate::version()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("cannot open the project manager: {e}."))?;
    Ok(())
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
    fs::create_dir_all(folder.join("libraries/noice")).map_err(wrong)?;
    for (name, source) in SOURCES {
        fs::write(folder.join(name), source).map_err(wrong)?;
    }
    if let Some((name, sha)) = SDL3 {
        let url = format!("{SDL3_RELEASE}/{name}");
        let file = cache()?.join(name);
        noir_rules::download(&file, sha, &url)
            .map_err(|e| format!("cannot get SDL3 from {url}, which the window needs: {e}"))?;
        unpack(&file, folder)?;
    }
    run(Command::new(compiler)
        .arg("build")
        .arg(folder.join("projects.na"))
        .args(["--window", "--out"])
        .arg(folder.join(PROGRAM)))
}

/// Puts SDL3 from `file` into `folder`.
fn unpack(file: &Path, folder: &Path) -> Result<(), String> {
    let wrong = |e: std::io::Error| format!("cannot write to `{}`: {e}.", folder.display());
    if cfg!(windows) {
        // The one of Windows, which can read zip files. Git has another.
        let system = std::env::var_os("SystemRoot").ok_or("Windows doesn't say where it is.")?;
        let tar = PathBuf::from(system).join("System32").join("tar.exe");
        run(Command::new(tar)
            .arg("-xf")
            .arg(file)
            .arg("-C")
            .arg(folder)
            .args(["SDL3.dll", "LICENSE.txt"]))?;
        return fs::rename(folder.join("LICENSE.txt"), folder.join("SDL3-license.txt"))
            .map_err(wrong);
    }
    let disk = folder.join("disk");
    run(Command::new("hdiutil")
        .args(["attach", "-quiet", "-nobrowse", "-readonly", "-mountpoint"])
        .arg(&disk)
        .arg(file))?;
    let library = "SDL3.xcframework/macos-arm64_x86_64/SDL3.framework/Versions/A/SDL3";
    let copied = fs::copy(disk.join(library), folder.join("libSDL3.dylib"));
    run(Command::new("hdiutil")
        .args(["detach", "-quiet"])
        .arg(&disk))?;
    copied.map(|_| ()).map_err(wrong)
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

#[cfg(all(test, any(not(windows), target_arch = "x86_64")))]
mod tests {
    use super::*;

    const NOIR: &str = if cfg!(windows) { "noir.exe" } else { "noir" };

    #[test]
    fn the_project_manager_builds_and_passes_its_tests() {
        let folder = std::env::temp_dir().join(format!("noir-projects-{}", std::process::id()));
        let compiler = noir_rules::noira().unwrap();
        build(&compiler, &folder).unwrap();
        assert!(folder.join(PROGRAM).exists());

        // These two aren't part of `noir`. The second one works a hidden
        // window, which needs a screen and a release build of `noir`. Without
        // NOIR_WINDOW it only has to build.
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
        run(Command::new(folder.join(PROGRAM)).arg("--can-start")).unwrap();
        let list = folder.join("list");
        fs::create_dir(&list).unwrap();
        let list = format!("{}/", list.display()).replace('\\', "/");
        run(Command::new(folder.join("tests.exe")).arg(list)).unwrap();
        if std::env::var_os("NOIR_WINDOW").is_some() {
            let repo = manager.parent().unwrap();
            let games = folder.join("games");
            for game in ["flappy", "swarm"] {
                fs::create_dir_all(games.join(game)).unwrap();
                for file in ["main.scene", "main.na"] {
                    let from = repo.join("examples").join(game).join(file);
                    // Not a copy, which can keep the time of the last change.
                    fs::write(games.join(game).join(file), fs::read(from).unwrap()).unwrap();
                }
            }
            fs::create_dir(games.join("broken")).unwrap();
            let broken = "noir-scene 1\n[thing]\nPosition x=oops\n";
            fs::write(games.join("broken/main.scene"), broken).unwrap();
            let data = folder.join("data");
            fs::create_dir(&data).unwrap();
            let slashes = |path: &Path| path.display().to_string().replace('\\', "/");
            let noir = repo.join("target/release").join(NOIR);
            let noir = noir.canonicalize().unwrap();
            run(Command::new(folder.join("check.exe")).args([
                format!("{}/", slashes(&data)),
                slashes(&games),
                slashes(&noir),
            ]))
            .unwrap();
        }
        fs::remove_dir_all(&folder).unwrap();
    }
}
