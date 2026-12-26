//! `noir projects`: opens the project manager, a window with the person's
//! games. It is a program in Noira, in the `manager` folder, and the first
//! time, this builds it. Its window comes from Noice, which only has Windows
//! so far.

use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::Read;
use std::path::Path;
use std::process::{Command, ExitCode, Stdio};

use crate::cache;

/// What the program is built from, as `build.rs` packs it. The licenses of what
/// is in Noice are there too.
const PACKED: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/manager.packed"));

/// The program's file.
const PROGRAM: &str = "projects.exe";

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
    if cfg!(not(all(windows, target_arch = "x86_64"))) {
        return Err("`noir projects` only works on Windows with an x64 processor so far.".into());
    }
    let cache = cache()?;
    let compiler = noir_rules::noira()?;
    let mut hasher = DefaultHasher::new();
    (PACKED, &compiler).hash(&mut hasher);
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
    keep_own_output();
    let noir = std::env::current_exe().map_err(|e| format!("cannot find `noir` itself: {e}."))?;
    let mut command = Command::new(program);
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

/// Writes the program's sources into `folder`.
fn unpack(folder: &Path) -> Result<(), String> {
    let wrong = |e: std::io::Error| format!("cannot write to `{}`: {e}.", folder.display());
    fs::create_dir_all(folder.join("libraries/noice")).map_err(wrong)?;
    let mut all = Vec::new();
    flate2::read::DeflateDecoder::new(PACKED)
        .read_to_end(&mut all)
        .expect("build.rs packed it");
    let mut rest = &all[..];
    while let Some(end) = rest.iter().position(|&b| b == 0) {
        let name = std::str::from_utf8(&rest[..end]).expect("a file's name");
        let (length, after) = rest[end + 1..].split_first_chunk().expect("a length");
        let (bytes, next) = after.split_at(u32::from_le_bytes(*length) as usize);
        fs::write(folder.join(name), bytes).map_err(wrong)?;
        rest = next;
    }
    Ok(())
}

/// Puts the program into `folder`, with its sources and the licenses.
fn build(compiler: &Path, folder: &Path) -> Result<(), String> {
    unpack(folder)?;
    run(Command::new(compiler)
        .arg("build")
        .arg(folder.join("projects.na"))
        .args(["--for", "windows", "--window", "--out"])
        .arg(folder.join(PROGRAM)))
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

#[cfg(all(test, target_arch = "x86_64"))]
mod tests {
    use super::*;

    #[test]
    fn the_project_manager_builds_and_passes_its_tests() {
        let folder = std::env::temp_dir().join(format!("noir-projects-{}", std::process::id()));
        let compiler = noir_rules::noira().unwrap();
        build(&compiler, &folder).unwrap();
        assert!(folder.join(PROGRAM).exists());

        // These two aren't part of `noir`. The second one works a hidden
        // window, which needs Windows with a screen and a release build of
        // `noir`. Without NOIR_WINDOW it only has to build.
        let manager = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../manager");
        for (name, system) in [("tests", std::env::consts::OS), ("check", "windows")] {
            let source = folder.join(format!("{name}.na"));
            fs::copy(manager.join(format!("{name}.na")), &source).unwrap();
            let program = folder.join(format!("{name}.exe"));
            run(Command::new(&compiler)
                .arg("build")
                .arg(source)
                .args(["--for", system, "--out"])
                .arg(program))
            .unwrap();
        }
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
            let noir = repo.join("target/release").join("noir.exe");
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
