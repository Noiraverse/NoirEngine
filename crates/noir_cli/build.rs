//! Builds the NoirEngine icon into noir.exe on Windows (MSVC toolchain),
//! and records the commit noir was built from, for kept exam results.

use std::env;
use std::path::PathBuf;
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
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        return;
    }
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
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
