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
        "unknown action `jump` on frame 3. This game understands: reverse, spawn, despawn."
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

mod control {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpStream;
    use std::process::{Child, Stdio};

    /// Starts `noir` with a control channel and returns it with its address.
    #[allow(
        clippy::zombie_processes,
        reason = "the caller waits on the returned child"
    )]
    fn start(dir: &Path, args: &[&str]) -> (Child, String) {
        let mut child = Command::new(env!("CARGO_BIN_EXE_noir"))
            .current_dir(dir)
            .args(args)
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut err = BufReader::new(child.stderr.take().unwrap());
        loop {
            let mut line = String::new();
            if err.read_line(&mut line).unwrap() == 0 {
                let _ = child.wait();
                panic!("noir exited before its control channel was ready");
            }
            if let Some(rest) = line.split("\"event\":\"control\",\"addr\":\"").nth(1) {
                let addr = rest.split('"').next().unwrap().to_string();
                std::thread::spawn(move || for _ in err.lines() {});
                return (child, addr);
            }
        }
    }

    struct Client(BufReader<TcpStream>, TcpStream);

    impl Client {
        fn new(addr: &str) -> Self {
            let s = TcpStream::connect(addr).unwrap();
            Client(BufReader::new(s.try_clone().unwrap()), s)
        }
        fn send(&mut self, req: &str) -> String {
            self.1.write_all(format!("{req}\n").as_bytes()).unwrap();
            let mut line = String::new();
            self.0.read_line(&mut line).unwrap();
            line
        }
    }

    #[test]
    fn the_quit_reply_always_arrives() {
        // TOOLS-4: the game could exit before its quit reply was written.
        let dir = temp_dir("quit_race");
        for i in 0..200 {
            let (mut child, addr) = start(&dir, &["run", "--headless", "--control", "127.0.0.1:0"]);
            let reply = Client::new(&addr).send(r#"{"cmd":"quit"}"#);
            assert!(reply.contains("\"ok\":true"), "quit {i}: {reply:?}");
            assert!(child.wait().unwrap().success());
        }
    }

    #[test]
    fn replies_come_back_at_once() {
        // On Linux a reply sent in two pieces took 40 ms, which made a bot that steps frame by frame crawl.
        let dir = temp_dir("quick_replies");
        let (mut child, addr) = start(&dir, &["run", "--headless", "--control", "127.0.0.1:0"]);
        let mut c = Client::new(&addr);
        let mut times: Vec<_> = (0..101)
            .map(|_| {
                let t = std::time::Instant::now();
                c.send(r#"{"cmd":"step","frames":1}"#);
                t.elapsed()
            })
            .collect();
        times.sort();
        assert!(times[50].as_millis() < 20, "half took over {:?}", times[50]);
        c.send(r#"{"cmd":"quit"}"#);
        assert!(child.wait().unwrap().success());
    }

    #[test]
    fn driving_a_game_matches_the_same_replay() {
        let dir = temp_dir("control");
        let (mut child, addr) = start(
            &dir,
            &[
                "run",
                "--headless",
                "--control",
                "127.0.0.1:0",
                "--seed",
                "42",
                "--record",
                "rec.txt",
            ],
        );
        let mut c = Client::new(&addr);
        assert!(
            c.send(r#"{"cmd":"step","frames":100}"#)
                .contains("\"frame\":100")
        );
        let pressed = c.send(r#"{"cmd":"press","key":"R"}"#);
        assert!(
            pressed.contains("\"action\":\"reverse\"") && pressed.contains("\"frame\":100"),
            "{pressed}"
        );
        let state = c.send(r#"{"cmd":"step","frames":200}"#);
        let hash = state.split("\"hash\":\"").nth(1).unwrap()[..16].to_string();
        assert!(c.send(r#"{"cmd":"bogus"}"#).contains("\"ok\":false"));
        assert!(c.send(r#"{"cmd":"quit"}"#).contains("\"quit\":true"));
        assert!(child.wait().unwrap().success());

        let rec = fs::read_to_string(dir.join("rec.txt")).unwrap();
        assert!(
            rec.contains("frames 300\n") && rec.contains("input 100 reverse\n"),
            "{rec}"
        );
        fs::write(
            dir.join("script.txt"),
            "noir-replay 1\nseed 42\nframes 300\ninput 100 reverse\n",
        )
        .unwrap();
        let out = noir(&dir, &["run", "--headless", "--replay", "script.txt"]);
        assert_eq!(
            String::from_utf8(out.stdout).unwrap().trim(),
            format!("hash {hash}")
        );
        assert!(
            noir(&dir, &["run", "--headless", "--replay", "rec.txt"])
                .status
                .success()
        );
    }

    #[test]
    fn control_refuses_non_loopback_addresses() {
        let dir = temp_dir("loopback");
        let out = noir(&dir, &["run", "--headless", "--control", "0.0.0.0:7777"]);
        assert_eq!(out.status.code(), Some(2));
        assert!(result(&dir).contains("not a loopback address"));
    }

    #[test]
    fn mcp_launches_steps_and_quits_a_game() {
        let dir = temp_dir("mcp");
        let mut mcp = Command::new(env!("CARGO_BIN_EXE_noir"))
            .current_dir(&dir)
            .arg("mcp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = mcp.stdin.take().unwrap();
        let mut output = BufReader::new(mcp.stdout.take().unwrap());
        let mut rpc = |msg: &str, expect_reply: bool| {
            writeln!(input, "{msg}").unwrap();
            let mut line = String::new();
            if expect_reply {
                output.read_line(&mut line).unwrap();
            }
            line
        };
        let init = rpc(
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"1"}}}"#,
            true,
        );
        assert!(
            init.contains("\"protocolVersion\":\"2025-06-18\""),
            "{init}"
        );
        rpc(
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            false,
        );
        assert!(
            rpc(r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#, true)
                .contains("noir_screenshot")
        );
        let call = |name: &str, args: &str| {
            format!(
                r#"{{"jsonrpc":"2.0","id":9,"method":"tools/call","params":{{"name":"{name}","arguments":{args}}}}}"#
            )
        };
        let launched = rpc(&call("noir_launch", r#"{"seed":42}"#), true);
        assert!(launched.contains("\"isError\":false"), "{launched}");
        let stepped = rpc(&call("noir_step", r#"{"frames":10}"#), true);
        assert!(stepped.contains(r#"\"frame\":10"#), "{stepped}");
        assert!(
            rpc(&call("noir_press", r#"{"key":"S"}"#), true).contains(r#"\"action\":\"spawn\""#)
        );
        let quit = rpc(&call("noir_quit", "{}"), true);
        assert!(quit.contains("game exited with code 0"), "{quit}");
        drop(input);
        assert!(mcp.wait().unwrap().success());
        assert!(result(&dir).contains("\"status\":\"pass\""));
    }
}

#[test]
fn new_makes_a_scene_that_runs_headless() {
    let dir = temp_dir("new");
    assert_eq!(noir(&dir, &["new", "demo"]).status.code(), Some(0));
    assert_eq!(
        noir(&dir, &["new", "demo"]).status.code(),
        Some(2),
        "never overwrites"
    );
    let a = noir(
        &dir,
        &["run", "--headless", "--scene", "demo", "--frames", "60"],
    );
    let b = noir(
        &dir,
        &[
            "run",
            "--headless",
            "--scene",
            "demo/main.scene",
            "--frames",
            "60",
        ],
    );
    assert_eq!(a.status.code(), Some(0));
    assert_eq!(a.stdout, b.stdout, "a folder means its main.scene");
    let manifest = fs::read_to_string(dir.join("demo/Cargo.toml")).unwrap();
    assert!(manifest.contains("name = \"demo\"") && manifest.contains("noir_cli = { path = "));
    assert!(
        manifest.contains("[workspace]"),
        "outside the engine a game is its own workspace"
    );
    assert!(
        fs::read_to_string(dir.join("demo/src/main.rs"))
            .unwrap()
            .contains("GameDef::new()")
    );
    assert_eq!(noir(&dir, &["new", "Bad Name"]).status.code(), Some(2));
    for name in ["build", "deps", "examples", "incremental"] {
        let out = noir(&dir, &["new", name]);
        assert_eq!(
            out.status.code(),
            Some(2),
            "Cargo can't build a game named {name}"
        );
        assert!(!dir.join(name).exists());
    }

    fs::write(dir.join("bad.scene"), "noir-scene 1\n[ball]\nPositon x=1\n").unwrap();
    let out = noir(&dir, &["run", "--headless", "--scene", "bad.scene"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(result(&dir).contains("line 3: unknown component `Positon`"));
}

#[test]
fn new_makes_a_game_in_noira_that_runs_headless() {
    let dir = temp_dir("new_noira");
    assert_eq!(
        noir(&dir, &["new", "demo", "--noira"]).status.code(),
        Some(0)
    );
    let mut files: Vec<_> = fs::read_dir(dir.join("demo"))
        .unwrap()
        .map(|f| f.unwrap().file_name().into_string().unwrap())
        .collect();
    files.sort();
    assert_eq!(files, [".gitignore", "main.na", "main.scene"]);
    let again = noir(&dir, &["new", "--noira", "demo"]);
    assert_eq!(again.status.code(), Some(2), "never overwrites");
    let out = noir(&dir, &["run", "--headless", "--scene", "demo"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert_eq!(noir(&dir, &["new", "x", "--rust"]).status.code(), Some(2));
    assert!(!dir.join("x").exists());
}

#[test]
fn scenes_with_bodies_fall_under_physics() {
    let dir = temp_dir("physics");
    fs::write(
        dir.join("drop.scene"),
        "noir-scene 1\n[crate]\nPosition x=160 y=20\nBody\nCollider w=10 h=10\nSprite w=10 h=10\n\n[floor]\nPosition x=160 y=175\nBody kind=fixed\nCollider w=320 h=10\n",
    )
    .unwrap();
    let out = noir(
        &dir,
        &[
            "run",
            "--headless",
            "--scene",
            "drop.scene",
            "--frames",
            "180",
            "--dump",
        ],
    );
    assert_eq!(out.status.code(), Some(0));
    let dump = String::from_utf8_lossy(&out.stdout);
    // Floor top is 170; the crate's center rests 5 above it.
    let y: f32 = dump
        .lines()
        .find(|l| l.contains("Position") && l.contains("x: 160.0"))
        .and_then(|l| l.split("y: ").nth(1))
        .and_then(|v| v.trim_end_matches(&[' ', '}'][..]).parse().ok())
        .unwrap_or_else(|| panic!("no crate position in:\n{dump}"));
    assert!((y - 165.0).abs() < 1.0, "crate rests at y={y}");
}

/// A whole round of `examples/coins`: every coin in both levels, and back to the first one. Windows and Linux both
/// have to get the same.
#[test]
fn coins_plays_as_recorded() {
    let dir = temp_dir("coins");
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let (game, played) = (
        format!("{root}/examples/coins"),
        format!("{root}/examples/coins/tests/win.replay"),
    );
    let out = noir(
        &dir,
        &[
            "run",
            "--headless",
            "--scene",
            &game,
            "--replay",
            &played,
            "--dump",
        ],
    );
    let dump = String::from_utf8_lossy(&out.stdout);
    assert_eq!(out.status.code(), Some(0), "{dump}");
    assert!(dump.contains("COINS 7"), "{dump}");
    assert!(dump.contains("now: \"main.scene\""), "{dump}");
}

/// A round of `examples/climb`: up on both lifts, down through the ledge, a pause, and up again to the star. Windows
/// and Linux both have to get the same.
#[test]
fn climb_plays_as_recorded() {
    let dir = temp_dir("climb");
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let (game, played) = (
        format!("{root}/examples/climb"),
        format!("{root}/examples/climb/tests/win.replay"),
    );
    let out = noir(
        &dir,
        &[
            "run",
            "--headless",
            "--scene",
            &game,
            "--replay",
            &played,
            "--dump",
        ],
    );
    let dump = String::from_utf8_lossy(&out.stdout);
    assert_eq!(out.status.code(), Some(0), "{dump}");
    assert!(dump.contains("STARS 1"), "{dump}");
    assert!(dump.contains("BEST 1"), "{dump}");
}

/// A round of `examples/shards`, where the 3D sensors do the work: all five shards, one of them by a jump, and then the
/// plate.
#[test]
fn shards_plays_as_recorded() {
    let dir = temp_dir("shards");
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let (game, played) = (
        format!("{root}/examples/shards"),
        format!("{root}/examples/shards/tests/win.replay"),
    );
    let out = noir(
        &dir,
        &[
            "run",
            "--headless",
            "--scene",
            &game,
            "--replay",
            &played,
            "--dump",
        ],
    );
    let dump = String::from_utf8_lossy(&out.stdout);
    assert_eq!(out.status.code(), Some(0), "{dump}");
    assert!(dump.contains("SHARDS 5"), "{dump}");
    assert!(dump.contains("Plate { finished: true }"), "{dump}");
}

/// `noir test` on the games with goals, and on a game whose replay misses its goal.
#[test]
fn test_says_which_replays_reach_their_goals() {
    let dir = temp_dir("goals");
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    for game in [
        "coins", "climb", "shards", "dig", "blocks", "towers", "sneak", "range", "crypt", "beacon",
        "story", "lantern", "slimes",
    ] {
        let out = noir(&dir, &["test", &format!("{root}/examples/{game}")]);
        let said = String::from_utf8_lossy(&out.stdout);
        assert_eq!(out.status.code(), Some(0), "{said}");
        assert!(said.contains("reached"), "{said}");
        let all = match game {
            "lantern" => 2,
            "slimes" | "beacon" => 3,
            _ => 1,
        };
        assert!(said.contains(&format!("{all} of {all} passed")), "{said}");
        assert!(!said.contains("differently"), "{said}");
    }

    let game = dir.join("game");
    fs::create_dir_all(game.join("tests")).unwrap();
    let scene = "noir-scene 1\n[box]\nPosition x=0\nVelocity x=60\n";
    fs::write(game.join("main.scene"), scene).unwrap();
    let test = |name: &str, lines: &str| {
        let replay = format!("noir-replay 1\nseed 0\nframes 60\n{lines}\n");
        fs::write(game.join("tests").join(name), replay).unwrap();
        let out = noir(&dir, &["test", "game"]);
        let said = String::from_utf8_lossy(&out.stdout).into_owned();
        (out.status.code(), said)
    };
    let out = noir(&dir, &["test", "game"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("--record"));
    // The checkpoint is wrong, and the goal counts more.
    let (code, said) = test("a.replay", "goal box.x > 59\ncheckpoint 60 1");
    assert_eq!(code, Some(0), "{said}");
    assert!(said.contains("plays differently"), "{said}");
    let (code, said) = test("b.replay", "goal box.x > 61");
    assert_eq!(code, Some(1), "{said}");
    assert!(said.contains("1 of 2 passed"), "{said}");
    assert!(
        said.contains("`box.x > 61` wasn't reached: it is `"),
        "{said}"
    );
    let (code, said) = test("b.replay", "checkpoint 60 1");
    assert_eq!(code, Some(1), "{said}");
    assert!(said.contains("Give it a `goal` line"), "{said}");

    // A recording keeps its goals, and says when they weren't reached.
    let record = |goal: &str| {
        let args = ["run", "--headless", "--scene", "game", "--frames", "60"];
        let more = ["--record", "r.replay", "--goal", goal];
        noir(&dir, &[&args[..], &more].concat())
    };
    assert_eq!(record("box.x > 61").status.code(), Some(1));
    assert_eq!(record("box.x > 59").status.code(), Some(0));
    let kept = fs::read_to_string(dir.join("r.replay")).unwrap();
    assert!(kept.contains("\ngoal box.x > 59\n"), "{kept}");
    let typo = record("box.Position.z > 59");
    assert_eq!(typo.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&typo.stderr).contains("Its fields are x, y."));
}

#[test]
fn exam_only_with_a_typo_fails() {
    // TOOLS-9: an --only prefix that matches nothing used to run nothing and exit 0.
    let dir = temp_dir("exam_typo");
    let out = noir(&dir, &["exam", "--only", "core.determinsm"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("no exam item starts with"));
}

/// A saved game at frame 300 with one moving ball.
const SAVE: &str = "noir-scene 1\nview 320 180\nclear #101018\nsave frame=300 seed=0 rng=1518907297157266991,13005396917011789751 slots=0 free=\n\n[ball]\nPosition x=300 y=0\nVelocity x=60 y=0\n";

#[test]
fn frames_count_from_a_saves_own_frame() {
    // CORE-3: replaying a recording of 120 frames ran 420 and still passed.
    let dir = temp_dir("save_frames");
    fs::write(dir.join("save.scene"), SAVE).unwrap();
    let run = |args: &str| {
        let args = format!("run --scene save.scene --headless {args}");
        noir(&dir, &args.split(' ').collect::<Vec<_>>())
    };
    let rec = run("--frames 120 --record r.txt");
    assert_eq!(rec.status.code(), Some(0));
    assert!(result(&dir).contains("\"frames\":420,"));
    let replay = run("--replay r.txt");
    assert_eq!(replay.status.code(), Some(0));
    assert_eq!(
        rec.stdout, replay.stdout,
        "the replay ends where it was recorded"
    );
    assert!(result(&dir).contains("\"frames\":420,"));

    // Frame 60 was before the save, so no such screenshot can be taken.
    let shot = run("--frames 120 --screenshot 60:a.png");
    assert_eq!(shot.status.code(), Some(2));
    assert!(result(&dir).contains("Use a frame from 300 to 420"));

    fs::write(dir.join("old.txt"), "noir-replay 1\nseed 0\nframes 100\n").unwrap();
    assert_eq!(run("--replay old.txt").status.code(), Some(2));
    assert!(result(&dir).contains("starts at frame 300"));
}

#[test]
fn a_bad_recording_path_fails_before_the_run() {
    // TOOLS-19: the whole run used to finish before the recording was lost.
    let dir = temp_dir("bad_record");
    let args = |p: &'static str| ["run", "--headless", "--frames", "60", "--record", p];
    let out = noir(&dir, &args("nodir/r.txt"));
    assert_eq!(out.status.code(), Some(2));
    let r = result(&dir);
    assert!(
        r.contains("cannot write recording") && r.contains("\"frames\":null"),
        "{r}"
    );

    // A run that fails must leave an earlier recording as it was.
    fs::write(dir.join("old.txt"), "keep me").unwrap();
    let mut bad = args("old.txt").to_vec();
    bad.extend(["--screenshot", "99:a.png"]);
    assert_eq!(noir(&dir, &bad).status.code(), Some(2));
    assert_eq!(fs::read_to_string(dir.join("old.txt")).unwrap(), "keep me");
}

#[test]
fn a_reader_that_stops_early_does_not_stop_the_result() {
    // TOOLS-8: `noir run --dump | head` ended in a panic and wrote no result.
    let dir = temp_dir("pipe");
    let mut child = Command::new(env!("CARGO_BIN_EXE_noir"))
        .current_dir(&dir)
        .args(["run", "--headless", "--frames", "600", "--dump"])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    drop(child.stdout.take());
    assert_eq!(child.wait().unwrap().code(), Some(0));
    assert!(result(&dir).starts_with("{\"status\":\"pass\""));
}

#[test]
fn a_noira_program_is_not_run_or_exported_as_a_game() {
    let dir = temp_dir("program");
    fs::create_dir(dir.join("tool")).unwrap();
    fs::write(dir.join("tool/main.na"), "fn main()\n  print(1)\n").unwrap();
    let says = |args: &[&str]| {
        let out = noir(&dir, args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        let text = String::from_utf8_lossy(&out.stderr).replace('\\', "/");
        assert!(
            text.contains("tool/main.na` is a program and not a game"),
            "{args:?}: {text}"
        );
    };
    says(&["run", "--headless", "--scene", "tool"]);
    says(&["run", "--headless", "--scene", "tool/main.na"]);
    says(&["export", "tool"]);
    says(&["export", "tool", "--web"]);
    fs::write(dir.join("tool/main.scene"), "noir-scene 1\n").unwrap();
    says(&["run", "--headless", "--scene", "tool"]);
    says(&["run", "--headless", "--scene", "tool/main.scene"]);
}

/// The blocks of a page in `docs/`.
fn blocks(page: &str) -> Vec<String> {
    let text = fs::read_to_string(docs().join(page)).unwrap();
    let text = text.replace("\r\n", "\n");
    let inside = text.split("```").skip(1).step_by(2);
    inside
        .map(|b| b.split_once('\n').unwrap().1.to_string())
        .collect()
}

fn docs() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs")
}

#[test]
fn the_whole_game_in_the_docs_plays() {
    let dir = temp_dir("docs-game");
    let blocks = blocks("noira.md");
    let starting = |with: &str| blocks.iter().find(|b| b.starts_with(with)).unwrap();
    fs::write(dir.join("main.scene"), starting("noir-scene 1")).unwrap();
    fs::write(dir.join("main.na"), starting("component Coin")).unwrap();
    let out = noir(&dir, &["check"]);
    let said = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(out.status.success() && said.contains("ok"), "{said}");
    // It ends, starts again with a key, catches something in the middle and ends again.
    fs::write(
        dir.join("lose.replay"),
        "noir-replay 1\nseed 1\nframes 20000\ninput 1 left\ninput 60 left:up\nwait over()\n\
         input 60 fire\ninput 62 fire:up\nwait lives.Counter.value == 3\nwait score.Counter.value == 0\n\
         input 1 right\ninput 50 right:up\nwait score.Counter.value == 1\nwait over()\ngoal over()\n",
    )
    .unwrap();
    let out = noir(&dir, &["test"]);
    let said = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(out.status.success(), "{said}");
}

#[test]
fn links_in_the_docs_lead_somewhere() {
    // As GitHub makes them from headings.
    let anchors = |text: &str| -> Vec<String> {
        let headings = text.lines().filter(|l| l.starts_with('#'));
        headings
            .map(|l| {
                let title = l.trim_start_matches('#').trim().to_lowercase();
                let kept = title
                    .chars()
                    .filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_'));
                kept.map(|c| if c == ' ' { '-' } else { c }).collect()
            })
            .collect()
    };
    let mut wrong = Vec::new();
    for page in fs::read_dir(docs()).unwrap() {
        let page = page.unwrap().path();
        if page.extension().is_none_or(|e| e != "md") {
            continue;
        }
        let text = fs::read_to_string(&page).unwrap();
        for link in text.split("](").skip(1).filter_map(|l| l.split(')').next()) {
            if link.contains("://") {
                continue;
            }
            let (file, anchor) = link.split_once('#').unwrap_or((link, ""));
            let to = match file {
                "" => page.clone(),
                f => docs().join(f),
            };
            let found = match anchor {
                "" => to.exists(),
                a => fs::read_to_string(&to).is_ok_and(|t| anchors(&t).iter().any(|h| h == a)),
            };
            if !found {
                wrong.push(format!("{}: {link}", page.display()));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Every file under `dir` with what is in it. Links are listed and not followed.
fn everything(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut out = Vec::new();
    for e in fs::read_dir(dir).unwrap() {
        let path = e.unwrap().path();
        let kind = fs::symlink_metadata(&path).unwrap().file_type();
        if kind.is_dir() {
            out.push((path.clone(), Vec::new()));
            out.extend(everything(&path));
        } else if kind.is_file() {
            out.push((path.clone(), fs::read(&path).unwrap()));
        } else {
            out.push((path, Vec::new()));
        }
    }
    out.sort();
    out
}

/// An export that would go over the game, or into what it copies, touches nothing.
#[test]
fn an_export_never_goes_over_the_game() {
    let dir = temp_dir("export-over");
    let write = |file: &str, text: &str| {
        let file = dir.join(file);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    };
    for game in ["all/game", "other"] {
        write(
            &format!("{game}/main.scene"),
            "noir-scene 1\n[a]\nPosition\n",
        );
        write(&format!("{game}/main.na"), "on tick\n  a.x += 1\n");
        write(&format!("{game}/saved.txt"), "noir-saved 1\n");
        write(&format!("{game}/bindings.txt"), "bind jump K\n");
        write(
            &format!("{game}/levels/1.scene"),
            "noir-scene 1\n[b]\nPosition\n",
        );
    }
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut places = vec![
        "all/game",
        "all/game/.",
        "all/game/levels/..",
        "all/game/new/..",
        "all/../all/game",
        "all/game/release",
        "all/game/levels/new/deep",
        "all/game/levels",
        "all/game/src",
        "all",
        "other",
    ];
    #[cfg(unix)]
    {
        let link = |to: &str, from: &str| {
            std::os::unix::fs::symlink(dir.join(to), dir.join(from)).unwrap();
        };
        fs::create_dir_all(dir.join("shared/inner")).unwrap();
        write("shared/a.txt", "a");
        link("all/game", "to-game");
        link("all/game/levels", "to-levels");
        link("all/game", "all/game/dist");
        link("shared", "all/game/pictures");
        fs::create_dir_all(dir.join("linked")).unwrap();
        link("all/game/levels", "linked/levels");
        places.extend([
            "linked",
            "to-game",
            "to-game/release",
            "to-levels/new",
            "all/game/dist",
            "all/game/dist/release",
            "shared",
            "shared/inner/new",
        ]);
    }
    let before = everything(&dir);
    for place in places {
        for platform in [None, Some("--web")] {
            let mut args = vec!["export", "all/game", "--out", place];
            args.extend(platform);
            let out = noir(&dir, &args);
            let said = String::from_utf8_lossy(&out.stderr);
            let after = everything(&dir);
            assert!(before == after, "`{place}` changed something: {said}");
            assert_eq!(out.status.code(), Some(2), "{place}: {said}");
            assert!(
                said.contains("Pick a folder outside the game"),
                "{place}: {said}"
            );
        }
    }
    // From inside the game, too.
    let out = noir(&dir.join("all/game"), &["export", ".", "--out", "."]);
    assert_eq!(out.status.code(), Some(2));
    assert!(before == everything(&dir));
}
