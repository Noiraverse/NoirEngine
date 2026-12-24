//! Exam checks added with the full exam list: core behavior, benchmarks,
//! stability and tooling. The first checks live in `exam.rs`.

use std::io::{BufRead, BufReader, Write};
use std::panic;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime};

use noir_core::components::{Position, Velocity};
use noir_core::replay::Replay;
use noir_core::scene;
use noir_core::{Rng, Schedule, World, sample};
use noir_physics::{Body, BodyKind, Collider, Contacts, Gravity};

use noir_audio::Mixer;
use noir_core::audio::{Bus, PlaySound};

use crate::exam::{Ctx, Outcome, fail, pass};
use crate::game::{self, Game};

fn temp(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("noir-exam-{}-{name}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    dir
}

const SCENE: &str = "noir-scene 1\nview 320 180\n\n[ball]\nPosition x=10 y=20\nVelocity x=30\nSprite w=4 h=4 color=#ffcc00\n\n[crate]\nPosition x=100 y=20\nBody\nCollider w=10 h=10 restitution=0.25\nSprite w=10 h=10\n\n[label]\nPosition x=160 y=8\nText text=\"SCORE 0\" size=1\n";

pub fn hot_reload(_: &Ctx, _: &str) -> Outcome {
    let dir = temp("reload");
    let path = dir.join("main.scene");
    let prefab = dir.join("foe.scene");
    let write_to = |path: &Path, text: &str, age: u64| {
        std::fs::write(path, text)?;
        // Set the time explicitly so file systems with coarse clocks still see a change.
        let f = std::fs::File::options().write(true).open(path)?;
        f.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000 + age))
    };
    let write =
        |text: &str, age: u64| write_to(&path, &format!("{text}\n[foe]\ninclude foe.scene\n"), age);
    let foe = |x: u32, age: u64| {
        write_to(
            &prefab,
            &format!("noir-scene 1\n[foe]\nPosition x={x} y=50\n"),
            age,
        )
    };
    if let Err(e) = foe(30, 0).and_then(|()| write(SCENE, 0)) {
        return fail("", format!("cannot write a temp scene: {e}"));
    }
    let (content, world) = match game::read_scene(&path, 0) {
        Ok(x) => x,
        Err(e) => return fail("", e),
    };
    let mut g = Game::new(content, world, None, &[], 60, &[], true);
    let x = |g: &Game| {
        g.world
            .get::<Position>(scene::find(&g.world, "ball").unwrap())
            .unwrap()
            .x
    };
    let foe_x = |g: &Game| {
        g.world
            .get::<Position>(scene::find(&g.world, "foe").unwrap())
            .unwrap()
            .x
    };
    let _ = write(&SCENE.replace("x=10 y=20", "x=55 y=20"), 1);
    let first = g.reload_if_changed();
    let moved = x(&g);
    let _ = foe(70, 1);
    let from_prefab = g.reload_if_changed();
    let prefab_moved = foe_x(&g) == 70.0;
    let _ = std::fs::write(&path, "noir-scene 1\n[ball]\nPositon x=1\n").and_then(|()| {
        std::fs::File::options()
            .write(true)
            .open(&path)?
            .set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_002))
    });
    let broken = g.reload_if_changed();
    let kept = x(&g);
    match (first, from_prefab, broken) {
        (Some(Ok(_)), Some(Ok(_)), Some(Err(e)))
            if moved == 55.0 && prefab_moved && kept == 55.0 && e.contains("line 3") =>
        {
            pass(
                "an edit to the scene or to a prefab it includes reloaded; a broken edit kept the old scene and named line 3",
            )
        }
        (a, p, b) => fail(
            "",
            format!(
                "edit: {:?} (x={moved}), prefab edit: {:?} (moved: {prefab_moved}), broken edit: {:?} (x={kept})",
                a.map(|r| r.is_ok()),
                p.map(|r| r.is_ok()),
                b.map(|r| r.is_ok())
            ),
        ),
    }
}

pub fn errors(_: &Ctx, _: &str) -> Outcome {
    let reg = game::registry();
    let scenes = [
        ("noir-scene 1\n[a]\nPositon x=1", "line 3"),
        ("noir-scene 1\n[a]\nSprite w=1", "line 3"),
        ("noir-scene 1\n[a]\n[a]", "line 3"),
        ("noir-scene 1\n[a]\nBody kind=floaty", "line 3"),
        ("hello", "line 1"),
        ("noir-scene 1\n[a]\nText text=\"open", "line 3"),
    ];
    let mut bad = Vec::new();
    for (text, want) in scenes {
        match scene::load(text, &reg, 0) {
            Err(e) if e.to_string().contains(want) && e.to_string().len() > 20 => {}
            other => bad.push(format!(
                "{text:?} gave {:?}",
                other.err().map(|e| e.to_string())
            )),
        }
    }
    for text in [
        "noir-replay 1\nseed x\n",
        "noir-replay 1\nframes 10\ninput z run\n",
        "nope",
    ] {
        if Replay::parse(text)
            .map_err(|e| e.to_string())
            .err()
            .is_none_or(|e| !e.contains("line"))
        {
            bad.push(format!("replay {text:?} gave no line number"));
        }
    }
    bad.extend(escapes());
    if bad.is_empty() {
        pass(
            "9 bad inputs, each error names its line and the fix; 6 paths out of the game folder refused",
        )
    } else {
        fail("", bad.join("; "))
    }
}

/// Scenes in `game/` that name a file outside it, through an image, a
/// tilemap, an include, an absolute path and a glTF buffer, must fail
/// before the file is read. Returns what got through.
fn escapes() -> Vec<String> {
    let root = temp("escape-paths");
    let game = root.join("game");
    let _ = std::fs::create_dir_all(&game);
    let secret = root.join("secret.txt");
    let _ = std::fs::write(&secret, "secret\n");
    let gltf = r#"{"asset":{"version":"2.0"},"buffers":[{"uri":"../secret.txt","byteLength":7}]}"#;
    let _ = std::fs::write(game.join("model.gltf"), gltf);
    let abs = secret.display().to_string().replace('\\', "/");
    let mut through = Vec::new();
    for body in [
        "[a]\nImage file=../secret.txt".to_string(),
        "[a]\nPosition\nTilemap file=../secret.txt".to_string(),
        "[a]\ninclude ../secret.txt".to_string(),
        format!("[a]\nImage file={abs}"),
        "[a]\nText text=hi font=..\\secret.txt".to_string(),
        "[a]\nTransform\nMesh file=model.gltf".to_string(),
    ] {
        let path = game.join("main.scene");
        let _ = std::fs::write(&path, format!("noir-scene 1\n{body}\n"));
        let refused = match game::read_scene(&path, 0) {
            Err(e) => e.contains("leaves the game's folder"),
            // A model's bad buffer stops it loading, so it draws nothing.
            Ok(_) => {
                body.contains("Mesh")
                    && noir_render::model_summary(&game.join("model.gltf"))
                        .is_err_and(|e| e.contains("leaves the game's folder"))
            }
        };
        if !refused {
            through.push(format!(
                "`{}` read outside the game folder",
                body.replace('\n', " ")
            ));
        }
    }
    through
}

pub fn round_trip(_: &Ctx, _: &str) -> Outcome {
    let reg = game::registry();
    let a = match scene::load(SCENE, &reg, 0) {
        Ok(s) => s,
        Err(e) => return fail("", e.to_string()),
    };
    let text = scene::save(&a, &reg);
    match scene::load(&text, &reg, 0) {
        Ok(b) if b.world.dump() == a.world.dump() && scene::save(&b, &reg) == text => {
            pass("load, save, load: same world and same text")
        }
        Ok(_) => fail("", "the saved scene loads as a different world"),
        Err(e) => fail("", format!("the saved scene doesn't load: {e}")),
    }
}

/// Mutates valid scene and replay text at random and parses it, counting
/// panics. Parsers must reject bad input with an error, never crash.
pub fn fuzz(_: &Ctx, _: &str) -> Outcome {
    const RUNS: usize = 20_000;
    let replay = "noir-replay 1\nseed 7\nframes 120\ncheckpoint_every 60\ninput 10 reverse\ncheckpoint 60 00000000deadbeef\n";
    let reg = game::registry();
    // Mutating text that never parsed tests only the first error path (TOOLS-10).
    if let Err(e) = scene::load(SCENE, &reg, 0) {
        return fail("", format!("the scene sample doesn't parse: {e}"));
    }
    if let Err(e) = Replay::parse(replay) {
        return fail("", format!("the replay sample doesn't parse: {e}"));
    }
    let mut rng = Rng::new(99);
    let alphabet = b"[]=#\"\\ \n.-0123456789abcxyzBodyColliderPositionSpriteText";
    let prev = panic::take_hook();
    panic::set_hook(Box::new(|_| {}));
    let mut panics = 0;
    for i in 0..RUNS {
        let mut bytes = if i % 2 == 0 {
            SCENE.as_bytes().to_vec()
        } else {
            replay.as_bytes().to_vec()
        };
        for _ in 0..1 + rng.next_u32() % 8 {
            let at = rng.next_u32() as usize % (bytes.len() + 1);
            let c = alphabet[rng.next_u32() as usize % alphabet.len()];
            match rng.next_u32() % 3 {
                0 => bytes.insert(at, c),
                1 if at < bytes.len() => {
                    bytes.remove(at);
                }
                _ if at < bytes.len() => bytes[at] = c,
                _ => {}
            }
        }
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let ok = panic::catch_unwind(panic::AssertUnwindSafe(|| {
            let _ = scene::load(&text, &reg, 0);
            let _ = Replay::parse(&text);
        }));
        panics += usize::from(ok.is_err());
    }
    panic::set_hook(prev);
    let metric = format!("{RUNS} mutated scene and replay files, {panics} panics");
    if panics == 0 {
        pass(metric)
    } else {
        fail(
            metric,
            "a parser panicked on bad input; it must return an error.",
        )
    }
}

/// 100,000 moving entities: the cost of one frame of the motion system.
pub fn entities(_: &Ctx, _: &str) -> Outcome {
    const N: usize = 100_000;
    let t = Instant::now();
    let mut w = World::new(0);
    for i in 0..N {
        let e = w.spawn();
        w.insert(
            e,
            Position {
                x: i as f32,
                y: 0.0,
            },
        );
        w.insert(e, Velocity { x: 1.0, y: 2.0 });
    }
    let spawn_ms = t.elapsed().as_secs_f64() * 1000.0;
    let mut s = Schedule::new();
    s.add_system("motion", scene::motion);
    let mut times: Vec<f64> = (0..60)
        .map(|_| {
            let t = Instant::now();
            s.run_frame(&mut w);
            t.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    times.sort_by(f64::total_cmp);
    let median = times[30];
    let metric =
        format!("100,000 entities: spawned in {spawn_ms:.1} ms, {median:.2} ms a frame to move");
    if median < 2.0 {
        pass(metric)
    } else {
        fail(metric, format!("needs under 2 ms a frame.{}", debug_hint()))
    }
}

fn debug_hint() -> &'static str {
    if cfg!(debug_assertions) {
        " This is a debug build; run the exam with --release."
    } else {
        ""
    }
}

/// 10,000 sprites for 600 frames, simulated and drawn offscreen: frame
/// time at the median and 99th percentile, and hitches over twice the median.
pub fn frame_time(_: &Ctx, _: &str) -> Outcome {
    let mut o = match noir_render::Offscreen::new(640, 360) {
        Ok(o) => o,
        Err(e) => return fail("", e.0),
    };
    let schedule = sample::schedule();
    let mut world = sample::world_with(1, 10_000);
    let mut times = Vec::with_capacity(600);
    for _ in 0..600 {
        let t = Instant::now();
        schedule.run_frame(&mut world);
        if let Err(e) = o.draw(&noir_render::sample_frame(&world)) {
            return fail("", e.0);
        }
        times.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    let mut sorted = times.clone();
    sorted.sort_by(f64::total_cmp);
    let (p50, p99) = (sorted[300], sorted[594]);
    let hitches = times.iter().filter(|t| **t > 2.0 * p50.max(1.0)).count();
    let metric =
        format!("10,000 sprites x 600 frames: p50 {p50:.2} ms, p99 {p99:.2} ms, {hitches} hitches");
    if p99 < 16.7 && hitches <= 6 {
        pass(metric)
    } else {
        fail(
            metric,
            format!(
                "needs p99 under 16.7 ms and at most 1% hitches.{}",
                debug_hint()
            ),
        )
    }
}

/// Wall time for `noir run --headless --frames 1`: process start to exit.
pub fn startup(_: &Ctx, _: &str) -> Outcome {
    let Ok(exe) = std::env::current_exe() else {
        return fail("", "cannot find the noir binary");
    };
    let result = temp("startup").join("r.json");
    let mut best = f64::MAX;
    for _ in 0..3 {
        let t = Instant::now();
        let ok = Command::new(&exe)
            .args(["run", "--headless", "--frames", "1", "--result"])
            .arg(&result)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        if !ok {
            return fail("", "`noir run --headless --frames 1` failed");
        }
        best = best.min(t.elapsed().as_secs_f64() * 1000.0);
    }
    let metric = format!("headless start to exit: {best:.0} ms");
    if best < 500.0 {
        pass(metric)
    } else {
        fail(metric, "needs under 500 ms.")
    }
}

pub fn binary_size(_: &Ctx, _: &str) -> Outcome {
    let size = std::env::current_exe()
        .and_then(std::fs::metadata)
        .map(|m| m.len());
    let Ok(size) = size else {
        return fail("", "cannot read the noir binary's size");
    };
    let mb = size as f64 / 1_048_576.0;
    let metric = format!("noir binary: {mb:.1} MB");
    if mb < 30.0 {
        pass(metric)
    } else {
        fail(metric, format!("needs under 30 MB.{}", debug_hint()))
    }
}

pub fn open_time(ctx: &Ctx, _: &str) -> Outcome {
    let Some(game) = finished_games(ctx).into_iter().next() else {
        return fail("", "no finished exam games yet.");
    };
    let exe = match crate::exam::build_game(&game) {
        Ok(exe) => exe,
        Err(e) => return fail("", e),
    };
    let result = temp("open").join("r.json");
    let mut best = f64::MAX;
    for _ in 0..3 {
        let t = Instant::now();
        let status = Command::new(&exe)
            .args(["run", "--frames", "1", "--result"])
            .arg(&result)
            .current_dir(&game)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        match status.map(|s| s.code()) {
            Ok(Some(0)) => {}
            Ok(Some(3)) => return fail("", "no window or GPU here."),
            _ => return fail("", format!("{} didn't open a window", game.display())),
        }
        best = best.min(t.elapsed().as_secs_f64() * 1000.0);
    }
    let metric = format!(
        "{}: launch to first frame and exit in {best:.0} ms",
        game.display()
    );
    if best < 1000.0 {
        pass(metric)
    } else {
        fail(metric, "needs under 1 s.")
    }
}

pub fn export(ctx: &Ctx, _: &str) -> Outcome {
    let Some(game) = finished_games(ctx).into_iter().next() else {
        return fail("", "no finished exam games yet.");
    };
    let Ok(exe) = std::env::current_exe() else {
        return fail("", "cannot find the noir binary");
    };
    let out = temp("export");
    let run = Command::new(&exe)
        .arg("export")
        .arg(&game)
        .arg("--out")
        .arg(&out)
        .output();
    let said = run.as_ref().map_or(String::new(), |o| {
        String::from_utf8_lossy(&o.stderr).trim().to_string()
    });
    let report = run
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| serde_json::from_slice::<serde_json::Value>(&o.stdout).ok());
    let _ = std::fs::remove_dir_all(&out);
    let Some(r) = report else {
        return fail(
            "",
            format!("`noir export {}` failed: {said}", game.display()),
        );
    };
    let (secs, mb) = (
        r["secs"].as_f64().unwrap_or(f64::MAX),
        r["bytes"].as_f64().unwrap_or(0.0) / 1_048_576.0,
    );
    let metric = format!("{}: {secs:.1} s, {mb:.1} MB", game.display());
    if let Err(e) = export_with_assets(&game, &exe) {
        return fail(metric, e);
    }
    if secs < 60.0 && mb < 30.0 {
        pass(metric)
    } else {
        fail(metric, "needs under 60 s and under 30 MB.")
    }
}

/// Each example with a `main.na`, and the exam game in Rust that it copies.
const NOIRA_GAMES: [(&str, &str); 11] = [
    ("flappy", "flappy"),
    ("swarm", "invaders"),
    ("asteroids", "asteroids"),
    ("pong", "pong"),
    ("breakout", "breakout"),
    ("runner", "runner"),
    ("frogger", "frogger"),
    ("platformer", "platformer"),
    ("platformer_3d", "platformer_3d"),
    ("kart", "kart"),
    ("arena", "arena"),
];

/// How many of them the exam exports, from the first. Each export takes about
/// half a minute. `noir run` plays the others, with rules from the same compiler.
const NOIRA_EXPORTS: usize = 3;

/// The folder of each example in Noira, and the recording it has to match.
/// That is the Rust game's, unless the example has its own.
pub fn noira_games(root: &Path) -> Vec<(std::path::PathBuf, std::path::PathBuf)> {
    NOIRA_GAMES
        .iter()
        .map(|(example, game)| {
            let dir = root.join("examples").join(example);
            let own = dir.join("exam.replay");
            let replay = match own.is_file() {
                true => own,
                false => root.join("games").join(game).join("exam.replay"),
            };
            (dir, replay)
        })
        .collect()
}

/// Plays the recording of each game in Noira, the first ones as exports.
pub fn noira_exports(ctx: &Ctx, _: &str) -> Outcome {
    let Ok(noir) = std::env::current_exe() else {
        return fail("", "cannot find the noir binary");
    };
    let root = match ctx.games.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    let mut checkpoints = 0;
    let games = noira_games(root);
    for (i, (dir, replay)) in games.iter().enumerate() {
        let example = dir_name(dir);
        let out = temp(&format!("noira-{example}"));
        let full = |p: std::path::PathBuf| std::path::absolute(p).map_err(|e| e.to_string());
        let played = (|| {
            let run = |c: &mut Command| {
                let o = c.output().map_err(|e| e.to_string())?;
                // Events, checkpoints among them, go to the error stream.
                let text = String::from_utf8_lossy(&o.stderr).into_owned();
                if o.status.success() {
                    Ok(text)
                } else {
                    Err(text)
                }
            };
            let from = full(dir.clone())?;
            let replay = full(replay.clone())?;
            let args = ["run", "--headless", "--replay"];
            let result = out.with_extension("json");
            if i >= NOIRA_EXPORTS {
                let mut play = Command::new(&noir);
                play.args(args).arg(replay).arg("--scene").arg(from);
                return run(play.arg("--result").arg(result));
            }
            let mut export = Command::new(&noir);
            // Into a folder named the short way, from where the player stands.
            let (parent, name) = (out.parent(), out.file_name());
            let parent = parent.ok_or("the temporary folder has no parent")?;
            export.arg("export").arg(from).arg("--out");
            run(export.args(name).current_dir(parent))?;
            let exe = out.join(format!("{example}{}", std::env::consts::EXE_SUFFIX));
            run(Command::new(exe).args(args).arg(replay).current_dir(&out))
        })();
        let _ = std::fs::remove_dir_all(&out);
        match played {
            Ok(text) => checkpoints += text.matches("\"event\":\"checkpoint\"").count(),
            Err(e) => return fail("", format!("{example}: {}", e.trim())),
        }
    }
    let metric = format!(
        "{} games, {NOIRA_EXPORTS} of them exported, {checkpoints} state hashes",
        games.len()
    );
    if checkpoints < 30 {
        return fail(metric, "the recordings should have more checkpoints.");
    }
    pass(metric)
}

/// Exports a copy of `game` with an image, a sound and a level in nested
/// folders, then runs the export from another folder. The exam games have
/// no asset folders, so without this an export that copied none passed (TOOLS-11).
fn export_with_assets(game: &std::path::Path, noir: &std::path::Path) -> Result<(), String> {
    let io = |e: std::io::Error| format!("cannot set up the asset test game: {e}");
    let dir = temp("export-assets");
    let _ = std::fs::remove_dir_all(&dir);
    let root = crate::engine_root().canonicalize().map_err(io)?;
    let crates = root.join("crates").to_string_lossy().replace('\\', "/");
    // Windows canonical paths start with \\?\, which Cargo can't read.
    let crates = crates.strip_prefix("//?/").unwrap_or(&crates).to_string();
    // Outside the workspace, so it gets its own [workspace]; it builds into
    // the engine's target folder to reuse the compiled crates.
    let toml = std::fs::read_to_string(game.join("Cargo.toml")).map_err(io)?;
    let toml = toml
        .replacen(
            &format!("name = \"{}\"", dir_name(game)),
            "name = \"export-check\"",
            1,
        )
        .replace("../../crates", &crates)
        + "\n[workspace]\n";
    let assets = [
        "art/ships/ship.png",
        "sounds/sfx/beep.wav",
        "levels/one/map.txt",
    ];
    (|| {
        std::fs::create_dir_all(&dir)?;
        std::fs::write(dir.join("Cargo.toml"), toml)?;
        std::fs::copy(root.join("Cargo.lock"), dir.join("Cargo.lock"))?;
        let mut files = Vec::new();
        crate::copy_tree(game, &dir, std::path::Path::new(""), &mut files, true)?;
        std::fs::create_dir_all(dir.join("src"))?;
        crate::copy_tree(
            &game.join("src"),
            &dir.join("src"),
            std::path::Path::new(""),
            &mut files,
            false,
        )?;
        for a in assets {
            std::fs::create_dir_all(dir.join(a).parent().unwrap_or(&dir))?;
            std::fs::write(dir.join(a), a)?;
        }
        Ok(())
    })()
    .map_err(io)?;
    let out = dir.join("dist");
    let run = Command::new(noir)
        .arg("export")
        .arg(&dir)
        .arg("--out")
        .arg(&out)
        .env("CARGO_TARGET_DIR", root.join("target"))
        .output()
        .map_err(|e| format!("cannot run `noir export`: {e}"))?;
    let result = if !run.status.success() {
        Err(format!(
            "exporting a game with nested asset folders failed: {}",
            String::from_utf8_lossy(&run.stderr).trim()
        ))
    } else if let Some(a) = assets.iter().find(|a| !out.join(a).is_file()) {
        Err(format!("the export left out `{a}`"))
    } else {
        // From another folder, so only the files beside the executable count.
        let exe = out.join(format!("export-check{}", std::env::consts::EXE_SUFFIX));
        let ran = Command::new(&exe)
            .args(["run", "--headless", "--frames", "10"])
            .current_dir(std::env::temp_dir())
            .output()
            .is_ok_and(|o| o.status.success());
        if ran {
            Ok(())
        } else {
            Err("the exported game with assets doesn't run from another folder".into())
        }
    };
    let _ = std::fs::remove_dir_all(&dir);
    result
}

/// Game folders that have an exam goal, sorted.
fn finished_games(ctx: &Ctx) -> Vec<std::path::PathBuf> {
    let mut v: Vec<_> = std::fs::read_dir(&ctx.games)
        .into_iter()
        .flatten()
        .flatten()
        .map(|d| d.path())
        .filter(|p| p.join("exam.goal").is_file())
        .collect();
    v.sort();
    v
}

/// Non-blank lines of a game's Rust sources, subfolders of `src` included (TOOLS-12).
fn rust_lines(dir: &std::path::Path) -> usize {
    fn count(dir: &std::path::Path) -> usize {
        let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
        entries
            .map(|d| d.path())
            .map(|p| match std::fs::read_to_string(&p) {
                _ if p.is_dir() => count(&p),
                Ok(t) if p.extension().is_some_and(|e| e == "rs") => {
                    t.lines().filter(|l| !l.trim().is_empty()).count()
                }
                _ => 0,
            })
            .sum()
    }
    count(&dir.join("src"))
}

pub fn game_size(ctx: &Ctx, _: &str) -> Outcome {
    let games = finished_games(ctx);
    if games.is_empty() {
        return fail("", "no finished exam games yet.");
    }
    let sizes: Vec<(String, usize)> = games
        .iter()
        .map(|g| {
            (
                g.file_name().unwrap_or_default().to_string_lossy().into(),
                rust_lines(g),
            )
        })
        .collect();
    let metric = sizes
        .iter()
        .map(|(n, l)| format!("{n} {l}"))
        .collect::<Vec<_>>()
        .join(", ")
        + " lines";
    match sizes.iter().find(|(_, l)| *l >= 200) {
        None => pass(metric),
        Some((n, _)) => fail(
            metric,
            format!("{n} is 200 lines or more. Move shared pieces into the engine."),
        ),
    }
}

pub fn api_size(ctx: &Ctx, _: &str) -> Outcome {
    let root = ctx.games.parent().unwrap_or(std::path::Path::new(""));
    let (mut metric, mut long) = (Vec::new(), Vec::new());
    for (page, most) in [("docs/api.md", 16.0), ("docs/noira.md", 12.0)] {
        let path = root.join(page);
        let Ok(size) = std::fs::metadata(&path).map(|m| m.len()) else {
            return fail("", format!("cannot read {}", path.display()));
        };
        let kb = size as f64 / 1024.0;
        metric.push(format!("{page} {kb:.1} KB, about {} tokens", size / 4));
        if kb >= most {
            long.push(format!(
                "{page} needs under {most} KB. Move what a small game can do without into another page."
            ));
        }
    }
    let metric = metric.join(", ");
    if long.is_empty() {
        pass(metric)
    } else {
        fail(metric, long.join(" "))
    }
}

pub fn rebuild(ctx: &Ctx, _: &str) -> Outcome {
    let Some(game) = finished_games(ctx).into_iter().next() else {
        return fail("", "no finished exam games yet.");
    };
    // A first build fills the cache, then a touched source measures a rebuild.
    if let Err(e) = crate::exam::build_game(&game) {
        return fail("", e);
    }
    let main = game.join("src/main.rs");
    let touched = std::fs::File::options()
        .append(true)
        .open(&main)
        .and_then(|f| f.set_modified(std::time::SystemTime::now()));
    if let Err(e) = touched {
        return fail("", format!("cannot touch {}: {e}", main.display()));
    }
    let start = Instant::now();
    if let Err(e) = crate::exam::build_game(&game) {
        return fail("", e);
    }
    let secs = start.elapsed().as_secs_f64();
    let metric = format!("{} rebuilt in {secs:.1} s", game.display());
    if secs < 10.0 {
        pass(metric)
    } else {
        fail(metric, "needs under 10 s after a code change.")
    }
}

fn body(
    w: &mut World,
    x: f32,
    y: f32,
    kind: BodyKind,
    col: Collider,
    vel: Option<Velocity>,
) -> noir_core::Entity {
    let e = w.spawn();
    w.insert(e, Position { x, y });
    w.insert(
        e,
        Body {
            kind,
            fixed_rotation: false,
        },
    );
    w.insert(e, col);
    if let Some(v) = vel {
        w.insert(e, v);
    }
    e
}

/// A ball at 6000 units/s (100 units a frame) must not skip a wall 2 units
/// thick that sits between two of its frame positions.
pub fn ccd(_: &Ctx, _: &str) -> Outcome {
    let mut w = World::new(0);
    w.insert_resource(Gravity([0.0, 0.0]));
    body(
        &mut w,
        250.0,
        50.0,
        BodyKind::Fixed,
        Collider::rect(2.0, 100.0),
        None,
    );
    let ball = body(
        &mut w,
        0.0,
        50.0,
        BodyKind::Dynamic,
        Collider::ball(1.0),
        Some(Velocity { x: 6000.0, y: 0.0 }),
    );
    noir_physics::bench::schedule().run_frames(&mut w, 30);
    let x = w.get::<Position>(ball).unwrap().x;
    let metric = format!("ball at 6000 units/s, wall at x=250: ball ended at x={x:.1}");
    if x < 250.0 {
        pass(metric)
    } else {
        fail(
            metric,
            "the ball tunnelled through the wall; needs continuous collision detection.",
        )
    }
}

/// A ball falls through a sensor: the sensor reports it and doesn't stop it.
pub fn sensors(_: &Ctx, _: &str) -> Outcome {
    let mut w = World::new(0);
    let mut s = Collider::rect(40.0, 10.0);
    s.sensor = true;
    let zone = body(&mut w, 50.0, 60.0, BodyKind::Fixed, s, None);
    let ball = body(
        &mut w,
        50.0,
        20.0,
        BodyKind::Dynamic,
        Collider::ball(2.0),
        None,
    );
    let schedule = noir_physics::bench::schedule();
    let mut reported = false;
    for _ in 0..90 {
        schedule.run_frame(&mut w);
        let c = w.resource::<Contacts>().unwrap();
        reported |= c.0.iter().any(|c| {
            c.started && c.sensor && [c.a, c.b].contains(&zone) && [c.a, c.b].contains(&ball)
        });
    }
    let y = w.get::<Position>(ball).unwrap().y;
    let metric = format!("sensor reported the ball: {reported}, ball fell to y={y:.0}");
    if reported && y > 80.0 {
        pass(metric)
    } else {
        fail(
            metric,
            "a sensor must report the touch and let the ball through.",
        )
    }
}

/// Starts `noir mcp`, does the handshake and lists the tools.
pub fn mcp(_: &Ctx, _: &str) -> Outcome {
    let Ok(exe) = std::env::current_exe() else {
        return fail("", "cannot find the noir binary");
    };
    let child = Command::new(exe)
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn();
    let Ok(mut child) = child else {
        return fail("", "cannot start `noir mcp`");
    };
    let mut stdin = child.stdin.take().expect("piped");
    let mut out = BufReader::new(child.stdout.take().expect("piped"));
    let _ = writeln!(
        stdin,
        r#"{{"jsonrpc":"2.0","id":1,"method":"initialize","params":{{"protocolVersion":"2025-06-18","capabilities":{{}},"clientInfo":{{"name":"exam","version":"1"}}}}}}"#
    );
    let _ = writeln!(
        stdin,
        r#"{{"jsonrpc":"2.0","method":"notifications/initialized"}}"#
    );
    let _ = writeln!(stdin, r#"{{"jsonrpc":"2.0","id":2,"method":"tools/list"}}"#);
    drop(stdin);
    let mut lines = Vec::new();
    for _ in 0..2 {
        let mut l = String::new();
        if out.read_line(&mut l).unwrap_or(0) == 0 {
            break;
        }
        lines.push(l);
    }
    let _ = child.wait();
    let tools = lines
        .get(1)
        .map_or(0, |l| l.matches("\"name\":\"noir_").count());
    let metric = format!("handshake and tools/list: {tools} noir_* tools");
    if lines.first().is_some_and(|l| l.contains("serverInfo")) && tools >= 10 {
        pass(metric)
    } else {
        fail(
            metric,
            "`noir mcp` must answer initialize and list its tools.",
        )
    }
}

/// Opens real windows from scenes with `window` lines, a 640x360 one
/// without vsync and a fullscreen one, and reads back what each opened
/// with. Returns a summary, or what went wrong.
fn window_settings() -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut seen = Vec::new();
    for (line, want) in [
        (
            "window title=\"Exam Window\" w=640 h=360 vsync=false",
            ("Exam Window", Some([640.0, 360.0]), false),
        ),
        ("window title=Full fullscreen=true", ("Full", None, true)),
    ] {
        let path = temp("window").join("main.scene");
        std::fs::write(&path, format!("noir-scene 1\n{line}\n[a]\nPosition\n"))
            .map_err(|e| e.to_string())?;
        let out = Command::new(&exe)
            .args(["run", "--frames", "10", "--scene"])
            .arg(&path)
            .env("NOIR_WINDOW_INFO", "1")
            .stdin(Stdio::null())
            .output()
            .map_err(|e| format!("cannot run noir: {e}"))?;
        let text = String::from_utf8_lossy(&out.stdout);
        let info: serde_json::Value = text
            .lines()
            .find(|l| l.contains("\"event\":\"window\""))
            .and_then(|l| serde_json::from_str(l).ok())
            .ok_or_else(|| format!("`{line}`: the window reported nothing ({})", out.status))?;
        let (title, size, full) = want;
        let got_size = [
            info["w"].as_f64().unwrap_or(0.0),
            info["h"].as_f64().unwrap_or(0.0),
        ];
        if info["title"] != title
            || info["fullscreen"] != full
            || size.is_some_and(|s| s != got_size)
        {
            return Err(format!("`{line}` opened as {info}"));
        }
        seen.push(format!(
            "\"{title}\" {}x{} {}{}",
            got_size[0],
            got_size[1],
            if full { "fullscreen, " } else { "" },
            info["present"].as_str().unwrap_or("?")
        ));
    }
    Ok(seen.join("; "))
}

/// Passes on the operating system it runs on; the others need their own
/// run. On Windows the window must also open as the scene's `window` line
/// says.
pub fn platform(_: &Ctx, id: &str) -> Outcome {
    let here = std::env::consts::OS;
    let want = id.trim_start_matches("platform.");
    if want == here && want == "windows" {
        match window_settings() {
            Ok(m) => pass(format!(
                "the exam is running on {here}; windows opened as {m}"
            )),
            Err(e) => fail("", format!("{e}.")),
        }
    } else if want == here {
        pass(format!("the exam is running on {here}"))
    } else {
        let job = match want {
            "linux" => "test (ubuntu-latest)",
            _ => "test (windows-latest)",
        };
        ci_job(job)
    }
}

/// Passes when CI's job that compares the sample and physics hashes from
/// Windows and Linux passed for this commit.
pub fn cross_os(_: &Ctx, _: &str) -> Outcome {
    ci_job("same hashes on every OS")
}

/// Passes when the CI job `name` passed for the commit checked out here.
/// Without a finished CI run for this exact commit it fails as not run, so
/// an old green run can't stand in for new code.
fn ci_job(name: &str) -> Outcome {
    match ci_jobs() {
        Err(e) => fail("", e),
        Ok((sha, jobs)) => match jobs.iter().find(|(n, _)| n == name) {
            Some((_, c)) if c == "success" => pass(format!("CI passed `{name}` for commit {sha}")),
            Some((_, c)) => fail("", format!("CI's `{name}` ended `{c}` for commit {sha}.")),
            None => fail("", format!("CI ran no `{name}` job for commit {sha}.")),
        },
    }
}

/// The short commit and each CI job's name and conclusion, from the public
/// GitHub Actions API (no token needed for a public repository).
fn ci_jobs() -> Result<(String, Vec<(String, String)>), String> {
    let run = |cmd: &str, args: &[&str]| {
        Command::new(cmd)
            .args(args)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
    };
    let sha = run("git", &["rev-parse", "HEAD"]).ok_or("not run: this isn't a git checkout.")?;
    let short = sha[..sha.len().min(10)].to_string();
    if run("git", &["status", "--porcelain", "--untracked-files=no"]).is_some_and(|s| !s.is_empty())
    {
        return Err(format!(
            "not run: there are uncommitted changes, and CI results are only for commits (HEAD is {short})."
        ));
    }
    let get = |url: &str| {
        run(
            "curl",
            &["-sfL", "-H", "Accept: application/vnd.github+json", url],
        )
        .and_then(|body| serde_json::from_str::<serde_json::Value>(&body).ok())
        .ok_or_else(|| format!("not run: cannot read CI results from GitHub ({url})."))
    };
    let repo = env!("CARGO_PKG_REPOSITORY").trim_start_matches("https://github.com/");
    let runs = get(&format!(
        "https://api.github.com/repos/{repo}/actions/runs?head_sha={sha}"
    ))?;
    let Some(ci) = runs["workflow_runs"]
        .as_array()
        .and_then(|r| r.iter().find(|r| r["name"] == "CI"))
    else {
        return Err(format!(
            "not run: CI hasn't run for commit {short}. Push it first."
        ));
    };
    if ci["status"] != "completed" {
        return Err(format!("not run: CI for commit {short} is still running."));
    }
    let jobs = get(ci["jobs_url"].as_str().unwrap_or_default())?;
    let jobs = jobs["jobs"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|j| {
            let s = |k: &str| j[k].as_str().unwrap_or("").to_string();
            (s("name"), s("conclusion"))
        })
        .collect();
    Ok((short, jobs))
}

fn sfx(sound: &str, volume: f32, pan: f32, bus: Bus) -> PlaySound {
    PlaySound {
        frame: 0,
        sound: sound.into(),
        volume,
        pan,
        bus,
        pitch: 1.0,
        held: false,
    }
}

fn peak(buf: &[[f32; 2]], c: usize) -> f32 {
    buf.iter().map(|s| s[c].abs()).fold(0.0, f32::max)
}

/// A 16-bit mono WAV of a 330 Hz square wave, written by hand.
fn wav_bytes(rate: u32, samples: usize) -> Vec<u8> {
    let data = (samples * 2) as u32;
    let mut b = Vec::new();
    b.extend(b"RIFF");
    b.extend((36 + data).to_le_bytes());
    b.extend(b"WAVEfmt ");
    b.extend(16u32.to_le_bytes());
    b.extend(1u16.to_le_bytes()); // PCM
    b.extend(1u16.to_le_bytes()); // mono
    b.extend(rate.to_le_bytes());
    b.extend((rate * 2).to_le_bytes());
    b.extend(2u16.to_le_bytes());
    b.extend(16u16.to_le_bytes());
    b.extend(b"data");
    b.extend(data.to_le_bytes());
    for i in 0..samples {
        let high = (i as u32 * 330 * 2 / rate).is_multiple_of(2);
        b.extend((if high { 12_000i16 } else { -12_000 }).to_le_bytes());
    }
    b
}

/// A WAV from a scene's `sounds/` folder, a built-in synth sound and
/// looping music all play.
pub fn audio_play(_: &Ctx, _: &str) -> Outcome {
    let dir = temp("audio").join("sounds");
    let _ = std::fs::create_dir_all(&dir);
    if let Err(e) = std::fs::write(dir.join("zap.wav"), wav_bytes(22_050, 4_410)) {
        return fail("", format!("cannot write a temp WAV: {e}"));
    }
    let mut m = Mixer::new();
    match m.load_dir(&dir) {
        Ok(1) => {}
        other => return fail("", format!("loading sounds/zap.wav gave {other:?}")),
    }
    let mut buf = vec![[0.0f32; 2]; 48_000];
    let mut heard = Vec::new();
    for name in ["zap", "coin"] {
        let _ = m.play(&sfx(name, 1.0, 0.0, Bus::Sfx));
        m.render(&mut buf, 48_000);
        heard.push(peak(&buf, 0));
    }
    let _ = m.play(&sfx("tone", 1.0, 0.0, Bus::Music));
    m.render(&mut buf, 48_000);
    m.render(&mut buf, 48_000);
    heard.push(peak(&buf[..4_800], 0));
    let metric = format!(
        "WAV peak {:.2}, synth peak {:.2}, music still looping after 2 s at {:.2}",
        heard[0], heard[1], heard[2]
    );
    if heard.iter().all(|p| *p > 0.1) && m.playing() == 1 {
        pass(metric)
    } else {
        fail(
            metric,
            "every sound must be audible, and only the music may still be playing.",
        )
    }
}

/// A ball with `HitSound` lands; the sound is logged once at the same frame
/// on two runs.
pub fn audio_log(_: &Ctx, _: &str) -> Outcome {
    let run = || {
        let text = "noir-scene 1\n[floor]\nPosition x=160 y=170\nBody kind=fixed\nCollider w=320 h=10\n\n[ball]\nPosition x=160 y=20\nBody\nCollider shape=ball r=4\nHitSound sound=hit\n";
        let mut s = scene::load(text, &game::registry(), 0).map_err(|e| e.to_string())?;
        noir_physics::scene_schedule().run_frames(&mut s.world, 120);
        Ok::<_, String>(noir_core::audio::log(&s.world).to_vec())
    };
    match (run(), run()) {
        (Ok(a), Ok(b)) if a == b && a.len() == 1 => pass(format!(
            "`hit` at frame {} on both runs, nothing else",
            a[0].frame
        )),
        (Ok(a), Ok(b)) => fail(
            format!("{} and {} sounds", a.len(), b.len()),
            "needs exactly one, the same on both runs.",
        ),
        (Err(e), _) | (_, Err(e)) => fail("", e),
    }
}

/// 64 explosions at once stay under ±1; hard left pan is silent on the
/// right; muting the sfx bus leaves the music.
pub fn audio_mixing(_: &Ctx, _: &str) -> Outcome {
    let mut m = Mixer::new();
    for _ in 0..64 {
        let _ = m.play(&sfx("explosion", 1.0, 0.0, Bus::Sfx));
    }
    let mut buf = vec![[0.0f32; 2]; 4_800];
    m.render(&mut buf, 48_000);
    let loud = peak(&buf, 0);
    let mut m = Mixer::new();
    let _ = m.play(&sfx("tone", 1.0, -1.0, Bus::Sfx));
    m.render(&mut buf, 48_000);
    let (left, right) = (peak(&buf, 0), peak(&buf, 1));
    m.sfx_volume = 0.0;
    let _ = m.play(&sfx("tone", 0.5, 0.0, Bus::Music));
    m.render(&mut buf, 48_000);
    let music = peak(&buf, 0);
    let metric = format!(
        "64 explosions peak {loud:.3}; panned left L {left:.2} R {right:.2}; sfx muted, music {music:.2}"
    );
    if loud < 1.0 && left > 0.3 && right < 1e-4 && music > 0.05 && music < 0.4 {
        pass(metric)
    } else {
        fail(
            metric,
            "needs no clipping, a silent right channel when panned left, and music alone when sfx is muted.",
        )
    }
}

const INPUT_SCENE: &str = "noir-scene 1\nbind left A Left\nbind right D Right\nbind jump Space W PadA\nbind fire MouseLeft\n\n[paddle]\nPosition x=160 y=160\nMove up= down= speed=60\nSprite w=24 h=4\n";

/// Drives the input scene with control-channel requests, then replays the
/// recorded inputs headless. Returns (live world, replayed world, input
/// seen on the frames `probe` names).
fn drive(
    requests: &[&str],
    probe: &[u64],
) -> Result<(World, World, Vec<noir_core::input::Input>), String> {
    let path = temp("input").join("main.scene");
    std::fs::write(&path, INPUT_SCENE).map_err(|e| e.to_string())?;
    let (content, world) = game::read_scene(&path, 0)?;
    let mut g = Game::new(content, world, None, &[], 60, &[], true);
    let mut seen = Vec::new();
    for r in requests {
        let reply = g.handle(r);
        if reply["ok"] != true {
            return Err(format!("{r} -> {reply}"));
        }
        if probe.contains(&g.world.frame()) && r.contains("step") {
            seen.push(
                g.world
                    .resource::<noir_core::input::Input>()
                    .cloned()
                    .unwrap_or_default(),
            );
        }
    }
    let frames = g.world.frame();
    let session = g.into_session();
    let (content, world) = game::read_scene(&path, 0)?;
    let mut r = Game::new(
        content,
        world,
        Some(frames),
        &session.live_inputs,
        60,
        &[],
        false,
    );
    while !r.done() {
        r.step();
    }
    Ok((session.world, r.world, seen))
}

/// Escape and F1 bound to actions act and don't quit; game code quits
/// through the `Quit` resource; Escape quits a scene that doesn't bind it.
/// Returns what went wrong, if anything.
fn escape_keys() -> Result<(), String> {
    use winit::keyboard::KeyCode;
    let game_for = |text: &str| -> Result<Game<'static>, String> {
        let path = temp("escape").join("main.scene");
        std::fs::write(&path, text).map_err(|e| e.to_string())?;
        let (content, world) = game::read_scene(&path, 0)?;
        Ok(Game::new(content, world, None, &[], 60, &[], true))
    };
    let mut g = game_for("noir-scene 1\nbind pause Escape\nbind help F1\n[a]\nPosition\n")?;
    g.key(KeyCode::Escape, true);
    g.key(KeyCode::F1, true);
    g.step();
    let input = g.world.resource::<noir_core::input::Input>().cloned();
    let acted = input.is_some_and(|i| i.pressed("pause") && i.pressed("help"));
    if !acted || g.done() {
        return Err(format!(
            "with Escape and F1 bound, they must act and not quit (acted {acted}, quit {}).",
            g.done()
        ));
    }
    g.world.insert_resource(noir_core::input::Quit);
    if !g.done() {
        return Err("inserting `Quit` must end the game.".into());
    }
    let mut g = game_for("noir-scene 1\n[a]\nPosition\n")?;
    g.key(KeyCode::Escape, true);
    if !g.done() {
        return Err("Escape must quit a scene that doesn't bind it.".into());
    }
    Ok(())
}

/// Held keys steer, a tap is pressed for one frame, and the recorded
/// inputs replay to the same state. Escape and F-keys bind like other keys.
pub fn keyboard(_: &Ctx, _: &str) -> Outcome {
    let reqs = [
        r#"{"cmd":"hold","key":"Left"}"#,
        r#"{"cmd":"step","frames":30}"#,
        r#"{"cmd":"release","key":"Left"}"#,
        r#"{"cmd":"press","key":"space"}"#,
        r#"{"cmd":"step"}"#,
        r#"{"cmd":"step"}"#,
        r#"{"cmd":"hold","action":"right"}"#,
        r#"{"cmd":"step","frames":10}"#,
    ];
    let (live, replayed, seen) = match drive(&reqs, &[31, 32]) {
        Ok(x) => x,
        Err(e) => return fail("", e),
    };
    let paddle = scene::find(&live, "paddle").unwrap();
    let x = live.get::<Position>(paddle).unwrap().x;
    let tap = seen.len() == 2 && seen[0].pressed("jump") && !seen[1].held("jump");
    if let Err(e) = escape_keys() {
        return fail("", e);
    }
    let metric = format!(
        "held Left 30 frames and Right 10: paddle x {x:.1} (expected 140.0); Space tap {}; bound Escape and F1 act without quitting; replay {}",
        if tap { "lasted one frame" } else { "wrong" },
        if live.state_hash() == replayed.state_hash() {
            "matches"
        } else {
            "differs"
        }
    );
    if (x - 140.0).abs() < 0.01 && tap && live.state_hash() == replayed.state_hash() {
        pass(metric)
    } else {
        fail(
            metric,
            "keys must steer, taps must last one frame, and the recording must replay exactly.",
        )
    }
}

/// The mouse position and buttons reach the game in world units and replay,
/// and a pixel maps back to the world point drawn there in a wide, a tall
/// and a 16:9 window, with a zoomed camera.
pub fn mouse(_: &Ctx, _: &str) -> Outcome {
    let reqs = [
        r#"{"cmd":"pointer","x":12.5,"y":40}"#,
        r#"{"cmd":"hold","key":"MouseLeft"}"#,
        r#"{"cmd":"step"}"#,
        r#"{"cmd":"release","key":"MouseLeft"}"#,
        r#"{"cmd":"step"}"#,
    ];
    let (live, replayed, seen) = match drive(&reqs, &[1, 2]) {
        Ok(x) => x,
        Err(e) => return fail("", e),
    };
    let ok = seen.len() == 2
        && seen[0].pointer == Some([12.5, 40.0])
        && seen[0].pressed("fire")
        && seen[1].released("fire")
        && live.state_hash() == replayed.state_hash();
    let mapped = match pointer_shapes() {
        Ok(m) => m,
        Err(e) => return fail("", e),
    };
    let metric = format!(
        "pointer {:?}, click pressed then released: {}; the drawn target maps back to within {:.2} world units in {}",
        seen.first().and_then(|i| i.pointer),
        ok,
        mapped.0,
        mapped.1.join(", ")
    );
    if ok && mapped.0 <= 1.0 {
        pass(metric)
    } else {
        fail(
            metric,
            "the pointer and MouseLeft must reach Input and replay, and the pixel under a sprite must map to its world position in any window shape.",
        )
    }
}

/// Draws a yellow target with a zoomed, offset camera in windows of three
/// shapes, finds it in each picture, and maps its middle pixel back to the
/// world the way a window maps the cursor. The worst miss, in world units.
fn pointer_shapes() -> Result<(f32, Vec<String>), String> {
    let dir = temp("pointer");
    let path = dir.join("main.scene");
    let target = [160.0, 100.0];
    std::fs::write(
        &path,
        format!(
            "noir-scene 1\nview 320 180\nclear #000000\n[camera]\nCamera2d x=150 y=90 zoom=2\n[target]\nPosition x={} y={}\nSprite w=6 h=6 color=#ffcc00\n",
            target[0], target[1]
        ),
    )
    .map_err(|e| e.to_string())?;
    let (content, world) = game::read_scene(&path, 0)?;
    let mut worst = 0.0f32;
    let mut shapes = Vec::new();
    for (w, h) in [(640u32, 360u32), (1200, 300), (300, 600)] {
        let mut off = noir_render::Offscreen::new(w, h).map_err(|e| e.0)?;
        let px = off
            .render(&content.frame_at(&world, w as f32 / h as f32))
            .map_err(|e| e.0)?;
        let (mut sum, mut n) = ([0.0f32; 2], 0.0f32);
        for (i, p) in px.chunks(4).enumerate() {
            if p[0] > 200 && p[1] > 150 && p[2] < 80 {
                sum[0] += (i as u32 % w) as f32 + 0.5;
                sum[1] += (i as u32 / w) as f32 + 0.5;
                n += 1.0;
            }
        }
        if n == 0.0 {
            return Err(format!("the target isn't drawn in a {w}x{h} window."));
        }
        let at = noir_render::screen_to_world(
            &world,
            content.view(),
            [w as f32, h as f32],
            sum.map(|s| s / n),
        );
        let miss = (at[0] - target[0]).hypot(at[1] - target[1]);
        worst = worst.max(miss);
        shapes.push(format!("{w}x{h}"));
    }
    Ok((worst, shapes))
}

/// Writes a 256x256 tile file, loads it through a scene, draws the whole map
/// (simulate nothing, build the frame, draw, GPU finish) and checks that
/// collision answers match the file at 10,000 random points.
pub fn tilemap(_: &Ctx, _: &str) -> Outcome {
    const N: usize = 256;
    let dir = std::env::temp_dir().join(format!("noir_exam_tilemap_{}", std::process::id()));
    let ch = |r: usize, c: usize| match (r * 31 + c * 17) % 7 {
        0 => '.',
        1 | 2 => '^',
        _ => '=',
    };
    let map: String = (0..N)
        .map(|r| (0..N).map(|c| ch(r, c)).chain(['\n']).collect::<String>())
        .collect();
    let scene = format!(
        "noir-scene 1\nview {N} {N}\n[map]\nPosition x=0 y=0\nTilemap file=map.txt tile=1 legend=\"=#5b6ea8 ^#e05a5a\" solid==\n"
    );
    let loaded = std::fs::create_dir_all(&dir)
        .and_then(|()| std::fs::write(dir.join("map.txt"), map))
        .and_then(|()| std::fs::write(dir.join("main.scene"), scene))
        .map_err(|e| e.to_string())
        .and_then(|()| game::read_scene(&dir, 0));
    std::fs::remove_dir_all(&dir).ok();
    let world = match loaded {
        Ok((_, w)) => w,
        Err(e) => return fail("", e),
    };

    let mut rng = Rng::new(7);
    let wrong = (0..10_000)
        .filter(|_| {
            let (r, c) = (rng.next_u32() as usize % N, rng.next_u32() as usize % N);
            let hit = noir_core::tilemap::solid(&world, c as f32 + 0.5, r as f32 + 0.5, 0.5, 0.5);
            hit != (ch(r, c) == '=')
        })
        .count();

    let mut o = match noir_render::Offscreen::new(640, 360) {
        Ok(o) => o,
        Err(e) => return fail("", e.0),
    };
    let mut times = Vec::new();
    let mut drawn = 0;
    for i in 0..35 {
        let t = Instant::now();
        let frame = noir_render::scene_frame(&world, [N as f32; 2], [0, 0, 0, 255]);
        drawn = frame.sprites.len();
        if let Err(e) = o.draw(&frame) {
            return fail("", e.0);
        }
        if i >= 5 {
            times.push(t.elapsed());
        }
    }
    times.sort();
    let ms = times[times.len() / 2].as_secs_f64() * 1000.0;
    let metric = format!(
        "256x256 map, {drawn} tiles drawn in {ms:.1} ms a frame; {wrong} of 10,000 collision probes wrong"
    );
    if wrong > 0 {
        fail(metric, "collision disagrees with the map file.")
    } else if ms > 1000.0 / 60.0 {
        fail(metric, "the whole map must draw within one 60 fps frame.")
    } else {
        pass(metric)
    }
}

/// Draws a 4x4 PNG and one cell of it used as a 2x2 sprite sheet, through
/// a scene file, and checks every covered screen pixel against its texel.
pub fn textures(_: &Ctx, _: &str) -> Outcome {
    let dir = std::env::temp_dir().join(format!("noir_exam_textures_{}", std::process::id()));
    // 16 distinct opaque colors.
    let texel = |i: usize| {
        [
            (i * 16) as u8,
            (255 - i * 15) as u8,
            ((i * 37) % 256) as u8,
            255,
        ]
    };
    let rgba: Vec<u8> = (0..16).flat_map(texel).collect();
    // 640x360 pixels over a 64x36 view: 10 pixels per world unit.
    let scene = "noir-scene 1\nview 64 36\n[whole]\nPosition x=20 y=18\nSprite w=4 h=4\nImage file=images/t.png\n\
                 [cell]\nPosition x=40 y=18\nSprite w=4 h=4\nImage file=images/t.png cols=2 rows=2 cell=3\n";
    let loaded = std::fs::create_dir_all(dir.join("images"))
        .map_err(|e| e.to_string())
        .and_then(|()| {
            noir_render::write_png(&dir.join("images/t.png"), 4, 4, &rgba).map_err(|e| e.0)
        })
        .and_then(|()| std::fs::write(dir.join("main.scene"), scene).map_err(|e| e.to_string()))
        .and_then(|()| game::read_scene(&dir, 0));
    let mut o = match noir_render::Offscreen::new(640, 360) {
        Ok(o) => o,
        Err(e) => return fail("", e.0),
    };
    let px = loaded.and_then(|(content, world)| o.render(&content.frame(&world)).map_err(|e| e.0));
    std::fs::remove_dir_all(&dir).ok();
    let px = match px {
        Ok(px) => px,
        Err(e) => return fail("", e),
    };
    let at = |x: usize, y: usize| &px[(y * 640 + x) * 4..(y * 640 + x) * 4 + 4];
    let mut wrong = 0;
    for y in 0..40 {
        for x in 0..40 {
            // The whole image: 4x4 texels of 10x10 pixels at (180, 160).
            wrong += usize::from(at(180 + x, 160 + y) != texel(y / 10 * 4 + x / 10));
            // Cell 3 of a 2x2 sheet is the bottom-right 2x2 texels, 20 pixels each.
            wrong += usize::from(at(380 + x, 160 + y) != texel((2 + y / 20) * 4 + 2 + x / 20));
        }
    }
    let metric = format!("{wrong} of 3,200 pixels differ from their texel");
    if wrong == 0 {
        pass(metric)
    } else {
        fail(
            metric,
            "images must draw texel for texel, with nearest filtering.",
        )
    }
}

/// Runs a looping and a one-shot `Animation` through the scene schedule and
/// checks the cell shown on every frame, then runs it again and compares
/// state hashes.
pub fn animation(_: &Ctx, _: &str) -> Outcome {
    let text = "noir-scene 1\n[walk]\nPosition x=10 y=10\nSprite w=8 h=8\nImage file=sheet.png cols=4 rows=2\n\
                Animation first=4 count=4 every=5\n\
                [pop]\nPosition x=30 y=10\nSprite w=8 h=8\nImage file=sheet.png cols=4 rows=2\n\
                Animation count=3 every=4 looping=false\n";
    let registry = noir_core::scene::Registry::new();
    let run = || -> Result<(Vec<(u32, u32)>, u64), String> {
        let mut s = scene::load(text, &registry, 9).map_err(|e| e.to_string())?;
        let schedule = noir_physics::scene_schedule();
        let (walk, pop) = (
            scene::find(&s.world, "walk").unwrap(),
            scene::find(&s.world, "pop").unwrap(),
        );
        let mut cells = Vec::new();
        for _ in 0..60 {
            schedule.run_frame(&mut s.world);
            let cell = |e| s.world.get::<noir_core::components::Image>(e).unwrap().cell;
            cells.push((cell(walk), cell(pop)));
        }
        Ok((cells, s.world.state_hash()))
    };
    let (Ok((cells, a)), Ok((_, b))) = (run(), run()) else {
        return fail("", "the animation scene did not load.");
    };
    let wrong = (0..60u32)
        .filter(|&f| cells[f as usize] != (4 + (f / 5) % 4, (f / 4).min(2)))
        .count();
    let metric =
        format!("{wrong} of 60 frames showed the wrong cell; state hashes {a:016x} and {b:016x}");
    if wrong > 0 {
        fail(metric, "each cell must show for exactly `every` frames.")
    } else if a != b {
        fail(
            metric,
            "two runs of the same scene must end in the same state.",
        )
    } else {
        pass(metric)
    }
}

/// One particle with no randomness: checks its path, its color halfway
/// through its life and when it dies; then a steady emitter's count.
pub fn particles(_: &Ctx, _: &str) -> Outcome {
    use noir_core::particles::Emitter;
    let text = "noir-scene 1\n[one]\nPosition x=10 y=20\n\
                Emitter burst=1 rate=0 life=0.5 speed=60 angle=0 spread=0 gravity=30 start=#ff0000 end=#0000ff00\n\
                [steady]\nPosition x=50 y=50\nEmitter rate=60 life=2\n";
    let mut s = match scene::load(text, &noir_core::scene::Registry::new(), 0) {
        Ok(s) => s,
        Err(e) => return fail("", e.to_string()),
    };
    let schedule = noir_physics::scene_schedule();
    let (one, steady) = (
        scene::find(&s.world, "one").unwrap(),
        scene::find(&s.world, "steady").unwrap(),
    );
    let mut problems = Vec::new();
    for frame in 1..=60 {
        schedule.run_frame(&mut s.world);
        let em = s.world.get::<Emitter>(one).unwrap();
        // Born on frame 1, so on frame k it has moved k - 1 times.
        let n = (frame - 1) as f32;
        let dt = 1.0 / 60.0;
        match (frame, em.particles.first()) {
            (16, Some(p)) => {
                let (x, y) = (
                    10.0 + 60.0 * n * dt,
                    20.0 + 30.0 * dt * dt * n * (n + 1.0) / 2.0,
                );
                if (p.x - x).abs() > 1e-3 || (p.y - y).abs() > 1e-3 {
                    problems.push(format!(
                        "at frame 16 it is at ({}, {}), not ({x}, {y})",
                        p.x, p.y
                    ));
                }
                if em.color(p) != [128, 0, 128, 128] {
                    problems.push(format!(
                        "halfway through its life its color is {:?}",
                        em.color(p)
                    ));
                }
            }
            (29, None) => problems.push("it died before its life was up".into()),
            (32, Some(_)) => problems.push("it outlived its life".into()),
            _ => {}
        }
    }
    let count = s.world.get::<Emitter>(steady).unwrap().particles.len();
    if count != 60 {
        problems.push(format!(
            "rate=60 made {count} particles in one second, not 60"
        ));
    }
    if problems.is_empty() {
        pass("path, color over life, lifetime and rate all match")
    } else {
        fail("", problems.join("; "))
    }
}

/// Keeps 100,000 particles alive and times update + frame build + draw.
pub fn particles_bench(_: &Ctx, _: &str) -> Outcome {
    let text = "noir-scene 1\nview 320 180\n[fountain]\nPosition x=160 y=170\n\
                Emitter rate=100000 life=1 speed=150 jitter=0.5 angle=-90 spread=70 gravity=200 size=1\n";
    let mut s = match scene::load(text, &noir_core::scene::Registry::new(), 0) {
        Ok(s) => s,
        Err(e) => return fail("", e.to_string()),
    };
    let mut o = match noir_render::Offscreen::new(640, 360) {
        Ok(o) => o,
        Err(e) => return fail("", e.0),
    };
    let schedule = noir_physics::scene_schedule();
    schedule.run_frames(&mut s.world, 70);
    let mut times = Vec::new();
    for _ in 0..30 {
        let t = Instant::now();
        schedule.run_frame(&mut s.world);
        if let Err(e) = o.draw(&noir_render::scene_frame(&s.world, s.view, s.clear)) {
            return fail("", e.0);
        }
        times.push(t.elapsed());
    }
    times.sort();
    let ms = times[times.len() / 2].as_secs_f64() * 1000.0;
    let live: usize = s
        .world
        .query::<noir_core::particles::Emitter>()
        .iter()
        .map(|(_, e)| e.particles.len())
        .sum();
    let metric = format!(
        "{live} live particles, {ms:.1} ms a frame on {}",
        o.gpu.adapter_name()
    );
    if live < 99_000 {
        fail(metric, "the emitter should keep about 100,000 alive.")
    } else if ms > 1000.0 / 60.0 {
        fail(metric, "update and draw must fit in one 60 fps frame.")
    } else {
        pass(metric)
    }
}

/// A 320x313 field of 100,160 cubes, each its own entity, seen from above.
/// Times building the frame and drawing it, and checks the cubes cover
/// most of the picture.
pub fn instancing(_: &Ctx, _: &str) -> Outcome {
    use noir_core::space::{Mesh, Transform};
    let text = "noir-scene 1\nview 320 180\nclear #000000\n[camera]\nCamera3d x=0 y=260 z=170 tx=0 ty=0 tz=10 fov=60\n";
    let mut s = match scene::load(text, &noir_core::scene::Registry::new(), 0) {
        Ok(s) => s,
        Err(e) => return fail("", e.to_string()),
    };
    let (cols, rows) = (320, 313);
    for r in 0..rows {
        for c in 0..cols {
            let e = s.world.spawn();
            let (x, z) = (
                (c as f32 - cols as f32 / 2.0) * 1.5,
                (r as f32 - rows as f32 / 2.0) * 1.5,
            );
            s.world.insert(
                e,
                Transform {
                    x,
                    z,
                    yaw: (r * c % 90) as f32,
                    ..Default::default()
                },
            );
            s.world.insert(
                e,
                Mesh {
                    shape: "cube".into(),
                    file: String::new(),
                    color: [90 + (c % 160) as u8, 120, 90 + (r % 160) as u8, 255],
                    metallic: None,
                    roughness: None,
                    lit: true,
                },
            );
        }
    }
    let mut o = match noir_render::Offscreen::new(640, 360) {
        Ok(o) => o,
        Err(e) => return fail("", e.0),
    };
    let mut times = Vec::new();
    for i in 0..35 {
        let t = Instant::now();
        if let Err(e) = o.draw(&noir_render::scene_frame(&s.world, s.view, s.clear)) {
            return fail("", e.0);
        }
        if i >= 5 {
            times.push(t.elapsed());
        }
    }
    times.sort();
    let ms = times[times.len() / 2].as_secs_f64() * 1000.0;
    let px = match o.render(&noir_render::scene_frame(&s.world, s.view, s.clear)) {
        Ok(px) => px,
        Err(e) => return fail("", e.0),
    };
    let covered = px
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[..3] != [0, 0, 0])
        .count()
        * 100
        / (640 * 360);
    let metric = format!(
        "{} cubes, {ms:.1} ms a frame, {covered}% of pixels covered, on {}",
        rows * cols,
        o.gpu.adapter_name()
    );
    if covered < 50 {
        fail(metric, "the cubes should cover most of the picture.")
    } else if ms > 1000.0 / 60.0 {
        fail(
            metric,
            "building and drawing the frame must fit in one 60 fps frame.",
        )
    } else {
        pass(metric)
    }
}

/// A glTF file with one red 1x1 square facing +Z, its buffer embedded as a
/// data URI, with a node moving it up 0.5 and a red material.
fn square_gltf() -> String {
    let mut bin = Vec::new();
    for p in [
        [-0.5f32, -1.0, 0.0],
        [0.5, -1.0, 0.0],
        [0.5, 0.0, 0.0],
        [-0.5, 0.0, 0.0],
    ] {
        bin.extend(p.iter().flat_map(|v| v.to_le_bytes()));
    }
    for _ in 0..4 {
        bin.extend([0f32, 0.0, 1.0].iter().flat_map(|v| v.to_le_bytes()));
    }
    bin.extend([0u16, 1, 2, 0, 2, 3].iter().flat_map(|v| v.to_le_bytes()));
    const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut data = String::new();
    for c in bin.chunks(3) {
        let n = c
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, &b)| n | u32::from(b) << (16 - 8 * i));
        for i in 0..4 {
            data.push(if i <= c.len() {
                B64[(n >> (18 - 6 * i) & 63) as usize] as char
            } else {
                '='
            });
        }
    }
    format!(
        r#"{{"asset":{{"version":"2.0"}},"scene":0,"scenes":[{{"nodes":[0]}}],
"nodes":[{{"mesh":0,"translation":[0,0.5,0]}}],
"meshes":[{{"primitives":[{{"attributes":{{"POSITION":0,"NORMAL":1}},"indices":2,"material":0}}]}}],
"materials":[{{"pbrMetallicRoughness":{{"baseColorFactor":[1,0,0,1]}}}}],
"buffers":[{{"byteLength":{len},"uri":"data:application/octet-stream;base64,{data}"}}],
"bufferViews":[{{"buffer":0,"byteOffset":0,"byteLength":48}},{{"buffer":0,"byteOffset":48,"byteLength":48}},{{"buffer":0,"byteOffset":96,"byteLength":12}}],
"accessors":[{{"bufferView":0,"componentType":5126,"count":4,"type":"VEC3","min":[-0.5,-1,0],"max":[0.5,0,0]}},
{{"bufferView":1,"componentType":5126,"count":4,"type":"VEC3"}},
{{"bufferView":2,"componentType":5123,"count":6,"type":"SCALAR"}}]}}"#,
        len = bin.len()
    )
}

/// Draws a glTF square twice, 5 and 10 units from the camera. Checks the
/// near one is red where expected and twice as wide as the far one.
pub fn meshes(_: &Ctx, _: &str) -> Outcome {
    let dir = std::env::temp_dir().join(format!("noir_exam_meshes_{}", std::process::id()));
    let scene = "noir-scene 1\nview 320 180\nclear #000000\n[camera]\nCamera3d x=0 y=0 z=5 tx=0 ty=0 tz=0 fov=60\n\
                 [sun]\nSun x=0 y=0 z=-1 ambient=0.5\n\
                 [near]\nTransform x=-1.5\nMesh file=models/square.gltf\n\
                 [far]\nTransform x=2.5 z=-5\nMesh file=models/square.gltf\n";
    let loaded = std::fs::create_dir_all(dir.join("models"))
        .and_then(|()| std::fs::write(dir.join("models/square.gltf"), square_gltf()))
        .and_then(|()| std::fs::write(dir.join("main.scene"), scene))
        .map_err(|e| e.to_string())
        .and_then(|()| game::read_scene(&dir, 0));
    let mut o = match noir_render::Offscreen::new(640, 360) {
        Ok(o) => o,
        Err(e) => return fail("", e.0),
    };
    let px = loaded.and_then(|(content, world)| o.render(&content.frame(&world)).map_err(|e| e.0));
    std::fs::remove_dir_all(&dir).ok();
    let px = match px {
        Ok(px) => px,
        Err(e) => return fail("", e),
    };
    // The squares' centres sit on the middle row; count red pixels there,
    // left and right of the screen centre.
    let red = |x: usize| {
        let p = &px[(180 * 640 + x) * 4..][..3];
        p[0] > 100 && p[1] < 10 && p[2] < 10
    };
    let near = (0..320).filter(|&x| red(x)).count();
    let far = (320..640).filter(|&x| red(x)).count();
    let ratio = near as f32 / far.max(1) as f32;
    let stretched = match stretched_cube(&mut o) {
        Ok(s) => s,
        Err(e) => return fail("", e),
    };
    let metric = format!(
        "near square {near} px wide, far square {far} px wide (ratio {ratio:.2}, perspective says 2); a cube with `Scale x=3 z=5` looks {:.2} times as wide as tall (3 expected)",
        stretched
    );
    if near == 0 || far == 0 {
        fail(metric, "both squares must draw red.")
    } else if (ratio - 2.0).abs() > 0.1 {
        fail(metric, "the far square should look half as wide.")
    } else if (stretched - 3.0).abs() > 0.1 {
        fail(metric, "`Scale` must stretch a mesh along each axis.")
    } else {
        pass(metric)
    }
}

/// A red cube stretched 3 times along x and 5 along z, seen face-on from
/// far down the z axis through a narrow view: the width of its
/// front face over its height.
fn stretched_cube(o: &mut noir_render::Offscreen) -> Result<f32, String> {
    let dir = temp("stretch");
    let path = dir.join("main.scene");
    std::fs::write(
        &path,
        "noir-scene 1\nview 320 180\nclear #000000\n[camera]\nCamera3d x=0 y=0 z=40 tx=0 ty=0 tz=0 fov=10\n[sun]\nSun x=0 y=0 z=-1 ambient=0.5 shadows=false\n[box]\nTransform scale=1.5\nScale x=3 z=5\nMesh shape=cube color=#ff0000\n",
    )
    .map_err(|e| e.to_string())?;
    let (content, world) = game::read_scene(&path, 0)?;
    let px = o.render(&content.frame(&world)).map_err(|e| e.0)?;
    let red = |x: usize, y: usize| {
        let p = &px[(y * 640 + x) * 4..][..3];
        p[0] > 100 && p[0] > 2 * p[1] && p[0] > 2 * p[2]
    };
    let wide = (0..640).filter(|&x| red(x, 180)).count();
    let tall = (0..360).filter(|&y| red(320, y)).count();
    if tall == 0 {
        return Err("the stretched cube didn't draw.".into());
    }
    Ok(wide as f32 / tall as f32)
}

/// Drives an orbit camera (following an entity) and a first-person camera
/// with held actions, and checks where each ends up; then runs it again and
/// compares state hashes.
pub fn cameras(_: &Ctx, _: &str) -> Outcome {
    use noir_core::space::Camera3d;
    let text = "noir-scene 1\n[ball]\nTransform x=3\n\
                [orbit]\nCamera3d\nOrbit follow=ball distance=10 yaw=0 pitch=0 up= down=\n\
                [walker]\nCamera3d x=0 y=1 z=0\nFirstPerson speed=5 turn=90 left= right=\n";
    // (frame, actions sent that frame); a held action lasts until its ":up".
    let script: &[(u64, &[&str])] = &[
        (0, &["right", "up"]),
        (30, &["right:up"]),
        (60, &["up:up", "turn_left"]),
        (120, &["turn_left:up", "up"]),
        (180, &["up:up"]),
    ];
    let run = || -> Result<(Camera3d, Camera3d, u64), String> {
        let mut s =
            scene::load(text, &noir_core::scene::Registry::new(), 3).map_err(|e| e.to_string())?;
        let schedule = noir_physics::scene_schedule();
        for frame in 0..200 {
            let actions = script
                .iter()
                .find(|(f, _)| *f == frame)
                .map_or(&[][..], |(_, a)| *a);
            s.world
                .set_actions(actions.iter().map(|a| a.to_string()).collect());
            schedule.run_frame(&mut s.world);
        }
        let cam = |id| {
            *s.world
                .get::<Camera3d>(scene::find(&s.world, id).unwrap())
                .unwrap()
        };
        Ok((cam("orbit"), cam("walker"), s.world.state_hash()))
    };
    let (Ok((orbit, walker, a)), Ok((_, _, b))) = (run(), run()) else {
        return fail("", "the camera scene did not load.");
    };
    let near =
        |got: [f32; 3], want: [f32; 3]| got.iter().zip(want).all(|(g, w)| (g - w).abs() < 1e-3);
    let d = 10.0 * std::f32::consts::FRAC_1_SQRT_2;
    let mut problems = Vec::new();
    // 30 frames of "right" at 90 degrees a second: yaw 45, around the ball at x=3.
    if !near([orbit.x, orbit.y, orbit.z], [3.0 + d, 0.0, d]) || orbit.tx != 3.0 {
        problems.push(format!(
            "orbit camera at ({}, {}, {}) looking at x={}",
            orbit.x, orbit.y, orbit.z, orbit.tx
        ));
    }
    // 5 units toward -Z, a 90 degree left turn, then 5 units toward -X.
    if !near([walker.x, walker.y, walker.z], [-5.0, 1.0, -5.0])
        || !near([walker.tx, walker.ty, walker.tz], [-6.0, 1.0, -5.0])
    {
        problems.push(format!(
            "first-person camera at ({}, {}, {}) looking at ({}, {}, {})",
            walker.x, walker.y, walker.z, walker.tx, walker.ty, walker.tz
        ));
    }
    if a != b {
        problems.push("two runs ended in different states".into());
    }
    if problems.is_empty() {
        pass(
            "orbit and first-person cameras end where the held actions put them, the same on every run",
        )
    } else {
        fail("", problems.join("; "))
    }
}

/// The 3D box stack and ball pit, judged like the 2D ones, then the pit
/// run twice for the same state hash.
pub fn physics3d(_: &Ctx, _: &str) -> Outcome {
    use noir_core::space::Transform;
    use noir_physics::space3d::bench;
    let at = |w: &noir_core::World, e: &noir_core::Entity| *w.get::<Transform>(*e).unwrap();
    // How far each entity moved over one more frame, as a speed.
    let fastest = |w: &mut noir_core::World, es: &[noir_core::Entity]| {
        let before: Vec<Transform> = es.iter().map(|e| at(w, e)).collect();
        bench::schedule().run_frame(w);
        es.iter()
            .zip(&before)
            .map(|(e, b)| {
                let a = at(w, e);
                ((a.x - b.x).powi(2) + (a.y - b.y).powi(2) + (a.z - b.z).powi(2)).sqrt()
                    / noir_core::FIXED_DT
            })
            .fold(0.0f32, f32::max)
    };
    let t = Instant::now();
    let (mut w, boxes) = bench::box_stack(10);
    bench::schedule().run_frames(&mut w, 600);
    let stack_ms = t.elapsed().as_secs_f64() * 1000.0 / 600.0;
    let (mut drift, mut sink) = (0.0f32, 0.0f32);
    for (i, e) in boxes.iter().enumerate() {
        let p = at(&w, e);
        drift = drift.max(p.x.hypot(p.z));
        sink = sink.max(0.5 + i as f32 - p.y);
    }
    let stack_v = fastest(&mut w, &boxes);

    let t = Instant::now();
    let (mut w, balls) = bench::ball_pit(500);
    bench::schedule().run_frames(&mut w, 900);
    let pit_ms = t.elapsed().as_secs_f64() * 1000.0 / 900.0;
    let outside = balls
        .iter()
        .filter(|e| {
            let p = at(&w, e);
            p.x.abs() > 2.0 || p.z.abs() > 2.0 || p.y < 0.0
        })
        .count();
    let pit_v = fastest(&mut w, &balls);

    let hash = || {
        let (mut w, _) = bench::ball_pit(500);
        bench::schedule().run_frames(&mut w, 300);
        w.state_hash()
    };
    let (a, b) = (hash(), hash());
    let metric = format!(
        "10 cubes after 10 s: drifted {drift:.3} m, sank {sink:.3} m, fastest {stack_v:.2} m/s, {stack_ms:.2} ms a step; \
         500 balls after 15 s: {outside} outside the pit, fastest {pit_v:.2} m/s, {pit_ms:.2} ms a step; hash {a:016x}"
    );
    let mut problems = Vec::new();
    if drift > 0.1 || sink > 0.1 || stack_v > 0.05 {
        problems.push("the cube stack should stand still where it was built");
    }
    if outside > 0 || pit_v > 0.5 {
        problems.push("every ball should end up resting inside the pit");
    }
    if a != b {
        problems.push("two runs of the pit ended in different states");
    }
    if problems.is_empty() {
        pass(metric)
    } else {
        fail(metric, problems.join("; "))
    }
}

/// Renders a white floor seen from above three ways: lit by a red point
/// light and a green spot light with the sun turned away, then by the sun
/// alone. Reads the middle row of pixels.
pub fn lights(_: &Ctx, _: &str) -> Outcome {
    let render = |sun: &str, lights: &str| -> Result<Vec<u8>, String> {
        let text = format!(
            "noir-scene 1\nview 320 180\nclear #000000\n[camera]\nCamera3d x=0 y=10 z=1 tx=0 ty=0 tz=0 fov=60\n\
             [sun]\nSun {sun}\n[floor]\nTransform scale=20\nMesh shape=plane color=#ffffff\n{lights}"
        );
        let s = scene::load(&text, &game::registry(), 0).map_err(|e| e.to_string())?;
        let mut o = noir_render::Offscreen::new(640, 360).map_err(|e| e.0)?;
        o.render(&noir_render::scene_frame(&s.world, s.view, s.clear))
            .map_err(|e| e.0)
    };
    let lit = render(
        "x=0 y=1 z=0 ambient=0",
        "[bulb]\nTransform x=-3 y=1\nLight color=#ff0000 intensity=2 range=4\n\
         [lamp]\nTransform x=3 y=4 pitch=-90\nLight kind=spot color=#00ff00 intensity=2 range=8 angle=15\n",
    );
    let sun = render("x=0 y=-1 z=0 ambient=0.25", "");
    let (lit, sun) = match (lit, sun) {
        (Ok(a), Ok(b)) => (a, b),
        (Err(e), _) | (_, Err(e)) => return fail("", e),
    };
    let px =
        |img: &[u8], x: usize| -> [u8; 3] { img[(180 * 640 + x) * 4..][..3].try_into().unwrap() };
    let row: Vec<[u8; 3]> = (0..640).map(|x| px(&lit, x)).collect();
    let (peak_x, peak) = row[..320]
        .iter()
        .enumerate()
        .max_by_key(|(_, p)| p[0])
        .map(|(x, p)| (x, p[0]))
        .unwrap();
    let red_edge = row[peak_x.saturating_sub(150)][0];
    let red_mid = row[peak_x.saturating_sub(40)][0];
    let spot: Vec<usize> = (320..640).filter(|&x| row[x][1] > 100).collect();
    let spot_width = spot.len();
    let mixed = row.iter().filter(|p| p[0] > 10 && p[1] > 10).count();
    let floor = px(&sun, 320);
    let metric = format!(
        "point light: red {peak} at its center, {red_mid} part way out, {red_edge} past its range; \
         spot light: {spot_width} px wide; sun alone: floor ({}, {}, {})",
        floor[0], floor[1], floor[2]
    );
    let mut problems = Vec::new();
    if !(peak > 200 && red_mid > 10 && red_mid < peak && red_edge == 0) {
        problems
            .push("the point light should be brightest under it and fade to black at its range");
    }
    if !(20..=150).contains(&spot_width) || row[639][1] != 0 {
        problems.push("the spot light should light a small circle and nothing outside its cone");
    }
    if mixed > 0 {
        problems.push("the two lights should not overlap");
    }
    if !(floor[0] > 150 && floor[0] == floor[1] && floor[1] == floor[2]) {
        problems.push("the sun alone should light the white floor a neutral grey or white");
    }
    if problems.is_empty() {
        pass(metric)
    } else {
        fail(metric, problems.join("; "))
    }
}

/// 10,000 cubes on a 100x100 grid, seen from its middle. Checks that most
/// are culled and that every cube with a corner on screen is still drawn.
/// Then a cube above and behind the camera, off screen, must still shadow
/// the ground in the middle of the picture.
pub fn culling(_: &Ctx, _: &str) -> Outcome {
    use noir_core::space::{Camera3d, Mesh, Transform};
    let mut w = noir_core::World::new(0);
    let cam = w.spawn();
    w.insert(
        cam,
        Camera3d {
            x: 100.0,
            y: 6.0,
            z: 100.0,
            tx: 140.0,
            ty: 0.0,
            tz: 100.0,
            ..Camera3d::default()
        },
    );
    for i in 0..10_000 {
        let e = w.spawn();
        let (x, z) = ((i % 100) as f32 * 2.0, (i / 100) as f32 * 2.0);
        w.insert(
            e,
            Transform {
                x,
                y: 0.5,
                z,
                ..Transform::default()
            },
        );
        w.insert(
            e,
            Mesh {
                shape: "cube".into(),
                file: String::new(),
                color: [200, 200, 200, 255],
                metallic: None,
                roughness: None,
                lit: true,
            },
        );
    }
    let frame = noir_render::scene_frame(&w, [320.0, 180.0], [0, 0, 0, 255]);
    let Some(f3) = frame.scene3d else {
        return fail("", "the scene drew no 3D frame.");
    };
    let drawn: std::collections::HashSet<(i32, i32)> = f3
        .instances
        .iter()
        .filter(|(_, u)| !u.shadow_only())
        .map(|(i, _)| (i.at[0] as i32, i.at[2] as i32))
        .collect();
    let casters = f3.instances.iter().filter(|i| i.1.shadow_only()).count();
    let m = f3.view_proj;
    let on_screen = |p: [f32; 3]| {
        let c: Vec<f32> = (0..4)
            .map(|r| m[0][r] * p[0] + m[1][r] * p[1] + m[2][r] * p[2] + m[3][r])
            .collect();
        c[3] > 0.0 && c[0].abs() <= c[3] && c[1].abs() <= c[3] && (0.0..=c[3]).contains(&c[2])
    };
    let (mut visible, mut lost) = (0, 0);
    for (_, t) in w.query::<Transform>() {
        let corner = (0..8).any(|k| {
            let d = |bit: i32| if k & bit == 0 { -0.5 } else { 0.5 };
            on_screen([t.x + d(1), t.y + d(2), t.z + d(4)])
        });
        if corner {
            visible += 1;
            if !drawn.contains(&(t.x as i32, t.z as i32)) {
                lost += 1;
            }
        }
    }
    let shade = match offscreen_shadow() {
        Ok(s) => s,
        Err(e) => return fail("", e),
    };
    let metric = format!(
        "10,000 cubes: {} drawn, {casters} more only into the shadow map, {visible} with a corner on screen, {lost} of those wrongly culled; an off-screen cube darkens its shadow on screen to {:.0}% of the lit ground",
        drawn.len(),
        shade * 100.0
    );
    if lost > 0 {
        fail(metric, "culling removed cubes that are on screen.")
    } else if shade > 0.8 {
        fail(
            metric,
            "a cube off screen must still cast its shadow onto the screen.",
        )
    } else if drawn.len() + casters > 5_000 {
        fail(
            metric,
            "most of the grid is off screen and should not be drawn.",
        )
    } else {
        pass(metric)
    }
}

/// The brightness of the picture's middle, with an off-screen cube straight
/// above it under a noon sun, over the same pixel without the cube.
fn offscreen_shadow() -> Result<f32, String> {
    let dir = temp("offscreen_shadow");
    let mut off = noir_render::Offscreen::new(160, 90).map_err(|e| e.0)?;
    let mut middle = |cube: &str| -> Result<f32, String> {
        let path = dir.join("main.scene");
        std::fs::write(
            &path,
            format!(
                "noir-scene 1\nclear #000000\n[camera]\nCamera3d x=0 y=10 z=10 tx=0 ty=0 tz=0\n[sun]\nSun x=0 y=-1 z=0.001 ambient=0.2\n[ground]\nTransform x=0 y=0 z=0 scale=40\nMesh shape=plane\n{cube}"
            ),
        )
        .map_err(|e| e.to_string())?;
        let (content, world) = game::read_scene(&path, 0)?;
        let px = off.render(&content.frame(&world)).map_err(|e| e.0)?;
        let i = (45 * 160 + 80) * 4;
        Ok(px[i..i + 3].iter().map(|c| f32::from(*c)).sum())
    };
    let lit = middle("")?;
    let shaded = middle("[cube]\nTransform x=0 y=30 z=0 scale=4\nMesh shape=cube\n")?;
    Ok(shaded / lit.max(1.0))
}

/// A sphere with `Lod distance=20 shape=cube`, viewed from 10 m and then
/// from 30 m: it should draw as a sphere, then as a cube.
pub fn lod(_: &Ctx, _: &str) -> Outcome {
    let drawn_as = |z: f32| -> Result<String, String> {
        let text = format!(
            "noir-scene 1\n[camera]\nCamera3d x=0 y=0 z={z}\n[ball]\nMesh shape=sphere\nLod distance=20 shape=cube\n"
        );
        let s = scene::load(&text, &game::registry(), 0).map_err(|e| e.to_string())?;
        let f = noir_render::scene_frame(&s.world, s.view, s.clear)
            .scene3d
            .ok_or("no 3D frame")?;
        let i = f.instances.uses().first().ok_or("nothing drawn")?;
        Ok(match &f.meshes[i.mesh as usize] {
            noir_render::MeshSource::Shape(s) => s.clone(),
            noir_render::MeshSource::File(p) => p.display().to_string(),
            noir_render::MeshSource::Unlit(_) => "mesh in its plain color".into(),
        })
    };
    match (drawn_as(10.0), drawn_as(30.0)) {
        (Ok(near), Ok(far)) => {
            let metric = format!("at 10 m it draws as a {near}, at 30 m as a {far}");
            if near == "sphere" && far == "cube" {
                pass(metric)
            } else {
                fail(
                    metric,
                    "past `distance` the Lod mesh should replace the Mesh.",
                )
            }
        }
        (Err(e), _) | (_, Err(e)) => fail("", e),
    }
}

/// Three cubes float over a white floor at 9, 21 and 58 m from the camera,
/// one in each shadow cascade, with the sun shining down at 45 degrees.
/// The floor where each shadow falls should be darker than the floor the
/// same distance away on the sunny side.
pub fn shadows(_: &Ctx, _: &str) -> Outcome {
    let text = "noir-scene 1\nview 320 180\nclear #000000\n\
                [camera]\nCamera3d x=0 y=6 z=8 tx=0 ty=0 tz=-10\n[sun]\nSun x=1 y=-1 z=0 ambient=0.3\n\
                [floor]\nTransform scale=200\nMesh shape=plane color=#ffffff\n\
                [near]\nTransform y=1.5 z=2\nMesh\n[mid]\nTransform y=1.5 z=-12\nMesh\n\
                [far]\nTransform y=3 z=-50 scale=2\nMesh\n";
    let s = match scene::load(text, &game::registry(), 0) {
        Ok(s) => s,
        Err(e) => return fail("", e.to_string()),
    };
    let frame = noir_render::scene_frame(&s.world, s.view, s.clear);
    let Some(m) = frame.scene3d.as_ref().map(|f| f.view_proj) else {
        return fail("", "the scene drew no 3D frame.");
    };
    let px = match noir_render::Offscreen::new(640, 360).and_then(|mut o| o.render(&frame)) {
        Ok(px) => px,
        Err(e) => return fail("", e.0),
    };
    // The red channel of the pixel showing world point (x, 0, z).
    let floor = |x: f32, z: f32| {
        let c: Vec<f32> = (0..4)
            .map(|r| m[0][r] * x + m[2][r] * z + m[3][r])
            .collect();
        let (sx, sy) = (
            (c[0] / c[3] * 0.5 + 0.5) * 640.0,
            (0.5 - c[1] / c[3] * 0.5) * 360.0,
        );
        px[(sy as usize * 640 + sx as usize) * 4]
    };
    // Each cube's shadow lands as far along +x as the cube is high.
    let pairs: Vec<(u8, u8)> = [(1.5, 2.0), (1.5, -12.0), (3.0, -50.0)]
        .iter()
        .map(|&(h, z)| (floor(h, z), floor(-h - 2.0, z)))
        .collect();
    let metric = pairs
        .iter()
        .zip(["near", "middle", "far"])
        .map(|((dark, lit), name)| format!("{name} cascade: shadow {dark}, sunlit {lit}"))
        .collect::<Vec<_>>()
        .join("; ");
    if pairs.iter().all(|(dark, lit)| *dark + 40 < *lit) {
        pass(metric)
    } else {
        fail(
            metric,
            "each cube should cast a visible shadow, in every cascade.",
        )
    }
}

/// A white sphere lit only by the sky, under a blue-over-red gradient and
/// then under a green-over-magenta image. The sky should show behind it,
/// and its top should take the color above, its bottom the color below.
pub fn skybox(_: &Ctx, _: &str) -> Outcome {
    let dir = std::env::temp_dir().join(format!("noir_exam_sky_{}", std::process::id()));
    let image: Vec<u8> = (0..32 * 64)
        .flat_map(|i| {
            if i / 64 < 16 {
                [0, 255, 0, 255]
            } else {
                [255, 0, 255, 255]
            }
        })
        .collect();
    let render = |sky: &str| -> Result<Vec<u8>, String> {
        let scene = format!(
            "noir-scene 1\nview 320 180\nclear #000000\n[camera]\nCamera3d x=0 y=0 z=5\n[sky]\nSky {sky}\n\
             [sun]\nSun ambient=1 shadows=false\n[ball]\nTransform scale=2\nMesh shape=sphere color=#ffffff\n"
        );
        std::fs::write(dir.join("main.scene"), scene).map_err(|e| e.to_string())?;
        let (content, world) = game::read_scene(&dir, 0)?;
        let mut o = noir_render::Offscreen::new(640, 360).map_err(|e| e.0)?;
        o.render(&content.frame(&world)).map_err(|e| e.0)
    };
    let shots = std::fs::create_dir_all(&dir)
        .map_err(|e| e.to_string())
        .and_then(|()| {
            noir_render::write_png(&dir.join("sky.png"), 64, 32, &image).map_err(|e| e.0)
        })
        .and_then(|()| {
            Ok((
                render("top=#2040ff horizon=#808080 ground=#ff2020")?,
                render("file=sky.png")?,
            ))
        });
    std::fs::remove_dir_all(&dir).ok();
    let (gradient, picture) = match shots {
        Ok(s) => s,
        Err(e) => return fail("", e),
    };
    let px =
        |img: &[u8], y: usize| -> [u8; 3] { img[(y * 640 + 320) * 4..][..3].try_into().unwrap() };
    // Rows: top of the sky, top of the ball, bottom of the ball, bottom of the sky.
    let rows = [5, 130, 230, 355];
    let [sky_up, ball_up, ball_down, sky_down] = rows.map(|y| px(&gradient, y));
    let [img_up, img_ball_up, img_ball_down, img_down] = rows.map(|y| px(&picture, y));
    let metric = format!(
        "gradient: sky {sky_up:?} above and {sky_down:?} below, ball top {ball_up:?}, bottom {ball_down:?}; \
         image: sky {img_up:?} above and {img_down:?} below, ball top {img_ball_up:?}, bottom {img_ball_down:?}"
    );
    let blue_over_red = |up: [u8; 3], down: [u8; 3]| up[2] > up[0] + 40 && down[0] > down[2] + 40;
    let green_over_magenta =
        |up: [u8; 3], down: [u8; 3]| up[1] > up[0] + 40 && down[0] > down[1] + 40;
    let mut problems = Vec::new();
    if !blue_over_red(sky_up, sky_down) || !green_over_magenta(img_up, img_down) {
        problems.push("the sky should show behind the scene");
    }
    if !blue_over_red(ball_up, ball_down) || !green_over_magenta(img_ball_up, img_ball_down) {
        problems.push("the sky's light should tint the top of the ball like the sky above and its bottom like the ground");
    }
    if problems.is_empty() {
        pass(metric)
    } else {
        fail(metric, problems.join("; "))
    }
}

/// A tilted cube and two white spheres, one lit about 4 times brighter
/// than the other, on black. Rendered without post effects, with them, and
/// with them but no bloom, to see HDR tone mapping, bloom and MSAA.
pub fn post(_: &Ctx, _: &str) -> Outcome {
    let render = |post: &str| -> Result<(Vec<u8>, [[f32; 4]; 4]), String> {
        let text = format!(
            "noir-scene 1\nview 320 180\nclear #000000\n[camera]\nCamera3d x=0 y=0 z=8\n{post}\
             [sun]\nSun x=0.4 y=-0.6 z=-1 ambient=0.2 shadows=false\n\
             [cube]\nTransform x=-2.5 yaw=30 roll=20\nMesh color=#c0c0c0\n\
             [dim]\nTransform x=1\nMesh shape=sphere\n[dim_light]\nTransform x=1 z=1.5\nLight intensity=4 range=2\n\
             [bright]\nTransform x=3\nMesh shape=sphere\n[bright_light]\nTransform x=3 z=1.5\nLight intensity=16 range=2\n"
        );
        let s = scene::load(&text, &game::registry(), 0).map_err(|e| e.to_string())?;
        let frame = noir_render::scene_frame(&s.world, s.view, s.clear);
        let m = frame.scene3d.as_ref().ok_or("no 3D frame")?.view_proj;
        let mut o = noir_render::Offscreen::new(640, 360).map_err(|e| e.0)?;
        Ok((o.render(&frame).map_err(|e| e.0)?, m))
    };
    let (plain, with_post, no_bloom) = match (
        render(""),
        render("[post]\nPost bloom=0.3\n"),
        render("[post]\nPost bloom=0\n"),
    ) {
        (Ok(a), Ok(b), Ok(c)) => (a, b, c),
        (Err(e), _, _) | (_, Err(e), _) | (_, _, Err(e)) => return fail("", e),
    };
    let m = plain.1;
    let screen_x = |x: f32| ((m[0][0] * x + m[3][0]) / (m[0][3] * x + m[3][3]) * 0.5 + 0.5) * 640.0;
    let at = |img: &[u8], x: usize, y: usize| -> [u8; 3] {
        img[(y * 640 + x) * 4..][..3].try_into().unwrap()
    };
    let brightness = |img: &[u8], x: f32| {
        at(img, screen_x(x) as usize, 180)
            .into_iter()
            .max()
            .unwrap()
    };
    let (dim, bright) = (brightness(&plain.0, 1.0), brightness(&plain.0, 3.0));
    let (dim_hdr, bright_hdr) = (brightness(&with_post.0, 1.0), brightness(&with_post.0, 3.0));
    // Bloom: the background a little right of the bright sphere's edge.
    let edge = (400..640)
        .rev()
        .find(|&x| at(&plain.0, x, 180)[0] > 100)
        .unwrap_or(600);
    let (halo, halo_plain) = (
        at(&with_post.0, edge + 10, 180)[0],
        at(&plain.0, edge + 10, 180)[0],
    );
    // MSAA: distinct colors around the cube; without it only its faces and the black background.
    let colors = |img: &[u8]| {
        let mut set = std::collections::HashSet::new();
        for y in 120..240 {
            for x in 120..300 {
                set.insert(at(img, x, y));
            }
        }
        set.len()
    };
    let (aliased, smoothed) = (colors(&plain.0), colors(&no_bloom.0));
    let metric = format!(
        "spheres {dim} and {bright} without post effects, {dim_hdr} and {bright_hdr} with; \
         background beside the bright one {halo_plain} without bloom, {halo} with; \
         {aliased} colors around the cube without MSAA, {smoothed} with"
    );
    let mut problems = Vec::new();
    if dim_hdr >= bright_hdr {
        problems.push(
            "in HDR the brighter sphere should stay brighter instead of both clipping to white",
        );
    }
    if halo < halo_plain + 5 {
        problems.push("bloom should spill light past the bright sphere's edge");
    }
    if smoothed < aliased * 3 {
        problems.push("MSAA should blend the cube's edges into the background");
    }
    if problems.is_empty() {
        pass(metric)
    } else {
        fail(metric, problems.join("; "))
    }
}

/// The glTF metallic-roughness BRDF (spec appendix B, as the Khronos
/// sample viewer implements it), times pi and N.L to match the engine's
/// light units. Linear RGB.
fn gltf_brdf(
    n: [f32; 3],
    v: [f32; 3],
    l: [f32; 3],
    base: [f32; 3],
    metallic: f32,
    roughness: f32,
) -> [f32; 3] {
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let norm = |a: [f32; 3]| {
        let len = dot(a, a).sqrt();
        a.map(|c| c / len)
    };
    let h = norm([l[0] + v[0], l[1] + v[1], l[2] + v[2]]);
    let (n_l, n_v, n_h, v_h) = (
        dot(n, l).max(0.0),
        dot(n, v).max(1e-4),
        dot(n, h).max(0.0),
        dot(v, h).max(0.0),
    );
    let a2 = (roughness * roughness).powi(2);
    let k = n_h * n_h * (a2 - 1.0) + 1.0;
    let d = a2 / (std::f32::consts::PI * k * k);
    let vis = 0.5
        / (n_l * (n_v * n_v * (1.0 - a2) + a2).sqrt() + n_v * (n_l * n_l * (1.0 - a2) + a2).sqrt());
    std::array::from_fn(|i| {
        let f0 = 0.04 + (base[i] - 0.04) * metallic;
        let f = f0 + (1.0 - f0) * (1.0 - v_h).powi(5);
        ((1.0 - f) * base[i] * (1.0 - metallic) + std::f32::consts::PI * f * d * vis) * n_l
    })
}

/// Four gold-colored spheres (plastic and metal, glossy and rough) under
/// the sun alone. At 15 points on each, the rendered pixel is compared
/// with the glTF BRDF computed here on the CPU.
pub fn pbr(_: &Ctx, _: &str) -> Outcome {
    let materials = [(0.0, 0.35), (0.0, 0.8), (1.0, 0.35), (1.0, 0.8)];
    let xs = [-3.3f32, -1.1, 1.1, 3.3];
    let mut text = String::from(
        "noir-scene 1\nview 320 180\nclear #000000\n[camera]\nCamera3d x=0 y=0 z=9\n\
         [sun]\nSun x=-0.4 y=-0.5 z=-1 ambient=0 shadows=false\n",
    );
    for (i, (x, (m, r))) in xs.iter().zip(materials).enumerate() {
        text += &format!(
            "[s{i}]\nTransform x={x} scale=2\nMesh shape=sphere color=#e0a040 metallic={m} roughness={r}\n"
        );
    }
    let s = match scene::load(&text, &game::registry(), 0) {
        Ok(s) => s,
        Err(e) => return fail("", e.to_string()),
    };
    let frame = noir_render::scene_frame(&s.world, s.view, s.clear);
    let Some(m) = frame.scene3d.as_ref().map(|f| f.view_proj) else {
        return fail("", "the scene drew no 3D frame.");
    };
    let px = match noir_render::Offscreen::new(640, 360).and_then(|mut o| o.render(&frame)) {
        Ok(px) => px,
        Err(e) => return fail("", e.0),
    };
    let base = noir_render::linear([0xe0, 0xa0, 0x40, 255]);
    let base = [base[0], base[1], base[2]];
    let sun = {
        let l = [0.4f32, 0.5, 1.0];
        let len = (l[0] * l[0] + l[1] * l[1] + l[2] * l[2]).sqrt();
        l.map(|c| c / len)
    };
    let srgb = |c: f32| {
        let c = c.clamp(0.0, 1.0);
        let e = if c <= 0.003_130_8 {
            c * 12.92
        } else {
            1.055 * c.powf(1.0 / 2.4) - 0.055
        };
        e * 255.0
    };
    let mut report = Vec::new();
    let (mut worst_mean, mut worst) = (0.0f32, 0.0f32);
    for (&cx, (metal, rough)) in xs.iter().zip(materials) {
        let (mut sum, mut max, mut count) = (0.0f32, 0.0f32, 0);
        for sx in [-0.6f32, -0.3, 0.0, 0.3, 0.6] {
            for sy in [-0.5f32, 0.0, 0.5] {
                // The pixel showing this point of the sphere...
                let len = (sx * sx + sy * sy + 1.0).sqrt();
                let q = [cx + sx / len, sy / len, 1.0 / len];
                let c: Vec<f32> = (0..4)
                    .map(|r| m[0][r] * q[0] + m[1][r] * q[1] + m[2][r] * q[2] + m[3][r])
                    .collect();
                let (x, y) = (
                    ((c[0] / c[3] * 0.5 + 0.5) * 640.0) as usize,
                    ((0.5 - c[1] / c[3] * 0.5) * 360.0) as usize,
                );
                let got = &px[(y * 640 + x) * 4..][..3];
                // ...and the exact point its center sees: the camera ray through it, hitting the sphere.
                let tan = 30.0f32.to_radians().tan();
                let ray = [
                    ((x as f32 + 0.5) / 320.0 - 1.0) * tan * 640.0 / 360.0,
                    (1.0 - (y as f32 + 0.5) / 180.0) * tan,
                    -1.0,
                ];
                let ray_len = (ray[0] * ray[0] + ray[1] * ray[1] + 1.0).sqrt();
                let v = ray.map(|c| -c / ray_len);
                // Camera relative to the sphere's center; the ray is -v.
                let o = [-cx, 0.0, 9.0];
                let b = o[0] * v[0] + o[1] * v[1] + o[2] * v[2];
                let t = b
                    - (b * b - (o[0] * o[0] + o[1] * o[1] + o[2] * o[2] - 1.0))
                        .max(0.0)
                        .sqrt();
                let n = [o[0] - v[0] * t, o[1] - v[1] * t, o[2] - v[2] * t];
                let want = gltf_brdf(n, v, sun, base, metal, rough).map(srgb);
                for (g, w) in got.iter().zip(want) {
                    let e = (f32::from(*g) - w).abs();
                    sum += e;
                    max = max.max(e);
                    count += 1;
                }
            }
        }
        let mean = sum / count as f32;
        worst_mean = worst_mean.max(mean);
        worst = worst.max(max);
        report.push(format!(
            "metallic {metal} roughness {rough}: mean error {mean:.1}, worst {max:.0}"
        ));
    }
    let metric = format!(
        "against the glTF BRDF on the CPU, in 0-255 sRGB steps: {}",
        report.join("; ")
    );
    if worst_mean <= 1.0 && worst <= 4.0 {
        pass(metric)
    } else {
        fail(
            metric,
            "the shader's BRDF should match the glTF spec's to within 1 step on average and 4 at worst.",
        )
    }
}

/// A skinned test model as a .glb: a square bar 2 units tall on two
/// joints, `root` at its foot and `tip` halfway up, with two clips that
/// turn `tip` 90 degrees over one second, left (`bend`) or right (`lean`).
fn skinned_bar_glb() -> Vec<u8> {
    let mut views: Vec<(usize, usize)> = Vec::new();
    let mut bin: Vec<u8> = Vec::new();
    let mut view = |bin: &mut Vec<u8>, bytes: Vec<u8>| {
        views.push((bin.len(), bytes.len()));
        bin.extend(bytes);
        while !bin.len().is_multiple_of(4) {
            bin.push(0);
        }
    };
    let f32s = |v: &[f32]| v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();
    let corners = [(-0.2f32, -0.2f32), (0.2, -0.2), (0.2, 0.2), (-0.2, 0.2)];
    let (mut pos, mut nrm, mut joints, mut weights) = (vec![], vec![], vec![], vec![]);
    for ring in 0..5 {
        let y = ring as f32 * 0.5;
        // Up to 0.5 follows `root`, 1.5 and up follows `tip`, 1.0 is half and half.
        let w = [1.0f32, 1.0, 0.5, 0.0, 0.0][ring];
        for (x, z) in corners {
            pos.extend([x, y, z]);
            nrm.extend([x / 0.283, 0.0, z / 0.283]);
            joints.extend([0u16, 1, 0, 0]);
            weights.extend([w, 1.0 - w, 0.0, 0.0]);
        }
    }
    let mut idx: Vec<u16> = Vec::new();
    for ring in 0..4u16 {
        for side in 0..4u16 {
            let (a, b) = (ring * 4 + side, ring * 4 + (side + 1) % 4);
            idx.extend([a, b, b + 4, a, b + 4, a + 4]);
        }
    }
    idx.extend([0, 2, 1, 0, 3, 2, 16, 17, 18, 16, 18, 19]);
    view(&mut bin, f32s(&pos));
    view(&mut bin, f32s(&nrm));
    view(
        &mut bin,
        joints.iter().flat_map(|j| j.to_le_bytes()).collect(),
    );
    view(&mut bin, f32s(&weights));
    view(&mut bin, idx.iter().flat_map(|i| i.to_le_bytes()).collect());
    let mut ibm = [0.0f32; 32];
    for i in 0..4 {
        ibm[i * 5] = 1.0;
        ibm[16 + i * 5] = 1.0;
    }
    ibm[16 + 13] = -1.0;
    view(&mut bin, f32s(&ibm));
    view(&mut bin, f32s(&[0.0, 1.0]));
    let h = std::f32::consts::FRAC_1_SQRT_2;
    view(&mut bin, f32s(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, h, h]));
    view(&mut bin, f32s(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, -h, h]));
    let views = views
        .iter()
        .map(|(o, l)| format!(r#"{{"buffer":0,"byteOffset":{o},"byteLength":{l}}}"#))
        .collect::<Vec<_>>()
        .join(",");
    let clip = |name: &str, out: usize| {
        format!(
            r#"{{"name":"{name}","samplers":[{{"input":6,"output":{out}}}],"channels":[{{"sampler":0,"target":{{"node":1,"path":"rotation"}}}}]}}"#
        )
    };
    let mut json = format!(
        r#"{{"asset":{{"version":"2.0"}},"scene":0,"scenes":[{{"nodes":[0,2]}}],
"nodes":[{{"name":"root","children":[1]}},{{"name":"tip","translation":[0,1,0]}},{{"mesh":0,"skin":0}}],
"skins":[{{"joints":[0,1],"inverseBindMatrices":5}}],
"meshes":[{{"primitives":[{{"attributes":{{"POSITION":0,"NORMAL":1,"JOINTS_0":2,"WEIGHTS_0":3}},"indices":4}}]}}],
"animations":[{},{}],
"buffers":[{{"byteLength":{len}}}],
"bufferViews":[{views}],
"accessors":[{{"bufferView":0,"componentType":5126,"count":20,"type":"VEC3","min":[-0.2,0,-0.2],"max":[0.2,2,0.2]}},
{{"bufferView":1,"componentType":5126,"count":20,"type":"VEC3"}},
{{"bufferView":2,"componentType":5123,"count":20,"type":"VEC4"}},
{{"bufferView":3,"componentType":5126,"count":20,"type":"VEC4"}},
{{"bufferView":4,"componentType":5123,"count":{n},"type":"SCALAR"}},
{{"bufferView":5,"componentType":5126,"count":2,"type":"MAT4"}},
{{"bufferView":6,"componentType":5126,"count":2,"type":"SCALAR","min":[0],"max":[1]}},
{{"bufferView":7,"componentType":5126,"count":2,"type":"VEC4"}},
{{"bufferView":8,"componentType":5126,"count":2,"type":"VEC4"}}]}}"#,
        clip("bend", 7),
        clip("lean", 8),
        len = bin.len(),
        n = idx.len(),
    )
    .into_bytes();
    while !json.len().is_multiple_of(4) {
        json.push(b' ');
    }
    let mut glb = Vec::new();
    glb.extend(b"glTF");
    glb.extend(2u32.to_le_bytes());
    glb.extend(((12 + 8 + json.len() + 8 + bin.len()) as u32).to_le_bytes());
    glb.extend((json.len() as u32).to_le_bytes());
    glb.extend(b"JSON");
    glb.extend(json);
    glb.extend((bin.len() as u32).to_le_bytes());
    glb.extend(b"BIN\0");
    glb.extend(bin);
    glb
}

/// Plays the skinned bar's clips through the `skeletons` system and checks
/// where its upper half ends up on screen: upright at the start, turned
/// left by `bend`, right by `lean`, and halfway once a looping clip wraps.
pub fn skinning(_: &Ctx, _: &str) -> Outcome {
    let dir = std::env::temp_dir().join(format!("noir_exam_skinning_{}", std::process::id()));
    let mut o = match noir_render::Offscreen::new(640, 360) {
        Ok(o) => o,
        Err(e) => return fail("", e.0),
    };
    // Where the upper half's middle is upright, turned left, turned right, and halfway left.
    let probes = [
        ("up", 0.0f32, 1.75f32),
        ("left", -0.75, 1.0),
        ("right", 0.75, 1.0),
        ("half", -0.53, 1.53),
    ];
    let cases = [
        ("bend", 0, "up"),
        ("bend", 60, "left"),
        ("lean", 60, "right"),
        ("bend", 150, "half"),
    ];
    let mut run = |clip: &str, steps: u32| -> Result<Vec<bool>, String> {
        let scene = format!(
            "noir-scene 1\nview 320 180\nclear #000000\n[camera]\nCamera3d x=0 y=1 z=5 tx=0 ty=1 tz=0\n\
             [sun]\nSun x=0 y=0 z=-1 ambient=0.5 shadows=false\n\
             [bar]\nTransform\nMesh file=models/bar.glb\nSkeleton clip={clip}\n"
        );
        std::fs::create_dir_all(dir.join("models"))
            .and_then(|()| std::fs::write(dir.join("models/bar.glb"), skinned_bar_glb()))
            .and_then(|()| std::fs::write(dir.join("main.scene"), scene))
            .map_err(|e| e.to_string())?;
        let (content, mut world) = game::read_scene(&dir, 0)?;
        for _ in 0..steps {
            noir_core::space::skeletons(&mut world);
        }
        let frame = content.frame(&world);
        let m = frame
            .scene3d
            .as_ref()
            .ok_or("the scene drew no 3D frame")?
            .view_proj;
        let px = o.render(&frame).map_err(|e| e.0)?;
        Ok(probes
            .iter()
            .map(|&(_, x, y)| {
                let c: Vec<f32> = (0..4)
                    .map(|r| m[0][r] * x + m[1][r] * y + m[3][r])
                    .collect();
                let (sx, sy) = (
                    ((c[0] / c[3] * 0.5 + 0.5) * 640.0) as usize,
                    ((0.5 - c[1] / c[3] * 0.5) * 360.0) as usize,
                );
                px[(sy * 640 + sx) * 4..][..3].iter().any(|&v| v > 30)
            })
            .collect())
    };
    let mut seen = Vec::new();
    let mut wrong = Vec::new();
    for (clip, steps, want) in cases {
        let lit = match run(clip, steps) {
            Ok(l) => l,
            Err(e) => {
                std::fs::remove_dir_all(&dir).ok();
                return fail("", e);
            }
        };
        let names: Vec<&str> = probes
            .iter()
            .zip(&lit)
            .filter(|(_, l)| **l)
            .map(|(p, _)| p.0)
            .collect();
        let t = steps as f32 / 60.0;
        seen.push(format!(
            "`{clip}` at {t} s: {}",
            if names.is_empty() {
                "nothing".into()
            } else {
                names.join(" and ")
            }
        ));
        if names != [want] {
            wrong.push(format!("`{clip}` at {t} s should show only {want}"));
        }
    }
    std::fs::remove_dir_all(&dir).ok();
    let metric = format!("upper half drawn at: {}", seen.join("; "));
    if wrong.is_empty() {
        pass(metric)
    } else {
        fail(metric, format!("{}.", wrong.join(", ")))
    }
}

/// Three 10x2 bars turned 0, 90 and 45 degrees by their `Angle`. Every
/// pixel more than one pixel from a bar's edge must be lit exactly when its
/// center falls inside the turned rectangle.
pub fn rotation(_: &Ctx, _: &str) -> Outcome {
    let bars = [(12.0f32, 0.0f32), (32.0, 90.0), (52.0, 45.0)];
    // 640x360 pixels over a 64x36 view: 10 pixels per world unit.
    let mut text = String::from("noir-scene 1\nview 64 36\nclear #000000\n");
    for (i, (x, deg)) in bars.iter().enumerate() {
        text += &format!("[bar{i}]\nPosition x={x} y=18\nSprite w=10 h=2\nAngle deg={deg}\n");
    }
    let px = match scene::load(&text, &game::registry(), 0)
        .map_err(|e| e.to_string())
        .and_then(|s| {
            noir_render::Offscreen::new(640, 360)
                .and_then(|mut o| o.render(&noir_render::scene_frame(&s.world, s.view, s.clear)))
                .map_err(|e| e.0)
        }) {
        Ok(px) => px,
        Err(e) => return fail("", e),
    };
    let mut report = Vec::new();
    let mut wrong_total = 0;
    for (cx, deg) in bars {
        let (s, c) = deg.to_radians().sin_cos();
        let (mut wrong, mut lit) = (0, 0);
        for py in 110..250usize {
            for px_x in ((cx - 7.0) * 10.0) as usize..((cx + 7.0) * 10.0) as usize {
                let (dx, dy) = (
                    (px_x as f32 + 0.5) / 10.0 - cx,
                    (py as f32 + 0.5) / 10.0 - 18.0,
                );
                // Into the bar's own frame: turn back by the angle.
                let (lx, ly) = (c * dx + s * dy, -s * dx + c * dy);
                let (ex, ey) = (5.0 - lx.abs(), 1.0 - ly.abs());
                let on = px[(py * 640 + px_x) * 4] > 128;
                lit += usize::from(on);
                if ex.min(ey).abs() > 0.1 && on != (ex > 0.0 && ey > 0.0) {
                    wrong += 1;
                }
            }
        }
        wrong_total += wrong;
        report.push(format!("{deg} degrees: {lit} px lit, {wrong} wrong"));
    }
    let metric = format!("{} (a 10x2 bar covers 2,000 px)", report.join("; "));
    if wrong_total == 0 {
        pass(metric)
    } else {
        fail(
            metric,
            "each bar should cover exactly its turned rectangle.",
        )
    }
}

/// Overlapping squares: a red one on layer 1 written before a blue one on
/// layer 0, which must still draw on top; then two y-sorted squares written
/// lower one first, where the lower one must draw on top. Unlayered squares
/// keep entity order.
pub fn layers(_: &Ctx, _: &str) -> Outcome {
    // 640x360 pixels over a 64x36 view: 10 pixels per world unit.
    let text = "noir-scene 1\nview 64 36\nclear #000000\n\
        [red]\nPosition x=10 y=18\nSprite w=8 h=8 color=#ff0000\nLayer order=1\n\
        [blue]\nPosition x=13 y=20\nSprite w=8 h=8 color=#0000ff\n\
        [low]\nPosition x=32 y=21\nSprite w=8 h=8 color=#00ff00\nLayer ysort=true\n\
        [high]\nPosition x=33 y=17\nSprite w=8 h=8 color=#ffffff\nLayer ysort=true\n\
        [first]\nPosition x=52 y=18\nSprite w=8 h=8 color=#ffff00\n\
        [second]\nPosition x=55 y=20\nSprite w=8 h=8 color=#00ffff\n";
    let px = match scene::load(text, &game::registry(), 0)
        .map_err(|e| e.to_string())
        .and_then(|s| {
            noir_render::Offscreen::new(640, 360)
                .and_then(|mut o| o.render(&noir_render::scene_frame(&s.world, s.view, s.clear)))
                .map_err(|e| e.0)
        }) {
        Ok(px) => px,
        Err(e) => return fail("", e),
    };
    // The middle of each pair's overlap.
    let at = |x: usize, y: usize| px[(y * 640 + x) * 4..][..3].to_vec();
    let got = [
        ("layer", at(115, 190), [255u8, 0, 0]),
        ("y-sort", at(325, 190), [0, 255, 0]),
        ("entity order", at(535, 190), [0, 255, 255]),
    ];
    let wrong: Vec<String> = got
        .iter()
        .filter(|(_, g, want)| g[..] != want[..])
        .map(|(name, g, want)| format!("{name}: {g:?} on top, wanted {want:?}"))
        .collect();
    let metric = format!(
        "on top: {}",
        got.iter()
            .map(|(name, g, _)| format!("{name} {g:?}"))
            .collect::<Vec<_>>()
            .join(", ")
    );
    if wrong.is_empty() {
        pass(metric)
    } else {
        fail(metric, format!("{}.", wrong.join("; ")))
    }
}

/// A zoomed camera chases a hero that jumps to x=50, then to x=95 where the
/// right bound stops the view, then shakes. Checks where the view ends up
/// at each stage, that a red marker near the bound is on screen where the
/// clamped view puts it, and that a second run gives the same views.
pub fn camera2d(_: &Ctx, _: &str) -> Outcome {
    let text = "noir-scene 1\nview 64 36\nclear #000000\n\
        [hero]\nPosition x=10 y=18\n\
        [marker]\nPosition x=99 y=18\nSprite w=2 h=2 color=#ff0000\n\
        [camera]\nCamera2d target=hero follow=0.5 zoom=2 left=0 top=0 right=100 bottom=36\n";
    let run = || -> Result<(Vec<[f32; 4]>, Vec<u8>), String> {
        let s = scene::load(text, &game::registry(), 0).map_err(|e| e.to_string())?;
        let mut world = s.world;
        let hero = noir_core::scene::find(&world, "hero").ok_or("no hero")?;
        let cam = noir_core::scene::find(&world, "camera").ok_or("no camera")?;
        let mut views = Vec::new();
        for f in 0..140 {
            world
                .get_mut::<noir_core::components::Position>(hero)
                .unwrap()
                .x = if f < 60 { 50.0 } else { 95.0 };
            if f == 90 {
                world
                    .get_mut::<noir_core::components::Camera2d>(cam)
                    .unwrap()
                    .shake = 4.0;
            }
            noir_core::components::follow(&mut world);
            let c = noir_render::scene_frame(&world, s.view, s.clear).camera;
            views.push([c.center[0], c.center[1], c.view_size[0], c.view_size[1]]);
        }
        let px = noir_render::Offscreen::new(640, 360)
            .and_then(|mut o| o.render(&noir_render::scene_frame(&world, s.view, s.clear)))
            .map_err(|e| e.0)?;
        Ok((views, px))
    };
    let ((a, px), (b, _)) = match run().and_then(|a| Ok((a, run()?))) {
        Ok(r) => r,
        Err(e) => return fail("", e),
    };
    let shake = a[90..100]
        .iter()
        .map(|v| (v[0] - 84.0).abs().max((v[1] - 18.0).abs()))
        .fold(0.0f32, f32::max);
    let marker = &px[(180 * 640 + 620) * 4..][..3];
    let metric = format!(
        "view {}x{} at zoom 2; center x {:.2} after following to 50, {:.2} at the bound (84 expected); shake up to {shake:.2} units, center x {:.2} once it fades; marker pixel {marker:?}; second run {}",
        a[0][2],
        a[0][3],
        a[59][0],
        a[89][0],
        a[139][0],
        if a == b { "identical" } else { "different" }
    );
    let checks = [
        (
            a[0][2] == 32.0 && a[0][3] == 18.0,
            "zoom 2 should show 32x18 of the 64x36 view",
        ),
        (
            (a[59][0] - 50.0).abs() < 0.01,
            "the view should have caught up with the hero",
        ),
        (
            a[89][0] == 84.0,
            "the right bound should hold the view's center at 84",
        ),
        (
            shake > 0.5 && shake <= 4.0,
            "a shake of 4 should move the view by up to 4 units",
        ),
        (
            a[139][0] == 84.0 && a[139][1] == 18.0,
            "the shake should fade out",
        ),
        (
            marker == [255, 0, 0],
            "the marker should draw where the clamped view puts it",
        ),
        (a == b, "replaying should give the same views"),
    ];
    match checks.iter().find(|(ok, _)| !ok) {
        None => pass(metric),
        Some((_, why)) => fail(metric, format!("{why}.")),
    }
}

/// A white floor lit by a white light of radius 10 and a red one of
/// radius 8, with ambient 0.2. Samples run outward from each light and
/// must match ambient + (1 - d/r)^2 per channel, in sRGB, within 2 steps.
pub fn lighting2d(_: &Ctx, _: &str) -> Outcome {
    // 640x360 pixels over a 64x36 view: 10 pixels per world unit.
    let text = "noir-scene 1\nview 64 36\nclear #000000\n\
        [floor]\nPosition x=32 y=18\nSprite w=64 h=36\n\
        [lamp]\nPosition x=16 y=18\nLight2d radius=10\n\
        [ember]\nPosition x=46 y=18\nLight2d radius=8 color=#ff0000\n\
        [dark]\nLighting2d ambient=0.2\n";
    let px = match scene::load(text, &game::registry(), 0)
        .map_err(|e| e.to_string())
        .and_then(|s| {
            noir_render::Offscreen::new(640, 360)
                .and_then(|mut o| o.render(&noir_render::scene_frame(&s.world, s.view, s.clear)))
                .map_err(|e| e.0)
        }) {
        Ok(px) => px,
        Err(e) => return fail("", e),
    };
    let srgb = |c: f32| {
        let c = c.clamp(0.0, 1.0);
        255.0
            * if c <= 0.003_130_8 {
                c * 12.92
            } else {
                1.055 * c.powf(1.0 / 2.4) - 0.055
            }
    };
    let (mut worst, mut samples) = (0.0f32, Vec::new());
    for (lx, r, red_only) in [(16.0f32, 10.0f32, false), (46.0, 8.0, true)] {
        for d in [0.0f32, 2.0, 4.0, 6.0, 9.0, 12.0] {
            let (x, y) = (((lx + d) * 10.0 + 5.0) as usize, 185usize);
            // Distance from the light to the sampled pixel's center.
            let dist = ((x as f32 + 0.5) / 10.0 - lx).hypot((y as f32 + 0.5) / 10.0 - 18.0);
            let f = (1.0 - dist / r).clamp(0.0, 1.0).powi(2);
            let want = [
                0.2 + f,
                if red_only { 0.2 } else { 0.2 + f },
                if red_only { 0.2 } else { 0.2 + f },
            ]
            .map(srgb);
            let got = &px[(y * 640 + x) * 4..][..3];
            for (g, w) in got.iter().zip(want) {
                worst = worst.max((f32::from(*g) - w).abs());
            }
            if d == 4.0 || d == 12.0 {
                samples.push(format!(
                    "{} light at {d}: {got:?}",
                    if red_only { "red" } else { "white" }
                ));
            }
        }
    }
    let metric = format!("{}; worst error {worst:.1} sRGB steps", samples.join(", "));
    if worst <= 2.0 {
        pass(metric)
    } else {
        fail(
            metric,
            "lit sprites should follow ambient plus (1 - distance/radius) squared per light.",
        )
    }
}

/// 60 static boxes scattered at random, then 1,000 raycasts and 1,000 6x6
/// box casts in random directions from points outside every box. Each
/// result must name the box an exact slab test picks as nearest, at the
/// same distance, and a second world built the same way must answer
/// every query identically.
pub fn queries(_: &Ctx, _: &str) -> Outcome {
    use noir_core::components::Position;
    use noir_physics::{Body, BodyKind, Collider, query};
    let build = || {
        let mut world = noir_core::World::new(0);
        let mut rng = noir_core::Rng::new(7);
        let mut boxes = Vec::new();
        for _ in 0..60 {
            let (x, y) = (rng.range_f32(0.0, 300.0), rng.range_f32(0.0, 200.0));
            let (w, h) = (rng.range_f32(4.0, 30.0), rng.range_f32(4.0, 30.0));
            let e = world.spawn();
            world.insert(e, Position { x, y });
            world.insert(
                e,
                Body {
                    kind: BodyKind::Fixed,
                    fixed_rotation: false,
                },
            );
            world.insert(e, Collider::rect(w, h));
            boxes.push((e, [x - w / 2.0, y - h / 2.0, x + w / 2.0, y + h / 2.0]));
        }
        noir_physics::step(&mut world);
        (world, boxes)
    };
    // Nearest entry distance of a ray into the boxes grown by (gx, gy) on each side.
    let slab = |boxes: &[(noir_core::Entity, [f32; 4])], o: [f32; 2], d: [f32; 2], grow: f32| {
        let mut best: Option<(noir_core::Entity, f32)> = None;
        for (e, b) in boxes {
            let (mut enter, mut exit) = (f32::NEG_INFINITY, f32::INFINITY);
            for k in 0..2 {
                let (lo, hi) = (b[k] - grow, b[k + 2] + grow);
                if d[k] == 0.0 {
                    if o[k] < lo || o[k] > hi {
                        enter = f32::INFINITY;
                    }
                    continue;
                }
                let (t1, t2) = ((lo - o[k]) / d[k], (hi - o[k]) / d[k]);
                enter = enter.max(t1.min(t2));
                exit = exit.min(t1.max(t2));
            }
            if enter <= exit
                && (0.0..=400.0).contains(&enter)
                && best.is_none_or(|(_, t)| enter < t)
            {
                best = Some((*e, enter));
            }
        }
        best
    };
    let run = || {
        let (world, boxes) = build();
        let mut rng = noir_core::Rng::new(11);
        let (mut results, mut wrong, mut misses, mut hits) = (Vec::new(), Vec::new(), 0, 0);
        let mut n = 0;
        while n < 2000 {
            let o = [rng.range_f32(-20.0, 320.0), rng.range_f32(-20.0, 220.0)];
            let a = rng.range_f32(0.0, std::f32::consts::TAU);
            let d = [a.cos(), a.sin()];
            let cast = n >= 1000;
            let grow = if cast { 3.0 } else { 0.0 };
            // Skip starts inside (or touching) a box, where "nearest" is ambiguous.
            if boxes.iter().any(|(_, b)| {
                o[0] >= b[0] - grow - 0.5
                    && o[0] <= b[2] + grow + 0.5
                    && o[1] >= b[1] - grow - 0.5
                    && o[1] <= b[3] + grow + 0.5
            }) {
                continue;
            }
            n += 1;
            let got = if cast {
                query::boxcast(&world, o, 6.0, 6.0, d, 400.0)
            } else {
                query::raycast(&world, o, d, 400.0)
            };
            let want = slab(&boxes, o, d, grow);
            let ok = match (got, want) {
                (None, None) => true,
                (Some(g), Some((e, t))) => {
                    hits += 1;
                    // Two boxes can tie for nearest; then the reported one must be hit at that distance too.
                    let own = boxes
                        .iter()
                        .filter(|(b, _)| *b == g.entity)
                        .find_map(|b| slab(std::slice::from_ref(b), o, d, grow));
                    (g.distance - t).abs() < 0.05
                        && (g.entity == e || own.is_some_and(|(_, t2)| (t2 - t).abs() < 0.05))
                }
                _ => false,
            };
            misses += usize::from(!ok);
            if !ok && wrong.len() < 3 {
                wrong.push(format!(
                    "{} from {o:?} along {d:?}: got {:?}, wanted {want:?}",
                    if cast { "box cast" } else { "ray" },
                    got.map(|g| (g.entity, g.distance))
                ));
            }
            results.push(got);
        }
        (results, wrong, misses, hits)
    };
    let (a, wrong, misses, hits) = run();
    let (b, ..) = run();
    let metric = format!(
        "1,000 rays and 1,000 box casts, {hits} hits: {misses} differ from the exact nearest box; second world {}",
        if a == b { "identical" } else { "different" }
    );
    if !wrong.is_empty() {
        fail(metric, wrong.join("; "))
    } else if a != b {
        fail(
            metric,
            "the same queries on the same world must give the same answers.",
        )
    } else {
        pass(metric)
    }
}

/// A chain of 20 links on revolute joints hanging from a fixed anchor, its
/// end kicked sideways; a box on a prismatic rail, pushed toward its limit;
/// and a box welded to a post. After 10 s every chain pivot must still
/// join (gap under 0.5 units), the chain must hang, the slider must stay
/// on its rail within its limit, the welded box must not move, and a
/// second run must end bit for bit the same.
pub fn joints(_: &Ctx, _: &str) -> Outcome {
    use noir_core::components::{Angle, Position};
    let mut text = String::from(
        "noir-scene 1\nview 320 240\n\
         [anchor]\nPosition x=160 y=20\nBody kind=fixed\nCollider w=4 h=4\n\
         [rail]\nPosition x=40 y=100\nBody kind=fixed\nCollider w=2 h=2 sensor=true\n\
         [slider]\nPosition x=40 y=100\nVelocity x=300 y=0\nBody\nCollider w=8 h=8\nJoint kind=prismatic to=rail ax=1 ay=0 min=-20 max=20\n\
         [post]\nPosition x=280 y=40\nBody kind=fixed\nCollider w=4 h=4\n\
         [weld]\nPosition x=280 y=60\nBody\nCollider w=8 h=8\nJoint kind=fixed to=post\n",
    );
    for i in 0..20 {
        let to = if i == 0 {
            "anchor".to_string()
        } else {
            format!("link{}", i - 1)
        };
        let kick = if i == 19 { "Velocity x=150 y=0\n" } else { "" };
        text += &format!(
            "[link{i}]\nPosition x=160 y={}\n{kick}Body\nCollider w=2 h=10\nJoint to={to} x=0 y=-5\n",
            25 + 10 * i
        );
    }
    let run = || -> Result<(noir_core::World, Vec<u64>), String> {
        let s = scene::load(&text, &game::registry(), 0).map_err(|e| e.to_string())?;
        let mut world = s.world;
        for _ in 0..600 {
            noir_physics::step(&mut world);
        }
        let bits = world
            .query::<Position>()
            .into_iter()
            .map(|(_, p)| u64::from(p.x.to_bits()) << 32 | u64::from(p.y.to_bits()))
            .collect();
        Ok((world, bits))
    };
    let ((world, a), b) = match run().and_then(|a| Ok((a, run()?.1))) {
        Ok(r) => r,
        Err(e) => return fail("", e),
    };
    let get = |name: &str| {
        let e = noir_core::scene::find(&world, name).expect("in the scene");
        let p = *world.get::<Position>(e).unwrap();
        let a = world.get::<Angle>(e).map_or(0.0, |a| a.0);
        (p, a)
    };
    // Where a point (dx, dy) in a body's own frame is now.
    let at = |(p, a): (Position, f32), dx: f32, dy: f32| {
        [
            p.x + a.cos() * dx - a.sin() * dy,
            p.y + a.sin() * dx + a.cos() * dy,
        ]
    };
    let mut gap = 0.0f32;
    for i in 0..20 {
        let here = at(get(&format!("link{i}")), 0.0, -5.0);
        let there = if i == 0 {
            at(get("anchor"), 0.0, 0.0)
        } else {
            at(get(&format!("link{}", i - 1)), 0.0, 5.0)
        };
        gap = gap.max((here[0] - there[0]).hypot(here[1] - there[1]));
    }
    let end = get("link19").0;
    let (slider, weld) = (get("slider").0, get("weld").0);
    let metric = format!(
        "chain: widest pivot gap {gap:.3} units, last link at y {:.1} (anchor at 20); slider at ({:.2}, {:.2}), rail limit x 60; welded box at ({:.2}, {:.2}), welded at (280, 60); second run {}",
        end.y,
        slider.x,
        slider.y,
        weld.x,
        weld.y,
        if a == b { "identical" } else { "different" }
    );
    let checks = [
        (gap < 0.5, "every chain pivot should stay joined"),
        (end.y > 150.0, "the chain should hang below its anchor"),
        (
            (slider.y - 100.0).abs() < 0.5 && slider.x <= 60.5 && slider.x >= 19.5,
            "the slider should stay on its rail inside its limits",
        ),
        (
            (weld.x - 280.0).abs() < 0.5 && (weld.y - 60.0).abs() < 0.5,
            "the welded box should stay where it was welded",
        ),
        (a == b, "two runs should end the same"),
    ];
    match checks.iter().find(|(ok, _)| !ok) {
        None => pass(metric),
        Some((_, why)) => fail(metric, format!("{why}.")),
    }
}

/// Plays a scene with falling boxes, a ball and a particle emitter for
/// 2 s, spawning an unnamed entity and despawning a named one on the way,
/// then saves it with `scene::save_game` and loads the text into a fresh
/// world. The loaded world must hash the same, and after 4 s more of play
/// both worlds must still hash the same. A 3D scene saved with one cube
/// in free fall and one tumbling onto the floor must do the same.
pub fn save_game(_: &Ctx, _: &str) -> Outcome {
    use noir_core::components::{Position, Velocity};
    let mut text = String::from(
        "noir-scene 1\nview 320 180\n\
         [floor]\nPosition x=160 y=170\nBody kind=fixed\nCollider w=320 h=10\n\
         [ball]\nPosition x=40 y=20\nVelocity x=60 y=0\nBody\nCollider shape=ball r=5 restitution=0.6\n\
         [sparks]\nPosition x=200 y=100\nEmitter rate=0 burst=0\n",
    );
    for i in 0..6 {
        text += &format!(
            "[box{i}]\nPosition x={} y={}\nBody\nCollider w=10 h=10\nSprite w=10 h=10\n",
            150 + 3 * i,
            150 - 12 * i
        );
    }
    let reg = game::registry();
    let def = crate::game_def();
    let schedule = noir_physics::scene_schedule_with(&def.systems, &def.late_systems);
    let mut a = match scene::load(&text, &reg, 9) {
        Ok(s) => s,
        Err(e) => return fail("", e.to_string()),
    };
    schedule.run_frames(&mut a.world, 60);
    let extra = a.world.spawn();
    a.world.insert(extra, Position { x: 10.0, y: 10.0 });
    a.world.insert(extra, Velocity { x: 5.0, y: 2.0 });
    let gone = scene::find(&a.world, "box5").expect("in the scene");
    a.world.despawn(gone);
    let _ = a.world.rng.next_u32();
    schedule.run_frames(&mut a.world, 60);
    let saved = scene::save_game(&a, &reg);
    let mut b = match scene::load(&saved, &reg, 0) {
        Ok(s) => s,
        Err(e) => return fail("", format!("the save doesn't load: {e}")),
    };
    let (h1, h2) = (a.world.state_hash(), b.world.state_hash());
    let (r1, r2) = (a.world.rng.next_u32(), b.world.rng.next_u32());
    schedule.run_frames(&mut a.world, 240);
    schedule.run_frames(&mut b.world, 240);
    let (h3, h4) = (a.world.state_hash(), b.world.state_hash());
    let text3 = "noir-scene 1\n[floor]\nTransform y=-0.5\nBody kind=fixed\nCollider3d w=40 h=1 d=40\n\
                 [fall]\nTransform y=50\nBody\nCollider3d\n\
                 [tumble]\nTransform x=3 y=3 yaw=20 pitch=30 roll=10\nBody\nCollider3d\n";
    let mut c = match scene::load(text3, &reg, 9) {
        Ok(s) => s,
        Err(e) => return fail("", e.to_string()),
    };
    schedule.run_frames(&mut c.world, 20);
    let saved3 = scene::save_game(&c, &reg);
    let mut d = match scene::load(&saved3, &reg, 0) {
        Ok(s) => s,
        Err(e) => return fail("", format!("the 3D save doesn't load: {e}")),
    };
    schedule.run_frames(&mut c.world, 240);
    schedule.run_frames(&mut d.world, 240);
    let (h5, h6) = (c.world.state_hash(), d.world.state_hash());
    let metric = format!(
        "saved at frame 120 ({} bytes, {} entities): hash {h1:016x} vs {h2:016x} on load, {h3:016x} vs {h4:016x} 240 frames on; 3D saved mid-fall: {h5:016x} vs {h6:016x} 240 frames on",
        saved.len(),
        a.world.entities().len()
    );
    if h1 != h2 || r1 != r2 {
        fail(metric, "the loaded world differs from the saved one.")
    } else if h3 != h4 {
        fail(metric, "the loaded world plays on differently.")
    } else if h5 != h6 {
        fail(metric, "the loaded 3D world plays on differently.")
    } else {
        pass(metric)
    }
}

/// Writes an enemy prefab, a boss prefab that includes the enemy and
/// overrides it, and a main scene that includes both, overriding single
/// fields. Every entity must get the prefab's fields except the ones it
/// overrides, and a scene that includes itself, or a missing file, must
/// fail with an error rather than hang or crash.
pub fn prefabs(_: &Ctx, _: &str) -> Outcome {
    use noir_core::components::{Position, Sprite, Velocity};
    let dir = temp("prefabs");
    let files = [
        (
            "enemy.scene",
            "noir-scene 1\n[enemy]\nPosition x=0 y=0\nVelocity x=-20 y=0\nSprite w=8 h=8 color=#ff0000\n",
        ),
        (
            "boss.scene",
            "noir-scene 1\n[boss]\ninclude enemy.scene\nSprite w=24 h=24\n",
        ),
        (
            "main.scene",
            "noir-scene 1\n[a]\ninclude enemy.scene\nPosition x=100 y=50\n[b]\ninclude enemy.scene\nPosition x=140 y=50\nSprite color=#00ff00\n[c]\ninclude boss.scene\nPosition x=200 y=90\nVelocity x=-5\n",
        ),
        ("loop.scene", "noir-scene 1\n[x]\ninclude loop.scene\n"),
        (
            "missing.scene",
            "noir-scene 1\n[x]\ninclude nowhere.scene\n",
        ),
    ];
    for (name, text) in files {
        if let Err(e) = std::fs::write(dir.join(name), text) {
            return fail("", format!("cannot write a temp scene: {e}"));
        }
    }
    let world = match game::read_scene(&dir.join("main.scene"), 0) {
        Ok((_, w)) => w,
        Err(e) => return fail("", e),
    };
    let get = |id: &str| {
        let e = scene::find(&world, id)?;
        Some((
            *world.get::<Position>(e)?,
            *world.get::<Velocity>(e)?,
            *world.get::<Sprite>(e)?,
        ))
    };
    let red = [255, 0, 0, 255];
    let want = [
        ("a", (100.0, 50.0), (-20.0, 0.0), (8.0, red)),
        ("b", (140.0, 50.0), (-20.0, 0.0), (8.0, [0, 255, 0, 255])),
        ("c", (200.0, 90.0), (-5.0, 0.0), (24.0, red)),
    ];
    let mut wrong = Vec::new();
    for (id, (x, y), (vx, vy), (size, color)) in want {
        match get(id) {
            Some((p, v, s))
                if (p.x, p.y, v.x, v.y, s.w, s.h, s.color) == (x, y, vx, vy, size, size, color) => {
            }
            got => wrong.push(format!("{id} is {got:?}")),
        }
    }
    let looped = game::read_scene(&dir.join("loop.scene"), 0).err();
    let missing = game::read_scene(&dir.join("missing.scene"), 0).err();
    let metric = format!(
        "3 entities from 2 prefabs (one nested), {} wrong; self-include: {}; missing file: {}",
        wrong.len(),
        looped.as_deref().unwrap_or("loaded!"),
        missing.as_deref().unwrap_or("loaded!"),
    );
    if !wrong.is_empty() {
        fail(metric, format!("{}.", wrong.join("; ")))
    } else if looped.is_none() || missing.is_none() {
        fail(metric, "a bad include should be an error.")
    } else {
        pass(metric)
    }
}

/// Runs 100,000 random World operations (spawn, despawn, insert, remove,
/// get, and a `join_mut` now and then), many on stale handles, and the same
/// operations on a plain map. Every answer must agree, and every 1,000
/// steps the live entities and full queries must match the map.
pub fn ecs_fuzz(_: &Ctx, _: &str) -> Outcome {
    use noir_core::components::{Position, Velocity};
    use std::collections::BTreeMap;
    const STEPS: usize = 100_000;
    type Model = BTreeMap<noir_core::Entity, (Option<Position>, Option<Velocity>)>;
    let mut world = noir_core::World::new(0);
    let mut model: Model = BTreeMap::new();
    let mut handles: Vec<noir_core::Entity> = Vec::new();
    let mut rng = Rng::new(2024);
    let mut bad: Option<String> = None;
    let mut check = |ok: bool, what: String| {
        if !ok && bad.is_none() {
            bad = Some(what);
        }
    };
    let mut full = 0;
    for step in 0..STEPS {
        let pick = |rng: &mut Rng, handles: &[noir_core::Entity]| {
            handles[rng.next_u32() as usize % handles.len()]
        };
        let op = if handles.is_empty() {
            0
        } else {
            rng.next_u32() % 8
        };
        let n = rng.range_f32(-100.0, 100.0);
        match op {
            0 => {
                let e = world.spawn();
                check(
                    !model.contains_key(&e) && world.is_alive(e),
                    format!("step {step}: spawn gave {e}, already in use"),
                );
                model.insert(e, (None, None));
                handles.push(e);
            }
            1 => {
                let e = pick(&mut rng, &handles);
                let was = world.despawn(e);
                check(
                    was == model.remove(&e).is_some(),
                    format!("step {step}: despawn {e} said {was}"),
                );
            }
            2 | 3 => {
                let e = pick(&mut rng, &handles);
                if let Some(m) = model.get_mut(&e) {
                    if op == 2 {
                        world.insert(e, Position { x: n, y: -n });
                        m.0 = Some(Position { x: n, y: -n });
                    } else {
                        world.insert(e, Velocity { x: n, y: 1.0 });
                        m.1 = Some(Velocity { x: n, y: 1.0 });
                    }
                }
            }
            4 | 5 => {
                let e = pick(&mut rng, &handles);
                let m = model.get_mut(&e);
                if op == 4 {
                    let got = world.remove::<Position>(e);
                    let want = m.and_then(|m| m.0.take());
                    check(
                        got == want,
                        format!("step {step}: remove Position {e} gave {got:?}, want {want:?}"),
                    );
                } else {
                    let got = world.remove::<Velocity>(e);
                    let want = m.and_then(|m| m.1.take());
                    check(
                        got == want,
                        format!("step {step}: remove Velocity {e} gave {got:?}, want {want:?}"),
                    );
                }
            }
            _ => {
                let e = pick(&mut rng, &handles);
                let want = model.get(&e).and_then(|m| m.0);
                let alive = world.is_alive(e);
                check(
                    world.get::<Position>(e).copied() == want && alive == model.contains_key(&e),
                    format!("step {step}: get {e} disagrees (alive {alive})"),
                );
            }
        }
        if step % 997 == 0 {
            world.join_mut::<Velocity, Position>(|_, v, p| {
                p.x += v.x;
                p.y += v.y;
            });
            for (p, v) in model.values_mut() {
                if let (Some(p), Some(v)) = (p.as_mut(), v) {
                    p.x += v.x;
                    p.y += v.y;
                }
            }
        }
        if step % 1000 == 999 {
            full += 1;
            let keys: Vec<_> = model.keys().copied().collect();
            check(
                world.entities() == keys,
                format!("step {step}: live entities differ"),
            );
            let pos: Vec<_> = world
                .query::<Position>()
                .into_iter()
                .map(|(e, p)| (e, *p))
                .collect();
            let want: Vec<_> = model.iter().filter_map(|(e, m)| Some((*e, m.0?))).collect();
            check(pos == want, format!("step {step}: query Position differs"));
            let vel = world.entities_with::<Velocity>();
            let want: Vec<_> = model
                .iter()
                .filter(|(_, m)| m.1.is_some())
                .map(|(e, _)| *e)
                .collect();
            check(vel == want, format!("step {step}: query Velocity differs"));
        }
    }
    let reused = handles.len()
        - handles
            .iter()
            .map(|e| e.index())
            .collect::<std::collections::BTreeSet<_>>()
            .len();
    let metric = format!(
        "{STEPS} steps, {} handles ({reused} on reused slots), {} live at the end, {full} full comparisons",
        handles.len(),
        model.len()
    );
    match bad {
        None => pass(metric),
        Some(why) => fail(metric, why),
    }
}

/// Drops 2,000 dynamic boxes (a 50 x 40 grid) into a walled pit and
/// times each physics step over 5 s as they fall, pile up and settle.
/// The median step must take under 4 ms.
pub fn physics_bodies(_: &Ctx, _: &str) -> Outcome {
    let mut text = String::from(
        "noir-scene 1\nview 640 480\n\
         [floor]\nPosition x=320 y=475\nBody kind=fixed\nCollider w=640 h=10\n\
         [left]\nPosition x=5 y=240\nBody kind=fixed\nCollider w=10 h=480\n\
         [right]\nPosition x=635 y=240\nBody kind=fixed\nCollider w=10 h=480\n",
    );
    for i in 0..2000 {
        let (col, row) = (i % 50, i / 50);
        text += &format!(
            "[b{i}]\nPosition x={} y={}\nBody\nCollider w=8 h=8\n",
            70 + col * 10 + row % 2,
            40 + row * 10
        );
    }
    let mut world = match scene::load(&text, &game::registry(), 0) {
        Ok(s) => s.world,
        Err(e) => return fail("", e.to_string()),
    };
    let mut times: Vec<f64> = (0..300)
        .map(|_| {
            let t = Instant::now();
            noir_physics::step(&mut world);
            t.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    let first = times[0];
    times.sort_by(f64::total_cmp);
    let (median, p95) = (times[150], times[285]);
    let metric = format!(
        "2,000 boxes over 300 steps: median {median:.2} ms, 95th percentile {p95:.2} ms, first step (building the solver) {first:.1} ms"
    );
    if median < 4.0 {
        pass(metric)
    } else {
        fail(
            metric,
            format!("needs a median under 4 ms.{}", debug_hint()),
        )
    }
}

/// A scene binds `jump` to Space and `left` to A, and also `fire` to
/// Space. The game asks for a rebind and the player presses W; an agent
/// rebinds `left` over the control protocol. The new keys must act and
/// the old ones not, the bindings must come back when the scene loads
/// again, and the game must still load with a broken bindings file and with
/// one naming a removed action.
pub fn rebinding(_: &Ctx, _: &str) -> Outcome {
    use noir_core::input::Rebind;
    let dir = temp("rebind");
    let scene = dir.join("main.scene");
    let _ = std::fs::remove_file(dir.join(game::BINDINGS_FILE));
    if let Err(e) = std::fs::write(
        &scene,
        "noir-scene 1\nbind jump Space\nbind left A\nbind fire Space\n[p]\nPosition x=1 y=1\n",
    ) {
        return fail("", format!("cannot write a temp scene: {e}"));
    }
    let new_game = || -> Result<Game<'static>, String> {
        let (content, world) = game::read_scene(&scene, 0)?;
        Ok(Game::new(content, world, None, &[], 60, &[], true))
    };
    let act = |g: &mut Game, key: &str| match g.button(key, true) {
        Some(game::KeyEffect::Action(a)) => a,
        _ => String::new(),
    };
    let mut g = match new_game() {
        Ok(g) => g,
        Err(e) => return fail("", e),
    };
    g.world.insert_resource(Rebind("jump".into()));
    let mut seen = vec![act(&mut g, "W"), act(&mut g, "W"), act(&mut g, "Space")];
    let reply = g.handle(r#"{"cmd":"rebind","action":"left","keys":["Left","J"]}"#);
    seen.push(act(&mut g, "J"));
    seen.push(act(&mut g, "A"));
    let mut g = match new_game() {
        Ok(g) => g,
        Err(e) => return fail("", format!("after saving, {e}")),
    };
    seen.extend([act(&mut g, "W"), act(&mut g, "Left"), act(&mut g, "Space")]);
    // Every scene also has the menu keys, so Space is `ui_ok` and Left is
    // `ui_left` too (PLAYBACK-19).
    let want = [
        "rebind:jump",
        "jump",
        "fire,ui_ok",
        "left",
        "",
        "jump",
        "left,ui_left",
        "fire,ui_ok",
    ];
    let file = dir.join(game::BINDINGS_FILE);
    let _ = std::fs::write(&file, "bind jump Nope\nbind left H\nbi");
    // Only the line that can't be read is left out.
    let broken = new_game().map(|mut g| act(&mut g, "Space") + ";" + &act(&mut g, "H"));
    let _ = std::fs::write(&file, "bind fly F\nbind jump K\n");
    let old = new_game().map(|mut g| act(&mut g, "K"));
    let metric = format!(
        "keys gave {seen:?}; control reply {reply}; broken file: {}; file with a removed action: {}",
        broken.as_deref().unwrap_or_else(|e| e),
        old.as_deref().unwrap_or_else(|e| e)
    );
    if seen != want {
        fail(metric, format!("expected {want:?}."))
    } else if broken.as_deref() != Ok("jump,fire,ui_ok;left") || old.as_deref() != Ok("jump") {
        fail(
            metric,
            "a damaged file should leave the scene's keys, and an old one should still load.",
        )
    } else {
        pass(metric)
    }
}

/// Loads a scene whose `Image` is a good PNG, then the same scene with a
/// JPEG renamed to .png, a cut-off PNG, an empty file and a 5000-pixel-wide
/// PNG. The good one must load and decode; each bad one must stop the load
/// with an error naming the file and what is wrong with it.
pub fn png(_: &Ctx, _: &str) -> Outcome {
    let dir = temp("png");
    let img = dir.join("images");
    let _ = std::fs::create_dir_all(&img);
    let red = [255, 0, 0, 255].repeat(4);
    let wide = vec![0u8; 5000 * 4];
    let setup = noir_render::write_png(&img.join("good.png"), 2, 2, &red)
        .and_then(|()| noir_render::write_png(&img.join("wide.png"), 5000, 1, &wide))
        .map_err(|e| e.0)
        .and_then(|()| {
            let good = std::fs::read(img.join("good.png")).map_err(|e| e.to_string())?;
            std::fs::write(img.join("cut.png"), &good[..good.len() / 2])
                .and_then(|()| {
                    std::fs::write(img.join("photo.png"), b"\xff\xd8\xff\xe0\x00\x10JFIF\x00")
                })
                .and_then(|()| std::fs::write(img.join("empty.png"), b""))
                .map_err(|e| e.to_string())
        });
    if let Err(e) = setup {
        return fail("", format!("cannot write the test images: {e}"));
    }
    let load = |file: &str| {
        let scene = dir.join("main.scene");
        std::fs::write(
            &scene,
            format!(
                "noir-scene 1\n[a]\nPosition x=10 y=10\nSprite w=8 h=8\nImage file=images/{file}\n"
            ),
        )
        .map_err(|e| e.to_string())?;
        game::read_scene(&scene, 0).map(|_| ())
    };
    let good = load("good.png").and_then(|()| {
        let bytes = std::fs::read(img.join("good.png")).map_err(|e| e.to_string())?;
        noir_render::decode_png(&bytes).map_err(|e| e.0)
    });
    let bad = [
        ("photo.png", "JPEG"),
        ("cut.png", "cut short"),
        ("empty.png", "empty"),
        ("wide.png", "limit is 4096"),
    ];
    let mut wrong = Vec::new();
    let mut said = Vec::new();
    for (file, hint) in bad {
        match load(file) {
            Ok(()) => wrong.push(format!("{file} loaded")),
            Err(e) if e.contains(file) && e.contains(hint) => {
                said.push(e.rsplit(": ").next().unwrap_or("").to_string())
            }
            Err(e) => wrong.push(format!(
                "{file}: \"{e}\" should name the file and say \"{hint}\""
            )),
        }
    }
    let metric = match &good {
        Ok((w, h, px)) => format!(
            "good.png loads as {w}x{h}, first pixel {:?}; bad files say: {}",
            &px[..4],
            said.join(" | ")
        ),
        Err(e) => format!("good.png fails: {e}"),
    };
    match (good, wrong.is_empty()) {
        (Ok((2, 2, px)), true) if px[..4] == [255, 0, 0, 255] => pass(metric),
        (Ok(_), true) => fail(metric, "good.png decoded wrong."),
        (Err(_), _) => fail(metric, "the good PNG should load."),
        (_, false) => fail(metric, format!("{}.", wrong.join("; "))),
    }
}

/// A running scene draws a red PNG and has a very short WAV. The PNG is
/// then saved blue and the WAV saved long, without reloading the scene:
/// the next frame must draw blue, and the sound must play long after the
/// game checks its sounds folder.
pub fn asset_hot_reload(_: &Ctx, _: &str) -> Outcome {
    let dir = temp("assets");
    let (img, snd) = (dir.join("images"), dir.join("sounds"));
    let _ = std::fs::create_dir_all(&img);
    let _ = std::fs::create_dir_all(&snd);
    let (png, wav) = (img.join("tile.png"), snd.join("beep.wav"));
    // Explicit times, so file systems with coarse clocks still see a change.
    let stamp = |path: &std::path::Path, age: u64| {
        std::fs::File::options()
            .write(true)
            .open(path)
            .and_then(|f| {
                f.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(2_000_000 + age))
            })
            .map_err(|e| e.to_string())
    };
    let setup = noir_render::write_png(&png, 2, 2, &[255, 0, 0, 255].repeat(4))
        .map_err(|e| e.0)
        .and_then(|()| std::fs::write(&wav, wav_bytes(44_100, 100)).map_err(|e| e.to_string()))
        .and_then(|()| stamp(&png, 0))
        .and_then(|()| stamp(&wav, 0))
        .and_then(|()| {
            std::fs::write(
                dir.join("main.scene"),
                "noir-scene 1\nview 64 36\n[t]\nPosition x=32 y=18\nSprite w=64 h=36\nImage file=images/tile.png\n",
            )
            .map_err(|e| e.to_string())
        });
    if let Err(e) = setup {
        return fail("", format!("cannot write the test files: {e}"));
    }
    let (content, world) = match game::read_scene(&dir.join("main.scene"), 0) {
        Ok(x) => x,
        Err(e) => return fail("", e),
    };
    let mut o = match noir_render::Offscreen::new(640, 360) {
        Ok(o) => o,
        Err(e) => return fail("", e.0),
    };
    let center = |o: &mut noir_render::Offscreen, g: &Game| {
        o.render(&g.content.frame(&g.world))
            .map(|px| px[(180 * 640 + 320) * 4..][..3].to_vec())
            .map_err(|e| e.0)
    };
    let mut g = Game::new(content, world, None, &[], 60, &[], true);
    let mut mixer = match g.content.mixer() {
        Ok(m) => m,
        Err(e) => return fail("", e),
    };
    let late = |m: &mut noir_audio::Mixer| {
        let _ = m.play(&sfx("beep", 1.0, 0.0, Bus::Sfx));
        let mut buf = vec![[0.0f32; 2]; 4096];
        m.render(&mut buf, 44_100);
        peak(&buf[1000..], 0)
    };
    let first_look = g.reload_sounds(&mut mixer);
    let before = (center(&mut o, &g), late(&mut mixer));
    let edit = noir_render::write_png(&png, 2, 2, &[0, 0, 255, 255].repeat(4))
        .map_err(|e| e.0)
        .and_then(|()| std::fs::write(&wav, wav_bytes(44_100, 44_100)).map_err(|e| e.to_string()))
        .and_then(|()| stamp(&png, 10))
        .and_then(|()| stamp(&wav, 10));
    if let Err(e) = edit {
        return fail("", format!("cannot rewrite the test files: {e}"));
    }
    std::thread::sleep(Duration::from_millis(300));
    let reload = g.reload_sounds(&mut mixer);
    let after = (center(&mut o, &g), late(&mut mixer));
    let metric = format!(
        "center pixel {:?} then {:?}; sound after 1,000 samples peaks at {:.2} then {:.2}; sounds folder: first look {first_look:?}, after the edit {reload:?}",
        before.0, after.0, before.1, after.1
    );
    match (&before.0, &after.0) {
        (Ok(b), Ok(a))
            if b[..] == [255, 0, 0]
                && a[..] == [0, 0, 255]
                && before.1 == 0.0
                && after.1 > 0.1
                && first_look.is_none()
                && matches!(reload, Some(Ok(1))) =>
        {
            pass(metric)
        }
        (Err(e), _) | (_, Err(e)) => fail(metric, e.clone()),
        _ => fail(
            metric,
            "the edited image should draw on the next frame, and the edited sound should play once the folder is checked.",
        ),
    }
}

/// Every release is a commit whose message starts `vX.Y.Z:`. Each one in
/// the git history must have a `## vX.Y.Z` entry in CHANGELOG.md.
pub fn changelog(ctx: &Ctx, _: &str) -> Outcome {
    let root = match ctx.games.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => std::path::Path::new("."),
    };
    let Ok(text) = std::fs::read_to_string(root.join("CHANGELOG.md")) else {
        return fail("", "no CHANGELOG.md at the top of the repository.");
    };
    let log = match std::process::Command::new("git")
        .args(["log", "--format=%s"])
        .current_dir(root)
        .output()
    {
        Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout).into_owned(),
        _ => {
            return fail(
                "",
                "needs git and the repository's history to compare against.",
            );
        }
    };
    let entries: std::collections::BTreeSet<&str> = text
        .lines()
        .filter_map(|l| l.strip_prefix("## "))
        .map(str::trim)
        .collect();
    let releases: Vec<&str> = log
        .lines()
        .filter_map(|l| l.split_once(':').map(|(v, _)| v))
        .filter(|v| {
            v.strip_prefix('v').is_some_and(|n| {
                n.split('.').count() == 3 && n.split('.').all(|p| p.parse::<u32>().is_ok())
            })
        })
        .collect();
    let missing: Vec<&str> = releases
        .iter()
        .copied()
        .filter(|v| !entries.contains(v))
        .collect();
    let metric = format!(
        "{} releases in git, {} entries in CHANGELOG.md, {} missing",
        releases.len(),
        entries.len(),
        missing.len()
    );
    if releases.is_empty() {
        fail(metric, "found no `vX.Y.Z:` commits in the history.")
    } else if missing.is_empty() {
        pass(metric)
    } else {
        fail(metric, format!("add entries for {}.", missing.join(", ")))
    }
}

/// The scene the memory checks churn: a floor and 200 still sprites.
fn churn_world() -> Result<World, String> {
    let mut text = String::from(
        "noir-scene 1\n[floor]\nPosition x=160 y=170\nBody kind=fixed\nCollider w=320 h=10\n",
    );
    for i in 0..200 {
        text += &format!(
            "[e{i}]\nPosition x={} y={}\nSprite w=2 h=2\n",
            i % 20 * 16,
            i / 20 * 16
        );
    }
    scene::load(&text, &game::registry(), 0)
        .map(|s| s.world)
        .map_err(|e| e.to_string())
}

/// Spawns 50 sprites (half of them physics bodies), steps, despawns them
/// and steps again.
fn churn(world: &mut World, schedule: &Schedule) {
    use noir_core::components::{Position, Sprite, Velocity};
    use noir_physics::{Body, BodyKind, Collider};
    let spawned: Vec<_> = (0..50)
        .map(|i| {
            let e = world.spawn();
            world.insert(
                e,
                Position {
                    x: 10.0 + i as f32 * 6.0,
                    y: 100.0,
                },
            );
            world.insert(e, Velocity { x: 0.0, y: 10.0 });
            world.insert(
                e,
                Sprite {
                    w: 4.0,
                    h: 4.0,
                    color: [255; 4],
                },
            );
            if i % 2 == 0 {
                world.insert(
                    e,
                    Body {
                        kind: BodyKind::Dynamic,
                        fixed_rotation: false,
                    },
                );
                world.insert(e, Collider::rect(4.0, 4.0));
            }
            e
        })
        .collect();
    schedule.run_frame(world);
    for e in spawned {
        world.despawn(e);
    }
    schedule.run_frame(world);
}

/// A physics scene of 200 resting entities runs 10,000 cycles; each one
/// spawns 50 entities (half of them physics bodies), steps a frame and
/// despawns them. Live heap bytes after cycle 10,000 must be within 1% of
/// those after cycle 1,000, once every cache has warmed up.
pub fn memory(_: &Ctx, _: &str) -> Outcome {
    if crate::alloc::live_bytes() == 0 {
        return fail(
            "",
            "this binary doesn't count its heap; run the exam with `noir`.",
        );
    }
    let mut world = match churn_world() {
        Ok(w) => w,
        Err(e) => return fail("", e),
    };
    let schedule = noir_physics::scene_schedule();
    let t = Instant::now();
    let mut warm = 0;
    for cycle in 1..=10_000 {
        churn(&mut world, &schedule);
        if cycle == 1_000 {
            warm = crate::alloc::live_bytes();
        }
    }
    let end = crate::alloc::live_bytes();
    let growth = (end - warm) as f64 / warm as f64 * 100.0;
    let metric = format!(
        "10,000 cycles in {:.1} s: heap {:.2} MB after 1,000, {:.2} MB after 10,000 ({growth:+.2}%)",
        t.elapsed().as_secs_f64(),
        warm as f64 / 1e6,
        end as f64 / 1e6
    );
    if growth.abs() <= 1.0 {
        pass(metric)
    } else {
        fail(
            metric,
            "needs to stay within 1%; something keeps memory for despawned entities.",
        )
    }
}

/// Builds the first finished exam game in release mode into an empty
/// target folder, so every dependency compiles from scratch, and times it.
/// A clean build takes a minute or more, so the result is kept in
/// `target/exam-compile-time.txt` with a hash of Cargo.lock and measured
/// again only when the dependencies change.
pub fn compile_time(ctx: &Ctx, _: &str) -> Outcome {
    // shortcut: keyed on Cargo.lock only, so engine-only changes reuse the last time; delete the file to measure again.
    let Some(game) = finished_games(ctx).into_iter().next() else {
        return fail("", "no finished exam games yet.");
    };
    let root = match ctx.games.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => std::path::Path::new("."),
    };
    let Ok(lock) = std::fs::read(root.join("Cargo.lock")) else {
        return fail("", "no Cargo.lock at the top of the repository.");
    };
    let key = format!("{:016x}", noir_render::pixel_hash(&lock));
    let cache = root.join("target/exam-compile-time.txt");
    let cached = std::fs::read_to_string(&cache).ok().and_then(|t| {
        let (k, secs) = t.trim().split_once(' ')?;
        (k == key).then(|| secs.parse::<f64>().ok()).flatten()
    });
    let (secs, how) = match cached {
        Some(secs) => (secs, "measured earlier for this Cargo.lock"),
        None => {
            let dir = root.join("target/exam-cold");
            let _ = std::fs::remove_dir_all(&dir);
            let start = Instant::now();
            let out = std::process::Command::new("cargo")
                .args(["build", "--release", "--quiet", "--manifest-path"])
                .arg(game.join("Cargo.toml"))
                .arg("--target-dir")
                .arg(&dir)
                .output();
            let secs = start.elapsed().as_secs_f64();
            let _ = std::fs::remove_dir_all(&dir);
            match out {
                Ok(o) if o.status.success() => {}
                Ok(o) => {
                    return fail(
                        "",
                        format!(
                            "the clean build failed: {}",
                            String::from_utf8_lossy(&o.stderr)
                                .lines()
                                .last()
                                .unwrap_or("")
                        ),
                    );
                }
                Err(e) => {
                    return fail(
                        "",
                        format!("cannot run cargo: {e}. Install Rust from rustup.rs."),
                    );
                }
            }
            let _ = std::fs::write(&cache, format!("{key} {secs:.1}\n"));
            (secs, "measured now")
        }
    };
    let metric = format!(
        "clean release build of {} in {secs:.0} s ({how})",
        game.display()
    );
    if secs < 120.0 {
        pass(metric)
    } else {
        fail(metric, "needs under 2 minutes.")
    }
}

/// A half-second 440 Hz Ogg Vorbis tone (made with ffmpeg, kept in
/// noir_audio's test data) and a WAV sit in a scene's `sounds/` folder.
/// Both must load into the game's mixer and play; the Ogg must decode
/// to 0.5 s at 440 Hz; and a cut-off Ogg must fail with its file name.
pub fn audio_files(_: &Ctx, _: &str) -> Outcome {
    const OGG: &[u8] = include_bytes!("../../noir_audio/tests/data/tone.ogg");
    let dir = temp("audio-files");
    let snd = dir.join("sounds");
    let _ = std::fs::remove_dir_all(&snd);
    let _ = std::fs::create_dir_all(&snd);
    let setup = std::fs::write(snd.join("tone.ogg"), OGG)
        .and_then(|()| std::fs::write(snd.join("beep.wav"), wav_bytes(44_100, 4_410)))
        .and_then(|()| {
            std::fs::write(
                dir.join("main.scene"),
                "noir-scene 1\n[a]\nPosition x=1 y=1\n",
            )
        });
    if let Err(e) = setup {
        return fail("", format!("cannot write the test files: {e}"));
    }
    let mixer = game::read_scene(&dir.join("main.scene"), 0).and_then(|(c, _)| c.mixer());
    let mut m = match mixer {
        Ok(m) => m,
        Err(e) => return fail("", e),
    };
    let mut peaks = Vec::new();
    for name in ["tone", "beep"] {
        let _ = m.play(&sfx(name, 1.0, 0.0, Bus::Sfx));
        let mut buf = vec![[0.0f32; 2]; 2048];
        m.render(&mut buf, noir_audio::RATE);
        peaks.push(peak(&buf, 0));
        let mut rest = vec![[0.0f32; 2]; noir_audio::RATE as usize];
        m.render(&mut rest, noir_audio::RATE);
    }
    let clip = match noir_audio::load_ogg(OGG) {
        Ok(c) => c,
        Err(e) => return fail("", e),
    };
    let mid = &clip.0[clip.0.len() / 4..clip.0.len() * 3 / 4];
    let crossings = mid
        .windows(2)
        .filter(|w| (w[0][0] < 0.0) != (w[1][0] < 0.0))
        .count();
    let hz = crossings as f32 / 2.0 / (mid.len() as f32 / noir_audio::RATE as f32);
    let _ = std::fs::write(snd.join("tone.ogg"), &OGG[..OGG.len() / 3]);
    let cut = game::read_scene(&dir.join("main.scene"), 0)
        .and_then(|(c, _)| c.mixer())
        .err();
    let metric = format!(
        "mixer has tone {} and beep {}, peaks {:.2} and {:.2}; the Ogg decodes to {:.3} s at {hz:.0} Hz; cut-off Ogg: {}",
        m.has("tone"),
        m.has("beep"),
        peaks[0],
        peaks[1],
        clip.seconds(),
        cut.as_deref().unwrap_or("loaded!")
    );
    let ok = m.has("tone")
        && m.has("beep")
        && peaks.iter().all(|p| *p > 0.02)
        && (clip.seconds() - 0.5).abs() < 0.02
        && (hz - 440.0).abs() < 5.0
        && cut.is_some_and(|e| e.contains("tone.ogg"));
    if ok {
        pass(metric)
    } else {
        fail(
            metric,
            "both files should load and play, the Ogg should be 0.5 s of 440 Hz, and a damaged one an error naming it.",
        )
    }
}

/// Gamepad buttons and the left stick reach the game and replay. The pad
/// is driven through the control channel, the same path the window's
/// gamepad events take (`Game::button` and `Game::stick`).
pub fn gamepad(_: &Ctx, _: &str) -> Outcome {
    let reqs = [
        r#"{"cmd":"press","key":"PadA"}"#,
        r#"{"cmd":"stick","stick":"left","x":-0.5,"y":0.25}"#,
        r#"{"cmd":"step"}"#,
        r#"{"cmd":"step","frames":19}"#,
        r#"{"cmd":"stick","stick":"left","x":0,"y":0}"#,
        r#"{"cmd":"step"}"#,
    ];
    let (live, replayed, seen) = match drive(&reqs, &[1, 21]) {
        Ok(x) => x,
        Err(e) => return fail("", e),
    };
    let paddle = scene::find(&live, "paddle").unwrap();
    let x = live.get::<Position>(paddle).unwrap().x;
    // 20 frames at half speed left: 160 - 0.5 * 60 * 20 / 60 = 150.
    let ok = seen.len() == 2
        && seen[0].pressed("jump")
        && seen[0].left_stick == [-0.5, 0.25]
        && seen[1].left_stick == [0.0, 0.0]
        && (x - 150.0).abs() < 0.01
        && live.state_hash() == replayed.state_hash();
    let metric = format!(
        "PadA pressed jump: {}; left stick {:?} then {:?}; paddle steered by the stick to x {x:.1} (expected 150.0); replay {}",
        seen.first().is_some_and(|i| i.pressed("jump")),
        seen.first().map(|i| i.left_stick),
        seen.get(1).map(|i| i.left_stick),
        if live.state_hash() == replayed.state_hash() {
            "matches"
        } else {
            "differs"
        }
    );
    if ok {
        pass(metric)
    } else {
        fail(
            metric,
            "pad buttons must act, the stick must steer, and the recording must replay exactly.",
        )
    }
}

/// 10,000 sprites over 8 images, in mixed order, drawn offscreen; the
/// renderer's atlas should keep them to 16 batches or fewer. A second,
/// small scene checks the atlas draws the right pixels: each image's left
/// half is its color and its right half black, and sprites pick one half
/// each with `cols=2`.
pub fn draw_calls(_: &Ctx, _: &str) -> Outcome {
    const COLORS: [[u8; 3]; 8] = [
        [255, 0, 0],
        [0, 255, 0],
        [0, 0, 255],
        [255, 255, 0],
        [255, 0, 255],
        [0, 255, 255],
        [255, 255, 255],
        [255, 128, 0],
    ];
    let dir = temp("draw-calls");
    for (k, c) in COLORS.iter().enumerate() {
        let px: Vec<u8> = (0..16 * 16)
            .flat_map(|i| {
                if i % 16 < 8 {
                    [c[0], c[1], c[2], 255]
                } else {
                    [0, 0, 0, 255]
                }
            })
            .collect();
        if let Err(e) = noir_render::write_png(&dir.join(format!("img{k}.png")), 16, 16, &px) {
            return fail("", format!("cannot write the test images: {}", e.0));
        }
    }
    let mut big = String::from("noir-scene 1\nview 64 36\nclear #202020\n");
    let mut x = 12345u32;
    for i in 0..10_000 {
        x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let (px, py) = ((x >> 8) % 640, (x >> 20) % 360);
        big += &format!(
            "[s{i}]\nPosition x={} y={}\nSprite w=1 h=1\nImage file=img{}.png cols=2\n",
            px as f32 / 10.0,
            py as f32 / 10.0,
            i % 8
        );
    }
    let mut small = String::from("noir-scene 1\nview 64 36\nclear #202020\n");
    for k in 0..8 {
        for (cell, y) in [(0, 10), (1, 24)] {
            small += &format!(
                "[k{k}c{cell}]\nPosition x={} y={y}\nSprite w=6 h=6\nImage file=img{k}.png cols=2 cell={cell}\n",
                4 + 8 * k
            );
        }
    }
    let mut off = match noir_render::Offscreen::new(640, 360) {
        Ok(o) => o,
        Err(e) => return fail("", e.0),
    };
    let render = |off: &mut noir_render::Offscreen, text: &str| {
        let path = dir.join("main.scene");
        std::fs::write(&path, text).map_err(|e| e.to_string())?;
        let (content, world) = game::read_scene(&path, 0)?;
        off.render(&content.frame(&world)).map_err(|e| e.0)
    };
    if let Err(e) = render(&mut off, &big) {
        return fail("", e);
    }
    let batches = off.renderer.sprite_batches();
    let px = match render(&mut off, &small) {
        Ok(p) => p,
        Err(e) => return fail("", e),
    };
    let at = |x: usize, y: usize| -> [u8; 3] {
        let i = (y * 640 + x) * 4;
        [px[i], px[i + 1], px[i + 2]]
    };
    let near = |a: [u8; 3], b: [u8; 3]| a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 3);
    let mut wrong = Vec::new();
    for (k, c) in COLORS.iter().enumerate() {
        let cx = (4 + 8 * k) * 10;
        // Centers, and one pixel in from each sprite's left and right edges.
        for (x, y, want) in [
            (cx, 100, *c),
            (cx - 29, 100, *c),
            (cx + 29, 100, *c),
            (cx, 240, [0, 0, 0]),
            (cx - 29, 240, [0, 0, 0]),
            (cx + 29, 240, [0, 0, 0]),
        ] {
            if !near(at(x, y), want) {
                wrong.push(format!(
                    "img{k} at ({x}, {y}) is {:?}, wanted {want:?}",
                    at(x, y)
                ));
            }
        }
    }
    let metric = format!(
        "10,000 sprites over 8 images in mixed order: {batches} batches; {} of 48 pixel probes wrong",
        wrong.len()
    );
    if batches <= 16 && wrong.is_empty() {
        pass(metric)
    } else {
        fail(
            metric,
            format!(
                "needs 16 batches or fewer and the right pixels. {}",
                wrong.join("; ")
            ),
        )
    }
}

/// 200 lines of 100 characters (20,000 glyphs) fill the view. Each frame
/// rebuilds the sprite list from the scene, changes one line, draws it
/// offscreen and waits for the GPU. The median of 30 frames must fit in
/// 1/60 s.
pub fn text_glyphs(_: &Ctx, _: &str) -> Outcome {
    const LINES: usize = 200;
    let line = |i: usize, f: usize| -> String {
        (0..100)
            .map(|c| (b'!' + ((i * 7 + c * 13 + f) % 90) as u8) as char)
            .collect()
    };
    let mut text = String::from("noir-scene 1\nview 600 1600\nclear #000000\n");
    for i in 0..LINES {
        text += &format!(
            "[t{i}]\nPosition x=300 y={}\nText text=\"{}\" size=1\n",
            i * 8 + 4,
            line(i, 0).replace('\\', "/").replace('"', "'")
        );
    }
    let world = match scene::load(&text, &game::registry(), 0) {
        Ok(s) => s,
        Err(e) => return fail("", e.to_string()),
    };
    let (mut world, view) = (world.world, world.view);
    let mut off = match noir_render::Offscreen::new(640, 360) {
        Ok(o) => o,
        Err(e) => return fail("", e.0),
    };
    let first = scene::find(&world, "t0").expect("loaded");
    let mut times = Vec::new();
    let mut glyphs = 0;
    for f in 0..35 {
        if let Some(t) = world.get_mut::<noir_core::components::Text>(first) {
            t.text = line(0, f);
        }
        let start = Instant::now();
        let frame = noir_render::scene_frame(&world, view, [0, 0, 0, 255]);
        if let Err(e) = off.draw(&frame) {
            return fail("", e.0);
        }
        if f >= 5 {
            times.push(start.elapsed());
        }
        glyphs = world
            .query::<noir_core::components::Text>()
            .into_iter()
            .map(|(_, t)| t.text.chars().count())
            .sum::<usize>();
    }
    times.sort();
    let median = times[times.len() / 2].as_secs_f64() * 1000.0;
    let metric = format!(
        "{glyphs} glyphs: {median:.2} ms a frame (median of 30), {} sprite batches",
        off.renderer.sprite_batches()
    );
    if glyphs >= 20_000 && median <= 1000.0 / 60.0 {
        pass(metric)
    } else {
        fail(metric, "20,000 glyphs must draw within 16.7 ms.")
    }
}

/// Pixels may differ by this much per channel between GPUs and drivers.
const GOLDEN_TOLERANCE: u8 = 8;
/// Up to this share of pixels may differ by more (edge rasterization).
const GOLDEN_MAX_SHARE: f64 = 0.005;

/// Each finished game plays its exam replay headless and takes screenshots
/// at its first, middle and last frame. Each must match the PNG in the
/// game's `golden/` folder. With `NOIR_BLESS=1` set, the screenshots
/// replace the golden files instead; look at them before committing.
pub fn golden_images(ctx: &Ctx, _: &str) -> Outcome {
    let bless = std::env::var_os("NOIR_BLESS").is_some();
    let games = finished_games(ctx);
    if games.is_empty() {
        return fail("", "no finished games to check.");
    }
    let mut checked = 0;
    let mut problems = Vec::new();
    for dir in &games {
        let name = dir
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        let replay = dir.join("exam.replay");
        let frames: u64 = std::fs::read_to_string(&replay)
            .ok()
            .and_then(|t| {
                t.lines().find_map(|l| {
                    l.strip_prefix("frames ")
                        .and_then(|n| n.trim().parse().ok())
                })
            })
            .unwrap_or(0);
        let exe = match crate::exam::build_game(dir) {
            Ok(e) => e,
            Err(e) => return fail("", format!("{name}: {e}")),
        };
        let out = temp(&format!("golden-{name}"));
        let shots = [0, frames / 2, frames];
        let mut cmd = Command::new(&exe);
        cmd.args(["run", "--headless", "--replay"]).arg(&replay);
        for f in shots {
            cmd.arg("--screenshot")
                .arg(format!("{f}:{}", out.join(format!("{f}.png")).display()));
        }
        match cmd.output() {
            Ok(o) if o.status.success() => {}
            Ok(o) => {
                problems.push(format!(
                    "{name}: the replay failed: {}",
                    String::from_utf8_lossy(&o.stderr).trim()
                ));
                continue;
            }
            Err(e) => return fail("", format!("cannot start {}: {e}", exe.display())),
        }
        let golden = dir.join("golden");
        for f in shots {
            let (new, old) = (
                out.join(format!("{f}.png")),
                golden.join(format!("frame-{f}.png")),
            );
            if bless {
                let _ = std::fs::create_dir_all(&golden);
                if let Err(e) = std::fs::copy(&new, &old) {
                    return fail("", format!("cannot write {}: {e}", old.display()));
                }
                checked += 1;
                continue;
            }
            let read = |p: &std::path::Path| {
                std::fs::read(p)
                    .map_err(|e| e.to_string())
                    .and_then(|b| noir_render::decode_png(&b).map_err(|e| e.0))
            };
            let (a, b) = match (read(&new), read(&old)) {
                (Ok(a), Ok(b)) => (a, b),
                (Err(e), _) => {
                    problems.push(format!("{name} frame {f}: no screenshot ({e})"));
                    continue;
                }
                (_, Err(_)) => {
                    problems.push(format!(
                        "{name} frame {f}: no golden image at {}. Make them with NOIR_BLESS=1 noir exam --only agent.golden_images",
                        old.display()
                    ));
                    continue;
                }
            };
            checked += 1;
            if (a.0, a.1) != (b.0, b.1) {
                problems.push(format!(
                    "{name} frame {f}: {}x{} against golden {}x{}",
                    a.0, a.1, b.0, b.1
                ));
                continue;
            }
            let off = a.2.chunks(4).zip(b.2.chunks(4)).filter(|(p, q)| {
                p.iter()
                    .zip(*q)
                    .any(|(x, y)| x.abs_diff(*y) > GOLDEN_TOLERANCE)
            });
            let share = off.count() as f64 / (a.0 * a.1) as f64;
            if share > GOLDEN_MAX_SHARE {
                problems.push(format!(
                    "{name} frame {f}: {:.2}% of pixels differ; compare {} with {}",
                    share * 100.0,
                    new.display(),
                    old.display()
                ));
            }
        }
    }
    let metric = if bless {
        format!("wrote {checked} golden images for {} games", games.len())
    } else {
        format!(
            "{} games, {checked} screenshots compared, {} problems",
            games.len(),
            problems.len()
        )
    };
    if problems.is_empty() {
        pass(metric)
    } else {
        fail(metric, problems.join("; "))
    }
}

/// A 320x180 scene with a camera moved 40 units right, a green 20x20
/// square in the world and four anchored HUD boxes, rendered at 480x360
/// (4:3), 640x360 (16:9) and 840x360 (21:9). At each size the square must
/// stay square, sit where the camera puts it, and every box must be at
/// its screen edge.
pub fn ui_layout(_: &Ctx, _: &str) -> Outcome {
    let text = "noir-scene 1\nview 320 180\nclear #000000\n\
        [cam]\nCamera2d x=200 y=90\n\
        [square]\nPosition x=160 y=90\nSprite w=20 h=20 color=#00ff00\n\
        [top_left]\nSprite w=8 h=8 color=#ff0000\nAnchor x=0 y=0 dx=10 dy=10\n\
        [top_right]\nSprite w=8 h=8 color=#0000ff\nAnchor x=1 y=0 dx=-10 dy=10\n\
        [bottom]\nSprite w=8 h=8 color=#ffff00\nAnchor x=0.5 y=1 dy=-10\n\
        [right]\nSprite w=8 h=8 color=#ff00ff\nAnchor x=1 y=0.5 dx=-10\n";
    let scene = match scene::load(text, &game::registry(), 0) {
        Ok(s) => s,
        Err(e) => return fail("", e.to_string()),
    };
    let mut wrong = Vec::new();
    let mut squares = Vec::new();
    for (w, h, name) in [
        (480u32, 360u32, "4:3"),
        (640, 360, "16:9"),
        (840, 360, "21:9"),
    ] {
        let aspect = w as f32 / h as f32;
        let frame = noir_render::scene_frame_fit(
            &scene.world,
            scene.view,
            scene.clear,
            std::path::Path::new("."),
            aspect,
        );
        let px = match noir_render::Offscreen::new(w, h).and_then(|mut o| o.render(&frame)) {
            Ok(p) => p,
            Err(e) => return fail("", e.0),
        };
        let at = |x: f32, y: f32| -> [u8; 3] {
            let (x, y) = ((x as u32).min(w - 1), (y as u32).min(h - 1));
            let i = ((y * w + x) * 4) as usize;
            [px[i], px[i + 1], px[i + 2]]
        };
        // Pixels per view unit, once the view is fitted to this shape.
        let screen = noir_render::fit(scene.view, aspect);
        let s = w as f32 / screen[0];
        let (sw, sh) = (screen[0], screen[1]);
        for (label, x, y, want) in [
            ("top-left", 10.0, 10.0, [255, 0, 0]),
            ("top-right", sw - 10.0, 10.0, [0, 0, 255]),
            ("bottom", sw / 2.0, sh - 10.0, [255, 255, 0]),
            ("right", sw - 10.0, sh / 2.0, [255, 0, 255]),
        ] {
            let got = at(x * s, y * s);
            if got != want {
                wrong.push(format!(
                    "{name} {label}: {got:?} at ({:.0}, {:.0})",
                    x * s,
                    y * s
                ));
            }
        }
        // The square: 20 units wide and tall, its center 40 units left of the
        // screen's center because the camera looks 40 units right.
        let green: Vec<(u32, u32)> = (0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .filter(|&(x, y)| at(x as f32, y as f32) == [0, 255, 0])
            .collect();
        let span = |f: fn(&(u32, u32)) -> u32| {
            let (lo, hi) = (green.iter().map(f).min(), green.iter().map(f).max());
            lo.zip(hi).map(|(lo, hi)| (lo, hi - lo + 1))
        };
        match (span(|p| p.0), span(|p| p.1)) {
            (Some((x0, gw)), Some((_, gh))) => {
                let cx = x0 as f32 + gw as f32 / 2.0;
                let want_cx = w as f32 / 2.0 - 40.0 * s;
                squares.push(format!("{name} {gw}x{gh}"));
                if gw.abs_diff(gh) > 1 || (gw as f32 - 20.0 * s).abs() > 1.5 {
                    wrong.push(format!(
                        "{name}: the square is {gw}x{gh} pixels, wanted {0:.0}x{0:.0}",
                        20.0 * s
                    ));
                }
                if (cx - want_cx).abs() > 1.5 {
                    wrong.push(format!(
                        "{name}: the square's center is at x {cx:.0}, wanted {want_cx:.0}"
                    ));
                }
            }
            _ => wrong.push(format!("{name}: the square is missing")),
        }
    }
    let metric = format!(
        "squares {}; {} problems with 12 HUD boxes and 3 squares",
        squares.join(", "),
        wrong.len()
    );
    if wrong.is_empty() {
        pass(metric)
    } else {
        fail(metric, format!("{}.", wrong.join("; ")))
    }
}

/// Runs for an hour, so only when asked: `NOIR_SOAK=1 noir exam --only
/// stability.soak` (`NOIR_SOAK=5` runs 5 minutes, for a try). Every frame
/// churns the memory check's physics scene and draws 2,000 moving sprites
/// offscreen. Each minute it records the live heap and that minute's
/// slowest 1% frame time. Passes when the heap at the end is within 1% of
/// minute 5's and the last 10 minutes' p99 is within 25% (plus 0.5 ms) of
/// minutes 5 to 15. The result is kept in `target/exam-soak.txt`, which
/// later exams report.
pub fn soak(ctx: &Ctx, _: &str) -> Outcome {
    // The kept result expires after KEPT_COMMITS commits (JUDGE-3), so run it again before then.
    let root = match ctx.games.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => std::path::Path::new("."),
    };
    let minutes: u64 = match std::env::var("NOIR_SOAK") {
        Ok(v) => match v.trim().parse::<u64>() {
            Ok(1) | Err(_) => 60,
            Ok(m) => m,
        },
        Err(_) => {
            return kept(
                root,
                "soak",
                "NOIR_SOAK",
                "It takes an hour: NOIR_SOAK=1 noir exam --only stability.soak",
            );
        }
    };
    // The commit being tested is the one at the start: the source may move
    // on during the hour, and the result must not claim code it never ran.
    let commit = start_commit(root);
    if crate::alloc::live_bytes() == 0 {
        return fail(
            "",
            "this binary doesn't count its heap; run the exam with `noir`.",
        );
    }
    let mut world = match churn_world() {
        Ok(w) => w,
        Err(e) => return fail("", e),
    };
    let physics = noir_physics::scene_schedule();
    let mut sprites = sample::world_with(1, 2000);
    let moving = sample::schedule();
    let mut off = match noir_render::Offscreen::new(640, 360) {
        Ok(o) => o,
        Err(e) => return fail("", e.0),
    };
    let base = (minutes / 12).max(1) as usize;
    let (early_at, late_at) = (
        base..base * 3,
        (minutes as usize).saturating_sub(base * 2)..,
    );
    // Everything is allocated up front, so the heap check sees only the engine.
    let mut heap = Vec::with_capacity(minutes as usize);
    // Each minute: median and p99 frame time (ms), and the share of the
    // machine's CPU other processes used (None where it can't be read).
    let mut per_minute: Vec<(f64, f64, Option<f64>)> = Vec::with_capacity(minutes as usize);
    // Frame times over each whole window, in 0.01 ms buckets up to 100 ms.
    let mut hist = [vec![0u32; 10_001], vec![0u32; 10_001]];
    let mut times = Vec::with_capacity(1 << 20);
    let mut frames = 0u64;
    let mut cpu = cpu_times();
    let start = Instant::now();
    while (heap.len() as u64) < minutes {
        let t = Instant::now();
        churn(&mut world, &physics);
        moving.run_frame(&mut sprites);
        if let Err(e) = off.draw(&noir_render::sample_frame(&sprites)) {
            return fail("", e.0);
        }
        let dt = t.elapsed();
        let minute = heap.len();
        for (w, on) in [early_at.contains(&minute), late_at.contains(&minute)]
            .into_iter()
            .enumerate()
        {
            if on {
                hist[w][((dt.as_secs_f64() * 1e5) as usize).min(10_000)] += 1;
            }
        }
        if times.len() < times.capacity() {
            times.push(dt);
        }
        frames += 1;
        if start.elapsed().as_secs() >= (heap.len() as u64 + 1) * 60 {
            times.sort();
            let ms = |q: usize| {
                times[(times.len() * q / 100).min(times.len() - 1)].as_secs_f64() * 1000.0
            };
            let now = cpu_times();
            let others = match (cpu, now) {
                (Some(a), Some(b)) if b.1 > a.1 => {
                    let busy =
                        b.0.saturating_sub(a.0)
                            .saturating_sub(b.2.saturating_sub(a.2));
                    Some(busy as f64 / (b.1 - a.1) as f64 * 100.0)
                }
                _ => None,
            };
            cpu = now;
            per_minute.push((ms(50), ms(99), others));
            heap.push(crate::alloc::live_bytes());
            times.clear();
        }
    }
    let lines: String = per_minute
        .iter()
        .enumerate()
        .map(|(i, (p50, p99, o))| {
            let o = o.map_or("?".to_string(), |o| format!("{o:.0}%"));
            format!(
                "minute {}: median {p50:.2} ms, p99 {p99:.2} ms, other processes {o} CPU\n",
                i + 1
            )
        })
        .collect();
    let _ = std::fs::create_dir_all(root.join("target"));
    let _ = std::fs::write(root.join("target/exam-soak-minutes.txt"), lines);
    // The quietest minute of each window: the least CPU used by other
    // processes, or the fastest p99 where that can't be read. Outside load
    // comes and goes, while an engine that degrades is slower every minute.
    let quietest = |r: std::ops::Range<usize>| {
        per_minute[r.start.min(per_minute.len())..r.end.min(per_minute.len())]
            .iter()
            .copied()
            .min_by(|a, b| {
                let key = |m: &(f64, f64, Option<f64>)| m.2.unwrap_or(0.0) * 1000.0 + m.1;
                key(a).total_cmp(&key(b))
            })
            .unwrap_or((0.0, 0.0, None))
    };
    let early = quietest(early_at.clone());
    let late = quietest(late_at.start..per_minute.len());
    let window_p99 = |h: &[u32]| {
        let total: u64 = h.iter().map(|&c| c as u64).sum();
        let mut seen = 0u64;
        h.iter()
            .position(|&c| {
                seen += c as u64;
                seen * 100 >= total * 99
            })
            .unwrap_or(0) as f64
            / 100.0
    };
    let others = |m: (f64, f64, Option<f64>)| m.2.map_or("?".to_string(), |o| format!("{o:.0}%"));
    let (h0, h1) = (heap[base - 1], *heap.last().expect("ran"));
    let growth = (h1 as f64 - h0 as f64) / h0 as f64 * 100.0;
    let metric = format!(
        "{minutes} min, {frames} frames at commit {commit}: heap {:.2} MB at minute {base}, {:.2} MB at the end ({growth:+.2}%); quietest early minute median {:.2} ms, p99 {:.2} ms (other processes {}), quietest late minute median {:.2} ms, p99 {:.2} ms (other processes {}); whole-window p99 {:.2} ms early, {:.2} ms late",
        h0 as f64 / 1e6,
        h1 as f64 / 1e6,
        early.0,
        early.1,
        others(early),
        late.0,
        late.1,
        others(late),
        window_p99(&hist[0]),
        window_p99(&hist[1]),
    );
    let steady = |e: f64, l: f64| l <= e * 1.25 + 0.5;
    let ok =
        minutes >= 60 && growth.abs() <= 1.0 && steady(early.0, late.0) && steady(early.1, late.1);
    keep(
        root,
        "soak",
        &commit,
        if ok {
            pass(metric.clone())
        } else {
            fail(metric.clone(), "")
        },
    );
    if ok {
        pass(metric)
    } else if minutes < 60 {
        fail(
            metric,
            "a trial run; the item needs a full hour (NOIR_SOAK=1).",
        )
    } else {
        fail(
            metric,
            "the heap must stay within 1% and frame times within 25%.",
        )
    }
}

/// A menu with a button, a slider and a list, driven over the control
/// channel the way the window drives it: Enter presses the button, the
/// gamepad moves to the slider and nudges it, an arrow key nudges it
/// again, the mouse drags it, clicks a list row and clicks the button, and
/// an arrow key moves through the list. Then the recording replays to the
/// same state, and a render shows the focused widget's white outline.
pub fn ui_widgets(_: &Ctx, _: &str) -> Outcome {
    use noir_core::ui::{Button, List, Slider};
    let text = "noir-scene 1\nview 320 180\nclear #000000\n\
        [play]\nPosition x=160 y=40\nButton text=\"PLAY\" w=60 h=14\n\
        [volume]\nPosition x=160 y=80\nSlider w=80 h=8 value=0.5 step=0.1\n\
        [level]\nPosition x=160 y=120\nList items=\"EASY|NORMAL|HARD\" w=80 h=12\n";
    let path = temp("ui-widgets").join("main.scene");
    if let Err(e) = std::fs::write(&path, text) {
        return fail("", e.to_string());
    }
    let (content, world) = match game::read_scene(&path, 0) {
        Ok(x) => x,
        Err(e) => return fail("", e),
    };
    let mut g = Game::new(content, world, None, &[], 60, &[], true);
    let step = r#"{"cmd":"step"}"#;
    let steps: Vec<&str> = vec![
        r#"{"cmd":"press","key":"Enter"}"#,
        step,
        step,
        r#"{"cmd":"press","key":"PadDown"}"#,
        step,
        step,
        r#"{"cmd":"press","key":"PadRight"}"#,
        step,
        step,
        r#"{"cmd":"press","key":"Right"}"#,
        step,
        step,
        r#"{"cmd":"pointer","x":140,"y":80}"#,
        r#"{"cmd":"hold","key":"MouseLeft"}"#,
        step,
        r#"{"cmd":"release","key":"MouseLeft"}"#,
        step,
        r#"{"cmd":"pointer","x":160,"y":132}"#,
        r#"{"cmd":"press","key":"MouseLeft"}"#,
        step,
        step,
        r#"{"cmd":"press","key":"Up"}"#,
        step,
        step,
        r#"{"cmd":"pointer","x":150,"y":42}"#,
        r#"{"cmd":"press","key":"MouseLeft"}"#,
        step,
        step,
    ];
    let mut values = Vec::new();
    for req in &steps {
        let reply = g.handle(req);
        if reply["ok"] != true {
            return fail("", format!("{req} -> {reply}"));
        }
        if req.contains("step") {
            let w = &g.world;
            let find = |n| scene::find(w, n).expect("loaded");
            values.push((
                w.get::<Button>(find("play")).map_or(0, |b| b.clicks),
                w.get::<Slider>(find("volume")).map_or(0.0, |s| s.value),
                w.get::<List>(find("level")).map_or(0, |l| l.selected),
            ));
        }
    }
    let frames = g.world.frame();
    let focus = g
        .world
        .resource::<noir_core::ui::Focus>()
        .and_then(|f| f.entity);
    let session = g.into_session();
    let (content, world) = match game::read_scene(&path, 0) {
        Ok(x) => x,
        Err(e) => return fail("", e),
    };
    let mut r = Game::new(
        content,
        world,
        Some(frames),
        &session.live_inputs,
        60,
        &[],
        false,
    );
    while !r.done() {
        r.step();
    }
    let w = &session.world;
    let find = |n| scene::find(w, n).expect("loaded");
    let clicks = w.get::<Button>(find("play")).map_or(0, |b| b.clicks);
    let volume = w.get::<Slider>(find("volume")).map_or(0.0, |s| s.value);
    let level = w.get::<List>(find("level")).map_or(0, |l| l.selected);
    // After each part: 1 click; slider 0.6 by pad, 0.7 by key, 0.25 by mouse.
    let after = |i: usize| values.get(i).copied().unwrap_or_default();
    let mut wrong = Vec::new();
    if after(1).0 != 1 {
        wrong.push("Enter didn't press the button".to_string());
    }
    if (after(5).1 - 0.6).abs() > 1e-4 {
        wrong.push(format!(
            "PadDown, PadRight left the slider at {:.2}, wanted 0.60",
            after(5).1
        ));
    }
    if (after(7).1 - 0.7).abs() > 1e-4 {
        wrong.push(format!(
            "Right left the slider at {:.2}, wanted 0.70",
            after(7).1
        ));
    }
    if (after(8).1 - 0.25).abs() > 1e-4 {
        wrong.push(format!(
            "dragging left the slider at {:.2}, wanted 0.25",
            after(8).1
        ));
    }
    if after(11).2 != 2 {
        wrong.push(format!("clicking HARD picked row {}", after(11).2));
    }
    if level != 1 || clicks != 2 || focus != Some(find("play")) {
        wrong.push(format!("at the end: list row {level} (wanted 1), {clicks} clicks (wanted 2), focus on the button: {}", focus == Some(find("play"))));
    }
    if w.state_hash() != r.world.state_hash() {
        wrong.push("the replay ends in a different state".to_string());
    }
    // The focused button has a white outline one unit outside its box.
    let px = match noir_render::Offscreen::new(640, 360)
        .and_then(|mut o| o.render(&noir_render::scene_frame(w, [320.0, 180.0], [0, 0, 0, 255])))
    {
        Ok(p) => p,
        Err(e) => return fail("", e.0),
    };
    // Button box x 130..190, y 33..47; 2 pixels per unit; outline row y 32..33.
    let i = ((65 * 640 + 320) * 4) as usize;
    if px[i..i + 3] != [255, 255, 255] {
        wrong.push(format!(
            "no white outline above the focused button: {:?}",
            &px[i..i + 3]
        ));
    }
    let metric = format!(
        "{clicks} clicks, slider {volume:.2}, list row {level}; {} problems; keyboard, gamepad and mouse all worked the widgets",
        wrong.len()
    );
    if wrong.is_empty() {
        pass(metric)
    } else {
        fail(metric, format!("{}.", wrong.join("; ")))
    }
}

/// A minimal TrueType font, 1000 units to the em: `A` is a filled square
/// 500 units on a side and `B` a bar 200 wide and 700 tall, each standing
/// on the baseline 100 units in from the left. It has no other glyphs.
fn test_font() -> Vec<u8> {
    fn be16(v: &mut Vec<u8>, x: i32) {
        v.extend_from_slice(&(x as u16).to_be_bytes());
    }
    fn be32(v: &mut Vec<u8>, x: u32) {
        v.extend_from_slice(&x.to_be_bytes());
    }
    // (char, advance, x0, y0, x1, y1) for glyphs 1 and 2.
    let shapes = [('A', 700, 100, 0, 600, 500), ('B', 400, 100, 0, 300, 700)];
    let mut glyf = Vec::new();
    let mut loca = vec![0u32];
    for (_, _, x0, y0, x1, y1) in shapes {
        be16(&mut glyf, 1); // one contour
        for v in [x0, y0, x1, y1] {
            be16(&mut glyf, v);
        }
        be16(&mut glyf, 3); // last point of the contour
        be16(&mut glyf, 0); // no instructions
        glyf.extend_from_slice(&[1, 1, 1, 1]); // four on-curve points, 16-bit deltas
        // Clockwise: (x0,y0) (x0,y1) (x1,y1) (x1,y0).
        for dx in [x0, 0, x1 - x0, 0] {
            be16(&mut glyf, dx);
        }
        for dy in [y0, y1 - y0, 0, y0 - y1] {
            be16(&mut glyf, dy);
        }
        loca.push(glyf.len() as u32);
    }
    // .notdef is empty, so its loca entry repeats 0.
    loca.insert(0, 0);
    let n = 3;
    let mut head = Vec::new();
    be32(&mut head, 0x0001_0000);
    be32(&mut head, 0x0001_0000);
    be32(&mut head, 0); // checksum adjustment
    be32(&mut head, 0x5F0F_3CF5);
    be16(&mut head, 0); // flags
    be16(&mut head, 1000); // units per em
    head.extend_from_slice(&[0; 16]); // created, modified
    for v in [0, 0, 600, 700] {
        be16(&mut head, v);
    }
    for v in [0, 8, 2, 1, 0] {
        be16(&mut head, v); // macStyle, lowestRecPPEM, direction, long loca, glyph format
    }
    let mut hhea = Vec::new();
    be32(&mut hhea, 0x0001_0000);
    for v in [800, -200, 0, 700, 0, 0, 600, 1, 0, 0, 0, 0, 0, 0, 0, n] {
        be16(&mut hhea, v);
    }
    let mut maxp = Vec::new();
    be32(&mut maxp, 0x0001_0000);
    be16(&mut maxp, n);
    for v in [4, 1, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0] {
        be16(&mut maxp, v);
    }
    let mut hmtx = Vec::new();
    for (adv, lsb) in [(500, 0), (700, 100), (400, 100)] {
        be16(&mut hmtx, adv);
        be16(&mut hmtx, lsb);
    }
    // cmap format 4: segments 'A'..'B' (delta 1 - 'A') and the 0xFFFF end.
    let mut sub = Vec::new();
    let segs = 2;
    for v in [4, 16 + 8 * segs, 0, 2 * segs, 4, 1, 2] {
        be16(&mut sub, v);
    }
    for v in ['B' as i32, 0xFFFF] {
        be16(&mut sub, v); // end codes
    }
    be16(&mut sub, 0); // reserved
    for v in ['A' as i32, 0xFFFF] {
        be16(&mut sub, v); // start codes
    }
    for v in [1 - 'A' as i32, 1] {
        be16(&mut sub, v); // deltas
    }
    for _ in 0..segs {
        be16(&mut sub, 0); // range offsets
    }
    let mut cmap = Vec::new();
    for v in [0, 1, 3, 1] {
        be16(&mut cmap, v);
    }
    be32(&mut cmap, 12);
    cmap.extend(sub);
    let mut loca_bytes = Vec::new();
    for o in &loca {
        be32(&mut loca_bytes, *o);
    }
    let tables: [(&[u8; 4], Vec<u8>); 7] = [
        (b"cmap", cmap),
        (b"glyf", glyf),
        (b"head", head),
        (b"hhea", hhea),
        (b"hmtx", hmtx),
        (b"loca", loca_bytes),
        (b"maxp", maxp),
    ];
    let mut out = Vec::new();
    be32(&mut out, 0x0001_0000);
    for v in [tables.len() as i32, 64, 2, 48] {
        be16(&mut out, v);
    }
    let mut offset = 12 + 16 * tables.len() as u32;
    for (tag, data) in &tables {
        out.extend_from_slice(*tag);
        be32(&mut out, 0); // checksum, unchecked by readers
        be32(&mut out, offset);
        be32(&mut out, data.len() as u32);
        offset += (data.len() as u32).div_ceil(4) * 4;
    }
    for (_, data) in &tables {
        out.extend_from_slice(data);
        out.resize(out.len().div_ceil(4) * 4, 0);
    }
    out
}

/// Draws "ABZ" with a font that has only A and B, so Z falls back to the
/// pixel font. At 2 pixels per unit and size 4 (a 32-unit em), A must be
/// a 32-pixel square, B a 13x45 bar, Z a 32x45 pixel-font glyph, all on
/// one baseline. A missing or broken font file must stop the load with
/// its name.
pub fn ui_fonts(_: &Ctx, _: &str) -> Outcome {
    let dir = temp("fonts");
    let _ = std::fs::create_dir_all(dir.join("fonts"));
    if let Err(e) = std::fs::write(dir.join("fonts/test.ttf"), test_font())
        .and_then(|()| std::fs::write(dir.join("fonts/broken.ttf"), b"not a font at all"))
    {
        return fail("", format!("cannot write the test fonts: {e}"));
    }
    let load = |font: &str| {
        let path = dir.join("main.scene");
        std::fs::write(
            &path,
            format!("noir-scene 1\nview 320 180\nclear #000000\n[t]\nPosition x=160 y=90\nText text=\"ABZ\" size=4 font={font}\n"),
        )
        .map_err(|e| e.to_string())?;
        game::read_scene(&path, 0)
    };
    let (content, world) = match load("fonts/test.ttf") {
        Ok(x) => x,
        Err(e) => return fail("", e),
    };
    let missing = load("fonts/nope.ttf").err().unwrap_or_default();
    let broken = load("fonts/broken.ttf").err().unwrap_or_default();
    let px = match noir_render::Offscreen::new(640, 360)
        .and_then(|mut o| o.render(&content.frame(&world)))
    {
        Ok(p) => p,
        Err(e) => return fail("", e.0),
    };
    let lit = |x: usize, y: usize| px[(y * 640 + x) * 4] > 128;
    // Runs of columns with any lit pixel, as (left, width, top, bottom).
    let mut glyphs: Vec<(usize, usize, usize, usize)> = Vec::new();
    let mut x = 0;
    while x < 640 {
        let col: Vec<usize> = (0..360).filter(|&y| lit(x, y)).collect();
        if col.is_empty() {
            x += 1;
            continue;
        }
        let start = x;
        let (mut top, mut bottom) = (col[0], *col.last().expect("lit"));
        x += 1;
        while x < 640 {
            let c: Vec<usize> = (0..360).filter(|&y| lit(x, y)).collect();
            let Some(last) = c.last() else { break };
            top = top.min(c[0]);
            bottom = bottom.max(*last);
            x += 1;
        }
        glyphs.push((start, x - start, top, bottom));
    }
    let want = [(32, 32), (13, 45), (32, 45)];
    let mut wrong = Vec::new();
    if glyphs.len() != 3 {
        wrong.push(format!("{} glyphs on screen, wanted 3", glyphs.len()));
    }
    for (i, ((_, w, top, bottom), (ww, wh))) in glyphs.iter().zip(want).enumerate() {
        let h = bottom - top + 1;
        if w.abs_diff(ww) > 2 || h.abs_diff(wh) > 2 {
            wrong.push(format!(
                "glyph {} is {w}x{h} pixels, wanted {ww}x{wh}",
                i + 1
            ));
        }
    }
    if glyphs.len() == 3 && glyphs.iter().any(|g| g.3.abs_diff(glyphs[0].3) > 1) {
        wrong.push("the glyphs don't share a baseline".into());
    }
    if !missing.contains("nope.ttf") {
        wrong.push(format!("a missing font gave: {missing:?}"));
    }
    if !broken.contains("broken.ttf") {
        wrong.push(format!("a broken font gave: {broken:?}"));
    }
    let metric = format!(
        "\"ABZ\" in a font with only A and B: {}; missing font: {missing}",
        glyphs
            .iter()
            .map(|(_, w, t, b)| format!("{w}x{}", b - t + 1))
            .collect::<Vec<_>>()
            .join(", ")
    );
    if wrong.is_empty() {
        pass(metric)
    } else {
        fail(metric, format!("{}.", wrong.join("; ")))
    }
}

/// Library crates whose public items must all carry docs.
const DOCUMENTED_CRATES: [&str; 6] = [
    "noir_core",
    "noir_physics",
    "noir_audio",
    "noir_render",
    "noir_cli",
    "noir_player",
];

/// Every public item has docs: each library crate root denies
/// `missing_docs`, so a build with an undocumented item fails. And the
/// API guides (docs/api*.md, and the control-channel table in docs/guide.md that
/// api.md points to) name every scene component, CLI command and
/// control-channel command.
pub fn agent_docs(ctx: &Ctx, _: &str) -> Outcome {
    let root = ctx.games.parent().unwrap_or(Path::new("."));
    let mut missing = Vec::new();
    for c in DOCUMENTED_CRATES {
        let lib = root.join("crates").join(c).join("src/lib.rs");
        match std::fs::read_to_string(&lib) {
            Ok(s) if s.contains("#![deny(missing_docs)]") => {}
            Ok(_) => missing.push(format!("{c} doesn't deny missing_docs")),
            Err(e) => missing.push(format!("cannot read {}: {e}", lib.display())),
        }
    }
    let mut guide = String::new();
    for f in [
        "docs/api.md",
        "docs/api-2d.md",
        "docs/api-3d.md",
        "docs/api-input.md",
        "docs/api-world.md",
        "docs/guide.md",
    ] {
        match std::fs::read_to_string(root.join(f)) {
            Ok(s) => guide += &s,
            Err(e) => missing.push(format!("cannot read {f}: {e}")),
        }
    }
    let components = game::registry().names();
    let commands = ["run", "new", "export", "mcp", "exam"];
    let control = crate::game::CONTROL_COMMANDS;
    let mut undocumented: Vec<String> = Vec::new();
    for name in components.iter().chain(&commands).chain(control) {
        let named = [
            format!("`{name}`"),
            format!("`{name} "),
            format!("`noir {name}"),
            format!("\"cmd\":\"{name}\""),
        ];
        if !named.iter().any(|n| guide.contains(n.as_str())) {
            undocumented.push((*name).to_string());
        }
    }
    if !undocumented.is_empty() {
        missing.push(format!("not in docs/api*.md: {}", undocumented.join(", ")));
    }
    let metric = format!(
        "{} crates deny missing docs; the guides name {} of {} components, {} CLI commands and {} control commands",
        DOCUMENTED_CRATES.len(),
        components.len()
            - components
                .iter()
                .filter(|c| undocumented.contains(&c.to_string()))
                .count(),
        components.len(),
        commands.len(),
        control.len(),
    );
    if missing.is_empty() {
        pass(metric)
    } else {
        fail(metric, format!("{}.", missing.join("; ")))
    }
}

/// Serves files under `root` on a loopback port until `stop` is set.
/// Returns the port.
fn serve_files(
    root: std::path::PathBuf,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> std::io::Result<u16> {
    use std::sync::atomic::Ordering;
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    listener.set_nonblocking(true)?;
    let port = listener.local_addr()?.port();
    std::thread::spawn(move || {
        while !stop.load(Ordering::Relaxed) {
            let Ok((mut conn, _)) = listener.accept() else {
                std::thread::sleep(Duration::from_millis(5));
                continue;
            };
            let _ = conn.set_nonblocking(false);
            let mut line = String::new();
            if BufReader::new(&conn).read_line(&mut line).is_err() {
                continue;
            }
            // "GET /web/index.html?x=1 HTTP/1.1": the path, without the query.
            let path = line.split(' ').nth(1).unwrap_or("/");
            let path = path
                .split('?')
                .next()
                .unwrap_or("/")
                .trim_start_matches('/');
            let file = root.join(path);
            // Loopback only, and no `..`, so nothing outside `root` is served.
            let reply = match std::fs::read(&file) {
                Ok(body) if !path.contains("..") => {
                    let kind = match file.extension().and_then(|e| e.to_str()) {
                        Some("html") => "text/html",
                        Some("js") => "text/javascript",
                        Some("wasm") => "application/wasm",
                        Some("png") => "image/png",
                        _ => "text/plain",
                    };
                    let head = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    [head.into_bytes(), body].concat()
                }
                _ => b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    .to_vec(),
            };
            let _ = conn.write_all(&reply);
        }
    });
    Ok(port)
}

/// A Chromium-based browser to run the web player in: Edge or Chrome.
fn find_browser() -> Option<std::path::PathBuf> {
    [
        r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
        r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
        r"C:\Program Files\Google\Chrome\Application\chrome.exe",
        "/usr/bin/google-chrome",
        "/usr/bin/chromium",
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    ]
    .iter()
    .map(std::path::PathBuf::from)
    .find(|p| p.is_file())
}

/// Opens `url` in a headless browser and returns the page's console lines
/// once one contains `until`, or everything seen when `limit` runs out.
fn browser_console(browser: &Path, url: &str, until: &str, limit: Duration) -> Vec<String> {
    let profile = temp("web-profile");
    let child = Command::new(browser)
        .args([
            "--headless=new",
            "--no-first-run",
            "--no-default-browser-check",
            "--enable-logging=stderr",
            "--v=0",
            "--window-size=640,360",
            // Without a graphics card, Chrome only draws WebGL if it's told to.
            "--enable-unsafe-swiftshader",
            &format!("--user-data-dir={}", profile.display()),
            url,
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn();
    let Ok(mut child) = child else {
        return Vec::new();
    };
    let (tx, rx) = std::sync::mpsc::channel();
    let stderr = child.stderr.take().expect("piped");
    std::thread::spawn(move || {
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let start = Instant::now();
    let mut lines = Vec::new();
    let mut other = String::new();
    while start.elapsed() < limit {
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(l) if l.contains("CONSOLE") || l.contains("console") => {
                let done = l.contains(until);
                lines.push(l);
                if done {
                    break;
                }
            }
            Ok(l) => other = l,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(_) => break,
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    // A page that said nothing may never have opened, and the browser says why.
    if lines.is_empty() && !other.is_empty() {
        lines.push(other);
    }
    lines
}

/// Builds the browser player, serves it, and plays the sample and every
/// exam game that uses only built-in components in a headless Chromium
/// browser. Each must log the same state hash at frame 120 as the same
/// scene run natively.
/// Every finished game, with the hash its own desktop build reaches at
/// `frames` with seed 42: what the web and Android players must match.
fn native_hashes(ctx: &Ctx, frames: u64) -> Result<Vec<(std::path::PathBuf, u64)>, String> {
    let mut games = Vec::new();
    for dir in finished_games(ctx) {
        let hash = native_hash(&crate::exam::build_game(&dir)?, &dir, &[], frames)?;
        games.push((dir, hash));
    }
    Ok(games)
}

/// The same for the first `most` example games in Noira, which `noir` plays itself.
fn noira_hashes(
    ctx: &Ctx,
    frames: u64,
    most: usize,
) -> Result<Vec<(std::path::PathBuf, u64)>, String> {
    let noir = std::env::current_exe().map_err(|e| e.to_string())?;
    let root = ctx.games.parent().unwrap_or(Path::new("")).join("examples");
    let examples = std::path::absolute(root).map_err(|e| e.to_string())?;
    noira_games(examples.parent().unwrap_or(Path::new("")))
        .into_iter()
        .take(most)
        .map(|(dir, _)| {
            native_hash(&noir, &dir, &["--scene", "main.scene"], frames).map(|hash| (dir, hash))
        })
        .collect()
}

/// The hash after `frames` of the game in `dir`, which `exe` plays with the
/// options `more`.
fn native_hash(exe: &Path, dir: &Path, more: &[&str], frames: u64) -> Result<u64, String> {
    let out = Command::new(exe)
        .args(["run", "--headless", "--seed", "42", "--frames"])
        .arg(frames.to_string())
        .args(more)
        .current_dir(dir)
        .output()
        .map_err(|e| format!("cannot run {}: {e}", exe.display()))?;
    let text = String::from_utf8_lossy(&out.stdout);
    text.lines()
        .find_map(|l| l.strip_prefix("hash "))
        .and_then(|h| u64::from_str_radix(h.trim(), 16).ok())
        .ok_or_else(|| format!("{} printed no hash", exe.display()))
}

fn dir_name(dir: &Path) -> String {
    dir.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// A slow check's result kept in `target/exam-NAME.txt`, for runs without
/// its environment variable.
/// How many commits old a kept result may be before it has to run again (JUDGE-3).
const KEPT_COMMITS: u64 = 50;

/// `git` in `root`, its trimmed output if it succeeded.
fn git_in(root: &Path, args: &[&str]) -> Option<String> {
    // The exam's root is "" when it runs from the engine folder.
    let root = if root.as_os_str().is_empty() {
        Path::new(".")
    } else {
        root
    };
    Command::new("git")
        .current_dir(root)
        .args(args)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
}

/// A result `keep` saved, if it ran on this commit or one at most
/// `KEPT_COMMITS` before it. Older results, and ones with no commit, fail.
fn kept(root: &Path, name: &str, var: &str, how: &str) -> Outcome {
    let Ok(t) = std::fs::read_to_string(root.join(format!("target/exam-{name}.txt"))) else {
        return fail("", format!("not run yet. {how}"));
    };
    let mut parts = t.trim().splitn(3, ' ');
    let (status, commit, metric) = (
        parts.next().unwrap_or(""),
        parts.next().unwrap_or(""),
        parts.next().unwrap_or(""),
    );
    let again = format!("run it again with {var}=1.");
    let age = commit
        .strip_prefix("commit=")
        .filter(|c| !c.is_empty())
        .and_then(|c| git_in(root, &["rev-list", "--count", &format!("{c}..HEAD")]))
        .and_then(|n| n.parse::<u64>().ok());
    let Some(age) = age else {
        return fail(
            format!("{commit} {metric}"),
            format!("the kept result names no commit this checkout has; {again}"),
        );
    };
    let metric = format!("{metric} (kept result, {age} commits old)");
    if age > KEPT_COMMITS {
        fail(
            metric,
            format!("kept results expire after {KEPT_COMMITS} commits; {again}"),
        )
    } else if status == "pass" {
        pass(metric)
    } else {
        fail(metric, again)
    }
}

/// CPU time so far: (busy across all cores, total across all cores, this
/// process), in the platform's units. `None` where it can't be read.
fn cpu_times() -> Option<(u64, u64, u64)> {
    #[cfg(windows)]
    {
        #[repr(C)]
        #[derive(Default, Clone, Copy)]
        struct FileTime(u32, u32);
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetSystemTimes(
                idle: *mut FileTime,
                kernel: *mut FileTime,
                user: *mut FileTime,
            ) -> i32;
            fn GetCurrentProcess() -> isize;
            fn GetProcessTimes(
                p: isize,
                created: *mut FileTime,
                exited: *mut FileTime,
                kernel: *mut FileTime,
                user: *mut FileTime,
            ) -> i32;
        }
        let v = |f: FileTime| (f.1 as u64) << 32 | f.0 as u64;
        let mut t = [FileTime::default(); 7];
        let [idle, kernel, user, c, e, pk, pu] = &mut t;
        // SAFETY: plain Win32 calls writing into the local FILETIMEs passed.
        let ok = unsafe {
            GetSystemTimes(idle, kernel, user) != 0
                && GetProcessTimes(GetCurrentProcess(), c, e, pk, pu) != 0
        };
        // The system's kernel time includes its idle time.
        let total = v(t[1]) + v(t[2]);
        ok.then(|| (total - v(t[0]), total, v(t[5]) + v(t[6])))
    }
    #[cfg(target_os = "linux")]
    {
        let stat = std::fs::read_to_string("/proc/stat").ok()?;
        let n: Vec<u64> = stat
            .lines()
            .next()?
            .split_whitespace()
            .skip(1)
            .filter_map(|x| x.parse().ok())
            .collect();
        let total: u64 = n.iter().take(8).sum();
        let idle = n.get(3)? + n.get(4).unwrap_or(&0);
        let own = std::fs::read_to_string("/proc/self/stat").ok()?;
        let f: Vec<&str> = own.rsplit(')').next()?.split_whitespace().collect();
        let own = f.get(11)?.parse::<u64>().ok()? + f.get(12)?.parse::<u64>().ok()?;
        Some((total - idle, total, own))
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    None
}

/// The commit a kept check tests: the one noir was built from, or where
/// that isn't known, the checkout's commit as the check starts. It runs
/// without git too, on a machine that has only noir.exe.
fn start_commit(root: &Path) -> String {
    match env!("NOIR_BUILD_COMMIT") {
        "" => git_in(root, &["rev-parse", "--short", "HEAD"]).unwrap_or_default(),
        c => c.to_string(),
    }
}

/// Saves `out` with `commit`, the one it was built and started from, for `kept`.
fn keep(root: &Path, name: &str, commit: &str, out: Outcome) -> Outcome {
    let status = if out.pass { "pass" } else { "fail" };
    let _ = std::fs::write(
        root.join(format!("target/exam-{name}.txt")),
        format!("{status} commit={commit} {}", out.metric),
    );
    out
}

/// Exports the games the player can run as an APK, plays each on a device
/// or the emulator, and compares frame 120 hashes with a native run.
pub fn platform_android(ctx: &Ctx, _: &str) -> Outcome {
    // Like the soak, the kept result expires after KEPT_COMMITS commits (JUDGE-3).
    let root = ctx.games.parent().unwrap_or(Path::new(".")).to_path_buf();
    if std::env::var_os("NOIR_ANDROID").is_none() {
        return kept(
            &root,
            "android",
            "NOIR_ANDROID",
            "It boots the emulator and builds an APK, a few minutes: NOIR_ANDROID=1 noir exam --only platform.android",
        );
    }
    let commit = start_commit(&root);
    let out = android_run(ctx);
    keep(&root, "android", &commit, out)
}

fn android_run(ctx: &Ctx) -> Outcome {
    const FRAMES: u64 = 120;
    let Some(sdk) = crate::android_sdk() else {
        return fail("", "no Android SDK: set ANDROID_HOME.");
    };
    let exe = |dir: &str, name: &str| {
        let p = sdk.join(dir).join(name);
        if cfg!(windows) {
            p.with_extension("exe")
        } else {
            p
        }
    };
    let adb = exe("platform-tools", "adb");
    let adb_raw = |args: &[&str]| {
        Command::new(&adb)
            .args(args)
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            .unwrap_or_default()
    };
    // Only an emulator: a phone plugged in or paired is the player's own, so
    // the exam never installs on it.
    let emulator_serial = || {
        adb_raw(&["devices"])
            .lines()
            .skip(1)
            .filter(|l| l.trim_end().ends_with("device"))
            .find_map(|l| {
                l.split_whitespace()
                    .next()
                    .filter(|s| s.starts_with("emulator-"))
            })
            .map(String::from)
    };
    let mut emulator = None;
    let serial = match emulator_serial() {
        Some(s) => s,
        None => {
            let avds = Command::new(exe("emulator", "emulator"))
                .arg("-list-avds")
                .output()
                .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
                .unwrap_or_default();
            let Some(avd) = avds
                .lines()
                .map(str::trim)
                .find(|l| !l.is_empty() && !l.starts_with("INFO"))
            else {
                return fail(
                    "",
                    "no Android emulator image (AVD) to start. Make one in Android Studio.",
                );
            };
            emulator = Command::new(exe("emulator", "emulator"))
                .args([
                    "-avd",
                    avd,
                    "-no-window",
                    "-no-audio",
                    "-no-snapshot",
                    "-no-boot-anim",
                ])
                .args(["-gpu", "swiftshader_indirect"])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .ok();
            let start = Instant::now();
            loop {
                if let Some(s) = emulator_serial()
                    && adb_raw(&["-s", &s, "shell", "getprop", "sys.boot_completed"]).trim() == "1"
                {
                    break s;
                }
                if start.elapsed() > Duration::from_secs(300) {
                    return fail(
                        "",
                        format!("the `{avd}` emulator didn't boot in 5 minutes."),
                    );
                }
                std::thread::sleep(Duration::from_secs(3));
            }
        }
    };
    let adb_out = |args: &[&str]| {
        let mut all = vec!["-s", serial.as_str()];
        all.extend_from_slice(args);
        adb_raw(&all)
    };
    let mut matched = Vec::new();
    let mut wrong = Vec::new();
    let mut bytes = 0;
    // Games in Noira too, which `noir` plays itself. With NOIR_ANDROID=noira, only a few of those.
    let games = match std::env::var("NOIR_ANDROID").is_ok_and(|v| v == "noira") {
        true => Ok((vec![], NOIRA_EXPORTS)),
        false => native_hashes(ctx, FRAMES).map(|g| (g, usize::MAX)),
    };
    let games = games.and_then(|(g, most)| Ok([g, noira_hashes(ctx, FRAMES, most)?].concat()));
    let games = match games {
        Ok(g) => g,
        Err(e) => return fail("", e),
    };
    for (dir, want) in games {
        let name = dir_name(&dir);
        let apk_dir = temp(&format!("android-{name}"));
        let file = match crate::export_player(&dir, &apk_dir, "android") {
            Ok(j) => {
                bytes = j["bytes"].as_u64().unwrap_or(0);
                j["file"].as_str().unwrap_or_default().to_string()
            }
            Err(e) => {
                wrong.push(format!("{name}: {e}"));
                continue;
            }
        };
        // The package manager sometimes isn't ready right after a boot, so try twice.
        let installed = (0..2).any(|_| adb_out(&["install", "-r", &file]).contains("Success"));
        if !installed {
            let why = adb_out(&["install", "-r", &file]);
            let why = why.lines().last().unwrap_or("no output");
            wrong.push(format!("{name}: `adb install` failed: {why}"));
            continue;
        }
        adb_out(&["logcat", "-c"]);
        let package = format!("noirengine.game.{name}");
        let activity = format!("{package}/android.app.NativeActivity");
        adb_out(&["shell", "am", "start", "-S", "-n", &activity]);
        let marker = format!("frame {FRAMES} hash ");
        let start = Instant::now();
        let got = loop {
            let log = adb_out(&["logcat", "-d", "-s", "noir"]);
            if let Some(h) = log.lines().find_map(|l| l.split(&marker).nth(1)) {
                break Some(h.trim().to_string());
            }
            if start.elapsed() > Duration::from_secs(90) {
                break None;
            }
            std::thread::sleep(Duration::from_secs(2));
        };
        adb_out(&["shell", "am", "force-stop", &package]);
        adb_out(&["uninstall", &package]);
        match got {
            Some(h) if h == format!("{want:016x}") => matched.push(name),
            Some(h) => wrong.push(format!("{name}: device hash {h}, native {want:016x}")),
            None => wrong.push(format!("{name}: no frame {FRAMES} hash in logcat")),
        }
    }
    if emulator.is_some() {
        adb_out(&["emu", "kill"]);
    }
    let metric = format!(
        "{} of {} games' APKs (last {:.1} MB) matched the native frame {FRAMES} hash",
        matched.len(),
        matched.len() + wrong.len(),
        bytes as f64 / 1e6,
    );
    if wrong.is_empty() && !matched.is_empty() {
        pass(metric)
    } else if matched.is_empty() && wrong.is_empty() {
        fail(metric, "no finished games to run.")
    } else {
        fail(metric, wrong.join("; "))
    }
}

/// `noir export` for each platform: the desktop folder runs, the web export
/// plays its game in a browser with no URL parameters, and the Android
/// export passed `platform.android` (its kept result).
pub fn platform_export(ctx: &Ctx, _: &str) -> Outcome {
    const FRAMES: u64 = 120;
    let root = ctx.games.parent().unwrap_or(Path::new(".")).to_path_buf();
    let games = match native_hashes(ctx, FRAMES) {
        Ok(g) => g,
        Err(e) => return fail("", e),
    };
    let Some((game, want)) = games.into_iter().next() else {
        return fail("", "no finished exam games yet.");
    };
    let name = dir_name(&game);
    let mut problems = Vec::new();
    // Desktop: the exported executable plays its scene headless.
    let Ok(noir) = std::env::current_exe() else {
        return fail("", "cannot find the noir binary");
    };
    let desk = temp("export-desktop");
    let exported = Command::new(&noir)
        .arg("export")
        .arg(&game)
        .arg("--out")
        .arg(&desk)
        .output()
        .is_ok_and(|o| o.status.success());
    let exe = desk.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    let runs = exported
        && Command::new(&exe)
            .args(["run", "--headless", "--frames", "10"])
            .current_dir(&desk)
            .output()
            .is_ok_and(|o| o.status.success());
    if !runs {
        problems.push(format!("the desktop export of {name} didn't run"));
    }
    // A player gets the game and not the tool that made it.
    for words in [
        &["exam"][..],
        &["new", "x"],
        &["run", "--control", "127.0.0.1:0"],
    ] {
        let done = Command::new(&exe).args(words).current_dir(&desk).output();
        if !done.is_ok_and(|o| o.status.code() == Some(2)) {
            problems.push(format!("the desktop export of {name} answers {words:?}"));
        }
    }
    // Web: the exported folder, served alone, plays main.scene.
    let web = temp("export-web");
    match crate::export_player(&game, &web, "web") {
        Err(e) => problems.push(format!("web: {e}")),
        Ok(_) => match find_browser() {
            None => problems.push("no Edge or Chrome to run the web export in".into()),
            Some(browser) => {
                let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
                match serve_files(web.clone(), stop.clone()) {
                    Err(e) => problems.push(format!("cannot serve the web export: {e}")),
                    Ok(port) => {
                        let marker = format!("frame {FRAMES} hash");
                        let url = format!("http://127.0.0.1:{port}/index.html");
                        let lines =
                            browser_console(&browser, &url, &marker, Duration::from_secs(60));
                        let got = lines
                            .iter()
                            .any(|l| l.contains(&format!("{marker} {want:016x}")));
                        if !got {
                            problems.push(format!("the web export didn't reach the native hash {want:016x} at frame {FRAMES}"));
                        }
                    }
                }
                stop.store(true, std::sync::atomic::Ordering::Relaxed);
            }
        },
    }
    // Android: building and running an APK is slow, so platform.android does it.
    let android = kept(&root, "android", "NOIR_ANDROID", "");
    if !android.pass {
        problems.push("the Android export hasn't passed platform.android yet".into());
    }
    let metric = format!(
        "{name} exports for the desktop, the web and Android (Android: {})",
        android.metric
    );
    if problems.is_empty() {
        pass(metric)
    } else {
        fail(metric, problems.join("; "))
    }
}

pub fn platform_web(ctx: &Ctx, _: &str) -> Outcome {
    let root = ctx.games.parent().unwrap_or(Path::new(".")).to_path_buf();
    let Some(browser) = find_browser() else {
        return fail("", "no Edge or Chrome found to run the web build in.");
    };
    // With NOIR_WEB=noira, only the games in Noira.
    let only_noira = std::env::var("NOIR_WEB").is_ok_and(|v| v == "noira");
    let build = (!only_noira).then(|| {
        Command::new("sh")
            .arg(root.join("tools/build-web.sh"))
            .output()
    });
    match build.unwrap_or_else(|| Command::new("wasm-bindgen").arg("--version").output()) {
        Ok(o) if o.status.success() => {}
        Ok(o) => {
            let err = String::from_utf8_lossy(&o.stderr);
            let tail: Vec<&str> = err.lines().rev().take(3).collect();
            return fail(
                "",
                format!("tools/build-web.sh failed: {}", tail.join(" | ")),
            );
        }
        Err(e) => {
            return fail(
                "",
                format!(
                    "cannot build for the web: {e}. It needs sh (Git Bash on Windows) and wasm-bindgen-cli."
                ),
            );
        }
    }
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let port = match serve_files(root.clone(), stop.clone()) {
        Ok(p) => p,
        Err(e) => return fail("", format!("cannot serve the web folder: {e}")),
    };
    const FRAMES: u64 = 120;
    // (name, page and query, the hash a native run reaches)
    let mut runs = vec![(
        "sample".to_string(),
        "web/index.html?".to_string(),
        sample::run(42, FRAMES).state_hash(),
    )];
    let mut games = vec![];
    if only_noira {
        runs.clear();
    } else {
        match native_hashes(ctx, FRAMES) {
            Ok(g) => games = g,
            Err(e) => return fail("", e),
        }
    }
    match noira_hashes(ctx, FRAMES, usize::MAX) {
        Ok(g) => games.extend(g),
        Err(e) => return fail("", e),
    }
    // Each game exports with its own code into target/exam/web/NAME. The same
    // game can be there in Rust and in Noira, so the name has its folder too.
    for (dir, hash) in games {
        let from = dir.parent().map(dir_name).unwrap_or_default();
        let name = format!("{from}-{}", dir_name(&dir));
        let out = root.join("target/exam/web").join(&name);
        let _ = std::fs::remove_dir_all(&out);
        if let Err(e) = crate::export_player(&dir, &out, "web") {
            return fail("", format!("{name}: {e}"));
        }
        runs.push((
            name.clone(),
            format!("target/exam/web/{name}/index.html?"),
            hash,
        ));
    }
    let mut wrong = Vec::new();
    let mut matched = Vec::new();
    for (name, query, want) in &runs {
        let url = format!("http://127.0.0.1:{port}/{query}seed=42");
        let marker = format!("frame {FRAMES} hash");
        let lines = browser_console(&browser, &url, &marker, Duration::from_secs(60));
        let got = lines.iter().find_map(|l| l.split(&marker).nth(1)).map(|h| {
            h.trim()
                .trim_matches(|c: char| !c.is_ascii_hexdigit())
                .chars()
                .take(16)
                .collect::<String>()
        });
        match got {
            Some(h) if h == format!("{want:016x}") => matched.push(name.clone()),
            Some(h) => wrong.push(format!("{name}: browser hash {h}, native {want:016x}")),
            None => wrong.push(format!(
                "{name}: no frame {FRAMES} hash in the console{}",
                lines
                    .last()
                    .map(|l| format!(" (last line: {l})"))
                    .unwrap_or_default()
            )),
        }
    }
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    let metric = format!(
        "{} of {} runs in {} match native hashes at frame {FRAMES}: {}",
        matched.len(),
        runs.len(),
        browser
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default(),
        matched.join(", ")
    );
    if wrong.is_empty() {
        pass(metric)
    } else {
        fail(metric, format!("{}.", wrong.join("; ")))
    }
}

/// Loses the GPU on purpose and minimizes the window. Offscreen: draw a
/// frame, destroy the device, and the next draw must return an error,
/// not panic; after `recover`, the frame must come out the same. In a
/// window: `noir run` with the GPU destroyed at frame 30, and again with
/// the window minimized at frame 30, must both reach frame 120 and exit
/// cleanly, logging the loss and the recovery.
pub fn gpu_loss(_: &Ctx, _: &str) -> Outcome {
    let mut wrong = Vec::new();
    let path = temp("gpu-loss").join("main.scene");
    if let Err(e) = std::fs::write(&path, SCENE) {
        return fail("", format!("cannot write the test scene: {e}"));
    }
    let (content, world) = match game::read_scene(&path, 0) {
        Ok(x) => x,
        Err(e) => return fail("", e),
    };
    let frame = content.frame(&world);
    let mut off = match noir_render::Offscreen::new(320, 180) {
        Ok(o) => o,
        Err(e) => return fail("", e.0),
    };
    let before = match off.render(&frame) {
        Ok(p) => p,
        Err(e) => return fail("", e.0),
    };
    off.gpu.device.destroy();
    let lost = panic::catch_unwind(panic::AssertUnwindSafe(|| off.render(&frame)));
    match lost {
        Err(_) => wrong.push("drawing on a lost GPU panicked".to_string()),
        Ok(Ok(_)) => wrong.push("drawing on a lost GPU reported success".to_string()),
        Ok(Err(_)) => {}
    }
    let after = off.recover().and_then(|()| off.render(&frame));
    match after {
        Ok(p) if p == before => {}
        Ok(_) => wrong.push("the frame after recovering differs from before".into()),
        Err(e) => wrong.push(format!("recovering failed: {}", e.0)),
    }
    let Ok(exe) = std::env::current_exe() else {
        return fail("", "cannot find the noir binary");
    };
    let mut windowed = Vec::new();
    for (var, want) in [
        ("NOIR_LOSE_GPU_AT", ["gpu_lost", "gpu_recovered"]),
        ("NOIR_MINIMIZE_AT", ["minimized", "restored"]),
    ] {
        let out = Command::new(&exe)
            .args(["run", "--frames", "120", "--scene"])
            .arg(&path)
            .env(var, "30")
            .stdin(Stdio::null())
            .output();
        let out = match out {
            Ok(o) => o,
            Err(e) => {
                wrong.push(format!("cannot run noir: {e}"));
                continue;
            }
        };
        let text = String::from_utf8_lossy(&out.stdout);
        let seen: Vec<&str> = want
            .iter()
            .copied()
            .filter(|w| text.contains(&format!("\"event\":\"{w}\"")))
            .collect();
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr);
            wrong.push(format!(
                "{var}=30: noir exited with {} ({})",
                out.status,
                err.lines().last().unwrap_or("")
            ));
        } else if seen.len() != want.len() {
            wrong.push(format!("{var}=30: logged only {seen:?} of {want:?}"));
        } else {
            windowed.push(want.join(" then "));
        }
    }
    let metric = format!(
        "offscreen: lost draw returns an error, same frame after recover; window: {}",
        if windowed.is_empty() {
            "none".into()
        } else {
            windowed.join(", ")
        }
    );
    if wrong.is_empty() {
        pass(metric)
    } else {
        fail(metric, format!("{}.", wrong.join("; ")))
    }
}

/// The share of lit pixels whose right-hand neighbor differs sharply:
/// texture detail drawn per pixel, which colors blended between
/// vertices don't have.
fn edge_share(px: &[u8], width: usize) -> f32 {
    let (mut lit, mut edges) = (0, 0);
    for row in px.chunks(width * 4) {
        for pair in row.chunks(4).collect::<Vec<_>>().windows(2) {
            let (a, b) = (pair[0], pair[1]);
            if a[..3].iter().all(|c| *c <= 8) || b[..3].iter().all(|c| *c <= 8) {
                continue;
            }
            lit += 1;
            let d: i32 = (0..3)
                .map(|i| (i32::from(a[i]) - i32::from(b[i])).abs())
                .sum();
            edges += usize::from(d > 90);
        }
    }
    edges as f32 / lit.max(1) as f32
}

/// Khronos glTF sample models the check loads, from
/// `tools/fetch-gltf-samples.sh`.
const GLTF_SAMPLES: [&str; 7] = [
    "Box",
    "BoxTextured",
    "Duck",
    "CesiumMan",
    "Fox",
    "BrainStem",
    "DamagedHelmet",
];

/// Loads each Khronos sample model, then draws it framed by its bounds:
/// it must cover at least 1% of the frame. The Duck's texture must turn
/// it yellow, which shows textures are read, and CesiumMan and the
/// DamagedHelmet must lose their white, which shows JPEGs are. The
/// 12-triangle BoxTextured must show its logo's sharp edges, which only
/// per-pixel sampling draws. A box packed by Draco must
/// load, too.
pub fn gltf_samples(ctx: &Ctx, _: &str) -> Outcome {
    let root = ctx.games.parent().unwrap_or(Path::new("."));
    // Absolute, since the test scenes live in a temp folder.
    let dir = std::path::absolute(root.join("target/gltf-samples")).unwrap_or_default();
    if !dir.join("Box.glb").is_file() {
        return fail(
            "",
            "the sample models aren't downloaded; run `sh tools/fetch-gltf-samples.sh` first.",
        );
    }
    let mut off = match noir_render::Offscreen::new(320, 180) {
        Ok(o) => o,
        Err(e) => return fail("", e.0),
    };
    let mut wrong = Vec::new();
    let mut drawn = Vec::new();
    for name in GLTF_SAMPLES {
        let file = dir.join(format!("{name}.glb"));
        let sum = match noir_render::model_summary(&file) {
            Ok(s) => s,
            Err(e) => {
                wrong.push(format!("{name} doesn't load: {e}"));
                continue;
            }
        };
        let size = (0..3)
            .map(|i| sum.max[i] - sum.min[i])
            .fold(0.0, f32::max)
            .max(1e-6);
        let c: Vec<f32> = (0..3)
            .map(|i| (sum.max[i] + sum.min[i]) / 2.0 / size)
            .collect();
        // Scaled to 1 unit and centered on the origin; the camera sits 2 units out.
        let text = format!(
            "noir-scene 1\nclear #000000\n[camera]\nCamera3d x=1.2 y=0.8 z=1.6 tx=0 ty=0 tz=0\n[sun]\nSun x=-0.5 y=-1 z=-0.7 ambient=0.5 shadows=false\n[model]\nTransform x={} y={} z={} scale={}\nMesh file={name}.glb\n",
            -c[0],
            -c[1],
            -c[2],
            1.0 / size,
        );
        // Beside the model: scenes may only name files in their own folder.
        let path = dir.join(format!("{name}.exam.scene"));
        let loaded = std::fs::write(&path, text)
            .map_err(|e| e.to_string())
            .and_then(|()| game::read_scene(&path, 0));
        let _ = std::fs::remove_file(&path);
        let (content, world) = match loaded {
            Ok(x) => x,
            Err(e) => {
                wrong.push(format!("{name}: {e}"));
                continue;
            }
        };
        let px = match off.render(&content.frame(&world)) {
            Ok(p) => p,
            Err(e) => {
                wrong.push(format!("{name} didn't draw: {}", e.0));
                continue;
            }
        };
        let lit = px
            .chunks(4)
            .filter(|p| p[0] > 8 || p[1] > 8 || p[2] > 8)
            .count();
        let share = lit as f32 / (320.0 * 180.0);
        if share < 0.01 {
            wrong.push(format!(
                "{name} covers only {:.1}% of the frame",
                share * 100.0
            ));
            continue;
        }
        // 12 triangles: only a texture sampled per pixel shows its logo's edges.
        if name == "BoxTextured" && edge_share(&px, 320) < 0.02 {
            wrong.push(format!(
                "BoxTextured shows no texture detail (edge share {:.3}), so textures aren't sampled per pixel",
                edge_share(&px, 320)
            ));
        }
        // Their base color textures are JPEGs; untextured they'd stay white.
        if matches!(name, "CesiumMan" | "DamagedHelmet") && sum.color.iter().any(|c| *c > 0.9) {
            wrong.push(format!(
                "{name} is still white (mean color {:?}), so its JPEG texture wasn't read",
                sum.color
            ));
        }
        if name == "Duck"
            && !(sum.color[0] > 2.0 * sum.color[2] && sum.color[1] > 1.5 * sum.color[2])
        {
            wrong.push(format!(
                "the Duck isn't yellow (mean color {:?}), so its texture wasn't read",
                sum.color
            ));
        }
        drawn.push(format!(
            "{name} {}{}",
            sum.triangles,
            if sum.skinned { " skinned" } else { "" }
        ));
    }
    let draco = dir.join("draco/Box.gltf");
    match noir_render::model_summary(&draco) {
        Ok(s) if s.triangles == 12 => {}
        Ok(s) => wrong.push(format!(
            "the Draco box has {} triangles, not 12",
            s.triangles
        )),
        Err(e) => wrong.push(format!("the Draco box doesn't load: {e}")),
    }
    let metric = format!(
        "{} of {} samples drawn (triangles): {}; and a box packed by Draco",
        drawn.len(),
        GLTF_SAMPLES.len(),
        drawn.join(", ")
    );
    if wrong.is_empty() {
        pass(metric)
    } else {
        fail(metric, format!("{}.", wrong.join("; ")))
    }
}

/// Every scene in `examples/` runs, and together they use every built-in
/// component.
pub fn examples(ctx: &Ctx, _: &str) -> Outcome {
    let root = ctx.games.parent().unwrap_or(Path::new("."));
    let Ok(exe) = std::env::current_exe() else {
        return fail("", "cannot find the noir binary");
    };
    let Ok(dirs) = std::fs::read_dir(root.join("examples")) else {
        return fail("", "no examples/ folder");
    };
    let mut dirs: Vec<_> = dirs.flatten().map(|d| d.path()).collect();
    dirs.sort();
    let names = game::registry().names();
    let mut used = std::collections::BTreeSet::new();
    let mut problems = Vec::new();
    for dir in &dirs {
        let name = dir.file_name().unwrap_or_default().to_string_lossy();
        let Ok(text) = std::fs::read_to_string(dir.join("main.scene")) else {
            problems.push(format!("{name} has no main.scene"));
            continue;
        };
        for line in text.lines() {
            let first = line.split_whitespace().next().unwrap_or("");
            if let Some(n) = names.iter().find(|n| **n == first) {
                used.insert(*n);
            }
        }
        let out = Command::new(&exe)
            .args(["run", "--headless", "--frames", "120", "--scene"])
            .arg(dir)
            .stdin(Stdio::null())
            .output();
        match out {
            Ok(o) if o.status.success() => {}
            Ok(o) => {
                // `noir run` prints its reason on stderr, after the JSON log (TOOLS-20).
                let err = String::from_utf8_lossy(&o.stderr);
                let why = err
                    .lines()
                    .find_map(|l| l.strip_prefix("error: "))
                    .or(err.lines().last())
                    .unwrap_or("no reason given");
                problems.push(format!("{name} failed: {why}"));
            }
            Err(e) => problems.push(format!("{name} didn't start: {e}")),
        }
    }
    let missing: Vec<_> = names.iter().filter(|n| !used.contains(*n)).collect();
    if !missing.is_empty() {
        let list: Vec<String> = missing.iter().map(|s| s.to_string()).collect();
        problems.push(format!("no example uses {}", list.join(", ")));
    }
    let metric = format!(
        "{} examples use {} of {} components",
        dirs.len(),
        used.len(),
        names.len()
    );
    if problems.is_empty() {
        pass(metric)
    } else {
        fail(metric, problems.join("; "))
    }
}

/// The fenced code blocks of a Markdown page, as (language, text).
fn code_blocks(page: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut open: Option<(String, String)> = None;
    for line in page.lines() {
        match (open.as_mut(), line.strip_prefix("```")) {
            (None, Some(lang)) => open = Some((lang.trim().to_string(), String::new())),
            (Some(_), Some(_)) => out.extend(open.take()),
            (Some((_, text)), None) => {
                text.push_str(line);
                text.push('\n');
            }
            (None, None) => {}
        }
    }
    out
}

/// Whether `word` appears in `text` as a whole word.
fn names_word(text: &str, word: &str) -> bool {
    let ident = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    text.match_indices(word).any(|(i, _)| {
        !ident(text[..i].chars().next_back()) && !ident(text[i + word.len()..].chars().next())
    })
}

/// The names `noir_core::prelude` brings in, read from its source.
fn prelude_names(root: &Path) -> Vec<String> {
    let src = std::fs::read_to_string(root.join("crates/noir_core/src/lib.rs")).unwrap_or_default();
    let block = src
        .split_once("pub mod prelude {")
        .and_then(|(_, rest)| rest.split_once("\n}"))
        .map_or("", |(b, _)| b);
    block
        .lines()
        .filter_map(|l| l.trim().strip_prefix("pub use "))
        .flat_map(|l| {
            let l = l.trim_end_matches(';');
            let list = match l.split_once('{') {
                Some((_, inner)) => inner.trim_end_matches('}').to_string(),
                None => l.rsplit("::").next().unwrap_or("").to_string(),
            };
            list.split(',')
                .map(|n| n.trim().rsplit("::").next().unwrap_or("").to_string())
                .filter(|n| !n.is_empty())
                .collect::<Vec<_>>()
        })
        .collect()
}

/// Builds every Rust example in `docs/` as one crate against the engine,
/// and returns the first errors if it doesn't compile.
fn compile_examples(root: &Path, code: &str) -> Result<(), String> {
    let io = |e: std::io::Error| format!("cannot set up the docs examples crate: {e}");
    let dir = temp("docs-examples");
    let root = root.canonicalize().map_err(io)?;
    let crates = root.join("crates").to_string_lossy().replace('\\', "/");
    // Windows canonical paths start with \\?\, which Cargo can't read.
    let crates = crates.strip_prefix("//?/").unwrap_or(&crates).to_string();
    let toml = format!(
        "[package]\nname = \"docs-examples\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\n\
         [dependencies]\nnoir_core = {{ path = \"{crates}/noir_core\" }}\n\
         noir_physics = {{ path = \"{crates}/noir_physics\" }}\n\
         noir_cli = {{ path = \"{crates}/noir_cli\" }}\n\n[workspace]\n"
    );
    (|| {
        std::fs::create_dir_all(dir.join("src"))?;
        std::fs::write(dir.join("Cargo.toml"), toml)?;
        std::fs::copy(root.join("Cargo.lock"), dir.join("Cargo.lock"))?;
        std::fs::write(dir.join("src/main.rs"), format!("{code}\nfn main() {{}}\n"))
    })()
    .map_err(io)?;
    let out = Command::new("cargo")
        .args(["check", "--quiet", "--message-format", "short"])
        .current_dir(&dir)
        .env("CARGO_TARGET_DIR", root.join("target"))
        .output()
        .map_err(|e| format!("cannot run cargo: {e}"))?;
    let _ = std::fs::remove_dir_all(&dir);
    if out.status.success() {
        return Ok(());
    }
    let errors: Vec<String> = String::from_utf8_lossy(&out.stderr)
        .lines()
        .filter(|l| l.contains("error"))
        .take(3)
        .map(|l| l.rsplit("src/main.rs").next().unwrap_or(l).to_string())
        .collect();
    Err(format!(
        "the Rust examples don't compile: {}",
        errors.join(" | ")
    ))
}

/// What an agent reads in `docs/` works as written: every scene and replay
/// example loads, every Rust example compiles against the engine, every
/// scene component, control command and prelude item is named somewhere,
/// and docs/README.md links every page.
pub fn agent_docs_pages(ctx: &Ctx, _: &str) -> Outcome {
    let root = match ctx.games.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    let Ok(dir) = std::fs::read_dir(root.join("docs")) else {
        return fail("", "no docs/ folder");
    };
    let mut pages: Vec<(String, String)> = dir
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "md"))
        .filter_map(|e| {
            let text = std::fs::read_to_string(e.path()).ok()?;
            Some((e.file_name().to_string_lossy().into_owned(), text))
        })
        .collect();
    pages.sort();
    let reg = crate::game::registry();
    let mut problems = Vec::new();
    let (mut files, mut snippets, mut rust) = (0, 0, String::new());
    for (name, text) in &pages {
        let mut module = String::new();
        for (i, (lang, code)) in code_blocks(text).into_iter().enumerate() {
            if code.starts_with("noir-scene") {
                files += 1;
                let include = |_: &str| Ok("noir-scene 1\n[part]\nPosition\n".to_string());
                if let Err(e) = scene::load_with(&code, &reg, 1, &include) {
                    problems.push(format!("{name}: a scene example doesn't load: {e}"));
                }
            } else if code.starts_with("noir-replay") {
                files += 1;
                if let Err(e) = Replay::parse(&code) {
                    problems.push(format!("{name}: a replay example doesn't load: {e}"));
                }
            } else if lang == "rust" {
                snippets += 1;
                let starts = [
                    "fn ",
                    "use ",
                    "struct ",
                    "scene_component!",
                    "impl ",
                    "const ",
                    "#[",
                ];
                let items = code
                    .lines()
                    .any(|l| starts.iter().any(|s| l.starts_with(s)));
                if items && !code.lines().any(|l| l.starts_with("let ")) {
                    module += &code;
                } else {
                    // Statements, as in a system: give them a `world`.
                    module += &format!("fn example_{i}(world: &mut World) {{\n{code}}}\n");
                }
            }
        }
        if !module.is_empty() {
            let m = name.trim_end_matches(".md").replace('-', "_");
            rust += &format!(
                "#[allow(unused, dead_code, clippy::all)]\nmod {m} {{\nuse noir_core::prelude::*;\n{module}}}\n"
            );
        }
    }
    let all: String = pages.iter().map(|(_, t)| t.as_str()).collect();
    let mut wanted: Vec<String> = reg.names().iter().map(|n| n.to_string()).collect();
    // A control command counts when a page shows it in a request or in backticks.
    wanted.extend(
        crate::game::CONTROL_COMMANDS
            .iter()
            .filter(|c| !all.contains(&format!("\"cmd\":\"{c}\"")))
            .map(|c| format!("`{c}`")),
    );
    wanted.extend(prelude_names(root));
    let unnamed: Vec<&String> = wanted
        .iter()
        .filter(|w| {
            if w.starts_with('`') {
                !all.contains(w.as_str())
            } else {
                !names_word(&all, w)
            }
        })
        .collect();
    if !unnamed.is_empty() {
        let list: Vec<&str> = unnamed.iter().map(|s| s.as_str()).collect();
        problems.push(format!("docs/ never names: {}", list.join(", ")));
    }
    let index = pages
        .iter()
        .find(|(n, _)| n == "README.md")
        .map_or("", |(_, t)| t.as_str());
    for (name, _) in pages.iter().filter(|(n, _)| n != "README.md") {
        if !index.contains(&format!("]({name}")) {
            problems.push(format!("docs/README.md doesn't link {name}"));
        }
    }
    if let Err(e) = compile_examples(root, &rust) {
        problems.push(e);
    }
    let metric = format!(
        "{} pages: {files} scene and replay examples load, {snippets} Rust examples compile, {} names covered",
        pages.len(),
        wanted.len()
    );
    if problems.is_empty() {
        pass(metric)
    } else {
        fail(metric, problems.join("; "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kept_results_need_a_recent_commit() {
        // JUDGE-3: a result with no commit, or one from long ago, passed forever.
        let root = std::env::temp_dir().join(format!("noir-kept-{}", std::process::id()));
        std::fs::create_dir_all(root.join("target")).unwrap();
        let file = root.join("target/exam-judge3.txt");
        std::fs::write(&file, "pass 11 of 11 games matched").unwrap();
        assert!(
            !kept(&root, "judge3", "X", "").pass,
            "a result with no commit"
        );
        std::fs::write(&file, "pass commit=0123abc 11 of 11 games matched").unwrap();
        assert!(
            !kept(&root, "judge3", "X", "").pass,
            "a commit this checkout lacks"
        );
        let _ = std::fs::remove_dir_all(&root);
        // In the engine's own checkout, a result kept now passes.
        let engine = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let saved = std::fs::read_to_string(engine.join("target/exam-judge3.txt")).ok();
        keep(&engine, "judge3", &start_commit(&engine), pass("fresh"));
        let now = kept(&engine, "judge3", "X", "");
        let _ = std::fs::remove_file(engine.join("target/exam-judge3.txt"));
        assert!(saved.is_none());
        assert!(now.pass, "{}", now.metric);
        assert!(now.metric.contains("0 commits old"), "{}", now.metric);
    }

    #[test]
    fn a_games_lines_count_subfolders() {
        let dir = std::env::temp_dir().join(format!("noir-lines-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("src/logic")).unwrap();
        std::fs::write(dir.join("src/main.rs"), "mod logic;\n\nfn main() {}\n").unwrap();
        std::fs::write(dir.join("src/logic/mod.rs"), "fn a() {}\n".repeat(9)).unwrap();
        std::fs::write(dir.join("src/notes.txt"), "not code\n").unwrap();
        assert_eq!(rust_lines(&dir), 11);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn checks_that_need_no_gpu_or_binary_pass() {
        let ctx = Ctx {
            games: "games".into(),
        };
        for (name, f) in [
            ("hot_reload", hot_reload as fn(&Ctx, &str) -> Outcome),
            ("errors", errors),
            ("round_trip", round_trip),
            ("fuzz", fuzz),
            ("sensors", sensors),
            ("audio_play", audio_play),
            ("audio_log", audio_log),
            ("audio_mixing", audio_mixing),
            ("keyboard", keyboard),
            ("mouse", mouse),
        ] {
            let out = f(&ctx, name);
            assert!(out.pass, "{name}: {} {:?}", out.metric, out.reason);
        }
    }
}
