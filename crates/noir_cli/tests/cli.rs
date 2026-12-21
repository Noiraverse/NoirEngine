//! Runs the real `noir` binary and checks its result file and exit codes.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("noir-cli-test-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn noir(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_noir"))
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap()
}

fn result(dir: &Path) -> String {
    fs::read_to_string(dir.join("noir-result.json")).unwrap()
}

#[test]
fn run_writes_pass_result_and_json_logs() {
    let dir = temp_dir("pass");
    let out = noir(
        &dir,
        &["run", "--headless", "--frames", "120", "--seed", "42"],
    );
    assert!(out.status.success());
    let stdout = String::from_utf8(out.stdout).unwrap();
    let hash = stdout.trim().strip_prefix("hash ").unwrap();

    let r = result(&dir);
    assert!(r.starts_with(
        "{\"status\":\"pass\",\"exit_code\":0,\"reason\":null,\"seed\":42,\"frames\":120,"
    ));
    assert!(r.contains(&format!("\"final_hash\":\"{hash}\"")));
    assert!(r.contains("{\"frame\":60,\"hash\":") && r.contains("{\"frame\":120,\"hash\":"));

    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(
        stderr.lines().all(|l| l.starts_with("{\"event\":")),
        "{stderr}"
    );
    assert!(stderr.contains("\"event\":\"start\",\"mode\":\"headless\",\"seed\":42"));
}

#[test]
fn record_then_replay_passes_and_tampered_replay_fails() {
    let dir = temp_dir("replay");
    fs::write(
        dir.join("script.txt"),
        "noir-replay 1\nseed 9\nframes 300\ninput 50 spawn\ninput 90 reverse\n",
    )
    .unwrap();
    let rec = noir(
        &dir,
        &[
            "run",
            "--headless",
            "--replay",
            "script.txt",
            "--record",
            "rec.txt",
        ],
    );
    assert!(
        rec.status.success(),
        "{}",
        String::from_utf8_lossy(&rec.stderr)
    );
    let recorded = fs::read_to_string(dir.join("rec.txt")).unwrap();
    assert_eq!(recorded.matches("checkpoint ").count(), 5);

    let again = noir(&dir, &["run", "--headless", "--replay", "rec.txt"]);
    assert!(again.status.success());
    assert_eq!(again.stdout, rec.stdout, "same final hash");

    fs::write(
        dir.join("bad.txt"),
        recorded.replace("input 90 reverse", "input 91 reverse"),
    )
    .unwrap();
    let bad = noir(&dir, &["run", "--headless", "--replay", "bad.txt"]);
    assert_eq!(bad.status.code(), Some(1));
    let r = result(&dir);
    assert!(r.contains("\"status\":\"fail\",\"exit_code\":1"));
    assert!(r.contains("replay diverged at frame 120"), "{r}");
    assert!(r.contains("last matching checkpoint was frame 60"), "{r}");
}

#[test]
fn bad_usage_still_writes_a_result_file() {
    let dir = temp_dir("usage");
    let out = noir(
        &dir,
        &[
            "run",
            "--headless",
            "--frames",
            "ten",
            "--result",
            "out.json",
            "--log",
            "log.jsonl",
        ],
    );
    assert_eq!(out.status.code(), Some(2));
    let r = fs::read_to_string(dir.join("out.json")).unwrap();
    assert!(r.contains("\"status\":\"fail\",\"exit_code\":2"));
    assert!(r.contains("non-negative integer"));
    let log = fs::read_to_string(dir.join("log.jsonl")).unwrap();
    assert!(log.contains("\"event\":\"end\""));
}

#[test]
fn unknown_action_is_rejected_with_the_valid_list() {
    let dir = temp_dir("action");
    fs::write(
        dir.join("s.txt"),
        "noir-replay 1\nseed 1\nframes 10\ninput 3 jump\n",
    )
    .unwrap();
    let out = noir(&dir, &["run", "--headless", "--replay", "s.txt"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(result(&dir).contains(
        "unknown action `jump` on frame 3. The sample understands: reverse, spawn, despawn."
    ));
}

/// Width and height from a PNG's IHDR chunk.
fn png_size(path: &Path) -> (u32, u32) {
    let b = fs::read(path).unwrap();
    assert_eq!(&b[..8], b"\x89PNG\r\n\x1a\n", "not a PNG");
    let be = |i: usize| u32::from_be_bytes(b[i..i + 4].try_into().unwrap());
    (be(16), be(20))
}

#[test]
fn headless_screenshots_are_written_and_listed() {
    let dir = temp_dir("shots");
    let out = noir(
        &dir,
        &[
            "run",
            "--headless",
            "--frames",
            "60",
            "--seed",
            "42",
            "--screenshot",
            "0:start.png",
            "--screenshot",
            "60:end.png",
        ],
    );
    let r = result(&dir);
    if out.status.code() == Some(3) {
        // No GPU on this machine (some CI runners): the error must say how to fix it.
        assert!(r.contains("WARP") && r.contains("lavapipe"), "{r}");
        eprintln!("skipped: no GPU adapter");
        return;
    }
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(png_size(&dir.join("start.png")), (640, 360));
    assert_eq!(png_size(&dir.join("end.png")), (640, 360));
    assert!(r.contains("\"screenshots\":[{\"frame\":0,\"path\":\"start.png\",\"width\":640,\"height\":360,\"pixel_hash\":\""));
    assert!(r.contains("{\"frame\":60,\"path\":\"end.png\""));
    // The hash only depends on the simulation, never on rendering.
    assert!(r.contains("\"frames\":60,"));
}

#[test]
fn screenshot_mistakes_fail_before_running() {
    let dir = temp_dir("badshot");
    let out = noir(
        &dir,
        &[
            "run",
            "--headless",
            "--frames",
            "10",
            "--screenshot",
            "11:a.png",
        ],
    );
    assert_eq!(out.status.code(), Some(2));
    assert!(result(&dir).contains("only 10 frames"));

    let out = noir(&dir, &["run", "--screenshot", "1:a.png"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(result(&dir).contains("only with `--headless`"));
    assert!(!dir.join("a.png").exists());
}
