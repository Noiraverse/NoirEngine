//! Builds the NoirEngine icon into noir.exe on Windows (MSVC toolchain),
//! packs the project manager, and records the commit noir was built from, for
//! kept exam results.

use std::env;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    let dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let ico = dir.join("../../assets/logo/noirengine.ico");
    println!("cargo:rerun-if-changed={}", ico.display());
    let git = dir.join("../../.git");
    for f in ["HEAD", "refs/heads", "packed-refs"] {
        println!("cargo:rerun-if-changed={}", git.join(f).display());
    }
    let commit = Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .current_dir(&dir)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();
    println!("cargo:rustc-env=NOIR_BUILD_COMMIT={commit}");
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    pack_manager(&dir.join("../../manager"), &out.join("manager.packed"));
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        return;
    }
    let (rc, res) = (out.join("noir.rc"), out.join("noir.res"));
    let ico = ico.display().to_string().replace('\\', "/");
    std::fs::write(&rc, format!("1 ICON \"{ico}\"\n")).unwrap();
    let Some(rc_exe) = find_rc() else {
        println!("cargo:warning=rc.exe not found, so noir.exe gets no icon");
        return;
    };
    let built = Command::new(rc_exe)
        .args(["/nologo", "/fo"])
        .arg(&res)
        .arg(&rc)
        .status()
        .is_ok_and(|s| s.success());
    if built {
        println!("cargo:rustc-link-arg-bins={}", res.display());
    } else {
        println!("cargo:warning=rc.exe failed, so noir.exe gets no icon");
    }
}

/// Packs what `noir projects` builds its window from into one file: for each
/// source its name, a zero, its length in 4 bytes and what is in it. Every
/// exported game carries that, and packed it has a quarter of the size.
fn pack_manager(manager: &Path, to: &Path) {
    println!("cargo:rerun-if-changed={}", manager.display());
    let mut names: Vec<String> = ["manager.na", "desk.na", "projects.na", "art.txt"]
        .map(String::from)
        .into();
    let noice = std::fs::read_dir(manager.join("libraries/noice")).unwrap();
    for file in noice {
        let name = file.unwrap().file_name().into_string().unwrap();
        names.push(format!("libraries/noice/{name}"));
    }
    names.sort();
    let mut packed = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
    for name in names {
        let bytes = std::fs::read(manager.join(&name)).unwrap();
        let length = u32::try_from(bytes.len()).unwrap().to_le_bytes();
        for part in [name.as_bytes(), &[0], &length, &bytes] {
            packed.write_all(part).unwrap();
        }
    }
    std::fs::write(to, packed.finish().unwrap()).unwrap();
}

// shortcut: looks on PATH and in the newest x64 Windows 10/11 SDK only; an
// install elsewhere just means no icon, so search more places if that bites.
fn find_rc() -> Option<PathBuf> {
    if Command::new("rc.exe").arg("/?").output().is_ok() {
        return Some("rc.exe".into());
    }
    let bin = PathBuf::from(env::var("ProgramFiles(x86)").ok()?).join("Windows Kits/10/bin");
    let mut found: Vec<PathBuf> = std::fs::read_dir(bin)
        .ok()?
        .flatten()
        .map(|e| e.path().join("x64/rc.exe"))
        .filter(|p| p.exists())
        .collect();
    found.sort();
    found.pop()
}
